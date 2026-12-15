//! Deterministic fuzzy ranking for [`crate::CommandPalette`].
//!
//! # The load-bearing property — determinism across HashMap iteration order
//!
//! The scoring path MUST NOT depend on HashMap
//! iteration order. The witness lives in
//! iteration order. The witness lives in
//! `crates/openapp-widgets/tests/misc_20/command_palette_fuzzy_determinism_proptest.rs`.
//!
//! Implementation discipline:
//!
//! 1. **No `HashMap` on the scoring path.** Character-class bonuses use
//!    integer constants directly (no map lookup). Where a per-character
//!    state is needed, it's an `Option<usize>` local — never a map.
//! 2. **Stable sort.** The public [`rank_labels`] function sorts a
//!    `Vec<(Score, usize)>` via [`slice::sort_by`] with the comparator
//!    `|(s1, i1), (s2, i2)| s2.cmp(s1).then(i1.cmp(i2))` — score DESC
//!    then original-index ASC. Equal scores keep their insertion order
//!    (stable sort guarantees this).
//! 3. **Integer scores INTERNALLY.** All bonuses and penalties are
//!    `i32`; IEEE tiebreaking is structurally avoided on the scoring
//!    walk. The [`MatchScore`] surface carries the score as `f32`
//!    (widened from the exact small integer — every representable), and
//!    the widget's sort uses [`f32::total_cmp`], so the determinism
//!    contract survives the widening.
//!
//! # Scoring model — subsequence with bonuses
//!
//! For a query `q` and a candidate label `l`:
//!
//! 1. If `q` is empty, every label matches with score `0`.
//! 2. Otherwise, attempt a case-insensitive subsequence match of `q`'s
//!    chars into `l`. If any char fails to match, the candidate is
//!    excluded (returns `None`).
//! 3. Each matched character contributes a base score; bonuses apply:
//!    - **Word-start** (`+10`): preceding char is whitespace, `-`, `_`,
//!      `.`, `/`, or `:` (the canonical CamelCase / snake_case / path-
//!      separator boundaries).
//!    - **Capital-letter** (`+5`): the matched label char is uppercase
//!      AND the prior label char (if any) is lowercase — i.e., a
//!      CamelCase boundary the query matched at the boundary.
//!    - **Consecutive** (`+15`): the previous query char matched the
//!      label char immediately before this one (a run).
//!    - **Prefix** (`+20`): the matched label char is at label index 0.
//!    - **Per-match base** (`+1`): unconditional credit per matched
//!      character so an "all-matches" candidate ranks above a "partial"
//!      one even without any structural bonus.
//! 4. Penalties:
//!    - **Skipped char** (`-1` per non-matching char between matches):
//!      tighter matches outrank loose ones.
//!    - **Trailing-tail** (no penalty for `l`'s un-matched tail): a
//!      short query against a long label is acceptable.
//!
//! Keyword scoring (when the query fails to match the label but matches
//! a keyword) returns the keyword's score minus a constant `KEYWORD_PENALTY`
//! so label matches always outrank keyword-only matches — exposed via
//! [`score_with_keywords`] for custom `CommandPalette::matcher` closures.
//!
//! The 5 numeric constants chosen are documented in tests as the
//! mechanism witness — flipping any one of them would mis-rank a fixture.
//!
//! # The closure model
//!
//! The palette ranks through closures (`I: Clone + 'static`; the palette's default
//! matcher routes through [`score_label_match`] over the item's
//! `Display` text). [`rank_labels`] is the label-slice ranking the
//! determinism proptest drives; [`score_with_keywords`] preserves the
//! keyword-axis capability for custom matchers (the `examples/todo`
//! consumer uses it).

use crate::MatchScore;

/// Score type for fuzzy ranking. Integer (no `f32`/`f64`) to avoid IEEE
/// tiebreaking — this is
/// the structural defense for deterministic ordering.
pub type Score = i32;

