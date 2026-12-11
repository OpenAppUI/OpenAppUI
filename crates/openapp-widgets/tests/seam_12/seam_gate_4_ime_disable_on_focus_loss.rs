// SEAM-GATE #4: IME disable (§9.4): winit Ime::Disabled / focus-loss never drives
// ImeStateMachine::on_disabled in production — ARCH §9.4 — RED until migration
// (architectural_debt.md).
//
//! Behavioral RED ship-gate for the incomplete IME-disable migration.
//!
//! # Canonical path (the spec — ARCH §9.4)
//!
//! ARCH §9.4 specifies that when keyboard focus leaves an editable widget
//! (the OS emits `winit::event::Ime::Disabled`, and/or the window emits a
//! focus-loss), the runtime's per-window
//! [`openapp_platform::ImeStateMachine`] is driven through
//! [`openapp_platform::ImeStateMachine::on_disabled`], which transitions
//! the machine back to [`openapp_platform::ImeState::Idle`] and clears any
//! in-flight preedit decoration. "Disabled" is a *transition* (focus loss →
//! `Idle`), not a third state (see `ime.rs` module docs + the transition
//! table at `ime.rs` lines 133-146: `Composing | on_disabled() | Idle |
//! Disabled`).
//!
//! # What is unwired today (evidence at HEAD)
//!
//! * `crates/openapp-platform/src/event_translate.rs:341-343` — the winit
//!   `Ime::Disabled` arm is discarded (`TranslateOut::empty()`); it never
//!   becomes a `UiEvent`.
//! * `crates/openapp-platform/src/ime.rs:264-272` — `on_disabled()` is
//!   correct, but has ZERO production callers (only unit/fuzz tests call
//!   it; `grep on_disabled` over `crates/**/src` outside `ime.rs` yields
//!   nothing).
//! * `crates/openapp-widget/src/runtime.rs:3924` — the `UiEvent::FocusLost`
//!   dispatch arm ONLY performs drag-cancel; it never consults or resets
//!   the IME state machine. So a focus-loss while composing leaves the
//!   machine stuck in [`ImeState::Composing`].
//!
//! # Why this COMPILES today and FAILS today
//!
//! Both ends of the seam already exist as public production API: the
//! driving side ([`openapp_platform::App::on_event`] via
//! [`openapp_widget::WidgetApp`], `UiEvent::ImeComposition`,
//! `UiEvent::FocusLost`) and the sink ([`openapp_widget::Runtime::ime_state`]
//! reading the machine the runtime owns). Only the WIRING between
//! "FocusLost dispatched" and "`on_disabled()` called" is missing. The
//! test therefore type-checks against shipping symbols and FAILS its final
//! assertion (the machine stays `Composing` after focus-loss). When the
//! migration wires the FocusLost arm to call
//! `ime_state_machine.on_disabled()`, this turns GREEN.
//!
//! # No-shortcut discipline
//!
//! This test drives ONLY production-path events: a real `MouseDown` to
//! focus the field (no `Runtime::focus_mut().focus(...)`), a real
//! `ImeComposition` to enter `Composing`, then a real `FocusLost`. No
//! programmatic IME-state mutation. The seam under test is the exact
//! production codepath a real "user types into a field, then the window
//! loses focus" flow traverses.
//!
//! Harness mirrors the sibling C2 boundary test
//! (`tests/seam_edge_c2_click_during_ime_composing.rs`): a singleton main-
//! thread worker (winit/AppKit affinity), a `MockPainter`, a real
//! `WidgetApp` over a `TextField`, and post-dispatch readback via
//! `app.runtime_mut(WindowId::MAIN).ime_state()`.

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

/// **SEAM #4 — focus-loss while composing must drive `on_disabled()` and
/// reset the IME state machine to `Idle`.**
///
/// Scenario (all production-path events):
///   1. `MouseDown`/`MouseUp` over a `TextField` → production focus.
///   2. `ImeComposition` preedit "こん" → state machine enters `Composing`.
///   3. `FocusLost` → the canonical wiring (ARCH §9.4) calls
///      `ImeStateMachine::on_disabled()`, returning the machine to `Idle`.
///
/// Canonical assertion: after the focus-loss, `runtime.ime_state()` is
/// [`ImeState::Idle`].
///
/// **RED today:** the `UiEvent::FocusLost` dispatch arm
/// (`runtime.rs:3924`) only cancels in-flight drags; it never calls
/// `on_disabled()`. So the machine stays `Composing` and this assertion
/// fails. The test turns GREEN when the migration wires FocusLost (and the
/// translated `Ime::Disabled`) to `ImeStateMachine::on_disabled()`.
#[test]
fn seam_gate_4_focus_loss_while_composing_resets_ime_state_to_idle() {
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

        // Step 1 — production-path focus via a real click (no programmatic
        // focus call).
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
        // UTF-8). The state machine transitions Idle → Composing.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "こん".into(),
                cursor: Some((0, 6)),
            },
        );

        // Precondition sanity: the machine is Composing before focus-loss.
        // (If this ever stops holding, the test's premise is broken and we
        // want to know — it is NOT the RED assertion.)
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert!(
                matches!(runtime.ime_state(), ImeState::Composing { .. }),
                "precondition: IME state machine must be Composing after a \
                 preedit was dispatched to the focused field; got {:?}",
                runtime.ime_state()
            );
        }

        // Step 3 — the window loses focus mid-compose (winit Ime::Disabled /
        // WindowEvent::Focused(false) both land here as a production
        // UiEvent::FocusLost).
        let _ = app.on_event(WindowId::MAIN, &UiEvent::FocusLost);

        // Drive a paint pass so any post-event flush completes.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── CANONICAL ASSERTION (RED until the migration wires FocusLost
        //    → ImeStateMachine::on_disabled per ARCH §9.4) ──────────────
        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "SEAM #4 (ARCH §9.4): a focus-loss while composing MUST drive \
             ImeStateMachine::on_disabled() and return the machine to Idle. \
             At HEAD the UiEvent::FocusLost dispatch arm (runtime.rs:3924) \
             only cancels in-flight drags and never resets the IME state \
             machine, so the machine stays Composing — RED until the \
             migration wires FocusLost (and the discarded winit \
             Ime::Disabled at event_translate.rs:341-343) to on_disabled()."
        );

        // Corollary: window focus loss COMMITS the in-flight preedit, the
        // same outcome as an intra-window focus move (one helper on every
        // platform), and leaves no marked range behind.
        assert_eq!(
            handle.text(),
            "こん",
            "SEAM #4 corollary: a window focus loss commits the in-flight \
             preedit into the field's text model. Got field text = {:?}.",
            handle.text()
        );
        assert_eq!(
            handle.composition_range(),
            None,
            "SEAM #4 corollary: the committed preedit is no longer marked"
        );
    });
}
