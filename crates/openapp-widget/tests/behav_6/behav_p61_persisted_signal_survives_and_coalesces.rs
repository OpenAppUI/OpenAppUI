//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL witness — Phase 6.1 (App Primitives) §D-B2 `persist_signal`
//! ════════════════════════════════════════════════════════════════════════
//!
//! Authored at EXECUTION (card p61-08) now that `persist_signal` exists. This
//! is the band-aid-immune downstream observable the source-presence gate
//! (`spec_red_p61_persisted_signal.rs`) is necessary-but-NOT-sufficient for: it
//! drives the PRODUCTION path (load-on-construct + debounced-flush via the B4
//! `timeout` wheel + the on-disk `Preferences` store) and asserts REAL state —
//! a value read back through a brand-new `Signal` seeded from the on-disk file,
//! and the COUNT of armed flush entries in the timer registry — NEVER a return
//! value, a trace, or a deadline proxy (AP#15 T7).
//!
//! Registry: docs/build/phase6.1-AppPrimitives/INDEX.md (behavioral table, card
//! p61-08). Card: docs/build/phase6.1-AppPrimitives/p61-08-persisted-signal-reactive-wrapper.md.
//! Binding decisions: DECISIONS.md §D-B2 (depends on §D-C3 + §D-B4).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The two band-aid-immune observables
//! ────────────────────────────────────────────────────────────────────────
//!
//! **(1) Survives reload (REAL on-disk persistence).** On a FIRST runtime,
//! `let s = persist_signal("unit", "C")`; `s.set("F")`; drive the signal-graph
//! flush + the B4 debounce wheel PAST `delay` so the deferred flush actually
//! writes to disk. Then in a SECOND, fresh runtime (a NEW `WidgetApp` + its own
//! signal graph) under the SAME ambient app id + SAME on-disk path:
//! `let s2 = persist_signal("unit", "C")` — assert `s2.get() == "F"` (the
//! persisted value, NOT the `"C"` default). The observable is the value read back
//! through a brand-NEW `Signal` seeded from the on-disk file — not the first
//! signal's in-memory state.
//!
//! **(2) Coalesced flush (REAL armed-entry count).** A rapid burst
//! `s.set(v1); s.set(v2); s.set(v3)` with NO tick crossing `delay` between the
//! sets must leave EXACTLY ONE armed one-shot in the timer registry (the
//! cancel-and-replace drop-prior-pending-flush wiring), NOT one per `.set()`. The
//! armed-entry count is band-aid-immune: `Signal::set`'s value-coalescing cannot
//! hide the COUNT of registered timer entries. Then a single tick past `delay`
//! flushes ONCE and the on-disk value decodes to the LAST burst value (v3),
//! proving the single coalesced flush carried the last value.
//!
//! Deterministic clock: a bare MAIN `Runtime` (no occlusion / power-pause) ticked
//! via `Runtime::advance_intervals_at(now)` — the firing tick calls
//! `SignalRuntime::flush()` internally so the deferred disk flush settles within
//! the tick. NO real sleep.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay (verified live by the exec maker; restored after)
//! ────────────────────────────────────────────────────────────────────────
//!
//! - DROP the debounced-flush wiring in `persist_signal` (make it seed-from-disk
//!   but never write back — e.g. early-`return sig` before the effect): observable
//!   (1) RE-REDs — `s2.get()` reads `"C"` (the default), the `"F"` set never
//!   reached disk. Restoring the flush re-greens it.
//! - REVERT the cancel-and-replace (drop the `*pending = None` before arming, so
//!   each `.set()` arms a SURVIVING `timeout`): observable (2) RE-REDs — the
//!   post-burst armed-entry count is 3, not 1. Restoring re-greens it.
//! GREEN ⇔ the load-seed AND the debounced (coalesced) flush are both wired.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Hermetic + main-thread-pinned
//! ────────────────────────────────────────────────────────────────────────
//!
//! The disk round-trip is hermetic via a UNIQUE per-test app id rooted at the
//! REAL `app_data_dir` path (`~/Library/Application Support/<app_id>/`, the
//! production path) — keyed by pid + test name so concurrent tests do not collide
//! — and the directory is cleaned up on `Drop`. macOS, Windows and Linux (the supported app-directory hosts). Touches the `openapp-signals` main-thread runtime, so it
//! runs on the singleton-worker thread pin (`on_main`) to dodge the
//! `task_7cb0d392` cross-thread `assert_main_thread` flake.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use openapp_platform::WindowId;
use openapp_widget::{persist_signal, set_current_app_id, PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin (mirrors the about_to_wait timer tests) ────────

use openapp_test_worker::on_main;

// ── Clean-runtime-per-test isolation (HARNESS-thread only) ─────────────────────
//
// Both `#[test]`s in this file run on the SAME singleton worker thread (above),
// so they share the worker's process-global `openapp-signals` runtime. The
// PRODUCTION `persist_signal` (reactive.rs) homes its flush-bridge in the
// never-disposed root scope via `root_effect(...)` + `std::mem::forget(...)`, so
// a test's flush effect LINGERS on the worker after that test returns. Under the
// DEFAULT (multi-thread) cargo runner the two test bodies still execute one at a
// time on the worker, but whichever runs SECOND inherits the first test's
// forgotten effect + any residual dirty/armed state in the shared runtime — which
// perturbs the second test's global `SignalRuntime::flush()` ordering and the
// armed-flush COUNT it asserts (the `task_7cb0d392` cross-contamination class).
// This is a TEST-HARNESS isolation defect only; production behavior is correct.
//
// Two harness-only levers, applied at the TOP of each body (NO assertion change):
//
//   1. SERIALIZE — a process-global gate so the two `#[test]`s never overlap
//      their dispatch/drain sequences onto the shared worker + global runtime.
//      Held across the whole `on_main` round-trip so each test's signal lifecycle
//      runs strictly atomically with respect to the other.
//   2. CLEAN RUNTIME — drain the shared signals runtime to quiescence (and clear
//      any pending widget-dirty) so a PRIOR test's lingering forgotten flush
//      effect + armed-timer residue cannot leak into THIS test's order-dependent
//      armed-entry-count / reload assertions. The drain only flushes the global
//      reactive graph to idle; it changes nothing the test itself observes.

/// Process-global serial gate. A `#[test]` acquires this on the calling cargo
/// test-thread BEFORE entering `on_main`, holding it until the body returns, so
/// the two tests' signal lifecycles never interleave on the shared worker.
fn serial_gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

/// Drain the worker thread's shared `openapp-signals` runtime to quiescence and
/// clear any pending widget-dirty, so this test starts from a clean global
/// reactive graph regardless of what a prior test on the same worker forgot into
/// the root scope. Call FIRST inside the `on_main` body (i.e. ON the worker
/// thread where the runtime lives). Bounded to avoid spinning on a (impossible
/// here) cyclic graph.
fn drain_shared_runtime_to_quiescence() {
    use openapp_signals::SignalRuntime;
    for _ in 0..64 {
        if !SignalRuntime::has_pending() {
            break;
        }
        SignalRuntime::flush();
    }
    // Drop any widget-dirty entries a lingering prior-test effect enqueued.
    SignalRuntime::clear_pending_widget_dirty();
}

/// Run `body` on the singleton worker thread (signals-runtime pin) under the
/// process-global serial gate, with the shared runtime drained to quiescence
/// FIRST. The combination makes both this file's tests deterministic regardless
/// of order / parallelism — harness-thread only, no assertion change.
fn serialized_isolated<F>(body: F)
where
    F: FnOnce() + Send + 'static,
{
    // Hold the gate for the whole worker round-trip: the two tests' lifecycles
    // are strictly non-overlapping. (Poison-tolerant: a panicking test still
    // surfaces its panic below — the gate is informational ordering, not a lock
    // over shared *mutable* data, so an inherited poison must not mask the real
    // assertion failure.)
    let _gate = serial_gate().lock().unwrap_or_else(|e| e.into_inner());
    on_main(move || {
        drain_shared_runtime_to_quiescence();
        body();
    });
}

// ── Inert widget body — contributes nothing to the wake / tick decision ────────

struct InertBody;

impl Renderable for InertBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn fresh_app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(InertBody))
}

