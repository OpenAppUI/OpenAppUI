//! **`min_chars_to_open` keeps its promise: typing opens the list** (card
//! `w3-33`).
//!
//! The builder's contract: "Gates every open path (input click,
//! ArrowDown/Up, typing)" and "e.g. 1 to require typing first". Before
//! `w3-33` a closed trigger ignored typing, so `min_chars_to_open(1)` on an
//! empty combobox could never open at all — a dead public promise. Now the
//! trigger IS its editable field: typing into it with the list closed opens
//! the list once the text holds `n` characters, and not before.
//!
//! Typing is any edit the USER makes in the field — a keystroke, an IME
//! commit — and only that: a programmatic write to the bound text (a
//! selection write-back, an app reset) never opens the list, however long the
//! text.
//!
//! **No empty list, ever** (the HTML datalist contract): the list opens only
//! when its filtered rows are non-empty, an open list that filters to empty
//! CLOSES, and typing that repopulates it re-opens it. The same holds for
//! every open path — ArrowDown on an empty model opens nothing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::event::{Key, UiEvent};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, Combobox};

use crate::common::on_main;

fn mount(min: usize, text: Signal<String>) -> HeadlessHarness<WidgetApp> {
    mount_with(
        min,
        text,
        vec![
            "apple".to_string(),
            "apricot".to_string(),
            "banana".to_string(),
        ],
    )
}

fn mount_with(
    min: usize,
    text: Signal<String>,
    options: Vec<String>,
) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column().child(
                Combobox::new(text.clone())
                    .options(Signal::new(options.clone()))
                    .option_label(|s: &String| s.clone())
                    .min_chars_to_open(min),
            ),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 300.0,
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
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn popups(h: &mut HeadlessHarness<WidgetApp>) -> usize {
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

#[test]
fn typing_opens_the_list_once_the_text_reaches_min_chars_to_open() {
    on_main(|| {
        let mut out = Vec::new();

        let text = Signal::new(String::new());
        let mut h = mount(1, text.clone());
        assert_eq!(popups(&mut h), 0, "fixture: the list starts closed");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "a";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if popups(&mut h) != 1 {
            out.push(format!(
                "min_chars_to_open(1): typing \"a\" left the list closed (text {:?})",
                text.peek()
            ));
        }

        let text = Signal::new(String::new());
        let mut h = mount(2, text.clone());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "a";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if popups(&mut h) != 0 {
            out.push("min_chars_to_open(2): the list opened at ONE typed character".to_string());
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "p";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if popups(&mut h) != 1 {
            out.push(format!(
                "min_chars_to_open(2): typing the SECOND character left the list closed (text {:?})",
                text.peek()
            ));
        }

        assert!(out.is_empty(), "{}", out.join("\n"));
    });
}

#[test]
fn a_programmatic_text_write_never_opens_the_list() {
    on_main(|| {
        let text = Signal::new(String::new());
        let mut h = mount(1, text.clone());
        text.set("apric".to_string());
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            popups(&mut h),
            0,
            "writing the bound text from the app (not typing) opened the list"
        );
        // Control: the same combobox DOES open on typing ("aprico" matches).
        let _ = h.press_key(Key::End);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "o";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(popups(&mut h), 1, "control: typing opens the list");
    });
}

#[test]
fn an_ime_commit_is_typing_too() {
    on_main(|| {
        let text = Signal::new(String::new());
        let mut h = mount_with(
            1,
            text.clone(),
            vec!["かな".to_string(), "apple".to_string()],
        );
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "か".to_string(),
            cursor: Some((3, 3)),
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "か".to_string(),
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            popups(&mut h),
            1,
            "an IME commit into the field is typing: min_chars_to_open(1) opens the list (text {:?})",
            text.peek()
        );
    });
}

#[test]
fn no_empty_list_ever() {
    on_main(|| {
        let mut out = Vec::new();

        // Typing that matches nothing opens nothing.
        let text = Signal::new(String::new());
        let mut h = mount(1, text.clone());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "zzz";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if popups(&mut h) != 0 {
            out.push(format!(
                "typing {:?} (no match) opened the list",
                text.peek()
            ));
        }

        // Typing that empties an open list closes it; typing that repopulates it
        // re-opens it.
        let text = Signal::new(String::new());
        let mut h = mount(1, text.clone());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "a";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if popups(&mut h) != 1 {
            out.push("precondition: typing \"a\" opens the list".to_string());
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "z";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if popups(&mut h) != 0 {
            out.push(format!(
                "typing to {:?} (no match) left the list open, empty",
                text.peek()
            ));
        }
        let _ = h.press_key(Key::Backspace);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if popups(&mut h) != 1 {
            out.push(format!(
                "Backspace back to {:?} (matches again) did not re-open the list",
                text.peek()
            ));
        }

        // ArrowDown on an empty model opens nothing.
        let text = Signal::new(String::new());
        let mut h = mount_with(0, text.clone(), Vec::new());
        let _ = h.press_key(Key::ArrowDown);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if popups(&mut h) != 0 {
            out.push("ArrowDown on an empty model opened an empty list".to_string());
        }

        assert!(out.is_empty(), "{}", out.join("\n"));
    });
}
