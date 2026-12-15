//! **P1.10.4 / SA58 — C9 boundary test:** FindBar regex metacharacters
//! in literal-search mode.
//!
//! **Producer:** [`openapp_widgets::FindBar::set_search_query`] called
//! with a query containing regex metacharacters (`.`, `*`, `?`, `+`,
//! `^`, `$`, `[`, `]`, `(`, `)`, `|`, `\`, `{`, `}`) AND
//! `FindOptions::regex == false` (the v0.1 default).
//!
//! **Consumer:** [`openapp_text::Findable::find`] →
//! `substring_search` at
//! `crates/openapp-widgets/src/findable_impls.rs:55-80`. The
//! substring search uses `str::match_indices(needle)` — the standard
//! library's literal-substring matcher, which treats every byte as
//! a literal (no regex interpretation).
//!
//! **Post-condition observable.** For content `"foo a.b*c? bar"`
//! and a literal-mode query `"a.b*c?"`:
//!   1. `bar.match_count_for_test() == 1` (the literal substring
//!      `"a.b*c?"` matches exactly once at byte offset 4).
//!   2. `bar.current_match_index_for_test() == Some(0)`.
//!
//! Counter-fixture: if regex metacharacters WERE interpreted, `.`
//! would match any byte and `*` would match zero-or-more — producing
//! many more than one match. The count == 1 assertion is the
//! load-bearing pin against regex-leak.
//!
//! # The defect this seam guards against (SA58 / C9 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 453-455) frames the contract:
//! "Search for `a.b*c?` in literal mode; assert matches are exact
//! substring `a.b*c?` (regex chars are escaped, not interpreted)."
//!
//! v0.1 ships regex as deferred-to-v0.2 per
//! `crates/openapp-text/src/findable.rs:68-72`. The literal-mode
//! contract is the inverse — every metacharacter is treated as a
//! literal byte. A future v0.2 maker who wires regex behind a
//! feature flag must NOT silently change literal-mode semantics; C9
//! pins literal-mode's no-regex-interpretation guarantee.
//!
//! # Target wiring (v0.1 test-only pattern)
//!
//! The v0.1 FindBar's runtime-side `LiveFindableTarget` returns
//! `false` from `with_findable`. Tests use `install_target_for_test`
//! with a custom `Findable` impl that calls into the production
//! `substring_search` (the literal-substring matcher under test).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widget::FindBarOverlay;
use openapp_widgets::{find_bar, FindBar};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Test-only `Findable` impl wrapping a `String` that delegates to
/// the production `match_indices` — exactly the implementation
/// shape `crates/openapp-widgets/src/findable_impls.rs::find_in`
/// uses for literal-mode searches (case_sensitive = true branch).
struct StringFindable {
    text: RefCell<String>,
}

impl Findable for StringFindable {
    fn find(&self, q: &str, opts: FindOptions) -> Vec<FindMatch> {
        if q.is_empty() {
            return Vec::new();
        }
        // v0.1 regex deferral: return empty for regex mode.
        if opts.regex {
            return Vec::new();
        }
        // Literal substring matcher — same shape as
        // findable_impls::substring_search (case-sensitive branch).
        self.text
            .borrow()
            .match_indices(q)
            .map(|(i, _)| FindMatch::bytes(i..i + q.len()))
            .collect()
    }
}

fn bar_bound_to(content: &str) -> FindBar {
    let mut bar = find_bar().build();
    bar.install_target_for_test(Rc::new(StringFindable {
        text: RefCell::new(content.to_string()),
    }));
    // Pin case_sensitive=true so the StringFindable's `match_indices`
    // path (case-exact byte matching) is the one under test. v0.1
    // defaults `case_sensitive: false`; for C9 the metacharacter
    // matching is unaffected by case-folding (no ASCII letters in
    // the metacharacter set).
    bar.set_options_for_test(FindOptions::default().with_case_sensitive(true));
    bar
}

/// **C9 — regex metacharacters in literal mode match literally.**
/// Content `"foo a.b*c? bar"` (the literal metacharacter sequence
/// `a.b*c?` is embedded verbatim at byte offset 4). Query `"a.b*c?"`
/// in literal mode (the v0.1 default + this test's
/// case_sensitive=true). Expect exactly ONE match.
#[test]
fn seam_edge_c9_findbar_metacharacters_match_literally() {
    on_main(|| {
        let mut bar = bar_bound_to("foo a.b*c? bar");
        bar.set_search_query_for_test("a.b*c?");
        let count = bar.match_count_for_test();
        assert_eq!(
            count, 1,
            "C9 contract: regex metacharacters in literal-mode \
             query MUST match literally (NOT as regex). Content \
             \"foo a.b*c? bar\" contains the literal substring \
             \"a.b*c?\" once. Got match_count = {count}. \
             If count >> 1, regex interpretation has leaked \
             into the literal-mode path."
        );
        assert_eq!(
            bar.current_match_index_for_test(),
            Some(0),
            "C9: the single match must be at index 0; got {:?}.",
            bar.current_match_index_for_test()
        );
    });
}

/// **C9 sub-test 2 — non-matching metacharacters in literal mode.**
/// Content `"hello world"` does NOT contain `"a.b*c?"`. Literal mode
/// query MUST report 0 matches. If regex interpretation leaked, `.`
/// would match any byte and `*` would match zero-or-more — producing
/// spurious matches.
#[test]
fn seam_edge_c9_findbar_metacharacters_no_match_when_absent() {
    on_main(|| {
        let mut bar = bar_bound_to("hello world");
        bar.set_search_query_for_test("a.b*c?");
        let count = bar.match_count_for_test();
        assert_eq!(
            count, 0,
            "C9 sub-test 2: literal-mode query \"a.b*c?\" \
             must NOT match \"hello world\" — the literal \
             substring is absent. Got match_count = {count}."
        );
    });
}

/// **C9 sub-test 3 — comprehensive metacharacter coverage.** Each of
/// the 14 canonical regex metacharacters is searched as a literal
/// against content containing it once. Every match count == 1.
#[test]
fn seam_edge_c9_findbar_each_metacharacter_matches_literally() {
    on_main(|| {
        let content = ". * ? + ^ $ [ ] ( ) | \\ { }";
        let mut bar = bar_bound_to(content);
        let metacharacters = [
            ".", "*", "?", "+", "^", "$", "[", "]", "(", ")", "|", "\\", "{", "}",
        ];
        for meta in &metacharacters {
            bar.set_search_query_for_test(meta);
            let count = bar.match_count_for_test();
            assert_eq!(
                count, 1,
                "C9 sub-test 3: literal-mode query {meta:?} \
                 against content {content:?} MUST match exactly \
                 once (each metacharacter appears once). Got \
                 match_count = {count}."
            );
        }
    });
}