// ── Hermetic per-test app-id scratch, rooted at the REAL app_data_dir ──────────

// LNX-APPDIR (lsvc-02): drives the real app_data_dir, which has no Linux (XDG) arm yet
struct AppIdScratch {
    app_id: String,
}

// LNX-APPDIR (lsvc-02): drives the real app_data_dir, which has no Linux (XDG) arm yet
impl AppIdScratch {
    fn new(test_name: &str) -> Self {
        Self {
            app_id: format!("openapp.p61-08.behav.{}.{}", std::process::id(), test_name),
        }
    }
    fn app_id(&self) -> &str {
        &self.app_id
    }
    fn dir(&self) -> PathBuf {
        openapp_platform_services::app_data_dir(&self.app_id)
            .expect("app_data_dir should succeed with $HOME set")
    }
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
impl Drop for AppIdScratch {
    fn drop(&mut self) {
        if let Ok(dir) = openapp_platform_services::app_data_dir(&self.app_id) {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Build the persisted signal, set a new value, pump the flush + drive the wheel
/// past the debounce delay so the set actually reaches disk — all inside ONE
/// fresh runtime's scope. The runtime/app are dropped at the end of the block, so
/// the ONLY state that crosses to the next runtime is on disk.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn first_runtime_set_unit_to_f() {
    let mut app = fresh_app();
    let construct = Instant::now();

    {
        let rt = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new");
        rt.scope_run(|| {
            let s = openapp_signals::Signal::new("C".to_string());
            persist_signal("unit", &s);
            // The just-loaded seed is "C" (no prior on-disk value).
            assert_eq!(
                s.get(),
                "C".to_string(),
                "[p61-08 / B2b] a first-run persist_signal with no on-disk entry \
                 must seed from `default`"
            );
            s.set("F".to_string());
        });
    }

    // Re-run the debounce/flush effect (arm the flush one-shot for "F").
    openapp_signals::SignalRuntime::flush();

    // Drive the timer wheel PAST the debounce delay so the surviving flush
    // one-shot fires → Preferences::set_str("unit","F") → atomic write to disk.
    {
        let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
        let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
    }
    openapp_signals::SignalRuntime::flush();
    // `app` (and its runtime + signal graph) drops here — only the disk persists.
}

/// **Observable (1): the set value SURVIVES a fresh-runtime reload (REAL on-disk
/// persistence).** A `.set("F")` on a FIRST runtime is read back as `"F"` (NOT the
/// `"C"` default) by a `persist_signal` constructed in a SECOND, fresh runtime
/// under the same ambient app id — proving the value travelled to disk and was
/// re-loaded, not that the first signal's in-memory state leaked.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn set_value_survives_a_fresh_runtime_reload_from_disk() {
    serialized_isolated(|| {
        let scratch = AppIdScratch::new("survives");
        set_current_app_id(scratch.app_id()).expect("a valid application id");

        // FIRST runtime: set "unit" → "F" and flush it to disk.
        first_runtime_set_unit_to_f();

        // The on-disk preferences file now exists under the app dir (the flush
        // genuinely wrote — a concrete on-disk artifact, not a return value).
        assert!(
            scratch.dir().join("preferences.kv").exists(),
            "[p61-08 / B2b] the debounced flush must have written the Preferences \
             file to disk under app_data_dir(app_id); none found. AP#18: dropping \
             the flush wiring leaves no file and the value cannot survive a reload."
        );

        // SECOND, fresh runtime: a brand-new persist_signal seeded from the
        // on-disk file must read back "F", NOT the "C" default.
        let reloaded = {
            let mut app2 = fresh_app();
            let rt = app2.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            rt.scope_run(|| {
                let s = openapp_signals::Signal::new("C".to_string());
                persist_signal("unit", &s);
                s.get()
            })
        };
        assert_eq!(
            reloaded,
            "F".to_string(),
            "[p61-08 / B2b] a persist_signal in a FRESH runtime must seed from the \
             value persisted by the FIRST runtime ('F'), NOT the 'C' default — the \
             band-aid-immune on-disk-persistence observable. AP#18: revert the \
             debounced-flush wiring → this reads 'C' → RE-RED."
        );
    });
}

/// **Observable (2): a rapid `.set()` burst COALESCES to exactly ONE flush
/// carrying the LAST value.** After a 3-set burst exactly ONE armed flush one-shot
/// remains in the timer registry (cancel-and-replace), and a single tick past the
/// delay flushes ONCE so the on-disk value decodes to the LAST burst value — NOT a
/// per-`.set()` flush.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn rapid_set_burst_coalesces_to_one_flush_carrying_last_value() {
    serialized_isolated(|| {
        let scratch = AppIdScratch::new("coalesce");
        set_current_app_id(scratch.app_id()).expect("a valid application id");

        let mut app = fresh_app();
        let construct = Instant::now();

        // Record the set value through a Cell so the test can cross-check the
        // last-written value independently of disk (an in-test REAL observable).
        let last_set: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));

