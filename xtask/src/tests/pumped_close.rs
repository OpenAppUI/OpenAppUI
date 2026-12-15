//! Pumped lifecycle probe: programmatic multi-window open + close
//! through the real winit loop, end to end.
//!
//! ## What this drives (`crates/openapp-platform/src/app.rs`)
//!
//! - `drain_pending_windows` Ok arm: a mid-pump [`WindowHandle::open`]
//!   materializes a second real OS window on the next `about_to_wait`
//!   tick and fires [`App::window_created`] for it.
//! - Multi-window routing: `draw` / `on_event` reach the second window
//!   under its own non-MAIN [`WindowId`] (the `Resized` /
//!   `RedrawRequested` / catch-all translate arms of `window_event`
//!   run for a deferred-open window).
//! - `drain_pending_closes` non-exit path: closing the second window
//!   via [`WindowHandle::close`] tears it down (`teardown_window`)
//!   while MAIN survives and the loop keeps pumping
//!   (`now_empty == false`).
//! - `drain_pending_closes` exit gate: closing the LAST window (MAIN)
//!   with an empty deferred-open queue exits the loop
//!   (`now_empty && !has_pending_replacement`), which also runs the
//!   `exiting` appearance-observer teardown.
//!
//! Two real macOS windows flash briefly while the probe pumps —
//! expected.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every assertion held.
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop
//!   never reached MAIN's draw path).
//! - `10` — `window_created` never fired for MAIN.
//! - `11` — `window_created` never fired for the second window (the
//!   deferred-open drain dropped it).
//! - `12` — `draw` never reached the second window (no real frame on
//!   the deferred-open window).
//! - `13` — MAIN stopped rendering after the second window closed (the
//!   non-last teardown killed the app).
//! - `14` — the probe never reached the final MAIN-close phase.
//! - `15` — the second window still received `draw`/`on_event` AFTER
//!   its teardown drained (stale routing past `teardown_window`).
//! - `16` — the loop failed to exit after the last window closed (the
//!   `drain_pending_closes` exit gate did not fire — witnessed by the
//!   wall-clock ceiling; see
//!   `pumped_common::EXIT_WALL_CLOCK_CEILING`).
//! - `17` — `WindowHandle::open` returned an error mid-pump.

use openapp::Painter;
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
};

use crate::error::TestError;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{
    run_probe_subprocess, EXIT_WALL_CLOCK_CEILING, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT,
};

/// Title of the probe's initial (MAIN) window.
const MAIN_TITLE: &str = "xtask pumped-close probe (main)";
/// Title of the second, deferred-open window.
const WIN2_TITLE: &str = "xtask pumped-close probe (second)";

/// Probe [`App`]: a tick-driven state machine that opens a second
/// window mid-pump, closes it (non-last close — app must survive),
/// then closes MAIN (last close — loop must exit).
#[derive(Default)]
struct CloseProbeApp {
    /// `App::about_to_wait` call count — the probe's clock. Incremented
    /// AFTER the handler's deferred-open/close drains run, so any
    /// callback observing `ticks > t` happened strictly after the
    /// drain of a request issued at tick `t`.
    ticks: u32,
    /// Window ids `window_created` fired for.
    window_created_ids: Vec<WindowId>,
    /// Deduped window ids that received at least one `draw`.
    draw_ids: Vec<WindowId>,
    /// MAIN's handle, stashed from `window_created` for the final
    /// programmatic close.
    main_handle: Option<WindowHandle>,
    /// The second window's handle, from `WindowHandle::open`.
    win2_handle: Option<WindowHandle>,
    /// The second window's pre-allocated id.
    win2_id: Option<WindowId>,
    /// Tick of the first real frame on the second window.
    win2_drawn_tick: Option<u32>,
    /// Tick `win2_handle.close()` was issued (drains at the next
    /// handler `about_to_wait`).
    win2_close_tick: Option<u32>,
    /// Whether MAIN drew a frame strictly after the second window's
    /// close drained — the "app keeps running" witness.
    main_drawn_after_win2_close: bool,
    /// Tick the final MAIN close was issued.
    main_close_tick: Option<u32>,
    /// Callbacks routed to the second window strictly after its
    /// teardown drained (must stay 0).
    win2_after_teardown: u32,
    /// `WindowHandle::open` failure, if any.
    open_error: Option<String>,
}

