//! **P1.10.4 / SA58 — C8 boundary test:** FindBar empty find-text.
//!
//! **Producer:** [`openapp_widgets::FindBar::set_search_query`] /
//! `FindBarOverlay::set_search_query` called with an empty string
//! against a bar with a bound target Findable.
//!
//! **Consumer:** the bar's `recompute_matches` body at
//! `crates/openapp-widgets/src/find_bar.rs:432-461`. The
//! `query.is_empty()` early-return arm at lines 435-439 sets
//! `matches = vec![]` + `current_index = None` + returns BEFORE
//! invoking `Findable::find`.
//!
//! **Post-condition observable.** With an empty query:
//!   1. `bar.match_count_for_test() == 0`.
//!   2. `bar.current_match_index_for_test() == None`.
//!   3. `bar.match_counter_label()` returns `""` (empty string) — the
//!      distinct "empty-query-no-display" shape, vs the compact "0/0"
//!      counter (`\u{2068}0\u{2069}/\u{2068}0\u{2069}`, phase6.7
//!      11c5d9a61) for a non-empty query with no matches.
//!
//! # The defect this seam guards against (SA58 / C8 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 449-452) frames the contract:
//! "With an empty find query, assert the find result is 'no matches'
//! (no-op rather than error). Asserts the contract; the ambiguity
//! (no-op vs error) is staff-locked to no-op."
//!
//! The "no-op rather than error" distinction is load-bearing: a
//! refactor that emitted a `FindError::EmptyQuery` variant from
//! `Findable::find` would FAIL this test (the public `find()`
//! returns `Vec<Range<usize>>`, not `Result<_, _>`) and would also
//! propagate to the FindBar match-counter UI as a confused error
//! message rather than the documented "empty find-text = no display"
//! shape.
//!
//! # Target wiring (v0.1 test-only pattern)
//!
//! The v0.1 FindBar's runtime-side `LiveFindableTarget` returns
//! `false` from `with_findable` (the FindBarOverlay trait surface
//! is arena-free; v0.2 ships an arena-aware variant). Tests drive
//! the find/recompute pipeline by installing a target Findable
//! directly via `install_target_for_test`. See
//! `crates/openapp-widgets/tests/find_bar_navigation_wraps.rs` for
//! the canonical pattern.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widget::FindBarOverlay;
use openapp_widgets::{find_bar, FindBar};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A test-only `Findable` impl wrapping a `String`. Mirrors the
/// pattern in `crates/openapp-widgets/src/find_bar.rs::tests::*`
/// (the canonical inline test pattern used by §8.3 #17 wraparound
/// + AC #39 regex-deferral tests).
struct StringFindable {
    text: RefCell<String>,
}

impl Findable for StringFindable {
    fn find(&self, q: &str, _opts: FindOptions) -> Vec<FindMatch> {
        if q.is_empty() {
            return Vec::new();
        }
        self.text
            .borrow()
            .match_indices(q)
            .map(|(i, _)| FindMatch::bytes(i..i + q.len()))
            .collect()
    }
}

fn bar_bound_to(content: &str) -> FindBar {
    // p5i18n-15: `match_counter_label()` resolves "No matches" through `tr!`;
    // install an en-US translator over this crate's i18n catalog so it resolves
    // to its English source string.
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let mut bar = find_bar().build();
    bar.install_target_for_test(Rc::new(StringFindable {
        text: RefCell::new(content.to_string()),
    }));
    bar
}

/// **C8 — empty find-text is a no-op, not an error.** Set the search
/// query to `""`; assert the bar's match state reflects "no matches
/// surfaced" (match_count = 0 + index = None + label is empty
/// string, distinct from "No matches").
#[test]
fn seam_edge_c8_findbar_empty_query_no_matches_no_error() {
    on_main(|| {
        let mut bar = bar_bound_to("hello world");
        bar.set_search_query_for_test("");
        // (1) match_count == 0.
        assert_eq!(
            bar.match_count_for_test(),
            0,
            "C8 contract: empty query MUST produce 0 matches \
             (no-op rather than error); got match_count = {}.",
            bar.match_count_for_test()
        );
        // (2) current_index == None.
        assert_eq!(
            bar.current_match_index_for_test(),
            None,
            "C8 contract: empty query MUST produce None current \
             index; got {:?}.",
            bar.current_match_index_for_test()
        );
        // (3) match_counter_label == "" (distinct from "No matches").
        let label = bar.match_counter_label();
        assert_eq!(
            label, "",
            "C8 contract: empty query MUST produce empty label \
             (distinct from \"No matches\" for non-empty query \
             with no results). Got {label:?}."
        );
    });
}

/// **C8 sub-test 2 — empty-query label differs from no-matches-found
/// label.** Set a non-empty query that has no matches in the
/// content; assert the label is the compact "0/0" counter (NOT the
/// empty string) — phase6.7 11c5d9a61 replaced the "No matches" string.
#[test]
fn seam_edge_c8_findbar_no_match_label_differs_from_empty_query_label() {
    on_main(|| {
        let mut bar = bar_bound_to("hello world");
        bar.set_search_query_for_test("xyz_no_match_here");
        assert_eq!(bar.match_count_for_test(), 0);
        let label = bar.match_counter_label();
        // phase6.7 (11c5d9a61): the wide "No matches" string was replaced by
        // the compact "0/0" counter (routed through the same
        // `find-bar-match-counter` Fluent key). Derive the expected label
        // through that key (resolves to "\u{2068}0\u{2069}/\u{2068}0\u{2069}"
        // under en-US). The empty-query label remains "" — so the two shapes
        // are still distinct: "" vs "\u{2068}0\u{2069}/\u{2068}0\u{2069}".
        let expected_zero =
            openapp_i18n::tr!("find-bar-match-counter", current = 0u64, total = 0u64).into_owned();
        assert_eq!(
            label, expected_zero,
            "C8 sub-test 2: non-empty query with zero matches \
             MUST surface the compact \"0/0\" counter label (distinct from \
             empty-query's empty-string label). Got {label:?}."
        );
    });
}
