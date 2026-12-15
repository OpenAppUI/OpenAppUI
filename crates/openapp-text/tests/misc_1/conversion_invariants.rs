//! P3.1.2 invariant property tests for `TextModel::caret_pos_to_byte`
//! and `TextModel::byte_to_caret_pos` (Phase 3.1 INDEX D3 carrier).
//!
//! Five properties + two hand-written fixture tests:
//!
//!   1. round-trip identity for boundary-aligned inputs
//!      (`conversion_invariants_round_trip_at_boundaries`);
//!   2. snap-toward-zero for mid-codepoint byte indices
//!      (`conversion_invariants_snap_toward_zero_for_mid_codepoint`);
//!   3. clamp-to-end for over-length inputs
//!      (`conversion_invariants_clamp_to_end_for_out_of_range_inputs`);
//!   4. identity at zero
//!      (`conversion_invariants_identity_at_zero`);
//!   5. monotonicity
//!      (`conversion_invariants_monotonicity`);
//!   6. `snap_toward_zero_explicit_fixtures` — hand-written fixtures for
//!      the snap-policy edge cases on "é" + "café" (per P3.1.2 spec
//!      §"Test 2 — snap-to-boundary");
//!   7. `clamp_to_end_explicit_fixtures` — hand-written fixtures for the
//!      clamp-to-end edge cases on "café" + empty text (per P3.1.2 spec
//!      §"Test 3 — clamp-to-end").
//!
//! Each property runs against BOTH `impl TextModel for String` AND
//! `impl<M: TextModel> TextModel for EditHistory<M>` (where `M = String`)
//! to validate both the direct ref impl and the delegating wrapper.
//!
//! # Content-category corpus
//!
//! Per P3.1.2 spec §"Test infrastructure shape — maker's discretion":
//! the proptest content-category generators use a small hand-curated
//! corpus of three flavors mixed in equal weight via `prop_oneof!`:
//!
//!   - **ASCII** — `"\\PC*"` regex (any printable, no control codes);
//!   - **Multibyte** — accented Latin ("café", "ñoño"), CJK ("你好"),
//!     emoji ("👨");
//!   - **Mixed** — pairs of an ASCII fragment and a multibyte fragment
//!     concatenated ("ab漢字cd", "héllo wörld").
//!
//! This satisfies the spec's per-category coverage requirement (at
//! least one CJK character, one accented Latin character, and one
//! emoji are exercised) while keeping the test runtime small.

use openapp_text::{BytePos, CaretPos, EditHistory, TextModel};
use proptest::prelude::*;

// ────────────────────────────────────────────────────────────────────
// Content-category generators
// ────────────────────────────────────────────────────────────────────

/// ASCII strings via `"\\PC*"` regex (any printable, no control codes).
/// Limited length keeps proptest iterations fast and avoids stack-y
/// shrinking on large inputs.
fn ascii_string() -> impl Strategy<Value = String> {
    "[ -~]{0,32}".prop_map(|s| s.to_string())
}

/// Multibyte hand-curated corpus: accented Latin, CJK, emoji.
fn multibyte_string() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("é")),
        Just(String::from("café")),
        Just(String::from("ñoño")),
        Just(String::from("héllo")),
        Just(String::from("你好")),
        Just(String::from("漢字")),
        Just(String::from("👨")),
        Just(String::from("🦀")),
    ]
}

/// Mixed ASCII + multibyte fragments.
fn mixed_string() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("ab漢字cd")),
        Just(String::from("héllo wörld")),
        Just(String::from("crab🦀here")),
        Just(String::from("hello\u{4F60}\u{597D}")),
    ]
}

/// Combined strategy producing one of the three categories with equal
/// weight.
fn any_text() -> impl Strategy<Value = String> {
    prop_oneof![ascii_string(), multibyte_string(), mixed_string()]
}

// ────────────────────────────────────────────────────────────────────
// Test 1 — round-trip identity for boundary-aligned inputs
// ────────────────────────────────────────────────────────────────────

proptest! {
    #[test]
    fn conversion_invariants_round_trip_at_boundaries(s in any_text()) {
        let usv_count = s.chars().count();
        // Inclusive range covers `CaretPos(0)` (start) through
        // `CaretPos(usv_count)` (end-of-text) — the full valid input
        // domain for `caret_pos_to_byte` round-trip.
        for c in 0..=usv_count {
            let cp = CaretPos(c);

            // String impl
            let b_string = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(cp);
            prop_assert_eq!(openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(b_string), cp);

            // EditHistory<openapp_text::GapBuffer> impl (delegating wrapper)
            let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
            let b_hist = h.caret_pos_to_byte(cp);
            prop_assert_eq!(h.byte_to_caret_pos(b_hist), cp);

            // Both impls must agree on the byte position.
            prop_assert_eq!(b_string, b_hist);
        }
    }
}

