//! **Card A4 — RichDocArea adopts the framework `ScrollController` + page
//! exposure.**
//!
//! Witnesses that the bespoke `scroll_y: Signal<f32>` is gone and the widget
//! now owns / accepts a shared [`openapp_widgets::ScrollController`] as its
//! scroll SSOT, plus the public page-layout surface a thumbnail sidebar /
//! scroll-to-page substrate reads:
//!
//!   * an INJECTED controller is the SAME cell the widget scrolls: driving it
//!     with `scroll_to` shifts every block's window origin (the seam probe),
//!     and a real wheel `UiEvent::Scroll` mutates the injected controller's
//!     `offset` (signal read-back);
//!   * `controller()` exposes a working controller even on a default build;
//!   * `scroll_to_page(2)` parks page 2 near the viewport top and
//!     `current_page()` reports `2`; `page_rect(i)` matches the A3 engine card
//!     geometry (top spacing == page_height + page_gap) cross-checked against
//!     the window card-rect probe; `with_page_layout` yields the engine page
//!     count; the page APIs are `None`/empty in continuous mode;
//!   * `controller().ensure_visible(page_rect(3))` scrolls page 3 into view;
//!   * a STEADY-STATE second paint at the same bounds performs NO
//!     `content_size` / `viewport_size` signal write (the scroll.rs:956
//!     equality-guard idiom), observed through an effect that re-runs only on a
//!     genuine commit.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::RichDocProbe as _;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::EventResult;
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};
use openapp_text::{PageSetup, RichDocModel, RichStyle};
use openapp_widgets::{rich_doc_area_shared, DocPageLayout, RichDocArea, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// ── fixtures ────────────────────────────────────────────────────────────────

/// A compact page (400×260, 20pt margins, single column) so a modest corpus
/// carves several cards; identical to the Card A3 paged witnesses.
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

const PAGE_H: f32 = 260.0;
const PAGE_GAP: f32 = 24.0; // PAGE_GAP_DEFAULT (paged(true) with no page_gap set)
const PAD: f32 = 16.0;

/// A 5-page paged document: five short paragraphs each forced onto its own
/// page by an intervening page break → deterministically 5 cards.
fn five_page_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.push_paragraph("Page zero paragraph.", RichStyle::plain());
    for i in 1..5 {
        m.push_page_break();
        m.push_paragraph(&format!("Page {i} paragraph."), RichStyle::plain());
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

/// A tall continuous document (many paragraphs → overflows the viewport).
fn continuous_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    for i in 0..80 {
        m.push_paragraph(
            &format!("Continuous paragraph number {i}."),
            RichStyle::plain(),
        );
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
}

fn paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    geo.prepare(area, bounds);
    stand_in_extents(area, bounds);
    let _ = paint_into_mock(area, bounds);
}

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

const WIN: Rect = Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 500.0,
        height: 200.0,
    },
};

// ── injected-controller sharing ───────────────────────────────────────────

#[test]
fn injected_controller_is_the_widgets_scroll_ssot() {
    on_main(|| {
        let controller = ScrollController::new();
        let mut area = continuous_area().scroll(controller.clone());
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        // Prime bounds + commit content/viewport sizes onto the controller.
        paint(&mut area, &mut area_geo, WIN);
        // Read a deep block's window origin BEFORE scrolling.
        let before = area
            .probe_view_transform(40)
            .expect("probe after paint")
            .window_origin
            .y;
        // Drive the INJECTED controller — if it is the widget's SSOT the seam
        // must shift by the scroll delta.
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 120.0));
        assert!(
            (controller.offset_signal().peek().y - 120.0).abs() < 0.5,
            "controller took the scroll_to"
        );
        let after = area
            .probe_view_transform(40)
            .expect("probe after scroll")
            .window_origin
            .y;
        assert!(
            (before - after - 120.0).abs() < 0.5,
            "injected controller scroll_to must shift the block origin up by 120 \
             (before {before}, after {after})"
        );
    });
}

#[test]
fn wheel_event_mutates_the_injected_controller_offset() {
    on_main(|| {
        // w5-14a: the editor viewport's wheel is the runtime's declared-viewport
        // step — the editor is mounted and the wheel dispatched.
        let controller = ScrollController::new();
        let c = controller.clone();
        let mut h = openapp_widgets_testkit::mount_at(WIN.size, WIN.size, move || {
            continuous_area().scroll(c)
        });
        let r = openapp_widgets_testkit::wheel(
            &mut h,
            Point::new(WIN.size.width / 2.0, WIN.size.height / 2.0),
            0.0,
            150.0,
        );
        assert_eq!(
            r,
            EventResult::Handled,
            "a wheel over the editor is Handled"
        );
        let offset_y = controller.offset_signal().peek().y;
        assert!(
            offset_y > 0.0,
            "the wheel event must have advanced the injected controller offset, got {offset_y}"
        );
    });
}

#[test]
fn default_build_exposes_a_working_controller() {
    on_main(|| {
        let mut area = continuous_area();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        paint(&mut area, &mut area_geo, WIN);
        area.controller()
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 60.0));
        assert!(
            (area.controller().offset_signal().peek().y - 60.0).abs() < 0.5,
            "controller() on a default build is a live scroll SSOT"
        );
    });
}

// ── page exposure ─────────────────────────────────────────────────────────

