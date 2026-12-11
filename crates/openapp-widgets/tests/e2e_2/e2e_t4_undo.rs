//! Card T4 · findings **A4-05** (undo downcasts to ONE concrete model type and
//! silently drops undo for every other `UndoableTextModel`), **A4-09** (plain
//! `TextModel::replace` records the undo caret as `CaretPos(0)`), and **A4-12**
//! (Findable replace-all downcasts to `EditHistory<openapp_text::GapBuffer>`, so a CodeArea over
//! `EditHistory<GapBuffer>` gets N undo steps instead of one).
//!
//! # What this pins (auditor #4 of Card T4)
//!
//! > ⌘Z restores the caret to the pre-edit position for every edit kind, and
//! > `undo_depth` after Replace-All is exactly 1 on every widget.
//!
//! # Driving paths — the REAL stack
//!
//! * A4-05 / A4-09 — `HeadlessHarness<WidgetApp>`: click-to-focus, type /
//!   `handle.replace`, then a real `Cmd+Z` `KeyDown` through the runtime.
//! * A4-12 — a per-window `Runtime` with a `CodeArea<EditHistory<GapBuffer>>`
//!   root: real `Cmd+F` dispatch → `find_bar_view().replace_all(..)` (the exact
//!   production Findable replace-all path), then the model's own `undo_depth()`.

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{BytePos, CaretPos, EditHistory, GapBuffer, TextModel};
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{
    code_area_shared, column, container, rich_text_area_bound, rich_text_field_bound, text_area,
    text_field, text_field_bound,
};

const WINDOW: Size = Size {
    width: 480.0,
    height: 240.0,
};
const INSIDE: Point = Point::new(40.0, 24.0);

/// **A4-05 auditor #4 — ⌘Z on a `TextField<EditHistory<GapBuffer>>` (the
/// CodeArea ship-gate model configuration) must revert a typed character.**
#[test]
fn undo_reverts_typing_on_gap_buffer_model() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(GapBuffer::from("abc")));
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(40.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Caret to end, type "X".
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(handle.text(), "abcX", "precondition: 'X' typed at end");

        // ⌘Z.
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };

        assert_eq!(
            handle.text(),
            "abc",
            "[A4-05 auditor #4] ⌘Z on a TextField over EditHistory<GapBuffer> \
             must revert the typed 'X'. bd20dafc7's `try_undo_via_any` does \
             `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()` and returns false for every \
             other model, so undo silently no-ops and the field still reads \
             {:?}.",
            handle.text()
        );
    });
}

/// **A4-09 auditor #4 — after a `replace` + ⌘Z, the caret must NOT snap to 0
/// (the `CaretPos(0)` undo sentinel).**
#[test]
fn undo_of_replace_restores_caret_not_zero() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let value = Signal::new("hello world".to_string());
        let builder = text_field_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(40.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Pre-edit caret at the document end (USV 11) — the position ⌘Z should
        // restore to.
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(11));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // A programmatic `replace` (the same bare `replace` the correction-menu /
        // Findable-replace / IME-commit paths use) of "world" → "WORLD".
        handle.replace(6..11, "WORLD").expect("replace ok");
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            handle.text(),
            "hello WORLD",
            "precondition: replace applied"
        );

        // ⌘Z.
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "hello world",
            "precondition: undo reverts the model"
        );

        let restored = caret.position_value().0;
        assert_ne!(
            restored, 0,
            "[A4-09 auditor #4] ⌘Z after a `replace` must restore the caret to \
             the PRE-EDIT position (USV 11), not to 0. bd20dafc7's \
             `EditHistory::replace` records `CaretPos(0)` as the undo caret, so \
             ⌘Z jumps the caret + viewport to the document start. Observed \
             restored caret USV {restored}."
        );
    });
}

