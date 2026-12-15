//! **P1.10.4 / SA58 — C10 boundary test:** FindBar find-text longer
//! than viewport.
//!
//! **Producer:** [`openapp_widgets::FindBar::set_search_query`] called
//! with a 10000-character query string.
//!
//! **Consumer:** the bar's `recompute_matches` body at
//! `crates/openapp-widgets/src/find_bar.rs:432-461` →
//! `Findable::find` → `substring_search`. All paths must complete
//! without panic AND in bounded time AND without unbounded memory
//! allocation.
//!
//! **Post-condition observable.**
//!   1. No panic.
//!   2. `bar.match_count_for_test()` returns a finite, bounded
//!      number.
//!   3. The bar's `match_counter_label()` reflects the match outcome
//!      (the compact "0/0" counter for a query longer than the content;
//!      "1/1" when content matches the long query verbatim). phase6.7
//!      (11c5d9a61) replaced the wide "No matches" / " of " strings with
//!      the compact slash counter.
//!
//! # The defect this seam guards against (SA58 / C10 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 456-459) frames the contract:
//! "A find-text string of 10000 characters; assert UI degrades
//! gracefully (truncates display, scrolls, or wraps — current
//! contract is truncate-with-ellipsis at viewport width)."
//!
//! v0.1's FindBar paints the query string into a 360x32 anchored
//! pill (per ARCH §3.8). A 10000-character query overflows the
//! pill's pixel width; the paint body's `display_query` branch at
//! `find_bar.rs:718-724` clips by visible character count. The
//! MODEL state (`bar.query`) holds the full string regardless of
//! display truncation. C10 pins the model/display separation.
//!
//! # Target wiring (v0.1 test-only pattern)
//!
//! Same target-injection pattern as C8 / C9 — the v0.1 FindBar's
//! `LiveFindableTarget::with_findable` returns false; tests use
//! `install_target_for_test`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widget::FindBarOverlay;
use openapp_widgets::{find_bar, FindBar};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

struct StringFindable {
    text: RefCell<String>,
}

impl Findable for StringFindable {
    fn find(&self, q: &str, opts: FindOptions) -> Vec<FindMatch> {
        if q.is_empty() || opts.regex {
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
    // p5i18n-15: `match_counter_label()` resolves "No matches" / "N of M" through
    // `tr!`; install an en-US translator over this crate's i18n catalog.
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let mut bar = find_bar().build();
    bar.install_target_for_test(Rc::new(StringFindable {
        text: RefCell::new(content.to_string()),
    }));
    bar.set_options_for_test(FindOptions::default().with_case_sensitive(true));
    bar
}

/// **C10 — 10000-character query completes without panic + 0 matches
/// against shorter content.** A query longer than the content cannot
/// match (substring_search requires `query.len() <= content.len()`).
#[test]
fn seam_edge_c10_findbar_10000_char_query_no_panic_zero_matches() {
    on_main(|| {
        let mut bar = bar_bound_to("hello world");

        // Build a 10000-character query (canonical "much longer
        // than viewport" payload).
        let long_query: String = "a".repeat(10000);
        assert_eq!(long_query.len(), 10000);

        bar.set_search_query_for_test(&long_query);
        let count = bar.match_count_for_test();
        assert_eq!(
            count, 0,
            "C10: a 10000-char query against 11-char content must \
             yield 0 matches (query longer than content). Got \
             match_count = {count}."
        );
    });
}

/// **C10 sub-test 2 — 10000-character query model state round-trip
/// via label observable.** The bar's MODEL state holds the full
/// 10000-character query verbatim; the no-match path produces "No
/// matches" label (the query was ACCEPTED into the model; no
/// silent-drop).
#[test]
fn seam_edge_c10_findbar_long_query_round_trips_via_label_check() {
    on_main(|| {
        let mut bar = bar_bound_to("hello world");
        let long_query: String = "z".repeat(10000);
        bar.set_search_query_for_test(&long_query);

        // The real no-silent-drop observable: the MODEL holds the full
        // 10000-char query verbatim (display truncation is a paint-only
        // concern — the query state is not clipped). Strengthens the
        // round-trip proof beyond the label check.
        assert_eq!(
            bar.query_for_test().chars().count(),
            10000,
            "C10 sub-test 2: the 10000-char query MUST round-trip into the \
             bar's model verbatim (no silent truncation). Got \
             {} chars.",
            bar.query_for_test().chars().count()
        );

        let label = bar.match_counter_label();
        // phase6.7 (11c5d9a61): the compact "0/0" counter replaced the wide
        // "No matches" string (routed through the same `find-bar-match-counter`
        // Fluent key). Derive the expected label through that key (resolves to
        // "\u{2068}0\u{2069}/\u{2068}0\u{2069}" under en-US) so bidi isolates +
        // future locale changes track automatically.
        let expected_zero =
            openapp_i18n::tr!("find-bar-match-counter", current = 0u64, total = 0u64).into_owned();
        assert_eq!(
            label, expected_zero,
            "C10 sub-test 2: 10000-char query with zero matches \
             MUST surface the compact \"0/0\" counter label (the query was \
             accepted into the model state; no panic, no silent-drop). \
             Got label = {label:?}."
        );
    });
}

/// **C10 sub-test 3 — 10000-character query against matching content
/// produces correct match count.** Build content = `long_query` so
/// the full content is one match. Pins the O(N) substring algorithm's
/// correctness under long-query inputs.
#[test]
fn seam_edge_c10_findbar_long_query_matches_when_content_matches() {
    on_main(|| {
        let content: String = "x".repeat(10000);
        let mut bar = bar_bound_to(&content);
        let query: String = "x".repeat(10000);
        bar.set_search_query_for_test(&query);
        let count = bar.match_count_for_test();
        assert_eq!(
            count, 1,
            "C10 sub-test 3: 10000-char query against 10000-char \
             matching content MUST produce exactly 1 match. Got \
             match_count = {count}."
        );
        let label = bar.match_counter_label();
        // phase6.7 (11c5d9a61): the `find-bar-match-counter` Fluent message is now
        // the compact `{ $current }/{ $total }` (the " of " separator is GONE). It
        // keeps fluent's FSI (U+2068) / PDI (U+2069) placeable isolation ON, so each
        // interpolated number is wrapped: the en-US counter is
        // `\u{2068}1\u{2069}/\u{2068}1\u{2069}`, not the bare "1/1". The marks are
        // zero-width formatting chars. Derive it through the SAME key (not a
        // hardcoded literal) so bidi isolates + future locale changes track.
        let expected_1_of_1 =
            openapp_i18n::tr!("find-bar-match-counter", current = 1u64, total = 1u64).into_owned();
        assert_eq!(
            label, expected_1_of_1,
            "C10 sub-test 3: the long-query match label MUST be \
             \"1/1\" (FSI/PDI-isolated; current match index + total count). \
             Got {label:?}."
        );
    });
}
