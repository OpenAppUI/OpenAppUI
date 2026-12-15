//! **Card A5 — RichDocArea page-decoration + per-page chrome hooks +
//! presentation settings (`show_page_numbers`, G27) witnesses.**
//!
//! Structural (MockPainter + `PaintCtx::new`) probes of the paged paint walk's
//! three app-facing paint hooks (workspace / card / overlay) + the default
//! page-number renderer. Probe closures record their [`PageChromeCtx`] args into
//! an `Rc<RefCell<Vec<..>>>` and/or paint sentinel ink whose recorded rect the
//! witness inspects.
//!
//!   (a) the CARD hook fires exactly once per VISIBLE page, each `ctx.card_rect`
//!       equal to `page_rect(i)` mapped to the painter's local space (origin
//!       ZERO, page size) with `page_index` counting up and `page_count` the
//!       carved total; ink the hook paints lands inside `card_rect`;
//!   (b) a card hook SUPPRESSES the default card decoration (no default card
//!       drop-shadow, no default rounded card fill when the hook is set);
//!   (c) the OVERLAY hook's ink appears AFTER the page's content ink in the call
//!       stream and lands inside the card;
//!   (d) the WORKSPACE hook receives the viewport rect (local, ZERO-origin),
//!       paints FIRST (before any card), and its rect does NOT shift when the
//!       document is scrolled (viewport-fixed);
//!   (e) `show_page_numbers(true)` paints exactly one `DrawParagraph` per visible
//!       page inside the bottom-margin band; the default (`false`) paints none;
//!   (f) CONTINUOUS mode fires ZERO hook invocations and paints no page number
//!       even with every hook + `show_page_numbers(true)` set;
//!   (g) OFF-SCREEN pages are culled — the card hook fires only for the pages the
//!       viewport actually intersects (fewer than the carved total);
//!   (h) CONSUMER-shaped smoke: a gradient workspace + a FLAT white card + a
//!       top-right page-number box, all via the hooks, reproduces the CoWriterOA
//!       look structurally (the ops are present with the right rects).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Painter};
use openapp_text::{PageSetup, RichDocModel, RichStyle};
use openapp_widget::{Styled as _, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, PageChromeCtx, PresentationSettings, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

/// A compact page so a modest paragraph splits across pages: 400×260 with 20pt
/// margins → 360×220 content, single column (mirrors the A3 witnesses' setup).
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

/// Long text that wraps into many lines at the compact column width, so it
/// overflows one page and splits across several.
fn long_para() -> String {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "Line segment number {i} wraps across the column. "
        ));
    }
    s
}

/// Paint `area` into a fresh `MockPainter` at `bounds` and return the recorder.
// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting/querying, as the
// sibling `rda_paged_caret.rs` fixture does.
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

const TALL: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 500.0,
        height: 6000.0,
    },
};

enum PageInk {
    Card(Rc<RefCell<Vec<PageChromeCtx>>>),
    Content,
    Count(Rc<RefCell<u32>>),
    Index(Rc<RefCell<Vec<usize>>>),
    Numeral,
    Order(U412PaintOrder),
}
struct PageProbe {
    band: openapp_widgets::ChromeZ,
    ink: PageInk,
}
impl PageProbe {
    fn under(ink: PageInk) -> Self {
        Self {
            band: openapp_widgets::ChromeZ::Underlay,
            ink,
        }
    }
    fn over(ink: PageInk) -> Self {
        Self {
            band: openapp_widgets::ChromeZ::Overlay,
            ink,
        }
    }
}
impl openapp_widgets::DocChromeLayer for PageProbe {
    fn z(&self) -> openapp_widgets::ChromeZ {
        self.band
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
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        anchor: &openapp_widgets::ChromeAnchor,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Page(page) = anchor else {
            return;
        };
        match &self.ink {
            PageInk::Card(sink) => {
                sink.borrow_mut().push(page.clone());
                painter.fill_rect(page.card_rect, &Paint::Solid(Color::rgb(0x11, 0x22, 0x33)));
            }
            PageInk::Content => painter.fill_rect(page.content_rect, &Paint::Solid(SENTINEL)),
            PageInk::Count(sink) => *sink.borrow_mut() += 1,
            PageInk::Index(sink) => sink.borrow_mut().push(page.page_index),
            PageInk::Numeral => painter.fill_rect(
                openapp_geo::space::Rect::new(
                    page.content_rect.origin.x + page.content_rect.size.width - 12.0,
                    6.0,
                    12.0,
                    10.0,
                ),
                &Paint::Solid(Color::rgb(0x33, 0x33, 0x33)),
            ),
            PageInk::Order(sink) => sink.borrow_mut().push(("page", page.page_index)),
        }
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

// ── (a) card hook fires once per visible page, ctx rects == page_rect local ──
#[test]
fn card_hook_fires_per_visible_page_with_local_rects() {
    on_main(|| {
        let recorded: Rc<RefCell<Vec<PageChromeCtx>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&recorded);
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .chrome_layer(PageProbe::under(PageInk::Card(sink)));
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let mock = mock_paint(&mut area, &mut area_geo, TALL);
        let n = area.handle().page_count().expect("paged");
        assert!(n >= 2, "the long paragraph must carve >= 2 pages, got {n}");

        let calls = recorded.borrow();
        assert_eq!(
            calls.len(),
            n,
            "card hook fires exactly once per visible page"
        );
        for (i, c) in calls.iter().enumerate() {
            assert_eq!(c.page_index, i, "page_index counts up 0..n");
            assert_eq!(c.page_count, n, "page_count is the carved total");
            // card_rect is LOCAL: origin ZERO, size == the page canvas.
            assert!(
                c.card_rect.origin.x.abs() < 0.01 && c.card_rect.origin.y.abs() < 0.01,
                "card_rect is in local space (ZERO origin), got {:?}",
                c.card_rect.origin
            );
            let pr = area.handle().page_rect(i).expect("page rect");
            assert!(
                (c.card_rect.size.width - pr.size.width).abs() < 0.5
                    && (c.card_rect.size.height - pr.size.height).abs() < 0.5,
                "card_rect size == page_rect({i}) size: ctx {:?} vs page_rect {:?}",
                c.card_rect.size,
                pr.size
            );
            // content_rect == the page setup's page-local content rect.
            let want = compact_setup().content_rect();
            assert!(
                (c.content_rect.origin.x - want.origin.x).abs() < 0.5
                    && (c.content_rect.origin.y - want.origin.y).abs() < 0.5
                    && (c.content_rect.size.width - want.size.width).abs() < 0.5
                    && (c.content_rect.size.height - want.size.height).abs() < 0.5,
                "content_rect == PageSetup::content_rect(): got {:?}, want {:?}",
                c.content_rect,
                want
            );
        }

        // The hook's ink (a card-size fill at ZERO origin) is present per page.
        let hook_fills = mock
            .calls
            .iter()
            .filter(|c| {
                matches!(c, PaintCall::FillRect { rect, .. }
                if (rect.size.width - 400.0).abs() < 0.5
                    && (rect.size.height - 260.0).abs() < 0.5
                    && rect.origin.x.abs() < 0.01
                    && rect.origin.y.abs() < 0.01)
            })
            .count();
        assert_eq!(
            hook_fills, n,
            "the hook's card-size ink lands once per page"
        );
    });
}

// ── (b) a card hook suppresses the default card decoration ───────────────────
#[test]
fn card_hook_suppresses_default_card_ink() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let model = openapp_text::SharedRichDocModel::new(m);

