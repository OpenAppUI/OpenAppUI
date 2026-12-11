//! ══════════════════════════════════════════════════════════════════════════
//! Card K2 — `RichDocAreaHandle` REACTIVE paged view-scale:
//! `set_page_zoom(f32)` + `zoom_signal() -> ReadSignal<f32>` (consumer gap:
//! CoWriter's `ShadowDoc::zoom` Signal + the view.zoom-in/out/reset commands
//! that today can only be applied at BUILD time via `.page_zoom`).
//!
//! Band-aid-immune behavioral ship-gate. The zoom factor was lifted OUT of the
//! `Presentation` enum into a reactive `Signal<f32>` shared by the widget and
//! its handle; a live `handle.set_page_zoom` re-zooms the painted view with a
//! REPAINT but NO re-shape and NO re-carve (pagination invariance is
//! preserved), and every rect space stays POST-zoom (the existing contract).
//!
//! Witnesses map to the card:
//!   (a) LIVE RE-ZOOM — a paged widget painted at 1.0, then `set_page_zoom(2.0)`
//!       + repaint, reports page-card geometry (public handle `page_rect`)
//!       and painted paragraph origins scaled EXACTLY ×2 vs the first frame;
//!   (b) NO RESHAPE / NO RECARVE — the carve fingerprint is IDENTICAL before /
//!       after `set_page_zoom`, and the handle `version_signal` does NOT bump
//!       (a pure view op commits no edit);
//!   (c) REACTIVITY (the paint SUBSCRIBES) — after `set_page_zoom(2.0)` on a
//!       LIVE paged window the widget owes a frame
//!       (`App::window_needs_redraw(MAIN) == true`) with only the zoom set
//!       between two settled states, AND `zoom_signal` observes 1.0 → 2.0;
//!   (d) SANITIZATION + EQUALITY GUARD on the handle — NaN/inf/0/-1 → 1.0,
//!       99.0 clamps to `PAGE_ZOOM_MAX` (16.0), and setting the SAME value twice
//!       emits to `zoom_signal` subscribers exactly ONCE;
//!   (e) scroll_to_page UNDER ZOOM — `set_page_zoom(2.0)` then
//!       `handle.scroll_to_page(k)` parks the shared offset at
//!       `k·(page_h + gap)·2`, verified against authored geometry, and
//!       `current_page` agrees at that offset;
//!   (f) CONTINUOUS is untouched + the factor is PENDING — `set_page_zoom` on a
//!       continuous widget leaves the painted op-stream byte-identical and does
//!       NOT make the live window owe a frame (proving neither `version` nor
//!       `full_damage` moved), yet `zoom_signal` reports the stored (pending)
//!       factor which a paged build over the same factor would apply.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `set_page_zoom` / `zoom_signal` methods,
//! so this file is COMPILE-RED (the AP#15 source-presence idiom for a
//! not-yet-existing additive API). It greens ONLY when K2 lands those methods
//! in `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Neutering the K2 production hunks re-REDs specific witnesses for the right
//! reason: dropping the paint's `self.zoom.get()` subscription fails (c)/(f)
//! (`window_needs_redraw` no longer flips on a paged zoom set); forcing
//! `DocQueryCore::view_zoom` back to `1.0` fails (a)/(e) (geometry stops
//! scaling); dropping the `set_page_zoom` equality guard fails (d)'s
//! emit-once assertion; removing the methods re-REDs the whole file (compile).
//!
//! ── DO NOT ──────────────────────────────────────────────────────────────────
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Painter;
use openapp_platform::app::App;
use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_text::{PageSetup, RichDocModel, RichStyle};
use openapp_widget::{WidgetApp, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// `rich_doc_area::PAGE_ZOOM_MAX` — the clamp ceiling (a private const in the
/// widget; mirrored here as the sibling `rda_paged_zoom.rs` `.page_zoom(16.0)`
/// ceiling arm does).
const ZOOM_MAX: f32 = 16.0;
/// `rich_doc_area::PAGE_GAP_DEFAULT`.
const GAP_DEFAULT: f32 = 24.0;

/// Compact page: 400×260, 20pt margins → single column (mirrors
/// `rda_paged_zoom.rs`).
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

/// A THREE-page document via explicit page breaks (deterministic carve).
fn three_page_model() -> RichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.push_paragraph("Alpha page zero paragraph.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Bravo page one paragraph.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Charlie page two paragraph.", RichStyle::plain());
    m
}

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping + scroll-extent commit run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — "paint-time geometry fallback
// was not restored to satisfy old fixtures"; detached fixtures "explicitly
// bind/prepare … before painting"). So a MockPainter probe must bind + prepare
// the widget's interaction geometry through the sanctioned testkit helper
// before it paints or queries, exactly as the sibling `rda_paged_caret.rs`
// fixture does. Re-preparing each paint re-binds the bounds source and re-runs
/// w5-14b — a DETACHED area declares no viewport (that is registered at
/// mount): the fixture stands in for the runtime's extent commit (the bounds;
/// the area's page-aware content extent).
fn stand_in_extents(area: &RichDocArea, bounds: Rect) {
    area.controller().set_viewport_size_for_test(bounds.size);
    area.controller().set_content_size_for_test(Size {
        width: bounds.size.width,
        height: area.scroll_extent_for_test(),
    });
}

