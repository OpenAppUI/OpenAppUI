//! **phase6.4-airtight [FINDBAR-REGEX] — bug #2 (P0, data loss).**
//!
//! # The defect (band-aid-immune, behavioral, through the PRODUCTION path)
//!
//! A FindBar regex `Replace All` with a ZERO-WIDTH-match pattern (`x*`, `.*`,
//! `o?`, `\b`, `^`, `(?:)`, …) inserts the replacement at EVERY inter-character
//! position, rewriting the buffer. Verified repro at HEAD:
//!
//! ```text
//! find("x*", regex) over "hello"  →  [0..0, 1..1, 2..2, 3..3, 4..4, 5..5]
//! replace_all("x*", "-")          →  count 6, buffer becomes "-h-e-l-l-o-"
//! ```
//!
//! Root cause: `find_in`'s regex arm (`findable_impls.rs`) collects
//! `re.find_iter(...).map(|m| m.range())` with NO zero-width filter.
//! `regex-lite`'s PikeVM correctly force-advances over empty matches (so it
//! does NOT hang — it is linear-time, there is no ReDoS), but it emits a
//! zero-width match at ~every boundary. `FindBar::replace_all`
//! (`find_bar.rs`) then treats each zero-width range as an INSERTION.
//!
//! Fix (root, `findable_impls.rs`): `.filter(|r| !r.is_empty())` on the regex
//! arm of `find_in`. Defense-in-depth (`find_bar.rs`): skip empty ranges in
//! the replace loop. The empty-QUERY guard, the literal path, and the C9
//! `StringFindable` double are untouched.
//!
//! # Observable (band-aid-immune)
//!
//! Every assertion is on a REAL observable through the production path:
//!   * the FindBar `replace_all` return count (insertions performed);
//!   * the buffer content read back through `Findable::find` (the production
//!     `find_in` engine reading the live model) — NOT a source string, NOT a
//!     trace proxy. After a no-op replace the original literal must still be
//!     findable; the replacement char must NOT appear.
//!
//! # AP#18 revert-replay
//!
//! Restoring the pre-fix `.map(|m| m.range()).collect()` (dropping the filter)
//! re-RED's `regex_replace_all_zero_width_pattern_is_a_no_op`: the 6
//! zero-width ranges return, `replace_all` reports 6 insertions, and the
//! buffer corrupts to "-h-e-l-l-o-" (the original literal no longer findable).
//!
//! DO NOT delete, #[ignore], or weaken this test.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_text::{EditHistory, FindMatch, FindOptions, Findable};
use openapp_widgets::{find_bar, text, text_field, TextField};
use proptest::prelude::*;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ──────────────────────────────────────────────────────────────────────────
// Helpers
// ──────────────────────────────────────────────────────────────────────────

fn regex_opts() -> FindOptions {
    FindOptions::default().with_regex(true)
}

fn literal_opts() -> FindOptions {
    FindOptions::default().with_regex(false)
}

/// Build a real `TextField<EditHistory<openapp_text::GapBuffer>>`, wrap in `Rc` so the FindBar
/// and the test share the SAME widget instance — replace_all mutates it
/// through interior mutability and the test reads the result back through the
/// same `Rc` via `Findable::find` (the production `find_in` engine).
fn text_field_target(content: &str) -> Rc<TextField<EditHistory<openapp_text::GapBuffer>>> {
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    Rc::new(text_field(model).build())
}

// ──────────────────────────────────────────────────────────────────────────
// THE WITNESS — zero-width regex Replace All is a no-op (no data loss)
// ──────────────────────────────────────────────────────────────────────────

