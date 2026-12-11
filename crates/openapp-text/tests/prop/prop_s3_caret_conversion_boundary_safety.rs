//! §3.5 TextModel — `caret_pos_to_byte` / `byte_to_caret_pos` boundary
//! safety + clamp/snap policy.
//!
//! STAGE-2 robustness/breadth coverage. The conversion contract
//! (ARCH §9.1 D3, model.rs:140-262):
//!
//! - `caret_pos_to_byte`: USV index → byte offset. Returns a value that
//!   is ALWAYS char-boundary aligned. Clamps to `len()` when the USV
//!   index is >= the model's USV count (clamp-to-end, NOT panic).
//! - `byte_to_caret_pos`: byte offset → USV index. SNAPS TOWARD ZERO on
//!   a mid-codepoint byte (counts only USVs whose START byte is strictly
//!   before pos / whose end byte is <= pos). Clamps to total USV count
//!   when pos > len.
//! - Round-trip `caret_pos_to_byte` ∘ `byte_to_caret_pos` is the identity
//!   on char-boundary byte positions.
//! - Round-trip `byte_to_caret_pos` ∘ `caret_pos_to_byte` is the identity
//!   on in-range USV positions.
//! - Both conversions are MONOTONE NON-DECREASING in their input.
//!
//! Adversarial generators deliberately produce byte offsets that fall
//! mid-codepoint (byte-2-of-a-3-byte char, etc.) in multi-byte content.
//! Tested against BOTH `String` and `EditHistory<openapp_text::GapBuffer>`.

use openapp_text::{BytePos, CaretPos, EditHistory, TextModel};
use proptest::prelude::*;

/// Multi-byte-rich generator so adversarial byte offsets land
/// mid-codepoint. Mixes 1-byte ASCII, 2-byte (é, U+00E9), 3-byte (你,
/// CJK), and 4-byte (emoji) scalars.
fn multibyte_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            "[a-z]".prop_map(String::from), // 1-byte
            Just("\u{00E9}".to_string()),   // 2-byte é
            Just("\u{4F60}".to_string()),   // 3-byte 你
            Just("\u{1F600}".to_string()),  // 4-byte 😀
            Just("\u{0301}".to_string()),   // 2-byte combining acute
        ],
        0..30,
    )
    .prop_map(|cs| cs.concat())
}

// =====================================================================
// Round-trip: caret_pos_to_byte ∘ byte_to_caret_pos == id on boundaries.
// =====================================================================

fn byte_caret_byte_roundtrip<M, F>(
    seed: String,
    raw_byte: usize,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    // Snap the raw byte offset to a char boundary (the round-trip
    // identity is contractually defined on boundary positions).
    let mut b = raw_byte.min(seed.len());
    while b > 0 && !seed.is_char_boundary(b) {
        b -= 1;
    }
    let model = wrap(seed);
    let caret = model.byte_to_caret_pos(BytePos(b));
    let back = model.caret_pos_to_byte(caret);
    prop_assert_eq!(
        back,
        BytePos(b),
        "caret_pos_to_byte(byte_to_caret_pos(b)) must equal b for boundary b"
    );
    Ok(())
}

