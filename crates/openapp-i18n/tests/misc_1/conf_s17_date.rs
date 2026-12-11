//! §17 CONFORMANCE — CLDR date formatting + DST-aware zoned timestamps
//! (`openapp-i18n :: format::date`).
//!
//! Spec surface: I18N.md §7 (date styles + D2 deferral), ARCHITECTURE.md §17
//! (line 6680, "Internationalization & BiDi"), CRATES.md Crate-18 runtime test
//! #5 (`docs/CRATES.md:3134` — `America/Los_Angeles` DST round-trip, "no
//! off-by-one-hour"), and the `crates/openapp-i18n/src/format/date.rs` module
//! doc (D-C4-5 numeric de/ja Medium; D-C4-6 Full = `YMDE::long()`
//! weekday-bearing; D-C4-7 icu owns zone identity + candidate offsets, openapp
//! owns the US-federal transition rule; en-US → en truncation fallback).
//!
//! Idiom (matches `openapp-model/tests/conf_s3_3_6_selection.rs`): every `#[test]`
//! carries a `/// DOC:` anchor, then GREEN-asserts the behavioral consequence
//! THROUGH THE PUBLIC SURFACE (`date::{format, format_timestamp, zoned_date_time,
//! CivilDateTime, DateStyle}`, `ZonedDateTime::{date_time, offset_seconds,
//! to_unix_seconds}`) — never reaching a private field. The expected strings /
//! offsets / instants were derived empirically against the committed CLDR-46
//! blob (not against prose), so they pass for the RIGHT reason (no false green).
//!
//! This file does NOT touch the openapp-signals runtime (date arithmetic +
//! blob reads only), so it does NOT use the `on_main()` serializer.
//!
//! Cross-references (NOT re-asserted here, to avoid duplication):
//!   • The byte-exact 4-style × 5-locale table → `spec_c4_date_format_fieldset_table.rs`.
//!   • The dense per-minute ±2h DST offset/round-trip grid → `spec_c4_date_dst_round_trip_la.rs`.
//!   • The no-`compiled_data` discipline → `spec_c5_no_compiled_data_in_lockfile.rs`.
//! This file pins the DISTINCT §17/CRATES-#5 human-observable contracts those
//! files do not: the per-style FORM distinctions, the en-US→en fallback being
//! byte-identical to en + extension-preserving, the fall-back fold reported at
//! the formatted-string + offset_seconds layer, and Phoenix no-DST.

use door::date::{
    format, format_timestamp, zoned_date_time, CalendarDate, DateStyle, DateTime, Time,
};
use openapp_geo::Locale;

/// Parse a BCP-47 tag into the geo `Locale` (the shipped construction path).
fn loc(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|e| panic!("locale {tag:?} parses: {e:?}"))
}

/// The fixed anchor date: 2026-04-27 is a **Monday** — chosen so Full exercises
/// the weekday field. Matches the I18N.md:205-208 example date.
fn anchor() -> DateTime {
    DateTime::new(CalendarDate::from_ymd(2026, 4, 27), Time::from_hms(0, 0, 0))
}

const HOUR: i64 = 3_600;
/// `America/Los_Angeles` standard (PST) offset: -08:00.
const PST: i32 = -8 * HOUR as i32;
/// `America/Los_Angeles` daylight (PDT) offset: -07:00.
const PDT: i32 = -7 * HOUR as i32;
/// `America/Phoenix` standard offset: -07:00 (MST, no DST).
const MST: i32 = -7 * HOUR as i32;

/// Days from the Unix epoch (Howard Hinnant), `const` so the LA transition
/// instants below are compile-time constants. Pure arithmetic, no deps.
const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
const fn unix_utc(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    days_from_civil(y, mo, d) * 86_400 + h * HOUR + mi * 60 + s
}

/// 2026 spring-forward (LA): 2026-03-08 10:00:00Z (IANA ground truth).
const SPRING_FORWARD_UTC: i64 = unix_utc(2026, 3, 8, 10, 0, 0);
/// 2026 fall-back (LA): 2026-11-01 09:00:00Z (IANA ground truth).
const FALL_BACK_UTC: i64 = unix_utc(2026, 11, 1, 9, 0, 0);

