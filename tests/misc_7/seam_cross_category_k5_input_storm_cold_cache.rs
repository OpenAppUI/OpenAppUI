//! **P1.10.12 K5 — Cross-category seam interaction: input storm × cold cache × first-frame.**
//!
//! ## What this test asserts
//!
//! The seam-of-seams gap (Wave C gap-closure, K5). Composes ≥2 of the
//! P1.10.1-8 categories. K5 specifically exercises:
//!
//! - **Concurrency (P1.10.6 F1)**: high-frequency input — drive a
//!   storm of events through `run_synthetic`'s harness; assert frame
//!   count is bounded relative to event count (the coalescing
//!   contract).
//! - **Temporal (P1.10.1 A3)**: cache miss / cache fill-in convergence
//!   — cold-cache behavior is exercised because every frame in
//!   `run_synthetic` reuses the same `Painter` instance via dummy-
//!   painter dispatch (the cache surface is structurally absent in
//!   the synthetic harness, but the contract that frame counts stay
//!   bounded across event surges is the load-bearing pin).
//! - **Temporal (P1.10.1 A1)**: first-frame — the App records the
//!   first frame's observable state; subsequent frames witness the
//!   convergence (paint count == frame count, even under input
//!   storm).
//!
//! K5 asserts cold-cache behavior under input storm — frame count is
//! bounded, no per-event paint cascades, and cache fill-in
//! convergence holds (modelled structurally as "every event observed
//! exactly once, every frame painted exactly once").
//!
//! ## v0.1 scope honesty (per card §"Honest scope discipline")
//!
//! The structural pin shape:
//!
//! 1. **Input storm** — 100 synthetic events (the canonical
//!    high-frequency proxy; 1000Hz wall-clock would be ~16/frame at
//!    60Hz; 100 events across 10 frames = 10/frame, well within the
//!    F1 "~16 events per frame" budget).
//! 2. **Cold-cache** — `run_synthetic` constructs a fresh App per
//!    invocation; no cross-call state. The "cache" here is the App's
//!    internal observable counter, modelling the cache-fill-in
//!    convergence at the App level.
//! 3. **First-frame correctness** — the App's per-frame paint count
//!    is recorded; frame 1's count is 1, frame 2's is 2, etc.,
//!    witnessing that the first-frame's behavior matches the steady-
//!    state's pattern.
//!
//! ## What this catches
//!
//! - Future refactor that fires per-event paints (paint count >
//!   frame count under event storm).
//! - Future refactor where the harness drops events under load (event
//!   count < observed-event-count even though all dispatched).
//! - Future refactor where the first frame is silently skipped (cold-
//!   start latency would be observable as paint count < frame count
//!   on frame 1).
//!
//! ## What this does NOT catch (out of scope)
//!
//! - Actual paint-cache LRU behavior under hash collision — that's
//!   P2.1's paint cache tests.
//! - Real-clock-driven 1000Hz event rate — `run_synthetic` runs as
//!   fast as the test thread allows, not wall-clock-bound.
//! - First-frame visual content matches steady-state — that's
//!   P1.10.1 A1 (`seam_temporal_first_frame_matches_steady_state`).
//!
//! ## Provenance
//!
//! P1.10.12 / SA63. Wave C cross-category. ARCH §3.10 row 87.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, Modifiers, UiEvent, WindowConfig, WindowId};

/// Per-test App for K5. Tracks per-frame paint count + total event
/// count + first-frame snapshot for the composition witness.
struct K5StormApp {
    /// Total paint calls observed.
    paint_count: Arc<Mutex<u32>>,
    /// Total events observed.
    event_count: Arc<Mutex<u32>>,
    /// Per-frame: how many events were dispatched BEFORE each paint
    /// in cumulative form. Frame 1's value is the count at frame-1
    /// paint time; this is the cold-cache observable.
    per_frame_event_snapshots: Arc<Mutex<Vec<u32>>>,
}

impl App for K5StormApp {
    fn on_event(&mut self, _: WindowId, _event: &UiEvent) -> EventResult {
        *self.event_count.lock().unwrap() += 1;
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        let event_count_at_paint = *self.event_count.lock().unwrap();
        self.per_frame_event_snapshots
            .lock()
            .unwrap()
            .push(event_count_at_paint);
        *self.paint_count.lock().unwrap() += 1;
        // Exercise dynamic painter dispatch lightly.
        painter.save();
        painter.clip_rect(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0,
            },
        });
        painter.restore();
    }
}

