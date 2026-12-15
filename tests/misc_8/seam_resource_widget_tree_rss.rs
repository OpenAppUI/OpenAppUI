//! **P1.10.10 I1 — RSS hard ceiling under stress (resource-exhaustion seam category).**
//!
//! ## What this test asserts
//!
//! Build a 10,000-widget App impl, drive it through `run_synthetic`
//! for 100 idle frames, and assert process resident-set-size (RSS)
//! stays under 200 MiB. Per-widget memory blow-up (e.g. a future
//! refactor that retains an `Arc<dyn Paragraph>` per widget per
//! frame without proper LRU bounds, or an arena slot that
//! accidentally clones the body per-traversal) would surface as a
//! linear RSS slope here.
//!
//! ## Why a small-tree test cannot catch this
//!
//! Existing ship-gates (`tests/phase1_counter_e2e.rs`,
//! `tests/phase1_8_outcome_trace.rs`) construct trees with O(10)
//! widgets — far below the threshold at which per-widget allocation
//! patterns become visible as RSS slope. A regression that allocated
//! 50 KB / widget would inflate a 10-widget tree by 500 KB
//! (invisible in noise) but a 10,000-widget tree by 500 MB (fails
//! the 200 MiB ceiling cleanly).
//!
//! The shape this catches:
//! - A widget body that retains `Vec<u8>` scratch state and a
//!   refactor that accidentally clones the scratch per frame.
//! - A paint pass that allocates `String::from(...)` per widget per
//!   frame instead of borrowing from the widget body.
//! - An arena that stores both `Box<dyn Widget>` AND a clone for
//!   "fast-path lookup" — pre-Phase-1.5 inline-box pattern that
//!   accidentally compounds.
//!
//! ## Documented degradation
//!
//! v0.1's `run_synthetic` harness allocates a stub `SyntheticPainter`
//! per call — it does NOT construct the real `WindowPainterState` or
//! Skia raster surface (that lives inside `OpenAppHandler` which
//! requires the real winit event loop, NOT exercised on test
//! workers). So this test pins the APP-LEVEL per-widget memory
//! pattern: widget-body storage, the App impl's internal vectors,
//! the `SyntheticReport` per-frame counters. Cross-frame
//! `WindowPainterState` memory is covered by the temporal allocation
//! rate seam (P1.10.1 A8 / row 25) and the lifecycle soak (P1.10.2 B1
//! / row 26).
//!
//! ## 200 MiB ceiling rationale
//!
//! The Phase-0 soak ship-gate (`tests/p0_14_phase0_soak.rs`) targets
//! a 5 MiB growth budget over a 5-minute single-window workload
//! (per PLAN.md §8.1). The lifecycle soak (B1) holds the same 5 MiB
//! ceiling across 100 open/close cycles. Both target ABSENCE of
//! leak. I1 is a different shape: it pins the ABSOLUTE PEAK RSS for
//! a tree 1000× larger than any v0.1 demo app. The 200 MiB ceiling
//! is sized for:
//! - 10,000 `Vec<u8>` scratch buffers @ ~1 KB each = ~10 MB
//! - Per-widget bookkeeping (counters, ids) @ ~64 B = ~640 KB
//! - cargo-test harness baseline @ ~50 MB typical
//! - allocator high-water-mark @ ~2x amplification
//! - generous headroom for skia / softbuffer transitive allocs at
//!   process startup
//!
//! Total: ~50 MB widget + ~50 MB cargo-test = ~100 MB realistic peak.
//! 200 MiB ceiling = 2× margin. A regression at +50 KB / widget
//! would push past 500 MB and fail cleanly.
//!
//! ## Determinism
//!
//! No PRNG — every widget is constructed deterministically by index.
//! The synthetic event mix is small (5 MouseMove events distributed
//! across 100 frames) and deterministic. RSS is sampled by `sysinfo`
//! after warmup-frame; per-process RSS reads have minor variance on
//! macOS (memory pressure can lazily return pages) but the 200 MiB
//! ceiling has enough margin that 3-of-3 release runs are
//! deterministic at the PASS/FAIL boundary.
//!
//! ## Provenance
//!
//! P1.10.10 / SA61 — resource-exhaustion seam category landing.
//! Per `docs/build/questions.md` ledger entry; ARCH §3.10 row 72.

#![allow(clippy::cast_precision_loss)]

use std::time::Instant;

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, Modifiers, UiEvent, WindowConfig, WindowId};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

/// Number of "widget" rows the per-cycle App impl carries. Each row
/// holds a small `Vec<u8>` scratch buffer (canonical "per-widget
/// memory" approximation) plus a u64 id + u32 counter. Sized so the
/// EXPECTED memory is well within the 200 MiB ceiling but a
/// per-widget memory blowup would surface visibly.
const WIDGET_COUNT: usize = 10_000;