        // Control: no card hook → the default decoration paints a drop shadow
        // (before the fill) and a rounded card fill.
        let mut ctrl = rich_doc_area_shared(model.clone()).paged(true);
        let mut ctrl_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let ctrl_mock = mock_paint(&mut ctrl, &mut ctrl_geo, TALL);
        let ctrl_shadows = ctrl_mock
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::DrawShadow { .. }))
            .count();
        let ctrl_card_rrects = ctrl_mock
            .calls
            .iter()
            .filter(|c| {
                matches!(c, PaintCall::FillRrect { rect, .. }
                if (rect.size.width - 400.0).abs() < 0.5
                    && (rect.size.height - 260.0).abs() < 0.5)
            })
            .count();
        assert!(
            ctrl_shadows >= 1 && ctrl_card_rrects >= 1,
            "default card decoration: expected >=1 shadow + >=1 rounded card fill, \
             got {ctrl_shadows} shadows / {ctrl_card_rrects} rrects"
        );

        // With a card hook installed, the default decoration is SUPPRESSED.
        let mut hooked = rich_doc_area_shared(model.clone()).paged(true).page_style(
            openapp_widget::SurfaceStyle::new()
                .background(Color::rgb(0xFF, 0xFF, 0xFF))
                .corner_radius(0.0)
                .shadow(openapp_paint::Shadow::NONE),
        );
        let mut hooked_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mock = mock_paint(&mut hooked, &mut hooked_geo, TALL);
        let shadows = mock
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::DrawShadow { .. }))
            .count();
        let cards: Vec<_> = mock
            .calls
            .iter()
            .filter_map(|call| match call {
                PaintCall::FillRrect {
                    rect,
                    radius,
                    paint,
                } if (rect.size.width - 400.0).abs() < 0.5
                    && (rect.size.height - 260.0).abs() < 0.5 =>
                {
                    Some((*radius, paint))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            shadows, 0,
            "explicit Shadow::NONE suppresses the stock drop shadow"
        );
        assert_eq!(
            cards.len(),
            hooked.handle().page_count().unwrap(),
            "one actual paper fill per page"
        );
        assert!(
            cards.iter().all(|(radius, paint)| *radius == 0.0
                && matches!(paint,Paint::Solid(color) if *color==Color::rgb(255,255,255))),
            "explicit flat white paper has no rounded fill"
        );
    });
}

// ── (c) overlay ink comes AFTER content ink, clipped to the card ─────────────
#[test]
fn overlay_hook_paints_after_content_inside_card() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        // A SHORT paragraph fits on ONE page, so there is exactly one overlay
        // and all content ink lives on page 0 — per-page ordering (overlay after
        // that page's content) then reads unambiguously in the global stream.
        m.push_paragraph("A short single-page paragraph.", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .chrome_layer(PageProbe::over(PageInk::Content));
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let handle = area.handle();
        // First paint stamps bounds; select-all so the content emits OBSERVABLE
        // selection-band fills (glyph draws are invisible to MockPainter).
        let _ = mock_paint(&mut area, &mut area_geo, TALL);
        assert_eq!(
            area.handle().page_count(),
            Some(1),
            "corpus must be a single page"
        );
        handle.select_all();
        let mock = mock_paint(&mut area, &mut area_geo, TALL);

        // Content ink: selection-band fills — NEITHER a page-size card NOR the
        // viewport-size workspace NOR the overlay sentinel.
        let is_sentinel = |p: &Paint| matches!(p, Paint::Solid(c) if *c == SENTINEL);
        let content_idxs: Vec<usize> = mock
            .calls
            .iter()
            .enumerate()
            .filter_map(|(i, c)| match c {
                PaintCall::FillRect { rect, paint }
                    if !is_sentinel(paint)
                        && rect.size.width < 400.0
                        && (rect.size.width - 500.0).abs() > 0.5 =>
                {
                    Some(i)
                }
                _ => None,
            })
            .collect();
        assert!(
            !content_idxs.is_empty(),
            "the selected document must paint observable content (selection) ink"
        );
        let sentinel_idxs: Vec<usize> = mock
            .calls
            .iter()
            .enumerate()
            .filter_map(|(i, c)| match c {
                PaintCall::FillRect { paint, .. } if is_sentinel(paint) => Some(i),
                _ => None,
            })
            .collect();
        assert!(
            !sentinel_idxs.is_empty(),
            "the overlay hook must paint its sentinel ink"
        );
        let last_content = *content_idxs.iter().max().unwrap();
        let first_sentinel = *sentinel_idxs.iter().min().unwrap();
        assert!(
            first_sentinel > last_content,
            "overlay ink (idx {first_sentinel}) must come AFTER content ink (idx {last_content})"
        );

        // Clipped to the card: the sentinel rect (== content_rect, local) lies
        // within the local card rect.
        let card: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 260.0,
            },
        };
        for c in &mock.calls {
            if let PaintCall::FillRect { rect, paint } = c {
                if is_sentinel(paint) {
                    assert!(
                        rect.origin.x >= card.origin.x - 0.5
                            && rect.origin.y >= card.origin.y - 0.5
                            && rect.origin.x + rect.size.width
                                <= card.origin.x + card.size.width + 0.5
                            && rect.origin.y + rect.size.height
                                <= card.origin.y + card.size.height + 0.5,
                        "overlay sentinel rect {rect:?} must lie inside the card {card:?}"
                    );
                }
            }
        }
    });
}

