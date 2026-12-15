//! P1.10.13 L6 seam — caret + cut/copy/paste position semantics
//! (4 sub-tests L6.a/b/c/d).
//!
//! **Producer:** synthetic Cmd+X / Cmd+C / Cmd+V via the real
//! `WidgetApp::on_event` post-translate path.
//!
//! **Consumer:** TextField clipboard handlers (`do_cut` / `do_copy` /
//! `do_paste` at `text_field.rs:1162-1209`) + `Caret::set_position` /
//! `set_selection`.
//!
//! # The caret-state-transitions this test pins
//!
//! Clipboard operations interact with caret state in 4 distinct ways
//! (the C8 native semantics, 323cf32ca — this header originally described
//! the pre-C8 v0.1 whole-content contract; C8 flipped the test bodies and
//! the header is re-derived to match):
//! - **Cut with selection:** cuts EXACTLY the selected substring; the
//!   caret collapses to the selection start (caret-aware EditHistory —
//!   Cmd+Z restores model AND caret).
//! - **Cut without selection:** NO-OP (matches the context menu's
//!   has_selection auto-disable).
//! - **Copy preserves caret:** does not mutate model or caret; no
//!   selection → no-op.
//! - **Paste advances caret:** paste replaces the selection / inserts AT
//!   THE CARET via the shared C6 insert_at_caret, and the caret advances
//!   past the inserted text (supersedes the Phase 3.1 end-of-document
//!   insertion point; the D4 hard-binding caret-transaction machinery is
//!   unchanged).
//!
//! # Phase 3.1 D4 hard-binding (SA64 closure)
//!
//! Post-P3.1.5 every clipboard-mutation widget body
//! (`do_cut` / `do_paste`) routes through
//! [`openapp_text::EditHistory::replace_with_caret`] which captures
//! the pre-mutation caret as the transaction's `caret_before` and
//! installs the post-mutation `caret_after` on the widget's `Caret`
//! signal. Subsequent Cmd+Z restores both model AND caret.
//!
//! # Mutation-resistance witness
//!
//! Reverting the `Clipboard::set_text(&text)` call in `do_cut` /
//! `do_copy` turns the clipboard-readback assertions RED. Reverting
//! the `replace_with_caret(...)` call in `do_cut` / `do_paste` turns
//! the model-mutation + caret-advance assertions RED.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{App, Clipboard, Key, Modifiers, MouseButton, WindowId};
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

fn cmd_keystroke(app: &mut WidgetApp, ch: char) {
    let cmd_modifiers = Modifiers::NONE.with_accelerator(true);
    let _ = app.on_event(
        WindowId::MAIN,
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(ch.to_string()),
            modifiers: cmd_modifiers,
            repeat: false,
        }
        .build(),
    );
}

/// **L6.a — Cut with selection cuts EXACTLY the selection (C8 native contract).**
#[test]
fn seam_caret_cut_with_selection_collapses_to_anchor() {
    on_main(|| {
        with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            Clipboard::set_text("").expect("clear clipboard");

            let model = EditHistory::new(openapp_text::GapBuffer::from("abcdef"));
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
            {
                let __w606_input_0 = &mut app;
                let __w606_input_1 = field_id;
                let __w606_input_2 = &mut painter;
                let app: &mut WidgetApp = __w606_input_0;
                let field_id: openapp_geo::WidgetId = __w606_input_1;
                let painter: &mut MockPainter = __w606_input_2;

                let click_pos = widget_centroid(app, field_id);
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
                let viewport = Size {
                    width: 320.0,
                    height: 80.0,
                };
                app.draw(WindowId::MAIN, painter, viewport);
            };

            // Seed selection 1..4.
            // **Phase 3.1 D1 BINDING.** `set_selection` takes
            // `Range<CaretPos>`.
            let caret = handle.caret().expect("L6.a: caret installed");
            caret.set_selection(openapp_text::CaretPos(1)..openapp_text::CaretPos(4));
            assert_eq!(caret.selection(), Some(1..4), "L6.a seed");

            // Drive Cmd+X.
            cmd_keystroke(&mut app, 'x');
            app.draw(WindowId::MAIN, &mut painter, viewport);

            // C8 NATIVE contract (the XXX-V0.2 ask, now shipped): Cmd+X
            // cuts EXACTLY the selected range 1..4 = "bcd"; the rest of the
            // model survives and the caret collapses to the selection start.
            assert_eq!(
                Clipboard::get_text(),
                Some(String::from("bcd")),
                "L6.a C8 CONTRACT: Cmd+X cuts exactly the selected range \
                 (selected_text + delete_selection in caret_edit.rs)."
            );
            assert_eq!(
                handle.text(),
                "aef",
                "L6.a C8: only the selection is deleted (\"abcdef\" minus \
                 bytes 1..4 = \"aef\")"
            );
            let post = handle.caret().expect("caret survives");
            assert_eq!(
                post.position_value(),
                openapp_text::CaretPos(1),
                "L6.a C8: the caret collapses to the selection START"
            );
        });
    });
}

