//! Pumped lifecycle probe: the macOS NSAppearance **KVO observer** live
//! install → fire → synchronous-read → teardown path, driven through the
//! real winit loop by flipping the app-wide NSAppearance mid-pump.
//!
//! ## What this drives (`crates/openapp-platform/src/macos/appearance.rs`)
//!
//! This is the behavioral witness for the appearance KVO band that the
//! `--lib` tests cannot reach (cargo-test workers are off the OS main
//! thread, so `MainThreadMarker::new()` returns `None` and the install /
//! read / KVO paths short-circuit). Here the pumped loop runs ON the
//! main thread, so every production path runs for real:
//!
//! - **`register_appearance_observer_hook`** — `run_app_pumped` calls it
//!   at startup (app.rs:1711), registering BOTH the observer-install hook
//!   and the synchronous `read_system_appearance_is_dark` reader hook.
//! - **`install_observer` (full path)** — the probe constructs
//!   `Theme::system_signal()` inside `window_created(MAIN)`. The hook is
//!   already present, so `openapp_style::platform_bridge::install_appearance_observer`
//!   fires the hook synchronously on the main thread:
//!   `require_main_thread_for_appearance_observer` → `Some(mtm)`,
//!   `read_current_theme` (the seed read of `NSApp.effectiveAppearance`),
//!   `AppearanceObserver::new`, and
//!   `app.addObserver_forKeyPath_options_context(...)` — registering the
//!   real KVO observation on `NSApp.effectiveAppearance`, owned by an
//!   `AppearanceObserverGuard` in the `INSTALLED_OBSERVERS` registry.
//! - **`observe_value` (the KVO callback)** — mid-pump the probe calls
//!   `NSApplication::setAppearance(Some(darkAqua))` on the main thread.
//!   KVO observers registered in THIS process DO fire on `setAppearance:`
//!   (the cross-process caveat in the module rustdoc does not apply to a
//!   same-process appearance flip), so `observe_value` runs: it reads the
//!   `NSKeyValueChangeNewKey` slot, downcasts to `NSAppearance`,
//!   classifies via `is_dark_appearance`, and writes `Theme::dark()` into
//!   the signal. The probe peeks the signal and witnesses the change.
//!   Flipping back to `aqua` fires it again with `Theme::light()`.
//! - **`read_system_appearance_is_dark` (synchronous main-thread read)**
//!   — the probe calls `openapp::Theme::system()` on the main thread,
//!   which routes through the registered reader hook into
//!   `read_system_appearance_is_dark` → `NSApp(mtm).effectiveAppearance()`
//!   → `is_dark_appearance`. The probe checks the synchronous read tracks
//!   the live appearance after the dark flip.
//! - **`uninstall_observers` + `AppearanceObserverGuard::Drop`** —
//!   closing the last window (MAIN) exits the loop, which runs the
//!   handler's `exiting` → `crate::macos::appearance::uninstall_observers`
//!   → drains the registry → each guard's `Drop` calls
//!   `removeObserver_forKeyPath_context(...)` on `NSApp` — the ledger #10
//!   KVO deregistration path.
//!
//! The probe restores the process appearance to `None` (the original
//! system-follow state) BEFORE issuing the final close, so the per-process
//! appearance override does not leak past the probe (process exit would
//! clean it up regardless, but this is tidy).
//!
//! A real macOS window flashes briefly while the probe pumps, and its
//! titlebar visibly flips dark then light as the appearance toggles —
//! expected.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every assertion held: observer installed (seed read landed),
//!   the dark flip's KVO write reached the signal, the synchronous read
//!   tracked the dark appearance, the light flip's KVO write reached the
//!   signal, and the loop exited (teardown ran).
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop
//!   never reached MAIN's draw path so the observer was never installed).
//! - `10` — `window_created` never fired for MAIN, so the probe never
//!   constructed the signal / installed the observer.
//! - `11` — the dark appearance flip's KVO callback never wrote
//!   `Theme::dark()` into the signal (the observer did not fire, or
//!   classified wrong).
//! - `12` — the synchronous `Theme::system()` read did NOT report dark
//!   while the app appearance was darkAqua (the
//!   `read_system_appearance_is_dark` main-thread path is wrong).
//! - `13` — the light appearance flip's KVO callback never restored
//!   `Theme::light()` in the signal (the observer stopped firing, or the
//!   light classification is wrong).
//! - `14` — the AppKit appearance-flip FFI helper itself errored
//!   (`NSAppearance::appearanceNamed` returned `None`, or
//!   `MainThreadMarker::new()` returned `None` from inside the pump —
//!   would mean the loop is not on the main thread).
//! - `15` — the loop failed to exit after the final close (wall-clock
//!   witness; the `exiting`/`uninstall_observers` teardown never ran).

