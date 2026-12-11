//! **Zoom chip (task_6fde5123) + consumer knobs G32/G33 — witnesses.**
//!
//! The paged view-scale factor (`.page_zoom`) is a PURE visual scale over the
//! paged presentation, plus the two flip knobs: `.block_gap` (G32 — the
//! pagination-SSOT stacking gap, which changes WHERE PAGES BREAK) and
//! `.page_inset` (G33 — the paged leading inset). Pinned here:
//!
//!   (a) PAGINATION INVARIANCE — the same document carves the SAME pages
//!       (count + per-slice `(block, first_line, line_count, column)`) at
//!       zoom 1.0, 4/3, and 2.0 (no re-shape, no re-carve);
//!   (b) RECT SPACES ARE POST-ZOOM — `page_rect` at zoom 2.0 equals exactly
//!       2 × its zoom-1.0 value (left-aligned frame), and matches the raw
//!       `PageSetup`-derived expectation;
//!   (c) `block_rects` fragments scale exactly ×2 (origins and sizes);
//!   (d) HOOK CTX RECTS are post-zoom: the card hook observes the scaled
//!       card / content rects, and the block-overlay rect equals the
//!       `block_rects` fragment mapped through `page_rect(page).origin`;
//!   (e) HIT-TESTS ROUND-TRIP under zoom — a probe-derived click on the
//!       page-2 fragment resolves to the same caret at zoom 2.0 as its
//!       zoom-1.0 counterpart;
//!   (f) the published caret cache (IME anchor) scales: y/height ×2 and the
//!       bar width is `CARET_W · zoom`;
//!   (g) SANITIZATION — non-finite / non-positive factors behave as 1.0 and
//!       an oversized factor clamps to the ceiling;
//!   (h) CONTINUOUS IS UNTOUCHED — `paged(false)` + any `.page_zoom` leaves
//!       the continuous op-stream identical to a control build;
//!   (i) G32 — `.block_gap(0.0)` carves FEWER pages than the default 8.0 gap
//!       on a gap-sensitive corpus and stacks same-column fragments FLUSH;
//!   (j) G33 — `.page_inset` moves the leading edge (content-space top and
//!       narrow-viewport left), composes with zoom, and rejects garbage.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Painter;
use openapp_platform::{EventResult, Modifiers, MouseButton};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_text::{PageSetup, RichDocModel, RichStyle};
use openapp_widget::{EventCtx, InterceptionStack, Widget, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

fn dispatch(scope: &SignalScope, w: &dyn Widget, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

/// Compact page: 400×260, 20pt margins → 360×220 content, single column.
fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(260.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

fn long_para() -> String {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "Line segment number {i} wraps across the column. "
        ));
    }
    s
}

/// A gap-sensitive corpus: many short paragraphs, so the inter-block gap's
/// per-block charge dominates the carve.
fn many_paras_model() -> RichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    for i in 0..60 {
        m.push_paragraph(&format!("Short paragraph {i}."), RichStyle::plain());
    }
    m
}

fn split_model() -> RichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.push_paragraph(&long_para(), RichStyle::plain());
    m
}

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting, as the sibling
// `rda_paged_caret.rs` fixture does. Re-preparing each paint re-runs the
// zoom-aware carve, so `.page_zoom(..)` fixtures scale on their first frame.
fn mock_paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> MockPainter {
    geo.prepare(area, bounds);
    let mut painter = MockPainter::new();
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &theme,
        1.0,
        widget_id,
        &arena,
    );
    geo.paint(&mut ctx, area);
    painter
}

/// A NARROW viewport (narrower than even the unzoomed page) so the cards
/// left-align at the leading inset in every zoom — x-coordinates then scale
/// exactly with the factor (no centering term).
const NARROW: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 300.0,
        height: 6000.0,
    },
};

/// One page's slice identity tuples — `(first_line, line_count, column,
/// height-as-px)` per slice.
type PageSignature = Vec<(usize, usize, u32, u32)>;

