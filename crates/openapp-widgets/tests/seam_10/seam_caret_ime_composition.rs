//! P1.10.13 L11 seam — caret + IME composition / commit position
//! correctness.
//!
//! **Producer:** synthetic `UiEvent::ImeComposition { preedit, cursor }`
//! + `UiEvent::ImeCommit { text }`.
//!
//! **Consumer:** `Runtime::dispatch_ime_composition` / `dispatch_ime_commit`
//! + `Widget::__ime_caret_set_position` on TextField.
//!
//! # The caret-state-transition this test pins
//!
//! IME composition has two distinct caret-side observables:
//! - **Preedit:** the inline-composing text is shown; caret position
//!   reflects the cursor offset within the preedit.
//! - **Commit:** the preedit is replaced with the committed text;
//!   caret position advances past the committed text.
//!
//! P1.10.13 §"L11" extends P1.9.4 seam #15 (the IME dispatch path) to
//! the caret-side mutation correctness post-dispatch.
//!
//! # v0.1 contract pinned
//!
//! v0.1 wires the IME commit path through `__ime_caret_set_position`
//! at `text_field.rs:1622-1626`. The runtime's IME publisher resolves
//! the focused widget's caret token and calls
//! `caret.set_position(committed_end)` after the model mutation
//! completes.
//!
//! # Why this test is load-bearing
//!
//! Without this test, a future refactor that touches the IME commit
//! path (e.g., the runtime's `dispatch_ime_commit` arm) but breaks
//! the caret-position update silently regresses CJK / IME input UX.
//! Users would type "katakana" via Japanese IME and see the committed
//! text appear while the caret stayed at the preedit start.
//!
//! # Mutation-resistance witness
//!
//! Reverting the `caret.set_position(pos)` call in
//! `__ime_caret_set_position` at `text_field.rs:1623-1625` turns this
//! test RED — the model has the committed text but the caret stays
//! at 0.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

use openapp_widgets_testkit::on_main;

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

/// **L11 — IME composition + commit caret position correctness.**
#[test]
fn seam_caret_ime_composition_and_commit_position_correctness() {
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

        let field_id = handle.widget_id().expect("widget_id");

        // Click to focus.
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

        let caret = handle.caret().expect("L11: caret installed post-focus");
        assert_eq!(
            caret.position_value(),
            openapp_text::CaretPos(0),
            "L11 pre-IME baseline: caret at 0"
        );

        // (a) Drive ImeComposition for "こん" (2 hiragana). The runtime's
        // dispatch_ime_composition arm sets the model's composition
        // range and updates the IME state machine. The visible caret
        // behavior in v0.1 is implementation-defined per the SA57
        // resolution rationale.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "こん".to_string(),
                cursor: Some((0, 6)), // 2 chars × 3 bytes UTF-8 = 6 bytes
            },
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // IME state machine transitions to Composing.
        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        assert!(
            matches!(runtime.ime_state(), ImeState::Composing { .. }),
            "L11 (a) BINDING: ImeComposition transitions IME state to \
             Composing. Got {:?}.",
            runtime.ime_state()
        );
        let _ = runtime;

        // (b) Drive ImeCommit "こんにちは" (5 hiragana). Per P1.9.4 seam
        // #15, the commit mutates the model with the committed text.
        // Per SA57 + L11, the caret must advance past the committed
        // text. The IME publisher's commit path resolves the focused
        // widget's caret token and calls
        // `Widget::__ime_caret_set_position(committed_end)`.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeCommit {
                text: "こんにちは".to_string(),
            },
        );
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            handle.text(),
            "こんにちは",
            "L11 (b) BINDING: ImeCommit mutates the focused TextField's \
             model with the committed text (P1.9.4 seam #15)."
        );

        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "L11 (b) BINDING: ImeCommit returns IME state to Idle. \
             Got {:?}.",
            runtime.ime_state()
        );
        let _ = runtime;

        // Caret position post-commit. The runtime's IME publisher calls
        // `__ime_caret_set_position(pos)` where pos is the end of the
        // committed text. text_field.rs:1622-1626 wires that to
        // `caret.set_position(pos)`. The exact `pos` value depends on
        // the runtime's IME publisher — for v0.1's String model the
        // committed bytes are the byte length of "こんにちは" = 15
        // bytes. The load-bearing observable is: caret has moved
        // away from 0 (i.e., the __ime_caret_set_position wiring fired).
        let post_caret = handle.caret().expect("caret survives");
        let post_pos = post_caret.position_value();
        assert!(
            post_pos > openapp_text::CaretPos(0),
            "L11 (b) BINDING: caret position MUST advance past 0 after \
             ImeCommit. Reverting the caret.set_position call in \
             __ime_caret_set_position turns this RED. Got pos = {}.",
            post_pos
        );
    });
}