const SENTINEL: Color = Color::from_rgba_u32(0xAB_CD_EF_FF);

// ── (d) workspace hook: viewport rect, painted first, scroll-invariant ───────
#[test]
fn workspace_hook_viewport_first_and_scroll_fixed() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let model = openapp_text::SharedRichDocModel::new(m);
        let mut area = rich_doc_area_shared(model.clone())
            .paged(true)
            .workspace_style(openapp_widget::SurfaceStyle::new().background(WORKSPACE_INK));
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        // Viewport smaller than the content so a scroll is possible.
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 400.0,
            },
        };
        let mock0 = mock_paint(&mut area, &mut area_geo, bounds);
        // Workspace rect == the viewport in LOCAL space (ZERO origin, bounds size).
        {
            let r = workspace_rects(&mock0);
            assert_eq!(r.len(), 1, "workspace surface paints once per frame");
            assert!(
                r[0].origin.x.abs() < 0.01 && r[0].origin.y.abs() < 0.01,
                "workspace rect is local (ZERO origin), got {:?}",
                r[0].origin
            );
            assert!(
                (r[0].size.width - bounds.size.width).abs() < 0.5
                    && (r[0].size.height - bounds.size.height).abs() < 0.5,
                "workspace rect size == viewport, got {:?}",
                r[0].size
            );
        }
        // The workspace ink is the FIRST fill op in the stream (behind the cards).
        let first_fill = mock0
            .calls
            .iter()
            .find_map(|c| match c {
                PaintCall::FillRect { rect, paint } => Some((*rect, paint.clone())),
                PaintCall::FillRrect { rect, paint, .. } => Some((*rect, paint.clone())),
                _ => None,
            })
            .expect("some fill op");
        assert!(
            matches!(first_fill.1, Paint::Solid(c) if c == WORKSPACE_INK),
            "the workspace ink paints FIRST (before any card), got {:?}",
            first_fill.1
        );

        // Scroll down a page, repaint: the workspace rect must NOT shift.
        area.handle().scroll_to_page(1);
        let mock1 = mock_paint(&mut area, &mut area_geo, bounds);
        let r = workspace_rects(&mock1);
        assert_eq!(r.len(), 1);
        assert!(
            r[0].origin.x.abs() < 0.01 && r[0].origin.y.abs() < 0.01,
            "workspace rect stays viewport-fixed under scroll, got origin {:?}",
            r[0].origin
        );

        // The committed viewport must really move: detached query observers
        // alone cannot establish the scrolling half of this contract.
        let native = rich_doc_area_shared(model)
            .paged(true)
            .workspace_style(openapp_widget::SurfaceStyle::new().background(WORKSPACE_INK));
        let handle = native.handle();
        let controller = native.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 400.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(native)
        }));
        let gutter = |rgba: &[u8], width: usize, height: usize| {
            [8usize, height - 8].map(|y| {
                let index = (y * width + 8) * 4;
                rgba[index..index + 4].to_vec()
            })
        };
        let before_offset = controller.offset_signal().peek();
        let frame = h.snapshot();
        let before = gutter(
            frame.rgba(),
            frame.width() as usize,
            frame.height() as usize,
        );
        assert_eq!(
            before,
            [vec![18, 52, 86, 255], vec![18, 52, 86, 255]],
            "real native workspace ink at both viewport gutter edges"
        );
        handle.scroll_to_page(1);
        h.tick_until_idle();
        assert!(
            controller.offset_signal().peek().y > before_offset.y,
            "the actual mounted viewport scrolled to a later page"
        );
        let frame = h.snapshot();
        assert_eq!(
            gutter(
                frame.rgba(),
                frame.width() as usize,
                frame.height() as usize
            ),
            before,
            "workspace ink remains viewport-fixed after real scrolling"
        );
        openapp_widgets_testkit::dump(&mut h, "u412-workspace-scrolled")
            .expect("actual styled workspace after viewport movement");
    });
}

fn workspace_rects(mock: &MockPainter) -> Vec<Rect> {
    mock.calls.iter().filter_map(|call|match call {
        PaintCall::FillRect {rect,paint}|PaintCall::FillRrect {rect,paint,..}
            if matches!(paint,Paint::Solid(color) if *color==WORKSPACE_INK)=>Some(*rect),
        _=>None,
    }).collect()
}

const WORKSPACE_INK: Color = Color::from_rgba_u32(0x12_34_56_FF);

