//! ===========================================================================
//! **No widget publishes INPUT state from its paint body.**
//! ===========================================================================
//!
//! Hit rects, viewport heights and scroll offsets that an event arm reads must
//! be published by the widget's `prepare_geometry` — the painter-independent
//! preparation pass the runtime runs after every layout, before it dispatches
//! anything. A widget that writes them in `paint` instead is broken in three
//! ways:
//!
//! 1. **Input depends on having been painted.** The FIRST frame after the
//!    widget appears (a palette opened by a shortcut, a breadcrumb that just
//!    mounted) dispatches against the PREVIOUS frame's rects — empty, or the
//!    rects of another state. The click lands on the wrong row or nowhere.
//! 2. **A skipped / clipped / occluded paint silently disables the widget.**
//!    Paint is allowed to be partial; preparation is not.
//! 3. **A `Signal` write inside a tracked paint scope** is a write from a READ
//!    pass: it re-dirties the body that just painted.
//!
//! # Detector
//!
//! Source-presence (AP#15) over PRODUCTION lines (comment-blind, the
//! `#[cfg(test)]` tail dropped) of `openapp-widgets/src`: a field the `paint`
//! body WRITES through interior mutability (`self.x.set(..)`,
//! `self.x.borrow_mut()`) and an event path (`handle` / `on_event` /
//! `hit_test`) READS (`self.x.get()` / `.peek()` / `.borrow()`). A paint cache
//! nobody dispatches against is not flagged; neither is state prepared in
//! `prepare_geometry` and merely read by paint.
//!
//! There is no exemption list: a widget that needs input state prepares it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use crate::style_support::scan::{all_source_files, production_lines, widgets_src};

/// The `(first line, body)` of every `fn <name>(` in `lines`, brace-matched.
fn fn_bodies(lines: &[(usize, String)], names: &[&str]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, String, usize)> = None;
    for (number, code) in lines {
        if let Some((_, body, depth)) = open.as_mut() {
            body.push_str(code);
            body.push('\n');
            *depth += code.matches('{').count();
            *depth = depth.saturating_sub(code.matches('}').count());
            if *depth == 0 {
                let (start, body, _) = open.take().expect("open body");
                out.push((start, body));
            }
            continue;
        }
        if !names.iter().any(|n| code.contains(&format!("fn {n}("))) {
            continue;
        }
        let depth =
            code.matches('{').count() - code.matches('}').count().min(code.matches('{').count());
        if depth == 0 {
            // A signature that opens no brace on this line (multi-line
            // parameter list) — the body starts at the first `{` below.
            open = Some((*number, String::new(), 0));
            continue;
        }
        open = Some((*number, format!("{code}\n"), depth));
    }
    out
}

/// Fields written through interior mutability in `body`.
fn written_fields(body: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = body;
    while let Some(i) = rest.find("self.") {
        rest = &rest[i + "self.".len()..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let tail = rest[name.len()..].trim_start();
        if tail.starts_with(".set(") || tail.starts_with(".borrow_mut()") {
            out.insert(name);
        }
    }
    out
}

/// Fields read through interior mutability in `body`.
fn read_fields(body: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = body;
    while let Some(i) = rest.find("self.") {
        rest = &rest[i + "self.".len()..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let tail = rest[name.len()..].trim_start();
        if tail.starts_with(".get()")
            || tail.starts_with(".peek()")
            || tail.starts_with(".borrow()")
        {
            out.insert(name);
        }
    }
    out
}

/// `file -> (paint line, fields)` for every field paint writes and an event
/// path reads.
fn input_state_written_in_paint(rel: &str, lines: &[(usize, String)]) -> Vec<String> {
    let paints = fn_bodies(lines, &["paint"]);
    let events = fn_bodies(lines, &["handle", "on_event", "hit_test", "handle_event"]);
    let read: BTreeSet<String> = events.iter().flat_map(|(_, b)| read_fields(b)).collect();
    let mut by_field: BTreeMap<String, usize> = BTreeMap::new();
    for (line, body) in &paints {
        for field in written_fields(body) {
            if read.contains(&field) {
                by_field.entry(field).or_insert(*line);
            }
        }
    }
    by_field
        .into_iter()
        .map(|(field, line)| {
            format!("{rel}:{line} `paint` writes `{field}`, an event path reads it")
        })
        .collect()
}

#[test]
fn no_widget_publishes_input_state_from_its_paint_body() {
    let mut offenders: Vec<String> = Vec::new();
    for rel in all_source_files() {
        let text = std::fs::read_to_string(widgets_src().join(&rel))
            .unwrap_or_else(|e| panic!("read {rel}: {e}"));
        offenders.extend(input_state_written_in_paint(&rel, &production_lines(&text)));
    }
    assert!(
        offenders.is_empty(),
        "{} piece(s) of input state published from a paint body — the first \
         frame after the widget appears dispatches against the PREVIOUS \
         frame's values, and a skipped paint disables the widget. Publish them \
         in `prepare_geometry` (`Widget::geometry` → `GeometryMount::prepare`), \
         which the runtime runs after every layout, before dispatch:\n{}",
        offenders.len(),
        offenders.join("\n")
    );
}

/// The detector flags paint-written state an event path reads, and passes the
/// shapes that are not it: a paint cache no event reads, state prepared
/// elsewhere and only read by paint, and an event arm that writes its own
/// state.
#[test]
fn detector_flags_paint_written_input_state_and_passes_the_others() {
    let src = r#"
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        self.row_bounds.borrow_mut().push(row);
        self.cached_label.borrow_mut().replace(arc);
        let _ = self.prepared_rows.borrow();
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent) -> EventResult {
        let rows = self.row_bounds.borrow();
        let prepared = self.prepared_rows.borrow();
        self.hovered_row.set(Some(0));
        let _ = (rows, prepared);
        EventResult::Handled
    }
"#;
    let found = input_state_written_in_paint("probe.rs", &production_lines(src));
    assert_eq!(
        found.len(),
        1,
        "exactly `row_bounds` is paint-written input state; `cached_label` is a \
         paint cache no event reads, `prepared_rows` is only READ by paint, and \
         `hovered_row` is written by the event arm itself. Got {found:?}"
    );
    assert!(found[0].contains("`paint` writes `row_bounds`"));
}