/// **A4-09 edge (set_text leg) — `TextFieldHandle::set_text` records the
/// PRE-EDIT caret, so ⌘Z after a programmatic `set_text` restores the caret
/// instead of snapping to 0.** `set_text` replaces `0..length` through the
/// caret-unaware `TextModel::replace` (which stamps `CaretPos(0)`); the fix
/// threads the live caret through `replace_recording_caret` like `replace`.
#[test]
fn undo_of_set_text_restores_caret_not_zero() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let value = Signal::new("hello world".to_string());
        let builder = text_field_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(40.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Pre-edit caret at the document end (USV 11).
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(11));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Programmatic whole-content replace.
        handle.set_text("goodbye");
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(handle.text(), "goodbye", "precondition: set_text applied");

        // ⌘Z.
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "hello world",
            "precondition: undo reverts the model"
        );

        let restored = caret.position_value().0;
        assert_ne!(
            restored, 0,
            "[A4-09 set_text] ⌘Z after `set_text` must restore the caret to the \
             PRE-EDIT position (USV 11), not to 0. The caret-unaware \
             `set_text` → `TextModel::replace` records `CaretPos(0)` as the undo \
             caret, jumping the caret + viewport to the document start. Observed \
             restored caret USV {restored}."
        );
    });
}

/// **A4-09 edge (find-replace leg) — a Find & Replace records the PRE-EDIT
/// caret, so ⌘Z after the replace restores the caret instead of snapping the
/// caret + viewport to the document start.** The FindBar's replace loop drives
/// `Findable::replace` → `replace_for_findable`, which called the caret-unaware
/// `TextModel::replace` (`CaretPos(0)`); the fix routes it through
/// `replace_recording_caret` with the live caret. Driven over the REAL Cmd+F →
/// `find_bar_view().replace_all` production path against a live TextField target.
#[test]
fn undo_of_find_replace_restores_caret_not_zero() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();

        let mut runtime = Runtime::new(wid(411));
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 360.0,
            height: 40.0,
        });
        // Registration during layout installs the production caret.
        let caret = handle.caret().expect("caret installed after layout");
        caret.set_position(CaretPos(11));

        // Focus the field so the later Cmd+Z routes to its undo handler.
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        caret.set_position(CaretPos(11));

        runtime.set_find_target_id_for_test(Some(id));

        // Real Cmd+F → the production Findable replace-all path.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "f";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let replaced = {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.replace_all("world", "WORLD")
        };
        assert_eq!(replaced, 1, "precondition: one 'world' replaced");
        assert_eq!(
            handle.text(),
            "hello WORLD",
            "precondition: find-replace wrote the live model"
        );

        // Dismiss the find bar (Esc) so Cmd+Z routes to the field, not the bar's
        // own input, then re-focus the field and undo.
        runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // ⌘Z through the runtime.
        runtime.dispatch_event(&{
            let __w606_input_0 = "z";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            handle.text(),
            "hello world",
            "precondition: undo reverts the model"
        );

        let restored = caret.position_value().0;
        assert_ne!(
            restored, 0,
            "[A4-09 find-replace] ⌘Z after a Find & Replace must restore the \
             caret to a PRE-EDIT in-content position, not to 0. \
             `replace_for_findable` recorded `CaretPos(0)` via the caret-unaware \
             `TextModel::replace`, so ⌘Z snapped the caret + viewport to the \
             document start. Observed restored caret USV {restored}."
        );
    });
}

/// **Teeth control (GREEN) — the same ⌘Z auditor greens for the `String`
/// model.** `try_undo_via_any` downcasts to `EditHistory<openapp_text::GapBuffer>`, which
/// SUCCEEDS for a String-backed field, so ⌘Z reverts. Proves the RED on the
/// GapBuffer model is a real model-type discrimination, not a broken driver.
#[test]
fn undo_reverts_typing_on_string_model_control() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "abc".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(40.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(handle.text(), "abcX", "precondition: typed");
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abc",
            "teeth control: ⌘Z reverts on the String model (downcast succeeds) — \
             proving the GapBuffer RED is a real discrimination"
        );
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// **A4-12 auditor #4 — Replace-All over a `CodeArea<EditHistory<GapBuffer>>`
/// must collapse to exactly ONE undo step.**
#[test]
fn replace_all_over_gap_buffer_is_one_undo_step() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        // Shared model so the test can read `undo_depth()` after the replace.
        let model = openapp_text::SharedTextModel::new(EditHistory::new(GapBuffer::from("o o o")));
        let code = code_area_shared(model.clone());

        let mut runtime = Runtime::new(wid(401));
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let (id, _handle) = runtime.insert_dyn_scoped(Box::new(code));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 240.0,
            height: 120.0,
        });
        runtime.set_find_target_id_for_test(Some(id));

        // Real Cmd+F surfaces the bar over the live CodeArea target.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build(),
        );
        let replaced = {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.replace_all("o", "0")
        };
        assert_eq!(replaced, 3, "precondition: three 'o' replaced");
        {
            let m = model.borrow();
            let text = m.text_slice(BytePos(0)..m.len()).into_owned();
            assert_eq!(
                text, "0 0 0",
                "precondition: replace-all wrote the live model"
            );
        }

        assert_eq!(
            model.borrow().undo_depth(),
            1,
            "[A4-12 auditor #4] Replace-All over EditHistory<GapBuffer> must be \
             ONE undo step. `begin_replace_all_transaction` downcasts to \
             EditHistory<openapp_text::GapBuffer>; for the GapBuffer model the downcast fails, no \
             transaction brackets the N replaces, and each records its own undo \
             entry — undo_depth = {} instead of 1.",
            model.borrow().undo_depth()
        );
    });
}

