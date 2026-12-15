//! Programmatic dump API (bug-report aid) — `dump_recent_traces` /
//! `dump_widget_tree` / `dump_signal_graph`.
//!
//! These three **read-only** free functions replay the
//! [`DevToolsSubscriber`](super::subscriber::DevToolsSubscriber) ring as
//! human-readable text for one-shot bug reports. They are NOT panes and NOT
//! per-refresh surfaces — each allocates the full output `String` once, per
//! the dump contract ("convenience wrappers that filter the trace and format as
//! a tree … intended for one-shot bug reports, not per-refresh").
//!
//! # No producer touched, no feedback loop
//!
//! Every dump reads the existing global ring through
//! [`with_current_subscriber`](super::subscriber::with_current_subscriber)
//! and renders each record via the existing per-line formatter
//! [`format_event_log_line`](super::panes::format_event_log_line). They touch
//! NO trace producer, NO emit macro, NO `on_trace` body. The ~3ns
//! no-subscriber emit-cost budget is untouched by construction: the dumps run
//! only when a tool/test calls them and never flow back through trace
//! emission (they consume the ring and return owned `String`s).
//!
//! # `async::panic` tolerance
//!
//! The trace vocabulary lists `async::panic` (an `Event` landed in
//! the SAME shared ring on the main thread). The dump fns are
//! **field-agnostic** — they replay whatever records the ring carries via
//! `format_event_log_line` — so an `async::panic` record dumps correctly with
//! no special case here: `dump_recent_traces` renders it as one more
//! `[<wall_ns>] kind=Event name=async::panic {…}` line, and the two tree
//! formatters filter to `widget::*` / `signal::*` respectively, so an
//! `async::panic` Event is simply excluded from either tree.
//!
//! # Uninstalled sentinel
//!
//! When no subscriber is installed, `with_current_subscriber` returns `None`
//! and each fn falls to the documented non-empty, non-panicking sentinel
//! [`NO_SUBSCRIBER_SENTINEL`] — so a bug-report tool can call any dump fn
//! safely regardless of install state.

use std::collections::HashMap;

use openapp_platform::WindowId;
use openapp_trace::{SpanId, TraceKind, TraceRecord};

use super::panes::format_event_log_line;
use super::subscriber::{with_current_subscriber, DevToolsSubscriber};

/// Documented non-empty sentinel returned by every `dump_*` fn when no
/// DevTools subscriber is installed (the process-global slot is null). A
/// stable, non-panicking, non-empty string so a one-shot bug-report tool can
/// call any dump before `install_devtools` has run and get a clear marker
/// rather than `""` or a panic.
pub const NO_SUBSCRIBER_SENTINEL: &str = "(no DevTools subscriber installed)\n";

/// Indent unit prepended once per tree depth level.
const INDENT: &str = "  ";

/// Replay the trailing `n_frames` frames of the live trace ring as
/// human-readable text — one [`format_event_log_line`] line per record.
///
/// This is the primary dump: a flat, chronological text replay of the
/// records from the last `n_frames` `frame` spans onward (the same
/// last-`N`-frames windowing the Frame Flame Graph uses), each rendered via
/// the pinned per-line formatter `[<wall_ns>] kind=<kind> name=<name> {…}` and
/// joined by `\n`. Pass it to a bug report to capture recent frame activity.
///
/// `n_frames` is interpreted as "the last N `frame` spans": the dump begins at
/// the `SpanEnter` of the `n_frames`-th-from-newest `frame` and includes every
/// record from there to the newest. When the ring holds fewer than `n_frames`
/// frames the whole ring is replayed. `n_frames == 0` replays only the records
/// at/after the newest frame's start (an effectively empty-to-tiny window).
///
/// Returns `NO_SUBSCRIBER_SENTINEL` when no subscriber is installed.
#[must_use]
pub fn dump_recent_traces(n_frames: usize) -> String {
    with_current_subscriber(|sub| {
        let start = window_start_index(sub, n_frames);
        let body = sub
            .records()
            .skip(start)
            .map(format_event_log_line)
            .collect::<Vec<_>>()
            .join("\n");
        if body.is_empty() {
            // No records in-window: emit a one-line marker rather than the
            // empty string so the dump is always non-degenerate text.
            String::from("(no records in window)\n")
        } else {
            body
        }
    })
    .unwrap_or_else(|| NO_SUBSCRIBER_SENTINEL.to_string())
}

