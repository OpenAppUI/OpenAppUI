//! **IME trace capture + replay** — record the RAW OS IME event stream once,
//! replay it forever through the production translation path.
//!
//! # Why this exists
//!
//! The IME-hardening campaign is airtight to headless limits, but headless
//! drives SIMULATED events: the shapes a real input method emits (Kotoeri's
//! henkan preedit swaps, Pinyin batch commits, Hangul per-syllable
//! commit-then-recompose, dead keys' preedit-then-commit, cancel as an EMPTY
//! preedit, `Disabled` mid-composition) had no automated witness. This module
//! closes that by splitting the problem:
//!
//! 1. **Capture** (production, env-gated, zero-cost when off): with
//!    `OPENAPP_IME_TRACE=/path/to/out.imetrace` set, every raw
//!    [`winit::event::Ime`] that reaches the winit→[`UiEvent`](crate::UiEvent) boundary is
//!    appended to the file BEFORE any capping/snapping — the exact OS
//!    payload, order and all. A human runs any example app once per input
//!    method and types a short script; the file becomes a committed fixture.
//! 2. **Replay** (`__test-support`): `parse_trace` reads a fixture and
//!    `to_ui_events` pushes each event through the REAL translation arm
//!    (`crate::event_translate`'s `translate_ime` — the same 1 MiB cap,
//!    char-boundary cursor snap, and `Enabled`-drop production takes), so a
//!    replayed trace exercises everything a live window would except the OS
//!    itself.
//!
//! # Trace format (v1, line-oriented)
//!
//! ```text
//! # openapp-ime-trace v1
//! # any other `#` line is a comment (provenance, IME name, script)
//! preedit "こん" 6 6
//! preedit "х" 2 2
//! preedit ""
//! commit "今日"
//! enabled
//! disabled
//! ```
//!
//! * `preedit "<text>" [<a> <b>]` — [`winit::event::Ime::Preedit`]; the two
//!   optional integers are the raw byte cursor pair (absent = `None`).
//! * `commit "<text>"` — [`winit::event::Ime::Commit`].
//! * `enabled` / `disabled` — the context notifications.
//! * Text is quoted and escaped with Rust [`str::escape_debug`] (so traces
//!   stay reviewable ASCII regardless of script); `parse_trace` unescapes.
//!
//! The format is append-only-simple on purpose: no serde dependency, and a
//! capture that dies mid-session still leaves a valid prefix (each line is
//! flushed as it is written).

use std::fmt::Write as _;

/// One raw IME event, as captured from (or destined for) the winit boundary.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeTraceEvent {
    /// `Ime::Preedit(text, cursor)` — the raw (pre-cap, pre-snap) payload.
    Preedit {
        /// The raw preedit text exactly as the OS delivered it.
        text: String,
        /// The raw byte cursor pair (`None` when the OS sent none).
        cursor: Option<(usize, usize)>,
    },
    /// `Ime::Commit(text)`.
    Commit {
        /// The committed text exactly as the OS delivered it.
        text: String,
    },
    /// `Ime::Enabled`.
    Enabled,
    /// `Ime::Disabled`.
    Disabled,
}

// ─── capture (production path, env-gated) ───────────────────────────────────

/// Serialize one raw winit IME event as a v1 trace line (no trailing newline).
fn format_line(ime: &winit::event::Ime) -> String {
    let mut line = String::new();
    match ime {
        winit::event::Ime::Preedit(text, cursor) => {
            let _ = write!(line, "preedit \"{}\"", text.escape_debug());
            if let Some((a, b)) = cursor {
                let _ = write!(line, " {a} {b}");
            }
        }
        winit::event::Ime::Commit(text) => {
            let _ = write!(line, "commit \"{}\"", text.escape_debug());
        }
        winit::event::Ime::Enabled => line.push_str("enabled"),
        winit::event::Ime::Disabled => line.push_str("disabled"),
    }
    line
}