proptest! {
    #[test]
    fn prop_byte_caret_byte_roundtrip_string(
        seed in multibyte_strategy(),
        raw_byte in 0usize..200,
    ) {
        byte_caret_byte_roundtrip(seed, raw_byte, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_byte_caret_byte_roundtrip_edithistory(
        seed in multibyte_strategy(),
        raw_byte in 0usize..200,
    ) {
        byte_caret_byte_roundtrip(seed, raw_byte, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Round-trip: byte_to_caret_pos ∘ caret_pos_to_byte == id on in-range USV.
// =====================================================================

fn caret_byte_caret_roundtrip<M, F>(
    seed: String,
    raw_usv: usize,
    wrap: F,
) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let usv_count = seed.chars().count();
    // Constrain to an in-range USV index so clamp-to-end doesn't fire.
    let usv = if usv_count == 0 {
        0
    } else {
        raw_usv % (usv_count + 1)
    };
    let in_range = usv <= usv_count;
    let model = wrap(seed);
    let byte = model.caret_pos_to_byte(CaretPos(usv));
    let back = model.byte_to_caret_pos(byte);
    if in_range && usv < usv_count {
        prop_assert_eq!(
            back,
            CaretPos(usv),
            "byte_to_caret_pos(caret_pos_to_byte(usv)) must equal usv for in-range usv"
        );
    } else {
        // usv == usv_count: caret_pos_to_byte clamps to len; back is the
        // total USV count. Still an identity at the end.
        prop_assert_eq!(back, CaretPos(usv_count));
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_caret_byte_caret_roundtrip_string(
        seed in multibyte_strategy(),
        raw_usv in 0usize..200,
    ) {
        caret_byte_caret_roundtrip(seed, raw_usv, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_caret_byte_caret_roundtrip_edithistory(
        seed in multibyte_strategy(),
        raw_usv in 0usize..200,
    ) {
        caret_byte_caret_roundtrip(seed, raw_usv, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Result is ALWAYS char-boundary aligned (caret_pos_to_byte).
// =====================================================================

proptest! {
    #[test]
    fn prop_caret_pos_to_byte_always_boundary_aligned_string(
        seed in multibyte_strategy(),
        usv in 0usize..200,
    ) {
        let model = openapp_text::GapBuffer::from(seed.clone());
        let b = <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&model, CaretPos(usv));
        prop_assert!(
            seed.is_char_boundary(b.0),
            "caret_pos_to_byte must return a char-boundary-aligned byte (got {})",
            b.0
        );
        prop_assert!(b.0 <= seed.len(), "result must be <= len");
    }
}

// =====================================================================
// byte_to_caret_pos result is ALWAYS a valid USV index (<= total count).
// =====================================================================

proptest! {
    #[test]
    fn prop_byte_to_caret_pos_in_usv_range_string(
        seed in multibyte_strategy(),
        b in 0usize..200,
    ) {
        let usv_count = seed.chars().count();
        let model = openapp_text::GapBuffer::from(seed);
        let c = <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&model, BytePos(b));
        prop_assert!(
            c.0 <= usv_count,
            "byte_to_caret_pos must be <= total USV count ({} vs {})",
            c.0,
            usv_count
        );
    }
}

// =====================================================================
// Snap-toward-zero: a mid-codepoint byte snaps to the codepoint START.
// =====================================================================
//
// Build content with a KNOWN multi-byte char at a known position, target
// every interior byte of that char, and assert the USV count equals the
// USV index of the codepoint's start (snap-toward-zero, model.rs:202-227).

proptest! {
    #[test]
    fn prop_byte_to_caret_snaps_toward_zero_string(
        prefix in "[a-z]{0,8}",
        suffix in "[a-z]{0,8}",
    ) {
        // 😀 (U+1F600) is 4 UTF-8 bytes; place it after `prefix`.
        let seed = format!("{prefix}\u{1F600}{suffix}");
        let model = openapp_text::GapBuffer::from(seed.clone());
        let emoji_start = prefix.len();
        // USV index of the emoji START = number of chars in `prefix`.
        let expected_caret = prefix.chars().count();
        // Every interior byte (start+1, start+2, start+3) snaps to start.
        for interior in 1..4 {
            let b = emoji_start + interior;
            prop_assert!(
                !seed.is_char_boundary(b),
                "test setup: byte {} must be interior to the emoji",
                b
            );
            let c = <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&model, BytePos(b));
            prop_assert_eq!(
                c,
                CaretPos(expected_caret),
                "mid-codepoint byte {} must snap toward zero to the emoji start USV index",
                b
            );
        }
        // The boundary AT the emoji start counts the prefix only.
        prop_assert_eq!(
            <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&model, BytePos(emoji_start)),
            CaretPos(expected_caret)
        );
        // The boundary AFTER the emoji counts prefix + 1.
        prop_assert_eq!(
            <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&model, BytePos(emoji_start + 4)),
            CaretPos(expected_caret + 1)
        );
    }
}

// =====================================================================
// Monotonicity of both conversions.
// =====================================================================

proptest! {
    #[test]
    fn prop_caret_pos_to_byte_monotone_string(
        seed in multibyte_strategy(),
        a in 0usize..100, b in 0usize..100,
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let model = openapp_text::GapBuffer::from(seed);
        let bl = <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&model, CaretPos(lo));
        let bh = <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&model, CaretPos(hi));
        prop_assert!(bl <= bh, "caret_pos_to_byte must be monotone: {:?} > {:?}", bl, bh);
    }

    #[test]
    fn prop_byte_to_caret_pos_monotone_string(
        seed in multibyte_strategy(),
        a in 0usize..200, b in 0usize..200,
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let model = openapp_text::GapBuffer::from(seed);
        let cl = <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&model, BytePos(lo));
        let ch = <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&model, BytePos(hi));
        prop_assert!(cl <= ch, "byte_to_caret_pos must be monotone: {:?} > {:?}", cl, ch);
    }
}

// =====================================================================
// Clamp-to-end / overshoot policy.
// =====================================================================

proptest! {
    /// `caret_pos_to_byte` with a USV index past the end clamps to len().
    #[test]
    fn prop_caret_pos_to_byte_overshoot_clamps_string(
        seed in multibyte_strategy(),
        overshoot in 0usize..50,
    ) {
        let usv_count = seed.chars().count();
        let model = openapp_text::GapBuffer::from(seed.clone());
        let pos = usv_count + overshoot; // always >= usv_count
        let b = <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&model, CaretPos(pos));
        prop_assert_eq!(b, BytePos(seed.len()), "overshoot USV must clamp to len");
    }

    /// `byte_to_caret_pos` with a byte past the end clamps to total USVs.
    #[test]
    fn prop_byte_to_caret_pos_overshoot_clamps_string(
        seed in multibyte_strategy(),
        overshoot in 0usize..50,
    ) {
        let usv_count = seed.chars().count();
        let model = openapp_text::GapBuffer::from(seed.clone());
        let b = seed.len() + overshoot; // always >= len
        let c = <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&model, BytePos(b));
        prop_assert_eq!(c, CaretPos(usv_count), "overshoot byte must clamp to total USV count");
    }
}

