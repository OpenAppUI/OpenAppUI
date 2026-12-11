//! Behavioral test suite for finding C53 — the 1 MB IME composition cap.
//!
//! Pins `docs/SECURITY.md` §2.2 Boundary 1 + §4.1 ("Bounded inputs"): an
//! incoming IME composition (pre-edit) string is bounded at a 1 MiB hard cap
//! ([`MAX_IME_COMPOSITION_BYTES`]). On breach the runtime **truncates** to the
//! nearest UTF-8 character boundary ≤ cap (never an error return, never a split
//! codepoint), logs a warning, and surfaces a
//! [`UiEvent::ImeCompositionTruncated`] event carrying the original + truncated
//! byte lengths.
//!
//! These are *behavioral* guards (distinct from the source-presence guards in
//! `spec_red_security-cross-cutting.rs`): they drive the real
//! `ImeStateMachine::on_preedit` and assert the stored state + surfaced event.

use openapp_platform::event::UiEvent;
use openapp_platform::ime::{ImeState, ImeStateMachine, MAX_IME_COMPOSITION_BYTES};

/// The cap constant is exactly 1 MiB, the canonical SECURITY.md §4.1 value.
#[test]
fn cap_constant_is_one_mebibyte() {
    assert_eq!(
        MAX_IME_COMPOSITION_BYTES, 1_048_576,
        "SECURITY.md §4.1 fixes the IME composition cap at 1 MiB (1_048_576 bytes)"
    );
}

/// Pull the stored preedit string out of `Composing`, panicking otherwise.
fn composing_preedit(sm: &ImeStateMachine) -> &str {
    match sm.state() {
        ImeState::Composing { preedit_text, .. } => preedit_text,
        other => panic!("expected Composing state, got {other:?}"),
    }
}