use openapp::Painter;
use openapp::{ReadSignal, Theme};
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
};

use crate::error::TestError;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{
    run_probe_subprocess, EXIT_WALL_CLOCK_CEILING, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT,
};

/// Title of the probe's MAIN window.
const MAIN_TITLE: &str = "xtask pumped-appearance probe";

/// Which app-wide appearance to set via `NSApplication::setAppearance:`.
#[derive(Clone, Copy)]
enum FlipTo {
    /// `NSAppearanceNameDarkAqua`.
    Dark,
    /// `NSAppearanceNameAqua`.
    Light,
    /// `None` — clear the override and follow the system again.
    SystemDefault,
}

/// Flip the app-wide NSAppearance on the main thread. Drives the real KVO
/// observer registered by `install_observer` (same-process observers fire
/// on `setAppearance:`). Returns the error string on FFI failure.
fn set_app_appearance(to: FlipTo) -> Result<(), String> {
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    };
    use objc2_foundation::MainThreadMarker;

    // The pumped loop runs on the OS main thread, so this must succeed;
    // a `None` here means the loop is NOT on the main thread (a real
    // failure worth surfacing).
    let mtm = MainThreadMarker::new()
        .ok_or_else(|| "MainThreadMarker::new() returned None inside the pump".to_owned())?;
    let app: objc2::rc::Retained<NSApplication> = NSApplication::sharedApplication(mtm);

    match to {
        FlipTo::SystemDefault => {
            app.setAppearance(None);
        }
        FlipTo::Dark | FlipTo::Light => {
            // SAFETY: `NSAppearanceNameDarkAqua` / `NSAppearanceNameAqua`
            // are Apple-documented extern `NSAppearanceName` statics;
            // reading them yields valid `&NSString` handles.
            // `appearanceNamed:` is a safe class method that returns the
            // named appearance (or `None` if the system does not vend it).
            let name: &objc2_foundation::NSString = unsafe {
                match to {
                    FlipTo::Dark => NSAppearanceNameDarkAqua,
                    _ => NSAppearanceNameAqua,
                }
            };
            let appearance = NSAppearance::appearanceNamed(name)
                .ok_or_else(|| format!("NSAppearance::appearanceNamed({name:?}) returned None"))?;
            app.setAppearance(Some(&appearance));
        }
    }
    Ok(())
}

/// Probe [`App`]: installs the real NSAppearance observer (by minting a
/// `Theme::system_signal()`), then flips the app-wide appearance
/// dark → light mid-pump and records whether each KVO write reached the
/// signal + whether the synchronous reader tracked the dark flip.
#[derive(Default)]
struct AppearanceProbeApp {
    /// `about_to_wait` tick counter — the probe's clock.
    ticks: u32,
    /// Window ids `window_created` fired for.
    window_created_ids: Vec<WindowId>,
    /// Deduped window ids that received at least one `draw`.
    draw_ids: Vec<WindowId>,
    /// MAIN's handle, stashed for the final programmatic close.
    main_handle: Option<WindowHandle>,
    /// The system-appearance signal — minted in `window_created`, which
    /// installs the real KVO observer. The KVO callback writes into THIS
    /// signal; the probe peeks it to witness the change.
    theme_signal: Option<ReadSignal<Theme>>,
    /// The seed value the install path wrote (`read_current_theme` →
    /// `signal.set(current)`), read once right after install.
    seeded_is_dark: Option<bool>,
    /// Whether the signal observed `Theme::dark()` after the dark flip
    /// (the dark KVO write reached the signal).
    saw_dark_after_dark_flip: bool,
    /// Whether `Theme::system()` (the synchronous reader path) reported
    /// dark while the app appearance was darkAqua.
    sync_read_dark_while_dark: bool,
    /// Whether the signal observed `Theme::light()` after the light flip
    /// (the light KVO write reached the signal).
    saw_light_after_light_flip: bool,
    /// Tick the dark flip was issued.
    dark_flip_tick: Option<u32>,
    /// Tick the light flip was issued.
    light_flip_tick: Option<u32>,
    /// Tick the final MAIN close was issued.
    close_tick: Option<u32>,
    /// First FFI error from `set_app_appearance`, if any.
    flip_error: Option<String>,
}

