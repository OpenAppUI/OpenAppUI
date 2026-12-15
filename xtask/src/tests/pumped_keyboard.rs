//! Pumped keyboard probe (WB): drive the `event_translate.rs`
//! `WindowEvent::KeyboardInput` + `translate_key` / `translate_modifiers`
//! arms with REAL synthetic key events through the live macOS event loop.
//!
//! ## Why a pumped probe and not a unit test
//!
//! winit 0.30.13's `KeyEvent` has private fields and is not constructible
//! in-process, so the K6 unit tests for `event_translate.rs`'s
//! `WindowEvent::KeyboardInput` arm + `translate_key` mapping had to SKIP.
//! The ONLY way to drive those production arms with REAL data is to post
//! genuine `NSEventTypeKeyDown`/`KeyUp` events through AppKit and observe
//! what reaches `App::on_event`. AppKit dispatches an app-posted NSEvent
//! through the key window's `keyDown:` → `interpretKeyEvents:` chain;
//! winit's macOS `WindowDelegate` overrides `keyDown:`/`keyUp:` and queues
//! a `WindowEvent::KeyboardInput`, which the pumped runtime's
//! `window_event` "other" arm runs through `translate` → `App::on_event`.
//!
//! The WB spike (commit-gated first step) confirmed empirically that an
//! app-posted synthetic 'a' surfaces to a focused, pumped `App` as
//! `KeyDown { Character("a") }` + `TextInput { "a" }` + `KeyUp`, i.e. the
//! full two-event KeyDown/TextInput path of the `Pressed` branch and the
//! `Released` → `KeyUp` branch both run for real. This probe widens that
//! to the meaningful arms.
//!
//! ## What it drives (`crates/openapp-platform/src/event_translate.rs`)
//!
//! - The `W::KeyboardInput { event, .. }` arm — both the `Pressed` branch
//!   (with-text → `TranslateOut::two(KeyDown, TextInput)`; no-text →
//!   `TranslateOut::one(KeyDown)`) and the `Released` branch (`KeyUp`).
//! - `translate_key`'s `Wk::Character` arm (ordinary 'a').
//! - `translate_key`'s `Wk::Named` arms: `ArrowLeft`, `Enter`, `Escape`.
//! - `translate_modifiers` participating in a live chord: a `Cmd+a` press
//!   carries `Modifiers::CMD | Modifiers::ACCELERATOR` (the macOS
//!   `cfg(target_os)` accelerator branch) on the resulting `KeyDown`.
//!
//! A real macOS window flashes briefly while the probe pumps — expected.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — every posted key surfaced as the expected translated
//!   `UiEvent`(s) with the right payload.
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop
//!   never reached MAIN's draw path).
//! - `10` — `window_created` never fired for MAIN.
//! - `11` — MAIN never drew a real frame.
//! - `12` — MAIN never reported `FocusGained` (not the key window — a
//!   posted key would not route to it; inconclusive, not a failure).
//! - `13` — the drive phase never completed (not all keys were posted —
//!   guards against a vacuous pass).
//! - `20` — the ordinary 'a' did NOT surface as `KeyDown(Character("a"))`
//!   + `TextInput("a")`.
//! - `21` — `ArrowLeft` did NOT surface as `KeyDown(Key::ArrowLeft)`.
//! - `22` — `Enter` did NOT surface as `KeyDown(Key::Enter)`.
//! - `23` — `Escape` did NOT surface as `KeyDown(Key::Escape)`.
//! - `24` — the `Cmd+a` chord's `KeyDown` did NOT carry
//!   `Modifiers::CMD | Modifiers::ACCELERATOR`.
//! - `25` — no `KeyUp` (the `Released` branch) was ever observed.

use openapp::Painter;
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, Key, Modifiers, NextWake, UiEvent, WindowConfig,
    WindowHandle, WindowId,
};

use crate::error::TestError;
use crate::event_post::{post_key, KeyDirection};
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{run_probe_subprocess, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT};

/// Title of the probe's window.
const MAIN_TITLE: &str = "xtask pumped-keyboard probe";

