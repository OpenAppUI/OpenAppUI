//! §3.5 TextModel — grapheme boundary walker robustness.
//!
//! STAGE-2 robustness/breadth coverage. The boundary pair
//! (`prev_boundary` / `next_boundary`, ARCH §9.1, grapheme.rs):
//!
//! - Round-trip identity: `prev_boundary(next_boundary(p)) == p` for any
//!   grapheme cluster boundary `p` (ARCH §9.1 binds this).
//! - Both walkers always return char-boundary-aligned positions (never
//!   mid-codepoint).
//! - Endpoint behavior: `prev_boundary(0) == 0`, `next_boundary(len) == len`.
//! - Walking forward from 0 via `next_boundary` enumerates EXACTLY the
//!   grapheme cluster boundaries the `unicode-segmentation` oracle yields.
//! - Empty string: all boundaries collapse to 0.
//!
//! CONTRACT NOTE: both walkers require char-boundary-aligned INPUT (the
//! de-facto caller contract, see caret.rs:2026-2027 — the production
//! caret code snaps to a boundary BEFORE calling). These tests therefore
//! only feed boundary-aligned positions. The doc-vs-code drift on the
//! free-function docstring (which claims mid-cluster pos "snaps forward")
//! is documented as a separate finding in
//! `cov_s3_boundary_contract_findings.rs`.
//!
//! Tested against BOTH `String` and `EditHistory<openapp_text::GapBuffer>`.

use openapp_text::{BytePos, EditHistory, TextModel};
use proptest::prelude::*;
use unicode_segmentation::UnicodeSegmentation;

/// Boundary-edge-case unicode: ASCII, combining marks, emoji ZWJ,
/// regional-indicator pairs, CJK, mixed.
fn unicode_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[\\u0020-\\u007E]{0,40}".prop_map(String::from),
        prop::collection::vec(
            prop_oneof![
                Just("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}".to_string()),
                Just("e\u{0301}".to_string()),
                Just("\u{1F1FA}\u{1F1F8}".to_string()), // regional indicator pair
                Just("\u{4F60}\u{597D}".to_string()),
                Just("a\u{0301}b\u{0302}c".to_string()),
                Just("\u{1F600}".to_string()),
                "[a-z]{1,4}".prop_map(String::from),
            ],
            0..8,
        )
        .prop_map(|chunks| chunks.concat()),
    ]
}

/// Collect every grapheme cluster START byte offset (the boundary set),
/// EXCLUDING len, via the oracle.
fn cluster_starts(text: &str) -> Vec<usize> {
    text.grapheme_indices(true).map(|(i, _)| i).collect()
}

// =====================================================================
// Round-trip: prev_boundary(next_boundary(p)) == p at every boundary.
// =====================================================================

