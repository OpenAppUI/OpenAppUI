//! Pumped lifecycle probe: DEFERRED-open window-creation failure — the
//! `drain_pending_windows` Err arm, live.
//!
//! ## What this drives (`crates/openapp-platform/src/app.rs`)
//!
//! `OpenAppHandler::drain_pending_windows`' Err arm. The production
//! dispatcher behind [`WindowHandle::open`] is deferred-by-design: it
//! pre-allocates a [`WindowId`] and enqueues the request WITHOUT
//! validating it — `validate_chrome` runs at materialization time
//! inside `create_window_with_id`. So a malformed [`WindowChrome::Custom`]
//! config (a NaN title-bar height) makes `WindowHandle::open` succeed
//! synchronously while the next tick's drain fails with `InvalidChrome`:
//! the Err arm logs
//! and — per the documented v0.1 trade-off — SKIPS the
//! [`App::window_created`] hook, and the app carries on. The probe
//! asserts exactly that: open Ok, hook never fires for the doomed id,
//! nothing draws under it, MAIN keeps living, and the subsequent
//! programmatic MAIN close still exits cleanly
//! (`drain_pending_closes` exit gate + `exiting` teardown).
//!
//! Only the MAIN window flashes — the doomed open never materializes.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every assertion held.
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop
//!   never reached MAIN's draw path).
//! - `10` — `window_created` never fired for MAIN (no handle to finish
//!   the probe with).
//! - `11` — `window_created` FIRED for the doomed id (the Err arm did
//!   not skip the hook).
//! - `12` — a frame was drawn under the doomed id (a window
//!   materialized despite the rejected chrome).
//! - `13` — the probe never reached the final MAIN-close phase (the
//!   deferred-open failure killed the app).
//! - `14` — the loop failed to exit after MAIN closed (wall-clock
//!   witness; see `pumped_common::EXIT_WALL_CLOCK_CEILING`).
//! - `16` — `WindowHandle::open` returned an error SYNCHRONOUSLY (the
//!   deferred-validation contract this probe rides on has changed —
//!   redesign the probe).

use openapp::Painter;
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowChrome, WindowConfig, WindowHandle,
    WindowId,
};

use crate::error::TestError;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{
    run_probe_subprocess, EXIT_WALL_CLOCK_CEILING, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT,
};

/// Title of the probe's MAIN window.
const MAIN_TITLE: &str = "xtask pumped-open-failure probe";
/// Title of the doomed (Custom-chrome) deferred open.
const DOOMED_TITLE: &str = "xtask pumped-open-failure probe (doomed)";

/// Probe [`App`]: issues a doomed deferred open mid-pump, then closes
/// MAIN a few ticks after the drain failure to finish cleanly.
#[derive(Default)]
struct OpenFailureProbeApp {
    /// `App::about_to_wait` call count — the probe's clock.
    ticks: u32,
    /// MAIN's handle, stashed from `window_created`.
    main_handle: Option<WindowHandle>,
    /// Whether MAIN ever drew a frame (seam liveness).
    main_drawn: bool,
    /// Whether `window_created` fired for MAIN.
    main_created: bool,
    /// The doomed open's pre-allocated id.
    doomed_id: Option<WindowId>,
    /// Tick the doomed open was issued (its drain fails on the next
    /// handler tick).
    doomed_open_tick: Option<u32>,
    /// Synchronous `WindowHandle::open` failure, if any (contract
    /// violation — the production dispatcher defers validation).
    open_error: Option<String>,
    /// Whether `window_created` fired for the doomed id (must stay
    /// false — the Err arm skips the hook).
    doomed_created: bool,
    /// Whether anything drew under the doomed id (must stay false).
    doomed_drawn: bool,
    /// Tick the final MAIN close was issued.
    main_close_tick: Option<u32>,
}

