//! §3.5 TextModel-trait CONFORMANCE — the 3 HELPER methods with default
//! implementations.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.5 → §9.1. These three
//! provided-default helpers are part of the §9.1 canonical surface the
//! §3.5 summary references; the in-tree trait carries their default
//! bodies (`model.rs`). All three GENUINELY CONFORM, so every test here
//! is GREEN and asserts the doc-stated default behavior.
//!
//! Feature → test map (file-local):
//!   A. is_empty() -> bool                         -> is_empty_*
//!   B. caret_pos_to_byte(CaretPos) -> BytePos      -> caret_pos_to_byte_*
//!   C. byte_to_caret_pos(BytePos) -> CaretPos      -> byte_to_caret_pos_*

use openapp_text::{BytePos, CaretPos, EditHistory, TextModel};

// =====================================================================
// HELPER A — fn is_empty(&self) -> bool { self.len() == BytePos(0) }
//   Doc (model.rs:62-67 default impl, §9.1 surface): reports len()==0.
// =====================================================================

#[test]
fn is_empty_true_for_empty_string() {
    let s = openapp_text::GapBuffer::new();
    assert!(
        <openapp_text::GapBuffer as TextModel>::is_empty(&s),
        "§3.5/§9.1 is_empty() must be true when len()==0"
    );
}

#[test]
fn is_empty_false_for_non_empty_string() {
    let s = openapp_text::GapBuffer::from("x");
    assert!(
        !<openapp_text::GapBuffer as TextModel>::is_empty(&s),
        "§3.5/§9.1 is_empty() must be false when len()>0"
    );
}

#[test]
fn is_empty_default_impl_agrees_with_len_edit_history() {
    let eh = EditHistory::new(openapp_text::GapBuffer::new());
    assert!(eh.is_empty());
    assert_eq!(eh.len(), BytePos(0));

    let eh2 = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    assert!(!eh2.is_empty());
    assert_eq!(eh2.len(), BytePos(3));
}

// =====================================================================
// HELPER B — fn caret_pos_to_byte(&self, CaretPos) -> BytePos
//   Doc (model.rs:140-186 default impl): converts a USV-counted CaretPos
//   to a UTF-8 BytePos, walking char_indices(); the result is always
//   char-boundary aligned. Out-of-range USV CLAMPS to len() (NOT a panic).
// =====================================================================

#[test]
fn caret_pos_to_byte_counts_usvs_to_bytes_multibyte() {
    // "héllo": chars h é l l o ; é is 2 bytes.
    //   CaretPos(0)->byte 0, (1)->1 (after h), (2)->3 (after é), (3)->4 ...
    let s = openapp_text::GapBuffer::from("h\u{00E9}llo");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(0)),
        BytePos(0)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(1)),
        BytePos(1)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(2)),
        BytePos(3),
        "§9.1 caret_pos_to_byte must count USVs across the 2-byte é"
    );
}

#[test]
fn caret_pos_to_byte_clamps_over_length_to_end() {
    // Doc (model.rs:158-165): out-of-range USV clamps to BytePos(len), no panic.
    let s = openapp_text::GapBuffer::from("ab"); // 2 chars / 2 bytes, USV count = 2
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(99)),
        BytePos(2),
        "§9.1 caret_pos_to_byte must CLAMP an over-length USV to len() (no panic)"
    );
}

#[test]
fn caret_pos_to_byte_result_is_char_boundary_aligned() {
    // The doc guarantees a char-boundary-aligned result; feeding it into
    // text_slice (which panics on non-boundary) must not panic.
    let s = openapp_text::GapBuffer::from("\u{4F60}\u{597D}ab"); // 你好ab — 你/好 are 3 bytes each
    let b = <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(1));
    // slicing 0..b must not panic => b is char-boundary aligned
    let head = <openapp_text::GapBuffer as TextModel>::text_slice(&s, BytePos(0)..b);
    assert_eq!(
        &*head, "\u{4F60}",
        "§9.1 caret_pos_to_byte yields a boundary-aligned byte index"
    );
}

// =====================================================================
// HELPER C — fn byte_to_caret_pos(&self, BytePos) -> CaretPos
//   Doc (model.rs:188-262 default impl): converts a UTF-8 BytePos to a
//   USV-counted CaretPos. On a mid-codepoint byte it SNAPS TOWARD ZERO
//   (counts only USVs whose start byte is strictly before pos). Over-
//   length byte CLAMPS to the total USV count.
// =====================================================================

#[test]
fn byte_to_caret_pos_counts_bytes_to_usvs_multibyte() {
    // "héllo": byte 0->USV 0, byte 1->USV 1 (after h), byte 3->USV 2 (after é).
    let s = openapp_text::GapBuffer::from("h\u{00E9}llo");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(0)),
        CaretPos(0)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(1)),
        CaretPos(1)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(3)),
        CaretPos(2),
        "§9.1 byte_to_caret_pos must count USVs across the 2-byte é"
    );
}

#[test]
fn byte_to_caret_pos_snaps_mid_codepoint_toward_zero() {
    // "héllo": é occupies bytes 1..3. Byte 2 lands MID-é. Doc snap-toward-
    // zero => the containing codepoint is NOT counted => CaretPos(1).
    let s = openapp_text::GapBuffer::from("h\u{00E9}llo");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(2)),
        CaretPos(1),
        "§9.1 byte_to_caret_pos must SNAP TOWARD ZERO on a mid-codepoint byte"
    );
}

#[test]
fn byte_to_caret_pos_clamps_over_length_to_total_usv_count() {
    // Doc (model.rs:221-227): over-length byte clamps to total USV count.
    let s = openapp_text::GapBuffer::from("ab"); // 2 USVs
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, BytePos(99)),
        CaretPos(2),
        "§9.1 byte_to_caret_pos must CLAMP an over-length byte to the total USV count"
    );
}

#[test]
fn byte_to_caret_pos_round_trips_with_caret_pos_to_byte_on_boundaries() {
    // Doc rationale (model.rs:210-219): snap-toward-zero is invertible-with-
    // loss; on a real boundary the round-trip is exact.
    let s = openapp_text::GapBuffer::from("\u{4F60}\u{597D}xy"); // 你好xy
    for usv in 0..=4 {
        let b = <openapp_text::GapBuffer as TextModel>::caret_pos_to_byte(&s, CaretPos(usv));
        let back = <openapp_text::GapBuffer as TextModel>::byte_to_caret_pos(&s, b);
        assert_eq!(
            back,
            CaretPos(usv),
            "§9.1 byte_to_caret_pos∘caret_pos_to_byte must be identity on boundaries (usv={usv})"
        );
    }
}
