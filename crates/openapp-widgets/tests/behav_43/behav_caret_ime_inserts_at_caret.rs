//! **C7 — BEHAVIORAL witness: an IME composition+commit lands at the
//! authoritative widget caret, NOT trailing at the model end.**
//!
//! ## What this pins (2 arms)
//!
//! 1. **Click-positioned caret** — focus a `TextField` carrying "hello world",
//!    click mid-text so the caret sits at byte 2 (`he|llo world`), then drive an
//!    IME `ImeComposition` + `ImeCommit` of "X". The committed text MUST splice
//!    in AT the caret (model becomes "heXllo world"), NOT append at the model end
//!    ("hello worldX"). The click-x is recovered from the runtime's own
//!    caret-window-rect accessor, so the click inverts the SAME geometry the
//!    painter drew — band-aid-immune.
//!
//! 2. **Arrow-positioned caret** — same field, but the caret is moved to byte 2
//!    by `ArrowLeft` presses from byte 4 (no click). The IME commit must STILL
//!    land at byte 2 — proving the insertion point follows the authoritative
//!    widget caret regardless of HOW it was moved (click vs keyboard).
//!
//! ## Why this is RED for the right reason
//!
//! The IME dispatcher anchors a NEW composition at the focused widget's caret
//! (`__ime_caret_get_position` → `range = caret_byte..caret_byte`). That caret is
//! only mid-text because the click/arrow path WROTE it there
//! (`caret_edit::place_at` / `move_caret`). If the caret-move path is reverted so
//! a click/arrow no longer repositions the caret, the caret stays at byte 0 (or
//! the model end) and the IME commit lands AWAY from the intended insertion point
//! → RED. This witness is the cross-card REGRESSION GUARD that pins "IME insert
//! tracks the authoritative caret" end-to-end (no single prior card test drives a
//! click-positioned caret through a full compose→commit on a non-empty model).
//!
//! ## DO NOT WEAKEN
//!
//! Do not assert merely `text.contains("X")` (the model-end append also
//! contains it) — assert the EXACT string so a trailing insert fails loudly. Do
//! not seed an empty model (caret and end coincide there, masking the defect).

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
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

fn caret_window_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("focused field must report a caret window rect")
}

// w5-198: the local `ime_type` (composition, frame, commit, frame) is gone — the harness's `compose` + `commit` are those two steps, a frame each.

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — IME commit lands at a CLICK-positioned caret.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn ime_inserts_at_click_positioned_caret() {
    let text_after = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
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

        // Focus.
        let _ = h.click_at(openapp_geo::space::Point::new(fr.origin.x + 3.0, midy));
        let caret = handle.caret().expect("focused field has a caret");

        // Resolve byte-2's x, then click there to position the caret mid-text.
        caret.set_position(CaretPos(2));
        h.tick();
        let x2 = caret_window_rect(&h).origin.x;
        caret.set_position(CaretPos(0));
        h.tick();
        let _ = h.click_at(openapp_geo::space::Point::new(x2, midy));
        assert_eq!(
            caret.position_value(),
            CaretPos(2),
            "precondition: the click positioned the caret at byte 2"
        );

        // Compose + commit "X" via the IME path.
        let _ = h.compose("X", Some((0, "X".len())));
        let _ = h.commit("X");

        handle.text().with(str::to_owned)
    });

    eprintln!("WITNESS arm1 ime-at-click model = {text_after:?}");
    assert_eq!(
        text_after, "heXllo world",
        "C7: an IME compose+commit of \"X\" with the caret click-positioned at \
         byte 2 must splice AT the caret (\"heXllo world\"), NOT append at the \
         model end (\"hello worldX\"). Got {text_after:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — IME commit lands at an ARROW-positioned caret (no click).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn ime_inserts_at_arrow_positioned_caret() {
    let text_after = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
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

        let _ = h.click_at(openapp_geo::space::Point::new(fr.origin.x + 3.0, midy));
        let caret = handle.caret().expect("focused field has a caret");

        // Seed at byte 4, then ArrowLeft twice -> byte 2 (purely via keyboard).
        caret.set_position(CaretPos(4));
        h.tick();
        for _ in 0..2 {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowLeft,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        }
        h.tick();
        assert_eq!(
            caret.position_value(),
            CaretPos(2),
            "precondition: ArrowLeft x2 from byte 4 lands the caret at byte 2"
        );

        let _ = h.compose("X", Some((0, "X".len())));
        let _ = h.commit("X");

        handle.text().with(str::to_owned)
    });

    eprintln!("WITNESS arm2 ime-at-arrow model = {text_after:?}");
    assert_eq!(
        text_after, "heXllo world",
        "C7: an IME commit must land at the AUTHORITATIVE widget caret regardless \
         of how it was moved — here the caret was moved to byte 2 by ArrowLeft, so \
         the commit must splice at byte 2 (\"heXllo world\"), not the model end. \
         Got {text_after:?}."
    );
}
