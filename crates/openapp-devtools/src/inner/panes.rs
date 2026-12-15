//! The eight DevTools panes: five canonical panes + three audit panes.
//!
//! Each pane is a **query object** that consumes a borrowed
//! [`DevToolsSubscriber`] reference + returns a structured view of the
//! ring's contents. Under the no-feedback-loop rule, panes do
//! NOT subscribe to inspected widget state directly — every byte they
//! render comes through the ring buffer.
//!
//! # Five canonical panes
//!
//! 1. [`FrameFlameGraph`] — last 60 frames as stacked bars.
//! 2. [`SignalGraph`] — signal-id → list of write timestamps.
//! 3. [`EventLog`] — chronological event list per
//!    [`TraceFilter::EventKindsOnly`].
//! 4. [`FpsPane`] — frame-time histogram (paired with the
//!    [`crate::overlays::FpsOverlay`] config).
//! 5. [`HitTestPane`] — last 50 pointer events + their dispatch path.
//!
//! # Three audit panes
//!
//! 6. [`DirtyDiff`] — per-frame `widget::paint` / `layout::commit`
//!    spans whose parent chain contains a `signal::set` event.
//! 7. [`HitTestReplay`] — same shape as `HitTestPane`, separately
//!    audited (the canonical promotion target).
//! 8. [`SignalBacktrace`] — recent writes to a chosen signal with
//!    file:line capture per `#[track_caller]` instrumentation.
//!
//! Renderer-side: panes paint as part of the DevTools window's own
//! widget tree. Every per-paint color comes from the DevTools instrument
//! palette (`devtools_palette`), never from the inspected app's theme
//! (`ctx.theme`), so the panes look the same over a light or a dark host
//! — the renderer wiring lives in the inspected App's
//! consumer (e.g. `examples/counter --features devtools`). The crate
//! body here ships the query layer + tests; the renderer surface is
//! a thin call-site that keeps the no-feedback-loop contract.

use std::fmt;

use openapp_geo::Point;
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind, TraceRecord};

use super::subscriber::{DevToolsSubscriber, TraceFilter};

// ─── Pane 1 — Frame Flame Graph ────────────────────────────────────────

/// Query for the last `N` `frame` spans + their nested
/// `widget` / `signal` / `effect` span children.
///
/// Default `frame_window = 60`.
#[derive(Debug, Clone, Copy)]
pub struct FrameFlameGraph {
    /// Number of trailing frames to include.
    pub frame_window: usize,
}

impl Default for FrameFlameGraph {
    fn default() -> Self {
        Self { frame_window: 60 }
    }
}

/// One bar in the rendered flame graph — a span and its (computed)
/// duration. `name` is owned because the ring stores owned records.
#[derive(Debug, Clone)]
pub struct FlameBar {
    /// Span name (e.g. `"frame"`, `"widget::paint"`).
    pub name: String,
    /// Span id (for click-drill-in interaction).
    pub id: SpanId,
    /// Parent span id, if any.
    pub parent: Option<SpanId>,
    /// Span duration in nanoseconds. `None` when the matching
    /// `SpanExit` has not yet been observed (in-flight span).
    pub duration_ns: Option<u64>,
    /// Wall-time at span entry.
    pub start_wall_time_ns: u64,
}

impl FrameFlameGraph {
    /// Collect bars for the last [`Self::frame_window`] frames. Returns
    /// them in observation order (oldest-frame first within the
    /// window, span-entry order within each frame).
    #[must_use]
    pub fn collect(&self, sub: &DevToolsSubscriber) -> Vec<FlameBar> {
        self.collect_for(sub, 0)
    }

    /// Origin-filtered variant of [`Self::collect`] (cross-window
    /// isolation): admit only frames whose seed `frame` span carries
    /// `origin_window == origin`. `origin == 0` admits every frame —
    /// the documented [`EventLog::entries`] convention (`0` is never a
    /// real window id), preserving all single-window callers. Without
    /// the filter, a multi-window app's frame streams INTERLEAVE in
    /// the collect window: durations and topologies from two windows
    /// render as one sequence with wrong pacing/attribution.
    #[must_use]
    pub fn collect_for(&self, sub: &DevToolsSubscriber, origin: u64) -> Vec<FlameBar> {
        // Find the SpanEnter records for the last N frames.
        let frame_enters: Vec<&TraceRecord> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "frame")
            .filter(|r| {
                origin == 0 || r.origin_window.raw() == 0 || r.origin_window.raw() == origin
            })
            .collect();
        let start_idx = frame_enters.len().saturating_sub(self.frame_window);
        let frame_ids: Vec<SpanId> = frame_enters[start_idx..]
            .iter()
            .filter_map(|r| r.id)
            .collect();
        // D-15 — the window's older frames, which the ring has dropped (a
        // full repaint can fill it in five frames): the subscriber's kept
        // completed frames, newest of them up to the window, oldest first.
        let in_ring: std::collections::HashSet<SpanId> =
            frame_enters.iter().filter_map(|r| r.id).collect();
        let missing = self.frame_window.saturating_sub(frame_ids.len());
        let mut kept: Vec<&crate::inner::frame_history::KeptFrame> = sub
            .frame_history()
            .kept()
            .rev()
            .filter(|f| !in_ring.contains(&f.id))
            .filter(|f| origin == 0 || f.origin == 0 || f.origin == origin)
            .take(missing)
            .collect();
        kept.reverse();

        // For each frame span: collect descendants by walking parent
        // chains transitively. We need a quick lookup so build a map
        // span_id -> parent.
        let parents_of: std::collections::HashMap<SpanId, Option<SpanId>> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.parent)))
            .collect();

        // Map span_id -> duration from SpanExit records.
        let durations: std::collections::HashMap<SpanId, u64> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanExit)
            .filter_map(|r| match (r.id, r.duration_ns) {
                (Some(id), Some(d)) => Some((id, d)),
                _ => None,
            })
            .collect();

        // For each frame, include the frame span itself + any
        // descendant whose ancestry leads back to it.
        let in_frame = |sid: SpanId| -> bool {
            let mut cur = Some(sid);
            while let Some(id) = cur {
                if frame_ids.contains(&id) {
                    return true;
                }
                cur = parents_of.get(&id).copied().flatten();
            }
            false
        };

        // **P4.4.3 (Step 2) — admit the named flame-relevant Event(s).**
        // The set of Event names that are rendered as inner bars. After
        // P4.4.3 Step 1 converted the effect/derived re-execution emits to
        // SpanEnter spans (Approach A, in graph.rs), the ONLY flame-
        // relevant kind still emitted as an `event!` is `signal::set`
        // (§15.3:5681 declares it an event; a §15.3 amendment is P4.4.5's
        // plate, not this card's). We admit ONLY this bounded set — never
        // arbitrary events — so the bar set stays bounded (blast-radius
        // mitigation against phantom bars; the negative test
        // `no_signal_write_yields_no_signal_bar` guards it).
        //
        // The effect/derived re-execution spans enter via the SpanEnter
        // arm above (they carry a real id + frame-chain parent), so they
        // need NO entry here. (If a future U1 re-decision forced the
        // Approach-B event form for them, this is where their event names
        // would be added — but the array is deliberately the minimal
        // shipped set, and the name strings are NOT spelled in this crate's
        // code to avoid green-by-substring tripping unrelated source-scan
        // guards in `crates/openapp-devtools/src/`.)
        const FLAME_EVENT_NAMES: [&str; 1] = ["signal::set"];

        let mut bars: Vec<FlameBar> = kept.iter().flat_map(|f| f.bars.iter().cloned()).collect();
        for (sequence, record) in sub.sequenced_records() {
            match record.kind {
                TraceKind::SpanEnter => {
                    // Spans (frame / widget::* / effect::run / derived::recompute):
                    // ingested exactly as before P4.4.3 — they carry a real
                    // `id` and a real `parent` on the frame chain.
                    let Some(id) = record.id else { continue };
                    if !in_frame(id) {
                        continue;
                    }
                    bars.push(FlameBar {
                        name: record.name.clone(),
                        id,
                        parent: record.parent,
                        duration_ns: durations.get(&id).copied(),
                        start_wall_time_ns: record.wall_time_ns,
                    });
                }
                TraceKind::Event => {
                    // **P4.4.3 — synthetic-parenting of `signal::set`.**
                    // Admit only the named flame-relevant events.
                    if !FLAME_EVENT_NAMES.contains(&record.name.as_str()) {
                        continue;
                    }
                    // The bar's parent is the Event's captured `parent`
                    // (`__current_parent()` at emit, preserved into the
                    // owned record). For an IN-TICK write (during the step-1
                    // event drain or `flush_signals`, inside the live
                    // `frame` span) this parent is a span ON the frame chain
                    // (e.g. `event::dispatch` or `effect::run`, both under
                    // `frame`), so `in_frame(parent)` holds and the bar
                    // nests correctly. For a HANDLER-driven write (fired
                    // during `dispatch_event` → `on_event`, OUTSIDE any
                    // `frame` span — audit-confirmed parent=0/None), there
                    // is NO live frame on its chain, so `in_frame` returns
                    // false and we (correctly) do NOT fabricate a bar for it
                    // — that write is surfaced by the Dirty Diff / Signal
                    // Backtrace panes (which read `r.parent` directly),
                    // never the flame graph. Attributing an out-of-frame
                    // handler write to a frame is an absent mechanism and is
                    // out of scope for this card.
                    let Some(parent) = record.parent else {
                        continue;
                    };
                    if !in_frame(parent) {
                        continue;
                    }
                    // Events carry no `SpanId`; mint a synthetic leaf id
                    // from the record's append identity (unique across the
                    // ring and the kept frames, which mint theirs the same
                    // way; non-colliding with real ids — see
                    // `SpanId::synthetic`). The bar is a leaf: no real span
                    // names it as a parent, so cross-query id stability is
                    // not required for ancestry correctness.
                    let synthetic_id = SpanId::synthetic(sequence as u64);
                    bars.push(FlameBar {
                        name: record.name.clone(),
                        id: synthetic_id,
                        parent: Some(parent),
                        // An event is an instantaneous marker — no SpanExit,
                        // so no duration. `FlameBar.duration_ns` is already
                        // `Option`; a `signal::set` bar is legitimately
                        // `None` (the renderer draws it as a minimum-width
                        // tick — P4.4.1's `duration_ns.unwrap_or(0)` →
                        // degenerate-width marker at the correct depth).
                        duration_ns: None,
                        start_wall_time_ns: record.wall_time_ns,
                    });
                }
                TraceKind::SpanExit => continue,
            }
        }
        bars
    }
}

// ─── Pane 2 — Signal Graph ─────────────────────────────────────────────

