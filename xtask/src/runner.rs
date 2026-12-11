//! `RealWinitHarness` — the macOS main-thread test runner that owns
//! the winit `EventLoop`, drives a real AppKit `NSApplication`, and
//! exposes a bounded-pump-step API to test functions.
//!
//! Architecturally the inverse of `crates/openapp-platform/src/run_synthetic.rs`:
//! `run_synthetic` constructs an `OpenAppHandler` *outside* of winit and
//! feeds it synthesized `UiEvent`s; this harness drives a *real* winit
//! `EventLoop` and lets AppKit / winit produce the events.
//!
//! ## winit `EventLoop::pump_app_events` not `EventLoop::run_app`
//!
//! `EventLoop::run_app` takes ownership of the main thread and never
//! returns — useless for a test runner. winit 0.30 ships
//! `winit::platform::pump_events::EventLoopExtPumpEvents::pump_app_events`
//! for exactly this case: pump for a bounded duration / event count,
//! then return control. macOS / Linux / Windows / Android all support
//! it; web / iOS do not (per winit's docs).
//!
//! ## Foreign types in the public surface
//!
//! Per the test-runner exemption documented at the crate root,
//! `winit::window::WindowId` appears in `RealWinitHarness::open_window`'s
//! return type and in `HarnessEvent`'s variants. The exemption is
//! recorded in `docs/build/impl/p1-6-2-xtask-test-real-winit.md`.

use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::{Window, WindowAttributes, WindowId};

use crate::error::TestError;
use crate::event_post::{self, KeyDirection};
use crate::input_source::{self, InputSourceLang, PriorInputSource};

/// Default per-pump-tick timeout. winit's `pump_app_events` uses this as
/// the maximum time it may block waiting for the OS. ZERO is "non-
/// blocking; return immediately if no events are pending."
const PER_TICK_TIMEOUT: Duration = Duration::from_millis(8);

/// Events the harness records during `RealWinitHarness::pump_events`.
/// Test code asserts on the resulting sequence to verify the production
/// AppKit path was exercised.
///
/// ## Variant subset
///
/// Only the user-meaningful subset of winit's event vocabulary is
/// surfaced here — the IME callbacks (P1.6.3 load-bearing), window
/// open/close, and the synthesized key-down / key-up. Resize / focus /
/// pointer events stay internal; v0.1's IME sanity tests don't need
/// them.
#[derive(Debug, Clone)]
pub enum HarnessEvent {
    /// A real winit window was created and AppKit has acknowledged it.
    WindowOpened(WindowId),
    /// A synthetic `NSEventTypeKeyDown` reached AppKit's dispatcher and
    /// winit translated it back into a `WindowEvent::KeyboardInput`.
    KeyDown {
        /// macOS HID key code.
        key_code: u16,
        /// Characters the keypress produced.
        characters: String,
        /// Bitmask of `NSEventModifierFlags`.
        modifiers: u64,
    },
    /// Synthetic key-up — same shape as `HarnessEvent::KeyDown`.
    KeyUp {
        /// macOS HID key code.
        key_code: u16,
        /// Characters the keypress produced.
        characters: String,
        /// Bitmask of `NSEventModifierFlags`.
        modifiers: u64,
    },
    /// AppKit `insertText:replacementRange:` callback — the load-
    /// bearing event for IME commit assertions in P1.6.3.
    ImeCommit(String),
    /// AppKit `setMarkedText:selectedRange:replacementRange:` callback
    /// — the load-bearing event for IME composition assertions in
    /// P1.6.3.
    ImeComposition {
        /// The currently-marked composition string.
        text: String,
        /// `(start, end)` selection range within `text`.
        selected_range: (usize, usize),
    },
    /// The test's window was closed.
    WindowClosed(WindowId),
}

/// Internal `ApplicationHandler` impl that records harness events and
/// forwards window-creation requests from
/// `RealWinitHarness::open_window` to winit's `&ActiveEventLoop`.
struct HarnessApp {
    pending_window: Option<WindowAttributes>,
    open_window: Option<Window>,
    open_window_id: Option<WindowId>,
    events: Vec<HarnessEvent>,
}

impl HarnessApp {
    fn new() -> Self {
        Self {
            pending_window: None,
            open_window: None,
            open_window_id: None,
            events: Vec::new(),
        }
    }
}