/// Per-matched-character base score (unconditional credit).
const BASE_MATCH: Score = 1;
/// Bonus when the matched char is the label's first char.
const PREFIX_BONUS: Score = 20;
/// Bonus when the matched label char follows a word-boundary char
/// (whitespace, `-`, `_`, `.`, `/`, `:`).
const WORD_START_BONUS: Score = 10;
/// Bonus when the matched label char is uppercase + the prior label
/// char is lowercase (CamelCase boundary).
const CAMEL_CASE_BONUS: Score = 5;
/// Bonus when the previous query char matched the label char
/// immediately before this one (a consecutive run).
const CONSECUTIVE_BONUS: Score = 15;
/// Penalty for each non-matching label char between two matches.
const SKIP_PENALTY: Score = 1;
/// Subtracted from a keyword match's score so label matches always
/// outrank keyword-only matches.
const KEYWORD_PENALTY: Score = 50;

/// The scoring walk — subsequence match of `query` into `label`
/// collecting BOTH the integer score AND the matched label CHAR
/// indices (0-based `chars()` positions, ascending). Single source of
/// truth for [`score_label`] and [`score_label_match`].
fn score_walk(query: &str, label: &str) -> Option<(Score, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let query_chars: Vec<char> = query.chars().collect();
    let label_chars: Vec<char> = label.chars().collect();
    if query_chars.len() > label_chars.len() {
        return None;
    }

    let mut score: Score = 0;
    let mut qi: usize = 0;
    let mut prev_match_idx: Option<usize> = None;
    let mut matched: Vec<usize> = Vec::with_capacity(query_chars.len());

    for (li, &lch) in label_chars.iter().enumerate() {
        if qi >= query_chars.len() {
            break;
        }
        let qch = query_chars[qi];
        if char_eq_ci(qch, lch) {
            score = score.saturating_add(BASE_MATCH);
            if li == 0 {
                score = score.saturating_add(PREFIX_BONUS);
            }
            if li > 0 {
                let prev_label_char = label_chars[li - 1];
                if is_word_boundary(prev_label_char) {
                    score = score.saturating_add(WORD_START_BONUS);
                }
                if lch.is_uppercase() && prev_label_char.is_lowercase() {
                    score = score.saturating_add(CAMEL_CASE_BONUS);
                }
            }
            if let Some(prev) = prev_match_idx {
                if li == prev + 1 {
                    score = score.saturating_add(CONSECUTIVE_BONUS);
                } else {
                    // Skipped-char penalty for the gap between the
                    // previous match and this one.
                    let gap = (li - prev - 1) as Score;
                    score = score.saturating_sub(gap.saturating_mul(SKIP_PENALTY));
                }
            } else if li > 0 {
                // First query char matched but not at label[0]: apply
                // the same skip-penalty for the leading non-matched
                // prefix so a prefix match always outranks a deep one.
                let gap = li as Score;
                score = score.saturating_sub(gap.saturating_mul(SKIP_PENALTY));
            }
            prev_match_idx = Some(li);
            matched.push(li);
            qi += 1;
        }
    }

    if qi < query_chars.len() {
        // Not all query chars matched — exclude.
        return None;
    }
    Some((score, matched))
}

/// Case-insensitive ASCII-fast-path char equality. For non-ASCII chars
/// the fallback compares `to_lowercase()` iterators' first chars; this
/// is sufficient (multi-character case mappings are not handled — the
/// fuzzy-ranking determinism contract is unaffected by the casing
/// fallback's accuracy).
fn char_eq_ci(a: char, b: char) -> bool {
    if a == b {
        return true;
    }
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(&b);
    }
    a.to_lowercase().next() == b.to_lowercase().next()
}

/// `true` when `c` is a word-boundary char per the scoring rationale
/// in the module rustdoc (whitespace + the five canonical separators).
fn is_word_boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '_' | '.' | '/' | ':')
}

/// Compute the fuzzy-match score for `query` against `label`. Returns
/// `None` when the query is not a (case-insensitive) subsequence of
/// the label.
///
/// **Determinism contract.** No `HashMap` is consulted. Kept as the
/// integer-score surface; the [`MatchScore`]-returning variant is
/// [`score_label_match`].
pub fn score_label(query: &str, label: &str) -> Option<Score> {
    score_walk(query, label).map(|(s, _)| s)
}

