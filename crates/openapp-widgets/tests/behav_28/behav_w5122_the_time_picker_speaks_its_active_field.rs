//! **The TimePicker speaks its active field, and an assistive technology can
//! adjust it** (card `w5-122`, pair 3: AX).
//!
//! The picker is ONE accessibility node (a `SpinButton`); its name stays the
//! app's (an explicit name would beat `labelled_by` and drop the app's label).
//! While it has the focus, its VALUE names the field the cursor stands on and
//! the time — "Hour, 2:05 PM" — so a cursor move is a value change, announced
//! as NumberField's and Slider's are; without the focus the value is the time
//! alone. Its numeric range is the active field's: the hour in the locale's
//! cycle (1–12 or 0–23), minutes and seconds 0–59, the day period 0–1. The
//! AT's Increment / Decrement / SetValue step or set the active field through
//! the keyboard's own path (before the card the node DECLARED these actions
//! and nothing handled them: finding K0).
//!
//! The field names and the separator are the bundled catalogs' (CLDR's field
//! display names; the blob carries none): written out per language below.
//!
//! A source arm closes K0 for every widget: each file that publishes an
//! adjustable role (`SpinButton`, `Slider`, `Splitter`) handles the value
//! action.
//!
//! RED before the card: the value was the time alone, the numeric the 24-hour
//! hour, and the AT's adjust gestures did nothing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::sync::Arc;

use openapp_geo::{Locale, Size};
use openapp_platform::{headless::HeadlessHarness, Key, WindowId};
use openapp_signals::Signal;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::WidgetApp;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{button, column, time_picker, Time};

use door::date::format_time;

use crate::common::on_main;

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// A picker (seconds shown) between two buttons in `tag`, NOT yet focused.
fn picker(
    tag: &str,
    seed: Time,
) -> (
    HeadlessHarness<WidgetApp>,
    Signal<Time>,
    openapp_i18n::LocaleService,
) {
    let service = openapp_i18n::install_locale_service(locale(tag));
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let time = Signal::new(seed);
    let bound = time.clone();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(button("before"))
                .child(
                    time_picker(bound.clone())
                        .seconds(true)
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
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, time, service)
}

/// The picker's spoken value and numeric (value, min, max).
fn spoken(h: &HeadlessHarness<WidgetApp>) -> (Option<String>, Option<(f64, f64, f64)>) {
    let hit = h
        .find(openapp_platform::query::Query::label("the picker"))
        .unique_ax()
        .expect("the picker publishes its node");
    let numeric = hit
        .node
        .state
        .numeric
        .and_then(|n| Some((n.value?, n.min?, n.max?)));
    (hit.node.value.clone(), numeric)
}

/// The catalogs' field names (hour, minute, second, day period) and the
/// separator between the field and the time, per strings language.
fn names(tag: &str) -> ([&'static str; 4], &'static str) {
    match &tag[..2] {
        "en" => (["Hour", "Minute", "Second", "AM/PM"], ", "),
        "de" => (["Stunde", "Minute", "Sekunde", "Tageshälfte"], ", "),
        "fr" => (["Heure", "Minute", "Seconde", "Cadran"], ", "),
        "es" => (["Hora", "Minuto", "Segundo", "a. m./p. m."], ", "),
        "it" => (["Ora", "Minuto", "Secondo", "AM/PM"], ", "),
        "ja" => (["時", "分", "秒", "午前/午後"], "、"),
        "ar" => (["الساعات", "الدقائق", "الثواني", "ص/م"], "، "),
        other => panic!("no catalog oracle for {other}"),
    }
}

/// Strip the bidi isolation marks a formatted time or a translated string may
/// carry (the published value strips them too).
fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect()
}

/// One sweep row: the locale, its reading-order fields (indexes into
/// [`names`]) and the hour's numeric (value, min, max).
type SpokenCase = (&'static str, &'static [usize], (f64, f64, f64));

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a TimePicker's spoken value is the time alone without the focus and "<field>, <time>" (the catalog's field name) with it, following Tab through the fields; its numeric range is the active field's (the hour in the locale's cycle, 0–59, the day period 0–1) — over the seven bundled languages and ar-EG
#[test]
fn the_value_names_the_active_field_and_the_numeric_is_its_range() {
    on_main(|| {
        let mut failures = Vec::new();
        // (locale, the reading-order fields as indexes into `names`, the hour's (value, min, max))
        let sweep: &[SpokenCase] = &[
            ("en-US", &[0, 1, 2, 3], (2.0, 1.0, 12.0)),
            ("de", &[0, 1, 2], (14.0, 0.0, 23.0)),
            ("fr", &[0, 1, 2], (14.0, 0.0, 23.0)),
            ("es", &[0, 1, 2], (14.0, 0.0, 23.0)),
            ("it", &[0, 1, 2], (14.0, 0.0, 23.0)),
            ("ja", &[0, 1, 2], (14.0, 0.0, 23.0)),
            ("ar-EG", &[0, 1, 2, 3], (2.0, 1.0, 12.0)),
        ];
        let seed = Time::from_hms(14, 5, 9);
        for &(tag, fields, hour) in sweep {
            let (mut h, _time, _service) = picker(tag, seed);
            let time_text = plain(&format_time(14, 5, Some(9), &locale(tag)));
            let (value, _) = spoken(&h);
            if value.as_deref().map(plain) != Some(time_text.clone()) {
                failures.push(format!("{tag}: without the focus the value is {value:?}, want the time alone {time_text:?}"));
            }
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let _ = h.press_key(Key::Tab);
                let _ = h.press_key(Key::Tab);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (words, sep) = names(tag);
            for &f in fields {
                let want = format!("{}{sep}{time_text}", words[f]);
                let (value, numeric) = spoken(&h);
                if value.as_deref().map(plain) != Some(want.clone()) {
                    failures.push(format!(
                        "{tag}: on the {} field the value is {value:?}, want {want:?}",
                        words[f]
                    ));
                }
                let range = match f {
                    0 => hour,
                    1 => (5.0, 0.0, 59.0),
                    2 => (9.0, 0.0, 59.0),
                    _ => (1.0, 0.0, 1.0),
                };
                if numeric != Some(range) {
                    failures.push(format!(
                        "{tag}: on the {} field the numeric is {numeric:?}, want {range:?}",
                        words[f]
                    ));
                }
                let _ = h.press_key(Key::Tab);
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
            "[w5-122 spoken field]\n{}",
            failures.join("\n")
        );
    });
}

fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    for_test
}

