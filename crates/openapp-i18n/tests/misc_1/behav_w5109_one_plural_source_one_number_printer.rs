//! **One plural source and one number printer for Fluent** (card `w5-109`).
//!
//! The translator selects a message's variants through `openapp_i18n`'s plural
//! rules (`format::number::plural_category`, of the BUNDLE's language — the
//! grammar is the message's) and prints its numeric placeables through
//! `format::number` (in the ACTIVE locale — a de catalog under de-CH prints the
//! Swiss group mark). One mechanism for every catalog: compiled-in, on disk, and
//! a watched directory's reload.
//!
//! RED before the card: fluent-bundle selected through its own older plural
//! rules (no CLDR `many` for fr — a catalog's [many] form was dead text) and
//! printed raw numbers ("1000000", Latin digits under ar-EG).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use door::number::{format, plural_category, symbols, NumberOptions, PluralCategory};
use openapp_geo::Locale;
use openapp_i18n::{FluentTranslator, TranslationArgs, Translator};

use openapp_test_worker::on_main;

/// A catalog whose `probe` names the variant it took, and whose `count` prints
/// its number.
const PROBE: &str = "probe = { $n ->
    [zero] zero
    [one] one
    [two] two
    [few] few
    [many] many
   *[other] other
}
count = { $n } items
";

/// The languages the framework ships catalogs for (the widgets table,
/// `openapp_widgets::BUNDLED_WIDGET_CATALOGS`), plus a region with its own digits.
const LANGUAGES: [&str; 8] = ["en-US", "de", "fr", "es", "it", "ja", "ar", "ar-EG"];

/// One number per category of any of them, integers and a fraction.
const NUMBERS: [f64; 13] = [
    0.0,
    1.0,
    2.0,
    3.0,
    5.0,
    11.0,
    21.0,
    100.0,
    101.0,
    102.0,
    1000.0,
    1_000_000.0,
    1.5,
];

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

fn name(category: PluralCategory) -> &'static str {
    match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

fn args(n: f64) -> TranslationArgs {
    let mut args = TranslationArgs::new();
    if n.fract() == 0.0 {
        args.set_number("n", n as i64);
    } else {
        args.set_number("n", n);
    }
    args
}

/// The resolved text without Fluent's FSI/PDI placeable isolation marks.
fn text(translator: &FluentTranslator, key: &str, n: f64) -> String {
    translator
        .translate(key, &args(n))
        .replace(['\u{2068}', '\u{2069}'], "")
}