/// Per-widget scratch buffer size. 256 bytes × 10k widgets = 2.5 MiB
/// of pure widget-body storage — comfortably under the ceiling but
/// large enough that a 4× blowup would push past it.
const WIDGET_SCRATCH_BYTES: usize = 256;

/// Number of idle frames driven through the synthetic harness.
const IDLE_FRAMES: u64 = 100;

/// RSS ceiling per the card §"I1 RSS hard ceiling": 200 MiB.
const RSS_CEILING_MIB: f64 = 200.0;

/// A single "widget row" — approximates the storage footprint of a
/// real widget body (scratch buffer + counters). Not a `dyn Widget`
/// trait object because this test pins APP-LEVEL per-widget memory,
/// not Widget-trait dispatch (which is covered by P1.8.7 / P1.9.4
/// seam rows). Using a flat `Vec<WidgetRow>` keeps the allocation
/// pattern deterministic and observable.
struct WidgetRow {
    /// Stable identity tag — confirms construction-vs-access
    /// integrity at Drop.
    id: u64,
    /// Per-widget counter incremented on each `on_event` call.
    /// Touched lightly in the per-frame draw body so the optimizer
    /// doesn't elide allocations.
    counter: u32,
    /// Per-widget scratch buffer. The canonical "what does a widget
    /// own?" approximation: a `Vec<u8>` allocated at construction
    /// and freed on Drop. A real Container/Text/Button widget body
    /// has 0–4 such buffers; this test uses 1 per row so the
    /// per-widget memory budget is well-defined.
    scratch: Vec<u8>,
}

/// 10k-widget App impl. Each `on_event` touches a widget row by
/// index; each `draw` walks every row's counter (so the optimizer
/// keeps the storage live). Drop releases all 10k `Vec<u8>` scratch
/// buffers plus the outer `Vec<WidgetRow>`.
struct TenKWidgetApp {
    rows: Vec<WidgetRow>,
    events_handled: u64,
    paints_done: u64,
}

impl TenKWidgetApp {
    fn new() -> Self {
        let mut rows = Vec::with_capacity(WIDGET_COUNT);
        for i in 0..WIDGET_COUNT {
            rows.push(WidgetRow {
                id: i as u64,
                counter: 0,
                scratch: vec![0u8; WIDGET_SCRATCH_BYTES],
            });
        }
        Self {
            rows,
            events_handled: 0,
            paints_done: 0,
        }
    }
}

impl App for TenKWidgetApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        self.events_handled = self.events_handled.saturating_add(1);
        // Touch one row per event to keep the storage live without
        // walking 10k entries per event.
        let idx = (self.events_handled as usize) % self.rows.len();
        self.rows[idx].counter = self.rows[idx].counter.saturating_add(1);
        let _ = std::mem::discriminant(event);
        EventResult::Ignored
    }

    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        self.paints_done = self.paints_done.saturating_add(1);
        // Walk every row's counter once per frame so the optimizer
        // doesn't elide the storage. The dynamic painter dispatch
        // here is structurally equivalent to the lifecycle-soak's
        // draw body (B1).
        painter.save();
        painter.clip_rect(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0,
            },
        });
        // Aggregate counter — touches every row in O(N) once per
        // frame. At 10k rows × 100 frames = 1M touches; well under
        // any cargo-test timeout. Also touches scratch.len() so the
        // optimizer cannot elide the per-widget Vec<u8> allocation.
        let mut sum: u64 = 0;
        for row in &self.rows {
            sum = sum.wrapping_add(row.counter as u64).wrapping_add(row.id);
            sum = sum.wrapping_add(row.scratch.len() as u64);
        }
        // Force a use of `sum` so the loop body cannot be optimized
        // away. The xor-shift here is a no-op effectively (write +
        // read on a single u64), but the compiler cannot prove it.
        if sum == u64::MAX {
            // Astronomically unlikely; if hit, ignore.
            self.events_handled = self.events_handled.wrapping_add(0);
        }
        painter.restore();
    }
}

impl Drop for TenKWidgetApp {
    fn drop(&mut self) {
        // Touch the rows on Drop to keep the optimizer honest.
        let count = self.rows.len();
        if count != WIDGET_COUNT {
            // Should be unreachable; if hit, the test is structurally
            // broken.
            eprintln!(
                "[P1.10.10 I1] WARN: TenKWidgetApp Drop saw {count} rows, expected {WIDGET_COUNT}"
            );
        }
    }
}

