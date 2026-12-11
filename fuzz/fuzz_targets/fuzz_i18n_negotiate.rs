#![no_main]

//! Fuzz target: RFC-4647 locale negotiation
//! ([`openapp_i18n::negotiation::negotiate`], I18N.md §4 / CRATES.md:3268) over
//! arbitrary BCP-47 tag lists.
//!
//! ## Why this target
//!
//! The airtight bug hunt found that `negotiate()` PANICKED on a `FromStr`-valid
//! `Locale` carrying a Unicode-extension / private-use / extlang / grandfathered
//! subtag — tags reachable from real macOS `NSLocale.preferredLanguages`. The
//! seam-(b) fix made `Candidate::new` parse the language-identifier PREFIX (an
//! unparseable candidate becomes a non-match) so `negotiate` is TOTAL. This
//! target is the coverage-guided proof of that totality + the documented
//! winner-domain + determinism contracts over the full tag space.
//!
//! ## Invariants asserted (libfuzzer surfaces any panic as a crash)
//!
//! 1. **Totality** — `negotiate(..)` never panics and always returns a `Locale`.
//! 2. **Winner domain** — the winner is one of `available`, OR `app_default`, OR
//!    the rule-5 `EN_US` final fallback. Never an invented locale.
//! 3. **Determinism** — the winner is invariant under reversing `available`
//!    (CRATES.md:3268: "deterministic across input order permutations"; the
//!    lexicographically-smallest intra-tier tie-break makes it order-independent).
//!
//! ## SUT
//!
//! `openapp_i18n::negotiation::negotiate` (`crates/openapp-i18n/src/negotiation.rs`)
//! is PURE — it depends only on `openapp-geo` + `unic-langid` (no skia), so the
//! `#[path]` re-mount in `fuzz/src/lib.rs` exposes the canonical source byte-for-byte.

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use openapp_fuzz::negotiation::negotiate;
use openapp_geo::Locale;

/// Typed fuzz input — three independently-shrinkable tag lists.
#[derive(Debug, Arbitrary)]
struct Input {
    /// The user's preferred locales, in priority order (arbitrary BCP-47 tags).
    preferred: Vec<String>,
    /// The locales the app ships translations for.
    available: Vec<String>,
    /// The optional app-default (rule 4).
    app_default: Option<String>,
}

fuzz_target!(|input: Input| {
    // Arbitrary tag strings → geo `Locale`s. `from_bcp47` is the infallible carrier
    // constructor (a malformed tag degrades to EN_US); a syntactically-valid but
    // unic-langid/icu-rejected tag (`en-u-a`, `zh-yue`, `en-GB-oed`, `abcd`) survives
    // as a `Locale` and exercises the seam-(b) prefix-parse totality path.
    let preferred: Vec<Locale> = input
        .preferred
        .iter()
        .map(|s| Locale::from_bcp47(s))
        .collect();
    let available: Vec<Locale> = input
        .available
        .iter()
        .map(|s| Locale::from_bcp47(s))
        .collect();
    let app_default: Option<Locale> = input.app_default.as_deref().map(Locale::from_bcp47);

    // Invariant 1 — totality: never panics; always returns a Locale.
    let winner = negotiate(&preferred, &available, app_default.as_ref());

    // Invariant 2 — winner domain.
    let in_available = available.iter().any(|a| a.as_bcp47() == winner.as_bcp47());
    let is_app_default = app_default
        .as_ref()
        .map(|d| d.as_bcp47() == winner.as_bcp47())
        .unwrap_or(false);
    let is_en_us = winner.as_bcp47() == Locale::EN_US.as_bcp47();
    assert!(
        in_available || is_app_default || is_en_us,
        "negotiate winner {:?} is neither in `available`, the app_default, nor EN_US",
        winner.as_bcp47(),
    );

    // Invariant 3 — determinism under available-order reversal.
    let mut reversed = available.clone();
    reversed.reverse();
    let winner_rev = negotiate(&preferred, &reversed, app_default.as_ref());
    assert_eq!(
        winner.as_bcp47(),
        winner_rev.as_bcp47(),
        "negotiate is order-dependent: {:?} (forward) vs {:?} (available reversed)",
        winner.as_bcp47(),
        winner_rev.as_bcp47(),
    );
});