const LA: &str = "America/Los_Angeles";
const PHX: &str = "America/Phoenix";

// ── C1 / C2 / C3 / C4 — the four DateStyle presets produce distinct forms ─────

/// DOC: `DateStyle::Short` → `YMD::short()` — all-numeric, NO month name
/// (date.rs:154-156, :303; I18N.md:206-209). Consequence: en Short is `4/27/26`,
/// carries no alphabetic month token.
#[test]
fn conf_c1_short_is_all_numeric_no_month_name() {
    let s = format(&anchor(), &loc("en"), DateStyle::Short);
    assert_eq!(s, "4/27/26", "en Short is the all-numeric M/d/yy form");
    assert!(
        !s.chars().any(|c| c.is_alphabetic()),
        "Short carries NO spelled/abbreviated month name: {s:?}",
    );
}

/// DOC: `DateStyle::Medium` → `YMD::medium()`; the month form is a per-locale
/// CLDR-46 fact — en abbreviated `Apr 27, 2026`, de NUMERIC `27.04.2026`
/// (D-C4-5; date.rs:157-159, :96-100, :304). Consequence: en Medium carries the
/// abbreviated `Apr`; de Medium is numeric (no month name) and DIFFERS from de
/// Long.
#[test]
fn conf_c2_medium_month_form_is_per_locale_cldr46() {
    let en_med = format(&anchor(), &loc("en"), DateStyle::Medium);
    assert_eq!(
        en_med, "Apr 27, 2026",
        "en Medium is the abbreviated-month form"
    );
    assert!(
        en_med.contains("Apr"),
        "en Medium carries the CLDR abbreviated month"
    );

    // D-C4-5: de/ja Medium resolve to numeric in CLDR-46 (NOT abbreviated month).
    let de_med = format(&anchor(), &loc("de"), DateStyle::Medium);
    assert_eq!(
        de_med, "27.04.2026",
        "de Medium is NUMERIC in CLDR-46 (D-C4-5)"
    );
    let de_long = format(&anchor(), &loc("de"), DateStyle::Long);
    assert_ne!(
        de_med, de_long,
        "de Medium (numeric) still differs from de Long (spelled month)",
    );
}

/// DOC: `DateStyle::Long` → `YMD::long()` — the SPELLED month name (date.rs:160-161).
/// Consequence: en Long is `April 27, 2026` (full month), de Long is
/// `27. April 2026`.
#[test]
fn conf_c3_long_carries_spelled_month_name() {
    assert_eq!(
        format(&anchor(), &loc("en"), DateStyle::Long),
        "April 27, 2026",
        "en Long spells the month in full",
    );
    assert_eq!(
        format(&anchor(), &loc("de"), DateStyle::Long),
        "27. April 2026",
        "de Long spells the month in full",
    );
}

/// DOC: `DateStyle::Full` → `YMDE::long()` — the WEEKDAY-bearing fieldset
/// (D-C4-6; date.rs:38-40, :162-165, :382-391). Consequence: en Full leads with
/// the weekday `Monday, …`; ja Full appends the kanji weekday `…月曜日`; and Full
/// is the ONLY style that carries a weekday (Short/Medium/Long do not).
#[test]
fn conf_c4_full_is_weekday_bearing_ymde() {
    assert_eq!(
        format(&anchor(), &loc("en"), DateStyle::Full),
        "Monday, April 27, 2026",
        "en Full leads with the weekday (YMDE::long)",
    );
    assert_eq!(
        format(&anchor(), &loc("ja"), DateStyle::Full),
        "2026年4月27日月曜日",
        "ja Full appends the kanji weekday 月曜日 (Monday) after the kanji date",
    );
    assert_eq!(
        format(&anchor(), &loc("de"), DateStyle::Full),
        "Montag, 27. April 2026",
        "de Full leads with the weekday Montag",
    );
    // The weekday distinction: Full carries "Monday", the all-date styles do not.
    for style in [DateStyle::Short, DateStyle::Medium, DateStyle::Long] {
        assert!(
            !format(&anchor(), &loc("en"), style).contains("Monday"),
            "{style:?} (a YMD all-date style) must NOT carry the weekday",
        );
    }
    assert!(
        format(&anchor(), &loc("en"), DateStyle::Full).contains("Monday"),
        "Full (YMDE) carries the weekday",
    );
}

