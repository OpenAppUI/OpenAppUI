//! **Every bundled widget catalog is complete** (card `w5-103`).
//!
//! The framework ships its widget strings as one catalog per language, listed in
//! ONE table, [`BUNDLED_WIDGET_CATALOGS`], whose first row is the source language.
//! Nothing demanded that a catalog define what the source defines: ar, de, fr
//! and ja lacked `context-menu-add-to-dictionary` and
//! `context-menu-ignore-spelling`, so a German correction menu showed two
//! English rows.
//!
//! The arms:
//! - completeness — every catalog of the TABLE defines every message of the
//!   source catalog, with the same placeables (`{ $count }`, `{ $total }`, …);
//!   where the source selects on a variable, a catalog whose language has more
//!   than one CLDR plural category selects on it too, with a variant for EVERY
//!   category the language uses (Japanese has one category and needs no
//!   selector; Arabic has six). The categories are read from the i18n
//!   formatter's CLDR rules, not written here;
//! - the detector self-test — the completeness check reports a missing message,
//!   a changed placeable, a missing selector and a missing category;
//! - directory and table — every `i18n/<tag>/widgets.ftl` of this crate is a
//!   row of the table, with the file's own text, and every row is a directory.
//!   A leg that iterates the table cannot see a removed row; this arm can;
//! - the readouts — the collection-size readout at one number per plural
//!   category, pinned for the catalogs that carry more than `one`/`other`. The
//!   million leg (CLDR `many` in es, it, fr) is its own test: Fluent selects the
//!   variant through fluent-bundle's own plural rules, which disagree with the
//!   i18n formatter's there.
//! - formatter data — every language of the table has the i18n formatter's CLDR
//!   data (its short date is its own, not the fallback's).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use door::number::{plural_category, PluralCategory};
use fluent_syntax::ast::{
    Entry, Expression, InlineExpression, Pattern, PatternElement, VariantKey,
};
use openapp_geo::Locale;
use openapp_widgets::BUNDLED_WIDGET_CATALOGS;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// What one message of a catalog uses: its variables, and for every variable it
/// selects on, the keys of that selector's variants.
#[derive(Debug, Default)]
struct Shape {
    variables: BTreeSet<String>,
    selectors: BTreeMap<String, BTreeSet<String>>,
    /// The option names given to `NUMBER()` anywhere in the message (card
    /// `w5-120b`: NUMBER takes none — the runtime would print "NUMBER()").
    number_options: BTreeSet<String>,
}

fn walk_pattern(pattern: &Pattern<&str>, shape: &mut Shape) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            walk_expression(expression, shape);
        }
    }
}

fn walk_expression(expression: &Expression<&str>, shape: &mut Shape) {
    match expression {
        Expression::Inline(inline) => walk_inline(inline, shape),
        Expression::Select { selector, variants } => {
            walk_inline(selector, shape);
            if let InlineExpression::VariableReference { id } = selector {
                let keys = shape.selectors.entry(id.name.to_string()).or_default();
                for variant in variants {
                    keys.insert(match &variant.key {
                        VariantKey::Identifier { name } => name.to_string(),
                        VariantKey::NumberLiteral { value } => format!("={value}"),
                    });
                }
            }
            for variant in variants {
                walk_pattern(&variant.value, shape);
            }
        }
    }
}

fn walk_inline(inline: &InlineExpression<&str>, shape: &mut Shape) {
    match inline {
        InlineExpression::VariableReference { id } => {
            shape.variables.insert(id.name.to_string());
        }
        InlineExpression::FunctionReference { id, arguments } => {
            if id.name == "NUMBER" {
                shape
                    .number_options
                    .extend(arguments.named.iter().map(|arg| arg.name.name.to_string()));
            }
            for arg in &arguments.positional {
                walk_inline(arg, shape);
            }
            for arg in &arguments.named {
                walk_inline(&arg.value, shape);
            }
        }
        InlineExpression::TermReference {
            arguments: Some(arguments),
            ..
        } => {
            for arg in &arguments.positional {
                walk_inline(arg, shape);
            }
            for arg in &arguments.named {
                walk_inline(&arg.value, shape);
            }
        }
        InlineExpression::Placeable { expression } => walk_expression(expression, shape),
        _ => {}
    }
}