/// One write to a specific signal — the unit of [`SignalGraph::writes`].
#[derive(Debug, Clone)]
pub struct SignalWrite {
    /// `signal_id` field value from the `signal::set` event.
    pub signal_id: u64,
    /// Wall-time at write.
    pub wall_time_ns: u64,
    /// Parent span on the write thread, if any.
    pub parent: Option<SpanId>,
    /// The pre-write value (the `prev` Debug payload), when
    /// captured. `None` for non-`Debug` / `update()` writes (no value emitted).
    pub prev: Option<String>,
    /// The post-write value (the `new` Debug payload), when
    /// captured. `None` for non-`Debug` / `update()` writes (no value emitted).
    pub new: Option<String>,
    /// `file` field: the **application call-site** that wrote the
    /// signal, captured via `#[track_caller]` + `Location::caller()` on
    /// `Signal::set` — the SAME source the Signal Backtrace pane shows
    /// (e.g. `scroll.rs`). `None` for writes whose record carries no `file`.
    pub file: Option<String>,
    /// `line` field: the call-site line, paired with [`Self::file`].
    pub line: Option<u64>,
}

/// One node of the Signal Graph: a distinct signal that
/// appears as a `signal::set` write in the ring window.
#[derive(Debug, Clone)]
pub struct SignalGraphNode {
    /// The `signal` id (the `signal::set` `signal` field).
    pub signal_id: u64,
    /// Number of writes to this signal in the ring window.
    pub write_count: usize,
    /// Most-recent post-write value (the `new` Debug payload), when captured.
    /// Read from the same `prev`/`new` payload; `None` for non-`Debug`/`update()`
    /// writes that emit no value payload.
    pub most_recent_value: Option<String>,
    /// The source `file` of this signal's MOST-RECENT write (the
    /// `#[track_caller]` application call-site, e.g. `scroll.rs`), so the node
    /// label can lead with a human-meaningful `file:line` identity instead of a
    /// raw numeric id. `None` when the most-recent write carried no `file`.
    pub source_file: Option<String>,
    /// The source `line` paired with [`Self::source_file`].
    pub source_line: Option<u64>,
}

/// One directed edge `from → to`: signal `to`'s write fired
/// inside the span that signal `from`'s write fired in (a write-caused-by-write
/// cascade). Aggregated/deduped per directed pair across the ring window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalGraphEdge {
    /// The CAUSE signal (whose write's span contains the effect write).
    pub from_signal_id: u64,
    /// The EFFECT signal (whose write parent-chains through the cause's emitter span).
    pub to_signal_id: u64,
}

/// First-appearance cap on the node set for a 10k ring
/// (first-appearance-truncated).
pub(super) const MAX_NODES: usize = 64;

/// First-appearance cap on the derived edge set
/// (first-appearance-truncated).
pub(super) const MAX_EDGES: usize = 256;

/// Internal depth cap for the within-step edge parent-walk,
/// mirroring `attributions`'s cycle-guarded/depth-bounded walk.
const EDGE_WALK_MAX_DEPTH: usize = 200;

/// Query the ring for every `signal::set` event grouped by signal id.
#[derive(Debug, Clone, Copy, Default)]
pub struct SignalGraph;

impl SignalGraph {
    /// All `signal::set` writes in the ring, oldest first.
    #[must_use]
    pub fn writes(&self, sub: &DevToolsSubscriber) -> Vec<SignalWrite> {
        sub.records()
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
            .filter_map(|r| {
                // P4.4.5 / F9: read the §15.3:5921 contract key `signal`
                // (reconciled from the drifted `signal_id`).
                let sid = r.fields.iter().find_map(|(k, v)| {
                    if k == "signal" {
                        if let OwnedFieldValue::U64(n) = v {
                            return Some(*n);
                        }
                    }
                    None
                })?;
                Some(SignalWrite {
                    signal_id: sid,
                    wall_time_ns: r.wall_time_ns,
                    parent: r.parent,
                    // P4.7.SG-1: surface the §15.3 `prev`/`new` Debug payload
                    // the `Signal<T: Debug>::set` path already emits, via the
                    // proven in-module read (the same `field_debug_str` the
                    // sibling Signal Backtrace pane uses). `None` for
                    // non-`Debug` / `update()` writes (no value emitted).
                    prev: field_debug_str(r, "prev"),
                    new: field_debug_str(r, "new"),
                    // Card B — the §15.3 caller-site `file`/`line` (the SAME
                    // `#[track_caller]` attribution the Signal Backtrace pane
                    // renders), so the Signal Graph node label can lead with a
                    // human-meaningful source location instead of a raw id.
                    file: field_str(r, "file"),
                    line: field_u64(r, "line"),
                })
            })
            .collect()
    }

    /// The node set of the Signal Graph: one
    /// [`SignalGraphNode`] per DISTINCT signal that appears as a write in the
    /// ring window.
    ///
    /// Built by grouping [`Self::writes`] (oldest-first FIFO) by `signal_id`:
    /// `write_count` is the group size; `most_recent_value` is the
    /// highest-`wall_time_ns` write's `new` Debug value (SG-1's field; `None`
    /// when genuinely absent). Order is **first-appearance order in the ring**
    /// — stable for the layout + golden; NOT id-sorted. First-appearance
    /// truncated at `MAX_NODES` for a 10k ring.
    #[must_use]
    pub fn nodes(&self, sub: &DevToolsSubscriber) -> Vec<SignalGraphNode> {
        self.nodes_matching(sub, |_| true)
    }
    pub(super) fn nodes_matching(
        &self,
        sub: &DevToolsSubscriber,
        admitted: impl Fn(u64) -> bool,
    ) -> Vec<SignalGraphNode> {
        let writes: Vec<_> = self
            .writes(sub)
            .into_iter()
            .filter(|write| admitted(write.signal_id))
            .collect();
        // First-appearance order of distinct signal ids (NOT id-sorted).
        let mut order: Vec<u64> = Vec::new();
        for w in &writes {
            if !order.contains(&w.signal_id) {
                order.push(w.signal_id);
            }
        }
        order
            .into_iter()
            .take(MAX_NODES)
            .map(|sid| {
                // The group's writes, in FIFO (oldest-first) order.
                let group: Vec<&SignalWrite> =
                    writes.iter().filter(|w| w.signal_id == sid).collect();
                let write_count = group.len();
                // The most-recent write (highest wall_time_ns) — its `new` value
                // AND (Card B) its caller-site `file`/`line`, so the node label
                // leads with the source location of the latest write.
                let most_recent = group.iter().max_by_key(|w| w.wall_time_ns);
                let most_recent_value = most_recent.and_then(|w| w.new.clone());
                let source_file = most_recent.and_then(|w| w.file.clone());
                let source_line = most_recent.and_then(|w| w.line);
                SignalGraphNode {
                    signal_id: sid,
                    write_count,
                    most_recent_value,
                    source_file,
                    source_line,
                }
            })
            .collect()
    }

    /// The directed edge set of the Signal Graph. A directed
    /// edge `A → B` exists when signal `B`'s `signal::set` event's within-step
    /// `parent` chain passes THROUGH a span that emitted a `signal::set` for
    /// signal `A` (`A ≠ B`) — the write-caused-by-write cascade the parent
    /// chain encodes.
    ///
    /// REUSES the `attributions` derivation primitives: `signal_emitters`
    /// (`(emit-parent-span, signal_id)` in ring/emit order) + `parents_of`
    /// (`SpanEnter` parent map) + the cycle-guarded, depth-capped within-step
    /// chain walk.
    ///
    /// # Shared-emitter-span tiebreak (Council #1 R-EDGE-DIRECTION)
    ///
    /// `signal::set` is an EVENT, not a span — it opens no span and is emitted
    /// with the currently-open span as its `parent`. So two writes fired in the
    /// SAME handler (e.g. `set A` then `set B` inside one `event::dispatch`
    /// span S) BOTH carry `parent == S`, i.e. `signal_emitters = [(S, A),
    /// (S, B)]`. A naive "B's chain reaches a span that emitted A ⇒ A→B" rule
    /// is SYMMETRIC under a shared emitter span (B's chain reaches S and A's
    /// chain also reaches S → it would yield BOTH A→B and B→A). The tiebreak:
    /// when the cause `A` and effect `B` share that emitter span, emit the edge
    /// ONLY from the EARLIER-emitted write to the LATER, using ring/emit order
    /// (`sub.records()` is emit-ordered, so the first occurrence of A's
    /// `signal::set` vs B's directly encodes who fired first). Self-edges
    /// (`A → A`) are EXCLUDED. Dedup is on the DIRECTED `(from, to)` pair —
    /// `A→B` and `B→A` are DISTINCT keys (the dedup must not collapse the
    /// reverse). First-appearance truncated at `MAX_EDGES`.
    #[must_use]
    pub fn edges(&self, sub: &DevToolsSubscriber) -> Vec<SignalGraphEdge> {
        // `SpanEnter` parent map (mirrors `attributions` panes.rs:678-682).
        let parents_of: std::collections::HashMap<SpanId, Option<SpanId>> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.parent)))
            .collect();

        // `signal_emitters` in ring/emit order — verbatim the `attributions`
        // pattern (panes.rs:693-710). Each `signal::set` event pushes
        // `(record.parent, signal_id)`; the push order IS ring/emit order.
        // Skips the `parent == None` writes (no emitter span to chain through),
        // exactly like `attributions`.
        let mut signal_emitters: Vec<(SpanId, u64)> = Vec::new();
        for r in sub.records() {
            if r.kind == TraceKind::Event && r.name == "signal::set" {
                let Some(parent) = r.parent else { continue };
                // P4.4.5 / F9: read the §15.3:5921 contract key `signal`.
                let sid = r.fields.iter().find_map(|(k, v)| {
                    if k == "signal" {
                        if let OwnedFieldValue::U64(n) = v {
                            return Some(*n);
                        }
                    }
                    None
                });
                if let Some(sid) = sid {
                    signal_emitters.push((parent, sid));
                }
            }
        }

        // RING/EMIT-ORDER TIEBREAK discriminator: the index of the FIRST
        // occurrence of each signal's `signal::set` in emit order. The earlier
        // first-occurrence == emitted first. Used ONLY for the shared-emitter
        // case (see below).
        let mut first_emit_index: std::collections::HashMap<u64, usize> =
            std::collections::HashMap::new();
        for (idx, (_parent, sid)) in signal_emitters.iter().enumerate() {
            first_emit_index.entry(*sid).or_insert(idx);
        }

        // Derive directed edges. For each emitter B = (pB, sb), walk B's
        // within-step parent chain over `parents_of` — iterative,
        // cycle-guarded (`seen.insert`), depth-capped — exactly like
        // `attributions`'s within-step walks. For every span `s` on B's chain,
        // for every signal A that emitted at `s` (A ≠ B), emit `A → B` subject
        // to the shared-emitter-span tiebreak.
        let mut out: Vec<SignalGraphEdge> = Vec::new();
        let mut seen_pairs: std::collections::HashSet<(u64, u64)> =
            std::collections::HashSet::new();

        for (pb, sb) in &signal_emitters {
            let mut cur = Some(*pb);
            let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
            let mut depth = 0usize;
            while let Some(id) = cur {
                if !seen.insert(id) {
                    break; // cycle defense
                }
                if depth >= EDGE_WALK_MAX_DEPTH {
                    break;
                }
                depth += 1;
                // Every signal A that emitted AT this span `s == id`.
                for (emit_span, sa) in &signal_emitters {
                    if *emit_span != id {
                        continue;
                    }
                    let (a, b) = (*sa, *sb);
                    if a == b {
                        continue; // self-edge excluded
                    }
                    // SHARED-EMITTER-SPAN TIEBREAK (Step 2.3): when the cause A
                    // and effect B emitted at the SAME span (A's emitter span
                    // == B's emitter span == this span on the chain, which for
                    // the shared case is `pb` itself, the chain's first hop),
                    // only direct earlier-emitted → later (ring/emit order).
                    // For the NON-shared case (A emitted at a strict ANCESTOR
                    // span of B's emitter), this guard is satisfied vacuously —
                    // A genuinely surrounds B, so the direction is unambiguous
                    // and the tiebreak does not apply.
                    if *emit_span == *pb {
                        // A and B share B's own emitter span → tiebreak applies.
                        let a_first = first_emit_index.get(&a).copied().unwrap_or(usize::MAX);
                        let b_first = first_emit_index.get(&b).copied().unwrap_or(usize::MAX);
                        if a_first >= b_first {
                            // A was NOT emitted strictly before B → suppress
                            // this direction (the reverse direction is emitted
                            // when B/A roles swap on B's own walk pass).
                            continue;
                        }
                    }
                    let key = (a, b);
                    if seen_pairs.insert(key) {
                        if out.len() >= MAX_EDGES {
                            break;
                        }
                        out.push(SignalGraphEdge {
                            from_signal_id: a,
                            to_signal_id: b,
                        });
                    }
                }
                if out.len() >= MAX_EDGES {
                    break;
                }
                cur = parents_of.get(&id).copied().flatten();
            }
            if out.len() >= MAX_EDGES {
                break;
            }
        }

        out
    }
}