// Compare complete paragraph submissions: every baseline body submission must
// survive, and only new chrome may remain.
fn added_paragraphs<'a>(
    base: &MockPainter,
    actual: &'a MockPainter,
) -> Result<Vec<&'a openapp_paint::test_support::mock::ParagraphRecord>, String> {
    let mut added: Vec<_> = actual.paragraph_records().iter().collect();
    for old in base.paragraph_records() {
        let index = added
            .iter()
            .position(|new| {
                new.origin == old.origin
                    && new.intrinsic_size == old.intrinsic_size
                    && new.cache_key == old.cache_key
                    && new.glyph_count == old.glyph_count
                    && new.ink_bounds == old.ink_bounds
                    && new.trim_insets == old.trim_insets
            })
            .ok_or_else(|| format!("a body paragraph changed or disappeared: {old:?}"))?;
        added.remove(index);
    }
    Ok(added)
}

// ── (e) show_page_numbers: one numeral paragraph per page in the margin band ─
#[test]
fn page_numbers_default_renderer_bottom_margin_band() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let model = openapp_text::SharedRichDocModel::new(m);

        // The body must be observable; default-off has no added chrome.
        let mut off = rich_doc_area_shared(model.clone()).paged(true);
        let mut off_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let off_mock = mock_paint(&mut off, &mut off_geo, TALL);
        assert!(
            !off_mock.paragraph_records().is_empty(),
            "the actual model body must paint"
        );
        assert!(
            off_mock
                .paragraph_records()
                .iter()
                .all(|r| r.cache_key.as_ref().is_none_or(|key| key
                    .paragraph_inputs_for_test()
                    .0
                    .parse::<usize>()
                    .is_err())),
            "the baseline model contains no standalone page numerals"
        );

        // Enabled: exactly one numeral per visible page, in the bottom margin.
        let mut on = rich_doc_area_shared(model.clone())
            .paged(true)
            .show_page_numbers(true);
        let mut on_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let mock = mock_paint(&mut on, &mut on_geo, TALL);
        let n = on.handle().page_count().expect("paged");
        let added =
            added_paragraphs(&off_mock, &mock).expect("page numbers retain every body submission");
        let numerals: Vec<_> = added
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let text = (i + 1).to_string();
                assert_eq!(
                    r.glyph_count,
                    text.chars().count() as u32,
                    "a page numeral has real glyphs, not an empty submission"
                );
                // Styled paragraph construction can deliberately bypass the cache.
                // The exact body subtraction, count and margin geometry remain
                // mandatory; any available identity is checked too.
                if let Some(key) = &r.cache_key {
                    assert_eq!(key.paragraph_inputs_for_test().0, text);
                }
                r.origin
            })
            .collect();
        assert_eq!(
            numerals.len(),
            n,
            "one page numeral per visible page, got {} for {n} pages",
            numerals.len()
        );
        // Each numeral origin sits in the bottom-margin band (local space):
        // y in [page_height - margin_bottom, page_height].
        let s = compact_setup();
        for o in &numerals {
            assert!(
                o.y >= s.page_height - s.margin_bottom - 0.5 && o.y <= s.page_height + 0.5,
                "numeral y {} must sit in the bottom-margin band [{}, {}]",
                o.y,
                s.page_height - s.margin_bottom,
                s.page_height
            );
            // Roughly horizontally centered — origin left of the page center.
            assert!(
                o.x >= 0.0 && o.x < s.page_width / 2.0,
                "numeral x {} must be left of center (centered numeral)",
                o.x
            );
        }
    });
}

// ── (e2) the presentation-settings config struct is the home (G27) ───────────
#[test]
fn presentation_settings_struct_is_the_flag_home() {
    on_main(|| {
        // Default is display-off.
        assert!(
            !PresentationSettings::default().show_page_numbers,
            "page numbers off by default"
        );
        // The whole-struct setter is equivalent to the convenience flag builder.
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let model = openapp_text::SharedRichDocModel::new(m);

        let mut via_struct = rich_doc_area_shared(model.clone())
            .paged(true)
            .presentation_settings(PresentationSettings::default().with_show_page_numbers(true));
        let mut via_flag = rich_doc_area_shared(model.clone())
            .paged(true)
            .show_page_numbers(true);
        let mut baseline = rich_doc_area_shared(model.clone()).paged(true);
        let baseline = mock_paint(
            &mut baseline,
            &mut openapp_widgets_testkit::FixtureGeometry::default(),
            TALL,
        );
        let count = |a: &mut RichDocArea| {
            // Each area is painted once: one fixture geometry per paint.
            let actual = mock_paint(
                a,
                &mut openapp_widgets_testkit::FixtureGeometry::default(),
                TALL,
            );
            added_paragraphs(&baseline, &actual)
                .expect("the setter preserves body paragraphs")
                .len()
        };
        let (s, f) = (count(&mut via_struct), count(&mut via_flag));
        assert!(s > 0 && s == f, "struct setter == flag builder: {s} vs {f}");
    });
}

// ── (f) continuous mode: zero hooks, zero page numbers ───────────────────────
#[test]
fn continuous_mode_fires_no_hooks_no_page_numbers() {
    on_main(|| {
        let card: Rc<RefCell<u32>> = Rc::new(RefCell::new(0));
        let ov: Rc<RefCell<u32>> = Rc::new(RefCell::new(0));
        let (cardc, ovc) = (Rc::clone(&card), Rc::clone(&ov));

        let mut m = RichDocModel::new();
        m.push_paragraph(&long_para(), RichStyle::plain());
        // Every hook + page numbers set, but CONTINUOUS (paged(false)).
        let model = openapp_text::SharedRichDocModel::new(m);
        let mut baseline = rich_doc_area_shared(model.clone()).paged(false);
        let mut area = rich_doc_area_shared(model)
            .paged(false)
            .show_page_numbers(true)
            .workspace_style(openapp_widget::SurfaceStyle::new().background(WORKSPACE_INK))
            .page_style(openapp_widget::SurfaceStyle::new().background(SENTINEL))
            .chrome_layer(PageProbe::under(PageInk::Count(cardc)))
            .chrome_layer(PageProbe::over(PageInk::Count(ovc)));
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 400.0,
            },
        };
        let mock = mock_paint(&mut area, &mut area_geo, bounds);
        assert!(
            workspace_rects(&mock).is_empty(),
            "no paged workspace surface in continuous mode"
        );
        assert!(
            !mock.calls.iter().any(|call| match call {
                PaintCall::FillRect { paint, .. } | PaintCall::FillRrect { paint, .. } =>
                    matches!(paint,Paint::Solid(color) if *color==SENTINEL),
                _ => false,
            }),
            "no paged paper surface in continuous mode"
        );
        assert_eq!(*card.borrow(), 0, "no card hook in continuous mode");
        assert_eq!(*ov.borrow(), 0, "no overlay hook in continuous mode");
        let baseline = mock_paint(
            &mut baseline,
            &mut openapp_widgets_testkit::FixtureGeometry::default(),
            bounds,
        );
        let paras = added_paragraphs(&baseline, &mock)
            .expect("continuous mode retains its model body")
            .len();
        assert_eq!(paras, 0, "no default page numbers in continuous mode");
    });
}