/// **A4-05 edge (redo leg) — ⌘⇧Z on the GapBuffer model re-applies the undone
/// edit through the same object-safe `try_redo` funnel.** Card X4 arm: the
/// downcast dropped redo for a non-`String` inner buffer just as it dropped
/// undo.
#[test]
fn redo_reapplies_typing_on_gap_buffer_model() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(GapBuffer::from("abc")));
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(40.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(handle.text(), "abcX", "precondition: typed");
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(handle.text(), "abc", "precondition: undo reverted");

        // ⌘⇧Z redo.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(true),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abcX",
            "[A4-05 redo] ⌘⇧Z on a TextField over EditHistory<GapBuffer> must \
             re-apply the undone 'X' through the `try_redo` funnel. The concrete \
             `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()` returned false for the \
             GapBuffer model, dropping redo on the floor."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Card Y1 — sibling arms (TextArea / RichTextField / RichTextArea).
//
// A4-05 names all four field widgets: each `try_undo_via_any` downcasts to ONE
// concrete model type. TextArea downcasts to `EditHistory<openapp_text::GapBuffer>` (RED for a
// `GapBuffer` inner buffer); RichTextField/RichTextArea downcast to
// `StyledString`. Card X4 routed TextField/CodeArea through the object-safe
// `TextModel::{try_undo,try_redo}` funnel; these arms mirror it on the siblings.
//
// The GapBuffer arms (TextArea) are the behavioral RED — `EditHistory<GapBuffer>`
// is a real, constructible non-`String` inner buffer. The StyledString arms
// (RichTextField/RichTextArea) are GREEN regression guards: `StyledString` is
// the ONLY `StyledTextModel` today, so no wrong-model behavioral RED exists for
// the rich siblings; the guard proves the funnel conversion keeps undo/redo
// working (it would RED if `try_undo` did not dispatch to the model's own undo).
// ─────────────────────────────────────────────────────────────────────────

/// **A4-05 (TextArea) — ⌘Z on a `TextArea<EditHistory<GapBuffer>>` reverts a
/// typed character.** RED on 15dcfa8f1: `TextArea::try_undo_via_any` downcasts
/// `EditHistory<openapp_text::GapBuffer>`, which fails for the GapBuffer inner buffer.
#[test]
fn text_area_undo_reverts_typing_on_gap_buffer_model() {
    common::on_main(|| {
        install_default_text_model_registry_factory();
        let builder = text_area(EditHistory::new(GapBuffer::from("abc")));
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(60.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(handle.text(), "abcX", "precondition: 'X' typed at end");
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abc",
            "[A4-05 TextArea] ⌘Z on a TextArea over EditHistory<GapBuffer> must \
             revert the typed 'X'. `try_undo_via_any` downcasts \
             EditHistory<openapp_text::GapBuffer> and no-ops for the GapBuffer model. Observed {:?}.",
            handle.text()
        );
    });
}

/// **A4-05 (TextArea, redo leg) — ⌘⇧Z re-applies the undone edit over the
/// GapBuffer model through the `try_redo` funnel.**
#[test]
fn text_area_redo_reapplies_typing_on_gap_buffer_model() {
    common::on_main(|| {
        install_default_text_model_registry_factory();
        let builder = text_area(EditHistory::new(GapBuffer::from("abc")));
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(60.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(handle.text(), "abc", "precondition: undo reverted");
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(true),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abcX",
            "[A4-05 TextArea redo] ⌘⇧Z on a TextArea over EditHistory<GapBuffer> \
             must re-apply the undone 'X' through the `try_redo` funnel. Observed {:?}.",
            handle.text()
        );
    });
}

/// **A4-05 (RichTextField) GREEN guard — undo/redo works through the funnel on
/// the default `StyledString` model.** No wrong-model RED is constructible
/// (`StyledString` is the only `StyledTextModel`); this proves the funnel
/// conversion keeps the undo path live (it REDs if `try_undo` fails to dispatch).
#[test]
fn rich_text_field_undo_redo_via_funnel_on_styled_string() {
    common::on_main(|| {
        install_default_text_model_registry_factory();
        let value = Signal::new("abc".to_string());
        let builder = rich_text_field_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(32.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(handle.text(), "abcX", "precondition: typed");
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abc",
            "[A4-05 RichTextField funnel] ⌘Z must revert through the object-safe \
             try_undo funnel on the StyledString model"
        );
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(true),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abcX",
            "[A4-05 RichTextField funnel] ⌘⇧Z redoes"
        );
    });
}

