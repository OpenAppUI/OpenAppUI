//! **Numbers reach the catalog as numbers** (card `w5-120b`).
//!
//! A count or a position a widget hands its translation is a NUMBER: the
//! catalog wraps it in `NUMBER()`, so the one number formatter writes it for
//! the format locale — its digits and its grouping. The FindBar's painted
//! match counter ("3/7"; "٣ من ٧" in Arabic) and the collection readouts
//! ("Row 3 of 7", "2 of 7 selected") carried their numbers as text: Latin
//! digits, no grouping, under every locale.
//!
//! The oracle: each strings language's catalog template (written out below —
//! the specification) with the digits `format::number::format_integer` writes
//! for the format locale, grouped.
//!
//! RED before the card: `.to_string()` at the call sites.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_geo::Locale;
use openapp_model::{Selection, SelectionMode, VecModel};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{FindBarOverlay, Widget};
use openapp_widgets::Accessible as _;
use openapp_widgets::{find_bar, list_view, ListView};

use crate::common::on_main;

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// The format locale's digits for `n`, grouped as `NUMBER()` groups.
fn digits(n: usize, loc: &Locale) -> String {
    door::number::format_integer(n as i128, loc, true)
}

/// Strip the bidi isolation marks Fluent wraps placeables in.
fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect()
}

/// The catalogs' templates, per strings language:
/// (match counter, row-of, cardinality) with `{c}` / `{t}` placeholders.
fn templates(tag: &str) -> (&'static str, &'static str, &'static str) {
    match &tag[..2] {
        "en" => ("{c}/{t}", "Row {c} of {t}", "{c} of {t} selected"),
        "de" => ("{c} von {t}", "Zeile {c} von {t}", "{c} von {t} ausgewählt"),
        "fr" => (
            "{c} sur {t}",
            "Ligne {c} sur {t}",
            "{c} sur {t} sélectionnés",
        ),
        "ja" => (
            "{t} 件中 {c} 件目",
            "{t} 行中 {c} 行目",
            "{t} 件中 {c} 件を選択",
        ),
        "ar" => ("{c} من {t}", "الصف {c} من {t}", "{c} من {t} محدد"),
        other => panic!("no template oracle for {other}"),
    }
}

fn fill(template: &str, c: usize, t: usize, loc: &Locale) -> String {
    template
        .replace("{c}", &digits(c, loc))
        .replace("{t}", &digits(t, loc))
}

const SWEEP: &[&str] = &["en-US", "de", "fr", "ja", "ar-EG"];

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the FindBar's painted match counter writes its current and total counts with the format locale's digits and grouping inside the strings language's template — over en-US, de, fr, ja, ar-EG, with a count past a thousand
#[test]
fn the_find_bar_counter_writes_the_locales_digits() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in SWEEP {
            let loc = locale(tag);
            for (current, total) in [(3usize, 7usize), (2, 1234)] {
                openapp_widgets::install_bundled_widget_catalog();
                let _svc = openapp_i18n::install_locale_service(loc.clone());
                let bar = find_bar().query("foo").build();
                bar.install_match_snapshot_for_test((0..total).map(|i| i * 4..i * 4 + 3).collect());
                let mut bar = bar;
                for _ in 1..current {
                    bar.find_next_for_test();
                }
                let got = plain(&bar.match_counter_label());
                let want = fill(templates(tag).0, current, total, &loc);
                if got != want {
                    failures.push(format!(
                        "{tag}: the counter at {current} of {total} reads {got:?}, want {want:?}"
                    ));
                }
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
        }
        assert!(
            failures.is_empty(),
            "[w5-120b counter]\n{}",
            failures.join("\n")
        );
    });
}

struct EmptyLeaf;
impl openapp_widget::Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(
            openapp_geo::Size::default(),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// A named list of `total` rows under `loc`, with `selected` row indexes
/// selected; its published value.
fn readout(loc: &Locale, total: usize, selected: &[usize]) -> String {
    openapp_widgets::install_bundled_widget_catalog();
    let _svc = openapp_i18n::install_locale_service(loc.clone());
    let scope = SignalScope::new();
    let value = scope.run(|| {
        let sel = Signal::new(Selection::default());
        let rows = VecModel::from((0..total).map(|i| format!("row {i}")).collect::<Vec<_>>());
        let lv: ListView<VecModel<String>, EmptyLeaf, String> =
            list_view(rows, |_: &String, _| EmptyLeaf)
                .selection(sel.clone(), |s: &String| s.clone())
                .accessibility_label("rows");
        sel.update(|s| {
            s.set_mode(SelectionMode::Multiple);
            for (k, i) in selected.iter().enumerate() {
                if k == 0 {
                    s.click(format!("row {i}"));
                } else {
                    s.modifier_click(format!("row {i}"));
                }
            }
        });
        let ak = ax_node_to_accesskit(&Widget::accessibility(&lv).expect("a named list publishes"));
        ak.value().map(str::to_owned).unwrap_or_default()
    });
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    plain(&value)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a collection's spoken row readout ("Row 3 of 7") and cardinality ("2 of 7 selected") write their numbers with the format locale's digits and grouping — over en-US, de, fr, ja, ar-EG, with a size past a thousand
#[test]
fn collection_readouts_write_the_locales_digits() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in SWEEP {
            let loc = locale(tag);
            let (_, row_of, cardinality) = templates(tag);
            for total in [7usize, 1234] {
                let got = readout(&loc, total, &[2]);
                let want = fill(row_of, 3, total, &loc);
                if got != want {
                    failures.push(format!(
                        "{tag}: row 3 of {total} reads {got:?}, want {want:?}"
                    ));
                }
                let got = readout(&loc, total, &[1, 5]);
                let want = fill(cardinality, 2, total, &loc);
                if got != want {
                    failures.push(format!(
                        "{tag}: 2 of {total} selected reads {got:?}, want {want:?}"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-120b readouts]\n{}",
            failures.join("\n")
        );
    });
}

/// Every `tr!(…)` call in `src` (its text from `tr!(` to the matching `)`),
/// with its file and line.
fn tr_calls() -> Vec<(String, usize, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("read src").flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    let mut calls = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&src)
            .unwrap_or(&path)
            .display()
            .to_string();
        let text = std::fs::read_to_string(&path).expect("read source");
        let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
        let code: String = lexed
            .without_comments()
            .lines()
            .collect::<Vec<_>>()
            .join("\n");
        let mut from = 0;
        while let Some(at) = code[from..].find("tr!(") {
            let start = from + at + 4;
            let mut depth = 1;
            let mut end = start;
            for (i, ch) in code[start..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = start + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let line = code[..start].matches('\n').count() + 1;
            calls.push((rel.clone(), line, code[start..end].to_owned()));
            from = end.max(start);
        }
    }
    calls
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=no `tr!` argument in openapp-widgets/src is a number turned into text (`.to_string()`, `format!`) — a number crosses as a number so the catalog's NUMBER() formats it for the format locale
#[test]
fn no_number_reaches_tr_as_text() {
    let calls = tr_calls();
    assert!(
        calls.len() >= 10,
        "the scan found only {} tr! calls — it sees nothing",
        calls.len()
    );
    let mut findings = Vec::new();
    for (file, line, args) in &calls {
        if args.contains(".to_string()") || args.contains("format!(") {
            findings.push(format!(
                "{file}:{line}: `tr!({})` — an argument is text made from a value; pass the number",
                args.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-120b stringified]\n{}",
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
