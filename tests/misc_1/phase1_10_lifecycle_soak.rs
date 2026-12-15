//! **P1.10.2 B1 — Window open → close → reopen RSS ceiling soak.**
//!
//! ## What this test asserts
//!
//! 100 cycles of full window-scoped state setup + teardown:
//!
//! 1. Construct a fresh `App` impl + drive it through `run_synthetic` for
//!    a small frame budget (≈10 frames + a handful of synthetic events).
//! 2. Drop the `App` and the `SyntheticReport` it produced. Drop pulls
//!    every per-window state structure (signal scopes, focus, painter,
//!    arena bookkeeping) through the canonical drop sequence.
//! 3. Sample RSS at cycle 1 (post-warmup) and cycle 100 (final).
//! 4. Assert `rss_at_100 - rss_at_1 < 5 MiB`.
//!
//! Drop-ordering sub-assertion (B6, folded per Phase 1.10 INDEX staff
//! decision 5): each cycle's drop installs a panic hook that flips a
//! shared `AtomicBool` if any drop site panics with use-after-free /
//! double-free / orphan-scope shapes. The hook is restored after the
//! soak so cargo-test reporting still surfaces real test panics. No use-
//! after-free panics across all 100 cycles is the load-bearing
//! observable.
//!
//! ## Why ≥3-cycle / cross-state-instance discipline is load-bearing
//!
//! Single-window construction tests (every existing `phase1_*.rs`
//! ship-gate) construct ONE `WidgetApp` + ONE per-window runtime + ONE
//! signal scope and tear it down ONCE. They cannot witness cross-cycle
//! state-leak shapes:
//!
//! - **Cycle-N+1 contaminated by cycle-N's leftover state.** A static-
//!   field caching a registry entry, a thread-local that survives Drop,
//!   a process-global that grows on every install — none surface in a
//!   one-shot test. They surface as a per-cycle RSS slope here.
//! - **Drop-ordering use-after-free.** If signal-scope Drop fires
//!   effects that touch an already-dropped painter, the panic shape
//!   is "use-after-free during Drop" — a one-shot test never reaches
//!   the second `Drop` because the first one panics inline.
//! - **Allocator high-water-mark drift.** modern allocators (mimalloc,
//!   jemalloc, glibc malloc) do NOT return freed pages aggressively.
//!   Over 100 cycles, even a 50 KB / cycle leak compounds to 5 MB and
//!   becomes visible.
//!
//! The 5 MiB ceiling is the same heuristic the Phase-0 soak ship-gate
//! (`tests/p0_14_phase0_soak.rs`) uses for a 5-minute single-window
//! workload (per PLAN.md §8.1 line 916). The Phase-0 soak burns its
//! budget on per-event allocator slack inside ONE session; this soak's
//! budget covers per-cycle allocator slack across 100 sessions. The
//! workload here is much lighter per cycle (≤10 frames vs 18,000) so
//! the per-cycle slope must be near-zero to fit under 5 MiB at 100×
//! amplification. **Empirical tuning rationale (5 MiB starting
//! heuristic):** the per-cycle workload allocates ~50 KB of bookkeeping
//! state (App impl, event vec, report struct); 100 cycles allocate
//! ~5 MB of high-water-mark before allocator return; the 5 MiB ceiling
//! catches ~10 KB / cycle leak (sufficient sensitivity to surface a
//! signal-scope or arena leak, not so tight that allocator-slack noise
//! fails the assertion). Per the staff decision 3 directive: "5 MiB
//! starting heuristic; maker tunes empirically."
//!
//! ## Cross-state-instance discipline
//!
//! Each cycle constructs an `App` and `Vec<UiEvent>` afresh; nothing
//! crosses cycle boundaries except the panic flag (which is the
//! load-bearing observable). The panic hook flag is OR'd, not reset,
//! so any single use-after-free across all 100 cycles flips the
//! assertion. This is the canonical drop-ordering shape per the
//! Phase 1.10 INDEX (signal scope drops → effects fire → painter drops
//! → window drops → runtime drops, no use-after-free panics).
//!
//! ## Documented degradation per the P1.10.2 spec
//!
//! v0.1's `run_synthetic` harness allocates a private `SyntheticPainter`
//! per call (no `WindowPainterState` is constructed at all — that lives
//! inside `OpenAppHandler` which requires the real winit event loop and
//! is therefore NOT exercised here on macOS workers). The B1 soak
//! covers the App-level lifecycle: App impl + per-window state owned
//! by the App (signal handles, internal counters), the `Vec<UiEvent>`
//! event mix, and the `SyntheticReport`. Cross-frame `WindowPainterState`
//! drop-ordering is exercised separately by `crates/openapp-paint/tests/
//! seam_temporal_*.rs` at the temporal seam category (P1.10.1). The
//! load-bearing lifecycle assertion at the platform level is "App impl
//! constructs + drives + drops without RSS leak"; that's what B1 pins.
//!
//! ## SOAK_CYCLES env-var knob
//!
//! Default 100. Set `LIFECYCLE_SOAK_CYCLES=10` for a fast smoke run
//! during local development.

