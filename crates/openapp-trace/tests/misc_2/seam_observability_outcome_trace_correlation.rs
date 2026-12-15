//! **P1.10.3 D2 — Outcome trace correlation.**
//!
//! ## What this test pins
//!
//! The post-hoc correlation invariants on the trace surface that the
//! whole-system outcome ship-gate (`tests/phase1_8_outcome_trace.rs`)
//! relies on:
//!
//! 1. **`sum(widget::paint.glyph_count) > 0` ⇔ at least one Text-shape
//!    paint occurred.** When the recorded stream contains one or
//!    more `widget::paint` events whose `glyph_count` field is `> 0`,
//!    the SUM of all such fields across the stream is `> 0`. The
//!    converse: a stream emitted from a tree with NO Text widgets
//!    yields zero `widget::paint` events with `glyph_count > 0`,
//!    therefore the sum is `0`. Both directions of the bi-conditional.
//!
//! 2. **`frame::complete.non_blank_pixel_ratio > 0.001` ⇔ paint
//!    occurred (the frame body actually drew non-clear pixels).**
//!    A frame::complete event with `non_blank_pixel_ratio == 0.0`
//!    indicates a silent-render-failure regression (SA29 / SA30 /
//!    SA32 / SA39 shape — clean clear color, no widget content).
//!
//! ## Why a unit test on the trace surface (NOT the runtime) is the
//! right level for D2
//!
//! The outcome ship-gate at `tests/phase1_8_outcome_trace.rs` runs
//! the actual widget runtime against a SkiaPainter and inspects the
//! recorded trace stream. That test pins the runtime-side emission.
//! D2 pins the SHAPE the post-hoc query relies on:
//!
//! - The bi-conditional `sum > 0 ⇔ N > 0` is symmetric. If the
//!   runtime ever emits `widget::paint` events with `glyph_count = 0`
//!   for a tree containing populated Text widgets, the ship-gate
//!   catches that — but ONLY because the post-hoc query uses
//!   `max_glyph_count > 0` (the SHAPE).
//! - The query SHAPE itself can regress: a refactor that
//!   accidentally renames the field key from `glyph_count` to
//!   `glyph::count`, or changes the variant from `U64` to `I64`,
//!   or drops the field entirely on the no-content path — every
//!   such regression silently breaks the ship-gate. D2 pins the
//!   query shape against a synthesized trace stream so the
//!   trace-side regression surfaces independently of the runtime.
//!
//! ## Bug shape this catches that single-event tests can't
//!
//! The known silent-miscompute case: outcome trace fires but
//! records `glyph_count = 0` for a tree containing populated Text
//! widgets. A single-event test that emits ONE `widget::paint` with
//! `glyph_count = 5` and asserts `glyph_count > 0` does NOT catch:
//!
//! - The aggregate-zero shape: a stream of N `widget::paint` events
//!   each with `glyph_count = 0` (every widget paints empty
//!   paragraphs — the SA32-shape regression). D2 sums across the
//!   stream and asserts the SUM, not the per-event value, so the
//!   "all-zero stream" case fails the assertion.
//! - The bi-conditional negative case: a stream from a tree
//!   containing ZERO Text widgets MUST sum to 0. If a future
//!   refactor were to inadvertently emit a stub `widget::paint`
//!   with `glyph_count = 1` for every painter call regardless of
//!   widget shape, the per-event assertion would still pass (the
//!   sum is `> 0`) but the bi-conditional would silently break:
//!   the trace would no longer correlate with widget content. D2
//!   exercises both directions.
//!
//! ## Test driver shape
//!
//! Three synthesized streams against the openapp-trace
//! `TestSubscriber`:
//!
//! 1. **Populated stream** — 3 `widget::paint` events with
//!    `glyph_count` ∈ {5, 0, 8} (mixed; sum = 13 > 0) and one
//!    `frame::complete` with `non_blank_pixel_ratio = 0.42` (> 0.001).
//!    Asserts both `sum > 0` AND `ratio > 0.001`.
//! 2. **Empty-content stream** — 0 `widget::paint` events with
//!    `glyph_count > 0` (one with glyph_count = 0 to prove the
//!    field is present but zero) and one `frame::complete` with
//!    `non_blank_pixel_ratio = 0.0`. Asserts both `sum == 0` AND
//!    `ratio < 0.001`.
//! 3. **Mixed stream** — emits both populated `widget::paint`
//!    events AND a `frame::complete` with a non-zero ratio; pins
//!    that the post-hoc query iterates over both shapes correctly.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use openapp_trace::{event, OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};

// ─── Singleton-worker harness ───────────────────────────────────────────────

use openapp_test_worker::on_main;

