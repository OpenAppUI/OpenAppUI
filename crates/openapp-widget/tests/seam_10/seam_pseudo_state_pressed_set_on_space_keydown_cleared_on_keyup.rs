//! P3.3 T5 — Pressed Space/Enter on focused, keyboard-activatable
//! widget.
//!
//! **Producer 1:** `UiEvent::KeyDown { key: Space, .. }` while a
//! widget that returns `true` from `Widget::activates_on_space_enter()`
//! is focused → sets [`openapp_widget::pseudo::PRESSED`].
//! **Producer 2:** `UiEvent::KeyUp { key: Space, .. }` → clears
//! PRESSED.
//!
//! **Consumer:** T5 transition arm in `Runtime::dispatch_event`.
//!
//! **Phase 4.2 P4.2.3 re-point.** The wake observable re-points from the
//! `repaint_request` closure fire-count to the framework's own one-state
//! pending-work channel (`SignalRuntime::has_pending()`): each PRESSED
//! transition (set on Space KeyDown, clear on KeyUp) is isolated with a
//! `flush()` and observed as `has_pending() == true`. The PRESSED-bit
//! assertions are unchanged.
//!
//! # Why a custom widget?
//!
//! The test fixture has `activates_on_space_enter -> true` so the T5
//! arm fires. A focused TextField (which returns the default `false`)
//! would have Space inserted into its text model instead of triggering
//! the PRESSED bit — that's the Pitfall 6 contract.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{pseudo, EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};

use openapp_test_worker::on_main;

/// Activatable Button-shape widget — focusable AND consents to
/// keyboard activation (mirror of `Button::activates_on_space_enter -> true`).
struct ActivatableButton;

impl Renderable for ActivatableButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ActivatableButton {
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

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn activates_on_space_enter(&self) -> bool {
        true
    }
}

#[test]
fn seam_pseudo_state_pressed_set_on_space_keydown_cleared_on_keyup() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // P4.2.3 — `Runtime::new` still needs a closure, but it is no
            // longer the wake; the wake observable is `has_pending()`.

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(36).unwrap()));
            let (id, _h) = runtime.arena_mut().insert(Box::new(ActivatableButton));
            runtime.set_root(id);
            // Programmatically focus — bypass MouseDown to avoid
            // also tripping the ACTIVE arm.
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id));
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            // Pump a non-trigger event so the FOCUS arm picks up the
            // programmatic focus we set (the focus comparison runs
            // inside dispatch_event).
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::Point::new(500.0, 500.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            // Drain the pending-work channel after the warmup focus pump so
            // the PRESSED-set transition's wake is isolated.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 T5 pre: pending-work channel must be drained after the warmup"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::PRESSED,
                0,
                "P3.3 T5 pre: PRESSED bit must be clear"
            );

            // Producer 1: Space KeyDown on a focused, activatable
            // widget → PRESSED set.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );

            assert_ne!(
                runtime.arena().pseudo_state_bits(id) & pseudo::PRESSED,
                0,
                "P3.3 T5 — Space KeyDown on focused activatable widget MUST \
                 set PRESSED bit"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T5 (P4.2.3) — PRESSED-set transition MUST wake via \
                 SignalRuntime::has_pending(), not the repaint_request closure."
            );

            // Isolate the PRESSED-clear transition: drain the set wake.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 T5: pending-work channel drained between set and clear"
            );

            // Producer 2: Space KeyUp → PRESSED cleared.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyUp {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::PRESSED,
                0,
                "P3.3 T5 — Space KeyUp MUST clear PRESSED bit"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 T5 — PRESSED-clear transition MUST wake via \
                 SignalRuntime::has_pending() (the one-state pending-work \
                 channel), not the repaint_request closure."
            );
        });
    });
}
