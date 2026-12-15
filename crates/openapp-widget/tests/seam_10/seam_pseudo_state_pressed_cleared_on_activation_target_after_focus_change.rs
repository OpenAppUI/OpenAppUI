//! Bug "pressed-stuck" — the PRESSED pseudo-state must be cleared on the
//! ACTIVATION TARGET (the widget that received the PRESSED-set at the
//! Space/Enter KeyDown), NOT on whatever is focused at KeyUp time.
//!
//! **The bug.** The T5 transition arm in `Runtime::dispatch_event` sets
//! PRESSED keyed on the LIVE focused widget at KeyDown, and (before the
//! fix) cleared PRESSED by RE-READING the live focus at KeyUp. If focus
//! moves to another widget between the activation KeyDown and the
//! matching KeyUp, the ORIGINAL widget's PRESSED bit is never cleared —
//! it stays visually pressed forever.
//!
//! **Producer (KeyDown):** `UiEvent::KeyDown { key: Space | Enter, .. }`
//! while a keyboard-activatable widget is focused → sets
//! [`openapp_widget::pseudo::PRESSED`] on that widget and remembers it
//! as the activation target.
//! **Producer (KeyUp):** `UiEvent::KeyUp { key: Space | Enter, .. }` →
//! clears PRESSED on the REMEMBERED activation target.
//!
//! **Consumer:** T5 transition arms in `Runtime::dispatch_event`.
//!
//! The witness drives the real production path (`Runtime::dispatch_event`)
//! and reads the bit through the public `arena().pseudo_state_bits(id)`
//! accessor.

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

/// Build a runtime with two sibling activatable widgets A and B under a
/// plain focusable container root, laid out, with A focused. Returns the
/// runtime and the two widget ids.
fn build_two_button_runtime() -> (Runtime, openapp_widget::WidgetId, openapp_widget::WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(71).unwrap()));
    let (a, _ha) = runtime.arena_mut().insert(Box::new(ActivatableButton));
    let (b, _hb) = runtime.arena_mut().insert(Box::new(ActivatableButton));
    // A is the root (B is a detached sibling; both have pseudo-state
    // sidecars, which is all the T5 arm touches). The keyboard event
    // path resolves to the focused widget, so a single root suffices.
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
    (runtime, a, b)
}

/// THE BUG WITNESS — focus changes between KeyDown and KeyUp.
#[test]
fn seam_pressed_cleared_on_activation_target_after_focus_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, a, b) = build_two_button_runtime();

            assert_eq!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "pre: A's PRESSED bit must be clear"
            );

            // Space KeyDown while A is focused → A gets PRESSED.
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

            // Focus moves to B BEFORE the matching KeyUp (e.g. a Tab, a
            // programmatic focus(), or a focus_request from a handler).
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(b));
            // Settle the focus transition through the dispatch path.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(600.0, 600.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            // Space KeyUp — focus is now on B. The activation that began
            // on A MUST be released on A.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyUp {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            assert_eq!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "pressed-stuck: A's PRESSED bit MUST be cleared on KeyUp even \
                 though focus moved to B between the activation KeyDown and \
                 the matching KeyUp. The activation target (A), not the live \
                 focus (B), owns the release."
            );
            // B never received a KeyDown activation, so it must not have
            // acquired PRESSED.
            assert_eq!(
                runtime.arena().pseudo_state_bits(b) & pseudo::PRESSED,
                0,
                "pressed-stuck: B must not acquire PRESSED — it never received \
                 an activation KeyDown"
            );
        });
    });
}

/// REGRESSION GUARD — the ordinary same-focus press/release path stays
/// green: KeyDown sets PRESSED, KeyUp on the SAME focused widget clears it.
#[test]
fn seam_pressed_same_focus_press_release_still_clears() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, a, _b) = build_two_button_runtime();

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
                "Space KeyDown on focused A MUST set PRESSED"
            );

            // KeyUp with focus unchanged → clears PRESSED.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyUp {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(a) & pseudo::PRESSED,
                0,
                "Space KeyUp on the SAME focused widget MUST clear PRESSED"
            );
        });
    });
}
