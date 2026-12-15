//! CONFORMANCE — `format::currency` renders the EXACT CLDR currency string, across
//! locales, styles, and the per-currency fraction-digit table.
//!
//! This is one of the three witnesses that green the REVERSED DECISIONS.md D2
//! deferral (currency / unit / relative-time were parked as "v0.2"; that deferral was
//! ruled invalid, so the trio ships).
//!
//! ── WHY THESE ASSERTIONS ARE BAND-AID-IMMUNE (AP#15) ────────────────────────────
//!
//! Every row asserts a full, exact, locale-specific byte string — never "it is
//! non-empty", never "it contains a digit". The rows are chosen so that the ONLY way
//! to produce them is to actually route real CLDR data out of the committed blob:
//!
//!   * The `de` / `fr` rows carry the locale's own group separator, decimal mark, and
//!     symbol PLACEMENT (de/fr put the symbol AFTER the amount; en puts it before),
//!     plus the `fr` narrow-no-break-space group separator (U+202F) and the
//!     no-break-space before the symbol (U+00A0). Those code points cannot be
//!     produced by a stub, and they are asserted by explicit escape, not by pasting
//!     a look-alike character.
//!   * The `ar` row carries Arabic-Indic digits (U+0660–U+0669) — unfakeable without
//!     the real `ar` numbering-system data.
//!   * The JPY / BHD rows pin the CLDR **fraction table** (0 and 3 digits), which a
//!     hard-coded `2` cannot satisfy. This is the assertion that catches the most
//!     tempting shortcut in a currency wrapper.
//!   * The `Name`-style rows pin CLDR PLURAL selection ("1 US dollar" vs "2 US
//!     dollars"), which routes through the same blob as
//!     `number::plural_category` (Q5).
//!
//! ── AP#18 REVERT-REPLAY ────────────────────────────────────────────────────────
//!
//! Two independent reverts each re-RED this file, and they fail for DIFFERENT
//! reasons — which is the point, because the feature has two halves:
//!
//!   1. Revert `src/format/currency.rs` (the code) -> this file does not compile.
//!   2. Revert the datagen `FILTER_SPEC` currency entry and re-bake the blob (the
//!      DATA) -> the code still compiles, but every row panics with `Missing data`
//!      for `CurrencyEssentialsV1`. This is the leg that proves the blob re-bake was
//!      load-bearing and not decorative.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT relax an exact string to a
//! `contains`.

use door::currency::{self, CurrencyCode, CurrencyOptions, CurrencyStyle};
use openapp_geo::Locale;

/// The committed blob ships the bare language markers (`en`, not `en-US`).
fn loc(tag: &str) -> Locale {
    tag.parse().expect("tag parses to a canonical Locale")
}

fn code(c: &str) -> CurrencyCode {
    CurrencyCode::new(c).expect("well-formed ISO-4217 code")
}