/// RED at HEAD: `replace_all("x*","-")` over "hello" reports 6 insertions and
/// rewrites the buffer to "-h-e-l-l-o-". GREEN after the `find_in` zero-width
/// filter: the regex matches only empty ranges, which are dropped → 0 matches
/// → `replace_all` is a no-op → "hello" is left byte-for-byte intact.
#[test]
fn regex_replace_all_zero_width_pattern_is_a_no_op() {
    on_main(|| {
        let target = text_field_target("hello");
        let mut bar = find_bar().build();
        bar.install_target_for_test(target.clone());
        bar.set_options_for_test(regex_opts());

        let count = bar.replace_all_for_test("x*", "-");
        assert_eq!(
            count, 0,
            "FINDBAR-REGEX WITNESS (P0 data loss): a zero-width regex pattern \
             `x*` matches only EMPTY ranges, so Replace All must perform ZERO \
             replacements (no insertions). Got count={count} — each zero-width \
             range was treated as an insertion (pre-fix corruption)."
        );

        // Buffer must be byte-for-byte "hello" — observed through the
        // production find engine, not a source string.
        let intact = Findable::find(&*target, "hello", literal_opts());
        assert_eq!(
            intact,
            vec![FindMatch::bytes(0..5)],
            "FINDBAR-REGEX WITNESS: after a no-op replace the buffer must still \
             be exactly \"hello\" (literal find returns [0..5]); got {intact:?} \
             — a non-[0..5] result means the buffer was rewritten."
        );
        let dashes = Findable::find(&*target, "-", literal_opts());
        assert!(
            dashes.is_empty(),
            "FINDBAR-REGEX WITNESS: the replacement char `-` must NOT appear in \
             the buffer after a no-op replace; got {dashes:?} insertions — the \
             zero-width ranges were inserted (pre-fix: \"-h-e-l-l-o-\")."
        );
    });
}

/// COUNTER-ARM: a band-aid that disabled ALL regex replace (e.g. early-return
/// from the regex arm) would also green the witness above. This arm proves a
/// REAL regex replace still works.
#[test]
fn regex_replace_all_nonempty_pattern_still_replaces() {
    on_main(|| {
        let target = text_field_target("hello");
        let mut bar = find_bar().build();
        bar.install_target_for_test(target.clone());
        bar.set_options_for_test(regex_opts());

        // `l` is a (trivial) regex with two NON-empty matches.
        let count = bar.replace_all_for_test("l", "L");
        assert_eq!(
            count, 2,
            "COUNTER-ARM: a real (non-empty) regex `l` must replace both `l`s; \
             got count={count}. A band-aid that disabled all regex replace \
             would wrongly report 0 here."
        );
        // Buffer is now "heLLo": original literal "hello" gone, "heLLo" present.
        let new_hit = Findable::find(&*target, "heLLo", literal_opts());
        assert_eq!(
            new_hit,
            vec![FindMatch::bytes(0..5)],
            "COUNTER-ARM: the buffer must read \"heLLo\" after replacing both \
             `l`→`L`; got literal-find {new_hit:?}."
        );
    });
}