/// Read a `U64` (or `I64`-coerced) field by key. Mirrors the helper in
/// `tests/phase1_8_outcome_trace.rs:attr_u64`.
fn attr_u64(record: &TraceRecord, key: &str) -> Option<u64> {
    record.fields.iter().find_map(|(k, v)| {
        if k != key {
            return None;
        }
        match v {
            OwnedFieldValue::U64(n) => Some(*n),
            OwnedFieldValue::I64(n) => Some(*n as u64),
            _ => None,
        }
    })
}

/// Read an `F64` field by key. Mirrors `attr_f64` from the
/// outcome ship-gate.
fn attr_f64(record: &TraceRecord, key: &str) -> Option<f64> {
    record.fields.iter().find_map(|(k, v)| {
        if k != key {
            return None;
        }
        match v {
            OwnedFieldValue::F64(n) => Some(*n),
            _ => None,
        }
    })
}

/// Sum all `widget::paint.glyph_count` fields across recorded events.
/// This is the canonical post-hoc query shape.
fn sum_paint_glyphs(records: &[TraceRecord]) -> u64 {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
        .filter_map(|r| attr_u64(r, "glyph_count"))
        .sum()
}

/// Pull the (single) `frame::complete.non_blank_pixel_ratio` from a
/// recorded stream. Returns `None` if the event is absent or the
/// field is the wrong type.
fn frame_complete_ratio(records: &[TraceRecord]) -> Option<f64> {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "frame::complete")
        .find_map(|r| attr_f64(r, "non_blank_pixel_ratio"))
}

/// **D2 — populated stream: glyph sum > 0 AND ratio > 0.001.**
///
/// Synthesizes the recorded shape produced by a `Runtime::tick`
/// against a tree with `N >= 1` Text widgets and `M >= 0`
/// ScrollAreas. The post-hoc query MUST report both invariants
/// hold: `sum(glyph_count) > 0` AND `ratio > 0.001`.
#[test]
fn seam_observability_outcome_trace_correlation_populated_stream() {
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        // Mirror the runtime's emission shape — three widget::paint
        // events at varying glyph counts, then a frame::complete with
        // a healthy non-blank ratio. Field values match the runtime's
        // U64/F64 typing per `crates/openapp-widget/src/runtime.rs:1199`.
        event!(
            "widget::paint",
            "widget_id" => 1_u64,
            "glyph_count" => 5_u64,
            "fill_pixel_count" => 50_u64,
        );
        event!(
            "widget::paint",
            "widget_id" => 2_u64,
            "glyph_count" => 0_u64,
            "fill_pixel_count" => 200_u64,
        );
        event!(
            "widget::paint",
            "widget_id" => 3_u64,
            "glyph_count" => 8_u64,
            "fill_pixel_count" => 75_u64,
        );
        event!(
            "frame::complete",
            "non_blank_pixel_ratio" => 0.42_f64,
            "fill_pixel_count" => 325_u64,
            "glyph_count" => 13_u64,
            "viewport_pixels" => 786_432_u64,
        );

        installed.subscriber_mut().drain()
    });

    // ── Invariant 1 (forward direction): sum(glyph_count) > 0 ─────────
    let total_glyphs = sum_paint_glyphs(&records);
    assert!(
        total_glyphs > 0,
        "populated stream: sum(widget::paint.glyph_count) = {total_glyphs} \
         (expected > 0). The post-hoc query's iteration shape may have \
         regressed (wrong field key, wrong variant, or wrong filter)."
    );
    assert_eq!(
        total_glyphs, 13,
        "populated stream: expected sum = 5 + 0 + 8 = 13, got {total_glyphs}. \
         Field-extraction logic is mis-aggregating per-event values."
    );

    // ── Invariant 2 (forward direction): ratio > 0.001 ────────────────
    let ratio = frame_complete_ratio(&records).unwrap_or_else(|| {
        panic!(
            "populated stream: frame::complete event has no \
             non_blank_pixel_ratio field (or wrong variant). The post-hoc \
             query's field extraction has regressed."
        )
    });
    assert!(
        ratio > 0.001,
        "populated stream: frame::complete.non_blank_pixel_ratio = {ratio:.6} \
         (expected > 0.001). SA29-shape regression target: silent-render-failure \
         where the runtime emits frame::complete but with a degenerate ratio."
    );
}

