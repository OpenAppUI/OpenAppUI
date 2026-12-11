//! **Nested-scroll wheel chaining (macOS semantics).**
//!
//! With the three-phase dispatcher's CAPTURE phase calling
//! `Widget::handle` on every ancestor root-first, an OUTER `ScrollArea`
//! sees a wheel event before the nested inner one the cursor is over.
//! Pre-fix its `Scroll` arm returned `Handled` even when the clamp made
//! NO movement (content fits / axis at its end), so the outer STARVED
//! every nested viewport: wheeling over the widget-showcase's Scrolling
//! demo (a 220px inner list inside the page scroll) scrolled nothing —
//! the owner's live report, reproduced by probe.
//!
//! The chaining contract these witnesses pin: a `ScrollArea` consumes a
//! wheel IFF the wheel actually moved its offset; otherwise it returns
//! `Ignored` so the event continues to the viewport that CAN move
//! (capture continues deeper / bubble reaches ancestors) — macOS scroll
//! chaining.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{Sizable, Widget, WidgetApp, WidgetId};
use openapp_widgets::{column, container, scroll_area, text, Dimension};

const WINDOW: Size = Size {
    width: 600.0,
    height: 500.0,
};

/// Fixture: an OUTER page scroll over [filler, 220px inner list of 100
/// items, filler]. `outer_overflows` controls whether the page itself
/// has scrollable slack (tall fillers) or fits entirely (short fillers).
fn mount(outer_overflows: bool) -> HeadlessHarness<WidgetApp> {
    let filler_h = if outer_overflows { 300.0 } else { 20.0 };
    let app = WidgetApp::new(move || {
        let mut items = column().gap(4.0);
        for i in 1..=100 {
            items = items.child(text(format!("Item {i}")));
        }
        // min-clamps: a nested viewport under the outer scroll content's
        // MaxContent solve hugs its content intrinsic (~40px of text) and
        // ignores preferred sizing — the min clamp is what survives, and
        // without it the wheel hit-target is an invisible narrow strip.
        let inner = scroll_area(items).min_width(Dimension::Px(540.0));
        WidgetApp::root(scroll_area(
            column()
                .gap(16.0)
                .child(
                    container()
                        .height(Dimension::Px(filler_h))
                        .body(text("above")),
                )
                .child(container().height(Dimension::Px(220.0)).body(inner))
                .child(
                    container()
                        .height(Dimension::Px(filler_h))
                        .body(text("below")),
                ),
        ))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// `(outer, inner)` — the two ScrollAreas' current `scroll_offset().y`,
/// discriminated by committed height (outer = viewport-tall).
fn offsets(h: &HeadlessHarness<WidgetApp>) -> (f32, f32) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
    let arena = rt.arena();
    let (mut outer, mut inner) = (f32::NAN, f32::NAN);
    let mut stack: Vec<WidgetId> = rt.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        if let Some(w) = arena.get(id) {
            if w.type_name() == "ScrollArea" {
                let off = rt
                    .published_child_scroll_for_test(id)
                    .unwrap_or(openapp_geo::space::Point::<openapp_geo::space::Content>::ZERO);
                let r = rt.bounds_for_test_support().get(id).expect("bounds");
                if r.size.height > 400.0 {
                    outer = off.y;
                } else {
                    inner = off.y;
                }
            }
            let mut kids = Vec::new();
            Widget::children(w, &mut kids);
            stack.extend(kids);
        }
    }
    assert!(!outer.is_nan() && !inner.is_nan(), "both areas found");
    (outer, inner)
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-NEST × L8; kind=mechanism-witness; mechanism=a wheel over a NESTED viewport scrolls the INNER list even though the outer page ScrollArea sees the event first on the capture phase (consume-iff-moved chaining)
#[test]
fn wheel_over_nested_viewport_scrolls_the_inner_list() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Outer fits (no page overflow) — pre-fix the outer still
            // consumed the wheel with a clamped no-op scroll_by.
            let mut h = mount(false);
            let inner_centre = openapp_geo::space::Point::new(270.0, 150.0);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = inner_centre;
                let __w606_input_2 = 80.0;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (outer, inner) = offsets(&h);
            assert_eq!(outer, 0.0, "the un-scrollable page must not move");
            assert!(
                inner > 0.0,
                "the wheel over the nested viewport must scroll the INNER \
                 list (got inner offset {inner}) — an outer ScrollArea that \
                 returns Handled on a clamped no-op starves every nested \
                 viewport (the showcase Scrolling-demo live report)"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-NEST × L8; kind=mechanism-witness; mechanism=macOS scroll CHAINING — once the inner viewport is exhausted, further wheel input hands off to the scrollable outer page (bubble)
#[test]
fn exhausted_inner_hands_wheel_to_the_outer_page() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Outer overflows (tall fillers) so it CAN take the handoff.
            let mut h = mount(true);
            let inner_centre = openapp_geo::space::Point::new(270.0, 430.0);
            // Drive the inner until it stops moving (exhausted) — the
            // loop detects the end dynamically instead of hardcoding the
            // content metrics, and stops BEFORE the outer saturates too.
            let mut prev_inner = -1.0_f32;
            let mut spins = 0;
            loop {
                let (_, inner_now) = offsets(&h);
                if inner_now == prev_inner {
                    break;
                }
                prev_inner = inner_now;
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = inner_centre;
                    let __w606_input_2 = 80.0;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let pos: Point = __w606_input_1;
                    let delta_y: f32 = __w606_input_2;
                    let _ = h.dispatch_event(&UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos,
                        delta_x: 0.0,
                        delta_y,
                        modifiers: Modifiers::NONE,
                    });
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                spins += 1;
                assert!(spins < 60, "fixture: the inner never exhausted");
            }
            let (outer_mid, inner_mid) = offsets(&h);
            assert!(
                inner_mid > 1000.0,
                "fixture: the inner must have scrolled far (got {inner_mid})"
            );
            // The inner is exhausted — the NEXT wheel must chain to the
            // outer page instead of dying on a clamped no-op.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = inner_centre;
                let __w606_input_2 = 80.0;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (outer_after, inner_after) = offsets(&h);
            assert_eq!(
                inner_after, inner_mid,
                "the exhausted inner must stay pinned at its end"
            );
            assert!(
                outer_after > outer_mid,
                "macOS scroll chaining: with the inner exhausted, the wheel \
                 must hand off to the scrollable OUTER page \
                 (outer {outer_mid} → {outer_after})"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-NEST × L8; kind=regression-guard; mechanism=a single scrollable page still consumes its wheel exactly as before (the chaining change is invisible when only one viewport exists)
#[test]
fn single_scrollable_page_still_scrolls() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = mount(true);
            // Wheel OUTSIDE the inner viewport (over the top filler).
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = openapp_geo::space::Point::new(300.0, 10.0);
                let __w606_input_2 = 120.0;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (outer, inner) = offsets(&h);
            assert!(outer > 0.0, "the page scrolls on a wheel over its body");
            assert_eq!(inner, 0.0, "the inner list must not move");
        });
    });
}
