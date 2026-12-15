//! STAGE 3 (§3.5 TextModel trait) — targeted GREEN kill-tests for the 9
//! mutants `cargo-mutants --file crates/openapp-text/src/model.rs` enumerates
//! in the three *default-method bodies* of [`TextModel`]:
//!
//! - `is_empty`           (model.rs:66) — `true` / `false` / `==`→`!=`
//! - `caret_pos_to_byte`  (model.rs:173 `Default::default()` for `target_usv`;
//!                                   model.rs:179 `==`→`!=`)
//! - `byte_to_caret_pos`  (model.rs:238 `Default::default()` for `len`;
//!                                   model.rs:259 `<=`→`>`, `+`→`-`, `+`→`*`)
//!
//! These are direct, deterministic unit assertions chosen so that EACH listed
//! mutant flips at least one assertion. They complement the broader
//! proptest-driven `conversion_invariants.rs` / `prop_s3_*` suites with crisp,
//! fast, mutation-pinning checks. ALL GREEN against HEAD (robustness probe,
//! not a RED gap).

use openapp_text::{BytePos, CaretPos, EditHistory, TextModel};

// ----------------------------------------------------------------------------
// is_empty (model.rs:66 — `self.len() == BytePos(0)`)
//   mutants: body→true, body→false, `==`→`!=`
// ----------------------------------------------------------------------------

#[test]
fn is_empty_true_only_for_zero_length() {
    // `body → false` mutant: empty string would report NON-empty. Killed here.
    // (Fully-qualified: `String::is_empty` inherent would shadow the trait
    // default we are probing.)
    let empty = openapp_text::GapBuffer::new();
    assert!(
        TextModel::is_empty(&empty),
        "empty String must report is_empty()==true"
    );

    // `body → true` and `==`→`!=` mutants: a non-empty model would report
    // empty. Killed here.
    let non_empty = openapp_text::GapBuffer::from("a");
    assert!(
        !TextModel::is_empty(&non_empty),
        "1-byte String must report is_empty()==false"
    );
}

#[test]
fn is_empty_eq_operator_distinguishes_zero_from_nonzero() {
    // Pin the `==`→`!=` mutant precisely: at len 0 the result must be the
    // SAME as `len()==BytePos(0)`; at len>0 it must be its NEGATION. A `!=`
    // mutant inverts both.
    //
    // NOTE: `String` has an inherent `len() -> usize`, so we MUST spell the
    // trait method via fully-qualified syntax to reach `TextModel::len ->
    // BytePos` (the body the `is_empty` default actually calls).
    let empty = openapp_text::GapBuffer::new();
    assert_eq!(
        TextModel::is_empty(&empty),
        <openapp_text::GapBuffer as TextModel>::len(&empty) == BytePos(0)
    );
    let multi = openapp_text::GapBuffer::from("hello world");
    assert_eq!(
        TextModel::is_empty(&multi),
        <openapp_text::GapBuffer as TextModel>::len(&multi) == BytePos(0)
    );
    assert!(!TextModel::is_empty(&multi));
}

#[test]
fn is_empty_through_edit_history_wrapper() {
    // Same predicate exercised through the delegating EditHistory<openapp_text::GapBuffer>
    // forwarding impl, so the default-method body runs over the wrapper too.
    let empty: EditHistory<openapp_text::GapBuffer> =
        EditHistory::new(openapp_text::GapBuffer::new());
    assert!(TextModel::is_empty(&empty));
    let full: EditHistory<openapp_text::GapBuffer> =
        EditHistory::new(openapp_text::GapBuffer::from("x"));
    assert!(!TextModel::is_empty(&full));
}

// ----------------------------------------------------------------------------
// caret_pos_to_byte
//   model.rs:173 `let target_usv = Default::default()` (==0) mutant
//   model.rs:179 `if usv_count == target_usv` → `!=` mutant
// ----------------------------------------------------------------------------

