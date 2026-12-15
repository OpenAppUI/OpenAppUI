//! PROPTEST — RFC 4647 locale negotiation invariants.
//!
//! Spec: `docs/I18N.md:135-140` (the five rules) + `docs/CRATES.md:3268`
//! ("negotiation deterministic across input order permutations"). Strategies
//! draw preferred / available lists from the shipped lang/region/script
//! alphabet and assert structural invariants over the production [`negotiate`].
//!
//! Three properties:
//!   1. TOTALITY — the winner is always a member of `available`, OR == the
//!      `app_default`, OR == `Locale::EN_US`. (GREEN.)
//!   2. PERMUTATION INVARIANCE (constrained) — when `available` has at most one
//!      sibling region per language, the winner is invariant under every
//!      permutation of `available`. (GREEN over the sound subspace.)
//!   3. PERMUTATION INVARIANCE (full space) — the spec's order-independence claim
//!      over the WHOLE alphabet. (RED — pins the multi-sibling determinism hole
//!      that production violates: see the doc on `red_prop_*` below.)
//!
//! This module does NOT touch the openapp-signals runtime, so it does NOT use
//! the on_main() serializer.

use std::collections::HashSet;

use openapp_geo::Locale;
use openapp_i18n::negotiation::negotiate;
use proptest::prelude::*;

/// The CORE alphabet of WELL-FORMED tags the premise-bearing strategies sample.
/// Includes MULTIPLE sibling regions per language (en-GB/en-AU/en-CA,
/// fr-FR/fr-CA, de-DE/de-AT) so the full-space permutation property can exercise
/// the multi-sibling tie-break. Every tag here is a parseable
/// `LanguageIdentifier` prefix, so it can be the forced exact match in
/// `prop_match_present_implies_winner_in_available`.
const ALPHABET: &[&str] = &[
    "en", "en-US", "en-GB", "en-AU", "en-CA", "fr", "fr-FR", "fr-CA", "de", "de-DE", "de-AT", "ja",
    "ar", "ar-EG", "zh-CN", "zh-Hans",
];

/// The WIDE alphabet = core + the seam-(b) hard tags whose strict-foreign parse
/// the production code must handle TOTALLY: extension/privateuse-bearing
/// (`-u-`/`-t-`/`-x-`), numeric singleton (`-0-`), extlang (`zh-yue`),
/// grandfathered (`en-GB-oed`), and 4-char-primary (`abcd`). Used by the TOTALITY
/// and FULL-SPACE PERMUTATION properties so the whole panic class is covered, not
/// just the well-formed core. (NOT used by the premise-bearing
/// match-implies-in-available / exact-winner properties, whose premise the
/// non-matchable extlang/grandfathered/4-char tags would break.)
const WIDE_ALPHABET: &[&str] = &[
    // core
    "en",
    "en-US",
    "en-GB",
    "en-AU",
    "en-CA",
    "fr",
    "fr-FR",
    "fr-CA",
    "de",
    "de-DE",
    "de-AT",
    "ja",
    "ar",
    "ar-EG",
    "zh-CN",
    "zh-Hans", // seam-(b) hard tags
    "en-u-ca-gregory",
    "de-DE-u-ca-gregory",
    "fr-t-de",
    "en-x-private",
    "en-0-foo",
    "zh-yue",
    "en-GB-oed",
    "abcd",
];

fn loc(tag: &str) -> Locale {
    tag.parse::<Locale>()
        .unwrap_or_else(|e| panic!("alphabet tag {tag:?} must parse: {e}"))
}

/// A strategy yielding one WELL-FORMED locale from the core alphabet.
fn any_locale() -> impl Strategy<Value = Locale> {
    proptest::sample::select(ALPHABET).prop_map(loc)
}

/// A strategy yielding one locale from the WIDE alphabet (core + seam-(b) hard
/// tags). For the totality + permutation properties only.
fn any_wide_locale() -> impl Strategy<Value = Locale> {
    proptest::sample::select(WIDE_ALPHABET).prop_map(loc)
}

