//! **AP#15 RED witness — `EventLogPane::layout()` reports TRUE CONTENT
//! HEIGHT (per-pane vertical-scroll prerequisite).**
//!
//! Heat 3 / U5-1 b2: the pane's `Renderable::layout` was a test-only copy of
//! the formula below; the live pane fills its band and hosts its own
//! `ScrollArea`, whose committed content extent (one `ROW_HEIGHT` band per
//! model row) is what the arms now read. The history below is the card's.
//!
//! GOAL (this phase): every DevTools pane's `Renderable::layout()` must
//! return the pane's NATURAL content height instead of the
//! fill-the-viewport `constraints.max.height`. Today the pane returns
//! `Size { width: max.width, height: max.height }` — so a future
//! `scroll_area` wrapping the pane sees `content_height == viewport` and
//! NEVER scrolls. After the fix, `EventLogPane::layout()` returns
//!
//!   height = PADDING (top)
//!          + row_count * ROW_HEIGHT
//!          + PADDING (bottom)
//!
//! mirroring how the pane models its rows. The EventLog body has **NO header
//! strip** — `chrome_fallback::paint_pane_surface` draws only the card
//! background/border, so rows begin at the top `PADDING` inset and advance by
//! `ROW_HEIGHT` per row. `row_count` is the pane's row-MODEL length (the
//! ring→`VecModel` projection of `EventLog::entries`, newest-first), floored at
//! 1 for the empty-state hint row.
//!
//! phase6.5-devtools-scroll p6-5-02 — the old `MAX_ROWS = 200` PAINT cap is
//! REMOVED: the pane backs a virtualized `VirtualList` over the WHOLE projection
//! (bounded only by the optional dev cap toggle, default uncapped, + the trace
//! ring's own 10k FIFO), so the content-height is the full row-model extent.
//!
//! # Why this is RED today / GREEN after the fix
//!
//! ARM 2 (seeded) drives a SMALL viewport (height 40) and seeds the ring
//! with MORE event records than fit, then asserts the returned height
//! equals the content-height formula AND is strictly GREATER than the 40px
//! viewport (proving overflow → the enclosing scroll_area will scroll). At
//! HEAD `layout()` returns `constraints.max.height == 40`, so the assertion
//! fails RED; after the edit it returns the (larger) content height → GREEN.
//!
//! ARM 1 (empty) pins the EMPTY-pane minimum: with NO events in the ring,
//! `paint()` draws a single "(no events captured yet)" hint, so `layout()`
//! must return the one-row minimum (`PADDING + 1*ROW_HEIGHT + PADDING`),
//! never 0 and never NaN. At HEAD this also returns `max.height` (here 40),
//! so it fails RED too.
//!
//! # One `#[test]`, empty-FIRST then seeded
//!
//! `with_current_subscriber` reads the **process-global** shared ring
//! (`SHARED_SUBSCRIBER`, installed once by `install_devtools_with`); it is
//! append-only FIFO and cannot be cheaply reset between `#[test]` fns. We
//! therefore fold both arms into ONE `#[test]` and assert the EMPTY
//! minimum BEFORE seeding (the freshly-installed ring is empty), then seed
//! rows and assert overflow. This is the standard global-trace-slot idiom
//! (see `tests/p4_26c_install_subscriber_bypass.rs` for the same
//! single-`#[test]`-carries-multiple-assertions pattern). The whole body
//! runs on the singleton `on_main` worker so the `set_subscriber`
//! first-thread `ThreadId` assert never trips.
//!
//! # Seeding shape
//!
//! `install_devtools_with` wires the shared ring; we then push exactly N
//! `Trace::Event` records through the canonical handle
//! (`current_subscriber_handle().lock().on_trace(..)`) — the SAME ring the
//! pane reads through `with_current_subscriber`. The seeding lock is
//! released (scoped block) BEFORE `layout()` runs, since `layout()`
//! re-acquires that same mutex. `EventLog::entries` admits every
//! `Trace::Event` regardless of name (per `p4_26d`), so the seeded count is
//! deterministic; we recompute `expected` from the ACTUAL
//! `EventLog::entries(sub).len()` read back so the witness pins the exact
//! arithmetic the pane must produce.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::EventLog;
use openapp_devtools::{
    current_subscriber_handle, install_devtools_with, with_current_subscriber, DevToolsConfig,
    EventLogPane,
};
use openapp_geo::{BoxConstraints, Size};
use openapp_trace::{Subscriber, Trace};

