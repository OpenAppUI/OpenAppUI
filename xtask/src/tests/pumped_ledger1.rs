//! Ledger bug #1 behavioral witness via the `run_app_pumped` real-loop
//! seam (spike).
//!
//! ## What this proves
//!
//! `docs/openapp-platform-deficiency.md` §"Untestable-band inspection
//! ledger" bug #1: the MAIN/initial window never receives
//! [`openapp_platform::App::window_created`] — `OpenAppHandler::resumed`'s
//! create path has no hook call (the sole call site is
//! `drain_pending_windows`, which only serves deferred
//! `WindowHandle::open` requests). The existing
//! `spec_red_lifecycle_main_window.rs` witness pins this at the SOURCE
//! level; this scenario upgrades it to a BEHAVIORAL observation: a
//! probe [`RecorderApp`] driven through the **real** winit event loop
//! (real `NSApplication`, real window, real softbuffer/Skia redraw)
//! records which `App` callbacks actually fire. Today `draw` /
//! `on_event` / `about_to_wait` fire for MAIN while `window_created`
//! does not — the scenario REPORTS that as a failure ("LEDGER #1
//! OBSERVED LIVE") and flips GREEN automatically once the production
//! hook call lands.
//!
//! ## Why a subprocess (winit recreation latch)
//!
//! winit 0.30 latches `EVENT_LOOP_CREATED` process-globally on the
//! first `EventLoop` construction and never resets it
//! (`winit-0.30.13/src/event_loop.rs:119`), and delivers the
//! `Resumed` init event only on the FIRST pump after app launch. The
//! `test-real-winit` runner's `RealWinitHarness` already owns this
//! process's one event loop, so the pumped probe cannot run in the
//! runner's process at all — and could not see `Resumed` even if it
//! shared the loop. The registered scenario therefore re-execs the
//! current xtask binary with the `pumped-ledger1-probe` subcommand:
//! the subprocess is a fresh process whose first (and only) event-loop
//! owner is [`openapp_platform::run_app_pumped`]. "One pumped run per
//! process" is the seam's documented contract; the subprocess IS the
//! process.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0` — seam drove the real loop AND `window_created` fired for
//!   MAIN: the production bug is fixed; the scenario PASSES.
//! - `3` — seam drove the real loop (window materialized, `draw` /
//!   `on_event` reached MAIN) but `window_created` never fired for
//!   MAIN: ledger #1 observed live; the scenario FAILS with the
//!   diagnostic. This is today's expected outcome — the behavioral
//!   RED witness.
//! - anything else — the seam itself failed (no window, no callbacks,
//!   event-loop init error): the scenario FAILS as inconclusive.

use std::process::Command;
use std::time::Duration;

use openapp::Painter;
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
};

use crate::error::TestError;
use crate::runner::RealWinitHarness;

/// Subprocess exit code meaning "seam worked; ledger #1 observed live"
/// (window materialized + callbacks fired for MAIN, but
/// `window_created` did not).
pub const EXIT_LEDGER1_OBSERVED: i32 = 3;

/// Pump budget for the probe subprocess. 150 ticks × 8 ms-per-tick =
/// up to ~1.2 s wall-clock — generous for "window appears + first
/// redraw + resize burst", conservative for a probe that should finish
/// in well under 2 s on a healthy host (the harness's own
/// `open_window` budget is 100 × 8 ms for the same window-create
/// path).
const PROBE_MAX_TICKS: u32 = 150;

/// Per-pump-tick timeout — same 8 ms cadence as
/// `crate::runner::PER_TICK_TIMEOUT`.
const PROBE_TICK_TIMEOUT: Duration = Duration::from_millis(8);

/// Probe [`App`] that records which trait callbacks the real loop
/// delivers, and for which windows. Pure recorder: every callback
/// returns the trait-default behavior so the production
/// `OpenAppHandler` paths are exercised unmodified.
#[derive(Default)]
pub struct RecorderApp {
    /// Window ids passed to `App::window_created` (ledger #1: stays
    /// empty for MAIN today).
    pub window_created_ids: Vec<WindowId>,
    /// Deduped window ids that received at least one `App::on_event`.
    pub on_event_window_ids: Vec<WindowId>,
    /// Discriminant names of the first few recorded events (diagnostic
    /// color for the report; not asserted on).
    pub on_event_kinds: Vec<String>,
    /// Deduped window ids that received at least one `App::draw` (a
    /// real softbuffer/Skia frame happened for that window).
    pub draw_window_ids: Vec<WindowId>,
    /// Number of `App::about_to_wait` calls (proves the loop pumped).
    pub about_to_wait_calls: u32,
}

impl App for RecorderApp {
    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        if !self.on_event_window_ids.contains(&window) {
            self.on_event_window_ids.push(window);
        }
        if self.on_event_kinds.len() < 8 {
            // Record the variant name only (Debug output up to the
            // first space / brace) — enough to see Resize / MouseMove
            // arrive without flooding the report.
            let dbg = format!("{event:?}");
            let kind: String = dbg
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if !self.on_event_kinds.contains(&kind) {
                self.on_event_kinds.push(kind);
            }
        }
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        if !self.draw_window_ids.contains(&window) {
            self.draw_window_ids.push(window);
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.about_to_wait_calls += 1;
        NextWake::Idle
    }

