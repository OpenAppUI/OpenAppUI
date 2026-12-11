//! **AP#15 RED witness — `SignalBacktracePane::layout()` reports TRUE
//! CONTENT HEIGHT (per-pane vertical-scroll prerequisite).**
//!
//! GOAL (this phase): every DevTools pane's `Renderable::layout()` must
//! return the pane's NATURAL content height instead of the
//! fill-the-viewport `constraints.max.height`. Today the pane returns
//! `Size { width: max.width, height: max.height }` — so a future
//! `scroll_area` wrapping the pane sees `content_height == viewport` and
//! NEVER scrolls. After the fix, `layout()` returns
//!
//!   height = PADDING (top)
//!          + HEADER_HEIGHT
//!          + row_count * ROW_HEIGHT
//!          + PADDING (bottom)
//!
//! mirroring EXACTLY how `SignalBacktracePane::layout()` measures the
//! header strip + one `ROW_HEIGHT` row per backtrace entry. `row_count` is the
//! pane's row-MODEL length (the ring→`VecModel` projection of
//! `SignalBacktrace::entries` for the bound signal, newest-first), floored at 1
//! for the empty-state hint row.
//!
//! phase6.5-devtools-scroll p6-5-03 — the old `const MAX_ROWS: usize = 100`
//! PAINT cap is REMOVED in lockstep with the pane: the pane now backs a
//! virtualized `VirtualList` over the FULL per-signal projection, with the row
//! count bounded ONLY by the optional dev cap toggle (default uncapped) and the
//! trace ring's own 10k FIFO. So the content-height is the full row-model extent
//! — `PADDING + HEADER_HEIGHT + row_count*ROW_HEIGHT + PADDING` with NO 100
//! cap.
//!
//! # Why this is RED today / GREEN after the fix
//!
//! W1 drives a SMALL viewport (height 40) and seeds the ring with MORE
//! writes than fit, then asserts the returned height equals the
//! content-height formula AND is strictly GREATER than the 40px viewport
//! (proving overflow → the enclosing scroll_area will scroll). At HEAD
//! `layout()` returns `constraints.max.height == 40`, so the assertion
//! fails RED; after the edit it returns the (larger) content height →
//! GREEN.
//!
//! W2 pins the EMPTY-pane minimum: with no matching writes the pane
//! paints a single hint row, so `layout()` must return the one-row
//! minimum (`PADDING + HEADER_HEIGHT + 1*ROW_HEIGHT + PADDING`), never 0
//! and never NaN. At HEAD this also returns `max.height` (here 40), so it
//! fails RED too.
//!
//! # Shared-ring seeding (the data source `layout()`/`paint()` read)
//!
//! The pane's `layout()` reads the **process-global shared ring** via
//! `with_current_subscriber` → `SignalBacktrace::entries` (the same source
//! its `paint()` reads). We install that ring through the production path
//! `install_devtools_with(DevToolsConfig::default())` and seed it by
//! emitting `signal::set` records through the PRODUCTION trace path
//! `openapp_trace::__dispatch(Trace::Event { name: "signal::set",
//! fields: &[("signal", FieldValue::U64(sid))], .. })` — the SAME idiom the
//! green sibling witnesses use (`content_height_dirty_diff.rs:102-136`,
//! `content_height_event_log.rs`). `SignalBacktrace::entries` admits one
//! entry per `signal::set` record whose `signal` field equals the bound id
//! (`panes.rs:1620-1684`), so N seeded records → N backtrace entries
//! deterministically.
//!
//! ROOT-CAUSE this witness fixed: the prior drive used the production-shape
//! `HeadlessHarness::new → tick → SetDuringPaintRoot::paint → Signal::set`
//! frame loop, but the runtime steady-idle-skips repaints after the first
//! frame — so the root's in-paint `Signal::set` fired exactly ONCE no matter
//! how many ticks ran, landing only ONE `signal::set` record (W1's
//! `entry_count >= 2` precondition got 1). Seeding the shared ring directly
//! through `__dispatch` lands the full N records the overflow arm needs,
//! through the same ring + same `entries` query the pane consults.
//!
//! `__dispatch` asserts the main thread, so the whole body runs through
//! `common::on_main` (which also serializes the signals runtime that
//! `LayoutCtx` / pane construction may touch).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::SignalBacktrace;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, SignalBacktracePane,
};
use openapp_geo::{BoxConstraints, Size};
use openapp_trace::{Field, FieldValue, Trace};

