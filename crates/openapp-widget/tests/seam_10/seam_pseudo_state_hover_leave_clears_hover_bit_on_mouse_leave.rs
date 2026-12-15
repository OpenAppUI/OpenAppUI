//! P3.3 T1 (second half) — Hover LEAVE transition.
//!
//! **Producer 1:** `UiEvent::MouseMove` to set HOVER (T1 enter).
//! **Producer 2:** `UiEvent::MouseLeave` (window-level).
//!
//! **Consumer:** T1 transition arm — on `MouseLeave`, clears HOVER on
//! the currently-tracked `hovered_widget` and resets the sidecar to
//! `None`. Fires `mark_paint_dirty` exactly once on the cleared
//! widget.
//!
//! **Phase 4.2 P4.2.3 re-point.** The wake observable re-points from the
//! `repaint_request` closure fire-count to the framework's own one-state
//! pending-work channel (`SignalRuntime::has_pending()`): each HOVER
//! transition (enter, then leave) is isolated with a `flush()` and
//! observed as `has_pending() == true`. The HOVER-bit assertions are
//! unchanged.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{pseudo, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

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
fn seam_pseudo_state_hover_leave_clears_hover_bit_on_mouse_leave() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // P4.2.3 — `Runtime::new` still needs a closure, but it is no
            // longer the wake; the wake observable is `has_pending()`.

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(32).unwrap()));
            let (id, _h) = runtime.arena_mut().insert(Box::new(HoverableWidget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Step 1: MouseMove inside bounds → sets HOVER bit. Drain the
            // pending-work channel first so the enter transition's wake is
            // isolated.
            SignalRuntime::flush();
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(50.0, 50.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_ne!(
                runtime.arena().pseudo_state_bits(id) & pseudo::HOVER,
                0,
                "P3.3 T1 setup: HOVER must be set after MouseMove inside bounds"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T1 setup (P4.2.3): MouseMove → HOVER set wakes via has_pending()"
            );

            // Isolate the LEAVE transition: drain the enter wake first.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 T1: pending-work channel drained between enter and leave"
            );

            // Step 2: MouseLeave (window-level).
            let _ = runtime.dispatch_event(&UiEvent::MouseLeave);

            // Post-condition observable 1 — HOVER bit cleared.
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::HOVER,
                0,
                "P3.3 T1 — MouseLeave MUST clear HOVER bit on previously-hovered widget"
            );
            // Post-condition observable 2 (P4.2.3 re-point) — the
            // HOVER-clear transition wakes via the framework's own
            // pending-work channel, isolated from the enter wake by the
            // intervening flush().
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T1 — MouseLeave clearing HOVER MUST wake via \
                 SignalRuntime::has_pending() (the one-state pending-work \
                 channel), not the repaint_request closure."
            );
        });
    });
}