// =====================================================================
// Empty-string edge cases.
// =====================================================================

#[test]
fn empty_string_caret_to_byte_is_zero() {
    let s = openapp_text::GapBuffer::new();
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(0)),
        BytePos(0)
    );
    // Overshoot on empty string still clamps to 0.
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(99)),
        BytePos(0)
    );
}

#[test]
fn empty_string_byte_to_caret_is_zero() {
    let s = openapp_text::GapBuffer::new();
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(0)),
        CaretPos(0)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(99)),
        CaretPos(0)
    );
}

#[test]
fn empty_string_edithistory_conversions_are_zero() {
    let m = EditHistory::new(openapp_text::GapBuffer::new());
    assert_eq!(m.caret_pos_to_byte(CaretPos(5)), BytePos(0));
    assert_eq!(m.byte_to_caret_pos(BytePos(5)), CaretPos(0));
}

#[test]
fn single_emoji_conversions_are_consistent() {
    // 😀 is one USV, 4 bytes.
    let s = openapp_text::GapBuffer::from("\u{1F600}");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(0)),
        BytePos(0)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(1)),
        BytePos(4)
    );
    // mid-emoji bytes 1,2,3 all snap to USV 0.
    for b in 1..4 {
        assert_eq!(
            <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(b)),
            CaretPos(0),
            "byte {b} interior to emoji snaps to USV 0"
        );
    }
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(4)),
        CaretPos(1)
    );
}
