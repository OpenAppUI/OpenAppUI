//! P3.3 T2 — Active mousedown/mouseup transition.
//!
//! **Producer 1:** `UiEvent::MouseDown { button: Left, pos, .. }` inside
//! a widget's bounds → sets [`openapp_widget::pseudo::ACTIVE`].
//! **Producer 2:** `UiEvent::MouseUp { button: Left, .. }` → clears
//! ACTIVE on the press target.
//!
//! **Consumer:** T2 transition arm in `Runtime::dispatch_event`. The
//! arm uses `mouse_down_target` to remember the press target so
//! MouseUp clears ACTIVE on the right widget (Pitfall 3 — release
//! outside the press target still clears ACTIVE on the press target,
//! not on the MouseUp hit-test target).
//!
//! **Phase 4.2 P4.2.3 re-point.** The wake observable re-points from the
//! `repaint_request` closure fire-count to the framework's own one-state
//! pending-work channel (`SignalRuntime::has_pending()`): each ACTIVE
//! transition (set on MouseDown, clear on MouseUp) is isolated with a
//! `flush()` and observed as `has_pending() == true`. The ACTIVE-bit
//! assertions are unchanged.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{pseudo, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, text};

use openapp_widgets_testkit::on_main;

// Retained (with the `#[allow(dead_code)]` gate) so the
// `Renderable`/`Widget`/`LayoutCtx`/`PaintCtx`/
// `BoxConstraints`/`EventResult` imports stay live after the rewrite
// migrated the test body to a `column().child(text(..)).child(text(..))`
// two-leaf tree. The pre-rewrite single-widget shape could not
// differentially exercise Pitfall 3 (release outside the press target),
// because the lone widget made the MouseUp hit-test target and the
// press target COINCIDE; a perturbed MouseUp arm that hit-tested the
// release `pos` would clear ACTIVE on the same id and the test stayed
// green. The two-leaf tree below gives disjoint bounds so the
// press-target indirection is exercised.
#[allow(dead_code)]
struct ActivatableWidget;

impl Renderable for ActivatableWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ActivatableWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn seam_pseudo_state_active_set_on_mouse_down_cleared_on_mouse_up() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // P4.2.3 — `Runtime::new` no longer takes a repaint closure;
            // the wake observable is `SignalRuntime::has_pending()`.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(33).unwrap()));

            // **Pitfall 3 oracle (strengthened).** A two-leaf tree whose
            // children get DISJOINT bounds via the production layout pass.
            // `column()` vertically stacks the two `text(..)` leaves: leaf A
            // sits above leaf B, so a MouseDown over A and a MouseUp over B
            // hit-test to DISTINCT ids. The pre-rewrite single-widget shape
            // collapsed press-target and release-target into the same id,
            // making Pitfall 3 (ACTIVE cleared on the REMEMBERED press
            // target regardless of release position, ARCH §8.4.1 L2676)
            // structurally untestable.
            let body = runtime.scope_run(|| column().child(text("leaf-a")).child(text("leaf-b")));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Resolve the two leaf ids + their disjoint bounds (the
            // canonical Layout→Bounds observation per
            // `seam_bounds_to_paint.rs`).
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut child_ids);
            assert_eq!(child_ids.len(), 2, "column registered two leaf children");
            let a_id = child_ids[0];
            let b_id = child_ids[1];
            assert_ne!(a_id, b_id, "the two leaves are distinct arena ids");

            let a_rect = runtime
                .bounds_for_test_support()
                .get(a_id)
                .expect("leaf A bounded");
            let b_rect = runtime
                .bounds_for_test_support()
                .get(b_id)
                .expect("leaf B bounded");
            // Sanity: the two leaves do not overlap (column stacks them) —
            // load-bearing for the press/release distinctness below.
            assert!(
                a_rect.origin.y + a_rect.size.height <= b_rect.origin.y
                    || b_rect.origin.y + b_rect.size.height <= a_rect.origin.y,
                "column leaves must be vertically disjoint: A={:?} B={:?}",
                a_rect,
                b_rect
            );
            // Pre: pending-work channel drained so the set transition's wake
            // is isolated.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 T2 pre: pending-work channel must be drained pre-dispatch"
            );

            let a_center = Point::new(
                a_rect.origin.x + a_rect.size.width / 2.0,
                a_rect.origin.y + a_rect.size.height / 2.0,
            );
            let b_center = Point::new(
                b_rect.origin.x + b_rect.size.width / 2.0,
                b_rect.origin.y + b_rect.size.height / 2.0,
            );

            // Pre: both leaves' ACTIVE bits clear.
            assert_eq!(
                runtime.arena().pseudo_state_bits(a_id) & pseudo::ACTIVE,
                0,
                "P3.3 T2 pre: A's ACTIVE bit must be clear"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(b_id) & pseudo::ACTIVE,
                0,
                "P3.3 T2 pre: B's ACTIVE bit must be clear"
            );

            // (1) MouseDown over leaf A → A's ACTIVE set.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: a_center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );

            // Post-MouseDown: ACTIVE set, and the transition woke via the
            // framework's own pending-work channel (the T2 ACTIVE-set arm is
            // what arms has_pending()).
            assert_ne!(
                runtime.arena().pseudo_state_bits(a_id) & pseudo::ACTIVE,
                0,
                "P3.3 T2 — MouseDown over leaf A MUST set A's ACTIVE bit"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(b_id) & pseudo::ACTIVE,
                0,
                "P3.3 T2 — MouseDown over A must NOT touch B's ACTIVE bit"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T2 (P4.2.3) — MouseDown ACTIVE transition MUST wake via \
                 SignalRuntime::has_pending(), not the repaint_request closure."
            );

            // Isolate the ACTIVE-clear transition: drain the set wake.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 T2: pending-work channel drained between set and clear"
            );

            // (2) MouseUp over leaf B (OUTSIDE A's bounds). Pitfall 3:
            // ACTIVE must be cleared on the REMEMBERED press target A —
            // NOT on the MouseUp hit-test target B.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: b_center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            // A's ACTIVE cleared even though the release landed over B
            // (Pitfall 3). A perturbed MouseUp arm that hit-tested the
            // release `pos` would clear ACTIVE on B (a no-op — B was never
            // ACTIVE), leaving A's ACTIVE bit STUCK SET → this assertion
            // goes RED.
            assert_eq!(
                runtime.arena().pseudo_state_bits(a_id) & pseudo::ACTIVE,
                0,
                "P3.3 T2 (Pitfall 3) — MouseUp MUST clear ACTIVE on the press \
                 target A even though the release landed over B (release \
                 position is irrelevant; the REMEMBERED press target is what \
                 clears). Mutation target: hit-test the MouseUp `pos` instead \
                 of `mouse_down_target` in runtime.rs's T2 MouseUp arm — A's \
                 ACTIVE bit stays STUCK SET and this FAILS RED."
            );
            // B's ACTIVE was never set (the release target is NOT activated).
            assert_eq!(
                runtime.arena().pseudo_state_bits(b_id) & pseudo::ACTIVE,
                0,
                "P3.3 T2 — the release-target leaf B was NEVER activated; \
                 MouseUp does not SET ACTIVE on the release target"
            );
            // The MouseUp ACTIVE-clear must wake via the pending-work
            // channel, isolated from the set wake by the intervening flush.
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T2 — MouseUp clearing ACTIVE MUST wake via \
                 SignalRuntime::has_pending() (the one-state pending-work \
                 channel), not the repaint_request closure."
            );
        });
    });
}
