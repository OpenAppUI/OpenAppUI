//! **§3.7 (Drag-and-drop) — 4px Manhattan threshold boundary coverage (GREEN).**
//!
//! `drag::DRAG_THRESHOLD_PX = 4.0`, compared STRICT-GREATER-THAN:
//! `dx.abs() + dy.abs() > 4.0` promotes pending→active; `== 4.0` does NOT
//! (still click-tolerance). This file pins the boundary exactly + as a property:
//! the promotion predicate the runtime applies is EXACTLY `manhattan > 4.0`.
//!
//! Mutation guard: flipping `>` to `>=`, or changing the constant 4.0 to any
//! other value, is caught here — the at-boundary cases (manhattan exactly 4.0)
//! and just-above (4.0 + ε) bracket the constant + the comparator tightly.
//!
//! Driven through the production `Runtime::dispatch_event` MouseDown→MouseMove
//! arm; observable witness is whether `drag::start` fired.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::TestSubscriber;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use proptest::prelude::*;

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

/// Full-viewport drag source so MouseDown anywhere records a pending drag.
struct FullSource;
impl Renderable for FullSource {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FullSource {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FullSource"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.drag_source(
            openapp_widget::DragSourceDecl::<NoteId>::new(
                move |_p: openapp_geo::space::Point<openapp_geo::space::Local>| NoteId(1),
            )
            .ghost(|_: &openapp_style::Theme| openapp_widget::DragGhost::Default),
        );
    }
}

use openapp_paint::test_support::mock::MockPainter;
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};
const PRESS: Point = openapp_geo::space::Point::new(200.0, 200.0);

fn none() -> Modifiers {
    Modifiers::NONE
}

/// Press at PRESS, then move by (dx, dy); return whether a drag::start fired.
fn drag_started_after_delta(window_raw: u64, dx: f32, dy: f32) -> bool {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
            let (root_id, _h) = rt.arena_mut().insert_dyn(Box::new(FullSource));
            rt.set_root(root_id);
            let mut painter = MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut painter);

            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: PRESS,
                    button: MouseButton::Left,
                    modifiers: none(),
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(PRESS.x + dx, PRESS.y + dy),
                    modifiers: none(),
                }
                .build(),
            );
            subscriber.count_events_named("drag::start") >= 1
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=the 4px Manhattan threshold is STRICT >: exactly 4.0 does NOT promote, 4.0+ε does — pins DRAG_THRESHOLD_PX=4.0 + the `>` comparator against >= / constant mutation
#[test]
fn threshold_is_strict_greater_than_four_pixels() {
    // Exactly on the boundary (single-axis): 4.0 must NOT promote.
    assert!(
        !drag_started_after_delta(801, 4.0, 0.0),
        "manhattan == 4.0 (single-axis) MUST NOT promote (threshold is strict >)"
    );
    // Just above: 4.0 + a clear epsilon must promote.
    assert!(
        drag_started_after_delta(802, 4.5, 0.0),
        "manhattan 4.5 (> 4.0) MUST promote"
    );
    // Single-axis just below boundary.
    assert!(
        !drag_started_after_delta(803, 3.5, 0.0),
        "manhattan 3.5 (< 4.0) MUST NOT promote"
    );
    // Diagonal exactly on boundary: 2.0 + 2.0 == 4.0 → NO promote.
    assert!(
        !drag_started_after_delta(804, 2.0, 2.0),
        "diagonal manhattan 2+2 == 4.0 MUST NOT promote"
    );
    // Diagonal just above: 3.0 + 1.5 == 4.5 → promote.
    assert!(
        drag_started_after_delta(805, 3.0, 1.5),
        "diagonal manhattan 3+1.5 == 4.5 (> 4.0) MUST promote"
    );
    // Negative deltas use abs(): -5.0 single-axis → manhattan 5.0 → promote.
    assert!(
        drag_started_after_delta(806, -5.0, 0.0),
        "negative single-axis delta uses abs(); manhattan 5.0 MUST promote"
    );
    // Zero motion: no promotion.
    assert!(
        !drag_started_after_delta(807, 0.0, 0.0),
        "zero motion MUST NOT promote"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=property; mechanism=for arbitrary (dx,dy), drag::start fires IFF |dx|+|dy| > 4.0 — the promotion predicate is EXACTLY manhattan>threshold over the whole plane (excluding a tiny float-tolerance band around the boundary)
proptest! {
    #![proptest_config(ProptestConfig::with_cases(120))]

    #[test]
    fn promotion_matches_manhattan_gt_threshold(
        dx in -50.0f32..50.0,
        dy in -50.0f32..50.0,
    ) {
        let manhattan = dx.abs() + dy.abs();
        // Skip a tiny band around the exact boundary to avoid f32 rounding
        // ambiguity (the boundary itself is pinned exactly by the unit test
        // above using representable values like 4.0 / 4.5).
        prop_assume!((manhattan - 4.0).abs() > 0.01);

        let started = drag_started_after_delta(808, dx, dy);
        let expected = manhattan > 4.0;
        prop_assert_eq!(
            started, expected,
            "delta=({},{}) manhattan={} → expected promotion={}, got {}",
            dx, dy, manhattan, expected, started
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=mechanism-witness; mechanism=once promoted, additional MouseMoves do NOT re-emit drag::start (the pending carrier was cleared at promotion) — pins the "promote exactly once per press" invariant
#[test]
fn promotion_fires_start_at_most_once_per_press() {
    let count = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(809).unwrap()));
            let (root_id, _h) = rt.arena_mut().insert_dyn(Box::new(FullSource));
            rt.set_root(root_id);
            let mut painter = MockPainter::default();
            rt.tick(&[], VIEWPORT, &mut painter);

            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: PRESS,
                    button: MouseButton::Left,
                    modifiers: none(),
                    click_count: 1,
                }
                .build(),
            );
            // Several moves, all past threshold.
            for off in [10.0_f32, 20.0, 30.0, 40.0] {
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(PRESS.x + off, PRESS.y),
                        modifiers: none(),
                    }
                    .build(),
                );
            }
            subscriber.count_events_named("drag::start")
        })
    });
    assert_eq!(
        count, 1,
        "drag::start must fire EXACTLY once per press even across many \
         past-threshold MouseMoves (the pending carrier is cleared at promotion)"
    );
}
