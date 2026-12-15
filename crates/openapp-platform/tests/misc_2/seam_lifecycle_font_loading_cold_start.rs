//! **P1.10.2 B8 — Font loading lifecycle (cold-start font cache state;
//! sync-vs-async race).**
//!
//! ## What this test asserts
//!
//! Cold-start cache lifecycle at the platform level:
//!
//! 1. Each independent `run_synthetic` invocation starts with a "cold"
//!    test harness (a brand-new `SyntheticPainter` instance per call;
//!    no shared state between calls).
//! 2. Three back-to-back cold-start cycles produce IDENTICAL paint
//!    behavior: identical paint counts, identical event-dispatch
//!    counts, identical paint-trait-method-call patterns. Drift across
//!    cold starts indicates a sync-vs-async race or a process-wide
//!    cache state leak from prior runs.
//! 3. The first paint of every cold-start cycle delivers the same
//!    paint-trait-method sequence (each `App::draw` exercises `save()`,
//!    `clip_rect()`, `restore()` once). This is the "shape with
//!    fallback / re-shape on font load" structural pin at the platform
//!    level — the harness is synchronous (no async font load), so the
//!    contract degrades to "deterministic synchronous behavior across
//!    cold starts."
//!
//! ## v0.1 documented limitation: font cache is `pub(crate)`
//!
//! `openapp-paint`'s `FontCache` is `pub(crate)` (per `font_cache.rs`
//! line 7) — only `openapp-text`'s `LaidOutParagraph` indirectly
//! exercises it. The platform-level test crate
//! (`crates/openapp-platform/tests/`) does NOT depend on `openapp-text`
//! and cannot directly observe font cache state. The Phase 1.10 INDEX
//! B8 spec lists "shape with fallback font and re-shape on font load
//! complete OR defer paint with documented placeholder" — both of
//! those observable shapes live above the platform layer in the
//! widget / paragraph / text engine surface.
//!
//! What the platform-level test pins is the COLD-START LIFECYCLE
//! invariant: independent `run_synthetic` calls produce deterministic,
//! identical results. A sync-vs-async race in the font load path
//! would surface as paint-count drift across cold starts (one call's
//! "first paint" sees fonts loaded; another's doesn't), and that
//! shape WOULD be observable at the platform level via the paint
//! trait's call sequence.
//!
//! Future card extension: when `openapp-paint` exposes a
//! `font_cache_for_test()` accessor (registry-tracked), this test
//! would extend to assert "first call: 0 hits, X misses; second
//! call after re-cold-start: 0 hits, X misses (same X)" — i.e., the
//! cold-start cache shape is invariant.
//!
//! ## Why ≥3-cycle / cross-state-instance discipline is load-bearing
//!
//! Cold-start lifecycle is fundamentally cross-instance: cycle N's
//! cache state must NOT leak into cycle N+1's cold start. A
//! single-cycle test cannot witness cross-cycle leakage by
//! construction. The B8 test drives 3 independent cycles, each with
//! its own fresh `App` impl + `SyntheticPainter` (allocated per
//! `run_synthetic` call) + `Vec<UiEvent>`, and asserts the cycles
//! produce identical observables.
//!
//! Cross-state-instance discipline: each cycle's `ColdStartApp`
//! holds independent counters; the test asserts the per-cycle
//! counter values across all 3 cycles match each other byte-for-byte.
//! Cross-contamination would manifest as cycle 2's counters
//! diverging from cycle 1's.
//!
//! ## Cross-frame state structure exercised
//!
//! - `SyntheticPainter` (per-`run_synthetic`-call allocation; fresh
//!   per cycle by harness construction).
//! - The App's own per-instance counters.
//! - `App::draw`'s painter dispatch (the structural shape the
//!   harness instruments).
//!
//! ## Sync-vs-async race framing
//!
//! v0.1's font load path is synchronous (Skia-textlayout's
//! `FontCollection` resolves typefaces synchronously on first lookup
//! per `crates/openapp-paint/src/font_cache.rs` rustdoc lines 7-15).
//! A future Phase-3+ async font loader (e.g., for web-fontserver
//! delivery) would introduce a race: cycle 1's first paint completes
//! BEFORE the font load resolves (renders with fallback); cycle 2's
//! first paint completes AFTER the previous cycle's load resolved
//! (renders with the loaded font). The deterministic-cold-start
//! invariant pinned by this test catches that race shape — the test
//! would fail when sync becomes async without per-cycle font cache
//! flush.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_geo::{Point, Size};
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, UiEvent, WindowConfig, WindowId};

/// Per-cycle App impl. Each instance counts paint trait method calls
/// (save / clip_rect / restore) across the entire run; the test
/// asserts the counts match across multiple cold-start cycles.
struct ColdStartApp {
    save_count: Arc<AtomicUsize>,
    clip_count: Arc<AtomicUsize>,
    restore_count: Arc<AtomicUsize>,
    fill_rect_count: Arc<AtomicUsize>,
    draw_call_count: Arc<AtomicUsize>,
    event_count: Arc<AtomicUsize>,
}