/// The per-page slice identity tuple the invariance witness compares.
fn carve_signature(area: &RichDocArea) -> Vec<PageSignature> {
    area.handle()
        .with_page_layout(|pl| {
            pl.pages()
                .iter()
                .map(|p| {
                    p.slices
                        .iter()
                        .map(|s| (s.first_line, s.line_count, s.column, s.height as u32))
                        .collect()
                })
                .collect()
        })
        .expect("paged mode exposes the layout")
}

// ── (a) pagination invariance across zooms ──────────────────────────────────
#[test]
fn zoom_is_pagination_invariant() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut base = rich_doc_area_shared(model.clone()).paged(true);
        let mut base_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut z43 = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_zoom(4.0 / 3.0);
        let mut z43_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut z2 = rich_doc_area_shared(model).paged(true).page_zoom(2.0);
        let mut z2_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut base, &mut base_geo, NARROW);
        let _ = mock_paint(&mut z43, &mut z43_geo, NARROW);
        let _ = mock_paint(&mut z2, &mut z2_geo, NARROW);
        let sig = carve_signature(&base);
        assert!(sig.len() >= 2, "corpus must carve >= 2 pages");
        assert_eq!(sig, carve_signature(&z43), "4/3 zoom re-carved the doc");
        assert_eq!(sig, carve_signature(&z2), "2.0 zoom re-carved the doc");
    });
}

// ── (b) page_rect is post-zoom ──────────────────────────────────────────────
#[test]
fn zoom_page_rect_scales_exactly() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut base = rich_doc_area_shared(model.clone()).paged(true);
        let mut base_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut z2 = rich_doc_area_shared(model).paged(true).page_zoom(2.0);
        let mut z2_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut base, &mut base_geo, NARROW);
        let _ = mock_paint(&mut z2, &mut z2_geo, NARROW);
        let n = base.handle().page_count().unwrap();
        assert!(n >= 2);
        for p in 0..n {
            let r1 = base.handle().page_rect(p).unwrap();
            let r2 = z2.handle().page_rect(p).unwrap();
            assert!((r2.origin.x - 2.0 * r1.origin.x).abs() < 0.01, "page {p} x");
            assert!((r2.origin.y - 2.0 * r1.origin.y).abs() < 0.01, "page {p} y");
            assert!((r2.size.width - 2.0 * r1.size.width).abs() < 0.01);
            assert!((r2.size.height - 2.0 * r1.size.height).abs() < 0.01);
        }
        // Raw expectation off the setup math (leading inset default 16.0).
        let s = compact_setup();
        let r0 = z2.handle().page_rect(0).unwrap();
        assert!((r0.origin.y - 2.0 * 16.0).abs() < 0.01);
        assert!((r0.size.width - 2.0 * s.page_width).abs() < 0.01);
        assert!((r0.size.height - 2.0 * s.page_height).abs() < 0.01);
        let r1 = z2.handle().page_rect(1).unwrap();
        let expect_y1 = 2.0 * (16.0 + s.page_height + 24.0);
        assert!(
            (r1.origin.y - expect_y1).abs() < 0.01,
            "page 1 top {} != expected {expect_y1}",
            r1.origin.y
        );
    });
}

