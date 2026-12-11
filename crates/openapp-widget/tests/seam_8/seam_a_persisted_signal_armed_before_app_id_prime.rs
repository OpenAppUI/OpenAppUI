//! ════════════════════════════════════════════════════════════════════════
//! LIFECYCLE-SWEEP CLASS A — "armed before the registry exists"
//! Instance: `persist_signal()` vs the ambient APP-ID registry
//! (`crates/openapp-widget/src/reactive.rs:5304`, resolver `current_app_id`
//!  at `reactive.rs:5182`, registry `CURRENT_APP_ID` at `reactive.rs:5145`)
//! ════════════════════════════════════════════════════════════════════════
//!
//! # The class
//!
//! Class A is a BUILD-TIME call against infrastructure that appears LATER,
//! with no queue and no error — the call silently vanishes. The canonical
//! member was `interval()` called before `WidgetApp::new`: no timer registry
//! existed, `current_timer_registry()` returned `None`, the interval armed
//! against NOTHING, and the consumer's autosave beat never fired (fixed by
//! card C1 — queue-then-arm; witness `behav::behav_c1_interval_queued_before_registry`).
//! `animated()`/`spring()` got the same treatment (its twin queue).
//!
//! # The instance this witness pins
//!
//! `persist_signal(key, default)` resolves a SECOND ambient registry:
//! the interned app id primed by `set_current_app_id` / `WidgetApp::with_app_id`
//! (`CURRENT_APP_ID`). If `persist_signal` is called BEFORE that prime —
//! exactly the ordering that killed the autosave `interval()` — then
//! `current_app_id()` returns `None`, and `persist_signal`'s own code takes
//! the degenerate branch:
//!
//! ```ignore
//!   let Some(app_id) = app_id else { return sig; };   // reactive.rs ~5321
//! ```
//!
//! It returns a plain in-memory `Signal` with NO load-seed and NO flush
//! bridge. No panic, no queue: the persistence SILENTLY VANISHES, and — unlike
//! the timer/animation twins — priming the app id a moment later (when
//! `WidgetApp::with_app_id` finally runs) does NOTHING to retroactively wire
//! the already-returned signal. A setting the developer believes is persisted
//! is in-memory-only for the whole process, and every test that primes the id
//! FIRST passes over the hole.
//!
//! # RED means
//!
//! This test arms `persist_signal("unit","C")` and `.set("F")` on it BEFORE
//! any app id is primed (the consumer's real build-then-configure ordering),
//! THEN primes the app id + brings a runtime up + drives the debounce wheel,
//! THEN opens a FRESH runtime under the same app id and reads the value back
//! from disk. The invariant — a persist_signal persists once the app-id
//! registry is up, regardless of call order (the queue-then-arm discipline
//! C1 established for the timer/animation registries) — is asserted two ways:
//!   (a) the on-disk `preferences.kv` file exists under `app_data_dir(app_id)`;
//!   (b) a brand-new `persist_signal` in a fresh runtime reads back `"F"`,
//!       not the `"C"` default.
//! At HEAD both FAIL: the pre-prime call captured `app_id == None`, returned a
//! bridge-less signal, wrote nothing to disk, so the reload seeds `"C"`. RED.
//!
//! GREEN would require `persist_signal` to adopt the C1 queue-then-arm
//! discipline for the app-id registry too (queue the load+flush wiring, arm it
//! when `set_current_app_id` finally primes) — a class fix, not a test change.
//!
//! # Band-aid immunity + invariant-pinning
//!
//! The observable crosses a real disk round-trip through a SECOND, fresh
//! `WidgetApp` + signal graph — it is the persisted-value invariant, never a
//! return value, a trace, or derived geometry. Hermetic via a unique per-pid
//! app id rooted at the REAL `app_data_dir`, cleaned on `Drop`. macOS, Windows and Linux
//! (the supported app-directory hosts). Runs on a singleton worker thread pin to
//! dodge the cross-thread `assert_main_thread` flake, mirroring
//! `behav_p61_persisted_signal_survives_and_coalesces`.