/// Every message of one catalog, by id — or why the catalog does not parse.
fn messages(ftl: &str) -> Result<BTreeMap<String, Shape>, String> {
    let resource =
        fluent_syntax::parser::parse(ftl).map_err(|(_, errors)| format!("{errors:?}"))?;
    let mut out = BTreeMap::new();
    for entry in &resource.body {
        if let Entry::Message(message) = entry {
            let mut shape = Shape::default();
            if let Some(value) = &message.value {
                walk_pattern(value, &mut shape);
            }
            for attribute in &message.attributes {
                walk_pattern(&attribute.value, &mut shape);
            }
            out.insert(message.id.name.to_string(), shape);
        }
    }
    Ok(out)
}

fn category_name(category: PluralCategory) -> &'static str {
    match category {
        PluralCategory::Zero => "zero",
        PluralCategory::One => "one",
        PluralCategory::Two => "two",
        PluralCategory::Few => "few",
        PluralCategory::Many => "many",
        PluralCategory::Other => "other",
    }
}

/// The cardinal plural categories a language uses, read from the i18n
/// formatter's CLDR rules over the integers a readout can carry.
fn categories(tag: &str) -> BTreeSet<&'static str> {
    let locale = Locale::from_bcp47(tag);
    (0..=1_000u32)
        .map(f64::from)
        .chain([1e4, 1e5, 1e6, 2e6, 1e7, 1e9])
        .map(|n| category_name(plural_category(n, &locale)))
        .collect()
}