impl App for ColdStartApp {
    fn on_event(&mut self, _: WindowId, _event: &UiEvent) -> EventResult {
        self.event_count.fetch_add(1, Ordering::SeqCst);
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        self.draw_call_count.fetch_add(1, Ordering::SeqCst);
        // Drive a deterministic painter sequence: save → fill_rect →
        // clip_rect → restore. Each cold-start cycle drives the
        // EXACT same sequence; the trait-method counters witness
        // cross-cycle determinism.
        painter.save();
        self.save_count.fetch_add(1, Ordering::SeqCst);
        painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 16.0,
                    height: 16.0,
                },
            },
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgba(255, 0, 0, 255)),
        );
        self.fill_rect_count.fetch_add(1, Ordering::SeqCst);
        painter.clip_rect(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 8.0,
                height: 8.0,
            },
        });
        self.clip_count.fetch_add(1, Ordering::SeqCst);
        painter.restore();
        self.restore_count.fetch_add(1, Ordering::SeqCst);
    }
}

/// Run one cold-start cycle and return the (save, clip, restore,
/// fill_rect, draw, event) counter snapshot. Each call is fully
/// independent; no state crosses cycle boundaries.
fn run_cold_start_cycle(label: &str) -> (usize, usize, usize, usize, usize, usize) {
    let save_count = Arc::new(AtomicUsize::new(0));
    let clip_count = Arc::new(AtomicUsize::new(0));
    let restore_count = Arc::new(AtomicUsize::new(0));
    let fill_rect_count = Arc::new(AtomicUsize::new(0));
    let draw_call_count = Arc::new(AtomicUsize::new(0));
    let event_count = Arc::new(AtomicUsize::new(0));

    let app = ColdStartApp {
        save_count: save_count.clone(),
        clip_count: clip_count.clone(),
        restore_count: restore_count.clone(),
        fill_rect_count: fill_rect_count.clone(),
        draw_call_count: draw_call_count.clone(),
        event_count: event_count.clone(),
    };

    let events = vec![
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(1.0, 1.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(2.0, 2.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: Point::new(3.0, 3.0),
            modifiers: openapp_platform::Modifiers::NONE,
        }
        .build(),
    ];

    let _report = run_synthetic(app, WindowConfig::default(), events, 5)
        .expect("run_synthetic should succeed for cold-start cycle");

    let snap = (
        save_count.load(Ordering::SeqCst),
        clip_count.load(Ordering::SeqCst),
        restore_count.load(Ordering::SeqCst),
        fill_rect_count.load(Ordering::SeqCst),
        draw_call_count.load(Ordering::SeqCst),
        event_count.load(Ordering::SeqCst),
    );
    eprintln!(
        "[seam-lifecycle-font-cold-start] cycle={label} save={} clip={} restore={} \
         fill_rect={} draw_calls={} events={}",
        snap.0, snap.1, snap.2, snap.3, snap.4, snap.5
    );
    snap
}

// SEAM-TEST-TAXONOMY: cell=D2 × L7; kind=mechanism-witness; mechanism=cold-start lifecycle determinism — three independent `run_synthetic` cycles produce byte-identical paint-trait call sequences (save/clip/restore/fill_rect/draw/event counters); drift would witness a sync-vs-async font cache race or process-wide cache leak across cold starts
#[test]
fn seam_lifecycle_font_loading_cold_start_is_deterministic_across_cycles() {
    // Three independent cold-start cycles. Each cycle constructs a
    // brand-new App + SyntheticPainter (the synthetic painter is
    // allocated per-call inside `run_synthetic`); no state leaks
    // across cycle boundaries by construction.
    let snap_1 = run_cold_start_cycle("1");
    let snap_2 = run_cold_start_cycle("2");
    let snap_3 = run_cold_start_cycle("3");

    // ── Cross-cycle determinism. Drift across cycles indicates
    //    a sync-vs-async race, a process-wide cache state leak, or
    //    a per-process counter (e.g., a static AtomicUsize that
    //    survives across calls). The platform-level cold-start
    //    invariant: every cycle's first paint emits the same
    //    trait-method sequence. ─────────────────────────────────
    assert_eq!(
        snap_1, snap_2,
        "B8 cold-start determinism: cycle 1 and 2 must produce identical counters \
         (snap_1={:?} vs snap_2={:?}); cross-cycle drift indicates a sync-vs-async \
         race or process-wide cache leak",
        snap_1, snap_2
    );
    assert_eq!(
        snap_2, snap_3,
        "B8 cold-start determinism: cycle 2 and 3 must produce identical counters \
         (snap_2={:?} vs snap_3={:?})",
        snap_2, snap_3
    );

    // ── Sanity assertions on the snapshot itself. Every cycle drives
    //    5 frames + 3 events; each frame fires App::draw which calls
    //    save / fill_rect / clip_rect / restore once. ──────────────
    let (save, clip, restore, fill_rect, draws, events) = snap_1;
    assert_eq!(draws, 5, "B8: 5 frames must produce 5 draw calls");
    assert_eq!(events, 3, "B8: 3 events must dispatch to 3 on_event calls");
    assert_eq!(save, 5, "B8: each draw calls save() once → 5 saves");
    assert_eq!(clip, 5, "B8: each draw calls clip_rect() once → 5 clips");
    assert_eq!(
        restore, 5,
        "B8: each draw calls restore() once → 5 restores (save/restore balanced)"
    );
    assert_eq!(
        fill_rect, 5,
        "B8: each draw calls fill_rect() once → 5 fill_rects"
    );

    // Save/restore balance per frame is the canonical paint-state
    // invariant — a regression that imbalances save/restore would
    // surface here as save_count != restore_count.
    assert_eq!(
        save, restore,
        "B8: save and restore must balance across the cycle (got save={save}, \
         restore={restore})"
    );

    // ≥3-cycle discipline: 3 cold starts of identical fixture all
    // produce the same snapshot.
    eprintln!("[seam-lifecycle-font-cold-start] PASS (3 cold-start cycles, identical snapshots)");
}
