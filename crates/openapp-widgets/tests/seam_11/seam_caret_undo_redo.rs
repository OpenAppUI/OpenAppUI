//! P1.10.13 L12 seam — caret position restored on undo / redo
//! (Phase 3.1 P3.1.5 / SA64 closure — D4 hard-binding live).
//!
//! **Producer:** synthetic Cmd+Z / Cmd+Shift+Z after content changes.
//!
//! **Consumer:** [`openapp_text::EditHistory::undo`] /
//! [`openapp_text::EditHistory::redo`] (now returning
//! `Option<CaretPos>` per the Phase 3.1 D4 hard-binding) + the widget
//! body's `caret.set_position(restored_caret)` install on the focused
//! widget.
//!
//! # The caret-state-transition this test pins
//!
//! On Cmd+Z (undo), v0.1.0 contract (post-SA64 closure via Phase 3.1
//! D4 hard-binding): model AND caret position are restored to the
//! state BEFORE the most recent transaction's first edit applied.
//! Typing "abc", navigating to close that run, then typing "def"
//! creates two logical undo steps. One Cmd+Z restores "abc" and caret 3;
//! the next restores empty text and caret 0. Redo restores each complete
//! run and its post-edit caret.
//!
//! # SA64 closure (Phase 3.1 D4 hard-binding)
//!
//! v0.1.0's `EditHistory` (post-P3.1.5) at
//! `crates/openapp-text/src/edit_history.rs` stores
//! `Transaction { edits, caret_before, caret_after }`. Every
//! transaction captures the caret position at apply time (the
//! "checkpoint model"). [`EditHistory::undo`] returns
//! `Option<CaretPos>` where the caret is the restored `caret_before`
//! of the popped transaction; [`EditHistory::redo`] returns the
//! `caret_after` of the popped redo transaction. Widget bodies
//! (TextField + TextArea) read the caret from the return tuple and
//! install it on the widget's `Caret` signal via
//! `caret.set_position(...)`. Hard-binding per D4: every widget using
//! `EditHistory<M>` inherits this behavior; no opt-out.
//!
//! # Cross-references
//!
//! - `docs/build/questions.md` SA89 (P3.1.5 SA-ledger entry; SA64 closure citation)
//! - `docs/build/phase3.1/INDEX.md` D4
//! - `docs/build/phase3.1/p3-1-5-edit-history-caret-ownership.md`
//! - `docs/build/STAFF_GUIDE.md` AP#7 (atomic), AP#11 (shipped-but-
//!   unwired), AP#15 (diagnostic-test-first)

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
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

fn cmd_keystroke(app: &mut WidgetApp, ch: char, shift: bool) {
    let modifiers = Modifiers::NONE.with_accelerator(true).with_shift(shift);
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(ch.to_string()),
            modifiers,
            repeat: false,
        }
        .build(),
    );
}

/// Undo restores the model and caret to the beginning of the last typing
/// run, and redo restores both to its end. Real caret navigation separates
/// the two runs so the checkpoint is independent of elapsed wall time.
#[test]
fn seam_caret_undo_redo_restores_caret_to_pre_edit_position() {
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

        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = "abc";
            let app: &mut WidgetApp = __w606_input_0;
            let text: &str = __w606_input_1;

            for ch in text.chars() {
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
        };
        app.draw(WindowId::MAIN, &mut painter, viewport);
        let caret = handle.caret().expect("caret installed");
        assert_eq!(caret.position_value(), openapp_text::CaretPos(3));
        // Real caret movement closes the abc typing run before def starts.
        for key in [Key::ArrowLeft, Key::ArrowRight] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        }
        let before_run = caret.position_value();
        assert_eq!(before_run, openapp_text::CaretPos(3));
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = "def";
            let app: &mut WidgetApp = __w606_input_0;
            let text: &str = __w606_input_1;

            for ch in text.chars() {
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
        };
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "abcdef");
        assert_eq!(caret.position_value(), openapp_text::CaretPos(6));

        cmd_keystroke(&mut app, 'z', false);
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "abc", "undo removes the complete def run");
        assert_eq!(
            handle.caret().unwrap().position_value(),
            before_run,
            "undo restores the caret before the run's first edit"
        );

        cmd_keystroke(&mut app, 'z', true);
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "abcdef", "redo restores the complete run");
        assert_eq!(
            handle.caret().unwrap().position_value(),
            openapp_text::CaretPos(6),
            "redo restores the caret after the run's last edit"
        );
    });
}

/// Multiple typing runs preserve their own pre-edit and post-edit carets
/// across undo and redo. Real caret navigation separates the two runs.
#[test]
fn seam_caret_position_restored_on_undo_and_redo() {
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

        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = "abc";
            let app: &mut WidgetApp = __w606_input_0;
            let text: &str = __w606_input_1;

            for ch in text.chars() {
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
        };
        app.draw(WindowId::MAIN, &mut painter, viewport);
        let caret_after_abc = handle.caret().expect("caret installed").position_value();
        assert_eq!(caret_after_abc, openapp_text::CaretPos(3));
        // Real caret movement closes the abc typing run before def starts.
        for key in [Key::ArrowLeft, Key::ArrowRight] {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        }
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = "def";
            let app: &mut WidgetApp = __w606_input_0;
            let text: &str = __w606_input_1;

            for ch in text.chars() {
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
        };
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "abcdef");

        cmd_keystroke(&mut app, 'z', false);
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "abc");
        assert_eq!(handle.caret().unwrap().position_value(), caret_after_abc);
        cmd_keystroke(&mut app, 'z', false);
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "");
        assert_eq!(
            handle.caret().unwrap().position_value(),
            openapp_text::CaretPos(0)
        );

        cmd_keystroke(&mut app, 'z', true);
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "abc");
        assert_eq!(handle.caret().unwrap().position_value(), caret_after_abc);
        cmd_keystroke(&mut app, 'z', true);
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(handle.text(), "abcdef");
        assert_eq!(
            handle.caret().unwrap().position_value(),
            openapp_text::CaretPos(6)
        );
    });
}
