//! Pumped lifecycle probe: the [`App::on_window_close`] veto seam,
//! driven by REAL OS close requests.
//!
//! ## What this drives (`crates/openapp-platform/src/app.rs`)
//!
//! The `WindowEvent::CloseRequested` arm of `window_event` — BOTH
//! halves of the `if self.app.on_window_close(our_id)` decision:
//!
//! - **Veto (FALSE) branch**: the first close ask is vetoed; no
//!   teardown runs, the window survives, and the loop keeps pumping
//!   (witnessed by a real frame drawn strictly after the veto).
//! - **Accept (TRUE) branch**: the second ask is accepted —
//!   `teardown_window` runs, no deferred replacement is pending, and
//!   the last-window exit gate ends the loop (which also runs the
//!   `exiting` appearance-observer teardown).
//!
//! The close asks are genuine: `event_post::perform_close_window_titled`
//! sends `performClose:` to the probe window's NSWindow — the same
//! AppKit path the user's click on the close button takes — and winit's
//! delegate turns it into `WindowEvent::CloseRequested` (the sole
//! producer of `on_window_close` asks). AppKit beeps once per ask
//! (winit answers NO to `windowShouldClose:`) — expected.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every assertion held.
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop
//!   never reached MAIN's draw path).
//! - `10` — `performClose:` never found the probe window (the NSWindow
//!   title match failed every attempt).
//! - `11` — the first close ask never arrived (`on_window_close` was
//!   never consulted despite the sent `performClose:`).
//! - `12` — the window did NOT survive the veto (no frame drawn after
//!   `on_window_close` returned `false`).
//! - `13` — the second close ask never arrived.
//! - `14` — the loop failed to exit after the ACCEPTED close
//!   (wall-clock witness; see
//!   `pumped_common::EXIT_WALL_CLOCK_CEILING`).
//! - `15` — more than two close asks arrived (duplicate
//!   `CloseRequested` delivery).
//! - `18` — the AppKit FFI helper itself errored.

use openapp::Painter;
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowConfig, WindowId,
};

use crate::error::TestError;
use crate::event_post::perform_close_window_titled;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{
    run_probe_subprocess, EXIT_WALL_CLOCK_CEILING, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT,
};

/// Title of the probe window — the NSWindow `performClose:` target.
const MAIN_TITLE: &str = "xtask pumped-close-veto probe";

/// Per-send cap on `performClose:` attempts (the window-title match
/// can miss on the first tick or two while AppKit registers the
/// window).
const PERFORM_CLOSE_MAX_ATTEMPTS: u32 = 50;

/// Probe [`App`]: vetoes the first OS close ask, accepts the second.
#[derive(Default)]
struct VetoProbeApp {
    /// `App::about_to_wait` call count — the probe's clock.
    ticks: u32,
    /// Whether MAIN ever drew a frame (seam liveness).
    main_drawn: bool,
    /// `on_window_close` invocations.
    close_asks: u32,
    /// Tick of the first (vetoed) ask.
    first_ask_tick: Option<u32>,
    /// Tick of the second (accepted) ask.
    second_ask_tick: Option<u32>,
    /// Whether MAIN drew a frame strictly after the vetoed ask — the
    /// "window survived the veto" witness.
    drew_after_veto: bool,
    /// How many `performClose:` sends succeeded (target: 2).
    perform_close_sent: u32,
    /// Total `performClose:` attempts (window-match misses included).
    perform_close_attempts: u32,
    /// FFI helper failure, if any.
    perform_close_error: Option<String>,
}