// ─── Pane 3 — Event Log ────────────────────────────────────────────────

/// Chronological event list — the user-meaningful APP `Trace::Event` records in
/// the ring, in ring order (oldest-first).
///
/// # Data source — `UserEventsOnly`, the ORIGIN-window complement
///
/// The Event Log surfaces the events the INSPECTED app(s) produced and EXCLUDES
/// the DevTools window's own self-records. It keys on each record's EMITTING
/// window ([`origin_window`](openapp_trace::TraceRecord::origin_window), stamped
/// at capture time by the widget runtime's
/// [`TraceOriginScope`](openapp_trace::TraceOriginScope)) rather than the trace
/// name: an `Event` is admitted iff its origin is a real, non-DevTools window.
/// This is N-window-general — it admits EVERY inspected window's events, not one
/// hard-coded MAIN — and it replaces the earlier framework-namespace denylist
/// (which rotted as new instrumentation names were added and could not tell an
/// inspected window's `signal::set` from the DevTools window's own).
///
/// Querying the naive `EventKindsOnly` instead mirrors the DevTools window's OWN
/// draw ops (one `widget::paint` companion per widget per frame) plus the
/// inspected app's, so the log floods to the ring cap within a few frames and the
/// handful of real app events drown (the "EventLog can't scroll" defect — it was
/// content-flood, not scroll mechanics).
#[derive(Debug, Clone, Copy, Default)]
pub struct EventLog;

impl EventLog {
    /// Materialize the user-events view in ring order (oldest-first) — the
    /// `UserEventsOnly` ORIGIN-window complement of `devtools_window`.
    ///
    /// `devtools_window` is the raw id (`window.raw().get()`) of the DevTools
    /// window — typically
    /// [`devtools_opened_window_id`](crate::inner::window::devtools_opened_window_id)`().map(|w| w.raw().get()).unwrap_or(0)`.
    /// Passing `0` (no DevTools window open yet) admits every attributed Event,
    /// since `0` is never a real window id.
    #[must_use]
    pub fn entries<'a>(
        &self,
        sub: &'a DevToolsSubscriber,
        devtools_window: u64,
    ) -> Vec<&'a TraceRecord> {
        sub.query(TraceFilter::UserEventsOnly { devtools_window })
            .collect()
    }
}

// ─── Pane 4 — FPS Pane ─────────────────────────────────────────────────

/// One frame's duration — the unit of [`FpsPane::frame_durations`].
#[derive(Debug, Clone, Copy)]
pub struct FrameDuration {
    /// Wall-time at span exit (the end of the frame).
    pub end_wall_time_ns: u64,
    /// Frame duration in nanoseconds.
    pub duration_ns: u64,
}

/// Query the ring for the last `N` frame durations. Pairs with
/// [`crate::overlays::FpsOverlay`]'s 60-bar histogram shape.
#[derive(Debug, Clone, Copy)]
pub struct FpsPane {
    /// Number of trailing frames to include. Default 60.
    pub history_len: usize,
}

impl Default for FpsPane {
    fn default() -> Self {
        Self { history_len: 60 }
    }
}

impl FpsPane {
    /// Collect the last `history_len` frame durations from `SpanExit`
    /// records whose corresponding `SpanEnter` had name = "frame".
    #[must_use]
    pub fn frame_durations(&self, sub: &DevToolsSubscriber) -> Vec<FrameDuration> {
        self.frame_durations_for(sub, 0)
    }

    /// Origin-filtered variant of [`Self::frame_durations`]
    /// (cross-window isolation — the [`FrameFlameGraph::collect_for`]
    /// convention: `origin == 0` admits every frame; a non-zero origin
    /// admits only THAT window's frames, so a multi-window app's FPS
    /// numbers are not computed over two windows' interleaved streams).
    #[must_use]
    pub fn frame_durations_for(&self, sub: &DevToolsSubscriber, origin: u64) -> Vec<FrameDuration> {
        // Build set of frame-span ids.
        let frame_ids: std::collections::HashSet<SpanId> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "frame")
            .filter(|r| {
                origin == 0 || r.origin_window.raw() == 0 || r.origin_window.raw() == origin
            })
            .filter_map(|r| r.id)
            .collect();
        let mut durs: Vec<FrameDuration> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanExit)
            .filter_map(|r| {
                let id = r.id?;
                if !frame_ids.contains(&id) {
                    return None;
                }
                let duration_ns = r.duration_ns?;
                Some(FrameDuration {
                    end_wall_time_ns: r.wall_time_ns,
                    duration_ns,
                })
            })
            .collect();
        let start = durs.len().saturating_sub(self.history_len);
        durs.drain(..start);
        durs
    }
}

// ─── Pane 5 — Hit-Test Pane ────────────────────────────────────────────

/// One pointer event + its dispatch path. Used by both [`HitTestPane`]
/// and the audit-DT-1 promoted [`HitTestReplay`] pane.
#[derive(Debug, Clone)]
pub struct PointerDispatch {
    /// Wall-time of the `event::dispatch` event.
    pub wall_time_ns: u64,
    /// Event-kind field value (e.g. `"mouse_down"`).
    pub kind: Option<String>,
    /// Parent span id, if any.
    pub parent: Option<SpanId>,
    /// Span ids whose `widget::handle` SpanEnter records reach this
    /// dispatch as a descendant. Order is outer-to-inner.
    pub propagation_path: Vec<SpanId>,
    /// Span id of the `widget::handle` that returned `Handled`,
    /// when observable from `handled_by` field on a child event.
    pub handled_by: Option<SpanId>,
    /// Cross-window isolation — the ORIGIN window of the seed
    /// `event::dispatch` record (`TraceRecord::origin_window`; `0` =
    /// unattributed pre-origin-scope record). The per-window HitTest
    /// overlay filters on it so window A's dispatches are never
    /// resolved against window B's bounds sidecar (per-arena
    /// `WidgetId`s collide across windows).
    pub origin_window: u64,
    /// The pointer's window-local click coordinate, materialized from the
    /// `event::dispatch` span's additive `pos_x` / `pos_y` f64 fields.
    /// `Some` for pointer dispatches (the "where was the
    /// click"); `None` for non-pointer dispatches that carry no position,
    /// or for legacy records emitted before the producer carried the
    /// coordinate. This is the field the Hit-Test Replay pane renders.
    pub click_point: Option<Point>,
}

/// Last 50 pointer events + their dispatch path.
#[derive(Debug, Clone, Copy)]
pub struct HitTestPane {
    /// Number of trailing pointer events to include. Default 50.
    pub history_len: usize,
}

impl Default for HitTestPane {
    fn default() -> Self {
        Self { history_len: 50 }
    }
}

impl HitTestPane {
    /// Materialize the last [`Self::history_len`] pointer dispatch
    /// records.
    #[must_use]
    pub fn dispatches(&self, sub: &DevToolsSubscriber) -> Vec<PointerDispatch> {
        self.dispatches_shown(sub, true)
    }

