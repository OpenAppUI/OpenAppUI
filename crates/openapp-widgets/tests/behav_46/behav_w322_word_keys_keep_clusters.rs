//! **Word keys never split a grapheme cluster** (card `w3-22`).
//!
//! `𑵆{` is ONE grapheme cluster (U+11D46 MASARAM GONDI REPHA is a Prepend
//! character and binds the bracket after it), while the UAX-29 word walk cuts
//! between the letter and the bracket at byte 4. Every word key rides that one
//! walk, so before the fix:
//!
//! * CodeArea ⌥⌫ at the end deleted ONLY the bracket and left a lone Repha —
//!   half a character — and ⌥⌦ at the start deleted only the Repha;
//! * CodeArea ⌥← / ⌥→ and the TextField word step parked the caret inside the
//!   cluster.
//!
//! Driven through the real runtime with the macOS word chord pinned
//! (`caret_nav_platform_for_test`), so the arm is the same on every host.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Platform, Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{caret_nav_platform_for_test, code_area, column, text, text_field};

use crate::common::on_main;

const TEXT: &str = "\u{11D46}{";

const WIN: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// A focused CodeArea over `TEXT` with the caret at `at_end` ? 5 : 0; the
/// chord `(k, ⌥)` pressed; returns the text after.
fn code_area_after(at_end: bool, k: Key) -> String {
    on_main(move || {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        caret_nav_platform_for_test(Some(Platform::MacOs));
        let area = code_area(EditHistory::new(openapp_text::GapBuffer::from(
            TEXT.to_string(),
        )));
        let handle = area.handle();
        let app = WidgetApp::new_once(move || WidgetApp::root(area));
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
        h.click_at(Point::new(2.0, 8.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Home;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        if at_end {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::End;
                let __w606_input_2 = Modifiers::NONE;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let modifiers: Modifiers = __w606_input_2;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick();
            };
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = Modifiers::ALT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        caret_nav_platform_for_test(None);
        handle.text().with(str::to_owned)
    })
}

#[test]
fn option_backspace_in_a_code_area_deletes_the_whole_cluster() {
    let after = code_area_after(true, Key::Backspace);
    assert!(
        after.is_empty(),
        "⌥⌫ at the end of {TEXT:?} left {after:?} — a word delete removed half a \
         grapheme cluster"
    );
}

#[test]
fn option_forward_delete_in_a_code_area_deletes_the_whole_cluster() {
    let after = code_area_after(false, Key::Delete);
    assert!(
        after.is_empty(),
        "⌥⌦ at the start of {TEXT:?} left {after:?} — a word delete removed half a \
         grapheme cluster"
    );
}

/// ⌥← from the end, then ⌥→ from the start, in a TextField (the shared
/// `move_caret` word step); returns both caret USV positions. `TEXT` is two
/// scalars in one cluster, so a caret on its boundary is 0 or 2 — 1 is the
/// byte-4 split.
#[test]
fn the_text_field_word_step_stays_on_the_cluster() {
    let (left, right) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        caret_nav_platform_for_test(Some(Platform::MacOs));
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            TEXT.to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let app =
            WidgetApp::new_once(move || WidgetApp::root(column().child(text("l")).child(field)));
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
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let caret = handle.caret().expect("the focused field has a caret");
        caret.set_position(CaretPos(2));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowLeft;
            let __w606_input_2 = Modifiers::ALT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        let left = caret.position_value().0;
        caret.set_position(CaretPos(0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let __w606_input_2 = Modifiers::ALT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        };
        let right = caret.position_value().0;
        caret_nav_platform_for_test(None);
        (left, right)
    });
    assert!(
        left != 1 && right != 1,
        "the word step over {TEXT:?} parked the caret inside the cluster \
         (⌥← from the end → {left}, ⌥→ from the start → {right}; 1 is the split)"
    );
}
