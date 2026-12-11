//! Chart heat, lane A — the typed constructor front (heat ruling: accessors
//! chain on the constructor, every `Chart` builder before AND after them, no
//! `Deref`): a source arm that every builder any lane adds to `impl Chart`
//! is forwarded onto `TypedChart` (the forward list in chart/data.rs), and a
//! behavioural arm where builders on both sides of the accessors reach the
//! mounted chart. (A front over app rows without `.y(..)` is no widget: it
//! does not compile — `TypedChart<Row, false>` has no `Widget` impl.)

use std::collections::BTreeSet;
use std::path::PathBuf;

use openapp_widget::Sizable;
use openapp_widgets::line_chart;
use openapp_widgets::SeriesKey;

use super::chart_a_common::{mount_sized, WIN};

fn chart_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/chart")
}

/// Comment-free lines (the one test-lane lexer).
fn code_lines(src: &str) -> Vec<String> {
    xtask::walk::lex(src)
        .expect("chart source lexes")
        .without_comments()
        .split('\n')
        .map(str::to_owned)
        .collect()
}

/// `pub fn NAME(mut self ..) -> Self` builders inside `impl Chart {` blocks of `src`.
fn chart_builders(src: &str) -> Vec<String> {
    let lines = code_lines(src);
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut inside: Option<i32> = None;
    for l in &lines {
        let t = l.trim_start();
        if inside.is_none() && (t.starts_with("impl Chart {") || t.starts_with("impl Chart{")) {
            inside = Some(depth);
        }
        if inside.is_some() {
            if let Some(rest) = t.strip_prefix("pub fn ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let after = &rest[name.len()..];
                if (after.starts_with("(mut self") || after.starts_with("(self"))
                    && l.contains("-> Self")
                {
                    out.push(name);
                }
            }
        }
        for c in l.chars() {
            if c == '{' {
                depth += 1;
            } else if c == '}' {
                depth -= 1;
                if inside == Some(depth) {
                    inside = None;
                }
            }
        }
    }
    out
}

/// The names in data.rs's `forward_builders! { .. }` block.
fn forwarded(src: &str) -> BTreeSet<String> {
    let code = code_lines(src).join("\n");
    let start = code
        .find("forward_builders! {")
        .expect("data.rs forwards the Chart builders through forward_builders!");
    let block = &code[start..];
    let end = block.find("\n}").expect("the forward block closes");
    block[..end]
        .lines()
        .filter_map(|l| {
            l.trim_start().strip_prefix("fn ").map(|r| {
                r.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect()
            })
        })
        .collect()
}

#[test]
fn chart_a_every_chart_builder_is_on_the_front() {
    let dir = chart_dir();
    let data = std::fs::read_to_string(dir.join("data.rs")).expect("read data.rs");
    let forwards = forwarded(&data);
    let mut missing = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .expect("read chart dir")
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
    {
        let src = std::fs::read_to_string(path).expect("read chart source");
        for name in chart_builders(&src) {
            if !forwards.contains(&name) {
                missing.push(format!(
                    "{}: Chart::{name}",
                    path.file_name().unwrap().to_string_lossy()
                ));
            }
        }
    }
    assert!(missing.is_empty(), "Chart builders not forwarded onto TypedChart (add a line to forward_builders! in chart/data.rs): {missing:?}");
    // The control: the scanner sees lane A's own builders.
    let cartesian = std::fs::read_to_string(dir.join("cartesian.rs")).expect("read cartesian.rs");
    let found = chart_builders(&cartesian);
    for b in ["title", "area", "stacked", "horizontal", "axis_style"] {
        assert!(
            found.iter().any(|f| f == b),
            "the scanner finds Chart::{b}: {found:?}"
        );
    }
}

#[derive(Clone, Debug)]
struct Reading {
    day: u32,
    temp: f64,
    city: &'static str,
}

#[test]
fn chart_a_builders_reach_the_chart_before_and_after_the_accessors() {
    super::common::on_main(|| {
        let readings = vec![
            Reading {
                day: 1,
                temp: 3.0,
                city: "Oslo",
            },
            Reading {
                day: 1,
                temp: 21.0,
                city: "Rome",
            },
            Reading {
                day: 2,
                temp: 4.0,
                city: "Oslo",
            },
            Reading {
                day: 2,
                temp: 23.0,
                city: "Rome",
            },
        ];
        let rig = mount_sized(
            move || {
                line_chart(readings)
                    .title("Temperature")
                    .height(200.0)
                    .x(|r| r.day)
                    .y(|r| r.temp)
                    .series(|r| r.city)
                    .y_label("°C")
                    .area()
            },
            openapp_geo::Size {
                width: WIN.width,
                height: 400.0,
            },
            false,
            false,
        );
        let model = rig.model();
        assert_eq!(
            model
                .series
                .iter()
                .map(|s| s.key.clone())
                .collect::<Vec<_>>(),
            vec![SeriesKey::from("Oslo"), SeriesKey::from("Rome")]
        );
        assert!(
            matches!(
                model.kind,
                openapp_widgets::chart_model::ChartKind::Line { area: true, .. }
            ),
            ".area() after the accessors applies: {:?}",
            model.kind
        );
        // .title(..) before the accessors reserves the title band above the plot.
        assert!(
            model.plot.origin.y > 16.0,
            "the title reserves its band: {:?}",
            model.plot
        );
    });
}