        let s = {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(|| {
                let s = openapp_signals::Signal::new("none".to_string());
                persist_signal("city", &s);
                s
            })
        };
        // Settle the construction-time flush arm (the seed write).
        openapp_signals::SignalRuntime::flush();

        // ── BURST: three sets with NO tick crossing the delay between them ──
        // Each `.set()` re-runs the persist_signal flush effect, which CANCELS
        // the prior pending flush one-shot and arms a fresh `timeout`. So after the
        // burst exactly ONE flush one-shot is armed (for the last value).
        for v in ["NYC", "LDN", "TYO"] {
            s.set(v.to_string());
            *last_set.borrow_mut() = v.to_string();
            openapp_signals::SignalRuntime::flush();
        }

        // ── CANCEL-AND-REPLACE discriminator (band-aid-immune, coalescing-
        // independent): after the burst there must be EXACTLY ONE armed one-shot
        // registered — persist_signal dropped the prior pending TimerHandle
        // before arming each fresh flush. Reverting the cancel-and-replace wiring
        // leaves one entry PER set (≥3 from the burst). `Signal::set`
        // value-coalescing cannot hide the entry COUNT. AP#18: revert
        // cancel-and-replace → this is >1 → RE-RED.
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert_eq!(
                rt.interval_registry_len_for_test(),
                1,
                "[p61-08 / B2b] after a 3-set persist_signal burst EXACTLY ONE \
                 flush one-shot must remain registered (cancel-and-replace dropped \
                 the prior pending TimerHandle on each change). More than one means \
                 each set armed a SURVIVING flush — AP#18 revert of the \
                 cancel-and-replace wiring RE-REDs here."
            );
        }