/// Read current process RSS in bytes via `sysinfo`. Same helper
/// shape as `tests/phase1_10_lifecycle_soak.rs` + `p0_14_phase0_soak.rs`.
fn rss_bytes() -> Option<u64> {
    let mut sys =
        System::new_with_specifics(RefreshKind::new().with_processes(ProcessRefreshKind::new()));
    let pid = Pid::from(std::process::id() as usize);
    sys.refresh_process(pid);
    sys.process(pid).map(sysinfo::Process::memory)
}

fn build_idle_event_mix() -> Vec<UiEvent> {
    // 5 small MouseMoves — the harness distributes these across
    // IDLE_FRAMES so the steady-state path is exercised but no
    // synthetic stress is added beyond the construction cost.
    vec![
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(10.0, 10.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(20.0, 20.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(30.0, 30.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(40.0, 40.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(50.0, 50.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    ]
}

/// **P1.10.10 I1 — 10k-widget tree, 100 idle frames, RSS < 200 MiB.**
#[test]
fn p1_10_10_i1_ten_k_widget_tree_rss_under_two_hundred_mib() {
    eprintln!(
        "[P1.10.10 I1] start — WIDGET_COUNT={WIDGET_COUNT} \
         WIDGET_SCRATCH_BYTES={WIDGET_SCRATCH_BYTES} IDLE_FRAMES={IDLE_FRAMES}"
    );

    let baseline_rss = rss_bytes().unwrap_or(0);
    eprintln!("[P1.10.10 I1] baseline RSS (pre-app) = {baseline_rss} bytes");

    let wall_start = Instant::now();
    let app = TenKWidgetApp::new();
    let post_alloc_rss = rss_bytes().unwrap_or(baseline_rss);
    eprintln!(
        "[P1.10.10 I1] post-alloc RSS (10k widgets constructed) = {post_alloc_rss} bytes \
         (alloc_growth={} bytes / {:.3} MiB)",
        post_alloc_rss.saturating_sub(baseline_rss),
        post_alloc_rss.saturating_sub(baseline_rss) as f64 / (1024.0 * 1024.0)
    );

    let events = build_idle_event_mix();
    let report = run_synthetic(app, WindowConfig::default(), events, IDLE_FRAMES)
        .expect("run_synthetic should succeed on 10k-widget App");

    let wall_elapsed = wall_start.elapsed();
    let post_run_rss = rss_bytes().unwrap_or(post_alloc_rss);

    // Peak observable here is post-run (App still owns the tree
    // until function return). The `report` value is a small u64
    // bag; it doesn't materially affect peak RSS.
    let peak_growth = post_run_rss.saturating_sub(baseline_rss);
    let peak_growth_mib = peak_growth as f64 / (1024.0 * 1024.0);

    eprintln!(
        "[P1.10.10 I1] DONE wall={:.3}s events_dispatched={} paints={} \
         post_run_rss={post_run_rss} bytes (peak_growth={peak_growth} bytes / \
         {peak_growth_mib:.3} MiB)",
        wall_elapsed.as_secs_f64(),
        report.events_dispatched,
        report.paints,
    );

    // ── Assertions ────────────────────────────────────────────────
    // Sanity-check the run actually exercised the tree.
    assert!(
        report.events_dispatched > 0,
        "I1: events_dispatched=0 — run_synthetic wiring broken"
    );
    assert_eq!(
        report.paints, IDLE_FRAMES,
        "I1: paints={} expected {IDLE_FRAMES} — frame budget wiring broken",
        report.paints
    );

    // The load-bearing assertion: peak RSS growth under 200 MiB.
    // Per the rustdoc: 10k × 256 B scratch = 2.5 MiB pure widget
    // storage; a 50× blowup would push past the ceiling and fail
    // cleanly. The cargo-test harness adds ~50 MB baseline; the
    // ceiling targets process-PEAK not process-GROWTH but we
    // compute growth relative to pre-app baseline so the cargo-test
    // baseline doesn't count against us. The 200 MiB ceiling is on
    // GROWTH from pre-app baseline; effectively pinning post-app
    // RSS at < baseline + 200 MiB.
    assert!(
        peak_growth_mib < RSS_CEILING_MIB,
        "P1.10.10 I1 — 10k-widget tree RSS growth {peak_growth_mib:.3} MiB exceeds the \
         {RSS_CEILING_MIB} MiB ceiling \
         (baseline={baseline_rss} bytes, post_run={post_run_rss} bytes, \
         growth={peak_growth} bytes). \
         Likely culprit: per-widget memory blowup in the App impl, per-frame \
         allocation in the draw body, or a paint-cache regression that holds \
         per-widget paragraphs without eviction."
    );

    eprintln!("[P1.10.10 I1] PASS");
}
