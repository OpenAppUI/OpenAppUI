//! **C6-edit — BEHAVIORAL witness: typing / Backspace / forward-Delete act AT
//! the caret, not at the model END.**
//!
//! ## What this pins
//!
//! 1. **Type-at-caret (`type_inserts_at_caret_not_end`, all 4 widgets)** — seed
//!    "helloworld", move the caret to the MIDDLE (byte 5, between "hello" and
//!    "world"), type "_". The model MUST become "hello_world" (insert at byte 5)
//!    and the caret MUST advance to 6 — NOT "helloworld_" (the pre-C6 END-anchored
//!    `replace(len..len, …)` defect, which leaves the caret at 5 with the text
//!    appended at the end). The single-line fields flatten the seed; the areas
//!    keep it on one logical line.
//!
//! 2. **Backspace-at-caret (`backspace_deletes_before_caret_not_last`)** — seed
//!    "abXcd" with the caret AFTER 'X' (byte 3). Backspace MUST delete 'X' →
//!    "abcd" with the caret at 2; NOT delete the model's last grapheme 'd' →
//!    "abXc" (the pre-C6 `prev_boundary(len)..len` defect). This is the
//!    behavioral DIFFERENCE the end-anchored `seam_caret_decrements_on_backspace`
//!    seed (caret at end) could never surface.
//!
//! 3. **Forward-Delete-at-caret (`delete_removes_after_caret`)** — seed "abXcd"
//!    with the caret BEFORE 'X' (byte 2). `Key::Delete` MUST delete 'X' → "abcd"
//!    leaving the caret at 2 (forward-delete leaves the caret put).
//!
//! 4. **No `caret_rect` debug-assert panic over a multibyte cluster + at byte 0
//!    (`backspace_over_multibyte_and_at_start_no_panic`)** — seed "héllo" (the
//!    'é' is 2 bytes) with the caret after 'é' (byte 3). Backspace deletes 'é'
//!    (the caret moves BACK to `prev_boundary` = byte 1, always `<= new len`) so
//!    the next paint's `caret_rect(caret_byte)` never trips the
//!    `paragraph.rs::caret_rect` `debug_assert!` (which would PANIC this
//!    debug-build test). Then Backspace at byte 0 is a no-op (no underflow). The
//!    test draws after each step; reaching the final assert without a panic IS
//!    the witness.
//!
//! 5. **EditHistory undo restores caret (`undo_restores_caret_after_caret_edit`)**
//!    — on an `EditHistory<openapp_text::GapBuffer>`-backed TextField, type at a mid-text caret,
//!    then Cmd+Z. The model AND the caret restore to the pre-edit state (the
//!    caret-aware `replace_with_caret` transaction pair survives the
//!    caret-anchored insert).
//!
//! ## Why it is RED before C6
//!
//! Pre-C6 the four widgets insert at `len..len` and backspace at
//! `prev_boundary(len)..len` (the model END), regardless of the caret. So arm 1
//! produces "helloworld_" (RED: text mismatch) with the caret at 5 (RED: caret
//! mismatch); arm 2 produces "abXc" (RED); arm 3 has no `Key::Delete` handler at
//! all (RED: model unchanged); arm 5's undo restores a different caret. Arm 4
//! exercises the SA78 region from the caret-anchored side (the new contract keeps
//! the assert satisfied by construction).
//!
//! ## DO NOT WEAKEN
//!
//! Do not move the seeds' caret back to the end (that collapses arms 1–3 to the
//! end-anchored behavior they are meant to distinguish), do not accept the
//! end-appended string, and do not drop the undo-caret assertion.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_text::{CaretPos, EditHistory, RichStyle, StyledString};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, rich_text_area, rich_text_field, text, text_area, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

/// Window-logical rect of `id` from the post-layout bounds snapshot.
fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}

