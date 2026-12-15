//! **C8 — multi-click selection witnesses: double-click selects the word,
//! triple-click the line (whole doc on a single-line field), and the drag
//! that follows a double-click extends WORD-BY-WORD without deselecting the
//! origin word (native macOS text gestures).**
//!
//! The events dispatch REAL `UiEvent::MouseDown`s carrying `click_count`
//! (the platform tracker's contract — its own unit tests live in
//! `event_translate.rs`), through the full runtime dispatch path into the
//! widgets' `Widget::handle` arms. Geometry is recovered from the
//! runtime's own caret rects (`x_of_byte`) — no hardcoded pixels.
//!
//! ## DO NOT WEAKEN
//!
//! Keep the full press/release sequences (a double-click is press(1) /
//! release / press(2), not a bare synthetic count-2 press); keep the
//! drag-back arm (it pins that a word-drag NEVER shrinks inside the origin
//! word — the native anchor-word contract); keep the byte-exact range
//! asserts (a `is_some()` weakening would pass for any selection).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_area, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id).expect("widget must be laid out")
}

fn caret_window_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("focused field must report a caret window rect")
}

/// Window-(x, mid-line y) of `byte`: park the caret there, read the painted
/// caret rect, restore to byte 0.
fn xy_of_byte(
    h: &mut HeadlessHarness<WidgetApp>,
    caret: &openapp_text::Caret,
    byte: usize,
) -> (f32, f32) {
    caret.set_position(CaretPos(byte));
    h.tick();
    let r = caret_window_rect(h);
    caret.set_position(CaretPos(0));
    h.tick();
    (r.origin.x, r.origin.y + r.size.height / 2.0)
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — TextField: double-click selects the word under the pointer.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_textfield_double_click_selects_word() {
    let (sel_hello, sel_world) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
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
        let p0 = Point::new(fr.origin.x + 3.0, midy);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let __w606_input_2 = 1;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let click_count: u8 = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused field has a caret");

        // Double-click inside "hello" (byte 2).
        let (x2, y2) = xy_of_byte(&mut h, &caret, 2);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x2, y2);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 1;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 2;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            h.tick();
        };
        let sel_hello = caret.selection();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x2, y2);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();

        // Double-click inside "world" (byte 8).
        let (x8, y8) = xy_of_byte(&mut h, &caret, 8);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x8, y8);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 1;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 2;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            h.tick();
        };
        let sel_world = caret.selection();
        (sel_hello, sel_world)
    });

    assert_eq!(
        sel_hello,
        Some(0..5),
        "double-click inside \"hello\" selects exactly the word (bytes 0..5)"
    );
    assert_eq!(
        sel_world,
        Some(6..11),
        "double-click inside \"world\" selects exactly the word (bytes 6..11)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — TextField: triple-click selects the whole (single-line) document.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_textfield_triple_click_selects_all() {
    let sel = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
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
        let p0 = Point::new(fr.origin.x + 3.0, midy);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let __w606_input_2 = 1;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let click_count: u8 = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused field has a caret");

        let (x2, y2) = xy_of_byte(&mut h, &caret, 2);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x2, y2);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 1;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 2;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 3;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            h.tick();
        };
        caret.selection()
    });

    assert_eq!(
        sel,
        Some(0..11),
        "triple-click in a single-line field selects the whole document"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 3 — TextArea: triple-click selects the LOGICAL LINE under the pointer
// (including its terminating newline).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_textarea_triple_click_selects_line() {
    let (sel_line1, sel_line2) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        // "one two\nthree four": line 1 = bytes 0..7 (+ its \n -> 0..8),
        // line 2 = bytes 8..18.
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "one two\nthree four".to_string(),
        )));
        let handle = builder.handle();
        let area = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(area));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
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

        let area_id = handle.widget_id().expect("area minted a WidgetId");
        let ar = rect_of(&mut h, area_id);
        let p0 = Point::new(ar.origin.x + 3.0, ar.origin.y + 10.0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let __w606_input_2 = 1;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let click_count: u8 = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused area has a caret");

        // Triple-click inside "two" (byte 5, line 1).
        let (x5, y5) = xy_of_byte(&mut h, &caret, 5);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x5, y5);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 1;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 2;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 3;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            h.tick();
        };
        let sel_line1 = caret.selection();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x5, y5);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();

        // Triple-click inside "three" (byte 10, line 2).
        let (x10, y10) = xy_of_byte(&mut h, &caret, 10);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x10, y10);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 1;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 2;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            h.tick();
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = p;
                let __w606_input_2 = 3;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;
                let click_count: u8 = __w606_input_2;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count,
                    }
                    .build(),
                );
            };
            h.tick();
        };
        let sel_line2 = caret.selection();
        (sel_line1, sel_line2)
    });

    assert_eq!(
        sel_line1,
        Some(0..8),
        "triple-click on line 1 selects the logical line INCLUDING its \\n (0..8)"
    );
    assert_eq!(
        sel_line2,
        Some(8..18),
        "triple-click on line 2 selects the last line (no trailing \\n) (8..18)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 4 — double-click-drag extends WORD-BY-WORD, never deselecting the
// origin word; dragging back inside the origin restores exactly the origin.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_textfield_double_click_drag_extends_by_word() {
    let (sel_word, sel_dragged, sel_back) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world again".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(body);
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
        let p0 = Point::new(fr.origin.x + 3.0, midy);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let __w606_input_2 = 1;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let click_count: u8 = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused field has a caret");

        // "hello world again": hello 0..5, world 6..11, again 12..17.
        let (x2, y) = xy_of_byte(&mut h, &caret, 2);
        let (x8, _) = xy_of_byte(&mut h, &caret, 8);
        let (x14, _) = xy_of_byte(&mut h, &caret, 14);

        // Double-click "hello" (button stays DOWN — the drag follows).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x2, y);
            let __w606_input_2 = 1;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let click_count: u8 = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x2, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x2, y);
            let __w606_input_2 = 2;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let click_count: u8 = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count,
                }
                .build(),
            );
        };
        h.tick();
        let sel_word = caret.selection();

        // Drag into "again" — the selection must snap to WHOLE words:
        // hello..again = 0..17 (through "world").
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x8, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x14, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let sel_dragged = caret.selection();

        // Drag back inside the origin word — exactly the origin word again,
        // never less (the native anchor-word contract).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x2, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let sel_back = caret.selection();
        (sel_word, sel_dragged, sel_back)
    });

    assert_eq!(sel_word, Some(0..5), "double-click selected \"hello\"");
    assert_eq!(
        sel_dragged,
        Some(0..17),
        "word-drag into \"again\" extends by WHOLE words to 0..17"
    );
    assert_eq!(
        sel_back,
        Some(0..5),
        "dragging back inside the origin word restores exactly the origin \
         word — it never shrinks below it"
    );
}
