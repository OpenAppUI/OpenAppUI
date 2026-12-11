//! `PerfTraceSubscriber` — a built-in [`Subscriber`] for one-shot perf /
//! behaviour investigation: it streams each [`Trace`] to **stderr** AND
//! attributes every span's **exit duration to its span name**.
//!
//! A [`Trace::SpanExit`] carries only the span id and a `duration_ns` — NOT the
//! name — so a naive stderr dump cannot tell you which span cost what. This
//! subscriber keeps a small `id -> name` map (populated on [`Trace::SpanEnter`])
//! so each exit line names itself (`EXIT frame dur=8488us`). That single
//! addition is what turns the raw trace stream into a per-span cost breakdown
//! (e.g. `frame` vs `paint::pass` vs `layout::pass`).
//!
//! Install it like any other subscriber — one line, no per-app wiring beyond
//! the call:
//!
//! ```standalone_crate
//! use openapp_trace::{set_subscriber, PerfTraceSubscriber};
//!
//! // Stream everything to stderr with per-span cost attribution:
//! let _prev = set_subscriber(Box::new(PerfTraceSubscriber::new()));
//!
//! // Or focus on the render path and only the expensive spans:
//! let _prev = set_subscriber(Box::new(
//!     PerfTraceSubscriber::new()
//!         .with_name_filter(["frame", "paint", "layout", "blink"])
//!         .with_min_exit_us(200),
//! ));
//! ```
//!
//! Cost is paid ONLY inside [`on_trace`][PerfTraceSubscriber::on_trace], i.e.
//! only while this IS the installed subscriber, so the ~3ns
//! no-subscriber emit budget is untouched by construction. The stderr writes
//! DO add I/O cost per event, so a wide (unfiltered) capture perturbs timing —
//! prefer a `with_name_filter` for latency-sensitive measurement.
//!
//! Only ONE subscriber slot exists ([`set_subscriber`]), so this is mutually
//! exclusive with the DevTools ring subscriber; installing one replaces the
//! other.

use std::collections::HashMap;
use std::io::Write as _;

use crate::field::Field;
#[cfg(test)]
use crate::field::FieldValue;
use crate::subscriber::Subscriber;
use crate::trace::Trace;

/// Built-in [`Subscriber`] that streams traces to stderr with per-span
/// exit-duration attribution. See the module-level docs for usage.
#[derive(Debug, Default)]
pub struct PerfTraceSubscriber {
    /// `span id -> static name`, so a nameless [`Trace::SpanExit`] can be
    /// attributed to the span that opened it. Entries are removed on exit.
    spans: HashMap<u64, &'static str>,
    /// Substring allowlist over span/event names. Empty = keep everything.
    name_filter: Vec<String>,
    /// Suppress `SpanExit` lines shorter than this (nanoseconds). `0` = print
    /// every kept exit.
    min_exit_ns: u64,
}

impl PerfTraceSubscriber {
    /// Construct an unfiltered subscriber: stream every span/event to stderr
    /// and print every span's exit duration.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep only spans/events whose name CONTAINS one of these substrings
    /// (e.g. `["frame", "paint", "layout"]`). The empty default keeps all.
    #[must_use]
    pub fn with_name_filter<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.name_filter = names.into_iter().map(Into::into).collect();
        self
    }

    /// Suppress `SpanExit` lines shorter than `us` microseconds, so the output
    /// shows only the expensive spans. Default `0` prints every kept exit.
    #[must_use]
    pub fn with_min_exit_us(mut self, us: u64) -> Self {
        self.min_exit_ns = us.saturating_mul(1000);
        self
    }

    fn keep(&self, name: &str) -> bool {
        self.name_filter.is_empty() || self.name_filter.iter().any(|f| name.contains(f.as_str()))
    }

    /// The testable core: fold one [`Trace`] into the line to emit (or `None`
    /// when it is filtered out, below the exit threshold, or an exit for a span
    /// whose enter was filtered/unseen). Updates the `id -> name` map so a later
    /// `SpanExit` names itself.
    fn format(&mut self, trace: Trace<'_>) -> Option<String> {
        match trace {
            Trace::SpanEnter {
                id,
                name,
                fields,
                wall_time_ns,
                ..
            } => {
                if !self.keep(name) {
                    return None;
                }
                self.spans.insert(id.as_u64(), name);
                Some(format!(
                    "[{:>10}] ENTER {name}{}",
                    wall_time_ns / 1000,
                    render_fields(fields)
                ))
            }
            Trace::SpanExit { id, duration_ns } => {
                // Only attribute exits whose enter we recorded (kept + seen).
                let name = self.spans.remove(&id.as_u64())?;
                if duration_ns < self.min_exit_ns {
                    return None;
                }
                Some(format!(
                    "[          ] EXIT  {name} dur={}us",
                    duration_ns / 1000
                ))
            }
            Trace::Event {
                name,
                fields,
                wall_time_ns,
                ..
            } => {
                if !self.keep(name) {
                    return None;
                }
                Some(format!(
                    "[{:>10}] EVENT {name}{}",
                    wall_time_ns / 1000,
                    render_fields(fields)
                ))
            }
        }
    }
}

