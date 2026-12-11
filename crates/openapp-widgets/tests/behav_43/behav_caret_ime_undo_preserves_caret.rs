//! **BEHAVIORAL witness: undo/redo of an IME-committed edit preserves the
//! caret, so subsequent typing appends — it does NOT snap the caret to the
//! model start.**
//!
//! ## What this pins
//!
//! Type `r` → IME-commit `か` (caret now at the model end) → `Cmd+Z` (undo)
//! → `Cmd+Shift+Z` (redo) → type `d`. The caret after the redo MUST be at the
//! model end, so `d` appends: the model becomes `"rかd"`, NOT `"drか"`.
//!
//! ## Why this is RED for the right reason (pre-fix)
//!
//! The keystroke edit path records the caret in its undo transaction via
//! `EditHistory::replace_with_caret` (Phase 3.1 D4). The IME commit path
//! (`Runtime::dispatch_ime_commit` → `TextModelRegistry::ime_replace` →
//! the caret-UNAWARE `TextModel::replace`) records the transaction with a
//! sentinel `CaretPos(0)`. So undoing/redoing an IME edit restores the caret
//! to byte 0, and the next keystroke splices at the FRONT (`"drか"`). The fix
//! threads the composition-start caret through a caret-aware IME replace so
//! undo/redo restore the caret to the committed insertion point.
//!
//! ## DO NOT WEAKEN
//!
//! Assert the EXACT string (`"rかd"`) — a front-insert also `contains('d')`.
//! Seed a NON-empty prefix (`r`) before the IME edit so front vs end differ.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}

// w5-198: the local `ime_type` (composition, frame, commit, frame) is gone — the harness's `compose` + `commit` are those two steps, a frame each.

fn cmd() -> Modifiers {
    let mut m = Modifiers::CMD;
    m.accelerator = true;
    m
}

fn cmd_shift() -> Modifiers {
    let mut m = Modifiers::CMD | Modifiers::SHIFT;
    m.accelerator = true;
    m
}

#[test]
fn ime_commit_undo_redo_preserves_caret() {
    let (mid_text, mid_caret, final_text) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let fr = rect_of(&mut h, field_id);
        let midy = fr.origin.y + fr.size.height / 2.0;
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };

        // Type "r", then IME-commit "か" → model "rか", caret at the end.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "r";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            h.tick();
        };
        let _ = h.compose("\u{304B}", Some((0, "\u{304B}".len())));
        let _ = h.commit("\u{304B}");

        // Undo then redo the IME commit. Net content == "rか"; the caret must
        // return to the model END (byte 4 / USV 2), not the front.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = cmd();
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: mods,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let __w606_input_2 = cmd_shift();
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            let mods: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: mods,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };

        let caret = handle.caret().expect("focused field has a caret");
        let mid_text = handle.text().with(str::to_owned);
        let mid_caret = caret.position_value();

        // A following keystroke must APPEND (caret at end) → "rかd".
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "d";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            h.tick();
        };

        (mid_text, mid_caret, handle.text().with(str::to_owned))
    });

    eprintln!("WITNESS ime-undo-caret: post-redo text={mid_text:?} caret={mid_caret:?} final={final_text:?}");
    assert_eq!(
        mid_text, "r\u{304B}",
        "undo+redo of the IME commit must restore the content to \"rか\""
    );
    assert_eq!(
        mid_caret,
        CaretPos(2),
        "after undo+redo of an IME commit the caret must be at the model END \
         (USV 2 of \"rか\"), not snapped to byte 0. A CaretPos(0) here is the \
         IME-undo caret-loss bug (the IME commit recorded a sentinel caret)."
    );
    assert_eq!(
        final_text, "rかd",
        "typing after undo+redo of an IME commit must APPEND (\"rかd\"), not \
         prepend at the front (\"drか\"). Got {final_text:?}."
    );
}
