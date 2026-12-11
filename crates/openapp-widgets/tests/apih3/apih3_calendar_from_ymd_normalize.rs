//! api-harden Wave 3 (picker-math) — public `CalendarDate::from_ymd`
//! normalization property suite + named-century leap pins.
//!
//! The in-module `date_math_proptests` suite (`calendar_view.rs`) proves the
//! `pub(crate)` serial-day core (`days_from_civil`/`civil_from_days`
//! round-trip, weekday advance, `days_in_month` leap oracle, `next`/`prev`
//! inverse, i32-extreme totality) by constructing `CalendarDate` values
//! DIRECTLY. It never exercises the PUBLIC constructor `CalendarDate::from_ymd`,
//! whose documented contract is a distinct observable:
//!
//!   > normalizing an out-of-range component into a valid civil date …
//!   > `month == 0` rolls back to the previous December, `month == 13` rolls
//!   > forward to the next January, an over-large `day` carries forward …
//!   > A genuinely in-range `(year, 1..=12, 1..=days_in_month)` round-trips
//!   > to itself. Total — never panics.
//!
//! This file pins that public normalization: identity on canonical dates,
//! canonicalization + totality on arbitrary `(i32, u8, u8)` triples,
//! idempotence, and — the picker-math worklist's explicit call-out — the
//! **1900 / 2000 / 2100 / 2400** century leap-rule corners *through the
//! public `from_ymd` path*.
//!
//! Band-aid-immune: asserts the normalized `(year, month, day)` fields
//! against an INDEPENDENT Gregorian leap oracle, never the widget's own
//! arithmetic and never a source string.
//!
//! **miri:** pure `i32`/`i64` civil arithmetic — no Signal/Painter/FFI.
//! miri-viable (`cargo +nightly miri test -p openapp-widgets --test
//! apih3_calendar_from_ymd_normalize`).

#![forbid(unsafe_code)]

use openapp_widgets::CalendarDate;
use proptest::prelude::*;

/// Independent Gregorian leap-year oracle (NOT the widget's arithmetic).
fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Reference month length from the independent leap oracle.
fn ref_days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => unreachable!("month must be 1..=12"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    // (1) Canonical round-trip: a genuinely in-range civil date is returned
    // unchanged (valid callers are never perturbed).
    #[test]
    fn in_range_date_round_trips_to_itself(
        year in -100_000i32..=100_000,
        month in 1u8..=12,
    ) {
        // Bound the day to the month's real length → a canonical civil date.
        let dim = ref_days_in_month(year, month);
        let day = 1u8 + (year.unsigned_abs() % dim as u32) as u8;
        let d = CalendarDate::from_ymd(year, month, day);
        prop_assert_eq!(
            (d.year, d.month, d.day), (year, month, day),
            "an in-range (y, 1..=12, 1..=dim) must round-trip to itself"
        );
    }

    // (2) Canonicalization + totality: an ARBITRARY (year, month, day) triple
    // — incl. month 0/13/255 and day 0/255 — normalizes to a CANONICAL civil
    // date (1..=12 month, 1..=dim day) and never panics. Year bounded so the
    // month/day carry cannot overflow the i32 output year.
    #[test]
    fn arbitrary_triple_normalizes_to_canonical_date(
        year in -100_000i32..=100_000,
        month in 0u8..=255,
        day in 0u8..=255,
    ) {
        let d = CalendarDate::from_ymd(year, month, day);
        prop_assert!(
            (1..=12).contains(&d.month),
            "normalized month must be 1..=12, got {} from ({year}, {month}, {day})", d.month
        );
        let dim = ref_days_in_month(d.year, d.month);
        prop_assert!(
            (1..=dim).contains(&d.day),
            "normalized day {} must be 1..={} for {}-{}, from input ({year}, {month}, {day})",
            d.day, dim, d.year, d.month
        );
    }

    // (3) Idempotence: normalizing an already-normalized date is a no-op.
    #[test]
    fn from_ymd_is_idempotent(
        year in -100_000i32..=100_000,
        month in 0u8..=255,
        day in 0u8..=255,
    ) {
        let once = CalendarDate::from_ymd(year, month, day);
        let twice = CalendarDate::from_ymd(once.year, once.month, once.day);
        prop_assert_eq!(once, twice, "from_ymd(from_ymd(x)) must equal from_ymd(x)");
    }

    // (4) Totality over the FULL i32 year range (no-panic only): at the
    // absolute extremes the normalized output year may wrap on the `as i32`
    // cast, but the call must NEVER panic (debug overflow-check) — the picker
    // binds arbitrary CalendarDate signals and paints them unconditionally.
    #[test]
    fn from_ymd_never_panics_at_full_i32_range(
        year in i32::MIN..=i32::MAX,
        month in 0u8..=255,
        day in 0u8..=255,
    ) {
        let d = CalendarDate::from_ymd(year, month, day);
        // A packed value came back with a legal month (the month derivation is
        // range-safe regardless of the year cast).
        prop_assert!((1..=12).contains(&d.month), "month stays 1..=12 even at i32 extremes");
    }
}