#[test]
fn caret_pos_to_byte_distinguishes_each_codepoint_index() {
    // "aé世" — byte layout: a=[0], é=[1,2], 世=[3,4,5]. Char-start bytes are
    // 0,1,3 for USV indices 0,1,2.
    let s = String::from("aé世");
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(0)),
        BytePos(0)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(1)),
        BytePos(1)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(2)),
        BytePos(3)
    );

    // `target_usv = Default::default()` (==0) mutant: CaretPos(1)/CaretPos(2)
    //   would BOTH return BytePos(0). The two assertions above kill it.
    // `==`→`!=` mutant (model.rs:179): the loop returns on the FIRST
    //   non-matching usv_count. For CaretPos(0) that is usv_count==1 (byte 1)
    //   instead of byte 0; for CaretPos(1) it returns usv_count==0 (byte 0).
    //   Both diverge from the expected values above → killed.
}

#[test]
fn caret_pos_to_byte_first_index_is_zero_not_first_mismatch() {
    // Sharpest pin for the `==`→`!=` mutant: CaretPos(0) over a multi-char
    // string MUST be BytePos(0). With `!=`, usv_count==0 fails the (now `!=`)
    // test, usv_count==1 passes → returns BytePos(1). So this single assert
    // distinguishes correct from the mutant.
    let s = String::from("abc");
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(0)),
        BytePos(0)
    );
}

#[test]
fn caret_pos_to_byte_clamp_to_end_for_overshoot() {
    // Clamp-to-end is the loop-fall-through return (`len`). With the `==`→`!=`
    // mutant CaretPos==len would NO LONGER fall through cleanly to the same
    // value for in-range indices, so keep this as a stability guard.
    let s = String::from("abc"); // 3 USVs, 3 bytes
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(3)),
        BytePos(3)
    ); // exact end
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(4)),
        BytePos(3)
    ); // overshoot
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).caret_pos_to_byte(CaretPos(999)),
        BytePos(3)
    );
}

// ----------------------------------------------------------------------------
// byte_to_caret_pos
//   model.rs:238 `let len = Default::default()` (BytePos(0)) mutant
//   model.rs:259 take_while predicate: `byte_idx + ch.len_utf8() <= target_byte`
//       `<=`→`>` , `+`→`-` , `+`→`*`
// ----------------------------------------------------------------------------

#[test]
fn byte_to_caret_pos_counts_codepoints_before_boundary() {
    // "aé世" byte layout (see above). Boundary bytes: 0,1,3,6.
    let s = String::from("aé世");
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(0)),
        CaretPos(0)
    ); // before 'a'
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(1)),
        CaretPos(1)
    ); // after 'a'
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(3)),
        CaretPos(2)
    ); // after 'é'
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(6)),
        CaretPos(3)
    ); // after '世' (end)

    // `len = Default::default()` (BytePos(0)) mutant: target_byte becomes
    //   pos.0.min(0)==0 and text_slice(0..0) is empty → ALWAYS CaretPos(0).
    //   The BytePos(1)/(3)/(6) asserts kill it.
}

#[test]
fn byte_to_caret_pos_le_operator_includes_exact_boundary() {
    // Pin `<=`→`>`. At target_byte == an exact codepoint END (byte 1 = end of
    // 'a' which is 1 byte: 0 + 1 <= 1 is TRUE → 'a' counted → CaretPos(1)).
    // With `>` the predicate (0 + 1 > 1) is FALSE at the very first codepoint
    // → take_while stops immediately → CaretPos(0). So this asserts the `<=`.
    let s = String::from("ab");
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(1)),
        CaretPos(1)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(2)),
        CaretPos(2)
    );
}