/// The [`MatchScore`] scoring surface — the same deterministic walk as
/// [`score_label`], returning a [`MatchScore`] whose `matched_indices`
/// are the matched label CHAR positions (0-based `chars()` indices,
/// ascending — the case-insensitive walk compares per-char so indices
/// address the ORIGINAL label directly). This is what the
/// `CommandPalette` default matcher installs, and what a custom
/// `matcher` closure typically delegates to:
///
/// ```ignore
/// palette.matcher(|item: &MyCmd, query| {
///     rank::score_label_match(query, &item.title)
/// })
/// ```
pub fn score_label_match(query: &str, label: &str) -> Option<MatchScore> {
    score_walk(query, label).map(|(s, matched)| MatchScore {
        score: s as f32,
        matched_indices: matched,
    })
}

/// Best-of-label-plus-keywords [`MatchScore`] score. Scores `label` and each
/// keyword; keyword scores have `KEYWORD_PENALTY` subtracted so a label
/// match always outranks a keyword-only match. Returns `None` when
/// neither the label nor any keyword matches.
///
/// `matched_indices` are populated ONLY when the winning score is the
/// LABEL match (they index the label's chars — keyword char positions
/// would be meaningless against the rendered label, so a keyword-won
/// match reports an empty highlight set).
///
/// This is the capability the deleted `PaletteItem::keywords()` axis
/// provided, re-exposed for custom `CommandPalette::matcher` closures
/// (the `examples/todo` consumer wires it).
pub fn score_with_keywords(query: &str, label: &str, keywords: &[&str]) -> Option<MatchScore> {
    let label_match = score_label_match(query, label);
    let keyword_score: Option<Score> = keywords
        .iter()
        .filter_map(|kw| score_label(query, kw))
        .map(|s| s.saturating_sub(KEYWORD_PENALTY))
        .max();
    match (label_match, keyword_score) {
        (Some(lm), Some(ks)) => {
            if (ks as f32) > lm.score {
                Some(MatchScore {
                    score: ks as f32,
                    matched_indices: Vec::new(),
                })
            } else {
                Some(lm)
            }
        }
        (Some(lm), None) => Some(lm),
        (None, Some(ks)) => Some(MatchScore {
            score: ks as f32,
            matched_indices: Vec::new(),
        }),
        (None, None) => None,
    }
}

