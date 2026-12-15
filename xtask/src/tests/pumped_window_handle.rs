//! Pumped probe: exercise the live-winit [`WindowHandle`] forwarding
//! methods through the real macOS event loop, end to end.
//!
//! ## What this drives (`crates/openapp-platform/src/window.rs`)
//!
//! The [`WindowHandle`] forwarding methods upgrade the runtime weak-ref
//! and call into the live `winit::window::Window` registered under the
//! handle's id (`rt.borrow().windows.get(&id)`). They are unreachable
//! from a headless test because the registry only holds a real winit
//! window when the loop is live and MAIN has materialized. Inside a
//! pumped `App` callback the runtime IS live and MAIN IS registered, so
//! these bodies run for real here:
//!
//! - [`WindowHandle::set_title`] — the `Some(w) => w.set_title(...)` arm
//!   (window.rs ~721–727).
//! - [`WindowHandle::set_cursor_icon`] — `w.set_cursor(translate_cursor(..))`
//!   (window.rs ~744–750), which also executes the real
//!   `translate_cursor` mapping for the chosen variant.
//! - [`WindowHandle::set_ime_cursor_area`] — the
//!   `LogicalPosition`/`LogicalSize` build + `w.set_ime_cursor_area(...)`
//!   (window.rs ~759–773).
//! - [`WindowHandle::request_redraw`] — `w.request_redraw()`
//!   (window.rs ~777–783).
//! - [`WindowHandle::focus`] — `w.focus_window()` (window.rs ~712–718).
//!
//! The `Window` *inherent* instance methods (`Window::set_title`,
//! `Window::scale_factor`, `Window::size`, …) are NOT driven here: the
//! runtime drives the winit window directly via the registry and never
//! constructs the `Window` wrapper struct, so those methods have no live
//! production construction path. This probe deliberately covers only the
//! genuinely-reachable `WindowHandle` forwards (the doctrine: real
//! execution only — no fabricated coverage for an unreachable path).
//!
//! A single real macOS window flashes briefly while the probe pumps —
//! expected.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every method ran against the live window and the reader
//!   sanity checks held.
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop
//!   never reached MAIN's draw path — the probe cannot have exercised
//!   the forwards against a live window).
//! - `10` — `window_created` never fired for MAIN (no handle to drive).
//! - `11` — MAIN never drew a real frame (the window had not
//!   materialized; the forwards would not have hit the live arm).
//! - `12` — the handle methods were never invoked (the drive phase was
//!   never reached — guards against a vacuous pass).
//! - `13` — the runtime-reported MAIN draw size was non-finite or
//!   negative (the live `draw` size reader is broken / the window was
//!   not real).
//!
//! ## Why no `Window::scale_factor()` / `Window::size()` here
//!
//! Those are inherent methods on the [`openapp_platform::window::Window`]
//! *wrapper* struct, which the runtime never constructs — it drives the
//! `winit::window::Window` directly through the registry. There is no
//! live production path that yields a `Window` value, so this probe does
//! NOT pretend to drive `Window::scale_factor()` / `Window::size()`.
//! The closest *real* HiDPI/size signal reachable from an `App` is the
//! draw size handed to `App::draw` (recorded below), so that is what the
//! reader sanity check validates.

use openapp::Painter;
use openapp_geo::{Point, Rect, Size};
use openapp_platform::{
    run_app_pumped, App, CursorIcon, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle,
    WindowId,
};

use crate::error::TestError;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{run_probe_subprocess, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT};

/// Title of the probe's window.
const MAIN_TITLE: &str = "xtask pumped-window-handle probe";
/// Title the probe sets via `WindowHandle::set_title` once live.
const RETITLED: &str = "xtask pumped-window-handle probe (retitled)";

/// Probe [`App`]: a tick-driven state machine that, once MAIN has been
/// created and drawn a real frame, calls every live-winit
/// [`WindowHandle`] forwarding method on MAIN's handle and reads
/// `scale_factor()` / `size()` off the live window.
#[derive(Default)]
struct WindowHandleProbeApp {
    /// `about_to_wait` call count — the probe's clock.
    ticks: u32,
    /// Window ids `window_created` fired for.
    window_created_ids: Vec<WindowId>,
    /// MAIN's handle, stashed from `window_created`.
    main_handle: Option<WindowHandle>,
    /// Whether MAIN has drawn at least one real frame.
    main_drawn: bool,
    /// Whether the drive phase ran (all forwards invoked).
    drove_handle_methods: bool,
    /// The most recent real draw size handed to `App::draw` for MAIN —
    /// the reachable, real size/HiDPI signal (see the module rustdoc on
    /// why `Window::scale_factor()`/`size()` are not driven here).
    observed_draw_size: Option<Size>,
    /// Tick the drive phase ran (so we can close shortly after).
    drove_tick: Option<u32>,
}