// ── (c) block_rects fragments scale ─────────────────────────────────────────
#[test]
fn zoom_block_rects_scale_exactly() {
    on_main(|| {
        let mut m = split_model();
        let bid = m.push_paragraph("Tail paragraph.", RichStyle::plain());
        let split_bid = m.block(0).id();
        let model = openapp_text::SharedRichDocModel::new(m);
        let mut base = rich_doc_area_shared(model.clone()).paged(true);
        let mut base_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut z2 = rich_doc_area_shared(model).paged(true).page_zoom(2.0);
        let mut z2_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut base, &mut base_geo, NARROW);
        let _ = mock_paint(&mut z2, &mut z2_geo, NARROW);
        for id in [split_bid, bid] {
            let f1 = base.handle().block_rects(id);
            let f2 = z2.handle().block_rects(id);
            assert!(!f1.is_empty());
            assert_eq!(f1.len(), f2.len(), "fragment count is zoom-invariant");
            for (a, b) in f1.iter().zip(&f2) {
                assert_eq!(a.page, b.page);
                assert!((b.rect.origin.x - 2.0 * a.rect.origin.x).abs() < 0.02);
                assert!((b.rect.origin.y - 2.0 * a.rect.origin.y).abs() < 0.02);
                assert!((b.rect.size.width - 2.0 * a.rect.size.width).abs() < 0.02);
                assert!((b.rect.size.height - 2.0 * a.rect.size.height).abs() < 0.02);
            }
        }
        assert!(
            base.handle().block_rects(split_bid).len() >= 2,
            "the long paragraph must span pages"
        );
    });
}

// ── (d) hook ctx rects are post-zoom ────────────────────────────────────────
#[test]
fn zoom_hook_rects_are_post_zoom() {
    on_main(|| {
        let m = split_model();
        let bid = m.block(0).id();
        let s = compact_setup();
        type CardSeen = Rc<
            RefCell<
                Vec<(
                    usize,
                    openapp_geo::space::Rect<openapp_geo::space::Local>,
                    openapp_geo::space::Rect<openapp_geo::space::Local>,
                )>,
            >,
        >;
        type OverlaySeen = Rc<
            RefCell<
                Vec<(
                    Option<usize>,
                    openapp_geo::space::Rect<openapp_geo::space::Local>,
                )>,
            >,
        >;
        let card_seen: CardSeen = Rc::new(RefCell::new(Vec::new()));
        let overlay_seen: OverlaySeen = Rc::new(RefCell::new(Vec::new()));
        let cs = Rc::clone(&card_seen);
        let os = Rc::clone(&overlay_seen);
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .page_zoom(2.0)
            .chrome_layer(CardLog(cs))
            // w7-21b: a NAMED paint-only chrome layer.
            .chrome_layer(OverlayLog(os));
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut area, &mut area_geo, NARROW);

        let cards = card_seen.borrow();
        assert!(cards.len() >= 2, "card hook fires per visible page");
        for (_, card, content) in cards.iter() {
            assert!((card.size.width - 2.0 * s.page_width).abs() < 0.01);
            assert!((card.size.height - 2.0 * s.page_height).abs() < 0.01);
            // content = card inset by SCALED margins.
            assert!((content.origin.x - 2.0 * s.margin_left).abs() < 0.01);
            assert!((content.origin.y - 2.0 * s.margin_top).abs() < 0.01);
            assert!((content.size.width - 2.0 * (s.page_width - 40.0)).abs() < 0.01);
            assert!((content.size.height - 2.0 * (s.page_height - 40.0)).abs() < 0.01);
        }
        // Overlay rect == block_rects fragment mapped through page_rect.
        let frags = area.handle().block_rects(bid);
        let overlays = overlay_seen.borrow();
        assert!(overlays.len() >= 2, "overlay fires per visible fragment");
        for ((page, local), frag) in overlays.iter().zip(frags.iter()) {
            assert_eq!(*page, frag.page);
            let pr = area.handle().page_rect(frag.page.unwrap()).unwrap();
            assert!((local.origin.x - (frag.rect.origin.x - pr.origin.x)).abs() < 0.02);
            assert!((local.origin.y - (frag.rect.origin.y - pr.origin.y)).abs() < 0.02);
            assert!((local.size.width - frag.rect.size.width).abs() < 0.02);
            assert!((local.size.height - frag.rect.size.height).abs() < 0.02);
        }
    });
}