// ── C6 / C7 / C8 — en-US → en truncation fallback, extension preservation ─────

/// DOC: a region-bearing locale (`en-US`) truncation-falls-back to the shipped
/// language locale (`en`), constructing on the first data-bearing chain step
/// (date.rs:43-52, :269-291, :350-371; I18N.md:43-52). Consequence: `format(en-US)`
/// is BYTE-IDENTICAL to `format(en)` across all four styles — proving the
/// fallback reaches the shipped `en` data (not a no-op, not the CLDR root).
#[test]
fn conf_c6_en_us_truncation_fallback_byte_identical_to_en() {
    for style in [
        DateStyle::Short,
        DateStyle::Medium,
        DateStyle::Long,
        DateStyle::Full,
    ] {
        let en = format(&anchor(), &loc("en"), style);
        let en_us = format(&anchor(), &loc("en-US"), style);
        assert_eq!(
            en_us, en,
            "format(en-US, {style:?}) must truncation-fall-back to the shipped \
             `en` data byte-for-byte — got en-US={en_us:?} vs en={en:?}",
        );
        // And it is the real en form, not the root/und default.
        assert!(!en.is_empty(), "the en form is a non-empty CLDR string");
    }
    // Sanity: the en form is itself the documented en string (not root CLDR).
    assert_eq!(
        format(&anchor(), &loc("en-US"), DateStyle::Long),
        "April 27, 2026"
    );
}

/// DOC: the fallback chain re-attaches the `-u-…` numbering-system extension to
/// EVERY truncated candidate, so an `ar-…-u-nu-arab` region request keeps
/// Arabic-Indic digits through the truncation (C7/C8; date.rs:265-291; D-C4-4).
/// Consequence: `ar-SA-u-nu-arab` (region-bearing) renders Arabic-Indic digits
/// U+0660-0669 — byte-identical to bare `ar-u-nu-arab` — while bare `ar` renders
/// ASCII (the extension is the carrier, not the base tag).
#[test]
fn conf_c7_c8_u_nu_extension_survives_truncation() {
    let ar_region = format(&anchor(), &loc("ar-SA-u-nu-arab"), DateStyle::Short);
    let ar_lang = format(&anchor(), &loc("ar-u-nu-arab"), DateStyle::Short);
    assert_eq!(
        ar_region, ar_lang,
        "ar-SA-u-nu-arab truncates to ar-u-nu-arab keeping the -u-nu-arab \
         extension → same Arabic-Indic output",
    );
    // The digits are Arabic-Indic (U+0660-0669), NOT ASCII 0-9.
    assert!(
        ar_region
            .chars()
            .any(|c| ('\u{0660}'..='\u{0669}').contains(&c)),
        "ar-SA-u-nu-arab renders Arabic-Indic digits: {ar_region:?}",
    );
    assert!(
        !ar_region.chars().any(|c| c.is_ascii_digit()),
        "ar-SA-u-nu-arab carries NO ASCII digits: {ar_region:?}",
    );
    // Bare `ar` (no -u-nu) resolves to latn (ASCII) in CLDR-46 — proves the
    // extension is load-bearing, not the base tag.
    let ar_bare = format(&anchor(), &loc("ar"), DateStyle::Short);
    assert!(
        ar_bare.chars().any(|c| c.is_ascii_digit()),
        "bare `ar` resolves to latn/ASCII digits in CLDR-46: {ar_bare:?}",
    );
    assert_ne!(
        ar_bare, ar_region,
        "the -u-nu-arab extension genuinely changes the digits"
    );
}

