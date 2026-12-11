//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-19 (findbar-regex).
//!
//! # What this pins (band-aid-immune, behavioral — through the FindBar surface)
//!
//! WIDGETS.md / ARCH §9.9 specify the FindBar's regex find mode
//! ([`openapp_text::FindOptions::regex`]). v0.1 deferred regex: the FindBar's
//! `recompute_matches` short-circuits a regex query to an empty match list
//! BEFORE the bound `Findable` is ever consulted, AND the production matching
//! engine `find_in` short-circuits regex too. This witness drives a regex query
//! end-to-end through the real FindBar surface (`find_bar().build()` +
//! `install_target_for_test` + `set_options_for_test` + `set_search_query`) and
//! asserts the regex pattern actually MATCHED.
//!
//! The bound target is a REAL `Text` widget whose `Findable::find` routes
//! through the production engine `find_in`
//! (`crates/openapp-widgets/src/findable_impls.rs:355-358` →
//! `find_in` at `findable_impls.rs:110`). It is deliberately NOT a literal
//! `str::match_indices` double — so this witness greens ONLY when BOTH the
//! FindBar short-circuit AND the `find_in` regex short-circuit are removed and
//! a real regex engine is wired. A band-aid that only deletes the FindBar
//! line (find_bar.rs:499-504) would route the query into `find_in`, which
//! still returns empty → this stays RED. That is the point: the observable is
//! the genuine end-to-end match count, not a return-value proxy.
//!
//! ## The observable (band-aid-immune)
//!
//! Content `"abc xyz"`, regex query `"a.c"`:
//!   * `match_count_for_test() == 1`   (the regex `a.c` matches the substring
//!     `abc` exactly once — `.` is the any-char metachar)
//!   * `current_match_index_for_test() == Some(0)` (first match highlighted)
//!
//! Counter-arm (proves the witness pins REGEX semantics, not plain substring):
//! the SAME query `"a.c"` with `regex:false` finds 0 matches, because `"abc xyz"`
//! contains no LITERAL `a.c` substring. If the witness passed with `regex:false`
//! it would be matching literally, not via the regex engine.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! - `crates/openapp-widgets/src/find_bar.rs:499-504` — `recompute_matches`:
//!   ```ignore
//!   // v0.1 deferral (Pitfall 11): regex returns empty match list.
//!   if opts.regex {
//!       self.matches.set(Vec::new());
//!       self.current_index.set(None);
//!       return;
//!   }
//!   ```
//!   The regex query never reaches `target.with_findable(|f| f.find(...))`.
//! - `crates/openapp-widgets/src/findable_impls.rs:110-114` — `find_in`:
//!   ```ignore
//!   if opts.regex {
//!       // v0.1 deferral: regex returns empty.
//!       return Vec::new();
//!   }
//!   ```
//!   Even with the FindBar short-circuit gone, the production engine returns
//!   empty for a regex query.
//!
//! So today `match_count_for_test()` is `0` for the regex arm — RED for the
//! right reason: the regex path is genuinely unwired at two layers.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-19 (findbar-regex):
//!   * remove the `find_bar.rs:499-504` `recompute_matches` regex short-circuit
//!     so a regex query reaches `f.find()`;
//!   * remove the `find_in` regex short-circuit (`findable_impls.rs:110-114`)
//!     and wire a real regex matcher (engine named + dep-cost flagged by the
//!     card; the `regex` crate is the v0.1 candidate per ARCH §9.9 + the
//!     `findable.rs` foreign-type-discipline note that regex enablement gates
//!     behind a Cargo feature).
//!
//! ## AP#18 revert-replay
//!
//! Reverting EITHER short-circuit removal re-RED's this: with the FindBar
//! line restored the regex query never reaches the engine; with the `find_in`
//! line restored the engine returns empty. Either way `match_count_for_test()`
//! collapses to 0 and the assertion fails.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

use std::rc::Rc;

use openapp_widget::FindBarOverlay;
use openapp_widgets::{find_bar, text, FindOptions};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Content the bound `Text` target searches over. `"abc xyz"` contains the
/// substring `abc` (which the regex `a.c` matches) but NOT the literal `a.c`.
const CONTENT: &str = "abc xyz";
/// Regex pattern: `.` is the any-char metacharacter; `a.c` matches `abc`.
const REGEX_QUERY: &str = "a.c";

#[test]
fn p64_findbar_regex_query_matches_through_find_engine() {
    on_main(|| {
        // Build the FindBar through its real public surface.
        let mut bar = find_bar().build();

        // Bind a REAL Text widget as the find target. Its `Findable::find`
        // routes through the production `find_in` engine — NOT a literal
        // match_indices double — so a band-aid that only deletes the FindBar
        // short-circuit cannot green this.
        let target = Rc::new(text(CONTENT));
        bar.install_target_for_test(target);

        // ── Counter-arm: regex:false + the SAME query finds 0 ──────────────
        // `"abc xyz"` contains no LITERAL `a.c` substring, so plain substring
        // search returns 0. This proves the GREEN arm below is exercising
        // REGEX semantics (`.` as any-char), not accidental literal matching.
        bar.set_options_for_test(FindOptions::default().with_regex(false));
        bar.set_search_query_for_test(REGEX_QUERY);
        assert_eq!(
            bar.match_count_for_test(),
            0,
            "counter-arm: literal substring search for {REGEX_QUERY:?} in \
             {CONTENT:?} must find 0 (no literal `a.c`); a non-zero here would \
             mean the witness is matching literally, not via regex",
        );

        // ── THE WITNESS: regex:true + `a.c` matches `abc` exactly once ─────
        bar.set_options_for_test(FindOptions::default().with_regex(true));
        bar.set_search_query_for_test(REGEX_QUERY);

        assert_eq!(
            bar.match_count_for_test(),
            1,
            "P64 WITNESS (INTENDED RED until findbar-regex removes BOTH the \
             find_bar.rs:499-504 recompute_matches regex short-circuit AND the \
             findable_impls.rs:110-114 find_in regex short-circuit, and wires a \
             real regex engine): regex {REGEX_QUERY:?} must match the substring \
             `abc` in {CONTENT:?} exactly once, but match_count_for_test()={} — \
             the regex query is being dropped before it reaches the find engine.",
            bar.match_count_for_test(),
        );
        assert_eq!(
            bar.current_match_index_for_test(),
            Some(0),
            "P64 WITNESS: the first regex match must be highlighted \
             (current_match_index == Some(0)) once the regex pipeline reaches \
             the engine; got {:?}.",
            bar.current_match_index_for_test(),
        );
    });
}
