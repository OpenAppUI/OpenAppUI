//! Chart number formats — the `AxisFormat`s a spreadsheet's charts use past
//! plain numbers and currency:
//!
//! - `Percent(options)`: a value is a fraction, shown ×100 with the
//!   catalog's percent sign (`0.25` → "25%"), its digits per `options` — a
//!   tick at its step's digits, never float noise ("30%", not "30.000000004%");
//! - `Scientific(options)`: a mantissa and a two-digit signed exponent
//!   (`12345` → "1.2345E+04"; `options` sets the mantissa's digits);
//! - `accounting(code, options)`: a currency amount, a negative in the
//!   catalog's accounting form ("($5.00)" in en), zero a dash;
//! - `serial_date(style, epoch)` / `serial_date_time(style, epoch)`: a number
//!   read as a spreadsheet date serial — days since 1899-12-30 (1900 system,
//!   whose serial 60 is the fictitious 1900-02-29) or since 1904-01-01 — the
//!   fraction the time of day.
//!
//! Every label is pinned against the one value door (`format::value`) or the
//! bundled en-US catalog, in en-US.

use openapp_civil::{CalendarDate, DateTime, Time};
use openapp_geo::Locale;
use openapp_i18n::format::number::NumberOptions;
use openapp_i18n::format::{value, CurrencyCode, CurrencyOptions, DateStyle, Value};
use openapp_widgets::chart_model::ChartModel;
use openapp_widgets::{bar_chart, line_chart, AxisFormat, ChartAxis, SerialEpoch};

use super::chart_a_common::mount;

fn en() -> Locale {
    "en-US".parse().expect("en-US")
}

/// A label without the bidi isolation marks a catalog wraps placeables in.
fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect()
}

fn y_labels(model: &ChartModel) -> Vec<String> {
    model.y_ticks.iter().map(|t| plain(&t.label)).collect()
}

fn x_labels(model: &ChartModel) -> Vec<String> {
    model.x_ticks.iter().map(|t| plain(&t.label)).collect()
}

fn axis(min: f64, max: f64, step: f64) -> ChartAxis {
    ChartAxis::new().min(min).max(max).step(step)
}

fn date(y: i32, m: u8, d: u8) -> String {
    value(
        &Value::date(CalendarDate::from_ymd(y, m, d), DateStyle::Medium),
        &en(),
    )
}

#[test]
fn a_percent_axis_shows_fractions_as_percentages() {
    super::common::on_main(|| {
        let model = mount(
            || {
                line_chart(vec![0.05, 0.45])
                    .locale(en())
                    .y_format(AxisFormat::Percent(NumberOptions::defaults()))
                    .y_axis(axis(0.0, 0.5, 0.1))
            },
            false,
            false,
        )
        .model();
        assert_eq!(
            y_labels(&model),
            ["0%", "10%", "20%", "30%", "40%", "50%"],
            "×100, the step's digits, no float noise"
        );

        let mut rig = mount(
            || {
                line_chart(vec![0.05, 0.45])
                    .locale(en())
                    .y_format(AxisFormat::Percent(NumberOptions::frac(1, 1)))
                    .y_axis(axis(0.0, 0.5, 0.25))
            },
            false,
            false,
        );
        rig.dump("chart/formats/percent");
        let model = rig.model();
        assert_eq!(
            y_labels(&model),
            ["0.0%", "25.0%", "50.0%"],
            "the format's own digits"
        );
    });
}

#[test]
fn a_scientific_axis_shows_a_mantissa_and_an_exponent() {
    super::common::on_main(|| {
        let model = mount(
            || {
                line_chart(vec![1.0, 29000.0])
                    .locale(en())
                    .y_format(AxisFormat::Scientific(NumberOptions::defaults()))
                    .y_axis(axis(-20000.0, 30000.0, 10000.0))
            },
            false,
            false,
        )
        .model();
        assert_eq!(
            y_labels(&model),
            ["-2E+04", "-1E+04", "0E+00", "1E+04", "2E+04", "3E+04"]
        );

        let model = mount(
            || {
                line_chart(vec![1.0, 29000.0])
                    .locale(en())
                    .y_format(AxisFormat::Scientific(NumberOptions::frac(2, 2)))
                    .y_axis(axis(0.0, 20000.0, 10000.0))
            },
            false,
            false,
        )
        .model();
        assert_eq!(
            y_labels(&model),
            ["0.00E+00", "1.00E+04", "2.00E+04"],
            "the mantissa's digits"
        );

        let model = mount(
            || {
                line_chart(vec![0.0001, 0.0003])
                    .locale(en())
                    .y_format(AxisFormat::Scientific(NumberOptions::defaults()))
                    .y_axis(axis(0.0, 0.0003, 0.0001))
            },
            false,
            false,
        )
        .model();
        assert_eq!(
            y_labels(&model),
            ["0E+00", "1E-04", "2E-04", "3E-04"],
            "a negative exponent, no float noise"
        );
    });
}