/// Replay the `widget::*` span tree from the live ring as an indented text
/// tree, headed by a `window=<id>` annotation identifying the report's window.
///
/// Convenience wrapper ("sugar: replays widget spans"): it filters the
/// ring to the `widget::paint` / `widget::handle` / `layout::solve`
/// (per-root) + `layout::commit` (per-node) `SpanEnter` records and renders
/// them indented by their ancestry depth (the number of `frame`/widget
/// ancestors back to the enclosing `frame` span), so a child widget span nests
/// under its parent.
///
/// **Prefix-widen.** The per-node layout span is
/// `layout::commit` — it does NOT carry the `widget::` prefix, so the filter
/// matches BOTH the `widget::` and `layout::` namespaces; a bare
/// `starts_with("widget::")` would silently DROP every layout span from the
/// dump (the one place a name-prefix mismatch loses data).
///
/// The `window` argument is rendered into the dump **header** (a `window=<id>`
/// annotation naming the window the report is about). `TraceRecord` carries no
/// window-id field, so the body replays the global ring's `widget::*` spans
/// rather than scoping to a single window — per-window ring scoping is a
/// producer change this dump does not make.
///
/// Returns `NO_SUBSCRIBER_SENTINEL` when no subscriber is installed.
#[must_use]
pub fn dump_widget_tree(window: WindowId) -> String {
    with_current_subscriber(|sub| {
        let header = format!("window={}", window.raw().get());
        // Widget tree: parent group headers are the enclosing `frame` / outer
        // `widget::*` spans, rendered via the per-line formatter (their
        // `name=frame` / `name=widget::*` line is the widget tree's own
        // surface, so re-rendering them here is correct).
        let tree = indent_tree(
            sub,
            |r| {
                r.kind == TraceKind::SpanEnter
                    // P4.15.17 — widen to the ADR §(g) `layout::` namespace
                    // (`layout::solve` / `layout::commit`); the per-node commit
                    // span lacks the `widget::` prefix, so a bare
                    // `starts_with("widget::")` would drop every layout span.
                    && (r.name.starts_with("widget::") || r.name.starts_with("layout::"))
            },
            format_event_log_line,
        );
        if tree.is_empty() {
            format!("{header}\n(no widget spans in ring)\n")
        } else {
            format!("{header}\n{tree}")
        }
    })
    .unwrap_or_else(|| NO_SUBSCRIBER_SENTINEL.to_string())
}

/// Replay the `signal::*` event tree from the live ring as an indented text
/// tree, each `signal::set` grouped under the parent cascade span that drove
/// the write.
///
/// Convenience wrapper ("sugar: replays signal::* events"): it filters
/// the ring to the `signal::set` `Event` records and renders them indented
/// under their parent span (the `event::dispatch` / `effect::run` cascade root
/// the Signal Backtrace pane reads), so each write nests beneath the span that
/// caused it.
///
/// Returns `NO_SUBSCRIBER_SENTINEL` when no subscriber is installed.
#[must_use]
pub fn dump_signal_graph() -> String {
    with_current_subscriber(|sub| {
        // Signal tree: each `signal::set` event groups under the cascade span
        // that drove the write. The parent group header is rendered as a
        // compact `cascade=` line that NAMES the parent span (by name + id)
        // WITHOUT re-emitting its full per-line `name=<…>` record — the signal
        // graph's surface is the `signal::set` lines, not the cascade span's
        // own record (which belongs to the widget tree / event log). This keeps
        // the parent identity visible while never reproducing a `name=widget::*`
        // line in the signal dump.
        let tree = indent_tree(
            sub,
            |r| r.kind == TraceKind::Event && r.name.starts_with("signal::"),
            cascade_header_line,
        );
        if tree.is_empty() {
            String::from("(no signal events in ring)\n")
        } else {
            tree
        }
    })
    .unwrap_or_else(|| NO_SUBSCRIBER_SENTINEL.to_string())
}

/// Render a `signal::set`'s parent cascade span as a compact grouping header
/// for [`dump_signal_graph`]: `cascade=<span_name> span_id=<id>`.
///
/// Deliberately NOT [`format_event_log_line`] — the signal graph groups writes
/// under the span that caused them but does not reproduce that span's own
/// record line (which is the widget tree's / event log's surface), so the
/// signal dump never carries a `name=widget::*` line. The header still names
/// the cascade parent (its span name + id) so the grouping is legible.
fn cascade_header_line(parent: &TraceRecord) -> String {
    let id = parent.id.map(SpanId::as_u64).unwrap_or(0);
    format!("cascade={} span_id={}", parent.name, id)
}

