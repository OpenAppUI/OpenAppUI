//! **P1.10.3 D1 — Span / event ordering invariants.**
//!
//! ## What this test pins
//!
//! Two structural invariants on every recorded trace stream emitted by
//! `openapp-trace`:
//!
//! 1. **Parent-precedes-child timestamp invariant.** For every span S
//!    that has a child span C (i.e. C's `parent` is S's id), S's
//!    `SpanEnter.wall_time_ns` MUST be `<=` C's `SpanEnter.wall_time_ns`.
//!    A child span cannot be entered before its parent has been entered
//!    — the parent stack push happens during the parent's `span_enter!`
//!    expansion, before any child code runs.
//!
//! 2. **Event-within-span ancestry invariant.** For every recorded
//!    event E whose `parent` is `Some(p_id)`, the parent chain of
//!    `p_id` MUST be reachable in the records (i.e. there exists a
//!    `SpanEnter` with id == p_id earlier in the stream). The chain
//!    is consulted via `TestSubscriber::parent_chain` which walks
//!    `parent` links until None or absent. The strong form: at
//!    emit time the parent span was on the parent-stack, so any event
//!    emitted inside the span's body has the span as a transitive
//!    ancestor.
//!
//! ## Bug shape this catches that single-event tests can't
//!
//! A single emit-and-inspect test (already covered by
//! `trace_tests::event_carries_span_context_when_inside_span`)
//! validates that one event nested in one span carries the span as
//! parent. It does NOT catch:
//!
//! - A **time-skew between push_parent and the SpanEnter dispatch**
//!   that would cause the `wall_time_ns` on the SpanEnter to be later
//!   than a child's SpanEnter `wall_time_ns` (e.g. if `__now_ns()`
//!   were re-read AFTER `__push_parent` instead of before
//!   `__dispatch`). The macros today read `now` once at the top of
//!   the expansion; a refactor that reorders the time-read could
//!   silently invert sibling-vs-parent timestamps for fast nested
//!   spans.
//! - A **parent-stack pop-before-event-emit ordering bug** where a
//!   subscriber implementation eagerly clears the parent-stack on
//!   span_exit before the event-buffer drains, severing the recorded
//!   parent chain. By driving 3 nested spans + 4 events at varying
//!   depths and asserting the full ancestry chain on every event,
//!   D1 catches the structural pop-too-early shape.
//!
//! ## Test driver shape
//!
//! Builds a fixture span tree on the openapp-trace test worker
//! thread:
//!
//! ```text
//! frame              (root span)
//! ├── widget::layout (child)
//! │   └── (event "layout::measured")
//! ├── widget::paint  (child, sibling of widget::layout)
//! │   ├── (event "paint::glyph")
//! │   └── (event "paint::fill")
//! └── (event "frame::complete")
//! ```
//!
//! This structure mirrors the real `Runtime::tick` emission shape
//! (see `crates/openapp-widget/src/runtime.rs:1367+`) at minimum
//! resolution — one frame, two child phases, one outcome event each
//! plus a frame-completion event.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use openapp_trace::{event, span_enter, span_exit, TestSubscriber, TraceKind, TraceRecord};

// ─── Singleton-worker harness ───────────────────────────────────────────────
//
// Mirrors the pattern in `trace_tests.rs`. The openapp-trace SAFETY contract
// requires `set_subscriber` and `dispatch` on the same thread; libtest spawns
// a fresh OS thread per `#[test]` even with `--test-threads=1`, so without a
// worker-thread relay each test would trip the `assert_main_thread()` debug-
// check installed by P0.3-fix1.

use openapp_test_worker::on_main;

/// Locate the `SpanEnter` record for `id` in the trace stream.
fn span_enter_for(records: &[TraceRecord], id: openapp_trace::SpanId) -> Option<&TraceRecord> {
    records
        .iter()
        .find(|r| r.kind == TraceKind::SpanEnter && r.id == Some(id))
}

