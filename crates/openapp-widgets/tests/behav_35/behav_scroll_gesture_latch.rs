//! **Scroll-gesture LATCHING (macOS semantics) — the second half of
//! wheel chaining.**
//!
//! Consume-iff-moved chaining (behav_scroll_nested_wheel_chaining.rs)
//! hands a wheel to the outer page the INSTANT a nested viewport is
//! exhausted. Real macOS only chains **between gestures**: one
//! continuous trackpad swipe latches to the viewport that first
//! consumed it and stops DEAD at its boundary — the page takes over
//! only when the user lifts their fingers and swipes again (the
//! owner's live report: "if I keep scrolling to the top or bottom, it
//! keeps on going up or down the whole page").
//!
//! The contract these witnesses pin, driven by the `ScrollPhase` the
//! translation layer now forwards from winit's `TouchPhase`:
//!
//! - `Started` opens a gesture UN-latched (macOS `Began` events often
//!   carry a zero delta, so `Started` itself must not resolve anything).
//! - The first gesture event a viewport actually consumes latches the
//!   whole gesture to that widget.
//! - Every later event in the gesture is delivered ONLY to the latched
//!   widget and is consumed even when the viewport cannot move — the
//!   stop-at-the-boundary. The cursor's position is irrelevant while
//!   latched (macOS keeps the gesture on the view it began over).
//! - `Ended` closes the gesture; the NEXT gesture re-resolves — that
//!   is when chaining to the outer page happens.
//! - A bare `Moved` with no surrounding gesture (a legacy discrete
//!   wheel notch — winit cannot distinguish them) keeps the plain
//!   per-event consume-iff-moved chaining.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, ScrollPhase, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{Sizable, Widget, WidgetApp, WidgetId};
use openapp_widgets::{column, container, scroll_area, text, Dimension};

const WINDOW: Size = Size {
    width: 600.0,
    height: 500.0,
};