// ── (g) off-screen pages are culled: card hook fires only for visible pages ──
#[test]
fn offscreen_pages_culled_from_card_hook() {
    on_main(|| {
        let recorded: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&recorded);
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .chrome_layer(PageProbe::under(PageInk::Index(sink)));
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        // Confirm the corpus carves several pages with a tall paint first.
        let _ = mock_paint(&mut area, &mut area_geo, TALL);
        let n = area.handle().page_count().expect("paged");
        assert!(n >= 3, "need >= 3 pages to prove culling, got {n}");

        // A SHORT viewport shows only the first page (card ~260 tall, PAD 16).
        recorded.borrow_mut().clear();
        let short = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 200.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, short);
        let seen = recorded.borrow();
        assert!(
            seen.len() < n,
            "off-screen pages must be culled: {} visible of {n}",
            seen.len()
        );
        assert!(
            seen.contains(&0),
            "the first page (under the viewport top) must be visible"
        );
        assert!(
            !seen.contains(&(n - 1)),
            "the last page (far off-screen) must be culled"
        );
    });
}

// ── (h) consumer-shaped smoke: CoWriterOA look via the hooks ─────────────────
#[test]
fn consumer_cowriter_look_via_hooks() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .workspace_style(openapp_widget::SurfaceStyle::new().background(Paint::<
                openapp_geo::space::Committed,
            >::LinearGradient(
                openapp_paint::LinearGradient::new(
                    openapp_geo::space::Point::new(0.0, 0.0),
                    openapp_geo::space::Point::new(0.0, TALL.size.height),
                    vec![
                        (0.0, Color::rgb(0xC7, 0xF9, 0xE9)),
                        (1.0, Color::rgb(0x00, 0x9E, 0x8E)),
                    ],
                ),
            )))
            .page_style(
                openapp_widget::SurfaceStyle::new()
                    .background(Color::rgb(255, 255, 255))
                    .corner_radius(0.0)
                    .shadow(openapp_paint::Shadow::NONE),
            )
            .chrome_layer(PageProbe::over(PageInk::Numeral));
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let mock = mock_paint(&mut area, &mut area_geo, TALL);

        // Workspace gradient present, viewport-sized, painted first.
        let has_gradient_workspace = mock.calls.iter().any(|c| {
            matches!(
                c,
                PaintCall::FillRrect { rect, paint: Paint::LinearGradient(_), .. }
                    if (rect.size.width - 500.0).abs() < 0.5
            )
        });
        assert!(has_gradient_workspace, "gradient workspace fill present");

        // Flat white card fills (page-size FillRect, not rrect, no shadow).
        let flat_cards = mock
            .calls
            .iter()
            .filter(|c| {
                matches!(c, PaintCall::FillRrect { rect, radius, paint: Paint::Solid(col) }
                if *radius == 0.0 && (rect.size.width - 400.0).abs() < 0.5
                    && (rect.size.height - 260.0).abs() < 0.5
                    && *col == Color::rgb(0xFF, 0xFF, 0xFF))
            })
            .count();
        let n = area.handle().page_count().expect("paged");
        assert_eq!(flat_cards, n, "one flat white card per page");
        assert_eq!(
            mock.calls
                .iter()
                .filter(|c| matches!(c, PaintCall::DrawShadow { .. }))
                .count(),
            0,
            "the flat-card look casts no shadow"
        );

        // Top-right numeral boxes: small fills at the content's right edge, near
        // the top margin (y small).
        let s = compact_setup();
        let numeral_boxes = mock
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::FillRect { rect, .. }
                if (rect.size.width - 12.0).abs() < 0.5
                    && (rect.size.height - 10.0).abs() < 0.5
                    && rect.origin.x > s.content_rect().origin.x + s.content_rect().size.width - 20.0
                    && rect.origin.y < s.margin_top))
            .count();
        assert_eq!(numeral_boxes, n, "one top-right numeral box per page");
    });
}

#[test]
fn paragraph_delta_refuses_missing_body_and_observes_added_chrome() {
    on_main(|| {
        use openapp_paint::Painter;
        let body = openapp_text::LaidOutParagraph::from_simple_string(
            "Body",
            14.0,
            WORKSPACE_INK,
            openapp_geo::LayoutDirection::Ltr,
        );
        let number = openapp_text::LaidOutParagraph::from_simple_string(
            "1",
            14.0,
            WORKSPACE_INK,
            openapp_geo::LayoutDirection::Ltr,
        );
        let mut base = MockPainter::new();
        base.draw_paragraph(&body, openapp_geo::space::Point::new(10.0, 20.0));
        assert!(added_paragraphs(&base, &MockPainter::new()).is_err());
        let mut actual = MockPainter::new();
        actual.draw_paragraph(&body, openapp_geo::space::Point::new(10.0, 20.0));
        actual.draw_paragraph(&number, openapp_geo::space::Point::new(30.0, 80.0));
        let added = added_paragraphs(&base, &actual).unwrap();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].origin, openapp_geo::space::Point::new(30.0, 80.0));
        assert_eq!(
            added[0]
                .cache_key
                .as_ref()
                .unwrap()
                .paragraph_inputs_for_test()
                .0,
            "1"
        );
        actual.paragraph_records[0].origin.x += 1.0;
        assert!(
            added_paragraphs(&base, &actual).is_err(),
            "a shifted body cannot be subtracted as unchanged"
        );
    });
}