/// Rank `labels` by fuzzy-match score against `query`. Returns indices
/// into `labels` in `(score DESC, original_idx ASC)` order. Excluded
/// labels (no subsequence match) are omitted.
///
/// Empty query: returns `(0..labels.len()).collect()` — identity order
/// (no filtering, no sort).
///
/// **Determinism witness.** No HashMap on the
/// scoring path; stable sort with score-DESC then original-index-ASC
/// comparator. Calling `rank_labels` twice on the same input yields
/// byte-identical output.
///
/// Note: the production widget path runs an equivalent loop through
/// the installed `matcher` closure in `PaletteBody::recompute_filtered`
/// (default matcher = [`score_label_match`] over the item's `Display`
/// text); this free-function variant is the canonical surface the
/// determinism proptest at
/// `crates/openapp-widgets/tests/misc_20/command_palette_fuzzy_determinism_proptest.rs`
/// drives.
#[allow(dead_code)] // exercised by the determinism proptest (test crate)
pub fn rank_labels<S: AsRef<str>>(query: &str, labels: &[S]) -> Vec<usize> {
    if query.is_empty() {
        return (0..labels.len()).collect();
    }
    let mut scored: Vec<(Score, usize)> = Vec::with_capacity(labels.len());
    for (idx, label) in labels.iter().enumerate() {
        if let Some(s) = score_label(query, label.as_ref()) {
            scored.push((s, idx));
        }
    }
    // Stable sort: score DESC, original_idx ASC. `slice::sort_by` is
    // documented stable per Rust std — equal-key elements keep their
    // insertion order (which is original_idx ASC because we pushed in
    // iteration order above). The explicit `.then(i1.cmp(i2))` is a
    // belt-and-suspenders guard against any reordering invariant
    // slipping in the implementation.
    scored.sort_by(|(s1, i1), (s2, i2)| s2.cmp(s1).then(i1.cmp(i2)));
    scored.into_iter().map(|(_, idx)| idx).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=rank_labels empty query returns identity-order indices (0..labels.len())
    #[test]
    fn empty_query_returns_identity_order() {
        let labels = ["Add Todo", "Quit", "Clear Done"];
        let r = rank_labels("", &labels);
        assert_eq!(r, vec![0, 1, 2]);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=rank_labels with non-matching query excludes labels via score_label returning None
    #[test]
    fn non_match_excludes_item() {
        let labels = ["Add Todo"];
        let r = rank_labels("xyz", &labels);
        assert!(r.is_empty());
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=rank_labels prefix-match outranks deep-match via PREFIX_BONUS vs SKIP_PENALTY
    #[test]
    fn prefix_match_outranks_deep_match() {
        let labels = [
            "The Add Item", // "add" matches deep inside
            "Add Todo",     // "add" matches at prefix
        ];
        let r = rank_labels("add", &labels);
        // "Add Todo" (index 1) should come first.
        assert_eq!(r[0], 1);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=rank_labels consecutive-run outranks scattered via CONSECUTIVE_BONUS accumulation
    #[test]
    fn consecutive_run_outranks_scattered() {
        let labels = [
            "a___b___c", // "abc" scattered
            "abc_xyz",   // "abc" consecutive at prefix
        ];
        let r = rank_labels("abc", &labels);
        assert_eq!(r[0], 1);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=rank_labels stable order on equal scores — original_idx ASC tiebreak via sort_by comparator
    #[test]
    fn equal_scores_preserve_original_order() {
        // Two identical labels — same score; original_idx ASC wins.
        let labels = ["Quit", "Quit"];
        let r = rank_labels("quit", &labels);
        assert_eq!(r, vec![0, 1]);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=rank_labels determinism — calling rank_labels twice on same input returns byte-identical Vec<usize>
    #[test]
    fn rank_is_deterministic_across_repeated_calls() {
        let labels = ["Add Todo", "Quit", "Clear Done", "Toggle Completed Filter"];
        let a = rank_labels("c", &labels);
        let b = rank_labels("c", &labels);
        assert_eq!(a, b);
        let c = rank_labels("ct", &labels);
        let d = rank_labels("ct", &labels);
        assert_eq!(c, d);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=score_with_keywords — keyword match scored with KEYWORD_PENALTY subtraction below label score; keyword-won matches report NO matched_indices
    #[test]
    fn keyword_match_ranks_below_label_match() {
        // "exit" matches "Exit App"'s label at the prefix AND "Help
        // Menu"'s keyword. The label match must score higher.
        let label_won = score_with_keywords("exit", "Exit App", &[]).unwrap();
        let keyword_won = score_with_keywords("exit", "Help Menu", &["exit"]).unwrap();
        assert!(
            label_won.score > keyword_won.score,
            "label match ({}) must outrank keyword-only match ({}) via KEYWORD_PENALTY",
            label_won.score,
            keyword_won.score
        );
        // Keyword-won match carries NO label highlight indices.
        assert!(keyword_won.matched_indices.is_empty());
        // Label-won match carries the matched char span.
        assert_eq!(label_won.matched_indices, vec![0, 1, 2, 3]);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=score_label_match — matched_indices are the matched label CHAR positions (ascending), agreeing with score_label's integer score
    #[test]
    fn score_label_match_reports_char_indices_and_same_score() {
        // "cd" matches "Clear Done" at chars 0 ('C') and 6 ('D').
        let ms = score_label_match("cd", "Clear Done").unwrap();
        assert_eq!(ms.matched_indices, vec![0, 6]);
        let s = score_label("cd", "Clear Done").unwrap();
        assert_eq!(
            ms.score, s as f32,
            "MatchScore.score == integer score widened"
        );
    }
}