impl ApplicationHandler for HarnessApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // When `open_window` was called before the first pump, the
        // pending request was queued. Materialize it now.
        if let Some(attrs) = self.pending_window.take() {
            match event_loop.create_window(attrs) {
                Ok(window) => {
                    let id = window.id();
                    self.open_window_id = Some(id);
                    self.open_window = Some(window);
                    self.events.push(HarnessEvent::WindowOpened(id));
                }
                Err(e) => {
                    eprintln!("[xtask] create_window failed during resumed: {e}");
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.events.push(HarnessEvent::WindowClosed(window_id));
                self.open_window = None;
                self.open_window_id = None;
                event_loop.exit();
            }
            WindowEvent::KeyboardInput {
                event: ref key_event,
                ..
            } => {
                use winit::event::ElementState;
                let chars = key_event
                    .text
                    .as_ref()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                // Winit's `physical_key` -> `KeyCode` doesn't directly give us
                // the macOS HID key code, but for the v0.1 sanity test we only
                // assert on the variant; we record 0 as a placeholder. P1.6.3
                // IME tests assert on the `Ime` variants (commit / composition),
                // not on the key-code field, so this placeholder is acceptable.
                let key_code = 0;
                let modifiers = 0; // placeholder per same reasoning as key_code
                match key_event.state {
                    ElementState::Pressed => self.events.push(HarnessEvent::KeyDown {
                        key_code,
                        characters: chars,
                        modifiers,
                    }),
                    ElementState::Released => self.events.push(HarnessEvent::KeyUp {
                        key_code,
                        characters: chars,
                        modifiers,
                    }),
                }
            }
            WindowEvent::Ime(ime_event) => {
                use winit::event::Ime;
                match ime_event {
                    Ime::Commit(s) => self.events.push(HarnessEvent::ImeCommit(s)),
                    Ime::Preedit(text, range) => {
                        let selected_range = range.unwrap_or((0, 0));
                        self.events.push(HarnessEvent::ImeComposition {
                            text,
                            selected_range,
                        });
                    }
                    Ime::Enabled | Ime::Disabled => {
                        // Not surfaced in HarnessEvent v0.1 — IME tests
                        // (P1.6.3) assert on Commit + Preedit only.
                    }
                }
            }
            WindowEvent::Destroyed if Some(window_id) == self.open_window_id => {
                self.events.push(HarnessEvent::WindowClosed(window_id));
                self.open_window = None;
                self.open_window_id = None;
            }
            _ => {}
        }
    }
}

/// Test-runner harness — owns the macOS main thread, the winit
/// `EventLoop`, and AppKit's `NSApplication`. Test functions consume
/// `&mut RealWinitHarness` to drive real OS input.
///
/// macOS-only for v0.1. Linux / Windows xtask paths land in a follow-on
/// card.
///
/// ## Reachability (anti-pattern #8)
///
/// All `pub fn` items below are reachable from
/// `xtask::main::run_test_real_winit` (via the registered tests in
/// `crate::tests`):
/// - `Self::new` — `main.rs` constructs the harness once.
/// - `Self::open_window` — sanity test calls this.
/// - `Self::close_window` — sanity test + `main.rs` reset-between-
///   tests both call this.
/// - `Self::pump_events` — sanity test calls this; future IME tests
///   call it after every `post_key_*`.
/// - `Self::post_key_down` / `Self::post_key_up` — P1.6.3 IME tests
///   call these. P1.6.2 includes them in the public API per the card's
///   contract; reachability via the registered IME tests lands when
///   P1.6.3 merges.
///
/// The reachability map is recorded in
/// `docs/build/impl/p1-6-2-xtask-test-real-winit.md` §"Reachability map".
pub struct RealWinitHarness {
    event_loop: EventLoop<()>,
    app: HarnessApp,
    /// The system input source captured the first time
    /// `Self::set_input_source` is called. Restored by
    /// `Self::restore_input_source` (explicit) or by the harness's
    /// `Drop` (defensive — every test should restore explicitly so the
    /// system state is the same regardless of harness drop ordering).
    prior_input_source: Option<PriorInputSource>,
}

impl RealWinitHarness {
    /// Construct the harness. Initializes winit's `EventLoop` (which on
    /// macOS lazily constructs the shared `NSApplication`) and prepares
    /// the internal `ApplicationHandler`.
    ///
    /// Must be called from the macOS main thread; debug builds panic
    /// on contract violation, release builds defer to winit's own
    /// main-thread panic.
    pub fn new() -> Result<Self, TestError> {
        // SAFETY: This is a debug-assertions trust-based-contract
        // check (no `unsafe` block, but documenting here because it
        // gates the rest of the file's main-thread invariant).
        event_post::assert_main_thread("RealWinitHarness::new");

        let event_loop = EventLoop::new().map_err(|e| {
            TestError::EventLoopInit(format!("winit::event_loop::EventLoop::new failed: {e}"))
        })?;

        Ok(Self {
            event_loop,
            app: HarnessApp::new(),
            prior_input_source: None,
        })
    }