// ────────────────────────────────────────────────────────────────────
// Test 2 — snap-toward-zero for mid-codepoint byte indices
// ────────────────────────────────────────────────────────────────────

proptest! {
    #[test]
    fn conversion_invariants_snap_toward_zero_for_mid_codepoint(
        s in any_text(),
    ) {
        let byte_len = s.len();
        for b in 0..=byte_len {
            let bp = BytePos(b);

            // String impl
            let c = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(bp);
            let snapped = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(c);
            // Snap-toward-zero invariants:
            //   1. snapped <= b (we never round UP past the input);
            //   2. snapped is on a char boundary (so `text_slice(0..snapped)`
            //      never panics).
            prop_assert!(snapped.0 <= b, "snap_toward_zero violated: snapped={} > b={}", snapped.0, b);
            prop_assert!(
                s.is_char_boundary(snapped.0),
                "snapped {} not a char boundary in {:?}",
                snapped.0, s
            );

            // EditHistory<openapp_text::GapBuffer> impl
            let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
            let c_h = h.byte_to_caret_pos(bp);
            let snapped_h = h.caret_pos_to_byte(c_h);
            prop_assert!(snapped_h.0 <= b);
            prop_assert!(s.is_char_boundary(snapped_h.0));
            prop_assert_eq!(c, c_h);
        }
    }
}

// ────────────────────────────────────────────────────────────────────
// Test 3 — clamp-to-end for over-length inputs
// ────────────────────────────────────────────────────────────────────

proptest! {
    #[test]
    fn conversion_invariants_clamp_to_end_for_out_of_range_inputs(
        s in any_text(),
    ) {
        let usv_count = s.chars().count();
        let byte_len = s.len();

        // caret_pos_to_byte clamp-to-end:
        let exact_end = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(usv_count));
        let one_over = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(usv_count + 1));
        let far_over = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(usv_count + 999));
        prop_assert_eq!(exact_end, BytePos(byte_len));
        prop_assert_eq!(one_over, BytePos(byte_len));
        prop_assert_eq!(far_over, BytePos(byte_len));

        // byte_to_caret_pos clamp-to-end:
        let b_exact = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(byte_len));
        let b_over1 = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(byte_len + 1));
        let b_over999 = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(byte_len + 999));
        prop_assert_eq!(b_exact, CaretPos(usv_count));
        prop_assert_eq!(b_over1, CaretPos(usv_count));
        prop_assert_eq!(b_over999, CaretPos(usv_count));

        // EditHistory<openapp_text::GapBuffer> mirrors.
        let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
        prop_assert_eq!(h.caret_pos_to_byte(CaretPos(usv_count + 999)), BytePos(byte_len));
        prop_assert_eq!(h.byte_to_caret_pos(BytePos(byte_len + 999)), CaretPos(usv_count));
    }
}

// Hand-written empty-text edges (NOT covered by the proptest strategy,
// since `multibyte_string` and `mixed_string` only emit non-empty
// strings and `ascii_string` may or may not emit "").
#[test]
fn conversion_invariants_clamp_to_end_for_out_of_range_inputs_empty_text() {
    let s = String::new();
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(0)),
        BytePos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(99)),
        BytePos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(0)),
        CaretPos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(99)),
        CaretPos(0)
    );

    let h = EditHistory::new(openapp_text::GapBuffer::new());
    assert_eq!(h.caret_pos_to_byte(CaretPos(99)), BytePos(0));
    assert_eq!(h.byte_to_caret_pos(BytePos(99)), CaretPos(0));
}

// ────────────────────────────────────────────────────────────────────
// Test 4 — identity at zero
// ────────────────────────────────────────────────────────────────────

proptest! {
    #[test]
    fn conversion_invariants_identity_at_zero(s in any_text()) {
        // String impl
        prop_assert_eq!(openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(0)), BytePos(0));
        prop_assert_eq!(openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(0)), CaretPos(0));

        // EditHistory<openapp_text::GapBuffer> impl
        let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
        prop_assert_eq!(h.caret_pos_to_byte(CaretPos(0)), BytePos(0));
        prop_assert_eq!(h.byte_to_caret_pos(BytePos(0)), CaretPos(0));
    }
}

// Hand-written empty-text variant — the proptest above may not always
// emit "" depending on the strategy mixing, so pin the empty-text case
// explicitly.
#[test]
fn conversion_invariants_identity_at_zero_empty_text() {
    let s = String::new();
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(0)),
        BytePos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(0)),
        CaretPos(0)
    );

    let h = EditHistory::new(openapp_text::GapBuffer::new());
    assert_eq!(h.caret_pos_to_byte(CaretPos(0)), BytePos(0));
    assert_eq!(h.byte_to_caret_pos(BytePos(0)), CaretPos(0));
}

