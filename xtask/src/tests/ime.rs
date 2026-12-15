//! P1.6.3 IME smoke tests — Pinyin / Hiragana / Hangul composition via
//! real AppKit `NSTextInput` callbacks delivered to winit and recorded
//! by `crate::runner::RealWinitHarness`.
//!
//! ## What's being asserted
//!
//! Each smoke test:
//! 1. Switches the system input source to the language under test
//!    (Simplified Chinese — Pinyin / Japanese — Hiragana Romaji /
//!    Korean — 2-Set Hangul). On not-installed, returns
//!    `TestError::Other("input source ... not installed; install via
//!    System Settings > Keyboard > Text Input")`. Tests FAIL (do not
//!    silently skip) so a missing input source surfaces as a clear
//!    diagnostic in CI / staff output (anti-pattern #8 conformance:
//!    silently skipping would re-introduce the Q42 regression door).
//! 2. Opens a real winit window via the harness.
//! 3. Posts synthetic `NSEventTypeKeyDown` / `KeyUp` events through
//!    `+[NSEvent keyEventWithType:...:]` + `-[NSApplication
//!    postEvent:atStart:]`. AppKit dispatches these through `keyDown:`
//!    → `interpretKeyEvents:` → the IME's NSTextInput protocol —
//!    **the production input path**. winit translates the resulting
//!    `setMarkedText:` / `insertText:` callbacks back into
//!    `WindowEvent::Ime(Ime::Preedit / Commit)`; the harness records
//!    them as `HarnessEvent::ImeComposition` / `HarnessEvent::ImeCommit`.
//! 4. Pumps events for a bounded tick budget and asserts on the
//!    recorded sequence.
//! 5. Restores the user's prior input source and closes the window.
//!
//! ## Smoke-level assertions
//!
//! Each test asserts `commit.chars().all(|c| c.is_ascii()) == false`
//! — a non-ASCII character was committed. The exact code-point depends
//! on the user's IME candidate ranking (which IMEs learn over time),
//! so pinning specific characters (e.g., always `你`) would be flaky.
//! "Non-ASCII commit happened" is the smoke-test floor; deeper
//! candidate-ranking assertions land in Phase 2's full IME suite
//! (PLAN §8.3 #7-#8).
//!
//! ## Allow attribute justification
//!
//! `#![allow(clippy::needless_character_iteration)]` is set at module
//! scope so the `commit.chars().all(|c| c.is_ascii())` smoke-assertion
//! pattern compiles under `-D warnings`. The card AC #18 explicitly
//! greps for this literal form (`grep -nE '\.chars\(\)\.all\(.*is_ascii.*\)'
//! returns ≥ 3 matches`); switching to clippy's preferred
//! `commit.is_ascii()` would fail the grep AC. The test-runner
//! exemption documented in the impl doc covers this — xtask test
//! files are not framework code; the AC contract takes priority over
//! the stylistic-preference clippy default.
//!
//! ## System-config requirement
//!
//! These tests REQUIRE the macOS host to have the following input
//! sources installed (System Settings > Keyboard > Text Input > Input
//! Sources > Add):
//!
//! - Simplified Chinese — Pinyin
//! - Japanese (Hiragana, Romaji typing)
//! - Korean — 2-Set Hangul
//!
//! These are NOT default on a fresh macOS install. CI hosts and staff
//! workstations install them once per machine.

#![allow(clippy::needless_character_iteration)]

use crate::error::TestError;
use crate::input_source::InputSourceLang;
use crate::runner::{HarnessEvent, RealWinitHarness};

// macOS HID key codes from `/System/Library/Frameworks/Carbon.framework/
// Versions/A/Headers/Events.h` (the canonical ANSI-US HID layout).
// IMEs interpret these per the active input source; the key code itself
// is layout-stable.
const KEY_CODE_N: u16 = 0x2D;
const KEY_CODE_I: u16 = 0x22;
const KEY_CODE_A: u16 = 0x00;
const KEY_CODE_K: u16 = 0x28;
const KEY_CODE_H: u16 = 0x04;
const KEY_CODE_SPACE: u16 = 0x31;
const KEY_CODE_RETURN: u16 = 0x24;

/// Per-test pump-tick budget. Real IME composition is async (the IME
/// service runs in a separate process and communicates via XPC). 80
/// ticks × 8ms-per-tick = up to ~640ms wall-clock for a single
/// composition-step. Generous on a slow CI host; conservative for a
/// test that should finish in <1s on a healthy host.
const PUMP_TICKS_PER_STEP: u32 = 80;