    fn window_created(&mut self, id: WindowId, _config: &WindowConfig, _handle: &WindowHandle) {
        self.window_created_ids.push(id);
    }
}

/// Subprocess body for the `pumped-ledger1-probe` subcommand: drive a
/// [`RecorderApp`] through [`run_app_pumped`] on this (fresh) process's
/// main thread, print the observation report to stderr, and return the
/// exit code per the module-level protocol.
///
/// A real window appears briefly while the probe pumps — expected; the
/// runner's scenario wrapper forwards this report into the
/// `test-real-winit` output.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default()
        .title("xtask pumped-ledger1 probe")
        .size(Size {
            width: 320.0,
            height: 200.0,
        });

    let recorder = match run_app_pumped(
        config,
        RecorderApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };

    let fmt_ids = |ids: &[WindowId]| -> String {
        let raws: Vec<u64> = ids.iter().map(|id| id.raw().get()).collect();
        format!("{raws:?}")
    };
    eprintln!(
        "[pumped-probe] pumped {PROBE_MAX_TICKS} ticks max ({}ms per tick)",
        PROBE_TICK_TIMEOUT.as_millis()
    );
    eprintln!(
        "[pumped-probe] about_to_wait calls: {}",
        recorder.about_to_wait_calls
    );
    eprintln!(
        "[pumped-probe] draw fired for window ids: {}",
        fmt_ids(&recorder.draw_window_ids)
    );
    eprintln!(
        "[pumped-probe] on_event fired for window ids: {} (kinds: {:?})",
        fmt_ids(&recorder.on_event_window_ids),
        recorder.on_event_kinds
    );
    eprintln!(
        "[pumped-probe] window_created hook fired for window ids: {}",
        fmt_ids(&recorder.window_created_ids)
    );

    // Seam-liveness gate: the probe is only conclusive if the real
    // loop demonstrably ran the MAIN window's production paths.
    let main_alive = recorder.draw_window_ids.contains(&WindowId::MAIN)
        || recorder.on_event_window_ids.contains(&WindowId::MAIN);
    if recorder.about_to_wait_calls == 0 || !main_alive {
        eprintln!(
            "[pumped-probe] INCONCLUSIVE: the pumped loop never reached the \
             MAIN window's draw/on_event paths — cannot witness ledger #1"
        );
        return 1;
    }

    if recorder.window_created_ids.contains(&WindowId::MAIN) {
        eprintln!("[pumped-probe] window_created fired for MAIN — ledger #1 is FIXED");
        0
    } else {
        eprintln!(
            "[pumped-probe] LEDGER #1 OBSERVED LIVE: window_created never fired \
             for MAIN (draw/on_event did) — resumed's create path skips the \
             App::window_created hook; only drain_pending_windows calls it"
        );
        EXIT_LEDGER1_OBSERVED
    }
}

/// Registered `test-real-winit` scenario: re-exec the current xtask
/// binary with the `pumped-ledger1-probe` subcommand (fresh process —
/// see the module rustdoc for the winit recreation-latch rationale),
/// forward its report, and translate its exit code into the house
/// PASSED/FAILED result.
///
/// EXPECTED TODAY: FAILED with "LEDGER #1 OBSERVED LIVE: window_created
/// never fired for MAIN" — this scenario is the behavioral RED witness
/// for ledger bug #1 and flips GREEN when the production fix lands.
///
/// The `&mut RealWinitHarness` parameter is unused (the probe must NOT
/// touch this process's event loop) but kept so the scenario registers
/// in the standard `TestFn` table.
pub fn ledger1_window_created_fires_for_main(
    _harness: &mut RealWinitHarness,
) -> Result<(), TestError> {
    let exe = std::env::current_exe()
        .map_err(|e| TestError::Other(format!("current_exe() failed: {e}")))?;
    let output = Command::new(&exe)
        .arg("pumped-ledger1-probe")
        .output()
        .map_err(|e| {
            TestError::Other(format!(
                "failed to spawn pumped probe subprocess {}: {e}",
                exe.display()
            ))
        })?;

    // Forward the probe's report so the observation lands in the
    // runner's output stream.
    eprint!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));

    match output.status.code() {
        Some(0) => Ok(()),
        Some(code) if code == EXIT_LEDGER1_OBSERVED => Err(TestError::Assertion(
            "LEDGER #1 OBSERVED LIVE: window_created never fired for MAIN — \
             the real pumped loop delivered draw/on_event to the main window \
             but the App::window_created hook was never invoked (resumed's \
             create path has no hook call; sole call site is \
             drain_pending_windows). See docs/openapp-platform-deficiency.md \
             §Untestable-band inspection ledger, bug #1."
                .to_owned(),
        )),
        code => Err(TestError::Other(format!(
            "pumped probe subprocess inconclusive (exit {code:?}) — the seam \
             did not reach the MAIN window's production paths; see the \
             forwarded [pumped-probe] report above"
        ))),
    }
}