impl CloseProbeApp {
    /// Whether `ticks` is strictly past the drain of the second
    /// window's close request.
    fn win2_teardown_drained(&self) -> bool {
        self.win2_close_tick.is_some_and(|t| self.ticks > t)
    }
}

impl App for CloseProbeApp {
    fn on_event(&mut self, window: WindowId, _event: &UiEvent) -> EventResult {
        if Some(window) == self.win2_id && self.win2_teardown_drained() {
            self.win2_after_teardown += 1;
        }
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        if !self.draw_ids.contains(&window) {
            self.draw_ids.push(window);
        }
        if Some(window) == self.win2_id {
            if self.win2_drawn_tick.is_none() {
                self.win2_drawn_tick = Some(self.ticks);
            }
            if self.win2_teardown_drained() {
                self.win2_after_teardown += 1;
            }
        }
        if window == WindowId::MAIN && self.win2_teardown_drained() {
            self.main_drawn_after_win2_close = true;
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Phase 1 (tick 2): open the second window mid-pump. The
        // dispatcher pre-allocates the id; the real OS window
        // materializes on the next handler tick via
        // `drain_pending_windows`.
        if self.ticks == 2 && self.win2_id.is_none() && self.open_error.is_none() {
            let config = WindowConfig::default().title(WIN2_TITLE).size(Size {
                width: 280.0,
                height: 180.0,
            });
            match WindowHandle::open(config) {
                Ok(handle) => {
                    self.win2_id = Some(handle.id());
                    self.win2_handle = Some(handle);
                }
                Err(e) => {
                    self.open_error = Some(e.to_string());
                    // Bail promptly: close MAIN so the failure surfaces
                    // as exit 17 instead of a tick exhaustion.
                    if let Some(h) = self.main_handle.take() {
                        h.close();
                    }
                }
            }
        }

        // Phase 2: once the second window materialized (hook fired) AND
        // drew a real frame, settle one tick, then close it
        // programmatically — the non-last `drain_pending_closes` path;
        // the app must keep running.
        if self.win2_close_tick.is_none() {
            let created = self
                .win2_id
                .is_some_and(|id| self.window_created_ids.contains(&id));
            if created {
                if let Some(drawn) = self.win2_drawn_tick {
                    // At least one tick AFTER the first frame on the
                    // second window — proving it materialized and drew
                    // before we issue its (non-last) close.
                    if self.ticks > drawn {
                        if let Some(h) = self.win2_handle.take() {
                            h.close();
                            self.win2_close_tick = Some(self.ticks);
                        }
                    }
                }
            }
        }

        // Phase 3: several ticks after the second window's close
        // (proving MAIN survived the non-last teardown), close the
        // LAST window — the drain's exit gate must end the loop.
        if let Some(t) = self.win2_close_tick {
            if self.main_close_tick.is_none() && self.ticks >= t + 4 {
                if let Some(h) = self.main_handle.take() {
                    h.close();
                    self.main_close_tick = Some(self.ticks);
                }
            }
        }

        // Poll + per-window redraw every tick keeps both windows
        // producing frames, so the draw-based liveness witnesses are
        // deterministic. Once the FINAL close is issued, drop to Idle:
        // winit only reports `PumpStatus::Exit` at a pump boundary, and
        // a Poll loop free-runs `about_to_wait` cycles inside the
        // single pump where the exit latches — which would inflate the
        // tick clock the promptness assertion reads.
        if self.main_close_tick.is_some() {
            NextWake::Idle
        } else {
            NextWake::Soon
        }
    }

    fn window_created(&mut self, id: WindowId, _config: &WindowConfig, handle: &WindowHandle) {
        self.window_created_ids.push(id);
        if id == WindowId::MAIN {
            self.main_handle = Some(handle.clone());
        }
    }
}

/// Subprocess body for the `pumped-close-probe` subcommand. Returns the
/// exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let started = std::time::Instant::now();
    let app = match run_app_pumped(
        config,
        CloseProbeApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-close-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };
    let elapsed = started.elapsed();