        // ── Single tick PAST the delay → the surviving flush one-shot fires ONCE
        // → Preferences::set_str("city", "TYO") → atomic write to disk. ──
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
        }
        openapp_signals::SignalRuntime::flush();

        // The single coalesced flush carried the LAST burst value. A FRESH load
        // reads it back from disk (band-aid-immune — crosses disk).
        let reloaded = openapp_platform_services::Preferences::load(scratch.app_id())
            .expect("a current-format preferences store")
            .get_str("city");
        assert_eq!(
            reloaded,
            Some("TYO".to_string()),
            "[p61-08 / B2b] the single coalesced flush must carry the LAST burst \
             value ('TYO'), read back from disk. Got {reloaded:?}. The Cell-recorded \
             last set was {:?}.",
            last_set.borrow()
        );

        // FIRE-ONCE discriminator: after the surviving flush one-shot fired, its
        // entry flipped period=None, so the registry reports NO armed entry — the
        // debounce settled and will not re-flush. (Reverting the fire-once arm
        // would leave it armed → AP#18 RE-RED.)
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            assert!(
                !rt.interval_registry_has_armed_for_test(),
                "[p61-08 / B2b] after the persist_signal flush one-shot fires, no \
                 timer entry must remain ARMED (the fire-once arm set period=None). A \
                 still-armed entry means it re-anchored like an interval."
            );
        }
    });
}