impl App for AppearanceProbeApp {
    fn on_event(&mut self, _window: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        if !self.draw_ids.contains(&window) {
            self.draw_ids.push(window);
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Bail out promptly if a flip helper already errored — close MAIN
        // so the failure surfaces as exit 14 rather than tick exhaustion.
        if self.flip_error.is_some() {
            if self.close_tick.is_none() {
                if let Some(h) = self.main_handle.take() {
                    h.close();
                    self.close_tick = Some(self.ticks);
                }
            }
            return if self.close_tick.is_some() {
                NextWake::Idle
            } else {
                NextWake::Soon
            };
        }

        // The signal is minted in `window_created(MAIN)`. Until it exists
        // (and MAIN has drawn at least once) just keep polling so the
        // window settles and the real observer is live.
        let Some(ref signal) = self.theme_signal else {
            return NextWake::Soon;
        };

        // Phase 1 (a few ticks after install): flip the app appearance to
        // darkAqua on the main thread. The real KVO observer fires and
        // writes Theme::dark() into the signal.
        if self.dark_flip_tick.is_none() && self.ticks >= 3 {
            if let Err(e) = set_app_appearance(FlipTo::Dark) {
                self.flip_error = Some(format!("dark flip: {e}"));
                return NextWake::Soon;
            }
            self.dark_flip_tick = Some(self.ticks);
            return NextWake::Soon;
        }

        // Phase 2 (>=2 ticks after the dark flip — the KVO change is
        // delivered on the runloop, so give it a tick to land): peek the
        // signal for the dark write, and exercise the SYNCHRONOUS reader
        // path while the appearance is still dark.
        if let Some(t) = self.dark_flip_tick {
            if self.light_flip_tick.is_none() && self.ticks >= t + 2 {
                if signal.peek().is_dark() {
                    self.saw_dark_after_dark_flip = true;
                }
                // Synchronous production read path: Theme::system() ->
                // read_system_appearance_is_dark -> NSApp.effectiveAppearance.
                if Theme::system().is_dark() {
                    self.sync_read_dark_while_dark = true;
                }

                // Now flip back to light (aqua) — the observer fires again
                // and must restore Theme::light() in the signal.
                if let Err(e) = set_app_appearance(FlipTo::Light) {
                    self.flip_error = Some(format!("light flip: {e}"));
                    return NextWake::Soon;
                }
                self.light_flip_tick = Some(self.ticks);
                return NextWake::Soon;
            }
        }

        // Phase 3 (>=2 ticks after the light flip): peek the signal for
        // the light write, restore the process appearance to the system
        // default, then close MAIN — the last-window exit gate ends the
        // loop, running `exiting` -> `uninstall_observers` ->
        // AppearanceObserverGuard::Drop (removeObserver).
        if let Some(t) = self.light_flip_tick {
            if self.close_tick.is_none() && self.ticks >= t + 2 {
                if signal.peek().is_dark() {
                    // still dark — leave saw_light false (exit 13)
                } else {
                    self.saw_light_after_light_flip = true;
                }
                // Tidy: clear the per-process override before exit.
                let _ = set_app_appearance(FlipTo::SystemDefault);
                if let Some(h) = self.main_handle.take() {
                    h.close();
                    self.close_tick = Some(self.ticks);
                }
            }
        }

        // Poll + per-window redraw every tick keeps MAIN producing frames
        // so the draw-liveness witness is deterministic. Drop to Idle once
        // the final close is issued (so the post-close pumps do not free-
        // run the tick clock toward exhaustion before winit reports Exit).
        if self.close_tick.is_some() {
            NextWake::Idle
        } else {
            NextWake::Soon
        }
    }

    fn window_created(&mut self, id: WindowId, _config: &WindowConfig, handle: &WindowHandle) {
        self.window_created_ids.push(id);
        if id == WindowId::MAIN {
            self.main_handle = Some(handle.clone());
            // Mint the system-appearance signal. The observer-install hook
            // was registered by `run_app_pumped` at startup, so this fires
            // `install_observer` synchronously on the main thread RIGHT
            // HERE: the real KVO observer is now registered on
            // `NSApp.effectiveAppearance`, owned by an
            // `AppearanceObserverGuard` in the registry, and the signal is
            // seeded with the current appearance.
            let signal = Theme::system_signal();
            self.seeded_is_dark = Some(signal.peek().is_dark());
            self.theme_signal = Some(signal);
        }
    }
}

/// Subprocess body for the `pumped-appearance-probe` subcommand. Returns
/// the exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let started = std::time::Instant::now();
    let app = match run_app_pumped(
        config,
        AppearanceProbeApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-appearance-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };
    let elapsed = started.elapsed();

