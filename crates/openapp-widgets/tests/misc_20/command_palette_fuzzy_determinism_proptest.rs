//! PLAN §8.5 test #24 — `CommandPalette` fuzzy-match scoring is
//! deterministic across (query, labels) pairs.
//!
//! Per `docs/PLAN.md:1410` + the P4.11 card §"Binding contract" #4 +
//! the rank-module rustdoc at
//! `crates/openapp-widgets/src/command_palette/rank.rs`: the scoring
//! path MUST NOT depend on `HashMap` iteration order. The witness in
//! this file:
//!
//! 1. Generates `(query, labels)` pairs via [`proptest`].
//! 2. Calls [`rank::rank_labels`] twice on the same input and asserts
//!    the returned `Vec<usize>` is byte-identical.
//! 3. Asserts that a Vec of identical labels returns indices in
//!    original order (stable-sort tiebreak via `original_idx ASC`).
//! 4. Asserts [`rank::score_label_match`]'s §30 `MatchScore` agrees
//!    with the integer [`rank::score_label`] score AND is itself
//!    deterministic (the widened `f32` + `matched_indices` carry no
//!    iteration-order dependence).
//!
//! **Mutation target.** Flip the `score_walk` body to consult a
//! `HashMap<char, i32>` (e.g. for the word-boundary lookup) and shuffle
//! it via thread-local seed; the proptest will surface the iteration-
//! order leak as a non-deterministic `Vec<usize>` between calls.
//!
//! **HashMap leak isolation.** This file does NOT import `HashMap` at
//! all — the import would be a regression signal. If a future refactor
//! adds `use std::collections::HashMap;` here, the rank-path tests must
//! re-audit the determinism contract.
//!
//! §30 reconciliation (2026-07-07): the trait-based `rank::rank<I:
//! PaletteItem>` this file drove was deleted with the `PaletteItem`
//! trait; [`rank::rank_labels`] is the label-slice replacement (the
//! same walk, sort, and tiebreak).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use openapp_widgets::command_palette::rank;
use proptest::prelude::*;

proptest! {
    // SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=rank::rank_labels deterministic — calling rank_labels twice on identical (query, labels) yields byte-identical Vec<usize> for any (query: String, labels: Vec<String>) pair per PLAN §8.5 #24
    #[test]
    fn rank_is_deterministic_for_arbitrary_inputs(
        query in "[a-zA-Z0-9 _.-]{0,8}",
        labels in proptest::collection::vec("[a-zA-Z0-9 _.-]{0,20}", 0..16),
    ) {
        common::on_main(move || {
            let a = rank::rank_labels(&query, &labels);
            let b = rank::rank_labels(&query, &labels);
            assert_eq!(a, b, "rank::rank_labels must be deterministic across repeated calls; query={query:?}");
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=rank::rank_labels stable tiebreak — identical-score labels return original-index ASC order via slice::sort_by stable + comparator (score DESC, idx ASC)
    #[test]
    fn rank_stable_tiebreak_on_equal_scores(
        query in "[a-z]{1,4}",
        count in 2_usize..8,
    ) {
        common::on_main(move || {
            // Construct `count` identical labels — every label that
            // matches `query` scores identically.
            let label = format!("xx{query}xx");
            let labels: Vec<String> = (0..count).map(|_| label.clone()).collect();
            let r = rank::rank_labels(&query, &labels);
            // If any results: the order is original-index ASC.
            for window in r.windows(2) {
                assert!(window[0] < window[1], "stable tiebreak violation: indices {window:?}");
            }
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=rank::score_label_match §30 MatchScore — score equals the integer score_label widened to f32; matched_indices deterministic + strictly ascending valid char positions
    #[test]
    fn match_score_agrees_with_integer_score_and_is_deterministic(
        query in "[a-zA-Z0-9 _.-]{0,8}",
        label in "[a-zA-Z0-9 _.-]{0,20}",
    ) {
        common::on_main(move || {
            let a = rank::score_label_match(&query, &label);
            let b = rank::score_label_match(&query, &label);
            assert_eq!(a, b, "score_label_match must be deterministic; query={query:?} label={label:?}");
            let int_score = rank::score_label(&query, &label);
            match (a, int_score) {
                (Some(ms), Some(s)) => {
                    assert_eq!(ms.score, s as f32, "MatchScore.score == integer score widened");
                    let char_count = label.chars().count();
                    for w in ms.matched_indices.windows(2) {
                        assert!(w[0] < w[1], "matched_indices strictly ascending: {:?}", ms.matched_indices);
                    }
                    for &ci in &ms.matched_indices {
                        assert!(ci < char_count, "matched index {ci} within label char count {char_count}");
                    }
                    if !query.is_empty() {
                        assert_eq!(
                            ms.matched_indices.len(),
                            query.chars().count(),
                            "one matched label char per query char"
                        );
                    }
                }
                (None, None) => {}
                (a, b) => panic!("score_label_match ({a:?}) and score_label ({b:?}) must agree on match/no-match"),
            }
        });
    }
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=rank::rank_labels empty-query returns identity (0..labels.len()).collect — the no-filter no-sort fast path
#[test]
fn rank_empty_query_returns_identity_indices() {
    common::on_main(|| {
        let labels = vec!["Alpha".to_string(), "Beta".to_string(), "Gamma".to_string()];
        let r = rank::rank_labels("", &labels);
        assert_eq!(r, vec![0, 1, 2]);
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=rank::rank_labels with no matching labels returns empty Vec via score_label returning None for every label
#[test]
fn rank_excludes_non_matching_items() {
    common::on_main(|| {
        let labels = vec!["Alpha".to_string(), "Beta".to_string()];
        let r = rank::rank_labels("zzz", &labels);
        assert!(r.is_empty());
    });
}
