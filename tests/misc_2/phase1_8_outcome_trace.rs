//! Phase 1.8 outcome-trace ship-gate (P1.8.8).
//!
//! Asserts that the `widget::paint` outcome events and the
//! `frame::complete` event emitted by the widget runtime carry
//! non-degenerate values for a known-content demo app. This is the
//! structural defense against silent-render-failure regressions
//! (the SA29 / SA30 / SA32 / SA39 Class E shape).
//!
//! ## What it asserts
//!
//! 1. **`frame::complete.non_blank_pixel_ratio > 0.001`** for every
//!    recorded `frame::complete`. Catches the SA29-shape "all pixels
//!    are clear color" silent-failure regression — even one
//!    mis-cleared painted frame fails the assertion. Steady-idle
//!    frames (the post-warm-up draws of this UNCHANGING fixture under
//!    the opt-out engaged default) intentionally do NOT paint and emit
//!    `paint::idle_skip` INSTEAD of `frame::complete` (ARCH §15.3
//!    mutual exclusion), so the per-frame accounting identity
//!    `frame::complete + paint::idle_skip ≥ TICKS` is asserted
//!    alongside — a frame can vanish from `frame::complete` only by
//!    showing up as an explicit idle skip, never silently.
//! 2. **`widget::paint.glyph_count > 0`** for at least one
//!    `widget::paint` event in the recorded stream. Catches the
//!    SA32-shape "every glyph emitted but no widget reported any"
//!    regression (the runtime's per-widget attribution hook would
//!    return zero deltas if the painter's counters never moved).
//! 3. **`widget::paint.fill_pixel_count > 0`** for at least one
//!    event. Catches the "invisible widget" regression class — the
//!    runtime's per-widget deltas are zero only if no `fill_*` /
//!    `draw_paragraph` calls reached the painter.
//!
//! ## In-process driver (NOT subprocess)
//!
//! The trace recorder is a thread-local installer
//! (`openapp_trace::TestSubscriber`) — it MUST run in the same
//! process as the trace emission. We construct the counter app's
//! widget tree directly here (mirroring `examples/counter/src/main.rs`
//! verbatim) and drive `Runtime::tick` against a real `SkiaPainter`
//! built via `test_support::build_test_painter`. This is the same
//! pattern as `tests/p1_8_6_visual_smoke.rs`.
//!
//! ## Determinism (3-of-3 release)
//!
//! Identical to the per-pixel smoke ship-gate's contract. The
//! in-process driver exercises 30 ticks at a fixed 1024×768 viewport;
//! every tick is deterministic against the same widget tree.
//!
//! ## Companion ship-gate
//!
//! Sister to `tests/phase1_8_demo_apps_smoke.rs` (PNG-vs-baseline).
//! Together they form the v0.1 whole-system Class E coverage:
//! pixel-level baseline diff catches "wrong rendered output";
//! outcome-trace assertions catch "right structural test, invisible
//! rendered output." Per the P1.8.8 INDEX entry §"Why both P1.8.7
//! AND P1.8.8".

#![allow(clippy::cast_precision_loss)]