// ── Layout constants mirrored from event_log.rs ─────────────────────────
//
// The witness recomputes the content-height formula independently from the
// pane's private constants, so it pins the EXACT arithmetic the pane must
// produce (a structural duplicate is the AP#15 contract: change one without
// the other and the witness fails). EventLog has NO header band, so the
// formula is PADDING + row_count*ROW_HEIGHT + PADDING.
//
// phase6.5-devtools-scroll p6-5-02 — the old `const MAX_ROWS: usize = 200`
// PAINT cap is REMOVED in lockstep with the pane: the pane now backs a
// VirtualList over the full ring→VecModel projection (newest-first), with the
// row count bounded ONLY by the optional dev cap toggle (default uncapped) and
// the trace ring's own 10k FIFO. So the content-height is the FULL row-model
// extent — `PADDING + row_count*ROW_HEIGHT + PADDING` with NO 200 cap.
const ROW_HEIGHT: f32 = 18.0;

/// The scroll content extent the pane's rows commit: one `ROW_HEIGHT` band
/// per row of the model. NO row cap — the pane models the whole ring
/// projection (p6-5-02; the dev cap toggle is the only optional bound and is
/// uncapped by default). Heat 3 / U5-1 b2: was `PADDING + max(n, 1) *
/// ROW_HEIGHT + PADDING`, the formula of the pane's test-only
/// `Renderable::layout`; the live pane fills its band and its rows' host
/// commits this extent to the `ScrollArea`.
fn expected_content_height(entry_count: usize) -> f32 {
    entry_count as f32 * ROW_HEIGHT
}

/// A non-zero inspected-window origin for the seeded events (so they are
/// attributed and pass the P4.7c Option B origin-complement filter, which drops
/// `origin_window == 0`).
const SEED_ORIGIN_WINDOW: u64 = 2;

/// The number of attributed events in the shared ring (`EventLog::entries`,
/// no DevTools window opened in this test, so `devtools_window == 0` admits
/// every attributed (`origin != 0`) Event) — arm 1's "the ring is empty".
fn ring_event_count() -> usize {
    with_current_subscriber(|sub| EventLog.entries(sub, 0).len()).unwrap_or(0)
}

/// The number of event rows the pane will render: the Event Log's own
/// projection, which the status bar counts too (D-05) — the ring's attributed
/// events minus the dispatch companions, pointer motion and the framework's
/// own signal writes (D-04: the solve that lays the pane out writes some).
/// Cap is NOT applied here; the caller compares against the capped formula.
fn shown_event_count() -> usize {
    openapp_devtools::current_subscriber_inspected_event_count()
}

/// Push `n` `Trace::Event` records into the shared ring through the
/// canonical `current_subscriber_handle()` mutex — the SAME ring
/// `with_current_subscriber` (and thus the pane) reads. The lock is held
/// ONLY for the push and released here (the returned guard is dropped at
/// end of fn) so a later `layout()` can re-acquire it.
fn seed_events(n: usize) {
    let handle =
        current_subscriber_handle().expect("install_devtools_with wired the shared subscriber");
    let mut guard = handle.lock().expect("shared subscriber mutex poisoned");
    // P4.7c (Option B): attribute the seeded events to an inspected window so the
    // origin-complement projection admits them (it drops `origin_window == 0`).
    let _origin = openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(
        SEED_ORIGIN_WINDOW,
    ));
    for i in 0..n {
        guard.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[],
            wall_time_ns: 1_000 + i as u64,
        });
    }
}

/// The scroll content extent of an `EventLogPane` filling a `viewport` band
/// (the box `DevToolsRoot` assigns it), as the connected solve commits it.
fn layout_pane(viewport: Size) -> Size {
    let extents = openapp_widgets_testkit::Solve::new(BoxConstraints::tight(viewport))
        .scroll_content(EventLogPane::new);
    assert_eq!(
        extents.len(),
        1,
        "the pane hosts exactly one ScrollArea: {extents:?}"
    );
    extents[0]
}

