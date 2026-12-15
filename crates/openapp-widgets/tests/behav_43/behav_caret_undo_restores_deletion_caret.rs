//! **Undo of a DELETION restores the caret onto the reappearing text (native
//! parity).**
//!
//! When you select text and delete it, the caret collapses to the selection
//! START. The pre-fix delete recorded THAT collapse point as its undo
//! checkpoint — which equals the post-delete caret — so Cmd+Z restored the
//! text but left the caret exactly where it already was (a caret that "does
//! not move" even though the text reappeared). The fix records the PRE-delete
//! caret (the selection's active end) as the checkpoint, matching the insert
//! path, so undo places the caret at the end of the restored text.
//!
//! This is a MODEL fact (`Caret::position_signal`), not a paint/damage signal, so it
//! is headless-deterministic — unlike the caret-repaint witnesses, the harness
//! full-clear does not confound it.
//!
//! ## DO NOT WEAKEN
//!
//! Keep the "caret != collapse point after undo" assertions (the crux — a
//! pre-fix regression restores the caret to the selection START, which equals
//! the post-delete position); keep the cut arm (its checkpoint travels the
//! same `delete_selection` path).

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_area};

use openapp_widgets_testkit::on_main;
fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}
fn focus(h: &mut HeadlessHarness<WidgetApp>, wr: Rect) {
    let p = openapp_geo::space::Point::new(wr.origin.x + 3.0, wr.origin.y + 8.0);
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
}
fn cmd_z(h: &mut HeadlessHarness<WidgetApp>) {
    let cmd = Modifiers::NONE.with_accelerator(true);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("z".into()),
            modifiers: cmd,
            repeat: false,
        }
        .build(),
    );
    h.tick();
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — select "world" (6..11, caret at 11) → Backspace deletes it →
// Cmd+Z restores the text AND moves the caret to 11 (end of restored text).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_undo_of_selection_delete_moves_caret_to_end_of_restored() {
    let (after_delete_pos, after_undo_text, after_undo_pos) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let b = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = b.handle();
        let body = || WidgetApp::root(column().child(text("l")).child(b.build()));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
            let __w606_mount_size = Size {
                width: 400.0,
                height: 160.0,
            };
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
        let wr = rect_of(&mut h, handle.widget_id().unwrap());
        focus(&mut h, wr);
        let caret = handle.caret().unwrap();

        // Select "world" left-to-right: anchor 6, active end 11.
        caret.set_selection(CaretPos(6)..CaretPos(11));
        h.tick();
        // Backspace deletes the selection.
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick();
        let after_delete_pos = caret.position_value();

        cmd_z(&mut h);
        (
            after_delete_pos,
            handle.text().with(str::to_owned),
            caret.position_value(),
        )
    });

    assert_eq!(
        after_delete_pos,
        CaretPos(6),
        "delete collapses the caret to the selection start (6)"
    );
    assert_eq!(
        after_undo_text, "hello world",
        "undo restores the deleted text"
    );
    assert_eq!(
        after_undo_pos,
        CaretPos(11),
        "UNDO-DELETE-CARET: after Cmd+Z the caret must move to the END of the \
         restored selection (11), NOT stay at the collapse point (6). A pre-fix \
         checkpoint = collapse-point leaves the caret at 6 — visually frozen \
         while the text reappears."
    );
    assert_ne!(
        after_undo_pos, after_delete_pos,
        "UNDO-DELETE-CARET: the caret MUST move on undo (it was at the collapse \
         point after the delete)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — Cmd+X cut of a selection → Cmd+Z restores text + moves caret to the
// selection's active end (same delete_selection checkpoint path).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_undo_of_cut_moves_caret_to_end_of_restored() {
    let (after_undo_text, after_undo_pos) = on_main(|| {
        with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            let b = text_area(EditHistory::new(openapp_text::GapBuffer::from(
                "hello world".to_string(),
            )));
            let handle = b.handle();
            let body = || WidgetApp::root(column().child(text("l")).child(b.build()));
            let mut h = {
                let __w606_mount_app = WidgetApp::new_once(body);
                let __w606_mount_size = Size {
                    width: 400.0,
                    height: 160.0,
                };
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
            let wr = rect_of(&mut h, handle.widget_id().unwrap());
            focus(&mut h, wr);
            let caret = handle.caret().unwrap();

            caret.set_selection(CaretPos(6)..CaretPos(11));
            h.tick();
            // Cmd+X cut.
            let cmd = Modifiers::NONE.with_accelerator(true);
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("x".into()),
                    modifiers: cmd,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
            assert_eq!(
                caret.position_value(),
                CaretPos(6),
                "cut collapses the caret to the selection start"
            );

            cmd_z(&mut h);
            (handle.text().with(str::to_owned), caret.position_value())
        })
    });

    assert_eq!(after_undo_text, "hello world", "undo restores the cut text");
    assert_eq!(
        after_undo_pos,
        CaretPos(11),
        "UNDO-CUT-CARET: after Cmd+Z the caret must move to the END of the \
         restored selection (11), not stay at the cut collapse point (6)."
    );
}