/// Pull the stored cursor range out of `Composing`.
fn composing_cursor(sm: &ImeStateMachine) -> (usize, usize) {
    match sm.state() {
        ImeState::Composing { cursor_range, .. } => *cursor_range,
        other => panic!("expected Composing state, got {other:?}"),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Under the cap — stored unchanged, no truncation event.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn composition_under_cap_is_stored_unchanged() {
    let mut sm = ImeStateMachine::new();
    // A comfortably-under-cap ASCII string.
    let text = "a".repeat(1024);
    let cursor = Some((text.len(), text.len()));

    sm.on_preedit(&text, cursor);

    assert_eq!(
        composing_preedit(&sm),
        text.as_str(),
        "under-cap composition must be stored byte-for-byte"
    );
    assert!(
        sm.take_truncation_event().is_none(),
        "no UiEvent::ImeCompositionTruncated may fire when the string is within the cap"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Exactly at the cap — boundary case, stored unchanged, no event.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn composition_exactly_at_cap_is_unchanged_and_does_not_fire() {
    let mut sm = ImeStateMachine::new();
    // Exactly MAX bytes of single-byte chars: len == cap, must NOT truncate.
    let text = "a".repeat(MAX_IME_COMPOSITION_BYTES);
    assert_eq!(text.len(), MAX_IME_COMPOSITION_BYTES);

    sm.on_preedit(&text, None);

    assert_eq!(
        composing_preedit(&sm).len(),
        MAX_IME_COMPOSITION_BYTES,
        "a string whose length equals the cap is at the boundary, not over it — keep all bytes"
    );
    assert!(
        sm.take_truncation_event().is_none(),
        "exactly-at-cap is not a breach; no truncation event"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Over the cap (ASCII) — truncates to the cap, fires the event.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn composition_over_cap_ascii_truncates_to_cap_and_fires_event() {
    let mut sm = ImeStateMachine::new();
    let original_len = MAX_IME_COMPOSITION_BYTES + 4096;
    let text = "a".repeat(original_len);

    sm.on_preedit(&text, None);

    let stored_len = composing_preedit(&sm).len();
    // ASCII: every byte is a char boundary, so truncation lands exactly on cap.
    assert_eq!(
        stored_len, MAX_IME_COMPOSITION_BYTES,
        "over-cap ASCII truncates exactly to the cap"
    );
    assert!(
        stored_len <= MAX_IME_COMPOSITION_BYTES,
        "stored length must never exceed the cap"
    );

    match sm.take_truncation_event() {
        Some(UiEvent::ImeCompositionTruncated {
            original_len: ev_orig,
            truncated_len: ev_trunc,
        }) => {
            assert_eq!(
                ev_orig, original_len,
                "event must report the ORIGINAL (pre-truncation) byte length"
            );
            assert_eq!(
                ev_trunc, MAX_IME_COMPOSITION_BYTES,
                "event must report the TRUNCATED byte length (== cap here)"
            );
            assert_eq!(
                ev_trunc, stored_len,
                "event truncated_len must equal the length actually stored"
            );
            assert!(ev_trunc <= ev_orig, "truncated_len <= original_len");
        }
        other => panic!("expected ImeCompositionTruncated event, got {other:?}"),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Over the cap with a multi-byte char straddling the boundary — the char is
// dropped WHOLE, never split; the result is valid UTF-8 and <= cap.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn composition_over_cap_drops_straddling_multibyte_char_whole() {
    let mut sm = ImeStateMachine::new();

    // Build a string whose bytes [.. cap-2] are ASCII, then a 4-byte emoji
    // that *straddles* the cap (it begins at byte cap-2, so bytes cap-2..cap
    // are the first two bytes of the codepoint and cap..cap+2 are its last
    // two). The cap (1_048_576) lands strictly inside the codepoint, so the
    // whole 4-byte char must be dropped — truncating to cap-2.
    let emoji = "\u{1F600}"; // 😀, 4 bytes UTF-8
    assert_eq!(emoji.len(), 4);
    let prefix_len = MAX_IME_COMPOSITION_BYTES - 2;
    let mut text = "a".repeat(prefix_len);
    text.push_str(emoji);
    text.push_str(&"b".repeat(64)); // trailing bytes also over the cap
    assert!(text.len() > MAX_IME_COMPOSITION_BYTES);

    sm.on_preedit(&text, None);

    let stored = composing_preedit(&sm);

    // The straddling emoji must be dropped whole: the longest valid prefix
    // ≤ cap ends at byte cap-2 (the start of the emoji).
    assert_eq!(
        stored.len(),
        prefix_len,
        "the multibyte char straddling the cap must be dropped whole (truncate to its start)"
    );
    assert!(
        stored.len() <= MAX_IME_COMPOSITION_BYTES,
        "stored length must be <= cap"
    );
    // Valid UTF-8: every char in the stored string is the ASCII filler — no
    // partial codepoint survived. `str` is always valid UTF-8, but assert the
    // semantic point: the emoji did NOT survive (whole-or-nothing).
    assert!(
        !stored.contains('\u{1F600}'),
        "the straddling emoji must NOT appear truncated/whole in the stored prefix"
    );
    assert!(
        stored.bytes().all(|b| b == b'a'),
        "only the under-cap ASCII prefix may remain; no partial emoji bytes"
    );
    // Round-trips as UTF-8 (no split codepoint).
    assert!(
        std::str::from_utf8(stored.as_bytes()).is_ok(),
        "truncated composition must be valid UTF-8"
    );

    match sm.take_truncation_event() {
        Some(UiEvent::ImeCompositionTruncated {
            original_len,
            truncated_len,
        }) => {
            assert_eq!(original_len, text.len(), "event reports original length");
            assert_eq!(
                truncated_len, prefix_len,
                "event reports the char-boundary truncated length (emoji dropped whole)"
            );
            assert!(
                truncated_len <= MAX_IME_COMPOSITION_BYTES,
                "truncated_len <= cap"
            );
        }
        other => panic!("expected ImeCompositionTruncated event, got {other:?}"),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// All-multibyte input near the cap (CJK + emoji) — truncation still lands on
// a char boundary; nothing is split.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn composition_all_multibyte_near_cap_truncates_on_char_boundary() {
    let mut sm = ImeStateMachine::new();

    // CJK "字" is 3 bytes. Repeat enough to comfortably exceed the cap.
    let cjk = "字";
    assert_eq!(cjk.len(), 3);
    let repeats = (MAX_IME_COMPOSITION_BYTES / cjk.len()) + 16; // > cap
    let text = cjk.repeat(repeats);
    assert!(text.len() > MAX_IME_COMPOSITION_BYTES);

    sm.on_preedit(&text, None);

    let stored = composing_preedit(&sm);

    // 1_048_576 is not a multiple of 3, so the cap lands inside a codepoint.
    // The truncation must back up to the largest multiple of 3 ≤ cap:
    // floor(1_048_576 / 3) * 3 = 1_048_575.
    let expected_len = (MAX_IME_COMPOSITION_BYTES / 3) * 3;
    assert_eq!(
        stored.len(),
        expected_len,
        "all-CJK truncation backs up to the nearest 3-byte char boundary ≤ cap"
    );
    assert!(stored.len() <= MAX_IME_COMPOSITION_BYTES, "stored <= cap");
    assert!(
        stored.len() % 3 == 0,
        "every surviving char is a whole 3-byte CJK codepoint"
    );
    // Every char is the whole CJK glyph — no split bytes.
    assert!(
        stored.chars().all(|c| c == '字'),
        "no partial codepoint survived truncation"
    );
    assert_eq!(
        stored.chars().count(),
        expected_len / 3,
        "char count equals truncated byte length / 3 (whole chars only)"
    );

    match sm.take_truncation_event() {
        Some(UiEvent::ImeCompositionTruncated {
            original_len,
            truncated_len,
        }) => {
            assert_eq!(original_len, text.len());
            assert_eq!(truncated_len, expected_len);
            assert!(truncated_len <= MAX_IME_COMPOSITION_BYTES);
            assert!(truncated_len <= original_len);
        }
        other => panic!("expected ImeCompositionTruncated event, got {other:?}"),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// The truncation event is drained (one-shot), and a subsequent under-cap
// preedit clears the pending breach.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn truncation_event_is_one_shot_and_cleared_by_next_under_cap_preedit() {
    let mut sm = ImeStateMachine::new();
    let over = "a".repeat(MAX_IME_COMPOSITION_BYTES + 10);

    sm.on_preedit(&over, None);
    // First drain yields the event...
    assert!(
        sm.take_truncation_event().is_some(),
        "first drain after an over-cap preedit yields the event"
    );
    // ...second drain is empty (one-shot).
    assert!(
        sm.take_truncation_event().is_none(),
        "the truncation event is one-shot; a second drain returns None"
    );

    // A fresh under-cap preedit must not resurrect a stale breach.
    sm.on_preedit("ok", Some((2, 2)));
    assert!(
        sm.take_truncation_event().is_none(),
        "an under-cap preedit clears any pending truncation event"
    );
    assert_eq!(composing_preedit(&sm), "ok");
}

// ─────────────────────────────────────────────────────────────────────────
// After truncation the cursor invariants still hold: cursor <= preedit.len()
// and falls on a char boundary (an over-range IME caret is clamped in).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn over_cap_cursor_is_clamped_into_truncated_string_on_char_boundary() {
    let mut sm = ImeStateMachine::new();
    let original_len = MAX_IME_COMPOSITION_BYTES + 100;
    let text = "a".repeat(original_len);
    // IME reports a caret at the (original) end — beyond the truncated length.
    sm.on_preedit(&text, Some((original_len, original_len)));

    let stored = composing_preedit(&sm);
    let (c0, c1) = composing_cursor(&sm);

    assert!(
        c1 <= stored.len(),
        "cursor end ({c1}) must be clamped to <= truncated preedit length ({})",
        stored.len()
    );
    assert!(c0 <= c1, "cursor start <= cursor end");
    assert!(
        stored.is_char_boundary(c0) && stored.is_char_boundary(c1),
        "clamped cursor endpoints must fall on UTF-8 char boundaries"
    );
}