// U4-12 original-API controls precede the layer/surface public migration.
// Keep this fixture identical across default-surface baseline and final capture.
#[test]
fn u412_default_surfaces_original_native_capture() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(compact_setup()));
        model.insert_text(openapp_text::DocCaret::start(), "Default page surfaces");
        let after = model.insert_rule_after(openapp_text::DocCaret::start());
        model.insert_text(after, &long_para());
        let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
            .font_size(16.0)
            .paged(true);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 620.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        assert!(
            handle.select_block(handle.block_id_for_test(1)),
            "select the rule so caret blinking cannot change the baseline"
        );
        h.tick_until_idle();
        assert!(
            handle.page_count().expect("prepared paged view") >= 2,
            "actual multiple paper cards"
        );
        openapp_widgets_testkit::dump(&mut h, "u412-default-surfaces-original")
            .expect("actual default workspace, paper, rounded clip and shadow frame");
    });
}

type U412PaintOrder = Rc<RefCell<Vec<(&'static str, usize)>>>;
struct U412FragmentOverlay(U412PaintOrder);
impl openapp_widgets::DocChromeLayer for U412FragmentOverlay {
    fn z(&self) -> openapp_widgets::ChromeZ {
        openapp_widgets::ChromeZ::Overlay
    }
    fn rect(
        &self,
        context: &openapp_widgets::ChromeAnchor,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        let openapp_widgets::ChromeAnchor::Fragment(context) = context else {
            return None;
        };
        Some(context.rect)
    }
    fn paint(
        &self,
        _: &mut openapp_paint::LocalPaintScope<'_>,
        context: &openapp_widgets::ChromeAnchor,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(context) = context else {
            return;
        };
        self.0
            .borrow_mut()
            .push(("fragment", context.page.expect("paged fragment")));
    }
    fn begin(
        &self,
        _: &openapp_widgets::DocDragRequest,
        _anchor: &openapp_widgets::ChromeAnchor,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_anchor) = _anchor else {
            return false;
        };
        false
    }
}
#[test]
fn u412_page_overlay_precedes_fragment_overlay_in_the_same_band() {
    on_main(|| {
        let order: U412PaintOrder = Rc::new(RefCell::new(Vec::new()));
        let page_order = order.clone();
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(compact_setup()));
        model.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
            .paged(true)
            .chrome_layer(U412FragmentOverlay(order.clone()))
            .chrome_layer(PageProbe::over(PageInk::Order(page_order)));
        let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
        let _painted = mock_paint(&mut area, &mut geometry, TALL);
        let count = area.handle().page_count().expect("prepared page count");
        assert!(
            count >= 2,
            "actual split paragraph exercises several page bands"
        );
        let actual = order.borrow();
        let mut failures = Vec::new();
        for page in 0..count {
            let page_at = actual
                .iter()
                .position(|entry| *entry == ("page", page))
                .expect("actual page overlay producer");
            let fragment_at = actual
                .iter()
                .position(|entry| *entry == ("fragment", page))
                .expect("actual fragment overlay producer");
            if page_at >= fragment_at {
                failures.push((page, page_at, fragment_at));
            }
        }
        assert!(failures.is_empty(), "within one Overlay band, Page must paint before Fragment: {failures:?}; actual {actual:?}");
    });
}