// ── (e) hit-test round-trips under zoom ─────────────────────────────────────
#[test]
fn zoom_hit_test_round_trips() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut base = rich_doc_area_shared(model.clone()).paged(true);
        let mut base_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut z2 = rich_doc_area_shared(model).paged(true).page_zoom(2.0);
        let mut z2_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut base, &mut base_geo, NARROW);
        let _ = mock_paint(&mut z2, &mut z2_geo, NARROW);
        let f1 = base.probe_paged_block_fragments(0);
        let f2 = z2.probe_paged_block_fragments(0);
        assert!(f1.len() >= 2 && f2.len() >= 2);
        // Click 4px into the continuation fragment's first line at zoom 1,
        // and the SAME text-space offset (scaled ×2) at zoom 2.
        let c1 = base
            .caret_at_point_for_test(openapp_geo::space::Point::new(
                f1[1].paint_origin.x + 4.0,
                f1[1].clip_top_window + 3.0,
            ))
            .expect("zoom-1 caret");
        let c2 = z2
            .caret_at_point_for_test(openapp_geo::space::Point::new(
                f2[1].paint_origin.x + 8.0,
                f2[1].clip_top_window + 6.0,
            ))
            .expect("zoom-2 caret");
        assert_eq!(c1, c2, "equivalent clicks resolve to the same caret");
        assert_eq!(c1.block, 0);
        // The zoom-2 fragment probe itself is 2× the zoom-1 probe.
        assert!((f2[1].clip_top_window - 2.0 * f1[1].clip_top_window).abs() < 0.05);
        assert!((f2[1].clip_height - 2.0 * f1[1].clip_height).abs() < 0.05);
        assert!((f2[1].first_line_top - 2.0 * f1[1].first_line_top).abs() < 0.05);
    });
}

// ── (f) caret cache (IME anchor) scales ─────────────────────────────────────
#[test]
fn zoom_caret_cache_scales() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut base = rich_doc_area_shared(model.clone()).paged(true);
        let mut base_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut z2 = rich_doc_area_shared(model).paged(true).page_zoom(2.0);
        let mut z2_geo = openapp_widgets_testkit::FixtureGeometry::default();
        // Set the caret via a probe-derived click on each widget (the SAME
        // text-space spot, scaled for the zoomed one), then paint to publish
        // the cache.
        let scope = SignalScope::new();
        let _ = mock_paint(&mut base, &mut base_geo, NARROW);
        let _ = mock_paint(&mut z2, &mut z2_geo, NARROW);
        let f1 = base.probe_paged_block_fragments(0);
        let f2 = z2.probe_paged_block_fragments(0);
        dispatch(&scope, &base, &{
            let __w606_input_0 = f1[0].paint_origin.x + 2.0;
            let __w606_input_1 = f1[0].clip_top_window + 2.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        dispatch(&scope, &z2, &{
            let __w606_input_0 = f2[0].paint_origin.x + 4.0;
            let __w606_input_1 = f2[0].clip_top_window + 4.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let _ = mock_paint(&mut base, &mut base_geo, NARROW);
        let _ = mock_paint(&mut z2, &mut z2_geo, NARROW);
        let r1 = base.probe().caret_local_rect().expect("zoom-1 cache");
        let r2 = z2.probe().caret_local_rect().expect("zoom-2 cache");
        assert!((r2.origin.y - 2.0 * r1.origin.y).abs() < 0.05, "anchor y");
        assert!(
            (r2.size.height - 2.0 * r1.size.height).abs() < 0.05,
            "anchor height"
        );
        assert!(
            (r2.size.width - 2.0 * r1.size.width).abs() < 0.01,
            "bar width is CARET_W · zoom"
        );
    });
}

// ── (g) sanitization ────────────────────────────────────────────────────────
#[test]
fn zoom_sanitizes_garbage_and_clamps() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut base = rich_doc_area_shared(model.clone()).paged(true);
        let mut nan = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_zoom(f32::NAN);
        let mut zero = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_zoom(0.0);
        let mut neg = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_zoom(-3.0);
        let mut huge = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_zoom(100.0);
        let mut ceil = rich_doc_area_shared(model).paged(true).page_zoom(16.0);
        for a in [
            &mut base, &mut nan, &mut zero, &mut neg, &mut huge, &mut ceil,
        ] {
            // Each area is painted once here: one fixture geometry per paint.
            let _ = mock_paint(
                a,
                &mut openapp_widgets_testkit::FixtureGeometry::default(),
                NARROW,
            );
        }
        let r = base.handle().page_rect(0).unwrap();
        for (label, a) in [("NaN", &nan), ("0.0", &zero), ("-3.0", &neg)] {
            let g = a.handle().page_rect(0).unwrap();
            assert!(
                (g.size.width - r.size.width).abs() < 0.01
                    && (g.origin.y - r.origin.y).abs() < 0.01,
                "{label} must behave as zoom 1.0"
            );
        }
        let h = huge.handle().page_rect(0).unwrap();
        let c = ceil.handle().page_rect(0).unwrap();
        assert!(
            (h.size.width - c.size.width).abs() < 0.01,
            "an oversized factor clamps to the ceiling"
        );
    });
}

