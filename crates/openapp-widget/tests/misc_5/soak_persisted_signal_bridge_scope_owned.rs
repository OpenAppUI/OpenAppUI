//! ════════════════════════════════════════════════════════════════════════
//! SOAK + BEHAVIORAL witnesses — signal-lifetime refactor card C-4
//! `persist_signal`'s flush bridge is a `root_effect` leaked (via
//! `EffectHandle::persist`) into the never-swept default scope — the exact
//! BUG #06 shape `timer.rs`'s `debounce` already documents and fixed.
//! ════════════════════════════════════════════════════════════════════════
//!
//! # The bug (crates/openapp-widget/src/reactive.rs ~4559/4593)
//!
//! `pub fn persist_signal<T>(key, default) -> Signal<T>` builds its
//! debounced disk-flush BRIDGE effect via `root_effect(move || …)` and then
//! `EffectHandle::persist()`s the handle. `root_effect` (effect.rs) homes the
//! new `ComputationCell { kind: Effect }` in the runtime's `default_scope()` —
//! the never-disposed thread-local scope that NO `SignalScope::drop` ever
//! sweeps. `persist()` neutralizes the handle's own early-dispose, so with the
//! handle homed in the default scope there is NO remaining reclaim path: the
//! effect cell is unreachable for disposal and lives until the thread exits.
//!
//! The old in-source comment claimed the bridge "must outlive any transient
//! build scope so the returned `Signal` keeps persisting". That is WRONG by
//! `persist_signal`'s own construction: the output signal it feeds is
//! `let sig = Signal::new(seed)` — a SCOPE-OWNED cell that dies with the very
//! scope the bridge is (mis-)homed to outlive. When a transient build scope is
//! dropped, `sig` is reclaimed but the default-scope bridge effect survives,
//! leaking one Effect cell per call — identical to BUG #06 (timer.rs:610-680),
//! whose `debounce` fix homes the bridge in the CURRENTLY-ACTIVE scope via
//! `effect(...)` (NOT `root_effect`) so it dies together with the output it
//! feeds, and lives for the whole window lifetime when built under the
//! long-lived per-window runtime scope (`Runtime::scope_run` → `self.scope`).
//!
//! # W4-1 (RED at HEAD): no per-call default-scope leak
//!
//! An app id primed (so the flush bridge is actually created — the no-app-id
//! path returns before minting it), 250× `SignalScope::new().run(||
//! persist_signal("k", 0i64))` + scope drop. A correct `persist_signal`
//! homes its bridge in the (transient) active scope, so each scope drop
//! reclaims that call's bridge effect and `SignalRuntime::effect_count()`
//! returns to (near) baseline. On buggy HEAD each call leaks exactly one
//! Effect cell into the default scope → growth ≈ N (250) ≫ SLACK → RED.
//! (`effect_count()` is the LOAD-BEARING column — an inert leaked effect cell
//! is invisible to flush / edge-count / signal-count witnesses; only the
//! per-kind Effect-cell census catches it. This is the [computation-cell
//! index], NOT a cell-count-only proxy.)
//!
//! # W4-2 (stays GREEN — the false-green guard): scope-owned bridge still fires
//!
//! The fix must not merely DELETE the effect. In ONE held runtime scope (the
//! long-lived per-window `SignalScope` that `Runtime::scope_run` installs),
//! `.set()` a new value then tick the timer wheel PAST
//! `PERSISTED_SIGNAL_FLUSH_DELAY` → the flush lands on disk (read back through
//! a FRESH runtime, a band-aid-immune on-disk observable). If the fix homed
//! the bridge in a scope that dropped before the set/tick, the flush would
//! never fire and this reads the default → RE-RED. [behavior index]
//!
//! # AP#18 revert-replay
//!
//! Revert `effect(...)` → `root_effect(...)` in `persist_signal`: W4-1
//! RE-REDs (growth ≈ 250). W4-2 stays GREEN either way (the bridge fires under
//! the held runtime scope regardless of where it is homed) — it is the
//! not-merely-deleted guard, not the leak discriminator.
//!
//! Touches the `openapp-signals` main-thread-pinned runtime, so every body
//! runs on the `on_main` singleton-worker serializer (dodging the
//! `task_7cb0d392` cross-thread `assert_main_thread` flake — the canonical
//! template from `prove_06_debounce_effect_leak.rs` /
//! `behav_p61_persisted_signal_survives_and_coalesces.rs`).

#![forbid(unsafe_code)]

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_widget::{persist_signal, with_app_id};

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_test_worker::on_main;

/// Process-global serial gate so the two `#[test]`s never interleave their
/// signal lifecycles on the shared worker + global runtime.
fn serial_gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

/// Drain the worker thread's shared `openapp-signals` runtime to quiescence so
/// this test starts from a clean global reactive graph regardless of what a
/// prior test on the same worker left behind (on buggy HEAD the W4-1 leak loop
/// leaves ~250 default-scope effect cells that persist for the thread's life —
/// harmless to W4-2, which counts nothing, but drained for determinism).
fn drain_shared_runtime_to_quiescence() {
    for _ in 0..64 {
        if !SignalRuntime::has_pending() {
            break;
        }
        SignalRuntime::flush();
    }
    SignalRuntime::clear_pending_widget_dirty();
}