impl App for VetoProbeApp {
    fn on_event(&mut self, _window: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        if window == WindowId::MAIN {
            self.main_drawn = true;
            if self.first_ask_tick.is_some_and(|t| self.ticks > t) {
                self.drew_after_veto = true;
            }
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Which `performClose:` send is due?
        // - send #1: once the window has settled (tick 3+).
        // - send #2: only after the first ask arrived AND the window
        //   demonstrably survived the veto (a real post-veto frame).
        let want_send = match self.perform_close_sent {
            0 => self.ticks >= 3,
            1 => self
                .first_ask_tick
                .is_some_and(|t| self.drew_after_veto && self.ticks >= t + 3),
            _ => false,
        };
        if want_send
            && self.perform_close_error.is_none()
            && self.perform_close_attempts < PERFORM_CLOSE_MAX_ATTEMPTS
        {
            self.perform_close_attempts += 1;
            match perform_close_window_titled(MAIN_TITLE) {
                Ok(true) => self.perform_close_sent += 1,
                // Window not registered with AppKit yet — retry next tick.
                Ok(false) => {}
                Err(e) => self.perform_close_error = Some(e.to_string()),
            }
        }

        // Idle once the close is accepted: winit only reports
        // `PumpStatus::Exit` at a pump boundary, and a Poll loop
        // free-runs `about_to_wait` cycles inside the pump where the
        // exit latches — which would inflate the tick clock the
        // promptness assertion reads.
        if self.second_ask_tick.is_some() {
            NextWake::Idle
        } else {
            NextWake::Soon
        }
    }

    fn on_window_close(&mut self, _window: WindowId) -> bool {
        self.close_asks += 1;
        if self.close_asks == 1 {
            // First ask: veto. The CloseRequested arm must skip
            // teardown and the window must keep living.
            self.first_ask_tick = Some(self.ticks);
            false
        } else {
            // Second ask: accept. Teardown + last-window exit.
            self.second_ask_tick = Some(self.ticks);
            true
        }
    }
}

/// Subprocess body for the `pumped-close-veto-probe` subcommand.
/// Returns the exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let started = std::time::Instant::now();
    let app = match run_app_pumped(
        config,
        VetoProbeApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-close-veto-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };
    let elapsed = started.elapsed();

    eprintln!("[pumped-close-veto-probe] run_app_pumped returned after {elapsed:?}");
    eprintln!(
        "[pumped-close-veto-probe] ticks={} close_asks={} first_ask_tick={:?} \
         second_ask_tick={:?} drew_after_veto={} sent={} attempts={} ffi_error={:?}",
        app.ticks,
        app.close_asks,
        app.first_ask_tick,
        app.second_ask_tick,
        app.drew_after_veto,
        app.perform_close_sent,
        app.perform_close_attempts,
        app.perform_close_error,
    );

    if app.ticks == 0 || !app.main_drawn {
        eprintln!(
            "[pumped-close-veto-probe] INCONCLUSIVE: the pumped loop never \
             reached MAIN's draw path"
        );
        return 1;
    }
    if let Some(e) = &app.perform_close_error {
        eprintln!("[pumped-close-veto-probe] performClose FFI helper failed: {e}");
        return 18;
    }
    if app.perform_close_sent == 0 {
        eprintln!(
            "[pumped-close-veto-probe] performClose: never matched the probe \
             window after {} attempts",
            app.perform_close_attempts
        );
        return 10;
    }
    if app.close_asks == 0 {
        eprintln!(
            "[pumped-close-veto-probe] on_window_close was never consulted — \
             the OS CloseRequested never reached the handler"
        );
        return 11;
    }
    if !app.drew_after_veto {
        eprintln!(
            "[pumped-close-veto-probe] no frame drawn after the vetoed close — \
             the window did not survive the veto"
        );
        return 12;
    }
    if app.close_asks < 2 {
        eprintln!("[pumped-close-veto-probe] the second close ask never arrived");
        return 13;
    }
    if app.close_asks > 2 {
        eprintln!(
            "[pumped-close-veto-probe] {} close asks arrived (expected exactly 2)",
            app.close_asks
        );
        return 15;
    }
    if elapsed > EXIT_WALL_CLOCK_CEILING {
        eprintln!(
            "[pumped-close-veto-probe] loop failed to exit after the accepted \
             close (ask at tick {:?}; the run burned {elapsed:?} — the \
             post-accept Idle pumps ran toward tick exhaustion instead of the \
             CloseRequested arm's exit gate ending the loop)",
            app.second_ask_tick
        );
        return 14;
    }
    eprintln!(
        "[pumped-close-veto-probe] OK: veto kept the window alive; the accepted \
         close tore it down and exited the loop"
    );
    0
}

/// Registered `test-real-winit` scenario for the veto probe (re-exec —
/// see `pumped_common::run_probe_subprocess`). The harness parameter is
/// unused but keeps the standard `TestFn` shape.
pub fn close_veto_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-close-veto-probe")
}