    /// [`Self::dispatches`] over the subscriber's kept activity (a
    /// click outlives the ring), leaving pointer motion out unless `motion`
    /// (the Event Log's motion setting) before the trailing
    /// [`Self::history_len`] are taken.
    pub(crate) fn dispatches_shown(
        &self,
        sub: &DevToolsSubscriber,
        motion: bool,
    ) -> Vec<PointerDispatch> {
        // Parent lookups for SpanEnter records.
        let parents_of: std::collections::HashMap<SpanId, Option<SpanId>> = sub
            .inspection_records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.parent)))
            .collect();
        let name_of: std::collections::HashMap<SpanId, String> = sub
            .inspection_records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.name.clone())))
            .collect();

        // **P4.4.6 / §2.D Blocker-2 — `event::dispatch` is a `span_enter!`
        // SPAN in production (`dispatch.rs:139`, `TraceKind::SpanEnter`),
        // NOT an `event!`.** The pre-card filter accepted only
        // `TraceKind::Event`, so against real production records the query
        // matched ZERO dispatches (verified: a Seam-A `MouseDown` drive
        // yields `event::dispatch` as a SpanEnter and the old filter
        // returned an empty Vec). The synthesized-record tests
        // (`p4_16_hit_test_replay_path.rs`, `p4_26d_hit_test_cross_query_consistency.rs`)
        // hand-built `Trace::Event { name: "event::dispatch", .. }` records
        // — the Event kind the old filter expected — and so masked the bug.
        //
        // Fix: make the seed filter **kind-agnostic on the name** (accept
        // BOTH `SpanEnter` and `Event`). This lights up production
        // (SpanEnter) WITHOUT breaking the synthesized query-unit tests
        // (Event), per the card's Step-1 "(or makes it kind-agnostic on the
        // name)". The two topologies differ — see the propagation-path walk
        // below — so each is handled by branching on whether the seed
        // record is a SpanEnter (`r.id.is_some()`).
        let seeds: Vec<&TraceRecord> = sub
            .inspection_records()
            .filter(|r| {
                (r.kind == TraceKind::SpanEnter || r.kind == TraceKind::Event)
                    && r.name == "event::dispatch"
            })
            .filter(|r| {
                // Restrict to pointer-kind events; the `kind` field is
                // a Str/Debug capture per ARCH §15.5.4. Accept any
                // event whose `kind` contains "Pointer" / "Mouse" /
                // "Click" — covers the canonical pointer family.
                r.fields.iter().any(|(k, v)| {
                    if k != "kind" {
                        return false;
                    }
                    match v {
                        OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s) => {
                            s.contains("pointer") || s.contains("mouse") || s.contains("click")
                        }
                        _ => false,
                    }
                })
            })
            .filter(|r| motion || !is_motion_pointer_kind(r))
            .collect();
        // Only the trailing `history_len` are resolved (their paths walk
        // every kept span).
        let first = seeds.len().saturating_sub(self.history_len);
        seeds[first..]
            .iter()
            .copied()
            .map(|r| {
                let kind = r.fields.iter().find_map(|(k, v)| {
                    if k != "kind" {
                        return None;
                    }
                    match v {
                        OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s) => Some(s.clone()),
                        _ => None,
                    }
                });
                // Build the propagation path — the `widget::handle` spans
                // causally tied to this dispatch, ordered outer→inner.
                //
                // **P4.4.6 — two topologies, branched on the seed kind:**
                //
                // - **Production (SpanEnter, `r.id.is_some()`):** the
                //   `event::dispatch` SPAN is the PARENT of the
                //   `widget::handle` spans (handle opens inside the
                //   `event::dispatch::{capture,target,bubble}` sub-span,
                //   which opens inside `event::dispatch` —
                //   `dispatch.rs:139,150,164,176,287`). Verified topology:
                //   `frame → event::dispatch → event::dispatch::target →
                //   widget::handle`. So the path is the set of
                //   `widget::handle` SpanEnters that are DESCENDANTS of the
                //   dispatch span id (their `parent` chain reaches it),
                //   ordered by depth (outer→inner = shallower→deeper).
                //
                // - **Synthesized query-unit (Event, `r.id.is_none()`):**
                //   the `p4_16` / `p4_26d` tests build the INVERSE shape —
                //   `widget::handle` spans are ANCESTORS of an
                //   `event::dispatch` Event (`Event.parent = innermost
                //   handle`). For those, walk UP the Event's `parent`
                //   chain collecting `widget::handle`s, then reverse
                //   (outer→inner). This preserves the byte-identical
                //   results the AC-9 cross-query consistency tests pin.
                // §15.3 (audit 15B-2) — the winning `widget::handle` span id
                // read from the production `event::dispatch.handled_by`
                // companion Event scoped to THIS dispatch. Resolved in the
                // production branch below (the companion's parentage is
                // checked against the dispatch SpanId); stays `None` for
                // synthesized records (which emit no companion) and for
                // unhandled dispatches (no companion is emitted).
                let mut handled_by_from_companion: Option<SpanId> = None;
                // Resolve a `handled_by` u64 (a `SpanId::as_u64()` value) to
                // the matching `SpanEnter`'s `SpanId` by ring lookup — the
                // `SpanId` constructor is private, so we re-find the record.
                let resolve_span = |n: u64| -> Option<SpanId> {
                    sub.inspection_records()
                        .filter(|rec| rec.kind == TraceKind::SpanEnter)
                        .find(|rec| rec.id.map(|sid| sid.as_u64() == n).unwrap_or(false))
                        .and_then(|rec| rec.id)
                };
                let mut path: Vec<SpanId> = Vec::new();
                if let Some(dispatch_id) = r.id {
                    // Production SpanEnter topology — collect descendants.
                    // `reaches` walks a candidate's parent chain to see if
                    // it terminates at the dispatch span, recording the
                    // hop count so we can order outer→inner by depth.
                    let depth_to_dispatch = |start: SpanId| -> Option<usize> {
                        let mut cur = Some(start);
                        let mut hops = 0usize;
                        while let Some(id) = cur {
                            if id == dispatch_id {
                                return Some(hops);
                            }
                            if hops > 256 {
                                break;
                            }
                            hops += 1;
                            cur = parents_of.get(&id).copied().flatten();
                        }
                        None
                    };
                    let mut handles: Vec<(usize, SpanId)> = name_of
                        .iter()
                        .filter(|(_, n)| n.as_str() == "widget::handle")
                        .filter_map(|(id, _)| depth_to_dispatch(*id).map(|d| (d, *id)))
                        .collect();
                    // Order outer→inner: a SHALLOWER hop-count from the
                    // dispatch root is the OUTER (capture-phase root)
                    // handle, a DEEPER hop-count is the INNER (target)
                    // handle — so sort ASCENDING by hop-count to walk
                    // outer→inner = shallower→deeper, matching the
                    // synthesized Event branch below (up-walk + reverse)
                    // and §15.5's "parent chain of `widget::handle` spans
                    // outer→inner". Tie-break on the span id for
                    // determinism among same-depth siblings.
                    handles.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.as_u64().cmp(&b.1.as_u64())));
                    path = handles.into_iter().map(|(_, id)| id).collect();

                    // §15.3 (audit 15B-2) — production `handled_by`: the
                    // `event::dispatch.handled_by` companion Event is emitted
                    // in this dispatch's PARENT scope, so its parent chain
                    // reaches `dispatch_id` (reuse `depth_to_dispatch`). Read
                    // its `handled_by` u64 field and resolve it to the winning
                    // span. Scoping to records that actually reach THIS
                    // dispatch is load-bearing: a sibling dispatch's companion
                    // (or a synthesized record with no companion) never leaks
                    // in, so unhandled dispatches stay `None`.
                    handled_by_from_companion = sub
                        .inspection_records()
                        .filter(|rec| {
                            rec.kind == TraceKind::Event && rec.name == "event::dispatch.handled_by"
                        })
                        .filter(|rec| rec.parent.and_then(depth_to_dispatch).is_some())
                        .find_map(|rec| {
                            rec.fields.iter().find_map(|(k, v)| match v {
                                OwnedFieldValue::U64(n) if k == "handled_by" => Some(*n),
                                _ => None,
                            })
                        })
                        .and_then(&resolve_span);
                } else {
                    // Synthesized Event topology — walk parent chain up,
                    // collecting widget::handle ancestors, then reverse
                    // (outer→inner is the reverse of the natural chain).
                    let mut cur = r.parent;
                    while let Some(id) = cur {
                        if name_of
                            .get(&id)
                            .map(|n| n == "widget::handle")
                            .unwrap_or(false)
                        {
                            path.push(id);
                        }
                        cur = parents_of.get(&id).copied().flatten();
                    }
                    path.reverse();
                }
                // Precedence: prefer the production companion (audit 15B-2);
                // fall back to a `handled_by` field carried DIRECTLY on the
                // record — the synthesized-topology query-unit tests
                // (`p4_16` / `p4_26d`) hand-build `event::dispatch` as an
                // Event and MAY put `handled_by` on its own fields. Reading
                // both keeps those green while lighting up production. A
                // synthesized record with neither stays `None`.
                let handled_by = handled_by_from_companion.or_else(|| {
                    r.fields.iter().find_map(|(k, v)| {
                        if k != "handled_by" {
                            return None;
                        }
                        match v {
                            // The handled_by field carries a span's
                            // `SpanId::as_u64()` value; we look up the matching
                            // SpanEnter record by id rather than reconstructing
                            // a SpanId (the constructor is private).
                            OwnedFieldValue::U64(n) => resolve_span(*n),
                            _ => None,
                        }
                    })
                });
                // P4.7.2 — materialize the click coordinate from the
                // §15.3-additive `pos_x` / `pos_y` f64 fields the
                // `event::dispatch` producer carries for pointer events
                // (`dispatch.rs` `ui_event_pos`). Both must be present and
                // `F64` to form a `Point`; a non-pointer dispatch (no
                // position) or a legacy pre-card record leaves either
                // absent → `None`. Same `fields.iter().find_map` shape as
                // the `kind` read above.
                let pos_x = r.fields.iter().find_map(|(k, v)| match v {
                    OwnedFieldValue::F64(n) if k == "pos_x" => Some(*n),
                    _ => None,
                });
                let pos_y = r.fields.iter().find_map(|(k, v)| match v {
                    OwnedFieldValue::F64(n) if k == "pos_y" => Some(*n),
                    _ => None,
                });
                let click_point = match (pos_x, pos_y) {
                    (Some(x), Some(y)) => Some(Point::new(x as f32, y as f32)),
                    _ => None,
                };
                PointerDispatch {
                    wall_time_ns: r.wall_time_ns,
                    kind,
                    parent: r.parent,
                    propagation_path: path,
                    handled_by,
                    click_point,
                    origin_window: r.origin_window.raw(),
                }
            })
            .collect()
    }
}

/// A pointer dispatch that only moved the pointer (its `kind`
/// field: `MouseMove`, `MouseEnter`, `MouseLeave`).
fn is_motion_pointer_kind(r: &TraceRecord) -> bool {
    r.fields.iter().any(|(k, v)| {
        k == "kind"
            && matches!(v, OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s)
                if matches!(s.as_str(), "mouse_move" | "mouse_enter" | "mouse_leave"))
    })
}

// ─── Audit pane 6 — Dirty Diff (PLAN §8.5 #54) ─────────────────────────

/// One paint/layout span attributed to a `signal::set` ancestor.
#[derive(Debug, Clone)]
pub struct DirtyAttribution {
    /// Span name (e.g. `"widget::paint"`).
    pub name: String,
    /// Span id.
    pub id: SpanId,
    /// The `signal::set` ancestor event's `signal_id`.
    pub triggering_signal_id: u64,
}

/// Per-frame attribution of `widget::paint` / `layout::commit` spans
/// to their triggering `signal::set` event. Two pivot views — by
/// widget (default) and by signal — built atop [`Self::attributions`].
#[derive(Debug, Clone, Copy, Default)]
pub struct DirtyDiff;

