//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-19 (findbar-regex).
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md / ARCH §9.9 FindBar: the `regex` FindOption must interpret the
//! query as a REGULAR EXPRESSION against the widget's content, not a literal
//! substring. This witness drives the PRODUCTION search engine through the
//! public `text(...)` constructor + the `Findable::find` trait method — the
//! exact path the framework's Cmd+F dispatcher walks — and asserts the genuine
//! `Vec<Range<usize>>` match output:
//!
//! - REGEX ARM: `text("abc").find("a.c", FindOptions { regex: true, .. })` must
//!   return EXACTLY ONE match, the byte range `0..3` — the regex `a.c` (any
//!   char between `a` and `c`) matches `abc`. This is the real downstream
//!   observable: the match-range vector the production engine produces, NOT a
//!   return-value / trace / NextWake proxy.
//!
//! - COUNTER ARM (anti-false-green): the SAME query with `regex: false` must
//!   return ZERO matches — the literal three-byte string `a.c` does not occur
//!   in `abc`. This proves the regex arm's single match comes from genuine
//!   regex compilation, not from the substring path accidentally matching.
//!
//! Both arms route through `find_in` (findable_impls.rs:110) →
//! `Findable::find` (findable_impls.rs:354 for `Text`). No reactive node, no
//! harness `finalize` — `Text::find` reads its own content synchronously, so
//! there is no REACTIVE-SWAP-P0 false-green surface here.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! `find_in` short-circuits the regex case to an empty vec:
//!
//! ```ignore
//! // crates/openapp-widgets/src/findable_impls.rs:110-114
//! fn find_in(haystack: &str, query: &str, opts: FindOptions) -> Vec<core::ops::Range<usize>> {
//!     if opts.regex {
//!         // v0.1 deferral: regex returns empty.
//!         return Vec::new();
//!     }
//!     ...
//! }
//! ```
//!
//! So the REGEX ARM returns `[]` today (expected `[0..3]`) — RED for the right
//! reason: the production regex engine is absent, replaced by a deferral stub.
//! The COUNTER ARM is already GREEN at HEAD (literal `a.c` is genuinely absent
//! from `abc`), so it locks the literal-vs-regex distinction in place and will
//! NOT silently flip when the regex arm is wired.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-19 (findbar-regex): removing the findable_impls.rs:111-114
//! regex short-circuit and instead compiling `query` as a regex (regex-lite per
//! the plan's NEW-DEP note), collecting `find_iter` byte ranges into the
//! returned vec. The card's wiring lands the regex compile/match at exactly the
//! point this stub currently returns `Vec::new()`.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the find_in regex wiring (restoring the `if opts.regex { return
//! Vec::new(); }` short-circuit) re-RED's the REGEX ARM: `find_in` falls back to
//! `Vec::new()` so the match count drops from 1 to 0.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#[allow(unused_imports)]
use crate::common;

use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widgets::text;

use common::on_main;

/// Haystack with a single regex-matchable run: the regex `a.c` matches the
/// whole three-byte string `abc` exactly once, at `0..3`.
const CONTENT: &str = "abc";

/// The query is a regex pattern (`.` = any single char), NOT a literal — this
/// is the crux of the witness: it matches `abc` under regex semantics but is
/// absent as a literal substring.
const QUERY: &str = "a.c";

#[test]
fn p64_findbar_regex_true_matches_pattern_via_production_engine() {
    on_main(|| {
        // PUBLIC CONSTRUCTOR: `text("abc")` builds a real `Text` widget whose
        // `Findable::find` routes through the production `find_in` engine.
        let widget = text(CONTENT);

        // ── REGEX ARM (RED today) ──────────────────────────────────────────
        // `regex: true` must compile `a.c` as a regex and match `abc` once.
        let regex_opts = FindOptions::default().with_regex(true);
        let matches = Findable::find(&widget, QUERY, regex_opts);
        assert_eq!(
            matches.len(),
            1,
            "P64 WITNESS (INTENDED RED until findbar-regex wires the regex \
             engine): regex `a.c` must match `abc` exactly once via the \
             production Findable::find engine; got {matches:?} \
             (find_in still short-circuits opts.regex to Vec::new())."
        );
        assert_eq!(
            matches[0],
            FindMatch::bytes(0..3),
            "P64 WITNESS: the single regex match must span the whole `abc` \
             (byte range 0..3); got {:?}.",
            matches[0]
        );

        // ── COUNTER ARM (already GREEN — locks literal-vs-regex apart) ─────
        // The SAME query as a LITERAL substring is absent from `abc`, so the
        // non-regex path must return ZERO matches. This must stay 0 after the
        // regex arm is wired — proving the regex arm's match is genuinely from
        // regex compilation, not the substring path leaking through.
        let literal_opts = FindOptions::default().with_regex(false);
        let literal_matches = Findable::find(&widget, QUERY, literal_opts);
        assert_eq!(
            literal_matches.len(),
            0,
            "P64 WITNESS (counter-arm): the LITERAL three-byte string `a.c` \
             does not occur in `abc`, so regex:false must return ZERO matches; \
             got {literal_matches:?} (a non-zero count here means the regex \
             wiring leaked into the literal path)."
        );
    });
}