// ── macOS HID key codes (ANSI-US layout, Carbon `Events.h`) ───────────────
/// 'a'
const KEY_CODE_A: u16 = 0x00;
/// Left arrow
const KEY_CODE_LEFT: u16 = 0x7B;
/// Return / Enter
const KEY_CODE_RETURN: u16 = 0x24;
/// Escape
const KEY_CODE_ESCAPE: u16 = 0x35;

/// `NSEventModifierFlagCommand` (1 << 20). Posting a keyDown with this
/// flag set drives `translate_modifiers`' macOS accelerator branch.
const NS_CMD: u64 = 1 << 20;

// macOS NSEvent.characters values for the function keys, so winit derives
// the right `NamedKey` from the synthetic event's `characters`/
// `charactersIgnoringModifiers`. Arrows live in the function-key private
// use area; Return is CR; Escape is 0x1B.
/// `NSLeftArrowFunctionKey` (0xF702).
const CHAR_LEFT_ARROW: &str = "\u{F702}";
/// Carriage return — winit maps to `NamedKey::Enter`.
const CHAR_RETURN: &str = "\r";
/// Escape (0x1B) — winit maps to `NamedKey::Escape`.
const CHAR_ESCAPE: &str = "\u{1B}";

/// A keyboard `UiEvent` recorded compactly so it survives the report.
#[derive(Debug, Clone, PartialEq)]
enum KeyObservation {
    KeyDown {
        key: Key,
        modifiers: Modifiers,
        repeat: bool,
    },
    KeyUp {
        key: Key,
        modifiers: Modifiers,
    },
    TextInput {
        text: String,
    },
}

/// Which key to post next, in order. Each variant posts a keyDown then a
/// keyUp on a single drive tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DriveStep {
    /// Ordinary character 'a' (the `Wk::Character` arm + with-text path).
    CharA,
    /// `ArrowLeft` (a `NamedKey` arm with NO text).
    ArrowLeft,
    /// `Enter` (a `NamedKey` arm).
    Enter,
    /// `Escape` (a `NamedKey` arm).
    Escape,
    /// `Cmd+a` chord (drives `translate_modifiers`' accelerator branch).
    CmdA,
    /// Drive complete.
    Done,
}

impl DriveStep {
    fn next(self) -> DriveStep {
        match self {
            DriveStep::CharA => DriveStep::ArrowLeft,
            DriveStep::ArrowLeft => DriveStep::Enter,
            DriveStep::Enter => DriveStep::Escape,
            DriveStep::Escape => DriveStep::CmdA,
            DriveStep::CmdA => DriveStep::Done,
            DriveStep::Done => DriveStep::Done,
        }
    }

    /// The `Key` this step's `KeyDown` is expected to surface as. Used to
    /// observation-gate advancement (only post the next step once this
    /// step's KeyDown has actually reached on_event), so the drive is
    /// independent of host-load-dependent AppKit dispatch latency.
    fn expected_key(self) -> Option<Key> {
        match self {
            DriveStep::CharA | DriveStep::CmdA => Some(Key::Character("a".to_string())),
            DriveStep::ArrowLeft => Some(Key::ArrowLeft),
            DriveStep::Enter => Some(Key::Enter),
            DriveStep::Escape => Some(Key::Escape),
            DriveStep::Done => None,
        }
    }
}

/// Probe [`App`]: once MAIN is focused, posts each [`DriveStep`]'s key and
/// advances to the next step only when that step's `KeyDown` is observed
/// (observation-gated, host-load-independent), recording every keyboard
/// `UiEvent` that reaches `on_event`.
struct KeyboardProbeApp {
    ticks: u32,
    main_created: bool,
    main_drawn: bool,
    main_focused: bool,
    main_handle: Option<WindowHandle>,
    /// The key currently being posted (advances only once its KeyDown is
    /// observed — observation-gated, not time-gated).
    step: DriveStep,
    /// `observations.len()` at the moment the current step was posted.
    /// A KeyDown matching the step's expected key at an index at-or-after
    /// this baseline marks the step delivered (disambiguates CharA from
    /// CmdA, which both surface as `Character("a")`).
    step_posted_obs_len: Option<usize>,
    /// Tick the current step was (re)posted — used only to re-post a
    /// dropped key after a generous wait (AppKit can occasionally drop a
    /// single synthetic event under load; a re-post is harmless because
    /// the assertions look for "at least one" matching observation).
    last_post_tick: Option<u32>,
    /// Tick the whole drive completed (all steps delivered).
    drive_done_tick: Option<u32>,
    /// Every keyboard UiEvent that reached on_event for MAIN, in order.
    observations: Vec<KeyObservation>,
    closed: bool,
}

