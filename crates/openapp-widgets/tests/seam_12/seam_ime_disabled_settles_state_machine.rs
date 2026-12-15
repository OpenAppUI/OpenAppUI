//! Card EN-ime-enablement-lifecycle — a `UiEvent::ImeDisabled` mid-composition
//! settles the framework `ImeStateMachine` and clears the model marker.
//!
//! # The seam
//!
//! When the OS IME service DEACTIVATES the input context (winit
//! `Ime::Disabled`), `event_translate` now surfaces a
//! [`openapp_platform::UiEvent::ImeDisabled`], and the runtime's IME
//! pre-dispatch arm drives the per-window
//! [`openapp_platform::ImeStateMachine`] through `on_disabled()` — returning it
//! to [`openapp_platform::ImeState::Idle`] and CANCELLING (not committing) any
//! in-flight marked preedit. Before this card the winit `Ime::Disabled` arm was
//! discarded (`event_translate.rs` → `TranslateOut::empty()`), so a
//! mid-composition OS disable left the machine stuck `Composing` and the
//! blurred field's marked composition range dangling.
//!
//! # No-shortcut discipline
//!
//! Drives ONLY production-path events over a REAL `WidgetApp` wrapping a real
//! `TextField`: a `MouseDown`/`MouseUp` to focus (no programmatic
//! `Runtime::focus_mut().focus`), a real `ImeComposition` to enter `Composing`,
//! then the real `UiEvent::ImeDisabled`. Readback is via
//! `app.runtime_mut(WindowId::MAIN).ime_state()` and `handle.text()` — the
//! machine state + the committed model, never a source string.
//!
//! Harness mirrors the sibling focus-loss gate
//! (`tests/seam_gate_4_ime_disable_on_focus_loss.rs`): a singleton main-thread
//! worker (winit/AppKit affinity), a `MockPainter`, and post-dispatch readback.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ── Singleton main-thread worker (winit/AppKit thread affinity) ─────────

use openapp_widgets_testkit::on_main;

// ── Null painter (drives layout/paint without a Skia surface) ───────────

use openapp_paint::test_support::mock::MockPainter;
fn widget_centroid(app: &mut WidgetApp, widget_id: WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// **The canonical assertion.** A `UiEvent::ImeDisabled` while composing MUST
/// drive `ImeStateMachine::on_disabled()`, returning the machine to `Idle`, and
/// drop the in-flight preedit WITHOUT committing it (the model stays empty).
///
/// AP#18: reverting the runtime's `UiEvent::ImeDisabled` dispatch arm (or the
/// `event_translate` `Ime::Disabled` → `ImeDisabled` translation) leaves the
/// machine `Composing` → RED.
#[test]
fn ime_disabled_while_composing_settles_machine_and_clears_marker() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        // A single focusable TextField with an empty model.
        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let field = builder.build();

        let body = || WidgetApp::root(field);
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 48.0,
        };
        let mut painter = MockPainter::default();
        // First draw lays out + assigns bounds so the centroid hit-test
        // resolves to the field.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_id = handle
            .widget_id()
            .expect("field must have a WidgetId after WidgetApp::new + draw");

        // Step 1 — production-path focus via a real click.
        let click = widget_centroid(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // Step 2 — drive an IME preedit "こん" (Japanese hiragana, 6 bytes
        // UTF-8). The state machine transitions Idle → Composing and the
        // model carries a marked composition range.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "こん".into(),
                cursor: Some((0, 6)),
            },
        );

        // Precondition sanity: the machine is Composing before the disable.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert!(
                matches!(runtime.ime_state(), ImeState::Composing { .. }),
                "precondition: the IME state machine must be Composing after a \
                 preedit was dispatched to the focused field; got {:?}",
                runtime.ime_state()
            );
        }

        // Step 3 — the OS IME service disables the context mid-compose (winit
        // Ime::Disabled → UiEvent::ImeDisabled).
        let _ = app.on_event(WindowId::MAIN, &UiEvent::ImeDisabled);

        // Drive a paint pass so any post-event flush completes.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── CANONICAL ASSERTIONS ────────────────────────────────────────
        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "a UiEvent::ImeDisabled while composing MUST drive \
             ImeStateMachine::on_disabled() and return the machine to Idle"
        );

        // The in-flight preedit is dropped WITHOUT an implicit commit — the
        // model marker is cleared and the committed text stays empty.
        assert_eq!(
            handle.text(),
            "",
            "on_disabled drops the in-flight preedit without committing it, so \
             the field's text model stays empty; got {:?}",
            handle.text()
        );
    });
}