/// **L6.b — Cut without selection is a NO-OP (C8 native contract).**
#[test]
fn seam_caret_cut_without_selection_is_no_op_or_documented() {
    on_main(|| {
        with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            Clipboard::set_text("").expect("clear clipboard");

            let model = EditHistory::new(openapp_text::GapBuffer::from("abcdef"));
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
            {
                let __w606_input_0 = &mut app;
                let __w606_input_1 = field_id;
                let __w606_input_2 = &mut painter;
                let app: &mut WidgetApp = __w606_input_0;
                let field_id: openapp_geo::WidgetId = __w606_input_1;
                let painter: &mut MockPainter = __w606_input_2;

                let click_pos = widget_centroid(app, field_id);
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
                let viewport = Size {
                    width: 320.0,
                    height: 80.0,
                };
                app.draw(WindowId::MAIN, painter, viewport);
            };

            // **Phase 3.1 D1 BINDING.** `set_position` takes `CaretPos`.
            let caret = handle.caret().expect("L6.b: caret installed");
            caret.set_position(openapp_text::CaretPos(3)); // collapsed, no selection
            assert!(caret.selection().is_none(), "L6.b seed: no selection");

            cmd_keystroke(&mut app, 'x');
            app.draw(WindowId::MAIN, &mut painter, viewport);

            // C8 NATIVE contract (the XXX-V0.2 ask, now shipped): Cmd+X
            // with NO selection is a NO-OP — clipboard untouched, model
            // untouched.
            assert_eq!(
                Clipboard::get_text(),
                Some(String::from("")),
                "L6.b C8 CONTRACT: Cmd+X with no selection leaves the \
                 clipboard untouched (native no-op)"
            );
            assert_eq!(
                handle.text(),
                "abcdef",
                "L6.b C8: Cmd+X with no selection leaves the model untouched"
            );
        });
    });
}