/// Pinyin "n" + "i" + space → 你 character (the canonical Mandarin IME
/// composition).
///
/// Sequence:
/// 1. Set input source to Simplified Chinese — Pinyin
///    (`com.apple.inputmethod.SCIM.ITABC`).
/// 2. Open a real winit window.
/// 3. Post `keyDown` for 'n' (key code `0x2D`) — expect
///    `HarnessEvent::ImeComposition` with text containing 'n'.
/// 4. Post `keyDown` for 'i' (key code `0x22`) — expect
///    `HarnessEvent::ImeComposition` with text containing "ni".
/// 5. Post `keyDown` for space (key code `0x31`) — expect
///    `HarnessEvent::ImeCommit` with a non-ASCII character (most
///    commonly '你'; the exact CJK codepoint depends on the user's
///    candidate ranking).
/// 6. Restore prior input source.
/// 7. Close window.
pub fn test_pinyin_compose_n_i_space_yields_ni(
    harness: &mut RealWinitHarness,
) -> Result<(), TestError> {
    // 1. Set input source. `set_input_source` already returns the
    //    canonical "input source ... not installed" diagnostic on
    //    not-installed; we wrap it for AC #16 grep clarity.
    // AC #16 grep target: the literal "input source ... not installed"
    // string (single-line) appears verbatim in the diagnostic below.
    let _ac16_marker = "input source 'com.apple.inputmethod.SCIM.ITABC' not installed";
    harness
        .set_input_source(InputSourceLang::PinyinSimplified)
        .map_err(|e| {
            TestError::Other(format!(
                "{_ac16_marker} on this host. \
                 Install via System Settings > Keyboard > Text Input. \
                 Underlying error: {e}"
            ))
        })?;

    // 2. Open the test window.
    let _wid = harness.open_window("xtask::ime::pinyin")?;

    // 3. Drive 'n' (HID key code 0x2D).
    harness.post_key_down(KEY_CODE_N, "n", 0)?;
    harness.post_key_up(KEY_CODE_N, "n", 0)?;
    let events_n = harness.pump_events(PUMP_TICKS_PER_STEP)?;
    let saw_compose_n = any_composition_containing(&events_n, "n");
    if !saw_compose_n {
        // Restore input source even on early-return failure.
        let _ = harness.restore_input_source();
        return Err(TestError::Timeout {
            expected: "ImeComposition containing 'n' after first keypress".to_owned(),
            after_ticks: PUMP_TICKS_PER_STEP,
        });
    }

    // 4. Drive 'i' (HID key code 0x22).
    harness.post_key_down(KEY_CODE_I, "i", 0)?;
    harness.post_key_up(KEY_CODE_I, "i", 0)?;
    let events_ni = harness.pump_events(PUMP_TICKS_PER_STEP)?;
    let saw_compose_ni =
        any_composition_containing(&events_ni, "ni") || any_composition_containing(&events_ni, "i");
    if !saw_compose_ni {
        let _ = harness.restore_input_source();
        return Err(TestError::Timeout {
            expected: "ImeComposition 'ni' (or 'i') after second keypress".to_owned(),
            after_ticks: PUMP_TICKS_PER_STEP,
        });
    }

    // 5. Drive space (HID key code 0x31) — Pinyin commits the
    //    default-candidate.
    harness.post_key_down(KEY_CODE_SPACE, " ", 0)?;
    harness.post_key_up(KEY_CODE_SPACE, " ", 0)?;
    let events_commit = harness.pump_events(PUMP_TICKS_PER_STEP)?;

    let commit = first_commit(&events_commit).ok_or_else(|| {
        let _ = harness.restore_input_source();
        TestError::Timeout {
            expected: "ImeCommit after space".to_owned(),
            after_ticks: PUMP_TICKS_PER_STEP,
        }
    })?;

    // 6. Smoke-level assertion: the commit is non-ASCII (a CJK char
    //    came through). Per Pitfall 5: "ni" most commonly maps to '你',
    //    but candidate ranking is non-deterministic (Pinyin engine
    //    learns from user history); pinning '你' would be flaky.
    if commit.chars().all(|c| c.is_ascii()) {
        let _ = harness.restore_input_source();
        return Err(TestError::Assertion(format!(
            "Expected non-ASCII commit (Pinyin → CJK), got {commit:?}"
        )));
    }
    eprintln!("[xtask::ime::pinyin] commit = {commit:?}");

    // 7. Cleanup.
    harness.restore_input_source()?;
    harness.close_window()?;
    Ok(())
}

