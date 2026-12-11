//! Pumped lifecycle probe: INITIAL-window creation failure — the
//! `resumed()` Err arm, live.
//!
//! ## What this drives (`crates/openapp-platform/src/app.rs`)
//!
//! `OpenAppHandler::resumed`'s `create_window` Err arm (the ledger-#7
//! producer half): the probe's initial [`WindowConfig`] carries
//! a malformed [`WindowChrome::Custom`] (a NaN title-bar height), which
//! `validate_chrome` refuses with `PlatformError::InvalidChrome` inside
//! `create_window_with_id` —
//! so `resumed` logs the failure, stashes `startup_error`, and calls
//! `event_loop.exit()`. No window may materialize, no `window_created`
//! hook may fire, no frame may draw, and the loop must end almost
//! immediately. `run_app_pumped` surfaces the stashed error as `Err`
//! (as `run_app` does), so the probe expects `Err(InvalidChrome)` and
//! reads its counters through shared cells. The exit also runs the `exiting`
//! appearance-observer teardown on the startup-failure path.
//!
//! No window flashes for this probe — creation fails before AppKit
//! materializes anything.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every assertion held.
//! - `1`  — `run_app_pumped` itself errored (event-loop init failure —
//!   unrelated to the window-creation arm under test).
//! - `10` — a window materialized despite the rejected chrome
//!   (`window_created` fired).
//! - `11` — a frame was drawn despite the rejected chrome.
//! - `12` — the loop kept pumping after the startup failure (the Err
//!   arm did not latch `event_loop.exit()`).
//! - `13` — `run_app_pumped` returned `Ok` (the stashed startup error
//!   was not surfaced).

use openapp::Painter;
use openapp_geo::Size;
use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, PlatformError, UiEvent, WindowChrome, WindowConfig,
    WindowHandle, WindowId,
};

use crate::error::TestError;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{run_probe_subprocess, PROBE_TICK_TIMEOUT};

/// Pump budget. The loop should exit within the first tick or two; the
/// budget is the "kept pumping" failure ceiling, kept modest because a
/// broken exit means pumping all of it in `ControlFlow::Wait` (each
/// tick blocking up to the tick timeout).
const PROBE_MAX_TICKS: u32 = 120;

/// `about_to_wait` ticks tolerated after the startup failure before
/// the probe calls the exit latch broken.
const EXIT_TICK_CEILING: u32 = 10;

/// Pure recorder [`App`] — with the initial window rejected, NO
/// callback except (at most) a stray `about_to_wait` should ever fire.
/// The counters are shared cells: `run_app_pumped` surfaces the stashed
/// startup error as `Err`, which drops the app, so the probe reads them
/// through its own handle.
#[derive(Default, Clone)]
struct StartupFailureProbeApp {
    /// `App::about_to_wait` call count.
    ticks: Rc<Cell<u32>>,
    /// `window_created` invocations (must stay 0).
    window_created_count: Rc<Cell<u32>>,
    /// `draw` invocations (must stay 0).
    draw_count: Rc<Cell<u32>>,
}

impl App for StartupFailureProbeApp {
    fn on_event(&mut self, _window: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, _window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        self.draw_count.set(self.draw_count.get() + 1);
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks.set(self.ticks.get() + 1);
        NextWake::Idle
    }

    fn window_created(&mut self, _id: WindowId, _config: &WindowConfig, _handle: &WindowHandle) {
        self.window_created_count
            .set(self.window_created_count.get() + 1);
    }
}

/// Subprocess body for the `pumped-startup-failure-probe` subcommand.
/// Returns the exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    // A NaN-height custom title bar is the typed-rejection path:
    // `validate_chrome` fails it with InvalidChrome BEFORE any OS
    // window is created — the deterministic injection for the
    // `resumed()` create-failure arm, no test hook needed.
    let config = WindowConfig::default()
        .title("xtask pumped-startup-failure probe")
        .size(Size {
            width: 320.0,
            height: 200.0,
        })
        .chrome(WindowChrome::custom(f32::NAN).with_window_controls(false));

    let app = StartupFailureProbeApp::default();
    match run_app_pumped(config, app.clone(), PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT) {
        // The stashed startup error is surfaced: the Err arm was taken.
        Err(PlatformError::InvalidChrome { .. }) => {}
        Ok(_) => {
            eprintln!("[pumped-startup-failure-probe] run_app_pumped returned Ok for a window that never opened");
            return 13;
        }
        Err(e) => {
            eprintln!(
                "[pumped-startup-failure-probe] run_app_pumped failed before the \
                 loop ran: {e}"
            );
            return 1;
        }
    }
    let (ticks, window_created_count, draw_count) = (
        app.ticks.get(),
        app.window_created_count.get(),
        app.draw_count.get(),
    );

    eprintln!(
        "[pumped-startup-failure-probe] ticks={ticks} window_created_count={window_created_count} draw_count={draw_count}",
    );

    if window_created_count > 0 {
        eprintln!(
            "[pumped-startup-failure-probe] window_created fired {} time(s) \
             despite the malformed WindowChrome::Custom config",
            window_created_count
        );
        return 10;
    }
    if draw_count > 0 {
        eprintln!(
            "[pumped-startup-failure-probe] {} frame(s) drawn despite the \
             malformed WindowChrome::Custom config",
            draw_count
        );
        return 11;
    }
    if ticks > EXIT_TICK_CEILING {
        eprintln!(
            "[pumped-startup-failure-probe] loop pumped {} ticks after the \
             startup failure — resumed()'s Err arm did not latch \
             event_loop.exit()",
            ticks
        );
        return 12;
    }
    eprintln!(
        "[pumped-startup-failure-probe] OK: initial-window failure created \
         nothing, fired no hooks, and exited the loop"
    );
    0
}

/// Registered `test-real-winit` scenario for the startup-failure probe
/// (re-exec — see `pumped_common::run_probe_subprocess`). The harness
/// parameter is unused but keeps the standard `TestFn` shape.
pub fn startup_failure_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-startup-failure-probe")
}
