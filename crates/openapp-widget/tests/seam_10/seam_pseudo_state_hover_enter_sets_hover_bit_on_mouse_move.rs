//! P3.3 T1 boundary test — Hover ENTER transition arm.
//!
//! **Producer:** synthetic `UiEvent::MouseMove { pos, .. }` whose
//! position lies inside a widget's [`openapp_widget::test_support::WidgetBounds`]
//! entry.
//!
//! **Consumer:** the runtime's T1 transition arm in
//! `Runtime::dispatch_event` — sets [`openapp_widget::pseudo::HOVER`]
//! on the leaf-most widget under the cursor and fires
//! `mark_paint_dirty`.
//!
//! **Assertion:** post-dispatch,
//! `arena.pseudo_state_bits(id) & pseudo::HOVER != 0` AND the framework's
//! OWN pending-work channel registers the owed paint
//! (`SignalRuntime::has_pending() == true`).
//!
//! Per P3.3 AP#9 mutation-resistance: reverting the
//! `set_pseudo_state_bit(id, HOVER, true)` call in the T1 arm makes
//! this test fail RED (the HOVER bit assertion).
//!
//! **Phase 4.2 P4.2.3 re-point.** Pre-P4.2.3 `mark_paint_dirty` woke the
//! loop by firing the per-window `repaint_request` closure, so this test
//! installed a counter-capturing `Rc<dyn Fn()>` and asserted it fired
//! exactly once per HOVER transition. P4.2.3 reroutes that wake off the
//! closure onto the framework's own one-state pending-work channel
//! (`SignalRuntime::mark_pending_paint` → `has_pending()`), so the wake
//! observable re-points from "closure fired once" to "`has_pending()`
//! true after the transition". The HOVER-bit assertion (the AP#9
//! mutation-resistance witness) is UNCHANGED. The closure is still
//! constructed (`Runtime::new` requires one) but is no longer the wake.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{pseudo, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Minimal focusable widget for the T1 test. Renderable returns a
/// fixed 100x100 size; paint is a no-op; `handle` defaults to
/// Ignored on all events.
struct HoverableWidget;

impl Renderable for HoverableWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for HoverableWidget {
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
fn seam_pseudo_state_hover_enter_sets_hover_bit_on_mouse_move() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Producer side — `Runtime::new` still requires a repaint
            // closure, but post-P4.2.3 `mark_paint_dirty` no longer fires
            // it (the wake reroutes to `SignalRuntime::mark_pending_paint`
            // → `has_pending()`). We keep a no-op closure here; the wake
            // observable is `SignalRuntime::has_pending()`.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(31).unwrap()));
            let (id, _h) = runtime.arena_mut().insert(Box::new(HoverableWidget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Pre-condition: HOVER bit is 0, and the pending-work channel
            // is drained (flush so the transition's wake is isolated).
            SignalRuntime::flush();
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::HOVER,
                0,
                "P3.3 T1 pre-condition: HOVER bit must be clear before any MouseMove"
            );
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 T1 pre-condition: pending-work channel must be drained pre-dispatch"
            );

            // Consumer side — MouseMove at (50, 50), inside the
            // widget's [0,0]–[100,100] bounds.
            let move_in = openapp_platform::input_recipe::MouseMove {
                pos: Point::new(50.0, 50.0),
                modifiers: Modifiers::NONE,
            }
            .build();
            let _ = runtime.dispatch_event(&move_in);

            // Post-condition observable 1 — HOVER bit is set.
            assert_ne!(
                runtime.arena().pseudo_state_bits(id) & pseudo::HOVER,
                0,
                "P3.3 T1 — MouseMove inside widget bounds MUST set HOVER bit"
            );
            // Post-condition observable 2 (P4.2.3 re-point) — the HOVER
            // transition woke via the framework's OWN pending-work channel.
            // has_pending() reads dirty_signals/computations + the P4.2.3
            // pending-paint flag; it does NOT read the needs_redraw
            // band-aid, so this is band-aid-immune.
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T1 — MouseMove that triggers HOVER transition MUST \
                 wake via SignalRuntime::has_pending() (the one-state \
                 pending-work channel), not the repaint_request closure."
            );
        });
    });
}