    eprintln!("[pumped-appearance-probe] run_app_pumped returned after {elapsed:?}");
    eprintln!(
        "[pumped-appearance-probe] ticks={} created={:?} drawn={:?} seeded_is_dark={:?} \
         dark_flip_tick={:?} saw_dark_after_dark_flip={} sync_read_dark_while_dark={} \
         light_flip_tick={:?} saw_light_after_light_flip={} close_tick={:?} flip_error={:?}",
        app.ticks,
        app.window_created_ids,
        app.draw_ids,
        app.seeded_is_dark,
        app.dark_flip_tick,
        app.saw_dark_after_dark_flip,
        app.sync_read_dark_while_dark,
        app.light_flip_tick,
        app.saw_light_after_light_flip,
        app.close_tick,
        app.flip_error,
    );

    if app.ticks == 0 || !app.draw_ids.contains(&WindowId::MAIN) {
        eprintln!(
            "[pumped-appearance-probe] INCONCLUSIVE: the pumped loop never reached \
             MAIN's draw path — the observer was never installed"
        );
        return 1;
    }
    if let Some(e) = &app.flip_error {
        eprintln!("[pumped-appearance-probe] appearance-flip FFI failed: {e}");
        return 14;
    }
    if !app.window_created_ids.contains(&WindowId::MAIN) {
        eprintln!(
            "[pumped-appearance-probe] window_created never fired for MAIN — the \
             probe never minted the signal / installed the observer"
        );
        return 10;
    }
    if !app.saw_dark_after_dark_flip {
        eprintln!(
            "[pumped-appearance-probe] the dark appearance flip's KVO callback never \
             wrote Theme::dark() into the signal (observe_value did not fire, or \
             is_dark_appearance misclassified darkAqua)"
        );
        return 11;
    }
    if !app.sync_read_dark_while_dark {
        eprintln!(
            "[pumped-appearance-probe] Theme::system() (the synchronous \
             read_system_appearance_is_dark main-thread path) did NOT report dark \
             while the app appearance was darkAqua"
        );
        return 12;
    }
    if !app.saw_light_after_light_flip {
        eprintln!(
            "[pumped-appearance-probe] the light appearance flip's KVO callback never \
             restored Theme::light() in the signal (observe_value stopped firing, or \
             is_dark_appearance misclassified aqua)"
        );
        return 13;
    }
    if elapsed > EXIT_WALL_CLOCK_CEILING {
        eprintln!(
            "[pumped-appearance-probe] loop failed to exit after the final close \
             (burned {elapsed:?}) — the `exiting`/uninstall_observers teardown never \
             ran the KVO deregistration"
        );
        return 15;
    }
    eprintln!(
        "[pumped-appearance-probe] OK: real NSAppearance observer installed, the \
         dark+light KVO flips both reached the signal, the synchronous reader tracked \
         the dark appearance, and the loop exited (uninstall_observers + \
         AppearanceObserverGuard::Drop ran)"
    );
    0
}

/// Registered `test-real-winit` scenario: re-exec the current xtask
/// binary with the `pumped-appearance-probe` subcommand (fresh process —
/// winit's event-loop recreation latch is process-global) and translate
/// its exit code into the house PASSED/FAILED result.
///
/// The `&mut RealWinitHarness` parameter is unused (the probe must NOT
/// touch this process's event loop) but kept so the scenario registers in
/// the standard `TestFn` table.
pub fn appearance_kvo_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-appearance-probe")
}