// ── Layout constants mirrored from signal_backtrace.rs ──────────────────
//
// The witness recomputes the content-height formula independently from the
// pane's private constants, so it pins the EXACT arithmetic the pane must
// produce (a structural duplicate is the AP#15 contract: change one without
// the other and the witness fails).
//
// phase6.5-devtools-scroll p6-5-03 — the old `const MAX_ROWS: usize = 100`
// PAINT cap is REMOVED in lockstep with the pane: the pane backs a VirtualList
// over the full per-signal projection (newest-first), with the row count
// bounded ONLY by the optional dev cap toggle (default uncapped) and the trace
// ring's own 10k FIFO. So the content-height is the FULL row-model extent —
// `PADDING + HEADER_HEIGHT + row_count*ROW_HEIGHT + PADDING` with NO 100 cap.
const ROW_HEIGHT: f32 = 18.0;
const HEADER_HEIGHT: f32 = 22.0;
const PADDING: f32 = 8.0;

/// The signal id this witness backtraces. Any non-default id works; the
/// pane is bound explicitly via `for_signal(SEED_SIGNAL_ID)` so the seed +
/// the query + the pane all key the SAME id.
const SEED_SIGNAL_ID: u64 = 7;

/// The content-height formula the pane's `layout()` must reproduce, given
/// the number of backtrace rows (floored at 1 for the empty-state hint row). NO
/// row cap — the pane models the whole per-signal projection (p6-5-03; the dev
/// cap toggle is the only optional bound and is uncapped by default).
fn expected_content_height(entry_count: usize) -> f32 {
    let row_count = entry_count.max(1);
    PADDING + HEADER_HEIGHT + (row_count as f32) * ROW_HEIGHT + PADDING
}

// ════════════════════════════════════════════════════════════════════════
//  Shared-ring seeding — emit `signal::set` records through the production
//  trace path into the SAME ring the pane reads.
// ════════════════════════════════════════════════════════════════════════

/// Emit one `signal::set` Event carrying `signal = sid` into the installed
/// shared ring (production trace path). `SignalBacktrace::entries`
/// materializes ONE backtrace entry per such record whose `signal` field
/// equals the bound id (`panes.rs:1620-1684`) — the same shape the green
/// `content_height_dirty_diff.rs` seed drives. The `i` distinguishes the
/// records by `wall_time_ns` so they are unambiguously distinct ring rows.
fn seed_signal_set(sid: u64, i: usize) {
    let fields: [Field<'_>; 1] = [("signal", FieldValue::U64(sid))];
    openapp_trace::__dispatch(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: 1_000 + i as u64,
    });
}

/// Count the backtrace entries the pane will render for `sid` — the exact
/// data source `layout()` reads (`SignalBacktrace::entries` over the shared
/// ring). No cap is applied (p6-5-03 removed the 100 paint cap); the caller
/// compares against the full-extent formula.
fn ring_entry_count(sid: u64) -> usize {
    with_current_subscriber(|sub| SignalBacktrace { signal_id: sid }.entries(sub).len())
        .expect("install_devtools_with wired the shared subscriber")
}

/// Drive `SignalBacktracePane::for_signal(sid).layout(...)` through the SAME
/// `Renderable::layout` entry the runtime calls, with the given viewport
/// constraints, and return the laid-out `Size`.
///
/// The `LayoutCtx` is built test-support-style — `LayoutCtx::new(&theme,
/// 1.0, &mut taffy)` (the canonical idiom, e.g.
/// `crates/openapp-widgets/tests/misc_21/toolbar_overflow.rs:84`). The pane's
/// `layout()` reads the trace ring directly (not its arena children), so the
/// fresh-taffy backing is sufficient.
fn layout_pane(sid: u64, viewport: Size) -> Size {
    let constraints = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: viewport,
    };
    openapp_widgets_testkit::Solve::new(constraints)
        .in_column()
        .size(|| SignalBacktracePane::for_signal(sid))
}

