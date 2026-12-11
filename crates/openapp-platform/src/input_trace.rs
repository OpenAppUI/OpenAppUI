//! Record and replay translated input and application callback boundaries.
//!
//! Production capture writes one ordered `.inputsession` file across all
//! windows; see [`crate::input_session`] and `docs/INPUT_RECORDING.md`.
//! [`InputTrace`] and [`Recorder`] remain useful for single-window test fixtures
//! and share the same event encoding with production sessions.
//!
//! The single-window fixture format begins with `input-trace 3`, followed by
//! `window <width> <height> scale <factor>`. Operations have the form
//! `+<nanoseconds> <operation>`; the first delta is zero. Older formats and
//! headerless traces are rejected. There is no compatibility reader.
//!
//! Input includes pinch/rotation, file hover/drop, click counts, modifiers, key repeat,
//! pointer entry/exit, focus, text/IME, resize and scale. Text is quoted and
//! escaped using [`str::escape_debug`]. Modifiers are `mods=none` or a
//! `+`-joined subset of shift/ctrl/alt/cmd/accel. OS translation and click
//! counting have already happened and are not repeated during replay.
//!
//! `update`, `prepare-frame`, and `frame` record entry to `App::about_to_wait`,
//! `App::clear_color`, and `App::draw` respectively. Preparation can occur
//! without a draw when painter acquisition fails. Every draw needs preparation.
//! Replay preserves these boundaries without synthesizing settling ticks.
//!
//! Unsupported diagnostic or directly injected internal events write an
//! `unsupported` marker and stop capture with a warning. Pointer-originated
//! typed drags regenerate their payload from application state during replay.
//! Parsing rejects marked files. IO failures also stop capture.
//!
//! Tests supply the same initial app/model and controlled external data.
//! Single-window fixtures do not reproduce cross-window scheduling or external IO;
//! callback entry times do not model time spent inside individual callbacks.

use std::time::Duration;

use openapp_geo::{Point, Size};

use crate::event::{Key, Modifiers, MouseButton, ScrollPhase};
use crate::UiEvent;

// ─── model ──────────────────────────────────────────────────────────────────

/// Only the current format is supported. A version tag prevents older
/// event-only recordings from silently acquiring different replay semantics.
const FORMAT_HEADER: &str = "input-trace 3";

/// A recorded session: the window size + scale it ran at, and the ordered
/// steps. Round-trips exactly through [`Self::parse`] / [`ToString::to_string`].
#[derive(Debug, Clone, PartialEq)]
pub struct InputTrace {
    /// The logical window size the session ran at (the replay resizes to it).
    pub window: Size,
    /// The device scale factor the session ran at (the replay pins it).
    pub scale: f32,
    /// The ordered steps, each an event and the clock delta before it.
    pub steps: Vec<TraceStep>,
}

/// One step: the clock delta since the previous step, and the event.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceStep {
    /// Clock delta since the previous step (`0` for the first), stored as nanoseconds.
    pub delta: Duration,
    /// The event to dispatch.
    pub event: TraceEvent,
}

/// One recordable event — the subset of [`UiEvent`] the trace format carries,
/// plus lifecycle and application callback boundaries. `PartialEq` so a whole
/// [`InputTrace`] compares by value (which [`UiEvent`] itself cannot, carrying
/// [`std::any::TypeId`] payloads).
#[derive(Debug, Clone, PartialEq)]
pub enum TraceEvent {
    /// Incremental pinch scale change at the gesture focal point.
    Magnify {
        /// Window-local focal point.
        pos: Point,
        /// Incremental scale change.
        delta: f32,
        /// Held modifiers.
        mods: Modifiers,
    },
    /// Incremental rotation in radians at the gesture focal point.
    Rotate {
        /// Window-local focal point.
        pos: Point,
        /// Incremental radians.
        delta: f32,
        /// Held modifiers.
        mods: Modifiers,
        /// Rotation gesture boundary (old recordings default to Moved).
        phase: ScrollPhase,
    },
    /// External file hover with lossless native paths.
    FileHovered {
        /// Native file paths.
        paths: Vec<std::path::PathBuf>,
        /// Window-local hover point.
        pos: Point,
    },
    /// External file drop with lossless native paths.
    FileDrop {
        /// Native file paths.
        paths: Vec<std::path::PathBuf>,
        /// Window-local drop point.
        pos: Point,
    },
    /// External file hover ended without a drop.
    FileHoveredCancelled,
    /// A mouse button pressed at `pos` with `mods` held.
    Down {
        /// The button pressed.
        button: MouseButton,
        /// Pointer position in window-local logical pixels.
        pos: Point,
        /// Modifier keys held.
        mods: Modifiers,
        /// Consecutive-click count computed by the production translator.
        click_count: u8,
    },
    /// A mouse button released at `pos` with `mods` held.
    Up {
        /// The button released.
        button: MouseButton,
        /// Pointer position in window-local logical pixels.
        pos: Point,
        /// Modifier keys held.
        mods: Modifiers,
    },
    /// The pointer moved to `pos`.
    Move {
        /// Pointer position in window-local logical pixels.
        pos: Point,
        /// Modifier keys held during movement.
        mods: Modifiers,
    },
    /// A wheel / trackpad scroll at `pos` with logical deltas.
    Scroll {
        /// Gesture phase.
        phase: ScrollPhase,
        /// Horizontal delta (logical pixels).
        dx: f32,
        /// Vertical delta (logical pixels).
        dy: f32,
        /// Pointer position at the time of the scroll.
        pos: Point,
        /// Modifier keys held during scrolling.
        mods: Modifiers,
    },
    /// A key edge (`pressed` = down) for `key` with `mods` held.
    Key {
        /// `true` for a key-down, `false` for a key-up.
        pressed: bool,
        /// The logical key.
        key: Key,
        /// Modifier keys held.
        mods: Modifiers,
        /// Whether a key-down is an OS repeat; always false on key-up.
        repeat: bool,
    },
    /// Layout-translated text (one [`UiEvent::TextInput`]).
    Text(String),
    /// An IME pre-edit update with an optional `(start, end)` byte cursor.
    Preedit {
        /// The pre-edit string.
        text: String,
        /// Optional `(start_byte, end_byte)` cursor into `text`.
        cursor: Option<(usize, usize)>,
    },
    /// An IME commit of `text`.
    Commit(String),
    /// The IME context was enabled. Carries no [`UiEvent`] (winit's
    /// `Ime::Enabled` produces none) — replay treats it as a no-op; the format
    /// carries it so a human-authored fixture can mark the boundary.
    ImeEnabled,
    /// The IME context was disabled ([`UiEvent::ImeDisabled`]).
    ImeDisabled,
    /// Run the application's update callback (`App::about_to_wait`).
    Update,
    /// Run `App::clear_color`, retaining its result for the next actual draw.
    PrepareFrame,
    /// Draw one frame using the most recent preparation. No implicit update.
    Frame,
    /// Pointer entered the window.
    MouseEnter,
    /// Pointer left the window.
    MouseLeave,
    /// Cancel a pointer press without activation.
    PointerCancelled,
    /// Window gained keyboard focus.
    FocusGained,
    /// Window lost keyboard focus.
    FocusLost,
    /// The window was resized to `size` (logical pixels).
    Resize {
        /// The new logical window size.
        size: Size,
    },
    /// The device scale factor changed to `scale`.
    Scale(f32),
}