/// The cascade-root span kinds the Repaint-Chain correlation
/// recognizes: the spans that START a reactive repaint cascade. A
/// `signal::set` whose REAL within-step parent chain (Edge B,
/// `current_parent()` ancestry) reaches one of these is a *cascade dirty
/// source* — it dirtied subscribers, and the repaint it caused is a
/// temporally-ordered SIBLING of the cascade under `frame` (never an
/// ancestor of the `widget::paint`), so it can only be correlated to the
/// paint, never reached by a literal parent walk from the paint.
///
/// `event::dispatch` (step-1 input drain) and `effect::run` (step-4 flush)
/// are the two genuine cascade ROOTS; `derived::recompute` is the middle
/// hop (a memo recompute on the way to an `effect::run`) — it is included
/// so a write that fired *inside* a derived recompute (whose own parent is
/// an `effect::run`/`event::dispatch`, or which is itself the within-step
/// root in a synthetic fixture) is still recognized as cascade-sourced.
const CASCADE_ROOT_KINDS: [&str; 3] = ["event::dispatch", "effect::run", "derived::recompute"];

/// True iff `name` is a cascade-root span kind (see
/// [`CASCADE_ROOT_KINDS`]).
#[inline]
fn is_cascade_root_kind(name: &str) -> bool {
    CASCADE_ROOT_KINDS.contains(&name)
}

