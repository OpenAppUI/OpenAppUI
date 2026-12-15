//! **Heat 3 / U6-1 stage b — the typed date arms answer like their family.**
//!
//! With `Value::{Date, YearMonth, Time, DateTime}` carrying the civil family
//! (`CalendarDate`, `Time`, `DateTime`), the door reads the value a producer
//! already holds. The arms keep the family's own contracts:
//! - a zoned instant's `date_time()` goes to `Value::DateTime` whole and
//!   formats exactly like the same civil value built from its fields (the
//!   2026 New York DST boundaries);
//! - an out-of-range time written field by field formats as `Time::from_hms`
//!   wraps it (the door is total);
//! - `Value::DateTime` and `Value::Time { seconds: false }` are minute
//!   precision: the second never changes the text, and `seconds: true` shows
//!   it;
//! - `Value::YearMonth` names a month: the date's day never changes the text.
//!
//! COMPILE-GATED: the typed arms do not exist before the implementation commit,
//! which registers this module.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Locale;
use openapp_i18n::format::date::{zoned_date_time, CalendarDate, DateStyle, DateTime, Time};
use openapp_i18n::format::{value, Value};

const NEW_YORK: &str = "America/New_York";
const STYLES: [DateStyle; 4] = [
    DateStyle::Short,
    DateStyle::Medium,
    DateStyle::Long,
    DateStyle::Full,
];

fn locales() -> Vec<Locale> {
    ["en-US", "de", "ja", "ar-u-nu-arab"]
        .iter()
        .map(|t| t.parse().expect("locale tag"))
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a zoned instant's date_time() handed whole to Value::DateTime formats exactly like the same civil value built from its fields, at the 2026 New York DST boundaries, for every style and four locales
#[test]
fn a_zoned_instant_reaches_the_door_whole() {
    let mut failures = Vec::new();
    for (unix, (y, mo, d, h, mi)) in [
        (1_772_955_000_i64, (2026, 3, 8, 3, 30)),
        (1_793_511_000, (2026, 11, 1, 1, 30)),
        (1_793_514_600, (2026, 11, 1, 1, 30)),
    ] {
        let zoned = zoned_date_time(unix, NEW_YORK)
            .expect("a known zone")
            .date_time();
        let built = DateTime::new(CalendarDate::from_ymd(y, mo, d), Time::from_hms(h, mi, 0));
        for locale in locales() {
            for style in STYLES {
                let via_zone = value(&Value::date_time(zoned, style), &locale);
                let direct = value(&Value::date_time(built, style), &locale);
                if via_zone != direct {
                    failures.push(format!(
                        "{unix} {locale:?} {style:?}: zoned {via_zone:?}, built {direct:?}"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[U6-1 b zoned]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the typed Time / DateTime / YearMonth arms keep the civil family's contracts: an out-of-range time written field by field formats as Time::from_hms wraps it, the second shows only with seconds: true, and a YearMonth's day never changes the text
#[test]
fn the_typed_arms_keep_the_familys_contracts() {
    let mut failures = Vec::new();
    let date = CalendarDate::from_ymd(2026, 4, 27);
    for locale in locales() {
        let mut raw = Time::default();
        (raw.hour, raw.minute, raw.second) = (25, 61, 0);
        let wrapped = Time::from_hms(25, 61, 0);
        for seconds in [false, true] {
            let a = value(&Value::time(raw, seconds), &locale);
            let b = value(&Value::time(wrapped, seconds), &locale);
            if a != b {
                failures.push(format!(
                    "{locale:?}: Time 25:61 {a:?} is not its wrap {b:?} (seconds: {seconds})"
                ));
            }
        }
        let at = |second| Time::from_hms(14, 5, second);
        let quiet = |second| value(&Value::time(at(second), false), &locale);
        if quiet(0) != quiet(37) {
            failures.push(format!(
                "{locale:?}: Time without seconds shows the second ({:?} vs {:?})",
                quiet(0),
                quiet(37)
            ));
        }
        if value(&Value::time(at(0), true), &locale) == value(&Value::time(at(37), true), &locale) {
            failures.push(format!("{locale:?}: Time with seconds hides the second"));
        }
        for style in STYLES {
            let full = |second| {
                value(
                    &Value::date_time(DateTime::new(date, at(second)), style),
                    &locale,
                )
            };
            if full(0) != full(37) {
                failures.push(format!(
                    "{locale:?} {style:?}: DateTime shows the second ({:?} vs {:?})",
                    full(0),
                    full(37)
                ));
            }
        }
        let month = |day| {
            value(
                &Value::year_month(CalendarDate::from_ymd(2026, 4, day)),
                &locale,
            )
        };
        if month(1) != month(27) {
            failures.push(format!(
                "{locale:?}: YearMonth shows the day ({:?} vs {:?})",
                month(1),
                month(27)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[U6-1 b contracts]\n{}",
        failures.join("\n")
    );
}