impl TraceEvent {
    /// The [`TraceEvent`] a recordable [`UiEvent`] maps to, or `None` for
    /// gestures, file/internal drag or diagnostic events not yet supported.
    /// Recorder turns None into an explicit gap and an error.
    pub fn from_ui_event(event: &UiEvent) -> Option<TraceEvent> {
        Some(match event {
            UiEvent::Magnify {
                pos,
                delta,
                modifiers,
            } => TraceEvent::Magnify {
                pos: *pos,
                delta: *delta,
                mods: *modifiers,
            },
            UiEvent::Rotate {
                pos,
                delta,
                modifiers,
                phase,
            } => TraceEvent::Rotate {
                pos: *pos,
                delta: *delta,
                mods: *modifiers,
                phase: *phase,
            },
            UiEvent::FileHovered { paths, pos } => TraceEvent::FileHovered {
                paths: paths.clone(),
                pos: *pos,
            },
            UiEvent::FileDrop { paths, pos } => TraceEvent::FileDrop {
                paths: paths.clone(),
                pos: *pos,
            },
            UiEvent::FileHoveredCancelled => TraceEvent::FileHoveredCancelled,
            UiEvent::MouseDown {
                pos,
                button,
                modifiers,
                click_count,
            } => TraceEvent::Down {
                button: *button,
                pos: *pos,
                mods: *modifiers,
                click_count: *click_count,
            },
            UiEvent::MouseUp {
                pos,
                button,
                modifiers,
            } => TraceEvent::Up {
                button: *button,
                pos: *pos,
                mods: *modifiers,
            },
            UiEvent::MouseMove { pos, modifiers } => TraceEvent::Move {
                pos: *pos,
                mods: *modifiers,
            },
            UiEvent::Scroll {
                pos,
                delta_x,
                delta_y,
                phase,
                modifiers,
            } => TraceEvent::Scroll {
                phase: *phase,
                dx: *delta_x,
                dy: *delta_y,
                pos: *pos,
                mods: *modifiers,
            },
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
            } => TraceEvent::Key {
                pressed: true,
                key: key.clone(),
                mods: *modifiers,
                repeat: *repeat,
            },
            UiEvent::KeyUp { key, modifiers } => TraceEvent::Key {
                pressed: false,
                key: key.clone(),
                mods: *modifiers,
                repeat: false,
            },
            UiEvent::TextInput { text } => TraceEvent::Text(text.clone()),
            UiEvent::ImeComposition { preedit, cursor } => TraceEvent::Preedit {
                text: preedit.clone(),
                cursor: *cursor,
            },
            UiEvent::ImeCommit { text } => TraceEvent::Commit(text.clone()),
            UiEvent::ImeDisabled => TraceEvent::ImeDisabled,
            UiEvent::Resize { new_size } => TraceEvent::Resize { size: *new_size },
            UiEvent::MouseEnter => TraceEvent::MouseEnter,
            UiEvent::MouseLeave => TraceEvent::MouseLeave,
            UiEvent::PointerCancelled => TraceEvent::PointerCancelled,
            UiEvent::FocusGained => TraceEvent::FocusGained,
            UiEvent::FocusLost => TraceEvent::FocusLost,
            // Process-local internal drag identities and diagnostic side channels are
            // unsupported. Recorder emits an explicit gap and returns an error.
            _ => return None,
        })
    }

    /// The [`UiEvent`] this step dispatches, or `None` for a step with no
    /// direct dispatch ([`Self::ImeEnabled`], and the [`Self::Scale`] pin which
    /// `replay` applies out of
    /// band). [`Self::Resize`] returns its [`UiEvent::Resize`]; replay also
    /// resizes the surface around it.
    pub fn to_ui_event(&self) -> Option<UiEvent> {
        Some(match self {
            TraceEvent::Magnify { pos, delta, mods } => UiEvent::Magnify {
                pos: *pos,
                delta: *delta,
                modifiers: *mods,
            },
            TraceEvent::Rotate {
                pos,
                delta,
                mods,
                phase,
            } => UiEvent::Rotate {
                pos: *pos,
                delta: *delta,
                modifiers: *mods,
                phase: *phase,
            },
            TraceEvent::FileHovered { paths, pos } => UiEvent::FileHovered {
                paths: paths.clone(),
                pos: *pos,
            },
            TraceEvent::FileDrop { paths, pos } => UiEvent::FileDrop {
                paths: paths.clone(),
                pos: *pos,
            },
            TraceEvent::FileHoveredCancelled => UiEvent::FileHoveredCancelled,
            TraceEvent::Down {
                button,
                pos,
                mods,
                click_count,
            } => UiEvent::MouseDown {
                pos: *pos,
                button: *button,
                modifiers: *mods,
                click_count: *click_count,
            },
            TraceEvent::Up { button, pos, mods } => UiEvent::MouseUp {
                pos: *pos,
                button: *button,
                modifiers: *mods,
            },
            TraceEvent::Move { pos, mods } => UiEvent::MouseMove {
                pos: *pos,
                modifiers: *mods,
            },
            TraceEvent::Scroll {
                phase,
                dx,
                dy,
                pos,
                mods,
            } => UiEvent::Scroll {
                pos: *pos,
                delta_x: *dx,
                delta_y: *dy,
                modifiers: *mods,
                phase: *phase,
            },
            TraceEvent::Key {
                pressed,
                key,
                mods,
                repeat,
            } => {
                if *pressed {
                    UiEvent::KeyDown {
                        key: key.clone(),
                        modifiers: *mods,
                        repeat: *repeat,
                    }
                } else {
                    UiEvent::KeyUp {
                        key: key.clone(),
                        modifiers: *mods,
                    }
                }
            }
            TraceEvent::Text(text) => UiEvent::TextInput { text: text.clone() },
            TraceEvent::Preedit { text, cursor } => UiEvent::ImeComposition {
                preedit: text.clone(),
                cursor: *cursor,
            },
            TraceEvent::Commit(text) => UiEvent::ImeCommit { text: text.clone() },
            TraceEvent::ImeDisabled => UiEvent::ImeDisabled,
            TraceEvent::Resize { size } => UiEvent::Resize { new_size: *size },
            TraceEvent::MouseEnter => UiEvent::MouseEnter,
            TraceEvent::MouseLeave => UiEvent::MouseLeave,
            TraceEvent::PointerCancelled => UiEvent::PointerCancelled,
            TraceEvent::FocusGained => UiEvent::FocusGained,
            TraceEvent::FocusLost => UiEvent::FocusLost,
            TraceEvent::ImeEnabled
            | TraceEvent::Scale(_)
            | TraceEvent::Update
            | TraceEvent::PrepareFrame
            | TraceEvent::Frame => return None,
        })
    }
}

// ─── serialization ──────────────────────────────────────────────────────────

impl std::fmt::Display for InputTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{FORMAT_HEADER}")?;
        writeln!(
            f,
            "window {} {} scale {}",
            self.window.width, self.window.height, self.scale
        )?;
        for step in &self.steps {
            write!(f, "+{} ", step.delta.as_nanos())?;
            write_event(&step.event, f)?;
            writeln!(f)?;
        }
        Ok(())
    }
}

fn button_token(b: MouseButton) -> String {
    match b {
        MouseButton::Left => "left".to_string(),
        MouseButton::Right => "right".to_string(),
        MouseButton::Middle => "middle".to_string(),
        MouseButton::Back => "back".to_string(),
        MouseButton::Forward => "forward".to_string(),
        MouseButton::Other(n) => format!("other:{n}"),
    }
}

fn phase_token(p: ScrollPhase) -> &'static str {
    match p {
        ScrollPhase::Started => "started",
        ScrollPhase::Moved => "moved",
        ScrollPhase::Ended => "ended",
    }
}

/// Format modifiers as a leading-space `+`-joined token, or empty when none.
fn mods_suffix(m: Modifiers) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if m.shift {
        parts.push("shift");
    }
    if m.ctrl {
        parts.push("ctrl");
    }
    if m.alt {
        parts.push("alt");
    }
    if m.cmd {
        parts.push("cmd");
    }
    if m.accelerator {
        parts.push("accel");
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" {}", parts.join("+"))
    }
}