/// All permutations of a slice (Heap's algorithm).
fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    let mut out = Vec::new();
    let mut arr: Vec<T> = items.to_vec();
    let n = arr.len();
    let mut c = vec![0usize; n];
    out.push(arr.clone());
    let mut i = 0;
    while i < n {
        if c[i] < i {
            if i % 2 == 0 {
                arr.swap(0, i);
            } else {
                arr.swap(c[i], i);
            }
            out.push(arr.clone());
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
    out
}

/// True when `available` has at most ONE regioned entry per language — i.e. no
/// two distinct same-language sibling regions, the shape the production
/// available-order tie-break (a known gap) would resolve nondeterministically.
/// Bare-language and scripted-no-region entries don't count as siblings (rule 3
/// requires both sides to carry a region).
fn no_multi_sibling(available: &[Locale]) -> bool {
    let mut seen_regioned: HashSet<String> = HashSet::new();
    for l in available {
        if !l.region().is_empty() {
            // Per (language) at most one regioned entry. Track the region per
            // language; a second DIFFERENT region for the same language is a
            // multi-sibling shape.
            let key = format!("{}#{}", l.language(), l.region());
            // Same canonical tag twice is fine (find picks either, same result).
            let lang_key = l.language().to_string();
            if seen_regioned
                .iter()
                .any(|k| k.starts_with(&format!("{lang_key}#")) && *k != key)
            {
                return false;
            }
            seen_regioned.insert(key);
        }
    }
    true
}

proptest! {
    // ========================================================================
    // PROPERTY 1 — TOTALITY. The winner is always in `available`, or equals the
    // app_default, or equals Locale::EN_US. negotiate never fabricates a tag.
    // ========================================================================
    #[test]
    fn prop_winner_is_in_available_or_default_or_en_us(
        preferred in proptest::collection::vec(any_wide_locale(), 0..5),
        available in proptest::collection::vec(any_wide_locale(), 0..6),
        default_some in any::<bool>(),
        default_pick in any_wide_locale(),
    ) {
        let def = if default_some { Some(default_pick.clone()) } else { None };
        let winner = negotiate(&preferred, &available, def.as_ref());

        let in_available = available.iter().any(|a| a == &winner);
        let is_default = def.as_ref() == Some(&winner);
        let is_en_us = winner == Locale::EN_US;

        prop_assert!(
            in_available || is_default || is_en_us,
            "winner {} is neither in available {:?} nor the default {:?} nor en-US",
            winner.as_bcp47(),
            available.iter().map(|a| a.as_bcp47()).collect::<Vec<_>>(),
            def.as_ref().map(|d| d.as_bcp47()),
        );
    }

    // ========================================================================
    // PROPERTY 1b — when ANY preferred tag has a match in `available`, the
    // winner is necessarily one of the available entries (not the default/en-US
    // fall-through). Pins that the fall-through only fires when no rule matched.
    // ========================================================================
    #[test]
    fn prop_match_present_implies_winner_in_available(
        preferred in proptest::collection::vec(any_locale(), 1..4),
        available in proptest::collection::vec(any_locale(), 1..5),
        default_pick in any_locale(),
    ) {
        // Force a guaranteed exact match: make the first available also the
        // first preferred, so a rule-1 match always exists.
        let mut avail = available.clone();
        avail.push(preferred[0].clone());
        let def = Some(default_pick.clone());

        let winner = negotiate(&preferred, &avail, def.as_ref());
        prop_assert!(
            avail.iter().any(|a| a == &winner),
            "a match exists (pref[0] is in available) so the winner {} must be in available, not the default",
            winner.as_bcp47(),
        );
    }

    // ========================================================================
    // PROPERTY 2 — PERMUTATION INVARIANCE over the SOUND subspace (no two
    // distinct same-language sibling regions in `available`). For such lists the
    // winner is invariant under EVERY permutation of `available`. This is the
    // determinism CRATES.md:3268 demands, witnessed over the subspace where the
    // production tie-break is unambiguous. (The remaining multi-sibling subspace
    // is the RED witness below.)
    // ========================================================================
    #[test]
    fn prop_permutation_invariant_without_multi_siblings(
        preferred in proptest::collection::vec(any_locale(), 0..4),
        available in proptest::collection::vec(any_locale(), 0..5),
        default_some in any::<bool>(),
        default_pick in any_locale(),
    ) {
        prop_assume!(available.len() <= 4); // keep permutation count bounded
        prop_assume!(no_multi_sibling(&available));

        let def = if default_some { Some(default_pick.clone()) } else { None };
        let baseline = negotiate(&preferred, &available, def.as_ref())
            .as_bcp47()
            .to_string();

        for perm in permutations(&available) {
            let got = negotiate(&preferred, &perm, def.as_ref())
                .as_bcp47()
                .to_string();
            prop_assert_eq!(
                &got,
                &baseline,
                "winner drifted under permutation of available {:?} -> {:?}: {} vs baseline {}",
                available.iter().map(|a| a.as_bcp47()).collect::<Vec<_>>(),
                perm.iter().map(|a| a.as_bcp47()).collect::<Vec<_>>(),
                got,
                baseline,
            );
        }
    }

    // ========================================================================
    // PROPERTY 3 (RED) — PERMUTATION INVARIANCE over the FULL alphabet.
    //
    // docs/CRATES.md:3268 claims negotiation is "deterministic across input
    // order permutations" with NO carve-out. Over the full alphabet (which
    // contains multiple sibling regions per language) production VIOLATES this:
    // when one preferred tag sibling-matches >1 available entry, the winner is
    // the FIRST in available order (negotiation.rs:115 `avail.iter().find`), so
    // permuting `available` changes the winner.
    //
    // AP#15: this fails for the RIGHT reason (a real counterexample, e.g.
    //   negotiate([en-AU], [en-GB, en-CA], _) = en-GB
    //   negotiate([en-AU], [en-CA, en-GB], _) = en-CA
    // ). It greens only when negotiation.rs gains a deterministic tie-break for
    // multiple same-tier matches of one preference. Do NOT weaken; fix the code.
    // Companion: conf_s17_negotiation.rs::red_multi_sibling_negotiation_is_order_dependent.
    // ========================================================================
    #[test]
    fn red_prop_permutation_invariant_full_space(
        preferred in proptest::collection::vec(any_wide_locale(), 1..4),
        available in proptest::collection::vec(any_wide_locale(), 2..5),
        default_some in any::<bool>(),
        default_pick in any_wide_locale(),
    ) {
        let def = if default_some { Some(default_pick.clone()) } else { None };
        let baseline = negotiate(&preferred, &available, def.as_ref())
            .as_bcp47()
            .to_string();

        for perm in permutations(&available) {
            let got = negotiate(&preferred, &perm, def.as_ref())
                .as_bcp47()
                .to_string();
            prop_assert_eq!(
                &got,
                &baseline,
                "CRATES.md:3268 order-independence violated: available {:?} -> {:?} \
                 changed the winner from {} to {} (multi-sibling determinism hole)",
                available.iter().map(|a| a.as_bcp47()).collect::<Vec<_>>(),
                perm.iter().map(|a| a.as_bcp47()).collect::<Vec<_>>(),
                baseline,
                got,
            );
        }
    }

    // ========================================================================
    // PROPERTY 4 — TIER MONOTONICITY. If an EXACT (tier-1) match exists for some
    // preferred tag, the winner exact-matches some preferred tag too (the result
    // is never a strictly-weaker tier when a stronger tier is available). Pins
    // that tier 1 is never skipped in favor of a weaker tier.
    // ========================================================================
    #[test]
    fn prop_exact_match_available_implies_exact_winner(
        preferred in proptest::collection::vec(any_locale(), 1..4),
        available in proptest::collection::vec(any_locale(), 1..5),
        default_some in any::<bool>(),
        default_pick in any_locale(),
    ) {
        // Does any preferred tag exact-match any available tag? (Compare the
        // canonical tags — exact == identical tag for canonical Locales.)
        let exact_exists = preferred.iter().any(|p| {
            available.iter().any(|a| a.as_bcp47() == p.as_bcp47())
        });
        prop_assume!(exact_exists);

        let def = if default_some { Some(default_pick.clone()) } else { None };
        let winner = negotiate(&preferred, &available, def.as_ref());

        // The winner must itself be an exact match of some preferred tag.
        let winner_is_exact = preferred.iter().any(|p| p.as_bcp47() == winner.as_bcp47());
        prop_assert!(
            winner_is_exact,
            "an exact (tier-1) match exists among preferred {:?} / available {:?}, \
             but the winner {} is not an exact match of any preferred tag (a weaker \
             tier was wrongly chosen)",
            preferred.iter().map(|p| p.as_bcp47()).collect::<Vec<_>>(),
            available.iter().map(|a| a.as_bcp47()).collect::<Vec<_>>(),
            winner.as_bcp47(),
        );
    }
}