#[test]
fn byte_to_caret_pos_snap_toward_zero_midcodepoint() {
    // "é世" — byte layout: é=[0,1], 世=[2,3,4]. Mid-codepoint bytes 1 (inside
    // é) and 3,4 (inside 世) must snap toward zero.
    let s = String::from("é世");
    // byte 1 is mid-é: é occupies [0,2); 0 + 2 <= 1 is FALSE → é NOT counted
    //   → CaretPos(0). Kills `+`→`-` (0-2 underflow/large) and `+`→`*`
    //   (0*2==0 <= 1 TRUE → would WRONGLY count é → CaretPos(1)).
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(1)),
        CaretPos(0)
    );
    // byte 3 is mid-世: é fully before (0+2<=3 TRUE, counted); 世 at byte 2
    //   occupies [2,5); 2 + 3 <= 3 is FALSE → 世 NOT counted → CaretPos(1).
    //   `+`→`*` would give 2*3==6 <= 3 FALSE (coincidentally same here) but
    //   the é check `0*2==0 <= 3` TRUE keeps é counted, so result stays
    //   CaretPos(1) — relies on the byte-1 assert above to fully kill `*`.
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(3)),
        CaretPos(1)
    );
    // byte 2 is a true boundary (start of 世): only é counted → CaretPos(1).
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(2)),
        CaretPos(1)
    );
}

#[test]
fn byte_to_caret_pos_plus_vs_times_at_offset_codepoint() {
    // Sharpen the `+`→`*` kill where `byte_idx > 0`, so `*` and `+` truly
    // diverge. "ab世": a=[0], b=[1], 世=[2,3,4]. Query target_byte = 4.
    //   Correct (`+`): a:0+1<=4 T; b:1+1<=4 T; 世:2+3==5<=4 F → CaretPos(2).
    //   `*` mutant:    a:0*1==0<=4 T; b:1*1==1<=4 T; 世:2*3==6<=4 F → CaretPos(2)
    //     — same here, so ALSO assert target_byte = 3 where they diverge:
    //   Correct (`+`): a T; b:1+1==2<=3 T; 世:2+3==5<=3 F → CaretPos(2).
    //   `*` mutant:    a T; b:1*1==1<=3 T; 世:2*3==6<=3 F → CaretPos(2) (same).
    // The decisive divergence is the mid-codepoint byte-1 case in the test
    // above; here we add a `-` kill: target_byte = 2.
    //   Correct (`+`): a:0+1==1<=2 T; b:1+1==2<=2 T; 世:5<=2 F → CaretPos(2).
    //   `-` mutant:    a:0-1 underflows (usize wrap, huge) <=2 F → stops at
    //     the first codepoint → CaretPos(0). So this kills `+`→`-`.
    let s = String::from("ab世");
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(2)),
        CaretPos(2)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(4)),
        CaretPos(2)
    );
}

#[test]
fn byte_to_caret_pos_clamp_to_end_for_overshoot() {
    let s = String::from("abc"); // 3 USVs / 3 bytes
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(3)),
        CaretPos(3)
    );
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(4)),
        CaretPos(3)
    ); // overshoot clamps
    assert_eq!(
        openapp_text::GapBuffer::from(s.as_str()).byte_to_caret_pos(BytePos(999)),
        CaretPos(3)
    );
}

// ----------------------------------------------------------------------------
// Round-trip cross-checks through EditHistory<openapp_text::GapBuffer> so the default-method
// bodies run over the delegating wrapper too (mutants live in the trait
// default, shared by every impl).
// ----------------------------------------------------------------------------

#[test]
fn conversion_roundtrip_through_edit_history() {
    let h: EditHistory<openapp_text::GapBuffer> =
        EditHistory::new(openapp_text::GapBuffer::from("aé世X"));
    // USV starts: a@0, é@1, 世@3, X@6 ; end @7.
    for (usv, byte) in [(0usize, 0usize), (1, 1), (2, 3), (3, 6), (4, 7)] {
        assert_eq!(h.caret_pos_to_byte(CaretPos(usv)), BytePos(byte));
        assert_eq!(h.byte_to_caret_pos(BytePos(byte)), CaretPos(usv));
    }
}