    eprintln!("[pumped-close-probe] run_app_pumped returned after {elapsed:?}");
    eprintln!(
        "[pumped-close-probe] ticks={} created={:?} drawn={:?} win2_id={:?} \
         win2_drawn_tick={:?} win2_close_tick={:?} main_close_tick={:?} \
         main_drawn_after_win2_close={} win2_after_teardown={} open_error={:?}",
        app.ticks,
        app.window_created_ids,
        app.draw_ids,
        app.win2_id,
        app.win2_drawn_tick,
        app.win2_close_tick,
        app.main_close_tick,
        app.main_drawn_after_win2_close,
        app.win2_after_teardown,
        app.open_error,
    );

    if app.ticks == 0 || !app.draw_ids.contains(&WindowId::MAIN) {
        eprintln!(
            "[pumped-close-probe] INCONCLUSIVE: the pumped loop never reached \
             MAIN's draw path"
        );
        return 1;
    }
    if let Some(e) = &app.open_error {
        eprintln!("[pumped-close-probe] WindowHandle::open failed mid-pump: {e}");
        return 17;
    }
    if !app.window_created_ids.contains(&WindowId::MAIN) {
        eprintln!("[pumped-close-probe] window_created never fired for MAIN");
        return 10;
    }
    let win2_created = app
        .win2_id
        .is_some_and(|id| app.window_created_ids.contains(&id));
    if !win2_created {
        eprintln!(
            "[pumped-close-probe] window_created never fired for the deferred-open \
             second window — drain_pending_windows dropped it"
        );
        return 11;
    }
    if app.win2_drawn_tick.is_none() {
        eprintln!("[pumped-close-probe] the second window never drew a real frame");
        return 12;
    }
    if !app.main_drawn_after_win2_close {
        eprintln!(
            "[pumped-close-probe] MAIN stopped rendering after the second window \
             closed — the non-last teardown killed the app"
        );
        return 13;
    }
    let Some(main_close_tick) = app.main_close_tick else {
        eprintln!("[pumped-close-probe] the final MAIN-close phase was never reached");
        return 14;
    };
    if app.win2_after_teardown > 0 {
        eprintln!(
            "[pumped-close-probe] {} callback(s) still routed to the second window \
             after its teardown drained",
            app.win2_after_teardown
        );
        return 15;
    }
    if elapsed > EXIT_WALL_CLOCK_CEILING {
        eprintln!(
            "[pumped-close-probe] loop failed to exit after the last window \
             closed (close at tick {main_close_tick}; the run burned {elapsed:?} \
             — the post-close Idle pumps ran toward tick exhaustion instead of \
             the drain's exit gate ending the loop)"
        );
        return 16;
    }
    eprintln!(
        "[pumped-close-probe] OK: deferred open + non-last close + last-window \
         close all behaved through the real loop"
    );
    0
}

/// Registered `test-real-winit` scenario: re-exec the current xtask
/// binary with the `pumped-close-probe` subcommand (fresh process —
/// winit's event-loop recreation latch is process-global) and translate
/// its exit code into the house PASSED/FAILED result.
///
/// The `&mut RealWinitHarness` parameter is unused (the probe must NOT
/// touch this process's event loop) but kept so the scenario registers
/// in the standard `TestFn` table.
pub fn close_lifecycle_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-close-probe")
}