impl DirtyDiff {
    /// Collect every `widget::paint` / `layout::commit` span attributed to
    /// the `signal::set`(s) that dirtied it — the dirty-attribution
    /// edge (Edge A), the same edge the Dirty Diff pane renders. Returns
    /// one [`DirtyAttribution`] per distinct (paint/layout span, triggering
    /// signal) pair.
    ///
    /// # Two reconstruction paths
    ///
    /// 1. **Literal-ancestry**: a `signal::set` emitted by a
    ///    span that is in the paint/layout span's own parent chain (the
    ///    write fired *during* the paint/layout, e.g. the degenerate
    ///    self-flag case). The signal is an ancestor of
    ///    the paint.
    /// 2. **Cross-step correlation** (the honest model): a
    ///    `signal::set` whose REAL within-step parent chain reaches a
    ///    cascade-root kind (`event::dispatch` / `effect::run` /
    ///    `derived::recompute` — see `CASCADE_ROOT_KINDS`). On a
    ///    production frame the cascade root and the repaint it causes are
    ///    temporally-ordered SIBLINGS under `frame` (the cascade fully
    ///    exits in step 1/4 before `paint::pass` opens in step 8), so the
    ///    dirtying write is NOT in the paint's parent chain and a literal
    ///    walk can never find it. Such a write is correlated to every
    ///    `widget::paint` / `layout::commit` in the ring — the runtime
    ///    defers the repaint, and the signal→subscriber edge that would pin
    ///    the exact widget is not carried in the trace ring (only the span
    ///    topology is), so the honest reconstruction attributes the cascade
    ///    write to the repaints it could have caused. This is what bridges
    ///    the sibling topology the Repaint Chain reconstructs (Edge A).
    ///
    /// (Path 2 cannot over-count relative to path 1: a (paint, signal) pair
    /// produced by both is emitted once — the result is deduplicated.)
    #[must_use]
    pub fn attributions(&self, sub: &DevToolsSubscriber) -> Vec<DirtyAttribution> {
        let parents_of: std::collections::HashMap<SpanId, Option<SpanId>> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.parent)))
            .collect();
        // Span id -> name, for the within-step cascade-root walk (path 2).
        let name_of: std::collections::HashMap<SpanId, &str> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.name.as_str())))
            .collect();
        // Map: span_id whose body emitted a signal::set -> the signal_id.
        // The `signal::set` event's `parent` is the span containing
        // the `Signal::set` call; we treat that parent (or its
        // ancestors) as the dirty source.
        let mut signal_emitters: Vec<(SpanId, u64)> = Vec::new();
        for r in sub.records() {
            if r.kind == TraceKind::Event && r.name == "signal::set" {
                let Some(parent) = r.parent else { continue };
                // P4.4.5 / F9: read the §15.3:5921 contract key `signal`.
                let sid = r.fields.iter().find_map(|(k, v)| {
                    if k == "signal" {
                        if let OwnedFieldValue::U64(n) = v {
                            return Some(*n);
                        }
                    }
                    None
                });
                if let Some(sid) = sid {
                    signal_emitters.push((parent, sid));
                }
            }
        }

        // P4.7.4 path 2 — the cross-step cascade dirty sources: signal ids
        // whose emitter's within-step parent chain reaches a cascade-root
        // kind. Computed once (ring order, deduplicated) since it does not
        // depend on the paint span being attributed. The within-step walk
        // is iterative + cycle-guarded so a deep Edge-B chain (p4_26d
        // depth-50 pin) cannot overflow.
        let mut cascade_signals: Vec<u64> = Vec::new();
        for (emit_parent, signal_id) in &signal_emitters {
            let mut cur = Some(*emit_parent);
            let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
            let mut reaches_root = false;
            while let Some(id) = cur {
                if !seen.insert(id) {
                    break; // cycle defense
                }
                if name_of.get(&id).copied().map(is_cascade_root_kind) == Some(true) {
                    reaches_root = true;
                    break;
                }
                cur = parents_of.get(&id).copied().flatten();
            }
            if reaches_root && !cascade_signals.contains(signal_id) {
                cascade_signals.push(*signal_id);
            }
        }

        let in_emitter_chain = |sid: SpanId| -> Vec<u64> {
            let mut signals = Vec::new();
            let mut cur = Some(sid);
            let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
            while let Some(id) = cur {
                if !seen.insert(id) {
                    break; // cycle defense
                }
                for (emitter_span, signal_id) in &signal_emitters {
                    if *emitter_span == id {
                        signals.push(*signal_id);
                    }
                }
                cur = parents_of.get(&id).copied().flatten();
            }
            signals
        };

        let mut out = Vec::new();
        for r in sub.records() {
            if r.kind != TraceKind::SpanEnter {
                continue;
            }
            // P4.15.17 — ADR §(g) one-solve-per-root taxonomy. The per-widget
            // `widget::layout` span is RETIRED; its per-node attribution
            // successor is the per-node `layout::commit` span (one per node in
            // the single bounds-commit walk, carrying the node's `widget` id).
            // Each committed node gets its OWN `SpanId`, so collecting them here
            // yields one attribution bar PER NODE (not a single monolithic
            // per-root `layout::solve` bar swallowing the whole layout phase).
            if r.name != "widget::paint" && r.name != "layout::commit" {
                continue;
            }
            let Some(id) = r.id else { continue };
            // Deduplicate (paint span, signal) pairs across both paths so a
            // signal that is BOTH a literal ancestor (path 1) and a cascade
            // dirty source (path 2) is attributed exactly once.
            let mut attributed: Vec<u64> = Vec::new();
            // Path 1 — literal-ancestry (preserves pre-P4.7.4 behavior).
            for signal in in_emitter_chain(id) {
                if !attributed.contains(&signal) {
                    attributed.push(signal);
                }
            }
            // Path 2 — cross-step cascade correlation (the P4.7.4 §15.5
            // honest sibling-topology edge).
            for signal in &cascade_signals {
                if !attributed.contains(signal) {
                    attributed.push(*signal);
                }
            }
            for signal in attributed {
                out.push(DirtyAttribution {
                    name: r.name.clone(),
                    id,
                    triggering_signal_id: signal,
                });
            }
        }
        out
    }

    // ─── P4.27c-2 Sub-B accessor extensions ─────────────────────────
    //
    // The card spec § Sub-deliverable B snippet references
    // `attrs.most_recent_paint_span()` + `attrs.walk_ancestors(span)`
    // as bare-bones API. They did not exist at P4.27c-2 HEAD; per the
    // card's "card-spec drift handling" guidance, the P4.27c-2 maker
    // ships them minimally on `DirtyDiff` (NOT on `DirtyAttribution` —
    // the natural placement since `attributions` returns a `Vec` of
    // attributions and the per-frame walk needs subscriber access for
    // the parent-chain reconstruction). Documented in
    // `docs/build/impl/p4-27c-2-devtools-stateful-panes.md` § "DirtyDiff
    // accessor extensions".

    /// Return the most-recent `widget::paint` SpanId in the ring, or
    /// `None` when no paint span has been observed yet.
    ///
    /// Newest-first scan: walks `sub.records()` in reverse and returns
    /// the first `SpanEnter` whose `name == "widget::paint"`. Used by
    /// [`crate::panes_widget::repaint_chain::RepaintChainPaneWidget`](crate::RepaintChainPaneWidget)
    /// to auto-select a default target when no span is pinned.
    #[must_use]
    pub fn most_recent_paint_span(&self, sub: &DevToolsSubscriber) -> Option<SpanId> {
        // The ring's `records()` iterator yields oldest-first; we want
        // the newest paint span, so collect and reverse-scan.
        let recs: Vec<&TraceRecord> = sub.records().collect();
        for r in recs.iter().rev() {
            if r.kind == TraceKind::SpanEnter && r.name == "widget::paint" {
                if let Some(id) = r.id {
                    return Some(id);
                }
            }
        }
        None
    }

    /// The most-recent `widget::paint` span that has a
    /// reconstructable cascade (a dirty attribution via [`Self::attributions`]),
    /// or `None` when no attributed paint exists.
    ///
    /// The Repaint Chain pane shares ONE global ring with the inspected app
    /// AND its own DevTools chrome, so the literal most-recent paint
    /// ([`Self::most_recent_paint_span`]) is often the pane's OWN
    /// signal-less chrome paint — which has no cascade to reconstruct. The
    /// flagship view auto-shows the most-recent paint that actually has a
    /// known cause (the "this repaint was caused by …" answer),
    /// falling back to the plain most-recent paint only when none is
    /// attributed (a pure layout-driven session — the honest "no signal
    /// cascade" view).
    ///
    /// Newest-first: the attributed paint span with the LARGEST `wall_time_ns`.
    #[must_use]
    pub fn most_recent_attributed_paint_span(&self, sub: &DevToolsSubscriber) -> Option<SpanId> {
        let attributed: std::collections::HashSet<SpanId> = self
            .attributions(sub)
            .into_iter()
            .filter(|a| a.name == "widget::paint")
            .map(|a| a.id)
            .collect();
        if attributed.is_empty() {
            return None;
        }
        let recs: Vec<&TraceRecord> = sub.records().collect();
        for r in recs.iter().rev() {
            if r.kind == TraceKind::SpanEnter && r.name == "widget::paint" {
                if let Some(id) = r.id {
                    if attributed.contains(&id) {
                        return Some(id);
                    }
                }
            }
        }
        None
    }

    /// Walk the parent chain of `target` outer-to-inner, returning each
    /// ancestor span as a [`ChainAncestor`] row. The chain begins at
    /// `target` itself (index 0) and proceeds through `parent` links
    /// until a `None` parent is reached or a cycle would form.
    ///
    /// Maximum chain depth is bounded internally at 200 to defend
    /// against pathological ring states; the RepaintChain pane caps
    /// rendered rows at 20 (with a "(N more ancestors)" footer).
    #[must_use]
    pub fn walk_ancestors(&self, sub: &DevToolsSubscriber, target: SpanId) -> Vec<ChainAncestor> {
        // Build a one-shot map of span_id -> (name, parent) so the walk
        // is O(N + chain_depth) instead of O(N * chain_depth).
        let lookup: std::collections::HashMap<SpanId, (String, Option<SpanId>)> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, (r.name.clone(), r.parent))))
            .collect();
        // Map signal::set events by their parent span — used to flag
        // ancestor rows that originated a signal write (the canonical
        // "root cause" indicator per ARCH §15.5).
        let signal_at_parent: std::collections::HashMap<SpanId, u64> = sub
            .records()
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
            .filter_map(|r| {
                let parent = r.parent?;
                // P4.4.5 / F9: read the §15.3:5921 contract key `signal`.
                let sid = r.fields.iter().find_map(|(k, v)| {
                    if k == "signal" {
                        if let OwnedFieldValue::U64(n) = v {
                            return Some(*n);
                        }
                    }
                    None
                })?;
                Some((parent, sid))
            })
            .collect();

        let mut out = Vec::new();
        let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
        let mut cur = Some(target);
        // Internal depth cap — defensive; the pane re-caps at 20 for
        // display.
        const MAX_DEPTH: usize = 200;
        while let Some(id) = cur {
            if !seen.insert(id) {
                // Cycle defense — shouldn't happen given ring invariants
                // but guard the walk regardless.
                break;
            }
            if out.len() >= MAX_DEPTH {
                break;
            }
            let (name, parent) = match lookup.get(&id) {
                Some((n, p)) => (n.clone(), *p),
                None => {
                    // Span id present in `target`'s lineage but absent
                    // from `records()` (its SpanEnter has been evicted).
                    // Emit an "<unknown>" row + continue walking.
                    out.push(ChainAncestor {
                        id,
                        name: String::from("<unknown>"),
                        parent: None,
                        signal_id: None,
                    });
                    break;
                }
            };
            let signal_id = signal_at_parent.get(&id).copied();
            out.push(ChainAncestor {
                id,
                name,
                parent,
                signal_id,
            });
            cur = parent;
        }
        out
    }

    /// The `signal::set` writes emitted in the cascade rooted
    /// at `cascade_root` — the "list of `signal::set` events emitted
    /// before the cascade root", surfaced by the Repaint Chain pane's
    /// preceding-writes section (the AC-2 observable, greens C7's
    /// `signal_sets_before` token).
    ///
    /// "In the cascade" = a `signal::set` event whose REAL within-step
    /// parent chain (`current_parent()` ancestry, Edge B) passes THROUGH
    /// `cascade_root` — i.e. the write fired inside the cascade-root span's
    /// sub-tree (directly, or under a nested `effect::run` /
    /// `derived::recompute` on the within-step chain). The walk is
    /// iterative + cycle-guarded so a deep cascade does not overflow.
    ///
    /// Each row carries the `signal` id + the write's `wall_time_ns`, plus
    /// the `prev`/`new` Debug values when that payload is
    /// present (signal id + wall time is the floor when it is not). Rows
    /// are returned in ring (emit) order.
    #[must_use]
    pub fn signal_sets_before_cascade(
        &self,
        sub: &DevToolsSubscriber,
        cascade_root: SpanId,
    ) -> Vec<SignalWriteRow> {
        let parents_of: std::collections::HashMap<SpanId, Option<SpanId>> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.parent)))
            .collect();
        // True iff `start`'s within-step parent chain reaches `cascade_root`.
        let reaches_root = |start: SpanId| -> bool {
            let mut cur = Some(start);
            let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
            while let Some(id) = cur {
                if !seen.insert(id) {
                    break; // cycle defense
                }
                if id == cascade_root {
                    return true;
                }
                cur = parents_of.get(&id).copied().flatten();
            }
            false
        };

        let mut out = Vec::new();
        for r in sub.records() {
            if r.kind != TraceKind::Event || r.name != "signal::set" {
                continue;
            }
            let Some(parent) = r.parent else { continue };
            if !reaches_root(parent) {
                continue;
            }
            if let Some(row) = signal_write_row(r) {
                out.push(row);
            }
        }
        out
    }

    /// The `signal::set` write rows for the given `signal_ids`
    /// (the dirtying signals Edge A resolved), in ring order. Used by the
    /// Repaint Chain pane's preceding-writes section in the DEGENERATE
    /// self-flag case (the dirty write fired DURING the paint, so there is
    /// no separate `event::dispatch`/`effect::run` cascade root — the write
    /// IS the cause). When a real cascade root exists,
    /// [`Self::signal_sets_before_cascade`] is the anchored source instead.
    #[must_use]
    pub fn signal_set_write_rows(
        &self,
        sub: &DevToolsSubscriber,
        signal_ids: &[u64],
    ) -> Vec<SignalWriteRow> {
        let mut out = Vec::new();
        for r in sub.records() {
            if r.kind != TraceKind::Event || r.name != "signal::set" {
                continue;
            }
            let Some(row) = signal_write_row(r) else {
                continue;
            };
            if signal_ids.contains(&row.signal_id) {
                out.push(row);
            }
        }
        out
    }

    /// Reconstruct the Repaint Chain for `target` (a
    /// `widget::paint` span) BY CORRELATION, returning the ordered chain
    /// rows the pane paints + the cascade's preceding `signal::set` writes.
    ///
    /// The cascade root is NOT on `widget::paint`'s parent chain (it is a
    /// temporally-ordered SIBLING under `frame`), so this composes the two
    /// honest edges:
    ///
    ///   - **Edge A** — the dirty-attribution edge ([`Self::attributions`])
    ///     names the `signal::set`(s) that dirtied `target`.
    ///   - **Edge B** — that `signal::set`'s REAL within-step parent chain
    ///     reaches the `event::dispatch` / `effect::run` cascade root.
    ///   - **Middle hop** — the `derived::recompute` memo recompute(s) the
    ///     write triggered in the same `frame`, rendered
    ///     between the `signal::set` and the terminal cascade root.
    ///
    /// Row order (top-down, root LAST): `widget::paint`, `signal::set`(s),
    /// `derived::recompute` middle hop(s), terminal cascade root. The pane
    /// renders these verbatim + records them for the structural
    /// accessors, so the rendered chain IS this reconstruction.
    ///
    /// Gated on `widget-body` (the [`ReconstructedRow`] /
    /// [`ReconstructEdge`] row types live in the `panes_widget` render
    /// surface, compiled only under that feature).
    ///
    /// [`ReconstructedRow`]: crate::inner::panes_widget::repaint_chain::ReconstructedRow
    /// [`ReconstructEdge`]: crate::inner::panes_widget::repaint_chain::ReconstructEdge
    #[cfg(feature = "widget-body")]
    #[must_use]
    pub fn reconstruct_repaint_chain(
        &self,
        sub: &DevToolsSubscriber,
        target: SpanId,
    ) -> (
        Vec<crate::inner::panes_widget::repaint_chain::ReconstructedRow>,
        Vec<SignalWriteRow>,
    ) {
        use crate::inner::panes_widget::repaint_chain::{ReconstructEdge, ReconstructedRow};
        // The cascade-root span kinds (the spans that START a reactive
        // cascade). `derived::recompute` is the MIDDLE hop, surfaced
        // separately; the terminal ROOT is `event::dispatch`/`effect::run`.
        const TERMINAL_KINDS: [&str; 2] = ["event::dispatch", "effect::run"];
        const DERIVED_RECOMPUTE: &str = "derived::recompute";

        // Span id -> (name, parent) for the within-step walks + frame lookup.
        let span_meta: std::collections::HashMap<SpanId, (String, Option<SpanId>)> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, (r.name.clone(), r.parent))))
            .collect();

        let target_name = span_meta
            .get(&target)
            .map(|(n, _)| n.clone())
            .unwrap_or_else(|| "widget::paint".to_string());

        let mut rows: Vec<ReconstructedRow> = vec![ReconstructedRow {
            id: target,
            name: target_name,
            is_cascade_root: false,
            via: ReconstructEdge::Paint,
        }];

        // Edge A — the signals that dirtied this paint (deduplicated).
        let dirtying_signals: Vec<u64> = self
            .attributions(sub)
            .into_iter()
            .filter(|a| a.id == target)
            .map(|a| a.triggering_signal_id)
            .fold(Vec::new(), |mut acc, sid| {
                if !acc.contains(&sid) {
                    acc.push(sid);
                }
                acc
            });

        // For a dirtying signal, the emit-parent span of its newest
        // `signal::set` event (the Edge-B anchor).
        let signal_emit_parent = |signal_id: u64| -> Option<SpanId> {
            sub.records()
                .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
                .filter(|r| {
                    r.fields.iter().any(|(k, v)| {
                        k == "signal" && matches!(v, OwnedFieldValue::U64(n) if *n == signal_id)
                    })
                })
                .filter_map(|r| r.parent)
                .last()
        };

        // Walk `start`'s within-step parent chain; return the FIRST
        // enclosing terminal cascade-root span (Edge B). Iterative +
        // cycle-guarded so a deep chain cannot overflow.
        let within_step_root = |start: SpanId| -> Option<SpanId> {
            let mut cur = Some(start);
            let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
            while let Some(id) = cur {
                if !seen.insert(id) {
                    break;
                }
                let (name, parent) = span_meta.get(&id)?;
                if TERMINAL_KINDS.contains(&name.as_str()) {
                    return Some(id);
                }
                cur = *parent;
            }
            None
        };

        // Enclosing `frame` of a span (the outermost `frame` on its chain).
        let enclosing_frame = |start: SpanId| -> Option<SpanId> {
            let mut cur = Some(start);
            let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
            let mut last_frame = None;
            while let Some(id) = cur {
                if !seen.insert(id) {
                    break;
                }
                let Some((name, parent)) = span_meta.get(&id) else {
                    break;
                };
                if name == "frame" {
                    last_frame = Some(id);
                }
                cur = *parent;
            }
            last_frame
        };

        let mut cascade_root: Option<SpanId> = None;
        for &sig in &dirtying_signals {
            let Some(emit_parent) = signal_emit_parent(sig) else {
                continue;
            };
            rows.push(ReconstructedRow {
                id: emit_parent,
                name: format!("signal::set(signal#{sig})"),
                is_cascade_root: false,
                via: ReconstructEdge::DirtyAttribution,
            });
            if cascade_root.is_none() {
                cascade_root = within_step_root(emit_parent);
            }
        }

        // Middle hop(s) — the `derived::recompute` memo recomputes triggered
        // in the cascade's frame (PLAN §8.5 #40), between the `signal::set`
        // and the terminal cascade root.
        if let Some(frame_id) = cascade_root.and_then(enclosing_frame) {
            let mut derived_hops: Vec<SpanId> = sub
                .records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.name == DERIVED_RECOMPUTE)
                .filter_map(|r| r.id)
                .filter(|id| enclosing_frame(*id) == Some(frame_id))
                .collect();
            derived_hops.dedup();
            for hop in derived_hops {
                rows.push(ReconstructedRow {
                    id: hop,
                    name: DERIVED_RECOMPUTE.to_string(),
                    is_cascade_root: false,
                    via: ReconstructEdge::WithinStepParent,
                });
            }
        }

        // Terminal cascade root (Edge B) — rendered LAST.
        let mut preceding_writes = Vec::new();
        if let Some(root_id) = cascade_root {
            let root_name = span_meta
                .get(&root_id)
                .map(|(n, _)| n.clone())
                .unwrap_or_else(|| "event::dispatch".to_string());
            rows.push(ReconstructedRow {
                id: root_id,
                name: root_name,
                is_cascade_root: true,
                via: ReconstructEdge::WithinStepParent,
            });
            // AC-2 preceding-writes: the within-step set anchored at the root.
            preceding_writes = self.signal_sets_before_cascade(sub, root_id);
        }

        // Degenerate self-flag case (AC-2 / P4.4.6b SC-7): the dirty write
        // fired DURING the paint → no separate cascade root, the write IS
        // the cause. Surface the dirtying signals' writes directly.
        if preceding_writes.is_empty() && !dirtying_signals.is_empty() {
            preceding_writes = self.signal_set_write_rows(sub, &dirtying_signals);
        }

        (rows, preceding_writes)
    }
}