#[test]
fn an_accounting_axis_brackets_negatives_and_dashes_zero() {
    super::common::on_main(|| {
        let usd = CurrencyCode::new("USD").expect("USD");
        let mut rig = mount(
            move || {
                bar_chart(vec![("a", -7.0), ("b", 8.0)])
                    .locale(en())
                    .y_format(AxisFormat::accounting(usd, CurrencyOptions::defaults()))
                    .y_axis(axis(-10.0, 10.0, 5.0))
            },
            false,
            false,
        );
        rig.dump("chart/formats/accounting");
        let model = rig.model();
        let amount = |v: f64| value(&Value::currency(v, usd, CurrencyOptions::defaults()), &en());
        assert_eq!(
            y_labels(&model),
            [
                format!("({})", amount(10.0)),
                format!("({})", amount(5.0)),
                "-".to_string(),
                amount(5.0),
                amount(10.0)
            ]
        );
    });
}

#[test]
fn a_serial_date_axis_reads_spreadsheet_serials() {
    super::common::on_main(|| {
        let format = AxisFormat::serial_date(DateStyle::Medium, SerialEpoch::Excel1900);
        let mut rig = mount(
            move || {
                line_chart(vec![(45658.0, 1.0), (45660.0, 2.0)])
                    .locale(en())
                    .x_format(format)
                    .x_axis(axis(45658.0, 45660.0, 1.0))
                    .y_format(AxisFormat::Scientific(NumberOptions::frac(1, 1)))
            },
            false,
            false,
        );
        rig.dump("chart/formats/serial_scientific");
        let model = rig.model();
        assert_eq!(
            x_labels(&model),
            [date(2025, 1, 1), date(2025, 1, 2), date(2025, 1, 3)],
            "serial 45658 is 2025-01-01"
        );

        // The 1900 system counts the fictitious 1900-02-29 as serial 60.
        let format = AxisFormat::serial_date(DateStyle::Medium, SerialEpoch::Excel1900);
        let model = mount(
            move || {
                line_chart(vec![(1.0, 1.0), (61.0, 2.0)])
                    .locale(en())
                    .x_format(format)
                    .x_axis(axis(59.0, 61.0, 1.0))
            },
            false,
            false,
        )
        .model();
        let labels = x_labels(&model);
        assert_eq!(
            (&labels[0], &labels[2]),
            (&date(1900, 2, 28), &date(1900, 3, 1)),
            "serial 59 and 61: {labels:?}"
        );
        assert!(
            labels[1] != date(1900, 2, 28) && labels[1] != date(1900, 3, 1),
            "serial 60 is no real date: {labels:?}"
        );

        let format = AxisFormat::serial_date(DateStyle::Medium, SerialEpoch::Excel1904);
        let model = mount(
            move || {
                line_chart(vec![(0.0, 1.0), (2.0, 2.0)])
                    .locale(en())
                    .x_format(format)
                    .x_axis(axis(0.0, 2.0, 1.0))
            },
            false,
            false,
        )
        .model();
        assert_eq!(
            x_labels(&model).first(),
            Some(&date(1904, 1, 1)),
            "the 1904 system's serial 0"
        );

        let format = AxisFormat::serial_date_time(DateStyle::Medium, SerialEpoch::Excel1900);
        let model = mount(
            move || {
                line_chart(vec![(45658.5, 1.0), (45659.5, 2.0)])
                    .locale(en())
                    .x_format(format)
                    .x_axis(axis(45658.5, 45659.5, 1.0))
            },
            false,
            false,
        )
        .model();
        let noon = value(
            &Value::date_time(
                DateTime::new(CalendarDate::from_ymd(2025, 1, 1), Time::from_hms(12, 0, 0)),
                DateStyle::Medium,
            ),
            &en(),
        );
        assert_eq!(
            x_labels(&model).first(),
            Some(&noon),
            "the fraction is the time of day"
        );
    });
}

#[test]
fn percentage_ticks_and_point_readouts_can_format_different_values() {
    use openapp_platform::query::Query;
    use openapp_widget::AxRole;
    use openapp_widgets::XValue;

    super::common::on_main(|| {
        let rig = mount(
            || {
                bar_chart([("North", 12), ("South", 28)])
                    .x(|_| "Orders")
                    .series(|row| row.0)
                    .stacked_percent()
                    .y_axis(
                        axis(0.0, 1.0, 0.25).tick_format(AxisFormat::custom(
                            |value, _| match value {
                                XValue::Number(n) => Some(format!("{:.0}% of total", n * 100.0)),
                                _ => None,
                            },
                        )),
                    )
                    .point_formatter(|point, _| {
                        Some(format!(
                            "{} orders · {:.0}%",
                            point.value,
                            point.share? * 100.0
                        ))
                    })
            },
            false,
            false,
        );
        let labels = y_labels(&rig.model());
        assert!(labels.contains(&"25% of total".into()), "{labels:?}");
        let hits = rig.h.find(Query::role(AxRole::ListItem, None)).into_ax();
        assert!(hits
            .iter()
            .any(|hit| hit.node.name.as_deref() == Some("12 orders · 30%")));
        assert!(hits
            .iter()
            .any(|hit| hit.node.name.as_deref() == Some("28 orders · 70%")));
    });
}

#[test]
fn category_tick_format_also_reaches_line_charts() {
    use openapp_widgets::XValue;

    super::common::on_main(|| {
        let rig = mount(
            || {
                line_chart([("a", 1), ("b", 2)]).x_axis(ChartAxis::new().tick_format(
                    AxisFormat::custom(|value, _| match value {
                        XValue::Category(key) if key.as_ref() == "a" => Some("Alpha".into()),
                        _ => None,
                    }),
                ))
            },
            false,
            false,
        );
        assert_eq!(x_labels(&rig.model()), ["Alpha", "b"]);
    });
}