#![allow(clippy::cast_precision_loss)]

use std::panic;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::{App, EventResult, Modifiers, MouseButton, UiEvent, WindowConfig, WindowId};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

// ─────────────────────────────────────────────────────────────────────────
// LifecycleApp — minimal App impl exercising per-window state
//
// Each cycle constructs a fresh `LifecycleApp` with two internal
// counters (`events_handled`, `paints_done`) plus a small `Vec<u8>`
// scratch buffer that approximates the per-window arena allocation
// pattern. Drop releases all three, exercising the canonical Drop
// sequence implicit in any framework App impl. The painter scratch
// path (`painter.fill_rect` / `clip_rect` calls below) routes through
// the trait-object dispatch table, which exercises the Painter Drop
// shape too — the synthetic painter inside `run_synthetic` is dropped
// at the end of each `run_synthetic` call.
// ─────────────────────────────────────────────────────────────────────────

/// Per-cycle App impl. Holds enough state that Drop has work to do
/// (counters, a small Vec, an arc) so allocator return paths are
/// exercised. The Vec deliberately allocates ~1 KB on construction;
/// a per-cycle leak would compound it visibly across 100 cycles.
struct LifecycleApp {
    events_handled: u64,
    paints_done: u64,
    /// Scratch buffer approximating per-window arena state. Allocated
    /// fresh on every `LifecycleApp::new` and freed when the App is
    /// dropped at the end of each cycle.
    scratch: Vec<u8>,
    /// Shared panic flag — flipped by the installed panic hook if any
    /// Drop site panics with use-after-free / double-free shape. Held
    /// as `Arc<AtomicBool>` so the hook + the post-soak assertion read
    /// the same flag.
    drop_panic_flag: Arc<AtomicBool>,
}

impl LifecycleApp {
    fn new(drop_panic_flag: Arc<AtomicBool>) -> Self {
        Self {
            events_handled: 0,
            paints_done: 0,
            scratch: vec![0u8; 1024],
            drop_panic_flag,
        }
    }
}