impl Default for KeyboardProbeApp {
    fn default() -> Self {
        Self {
            ticks: 0,
            main_created: false,
            main_drawn: false,
            main_focused: false,
            main_handle: None,
            step: DriveStep::CharA,
            step_posted_obs_len: None,
            last_post_tick: None,
            drive_done_tick: None,
            observations: Vec::new(),
            closed: false,
        }
    }
}

/// How many pump ticks to wait for a posted step's `KeyDown` to surface
/// before re-posting it. AppKit dispatches a posted NSEvent on a later
/// run-loop iteration and can, rarely, drop a single synthetic event
/// under load; a re-post after this wait recovers without making the
/// drive time-fragile (the step still only advances on OBSERVATION, never
/// on a timer). Comfortably within `PROBE_MAX_TICKS` for all 5 steps.
const STEP_REPOST_AFTER_TICKS: u32 = 20;

/// Settle ticks after the final step is delivered before closing MAIN —
/// lets the last step's KeyUp/TextInput drain so the report is complete.
const POST_DRIVE_SETTLE_TICKS: u32 = 6;

impl KeyboardProbeApp {
    /// Post one step's keyDown + keyUp through AppKit on the main thread.
    fn post_step(&self, step: DriveStep) {
        let post = |dir: KeyDirection, code: u16, chars: &str, mods: u64| {
            if let Err(e) = post_key(dir, code, chars, mods) {
                eprintln!("[pumped-keyboard-probe] post_key({dir:?}, {code:#x}) failed: {e}");
            }
        };
        match step {
            DriveStep::CharA => {
                post(KeyDirection::Down, KEY_CODE_A, "a", 0);
                post(KeyDirection::Up, KEY_CODE_A, "a", 0);
            }
            DriveStep::ArrowLeft => {
                post(KeyDirection::Down, KEY_CODE_LEFT, CHAR_LEFT_ARROW, 0);
                post(KeyDirection::Up, KEY_CODE_LEFT, CHAR_LEFT_ARROW, 0);
            }
            DriveStep::Enter => {
                post(KeyDirection::Down, KEY_CODE_RETURN, CHAR_RETURN, 0);
                post(KeyDirection::Up, KEY_CODE_RETURN, CHAR_RETURN, 0);
            }
            DriveStep::Escape => {
                post(KeyDirection::Down, KEY_CODE_ESCAPE, CHAR_ESCAPE, 0);
                post(KeyDirection::Up, KEY_CODE_ESCAPE, CHAR_ESCAPE, 0);
            }
            DriveStep::CmdA => {
                // Cmd+a — the Cmd flag drives translate_modifiers' macOS
                // accelerator branch. characters under Cmd is still "a".
                post(KeyDirection::Down, KEY_CODE_A, "a", NS_CMD);
                post(KeyDirection::Up, KEY_CODE_A, "a", NS_CMD);
            }
            DriveStep::Done => {}
        }
    }

    /// Whether the current step's expected `KeyDown` has surfaced since it
    /// was posted (a matching KeyDown observation at index >=
    /// `step_posted_obs_len`). This is what gates advancement — the drive
    /// moves on only when the production translate path actually delivered
    /// the step's key, never on a wall-clock timer.
    fn current_step_delivered(&self) -> bool {
        let (Some(expected), Some(from)) = (self.step.expected_key(), self.step_posted_obs_len)
        else {
            return false;
        };
        self.observations
            .iter()
            .skip(from)
            .any(|o| matches!(o, KeyObservation::KeyDown { key, .. } if *key == expected))
    }
}