/// Materialize a [`SignalWriteRow`] from a `signal::set`
/// event record (the `signal` id + wall time + optional `prev`/`new`
/// Debug payload), or `None` when the record carries no `signal` key.
fn signal_write_row(r: &TraceRecord) -> Option<SignalWriteRow> {
    // P4.4.5 / F9: read the §15.3:5921 contract key `signal`.
    let signal_id = r.fields.iter().find_map(|(k, v)| {
        if k == "signal" {
            if let OwnedFieldValue::U64(n) = v {
                return Some(*n);
            }
        }
        None
    })?;
    Some(SignalWriteRow {
        signal_id,
        wall_time_ns: r.wall_time_ns,
        prev: field_debug_str(r, "prev"),
        new: field_debug_str(r, "new"),
    })
}

/// Read a field's value as a display string (the
/// `prev`/`new` Debug payload, or a numeric/string fallback), or `None`
/// when the field is absent. Used by [`DirtyDiff::signal_sets_before_cascade`]
/// to surface the preceding-write values when they were captured.
fn field_debug_str(r: &TraceRecord, key: &str) -> Option<String> {
    r.fields.iter().find_map(|(k, v)| {
        if k != key {
            return None;
        }
        Some(match v {
            OwnedFieldValue::Debug(s) => s.clone(),
            OwnedFieldValue::Str(s) => s.clone(),
            OwnedFieldValue::U64(n) => n.to_string(),
            OwnedFieldValue::I64(n) => n.to_string(),
            OwnedFieldValue::F64(n) => n.to_string(),
            OwnedFieldValue::Bool(b) => b.to_string(),
        })
    })
}

/// Read a string field (`OwnedFieldValue::Str`) from a record, or
/// `None` when absent / not a string. Used to surface the `#[track_caller]`
/// `file` field on `signal::set` events (the same read the Signal Backtrace pane
/// does inline) into the Signal Graph node identity.
fn field_str(r: &TraceRecord, key: &str) -> Option<String> {
    r.fields.iter().find_map(|(k, v)| {
        if k == key {
            if let OwnedFieldValue::Str(s) = v {
                return Some(s.clone());
            }
        }
        None
    })
}

/// Read a `u64` field (`OwnedFieldValue::U64`) from a record, or
/// `None` when absent / not a u64. Used to surface the `#[track_caller]` `line`
/// field on `signal::set` events into the Signal Graph node identity.
fn field_u64(r: &TraceRecord, key: &str) -> Option<u64> {
    r.fields.iter().find_map(|(k, v)| {
        if k == key {
            if let OwnedFieldValue::U64(n) = v {
                return Some(*n);
            }
        }
        None
    })
}

/// One `signal::set` write in a repaint cascade, surfaced by
/// the Repaint Chain pane's preceding-writes section (the
/// "`signal::set` events emitted before the cascade root"). Returned by
/// [`DirtyDiff::signal_sets_before_cascade`].
#[derive(Debug, Clone)]
pub struct SignalWriteRow {
    /// The `signal` id from the `signal::set` event.
    pub signal_id: u64,
    /// Wall-time at the write.
    pub wall_time_ns: u64,
    /// The pre-write value (the `prev` Debug payload), when captured.
    pub prev: Option<String>,
    /// The post-write value (the `new` Debug payload), when captured.
    pub new: Option<String>,
}

/// One row of the repaint chain — used by
/// [`DirtyDiff::walk_ancestors`] + the
/// [`crate::panes_widget::repaint_chain::RepaintChainPaneWidget`](crate::RepaintChainPaneWidget).
#[derive(Debug, Clone)]
pub struct ChainAncestor {
    /// Span id of this ancestor.
    pub id: SpanId,
    /// Span name (e.g. `"widget::paint"`, `"layout::commit"`, `"frame"`).
    pub name: String,
    /// Parent span id, if any.
    pub parent: Option<SpanId>,
    /// When this span emitted a `signal::set` event (i.e. is a "root
    /// cause" of the paint chain), the `signal_id` of that write. The
    /// terminal row whose `signal_id == Some(_)` is the originating
    /// signal write.
    pub signal_id: Option<u64>,
}

// ─── Audit pane 7 — Hit-Test Replay (PLAN §8.5 #55) ────────────────────

/// Same query shape as [`HitTestPane`] but
/// distinguished by carrier so DT-1 audit-time test wiring can name
/// the audit pane independently.
#[derive(Debug, Clone, Copy)]
pub struct HitTestReplay {
    /// Number of trailing dispatches to include. Default 50.
    pub history_len: usize,
}

impl Default for HitTestReplay {
    fn default() -> Self {
        Self { history_len: 50 }
    }
}

impl HitTestReplay {
    /// Same shape as [`HitTestPane::dispatches`] — kept on a distinct
    /// type so the audit-DT-1 promotion stays first-class.
    #[must_use]
    pub fn dispatches(&self, sub: &DevToolsSubscriber) -> Vec<PointerDispatch> {
        HitTestPane {
            history_len: self.history_len,
        }
        .dispatches(sub)
    }

    /// [`HitTestPane::dispatches_shown`] for the replay's history.
    pub(crate) fn dispatches_shown(
        &self,
        sub: &DevToolsSubscriber,
        motion: bool,
    ) -> Vec<PointerDispatch> {
        HitTestPane {
            history_len: self.history_len,
        }
        .dispatches_shown(sub, motion)
    }
}

// ─── Audit pane 8 — Signal Backtrace (PLAN §8.5 #56) ───────────────────

/// One entry in the per-signal backtrace.
#[derive(Debug, Clone)]
pub struct SignalBacktraceEntry {
    /// Signal id (matches the `signal_id` field of `signal::set`).
    pub signal_id: u64,
    /// Wall-time at the `signal::set` emission.
    pub wall_time_ns: u64,
    /// Parent span on the emission thread.
    pub parent: Option<SpanId>,
    /// `file` field — the **application call-site** that wrote the signal,
    /// captured via `#[track_caller]` + `Location::caller()` on
    /// `Signal::set`, NOT the `signal.rs` macro expansion site.
    pub file: Option<String>,
    /// `line` field — the call-site line (paired with [`Self::file`]).
    pub line: Option<u64>,
    /// **Value-before** — the signal's value prior to this write,
    /// from the `prev` Debug payload `Signal::set` emits. `None`
    /// when the write came from a non-`Debug` value type (the "Debug
    /// *if available*" fallback) or a record that predates the payload.
    pub value_before: Option<String>,
    /// **Value-after** — the signal's value after this write, from the
    /// `new` Debug payload. `None` under the same conditions as
    /// [`Self::value_before`].
    pub value_after: Option<String>,
}

/// Query a single signal's write history with **caller-site** `file:line`
/// and the **value-before / value-after** of each write.
///
/// The query has two halves:
/// 1. **Call-site capture via real `#[track_caller]`.** `Signal::set` reads
///    `core::panic::Location::caller()` and emits it as the `file`/`line`
///    fields through the caller-aware `openapp_trace::event_at!` path, so
///    the rendered site is the **application code that called `.set()`**
///    ("who keeps writing this"), not the `signal.rs` expansion site.
/// 2. **Value before/after.** `Signal::set` emits the `prev`/`new`
///    Debug payload; [`Self::entries`] reads it into
///    [`SignalBacktraceEntry::value_before`] / `value_after`.
#[derive(Debug, Clone, Copy)]
pub struct SignalBacktrace {
    /// Signal id to filter for.
    pub signal_id: u64,
}

impl SignalBacktrace {
    /// Materialize the backtrace for [`Self::signal_id`].
    #[must_use]
    pub fn entries(&self, sub: &DevToolsSubscriber) -> Vec<SignalBacktraceEntry> {
        self.entries_after(sub, 0).map(|(_, entry)| entry).collect()
    }

