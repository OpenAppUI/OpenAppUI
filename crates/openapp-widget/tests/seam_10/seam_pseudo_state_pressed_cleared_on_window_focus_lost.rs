//! Bug #9 "pressed-stuck-on-focus-lost" — the keyboard-activation PRESSED
//! pseudo-state must be cleared when the WINDOW loses focus mid-press, even
//! though no matching KeyUp ever arrives at this window.
//!
//! **The bug.** The wave-2 pressed-stuck fix clears PRESSED on the remembered
//! `pressed_activation_target` ONLY in the `UiEvent::KeyUp { Space | Enter }`
//! arm of `Runtime::dispatch_event`. The `UiEvent::FocusLost` arm cancels an
//! in-flight drag and drives IME-disabled, but does NOT clear the activation
//! target. When the window loses focus while an activation key is held, the OS
//! routes the eventual KeyUp to whatever window then has focus — so THIS
//! window's KeyUp arm never runs and its PRESSED bit sticks forever (the
//! button looks permanently depressed).
//!
//! **Producer (KeyDown):** `UiEvent::KeyDown { key: Space | Enter, .. }` while
//! a keyboard-activatable widget is focused → sets
//! [`openapp_widget::pseudo::PRESSED`] on that widget and remembers it as the
//! activation target.
//! **Producer (FocusLost):** `UiEvent::FocusLost` → must conservatively clear
//! PRESSED on the REMEMBERED activation target (no KeyUp will arrive).
//!
//! **Consumer:** the `UiEvent::FocusLost` arm in `Runtime::dispatch_event`.
//!
//! The witness drives the real production path (`Runtime::dispatch_event`) and
//! reads the bit through the public `arena().pseudo_state_bits(id)` accessor.
//! It deliberately does NOT deliver a matching KeyUp — that is the whole point
//! (the wave-2 tests cover focus moving WITHIN the window, where the KeyUp
//! still arrives).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{pseudo, EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetHandle};

use openapp_test_worker::on_main;

/// Activatable widget — focusable AND consents to keyboard activation
/// (mirror of `Button::activates_on_space_enter -> true`).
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

/// Build a runtime with a single activatable widget as the focused root,
/// laid out. Returns the runtime and the widget id.
fn build_button_runtime() -> (Runtime, openapp_widget::WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(91).unwrap()));
    let (a, _ha) = runtime.arena_mut().insert(Box::new(ActivatableButton));
    runtime.set_root(a);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(a));
    runtime.layout(Size {
        width: 200.0,
        height: 200.0,
    });
    // Pump a non-trigger event so the FOCUS bookkeeping settles.
    let _ = runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(500.0, 500.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    (runtime, a)
}

/// THE BUG WITNESS — window focus lost mid-press, NO matching KeyUp.
#[test]
fn seam_pressed_cleared_on_window_focus_lost() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, a) = build_button_runtime();

            assert_eq!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "pre: A's PRESSED bit must be clear"
            );

            // Space KeyDown while A is focused → A gets PRESSED, and A is
            // remembered as the activation target.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            assert_ne!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "Space KeyDown on focused A MUST set A's PRESSED bit"
            );

            // The window loses focus WHILE the Space key is still held. The OS
            // will route the eventual KeyUp to whatever window then has focus,
            // so THIS window never sees a matching KeyUp. We deliver ONLY
            // FocusLost — no KeyUp.
            let _ = runtime.dispatch_event(&UiEvent::FocusLost);

            assert_eq!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "pressed-stuck-on-focus-lost: A's PRESSED bit MUST be cleared \
                 when the window loses focus mid-press. No matching KeyUp will \
                 arrive at this window (the OS routes it elsewhere), so the \
                 FocusLost arm must conservatively release the remembered \
                 activation target — otherwise the button stays visually \
                 depressed forever."
            );
        });
    });
}

/// REGRESSION GUARD — a FocusLost with NO prior activation KeyDown is a clean
/// no-op (the `take()` finds no remembered target; nothing is touched and no
/// stray PRESSED bit appears).
#[test]
fn seam_focus_lost_without_prior_activation_is_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, a) = build_button_runtime();

            assert_eq!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "pre: A's PRESSED bit must be clear"
            );

            // FocusLost with no activation in flight.
            let _ = runtime.dispatch_event(&UiEvent::FocusLost);

            assert_eq!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "FocusLost with no prior activation KeyDown must not set or \
                 leave any PRESSED bit"
            );
        });
    });
}