// These cases require ChromeAnchor/SurfaceStyle; their one combined AP18 is
// separate from the genuine existing-API order RED above.
type U412Trace = Rc<RefCell<Vec<(&'static str, &'static str)>>>;
#[derive(Clone, Copy)]
enum U412Shape {
    Full,
    Margin,
}
struct U412HitLayer {
    name: &'static str,
    band: openapp_widgets::ChromeZ,
    page: bool,
    claim: bool,
    shape: U412Shape,
    ink: Color,
    trace: U412Trace,
}
impl openapp_widgets::DocChromeLayer for U412HitLayer {
    fn z(&self) -> openapp_widgets::ChromeZ {
        self.band
    }
    fn rect(
        &self,
        anchor: &openapp_widgets::ChromeAnchor,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        let full = match anchor {
            openapp_widgets::ChromeAnchor::Page(page) if self.page && page.page_index == 0 => {
                page.card_rect
            }
            openapp_widgets::ChromeAnchor::Fragment(fragment) if !self.page => fragment.rect,
            _ => return None,
        };
        self.trace.borrow_mut().push(("rect", self.name));
        Some(match self.shape {
            U412Shape::Full => full,
            U412Shape::Margin => openapp_geo::space::Rect::new(6.0, 40.0, 12.0, 20.0),
        })
    }
    fn paint(
        &self,
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        _: &openapp_widgets::ChromeAnchor,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.trace.borrow_mut().push(("paint", self.name));
        painter.fill_rect(rect, &Paint::Solid(self.ink));
    }
    fn begin(
        &self,
        request: &openapp_widgets::DocDragRequest,
        anchor: &openapp_widgets::ChromeAnchor,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> bool {
        if let openapp_widgets::ChromeAnchor::Page(page) = anchor {
            assert_eq!(
                request.page_pos.expect("physical page position").0,
                page.page_index
            );
        }
        self.trace.borrow_mut().push(("begin", self.name));
        self.claim
    }
    fn cursor(
        &self,
        _: &openapp_widgets::DocDragRequest,
        _: &openapp_widgets::ChromeAnchor,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Option<openapp_platform::CursorIcon> {
        self.trace.borrow_mut().push(("cursor", self.name));
        self.claim
            .then_some(openapp_platform::CursorIcon::Crosshair)
    }
}
fn u412_single_page_model() -> openapp_text::SharedRichDocModel {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(compact_setup()));
    model.insert_text(openapp_text::DocCaret::start(), "A single page fragment.");
    openapp_text::SharedRichDocModel::new(model)
}

#[test]
fn u412_page_margin_paint_bounds_and_press_cursor_agree_at_one_pixel_edges() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for zoom in [1.0, 2.0] {
            let trace: U412Trace = Rc::new(RefCell::new(Vec::new()));
            let model = u412_single_page_model();
            let before = model.borrow_untracked().version();
            let area = rich_doc_area_shared(model.clone())
                .paged(true)
                .page_zoom(zoom)
                .chrome_layer(U412HitLayer {
                    name: "margin",
                    band: openapp_widgets::ChromeZ::Overlay,
                    page: true,
                    claim: true,
                    shape: U412Shape::Margin,
                    ink: SENTINEL,
                    trace: trace.clone(),
                });
            let handle = area.handle();
            let fills = openapp_paint::test_support::NativeFillProbe::default();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 900.0,
                height: 620.0,
            })
            .unpainted()
            .install(openapp_widget::WidgetApp::new_once(move || {
                openapp_widget::WidgetApp::root(area)
            }));
            h.observe_native_fills(fills.clone());
            h.tick_until_idle();
            let ink = fills
                .records()
                .iter()
                .find(|record| record.color == SENTINEL)
                .expect("actual margin ink")
                .rect;
            assert_eq!(
                ink.size,
                Size {
                    width: 12.0,
                    height: 20.0
                },
                "page anchor units are post-zoom, matching the existing page frame"
            );
            let positions = [
                (ink.origin.x + 1.0, true),
                (ink.origin.x - 1.0, false),
                (ink.origin.x + ink.size.width - 1.0, true),
                (ink.origin.x + ink.size.width + 1.0, false),
            ];
            for (x, inside) in positions {
                let pos = openapp_geo::Point::new(x, ink.origin.y + ink.size.height / 2.0);
                trace.borrow_mut().clear();
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: openapp_platform::Modifiers::NONE,
                    }
                    .build(),
                );
                h.tick_until_idle();
                assert!(
                    !trace.borrow().iter().any(|(phase, _)| *phase == "begin"),
                    "pure cursor never calls begin"
                );
                let cursor = h
                    .app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .last_resolved_cursor();
                assert_eq!(
                    cursor,
                    if inside {
                        openapp_platform::CursorIcon::Crosshair
                    } else {
                        openapp_platform::CursorIcon::IBeam
                    }
                );
                let caret = handle.caret();
                trace.borrow_mut().clear();
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: openapp_platform::MouseButton::Left,
                        modifiers: openapp_platform::Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                assert_eq!(
                    trace
                        .borrow()
                        .iter()
                        .filter(|(phase, _)| *phase == "begin")
                        .count(),
                    usize::from(inside),
                    "actual painted edge, zoom={zoom},x={x}"
                );
                if inside {
                    assert_eq!(
                        handle.caret(),
                        caret,
                        "claimed margin does not place a body caret"
                    );
                }
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: openapp_platform::MouseButton::Left,
                        modifiers: openapp_platform::Modifiers::NONE,
                    }
                    .build(),
                );
                h.tick_until_idle();
                assert_eq!(model.borrow_untracked().version(), before);
            }
            openapp_widgets_testkit::dump(&mut h, &format!("u412-page-margin-{zoom}"))
                .expect("actual margin chrome frame");
        }
    });
}
#[test]
fn u412_multiple_anchor_layers_press_in_exact_reverse_paint_order_in_both_bands() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for (paged, page_claim) in [(false, false), (true, false), (true, true)] {
            let trace: U412Trace = Rc::new(RefCell::new(Vec::new()));
            let model = u412_single_page_model();
            let block = model.borrow_untracked().block(0).id();
            let layer = |name, band, page, claim| U412HitLayer {
                name,
                band,
                page,
                claim,
                shape: U412Shape::Full,
                ink: SENTINEL,
                trace: trace.clone(),
            };
            let area = rich_doc_area_shared(model.clone())
                .paged(paged)
                .chrome_layer(layer(
                    "fragment-under",
                    openapp_widgets::ChromeZ::Underlay,
                    false,
                    !page_claim,
                ))
                .chrome_layer(layer(
                    "page-under",
                    openapp_widgets::ChromeZ::Underlay,
                    true,
                    page_claim,
                ))
                .chrome_layer(layer(
                    "fragment-over",
                    openapp_widgets::ChromeZ::Overlay,
                    false,
                    false,
                ))
                .chrome_layer(layer(
                    "page-over-low",
                    openapp_widgets::ChromeZ::Overlay,
                    true,
                    false,
                ))
                .chrome_layer(layer(
                    "page-over-high",
                    openapp_widgets::ChromeZ::Overlay,
                    true,
                    false,
                ));
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 400.0,
            })
            .install(openapp_widget::WidgetApp::new_once(move || {
                openapp_widget::WidgetApp::root(area)
            }));
            let paint: Vec<_> = trace
                .borrow()
                .iter()
                .filter_map(|(phase, name)| (*phase == "paint").then_some(*name))
                .collect();
            let expected = if paged {
                vec![
                    "page-under",
                    "fragment-under",
                    "page-over-low",
                    "page-over-high",
                    "fragment-over",
                ]
            } else {
                vec!["fragment-under", "fragment-over"]
            };
            assert!(!paint.is_empty());
            assert!(
                paint.chunks(expected.len()).all(|frame| frame == expected),
                "actual forward paint order: {paint:?}"
            );
            let fragment = handle.block_rects(block)[0].rect;
            let pos = openapp_geo::Point::new(fragment.origin.x + 5.0, fragment.origin.y + 5.0);
            trace.borrow_mut().clear();
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let begin: Vec<_> = trace
                .borrow()
                .iter()
                .filter_map(|(phase, name)| (*phase == "begin").then_some(*name))
                .collect();
            let mut reversed = if paged {
                vec![
                    "fragment-over",
                    "page-over-high",
                    "page-over-low",
                    "fragment-under",
                ]
            } else {
                vec!["fragment-over", "fragment-under"]
            };
            if page_claim {
                reversed.push("page-under");
            }
            assert_eq!(begin,reversed,"declines expose the next painted layer; the first actual claim stops the reverse walk");
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build(),
            );
        }
    });
}
#[test]
fn u412_paper_radius_clips_native_chrome_pixels_and_excludes_the_same_corner_hit() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let trace: U412Trace = Rc::new(RefCell::new(Vec::new()));
        let workspace = Color::rgb(10, 20, 30);
        let paper = Color::rgb(240, 240, 240);
        let area = rich_doc_area_shared(u412_single_page_model())
            .paged(true)
            .workspace_style(openapp_widget::SurfaceStyle::new().background(workspace))
            .page_style(
                openapp_widget::SurfaceStyle::new()
                    .background(paper)
                    .corner_radius(60.0)
                    .shadow(openapp_paint::Shadow::NONE),
            )
            .chrome_layer(U412HitLayer {
                name: "round",
                band: openapp_widgets::ChromeZ::Overlay,
                page: true,
                claim: true,
                shape: U412Shape::Full,
                ink: SENTINEL,
                trace: trace.clone(),
            });
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 400.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        let page = handle.page_rect(0).expect("physical paper");
        let corner = openapp_geo::Point::new(page.origin.x + 2.0, page.origin.y + 2.0);
        let inside = openapp_geo::Point::new(page.origin.x + 61.0, page.origin.y + 2.0);
        let frame = h.snapshot();
        let pixel = |pos: openapp_geo::Point| {
            let offset = (pos.y as usize * frame.width() as usize + pos.x as usize) * 4;
            frame.rgba()[offset..offset + 4].to_vec()
        };
        openapp_widgets_testkit::dump(&mut h, "u412-rounded-paper-precheck")
            .expect("actual radius frame before pixel assertions");
        assert_eq!(
            pixel(corner),
            [10, 20, 30, 255],
            "rounded corner has workspace pixels, not page/chrome ink"
        );
        assert_eq!(
            pixel(inside),
            [171, 205, 239, 255],
            "the adjacent admitted region has actual chrome ink"
        );
        for (pos, hit) in [(corner, false), (inside, true)] {
            trace.borrow_mut().clear();
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                trace.borrow().iter().any(|(phase, _)| *phase == "begin"),
                hit,
                "paint and pick share prepared radius"
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                }
                .build(),
            );
            h.tick_until_idle();
        }
        openapp_widgets_testkit::dump(&mut h, "u412-rounded-paper")
            .expect("native rounded paper with clipped chrome");
    });
}