fn spin_button(h: &HeadlessHarness<WidgetApp>) -> accesskit::NodeId {
    let update = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit();
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::SpinButton)
        .map(|(id, _)| *id)
        .expect("the picker publishes a SpinButton")
}

fn act(
    h: &mut HeadlessHarness<WidgetApp>,
    router: &ActionRequestRouter,
    action: accesskit::Action,
    value: Option<f64>,
) {
    let target = spin_button(h);
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: value.map(accesskit::ActionData::NumericValue),
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=an AT's Increment / Decrement / SetValue on a TimePicker's node step or set the active field (SetValue clamped to the field's range; the day period 0/1), and on an unfocused picker step the hour — the adjust gestures the node declares are handled (finding K0)
#[test]
fn the_value_action_steps_the_active_field() {
    on_main(|| {
        let mut failures = Vec::new();
        let (mut h, time, _service) = picker("en-US", Time::from_hms(14, 5, 9));
        let router = install_at(&mut h);
        let hms = |t: Time| (t.hour, t.minute, t.second);
        let mut check = |what: &str, got: Time, want: (u8, u8, u8)| {
            if hms(got) != want {
                failures.push(format!("{what}: {:?}, want {want:?}", hms(got)));
            }
        };
        act(&mut h, &router, accesskit::Action::Increment, None);
        check(
            "Increment on the unfocused picker (the hour)",
            time.get(),
            (15, 5, 9),
        );
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = h.press_key(Key::Tab);
            let _ = h.press_key(Key::Tab);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        act(&mut h, &router, accesskit::Action::Increment, None);
        check("Increment on the hour", time.get(), (16, 5, 9));
        act(&mut h, &router, accesskit::Action::SetValue, Some(9.0));
        check(
            "SetValue 9 on the 12-hour hour (PM kept)",
            time.get(),
            (21, 5, 9),
        );
        act(&mut h, &router, accesskit::Action::SetValue, Some(13.0));
        check(
            "SetValue 13 on the 12-hour hour (clamped to 12, PM kept)",
            time.get(),
            (12, 5, 9),
        );
        let _ = h.press_key(Key::Tab);
        act(&mut h, &router, accesskit::Action::Decrement, None);
        check("Decrement on the minute", time.get(), (12, 4, 9));
        let _ = h.press_key(Key::Tab);
        act(&mut h, &router, accesskit::Action::SetValue, Some(70.0));
        check(
            "SetValue 70 on the second (clamped to 59)",
            time.get(),
            (12, 4, 59),
        );
        let _ = h.press_key(Key::Tab);
        act(&mut h, &router, accesskit::Action::SetValue, Some(0.0));
        check("SetValue 0 on the day period (AM)", time.get(), (0, 4, 59));
        act(&mut h, &router, accesskit::Action::Increment, None);
        check(
            "Increment on the day period (+12 h)",
            time.get(),
            (12, 4, 59),
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-122 value action]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=every openapp-widgets source file whose code publishes an adjustable role (SpinButton, Slider, Splitter) — for which accesskit declares Increment / Decrement / SetValue — overrides Widget::set_accessibility_value_action (finding K0: TimePicker declared them and handled none)
#[test]
fn every_adjustable_role_publisher_handles_the_value_action() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let roles = ["AxRole::SpinButton", "AxRole::Slider", "AxRole::Splitter"];
    let mut findings = Vec::new();
    let mut publishers = Vec::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let rel = path
                .strip_prefix(&src)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let text = std::fs::read_to_string(&path).expect("read a source file");
            let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
            let code: Vec<&str> = lexed.without_comments().lines().collect();
            let publishes = code.iter().find(|l| roles.iter().any(|r| l.contains(r)));
            if let Some(line) = publishes {
                publishers.push(rel.clone());
                if !(code.iter().any(|l| l.contains("fn accessibility_actions"))
                    && code.iter().any(|l| l.contains(".values(")))
                {
                    findings.push(format!(
                        "{rel}: publishes an adjustable role (`{}`) but does not handle the value action — the AT's Increment / Decrement / SetValue are declared and do nothing",
                        line.trim()
                    ));
                }
            }
        }
    }
    // The arm must see the publishers it is about (a vacuous scan proves nothing).
    for known in ["slider.rs", "time_picker.rs", "number/mod.rs"] {
        if !publishers.iter().any(|p| p == known) {
            findings.push(format!("{known}: expected among the adjustable-role publishers, not found — the scan sees nothing"));
        }
    }
    findings.sort();
    assert!(findings.is_empty(), "[w5-122 K0]\n{}", findings.join("\n"));
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