fn prev_of_next_identity<M, F>(seed: String, wrap: F) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let starts = cluster_starts(&seed);
    let model = wrap(seed.clone());
    // For every cluster start (a boundary), next then prev returns it,
    // PROVIDED next did not reach len (the last cluster's next is len,
    // and prev(len) is the last cluster start — still an identity at the
    // boundary `p` per the ARCH contract).
    for &p in &starts {
        let n = model.next_boundary(BytePos(p));
        let back = model.prev_boundary(n);
        prop_assert_eq!(
            back,
            BytePos(p),
            "prev_boundary(next_boundary({})) must equal {} in {:?}",
            p,
            p,
            seed
        );
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_prev_of_next_identity_string(seed in unicode_strategy()) {
        prev_of_next_identity(seed, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_prev_of_next_identity_edithistory(seed in unicode_strategy()) {
        prev_of_next_identity(seed, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Both walkers always return char-boundary-aligned positions.
// =====================================================================

fn walkers_return_aligned<M, F>(seed: String, raw: usize, wrap: F) -> Result<(), TestCaseError>
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    // Feed a boundary-aligned input position (snap toward zero).
    let mut p = raw.min(seed.len());
    while p > 0 && !seed.is_char_boundary(p) {
        p -= 1;
    }
    let model = wrap(seed.clone());
    let n = model.next_boundary(BytePos(p));
    let pv = model.prev_boundary(BytePos(p));
    prop_assert!(
        seed.is_char_boundary(n.0),
        "next_boundary returned non-boundary {} in {:?}",
        n.0,
        seed
    );
    prop_assert!(
        seed.is_char_boundary(pv.0),
        "prev_boundary returned non-boundary {} in {:?}",
        pv.0,
        seed
    );
    // Direction sanity: next >= p, prev <= p, both within [0,len].
    prop_assert!(n.0 >= p, "next must not go backward");
    prop_assert!(pv.0 <= p, "prev must not go forward");
    prop_assert!(n.0 <= seed.len());
    Ok(())
}

proptest! {
    #[test]
    fn prop_walkers_return_aligned_string(
        seed in unicode_strategy(),
        raw in 0usize..120,
    ) {
        walkers_return_aligned(seed, raw, openapp_text::GapBuffer::from)?;
    }

    #[test]
    fn prop_walkers_return_aligned_edithistory(
        seed in unicode_strategy(),
        raw in 0usize..120,
    ) {
        walkers_return_aligned(seed, raw, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)))?;
    }
}

// =====================================================================
// Forward walk from 0 enumerates exactly the oracle's cluster boundaries.
// =====================================================================

proptest! {
    #[test]
    fn prop_forward_walk_matches_oracle_string(seed in unicode_strategy()) {
        let oracle = cluster_starts(&seed); // cluster starts (excl. len)
        let model = openapp_text::GapBuffer::from(seed.clone());
        let len = seed.len();
        // The empty string has ZERO clusters, so the walked list must
        // also be empty; a non-empty string always has a cluster starting
        // at byte 0.
        let mut walked = if len == 0 { vec![] } else { vec![0usize] };
        let mut cur = 0usize;
        // Walk until we reach len.
        let mut guard = 0;
        while cur < len {
            let n = <openapp_text::GapBuffer as TextModel>::next_boundary(&model, BytePos(cur)).0;
            prop_assert!(n > cur, "next_boundary must advance (cur={}, n={})", cur, n);
            cur = n;
            if cur < len {
                walked.push(cur);
            }
            guard += 1;
            prop_assert!(guard < len + 2, "walk did not terminate");
        }
        prop_assert_eq!(
            walked, oracle,
            "forward walk must enumerate exactly the oracle's cluster starts"
        );
    }
}

// =====================================================================
// Endpoint behavior.
// =====================================================================

proptest! {
    #[test]
    fn prop_endpoints_string(seed in unicode_strategy()) {
        let model = openapp_text::GapBuffer::from(seed.clone());
        let len = seed.len();
        prop_assert_eq!(
            <openapp_text::GapBuffer as TextModel>::prev_boundary(&model, BytePos(0)),
            BytePos(0),
            "prev_boundary(0) must be 0"
        );
        prop_assert_eq!(
            <openapp_text::GapBuffer as TextModel>::next_boundary(&model, BytePos(len)),
            BytePos(len),
            "next_boundary(len) must be len"
        );
    }
}

// =====================================================================
// Empty-string edge case.
// =====================================================================

#[test]
fn empty_string_boundaries_collapse_to_zero_string() {
    let s = openapp_text::GapBuffer::new();
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(0)),
        BytePos(0)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(0)),
        BytePos(0)
    );
}

#[test]
fn empty_string_boundaries_collapse_to_zero_edithistory() {
    let m = EditHistory::new(openapp_text::GapBuffer::new());
    assert_eq!(m.next_boundary(BytePos(0)), BytePos(0));
    assert_eq!(m.prev_boundary(BytePos(0)), BytePos(0));
}

#[test]
fn emoji_zwj_family_is_single_cluster_both_impls() {
    let raw = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    let s = openapp_text::GapBuffer::from(raw);
    let len = BytePos(raw.len());
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(0)),
        len,
        "ZWJ family is one cluster: next from 0 jumps to len"
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, len),
        BytePos(0),
        "prev from len lands at 0"
    );
    let m = EditHistory::new(openapp_text::GapBuffer::from(raw));
    assert_eq!(m.next_boundary(BytePos(0)), len);
    assert_eq!(m.prev_boundary(len), BytePos(0));
}

#[test]
fn regional_indicator_pair_is_single_cluster() {
    // 🇺🇸 (U+1F1FA U+1F1F8) = one cluster, 8 bytes.
    let raw = "\u{1F1FA}\u{1F1F8}";
    let s = openapp_text::GapBuffer::from(raw);
    assert_eq!(raw.len(), 8);
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(0)),
        BytePos(8)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(8)),
        BytePos(0)
    );
}

#[test]
fn combining_mark_walked_as_one_cluster() {
    // "e" + COMBINING ACUTE (U+0301) = one cluster, 3 bytes.
    let raw = "e\u{0301}";
    let s = openapp_text::GapBuffer::from(raw);
    assert_eq!(raw.len(), 3);
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(0)),
        BytePos(3)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(3)),
        BytePos(0)
    );
}
