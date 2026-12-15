//! **The TimePicker's field cursor lands where the focus came from** (card
//! `w5-130`).
//!
//! Tab from before the picker lands on its first field (card `w5-122`);
//! Shift+Tab from after it lands on its LAST field in reading order; a click
//! lands on the segment under the press — the day period drawn at the LEFT
//! under ar-EG RTL. The runtime tells the picker why its focus arrived
//! (`EventCtx::focus_arrival`), and the picker's press arm records the pressed
//! segment before the focus arrives.
//!
//! RED before the card: every arrival landed on the first field.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Locale, Point, Size};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, column, time_picker, Time};

use crate::common::on_main;

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// A picker between two buttons, in `tag` and `direction`; nothing focused.
fn mounted(
    tag: &str,
    direction: LayoutDirection,
) -> (
    HeadlessHarness<WidgetApp>,
    Signal<Time>,
    openapp_i18n::LocaleService,
) {
    let service = openapp_i18n::install_locale_service(locale(tag));
    let time = Signal::new(Time::from_hms(14, 5, 0));
    let bound = time.clone();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(button("before"))
                .child(time_picker(bound.clone()).accessibility_label("the picker"))
                .child(button("after")),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 360.0,
            height: 240.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, time, service)
}

fn hms(t: Time) -> (u8, u8, u8) {
    (t.hour, t.minute, t.second)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=Shift+Tab from the control after a TimePicker lands its field cursor on the LAST field in reading order (en-US the day period, de the minute, ar-EG the day period), where Tab from before lands on the first
#[test]
fn shift_tab_lands_on_the_last_field() {
    on_main(|| {
        let mut failures = Vec::new();
        // (locale, direction, what one ↑ on the last reading-order field gives from 14:05)
        let cases: &[(&str, LayoutDirection, (u8, u8, u8))] = &[
            ("en-US", LayoutDirection::Ltr, (2, 5, 0)),
            ("de", LayoutDirection::Ltr, (14, 6, 0)),
            ("ar-EG", LayoutDirection::Rtl, (2, 5, 0)),
        ];
        for &(tag, direction, want) in cases {
            let (mut h, time, _service) = mounted(tag, direction);
            // Shift+Tab from nothing focused lands on the last control (the
            // button after the picker); the next Shift+Tab enters the picker.
            let shift = Modifiers::NONE.with_shift(true);
            let _ = h.chord(shift, Key::Tab);
            let before = hms(time.get());
            let _ = h.chord(shift, Key::Tab);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.press_key(Key::ArrowUp);
            if hms(time.get()) != want {
                failures.push(format!(
                    "{tag}: Shift+Tab into the picker then ↑ moved {before:?} to {:?}, want {want:?} (the last field)",
                    hms(time.get())
                ));
            }
            drop(h);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-130 backward arrival]\n{}",
            failures.join("\n")
        );
    });
}

/// One click case: the locale, its direction, the drawn slot pressed (of
/// three), and the time one ↑ then gives from 14:05.
type ClickCase = (&'static str, LayoutDirection, usize, (u8, u8, u8));

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a click on a TimePicker's segment focuses the picker with its field cursor on THAT segment (en-US the minute and the day period; ar-EG RTL the day period drawn at the left)
#[test]
fn a_click_lands_on_the_pressed_segment() {
    on_main(|| {
        let mut failures = Vec::new();
        // (locale, direction, the drawn slot pressed (of three), what one ↑ then gives from 14:05)
        let cases: &[ClickCase] = &[
            ("en-US", LayoutDirection::Ltr, 1, (14, 6, 0)),
            ("en-US", LayoutDirection::Ltr, 2, (2, 5, 0)),
            ("ar-EG", LayoutDirection::Rtl, 0, (2, 5, 0)),
            ("ar-EG", LayoutDirection::Rtl, 2, (14, 6, 0)),
        ];
        for &(tag, direction, slot, want) in cases {
            let (mut h, time, _service) = mounted(tag, direction);
            let r = h
                .find(openapp_platform::query::Query::label("the picker"))
                .unique_ax()
                .and_then(|hit| hit.bounds)
                .expect("the picker's bounds");
            let at = Point::new(
                r.origin.x + r.size.width * (slot as f32 * 2.0 + 1.0) / 6.0,
                r.origin.y + r.size.height * 0.5,
            );
            let _ = h.click_at(at);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.press_key(Key::ArrowUp);
            if hms(time.get()) != want {
                failures.push(format!(
                    "{tag}: a click on drawn slot {slot} then ↑ gave {:?}, want {want:?} (the pressed segment)",
                    hms(time.get())
                ));
            }
            drop(h);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-130 pointer arrival]\n{}",
            failures.join("\n")
        );
    });
}
