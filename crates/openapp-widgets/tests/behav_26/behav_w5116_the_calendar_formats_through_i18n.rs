//! **The calendar formats through openapp_i18n** (card `w5-116`, pair 1:
//! calendar + date).
//!
//! For the bundled languages plus de-CH, ar-EG and en-CH, a CalendarView's
//! painted month title, weekday row and day digits, and the grid's first
//! column, equal what `openapp_i18n::format` answers for the format locale:
//! the title is year + month (`format_year_month`), the names are the locale's
//! (`weekday_names`), the week starts on the locale's first day
//! (`first_weekday`, region-keyed), and the day digits come from the one number
//! formatter. A DatePicker's value is total through `format_civil_date` — a
//! year beyond the calendar's range carries the locale's digits.
//!
//! RED before the card: an English name table, column 0 = Sunday for every
//! locale, `day.to_string()` digits, the header formatting a full date, and an
//! ISO fallback with Latin digits.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::space::Point;
use openapp_geo::{Locale, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{calendar_view, date_picker, CalendarDate};

use crate::common;
use common::on_main;

use door::date::{first_weekday, format_civil_date, format_year_month, weekday_names, DateStyle};
use door::number::format_integer;

fn bounds() -> Rect {
    Rect {
        origin: Point::ZERO,
        size: Size {
            width: 320.0,
            height: 320.0,
        },
    }
}

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

const SWEEP: &[&str] = &[
    "en-US", "ja", "ar", "de", "fr", "es", "it", "de-CH", "ar-EG", "en-CH",
];

/// The texts a CalendarView paints, in paint order.
fn painted_texts(painter: &openapp_paint::test_support::MockPainter) -> Vec<String> {
    painter
        .paragraph_records()
        .iter()
        .filter_map(|r| {
            r.cache_key
                .as_ref()
                .map(|k| k.paragraph_inputs_for_test().0.to_owned())
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a CalendarView's painted title, weekday row and day digits, and its first column, equal openapp_i18n's answer for the format locale, over the bundled languages plus de-CH, ar-EG, en-CH
#[test]
fn the_calendar_paints_what_i18n_answers() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in SWEEP {
            let loc = locale(tag);
            let scope = SignalScope::new();
            scope.run(|| {
                let _service = openapp_i18n::install_locale_service(loc.clone());
                let mut cal = calendar_view(Signal::new(CalendarDate::from_ymd(2026, 3, 4)));
                let mut _geometry = crate::common::FixtureGeometry::default();
            _geometry.prepare(&mut cal, bounds());
                let texts = painted_texts(&_geometry.paint_into_mock(&cal));

                let title = format_year_month(2026, 3, &loc);
                if !texts.contains(&title) {
                    failures.push(format!("{tag}: the title {title:?} is not painted; painted {texts:?}"));
                }

                let names = weekday_names(&loc);
                let first = first_weekday(&loc).index_from_sunday() as usize;
                let want_row: Vec<String> = (0..7).map(|col| names[(first + col) % 7].clone()).collect();
                let row_found = texts.windows(7).any(|w| w == want_row.as_slice());
                if !row_found {
                    failures.push(format!("{tag}: the weekday row {want_row:?} is not painted in order; painted {texts:?}"));
                }

                for day in [1i128, 4, 31] {
                    let digits = format_integer(day, &loc, false);
                    if !texts.contains(&digits) {
                        failures.push(format!("{tag}: day {day} is not painted as {digits:?}"));
                    }
                }

                // The first column holds the locale's first weekday: in March
                // 2026 (the 1st is a Sunday) that is the (first+1)-th of March.
                let first_date = CalendarDate::from_ymd(2026, 3, first as u8 + 1);
                let xs: Vec<f32> = (1..=31)
                    .filter_map(|d| cal.day_cell_rect_for_test(CalendarDate::from_ymd(2026, 3, d)))
                    .map(|r| r.origin.x)
                    .collect();
                let leftmost = xs.iter().cloned().fold(f32::INFINITY, f32::min);
                match cal.day_cell_rect_for_test(first_date) {
                    Some(r) if (r.origin.x - leftmost).abs() < 0.5 => {}
                    Some(r) => failures.push(format!(
                        "{tag}: the first weekday ({:?}) — {first_date:?} — sits at x {} , not in the first column (x {leftmost})",
                        first_weekday(&loc),
                        r.origin.x
                    )),
                    None => failures.push(format!("{tag}: {first_date:?} has no painted cell")),
                }
            });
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
            "[w5-116 calendar]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a DatePicker's value and a CalendarView's title are total through openapp_i18n: a year beyond the calendar's range prints with the locale's digits (ar-EG), never an ISO string of Latin digits
#[test]
fn a_date_beyond_the_calendars_range_prints_through_i18n() {
    on_main(|| {
        let mut failures = Vec::new();
        let loc = locale("ar-EG");
        let scope = SignalScope::new();
        scope.run(|| {
            let _service = openapp_i18n::install_locale_service(loc.clone());
            let far = CalendarDate::from_ymd(i32::MAX, 12, 31);
            let picker = date_picker(Signal::new(Some(far)));
            let value = picker
                .accessibility()
                .and_then(|n| n.value)
                .unwrap_or_default();
            let want = format_civil_date(i32::MAX, 12, 31, &loc, DateStyle::Medium);
            if value != want {
                failures.push(format!(
                    "the DatePicker's value is {value:?}, want {want:?} (format_civil_date)"
                ));
            }
            let mut cal = calendar_view(Signal::new(far));
            let mut _geometry = crate::common::FixtureGeometry::default();
            _geometry.prepare(&mut cal, bounds());
            let texts = painted_texts(&_geometry.paint_into_mock(&cal));
            let title = format_year_month(i32::MAX, 12, &loc);
            if !texts.contains(&title) {
                failures.push(format!(
                    "the CalendarView's title {title:?} is not painted; painted {texts:?}"
                ));
            }
        });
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
            "[w5-116 total]\n{}",
            failures.join("\n")
        );
    });
}

/// Follow the shared resolver edge as well as direct format-signal reads.
/// AST calls exclude comments, literals, and similarly named unrelated helpers.
fn reads_format_locale(source: &str) -> bool {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Calls(bool);
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = &*call.func {
                let names: Vec<_> = path
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                self.0 |= names
                    .last()
                    .is_some_and(|name| name == "format_locale_signal")
                    || names.ends_with(&["numeric_domain".into(), "format_locale".into()])
                    || names.ends_with(&["format_locale".into(), "resolve".into()]);
            }
            syn::visit::visit_expr_call(self, call);
        }
    }
    let file = syn::parse_file(source).expect("format consumer source parses");
    let mut calls = Calls::default();
    calls.visit_file(&file);
    calls.0
}
#[test]
fn locale_consumer_reader_follows_only_real_shared_resolver_calls() {
    assert!(reads_format_locale(
        "fn paint(){crate::format_locale::resolve(None,Default::default,ReadMode::Tracked);}"
    ));
    assert!(reads_format_locale(
        "fn paint(){crate::numeric_domain::format_locale(&None);}"
    ));
    assert!(reads_format_locale(
        "fn paint(){openapp_i18n::format_locale_signal();}"
    ));
    assert!(!reads_format_locale(
        "fn paint(){let _=\"crate::format_locale::resolve()\"; /* format_locale_signal() */}"
    ));
    assert!(!reads_format_locale(
        "fn paint(){crate::other::resolve();crate::format_locale::unrelated();}"
    ));
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=every widget that reads the format locale has NumberField's explicit `.locale(Locale)` builder (the w5-116 ruling: an app can pin a widget's format, e.g. a 24-hour logbook) — a reader without it is a finding by file
#[test]
fn every_format_locale_reader_has_the_locale_builder() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![src.clone()];
    let mut findings = Vec::new();
    let mut readers = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs")
                || crate::rda_source::is_inlined_module(&path)
            {
                continue;
            }
            let text = crate::rda_source::read_to_string(&path).expect("read a source file");
            let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
            let code: Vec<&str> = lexed.without_comments().lines().collect();
            let rel = path
                .strip_prefix(&src)
                .unwrap_or(&path)
                .display()
                .to_string();
            // Card `w7-05`: a widget reads the format locale directly OR through
            // a resolver adapter. These two support modules accept the explicit
            // locale from their widget hosts; the actual consumers below must
            // still expose the explicit locale builder.
            if matches!(rel.as_str(), "numeric_domain.rs" | "format_locale.rs") {
                continue;
            }
            if !reads_format_locale(&text) {
                continue;
            }
            readers += 1;
            // A module directory's builder may live in its mod.rs.
            let has_builder = code.iter().any(|l| {
                l.contains("pub fn locale(")
                    && l.contains("self, locale: ")
                    && l.contains("Locale) -> Self")
            });
            if !has_builder {
                findings.push(format!("{rel}: reads the format locale but has no `pub fn locale(self, locale: Locale) -> Self` builder (NumberField's)"));
            }
        }
    }
    assert!(readers >= 5, "[w5-116 locale builder] the scan found only {readers} format-locale readers — the arm cannot see");
    findings.sort();
    assert!(
        findings.is_empty(),
        "[w5-116 locale builder]\n{}",
        findings.join("\n")
    );
}