// ─────────────────────────────────────────────────────────────────────
// Named-century leap-rule pins THROUGH the public `from_ymd` path.
//   1900 — divisible by 100, NOT 400 → common year → Feb 29 rolls to Mar 1.
//   2000 — divisible by 400 → leap → Feb 29 is a valid date (identity).
//   2100 — divisible by 100, NOT 400 → common year → Feb 29 rolls to Mar 1.
//   2400 — divisible by 400 → leap → Feb 29 is a valid date (identity).
// ─────────────────────────────────────────────────────────────────────

#[test]
fn century_leap_rule_via_from_ymd() {
    // 1900 — not a leap year: Feb has 28 days; Feb 29 carries to Mar 1.
    assert!(!is_leap(1900));
    let d = CalendarDate::from_ymd(1900, 2, 29);
    assert_eq!(
        (d.year, d.month, d.day),
        (1900, 3, 1),
        "1900 is NOT a leap year (÷100, not ÷400) — Feb 29 must roll to Mar 1"
    );

    // 2000 — a leap year: Feb 29 is valid and round-trips to itself.
    assert!(is_leap(2000));
    let d = CalendarDate::from_ymd(2000, 2, 29);
    assert_eq!(
        (d.year, d.month, d.day),
        (2000, 2, 29),
        "2000 IS a leap year (÷400) — Feb 29 must be a valid date"
    );
    // …and Feb 30 in 2000 still carries forward.
    let d = CalendarDate::from_ymd(2000, 2, 30);
    assert_eq!(
        (d.year, d.month, d.day),
        (2000, 3, 1),
        "Feb 30 (leap year) carries to Mar 1"
    );

    // 2100 — not a leap year: Feb 29 carries to Mar 1.
    assert!(!is_leap(2100));
    let d = CalendarDate::from_ymd(2100, 2, 29);
    assert_eq!(
        (d.year, d.month, d.day),
        (2100, 3, 1),
        "2100 is NOT a leap year (÷100, not ÷400) — Feb 29 must roll to Mar 1"
    );

    // 2400 — a leap year: Feb 29 is valid.
    assert!(is_leap(2400));
    let d = CalendarDate::from_ymd(2400, 2, 29);
    assert_eq!(
        (d.year, d.month, d.day),
        (2400, 2, 29),
        "2400 IS a leap year (÷400) — Feb 29 must be a valid date"
    );
}

#[test]
fn documented_normalization_examples() {
    // month == 0 rolls back to the previous December.
    let d = CalendarDate::from_ymd(2026, 0, 1);
    assert_eq!(
        (d.year, d.month),
        (2025, 12),
        "month 0 rolls back to previous December"
    );

    // month == 13 rolls forward to the next January.
    let d = CalendarDate::from_ymd(2026, 13, 1);
    assert_eq!(
        (d.year, d.month),
        (2027, 1),
        "month 13 rolls forward to next January"
    );

    // An over-large day carries forward into a later month (doc's (2026,2,255)).
    let d = CalendarDate::from_ymd(2026, 2, 255);
    assert!(
        d.month > 2 || d.year > 2026,
        "day 255 in Feb must carry into a later month"
    );
    // The carried date is itself canonical.
    let dim = ref_days_in_month(d.year, d.month);
    assert!((1..=dim).contains(&d.day) && (1..=12).contains(&d.month));

    // Year boundary: Dec 32 crosses into the next January.
    let d = CalendarDate::from_ymd(2026, 12, 32);
    assert_eq!(
        (d.year, d.month, d.day),
        (2027, 1, 1),
        "Dec 32 crosses to Jan 1 of next year"
    );
}