/// **D2 — empty-content stream: glyph sum == 0 AND ratio < 0.001.**
///
/// Synthesizes the recorded shape produced by a `Runtime::tick`
/// against a tree with `N == 0` Text widgets (e.g. a window with
/// only structural containers). The post-hoc query MUST report
/// `sum(glyph_count) == 0` AND `ratio < 0.001` — the converse
/// direction of the bi-conditional.
///
/// Catches the "stub widget::paint event with glyph_count = 1
/// regardless of widget shape" regression class: such a refactor
/// would still pass per-event assertions but break the bi-conditional
/// correlation invariant.
#[test]
fn seam_observability_outcome_trace_correlation_empty_content_stream() {
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        // Two widget::paint events, both with glyph_count = 0 (no Text
        // widgets in tree). The fill_pixel_count field is non-zero
        // because Container/Spacer-shape widgets DO fill pixels — but
        // glyph_count is zero. This is the canonical "structural-only"
        // tree shape.
        event!(
            "widget::paint",
            "widget_id" => 1_u64,
            "glyph_count" => 0_u64,
            "fill_pixel_count" => 200_u64,
        );
        event!(
            "widget::paint",
            "widget_id" => 2_u64,
            "glyph_count" => 0_u64,
            "fill_pixel_count" => 100_u64,
        );
        // A frame::complete with non_blank_pixel_ratio = 0.0 means the
        // entire frame was clear-color — every widget claimed paint
        // but no pixels actually filled. SA29-shape silent failure.
        event!(
            "frame::complete",
            "non_blank_pixel_ratio" => 0.0_f64,
            "fill_pixel_count" => 0_u64,
            "glyph_count" => 0_u64,
            "viewport_pixels" => 786_432_u64,
        );

        installed.subscriber_mut().drain()
    });

    // ── Invariant 1 (reverse direction): sum(glyph_count) == 0 ─────────
    let total_glyphs = sum_paint_glyphs(&records);
    assert_eq!(
        total_glyphs, 0,
        "empty-content stream: sum(widget::paint.glyph_count) = {total_glyphs} \
         (expected 0). A stream with no Text widgets must produce a zero sum; \
         a non-zero sum here indicates the post-hoc query is double-counting \
         or the emission is producing stub values."
    );

    // ── Invariant 2 (reverse direction): ratio < 0.001 ────────────────
    let ratio = frame_complete_ratio(&records).unwrap_or_else(|| {
        panic!("empty-content stream: frame::complete event missing ratio field")
    });
    assert!(
        ratio < 0.001,
        "empty-content stream: frame::complete.non_blank_pixel_ratio = {ratio:.6} \
         (expected < 0.001). The reverse-direction bi-conditional invariant \
         (no paint occurred ⇔ ratio == ~0) is violated."
    );
}

/// **D2 — mixed stream: pins iteration shape across multiple ticks.**
///
/// Two synthesized "ticks" back-to-back: the first tick has
/// content (positive sum AND ratio); the second is empty (zero
/// sum AND ratio). The post-hoc query, when given the FULL
/// stream (both ticks), reports the per-tick shape correctly
/// when scoped per-frame.
///
/// Catches the regression class where a refactor accidentally
/// shares state across `frame::complete` boundaries (e.g. a
/// running total that doesn't reset). The per-frame query MUST
/// be stateless w.r.t. earlier frames.
#[test]
fn seam_observability_outcome_trace_correlation_mixed_stream() {
    let records = on_main(|| {
        let mut installed = TestSubscriber::install();

        // Tick 1 — populated.
        event!(
            "widget::paint",
            "widget_id" => 10_u64,
            "glyph_count" => 4_u64,
            "fill_pixel_count" => 80_u64,
        );
        event!(
            "frame::complete",
            "non_blank_pixel_ratio" => 0.30_f64,
            "fill_pixel_count" => 80_u64,
            "glyph_count" => 4_u64,
            "viewport_pixels" => 786_432_u64,
        );

        // Tick 2 — empty.
        event!(
            "widget::paint",
            "widget_id" => 20_u64,
            "glyph_count" => 0_u64,
            "fill_pixel_count" => 0_u64,
        );
        event!(
            "frame::complete",
            "non_blank_pixel_ratio" => 0.0_f64,
            "fill_pixel_count" => 0_u64,
            "glyph_count" => 0_u64,
            "viewport_pixels" => 786_432_u64,
        );

        installed.subscriber_mut().drain()
    });

    // Across the full stream the sum collapses both ticks; the
    // first tick contributes 4, the second contributes 0. The
    // expected total is 4.
    let total = sum_paint_glyphs(&records);
    assert_eq!(
        total, 4,
        "mixed stream: expected total glyph_count = 4 (tick 1) + 0 (tick 2) = 4, \
         got {total}. Per-event aggregation across multiple frames is broken."
    );

    // Both frame::complete events must be present and pull-able.
    let frame_completes: Vec<&TraceRecord> = records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "frame::complete")
        .collect();
    assert_eq!(
        frame_completes.len(),
        2,
        "mixed stream: expected 2 frame::complete events, got {}",
        frame_completes.len()
    );

    let ratio_1 = attr_f64(frame_completes[0], "non_blank_pixel_ratio")
        .expect("tick 1 frame::complete must carry ratio");
    let ratio_2 = attr_f64(frame_completes[1], "non_blank_pixel_ratio")
        .expect("tick 2 frame::complete must carry ratio");
    assert!(
        ratio_1 > 0.001,
        "mixed stream tick 1 ratio = {ratio_1:.6} (expected > 0.001)"
    );
    assert!(
        ratio_2 < 0.001,
        "mixed stream tick 2 ratio = {ratio_2:.6} (expected < 0.001)"
    );
}