use openapp::{button, column, derived, text, Signal, Size, WidgetApp, WindowId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_platform::App;
use openapp_trace::{TestSubscriber, TraceKind};
use skia_safe::{surfaces, ImageInfo};

/// Viewport size handed to `WidgetApp::draw`. Mirrors the existing
/// p1_8_6_visual_smoke conventions so the runtime layout pass
/// produces non-degenerate widget bounds.
const VIEWPORT: Size = Size {
    width: 1024.0,
    height: 768.0,
};

/// Number of paint passes to record before asserting on the
/// captured trace stream. A 30-tick window is the smallest count
/// that produces enough samples to catch a single-frame outlier
/// without being slow.
const TICKS: u32 = 30;

/// Singleton-worker harness mirroring the Phase-1 / Phase-2
/// ship-gate thread-affinity discipline (see e.g.
/// `tests/phase1_8_demo_apps_ship_gate.rs:tests_support`). The
/// signal runtime captures the FIRST thread that touches it and
/// panics if any subsequent access comes from a different thread;
/// cargo's default multi-thread test runner spawns each `#[test]`
/// body on its own worker thread, so we route every signal-touching
/// inline test through one shared worker.
mod tests_support {

    pub use openapp_test_worker::on_main;
}

/// Construct the counter app's body — verbatim from
/// `examples/counter/src/main.rs`. The reactive `derived(...)`
/// closure re-formats the count into a string each frame; the Text
/// widget reads the derived signal.
fn counter_body() -> openapp::Column {
    let count = Signal::new(0_i32);
    column()
        .child(text(derived({
            let count = count.clone();
            move || format!("Count: {}", count.get())
        })))
        .child({
            let __w = button("Increment");
            __w.clicked().listen(move |_| count.update(|c| *c += 1));
            __w
        })
}

/// Drive the counter app through `TICKS` paint passes, recording
/// every trace event. Returns the captured records.
fn record_counter_paints() -> Vec<openapp_trace::TraceRecord> {
    tests_support::on_main(|| {
        let _installed = TestSubscriber::install();

        let body = || WidgetApp::root(counter_body());
        let mut app = WidgetApp::new(body);

        // Paint TICKS frames. Each call exercises the widget runtime's
        // step-8 paint pass which emits both the per-widget
        // `widget::paint` outcome event and the per-frame
        // `frame::complete` event. The painter is rebuilt per tick to
        // mirror production redraw semantics
        // (`crates/openapp-platform/src/app.rs:543`).
        for _ in 0..TICKS {
            let info =
                ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
            let surface = surfaces::raster(&info, None, None).expect("raster surface allocation");
            let mut painter = build_test_painter(surface);
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
            // Drain the painter so the test surface reuses cleanly.
            let _ = drain_test_painter(painter);
        }

        // Capture records from inside the worker so the
        // `_installed` guard hasn't been dropped yet (drop runs at
        // end of this closure, restoring the previous subscriber).
        _installed.subscriber().records()
    })
}

/// Filter `records` to events whose name equals `name`.
fn events_named<'a>(
    records: &'a [openapp_trace::TraceRecord],
    name: &str,
) -> Vec<&'a openapp_trace::TraceRecord> {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == name)
        .collect()
}

/// Read a numeric attribute from a record, returning `None` if it's
/// absent or non-numeric. Handles both `U64` and `F64` representations
/// (the `openapp-trace` field-value enum is closed; the integer
/// variant is what the runtime emits for counts).
fn attr_u64(record: &openapp_trace::TraceRecord, key: &str) -> Option<u64> {
    record.fields.iter().find_map(|(k, v)| {
        if k != key {
            return None;
        }
        match v {
            openapp_trace::OwnedFieldValue::U64(n) => Some(*n),
            openapp_trace::OwnedFieldValue::I64(n) => Some(*n as u64),
            _ => None,
        }
    })
}

/// Read a `F64` attribute (used by `non_blank_pixel_ratio`).
fn attr_f64(record: &openapp_trace::TraceRecord, key: &str) -> Option<f64> {
    record.fields.iter().find_map(|(k, v)| {
        if k != key {
            return None;
        }
        match v {
            openapp_trace::OwnedFieldValue::F64(n) => Some(*n),
            _ => None,
        }
    })
}

// ─── Tests ─────────────────────────────────────────────────────────────────

