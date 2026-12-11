//! **IME trace replay** — every `tests/ime_traces/*.imetrace` fixture is
//! replayed through the PRODUCTION winit→UiEvent translation
//! (`openapp_platform::ime_trace::to_ui_events` → the same cap/snap/drop arm
//! a live window takes) into the sequential lockstep oracle
//! (`ime_lockstep/harness.rs`), against BOTH a plaintext and a password
//! field.
//!
//! # What one replay asserts (per fixture, per field kind)
//!
//! Per step (see the oracle module docs for the full contract):
//!
//! * while `Composing`, the plaintext frame DIFFERS from the committed-only
//!   reference pass in the field band (preedit glyphs + underline are
//!   visible ink) — and the password frame DOES NOT (marked text
//!   suppressed);
//! * at every quiescent point (after a commit / cancel / disable): machine
//!   settled, model == concatenation of the commits on BOTH passes, and the
//!   full window PIXEL-IDENTICAL to the reference (no stale preedit ink, no
//!   leaked underline, no missed repaint);
//! * a trace that ends mid-composition settles via the `Disabled` teardown
//!   and still ends at an asserted quiescent point.
//!
//! Fixtures are discovered — dropping a new `.imetrace` capture into
//! `tests/ime_traces/` extends this witness with no code change. A
//! `#[test]` per seed fixture pins each real-IME shape by name (so a lost
//! fixture is a FAILURE, not a silently shorter loop); a discovery arm
//! sweeps whatever else the directory holds.
//!
//! ## AP#18 revert-replay
//!
//! Neuter `Widget::ime_preedit_notify` (the composition repaint publish) →
//! the preedit stops painting → every plaintext while-composing divergence
//! assert re-REDs (the headline-P1 shape). Neuter the commit path's
//! reactive publish (`ime_commit_notify`) → the frame rots stale → the
//! quiescent pixel-equality re-REDs. Remove the password marked-text
//! suppression → the password while-composing arm re-REDs.
//!
//! ## DO NOT
//! Do NOT `#[ignore]`, delete fixtures instead of fixing regressions, or
//! swap the framebuffer asserts for paint-call proxies.

#![forbid(unsafe_code)]

use openapp_platform::ime_trace::{parse_trace, to_ui_events};
use openapp_platform::UiEvent;

#[path = "../ime_lockstep/harness.rs"]
mod ime_lockstep;
use ime_lockstep::{assert_lockstep_oracle, on_main};

fn fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ime_traces")
}

fn replay_fixture(name: &str) {
    let path = fixture_dir().join(name);
    let contents = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("fixture {path:?} must exist and read: {e}"));
    let trace = parse_trace(&contents).unwrap_or_else(|e| panic!("fixture {name}: {e}"));
    assert!(!trace.is_empty(), "fixture {name} must not be empty");
    // Flatten through the production translation arm — cap/snap/Enabled-drop
    // all behave exactly as a live window.
    let events: Vec<UiEvent> = trace.iter().flat_map(to_ui_events).collect();
    assert!(
        !events.is_empty(),
        "fixture {name} must translate to at least one UiEvent"
    );
    let n = name.to_string();
    on_main(move || {
        assert_lockstep_oracle(&n, &events, false);
        assert_lockstep_oracle(&n, &events, true);
    });
}

// ── one pinned test per seed fixture (a lost fixture is a FAILURE) ──────────

#[test]
fn replay_kotoeri_henkan() {
    replay_fixture("kotoeri_henkan.imetrace");
}

#[test]
fn replay_pinyin_batch() {
    replay_fixture("pinyin_batch.imetrace");
}

#[test]
fn replay_hangul_jamo() {
    replay_fixture("hangul_jamo.imetrace");
}

#[test]
fn replay_deadkey_umlaut() {
    replay_fixture("deadkey_umlaut.imetrace");
}

#[test]
fn replay_cancel_empty_commit() {
    replay_fixture("cancel_empty_commit.imetrace");
}

#[test]
fn replay_disabled_midcomposition() {
    replay_fixture("disabled_midcomposition.imetrace");
}

/// Discovery sweep: every `.imetrace` in the directory replays — user-captured
/// traces extend coverage by existing. (The seeds re-run here too; that
/// redundancy is cheap and keeps the sweep unconditional.)
#[test]
fn replay_all_fixtures_in_directory() {
    let dir = fixture_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir:?} must exist: {e}"))
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            name.ends_with(".imetrace").then_some(name)
        })
        .collect();
    names.sort();
    assert!(
        names.len() >= 6,
        "the six seed fixtures must be present (found {names:?})"
    );
    for name in names {
        replay_fixture(&name);
    }
}
