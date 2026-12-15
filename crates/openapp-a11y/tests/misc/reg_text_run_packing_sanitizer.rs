//! Regression (a11y-airtight, family text-run-u8-packing, P0 belt-and-braces):
//! `ax_text_run_to_accesskit` is the defensive floor for the accesskit
//! `character_lengths` contract. The old code carried only a `debug_assert_eq!`
//! (stripped in release), so a producer that emitted a `character_lengths`
//! array that did not sum to `value.len()` OR whose prefix sums fell off UTF-8
//! char boundaries shipped a corrupt run — and the macOS adapter then panicked
//! `accesskit_consumer` in-process slicing `value` at a mid-char cut.
//!
//! The fix re-packs any INVALID producer array per UTF-8 scalar (each scalar is
//! `1..=4` bytes, ending on a char boundary — always a legal packing), so a
//! malformed run degrades to per-character navigation instead of crashing.
//! Valid producer packings pass through verbatim.
#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_text_run_to_accesskit;
use openapp_a11y::AxTextRun;
use proptest::prelude::*;

fn run(text: &str, character_lengths: Vec<u8>) -> AxTextRun {
    openapp_a11y::__private::with_run_direction(
        AxTextRun::new(text, character_lengths),
        Default::default(),
    )
}

/// Assert the node's `character_lengths` is a legal packing of `text`.
fn assert_node_packing_valid(node: &accesskit::Node, text: &str) {
    let lens = node.character_lengths();
    let mut sum = 0usize;
    for &l in lens {
        sum += l as usize;
        assert!(
            sum <= text.len() && text.is_char_boundary(sum),
            "node character_lengths prefix sum {sum} off a char boundary of {text:?}"
        );
    }
    assert_eq!(
        sum,
        text.len(),
        "node character_lengths must sum to value.len()"
    );
}

#[test]
fn malformed_lengths_off_a_char_boundary_are_repacked() {
    // "é" (U+00E9, 2 bytes) with a malformed [1,1] — sums to 2 but the prefix
    // sum 1 lands MID-char. The old debug_assert (sum==len) would even PASS
    // this in release; the consumer then panics slicing value[..1].
    let node = ax_text_run_to_accesskit(&run("\u{00E9}", vec![1, 1]));
    assert_eq!(
        node.character_lengths(),
        &[2u8],
        "an off-boundary array is re-packed per UTF-8 scalar (é = one 2-byte scalar)"
    );
    assert_node_packing_valid(&node, "\u{00E9}");
}

#[test]
fn malformed_lengths_wrong_sum_are_repacked() {
    // Sum (5) != byte length (2) — the classic u8-truncation corruption.
    let node = ax_text_run_to_accesskit(&run("ab", vec![5]));
    assert_node_packing_valid(&node, "ab");
    assert_eq!(
        node.character_lengths(),
        &[1u8, 1],
        "re-packed to per-scalar [1,1]"
    );
}

#[test]
fn valid_producer_packing_passes_through_verbatim() {
    // A legal grapheme packing (é as one 2-byte character) is preserved.
    let node = ax_text_run_to_accesskit(&run("a\u{00E9}b", vec![1, 2, 1]));
    assert_eq!(
        node.character_lengths(),
        &[1u8, 2, 1],
        "a valid producer packing is forwarded unchanged"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Totality: for ANY text and ANY `character_lengths` (valid or garbage),
    /// the emitted node always carries a legal packing of `value` — never a
    /// mid-char prefix sum, always summing to `value.len()`.
    #[test]
    fn translator_always_emits_a_legal_packing(
        text in ".{0,12}",
        lens in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let node = ax_text_run_to_accesskit(&run(&text, lens));
        let node_lens = node.character_lengths();
        let mut sum = 0usize;
        for &l in node_lens {
            sum += l as usize;
            prop_assert!(sum <= text.len() && text.is_char_boundary(sum));
        }
        prop_assert_eq!(sum, text.len());
    }
}

#[test]
fn semantic_description_preserves_the_original_selectable_value_and_clears_on_resolution() {
    let mut source = run("?", vec![1]);
    assert!(ax_text_run_to_accesskit(&source).description().is_none());
    for reason in ["Reference has no physical page", "Page context unavailable"] {
        source.description = Some(reason.into());
        let node = ax_text_run_to_accesskit(&source);
        assert_eq!(node.description(), Some(reason));
        assert_eq!(node.value(), Some("?"));
        assert_eq!(node.character_lengths(), &[1]);
    }
    source.description = None;
    source.text = "12".into();
    source.character_lengths = vec![2];
    let resolved = ax_text_run_to_accesskit(&source);
    assert!(resolved.description().is_none());
    assert_eq!(resolved.value(), Some("12"));
    assert_eq!(resolved.character_lengths(), &[2]);
}