// the (zoom-aware) carve, so a `set_page_zoom` between two paints re-scales the
// second frame.
fn mock_paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> common::MockPainter {
    geo.prepare(area, bounds);
    stand_in_extents(area, bounds);
    let mut painter = common::MockPainter::new();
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

/// A NARROW-but-TALL viewport: narrower than a page (cards left-align at the
/// inset so x scales cleanly) and tall enough that nothing scrolls.
const NARROW: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 300.0,
        height: 6000.0,
    },
};

/// One page's slice identity tuples — the pagination fingerprint (mirrors
/// `rda_paged_zoom.rs::carve_signature`).
type PageSignature = Vec<(usize, usize, u32, u32)>;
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

fn paragraph_origins(m: &common::MockPainter) -> Vec<Point> {
    m.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .collect()
}

// ══════════════════════════════════════════════════════════════════════════
// (a) LIVE RE-ZOOM — geometry + painted origins scale EXACTLY ×2
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_page_zoom_live_rezooms_geometry_exactly_2x() {
    on_main(|| {
        let mut area =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(three_page_model()))
                .paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let handle = area.handle();

        // Frame 1 at the default factor 1.0. `paged_page_card_rect_for_test`
        // returns the WINDOW-space card rect the paint fold fills — the painted
        // page-card geometry, not just a query.
        let frame1 = mock_paint(&mut area, &mut area_geo, NARROW);
        let n = handle.page_count().expect("paged");
        assert!(n >= 2, "corpus must carve >= 2 pages");
        let r1: Vec<openapp_geo::space::Rect<openapp_geo::space::Content>> =
            (0..n).map(|p| handle.page_rect(p).unwrap()).collect();
        let card1: Vec<Rect> = (0..n)
            .map(|p| area.paged_page_card_rect_for_test(p).unwrap())
            .collect();
        assert!(
            !frame1.calls.is_empty(),
            "frame 1 painted a non-empty op-stream"
        );

        // The live re-zoom — a pure handle call, no rebuild.
        handle.set_page_zoom(2.0);

        // Frame 2 after the zoom.
        let frame2 = mock_paint(&mut area, &mut area_geo, NARROW);
        let r2: Vec<openapp_geo::space::Rect<openapp_geo::space::Content>> =
            (0..n).map(|p| handle.page_rect(p).unwrap()).collect();
        let card2: Vec<Rect> = (0..n)
            .map(|p| area.paged_page_card_rect_for_test(p).unwrap())
            .collect();

        for p in 0..n {
            // Content-space query rect scales ×2.
            assert!(
                (r2[p].origin.x - 2.0 * r1[p].origin.x).abs() < 0.01,
                "x page {p}"
            );
            assert!(
                (r2[p].origin.y - 2.0 * r1[p].origin.y).abs() < 0.01,
                "y page {p}"
            );
            assert!(
                (r2[p].size.width - 2.0 * r1[p].size.width).abs() < 0.01,
                "w page {p}"
            );
            assert!(
                (r2[p].size.height - 2.0 * r1[p].size.height).abs() < 0.01,
                "h page {p}"
            );
            // PAINTED card rect (what the paint fold fills) scales ×2 too — the
            // origin (window-space, scroll 0) and the size both double.
            assert!(
                (card2[p].origin.x - 2.0 * card1[p].origin.x).abs() < 0.01,
                "painted card x page {p}"
            );
            assert!(
                (card2[p].origin.y - 2.0 * card1[p].origin.y).abs() < 0.01,
                "painted card y page {p}"
            );
            assert!(
                (card2[p].size.width - 2.0 * card1[p].size.width).abs() < 0.01,
                "painted card w page {p}"
            );
            assert!(
                (card2[p].size.height - 2.0 * card1[p].size.height).abs() < 0.01,
                "painted card h page {p}"
            );
        }

        // The op-stream itself changed: the painted fill-rect geometry differs
        // between the frames (the scaled page-card paper fills), proving the
        // repaint drew genuinely different output — not that only the queries
        // scaled while the paint stood still.
        let fill_geom = |m: &common::MockPainter| -> Vec<(i32, i32, i32, i32)> {
            m.calls
                .iter()
                .filter_map(|c| c.rect())
                .map(|r| {
                    (
                        r.origin.x as i32,
                        r.origin.y as i32,
                        r.size.width as i32,
                        r.size.height as i32,
                    )
                })
                .collect()
        };
        assert_ne!(
            fill_geom(&frame1),
            fill_geom(&frame2),
            "the repaint drew a different (scaled) op-stream — the page-card fills changed"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (b) NO RESHAPE / NO RECARVE — carve identical, version does not bump
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_page_zoom_does_not_reshape_recarve_or_bump_version() {
    on_main(|| {
        let mut area =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(three_page_model()))
                .paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let handle = area.handle();
        let _ = mock_paint(&mut area, &mut area_geo, NARROW);

        let sig_before = carve_signature(&area);
        assert!(sig_before.len() >= 2, "carved >= 2 pages");
        let ver_before = handle.version_signal().peek();

        handle.set_page_zoom(2.0);
        let _ = mock_paint(&mut area, &mut area_geo, NARROW);

        let sig_after = carve_signature(&area);
        let ver_after = handle.version_signal().peek();

        assert_eq!(
            sig_before, sig_after,
            "a view-scale change must NOT re-carve — the pagination fingerprint is invariant"
        );
        assert_eq!(
            ver_before, ver_after,
            "set_page_zoom is a VIEW op — it commits no edit, so version_signal must not bump \
             (no reshape, no full-widget recommit)"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (c) REACTIVITY — the paint subscribes; a paged zoom set makes the live
//     window owe a frame, and zoom_signal observes the transition.
// ══════════════════════════════════════════════════════════════════════════

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

#[test]
fn paged_set_page_zoom_makes_live_window_owe_a_repaint() {
    on_main(|| {
        let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(three_page_model()))
            .paged(true);
        let handle = area.handle();
        let zoom_sig = handle.zoom_signal();
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Settle the tree to quiescent (paint runs → the paged paint subscribes
        // to the zoom Signal).
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[precondition] a settled paged widget drains its dirty queue"
        );
        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "[precondition] a settled unfocused paged widget owes no frame"
        );
        assert!(
            (zoom_sig.peek() - 1.0).abs() < f32::EPSILON,
            "the factor starts at the 1.0 default"
        );

        // The ONLY nudge: a live zoom set.
        handle.set_page_zoom(2.0);

        assert!(
            SignalRuntime::has_pending(),
            "set_page_zoom writes a real Signal, so has_pending() flips true"
        );
        // The band-aid-immune paint-subscription lever: because the paged paint
        // read `self.zoom.get()`, the widget now owes a frame. (Remove that
        // subscription and the zoom Signal is a subscriberless orphan →
        // window_needs_redraw stays false → RED.)
        assert!(
            h.app().window_needs_redraw(WindowId::MAIN),
            "REACTIVITY: a paged set_page_zoom must make the live window owe a repaint — the \
             paint subscribes to the reactive zoom factor (no version bump, no full_damage)"
        );
        assert!(
            (zoom_sig.peek() - 2.0).abs() < f32::EPSILON,
            "zoom_signal observes the 1.0 → 2.0 transition"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (d) SANITIZATION + EQUALITY GUARD on the handle (emit-once)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_page_zoom_sanitizes_and_the_equality_guard_emits_once() {
    on_main(|| {
        let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(three_page_model()))
            .paged(true);
        let handle = area.handle();

        let zoom_sig = handle.zoom_signal();
        let fires = Rc::new(Cell::new(0_u32));
        let fires_c = Rc::clone(&fires);
        let sig_for_effect = zoom_sig.clone();
        let _sub = guarded_effect(move || {
            let _ = sig_for_effect.get();
            fires_c.set(fires_c.get() + 1);
        });
        SignalRuntime::flush();
        let base = fires.get(); // registration run

        // A genuine change emits exactly once.
        handle.set_page_zoom(2.0);
        SignalRuntime::flush();
        assert!((zoom_sig.peek() - 2.0).abs() < f32::EPSILON, "2.0 stored");
        assert_eq!(fires.get(), base + 1, "a genuine change emits once");

        // EQUALITY GUARD: re-setting the SAME value does NOT re-emit.
        handle.set_page_zoom(2.0);
        SignalRuntime::flush();
        assert_eq!(
            fires.get(),
            base + 1,
            "setting the same value twice must not re-emit (equality guard)"
        );

        // NaN → default 1.0 (a genuine change from 2.0 → emits).
        handle.set_page_zoom(f32::NAN);
        SignalRuntime::flush();
        assert!((zoom_sig.peek() - 1.0).abs() < f32::EPSILON, "NaN → 1.0");
        assert_eq!(fires.get(), base + 2, "NaN sanitized to 1.0 emits");

        // The rest of the garbage family all sanitize to 1.0 == current → no
        // emit (equality guard folds them).
        for bad in [f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            handle.set_page_zoom(bad);
            SignalRuntime::flush();
            assert!(
                (zoom_sig.peek() - 1.0).abs() < f32::EPSILON,
                "{bad} sanitizes to the 1.0 default"
            );
            assert_eq!(
                fires.get(),
                base + 2,
                "{bad} folds to the current 1.0 — no re-emit"
            );
        }

        // An oversized factor clamps to PAGE_ZOOM_MAX (a genuine change → emits).
        handle.set_page_zoom(99.0);
        SignalRuntime::flush();
        assert!(
            (zoom_sig.peek() - ZOOM_MAX).abs() < f32::EPSILON,
            "99.0 clamps to the ceiling {ZOOM_MAX}"
        );
        assert_eq!(
            fires.get(),
            base + 3,
            "the clamp is a genuine change → emits"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (e) scroll_to_page UNDER ZOOM — offset space is POST-zoom; handle agrees
//     with authored page geometry; current_page agrees at that offset.
// ══════════════════════════════════════════════════════════════════════════

/// A SHORT viewport so scrolling is meaningful (content > viewport at both
/// factors) — the arm that would clamp wrong if the scroll extent were not
/// scaled with the zoom.
const SHORT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 300.0,
        height: 300.0,
    },
};

// RDA-14: the obsolete mounted Widget-query mirror helper is retired.

#[test]
fn scroll_to_page_under_zoom_targets_post_zoom_offset() {
    on_main(|| {
        let controller = ScrollController::new();
        let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(three_page_model()))
            .paged(true)
            .scroll(controller.clone());
        let handle = area.handle();
        // w7-15c — MOUNTED: `scroll_to_page` reveals through the engine
        // (`MountedNode::reveal_content`, clamped against the extent the
        // engine commits — POST-zoom), drained at the next tick.
        let mut h = openapp_widgets_testkit::mount_at(SHORT.size, SHORT.size, move || area);
        h.tick_until_idle();
        handle.set_page_zoom(2.0);
        h.tick_until_idle();

        let n = handle.page_count().unwrap();
        assert!(n >= 3, "three pages carved");
        let page_h = 260.0_f32; // compact_setup page height (true 72pt)
        let z = 2.0_f32;

        for k in 1..n {
            handle.scroll_to_page(k);
            h.tick_until_idle();
            let want = k as f32 * (page_h + GAP_DEFAULT) * z;
            let got = controller.offset_signal().peek().y;
            assert!(
                (got - want).abs() < 0.5,
                "handle.scroll_to_page({k}) under zoom must park the offset at \
                 k·(page_h+gap)·z = {want}, got {got} (POST-zoom extent must be reachable)"
            );
            // The public query reports the independently targeted page.
            assert_eq!(
                handle.current_page(),
                Some(k),
                "handle.current_page agrees at the scrolled offset for page {k}"
            );
        }

        // RDA-14: retire Widget-vs-Handle mirrors; retain independent targets
        // while moving away and returning through the public command door.
        for page in [1, 2, 1] {
            handle.scroll_to_page(page);
            h.tick_until_idle();
            let want = page as f32 * (page_h + GAP_DEFAULT) * z;
            assert!(
                (controller.offset_signal().peek().y - want).abs() < 0.5,
                "page {page} returns to authored post-zoom target {want}"
            );
            assert_eq!(handle.current_page(), Some(page));
        }
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (f) CONTINUOUS untouched + the factor is PENDING
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_page_zoom_leaves_continuous_untouched_but_stores_pending_factor() {
    on_main(|| {
        // ── op-stream identity (MockPainter) ──
        let mut area =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(three_page_model())); // continuous
        let handle = area.handle();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 800.0,
            },
        };
        let before = mock_paint(&mut area, &mut area_geo, bounds);
        handle.set_page_zoom(3.0);
        let after = mock_paint(&mut area, &mut area_geo, bounds);
        assert_eq!(
            before.calls.len(),
            after.calls.len(),
            "a pending zoom must not change the continuous op-stream length"
        );
        assert_eq!(
            paragraph_origins(&before),
            paragraph_origins(&after),
            "continuous glyph origins are unchanged by a pending zoom (the view applies 1.0)"
        );
        // …yet the factor is STORED (pending): a paged build over the same
        // factor would apply it.
        assert!(
            (handle.zoom_signal().peek() - 3.0).abs() < f32::EPSILON,
            "the stored factor is the pending 3.0 even though continuous applies 1.0"
        );
    });
}

#[test]
fn continuous_set_page_zoom_does_not_make_the_window_owe_a_repaint() {
    on_main(|| {
        // A CONTINUOUS live window: its paint does NOT subscribe to the zoom
        // factor (the subscription is gated on paged), so a set_page_zoom leaves
        // the zoom Signal a subscriberless orphan — the window owes no frame.
        // This ALSO proves set_page_zoom bumps neither `version` nor
        // `full_damage` (either would repaint the continuous frame too).
        let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(three_page_model())); // continuous
        let handle = area.handle();
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        SignalRuntime::flush();
        assert!(
            !SignalRuntime::has_pending(),
            "[precondition] a settled continuous widget drains its dirty queue"
        );
        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "[precondition] a settled continuous widget owes no frame"
        );

        handle.set_page_zoom(2.0);

        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "a CONTINUOUS set_page_zoom must NOT make the window owe a frame — the continuous \
             paint never subscribes to the zoom factor, and set_page_zoom bumps neither version \
             nor full_damage (either would repaint the continuous frame)"
        );
        assert!(
            (handle.zoom_signal().peek() - 2.0).abs() < f32::EPSILON,
            "the pending factor is still stored (a later paged build applies it)"
        );
    });
}