/// Per AC 6 — `frame::complete.non_blank_pixel_ratio > 0.001` for
/// every recorded frame containing rendered content. Catches the
/// SA29-shape "all pixels are clear color" silent-failure regression.
#[test]
fn outcome_trace_counter_frame_complete_non_blank_ratio_above_threshold() {
    let records = record_counter_paints();
    let frame_events = events_named(&records, "frame::complete");
    let idle_skips = events_named(&records, "paint::idle_skip");
    // Steady-idle skip (ARCH §15.3): this fixture never changes after
    // the first draw, so under the opt-out engaged default the
    // post-warm-up draws are pure idle frames — each emits ONE
    // `paint::idle_skip` INSTEAD of `frame::complete`. The accounting
    // identity pins that no frame goes silently unaccounted; the ≥1
    // painted-frame floor keeps the SA29 ratio oracle non-vacuous.
    assert!(
        (frame_events.len() + idle_skips.len()) as u32 >= TICKS,
        "outcome-trace: expected ≥{TICKS} per-frame records \
         (frame::complete + paint::idle_skip), got {} + {} — a frame \
         went unaccounted; the runtime's per-frame emission may have \
         regressed",
        frame_events.len(),
        idle_skips.len()
    );
    assert!(
        !frame_events.is_empty(),
        "outcome-trace: ZERO frame::complete events across {TICKS} draws — \
         even the first (all-dirty, fully painted) frame is missing"
    );

    for (idx, ev) in frame_events.iter().enumerate() {
        let ratio = attr_f64(ev, "non_blank_pixel_ratio").unwrap_or_else(|| {
            panic!("frame::complete event #{idx} missing non_blank_pixel_ratio attribute")
        });
        assert!(
            ratio > 0.001,
            "outcome-trace silent-render-failure target: frame::complete event #{idx} \
             has non_blank_pixel_ratio = {ratio:.6} (expected > 0.001). \
             SA29-shape regression: counter is rendering an all-clear-color frame."
        );
        assert!(
            ratio.is_finite(),
            "frame::complete event #{idx} non_blank_pixel_ratio is non-finite: {ratio}"
        );
    }
}

/// Per AC 6 — at least one `widget::paint` event in the recorded
/// stream has `glyph_count > 0`. Catches the SA32-shape "empty
/// paragraph paint" Class E defect (every Text widget paints, but
/// no glyphs reach Skia).
#[test]
fn outcome_trace_counter_widget_paint_emits_glyphs() {
    let records = record_counter_paints();
    let paint_events = events_named(&records, "widget::paint");
    assert!(
        !paint_events.is_empty(),
        "outcome-trace: zero widget::paint events recorded; \
         the runtime's per-widget outcome attribution may have regressed"
    );

    let max_glyph_count: u64 = paint_events
        .iter()
        .filter_map(|r| attr_u64(r, "glyph_count"))
        .max()
        .unwrap_or(0);
    assert!(
        max_glyph_count > 0,
        "outcome-trace silent-text-render-failure target: no widget::paint event \
         had glyph_count > 0 across {TICKS} frames. \
         SA32-shape regression: the counter's Text widget is painting empty \
         paragraphs (or the painter's glyph counter never increments)."
    );
}

/// Per AC 6 — at least one `widget::paint` event has
/// `fill_pixel_count > 0`. Catches the "invisible widget" regression
/// class (the per-widget delta is zero only if no `fill_*` /
/// `draw_paragraph` calls reached the painter during that widget's
/// `paint(ctx, rect)` body).
#[test]
fn outcome_trace_counter_widget_paint_emits_fill_pixels() {
    let records = record_counter_paints();
    let paint_events = events_named(&records, "widget::paint");
    assert!(
        !paint_events.is_empty(),
        "outcome-trace: zero widget::paint events recorded"
    );

    let max_fill: u64 = paint_events
        .iter()
        .filter_map(|r| attr_u64(r, "fill_pixel_count"))
        .max()
        .unwrap_or(0);
    assert!(
        max_fill > 0,
        "outcome-trace invisible-widget target: no widget::paint event \
         had fill_pixel_count > 0 across {TICKS} frames. \
         The painter's fill_pixel_count counter is not being incremented \
         from any fill_* / draw_paragraph call site, OR the runtime's \
         per-widget delta is being computed incorrectly."
    );
}