    /// Open a real winit `Window` for the current test.
    ///
    /// The window is owned by the harness; the test does not free it.
    /// Returns the winit `WindowId` so the test can correlate events.
    ///
    /// ## Implementation note
    ///
    /// winit 0.30 only allows `Window` creation via
    /// `&ActiveEventLoop::create_window`, which is reachable only from
    /// inside an `ApplicationHandler` callback. We queue the request
    /// and pump until `resumed` materializes it. Returns once the
    /// `HarnessEvent::WindowOpened` lands or the timeout budget is
    /// exhausted.
    pub fn open_window(&mut self, title: &str) -> Result<WindowId, TestError> {
        event_post::assert_main_thread("RealWinitHarness::open_window");

        let attrs = Window::default_attributes()
            .with_title(title.to_string())
            .with_visible(true);
        self.app.pending_window = Some(attrs);

        // Pump until winit calls `resumed` and we materialize the window.
        // 100 ticks × ~8ms = up to ~800ms wall-clock — generous for a
        // single window create, conservative for a test that should
        // complete in <1s.
        const MAX_OPEN_TICKS: u32 = 100;
        for _ in 0..MAX_OPEN_TICKS {
            self.event_loop
                .pump_app_events(Some(PER_TICK_TIMEOUT), &mut self.app);
            if let Some(id) = self.app.open_window_id {
                return Ok(id);
            }
        }

        Err(TestError::Timeout {
            expected: format!("HarnessEvent::WindowOpened for title '{title}'"),
            after_ticks: MAX_OPEN_TICKS,
        })
    }

    /// Post a synthetic `NSEventTypeKeyDown` to AppKit's event queue.
    ///
    /// The event flows through `keyDown:` → `interpretKeyEvents:` →
    /// NSTextInput — the production input path. NOT the synthetic-
    /// event-injection shim from
    /// `crates/openapp-platform/src/run_synthetic.rs`.
    ///
    /// `key_code` is the raw macOS HID key code (e.g., `'n'` = `0x2D`).
    /// `modifiers` is a bitmask of `NSEventModifierFlags`.
    pub fn post_key_down(
        &mut self,
        key_code: u16,
        characters: &str,
        modifiers: u64,
    ) -> Result<(), TestError> {
        event_post::post_key(KeyDirection::Down, key_code, characters, modifiers)
    }

    /// Same shape as `Self::post_key_down`, for `NSEventTypeKeyUp`.
    pub fn post_key_up(
        &mut self,
        key_code: u16,
        characters: &str,
        modifiers: u64,
    ) -> Result<(), TestError> {
        event_post::post_key(KeyDirection::Up, key_code, characters, modifiers)
    }

    /// Drive the run loop for `count` ticks (each tick = one
    /// `pump_app_events` round-trip). Returns the events recorded
    /// during this pump.
    ///
    /// Bounded so tests never hang; if the expected event hasn't landed
    /// by `count`, the test asserts on what was observed (often an
    /// empty `Vec` indicating "no event yet — keep pumping").
    pub fn pump_events(&mut self, count: u32) -> Result<Vec<HarnessEvent>, TestError> {
        event_post::assert_main_thread("RealWinitHarness::pump_events");

        let drained_before = self.app.events.len();
        for _ in 0..count {
            self.event_loop
                .pump_app_events(Some(PER_TICK_TIMEOUT), &mut self.app);
        }
        let drained: Vec<HarnessEvent> = self.app.events.drain(drained_before..).collect();
        Ok(drained)
    }