// ────────────────────────────────────────────────────────────────────
// Test 5 — monotonicity
// ────────────────────────────────────────────────────────────────────

proptest! {
    #[test]
    fn conversion_invariants_monotonicity(s in any_text(), a in 0usize..200, b in 0usize..200) {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };

        // caret_pos_to_byte monotone non-decreasing.
        let fa = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(a));
        let fb = openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(b));
        prop_assert!(fa.0 <= fb.0, "caret_pos_to_byte not monotone: f({})={} > f({})={}", a, fa.0, b, fb.0);

        // byte_to_caret_pos monotone non-decreasing.
        let ga = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(a));
        let gb = openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(b));
        prop_assert!(ga.0 <= gb.0, "byte_to_caret_pos not monotone: g({})={} > g({})={}", a, ga.0, b, gb.0);

        // EditHistory<openapp_text::GapBuffer> mirrors.
        let h = EditHistory::new(openapp_text::GapBuffer::from(s.clone()));
        let fa_h = h.caret_pos_to_byte(CaretPos(a));
        let fb_h = h.caret_pos_to_byte(CaretPos(b));
        prop_assert!(fa_h.0 <= fb_h.0);
        let ga_h = h.byte_to_caret_pos(BytePos(a));
        let gb_h = h.byte_to_caret_pos(BytePos(b));
        prop_assert!(ga_h.0 <= gb_h.0);
    }
}

// ────────────────────────────────────────────────────────────────────
// Test 6 — snap-toward-zero explicit fixtures
// ────────────────────────────────────────────────────────────────────

/// Per P3.1.2 spec §"Test 2 — snap-to-boundary": hand-written fixture
/// assertions for the snap-toward-zero policy on `"é"` (2 bytes,
/// `[0xC3, 0xA9]`) and `"café"` (5 bytes).
#[test]
fn snap_toward_zero_explicit_fixtures() {
    // "é" = [0xC3, 0xA9]; mid-codepoint is byte 1.
    let s = String::from("é");
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(0)),
        CaretPos(0)
    ); // boundary
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(1)),
        CaretPos(0)
    ); // mid-codepoint: snap to 0
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(2)),
        CaretPos(1)
    ); // post-é boundary

    // "café" = [0x63, 0x61, 0x66, 0xC3, 0xA9]; mid-codepoint is byte 4.
    let s = String::from("café");
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(0)),
        CaretPos(0)
    ); // pre-c
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(3)),
        CaretPos(3)
    ); // boundary after "caf"
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(4)),
        CaretPos(3)
    ); // mid-é: snap to 3
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(5)),
        CaretPos(4)
    ); // end

    // EditHistory<openapp_text::GapBuffer> mirrors the snap policy.
    let h = EditHistory::new(openapp_text::GapBuffer::from("café"));
    assert_eq!(h.byte_to_caret_pos(BytePos(4)), CaretPos(3));
    assert_eq!(h.byte_to_caret_pos(BytePos(5)), CaretPos(4));
}

// ────────────────────────────────────────────────────────────────────
// Test 7 — clamp-to-end explicit fixtures
// ────────────────────────────────────────────────────────────────────

/// Per P3.1.2 spec §"Test 3 — clamp-to-end": hand-written fixture
/// assertions for the clamp-to-end policy on `"café"` (over-length
/// CaretPos + over-length BytePos) and the empty-text edge case.
#[test]
fn clamp_to_end_explicit_fixtures() {
    // "café": USV count = 4, byte length = 5.
    let s = String::from("café");

    // caret_pos_to_byte clamp:
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(4)),
        BytePos(5)
    ); // exact end
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(5)),
        BytePos(5)
    ); // one over
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(99)),
        BytePos(5)
    ); // far over

    // byte_to_caret_pos clamp:
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(5)),
        CaretPos(4)
    ); // exact end
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(6)),
        CaretPos(4)
    ); // one over
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(99)),
        CaretPos(4)
    ); // far over

    // Empty-text edge:
    let empty = String::new();
    assert_eq!(
        openapp_text::GapBuffer::from(empty.as_str()).caret_pos_to_byte(CaretPos(0)),
        BytePos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(empty.as_str()).caret_pos_to_byte(CaretPos(99)),
        BytePos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(empty.as_str()).byte_to_caret_pos(BytePos(0)),
        CaretPos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(empty.as_str()).byte_to_caret_pos(BytePos(99)),
        CaretPos(0)
    );

    // EditHistory<openapp_text::GapBuffer> mirrors.
    let h = EditHistory::new(openapp_text::GapBuffer::from("café"));
    assert_eq!(h.caret_pos_to_byte(CaretPos(99)), BytePos(5));
    assert_eq!(h.byte_to_caret_pos(BytePos(99)), CaretPos(4));
}
