//! User typing undo parity: real key dispatch, navigation, paste and redo.
use crate::common;
use openapp_geo::{Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    column, container, rich_text_area_bound, rich_text_field_bound, text_area_bound,
    text_field_bound,
};

fn app(tier: usize, value: Signal<String>) -> WidgetApp {
    openapp_text::install_default_text_model_registry_factory();
    macro_rules! text_app {
        ($builder:expr) => {{
            let field = $builder.build();
            let well = openapp_widget::build_arena::paint_build(|| {
                container().width(400.0).height(120.0).body(field)
            });
            WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
        }};
    }
    match tier {
        0 => text_app!(text_field_bound(value)),
        1 => text_app!(text_area_bound(value)),
        2 => text_app!(rich_text_field_bound(value)),
        3 => text_app!(rich_text_area_bound(value)),
        _ => unreachable!(),
    }
}

fn key(h: &mut HeadlessHarness<WidgetApp>, key: Key, modifiers: Modifiers, text: Option<&str>) {
    h.raw_key(key.clone(), true, modifiers, text);
    h.raw_key(key, false, modifiers, None);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn command(h: &mut HeadlessHarness<WidgetApp>, ch: &str, shift: bool) {
    key(
        h,
        Key::Character(ch.to_owned()),
        Modifiers::NONE.with_accelerator(true).with_shift(shift),
        None,
    );
}

fn type_keys(h: &mut HeadlessHarness<WidgetApp>, text: &str) {
    for ch in text.chars() {
        let text = ch.to_string();
        key(
            h,
            Key::Character(text.clone()),
            Modifiers::NONE,
            Some(&text),
        );
    }
}

#[test]
fn user_typing_run_undo_redo_navigation_and_paste_match_across_four_tiers() {
    common::on_main(|| {
        with_mock_backend(|| {
            for tier in 0..4 {
                let value = Signal::new(String::new());
                let mut h = HeadlessHarness::new(
                    app(tier, value.clone()),
                    Size {
                        width: 500.0,
                        height: 240.0,
                    },
                );
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                h.click_at(Point::new(24.0, 24.0));
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                type_keys(&mut h, "abc");
                assert_eq!(value.peek(), "abc", "tier {tier} accepts real typing");
                command(&mut h, "z", false);
                assert_eq!(value.peek(), "", "tier {tier}: one undo removes typing run");
                command(&mut h, "z", true);
                assert_eq!(value.peek(), "abc", "tier {tier}: redo restores run");
                key(&mut h, Key::ArrowLeft, Modifiers::NONE, None);
                type_keys(&mut h, "de");
                assert_eq!(
                    value.peek(),
                    "abdec",
                    "tier {tier}: navigation affects insertion"
                );
                command(&mut h, "z", false);
                assert_eq!(
                    value.peek(),
                    "abc",
                    "tier {tier}: navigation starts fresh run"
                );
                // Undo restored the caret before de, between b and c.
                type_keys(&mut h, "x");
                assert_eq!(
                    value.peek(),
                    "abxc",
                    "tier {tier}: undo restores pre-run caret"
                );
                Clipboard::write_transfer("P", None).unwrap();
                command(&mut h, "v", false);
                type_keys(&mut h, "y");
                assert_eq!(value.peek(), "abxPyc", "tier {tier}: paste then typing");
                command(&mut h, "z", false);
                assert_eq!(
                    value.peek(),
                    "abxPc",
                    "tier {tier}: post-paste typing is separate"
                );
                command(&mut h, "z", false);
                assert_eq!(
                    value.peek(),
                    "abxc",
                    "tier {tier}: single-character paste is separate"
                );
            }
        })
    });
}

#[test]
fn gap_buffer_typing_restores_the_pre_run_caret_through_generic_model_hook() {
    common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for multiline in [false, true] {
            let (app, read): (WidgetApp, Box<dyn Fn() -> String>) = if multiline {
                let builder = openapp_widgets::text_area(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("abc"),
                ));
                let handle = builder.handle();
                let field = builder.build();
                let well = openapp_widget::build_arena::paint_build(|| {
                    container().width(400.0).height(120.0).body(field)
                });
                (
                    WidgetApp::new_once(move || WidgetApp::root(column().child(well))),
                    Box::new(move || handle.text().with(str::to_owned)),
                )
            } else {
                let builder = openapp_widgets::text_field(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("abc"),
                ));
                let handle = builder.handle();
                let field = builder.build();
                let well = openapp_widget::build_arena::paint_build(|| {
                    container().width(400.0).height(120.0).body(field)
                });
                (
                    WidgetApp::new_once(move || WidgetApp::root(column().child(well))),
                    Box::new(move || handle.text().with(str::to_owned)),
                )
            };
            let mut h = HeadlessHarness::new(
                app,
                Size {
                    width: 500.0,
                    height: 240.0,
                },
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.click_at(Point::new(24.0, 24.0));
            key(&mut h, Key::End, Modifiers::NONE, None);
            type_keys(&mut h, "de");
            assert_eq!(read(), "abcde");
            command(&mut h, "z", false);
            assert_eq!(read(), "abc");
            type_keys(&mut h, "x");
            assert_eq!(
                read(),
                "abcx",
                "generic model undo restored the pre-run caret"
            );
        }
    });
}

#[test]
fn modifier_only_keys_preserve_a_continuous_typing_run() {
    common::on_main(|| {
        for tier in 0..4 {
            let value = Signal::new(String::new());
            let mut h = HeadlessHarness::new(
                app(tier, value.clone()),
                Size {
                    width: 500.0,
                    height: 240.0,
                },
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.click_at(Point::new(24.0, 24.0));
            type_keys(&mut h, "a");
            let shifted = Modifiers::NONE.with_shift(true);
            h.raw_key(Key::Shift, true, shifted, None);
            key(&mut h, Key::Character("B".into()), shifted, Some("B"));
            h.raw_key(Key::Shift, false, Modifiers::NONE, None);
            let alternate = Modifiers::NONE.with_alt(true);
            h.raw_key(Key::Alt, true, alternate, None);
            // macOS composes `é` while Option is down. Elsewhere an Alt chord
            // types nothing, and the letter arrives once Alt is up again.
            if cfg!(target_os = "macos") {
                key(&mut h, Key::Character("é".into()), alternate, Some("é"));
            }
            h.raw_key(Key::Alt, false, Modifiers::NONE, None);
            if !cfg!(target_os = "macos") {
                key(
                    &mut h,
                    Key::Character("é".into()),
                    Modifiers::NONE,
                    Some("é"),
                );
            }
            key(&mut h, Key::CapsLock, Modifiers::NONE, None);
            type_keys(&mut h, "C");
            assert_eq!(
                value.peek(),
                "aBéC",
                "tier {tier}: modifier typing dispatch"
            );
            command(&mut h, "z", false);
            assert_eq!(
                value.peek(),
                "",
                "tier {tier}: modifier-only keys preserve run"
            );
        }
    });
}