    /// Switch the system input source to `lang` for the current test.
    ///
    /// On first call within a test, the prior input source is captured
    /// and stored on the harness; subsequent calls within the same test
    /// (without an intervening `restore_input_source`) keep the
    /// originally-captured prior source unchanged so restore returns to
    /// the user's actual baseline (not an intermediate IME).
    ///
    /// On not-installed (the user does not have the requested IME
    /// enabled in System Settings > Keyboard > Text Input), returns
    /// `TestError::Other("input source <id> not installed; install via
    /// System Settings > Keyboard > Text Input")`. The test FAILS with
    /// a clear diagnostic rather than silently passing.
    ///
    /// Per P1.6.3 card AC #16 + Pitfall 1 — anti-pattern #8 / Q42-class
    /// regression door: a smoke test that silently skips on a missing
    /// IME would fail to detect a Q42-class production-reach gap.
    pub fn set_input_source(&mut self, lang: InputSourceLang) -> Result<(), TestError> {
        event_post::assert_main_thread("RealWinitHarness::set_input_source");

        if self.prior_input_source.is_none() {
            // Capture-and-select. `select_input_source` returns the
            // captured prior source if and only if the new selection
            // succeeded; if it returns Err the prior was not switched.
            let prior = input_source::select_input_source(lang)?;
            self.prior_input_source = Some(prior);
        } else {
            // Already captured the prior source — just switch.
            // We resolve the source ID by enumerating again (we don't
            // hold a +1 retain on the new source; the inner helper
            // does the lookup-then-select cycle).
            let _capture = input_source::select_input_source(lang)?;
            // The returned `_capture` is the just-prior source (the
            // one we set on the previous call to set_input_source);
            // drop it — we keep the harness's earlier capture as the
            // restore target.
        }
        Ok(())
    }

    /// Restore the input source captured at the first
    /// `Self::set_input_source` call. Idempotent (no-op when no prior
    /// source is recorded).
    ///
    /// Tests SHOULD call this before returning so the user's system
    /// state is the same after the test as before. The harness's
    /// `Drop` impl also restores defensively in case the test panicked
    /// or returned `Err` mid-flight.
    pub fn restore_input_source(&mut self) -> Result<(), TestError> {
        event_post::assert_main_thread("RealWinitHarness::restore_input_source");

        if let Some(prior) = self.prior_input_source.take() {
            input_source::restore_input_source(&prior)?;
            // `prior` is dropped here — CFRelease balances the +1
            // retain captured by `current_input_source`.
        }
        Ok(())
    }

    /// Close the current test's window cleanly. Idempotent — safe to
    /// call when no window is open. Resets harness state so the next
    /// test starts from a clean slate.
    pub fn close_window(&mut self) -> Result<(), TestError> {
        event_post::assert_main_thread("RealWinitHarness::close_window");

        // Drop the window first; winit will then emit Destroyed during
        // the next pump, which lets us record HarnessEvent::WindowClosed.
        self.app.open_window = None;
        let closed_id = self.app.open_window_id.take();

        // Pump a few ticks so winit can emit any pending Destroyed
        // events. Bounded so close_window is always quick.
        const CLOSE_DRAIN_TICKS: u32 = 16;
        for _ in 0..CLOSE_DRAIN_TICKS {
            self.event_loop
                .pump_app_events(Some(PER_TICK_TIMEOUT), &mut self.app);
        }

        // Synthesize a WindowClosed if one wasn't observed (winit may
        // not emit Destroyed for a Drop on every platform; the harness
        // contract is "the test sees a close event").
        if let Some(id) = closed_id {
            let already_emitted = self
                .app
                .events
                .iter()
                .any(|e| matches!(e, HarnessEvent::WindowClosed(close_id) if *close_id == id));
            if !already_emitted {
                self.app.events.push(HarnessEvent::WindowClosed(id));
            }
        }

        Ok(())
    }
}

impl Drop for RealWinitHarness {
    /// Defensive RAII restoration of the user's input source.
    ///
    /// Tests SHOULD call `RealWinitHarness::restore_input_source`
    /// explicitly before returning — that way the restore happens in
    /// the test's stack frame and any restore failure surfaces as a
    /// `TestError`. The harness `Drop` here is the safety net for
    /// panics / early returns mid-test (Pitfall 8 of the P1.6.3 card):
    /// if the test bailed before restoring, we still flip the user's
    /// IME back to what they had before xtask started touching it.
    ///
    /// Errors during restore are best-effort logged to stderr — `Drop`
    /// cannot return a `Result`. The deliberate-restore path on the
    /// happy test exit gives the meaningful error surface.
    fn drop(&mut self) {
        if let Some(prior) = self.prior_input_source.take() {
            if let Err(e) = input_source::restore_input_source(&prior) {
                eprintln!(
                    "[xtask] WARNING: RealWinitHarness::drop failed to restore input source: {e}"
                );
            }
        }
    }
}

// Per the P1.6.2 card AC #5 + Pitfall 9 / 10: xtask has ZERO `#[test]`
// tests (the registered xtask tests are run via `cargo xtask
// test-real-winit`, not `cargo test`). No inline `#[cfg(test)] mod
// tests { ... }` here — `cargo test --workspace`'s baseline test count
// stays unchanged when xtask is added as a workspace member.