/// Number of "persist_signal built inside a transient build scope then
/// navigated away" cycles. On buggy HEAD the leak == this.
const REBUILDS: usize = 250;

/// Bounded-growth slack: the fix returns the Effect-cell count to baseline
/// (growth 0). A tiny constant absorbs incidental, NON-∝-N census jitter; it is
/// orders of magnitude below the buggy ≈250 leak, so the test stays RED on HEAD
/// and GREEN on the fix with a wide margin.
const SLACK: usize = 8;

// ── W4-1 — RED at HEAD: the per-call default-scope bridge leak ────────────────

#[test]
fn persisted_signal_does_not_leak_a_root_effect_per_call() {
    let _gate = serial_gate().lock().unwrap_or_else(|e| e.into_inner());
    on_main(|| {
        drain_shared_runtime_to_quiescence();

        // An app id must be primed or `persist_signal` returns BEFORE minting
        // the flush bridge (the in-memory-only degenerate path) — then the leak
        // column would be vacuous. Primed for the whole body via RAII so it does
        // not bleed into the sibling test on the shared worker.
        with_app_id("openapp.c4.soak.leak", || {
            let baseline_effects = SignalRuntime::effect_count();

            // ── Non-vacuity #1: a single `persist_signal` inside a LIVE scope
            //    mints at least one Effect cell (the flush bridge). Without this
            //    the census would be vacuous and a "no growth" pass meaningless. ──
            {
                let probe_scope = SignalScope::new();
                let minted = probe_scope.run(|| {
                    let before = SignalRuntime::effect_count();
                    let _s = openapp_signals::Signal::new(0i64); persist_signal("probe", &_s);
                    SignalRuntime::effect_count() - before
                });
                assert!(
                    minted >= 1,
                    "C-4 setup: a single `persist_signal()` with an app id primed must mint at \
                     least one Effect computation cell (the internal flush bridge) — got {minted}. \
                     If this is 0 the leak census is vacuous and the witness proves nothing. \
                     (reactive.rs ~4559 `root_effect(...)`)"
                );
                drop(probe_scope);
            }

            // ── Non-vacuity #2 / control: prove a per-build `SignalScope` drop IS
            //    a working reclaim path for a NORMAL scope-owned `effect(...)`.
            //    This rules out "the scope never sweeps" / "the census is
            //    monotonic" as the cause of any residual the persist_signal loop
            //    leaves — isolating the residual to default-scope homing. ──
            {
                let control_before = SignalRuntime::effect_count();
                for _ in 0..REBUILDS {
                    let build_scope = SignalScope::new();
                    build_scope.run(|| {
                        let s = Signal::new(0u32);
                        let s_for_effect = s;
                        let h = guarded_effect(move || {
                            let _ = s_for_effect.get();
                        });
                        // Forget the handle so ONLY the per-build SCOPE owns the
                        // effect — homed in the ACTIVE (droppable) scope via
                        // `effect`, not the default scope via `root_effect`.
                        std::mem::forget(h);
                    });
                    drop(build_scope);
                }
                let control_after = SignalRuntime::effect_count();
                assert!(
                    control_after <= control_before + SLACK,
                    "C-4 control: a scope-owned `effect(...)` in a per-build `SignalScope` MUST be \
                     reclaimed when that scope drops — but the Effect-cell count grew from \
                     {control_before} to {control_after} over {REBUILDS} build/drop cycles. If \
                     THIS control fails the harness (not `persist_signal`) is broken; do not read \
                     the main assertion as a `persist_signal` finding."
                );
            }

            // ── The realistic trigger: a preference-bound field rebuilt on every
            //    navigation. Each rebuild runs construction inside its OWN
            //    per-build `SignalScope`, derives the persisted signal via the
            //    PUBLIC `persist_signal(...)`, then navigates away (scope
            //    dropped). A correct `persist_signal` lets the per-build scope
            //    reclaim its bridge effect; the buggy one homes it in the default
            //    scope so it survives every drop. ──
            let pre_loop_effects = SignalRuntime::effect_count();
            for _ in 0..REBUILDS {
                let build_scope = SignalScope::new();
                build_scope.run(|| {
                    let _persisted = openapp_signals::Signal::new(0i64); persist_signal("k", &_persisted);
                    // (returned Signal goes out of scope at end of this build — the
                    // app navigated away; nothing holds the field alive)
                });
                drop(build_scope);
            }
            let after_effects = SignalRuntime::effect_count();

            let growth = after_effects.saturating_sub(pre_loop_effects);
            assert!(
                growth <= SLACK,
                "C-4 (BUG #06 recurrence) — `persist_signal()` leaks a root_effect per call. \
                 After {REBUILDS} build-persist-navigate-away cycles the live Effect \
                 computation-cell count grew by {growth} (from {pre_loop_effects} to \
                 {after_effects}), which is ∝ N rather than bounded. Each `persist_signal()` \
                 homes its flush bridge via `root_effect(...)` + `EffectHandle::persist()` into the \
                 never-swept default scope (reactive.rs ~4559/4593), so the per-build \
                 `SignalScope` drop cannot reclaim it. EXPECTED on the fix (`effect(...)`): \
                 growth ≈ 0 (≤ {SLACK}). baseline (pre-probe) effect_count was {baseline_effects}."
            );
        }).expect("a valid application id");
    });
}

