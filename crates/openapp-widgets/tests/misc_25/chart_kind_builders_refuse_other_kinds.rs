//! Every kind-specific chart builder refuses a chart of another kind at the
//! call, the same way: `area` on a bar chart panics, and so does `donut` (or
//! any pie option) on a line chart instead of being silently dropped.

use std::panic::{catch_unwind, AssertUnwindSafe};

fn refuses(what: &str, build: impl FnOnce()) -> Option<String> {
    let outcome = catch_unwind(AssertUnwindSafe(build));
    outcome.is_ok().then(|| format!("{what} was accepted"))
}

#[test]
fn pie_options_refuse_a_line_chart() {
    let data = || vec![1.0_f64, 2.0, 3.0];
    let failures: Vec<String> = [
        refuses("donut on a line chart", || {
            drop(openapp_widgets::line_chart(data()).donut(0.5))
        }),
        refuses("center on a line chart", || {
            drop(openapp_widgets::line_chart(data()).center("Total"))
        }),
        refuses("sorted on a line chart", || {
            drop(openapp_widgets::line_chart(data()).sorted())
        }),
        refuses("fold_after on a line chart", || {
            drop(openapp_widgets::line_chart(data()).fold_after(2))
        }),
        refuses("rotation on a line chart", || {
            drop(openapp_widgets::line_chart(data()).rotation(90.0))
        }),
        refuses("donut on a scatter chart", || {
            drop(openapp_widgets::scatter_chart(vec![(1.0_f64, 2.0_f64)]).donut(0.5))
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert!(
        failures.is_empty(),
        "pie-only builders on other kinds:\n{}",
        failures.join("\n")
    );
}

#[test]
fn cartesian_options_refuse_a_pie_chart() {
    let data = || vec![("a", 1.0_f64), ("b", 2.0)];
    let failures: Vec<String> = [
        refuses("area on a pie chart", || {
            drop(openapp_widgets::pie_chart(data()).area())
        }),
        refuses("stacked on a pie chart", || {
            drop(openapp_widgets::pie_chart(data()).stacked())
        }),
        refuses("horizontal on a pie chart", || {
            drop(openapp_widgets::pie_chart(data()).horizontal())
        }),
        refuses("bars on a pie chart", || {
            drop(openapp_widgets::pie_chart(data()).bars())
        }),
        refuses("connected on a pie chart", || {
            drop(openapp_widgets::pie_chart(data()).connected())
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert!(
        failures.is_empty(),
        "cartesian-only builders on a pie chart:\n{}",
        failures.join("\n")
    );
}