impl App for OpenFailureProbeApp {
    fn on_event(&mut self, _window: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        if window == WindowId::MAIN {
            self.main_drawn = true;
        }
        if Some(window) == self.doomed_id {
            self.doomed_drawn = true;
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Phase 1 (tick 2): issue the doomed deferred open. The
        // dispatcher must accept it synchronously; the NEXT handler
        // tick's drain rejects it via validate_chrome.
        if self.ticks == 2 && self.doomed_open_tick.is_none() && self.open_error.is_none() {
            let config = WindowConfig::default()
                .title(DOOMED_TITLE)
                .size(Size {
                    width: 280.0,
                    height: 180.0,
                })
                .chrome(WindowChrome::custom(f32::NAN).with_window_controls(false));
            match WindowHandle::open(config) {
                Ok(handle) => {
                    self.doomed_id = Some(handle.id());
                    self.doomed_open_tick = Some(self.ticks);
                    // The handle is inert after the drain failure
                    // (weak-ref operations no-op) — drop it.
                }
                Err(e) => {
                    self.open_error = Some(e.to_string());
                    // Bail promptly so the contract violation surfaces
                    // as exit 16 instead of a tick exhaustion.
                    if let Some(h) = self.main_handle.take() {
                        h.close();
                    }
                }
            }
        }

        // Phase 2: the drain failure happened on tick
        // `doomed_open_tick + 1`; give it a few more ticks (proving the
        // app survived and the hook stayed silent), then close MAIN —
        // the loop must exit.
        if let Some(t) = self.doomed_open_tick {
            if self.main_close_tick.is_none() && self.ticks >= t + 4 {
                if let Some(h) = self.main_handle.take() {
                    h.close();
                    self.main_close_tick = Some(self.ticks);
                }
            }
        }

        // Idle once the final close is issued: winit only reports
        // `PumpStatus::Exit` at a pump boundary, and a Poll loop
        // free-runs `about_to_wait` cycles inside the pump where the
        // exit latches — which would inflate the tick clock the
        // promptness assertion reads.
        if self.main_close_tick.is_some() {
            NextWake::Idle
        } else {
            NextWake::Soon
        }
    }

    fn window_created(&mut self, id: WindowId, _config: &WindowConfig, handle: &WindowHandle) {
        if id == WindowId::MAIN {
            self.main_created = true;
            self.main_handle = Some(handle.clone());
        }
        if Some(id) == self.doomed_id {
            self.doomed_created = true;
        }
    }
}

/// Subprocess body for the `pumped-open-failure-probe` subcommand.
/// Returns the exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let started = std::time::Instant::now();
    let app = match run_app_pumped(
        config,
        OpenFailureProbeApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-open-failure-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };
    let elapsed = started.elapsed();

    eprintln!("[pumped-open-failure-probe] run_app_pumped returned after {elapsed:?}");
    eprintln!(
        "[pumped-open-failure-probe] ticks={} main_created={} doomed_id={:?} \
         doomed_open_tick={:?} doomed_created={} doomed_drawn={} \
         main_close_tick={:?} open_error={:?}",
        app.ticks,
        app.main_created,
        app.doomed_id,
        app.doomed_open_tick,
        app.doomed_created,
        app.doomed_drawn,
        app.main_close_tick,
        app.open_error,
    );

    if app.ticks == 0 || !app.main_drawn {
        eprintln!(
            "[pumped-open-failure-probe] INCONCLUSIVE: the pumped loop never \
             reached MAIN's draw path"
        );
        return 1;
    }
    if let Some(e) = &app.open_error {
        eprintln!(
            "[pumped-open-failure-probe] WindowHandle::open failed SYNCHRONOUSLY \
             ({e}) — the deferred-validation contract changed; redesign this probe"
        );
        return 16;
    }
    if !app.main_created {
        eprintln!("[pumped-open-failure-probe] window_created never fired for MAIN");
        return 10;
    }
    if app.doomed_created {
        eprintln!(
            "[pumped-open-failure-probe] window_created FIRED for the doomed \
             Custom-chrome open — drain_pending_windows' Err arm did not skip \
             the hook"
        );
        return 11;
    }
    if app.doomed_drawn {
        eprintln!(
            "[pumped-open-failure-probe] a frame was drawn under the doomed id — \
             a window materialized despite the rejected chrome"
        );
        return 12;
    }
    let Some(main_close_tick) = app.main_close_tick else {
        eprintln!(
            "[pumped-open-failure-probe] the final MAIN-close phase was never \
             reached — the deferred-open failure killed the app"
        );
        return 13;
    };
    if elapsed > EXIT_WALL_CLOCK_CEILING {
        eprintln!(
            "[pumped-open-failure-probe] loop failed to exit after MAIN closed \
             (close at tick {main_close_tick}; the run burned {elapsed:?} — the \
             post-close Idle pumps ran toward tick exhaustion instead of the \
             drain's exit gate ending the loop)"
        );
        return 14;
    }
    eprintln!(
        "[pumped-open-failure-probe] OK: the doomed deferred open was rejected \
         at drain time, the hook stayed silent, and the app lived on to a clean \
         exit"
    );
    0
}

/// Registered `test-real-winit` scenario for the deferred-open-failure
/// probe (re-exec — see `pumped_common::run_probe_subprocess`). The
/// harness parameter is unused but keeps the standard `TestFn` shape.
pub fn deferred_open_failure_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-open-failure-probe")
}