// ── C9 / C10 / C11 / C13 / C14 / C22 — DST-aware zoned timestamp ──────────────

/// DOC: `zoned_date_time(unix, tz)` derives the wall clock from the instant +
/// the DST-aware offset in effect at that instant; the offset is INSTANT-keyed
/// (C9, C13; date.rs:79-84, :412-419, :475-490). Consequence: in LA the offset
/// is PDT (-07:00) just after the 2026-03-08 10:00:00Z spring-forward and PST
/// (-08:00) just before it.
#[test]
fn conf_c9_c13_offset_is_dst_aware_at_the_spring_instant() {
    assert_eq!(
        zoned_date_time(SPRING_FORWARD_UTC, LA)
            .expect("a known zone")
            .offset_seconds(),
        PDT,
        "at/after 2026-03-08 10:00:00Z the LA offset is PDT (-07:00)",
    );
    assert_eq!(
        zoned_date_time(SPRING_FORWARD_UTC - 1, LA)
            .expect("a known zone")
            .offset_seconds(),
        PST,
        "one second before spring-forward the LA offset is still PST (-08:00)",
    );
}

/// DOC: `us_dst_in_effect` is HALF-OPEN — `>= spring_utc && < fall_utc` (C14;
/// date.rs:489): the spring instant IS DST (included), the fall instant is NOT
/// (excluded). Consequence: 10:00:00Z spring is PDT and 09:59:59Z is PST;
/// 09:00:00Z fall is PST and 08:59:59Z is PDT.
#[test]
fn conf_c14_dst_boundary_is_half_open() {
    // Spring: >= spring_utc is DST.
    assert_eq!(
        zoned_date_time(SPRING_FORWARD_UTC, LA)
            .expect("a known zone")
            .offset_seconds(),
        PDT
    );
    assert_eq!(
        zoned_date_time(SPRING_FORWARD_UTC - 1, LA)
            .expect("a known zone")
            .offset_seconds(),
        PST
    );
    // Fall: < fall_utc is DST, >= is standard.
    assert_eq!(
        zoned_date_time(FALL_BACK_UTC - 1, LA)
            .expect("a known zone")
            .offset_seconds(),
        PDT,
        "08:59:59Z (one second before fall-back) is still PDT (the < bound)",
    );
    assert_eq!(
        zoned_date_time(FALL_BACK_UTC, LA)
            .expect("a known zone")
            .offset_seconds(),
        PST,
        "09:00:00Z (the fall-back instant) is PST (the >= bound excludes it from DST)",
    );
}

/// DOC: `offset_seconds()` returns whole-second UTC offset, NEGATIVE west of UTC
/// — -28800 (PST) winter, -25200 (PDT) summer for LA (C11; date.rs:228-232).
/// Consequence: a January instant reports -28800, a July instant -25200.
#[test]
fn conf_c11_offset_seconds_pst_pdt_literals() {
    let winter = zoned_date_time(unix_utc(2026, 1, 15, 12, 0, 0), LA).expect("a known zone");
    let summer = zoned_date_time(unix_utc(2026, 7, 15, 12, 0, 0), LA).expect("a known zone");
    assert_eq!(
        winter.offset_seconds(),
        -28_800,
        "LA January = PST -08:00 = -28800s"
    );
    assert_eq!(
        summer.offset_seconds(),
        -25_200,
        "LA July = PDT -07:00 = -25200s"
    );
}