impl App for KeyboardProbeApp {
    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        if window == WindowId::MAIN {
            match event {
                UiEvent::FocusGained => self.main_focused = true,
                UiEvent::KeyDown {
                    key,
                    modifiers,
                    repeat,
                } => self.observations.push(KeyObservation::KeyDown {
                    key: key.clone(),
                    modifiers: *modifiers,
                    repeat: *repeat,
                }),
                UiEvent::KeyUp { key, modifiers } => {
                    self.observations.push(KeyObservation::KeyUp {
                        key: key.clone(),
                        modifiers: *modifiers,
                    })
                }
                UiEvent::TextInput { text } => self
                    .observations
                    .push(KeyObservation::TextInput { text: text.clone() }),
                _ => {}
            }
        }
        EventResult::Ignored
    }

    fn draw(&mut self, window: WindowId, _painter: &mut dyn Painter, _size: Size) {
        if window == WindowId::MAIN {
            self.main_drawn = true;
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Drive phase: once MAIN is created + drawn + focused (so it's the
        // key window the posted NSEvent routes to), post each step and
        // advance ONLY when that step's KeyDown is observed (observation-
        // gated, host-load-independent). If a step's KeyDown hasn't
        // surfaced after STEP_REPOST_AFTER_TICKS, re-post it (AppKit
        // rarely drops a single synthetic event under load).
        if self.step != DriveStep::Done && self.main_created && self.main_drawn && self.main_focused
        {
            match self.step_posted_obs_len {
                // First time on this step: post it and mark the baseline.
                None => {
                    let step = self.step;
                    self.step_posted_obs_len = Some(self.observations.len());
                    self.post_step(step);
                    self.last_post_tick = Some(self.ticks);
                }
                // Already posted: advance on delivery, else maybe re-post.
                Some(_) => {
                    if self.current_step_delivered() {
                        self.step = self.step.next();
                        self.step_posted_obs_len = None;
                        self.last_post_tick = None;
                        if self.step == DriveStep::Done {
                            self.drive_done_tick = Some(self.ticks);
                        }
                    } else if let Some(t) = self.last_post_tick {
                        if self.ticks >= t + STEP_REPOST_AFTER_TICKS {
                            let step = self.step;
                            // Re-baseline so the re-post's KeyDown counts.
                            self.step_posted_obs_len = Some(self.observations.len());
                            self.post_step(step);
                            self.last_post_tick = Some(self.ticks);
                        }
                    }
                }
            }
        }

        // Close phase: a few settle ticks after the final step delivered,
        // close MAIN so the loop exits cleanly.
        if let Some(t) = self.drive_done_tick {
            if !self.closed && self.ticks >= t + POST_DRIVE_SETTLE_TICKS {
                if let Some(h) = self.main_handle.take() {
                    h.close();
                    self.closed = true;
                    return NextWake::Idle;
                }
            }
        }

        if self.closed {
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
    }
}

/// Subprocess body for the `pumped-keyboard-probe` subcommand.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let app = match run_app_pumped(
        config,
        KeyboardProbeApp::default(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-keyboard-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };

    eprintln!(
        "[pumped-keyboard-probe] ticks={} main_created={} main_drawn={} \
         main_focused={} drive_done_tick={:?} step={:?}",
        app.ticks,
        app.main_created,
        app.main_drawn,
        app.main_focused,
        app.drive_done_tick,
        app.step,
    );
    for (i, obs) in app.observations.iter().enumerate() {
        eprintln!("[pumped-keyboard-probe]   obs[{i}] = {obs:?}");
    }

    if app.ticks == 0 || !app.main_drawn {
        eprintln!(
            "[pumped-keyboard-probe] INCONCLUSIVE: the pumped loop never reached \
             MAIN's draw path"
        );
        return 1;
    }
    if !app.main_created {
        eprintln!("[pumped-keyboard-probe] window_created never fired for MAIN");
        return 10;
    }
    if !app.main_drawn {
        eprintln!("[pumped-keyboard-probe] MAIN never drew a real frame");
        return 11;
    }
    if !app.main_focused {
        eprintln!(
            "[pumped-keyboard-probe] INCONCLUSIVE: MAIN never reported FocusGained, \
             so a posted key would not route to it as the key window"
        );
        return 12;
    }
    if app.step != DriveStep::Done {
        eprintln!(
            "[pumped-keyboard-probe] the drive phase never completed (stalled at \
             {:?}) — not all keys were posted (would be a vacuous pass)",
            app.step
        );
        return 13;
    }

    let obs = &app.observations;

    // ── Arm 1: ordinary 'a' → KeyDown(Character("a")) + TextInput("a") ──
    let saw_keydown_a = obs.iter().any(|o| {
        matches!(o, KeyObservation::KeyDown { key, .. } if *key == Key::Character("a".to_string()))
    });
    let saw_text_a = obs
        .iter()
        .any(|o| matches!(o, KeyObservation::TextInput { text } if text == "a"));
    if !(saw_keydown_a && saw_text_a) {
        eprintln!(
            "[pumped-keyboard-probe] ordinary 'a' did not surface as \
             KeyDown(Character(\"a\")) + TextInput(\"a\") \
             (keydown={saw_keydown_a} text={saw_text_a})"
        );
        return 20;
    }

    // ── Arm 2: ArrowLeft → KeyDown(Key::ArrowLeft) (NamedKey arm) ──
    if !obs
        .iter()
        .any(|o| matches!(o, KeyObservation::KeyDown { key, .. } if *key == Key::ArrowLeft))
    {
        eprintln!("[pumped-keyboard-probe] ArrowLeft did not surface as KeyDown(Key::ArrowLeft)");
        return 21;
    }

    // ── Arm 3: Enter → KeyDown(Key::Enter) ──
    if !obs
        .iter()
        .any(|o| matches!(o, KeyObservation::KeyDown { key, .. } if *key == Key::Enter))
    {
        eprintln!("[pumped-keyboard-probe] Enter did not surface as KeyDown(Key::Enter)");
        return 22;
    }

    // ── Arm 4: Escape → KeyDown(Key::Escape) ──
    if !obs
        .iter()
        .any(|o| matches!(o, KeyObservation::KeyDown { key, .. } if *key == Key::Escape))
    {
        eprintln!("[pumped-keyboard-probe] Escape did not surface as KeyDown(Key::Escape)");
        return 23;
    }

    // ── Arm 5: Cmd+a chord → KeyDown carrying CMD + ACCELERATOR ──
    // The macOS translate_modifiers branch sets ACCELERATOR alongside CMD.
    let saw_cmd_accel = obs.iter().any(|o| {
        matches!(
            o,
            KeyObservation::KeyDown { key, modifiers, .. }
                if *key == Key::Character("a".to_string())
                    && modifiers.cmd
                    && modifiers.accelerator
        )
    });
    if !saw_cmd_accel {
        eprintln!(
            "[pumped-keyboard-probe] the Cmd+a chord's KeyDown did not carry \
             Modifiers::CMD | Modifiers::ACCELERATOR (translate_modifiers macOS \
             accelerator branch did not fire)"
        );
        return 24;
    }

    // ── Arm 6: the Released branch fired at least once (KeyUp) ──
    if !obs
        .iter()
        .any(|o| matches!(o, KeyObservation::KeyUp { .. }))
    {
        eprintln!(
            "[pumped-keyboard-probe] no KeyUp ever observed — the KeyboardInput \
             Released branch (→ UiEvent::KeyUp) never ran"
        );
        return 25;
    }

    eprintln!(
        "[pumped-keyboard-probe] OK: character + ArrowLeft/Enter/Escape NamedKey \
         arms + the Cmd+a accelerator chord + KeyUp all surfaced through the real \
         winit→translate→on_event path"
    );
    0
}

/// Registered `test-real-winit` scenario: re-exec with the
/// `pumped-keyboard-probe` subcommand (fresh process — winit's
/// event-loop recreation latch is process-global) and translate its exit
/// code into the house PASSED/FAILED result.
///
/// The `&mut RealWinitHarness` parameter is unused (the probe must NOT
/// touch this process's event loop) but kept so the scenario registers in
/// the standard `TestFn` table.
pub fn keyboard_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-keyboard-probe")
}