// ── (h) continuous untouched ────────────────────────────────────────────────
#[test]
fn zoom_leaves_continuous_untouched() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut control = rich_doc_area_shared(model.clone());
        let mut control_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut zoomed = rich_doc_area_shared(model).paged(false).page_zoom(3.0);
        let mut zoomed_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 800.0,
            },
        };
        let a = mock_paint(&mut control, &mut control_geo, bounds);
        let b = mock_paint(&mut zoomed, &mut zoomed_geo, bounds);
        assert_eq!(
            a.calls.len(),
            b.calls.len(),
            "continuous op-stream length changed by a pending page_zoom"
        );
        let origins_a: Vec<_> = a
            .calls
            .iter()
            .filter_map(|c| c.paragraph_origin())
            .collect();
        let origins_b: Vec<_> = b
            .calls
            .iter()
            .filter_map(|c| c.paragraph_origin())
            .collect();
        assert_eq!(origins_a, origins_b, "continuous glyph origins changed");
    });
}

// ── (i) G32 — block_gap is the pagination SSOT knob ─────────────────────────
#[test]
fn block_gap_zero_changes_carve_and_stacks_flush() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(many_paras_model());
        let mut default_gap = rich_doc_area_shared(model.clone()).paged(true);
        let mut default_gap_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mut flush = rich_doc_area_shared(model.clone())
            .paged(true)
            .block_gap(0.0);
        let mut flush_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut default_gap, &mut default_gap_geo, NARROW);
        let _ = mock_paint(&mut flush, &mut flush_geo, NARROW);
        let n_default = default_gap.handle().page_count().unwrap();
        let n_flush = flush.handle().page_count().unwrap();
        assert!(
            n_flush < n_default,
            "60 short paragraphs: gap 0.0 must carve fewer pages ({n_flush}) than gap 8.0 ({n_default})"
        );
        // Flush stacking: adjacent same-column fragments touch (bottom == top).
        let m = model.borrow();
        let (id0, id1) = (m.block(0).id(), m.block(1).id());
        drop(m);
        let f0 = flush.handle().block_rects(id0);
        let f1 = flush.handle().block_rects(id1);
        let delta_flush = f1[0].rect.origin.y - (f0[0].rect.origin.y + f0[0].rect.size.height);
        assert!(
            delta_flush.abs() < 0.01,
            "gap 0.0 stacks flush, got delta {delta_flush}"
        );
        let d0 = default_gap.handle().block_rects(id0);
        let d1 = default_gap.handle().block_rects(id1);
        let delta_default = d1[0].rect.origin.y - (d0[0].rect.origin.y + d0[0].rect.size.height);
        assert!(
            (delta_default - 8.0).abs() < 0.01,
            "default stacks at the index's 8.0 gap, got {delta_default}"
        );
        // Garbage is ignored (stays at the current value).
        let mut nan_gap = rich_doc_area_shared(model).paged(true).block_gap(f32::NAN);
        let mut nan_gap_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut nan_gap, &mut nan_gap_geo, NARROW);
        assert_eq!(
            nan_gap.handle().page_count().unwrap(),
            n_default,
            "a NaN gap is ignored (default carve)"
        );
    });
}