/// Same fixture as the chaining witnesses: an OUTER page scroll over
/// [filler, 220px inner list of 100 items, filler]; tall fillers give
/// the page its own scrollable slack.
fn mount() -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        let mut items = column().gap(4.0);
        for i in 1..=100 {
            items = items.child(text(format!("Item {i}")));
        }
        // min-clamp: only min sizing survives the outer content's
        // MaxContent solve (see the chaining witness fixture).
        let inner = scroll_area(items).min_width(Dimension::Px(540.0));
        WidgetApp::root(scroll_area(
            column()
                .gap(16.0)
                .child(container().height(Dimension::Px(300.0)).body(text("above")))
                .child(container().height(Dimension::Px(220.0)).body(inner))
                .child(container().height(Dimension::Px(300.0)).body(text("below"))),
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

/// `(outer, inner)` scroll offsets, discriminated by committed height.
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

/// Drive `Moved` events at `pos` until the inner list stops moving
/// (exhausted), returning how many events it took. Bounded so a broken
/// fixture fails loudly instead of spinning.
fn exhaust_inner(h: &mut HeadlessHarness<WidgetApp>, pos: Point) -> usize {
    let mut prev = -1.0_f32;
    let mut spins = 0;
    loop {
        let (_, inner_now) = offsets(h);
        if inner_now == prev {
            return spins;
        }
        prev = inner_now;
        {
            let __w606_input_0 = &mut *(h);
            let __w606_input_1 = pos;
            let __w606_input_2 = 80.0;
            let __w606_input_3 = ScrollPhase::Moved;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let delta_y: f32 = __w606_input_2;
            let phase: ScrollPhase = __w606_input_3;
            let _ = h.dispatch_event(&UiEvent::Scroll {
                pos,
                delta_x: 0.0,
                delta_y,
                modifiers: Modifiers::NONE,
                phase,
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
}

const INNER_CENTRE: Point = openapp_geo::space::Point::new(270.0, 430.0);

// SEAM-TEST-TAXONOMY: cell=SCROLL-LATCH × L8; kind=mechanism-witness; mechanism=a continuous trackpad gesture latched to the inner viewport stops DEAD at its boundary — further in-gesture events are consumed by the latch, never chained to the outer page
#[test]
fn latched_gesture_stops_dead_at_the_inner_boundary() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = mount();
            // One continuous gesture: Began (zero-delta, as macOS
            // reports it), then Moved events until the inner list is
            // pinned at its end.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 0.0;
                let __w606_input_3 = ScrollPhase::Started;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            exhaust_inner(&mut h, INNER_CENTRE);
            let (outer_mid, inner_mid) = offsets(&h);
            assert_eq!(
                outer_mid, 0.0,
                "the page must not move while the gesture is latched to \
                 the inner list"
            );
            assert!(inner_mid > 1000.0, "fixture: inner scrolled far");
            // STILL the same gesture: three more swipe increments. The
            // latch must eat them at the boundary — chaining to the page
            // mid-gesture is the runaway the owner reported.
            for _ in 0..3 {
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = INNER_CENTRE;
                    let __w606_input_2 = 80.0;
                    let __w606_input_3 = ScrollPhase::Moved;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let pos: Point = __w606_input_1;
                    let delta_y: f32 = __w606_input_2;
                    let phase: ScrollPhase = __w606_input_3;
                    let _ = h.dispatch_event(&UiEvent::Scroll {
                        pos,
                        delta_x: 0.0,
                        delta_y,
                        modifiers: Modifiers::NONE,
                        phase,
                    });
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
            }
            let (outer_after, inner_after) = offsets(&h);
            assert_eq!(
                inner_after, inner_mid,
                "the exhausted inner stays pinned at its end"
            );
            assert_eq!(
                outer_after, 0.0,
                "macOS gesture LATCH: in-gesture events at the inner's \
                 boundary must stop dead, not spill into the outer page \
                 (outer moved to {outer_after})"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-LATCH × L8; kind=mechanism-witness; mechanism=chaining happens BETWEEN gestures — after Ended, a fresh Started+Moved over the exhausted inner re-resolves to the scrollable outer page
#[test]
fn new_gesture_after_ended_chains_to_the_outer_page() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = mount();
            // Gesture 1: latch the inner, ride it to its end, lift.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 0.0;
                let __w606_input_3 = ScrollPhase::Started;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            exhaust_inner(&mut h, INNER_CENTRE);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 0.0;
                let __w606_input_3 = ScrollPhase::Ended;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (outer_mid, inner_mid) = offsets(&h);
            assert_eq!(outer_mid, 0.0, "gesture 1 stayed on the inner");
            // Gesture 2 over the same (exhausted) inner: re-resolution
            // finds the inner cannot move, so the wheel chains to the
            // page — the between-gestures handoff.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 0.0;
                let __w606_input_3 = ScrollPhase::Started;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 80.0;
                let __w606_input_3 = ScrollPhase::Moved;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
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
            assert_eq!(inner_after, inner_mid, "the exhausted inner stays pinned");
            assert!(
                outer_after > 0.0,
                "a NEW gesture over the exhausted inner must chain to \
                 the outer page (outer stayed at {outer_after})"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-LATCH × L8; kind=mechanism-witness; mechanism=the latch follows the GESTURE, not the cursor — mid-gesture events over the outer page keep scrolling the latched inner list
#[test]
fn latch_follows_the_gesture_not_the_cursor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = mount();
            // Latch the inner with a Started + one moving event.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 0.0;
                let __w606_input_3 = ScrollPhase::Started;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 80.0;
                let __w606_input_3 = ScrollPhase::Moved;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (_, inner_latched) = offsets(&h);
            assert!(inner_latched > 0.0, "fixture: the inner latched");
            // Cursor drifts over the page's top filler mid-gesture —
            // macOS keeps the gesture on the view it began over.
            let over_filler = openapp_geo::space::Point::new(300.0, 10.0);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = over_filler;
                let __w606_input_2 = 80.0;
                let __w606_input_3 = ScrollPhase::Moved;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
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
            assert_eq!(
                outer, 0.0,
                "the outer page must not steal a latched gesture when \
                 the cursor drifts over it"
            );
            assert!(
                inner > inner_latched,
                "the latched inner keeps scrolling wherever the cursor \
                 drifts (inner {inner_latched} → {inner})"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-LATCH × L8; kind=regression-guard; mechanism=a bare Moved stream (legacy discrete wheel — no Started/Ended envelope) keeps per-event consume-iff-moved chaining
#[test]
fn legacy_moved_only_wheel_still_chains_per_event() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = mount();
            // No gesture envelope at all — every notch is a bare Moved.
            exhaust_inner(&mut h, INNER_CENTRE);
            let (outer_mid, inner_mid) = offsets(&h);
            assert!(inner_mid > 1000.0, "fixture: inner scrolled far");
            // The next notch chains to the page immediately (the
            // pre-latch behavior, still correct for discrete wheels).
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 80.0;
                let __w606_input_3 = ScrollPhase::Moved;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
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
            assert_eq!(inner_after, inner_mid, "inner pinned at its end");
            assert!(
                outer_after > outer_mid,
                "legacy wheels have no gesture to latch — per-event \
                 chaining must survive (outer {outer_mid} → {outer_after})"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-LATCH × L8; kind=regression-guard; mechanism=a zero-delta Started (how macOS reports Began) neither scrolls nor falsely resolves the latch — the first MOVING event picks the latch target
#[test]
fn zero_delta_started_is_inert_and_does_not_pick_the_latch() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = mount();
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 0.0;
                let __w606_input_3 = ScrollPhase::Started;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (outer_0, inner_0) = offsets(&h);
            assert_eq!((outer_0, inner_0), (0.0, 0.0), "Began moved nothing");
            // The first real movement of the gesture latches the inner.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 80.0;
                let __w606_input_3 = ScrollPhase::Moved;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (outer_1, inner_1) = offsets(&h);
            assert_eq!(outer_1, 0.0, "the page must not move");
            assert!(
                inner_1 > 0.0,
                "the first moving event of the gesture must reach and \
                 latch the inner viewport (inner stayed at {inner_1})"
            );
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = INNER_CENTRE;
                let __w606_input_2 = 0.0;
                let __w606_input_3 = ScrollPhase::Ended;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let phase: ScrollPhase = __w606_input_3;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
                    modifiers: Modifiers::NONE,
                    phase,
                });
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
        });
    });
}