/// Click the field at its left edge to focus it (then tick to settle).
fn focus_left_edge(h: &mut HeadlessHarness<WidgetApp>, field_rect: Rect) {
    let p = openapp_geo::space::Point::new(field_rect.origin.x + 3.0, field_rect.origin.y + 8.0);
    let _ = h.click_at(p);
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — typing inserts AT the caret (middle of the model), not at the end.
// ─────────────────────────────────────────────────────────────────────────

/// Drive one widget through the "type at a mid-text caret" scenario and return
/// `(text_after, caret_after)`. The widget is seeded "helloworld" with the caret
/// placed at USV 5 (between "hello" and "world"); then "_" is typed.
struct TypeArm {
    text_after: String,
    caret_after: CaretPos,
}

fn run_type_arm(
    build: impl FnOnce() -> (Box<dyn Widget>, BoundHandle) + Send + 'static,
) -> TypeArm {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        // p7-3-06a: pending-mode session — the arm builders compose columns
        // around the editable widget; pendings drain at the root mount.
        let (body, handle) = openapp_widget::build_arena::paint_build(build);
        let app = WidgetApp::new_once(move || WidgetApp::root(body));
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

        let id = handle.widget_id().expect("widget minted a WidgetId");
        let rect = rect_of(&mut h, id);
        focus_left_edge(&mut h, rect);

        let caret = handle.caret().expect("focused widget has a caret");
        // Move the caret to the MIDDLE (USV 5).
        caret.set_position(CaretPos(5));
        h.tick();

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "_";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(s.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            h.tick();
        };

        TypeArm {
            text_after: handle.text(), // BoundHandle is an explicitly owned String fixture.
            caret_after: caret.position_value(),
        }
    })
}

/// A type-erased handle exposing exactly the accessors this witness needs, so
/// the four concrete handle types share one driver. The closures capture the
/// `!Send` widget handle, so they are NOT `Send` — and never need to be: the
/// `BoundHandle` is BUILT inside the `build` closure and USED inside the same
/// `on_main` job, all on the one worker thread.
struct BoundHandle {
    widget_id: Box<dyn Fn() -> Option<WidgetId>>,
    caret: Box<dyn Fn() -> Option<openapp_text::Caret>>,
    text: Box<dyn Fn() -> String>,
}

impl BoundHandle {
    fn widget_id(&self) -> Option<WidgetId> {
        (self.widget_id)()
    }
    fn caret(&self) -> Option<openapp_text::Caret> {
        (self.caret)()
    }
    fn text(&self) -> String {
        (self.text)()
    }
}

#[test]
fn type_inserts_at_caret_not_end_textfield() {
    let arm = run_type_arm(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "helloworld".to_string(),
        )));
        let handle = builder.handle();
        let widget = builder.build();
        let h2 = handle.clone();
        let h3 = handle.clone();
        let bound = BoundHandle {
            widget_id: Box::new(move || handle.widget_id()),
            caret: Box::new(move || h2.caret()),
            text: Box::new(move || h3.text().with(str::to_owned)),
        };
        let body: Box<dyn Widget> = Box::new(column().child(text("label")).child(widget));
        (body, bound)
    });
    assert_eq!(
        arm.text_after, "hello_world",
        "C6: typing at a mid-text caret (USV 5) must insert AT the caret \
         (\"hello_world\"), not at the model end (\"helloworld_\"). Got {:?}.",
        arm.text_after
    );
    assert_eq!(
        arm.caret_after,
        CaretPos(6),
        "C6: the caret must advance past the inserted char (5 → 6)."
    );
}

#[test]
fn type_inserts_at_caret_not_end_textarea() {
    let arm = run_type_arm(|| {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "helloworld".to_string(),
        )));
        let handle = builder.handle();
        let widget = builder.build();
        let h2 = handle.clone();
        let h3 = handle.clone();
        let bound = BoundHandle {
            widget_id: Box::new(move || handle.widget_id()),
            caret: Box::new(move || h2.caret()),
            text: Box::new(move || h3.text().with(str::to_owned)),
        };
        let body: Box<dyn Widget> = Box::new(column().child(text("label")).child(widget));
        (body, bound)
    });
    assert_eq!(
        arm.text_after, "hello_world",
        "C6 TextArea: insert at caret"
    );
    assert_eq!(arm.caret_after, CaretPos(6), "C6 TextArea: caret 5 → 6");
}