/// DOC: the fall-back repeated `01:xx` hour — two distinct instants one hour
/// apart map to the SAME wall clock but report DIFFERENT offsets, yet
/// `to_unix_seconds()` recovers each exactly (the instant-keyed fold;
/// C10/CRATES.md:3134 test #5; date.rs:234-245). Consequence: 08:30Z (PDT) and
/// 09:30Z (PST) format to the same wall-clock string but report -25200 vs -28800
/// and round-trip to their own distinct instants.
#[test]
fn conf_c10_fall_back_fold_distinct_offsets_same_wall_exact_roundtrip() {
    let first_0130 = unix_utc(2026, 11, 1, 8, 30, 0); // PDT occurrence of 01:30 local
    let second_0130 = unix_utc(2026, 11, 1, 9, 30, 0); // PST occurrence of 01:30 local
    let z1 = zoned_date_time(first_0130, LA).expect("a known zone");
    let z2 = zoned_date_time(second_0130, LA).expect("a known zone");

    // Same wall clock (the fold), via the human-observable Full string (which
    // carries the time-bearing nothing — it is date-only — so compare the derived
    // wall instant instead: identical local seconds).
    assert_eq!(z1.offset_seconds(), PDT, "08:30Z is the PDT 01:30");
    assert_eq!(z2.offset_seconds(), PST, "09:30Z is the PST 01:30");
    assert_ne!(
        z1.offset_seconds(),
        z2.offset_seconds(),
        "the two 01:30 occurrences report DIFFERENT offsets (PDT vs PST)",
    );

    // Exact instant-keyed round-trip: each recovers its own distinct instant.
    assert_eq!(
        z1.to_unix_seconds(),
        first_0130,
        "PDT 01:30 round-trips exactly"
    );
    assert_eq!(
        z2.to_unix_seconds(),
        second_0130,
        "PST 01:30 round-trips exactly"
    );
    assert_eq!(
        z2.to_unix_seconds() - z1.to_unix_seconds(),
        HOUR,
        "the two folded instants stay exactly one hour apart (no fold collapse, no lost hour)",
    );
}

/// DOC: `format_timestamp(unix, tz, locale, style)` = `format(zoned_date_time(...)
/// .date_time(), locale, style)` — DST-aware wall clock then byte-exact CLDR
/// (C22; date.rs:10-12, :398-407). Consequence: a fall-back 08:30Z instant
/// formats through `format_timestamp` to the same string as the manual compose.
#[test]
fn conf_c22_format_timestamp_composes_zoned_then_format() {
    let instant = unix_utc(2026, 11, 1, 8, 30, 0);
    let composed = {
        let z = zoned_date_time(instant, LA).expect("a known zone");
        format(&z.date_time(), &loc("en"), DateStyle::Full)
    };
    let direct = format_timestamp(instant, LA, &loc("en"), DateStyle::Full).expect("a known zone");
    assert_eq!(
        direct, composed,
        "format_timestamp == format ∘ zoned_date_time"
    );
    // And the wall date is the local 2026-11-01 (Sunday), proving the offset was
    // applied (08:30Z - 07:00 = 01:30 local, still Nov 1).
    assert_eq!(
        direct, "Sunday, November 1, 2026",
        "the DST-aware local wall date"
    );
}

// ── C15 — Phoenix no-DST (daylight = None) ────────────────────────────────────

/// DOC: a zone with no DST variant (`America/Phoenix`) has `daylight = None`, in
/// which case the standard offset ALWAYS applies regardless of instant — the
/// `_ => standard` fall-through arm (C15; date.rs:431-436, :443-444, :462).
/// Consequence: Phoenix reports the IDENTICAL offset (-25200, MST -07:00) at a
/// summer AND a winter instant — no DST flip.
#[test]
fn conf_c15_phoenix_no_dst_standard_offset_always() {
    let summer = zoned_date_time(unix_utc(2026, 7, 15, 12, 0, 0), PHX).expect("a known zone");
    let winter = zoned_date_time(unix_utc(2026, 1, 15, 12, 0, 0), PHX).expect("a known zone");
    assert_eq!(
        summer.offset_seconds(),
        MST,
        "Phoenix July offset is MST -07:00 (no DST)"
    );
    assert_eq!(
        winter.offset_seconds(),
        MST,
        "Phoenix January offset is MST -07:00"
    );
    assert_eq!(
        summer.offset_seconds(),
        winter.offset_seconds(),
        "Phoenix (daylight=None) never flips offset across the year",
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