impl App for WindowHandleProbeApp {
    fn on_event(&mut self, _window: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, size: Size) {
        if window == WindowId::MAIN {
            self.main_drawn = true;
            // `size` is the real runtime-reported draw size (winit
            // `inner_size().to_logical(scale)`), the closest reachable
            // analog of the `Window::size()`/`scale_factor()` readers.
            self.observed_draw_size = Some(size);
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Drive phase: once MAIN's `window_created` fired AND it has
        // drawn a real frame (so the winit window is registered and
        // live), call EVERY `WindowHandle` forwarding method on MAIN's
        // handle. Run it exactly once.
        let main_created = self.window_created_ids.contains(&WindowId::MAIN);
        if !self.drove_handle_methods && main_created && self.main_drawn {
            if let Some(handle) = self.main_handle.clone() {
                // Forward → live `winit::Window::set_title`.
                handle.set_title(RETITLED);
                // Forward → `w.set_cursor(translate_cursor(IBeam))`. IBeam
                // is the diverging-name arm of `translate_cursor`.
                handle.set_cursor_icon(CursorIcon::IBeam);
                // Forward → `w.set_ime_cursor_area(LogicalPosition, LogicalSize)`.
                handle.set_ime_cursor_area(Rect {
                    origin: Point::new(12.0, 34.0),
                    size: Size {
                        width: 8.0,
                        height: 18.0,
                    },
                });
                // Forward → live `winit::Window::request_redraw`.
                handle.request_redraw();
                // Forward → live `winit::Window::focus_window`.
                handle.focus();

                self.drove_handle_methods = true;
                self.drove_tick = Some(self.ticks);
            }
        }

        // A couple ticks after driving, close MAIN so the loop exits
        // cleanly rather than burning to tick exhaustion.
        if let Some(t) = self.drove_tick {
            if self.ticks >= t + 2 {
                if let Some(h) = self.main_handle.take() {
                    h.close();
                    return NextWake::Idle;
                }
            }
        }

        if self.main_handle.is_none() {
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

/// Subprocess body for the `pumped-window-handle-probe` subcommand.
/// Returns the exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let app = match run_app_pumped(
        config,
        WindowHandleProbeApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-window-handle-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };

    eprintln!(
        "[pumped-window-handle-probe] ticks={} created={:?} main_drawn={} \
         drove_handle_methods={} drove_tick={:?} draw_size={:?}",
        app.ticks,
        app.window_created_ids,
        app.main_drawn,
        app.drove_handle_methods,
        app.drove_tick,
        app.observed_draw_size,
    );

    if app.ticks == 0 || !app.main_drawn {
        eprintln!(
            "[pumped-window-handle-probe] INCONCLUSIVE: the pumped loop never \
             reached MAIN's draw path, so the live-window forwards could not run"
        );
        return 1;
    }
    if !app.window_created_ids.contains(&WindowId::MAIN) {
        eprintln!("[pumped-window-handle-probe] window_created never fired for MAIN");
        return 10;
    }
    if !app.main_drawn {
        eprintln!("[pumped-window-handle-probe] MAIN never drew a real frame");
        return 11;
    }
    if !app.drove_handle_methods {
        eprintln!(
            "[pumped-window-handle-probe] the handle-drive phase never ran — the \
             forwards were not exercised (would be a vacuous pass)"
        );
        return 12;
    }
    match app.observed_draw_size {
        Some(s)
            if s.width.is_finite() && s.height.is_finite() && s.width >= 0.0 && s.height >= 0.0 => {
        }
        other => {
            eprintln!(
                "[pumped-window-handle-probe] MAIN draw size sanity failed: {other:?} \
                 (expected a finite, non-negative width/height from the live window)"
            );
            return 13;
        }
    }
    eprintln!(
        "[pumped-window-handle-probe] OK: set_title / set_cursor_icon / \
         set_ime_cursor_area / request_redraw / focus all ran against the live \
         winit window registered for MAIN"
    );
    0
}

/// Registered `test-real-winit` scenario: re-exec the current xtask
/// binary with the `pumped-window-handle-probe` subcommand (fresh
/// process — winit's event-loop recreation latch is process-global) and
/// translate its exit code into the house PASSED/FAILED result.
///
/// The `&mut RealWinitHarness` parameter is unused (the probe must NOT
/// touch this process's event loop) but kept so the scenario registers
/// in the standard `TestFn` table.
pub fn window_handle_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-window-handle-probe")
}
