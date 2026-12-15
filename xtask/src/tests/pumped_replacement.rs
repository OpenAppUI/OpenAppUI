//! Pumped lifecycle probe: closing the LAST window with a same-burst
//! deferred replacement — the ledger-#6 interlock, live.
//!
//! ## What this drives (`crates/openapp-platform/src/app.rs`)
//!
//! The `WindowEvent::CloseRequested` arm's exit gate. The probe's
//! [`App::on_window_close`] enqueues a replacement
//! [`WindowHandle::open`] BEFORE returning `true`, so when
//! `teardown_window` empties `owned_windows`, `OPEN_DEFERRED_QUEUE`
//! already holds the replacement in the SAME burst — deterministically
//! evaluating the gate as `now_empty && has_pending_replacement`,
//! which must NOT exit the loop. The next `about_to_wait` drain then
//! materializes the replacement (`drain_pending_windows` Ok arm) and
//! fires [`App::window_created`] for it; the probe verifies the
//! replacement draws a real frame, then closes it programmatically —
//! the genuine no-replacement last-window close — and the loop must
//! exit (`drain_pending_closes` exit gate + `exiting` teardown).
//!
//! The close ask is genuine: `performClose:` on the MAIN NSWindow (see
//! `pumped_close_veto` — one AppKit beep is expected).
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every assertion held.
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop
//!   never reached MAIN's draw path).
//! - `10` — `performClose:` never matched the MAIN window.
//! - `11` — the close ask never arrived.
//! - `12` — `window_created` never fired for the replacement (the
//!   ledger-#6 gate let the app die, or the drain dropped the
//!   replacement).
//! - `13` — the replacement never drew a real frame (the app exited
//!   before the replacement could live).
//! - `14` — MAIN was still routed callbacks after the accepted close
//!   (teardown did not stick).
//! - `15` — the probe never reached the final replacement-close phase.
//! - `16` — the loop failed to exit after the replacement closed
//!   (wall-clock witness; see
//!   `pumped_common::EXIT_WALL_CLOCK_CEILING`).
//! - `17` — the replacement `WindowHandle::open` failed inside
//!   `on_window_close`.
//! - `18` — the AppKit FFI helper itself errored.

use openapp::Painter;
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
};

use crate::error::TestError;
use crate::event_post::perform_close_window_titled;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{
    run_probe_subprocess, EXIT_WALL_CLOCK_CEILING, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT,
};

/// Title of the probe's initial (MAIN) window — the `performClose:`
/// target.
const MAIN_TITLE: &str = "xtask pumped-replacement probe (main)";
/// Title of the same-burst replacement window.
const REPLACEMENT_TITLE: &str = "xtask pumped-replacement probe (replacement)";

/// Cap on `performClose:` attempts.
const PERFORM_CLOSE_MAX_ATTEMPTS: u32 = 50;

/// Probe [`App`]: accepts the OS close of its last window while
/// enqueuing a replacement in the same burst.
#[derive(Default)]
struct ReplacementProbeApp {
    /// `App::about_to_wait` call count — the probe's clock.
    ticks: u32,
    /// Whether MAIN drew a frame before the close (seam liveness).
    main_drawn: bool,
    /// Whether the `performClose:` send succeeded.
    perform_close_sent: bool,
    /// Total `performClose:` attempts.
    perform_close_attempts: u32,
    /// FFI helper failure, if any.
    perform_close_error: Option<String>,
    /// Tick the close ask arrived (and the replacement was enqueued).
    close_ask_tick: Option<u32>,
    /// Replacement `WindowHandle::open` failure, if any.
    open_error: Option<String>,
    /// The replacement's pre-allocated id.
    replacement_id: Option<WindowId>,
    /// The replacement's handle, for the final programmatic close.
    replacement_handle: Option<WindowHandle>,
    /// Whether `window_created` fired for the replacement.
    replacement_created: bool,
    /// Tick of the replacement's first real frame.
    replacement_drawn_tick: Option<u32>,
    /// Tick the final replacement close was issued.
    replacement_close_tick: Option<u32>,
    /// Callbacks routed to MAIN after the accepted close (must stay 0
    /// — `teardown_window` runs synchronously once `on_window_close`
    /// returns `true`).
    main_routed_after_close: u32,
}