fn key_token(k: &Key) -> String {
    match k {
        Key::Character(s) => format!("\"{}\"", s.escape_debug()),
        Key::Named(s) => format!("named:\"{}\"", s.escape_debug()),
        Key::Space => "Space".to_string(),
        Key::Tab => "Tab".to_string(),
        Key::Enter => "Enter".to_string(),
        Key::Backspace => "Backspace".to_string(),
        Key::Delete => "Delete".to_string(),
        Key::ArrowLeft => "ArrowLeft".to_string(),
        Key::ArrowRight => "ArrowRight".to_string(),
        Key::ArrowUp => "ArrowUp".to_string(),
        Key::ArrowDown => "ArrowDown".to_string(),
        Key::Home => "Home".to_string(),
        Key::End => "End".to_string(),
        Key::PageUp => "PageUp".to_string(),
        Key::PageDown => "PageDown".to_string(),
        Key::Escape => "Escape".to_string(),
        Key::Insert => "Insert".to_string(),
        Key::F1 => "F1".to_string(),
        Key::F2 => "F2".to_string(),
        Key::F3 => "F3".to_string(),
        Key::F4 => "F4".to_string(),
        Key::F5 => "F5".to_string(),
        Key::F6 => "F6".to_string(),
        Key::F7 => "F7".to_string(),
        Key::F8 => "F8".to_string(),
        Key::F9 => "F9".to_string(),
        Key::F10 => "F10".to_string(),
        Key::F11 => "F11".to_string(),
        Key::F12 => "F12".to_string(),
        Key::F13 => "F13".to_string(),
        Key::F14 => "F14".to_string(),
        Key::F15 => "F15".to_string(),
        Key::F16 => "F16".to_string(),
        Key::F17 => "F17".to_string(),
        Key::F18 => "F18".to_string(),
        Key::F19 => "F19".to_string(),
        Key::F20 => "F20".to_string(),
        Key::F21 => "F21".to_string(),
        Key::F22 => "F22".to_string(),
        Key::F23 => "F23".to_string(),
        Key::F24 => "F24".to_string(),
        Key::Shift => "Shift".to_string(),
        Key::Ctrl => "Ctrl".to_string(),
        Key::Alt => "Alt".to_string(),
        Key::Meta => "Meta".to_string(),
        Key::CapsLock => "CapsLock".to_string(),
        Key::NumLock => "NumLock".to_string(),
        Key::ScrollLock => "ScrollLock".to_string(),
        Key::PrintScreen => "PrintScreen".to_string(),
        Key::Pause => "Pause".to_string(),
        Key::ContextMenu => "ContextMenu".to_string(),
    }
}

fn mods_token(m: Modifiers) -> String {
    let suffix = mods_suffix(m);
    format!(
        "mods={}",
        if suffix.is_empty() {
            "none"
        } else {
            suffix.trim()
        }
    )
}

pub(super) fn write_event(ev: &TraceEvent, out: &mut impl std::fmt::Write) -> std::fmt::Result {
    match ev {
        TraceEvent::Rotate {
            pos,
            delta,
            mods,
            phase,
        } => write!(
            out,
            "rotate {} {} {} {} {}",
            pos.x,
            pos.y,
            delta,
            mods_token(*mods),
            phase_token(*phase)
        ),
        TraceEvent::Magnify { pos, delta, mods } => {
            let kind = "magnify";
            write!(
                out,
                "{kind} {} {} {} {}",
                pos.x,
                pos.y,
                delta,
                mods_token(*mods)
            )
        }
        TraceEvent::FileHovered { paths, pos } | TraceEvent::FileDrop { paths, pos } => {
            let kind = if matches!(ev, TraceEvent::FileHovered { .. }) {
                "file-hover"
            } else {
                "file-drop"
            };
            write!(out, "{kind} {} {}", pos.x, pos.y)?;
            for path in paths {
                write!(out, " {}", encode_path(path))?;
            }
            Ok(())
        }
        TraceEvent::FileHoveredCancelled => write!(out, "file-hover-cancelled"),
        TraceEvent::Down {
            button,
            pos,
            mods,
            click_count,
        } => write!(
            out,
            "down {} {} {} count={} {}",
            button_token(*button),
            pos.x,
            pos.y,
            click_count,
            mods_token(*mods)
        ),
        TraceEvent::Up { button, pos, mods } => write!(
            out,
            "up {} {} {} {}",
            button_token(*button),
            pos.x,
            pos.y,
            mods_token(*mods)
        ),
        TraceEvent::Move { pos, mods } => {
            write!(out, "move {} {} {}", pos.x, pos.y, mods_token(*mods))
        }
        TraceEvent::Scroll {
            phase,
            dx,
            dy,
            pos,
            mods,
        } => write!(
            out,
            "scroll {} {} {} {} {} {}",
            phase_token(*phase),
            dx,
            dy,
            pos.x,
            pos.y,
            mods_token(*mods)
        ),
        TraceEvent::Key {
            pressed,
            key,
            mods,
            repeat,
        } => write!(
            out,
            "key {} {} repeat={} {}",
            if *pressed { "down" } else { "up" },
            key_token(key),
            repeat,
            mods_token(*mods)
        ),
        TraceEvent::Text(text) => write!(out, "text \"{}\"", text.escape_debug()),
        TraceEvent::Preedit { text, cursor } => {
            write!(out, "preedit \"{}\"", text.escape_debug())?;
            if let Some((a, b)) = cursor {
                write!(out, " {a} {b}")?;
            }
            Ok(())
        }
        TraceEvent::Commit(text) => write!(out, "commit \"{}\"", text.escape_debug()),
        TraceEvent::ImeEnabled => out.write_str("enabled"),
        TraceEvent::ImeDisabled => out.write_str("disabled"),
        TraceEvent::Update => out.write_str("update"),
        TraceEvent::PrepareFrame => out.write_str("prepare-frame"),
        TraceEvent::Frame => out.write_str("frame"),
        TraceEvent::MouseEnter => out.write_str("enter"),
        TraceEvent::MouseLeave => out.write_str("leave"),
        TraceEvent::PointerCancelled => out.write_str("pointer-cancelled"),
        TraceEvent::FocusGained => out.write_str("focus-gained"),
        TraceEvent::FocusLost => out.write_str("focus-lost"),
        TraceEvent::Resize { size } => write!(out, "resize {} {}", size.width, size.height),
        TraceEvent::Scale(f) => write!(out, "scale {f}"),
    }
}

// ─── parsing ────────────────────────────────────────────────────────────────

use crate::trace_string::split_quoted;

fn parse_f32(s: &str, what: &str) -> Result<f32, String> {
    let value = s
        .parse::<f32>()
        .map_err(|e| format!("bad {what} {s:?}: {e}"))?;
    if !value.is_finite() {
        return Err(format!("nonfinite {what}"));
    }
    Ok(value)
}

fn parse_button(s: &str) -> Result<MouseButton, String> {
    Ok(match s {
        "left" => MouseButton::Left,
        "right" => MouseButton::Right,
        "middle" => MouseButton::Middle,
        "back" => MouseButton::Back,
        "forward" => MouseButton::Forward,
        other => {
            let n = other
                .strip_prefix("other:")
                .and_then(|v| v.parse::<u16>().ok())
                .ok_or_else(|| format!("unknown button {s:?}"))?;
            MouseButton::Other(n)
        }
    })
}

fn parse_phase(s: &str) -> Result<ScrollPhase, String> {
    Ok(match s {
        "started" => ScrollPhase::Started,
        "moved" => ScrollPhase::Moved,
        "ended" => ScrollPhase::Ended,
        other => return Err(format!("unknown scroll phase {other:?}")),
    })
}