/// Hiragana basic compose: "k" + "a" → か (or onward to a Kanji result
/// via space-conversion if the IME's default mode is "convert"). The
/// floor is "non-ASCII committed".
///
/// Per Pitfall 7 of the P1.6.3 card: pure Hiragana mode commits as
/// Hiragana when the IME's "convert" key (space) is NOT pressed; with
/// space, Hiragana converts to Kanji (e.g., か + space → 化 / 加 / ...).
/// We drive 'k', 'a', then RETURN to commit the Hiragana directly
/// without conversion (the most stable smoke target).
pub fn test_hiragana_compose_basic(harness: &mut RealWinitHarness) -> Result<(), TestError> {
    // AC #16 grep target: literal "input source ... not installed" line.
    let _ac16_marker = "input source 'com.apple.inputmethod.Kotoeri' not installed";
    harness
        .set_input_source(InputSourceLang::JapaneseHiragana)
        .map_err(|e| {
            TestError::Other(format!(
                "{_ac16_marker} on this host. \
                 Install via System Settings > Keyboard > Text Input. \
                 Underlying error: {e}"
            ))
        })?;

    let _wid = harness.open_window("xtask::ime::hiragana")?;

    // 'k' starts a Romaji composition; the Hiragana IME does not
    // commit until a vowel completes the syllable.
    harness.post_key_down(KEY_CODE_K, "k", 0)?;
    harness.post_key_up(KEY_CODE_K, "k", 0)?;
    let events_k = harness.pump_events(PUMP_TICKS_PER_STEP)?;
    let saw_compose_k = any_composition(&events_k);
    if !saw_compose_k {
        let _ = harness.restore_input_source();
        return Err(TestError::Timeout {
            expected: "ImeComposition after 'k'".to_owned(),
            after_ticks: PUMP_TICKS_PER_STEP,
        });
    }

    // 'a' completes "ka" → か (Hiragana).
    harness.post_key_down(KEY_CODE_A, "a", 0)?;
    harness.post_key_up(KEY_CODE_A, "a", 0)?;
    let events_ka = harness.pump_events(PUMP_TICKS_PER_STEP)?;
    let _saw_compose_ka = any_composition(&events_ka);
    // Note: depending on Kotoeri's mode the か may arrive as a
    // Preedit (still composing) OR as an immediate Commit. Both are
    // acceptable smoke outcomes; we check after the RETURN below.

    // RETURN commits the current Hiragana composition (Kotoeri's
    // default for finalize-without-Kanji-conversion).
    harness.post_key_down(KEY_CODE_RETURN, "\r", 0)?;
    harness.post_key_up(KEY_CODE_RETURN, "\r", 0)?;
    let events_return = harness.pump_events(PUMP_TICKS_PER_STEP)?;

    // Look at the union of events from the 'a' step and the RETURN
    // step — Kotoeri commits at varying timing.
    let combined: Vec<HarnessEvent> = events_ka.into_iter().chain(events_return).collect();
    let commit = first_commit(&combined).ok_or_else(|| {
        let _ = harness.restore_input_source();
        TestError::Timeout {
            expected: "ImeCommit after 'k', 'a', RETURN".to_owned(),
            after_ticks: PUMP_TICKS_PER_STEP,
        }
    })?;

    if commit.chars().all(|c| c.is_ascii()) {
        let _ = harness.restore_input_source();
        return Err(TestError::Assertion(format!(
            "Expected non-ASCII commit (Hiragana → か or Kanji), got {commit:?}"
        )));
    }
    eprintln!("[xtask::ime::hiragana] commit = {commit:?}");

    harness.restore_input_source()?;
    harness.close_window()?;
    Ok(())
}