/// COUNTER-ARM 2: a real non-empty regex FIND must still return the right
/// range. `a.c` over "abc" matches the whole 0..3 span exactly once. Proves
/// the zero-width filter did not break ordinary regex matching.
#[test]
fn regex_nonempty_find_still_matches() {
    on_main(|| {
        let target = text("abc");
        let hits = Findable::find(&target, "a.c", regex_opts());
        assert_eq!(
            hits,
            vec![FindMatch::bytes(0..3)],
            "COUNTER-ARM 2: regex `a.c` must still match `abc` once at 0..3; \
             got {hits:?} (the zero-width filter must drop only EMPTY ranges)."
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// EDGE arms — empty-match patterns through find_in directly (via Text::find)
// ──────────────────────────────────────────────────────────────────────────

/// Every canonical empty-match pattern must yield ONLY non-empty ranges
/// through the production engine: zero ranges for the purely-empty patterns,
/// and only the single NON-empty whole-string match for `.*`.
#[test]
fn empty_match_patterns_yield_only_nonempty_ranges() {
    on_main(|| {
        let hay = text("hello");

        // Purely-empty-matching patterns → ZERO ranges after the filter.
        for q in ["a*", r"\b", "^", "$", "(?:)", "a?"] {
            let hits = Findable::find(&hay, q, regex_opts());
            assert!(
                hits.is_empty(),
                "EDGE: empty-match pattern {q:?} over \"hello\" must return \
                 ZERO ranges after the zero-width filter; got {hits:?}."
            );
            // Cross-check: NO returned range is empty (redundant with the
            // is_empty() above for these, but pins the invariant by shape).
            assert!(
                hits.iter()
                    .all(|r| r.byte_range().is_some_and(|br| br.start != br.end)),
                "EDGE: pattern {q:?} returned a zero-width range {hits:?}."
            );
        }

        // `.*` matches the whole non-empty string greedily → exactly one
        // NON-empty range [0..5]; the trailing empty match must be filtered.
        let star = Findable::find(&hay, ".*", regex_opts());
        assert_eq!(
            star,
            vec![FindMatch::bytes(0..5)],
            "EDGE: `.*` over \"hello\" must return the single non-empty match \
             [0..5] (the trailing zero-width match is filtered); got {star:?}."
        );
    });
}

/// EDGE: an ANCHORED non-empty match `^a` over "aa" → exactly one match 0..1
/// (the anchor restricts to the start; the match is non-empty so it survives).
#[test]
fn anchored_nonempty_match_survives_filter() {
    on_main(|| {
        let hay = text("aa");
        let hits = Findable::find(&hay, "^a", regex_opts());
        assert_eq!(
            hits,
            vec![FindMatch::bytes(0..1)],
            "EDGE: anchored `^a` over \"aa\" must match 0..1 exactly once; \
             got {hits:?}."
        );
    });
}

/// EDGE: a zero-width pattern over an EMPTY haystack returns zero ranges (the
/// pre-fix bug would emit a single 0..0 insertion point).
#[test]
fn zero_width_over_empty_haystack_is_empty() {
    on_main(|| {
        let hay = text("");
        for q in ["a*", "(?:)", "^", "$", r"\b"] {
            let hits = Findable::find(&hay, q, regex_opts());
            assert!(
                hits.is_empty(),
                "EDGE: zero-width pattern {q:?} over the empty haystack must \
                 return ZERO ranges; got {hits:?}."
            );
        }
    });
}

// ──────────────────────────────────────────────────────────────────────────
// PROPTESTS — totality / well-formedness / no-op invariants
// ──────────────────────────────────────────────────────────────────────────

const CASES: u32 = 256;

/// A grab-bag of haystacks incl. multi-byte UTF-8, so the UTF-8-boundary
/// invariant is genuinely exercised.
fn haystack_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[a-z ]{0,40}".prop_map(|s| s),
        Just("héllo wörld — café ☃ 日本語".to_string()),
        Just(String::new()),
    ]
}

/// Arbitrary query strings, including pathological regex inputs: trailing
/// backslash, unbalanced groups, oversized counted reps that hit the NFA size
/// limit, and empty-matchable patterns.
fn query_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[a-z.*?+^$()\\\\|{} ]{0,16}".prop_map(|s| s),
        Just(r"\".to_string()),
        Just("a(".to_string()),
        Just("(a".to_string()),
        Just("a{5}{5}{5}{5}{5}{5}".to_string()),
        Just(".*".to_string()),
        Just("a*".to_string()),
        Just(r"\b".to_string()),
        Just("(?:)".to_string()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    /// find_in result well-formedness: any haystack + any regex query →
    /// every Range has start <= end <= len, both endpoints on UTF-8 char
    /// boundaries, ranges are non-overlapping + ascending (terminates: the
    /// returned Vec is finite, so there is no zero-progress loop). Also pins
    /// the FIX: every returned range is NON-empty (start < end).
    #[test]
    fn find_in_regex_result_is_well_formed(
        hay in haystack_strategy(),
        q in query_strategy(),
    ) {
        let (hits, len) = on_main({
            let hay = hay.clone();
            let q = q.clone();
            move || {
                let w = text(hay.as_str());
                (Findable::find(&w, &q, regex_opts()), hay.len())
            }
        });
        let mut prev_end = 0usize;
        for m in &hits {
            // findable-v2: text find() mints byte-range anchors; recover the
            // range at this consumer's boundary.
            let r = m.byte_range().expect("text find yields byte-range anchors");
            prop_assert!(r.start <= r.end, "range {r:?} has start > end");
            prop_assert!(r.end <= len, "range {r:?} exceeds haystack len {len}");
            prop_assert!(
                r.start < r.end,
                "range {r:?} is zero-width — the find_in filter must drop \
                 empty matches (q={q:?} hay len={len})"
            );
            prop_assert!(
                hay.is_char_boundary(r.start),
                "range {r:?} start is not on a UTF-8 char boundary"
            );
            prop_assert!(
                hay.is_char_boundary(r.end),
                "range {r:?} end is not on a UTF-8 char boundary"
            );
            prop_assert!(
                r.start >= prev_end,
                "ranges not non-overlapping/ascending: {r:?} after end {prev_end}"
            );
            prev_end = r.end;
        }
    }

    /// find_in never panics for ANY pattern (trailing backslash, unbalanced
    /// groups, oversized counted reps that trip the NFA size limit,
    /// empty-matchable): it returns a Vec (Err compile → empty), never unwinds.
    #[test]
    fn find_in_regex_never_panics(
        hay in haystack_strategy(),
        q in query_strategy(),
    ) {
        let n = on_main({
            let hay = hay.clone();
            let q = q.clone();
            move || Findable::find(&text(hay.as_str()), &q, regex_opts()).len()
        });
        // Reaching here without an unwind is the assertion; a sanity bound.
        prop_assert!(n <= hay.len() + 1);
    }

    /// Replace-all no-op invariant: any regex that matches ONLY the empty
    /// string (so find_in returns zero non-empty ranges) → replace_all leaves
    /// the content byte-identical. Drives the FULL FindBar replace_all path
    /// over a real TextField and reads the buffer back through Findable::find.
    #[test]
    fn empty_only_regex_replace_all_is_byte_identical(
        body in "[a-z]{0,12}",
        // Patterns that match only the empty string.
        q in prop_oneof![
            Just("a*"), Just("z*"), Just("(?:)"), Just("^"), Just("$"),
            Just(r"\b"), Just("q?"),
        ],
    ) {
        // Use a body with no `a`/`z`/`q` chars so e.g. `a*`/`q?` truly only
        // match empty. Restrict via a transform: drop those letters.
        let body: String = body.chars().filter(|c| !matches!(c, 'a' | 'z' | 'q')).collect();
        let count = on_main({
            let body = body.clone();
            let q = q.to_string();
            move || {
                let target = text_field_target(&body);
                let mut bar = find_bar().build();
                bar.install_target_for_test(target.clone());
                bar.set_options_for_test(regex_opts());
                // Replacement is the non-alphabetic `~`: it cannot occur in
                // the `[a-z]` body, and case-insensitive find can't false-match
                // it against a letter.
                let count = bar.replace_all_for_test(&q, "~");
                let cs = FindOptions::default().with_case_sensitive(true);
                // Read back: the body must be intact (no `~` inserted) and the
                // original literal still findable when non-empty.
                let xs = Findable::find(&*target, "~", cs);
                prop_assert!(
                    xs.is_empty(),
                    "empty-only regex {q:?} inserted `~` into {body:?}: {xs:?}"
                );
                if !body.is_empty() {
                    let whole = Findable::find(&*target, &body, cs);
                    prop_assert_eq!(
                        whole, vec![FindMatch::bytes(0..body.len())],
                        "body {:?} was corrupted by empty-only regex {}", body, q
                    );
                }
                Ok(count)
            }
        })?;
        prop_assert_eq!(
            count, 0,
            "empty-only regex {} over {:?} must perform ZERO replacements", q, body
        );
    }
}