#[test]
fn type_inserts_at_caret_not_end_rich_text_field() {
    let arm = run_type_arm(|| {
        let builder = rich_text_field(StyledString::with_text("helloworld", RichStyle::default()));
        let handle = builder.handle();
        let widget = builder.build();
        let h2 = handle.clone();
        let h3 = handle.clone();
        let bound = BoundHandle {
            widget_id: Box::new(move || handle.widget_id()),
            caret: Box::new(move || h2.caret()),
            text: Box::new(move || h3.text().with(str::to_owned)),
        };
        let body: Box<dyn Widget> = Box::new(column().child(text("label")).child(widget));
        (body, bound)
    });
    assert_eq!(
        arm.text_after, "hello_world",
        "C6 RichTextField: insert at caret"
    );
    assert_eq!(
        arm.caret_after,
        CaretPos(6),
        "C6 RichTextField: caret 5 → 6"
    );
}

#[test]
fn type_inserts_at_caret_not_end_rich_text_area() {
    let arm = run_type_arm(|| {
        let builder = rich_text_area(StyledString::with_text("helloworld", RichStyle::default()));
        let handle = builder.handle();
        let widget = builder.build();
        let h2 = handle.clone();
        let h3 = handle.clone();
        let bound = BoundHandle {
            widget_id: Box::new(move || handle.widget_id()),
            caret: Box::new(move || h2.caret()),
            text: Box::new(move || h3.text().with(str::to_owned)),
        };
        let body: Box<dyn Widget> = Box::new(column().child(text("label")).child(widget));
        (body, bound)
    });
    assert_eq!(
        arm.text_after, "hello_world",
        "C6 RichTextArea: insert at caret"
    );
    assert_eq!(arm.caret_after, CaretPos(6), "C6 RichTextArea: caret 5 → 6");
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — Backspace deletes the grapheme BEFORE the caret, not the last one.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn backspace_deletes_before_caret_not_last() {
    let (text_after, caret_after) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "abXcd".to_string(),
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

        let id = handle.widget_id().expect("field minted a WidgetId");
        let rect = rect_of(&mut h, id);
        focus_left_edge(&mut h, rect);

        let caret = handle.caret().expect("focused field has a caret");
        // Caret AFTER 'X' (USV 3): "abX|cd".
        caret.set_position(CaretPos(3));
        h.tick();

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };

        (handle.text().with(str::to_owned), caret.position_value())
    });

    assert_eq!(
        text_after, "abcd",
        "C6: Backspace at a mid-text caret (after 'X') must delete 'X' → \"abcd\", \
         NOT the model's last grapheme 'd' → \"abXc\". Got {:?}.",
        text_after
    );
    assert_eq!(
        caret_after,
        CaretPos(2),
        "C6: Backspace moves the caret BACK to the deletion point (3 → 2)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 3 — forward Delete removes the grapheme AFTER the caret.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn delete_removes_after_caret() {
    let (text_after, caret_after) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "abXcd".to_string(),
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

        let id = handle.widget_id().expect("field minted a WidgetId");
        let rect = rect_of(&mut h, id);
        focus_left_edge(&mut h, rect);

        let caret = handle.caret().expect("focused field has a caret");
        // Caret BEFORE 'X' (USV 2): "ab|Xcd".
        caret.set_position(CaretPos(2));
        h.tick();

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Delete;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };

        (handle.text().with(str::to_owned), caret.position_value())
    });

    assert_eq!(
        text_after, "abcd",
        "C6: forward Delete at a mid-text caret (before 'X') must delete 'X' → \
         \"abcd\". Pre-C6 there is no Delete handler at all → model unchanged. Got {:?}.",
        text_after
    );
    assert_eq!(
        caret_after,
        CaretPos(2),
        "C6: forward Delete leaves the caret put (stays at 2)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 4 — no caret_rect debug-assert panic over a multibyte cluster / at byte 0.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn backspace_over_multibyte_and_at_start_no_panic() {
    let final_text = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        // "héllo": 'é' = U+00E9 = 2 bytes. USV positions: h=0 é=1 l=2 l=3 o=4.
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "héllo".to_string(),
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

        let id = handle.widget_id().expect("field minted a WidgetId");
        let rect = rect_of(&mut h, id);
        focus_left_edge(&mut h, rect);

        let caret = handle.caret().expect("focused field has a caret");
        // Caret AFTER 'é' (USV 2): "hé|llo".
        caret.set_position(CaretPos(2));
        h.tick();

        // Backspace deletes 'é' → "hllo"; the caret moves to USV 1. A paint
        // follows (the harness tick draws). If the caret byte ever exceeded the
        // shaped paragraph length, paragraph.rs::caret_rect would debug-assert
        // (PANIC this debug-build test).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Backspace again → "llo", caret at 0. Then Backspace at byte 0 = no-op.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        handle.text().with(str::to_owned)
    });

    // Reaching here without a panic is the witness. Pin the content too.
    assert_eq!(
        final_text, "llo",
        "C6: Backspace over the 2-byte 'é' then at byte 0 must not panic the \
         caret_rect debug-assert and must leave \"llo\" (no underflow). Got {:?}.",
        final_text
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 4b — typing into a PASSWORD field does not panic the bullet-space
// `selection_rects` (the C6 `damage_caret` reads the caret rect between the
// edit and the next paint, when the cached BULLET paragraph is stale/cold; an
// un-clamped `password_caret_x` (deleted in tt-3, now DisplayMap) would `selection_rects(0..N*3)` past the
// paragraph's `text.len()` and PANIC).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn password_typing_does_not_panic_stale_bullet_paragraph() {
    let final_len = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new())).password(true);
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

        let id = handle.widget_id().expect("field minted a WidgetId");
        let rect = rect_of(&mut h, id);
        focus_left_edge(&mut h, rect);

        // Type into the secure field. Each keystroke routes through the C6
        // caret-anchored insert → `ctx.damage_caret()` → the runtime reads the
        // caret window rect (password → `password_caret_x` (deleted in tt-3, now DisplayMap) over the bullet
        // paragraph) BEFORE the next paint reshapes it. Reaching the assert
        // without a panic is the witness.
        for ch in "secret".chars() {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = &ch.to_string();
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let s: &str = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(s.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: s.to_string(),
                    }
                    .build(),
                );
                h.tick();
            };
        }
        // Backspace some too (the bullet paragraph shrinks behind the caret).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Backspace;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };

        handle.text().with(str::to_owned).chars().count()
    });

    assert_eq!(
        final_len, 4,
        "C6: typing/backspacing in a password field must not panic (bullet-space \
         clamp) and the model holds \"secr\" (4 chars). Got len {final_len}.",
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 5 — EditHistory undo restores both model AND caret after a caret edit.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn undo_restores_caret_after_caret_edit() {
    let (text_before, caret_before, text_after_undo, caret_after_undo) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "helloworld".to_string(),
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

        let id = handle.widget_id().expect("field minted a WidgetId");
        let rect = rect_of(&mut h, id);
        focus_left_edge(&mut h, rect);

        let caret = handle.caret().expect("focused field has a caret");
        caret.set_position(CaretPos(5));
        h.tick();
        let text_before = handle.text().with(str::to_owned);
        let caret_before = caret.position_value();

        // Type "_" at the caret (mid-text): model → "hello_world", caret → 6.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "_";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(s.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            h.tick();
        };
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello_world",
            "precondition: inserted at caret"
        );

        // Cmd+Z: the caret-aware EditHistory transaction restores the model AND
        // the caret to their pre-insert state.
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };

        (
            text_before,
            caret_before,
            handle.text().with(str::to_owned),
            caret.position_value(),
        )
    });

    assert_eq!(text_before, "helloworld");
    assert_eq!(caret_before, CaretPos(5));
    assert_eq!(
        text_after_undo, "helloworld",
        "C6: Cmd+Z restores the model after a caret-anchored insert. Got {:?}.",
        text_after_undo
    );
    assert_eq!(
        caret_after_undo,
        CaretPos(5),
        "C6: Cmd+Z restores the caret to its pre-insert position (the caret-aware \
         replace_with_caret transaction pair survives the caret-anchored insert)."
    );
}