impl Subscriber for PerfTraceSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if let Some(line) = self.format(trace) {
            // Prepend the EMITTING window (the ambient trace origin set by the
            // widget runtime's per-window scope) so a multi-window stream is
            // attributable per window. `0` = unattributed (emitted outside any
            // window scope, e.g. pre-loop setup) — omitted to keep
            // single-window output uncluttered.
            let origin = crate::current_trace_origin();
            let mut err = std::io::stderr().lock();
            // Infallible into a locked stderr handle; a closed pipe is ignored.
            if origin.is_unattributed() {
                let _ = writeln!(err, "{line}");
            } else {
                let _ = writeln!(err, "[win {}] {line}", origin.raw());
            }
        }
    }
}

/// Render the field slice into a space-separated ` key=value` suffix (leading
/// space when non-empty). Mirrors the `OwnedFieldValue` value forms used by
/// [`LogBridgeSubscriber`](crate::LogBridgeSubscriber): strings verbatim,
/// numerics as numbers, `Debug` via `{:?}`.
fn render_fields(fields: &[Field<'_>]) -> String {
    let rendered = crate::render_fields::render_fields(fields);
    if rendered.is_empty() {
        rendered
    } else {
        format!(" {rendered}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::SpanId;

    fn enter(id: u64, name: &'static str, fields: &'static [Field<'static>]) -> Trace<'static> {
        Trace::SpanEnter {
            id: SpanId::synthetic(id),
            parent: None,
            name,
            fields,
            wall_time_ns: 1_000,
        }
    }
    fn exit(id: u64, dur_ns: u64) -> Trace<'static> {
        Trace::SpanExit {
            id: SpanId::synthetic(id),
            duration_ns: dur_ns,
        }
    }

    /// The load-bearing behaviour: a nameless `SpanExit` is attributed to the
    /// name its matching `SpanEnter` recorded.
    #[test]
    fn exit_duration_is_attributed_to_the_span_name() {
        let mut sub = PerfTraceSubscriber::new();
        assert!(sub
            .format(enter(1, "paint::pass", &[]))
            .unwrap()
            .contains("paint::pass"));
        let line = sub.format(exit(1, 5_000)).expect("exit names itself");
        assert!(line.contains("EXIT"), "got: {line}");
        assert!(
            line.contains("paint::pass"),
            "exit must carry the span name: {line}"
        );
        assert!(line.contains("dur=5us"), "got: {line}");
    }

    /// An exit whose enter was never seen (or was filtered out) produces no
    /// line — never a misattributed or unnamed exit.
    #[test]
    fn exit_without_a_recorded_enter_is_dropped() {
        let mut sub = PerfTraceSubscriber::new();
        assert!(sub.format(exit(99, 5_000)).is_none());
    }

    /// `with_name_filter` keeps only matching names — for BOTH the enter and
    /// its later exit (a filtered enter is never recorded, so its exit drops).
    #[test]
    fn name_filter_gates_enter_and_its_exit() {
        let mut sub = PerfTraceSubscriber::new().with_name_filter(["paint"]);
        assert!(sub.format(enter(1, "paint::pass", &[])).is_some());
        assert!(sub.format(enter(2, "widget::handle", &[])).is_none());
        // the kept span's exit is attributed; the filtered span's exit drops.
        assert!(sub.format(exit(1, 5_000)).is_some());
        assert!(sub.format(exit(2, 5_000)).is_none());
    }

    /// `with_min_exit_us` suppresses cheap exits but keeps expensive ones.
    #[test]
    fn min_exit_threshold_suppresses_cheap_spans() {
        let mut sub = PerfTraceSubscriber::new().with_min_exit_us(10);
        sub.format(enter(1, "layout::pass", &[]));
        sub.format(enter(2, "layout::pass", &[]));
        assert!(sub.format(exit(1, 5_000)).is_none(), "5us < 10us threshold");
        assert!(
            sub.format(exit(2, 20_000)).is_some(),
            "20us >= 10us threshold"
        );
    }

    /// Events render their fields as ` key=value` pairs.
    #[test]
    fn event_renders_fields() {
        let mut sub = PerfTraceSubscriber::new();
        let fields: &[Field<'_>] = &[
            ("w", FieldValue::U64(1200)),
            ("full_repaint", FieldValue::U64(1)),
        ];
        let line = sub
            .format(Trace::Event {
                name: "paint::damage_rect",
                parent: None,
                fields,
                wall_time_ns: 2_000,
            })
            .expect("event emits");
        assert!(line.contains("EVENT paint::damage_rect"), "got: {line}");
        assert!(line.contains("w=1200"), "got: {line}");
        assert!(line.contains("full_repaint=1"), "got: {line}");
    }
}

#[cfg(test)]
#[path = "../tests/misc_3/lower_crates_l28_perf.rs"]
mod lower_crates_l28;