/// First ring index of the window for the trailing `n_frames` `frame` spans.
///
/// Mirrors [`FrameFlameGraph::collect`](super::panes::FrameFlameGraph::collect)'s
/// windowing: find the `SpanEnter`/`name=="frame"` records, take the
/// `n_frames`-th-from-newest, and return its position in the ring so the dump
/// replays from that frame's start to the newest record. When fewer than
/// `n_frames` frames exist, returns 0 (replay the whole ring).
fn window_start_index(sub: &DevToolsSubscriber, n_frames: usize) -> usize {
    // The ring positions of every `frame` SpanEnter, in FIFO order.
    let frame_positions: Vec<usize> = sub
        .records()
        .enumerate()
        .filter(|(_, r)| r.kind == TraceKind::SpanEnter && r.name == "frame")
        .map(|(i, _)| i)
        .collect();
    if frame_positions.len() <= n_frames {
        0
    } else {
        frame_positions[frame_positions.len() - n_frames]
    }
}

/// Render the ring's records matching `keep` as an indented tree, one
/// [`format_event_log_line`] per kept node, prefixed with `INDENT.repeat(depth)`.
///
/// `depth` is the number of ancestors a record's parent chain walks through to
/// the outermost enclosing span, so a kept record whose parent is itself a span
/// nests one level deeper than that parent's group header. A kept record's
/// parent span is rendered ONCE (via `header_for_parent`) as a shallow header
/// line so the child visibly nests beneath it (a real tree, not a flat list).
///
/// `header_for_parent` lets each caller choose how a parent group header reads:
/// the widget tree re-uses [`format_event_log_line`] (its parents are
/// `frame`/`widget::*` spans, whose `name=…` lines are the widget tree's own
/// surface); the signal tree uses a compact `cascade=` header that names the
/// parent span but does NOT reproduce its `name=widget::*` record line.
///
/// Shared by [`dump_widget_tree`] and [`dump_signal_graph`] so the two tree
/// formatters do not duplicate the ancestry walk.
fn indent_tree(
    sub: &DevToolsSubscriber,
    keep: impl Fn(&TraceRecord) -> bool,
    header_for_parent: impl Fn(&TraceRecord) -> String,
) -> String {
    // span_id -> parent, over every SpanEnter (the same map shape the panes'
    // ancestry walk builds). Lets us resolve a kept record's enclosing span.
    let parents_of: HashMap<SpanId, Option<SpanId>> = sub
        .records()
        .filter(|r| r.kind == TraceKind::SpanEnter)
        .filter_map(|r| r.id.map(|id| (id, r.parent)))
        .collect();
    // span_id -> the SpanEnter record (so a parent header can be rendered via
    // the same per-line formatter).
    let span_by_id: HashMap<SpanId, &TraceRecord> = sub
        .records()
        .filter(|r| r.kind == TraceKind::SpanEnter)
        .filter_map(|r| r.id.map(|id| (id, r)))
        .collect();

    // Number of ancestors back to the outermost enclosing span (depth of the
    // record's parent in the SpanEnter forest). A record directly under
    // `frame` has its parent at depth 0, so the record renders at depth 1.
    let parent_depth = |start: Option<SpanId>| -> usize {
        let mut depth = 0usize;
        let mut cur = start;
        // Walk the parent chain; each hop is one ancestry level. Guard against
        // a pathological cycle with the map size as an upper bound.
        let mut budget = parents_of.len() + 1;
        while let Some(id) = cur {
            depth += 1;
            cur = parents_of.get(&id).copied().flatten();
            budget = budget.saturating_sub(1);
            if budget == 0 {
                break;
            }
        }
        depth
    };

    let mut out = String::new();
    // Track which parent headers we have already emitted so a parent span is
    // printed once, with its kept children nested beneath it.
    let mut header_emitted: std::collections::HashSet<SpanId> = std::collections::HashSet::new();

    for rec in sub.records() {
        if !keep(rec) {
            continue;
        }
        // Emit the kept record's parent span as a header line (once) so the
        // kept node visibly nests under it — this is what makes the output a
        // tree rather than a flat filtered list.
        if let Some(parent_id) = rec.parent {
            if header_emitted.insert(parent_id) {
                if let Some(parent_rec) = span_by_id.get(&parent_id) {
                    let pdepth = parent_depth(parent_rec.parent);
                    out.push_str(&INDENT.repeat(pdepth));
                    out.push_str(&header_for_parent(parent_rec));
                    out.push('\n');
                }
            }
        }
        // The kept record nests one level below its parent header.
        let depth = parent_depth(rec.parent);
        out.push_str(&INDENT.repeat(depth));
        out.push_str(&format_event_log_line(rec));
        out.push('\n');
    }
    out
}