/// **A4-05 (RichTextArea) GREEN guard — undo/redo via the funnel on
/// `StyledString`.** Sibling of the RichTextField guard.
#[test]
fn rich_text_area_undo_redo_via_funnel_on_styled_string() {
    common::on_main(|| {
        install_default_text_model_registry_factory();
        let value = Signal::new("abc".to_string());
        let builder = rich_text_area_bound(value);
        let handle = builder.handle();
        let field = builder.build();
        let well = openapp_widget::build_arena::paint_build(|| {
            container().width(360.0).height(60.0).body(field)
        });
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
            .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(3));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(handle.text(), "abcX", "precondition: typed");
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "z";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abc",
            "[A4-05 RichTextArea funnel] ⌘Z must revert through the object-safe \
             try_undo funnel on the StyledString model"
        );
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true).with_shift(true),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(
            handle.text(),
            "abcX",
            "[A4-05 RichTextArea funnel] ⌘⇧Z redoes"
        );
    });
}

/// **A4-12 (TextArea) — a FindBar Replace-All over a `TextArea<EditHistory<
/// GapBuffer>>` collapses to ONE undo step, so a single ⌘Z reverts the WHOLE
/// replace.** RED on 15dcfa8f1: `TextArea::begin_replace_all_transaction`
/// downcasts `EditHistory<openapp_text::GapBuffer>`, opening no transaction for the GapBuffer
/// model — each of the N replaces records its own undo entry, so one ⌘Z reverts
/// only the last. Driven over the REAL Cmd+F → `find_bar_view().replace_all`
/// production path (mirrors the CodeArea A4-12 auditor arm).
#[test]
fn text_area_replace_all_over_gap_buffer_is_one_undo_step() {
    common::on_main(|| {
        install_default_text_model_registry_factory();

        let builder = text_area(EditHistory::new(GapBuffer::from("o o o")));
        let handle = builder.handle();
        let field = builder.build();

        let mut runtime = Runtime::new(wid(421));
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 240.0,
            height: 120.0,
        });
        let caret = handle.caret().expect("caret installed after layout");
        // Focus the area so the later Cmd+Z routes to its undo handler.
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = caret;
        runtime.set_find_target_id_for_test(Some(id));

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "f";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let replaced = {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.replace_all("o", "0")
        };
        assert_eq!(replaced, 3, "precondition: three 'o' replaced");
        assert_eq!(
            handle.text(),
            "0 0 0",
            "precondition: replace-all wrote the live model"
        );

        // Dismiss the find bar (Esc) so Cmd+Z routes to the area, then re-focus
        // and undo ONCE.
        runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.dispatch_event(&{
            let __w606_input_0 = "z";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            handle.text(),
            "o o o",
            "[A4-12 TextArea] Replace-All over EditHistory<GapBuffer> must be ONE \
             undo step: a single ⌘Z reverts ALL three replacements. \
             `begin_replace_all_transaction` downcasts EditHistory<openapp_text::GapBuffer>, so for \
             the GapBuffer model no transaction brackets the 3 replaces and one \
             ⌘Z reverts only the last (yielding '0 0 o'). Observed {:?}.",
            handle.text()
        );
    });
}