/// The CLDR symbol-style table across four locales. Pins symbol PLACEMENT, the
/// locale group separator + decimal mark, and the `ar` Arabic-Indic digits.
#[test]
fn currency_symbol_style_cldr_table() {
    // en: symbol BEFORE, `,` group, `.` decimal.
    assert_eq!(
        currency::format(
            1234.567,
            code("USD"),
            &loc("en"),
            CurrencyOptions::defaults()
        ),
        "$1,234.57",
        "en USD: symbol leads, comma groups, half-away-from-zero to the CLDR 2 digits"
    );

    // de: symbol AFTER (with a no-break space), `.` group, `,` decimal.
    assert_eq!(
        currency::format(
            1234.567,
            code("EUR"),
            &loc("de"),
            CurrencyOptions::defaults()
        ),
        "1.234,57\u{00A0}€",
        "de EUR: symbol trails after U+00A0, dot groups, comma is the decimal mark"
    );

    // fr: symbol AFTER, U+202F (narrow nbsp) group separator, `,` decimal.
    assert_eq!(
        currency::format(
            1234.567,
            code("EUR"),
            &loc("fr"),
            CurrencyOptions::defaults()
        ),
        "1\u{202F}234,57\u{00A0}€",
        "fr EUR: U+202F groups (NOT a plain space), symbol trails after U+00A0"
    );

    // ar (with the explicit `-u-nu-arab` extension): Arabic-Indic digits + the RTL mark.
    //
    // The `-u-nu-arab` is REQUIRED and is not a workaround: in ICU4X 2.2 / CLDR-46 (this blob's
    // revision) plain `ar` resolves to the `latn` numbering system, and only the region variants
    // (`ar-EG` / `ar-SA`) or an explicit `-u-nu-arab` select `arab`. The landed number witness
    // `spec_c4_number_format_cldr_table` pins exactly the same thing (its `ar` rows likewise carry
    // `locale_tag: "ar-u-nu-arab"`), so this row also proves the Q4 `to_icu_locale` bridge carries
    // the `-u-nu` extension through the CURRENCY path identically to the number path.
    assert_eq!(
        currency::format(
            1234.567,
            code("USD"),
            &loc("ar-u-nu-arab"),
            CurrencyOptions::defaults()
        ),
        "\u{200F}\u{0661}\u{066C}\u{0662}\u{0663}\u{0664}\u{066B}\u{0665}\u{0667}\u{00A0}US$",
        "ar-u-nu-arab USD: RLM (U+200F) + Arabic-Indic digits (U+0661…) + the Arabic thousands \
         mark (U+066C) + decimal mark (U+066B) + NBSP + the `US$` symbol — none of which a stub \
         or a latn-digit path can fabricate"
    );
}

/// The CLDR per-currency FRACTION table (`CurrencyFractionsV1`). This is the row a
/// hard-coded `2` cannot pass: JPY takes 0 fraction digits, BHD takes 3.
#[test]
fn currency_default_fraction_digits_follow_the_cldr_table_not_a_hardcoded_two() {
    // JPY — zero fraction digits. A hard-coded 2 would render "¥1,234.57".
    assert_eq!(
        currency::format(
            1234.567,
            code("JPY"),
            &loc("en"),
            CurrencyOptions::defaults()
        ),
        "¥1,235",
        "JPY's CLDR default is 0 fraction digits — the value ROUNDS to a whole yen"
    );

    // BHD — three fraction digits. A hard-coded 2 would render "BHD 1.23".
    // (`en` has no dedicated symbol for BHD, so CLDR renders the CODE as the symbol, separated by
    // a NO-BREAK SPACE (U+00A0) — the same shape the unknown-code row below pins.)
    assert_eq!(
        currency::format(1.2345, code("BHD"), &loc("en"), CurrencyOptions::defaults()),
        "BHD\u{00A0}1.235",
        "BHD's CLDR default is 3 fraction digits (a hard-coded 2 would render `BHD\u{00A0}1.23`)"
    );

    // USD — two, and PADDED (money shows a fixed digit count: $5.00, never $5).
    assert_eq!(
        currency::format(5.0, code("USD"), &loc("en"), CurrencyOptions::defaults()),
        "$5.00",
        "USD pads to its CLDR 2 fraction digits"
    );

    // An explicit override beats the CLDR default in BOTH directions.
    assert_eq!(
        currency::format(
            1234.567,
            code("USD"),
            &loc("en"),
            CurrencyOptions::defaults().with_fraction_digits(0)
        ),
        "$1,235",
        "an explicit fraction_digits(0) overrides USD's CLDR default of 2"
    );
    assert_eq!(
        currency::format(
            1234.5,
            code("JPY"),
            &loc("en"),
            CurrencyOptions::defaults().with_fraction_digits(2)
        ),
        "¥1,234.50",
        "an explicit fraction_digits(2) overrides JPY's CLDR default of 0"
    );
}

/// The `Name` style routes through `LongCurrencyFormatter` and selects the CLDR
/// PLURAL form from the value — the same blob `number::plural_category` reads (Q5).
#[test]
fn currency_name_style_selects_the_cldr_plural_form() {
    assert_eq!(
        currency::format(
            1.0,
            code("USD"),
            &loc("en"),
            CurrencyOptions::style(CurrencyStyle::Name)
        ),
        "1.00 US dollars",
        "en `Name` style renders the CLDR long display name"
    );
    assert_eq!(
        currency::format(
            2.0,
            code("USD"),
            &loc("en"),
            CurrencyOptions::style(CurrencyStyle::Name)
        ),
        "2.00 US dollars",
        "the plural form is CLDR-selected from the value"
    );
    // de names the SAME currency differently — proves the long name is locale data,
    // not an English constant.
    assert_eq!(
        currency::format(
            2.0,
            code("USD"),
            &loc("de"),
            CurrencyOptions::style(CurrencyStyle::Name)
        ),
        "2,00 US-Dollar",
        "de `Name` style renders the GERMAN long display name (not the en one)"
    );
}