fn parse_mods(rest: &str) -> Result<Modifiers, String> {
    let mut m = Modifiers::NONE;
    if rest.is_empty() {
        return Ok(m);
    }
    for tok in rest.split('+') {
        match tok {
            "shift" => m.shift = true,
            "ctrl" => m.ctrl = true,
            "alt" => m.alt = true,
            "cmd" => m.cmd = true,
            "accel" => m.accelerator = true,
            other => return Err(format!("unknown modifier {other:?}")),
        }
    }
    Ok(m)
}

fn parse_key(tok: &str) -> Result<Key, String> {
    if let Some(rest) = tok.strip_prefix("named:") {
        let (name, tail) = split_quoted(rest)?;
        if !tail.is_empty() {
            return Err(format!("trailing tokens after named key {tok:?}"));
        }
        return Ok(Key::Named(name));
    }
    if tok.starts_with('"') {
        let (name, tail) = split_quoted(tok)?;
        if !tail.is_empty() {
            return Err(format!("trailing tokens after character key {tok:?}"));
        }
        return Ok(Key::Character(name));
    }
    Ok(match tok {
        "Space" => Key::Space,
        "Tab" => Key::Tab,
        "Enter" => Key::Enter,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Escape" => Key::Escape,
        "Insert" => Key::Insert,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        "F13" => Key::F13,
        "F14" => Key::F14,
        "F15" => Key::F15,
        "F16" => Key::F16,
        "F17" => Key::F17,
        "F18" => Key::F18,
        "F19" => Key::F19,
        "F20" => Key::F20,
        "F21" => Key::F21,
        "F22" => Key::F22,
        "F23" => Key::F23,
        "F24" => Key::F24,
        "Shift" => Key::Shift,
        "Ctrl" => Key::Ctrl,
        "Alt" => Key::Alt,
        "Meta" => Key::Meta,
        "CapsLock" => Key::CapsLock,
        "NumLock" => Key::NumLock,
        "ScrollLock" => Key::ScrollLock,
        "PrintScreen" => Key::PrintScreen,
        "Pause" => Key::Pause,
        "ContextMenu" => Key::ContextMenu,
        other => return Err(format!("unknown key {other:?}")),
    })
}

/// Parse one event body (everything after the `+<ms> ` prefix) into a
/// [`TraceEvent`].
fn parse_trace_mods(text: &str) -> Result<Modifiers, String> {
    let mods = text
        .strip_prefix("mods=")
        .ok_or("missing modifiers field")?;
    if mods == "none" {
        Ok(Modifiers::NONE)
    } else if mods.is_empty() {
        Err("empty modifiers field".into())
    } else {
        parse_mods(mods)
    }
}

// Unicode paths are portable; native non-Unicode paths carry an OS encoding tag.
// No lossy conversion or unsafe reconstruction of OsString's internal encoding.
fn encode_path(path: &std::path::Path) -> String {
    let (tag, bytes) = if let Some(text) = path.to_str() {
        ("utf8", text.as_bytes().to_vec())
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            ("unix", path.as_os_str().as_bytes().to_vec())
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            (
                "windows",
                path.as_os_str()
                    .encode_wide()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            )
        }
        #[cfg(not(any(unix, windows)))]
        {
            unreachable!("this target only supports Unicode paths")
        }
    };
    format!(
        "{tag}:{}",
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    )
}
fn decode_path(token: &str) -> Result<std::path::PathBuf, String> {
    let (tag, hex) = token.split_once(':').ok_or("missing path encoding")?;
    if !hex.is_ascii() || hex.len() % 2 != 0 {
        return Err("invalid path hex".into());
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "invalid path hex".to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    match tag {
        "utf8" => Ok(String::from_utf8(bytes)
            .map_err(|_| "invalid UTF-8 path")?
            .into()),
        #[cfg(unix)]
        "unix" => {
            use std::os::unix::ffi::OsStringExt;
            Ok(std::ffi::OsString::from_vec(bytes).into())
        }
        #[cfg(windows)]
        "windows" if bytes.len() % 2 == 0 => {
            use std::os::windows::ffi::OsStringExt;
            let wide = bytes
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>();
            Ok(std::ffi::OsString::from_wide(&wide).into())
        }
        _ => Err("unsupported native path encoding on this platform".into()),
    }
}

pub(super) fn parse_event(body: &str) -> Result<TraceEvent, String> {
    let (kind, tail) = body.split_once(' ').unwrap_or((body, ""));
    let ev = match kind {
        "magnify" | "rotate" => {
            let mut it = tail.split_whitespace();
            let x = parse_f32(it.next().ok_or("missing x")?, "x")?;
            let y = parse_f32(it.next().ok_or("missing y")?, "y")?;
            let delta = parse_f32(it.next().ok_or("missing delta")?, "delta")?;
            let mods = parse_trace_mods(it.next().unwrap_or(""))?;
            let phase = if kind == "rotate" {
                it.next()
                    .map(parse_phase)
                    .transpose()?
                    .unwrap_or(ScrollPhase::Moved)
            } else {
                ScrollPhase::Moved
            };
            if it.next().is_some() {
                return Err("trailing gesture fields".into());
            }
            if kind == "magnify" {
                TraceEvent::Magnify {
                    pos: Point::new(x, y),
                    delta,
                    mods,
                }
            } else {
                TraceEvent::Rotate {
                    pos: Point::new(x, y),
                    delta,
                    mods,
                    phase,
                }
            }
        }
        "file-hover" | "file-drop" => {
            let mut it = tail.split_whitespace();
            let x = parse_f32(it.next().ok_or("missing x")?, "x")?;
            let y = parse_f32(it.next().ok_or("missing y")?, "y")?;
            let paths = it.map(decode_path).collect::<Result<Vec<_>, _>>()?;
            if kind == "file-hover" {
                TraceEvent::FileHovered {
                    paths,
                    pos: Point::new(x, y),
                }
            } else {
                TraceEvent::FileDrop {
                    paths,
                    pos: Point::new(x, y),
                }
            }
        }
        "file-hover-cancelled" if tail.is_empty() => TraceEvent::FileHoveredCancelled,
        "down" | "up" => {
            let mut it = tail.split_whitespace();
            let button = parse_button(it.next().ok_or("missing button")?)?;
            let x = parse_f32(it.next().ok_or("missing x")?, "x")?;
            let y = parse_f32(it.next().ok_or("missing y")?, "y")?;
            let click_count = if kind == "down" {
                let n = it
                    .next()
                    .and_then(|s| s.strip_prefix("count="))
                    .and_then(|s| s.parse::<u8>().ok())
                    .ok_or("missing/invalid click count")?;
                if n == 0 {
                    return Err("click count must be positive".into());
                }
                n
            } else {
                1
            };
            let mods = parse_trace_mods(it.next().unwrap_or(""))?;
            if it.next().is_some() {
                return Err(format!("trailing tokens in {body:?}"));
            }
            let pos = Point::new(x, y);
            if kind == "down" {
                TraceEvent::Down {
                    button,
                    pos,
                    mods,
                    click_count,
                }
            } else {
                TraceEvent::Up { button, pos, mods }
            }
        }
        "move" => {
            let mut it = tail.split_whitespace();
            let x = parse_f32(it.next().ok_or("missing x")?, "x")?;
            let y = parse_f32(it.next().ok_or("missing y")?, "y")?;
            let mods = parse_trace_mods(it.next().unwrap_or(""))?;
            if it.next().is_some() {
                return Err(format!("trailing tokens in {body:?}"));
            }
            TraceEvent::Move {
                pos: Point::new(x, y),
                mods,
            }
        }
        "scroll" => {
            let mut it = tail.split_whitespace();
            let phase = parse_phase(it.next().ok_or("missing phase")?)?;
            let dx = parse_f32(it.next().ok_or("missing dx")?, "dx")?;
            let dy = parse_f32(it.next().ok_or("missing dy")?, "dy")?;
            let x = parse_f32(it.next().ok_or("missing x")?, "x")?;
            let y = parse_f32(it.next().ok_or("missing y")?, "y")?;
            let mods = parse_trace_mods(it.next().unwrap_or(""))?;
            if it.next().is_some() {
                return Err(format!("trailing tokens in {body:?}"));
            }
            TraceEvent::Scroll {
                phase,
                dx,
                dy,
                pos: Point::new(x, y),
                mods,
            }
        }
        "key" => {
            let (edge, rest) = tail.split_once(' ').unwrap_or((tail, ""));
            let pressed = match edge {
                "down" => true,
                "up" => false,
                other => return Err(format!("key edge must be down|up, got {other:?}")),
            };
            let rest = rest.trim();
            // The key token may itself be a quoted `Character` / `named:"…"`;
            // split it off at the closing quote so any following modifiers stay
            // separate. Bare keys are whitespace-delimited.
            let (key_tok, mods_tok): (&str, &str) =
                if rest.starts_with('"') || rest.starts_with("named:") {
                    let after = if let Some(r) = rest.strip_prefix("named:") {
                        split_quoted(r)?.1
                    } else {
                        split_quoted(rest)?.1
                    };
                    // `after` is the trimmed remainder past the closing quote.
                    let key_len = rest.len() - after.len();
                    (rest[..key_len].trim(), after)
                } else {
                    match rest.split_once(' ') {
                        Some((k, m)) => (k, m.trim()),
                        None => (rest, ""),
                    }
                };
            let key = parse_key(key_tok)?;
            let (repeat, mods) = mods_tok
                .split_once(' ')
                .ok_or("missing repeat/modifier fields")?;
            let repeat = match repeat {
                "repeat=true" => true,
                "repeat=false" => false,
                _ => return Err("invalid repeat field".into()),
            };
            if !pressed && repeat {
                return Err("key-up cannot repeat".into());
            }
            let mods = parse_trace_mods(mods)?;
            TraceEvent::Key {
                pressed,
                key,
                mods,
                repeat,
            }
        }
        "update" | "prepare-frame" | "frame" => {
            if !tail.trim().is_empty() {
                return Err("unexpected boundary payload".into());
            }
            match kind {
                "update" => TraceEvent::Update,
                "prepare-frame" => TraceEvent::PrepareFrame,
                _ => TraceEvent::Frame,
            }
        }
        "enter" | "leave" | "focus-gained" | "focus-lost" => {
            if !tail.trim().is_empty() {
                return Err("unexpected lifecycle payload".into());
            }
            match kind {
                "enter" => TraceEvent::MouseEnter,
                "leave" => TraceEvent::MouseLeave,
                "pointer-cancelled" => TraceEvent::PointerCancelled,
                "focus-gained" => TraceEvent::FocusGained,
                _ => TraceEvent::FocusLost,
            }
        }
        "unsupported" => return Err(format!("recording contains unsupported input: {tail}")),
        "text" => {
            let (text, rest) = split_quoted(tail.trim())?;
            if !rest.is_empty() {
                return Err(format!("trailing tokens after text in {body:?}"));
            }
            TraceEvent::Text(text)
        }
        "preedit" => {
            let (text, rest) = split_quoted(tail.trim())?;
            let cursor = if rest.is_empty() {
                None
            } else {
                let mut it = rest.split_whitespace();
                let a = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("bad cursor in {rest:?}"))?;
                let b = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("bad cursor in {rest:?}"))?;
                if it.next().is_some() {
                    return Err(format!("trailing tokens in {rest:?}"));
                }
                Some((a, b))
            };
            TraceEvent::Preedit { text, cursor }
        }
        "commit" => {
            let (text, rest) = split_quoted(tail.trim())?;
            if !rest.is_empty() {
                return Err(format!("trailing tokens after commit in {body:?}"));
            }
            TraceEvent::Commit(text)
        }
        "enabled" => TraceEvent::ImeEnabled,
        "disabled" => TraceEvent::ImeDisabled,
        "resize" => {
            let mut it = tail.split_whitespace();
            let w = parse_f32(it.next().ok_or("missing width")?, "width")?;
            let ht = parse_f32(it.next().ok_or("missing height")?, "height")?;
            if it.next().is_some() {
                return Err(format!("trailing tokens in {body:?}"));
            }
            if w < 0.0 || ht < 0.0 {
                return Err("negative resize dimensions".into());
            }
            TraceEvent::Resize {
                size: Size {
                    width: w,
                    height: ht,
                },
            }
        }
        "scale" => {
            let f = parse_f32(tail.trim(), "scale")?;
            if f <= 0.0 {
                return Err("scale must be positive".into());
            }
            TraceEvent::Scale(f)
        }
        other => return Err(format!("unknown event kind {other:?}")),
    };
    Ok(ev)
}