/// What a widget speaks: its AX value, or its AX name, or (CalendarView —
/// heat 1 / U6-4: the container is unnamed) its selected day item's name.
fn spoken(w: &dyn Widget) -> String {
    let node = w.accessibility().expect("the widget publishes a node");
    node.value
        .or(node.name)
        .or_else(|| crate::common::selected_item_name(w))
        .unwrap_or_default()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=NumberField's rule over the five format-locale readers: an explicit .locale(de-DE) under an en-US service speaks what an unpinned widget speaks under de-DE, and does not move on a live switch; an unpinned widget follows the format locale live
#[test]
fn an_explicit_locale_wins_and_an_unpinned_widget_follows_live() {
    on_main(|| {
        let mut failures = Vec::new();
        let de = locale("de-DE");
        type Make = fn(Option<Locale>) -> Box<dyn Widget>;
        let makers: [(&str, Make); 5] = [
            ("NumberField", |l| {
                let f = openapp_widgets::number_field(Signal::new(Some(1234.5_f64))).precision(1);
                Box::new(match l {
                    Some(l) => f.locale(l),
                    None => f,
                })
            }),
            ("DatePicker", |l| {
                let p = date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 3, 4))));
                Box::new(match l {
                    Some(l) => p.locale(l),
                    None => p,
                })
            }),
            ("CalendarView", |l| {
                let c = calendar_view(Signal::new(CalendarDate::from_ymd(2026, 3, 4)));
                Box::new(match l {
                    Some(l) => c.locale(l),
                    None => c,
                })
            }),
            ("TimePicker", |l| {
                let t = openapp_widgets::time_picker(Signal::new(openapp_widgets::Time::from_hms(
                    14, 5, 0,
                )));
                Box::new(match l {
                    Some(l) => t.locale(l),
                    None => t,
                })
            }),
            ("DateTimePicker", |l| {
                let sig = Signal::new(openapp_widgets::DateTime {
                    date: CalendarDate::from_ymd(2026, 3, 4),
                    time: openapp_widgets::Time::from_hms(14, 5, 0),
                });
                let p = openapp_widgets::date_time_picker(sig);
                Box::new(match l {
                    Some(l) => p.locale(l),
                    None => p,
                })
            }),
        ];
        for (name, make) in makers {
            let scope = SignalScope::new();
            scope.run(|| {
                let svc = openapp_i18n::install_locale_service(locale("en-US"));
                let unpinned = openapp_widget::build_arena::paint_build(|| make(None));
                let pinned = openapp_widget::build_arena::paint_build(|| make(Some(de.clone())));
                let unpinned_en = spoken(unpinned.as_ref());
                let pinned_before = spoken(pinned.as_ref());
                svc.set_locale(de.clone());
                let unpinned_de = spoken(unpinned.as_ref());
                let pinned_after = spoken(pinned.as_ref());
                if pinned_before != unpinned_de {
                    failures.push(format!("{name}: .locale(de-DE) under en-US speaks {pinned_before:?}; unpinned under de-DE speaks {unpinned_de:?}"));
                }
                if pinned_after != pinned_before {
                    failures.push(format!("{name}: the pinned widget moved on a live switch: {pinned_before:?} → {pinned_after:?}"));
                }
                if unpinned_en == unpinned_de {
                    failures.push(format!("{name}: the unpinned widget did not follow the switch en-US → de-DE ({unpinned_en:?})"));
                }
            });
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
            "[w5-116 explicit locale]\n{}",
            failures.join("\n")
        );
    });
}