/// Append `ime` to the `OPENAPP_IME_TRACE` file, if capture is armed.
///
/// Called from the `W::Ime` translation arm for every raw IME event. When the
/// env var is unset (every production run that isn't a capture session) this
/// is one `OnceLock` load + `is_some` check. File-system capture is a no-op
/// on wasm32 (compile-parity: no ambient fs).
pub(crate) fn record(ime: &winit::event::Ime) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Write as _;
        use std::sync::{Mutex, OnceLock};

        static SINK: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
        let sink = SINK.get_or_init(|| {
            let path = openapp_env::var_os("OPENAPP_IME_TRACE")?;
            match std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            {
                Ok(mut f) => {
                    // Header only when the file starts empty (append-reopen
                    // of an existing capture must not duplicate it).
                    if f.metadata().map(|m| m.len() == 0).unwrap_or(false) {
                        let _ = writeln!(f, "# openapp-ime-trace v1");
                    }
                    Some(Mutex::new(f))
                }
                Err(e) => {
                    log::warn!("OPENAPP_IME_TRACE: cannot open {path:?}: {e}; capture disabled");
                    None
                }
            }
        });
        if let Some(file) = sink {
            if let Ok(mut f) = file.lock() {
                // Flush per line: a capture session ended by force-quit still
                // leaves a valid trace prefix.
                let _ = writeln!(f, "{}", format_line(ime));
                let _ = f.flush();
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = ime;
}

// ─── parse + replay (__test-support surface) ──────────────────────────────────

#[cfg(any(test, feature = "__test-support"))]
use crate::trace_string::split_quoted;

/// Parse a v1 trace file's contents into events. `#`-lines and blank lines
/// are skipped; any malformed line is an error (a fixture must never rot
/// silently into a shorter replay).
#[cfg(any(test, feature = "__test-support"))]
pub fn parse_trace(contents: &str) -> Result<Vec<ImeTraceEvent>, String> {
    let mut events = Vec::new();
    for (n, raw) in contents.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (kind, tail) = line.split_once(' ').unwrap_or((line, ""));
        let ev = match kind {
            "preedit" => {
                let (text, rest) =
                    split_quoted(tail.trim()).map_err(|e| format!("line {}: {e}", n + 1))?;
                let cursor = if rest.is_empty() {
                    None
                } else {
                    let mut it = rest.split_whitespace();
                    let a = it
                        .next()
                        .and_then(|v| v.parse().ok())
                        .ok_or_else(|| format!("line {}: bad cursor in {rest:?}", n + 1))?;
                    let b = it
                        .next()
                        .and_then(|v| v.parse().ok())
                        .ok_or_else(|| format!("line {}: bad cursor in {rest:?}", n + 1))?;
                    if it.next().is_some() {
                        return Err(format!("line {}: trailing tokens in {rest:?}", n + 1));
                    }
                    Some((a, b))
                };
                ImeTraceEvent::Preedit { text, cursor }
            }
            "commit" => {
                let (text, rest) =
                    split_quoted(tail.trim()).map_err(|e| format!("line {}: {e}", n + 1))?;
                if !rest.is_empty() {
                    return Err(format!("line {}: trailing tokens after commit text", n + 1));
                }
                ImeTraceEvent::Commit { text }
            }
            "enabled" => ImeTraceEvent::Enabled,
            "disabled" => ImeTraceEvent::Disabled,
            other => return Err(format!("line {}: unknown event kind {other:?}", n + 1)),
        };
        events.push(ev);
    }
    Ok(events)
}

/// Run one trace event through the PRODUCTION winit→[`UiEvent`](crate::UiEvent) translation
/// arm (`event_translate::translate_ime`) and return the events it produces —
/// the 1 MiB preedit cap, char-boundary cursor snap, `Enabled` drop, and
/// `Disabled` surfacing all behave exactly as a live window.
#[cfg(any(test, feature = "__test-support"))]
pub fn to_ui_events(ev: &ImeTraceEvent) -> Vec<crate::UiEvent> {
    let winit_ime = match ev {
        ImeTraceEvent::Preedit { text, cursor } => {
            winit::event::Ime::Preedit(text.clone(), *cursor)
        }
        ImeTraceEvent::Commit { text } => winit::event::Ime::Commit(text.clone()),
        ImeTraceEvent::Enabled => winit::event::Ime::Enabled,
        ImeTraceEvent::Disabled => winit::event::Ime::Disabled,
    };
    crate::event_translate::translate_ime(&winit_ime).into_events()
}