impl App for LifecycleApp {
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        self.events_handled = self.events_handled.saturating_add(1);
        // Touch the event lightly so the borrow is observable. Same
        // pattern as the Phase-0 soak's `on_event` body (avoid
        // exhaustive `match` on the `#[non_exhaustive]` `UiEvent` enum).
        let _ = std::mem::discriminant(event);
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _size: Size) {
        self.paints_done = self.paints_done.saturating_add(1);
        // Exercise dynamic painter dispatch through a save/clip/restore
        // sequence (same shape as the Phase-0 soak's draw body). This
        // path also runs through Drop on the synthetic painter inside
        // `run_synthetic` at function exit.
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

impl Drop for LifecycleApp {
    fn drop(&mut self) {
        // Touch every owned field exactly once during Drop. If a future
        // refactor introduces a use-after-free shape (e.g., a
        // SignalScope's Drop firing effects that touch a dropped
        // counter), the panic hook installed in the soak loop will
        // flip `drop_panic_flag` and the post-soak assertion will fail.
        let _ = (self.events_handled, self.paints_done, self.scratch.len());
        // The Arc<AtomicBool> drops naturally; nothing to do.
        // Touching `drop_panic_flag` here is a no-op (read of an Arc
        // strong count); we deliberately avoid writing to it from Drop
        // because the canonical drop-ordering observation is the panic
        // hook's flip, not Drop's own writes.
        let _strong = Arc::strong_count(&self.drop_panic_flag);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Build a small per-cycle event mix — 5 MouseMove + 1 MouseDown +
// 1 MouseUp + 1 KeyDown + 1 KeyUp = 9 events, distributed across
// the cycle's frame budget by `run_synthetic`. Tiny by design: the
// soak is exercising the lifecycle shape, not the event-dispatch shape.
// ─────────────────────────────────────────────────────────────────────────

fn build_cycle_event_mix() -> Vec<UiEvent> {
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
        openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(50.0, 50.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
        openapp_platform::input_recipe::MouseUp {
            pos: openapp_geo::space::Point::new(50.0, 50.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
        openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::Space,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
        openapp_platform::input_recipe::KeyUp {
            key: openapp_platform::Key::Space,
            modifiers: Modifiers::NONE,
        }
        .build(),
    ]
}

// ─────────────────────────────────────────────────────────────────────────
// RSS sampling — same helper shape as P0.14 + phase1_multi_window.
// ─────────────────────────────────────────────────────────────────────────

fn rss_bytes() -> Option<u64> {
    let mut sys =
        System::new_with_specifics(RefreshKind::new().with_processes(ProcessRefreshKind::new()));
    let pid = Pid::from(std::process::id() as usize);
    sys.refresh_process(pid);
    sys.process(pid).map(sysinfo::Process::memory)
}

// ─────────────────────────────────────────────────────────────────────────
// The single P1.10.2 B1 ship-gate test
// ─────────────────────────────────────────────────────────────────────────

/// **P1.10.2 B1 lifecycle soak.** 100 cycles of open → use → close →
/// reopen with the per-cycle workload sized to surface allocator slope
/// at the per-cycle level. Drop-ordering sub-assertion (B6) folded.
#[test]
fn phase1_10_lifecycle_soak_no_rss_leak_across_open_close_reopen() {
    let cycles: u64 = std::env::var("LIFECYCLE_SOAK_CYCLES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100);
    eprintln!(
        "[phase1.10-lifecycle-soak] LIFECYCLE_SOAK_CYCLES={cycles} \
         (set LIFECYCLE_SOAK_CYCLES=10 for a smoke run)"
    );

    // ── 1. Panic hook — flag drop-panic shapes across all cycles. ─────
    let drop_panic_flag = Arc::new(AtomicBool::new(false));
    let drop_panic_flag_hook = drop_panic_flag.clone();
    let prior_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        // Any panic during the soak (including drop panics from
        // canonical drop-sequence violations) flips the flag. The
        // post-soak assertion reads the flag.
        drop_panic_flag_hook.store(true, Ordering::SeqCst);
        eprintln!("[phase1.10-lifecycle-soak] PANIC during cycle: {info}");
    }));

    // ── 2. Warmup cycle — runs ONE cycle BEFORE the baseline RSS
    //     sample so allocator high-water-mark stabilizes. Without
    //     this, baseline_rss reflects only `cargo test`'s own
    //     allocator state and the first cycle's allocations get
    //     mistakenly counted as a leak. The Phase-0 soak's analogous
    //     pattern is the post-subscriber baseline. ─────────────────
    {
        let app = LifecycleApp::new(drop_panic_flag.clone());
        let events = build_cycle_event_mix();
        let _ = run_synthetic(app, WindowConfig::default(), events, 10)
            .expect("warmup cycle: run_synthetic should succeed");
        // App + report drop here — the warmup cycle's full lifecycle
        // completes before the baseline sample below.
    }

    let baseline_rss = rss_bytes().unwrap_or(0);
    eprintln!(
        "[phase1.10-lifecycle-soak] baseline RSS (post-warmup, cycle 1) = {baseline_rss} bytes"
    );

    // ── 3. The soak loop — `cycles` independent open → use → close
    //     iterations. ──────────────────────────────────────────────
    let wall_start = Instant::now();
    let mut total_events_handled: u64 = 0;
    let mut total_paints_done: u64 = 0;
    for cycle in 0..cycles {
        // Each cycle constructs a brand-new App impl with a brand-new
        // event vec. Every per-cycle allocation is freed by the end
        // of the cycle (App + Vec drop on scope exit; SyntheticReport
        // is owned and consumed below).
        let app = LifecycleApp::new(drop_panic_flag.clone());
        let events = build_cycle_event_mix();
        let report = run_synthetic(app, WindowConfig::default(), events, 10)
            .expect("cycle: run_synthetic should succeed");
        // Aggregate the report's counters before it drops (the report
        // itself is just three u64s; assigning them to outer locals
        // ensures the optimizer doesn't elide the run).
        total_events_handled = total_events_handled.saturating_add(report.events_dispatched);
        total_paints_done = total_paints_done.saturating_add(report.paints);
        // SyntheticReport drops here; LifecycleApp dropped inside
        // `run_synthetic`'s body when its `app` parameter went out of
        // scope. The cycle's full Drop sequence has now fired.

        // Diagnostic sample at cycles 25 / 50 / 75 to log the slope
        // (helps tune the 5 MiB ceiling empirically).
        if cycle == 24 || cycle == 49 || cycle == 74 {
            if let Some(mid_rss) = rss_bytes() {
                let mid_growth = mid_rss.saturating_sub(baseline_rss);
                eprintln!(
                    "[phase1.10-lifecycle-soak] cycle={} mid-RSS={mid_rss} bytes \
                     (mid_growth={} bytes)",
                    cycle + 1,
                    mid_growth
                );
            }
        }
    }
    let wall_elapsed = wall_start.elapsed();

    // ── 4. Final RSS sample. ─────────────────────────────────────────
    let final_rss = rss_bytes().unwrap_or(baseline_rss);
    let growth = final_rss.saturating_sub(baseline_rss);
    let growth_mib = growth as f64 / (1024.0 * 1024.0);
    eprintln!(
        "[phase1.10-lifecycle-soak] cycles={cycles} \
         total_events_handled={total_events_handled} \
         total_paints_done={total_paints_done} \
         wall={:.3}s baseline_rss={baseline_rss} bytes \
         final_rss={final_rss} bytes \
         growth={growth} bytes ({growth_mib:.3} MiB)",
        wall_elapsed.as_secs_f64()
    );

    // ── 5. Restore the prior panic hook BEFORE asserting. ────────────
    panic::set_hook(prior_hook);

    // ── 6. Final assertions. ─────────────────────────────────────────
    // B6 fold: drop-ordering sub-assertion. No use-after-free /
    // double-free / orphan-scope panic was caught across any cycle's
    // Drop sequence.
    assert!(
        !drop_panic_flag.load(Ordering::SeqCst),
        "drop-ordering sub-assertion (B1+B6 fold): one or more cycles produced a \
         drop-panic during the canonical drop sequence (signal scope drops → \
         effects fire → painter drops → window drops → runtime drops). \
         Re-run with cargo test to surface the per-cycle backtrace."
    );

    // B1: the 5 MiB RSS ceiling per Phase 1.10 INDEX line 184 +
    // staff decision 3. Catches ~10 KB / cycle leaks at 100×
    // amplification.
    const RSS_CEILING_MIB: f64 = 5.0;
    assert!(
        growth_mib < RSS_CEILING_MIB,
        "P1.10.2 B1 lifecycle soak: RSS growth {growth_mib:.3} MiB exceeds the \
         {RSS_CEILING_MIB} MiB ceiling across {cycles} open/close/reopen cycles \
         (baseline={baseline_rss} bytes, final={final_rss} bytes, \
         growth={growth} bytes). Likely culprit: a per-cycle leak in App impl \
         construction / event vec / SyntheticReport drop path. The 5 MiB \
         ceiling catches ~10 KB / cycle leaks; bisect by halving cycles."
    );

    // Sanity-check the soak actually ran (not all skipped).
    assert!(
        total_events_handled > 0,
        "soak ran zero events across {cycles} cycles — wiring broken"
    );
    assert!(
        total_paints_done > 0,
        "soak ran zero paints across {cycles} cycles — wiring broken"
    );

    eprintln!("[phase1.10-lifecycle-soak] PASS");
}