// ════════════════════════════════════════════════════════════════════════
//  W1 — seeded pane: content height = formula AND > the small viewport.
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ARM: revert `SignalBacktracePane::layout` to
// `Size { width: constraints.max.width, height: constraints.max.height }`
// (fill-the-viewport) → the seeded pane reports height == 40 (the viewport),
// NOT the content height → both `== expected_content_height` and `> viewport`
// arms go RED. Reporting the true content height re-GREENs.
// SEAM-TEST-TAXONOMY: cell=C16/L5; kind=ap15-red-witness; mechanism=signal_backtrace_layout_reports_content_height_not_viewport seeds the SHARED ring with >=6 `signal::set` records (signal=SEED_SIGNAL_ID) through the production `openapp_trace::__dispatch` trace path, PROVES the seed reached the ring via `SignalBacktrace::entries` (precondition), then calls SignalBacktracePane::for_signal(sid).layout() with a SMALL (height 40) viewport and asserts the returned height EQUALS the PADDING+HEADER+row_count*ROW_HEIGHT+PADDING content formula AND is strictly GREATER than the viewport (overflow → scrollable), while width stays viewport width; RED at HEAD because layout() returns constraints.max.height==40
#[test]
fn signal_backtrace_layout_reports_content_height_not_viewport() {
    on_main(|| {
        // Install the shared ring via the production path (sets the trace
        // slot + SHARED_SUBSCRIBER) so the seeded records reach the SAME ring
        // the pane's `with_current_subscriber` read consults.
        let _ = install_devtools_with(DevToolsConfig::default());

        // Seed MORE rows than fit a 40px viewport: 6 `signal::set` records
        // for SEED_SIGNAL_ID → 6 backtrace entries through the same `entries`
        // query the pane reads.
        for i in 0..6 {
            seed_signal_set(SEED_SIGNAL_ID, i);
        }

        // PRECONDITION — prove the seed reached the SHARED ring (the data
        // source layout() reads). If `install_subscriber` had set a DIFFERENT
        // slot than `with_current_subscriber` reads, this count would be 0 and
        // the height assertion below would be vacuous.
        let entry_count = ring_entry_count(SEED_SIGNAL_ID);
        assert!(
            entry_count >= 2,
            "[content-height W1] the seeded `signal::set` records must be \
             queryable through `SignalBacktrace::entries` over the SHARED ring \
             (>=2 so the content clearly overflows a 40px viewport); got \
             {entry_count}. If 0, the seed did not reach the slot the pane's \
             `with_current_subscriber` read consults."
        );

        // Small viewport: width 580, height 40 (smaller than even a
        // single-row content height of {PADDING+HEADER+ROW+PADDING}=56).
        let viewport = Size {
            width: 580.0,
            height: 40.0,
        };
        let laid =
            openapp_widget::build_arena::paint_build(|| layout_pane(SEED_SIGNAL_ID, viewport));

        let expected = expected_content_height(entry_count);

        // (a) WIDTH stays the viewport width (vertical-only scroll).
        assert_eq!(
            laid.width, viewport.width,
            "[content-height W1] layout() width must stay the viewport width \
             {} (vertical-only scroll: content width == viewport width); got {}",
            viewport.width, laid.width
        );

        // (b) HEIGHT equals the content-height formula derived from paint().
        assert_eq!(
            laid.height,
            expected,
            "[content-height W1] layout() height must be the TRUE content height \
             PADDING({PADDING}) + HEADER_HEIGHT({HEADER_HEIGHT}) + \
             row_count({}) * ROW_HEIGHT({ROW_HEIGHT}) + PADDING({PADDING}) = {expected}, \
             matching the full per-signal row-model extent (header + one row per \
             backtrace entry; NO 100-row cap — p6-5-03 virtualizes the whole \
             projection). RED at HEAD: layout() returns \
             constraints.max.height = {} (fill-the-viewport). Got {}.",
            entry_count.max(1),
            viewport.height,
            laid.height
        );

        // (c) The whole point: content OVERFLOWS the small viewport, so an
        //     enclosing scroll_area sees content > viewport → it scrolls.
        assert!(
            laid.height > viewport.height,
            "[content-height W1] content height {} must be strictly GREATER than \
             the viewport height {} so a wrapping scroll_area detects overflow and \
             scrolls. RED at HEAD: layout() == viewport ({}), so content == viewport \
             and the pane never scrolls.",
            laid.height,
            viewport.height,
            viewport.height
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W2 — EMPTY pane: layout() returns the sensible one-row minimum, not 0.
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ARM: revert `SignalBacktracePane::layout` to
// `Size { width: constraints.max.width, height: constraints.max.height }`
// → the empty pane reports height == 40 (the viewport), NOT the 56px one-row
// minimum → the `== expected_min` arm goes RED. Reporting the content-height
// minimum re-GREENs.
// SEAM-TEST-TAXONOMY: cell=C16/L5; kind=ap15-red-witness; mechanism=signal_backtrace_layout_empty_returns_one_row_minimum binds a SignalBacktracePane to a signal id with ZERO matching `signal::set` records in the SHARED ring (proven via `SignalBacktrace::entries` precondition), calls layout() with a small viewport and asserts the returned height equals the one-row minimum (PADDING+HEADER_HEIGHT+1*ROW_HEIGHT+PADDING), never 0 / NaN — matching paint()'s single empty-state hint row; RED at HEAD because layout() returns constraints.max.height
#[test]
fn signal_backtrace_layout_empty_returns_one_row_minimum() {
    on_main(|| {
        // Install the shared ring + seed SEED_SIGNAL_ID so a ring EXISTS with
        // writes, but bind the pane to a DIFFERENT signal id that has NO
        // matching `signal::set` records. The pane is EMPTY → paint() draws a
        // single hint row → layout() must return the one-row minimum.
        let _ = install_devtools_with(DevToolsConfig::default());
        for i in 0..3 {
            seed_signal_set(SEED_SIGNAL_ID, i);
        }
        let empty_sid = SEED_SIGNAL_ID + 9_999;

        // PRECONDITION — prove the bound id has ZERO entries in the SHARED
        // ring (so the empty-state minimum is genuinely exercised), reading
        // through the SAME query path the pane uses.
        let entry_count = ring_entry_count(empty_sid);
        assert_eq!(
            entry_count, 0,
            "[content-height W2] the chosen signal id must have ZERO backtrace \
             entries in the SHARED ring to exercise the empty-state minimum; \
             got {entry_count}"
        );

        let viewport = Size {
            width: 580.0,
            height: 40.0,
        };
        let laid = openapp_widget::build_arena::paint_build(|| layout_pane(empty_sid, viewport));

        // Empty → one-row minimum: PADDING + HEADER + 1*ROW + PADDING.
        let expected_min = expected_content_height(0);

        assert_eq!(
            laid.width, viewport.width,
            "[content-height W2] empty-pane layout() width must stay viewport \
             width {}; got {}",
            viewport.width, laid.width
        );
        assert_eq!(
            laid.height, expected_min,
            "[content-height W2] an EMPTY pane (no matching writes) must return the \
             sensible one-row minimum PADDING({PADDING}) + HEADER_HEIGHT({HEADER_HEIGHT}) \
             + 1*ROW_HEIGHT({ROW_HEIGHT}) + PADDING({PADDING}) = {expected_min} \
             (matching paint()'s single empty-state hint row), never 0 / NaN. \
             RED at HEAD: layout() returns constraints.max.height = {}. Got {}.",
            viewport.height, laid.height
        );
        assert!(
            laid.height > 0.0 && laid.height.is_finite(),
            "[content-height W2] empty-pane height must be a finite positive value \
             (never 0 / NaN); got {}",
            laid.height
        );
    });
}