/// The one file allowed to print a value's digits by hand, with the reason.
const HAND_DIGITS_ROSTER: &[(&str, &str)] = &[(
    "lcd_display.rs",
    "a seven-segment display draws glyphs for 0–9, '-', ':' and '.' only — ASCII by design; Arabic-Indic digits have no segments",
)];

/// The card's widgets: the files whose digits must come from openapp_i18n.
const DATE_TIME_PERCENT_WIDGETS: &[&str] = &[
    "calendar_view.rs",
    "date_picker.rs",
    "date_time_picker.rs",
    "time_picker.rs",
    "progress.rs",
    "splitter.rs",
    "lcd_display.rs",
];

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=no hand-made date, time or percent format in openapp-widgets/src — no zero-padded integer field ({:02}, {:04}), no weekday/month/day-period name table, no percent literal; and in the card's widgets no digits by to_string() on a value, day or time field, except the roster (lcd_display.rs, by reason)
#[test]
fn no_widget_formats_a_date_a_time_or_a_percent_by_hand() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let names = [
        "\"Sun\"",
        "\"Mon\"",
        "\"Tue\"",
        "\"Wed\"",
        "\"Thu\"",
        "\"Fri\"",
        "\"Sat\"",
        "\"Sunday\"",
        "\"Monday\"",
        "\"January\"",
        "\"Jan\"",
        "\"AM\"",
        "\"PM\"",
    ];
    let fields = [
        "day.to_string()",
        "month.to_string()",
        "year.to_string()",
        "hour.to_string()",
        "minute.to_string()",
        "second.to_string()",
        "value.to_string()",
        "percent.to_string()",
    ];
    let mut findings = Vec::new();
    let mut rostered_seen = Vec::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs")
                || crate::rda_source::is_inlined_module(&path)
            {
                continue;
            }
            let rel = path
                .strip_prefix(&src)
                .unwrap_or(&path)
                .display()
                .to_string();
            let text = crate::rda_source::read_to_string(&path).expect("read a source file");
            let in_card = DATE_TIME_PERCENT_WIDGETS.contains(&rel.as_str());
            let rostered = HAND_DIGITS_ROSTER.iter().any(|(f, _)| *f == rel);
            for (n, line) in xtask::walk::lex(&text)
                .expect("source-presence input must lex")
                .without_comments()
                .lines()
                .enumerate()
            {
                let code = line;
                let at = || format!("{rel}:{}: `{}`", n + 1, line.trim());
                for width in ["{:02}", "{:03}", "{:04}"] {
                    if code.contains(width) {
                        findings.push(format!(
                            "{} — a zero-padded integer field (a date or time by hand)",
                            at()
                        ));
                    }
                }
                if names.iter().any(|name| code.contains(name)) {
                    findings.push(format!(
                        "{} — a weekday, month or day-period name literal",
                        at()
                    ));
                }
                if code.contains("%\"") {
                    findings.push(format!("{} — a percent literal", at()));
                }
                if in_card && fields.iter().any(|f| code.contains(f)) {
                    if rostered {
                        rostered_seen.push(rel.clone());
                    } else {
                        findings.push(format!(
                            "{} — digits by hand in a date/time/percent widget",
                            at()
                        ));
                    }
                }
            }
        }
    }
    for (file, _) in HAND_DIGITS_ROSTER {
        if !rostered_seen.iter().any(|s| s == file) {
            findings.push(format!(
                "{file}: rostered but prints no digits by hand — stale roster entry"
            ));
        }
    }
    findings.sort();
    assert!(
        findings.is_empty(),
        "[w5-116 by hand]\n{}",
        findings.join("\n")
    );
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