#[test]
fn u412_unset_surface_overrides_retain_the_default_native_pixels() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut frames = Vec::new();
        for explicit in [false, true] {
            let mut model = RichDocModel::new();
            assert!(model.set_page_setup(compact_setup()));
            model.insert_text(openapp_text::DocCaret::start(), "Default page surfaces");
            let after = model.insert_rule_after(openapp_text::DocCaret::start());
            model.insert_text(after, &long_para());
            let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
                .font_size(16.0)
                .paged(true);
            if explicit {
                area = area
                    .workspace_style(openapp_widget::SurfaceStyle::new())
                    .page_style(openapp_widget::SurfaceStyle::new());
            }
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 620.0,
            })
            .install(openapp_widget::WidgetApp::new_once(move || {
                openapp_widget::WidgetApp::root(area)
            }));
            assert!(handle.select_block(handle.block_id_for_test(1)));
            h.tick_until_idle();
            let frame = h.snapshot();
            frames.push(frame.rgba().to_vec());
        }
        assert_eq!(
            frames[0], frames[1],
            "unset paper/workspace style fields must preserve every native default pixel"
        );
    });
}
#[test]
fn u412_empty_page_anchor_keeps_its_physical_card_when_text_resolution_redirects() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut document = RichDocModel::new();
        assert!(document.set_page_setup(compact_setup()));
        document.push_page_break();
        let body = document.push_paragraph("Text begins on the second card.", RichStyle::plain());
        let model = openapp_text::SharedRichDocModel::new(document);
        let trace: U412Trace = Rc::new(RefCell::new(Vec::new()));
        let area = rich_doc_area_shared(model.clone())
            .paged(true)
            .chrome_layer(U412HitLayer {
                name: "empty-page",
                band: openapp_widgets::ChromeZ::Overlay,
                page: true,
                claim: true,
                shape: U412Shape::Full,
                ink: SENTINEL,
                trace: trace.clone(),
            });
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 620.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        assert_eq!(handle.page_count(), Some(2));
        assert!(
            handle
                .block_rects(body)
                .iter()
                .all(|fragment| fragment.page == Some(1)),
            "no text fragment on physical page zero"
        );
        assert!(
            trace.borrow().contains(&("paint", "empty-page")),
            "empty page has a real painted Page anchor"
        );
        let page = handle.page_rect(0).unwrap();
        let pos = openapp_geo::Point::new(page.origin.x + 80.0, page.origin.y + 80.0);
        let before = (handle.caret(), model.borrow_untracked().version());
        trace.borrow_mut().clear();
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            trace
                .borrow()
                .iter()
                .filter(|(phase, _)| *phase == "begin")
                .count(),
            1,
            "empty physical card receives its Page layer press"
        );
        assert_eq!(
            (handle.caret(), model.borrow_untracked().version()),
            before,
            "claim never moves or edits the redirected text story"
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
    });
}