impl InputTrace {
    /// Parse the current boundary-aware format. Headerless/older versions are
    /// rejected. Metadata must precede input; malformed or unsupported steps
    /// and draw callbacks without preparation are errors.
    pub fn parse(contents: &str) -> Result<InputTrace, String> {
        let mut saw_format = false;
        let mut window = None;
        let mut scale = 1.0;
        let mut steps = Vec::new();
        for (n, raw) in contents.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let error = |message: &str| format!("line {}: {message}", n + 1);
            if !saw_format {
                if line != FORMAT_HEADER {
                    return Err(error(
                        "expected input-trace 3; older formats are unsupported",
                    ));
                }
                saw_format = true;
                continue;
            }
            if let Some(rest) = line.strip_prefix("window ") {
                if window.is_some() || !steps.is_empty() {
                    return Err(error("duplicate or misplaced window header"));
                }
                let fields: Vec<_> = rest.split_whitespace().collect();
                if fields.len() != 4 || fields[2] != "scale" {
                    return Err(error("expected window <w> <h> scale <factor>"));
                }
                let size = Size {
                    width: parse_f32(fields[0], "width").map_err(|e| error(&e))?,
                    height: parse_f32(fields[1], "height").map_err(|e| error(&e))?,
                };
                scale = parse_f32(fields[3], "scale").map_err(|e| error(&e))?;
                if !valid_geometry(size, scale) {
                    return Err(error("invalid window dimensions or scale"));
                }
                window = Some(size);
                continue;
            }
            if window.is_none() {
                return Err(error("window metadata required before operations"));
            }
            let body = line
                .strip_prefix('+')
                .ok_or_else(|| error("expected +<nanoseconds> <operation>"))?;
            let (ns, body) = body
                .split_once(' ')
                .ok_or_else(|| error("missing operation"))?;
            let ns: u64 = ns.parse().map_err(|_| error("invalid nanosecond delta"))?;
            let event = parse_event(body).map_err(|e| error(&e))?;
            steps.push(TraceStep {
                delta: Duration::from_nanos(ns),
                event,
            });
        }
        if !saw_format {
            return Err("missing input-trace 3 header".into());
        }
        let trace = InputTrace {
            window: window.ok_or("missing window metadata")?,
            scale,
            steps,
        };
        trace.validate()?;
        Ok(trace)
    }

    /// Validate geometry and callback ordering, including manually built traces.
    pub fn validate(&self) -> Result<(), String> {
        if !valid_geometry(self.window, self.scale) {
            return Err("invalid trace geometry".into());
        }
        let mut prepared = false;
        for (i, step) in self.steps.iter().enumerate() {
            match step.event {
                TraceEvent::PrepareFrame => prepared = true,
                TraceEvent::Frame => {
                    if !prepared {
                        return Err(format!("operation {}: frame requires prepare-frame", i + 1));
                    }
                    prepared = false;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

// ─── capture (production path, env-gated) ───────────────────────────────────

pub(super) fn valid_geometry(size: Size, scale: f32) -> bool {
    size.width.is_finite()
        && size.height.is_finite()
        && size.width >= 0.0
        && size.height >= 0.0
        && scale.is_finite()
        && scale > 0.0
}

/// Records translated input and callback boundaries in the current format. The caller supplies
/// initial logical size/scale. This is the same writer production capture uses;
/// tests may provide a `Vec<u8>`. IO failures are returned, never swallowed.
/// Unsupported events write a gap marker (making parse fail) and return an error.
#[cfg(not(target_arch = "wasm32"))]
pub struct Recorder<W: std::io::Write> {
    sink: W,
    last: Option<std::time::Instant>,
}

#[cfg(not(target_arch = "wasm32"))]
impl<W: std::io::Write> Recorder<W> {
    pub(super) fn with_header(mut sink: W, header: &str) -> std::io::Result<Self> {
        writeln!(sink, "{header}")?;
        sink.flush()?;
        Ok(Self { sink, last: None })
    }
    /// Begin a new recording with required window metadata.
    pub fn new(mut sink: W, size: Size, scale: f32) -> std::io::Result<Self> {
        if !valid_geometry(size, scale) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid recording geometry",
            ));
        }
        writeln!(
            sink,
            "{FORMAT_HEADER}\nwindow {} {} scale {}",
            size.width, size.height, scale
        )?;
        sink.flush()?;
        Ok(Self { sink, last: None })
    }

    pub(super) fn write_body(&mut self, body: &str) -> std::io::Result<()> {
        let now = crate::clock::now();
        let delta = self
            .last
            .map_or(Duration::ZERO, |prev| now.saturating_duration_since(prev));
        writeln!(self.sink, "+{} {body}", delta.as_nanos())?;
        self.sink.flush()?;
        self.last = Some(now);
        Ok(())
    }

    /// Record one supported event without changing its payload or translating it again.
    pub fn record(&mut self, event: &UiEvent) -> std::io::Result<()> {
        match TraceEvent::from_ui_event(event) {
            Some(event) => self.record_trace(&event),
            None => {
                let debug = format!("{event:?}");
                let kind = debug.split([' ', '{', '(']).next().unwrap_or("unknown");
                self.write_body(&format!("unsupported {kind}"))?;
                Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    format!("unsupported input: {kind}"),
                ))
            }
        }
    }

    /// Record the application's update callback before invoking it.
    pub fn record_update(&mut self) -> std::io::Result<()> {
        self.record_trace(&TraceEvent::Update)
    }
    /// Record clear-color preparation before invoking App::clear_color.
    pub fn record_prepare_frame(&mut self) -> std::io::Result<()> {
        self.record_trace(&TraceEvent::PrepareFrame)
    }
    /// Record an actual App::draw call after successful painter acquisition.
    pub fn record_frame(&mut self) -> std::io::Result<()> {
        self.record_trace(&TraceEvent::Frame)
    }

    fn record_trace(&mut self, event: &TraceEvent) -> std::io::Result<()> {
        let mut body = String::new();
        write_event(event, &mut body).map_err(std::io::Error::other)?;
        self.write_body(&body)
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct CaptureSession {
    path: std::path::PathBuf,
    writer: Option<crate::input_session::SessionRecorder<std::fs::File>>,
    stopped: bool,
}
#[cfg(not(target_arch = "wasm32"))]
impl CaptureSession {
    fn new(prefix: std::path::PathBuf) -> Self {
        let mut path = prefix.into_os_string();
        path.push(".inputsession");
        Self {
            path: path.into(),
            writer: None,
            stopped: false,
        }
    }
    fn apply(
        &mut self,
        operation: impl FnOnce(
            &mut crate::input_session::SessionRecorder<std::fs::File>,
        ) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        if self.stopped {
            return Ok(());
        }
        if self.writer.is_none() {
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&self.path)?;
            self.writer = Some(crate::input_session::SessionRecorder::new(file)?);
            log::info!("input recording: {}", self.path.display());
        }
        operation(self.writer.as_mut().unwrap())
    }
    fn fail(&mut self, error: std::io::Error) {
        self.stopped = true;
        self.writer = None;
        log::warn!("input session recording stopped: {error}");
    }
}
#[cfg(not(target_arch = "wasm32"))]
fn capture_session() -> Option<&'static std::sync::Mutex<CaptureSession>> {
    static SESSION: std::sync::OnceLock<Option<std::sync::Mutex<CaptureSession>>> =
        std::sync::OnceLock::new();
    SESSION
        .get_or_init(|| {
            openapp_env::var_os("OPENAPP_RECORD_INPUT")
                .map(|prefix| std::sync::Mutex::new(CaptureSession::new(prefix.into())))
        })
        .as_ref()
}
#[cfg(not(target_arch = "wasm32"))]
fn capture(
    operation: impl FnOnce(
        &mut crate::input_session::SessionRecorder<std::fs::File>,
    ) -> std::io::Result<()>,
) {
    if let Some(session) = capture_session() {
        if let Ok(mut session) = session.lock() {
            if let Err(error) = session.apply(operation) {
                session.fail(error);
            }
        }
    }
}
/// Cheap gate used before querying native geometry.
pub(crate) fn is_recording_enabled() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        capture_session().is_some()
    }
    #[cfg(target_arch = "wasm32")]
    {
        false
    }
}
/// Capture initial geometry and subsequent DPI changes before input dispatch.
pub(crate) fn record_window_state(id: crate::WindowId, size: Size, scale: f32) {
    #[cfg(not(target_arch = "wasm32"))]
    capture(|r| r.window(id, size, scale));
    #[cfg(target_arch = "wasm32")]
    let _ = (id, size, scale);
}
/// Record one global application update, independent of the window count.
pub(crate) fn record_update() {
    #[cfg(not(target_arch = "wasm32"))]
    capture(|r| r.update());
}
pub(crate) fn record_frame_boundary(id: crate::WindowId, event: &TraceEvent) {
    #[cfg(not(target_arch = "wasm32"))]
    capture(|r| r.event(id, event.clone()));
    #[cfg(target_arch = "wasm32")]
    let _ = (id, event);
}
/// Record the application close callback, including refused requests.
pub(crate) fn record_window_close_requested(id: crate::WindowId) {
    #[cfg(not(target_arch = "wasm32"))]
    capture(|r| r.close_requested(id));
    #[cfg(target_arch = "wasm32")]
    let _ = id;
}
/// Record actual platform window teardown.
pub(crate) fn record_window_closed(id: crate::WindowId) {
    #[cfg(not(target_arch = "wasm32"))]
    capture(|r| r.closed(id));
    #[cfg(target_arch = "wasm32")]
    let _ = id;
}
/// Record precisely the translated input delivered to App::on_event.
pub(crate) fn record(id: crate::WindowId, event: &UiEvent) {
    #[cfg(not(target_arch = "wasm32"))]
    capture(|r| r.record(id, event));
    #[cfg(target_arch = "wasm32")]
    let _ = (id, event);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_all_kinds() -> InputTrace {
        let z = Duration::ZERO;
        InputTrace {
            window: Size {
                width: 800.0,
                height: 600.0,
            },
            scale: 2.0,
            steps: vec![
                TraceStep {
                    delta: z,
                    event: TraceEvent::Down {
                        button: MouseButton::Left,
                        pos: Point::new(10.0, 20.0),
                        mods: Modifiers::NONE,

                        click_count: 1,
                    },
                },
                TraceStep {
                    delta: Duration::from_millis(16),
                    event: TraceEvent::Up {
                        button: MouseButton::Other(9),
                        pos: Point::new(10.5, 20.25),
                        mods: Modifiers {
                            shift: true,
                            cmd: true,
                            ..Modifiers::NONE
                        },
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Move {
                        pos: Point::new(1.0, 2.0),

                        mods: Modifiers::NONE,
                    },
                },
                TraceStep {
                    delta: Duration::from_millis(300),
                    event: TraceEvent::Scroll {
                        phase: ScrollPhase::Started,
                        dx: -3.0,
                        dy: 40.0,
                        pos: Point::new(5.0, 6.0),

                        mods: Modifiers::NONE,
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Key {
                        pressed: true,
                        key: Key::Character("a".to_string()),
                        mods: Modifiers::ACCELERATOR,

                        repeat: false,
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Key {
                        pressed: false,
                        key: Key::Enter,
                        mods: Modifiers::NONE,

                        repeat: false,
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Key {
                        pressed: true,
                        key: Key::Named("AudioVolumeUp".to_string()),
                        mods: Modifiers::NONE,

                        repeat: false,
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Text("say \"hi\"\n世".to_string()),
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Preedit {
                        text: "こん".to_string(),
                        cursor: Some((0, 6)),
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Preedit {
                        text: String::new(),
                        cursor: None,
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Commit("今日".to_string()),
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::ImeEnabled,
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::ImeDisabled,
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Resize {
                        size: Size {
                            width: 640.0,
                            height: 480.0,
                        },
                    },
                },
                TraceStep {
                    delta: z,
                    event: TraceEvent::Scale(1.5),
                },
            ],
        }
    }

    #[test]
    fn every_line_kind_round_trips() {
        let trace = sample_all_kinds();
        let text = trace.to_string();
        let reparsed = InputTrace::parse(&text).expect("parse");
        assert_eq!(reparsed, trace, "value survives to_string then parse");
        assert_eq!(reparsed.to_string(), text, "text is stable");
    }

    #[test]
    fn comments_and_blank_lines_skip_with_required_header() {
        let t = InputTrace::parse(
            "# provenance\ninput-trace 3\n\nwindow 320 240 scale 1\n  \n+0 text \"a\"",
        )
        .expect("parse");
        assert_eq!(
            t.window,
            Size {
                width: 320.0,
                height: 240.0
            }
        );
        assert_eq!(t.scale, 1.0);
        assert_eq!(t.steps.len(), 1);
        assert_eq!(t.steps[0].event, TraceEvent::Text("a".to_string()));
    }

    #[test]
    fn malformed_lines_are_hard_errors_with_line_numbers() {
        for bad in [
            "window 1",
            "+0 down",
            "+0 down left 1",
            "+0 down purple 1 2",
            "+0 scroll spun 0 0 1 2",
            "+0 key sideways Enter",
            "+0 key down NotAKey",
            "+0 text noquote",
            "+0 frobnicate",
            "0 text \"a\"",
            "+notanum text \"a\"",
        ] {
            let text = format!("{FORMAT_HEADER}\nwindow 320 240 scale 1\n{bad}");
            let err = InputTrace::parse(&text).expect_err(bad);
            assert!(err.contains("line 3"), "error {err:?} must carry the line");
        }
    }

    /// The recorder hook writes what the format parses back: feed three
    /// synthetic events across a moving clock and assert the file content
    /// round-trips to exactly those steps with the right deltas.
    #[test]
    fn recorder_writes_parseable_steps_with_clock_deltas() {
        // The recording's clock (w6-06a — the one clock owner).
        let clock = crate::clock_scope::ClockOwner::new();
        let t0 = clock.now();

        let mut buf: Vec<u8> = Vec::new();
        {
            let mut rec = Recorder::new(
                &mut buf,
                Size {
                    width: 320.0,
                    height: 240.0,
                },
                2.0,
            )
            .unwrap();
            // Event 1 at t0 => delta 0.
            rec.record(&UiEvent::TextInput {
                text: "a".to_string(),
            })
            .unwrap();
            // Event 2 at t0 + 100 ms => delta 100.
            clock.set(t0 + Duration::from_millis(100));
            rec.record(&UiEvent::MouseMove {
                pos: Point::new(3.0, 4.0),
                modifiers: Modifiers::NONE,
            })
            .unwrap();
            // Event 3 at t0 + 350 ms => delta 250.
            clock.set(t0 + Duration::from_millis(350));
            rec.record(&UiEvent::ImeCommit {
                text: "你".to_string(),
            })
            .unwrap();
        }

        drop(clock);

        let text = String::from_utf8(buf).expect("utf8");
        let parsed = InputTrace::parse(&text).expect("recorded file parses");
        assert_eq!(
            parsed.steps,
            vec![
                TraceStep {
                    delta: Duration::ZERO,
                    event: TraceEvent::Text("a".to_string()),
                },
                TraceStep {
                    delta: Duration::from_millis(100),
                    event: TraceEvent::Move {
                        pos: Point::new(3.0, 4.0),

                        mods: Modifiers::NONE,
                    },
                },
                TraceStep {
                    delta: Duration::from_millis(250),
                    event: TraceEvent::Commit("你".to_string()),
                },
            ]
        );
    }
}

#[cfg(test)]
mod recording_fidelity_tests {
    use super::*;

    fn capture(events: &[UiEvent]) -> String {
        let mut bytes = Vec::new();
        {
            let mut recorder = Recorder::new(
                &mut bytes,
                Size {
                    width: 320.0,
                    height: 240.0,
                },
                2.0,
            )
            .unwrap();
            for event in events {
                if let Err(error) = recorder.record(event) {
                    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
                }
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    fn assert_event_survives(event: UiEvent) {
        let text = capture(std::slice::from_ref(&event));
        let trace = InputTrace::parse(&text).expect("recording parses");
        assert_eq!(trace.steps.len(), 1, "recording must not omit the event");
        let replayed = trace.steps[0]
            .event
            .to_ui_event()
            .expect("replayable event");
        // UiEvent intentionally has no PartialEq (some other variants carry
        // process-local identities); these cases contain only plain values.
        assert_eq!(format!("{replayed:?}"), format!("{event:?}"));
    }

    #[test]
    fn recorder_preserves_double_click_count() {
        assert_event_survives(UiEvent::MouseDown {
            pos: Point::new(10.5, 8.25),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 2,
        });
    }
    #[test]
    fn recorder_preserves_pointer_modifiers() {
        assert_event_survives(UiEvent::MouseMove {
            pos: Point::new(10.5, 8.25),
            modifiers: Modifiers {
                shift: true,
                alt: true,
                ..Modifiers::NONE
            },
        });
    }
    #[test]
    fn recorder_preserves_scroll_modifiers() {
        assert_event_survives(UiEvent::Scroll {
            pos: Point::new(10.5, 8.25),
            delta_x: -3.5,
            delta_y: 12.25,
            phase: ScrollPhase::Moved,
            modifiers: Modifiers::ACCELERATOR,
        });
    }
    #[test]
    fn recorder_preserves_key_repeat() {
        assert_event_survives(UiEvent::KeyDown {
            key: Key::Character("S".into()),
            modifiers: Modifiers::ACCELERATOR,
            repeat: true,
        });
    }
    #[test]
    fn recorder_preserves_focus_and_pointer_boundaries() {
        let events = [
            UiEvent::MouseEnter,
            UiEvent::FocusGained,
            UiEvent::FocusLost,
            UiEvent::MouseLeave,
        ];
        let text = capture(&events);
        let parsed = InputTrace::parse(&text).unwrap();
        assert_eq!(
            parsed.steps.len(),
            events.len(),
            "no boundary can disappear"
        );
        for (step, event) in parsed.steps.iter().zip(events) {
            assert_eq!(
                format!("{:?}", step.event.to_ui_event().unwrap()),
                format!("{event:?}")
            );
        }
    }
    #[test]
    fn recorder_emits_version_and_window_metadata_before_input() {
        let text = capture(&[UiEvent::TextInput {
            text: "hello".into(),
        }]);
        assert!(
            text.starts_with("input-trace 3\nwindow 320 240 scale 2\n"),
            "self-contained recording header missing: {text:?}"
        );
    }
    #[test]
    fn unsupported_input_cannot_be_replayed_as_an_empty_success() {
        let text = capture(&[UiEvent::ImeCompositionTruncated {
            original_len: 20,
            truncated_len: 10,
        }]);
        assert!(InputTrace::parse(&text).is_err(), "unsupported input must leave an explicit gap, not an apparently complete recording: {text:?}");
    }
    #[test]
    fn obsolete_trace_formats_are_rejected() {
        for text in [
            "",
            "window 320 240 scale 1\n+0 text \"a\"\n",
            "input-trace 1\nwindow 320 240 scale 1\n",
            "input-trace 2\nwindow 320 240 scale 1\n",
        ] {
            assert!(
                InputTrace::parse(text).is_err(),
                "obsolete input must not be interpreted as boundary-aware recording: {text:?}"
            );
        }
    }
}

#[cfg(test)]
mod recording_session_tests {
    use super::*;

    #[test]
    fn production_capture_is_one_exclusive_session_file() {
        use crate::input_session::{InputSession, SessionEvent};
        let dir = std::env::temp_dir().join(format!("openapp-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prefix = dir.join("capture");
        let mut session = CaptureSession::new(prefix.clone());
        let first = crate::WindowId::MAIN;
        let second = crate::WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        let size = Size {
            width: 320.0,
            height: 240.0,
        };
        session
            .apply(|r| {
                r.window(first, size, 2.0)?;
                r.window(second, size, 1.0)?;
                r.record(
                    first,
                    &UiEvent::TextInput {
                        text: "first".into(),
                    },
                )?;
                r.record(
                    second,
                    &UiEvent::TextInput {
                        text: "second".into(),
                    },
                )?;
                r.update()?;
                r.window(first, size, 1.5)
            })
            .unwrap();
        let path = session.path.clone();
        drop(session);
        let trace = InputSession::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(trace.steps.len(), 6);
        assert_eq!(trace.steps[4].event, SessionEvent::Update);
        assert_eq!(
            trace.steps[5].event,
            SessionEvent::Geometry {
                id: first,
                size,
                scale: 1.5
            }
        );
        assert!(
            CaptureSession::new(prefix)
                .apply(|r| r.window(first, size, 1.0))
                .is_err(),
            "never overwrite a prior session"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn format_requires_metadata_and_all_event_fields() {
        for text in [
            "input-trace 3\n+0 text \"a\"\n",
            "input-trace 99\nwindow 320 240 scale 1\n",
            "input-trace 3\nwindow 320 240 scale 0\n",
            "input-trace 3\nwindow -1 240 scale 1\n",
            "input-trace 3\nwindow 320 240 scale 1\n+0 down left 1 2\n",
            "input-trace 3\nwindow 320 240 scale 1\n+0 key down Enter\n",
        ] {
            assert!(
                InputTrace::parse(text).is_err(),
                "reject malformed/new fields defaulted silently: {text}"
            );
        }
    }
}

#[cfg(test)]
mod recording_error_tests {
    use super::*;
    #[test]
    fn recording_surfaces_sink_failure() {
        struct Sink {
            fail: std::rc::Rc<std::cell::Cell<bool>>,
        }
        impl std::io::Write for Sink {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if self.fail.get() {
                    Err(std::io::Error::other("injected write failure"))
                } else {
                    Ok(bytes.len())
                }
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let fail = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut recorder = Recorder::new(
            Sink { fail: fail.clone() },
            Size {
                width: 320.0,
                height: 240.0,
            },
            1.0,
        )
        .unwrap();
        fail.set(true);
        assert!(recorder
            .record(&UiEvent::TextInput { text: "a".into() })
            .is_err());
    }
    #[test]
    fn preserves_submillisecond_inter_event_time() {
        // The recording's clock (w6-06a — the one clock owner).
        let clock = crate::clock_scope::ClockOwner::new();
        let now = clock.now();
        let mut bytes = Vec::new();
        {
            let mut recorder = Recorder::new(
                &mut bytes,
                Size {
                    width: 320.0,
                    height: 240.0,
                },
                1.0,
            )
            .unwrap();
            recorder.record(&UiEvent::MouseEnter).unwrap();
            clock.set(now + Duration::from_nanos(123_456));
            recorder.record(&UiEvent::MouseLeave).unwrap();
        }
        drop(clock);
        let trace = InputTrace::parse(&String::from_utf8(bytes).unwrap()).unwrap();
        assert_eq!(trace.steps[1].delta, Duration::from_nanos(123_456));
    }
}

#[cfg(test)]
mod extended_payload_tests {
    use super::*;
    // SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=file paths roundtrip losslessly including native non-Unicode paths, spaces and delimiters
    #[test]
    fn file_paths_roundtrip_losslessly() {
        let mut paths = vec![
            std::path::PathBuf::from("a space/ü\n\"quote.txt"),
            std::path::PathBuf::from("second.txt"),
        ];
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            paths.push(std::ffi::OsString::from_vec(vec![b'a', 0xff, b'b']).into());
        }
        #[cfg(windows)]
        {
            // The Windows non-Unicode path: a lone UTF-16 surrogate (WTF-8 on
            // the Rust side) — exercises the UTF-16 encoding arm above.
            use std::os::windows::ffi::OsStringExt;
            paths.push(std::ffi::OsString::from_wide(&[b'a' as u16, 0xD800, b'b' as u16]).into());
        }
        let mut bytes = Vec::new();
        {
            let mut r = Recorder::new(
                &mut bytes,
                Size {
                    width: 32.0,
                    height: 24.0,
                },
                1.0,
            )
            .unwrap();
            r.record(&UiEvent::FileDrop {
                paths: paths.clone(),
                pos: Point::new(1.5, 2.5),
            })
            .unwrap();
        }
        let trace = InputTrace::parse(&String::from_utf8(bytes).unwrap()).unwrap();
        if let Some(UiEvent::FileDrop { paths: actual, pos }) = trace.steps[0].event.to_ui_event() {
            assert_eq!(actual, paths);
            assert_eq!(pos, Point::new(1.5, 2.5));
        } else {
            panic!("missing file drop");
        }
    }
    // SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=malformed gesture and path data is rejected rather than changing replayed input
    #[test]
    fn invalid_gesture_and_path_payloads_fail() {
        for event in [
            "magnify 1 2 NaN mods=none",
            "rotate 1 2 inf mods=none",
            "rotate 1 2 0.1",
            "file-drop 1 2 utf8:f",
            "file-drop 1 2 utf8:ff",
            "file-drop 1 2 unknown:00",
            "file-hover-cancelled extra",
        ] {
            assert!(
                InputTrace::parse(&format!(
                    "input-trace 3\nwindow 32 24 scale 1\n+0 {event}\n"
                ))
                .is_err(),
                "{event}"
            );
        }
    }
}

#[cfg(test)]
mod rotation_phase_regressions {
    use super::*;
    #[test]
    fn rotation_phases_round_trip_and_old_recordings_default_to_moved() {
        for phase in [ScrollPhase::Started, ScrollPhase::Moved, ScrollPhase::Ended] {
            let ui = UiEvent::Rotate {
                pos: Point::new(1.0, 2.0),
                delta: 0.25,
                modifiers: Modifiers::NONE,
                phase,
            };
            let trace = TraceEvent::from_ui_event(&ui).unwrap();
            let mut text = String::new();
            write_event(&trace, &mut text).unwrap();
            let restored = parse_event(&text).unwrap().to_ui_event().unwrap();
            assert!(matches!(restored,UiEvent::Rotate{phase:actual,..} if actual==phase));
        }
        let old = parse_event("rotate 1 2 0.25 mods=none")
            .unwrap()
            .to_ui_event()
            .unwrap();
        assert!(matches!(
            old,
            UiEvent::Rotate {
                phase: ScrollPhase::Moved,
                ..
            }
        ));
    }
}