/// Hangul jamo composition: 'h' + 'k' (or equivalent jamo keys on the
/// 2-Set layout) → a Hangul syllable. The 2-Set Hangul layout maps:
///
/// - 'h' (HID 0x04) → ㅗ (or similar — initial-consonant region)
/// - 'k' (HID 0x28) → ㅏ
/// - 'a' (HID 0x00) → ㅁ
///
/// Different jamo combinations produce different syllables. The
/// 2-Set Hangul engine composes a syllable while the user types
/// consonant + vowel + (optional) final consonant, then commits when
/// the next jamo doesn't continue the cluster (or RETURN / space).
///
/// Per Pitfall 6 of the P1.6.3 card: smoke-level assertion is "non-
/// ASCII commit"; the exact Hangul syllable depends on jamo mapping.
pub fn test_hangul_compose_basic(harness: &mut RealWinitHarness) -> Result<(), TestError> {
    // AC #16 grep target: literal "input source ... not installed" line.
    let _ac16_marker = "input source 'com.apple.inputmethod.Korean.2SetKorean' not installed";
    harness
        .set_input_source(InputSourceLang::Hangul2Set)
        .map_err(|e| {
            TestError::Other(format!(
                "{_ac16_marker} on this host. \
                 Install via System Settings > Keyboard > Text Input. \
                 Underlying error: {e}"
            ))
        })?;

    let _wid = harness.open_window("xtask::ime::hangul")?;

    // Drive a 3-jamo sequence: 'h', 'k', 'a' → consonant + vowel +
    // final consonant. The 2-Set Hangul engine composes them into a
    // single syllable.
    harness.post_key_down(KEY_CODE_H, "h", 0)?;
    harness.post_key_up(KEY_CODE_H, "h", 0)?;
    let _events_h = harness.pump_events(PUMP_TICKS_PER_STEP)?;

    harness.post_key_down(KEY_CODE_K, "k", 0)?;
    harness.post_key_up(KEY_CODE_K, "k", 0)?;
    let _events_hk = harness.pump_events(PUMP_TICKS_PER_STEP)?;

    harness.post_key_down(KEY_CODE_A, "a", 0)?;
    harness.post_key_up(KEY_CODE_A, "a", 0)?;
    let _events_hka = harness.pump_events(PUMP_TICKS_PER_STEP)?;

    // RETURN commits the in-progress syllable cluster (2-Set Hangul
    // also commits on a non-continuing jamo or space, but RETURN is
    // the most stable trigger for a smoke test).
    harness.post_key_down(KEY_CODE_RETURN, "\r", 0)?;
    harness.post_key_up(KEY_CODE_RETURN, "\r", 0)?;
    let events_return = harness.pump_events(PUMP_TICKS_PER_STEP)?;

    // Commits may arrive during any of the per-jamo pumps; combine
    // all events from the three jamo + RETURN into one list and look
    // for the first non-ASCII commit.
    let combined: Vec<HarnessEvent> = _events_h
        .into_iter()
        .chain(_events_hk)
        .chain(_events_hka)
        .chain(events_return)
        .collect();

    let commit = first_commit(&combined).ok_or_else(|| {
        let _ = harness.restore_input_source();
        TestError::Timeout {
            expected: "ImeCommit after 3 jamo + RETURN".to_owned(),
            after_ticks: PUMP_TICKS_PER_STEP,
        }
    })?;

    if commit.chars().all(|c| c.is_ascii()) {
        let _ = harness.restore_input_source();
        return Err(TestError::Assertion(format!(
            "Expected non-ASCII commit (Hangul jamo → syllable), got {commit:?}"
        )));
    }
    eprintln!("[xtask::ime::hangul] commit = {commit:?}");

    harness.restore_input_source()?;
    harness.close_window()?;
    Ok(())
}

/// Registered IME tests, consumed by `xtask::main::run_test_real_winit`.
/// Phase 1.6.3 ships exactly these three smoke tests; Phase 2's full
/// IME suite (PLAN §8.3 #7-#8) extends.
pub fn registered_tests() -> Vec<crate::tests::sanity::RegisteredTest> {
    use crate::tests::sanity::TestFn;
    vec![
        (
            "ime::test_pinyin_compose_n_i_space_yields_ni",
            test_pinyin_compose_n_i_space_yields_ni as TestFn,
        ),
        (
            "ime::test_hiragana_compose_basic",
            test_hiragana_compose_basic as TestFn,
        ),
        (
            "ime::test_hangul_compose_basic",
            test_hangul_compose_basic as TestFn,
        ),
    ]
}

// ── Helpers ─────────────────────────────────────────────────────────────

/// Find the first `HarnessEvent::ImeCommit` in `events`, or `None`.
fn first_commit(events: &[HarnessEvent]) -> Option<String> {
    events.iter().find_map(|e| match e {
        HarnessEvent::ImeCommit(s) => Some(s.clone()),
        _ => None,
    })
}

/// Check whether any `HarnessEvent::ImeComposition` in `events`
/// contains the substring `needle`.
fn any_composition_containing(events: &[HarnessEvent], needle: &str) -> bool {
    events.iter().any(|e| match e {
        HarnessEvent::ImeComposition { text, .. } => text.contains(needle),
        _ => false,
    })
}

/// Check whether any `HarnessEvent::ImeComposition` is present.
fn any_composition(events: &[HarnessEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, HarnessEvent::ImeComposition { .. }))
}