// ── (j) G33 — leading inset knob ────────────────────────────────────────────
#[test]
fn page_inset_moves_leading_edge_and_composes_with_zoom() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut default_inset = rich_doc_area_shared(model.clone()).paged(true);
        let mut wide = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_inset(48.0);
        let mut wide_z2 = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_inset(48.0)
            .page_zoom(2.0);
        let mut garbage = rich_doc_area_shared(model).paged(true).page_inset(-5.0);
        for a in [&mut default_inset, &mut wide, &mut wide_z2, &mut garbage] {
            // Each area is painted once here: one fixture geometry per paint.
            let _ = mock_paint(
                a,
                &mut openapp_widgets_testkit::FixtureGeometry::default(),
                NARROW,
            );
        }
        assert!((default_inset.handle().page_rect(0).unwrap().origin.y - 16.0).abs() < 0.01);
        let w = wide.handle().page_rect(0).unwrap();
        assert!(
            (w.origin.y - 48.0).abs() < 0.01,
            "content-space top == inset"
        );
        assert!(
            (w.origin.x - 48.0).abs() < 0.01,
            "narrow viewport left-aligns at the inset"
        );
        let wz = wide_z2.handle().page_rect(0).unwrap();
        assert!((wz.origin.y - 96.0).abs() < 0.01, "inset scales with zoom");
        assert!(
            (garbage.handle().page_rect(0).unwrap().origin.y - 16.0).abs() < 0.01,
            "a negative inset is rejected back to the default"
        );
    });
}

/// w7-21b — a paint-only chrome layer recording each fragment's page and
/// local rect.
type OverlaySeen = std::rc::Rc<
    std::cell::RefCell<
        Vec<(
            Option<usize>,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )>,
    >,
>;
struct OverlayLog(OverlaySeen);

impl openapp_widgets::DocChromeLayer for OverlayLog {
    fn z(&self) -> openapp_widgets::ChromeZ {
        openapp_widgets::ChromeZ::Overlay
    }
    fn rect(
        &self,
        ctx: &openapp_widgets::ChromeAnchor,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        Some(ctx.rect)
    }
    fn paint(
        &self,
        _painter: &mut openapp_paint::LocalPaintScope<'_>,
        ctx: &openapp_widgets::ChromeAnchor,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return;
        };
        self.0.borrow_mut().push((ctx.page, ctx.rect));
    }
    fn begin(
        &self,
        _req: &openapp_widgets::DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        false
    }
}

type CardSeen = Rc<
    RefCell<
        Vec<(
            usize,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )>,
    >,
>;
struct CardLog(CardSeen);
impl openapp_widgets::DocChromeLayer for CardLog {
    fn z(&self) -> openapp_widgets::ChromeZ {
        openapp_widgets::ChromeZ::Underlay
    }
    fn rect(
        &self,
        anchor: &openapp_widgets::ChromeAnchor,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        let openapp_widgets::ChromeAnchor::Page(page) = anchor else {
            return None;
        };
        Some(page.card_rect)
    }
    fn paint(
        &self,
        _: &mut openapp_paint::LocalPaintScope<'_>,
        anchor: &openapp_widgets::ChromeAnchor,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Page(page) = anchor else {
            return;
        };
        self.0
            .borrow_mut()
            .push((page.page_index, page.card_rect, page.content_rect));
    }
    fn begin(
        &self,
        _: &openapp_widgets::DocDragRequest,
        _: &openapp_widgets::ChromeAnchor,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> bool {
        false
    }
}