// ─── tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UiEvent;

    /// Round-trip: every event kind formats to a line that parses back to
    /// itself, including adversarial text (quotes, backslashes, newlines,
    /// CJK, astral, RTL, empty).
    #[test]
    fn format_parse_round_trip() {
        let texts = [
            "",
            "abc",
            "こんにちは",
            "👨‍👩‍👧‍👦",
            "مرحبا",
            "say \"hi\"\\n",
            "tab\there\nnewline",
            "\u{0}",
        ];
        for t in texts {
            for cursor in [None, Some((0, 0)), Some((2, t.len()))] {
                let ime = winit::event::Ime::Preedit(t.to_string(), cursor);
                let line = format_line(&ime);
                let parsed = parse_trace(&line).expect("parse");
                assert_eq!(
                    parsed,
                    vec![ImeTraceEvent::Preedit {
                        text: t.to_string(),
                        cursor
                    }],
                    "round-trip failed for {line:?}"
                );
            }
            let ime = winit::event::Ime::Commit(t.to_string());
            let line = format_line(&ime);
            assert_eq!(
                parse_trace(&line).expect("parse"),
                vec![ImeTraceEvent::Commit {
                    text: t.to_string()
                }]
            );
        }
        assert_eq!(
            parse_trace("enabled\ndisabled").expect("parse"),
            vec![ImeTraceEvent::Enabled, ImeTraceEvent::Disabled]
        );
    }

    /// Comments/blank lines skip; malformed lines are hard errors with the
    /// line number (a fixture must not silently replay short).
    #[test]
    fn parse_rejects_malformed() {
        assert_eq!(
            parse_trace("# header\n\n  \ncommit \"a\"").expect("parse"),
            vec![ImeTraceEvent::Commit {
                text: "a".to_string()
            }]
        );
        for bad in [
            "preedit noquote",
            "preedit \"unterminated",
            "preedit \"a\" 1",
            "preedit \"a\" 1 2 3",
            "commit \"a\" trailing",
            "frobnicate",
        ] {
            let err = parse_trace(bad).expect_err(bad);
            assert!(err.contains("line 1"), "error {err:?} must carry the line");
        }
    }

    /// Replay goes through the REAL translation arm: the raw cursor snaps to
    /// char boundaries, `Enabled` drops, `Disabled` surfaces, and an
    /// oversize preedit is capped with the truncation side-channel — same as
    /// the live winit path.
    #[test]
    fn to_ui_events_uses_production_translation() {
        // Mid-codepoint cursor snaps (こ = 3 bytes; raw (1,2) → boundaries).
        let evs = to_ui_events(&ImeTraceEvent::Preedit {
            text: "こん".to_string(),
            cursor: Some((1, 2)),
        });
        assert_eq!(evs.len(), 1);
        match &evs[0] {
            UiEvent::ImeComposition { preedit, cursor } => {
                assert_eq!(preedit, "こん");
                let (a, b) = cursor.expect("cursor survives");
                assert!(preedit.is_char_boundary(a) && preedit.is_char_boundary(b));
            }
            other => panic!("expected ImeComposition, got {other:?}"),
        }

        assert!(to_ui_events(&ImeTraceEvent::Enabled).is_empty());
        assert!(matches!(
            to_ui_events(&ImeTraceEvent::Disabled).as_slice(),
            [UiEvent::ImeDisabled]
        ));

        let oversize = "あ".repeat(crate::ime::MAX_IME_COMPOSITION_BYTES / 3 + 8);
        let evs = to_ui_events(&ImeTraceEvent::Preedit {
            text: oversize,
            cursor: None,
        });
        assert_eq!(evs.len(), 2, "cap path emits composition + truncated");
        assert!(matches!(evs[1], UiEvent::ImeCompositionTruncated { .. }));
    }
}