/// **L6.c — Copy preserves caret + selection.**
#[test]
fn seam_caret_copy_preserves_caret_and_selection() {
    on_main(|| {
        with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            Clipboard::set_text("").expect("clear clipboard");

            let model = EditHistory::new(openapp_text::GapBuffer::from("abcdef"));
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
            {
                let __w606_input_0 = &mut app;
                let __w606_input_1 = field_id;
                let __w606_input_2 = &mut painter;
                let app: &mut WidgetApp = __w606_input_0;
                let field_id: openapp_geo::WidgetId = __w606_input_1;
                let painter: &mut MockPainter = __w606_input_2;

                let click_pos = widget_centroid(app, field_id);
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
                let viewport = Size {
                    width: 320.0,
                    height: 80.0,
                };
                app.draw(WindowId::MAIN, painter, viewport);
            };

            // **Phase 3.1 D1 BINDING.** `set_selection` takes
            // `Range<CaretPos>`.
            let caret = handle.caret().expect("caret installed");
            caret.set_selection(openapp_text::CaretPos(1)..openapp_text::CaretPos(4));

            cmd_keystroke(&mut app, 'c');
            app.draw(WindowId::MAIN, &mut painter, viewport);

            // Model preserved post-copy — load-bearing observable.
            assert_eq!(
                handle.text(),
                "abcdef",
                "L6.c BINDING: Cmd+C MUST NOT mutate the model. Got {:?}.",
                handle.text()
            );

            // Caret state preserved.
            let post_caret = handle.caret().expect("caret survives");
            assert_eq!(
                post_caret.selection(),
                Some(1..4),
                "L6.c BINDING: Cmd+C MUST preserve caret selection. Got {:?}.",
                post_caret.selection()
            );

            // C8 NATIVE contract (the XXX-V0.2 ask, now shipped): Cmd+C
            // copies EXACTLY the selected range 1..4 = "bcd".
            assert_eq!(
                Clipboard::get_text(),
                Some(String::from("bcd")),
                "L6.c C8 CONTRACT: Cmd+C copies exactly the selected range \
                 (selected_text in caret_edit.rs); no selection would be a \
                 no-op"
            );
        });
    });
}

/// **L6.d — Paste advances caret past inserted text (v0.1 contract pin).**
#[test]
fn seam_caret_paste_advances_caret_past_inserted_text() {
    on_main(|| {
        with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();

            // Pre-populate clipboard with "XYZ".
            Clipboard::set_text("XYZ").expect("set clipboard");

            let model = EditHistory::new(openapp_text::GapBuffer::from("abc"));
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
            {
                let __w606_input_0 = &mut app;
                let __w606_input_1 = field_id;
                let __w606_input_2 = &mut painter;
                let app: &mut WidgetApp = __w606_input_0;
                let field_id: openapp_geo::WidgetId = __w606_input_1;
                let painter: &mut MockPainter = __w606_input_2;

                let click_pos = widget_centroid(app, field_id);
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
                let viewport = Size {
                    width: 320.0,
                    height: 80.0,
                };
                app.draw(WindowId::MAIN, painter, viewport);
            };

            // **Phase 3.1 D1 BINDING.** `set_position` takes `CaretPos`.
            let caret = handle.caret().expect("caret installed");
            // post-click caret state — set explicitly to 3.
            caret.set_position(openapp_text::CaretPos(3));

            cmd_keystroke(&mut app, 'v');
            app.draw(WindowId::MAIN, &mut painter, viewport);

            assert_eq!(
                handle.text(),
                "abcXYZ",
                "L6.d BINDING: Cmd+V MUST insert clipboard text via \
                 do_paste's model.replace(len..len, &text). Got {:?}.",
                handle.text()
            );

            // **L6.d v0.1.0 BINDING (post-SA64 closure via Phase 3.1
            // D4; P3.1.5 carrier).** Cmd+V advances caret past
            // inserted text. The do_paste path routes through
            // `EditHistory::replace_with_caret` whose returned
            // `caret_after` is the post-paste byte→USV conversion at
            // `byte_to_caret_pos(len + text.len())`. For "abc" + paste
            // of "XYZ", caret_after = byte_to_caret_pos(6) =
            // CaretPos(6). Sibling pattern of SA57 (typing-path caret
            // advance) closed atomically with the D4 hard-binding.
            let post_caret = handle.caret().expect("caret survives");
            assert_eq!(
                post_caret.position_value(),
                openapp_text::CaretPos(6),
                "L6.d v0.1.0 BINDING (SA64 closure via Phase 3.1 D4): \
                 Cmd+V advances caret past the pasted text. After \
                 \"abc\" + paste of \"XYZ\", caret is at 6 (post-\"abcXYZ\"). \
                 Reverting `do_paste`'s `replace_with_caret` migration \
                 in `crates/openapp-widgets/src/text_field.rs` turns \
                 this RED. Got {}.",
                post_caret.position_value()
            );
        });
    });
}
