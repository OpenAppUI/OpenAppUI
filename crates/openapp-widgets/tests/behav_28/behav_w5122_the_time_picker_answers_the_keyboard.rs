//! **The TimePicker answers the keyboard** (card `w5-122`, pair 1: keyboard).
//!
//! A focused TimePicker has a field cursor on one of its segments (the fields
//! of the locale's time, card `w5-116`). Focus arriving forward puts it on the
//! first field in reading order. Then:
//! - ← / → move to the segment DRAWN on that side (under RTL the day period of
//!   ar-EG is drawn at the left); past the last segment on a side the key is
//!   not the picker's (it returns `Ignored`, and the cursor stays);
//! - ↑ / ↓ step the active field exactly as a wheel tick over it does (the
//!   hour and minute wrap, the day period moves the time by twelve hours);
//!   auto-repeat steps too;
//! - Tab / Shift+Tab walk the fields in READING order and leave the picker past
//!   the last / first field;
//! - digits (ASCII and the locale's own) type the active field: a digit that a
//!   second digit could still complete waits for it, one that cannot commits
//!   and moves the cursor on; an impossible pair starts anew with its second
//!   digit (so "1" "3" on a 12-hour hour is 3); Backspace drops a waiting
//!   digit; a keystroke counts once (its `KeyDown`, not its `TextInput`);
//! - on the day period, the first letter where the locale's two names differ
//!   picks one (en a / p, ar ص / م, ja 前 / 後), and so do the Latin a / p in
//!   every 12-hour locale.
//!
//! The drawn orders are written out per locale below — the specification, not
//! derived from the widget.
//!
//! RED before the card: a TimePicker answered no key at all.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Locale, Size};
use openapp_platform::{headless::HeadlessHarness, EventResult, Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, column, time_picker, Time};

use crate::common::on_main;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum F {
    H,
    M,
    S,
    P,
}

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// A picker between two buttons, in `tag`'s format locale and `direction`,
/// focused forward (Tab from the button before it). Returns the harness, the
/// bound time and the locale service (keep it alive for the picker's life).
fn focused_picker(
    tag: &str,
    direction: LayoutDirection,
    seed: Time,
    seconds: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    Signal<Time>,
    openapp_i18n::LocaleService,
) {
    let service = openapp_i18n::install_locale_service(locale(tag));
    let time = Signal::new(seed);
    let bound = time.clone();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(button("before"))
                .child(
                    time_picker(bound.clone())
                        .seconds(seconds)
                        .accessibility_label("the picker"),
                )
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
    let _ = h.press_key(Key::Tab); // the button before
    let _ = h.press_key(Key::Tab); // the picker, arriving forward
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, time, service)
}

fn done() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
}

fn hms(t: Time) -> (u8, u8, u8) {
    (t.hour, t.minute, t.second)
}

/// What one ↑ (`up`) or ↓ on `field` does to `t`: a wheel tick's arithmetic.
fn stepped(t: Time, field: F, up: bool) -> Time {
    let d: i32 = if up { 1 } else { -1 };
    let wrap = |v: u8, n: i32| ((v as i32 + d).rem_euclid(n)) as u8;
    match field {
        F::H => Time::from_hms(wrap(t.hour, 24), t.minute, t.second),
        F::M => Time::from_hms(t.hour, wrap(t.minute, 60), t.second),
        F::S => Time::from_hms(t.hour, t.minute, wrap(t.second, 60)),
        F::P => Time::from_hms((t.hour + 12) % 24, t.minute, t.second),
    }
}

/// The segments as DRAWN, left to right, with seconds shown (the
/// specification; the cursor starts on the hour in every one of them).
const DRAWN: &[(&str, LayoutDirection, &[F])] = &[
    ("en-US", LayoutDirection::Ltr, &[F::H, F::M, F::S, F::P]),
    ("en-001", LayoutDirection::Ltr, &[F::H, F::M, F::S, F::P]),
    ("de", LayoutDirection::Ltr, &[F::H, F::M, F::S]),
    ("ja", LayoutDirection::Ltr, &[F::H, F::M, F::S]),
    ("en-US-u-hc-h23", LayoutDirection::Ltr, &[F::H, F::M, F::S]),
    ("ar-EG", LayoutDirection::Rtl, &[F::P, F::H, F::M, F::S]),
];