#![forbid(unsafe_code)]
#![cfg(any(target_os = "macos", windows, target_os = "linux"))]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use openapp_platform::WindowId;
use openapp_widget::{persist_signal, set_current_app_id, PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton-worker thread pin ────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Inert widget body ──────────────────────────────────────────────────────────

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

struct AppIdScratch {
    app_id: String,
}
impl AppIdScratch {
    fn new(test_name: &str) -> Self {
        Self {
            app_id: format!("openapp.classA.{}.{}", std::process::id(), test_name),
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

/// CLASS A instance — `persist_signal` armed before the app-id registry is
/// primed must still persist once the registry comes up.
///
/// RED at HEAD: the pre-prime call captured `current_app_id() == None`, returned
/// a bridge-less in-memory signal, and a later `set_current_app_id` never wires
/// it — so nothing reaches disk and the reload reads the default.
#[test]
fn persisted_signal_armed_before_app_id_prime_still_persists() {
    on_main(|| {
        // Clean any residue from a prior process with the same pid+name.
        let scratch = AppIdScratch::new("armed_before_prime");
        let _ = std::fs::remove_dir_all(scratch.dir());

        let construct = Instant::now();

        // ── The defect's ordering: build the persisted setting with NO app id
        //    primed yet (the consumer's build-then-configure order — the exact
        //    ordering that silently killed the autosave interval before C1). ──
        let s = openapp_signals::Signal::new("C".to_string());
        persist_signal("unit", &s);
        assert_eq!(
            s.get(),
            "C".to_string(),
            "[A] pre-prime persist_signal seeds from default (no on-disk entry, \
             and no app id to load from)"
        );
        s.set("F".to_string());

        // ── Only NOW does configuration land: the app id is primed and a runtime
        //    comes up. For interval()/animated() this is the moment the queued
        //    call arms. persist_signal has NO such queue. ──
        set_current_app_id(scratch.app_id()).expect("a valid application id");
        let mut app = fresh_app();

        // Re-run the (would-be) debounce/flush effect + drive the wheel past the
        // 250ms debounce so any armed flush fires and writes to disk.
        openapp_signals::SignalRuntime::flush();
        {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
        }
        openapp_signals::SignalRuntime::flush();

        // (a) The on-disk artifact must exist — a concrete file, not a proxy.
        assert!(
            scratch.dir().join("preferences.kv").exists(),
            "[A] a persist_signal armed BEFORE the app id was primed wrote NO \
             preferences file after the id came up — the persistence silently \
             vanished (current_app_id() was None at construction, so \
             persist_signal returned a bridge-less in-memory Signal and the \
             later set_current_app_id never armed it). The timer/animation twins \
             queue-then-arm for exactly this ordering; this registry does not."
        );

        // (b) A brand-new persist_signal in a FRESH runtime under the same app
        //     id must read back the SET value from disk, not the default.
        drop(app);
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
            "[A] a persist_signal armed before the app-id registry existed must \
             persist once the registry is up (queue-then-arm, the C1 discipline). \
             Got {reloaded:?} — the 'F' set never reached disk because the \
             pre-prime call vanished."
        );
    })
}

/// Control / regression guard — the SAME calls in the FIXED order (app id primed
/// FIRST) persist correctly. This is the path every existing test exercises, and
/// it stays GREEN at HEAD; it proves the RED above is about ORDER, not about
/// persist_signal being broken outright.
#[test]
fn persisted_signal_armed_after_app_id_prime_persists_control() {
    on_main(|| {
        let scratch = AppIdScratch::new("after_prime_control");
        let _ = std::fs::remove_dir_all(scratch.dir());
        let construct = Instant::now();

        // FIXED order: prime the app id BEFORE building the signal.
        set_current_app_id(scratch.app_id()).expect("a valid application id");
        let mut app = fresh_app();

        {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by WidgetApp::new");
            rt.scope_run(|| {
                let s = openapp_signals::Signal::new("C".to_string());
                persist_signal("unit", &s);
                s.set("F".to_string());
            });
        }
        openapp_signals::SignalRuntime::flush();
        {
            let rt = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
            let _ = rt.advance_intervals_at(construct + Duration::from_secs(1));
        }
        openapp_signals::SignalRuntime::flush();
        drop(app);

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
            "[A control] with the app id primed FIRST, persist_signal persists — \
             this is the happy path every existing test takes, and the ONLY \
             difference from the RED test above is call order"
        );
    })
}