// ════════════════════════════════════════════════════════════════════════
//  Single #[test] — EMPTY minimum (arm 1) FIRST, then SEEDED overflow (arm 2).
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=C16/L5; kind=ap15-red-witness; mechanism=event_log_layout_reports_content_height_not_viewport drives EventLogPane::layout() with a SMALL (height 40) viewport: arm 1 over a freshly-installed EMPTY shared ring asserts the one-row minimum (PADDING+1*ROW_HEIGHT+PADDING), never 0/NaN, matching paint()'s single "(no events captured yet)" hint; arm 2 after seeding N Trace::Event records asserts the returned height EQUALS the PADDING+row_count*ROW_HEIGHT+PADDING content formula (NO header term — EventLog paints no header) AND is strictly GREATER than the viewport (overflow → scrollable), while width stays viewport width; RED at HEAD because layout() returns constraints.max.height==40
#[test]
fn event_log_layout_reports_content_height_not_viewport() {
    on_main(|| {
        // Install the shared ring. Idempotent (OnceLock) — first install in
        // this process wins; the ring is empty until we seed it below.
        let _ = install_devtools_with(DevToolsConfig::default());

        // Small viewport: width 580, height 40 (smaller than even a
        // single-row content height of PADDING+ROW+PADDING = 8+18+8 = 34).
        let viewport = Size {
            width: 580.0,
            height: 40.0,
        };

        // ─── ARM 1: EMPTY pane → one-row minimum (assert BEFORE seeding) ───
        let empty_count = ring_event_count();
        assert_eq!(
            empty_count, 0,
            "[content-height ARM 1] the shared ring must be EMPTY before seeding \
             so the empty-state minimum is exercised; got {empty_count} events"
        );

        let laid_empty = openapp_widget::build_arena::paint_build(|| layout_pane(viewport));
        assert!(
            laid_empty.width <= viewport.width,
            "[content-height ARM 1] vertical-only scroll: the content is no wider than \
             the viewport {}; got {}",
            viewport.width,
            laid_empty.width
        );
        assert_eq!(
            laid_empty.height,
            expected_content_height(0),
            "[content-height ARM 1] an EMPTY pane commits no row extent; got {}",
            laid_empty.height
        );

        // ─── ARM 2: SEEDED pane → content height = formula AND > viewport ───
        //
        // Seed 6 event records: 6 rows × 18px + 16px padding = 124px content,
        // far overflowing the 40px viewport. (Even ONE row = 34px overflows.)
        seed_events(6);
        let entry_count = shown_event_count();
        assert!(
            entry_count >= 2,
            "[content-height ARM 2] seeding must land ≥2 event rows so the content \
             clearly overflows a 40px viewport; got {entry_count}"
        );

        let laid = layout_pane(viewport);
        let expected = expected_content_height(entry_count);

        // (a) No horizontal range (vertical-only scroll).
        assert!(
            laid.width <= viewport.width,
            "[content-height ARM 2] the content must be no wider than the viewport {} \
             (vertical-only scroll); got {}",
            viewport.width,
            laid.width
        );

        // (b) HEIGHT is the TRUE content extent: one band per model row.
        assert_eq!(
            laid.height, expected,
            "[content-height ARM 2] the committed content extent must be row_count({entry_count}) \
             * ROW_HEIGHT({ROW_HEIGHT}) = {expected}, the full row-model extent (NO 200-row \
             cap — p6-5-02 virtualizes the whole projection). Got {}.",
            laid.height
        );

        // (c) The whole point: content OVERFLOWS the small viewport, so the
        //     pane's scroll_area sees content > viewport → it scrolls.
        assert!(
            laid.height > viewport.height,
            "[content-height ARM 2] content height {} must be strictly GREATER than \
             the viewport height {} so the scroll_area detects overflow and scrolls.",
            laid.height,
            viewport.height
        );
    });
}