/// The segments in READING order (Tab's order), with seconds shown.
const READING: &[(&str, LayoutDirection, &[F])] = &[
    ("en-US", LayoutDirection::Ltr, &[F::H, F::M, F::S, F::P]),
    ("de", LayoutDirection::Ltr, &[F::H, F::M, F::S]),
    ("ar-EG", LayoutDirection::Rtl, &[F::H, F::M, F::S, F::P]),
];

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a focused TimePicker's ← / → move the field cursor to the segment drawn on that side (mirrored under RTL), stop at the ends without taking the key, and ↑ / ↓ step the active field as a wheel tick does — over en-US, en-001, de, ja, en-US-u-hc-h23 and ar-EG
#[test]
fn the_arrows_walk_the_fields_as_drawn_and_step_them_as_the_wheel() {
    on_main(|| {
        let mut failures = Vec::new();
        for &(tag, direction, drawn) in DRAWN {
            for (side, key) in [(1_i32, Key::ArrowRight), (-1, Key::ArrowLeft)] {
                let (mut h, time, _service) =
                    focused_picker(tag, direction, Time::from_hms(14, 5, 9), true);
                let start = drawn
                    .iter()
                    .position(|f| *f == F::H)
                    .expect("an hour segment");
                let mut at = start as i32;
                // The field under the cursor first, then every field on `side`.
                loop {
                    let field = drawn[at as usize];
                    for up in [true, false] {
                        let before = time.get();
                        let r = h.press_key(if up { Key::ArrowUp } else { Key::ArrowDown });
                        let want = stepped(before, field, up);
                        if time.get() != want || r != EventResult::Handled {
                            failures.push(format!(
                                "{tag} {direction:?}: {} on the {field:?} segment gave {:?} ({r:?}), want {:?} (Handled)",
                                if up { "↑" } else { "↓" },
                                hms(time.get()),
                                hms(want)
                            ));
                        }
                    }
                    let next = at + side;
                    let r = h.press_key(key.clone());
                    if next < 0 || next >= drawn.len() as i32 {
                        if r != EventResult::Ignored {
                            failures.push(format!("{tag} {direction:?}: {key:?} past the last segment on its side was taken ({r:?}), want Ignored"));
                        }
                        // The cursor stayed: ↑ still steps the same field.
                        let before = time.get();
                        let _ = h.press_key(Key::ArrowUp);
                        if time.get() != stepped(before, field, true) {
                            failures.push(format!("{tag} {direction:?}: after {key:?} at the end, ↑ no longer steps the {field:?} segment"));
                        }
                        break;
                    }
                    if r != EventResult::Handled {
                        failures.push(format!("{tag} {direction:?}: {key:?} from the {field:?} segment returned {r:?}, want Handled"));
                    }
                    at = next;
                }
                drop(h);
                done();
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-122 arrows]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=Tab / Shift+Tab walk a focused TimePicker's fields in reading order and leave it past the last / first field (the next / previous focusable takes the keys)
#[test]
fn tab_walks_the_fields_in_reading_order_and_leaves_past_the_last() {
    on_main(|| {
        let mut failures = Vec::new();
        for &(tag, direction, reading) in READING {
            // Forward: Tab from the first field through every field, then out.
            let (mut h, time, _service) =
                focused_picker(tag, direction, Time::from_hms(14, 5, 9), true);
            for (i, field) in reading.iter().enumerate() {
                let before = time.get();
                let _ = h.press_key(Key::ArrowUp);
                if time.get() != stepped(before, *field, true) {
                    failures.push(format!("{tag}: after {i} Tab(s) the cursor is not on the {field:?} segment ({:?} → {:?})", hms(before), hms(time.get())));
                }
                let _ = h.press_key(Key::Tab);
            }
            let before = time.get();
            let _ = h.press_key(Key::ArrowUp);
            if time.get() != before {
                failures.push(format!("{tag}: Tab past the last field did not leave the picker (↑ still moved it to {:?})", hms(time.get())));
            }
            drop(h);
            done();
            // Backward: Tab to the last field, then Shift+Tab back to the first, then out.
            let (mut h, time, _service) =
                focused_picker(tag, direction, Time::from_hms(14, 5, 9), true);
            for _ in 1..reading.len() {
                let _ = h.press_key(Key::Tab);
            }
            for (i, field) in reading.iter().enumerate().rev() {
                let before = time.get();
                let _ = h.press_key(Key::ArrowUp);
                if time.get() != stepped(before, *field, true) {
                    failures.push(format!("{tag}: walking back, at index {i} the cursor is not on the {field:?} segment"));
                }
                let _ = h.chord(Modifiers::NONE.with_shift(true), Key::Tab);
            }
            let before = time.get();
            let _ = h.press_key(Key::ArrowUp);
            if time.get() != before {
                failures.push(format!(
                    "{tag}: Shift+Tab before the first field did not leave the picker"
                ));
            }
            drop(h);
            done();
        }
        assert!(failures.is_empty(), "[w5-122 tab]\n{}", failures.join("\n"));
    });
}

/// Type `keys` (each one `KeyDown` + `KeyUp`) into a picker focused on its
/// first field, and return the time after each.
fn typed(tag: &str, direction: LayoutDirection, seed: Time, keys: &[Key]) -> Vec<(u8, u8, u8)> {
    let (mut h, time, _service) = focused_picker(tag, direction, seed, false);
    let out = keys
        .iter()
        .map(|k| {
            let _ = h.press_key(k.clone());
            hms(time.get())
        })
        .collect();
    drop(h);
    done();
    out
}

fn ch(s: &str) -> Key {
    Key::Character(s.to_string())
}

/// One typing case: the locale, its direction, the seed, the keys, and the
/// time after each key.
type DigitCase = (
    &'static str,
    LayoutDirection,
    Time,
    Vec<Key>,
    Vec<(u8, u8, u8)>,
);

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=digits (ASCII and the locale's) type a TimePicker's active field — a completable digit waits, one that cannot be completed commits and moves on, an impossible pair starts anew with its second digit, the 12-hour hour keeps its day period, Backspace drops the waiting digit
#[test]
fn digits_type_the_active_field() {
    on_main(|| {
        let ltr = LayoutDirection::Ltr;
        let pm = Time::from_hms(14, 5, 0);
        let am = Time::from_hms(2, 5, 0);
        // (locale, direction, seed, keys, the time after each key)
        let cases: Vec<DigitCase> = vec![
            // 12-hour: "2" cannot be completed (20+ is no 12-hour hour) → 2 PM, on to the minute;
            // "3" waits (30–39) and reads :03 meanwhile; "7" completes :37.
            (
                "en-US",
                ltr,
                pm,
                vec![ch("2"), ch("3"), ch("7")],
                vec![(14, 5, 0), (14, 3, 0), (14, 37, 0)],
            ),
            // "1" waits (10–12 are hours): 1 PM now; "1" completes 11 → 11 PM.
            (
                "en-US",
                ltr,
                pm,
                vec![ch("1"), ch("1")],
                vec![(13, 5, 0), (23, 5, 0)],
            ),
            // "1" "3": 13 is no 12-hour hour → starts anew with 3, which commits → 3 PM.
            (
                "en-US",
                ltr,
                pm,
                vec![ch("1"), ch("3"), ch("4")],
                vec![(13, 5, 0), (15, 5, 0), (15, 4, 0)],
            ),
            // The edge hours: "1" "2" at AM is midnight, at PM noon.
            (
                "en-US",
                ltr,
                am,
                vec![ch("1"), ch("2")],
                vec![(1, 5, 0), (0, 5, 0)],
            ),
            (
                "en-US",
                ltr,
                pm,
                vec![ch("1"), ch("2")],
                vec![(13, 5, 0), (12, 5, 0)],
            ),
            // "0" alone is no 12-hour hour: nothing moves until "5" → 5 PM.
            (
                "en-US",
                ltr,
                pm,
                vec![ch("0"), ch("5")],
                vec![(14, 5, 0), (17, 5, 0)],
            ),
            // Backspace drops the waiting "1": the hour is back to 2 PM, and the cursor stays.
            (
                "en-US",
                ltr,
                pm,
                vec![ch("1"), Key::Backspace, ch("4")],
                vec![(13, 5, 0), (14, 5, 0), (16, 5, 0)],
            ),
            // 24-hour: "2" waits, "5" makes 25 → anew: 5 commits → 05; "7" on the minute commits → :07.
            (
                "de",
                ltr,
                pm,
                vec![ch("2"), ch("5"), ch("7")],
                vec![(2, 5, 0), (5, 5, 0), (5, 7, 0)],
            ),
            (
                "de",
                ltr,
                pm,
                vec![ch("2"), ch("3"), ch("5"), ch("9")],
                vec![(2, 5, 0), (23, 5, 0), (23, 5, 0), (23, 59, 0)],
            ),
            // The locale's digits: ar-EG's Arabic-Indic "١" "١" → 11 PM (the day period kept).
            (
                "ar-EG",
                LayoutDirection::Rtl,
                pm,
                vec![ch("١"), ch("١")],
                vec![(13, 5, 0), (23, 5, 0)],
            ),
            // ASCII digits in ar-EG too.
            (
                "ar-EG",
                LayoutDirection::Rtl,
                pm,
                vec![ch("9")],
                vec![(21, 5, 0)],
            ),
        ];
        let mut failures = Vec::new();
        for (tag, direction, seed, keys, want) in cases {
            let got = typed(tag, direction, seed, &keys);
            if got != want {
                failures.push(format!(
                    "{tag}: {keys:?} from {:?} gave {got:?}, want {want:?}",
                    hms(seed)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-122 digits]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=on a TimePicker's day-period segment the first letter where the locale's two day-period names differ picks one, and so do the Latin a / p in every 12-hour locale
#[test]
fn the_day_period_takes_its_letters() {
    on_main(|| {
        // (locale, direction, the arrow from the hour to the day period — ja writes
        // the day period first, "午前9:05" — AM key, PM key)
        let cases: &[(&str, LayoutDirection, Key, &str, &str)] = &[
            ("en-US", LayoutDirection::Ltr, Key::ArrowRight, "a", "p"),
            ("en-US", LayoutDirection::Ltr, Key::ArrowRight, "A", "P"),
            ("ar-EG", LayoutDirection::Rtl, Key::ArrowLeft, "ص", "م"),
            ("ar-EG", LayoutDirection::Rtl, Key::ArrowLeft, "a", "p"),
            (
                "ja-u-hc-h12",
                LayoutDirection::Ltr,
                Key::ArrowLeft,
                "前",
                "後",
            ),
            (
                "ja-u-hc-h12",
                LayoutDirection::Ltr,
                Key::ArrowLeft,
                "a",
                "p",
            ),
        ];
        let mut failures = Vec::new();
        for (tag, direction, towards, am_key, pm_key) in cases {
            let (mut h, time, _service) =
                focused_picker(tag, *direction, Time::from_hms(9, 5, 0), false);
            // To the day period: past the minute on the drawn side.
            for _ in 0..2 {
                let _ = h.press_key(towards.clone());
            }
            let _ = h.press_key(ch(pm_key));
            if hms(time.get()) != (21, 5, 0) {
                failures.push(format!(
                    "{tag}: {pm_key:?} on the day period gave {:?}, want (21, 5, 0)",
                    hms(time.get())
                ));
            }
            let _ = h.press_key(ch(pm_key));
            if hms(time.get()) != (21, 5, 0) {
                failures.push(format!(
                    "{tag}: {pm_key:?} again moved the time to {:?} (it picks, it does not toggle)",
                    hms(time.get())
                ));
            }
            let _ = h.press_key(ch(am_key));
            if hms(time.get()) != (9, 5, 0) {
                failures.push(format!(
                    "{tag}: {am_key:?} on the day period gave {:?}, want (9, 5, 0)",
                    hms(time.get())
                ));
            }
            drop(h);
            done();
        }
        assert!(
            failures.is_empty(),
            "[w5-122 day period]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a real keystroke (KeyDown + TextInput through the platform translator) types one digit into a TimePicker, and an auto-repeated ↑ steps the active field
#[test]
fn a_keystroke_counts_once_and_auto_repeat_steps() {
    on_main(|| {
        let mut failures = Vec::new();
        let (mut h, time, _service) = focused_picker(
            "en-US",
            LayoutDirection::Ltr,
            Time::from_hms(14, 5, 0),
            false,
        );
        for d in ["1", "2"] {
            let _ = h.raw_key(ch(d), true, Modifiers::NONE, Some(d));
            let _ = h.raw_key(ch(d), false, Modifiers::NONE, None);
        }
        if hms(time.get()) != (12, 5, 0) {
            failures.push(format!("the keystrokes \"1\" \"2\" (KeyDown + TextInput each) gave {:?}, want (12, 5, 0) — a digit counted twice or not at all", hms(time.get())));
        }
        // The cursor moved on to the minute; an auto-repeated ↑ steps it.
        for _ in 0..3 {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowUp,
                    modifiers: Modifiers::NONE,
                    repeat: true,
                }
                .build(),
            );
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if hms(time.get()) != (12, 8, 0) {
            failures.push(format!(
                "three auto-repeated ↑ on the minute gave {:?}, want (12, 8, 0)",
                hms(time.get())
            ));
        }
        drop(h);
        done();
        assert!(
            failures.is_empty(),
            "[w5-122 keystroke]\n{}",
            failures.join("\n")
        );
    });
}