/// The completeness findings over a catalog table whose first row is the source.
fn completeness_findings(table: &[(&str, &str)]) -> Vec<String> {
    let mut findings = Vec::new();
    let Some((source_tag, source_ftl)) = table.first() else {
        return vec!["the table is empty".into()];
    };
    let source = match messages(source_ftl) {
        Ok(m) => m,
        Err(e) => return vec![format!("`{source_tag}` does not parse: {e}")],
    };
    for (tag, ftl) in table {
        let catalog = match messages(ftl) {
            Ok(m) => m,
            Err(e) => {
                findings.push(format!("`{tag}` does not parse: {e}"));
                continue;
            }
        };
        // Card w5-120b: every message of every catalog, the source's or not.
        for (key, shape) in &catalog {
            if !shape.number_options.is_empty() {
                findings.push(format!(
                    "`{tag}` `{key}`: NUMBER() is given the option(s) {:?} — it takes none; the runtime would print \"NUMBER()\" and log nothing",
                    shape.number_options.iter().collect::<Vec<_>>()
                ));
            }
        }
        let language_categories = categories(tag);
        for (key, want) in &source {
            let Some(got) = catalog.get(key) else {
                findings.push(format!("`{tag}` lacks `{key}`"));
                continue;
            };
            if got.variables != want.variables {
                findings.push(format!(
                    "`{tag}` `{key}`: placeables {:?}, the source has {:?}",
                    got.variables, want.variables
                ));
            }
            for variable in want.selectors.keys() {
                if language_categories.len() < 2 {
                    continue;
                }
                match got.selectors.get(variable) {
                    None => findings.push(format!(
                        "`{tag}` `{key}`: no plural selector on `${variable}`; the language has the categories {language_categories:?}"
                    )),
                    Some(keys) => {
                        let missing: Vec<&str> =
                            language_categories.iter().copied().filter(|c| !keys.contains(*c)).collect();
                        if !missing.is_empty() {
                            findings.push(format!(
                                "`{tag}` `{key}`: the selector on `${variable}` lacks the categories {missing:?}"
                            ));
                        }
                    }
                }
            }
        }
    }
    findings
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=source-arm; mechanism=every catalog of the bundled table defines every source message with the same placeables and a variant per CLDR plural category of its language, and gives NUMBER() no option
#[test]
fn every_bundled_catalog_defines_every_source_message() {
    let findings = completeness_findings(BUNDLED_WIDGET_CATALOGS);
    assert!(
        findings.is_empty(),
        "[w5-103] {} findings:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=detector-self-test; mechanism=the completeness check names a missing message, a changed placeable, a missing selector, a missing category and an option given to NUMBER()
#[test]
fn the_completeness_check_detects_each_kind_of_gap() {
    let source = "a = A\nb = { $n } of { $total }\nc = { $count ->\n    [one] one\n   *[other] { $count }\n}\n";
    let table: &[(&str, &str)] = &[
        ("en-US", source),
        // de: `a` missing, `b` lost `$total`, `c` has no selector.
        ("de", "b = { $n }\nc = { $count } Stück\n"),
        // ar: the selector lacks zero/two/few/many; `b` passes an option to
        // NUMBER() (card w5-120b: refused in every catalog).
        ("ar", "a = أ\nb = { NUMBER($n, minimumFractionDigits: 2) } من { $total }\nc = { $count ->\n    [one] واحد\n   *[other] { $count }\n}\n"),
        // ja: one category, so no selector is needed.
        ("ja", "a = あ\nb = { $total } 中 { $n }\nc = { $count } 件\n"),
    ];
    let findings = completeness_findings(table);
    let joined = findings.join("\n");
    for want in [
        "`de` lacks `a`",
        "`de` `b`: placeables",
        "`de` `c`: no plural selector on `$count`",
        "`ar` `c`: the selector on `$count` lacks the categories [\"few\", \"many\", \"two\", \"zero\"]",
        "`ar` `b`: NUMBER() is given the option(s) [\"minimumFractionDigits\"]",
    ] {
        assert!(joined.contains(want), "the check does not report {want:?}; it reports:\n{joined}");
    }
    assert!(
        !joined.contains("`ja`"),
        "Japanese needs no selector; the check reports:\n{joined}"
    );
    assert_eq!(
        findings.len(),
        5,
        "exactly the five planted gaps:\n{joined}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=source-arm; mechanism=the catalog directories of the crate and the rows of the bundled table are one set, with the same text
#[test]
fn every_catalog_directory_is_a_row_of_the_table() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    let mut directories = BTreeMap::new();
    for entry in std::fs::read_dir(&root).unwrap_or_else(|e| panic!("read {root:?}: {e}")) {
        let path = entry.expect("dir entry").path().join("widgets.ftl");
        if path.is_file() {
            let tag = path
                .parent()
                .and_then(|d| d.file_name())
                .and_then(|n| n.to_str())
                .expect("tag")
                .to_string();
            directories.insert(tag, std::fs::read_to_string(&path).expect("read catalog"));
        }
    }
    let mut findings = Vec::new();
    for (tag, text) in &directories {
        match BUNDLED_WIDGET_CATALOGS.iter().find(|(t, _)| t == tag) {
            None => findings.push(format!(
                "i18n/{tag}/widgets.ftl has no row in BUNDLED_WIDGET_CATALOGS"
            )),
            Some((_, row)) if row != text => findings.push(format!(
                "the `{tag}` row is not the text of i18n/{tag}/widgets.ftl"
            )),
            Some(_) => {}
        }
    }
    for (tag, _) in BUNDLED_WIDGET_CATALOGS {
        if !directories.contains_key(*tag) {
            findings.push(format!("the `{tag}` row has no i18n/{tag}/widgets.ftl"));
        }
    }
    assert!(
        findings.len() + directories.len() > 1,
        "the scan found the catalogs"
    );
    assert!(findings.is_empty(), "[w5-103]\n{}", findings.join("\n"));
}

/// The collection-size readout under `tag` for `count` rows, as the list's
/// accessible value speaks it: the bundled catalog through the active locale,
/// BiDi isolates stripped (`collection_a11y::ax_readout`). Read through the
/// translator rather than a mounted list so that a million rows cost nothing.
fn size_readout(tag: &str, count: u64) -> String {
    openapp_widgets::install_bundled_widget_catalog();
    let _service = openapp_i18n::install_locale_service(Locale::from_bcp47(tag));
    let mut args = openapp_i18n::TranslationArgs::new();
    args.set_number("count", count);
    let readout: String = openapp_i18n::translate("collection-readout-size", &args)
        .chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect();
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    readout
}

/// Compare readouts against pins; each failure names the ICU category of its
/// count, the category the catalog's variant was written for.
fn readout_failures(pins: &[(&str, u64, &str)]) -> Vec<String> {
    pins.iter()
        .filter_map(|(tag, count, want)| {
            let got = size_readout(tag, *count);
            let category = category_name(plural_category(*count as f64, &Locale::from_bcp47(tag)));
            (got != *want).then(|| {
                format!(
                    "`{tag}` {count} (CLDR `{category}`): the readout is {got:?}, want {want:?}"
                )
            })
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-pin; mechanism=the readout takes the plural form of its count's CLDR category — one number per category of each catalog with more than one/other
#[test]
fn the_size_readout_takes_each_plural_form() {
    on_main(|| {
        let failures = readout_failures(&[
            ("es", 1, "1 elemento"),
            ("es", 2, "2 elementos"),
            ("it", 1, "1 elemento"),
            ("it", 2, "2 elementi"),
            ("fr", 1, "1 élément"),
            ("ar", 0, "لا عناصر"),
            ("ar", 1, "عنصر واحد"),
            ("ar", 2, "عنصران"),
            ("ar", 3, "3 عناصر"),
            ("ar", 11, "11 عنصرًا"),
            ("ar", 100, "100 عنصر"),
        ]);
        assert!(
            failures.is_empty(),
            "[w5-103 readouts]\n{}",
            failures.join("\n")
        );
    });
}

/// A million's readout against pins; each failure names both engines' answers:
/// the i18n formatter's CLDR category, and whether the variant taken was the
/// catalog's `[other]` form (the 2-row readout with the count swapped in).
fn many_failures(pins: &[(&str, &str)]) -> Vec<String> {
    pins.iter()
        .filter_map(|(tag, want)| {
            let got = size_readout(tag, 1_000_000);
            if got == *want {
                return None;
            }
            let formatter = category_name(plural_category(1e6, &Locale::from_bcp47(tag)));
            let two = size_readout(tag, 2);
            let other_form = two.replacen('2', &got[..got.find(' ').unwrap_or(0)], 1);
            let taken = if got == other_form { "other" } else { "not `other`" };
            Some(format!(
                "`{tag}` 1000000: the readout is {got:?}, want {want:?} — openapp_i18n's plural rules say \
                 `{formatter}`, the variant taken is `{taken}`"
            ))
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-pin; mechanism=a million is CLDR `many` in fr, so the readout takes the catalog's [many] form, its number printed by the formatter
#[test]
fn the_size_readout_takes_the_many_form_at_a_million_in_french() {
    on_main(|| {
        let failures = many_failures(&[("fr", "1\u{202F}000\u{202F}000 d’éléments")]);
        assert!(
            failures.is_empty(),
            "[w5-109 many]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural-pin; mechanism=a million is CLDR `many` in es and it, so the readout takes the catalog's [many] form with the language's own digits (allowed-red: card w5-108, no es/it data)
#[test]
fn the_size_readout_takes_the_many_form_at_a_million_in_spanish_and_italian() {
    on_main(|| {
        let failures = many_failures(&[
            ("es", "1.000.000 de elementos"),
            ("it", "1.000.000 di elementi"),
        ]);
        assert!(
            failures.is_empty(),
            "[w5-108 many]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=invariant-arm; mechanism=every language the widget table ships has the i18n formatter's CLDR data, so its dates are its own, not the fallback's (allowed-red: card w5-108)
#[test]
fn every_bundled_language_has_formatter_data() {
    // A language without data in the i18n blob falls back — measured: to the
    // source language's data (`es` formats "3/4/26", "Mar 4, 2026") — so its
    // short date is the source language's. No other language of the table
    // shares the source's.
    let date = door::date::DateTime::new(
        door::date::CalendarDate::from_ymd(2026, 3, 4),
        door::date::Time::from_hms(0, 0, 0),
    );
    let short = |tag: &str| {
        door::date::format(
            &date,
            &Locale::from_bcp47(tag),
            door::date::DateStyle::Short,
        )
    };
    let (source_tag, _) = BUNDLED_WIDGET_CATALOGS[0];
    let source = short(source_tag);
    let findings: Vec<String> = BUNDLED_WIDGET_CATALOGS[1..]
        .iter()
        .filter_map(|(tag, _)| {
            let got = short(tag);
            (got == source).then(|| {
                format!(
                    "`{tag}`: the short date is {got:?}, the fallback's ({source_tag}) — the i18n data blob \
                     has no `{tag}` (the datagen takes its languages from BUNDLED_WIDGET_CATALOGS; \
                     regenerate the blob: cargo xtask i18n-datagen)"
                )
            })
        })
        .collect();
    assert!(
        findings.is_empty(),
        "[w5-103 data]\n{}",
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