impl App for ReplacementProbeApp {
    fn on_event(&mut self, window: WindowId, _event: &UiEvent) -> EventResult {
        if window == WindowId::MAIN && self.close_ask_tick.is_some() {
            self.main_routed_after_close += 1;
        }
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        if window == WindowId::MAIN {
            if self.close_ask_tick.is_some() {
                self.main_routed_after_close += 1;
            } else {
                self.main_drawn = true;
            }
        }
        if Some(window) == self.replacement_id && self.replacement_drawn_tick.is_none() {
            self.replacement_drawn_tick = Some(self.ticks);
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Phase 1: once MAIN has settled and drawn, send the genuine
        // OS close request for it.
        if !self.perform_close_sent
            && self.close_ask_tick.is_none()
            && self.main_drawn
            && self.ticks >= 3
            && self.perform_close_error.is_none()
            && self.perform_close_attempts < PERFORM_CLOSE_MAX_ATTEMPTS
        {
            self.perform_close_attempts += 1;
            match perform_close_window_titled(MAIN_TITLE) {
                Ok(true) => self.perform_close_sent = true,
                Ok(false) => {}
                Err(e) => self.perform_close_error = Some(e.to_string()),
            }
        }

        // Phase 3: the replacement materialized and drew — settle two
        // ticks, then close it programmatically. No replacement is
        // pending this time, so the loop must exit.
        if self.replacement_close_tick.is_none() && self.replacement_created {
            if let Some(drawn) = self.replacement_drawn_tick {
                if self.ticks >= drawn + 2 {
                    if let Some(h) = self.replacement_handle.take() {
                        h.close();
                        self.replacement_close_tick = Some(self.ticks);
                    }
                }
            }
        }

        // Idle once the final close is issued: winit only reports
        // `PumpStatus::Exit` at a pump boundary, and a Poll loop
        // free-runs `about_to_wait` cycles inside the pump where the
        // exit latches — which would inflate the tick clock the
        // promptness assertion reads.
        if self.replacement_close_tick.is_some() {
            NextWake::Idle
        } else {
            NextWake::Soon
        }
    }

    fn on_window_close(&mut self, window: WindowId) -> bool {
        // Phase 2 — the probe's heart: enqueue the replacement open
        // BEFORE accepting the close of the LAST window, so the
        // CloseRequested arm's teardown sees `owned_windows` empty AND
        // `OPEN_DEFERRED_QUEUE` non-empty in the same burst. The
        // ledger-#6 gate must keep the loop alive.
        if window == WindowId::MAIN && self.close_ask_tick.is_none() {
            self.close_ask_tick = Some(self.ticks);
            let config = WindowConfig::default().title(REPLACEMENT_TITLE).size(Size {
                width: 280.0,
                height: 180.0,
            });
            match WindowHandle::open(config) {
                Ok(handle) => {
                    self.replacement_id = Some(handle.id());
                    self.replacement_handle = Some(handle);
                }
                Err(e) => self.open_error = Some(e.to_string()),
            }
        }
        true
    }

    fn window_created(&mut self, id: WindowId, _config: &WindowConfig, _handle: &WindowHandle) {
        if Some(id) == self.replacement_id {
            self.replacement_created = true;
        }
    }
}

/// Subprocess body for the `pumped-replacement-probe` subcommand.
/// Returns the exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let started = std::time::Instant::now();
    let app = match run_app_pumped(
        config,
        ReplacementProbeApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-replacement-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };
    let elapsed = started.elapsed();

    eprintln!("[pumped-replacement-probe] run_app_pumped returned after {elapsed:?}");
    eprintln!(
        "[pumped-replacement-probe] ticks={} close_ask_tick={:?} \
         replacement_id={:?} replacement_created={} replacement_drawn_tick={:?} \
         replacement_close_tick={:?} main_routed_after_close={} sent={} \
         attempts={} open_error={:?} ffi_error={:?}",
        app.ticks,
        app.close_ask_tick,
        app.replacement_id,
        app.replacement_created,
        app.replacement_drawn_tick,
        app.replacement_close_tick,
        app.main_routed_after_close,
        app.perform_close_sent,
        app.perform_close_attempts,
        app.open_error,
        app.perform_close_error,
    );

    if app.ticks == 0 || !app.main_drawn {
        eprintln!(
            "[pumped-replacement-probe] INCONCLUSIVE: the pumped loop never \
             reached MAIN's draw path"
        );
        return 1;
    }
    if let Some(e) = &app.perform_close_error {
        eprintln!("[pumped-replacement-probe] performClose FFI helper failed: {e}");
        return 18;
    }
    if !app.perform_close_sent {
        eprintln!(
            "[pumped-replacement-probe] performClose: never matched the MAIN \
             window after {} attempts",
            app.perform_close_attempts
        );
        return 10;
    }
    let Some(close_ask_tick) = app.close_ask_tick else {
        eprintln!("[pumped-replacement-probe] the close ask never arrived");
        return 11;
    };
    if let Some(e) = &app.open_error {
        eprintln!(
            "[pumped-replacement-probe] replacement WindowHandle::open failed \
             inside on_window_close: {e}"
        );
        return 17;
    }
    if !app.replacement_created {
        eprintln!(
            "[pumped-replacement-probe] LEDGER #6 REGRESSION SHAPE: the last \
             window closed at tick {close_ask_tick} with a same-burst deferred \
             replacement pending, but window_created never fired for the \
             replacement — the exit gate killed the app (or the drain dropped \
             the request)"
        );
        return 12;
    }
    if app.replacement_drawn_tick.is_none() {
        eprintln!(
            "[pumped-replacement-probe] the replacement window never drew a \
             real frame — the loop died before the replacement could live"
        );
        return 13;
    }
    if app.main_routed_after_close > 0 {
        eprintln!(
            "[pumped-replacement-probe] {} callback(s) still routed to MAIN \
             after its accepted close",
            app.main_routed_after_close
        );
        return 14;
    }
    let Some(replacement_close_tick) = app.replacement_close_tick else {
        eprintln!(
            "[pumped-replacement-probe] the final replacement-close phase was \
             never reached"
        );
        return 15;
    };
    if elapsed > EXIT_WALL_CLOCK_CEILING {
        eprintln!(
            "[pumped-replacement-probe] loop failed to exit after the \
             replacement closed (close at tick {replacement_close_tick}; the \
             run burned {elapsed:?} — the post-close Idle pumps ran toward \
             tick exhaustion instead of the drain's exit gate ending the loop)"
        );
        return 16;
    }
    eprintln!(
        "[pumped-replacement-probe] OK: last-window close with a same-burst \
         deferred replacement kept the app alive; the replacement lived and the \
         genuine last close exited"
    );
    0
}

/// Registered `test-real-winit` scenario for the deferred-replacement
/// probe (re-exec — see `pumped_common::run_probe_subprocess`). The
/// harness parameter is unused but keeps the standard `TestFn` shape.
pub fn deferred_replacement_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-replacement-probe")
}
