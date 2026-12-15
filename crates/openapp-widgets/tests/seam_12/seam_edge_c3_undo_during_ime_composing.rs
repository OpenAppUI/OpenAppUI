//! **P1.10.4 / SA58 — C3 boundary test:** undo while IME composing.
//!
//! **Producer:** [`openapp_platform::UiEvent::ImeComposition`] (preedit
//! arrives at the runtime while a TextField is focused) followed by
//! [`openapp_platform::UiEvent::KeyDown`] with `Key::Character("z")`
//! and `modifiers.cmd = true` — the canonical macOS Cmd+Z undo
//! shortcut, issued mid-composition BEFORE a corresponding
//! [`openapp_platform::UiEvent::ImeCommit`] is observed.
//!
//! **Consumer:** [`openapp_widget::Runtime::dispatch_event`] — the
//! KeyDown intercept block at `runtime.rs:552-617` is reached BEFORE
//! the generic three-phase walk; Cmd+Z falls through the intercept
//! (no Cmd+Z arm there) into the three-phase dispatcher; the focused
//! TextField's `handle_key_down` arm at `text_field.rs:1026-1042`
//! consumes Cmd+Z via `try_undo_via_any`. The per-runtime
//! `ImeStateMachine` at `runtime.rs:182` is touched by the IME
//! dispatcher only — NOT by the undo path.
//!
//! **Post-condition observable (the contract this test PINS).**
//! Cmd+Z mid-composition MUST:
//!   1. Reset the runtime's `ImeStateMachine` to `ImeState::Idle`
//!      (the preedit is discarded).
//!   2. NOT spuriously mutate the bound model (the EditHistory undo
//!      stack at entry-time is empty; undo on an empty stack is a
//!      no-op; model stays empty).
//!
//! # The defect this seam guards against (SA58 / C3 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 428-431) pins the macOS-native
//! behavior: "press Cmd+Z mid-preedit; assert `ImeStateMachine` is
//! reset to `Idle` (preedit discarded) AND no spurious model
//! mutation occurs."
//!
//! Pre-P1.10.4 boundary coverage existed for the IME dispatcher
//! (`tests/p2_6_ime_dispatcher.rs`) and for Cmd+Z undo
//! (`tests/sa23_keyboard_shortcuts.rs`), but no test exercised the
//! INTERACTION: Cmd+Z arriving while ImeStateMachine is Composing.
//! The two state machines (ImeStateMachine + EditHistory undo stack)
//! could silently desynchronize — e.g., a refactor that fed Cmd+Z's
//! KeyDown event through the IME dispatcher instead of the focus
//! dispatcher would cause the preedit to be retained across an undo,
//! producing user-visible "the preedit text is still showing but the
//! model is empty" mojibake. C3 pins the contract from the public
//! API.
//!
//! # Status under v0.1
//!
//! v0.1's KeyDown intercept block (`runtime.rs:552-617`) processes
//! FindBar shortcuts + Tab + Esc; it does NOT have a Cmd+Z arm —
//! Cmd+Z falls through to the three-phase dispatcher. The
//! `ImeStateMachine` is touched ONLY by the IME dispatch arm
//! (`runtime.rs:634-650`). Cmd+Z passes through to the focused
//! TextField's `handle_key_down` — and the TextField's undo path
//! NEVER touches the runtime's IME state machine. Result: under
//! v0.1, the IME state machine stays in Composing AFTER Cmd+Z. This
//! is a defect, but the card frames C3 as test-only initially same
//! as C2 — the test pins the contract; a follow-up fixer wires the
//! IME-state-reset into the Cmd+Z path (most-likely at
//! `Runtime::dispatch_event` KeyDown intercept, mirroring P1.10.0
//! SA50's Tab arm shape).
//!
//! # No-shortcut discipline
//!
//! This test drives only the production-path event sequence (click →
//! preedit → Cmd+Z). No direct `runtime.ime_state_machine` access
//! (it's `pub(crate)` anyway); the test observes via
//! [`openapp_widget::Runtime::ime_state`].

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, ImeState, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ── Singleton-worker harness ────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
fn widget_centroid(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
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

/// **C3 — Cmd+Z mid-composition resets ImeStateMachine to Idle without
/// spurious model mutation.** Click TextField; begin preedit; press
/// Cmd+Z; assert (a) `runtime.ime_state() == ImeState::Idle`; (b) the
/// model text stays empty (no spurious mutation from the undo path).
///
/// **Status (P1.10.4 ship state):** if this test fails on v0.1, it is
/// gated `#[ignore]` with a load-bearing rustdoc anticipating the
/// follow-up fixer (mirror of C2 — same pattern). The test surface
/// pins the contract; the fixer wires Cmd+Z to reset the IME state
/// machine.
#[test]
fn seam_edge_c3_undo_during_ime_composing_resets_ime_to_idle() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);
        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_id = handle
            .widget_id()
            .expect("TextField must have a WidgetId after WidgetApp::new");

        // Step 1 — Click to focus (production-path; no programmatic
        // focus call).
        let click_pos = widget_centroid(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // Step 2 — Drive a preedit. IME state machine transitions
        // Idle→Composing. The model receives a marked composition
        // range via the IME facade.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "ka".into(),
                cursor: Some((0, 2)),
            },
        );

        // Pre-condition: IME state machine is now Composing.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert!(
                matches!(runtime.ime_state(), ImeState::Composing { .. }),
                "PRE: IME state machine must be in Composing after preedit. \
                 Got {:?}.",
                runtime.ime_state()
            );
        }

        // Step 3 — Press Cmd+Z mid-composition.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build(),
        );

        // Drive a paint pass so any post-event flush completes.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Post-condition 1: IME state machine reset to Idle.
        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "C3 contract: Cmd+Z mid-composition MUST reset the \
             ImeStateMachine to Idle (preedit discarded). Got \
             {:?}. v0.1 currently exhibits stale-Composing-state \
             across Cmd+Z; the fixer wires reset() into the Cmd+Z \
             intercept path.",
            runtime.ime_state()
        );

        // Post-condition 2: model text stays empty (no spurious
        // mutation). The undo stack at entry was empty (no typed
        // edits before composition started); undo on an empty stack
        // is a no-op.
        assert_eq!(
            handle.text(),
            "",
            "C3 contract: Cmd+Z mid-composition MUST NOT cause \
             spurious model mutation when the undo stack is empty. \
             Got {:?}.",
            handle.text()
        );
    });
}