#[test]
fn scroll_to_page_parks_the_page_and_current_page_reports_it() {
    on_main(|| {
        // w7-15c — MOUNTED: `scroll_to_page` reveals through the engine
        // (`MountedNode::reveal_content`), drained at the next tick.
        let controller = ScrollController::new();
        let c = controller.clone();
        let area = five_page_area().scroll(c);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::mount_at(WIN.size, WIN.size, move || area);
        h.tick_until_idle();
        assert_eq!(handle.page_count(), Some(5), "the corpus carves 5 pages");

        handle.scroll_to_page(2);
        h.tick_until_idle();
        // page 2 top parked at viewport-top-minus-PAD → offset == 2·(H+gap).
        let expect = 2.0 * (PAGE_H + PAGE_GAP);
        assert!(
            (controller.offset_signal().peek().y - expect).abs() < 0.5,
            "scroll_to_page(2) offset {} != {expect}",
            controller.offset_signal().peek().y
        );
        assert_eq!(
            handle.current_page(),
            Some(2),
            "current_page reports the page under the viewport center"
        );
    });
}

#[test]
fn page_rect_matches_engine_card_geometry_and_gap() {
    on_main(|| {
        let mut area = five_page_area();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        paint(&mut area, &mut area_geo, WIN);
        let r0 = area.handle().page_rect(0).expect("page 0 rect");
        let r1 = area.handle().page_rect(1).expect("page 1 rect");
        // Content-space top of page i == PAD + i·(page_h + page_gap).
        assert!((r0.origin.y - PAD).abs() < 0.5, "page 0 content top == PAD");
        assert!(
            (r1.origin.y - r0.origin.y - (PAGE_H + PAGE_GAP)).abs() < 0.5,
            "adjacent page tops are (page_h + page_gap) apart"
        );
        assert!(
            (r0.size.height - PAGE_H).abs() < 0.5,
            "card height == page_height"
        );
        // Cross-check content vs the window card-rect probe:
        //   window.y == bounds.origin.y + content.y - scroll_y.
        let win2 = area
            .paged_page_card_rect_for_test(2)
            .expect("window card rect for page 2");
        let content2 = area.handle().page_rect(2).expect("content rect for page 2");
        let scroll_y = area.controller().offset_signal().peek().y;
        assert!(
            (win2.origin.y - (WIN.origin.y + content2.origin.y - scroll_y)).abs() < 0.5,
            "content page_rect maps to the window card rect through the scroll offset"
        );
        // Out of range → None.
        assert_eq!(area.handle().page_rect(99), None, "OOB page index is None");
    });
}

#[test]
fn with_page_layout_yields_the_engine_page_count() {
    on_main(|| {
        let mut area = five_page_area();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        paint(&mut area, &mut area_geo, WIN);
        let n = area
            .handle()
            .with_page_layout(|pl: &DocPageLayout| pl.pages().len())
            .expect("with_page_layout is Some while paged");
        assert_eq!(n, 5, "with_page_layout exposes the live engine pagination");
        assert_eq!(
            area.handle().page_count(),
            Some(n),
            "page_count agrees with the engine"
        );
    });
}

#[test]
fn page_apis_are_none_in_continuous_mode() {
    on_main(|| {
        let mut area = continuous_area();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        paint(&mut area, &mut area_geo, WIN);
        assert_eq!(area.handle().page_count(), None, "continuous has no pages");
        assert_eq!(
            area.handle().page_rect(0),
            None,
            "continuous has no page rects"
        );
        assert_eq!(
            area.handle().current_page(),
            None,
            "continuous has no current page"
        );
        assert!(
            area.handle()
                .with_page_layout(|_pl: &DocPageLayout| 1usize)
                .is_none(),
            "with_page_layout is None in continuous mode"
        );
        // scroll_to_page is a documented no-op in continuous mode.
        area.handle().scroll_to_page(3);
        assert!(
            area.controller().offset_signal().peek().y.abs() < 0.5,
            "scroll_to_page is inert in continuous mode"
        );
    });
}

#[test]
fn controller_ensure_visible_with_page_rect_scrolls_page_into_view() {
    on_main(|| {
        let mut area = five_page_area();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        paint(&mut area, &mut area_geo, WIN);
        let r3 = area.handle().page_rect(3).expect("page 3 content rect");
        area.controller().ensure_visible(r3);
        assert_eq!(
            area.handle().current_page(),
            Some(3),
            "ensure_visible(page_rect(3)) brings page 3 under the viewport"
        );
    });
}

// ── equality-guard: steady repaint writes no size signals ──────────────────

#[test]
fn steady_state_repaint_writes_no_content_or_viewport_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // w5-14b: the area is MOUNTED — its declared viewport's commit is
            // the one content/viewport writer, change-guarded.
            let controller = ScrollController::new();

            let count = Rc::new(Cell::new(0usize));
            let cs = controller.content_size_signal().clone();
            let vs = controller.viewport_size_signal().clone();
            let c2 = Rc::clone(&count);
            let _eff = guarded_effect(move || {
                // Subscribe to both size cells; a genuine commit re-runs this.
                let _ = cs.get();
                let _ = vs.get();
                c2.set(c2.get() + 1);
            });
            SignalRuntime::flush();
            let baseline = count.get();

            // Mount + first frames: the runtime commits real sizes (0 → real)
            // → the effect must re-run (proves the commit path is live —
            // anti-vacuity).
            let c = controller.clone();
            let mut h = openapp_widgets_testkit::mount_at(
                Size {
                    width: 600.0,
                    height: 400.0,
                },
                WIN.size,
                move || continuous_area().scroll(c),
            );
            SignalRuntime::flush();
            let after_first = count.get();
            assert!(
                after_first > baseline,
                "the first frames must commit content/viewport sizes (effect re-ran)"
            );

            // Steady-state frames: identical bounds + content → the equality
            // guard must suppress BOTH size writes, so the effect does NOT re-run.
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            SignalRuntime::flush();
            let after_second = count.get();
            assert_eq!(
                after_first, after_second,
                "a steady-state repaint must perform no content/viewport size write"
            );
        });
    });
}