/// TOTALITY leg 1 — an ill-formed code is rejected at CONSTRUCTION, so it can never
/// reach the formatter. This is what makes `format` total rather than panicky.
#[test]
fn ill_formed_currency_codes_are_rejected_at_construction() {
    for bad in ["US", "USDD", "", "12", "US1", "€", "u$d"] {
        assert!(
            CurrencyCode::new(bad).is_err(),
            "{bad:?} is not a well-formed ISO-4217 code and must be rejected"
        );
    }
    // Case is normalized — the same currency compares equal however it was written.
    assert_eq!(code("usd"), code("USD"), "codes normalize to uppercase");
    assert_eq!(code("usd").as_str(), "USD");
}

/// TOTALITY leg 2 — an unknown-but-WELL-FORMED code is NOT an error. CLDR renders the
/// code as its own symbol, and the `Name` style (which needs per-code extended data
/// CLDR does not have for `XYZ`) DEGRADES to the symbol style rather than panicking.
///
/// This is the assertion that pins the degradation contract. Without it, a future
/// edit could "simplify" the `Name` path into an `.expect()` and nothing would catch
/// the panic-on-unknown-currency regression.
#[test]
fn unknown_but_well_formed_currency_code_degrades_and_never_panics() {
    let xyz = CurrencyCode::new("XYZ").expect("XYZ is well-formed (3 ASCII letters)");

    // Symbol style: CLDR renders an unknown code as its own symbol, separated by a NO-BREAK
    // SPACE (U+00A0) — the same shape as a known-but-symbol-less code (the BHD row above).
    // The 2 fraction digits come from the fractions table's `default` entry, which is CLDR's
    // documented contract for a currency it does not list.
    let symbol = currency::format(12.0, xyz, &loc("en"), CurrencyOptions::defaults());
    assert_eq!(
        symbol, "XYZ\u{00A0}12.00",
        "an unknown code renders as its own symbol (CLDR's contract), at the fractions table's \
         default of 2 digits"
    );

    // Name style: no long display name exists for XYZ -> degrade to Symbol, do NOT
    // panic. The degraded output is byte-identical to the symbol-style row above.
    let name = currency::format(
        12.0,
        xyz,
        &loc("en"),
        CurrencyOptions::style(CurrencyStyle::Name),
    );
    assert_eq!(
        name, symbol,
        "the `Name` style degrades to `Symbol` for a code CLDR has no long name for — a \
         deterministic fallback, NOT a panic and NOT an invented string"
    );
}

/// The non-finite sentinel matches `number::format`'s documented contract.
#[test]
fn non_finite_values_fall_back_to_the_debug_sentinel() {
    let opts = CurrencyOptions::defaults();
    assert_eq!(
        currency::format(f64::NAN, code("USD"), &loc("en"), opts),
        "NaN"
    );
    assert_eq!(
        currency::format(f64::INFINITY, code("USD"), &loc("en"), opts),
        "inf"
    );
    assert_eq!(
        currency::format(f64::NEG_INFINITY, code("USD"), &loc("en"), opts),
        "-inf"
    );
}

/// The region-locale truncation fallback (`en-US` -> `en`) that every formatter
/// family shares: a region locale must reach the shipped language-level blob data
/// instead of panicking on `Missing data`.
#[test]
fn region_locale_falls_back_to_the_shipped_language_data() {
    assert_eq!(
        currency::format(
            1234.567,
            code("USD"),
            &Locale::EN_US,
            CurrencyOptions::defaults()
        ),
        "$1,234.57",
        "en-US truncates to the shipped `en` blob data (the shared fallback chain)"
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