fn printed(n: f64, loc: &Locale) -> String {
    format(n, loc, NumberOptions::default())
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-matrix; mechanism=for every shipped language and one number per category, the variant Fluent selects is the category openapp_i18n's plural rules answer
#[test]
fn every_language_selects_the_variant_the_formatter_names() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in LANGUAGES {
            let translator = FluentTranslator::from_test_catalogs(&[(tag, PROBE)]);
            for n in NUMBERS {
                let (got, want) = (
                    text(&translator, "probe", n),
                    name(plural_category(n, &locale(tag))),
                );
                if got != want {
                    failures.push(format!("`{tag}` {n}: Fluent took [{got}], openapp_i18n's plural rules say `{want}`"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-109 one plural source]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-matrix; mechanism=a numeric placeable prints what format::number prints for the active locale: Arabic-Indic digits under ar-EG, the group marks of de and fr
#[test]
fn a_numeric_placeable_prints_what_the_formatter_prints() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in ["en-US", "de", "fr", "ar-EG", "ja"] {
            let translator = FluentTranslator::from_test_catalogs(&[(tag, PROBE)]);
            for n in [1_234_567.0, 1.5, 7.0] {
                let (got, want) = (
                    text(&translator, "count", n),
                    format!("{} items", printed(n, &locale(tag))),
                );
                if got != want {
                    failures.push(format!(
                        "`{tag}` {n}: the placeable printed {got:?}, the formatter {want:?}"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-109 one number printer]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=the grammar is the message's, the digits the user's: a French catalog read under an active German locale takes French plural rules and prints German digits; a de catalog under de-CH prints the Swiss group mark
#[test]
fn french_grammar_and_the_active_locales_digits() {
    on_main(|| {
        let mut failures = Vec::new();
        // A de catalog under de-CH: the Swiss group mark.
        let service = openapp_i18n::install_locale_service(locale("de-CH"));
        let translator = FluentTranslator::from_test_catalogs(&[("de", PROBE)]);
        let swiss = locale("de-CH");
        let group = symbols(&swiss).group.expect("de-CH groups");
        let got = text(&translator, "count", 1_234_567.0);
        if got != format!("{} items", printed(1_234_567.0, &swiss)) || !got.contains(group) {
            failures.push(format!(
                "a de catalog under de-CH printed {got:?}, want the Swiss group mark {group:?}"
            ));
        }
        // A French catalog under an active German locale (no German catalog: the
        // French one answers): French plural rules, German digits.
        service.set_locale(locale("de"));
        let translator = FluentTranslator::from_test_catalogs(&[("fr", PROBE)]);
        for n in [0.0, 1_000_000.0] {
            let (got, want) = (
                text(&translator, "probe", n),
                name(plural_category(n, &locale("fr"))),
            );
            if got != want {
                failures.push(format!(
                    "a French message under de, {n}: took [{got}], French rules say `{want}`"
                ));
            }
        }
        let got = text(&translator, "count", 1_234_567.0);
        let want = format!("{} items", printed(1_234_567.0, &locale("de")));
        if got != want {
            failures.push(format!(
                "a French message under de printed {got:?}, want the German digits {want:?}"
            ));
        }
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
            "[w5-109 grammar and digits]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=an exact number key wins over its category wherever it stands among the variants, and the categories are openapp_i18n's
#[test]
fn an_exact_number_key_wins_over_its_category() {
    on_main(|| {
        let catalog = "n = { $n ->
    [one] cat-one
    [1] exact-one
    [many] cat-many
   *[other] cat-other
}
";
        let translator = FluentTranslator::from_test_catalogs(&[("fr", catalog)]);
        let mut failures = Vec::new();
        for (n, want) in [
            (1.0, "exact-one"),
            (0.0, "cat-one"),
            (1_000_000.0, "cat-many"),
            (2.0, "cat-other"),
        ] {
            let got = text(&translator, "n", n);
            if got != want {
                failures.push(format!("`fr` {n}: took {got:?}, want {want:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-109 exact keys first]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=a select over a string variable matches by the string, whether or not its keys look like plural categories
#[test]
fn a_select_over_a_string_matches_by_the_string() {
    on_main(|| {
        let catalog = "kind = { $k ->
    [one] single
    [many] crowd
   *[other] several
}
who = { $g ->
    [male] he
    [female] she
   *[other] they
}
";
        let translator = FluentTranslator::from_test_catalogs(&[("fr", catalog)]);
        let mut failures = Vec::new();
        for (key, var, value, want) in [
            ("kind", "k", "one", "single"),
            ("kind", "k", "many", "crowd"),
            ("kind", "k", "none", "several"),
            ("who", "g", "female", "she"),
        ] {
            let mut args = TranslationArgs::new();
            args.set_str(var, value);
            let got = translator.translate(key, &args).into_owned();
            if got != want {
                failures.push(format!(
                    "`{key}` with {var} = {value:?}: took {got:?}, want {want:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-109 string selects]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=a malformed catalog reports the parser's own errors, the same as the raw source parsed alone
#[test]
fn a_malformed_catalog_reports_the_parsers_own_error() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let fr = dir.path().join("fr");
    std::fs::create_dir_all(&fr).expect("mkdir");
    let source = "size = { $n ->\n    [one] un\n   *[other] { $n } éléments\n}\nbroken = { $n\n";
    std::fs::write(fr.join("app.ftl"), source).expect("write");
    let err = match FluentTranslator::from_bundles(&[locale("fr")], dir.path()) {
        Err(err) => err.to_string(),
        Ok(_) => panic!("a malformed catalog must not load"),
    };
    let raw = match fluent::FluentResource::try_new(source.to_owned()) {
        Err((_, errs)) => format!("{errs:?}"),
        Ok(_) => panic!("the source is malformed"),
    };
    assert!(
        err.contains(&raw),
        "[w5-109 malformed] the loader reported {err:?}; the raw parse reports {raw:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=a watched directory goes through the one load path: a hot reload while French is active keeps the CLDR many form and the formatter's digits
#[cfg(feature = "hot-reload")]
#[test]
#[serial_test::serial]
fn a_hot_reload_while_french_is_active_keeps_one_plural_source() {
    use std::time::{Duration, Instant};
    on_main(|| {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let root = dir.path().to_path_buf();
        let fr = locale("fr");
        std::fs::create_dir_all(root.join("fr")).expect("mkdir");
        let file = root.join("fr").join("app.ftl");
        let catalog = |many: &str| {
            format!("size = {{ $n ->\n    [one] {{ $n }} élément\n    [many] {{ $n }} {many}\n   *[other] {{ $n }} éléments\n}}\n")
        };
        std::fs::write(&file, catalog("d’éléments")).expect("write");
        let service = openapp_i18n::install_locale_service(fr.clone());
        openapp_i18n::watch_translator(
            std::slice::from_ref(&fr),
            std::slice::from_ref(&root),
            &[],
            &service,
        )
        .expect("watch the French catalog");
        let million = || {
            let mut args = TranslationArgs::new();
            args.set_number("n", 1_000_000_i64);
            openapp_i18n::tr("size", &args).replace(['\u{2068}', '\u{2069}'], "")
        };
        let printed = printed(1_000_000.0, &fr);
        let mut failures = Vec::new();
        let first = million();
        if first != format!("{printed} d’éléments") {
            failures.push(format!(
                "before the reload: {first:?}, want {:?}",
                format!("{printed} d’éléments")
            ));
        }
        std::fs::write(&file, catalog("d’éléments en tout")).expect("rewrite");
        let want = format!("{printed} d’éléments en tout");
        let deadline = Instant::now() + Duration::from_millis(3000);
        let mut after = million();
        while after != want && Instant::now() < deadline {
            let _ = openapp_async::pump_pending_reloads();
            openapp_signals::SignalRuntime::flush();
            std::thread::sleep(Duration::from_millis(10));
            after = million();
        }
        if after != want {
            failures.push(format!("after the reload: {after:?}, want {want:?}"));
        }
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
            "[w5-109 hot reload]\n{}",
            failures.join("\n")
        );
    });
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