// ── W4-2 — GREEN guard: the scope-owned bridge STILL flushes to disk ──────────
//
// Proves the fix does not merely delete the effect: under a HELD long-lived
// runtime scope the bridge still fires and the debounced write lands on disk.
// macOS-only (where `app_data_dir` — the real Preferences store path — is wired
// this phase), mirroring the existing `persist_signal` behavioral witness.

#[cfg(target_os = "macos")]
mod flush_still_lands {
    use super::{drain_shared_runtime_to_quiescence, on_main, serial_gate};

    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use openapp_platform::WindowId;
    use openapp_widget::{
        persist_signal, set_current_app_id, PaintCtx, Renderable, Widget, WidgetApp,
    };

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

    /// Hermetic per-test app-id scratch, rooted at the REAL `app_data_dir`,
    /// keyed by pid so concurrent runs do not collide; cleaned up on `Drop`.
    struct AppIdScratch {
        app_id: String,
    }
    impl AppIdScratch {
        fn new() -> Self {
            Self {
                app_id: format!("openapp.c4.behav.{}.flush-lands", std::process::id()),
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
    impl Drop for AppIdScratch {
        fn drop(&mut self) {
            if let Ok(dir) = openapp_platform_services::app_data_dir(&self.app_id) {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }

    /// W4-2: in ONE held runtime scope, `.set()` then tick past
    /// `PERSISTED_SIGNAL_FLUSH_DELAY` → the scope-owned flush bridge fires and
    /// the value lands on disk (read back through a FRESH runtime). This is the
    /// not-merely-deleted guard: it stays GREEN before AND after the C-4 flip.
    #[test]
    fn scope_owned_bridge_still_flushes_to_disk() {
        let _gate = serial_gate().lock().unwrap_or_else(|e| e.into_inner());
        on_main(|| {
            drain_shared_runtime_to_quiescence();

            let scratch = AppIdScratch::new();
            set_current_app_id(scratch.app_id()).expect("a valid application id");
            // Start from a clean slate on disk (a prior aborted run may have left
            // the file); the seed load must fall back to the default.
            let _ = std::fs::remove_dir_all(scratch.dir());

            // FIRST runtime: build the persisted signal under the long-lived
            // per-window scope, set a new value, and drive the debounce wheel
            // past the delay so the surviving flush one-shot writes to disk.
            {
                let mut app = fresh_app();
                let construct = Instant::now();
                {
                    let rt = app
                        .runtime_mut(WindowId::MAIN)
                        .expect("MAIN runtime registered by WidgetApp::new");
                    rt.scope_run(|| {
                        let s = openapp_signals::Signal::new("C".to_string());
                        persist_signal("units", &s);
                        assert_eq!(
                            s.get(),
                            "C".to_string(),
                            "C-4 W4-2: a first-run persist_signal with no on-disk entry must \
                             seed from `default`"
                        );
                        s.set("F".to_string());
                    });
                }
                // Re-run the flush effect (arm the flush one-shot for "F").
                openapp_signals::SignalRuntime::flush();
                // Tick PAST the debounce delay → the flush one-shot fires → write.
                {
                    let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
                    let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
                }
                openapp_signals::SignalRuntime::flush();
                // `app` (runtime + per-window scope) drops here — only disk persists.
            }

            // The flush genuinely wrote a concrete on-disk artifact.
            assert!(
                scratch.dir().join("preferences.kv").exists(),
                "C-4 W4-2: the scope-owned debounced flush must have written the Preferences \
                 file to disk under app_data_dir(app_id); none found. If the fix homed the \
                 bridge in a scope that dropped before the set/tick, the flush never fired."
            );

            // SECOND, fresh runtime: a brand-new persist_signal seeded from the
            // on-disk file must read back "F", NOT the "C" default — proving the
            // scope-owned bridge fired and the value reached disk.
            let reloaded = {
                let mut app2 = fresh_app();
                let rt = app2.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
                rt.scope_run(|| {
                    let s = openapp_signals::Signal::new("C".to_string());
                    persist_signal("units", &s);
                    s.get()
                })
            };
            assert_eq!(
                reloaded,
                "F".to_string(),
                "C-4 W4-2: a persist_signal in a FRESH runtime must seed from the value \
                 persisted by the FIRST runtime ('F'), NOT the 'C' default — the scope-owned \
                 flush bridge still fires under the held per-window scope. If the C-4 fix broke \
                 the bridge's lifetime this reads 'C'."
            );
        });
    }
}
