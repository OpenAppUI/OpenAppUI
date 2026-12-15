//! **Chart heat, lane C — legend entries hold their own labels.**
//!
//! Found in lane D's showcase framedumps: in the Temperature chart's legend
//! "Berlin" ran under Paris's swatch — the entry advance was narrower than the
//! painted label. The real widget, at the showcase's cell width, with the
//! showcase's two series, in both directions, painted through the runtime into
//! a recording painter:
//!
//! * every legend label's painted box lies inside its own entry, and no other
//!   paragraph (the title above all: the dump painted it in the legend's band)
//!   reaches into an entry;
//! * the entries are pairwise disjoint (the next swatch never sits on a label);
//! * a legend too wide for one row wraps instead of running off the chart.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Rect, Size};
use openapp_platform::query::Query;
use openapp_widget::WidgetApp;
use openapp_widgets::column;
use openapp_widgets::{line_chart, Chart};

use crate::common::on_main;
use crate::native_paint_recorder::NativePaintRecorder;

/// The showcase's chart cell width (`examples/widget-showcase`, `CHART_W`).
const CELL: f32 = 396.0;
const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

#[derive(Clone)]
struct Reading {
    month: &'static str,
    city: &'static str,
    celsius: f64,
}

fn readings(cities: &[&'static str]) -> Vec<Reading> {
    let mut out = Vec::new();
    for (i, city) in cities.iter().enumerate() {
        for (m, month) in ["Jan", "Feb", "Mar", "Apr", "May", "Jun"]
            .into_iter()
            .enumerate()
        {
            out.push(Reading {
                month,
                city,
                celsius: 1.0 + (i * 4 + m * 3) as f64,
            });
        }
    }
    out
}

/// The chart's bounds, the legend's entries (window coordinates) and every
/// painted paragraph box, for a line chart over `cities` (titled `title`) at the
/// showcase cell width in `dir`.
fn legend_frame(
    cities: &'static [&'static str],
    title: Option<&'static str>,
    dir: LayoutDirection,
) -> (Rect, Vec<Rect>, Vec<Rect>) {
    let app = WidgetApp::new(move || {
        let mut front = line_chart(readings(cities))
            .x(|r: &Reading| r.month)
            .y(|r: &Reading| r.celsius)
            .series(|r: &Reading| r.city);
        if let Some(title) = title {
            front = front.title(title);
        }
        WidgetApp::root(column().child(openapp_widget::Sizable::width(Chart::from(front), CELL)))
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, dir);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rt = h
        .app_mut()
        .runtime_mut(window)
        .expect("receiving window runtime");
    rt.layout(WIN);
    assert!(
        rt.mark_root_paint_dirty_window_scoped(),
        "capture needs a full owner frame"
    );
    let mut painter = NativePaintRecorder::new();
    rt.paint(&mut painter);
    let ids = rt.find(Query::type_name("Chart"));
    assert_eq!(ids.len(), 1, "one chart");
    let bounds = h.widget_bounds(ids[0]).expect("chart bounds");
    let origin = bounds.origin;
    let rt = h.app().runtime(window).expect("runtime");
    let entries = (rt.arena().get(ids[0]).expect("chart node") as &dyn std::any::Any)
        .downcast_ref::<Chart>()
        .expect("the node is a Chart")
        .legend_entries_for_test()
        .into_iter()
        .map(|(_, _, r, _)| {
            Rect::new(
                origin.x + r.origin.x,
                origin.y + r.origin.y,
                r.size.width,
                r.size.height,
            )
        })
        .collect();
    (
        bounds,
        entries,
        painter
            .paragraph_rectangles
            .iter()
            .map(|r| Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height))
            .collect(),
    )
}

fn inside(inner: Rect, outer: Rect) -> bool {
    const SLOP: f32 = 0.5;
    inner.origin.x >= outer.origin.x - SLOP
        && inner.origin.y >= outer.origin.y - SLOP
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + SLOP
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + SLOP
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

/// The faults of one legend: entries that overlap, labels that leave their entry.
fn faults(entries: &[Rect], paragraphs: &[Rect]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, a) in entries.iter().enumerate() {
        for b in &entries[i + 1..] {
            if overlap(*a, *b) {
                out.push(format!("entries overlap: {a:?} and {b:?}"));
            }
        }
        // Every painted paragraph that reaches into the entry must be the
        // entry's own label, wholly inside it (a label leaving its entry, or
        // another paragraph — the title — painted over it, both fail).
        let touching: Vec<&Rect> = paragraphs.iter().filter(|p| overlap(**p, *a)).collect();
        if !touching.iter().any(|p| inside(**p, *a)) {
            out.push(format!("entry {a:?} paints no label inside it"));
        }
        for p in touching.into_iter().filter(|p| !inside(**p, *a)) {
            out.push(format!(
                "paragraph {p:?} reaches into entry {a:?} without being its label"
            ));
        }
    }
    out
}

#[test]
fn legend_labels_stay_inside_their_disjoint_entries_at_the_showcase_size() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            // The showcase's Temperature chart, title and all.
            let (_, entries, paragraphs) =
                legend_frame(&["Berlin", "Paris"], Some("Temperature"), dir);
            assert_eq!(
                entries.len(),
                2,
                "{dir:?}: two series get a two-entry legend"
            );
            failures.extend(
                faults(&entries, &paragraphs)
                    .into_iter()
                    .map(|f| format!("{dir:?}: {f}")),
            );
        }
        assert!(
            failures.is_empty(),
            "the showcase legend:\n{}",
            failures.join("\n")
        );
    });
}

#[test]
fn a_legend_wider_than_its_chart_wraps_and_stays_disjoint() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        const MANY: &[&str] = &[
            "Amsterdam",
            "Barcelona",
            "Copenhagen",
            "Dubrovnik",
            "Edinburgh",
            "Frankfurt",
            "Gothenburg",
            "Heidelberg",
        ];
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (chart, entries, paragraphs) = legend_frame(MANY, None, dir);
            assert_eq!(entries.len(), MANY.len(), "{dir:?}: one entry per series");
            let rows: std::collections::BTreeSet<i32> =
                entries.iter().map(|e| e.origin.y.round() as i32).collect();
            if rows.len() < 2 {
                failures.push(format!(
                    "{dir:?}: eight long labels in {CELL} px sit on one row"
                ));
            }
            for e in &entries {
                if e.origin.x < chart.origin.x - 0.5
                    || e.origin.x + e.size.width > chart.origin.x + chart.size.width + 0.5
                {
                    failures.push(format!("{dir:?}: entry {e:?} runs off the chart"));
                }
            }
            failures.extend(
                faults(&entries, &paragraphs)
                    .into_iter()
                    .map(|f| format!("{dir:?}: {f}")),
            );
        }
        assert!(
            failures.is_empty(),
            "a wrapping legend:\n{}",
            failures.join("\n")
        );
    });
}