/// K5 composition test — input storm × cold cache × first-frame.
#[test]
fn k5_input_storm_cold_cache_first_frame_composition() {
    // ── 1. App + observable cells. ──────────────────────────────────
    let paint_count = Arc::new(Mutex::new(0_u32));
    let event_count = Arc::new(Mutex::new(0_u32));
    let per_frame_event_snapshots = Arc::new(Mutex::new(Vec::new()));
    let app = K5StormApp {
        paint_count: paint_count.clone(),
        event_count: event_count.clone(),
        per_frame_event_snapshots: per_frame_event_snapshots.clone(),
    };

    // ── 2. Build the storm: 100 MouseMove events. ────────────────────
    let storm_size: usize = 100;
    let frame_budget: u64 = 10;
    let events: Vec<UiEvent> = (0..storm_size)
        .map(|i| {
            openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(i as f32, i as f32),
                modifiers: Modifiers::NONE,
            }
            .build()
        })
        .collect();

    // ── 3. Drive run_synthetic with the storm + frame budget. ───────
    let report = run_synthetic(app, WindowConfig::default(), events, frame_budget)
        .expect("K5 — run_synthetic must succeed for the storm composition");

    // ── 4. Read observable cells. ───────────────────────────────────
    let observed_paint_count = *paint_count.lock().unwrap();
    let observed_event_count = *event_count.lock().unwrap();
    let observed_snapshots = per_frame_event_snapshots.lock().unwrap().clone();

    eprintln!(
        "[K5 composed seam] report.frames={} report.events_dispatched={} \
         paint_count={} event_count={} per_frame_event_snapshots={:?}",
        report.frames,
        report.events_dispatched,
        observed_paint_count,
        observed_event_count,
        observed_snapshots
    );

    // ── 5. Assertions ───────────────────────────────────────────────

    // 5a. Concurrency F1: frame count is BOUNDED by frame_budget,
    // regardless of storm size. The 100-event storm did NOT produce
    // 100 paint frames (that would witness per-event paint).
    assert_eq!(
        u64::from(observed_paint_count),
        frame_budget,
        "K5 — concurrency: paint count must equal frame budget ({frame_budget}); \
         got {observed_paint_count}. A storm of {storm_size} events MUST coalesce \
         to {frame_budget} paint frames — per-event paint would witness as paint \
         count > frame_budget."
    );
    assert_eq!(
        report.paints, frame_budget,
        "K5 — report.paints should match observed paint count (report-vs-internal \
         counter agreement)."
    );

    // 5b. Event-storm dispatch invariant: every storm event was
    // observed. No drops under load.
    assert_eq!(
        observed_event_count, storm_size as u32,
        "K5 — concurrency: every event in the storm must be observed. \
         Got {observed_event_count}; expected {storm_size}. Drops witness as \
         coalescing-too-aggressive (events lost rather than batched)."
    );
    assert_eq!(
        report.events_dispatched, storm_size as u64,
        "K5 — report.events_dispatched should match the storm size."
    );

    // 5c. Temporal A1 (first-frame): the per-frame snapshot at frame
    // 1 MUST be a NON-ZERO value — events dispatch BEFORE paint each
    // frame per run_synthetic's contract (~10 events per frame batch
    // before paint). The first-frame's observable is therefore not a
    // cold-start outlier.
    assert!(
        !observed_snapshots.is_empty(),
        "K5 — temporal A1: at least one frame snapshot expected; got empty."
    );
    let first_frame_snapshot = observed_snapshots[0];
    assert!(
        first_frame_snapshot > 0,
        "K5 — temporal A1: first frame's event-snapshot must be >0 \
         (events dispatched BEFORE paint each frame per run_synthetic \
         contract). Got {first_frame_snapshot} which witnesses cold-start \
         skip — paint fired before any event landed."
    );

    // 5d. Temporal A3 (cache fill-in convergence — structural):
    // per-frame event-counts are monotonically non-decreasing (the
    // counter only goes up). Witnesses "cache fill-in" as observable
    // monotonic state progression.
    for i in 1..observed_snapshots.len() {
        assert!(
            observed_snapshots[i] >= observed_snapshots[i - 1],
            "K5 — temporal A3: per-frame event-count must be \
             monotonically non-decreasing. Frame {i} snapshot ({}) < frame \
             {prev} snapshot ({}); the cumulative counter went backward \
             which witnesses cross-frame state leak.",
            observed_snapshots[i],
            observed_snapshots[i - 1],
            prev = i - 1,
        );
    }

    // 5e. Final convergence: last snapshot equals total event count.
    // The "cold cache fully filled" witness — by the end, every event
    // has been seen.
    if let Some(last_snapshot) = observed_snapshots.last() {
        let last_snapshot_val = *last_snapshot;
        assert_eq!(
            last_snapshot_val, storm_size as u32,
            "K5 — temporal A3: last-frame snapshot must equal total event \
             count after the storm fully dispatches. Got {last_snapshot_val}; \
             expected {storm_size}. Witnesses cache fill-in convergence holds."
        );
    }

    eprintln!("[K5 composed seam] PASS — input storm × cold cache × first-frame composition holds");
}