    pub(crate) fn entries_after<'a>(
        &self,
        sub: &'a DevToolsSubscriber,
        cursor: usize,
    ) -> impl Iterator<Item = (usize, SignalBacktraceEntry)> + 'a {
        let signal_id = self.signal_id;
        sub.sequenced_records()
            .filter(move |(sequence, _)| *sequence >= cursor)
            .filter(|(_, r)| r.kind == TraceKind::Event && r.name == "signal::set")
            .filter_map(move |(sequence, r)| {
                // P4.4.5 / F9: read the §15.3:5921 contract key `signal`.
                let sid = r.fields.iter().find_map(|(k, v)| {
                    if k == "signal" {
                        if let OwnedFieldValue::U64(n) = v {
                            return Some(*n);
                        }
                    }
                    None
                })?;
                if sid != signal_id {
                    return None;
                }
                let file = r.fields.iter().find_map(|(k, v)| {
                    if k == "file" {
                        if let OwnedFieldValue::Str(s) = v {
                            return Some(s.clone());
                        }
                    }
                    None
                });
                let line = r.fields.iter().find_map(|(k, v)| {
                    if k == "line" {
                        if let OwnedFieldValue::U64(n) = v {
                            return Some(*n);
                        }
                    }
                    None
                });
                // P4.7.3: the §15.3 `prev`/`new` value payload. `Signal::set`
                // emits them via the `(x as &dyn fmt::Debug)` coercion, so
                // they arrive as `OwnedFieldValue::Debug(String)` (the ring
                // lowers `FieldValue::Debug` → `Debug(format!("{:?}"))`).
                // Absent for fallback (non-`Debug`) writes and `update`
                // emits — those leave the value cells `None`.
                let read_value = |key: &str| -> Option<String> {
                    r.fields.iter().find_map(|(k, v)| {
                        if k == key {
                            match v {
                                OwnedFieldValue::Debug(s) | OwnedFieldValue::Str(s) => {
                                    return Some(s.clone());
                                }
                                _ => {}
                            }
                        }
                        None
                    })
                };
                let value_before = read_value("prev");
                let value_after = read_value("new");
                Some((
                    sequence,
                    SignalBacktraceEntry {
                        signal_id: sid,
                        wall_time_ns: r.wall_time_ns,
                        parent: r.parent,
                        file,
                        line,
                        value_before,
                        value_after,
                    },
                ))
            })
    }
}

// ─── P4.26k — Format-stability + export shapes ─────────────────────────
//
// Pinned user-visible textual + JSON export formats. Per card P4.26k
// (`docs/build/phase4/p4-26k-format-stability-export.md`) these are
// the stable shapes; any change requires a version bump and the
// migration procedure in `docs/build/impl/p4-26k-format-stability-export.md`.

impl fmt::Display for SignalBacktraceEntry {
    /// Pinned format.
    ///
    /// Shape: `[signal#<id> @<wall_ns>ns parent=<pid|none>] <file>:<line>`
    ///
    /// Where:
    ///
    /// - `<id>` is `self.signal_id` rendered as decimal.
    /// - `<wall_ns>` is `self.wall_time_ns` rendered as decimal.
    /// - `<pid|none>` is `self.parent.as_u64()` if `Some`, else
    ///   the literal `none`.
    /// - `<file>` is `self.file.as_deref().unwrap_or("<unknown>")`.
    /// - `<line>` is `self.line` rendered as decimal, or
    ///   `<unknown>` if `None`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parent = match self.parent {
            Some(p) => format!("{}", p.as_u64()),
            None => String::from("none"),
        };
        let file = self.file.as_deref().unwrap_or("<unknown>");
        match self.line {
            Some(line) => write!(
                f,
                "[signal#{} @{}ns parent={}] {}:{}",
                self.signal_id, self.wall_time_ns, parent, file, line
            ),
            None => write!(
                f,
                "[signal#{} @{}ns parent={}] {}:<unknown>",
                self.signal_id, self.wall_time_ns, parent, file
            ),
        }
    }
}

impl fmt::Display for FlameBar {
    /// Pinned Display format.
    ///
    /// Shape: `[span#<id> <name> @<start_ns>ns dur=<dur>ns parent=<pid|none>]`
    ///
    /// Where:
    ///
    /// - `<id>` is `self.id.as_u64()` rendered as decimal.
    /// - `<name>` is `self.name` verbatim.
    /// - `<start_ns>` is `self.start_wall_time_ns` rendered as decimal.
    /// - `<dur>` is `self.duration_ns` rendered as decimal, or `none`
    ///   if the span is still in flight (`None`).
    /// - `<pid|none>` is the parent id or `none`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parent = match self.parent {
            Some(p) => format!("{}", p.as_u64()),
            None => String::from("none"),
        };
        let dur = match self.duration_ns {
            Some(d) => format!("{d}"),
            None => String::from("none"),
        };
        write!(
            f,
            "[span#{} {} @{}ns dur={}ns parent={}]",
            self.id.as_u64(),
            self.name,
            self.start_wall_time_ns,
            dur,
            parent
        )
    }
}

impl FlameBar {
    /// Pinned hand-rolled JSON export.
    ///
    /// Shape (literal):
    ///
    /// `{"name":"<name>","id":<id>,"parent":<pid|null>,"duration_ns":<dur|null>,"start_wall_time_ns":<start>}`
    ///
    /// Field ordering is fixed (per the pin). `<name>` is JSON-escaped
    /// per the minimal escape set: `"`, `\`, and control chars
    /// `\u{0000}`..`\u{001F}` rendered via `\uXXXX`. Other UTF-8 bytes
    /// pass through verbatim (the spec produces UTF-8 JSON).
    ///
    /// No `serde_json` dep — the writer is hand-rolled.
    #[must_use]
    pub fn to_json(&self) -> String {
        let parent = match self.parent {
            Some(p) => format!("{}", p.as_u64()),
            None => String::from("null"),
        };
        let dur = match self.duration_ns {
            Some(d) => format!("{d}"),
            None => String::from("null"),
        };
        format!(
            r#"{{"name":"{}","id":{},"parent":{},"duration_ns":{},"start_wall_time_ns":{}}}"#,
            json_escape(&self.name),
            self.id.as_u64(),
            parent,
            dur,
            self.start_wall_time_ns,
        )
    }
}

/// Minimal JSON string-content escaper — handles the four mandatory
/// escapes (`"`, `\`, `\n`, `\r`, `\t`) plus C0 control chars via
/// `\u00XX`. Other bytes pass through verbatim (the producer is
/// expected to be UTF-8). Hand-rolled to avoid a `serde_json` workspace
/// dep.
pub(crate) use super::json_writer::escaped as json_escape;

/// Pinned EventLog clipboard-copy line.
///
/// Shape: `[<wall_ns>] kind=<kind> name=<name> {<k>=<v>, ...}`
///
/// Where:
///
/// - `<wall_ns>` is `rec.wall_time_ns` rendered as decimal.
/// - `<kind>` is one of `SpanEnter`, `SpanExit`, `Event` (the
///   [`TraceKind`] `Debug` lowercase-free spelling).
/// - `<name>` is `rec.name` verbatim.
/// - The `{...}` block enumerates `rec.fields` in stored order; each
///   value is rendered via `format_field_value`. The braces are
///   always emitted, even when `rec.fields` is empty (then `{}`).
///
/// This is the format the EventLog pane copies to the system clipboard
/// when the user selects a row + presses Cmd+C. Downstream tools rely
/// on this shape; a format change requires a version bump.
#[must_use]
pub fn format_event_log_line(rec: &TraceRecord) -> String {
    let kind = match rec.kind {
        TraceKind::SpanEnter => "SpanEnter",
        TraceKind::SpanExit => "SpanExit",
        TraceKind::Event => "Event",
    };
    let fields = rec
        .fields
        .iter()
        .map(|(k, v)| format!("{}={}", k, format_field_value(v)))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "[{}] kind={} name={} {{{}}}",
        rec.wall_time_ns, kind, rec.name, fields
    )
}

/// Pinned rendering of one [`OwnedFieldValue`] for the EventLog
/// clipboard-copy line. Each variant maps to its canonical lossless
/// textual form:
///
/// - `I64` / `U64` → decimal digits.
/// - `F64` → Rust default `{}` format (e.g. `1.5`, `0`).
/// - `Bool` → `true` / `false`.
/// - `Str(s)` → `s` verbatim (no quoting — downstream tools split on
///   `, ` and `=`; quoting would change the parse).
/// - `Debug(s)` → `s` verbatim (already pre-rendered via
///   `format!("{:?}", v)` by the subscriber).
fn format_field_value(v: &OwnedFieldValue) -> String {
    match v {
        OwnedFieldValue::I64(n) => format!("{n}"),
        OwnedFieldValue::U64(n) => format!("{n}"),
        OwnedFieldValue::F64(n) => format!("{n}"),
        OwnedFieldValue::Bool(b) => format!("{b}"),
        OwnedFieldValue::Str(s) => s.clone(),
        OwnedFieldValue::Debug(s) => s.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_trace::{Field, FieldValue, Subscriber, Trace};

    /// A non-zero inspected-window origin for the test events (so they are
    /// attributed and pass the [`EventLog`] origin-complement filter, which
    /// excludes `origin_window == 0`). Distinct from [`TEST_DEVTOOLS_WINDOW`].
    const TEST_INSPECTED_WINDOW: u64 = 2;
    /// The DevTools window id the [`EventLog`] tests exclude.
    const TEST_DEVTOOLS_WINDOW: u64 = 7;

    fn emit_event(
        sub: &mut DevToolsSubscriber,
        name: &'static str,
        wall_ns: u64,
        parent: Option<SpanId>,
        fields: &[Field<'_>],
    ) {
        // P4.7c (Option B): stamp an inspected-window origin so the record is
        // attributed (`origin_window != 0`) and the `EventLog` origin-complement
        // filter admits it.
        let _origin = openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(
            TEST_INSPECTED_WINDOW,
        ));
        sub.on_trace(Trace::Event {
            name,
            parent,
            fields,
            wall_time_ns: wall_ns,
        });
    }

    fn emit_span_enter(
        sub: &mut DevToolsSubscriber,
        name: &'static str,
        id: SpanId,
        parent: Option<SpanId>,
        wall_ns: u64,
    ) {
        sub.on_trace(Trace::SpanEnter {
            id,
            parent,
            name,
            fields: &[],
            wall_time_ns: wall_ns,
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=EventLog filters to Trace::Event records only
    #[test]
    fn event_log_drops_span_records() {
        let mut sub = DevToolsSubscriber::with_capacity(10);
        let id = openapp_trace::__alloc_span_id();
        emit_span_enter(&mut sub, "frame", id, None, 1);
        emit_event(&mut sub, "custom", 2, None, &[]);
        let entries = EventLog.entries(&sub, TEST_DEVTOOLS_WINDOW);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "custom");
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=SignalGraph::writes extracts the §15.3 `signal` field from signal::set events
    #[test]
    fn signal_graph_writes_extract_signal_id() {
        let mut sub = DevToolsSubscriber::with_capacity(10);
        // P4.4.5 / F9: §15.3:5921 contract key `signal`.
        let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(7))];
        emit_event(&mut sub, "signal::set", 100, None, &fields);
        let writes = SignalGraph.writes(&sub);
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].signal_id, 7);
    }
}