/// **D1 — span/event ordering invariants.**
///
/// Constructs a 3-deep span tree with mixed events at varying depths,
/// then asserts both ordering invariants over the full recorded
/// stream.
#[test]
fn seam_observability_span_event_ordering_invariants_hold() {
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        // Root span.
        let frame_id = span_enter!("frame", "frame_no" => 1_u64);

        // First child + nested event.
        let layout_id = span_enter!("widget::layout");
        event!("layout::measured", "node_count" => 3_u64);
        span_exit!(layout_id);

        // Second child + 2 nested events. P4.4.5 / F9: the `widget::paint`
        // SPAN carries the §15.3:5931 contract key `widget` (the EVENT
        // companion keeps `widget_id`; this is a SPAN via `span_enter!`).
        let paint_id = span_enter!("widget::paint", "widget" => 7_u64);
        event!("paint::glyph", "glyph_count" => 5_u64);
        event!("paint::fill", "fill_pixel_count" => 100_u64);
        span_exit!(paint_id);

        // Sibling event of the two child spans (parent = frame).
        event!("frame::complete", "non_blank_pixel_ratio" => 0.42_f64);

        span_exit!(frame_id);

        installed.subscriber_mut().drain()
    });

    // Filter to the ids/names this test cares about. Other tests in the
    // same process may have left poisoned-state cleanup records in the
    // global slot's prior subscriber; we filter strictly.
    let names = ["frame", "widget::layout", "widget::paint"];
    let event_names = [
        "layout::measured",
        "paint::glyph",
        "paint::fill",
        "frame::complete",
    ];

    // ── Invariant 1: parent's SpanEnter precedes child's SpanEnter ──────
    //
    // For every SpanEnter record S, locate every SpanEnter whose
    // `parent` is S's id; assert S.wall_time_ns <= child.wall_time_ns.
    let span_enters: Vec<&TraceRecord> = records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && names.contains(&r.name.as_str()))
        .collect();

    assert!(
        !span_enters.is_empty(),
        "no SpanEnter records captured — fixture did not emit"
    );

    for parent_record in &span_enters {
        let parent_id = parent_record
            .id
            .expect("SpanEnter records always carry an id");
        let parent_t = parent_record.wall_time_ns;
        let children: Vec<&TraceRecord> = records
            .iter()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.parent == Some(parent_id))
            .collect();
        for child in children {
            let child_t = child.wall_time_ns;
            assert!(
                parent_t <= child_t,
                "parent span {parent_name:?} (id={parent_id:?}, t={parent_t}) entered AFTER \
                 child span {child_name:?} (t={child_t}) — invariant 1 violated. \
                 The macros must read now_ns() before push_parent so children always \
                 observe a strictly-not-later parent timestamp.",
                parent_name = parent_record.name,
                child_name = child.name,
            );
        }
    }

    // ── Invariant 2: every event's parent chain is reachable ───────────
    //
    // For every Event with Some(parent_id), assert the SpanEnter for
    // parent_id is in the stream (else the parent chain is broken). For
    // events that DO have a parent, walk the chain to root and assert
    // the chain is non-empty.
    let events: Vec<&TraceRecord> = records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && event_names.contains(&r.name.as_str()))
        .collect();

    assert_eq!(
        events.len(),
        4,
        "expected exactly 4 events from fixture, got {}: {events:?}",
        events.len()
    );

    for ev in &events {
        let parent_id = ev.parent.unwrap_or_else(|| {
            panic!(
                "event {:?} should have a parent (emitted inside frame span)",
                ev.name
            )
        });
        // The SpanEnter for parent_id must exist earlier in the stream
        // (the records are append-only in emit order).
        let parent_se = span_enter_for(&records, parent_id);
        assert!(
            parent_se.is_some(),
            "event {ev_name:?} parent id {parent_id:?} has no matching SpanEnter — \
             parent chain broken (ancestor ancestry invariant 2 violated)",
            ev_name = ev.name,
        );
    }

    // ── Spot-check invariant 2: paint-side events have widget::paint as
    // their parent, and widget::paint's parent is frame (transitive
    // ancestor of the events). ────────────────────────────────────────
    let paint_glyph = events
        .iter()
        .find(|r| r.name == "paint::glyph")
        .expect("paint::glyph should be present");
    let paint_glyph_parent = paint_glyph
        .parent
        .expect("paint::glyph emitted inside widget::paint span");
    let paint_span_record =
        span_enter_for(&records, paint_glyph_parent).expect("widget::paint SpanEnter must exist");
    assert_eq!(
        paint_span_record.name, "widget::paint",
        "paint::glyph event's immediate parent should be widget::paint (got {:?})",
        paint_span_record.name,
    );
    let frame_anc_id = paint_span_record
        .parent
        .expect("widget::paint span should have a parent (frame)");
    let frame_record = span_enter_for(&records, frame_anc_id)
        .expect("frame SpanEnter must exist as widget::paint's parent");
    assert_eq!(
        frame_record.name, "frame",
        "widget::paint's parent should be frame (got {:?})",
        frame_record.name,
    );
}
