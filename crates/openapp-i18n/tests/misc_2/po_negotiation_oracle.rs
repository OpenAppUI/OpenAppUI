//! PROPERTY-ORACLE — RFC 4647 locale negotiation.
//!
//! An INDEPENDENT, from-scratch reference re-implementation of the documented
//! five-rule lookup (`docs/I18N.md:135-140`), written against the spec text — NOT
//! a copy of `crates/openapp-i18n/src/negotiation.rs`. The reference parses each
//! geo [`Locale`] into its (language, script, region) string triple via the
//! PUBLIC accessors `Locale::language()`/`script()`/`region()`, then tries the
//! five tiers in preference order exactly as the prose describes. After EVERY
//! enumerated input the live production [`negotiate`] must equal the oracle's
//! winner (compared by canonical `as_bcp47()` string).
//!
//! The input space is the CURATED shipped alphabet (the v0.1 catalogs
//! en/fr/de/ja/ar plus their common sibling regions and a couple of scripted
//! tags), enumerated exhaustively over small preferred/available lists and both
//! `None`/`Some` app-default arms. Disagreement — not a hand-picked literal —
//! is what catches a tier-ordering drift or the script-blind rule-2/rule-3
//! hypotheses.
//!
//! DETERMINISM — the seam-(b) fix made `negotiate` order-INDEPENDENT even in the
//! multi-sibling case: when ONE preference matches >1 available entry within a
//! tier, the winner is the lexicographically-smallest CANONICAL available tag,
//! NOT the first in available-list order. This from-scratch reference mirrors
//! that exact tie-break (`min_by` on the canonical tag), so it agrees with
//! production on the winner including the multi-sibling tie-break. (The
//! determinism *property* is independently owned by
//! `prop_negotiation.rs::red_prop_permutation_invariant_full_space`.)
//!
//! TOTALITY — the reference also mirrors production's seam-(b) totality: a
//! candidate whose language-identifier PREFIX (everything before the first
//! singleton) is not a parseable identifier (extlang `zh-yue`, grandfathered
//! `en-GB-oed`, 4-char-primary `abcd`) is a NON-MATCH and is skipped, so the
//! alphabet may carry such tags and the oracle still agrees.
//!
//! This module does NOT touch the openapp-signals runtime, so it does NOT use
//! the on_main() serializer.

use openapp_geo::Locale;
use openapp_i18n::negotiation::negotiate;
use unic_langid::LanguageIdentifier;

// ─── The independent reference (parses via the public accessors) ─────────────

/// One candidate's parsed subtags, read through the PUBLIC `Locale` accessors.
/// Empty string means "absent" (matching `Locale::script()`/`region()` which
/// return `""` when the subtag is missing).
#[derive(Clone)]
struct Tags {
    lang: String,
    script: String,
    region: String,
}

/// The language-identifier PREFIX of a tag — everything before the first
/// singleton subtag (a `-x-`/`-u-`/`-t-` marker). Re-implemented from scratch
/// (does NOT call the SUT) to mirror production's extension-strip rule.
fn prefix_of(tag: &str) -> &str {
    for (idx, part) in tag.split('-').enumerate() {
        if idx > 0 && part.len() == 1 {
            // Cut at the `-` before this singleton.
            let end = tag.split('-').take(idx).map(|p| p.len() + 1).sum::<usize>() - 1;
            return &tag[..end];
        }
    }
    tag
}

impl Tags {
    /// Mirror production's seam-(b) totality: a candidate is parsed from its
    /// language-identifier PREFIX; if even the prefix is not a parseable
    /// `LanguageIdentifier` (extlang / grandfathered / 4-char-primary), it is a
    /// NON-MATCH (`None`) and is skipped during matching.
    fn of(l: &Locale) -> Option<Tags> {
        let prefix = prefix_of(l.as_bcp47());
        prefix.parse::<LanguageIdentifier>().ok()?;
        // Read the subtags from the prefix via the geo accessors. The geo
        // accessors already report the language/script/region of the whole tag
        // (the extension section carries none), so they describe the prefix.
        Some(Tags {
            lang: l.language().to_string(),
            script: l.script().to_string(),
            region: l.region().to_string(),
        })
    }
    fn has_region(&self) -> bool {
        !self.region.is_empty()
    }
    fn has_script(&self) -> bool {
        !self.script.is_empty()
    }
}

/// Rule 1 — exact: identical language, script, region.
fn ref_exact(want: &Tags, cand: &Tags) -> bool {
    want.lang == cand.lang && want.script == cand.script && want.region == cand.region
}

/// Rule 2 — language-region fallback: same language, want carries a region,
/// cand is the bare language form (no script, no region).
fn ref_region_fallback(want: &Tags, cand: &Tags) -> bool {
    want.lang == cand.lang && want.has_region() && !cand.has_region() && !cand.has_script()
}

/// Rule 3 — same-language sibling region: same language, both carry a region,
/// regions differ.
fn ref_sibling(want: &Tags, cand: &Tags) -> bool {
    want.lang == cand.lang && want.has_region() && cand.has_region() && want.region != cand.region
}

/// The independent five-rule lookup. Returns the canonical tag of the winning
/// available locale, or the app-default tag, or "en-US".
///
/// Seam (b): an unparseable-prefix candidate (`Tags::of` → `None`) is a
/// NON-MATCH and is skipped in BOTH the preference and available lists
/// (production filters it out). The intra-tier tie-break is the canonical-tag-min
/// available entry (order-independent), mirroring production's `min_by`.
fn oracle(preferred: &[Locale], available: &[Locale], app_default: Option<&Locale>) -> String {
    // (Tags, &Locale) pairs, dropping the unparseable-prefix non-matches.
    let pref: Vec<Tags> = preferred.iter().filter_map(Tags::of).collect();
    let avail: Vec<(Tags, &Locale)> = available
        .iter()
        .filter_map(|l| Tags::of(l).map(|t| (t, l)))
        .collect();

    // Tier-by-tier: each predicate is swept over the whole available list in
    // preference order before the next tier (the documented RFC 4647 shape).
    // Within a tier, the highest-priority preference that matches wins; among ITS
    // matches the canonical-tag-min available entry is chosen (order-independent).
    for pred in [ref_exact, ref_region_fallback, ref_sibling] {
        for want in &pref {
            let winner = avail
                .iter()
                .filter(|(c, _)| pred(want, c))
                .map(|(_, l)| *l)
                .min_by(|a, b| a.as_bcp47().cmp(b.as_bcp47()));
            if let Some(l) = winner {
                return l.as_bcp47().to_string();
            }
        }
    }
    match app_default {
        Some(d) => d.as_bcp47().to_string(),
        None => Locale::EN_US.as_bcp47().to_string(),
    }
}

// ─── The curated shipped alphabet ────────────────────────────────────────────

fn loc(tag: &str) -> Locale {
    tag.parse::<Locale>()
        .unwrap_or_else(|e| panic!("alphabet tag {tag:?} must parse: {e}"))
}

/// The locale alphabet the oracle enumerates over: the five shipped bare
/// languages, common sibling regions, a couple of scripted tags (to exercise the
/// script-blind rule-2/rule-3 branches), en-US, AND the seam-(b) hard tags —
/// extension/privateuse-bearing (`en-u-ca-gregory`, `de-DE-u-ca-gregory`,
/// `en-x-private`), numeric singleton (`en-0-foo`), extlang (`zh-yue`),
/// grandfathered (`en-GB-oed`), 4-char-primary (`abcd`) — so the oracle and
/// production must AGREE on the totality (skip-as-non-match / prefix-match)
/// behavior, not just the well-formed core.
fn alphabet() -> Vec<Locale> {
    [
        "en",
        "en-US",
        "en-GB",
        "en-AU",
        "en-CA", // english + siblings
        "fr",
        "fr-FR",
        "fr-CA", // french
        "de",
        "de-DE",
        "de-AT", // german
        "ja",
        "ar",
        "ar-EG", // ja + arabic
        "zh-CN",
        "zh-Hans", // scripted: rule-2 negative branch
        "sr-Cyrl-RS",
        "sr-Latn-RS", // scripted siblings
        // ── seam-(b) hard tags ──
        "en-u-ca-gregory",    // -u- extension (prefix `en` → matches like bare en)
        "de-DE-u-ca-gregory", // -u- on a regioned tag (prefix `de-DE`)
        "en-x-private",       // -x- privateuse (prefix `en`)
        "en-0-foo",           // numeric singleton (prefix `en`)
        "zh-yue",             // extlang → prefix `zh-yue` rejected → NON-MATCH
        "en-GB-oed",          // grandfathered → prefix rejected → NON-MATCH
        "abcd",               // 4-char primary → rejected → NON-MATCH
    ]
    .iter()
    .map(|t| loc(t))
    .collect()
}

/// Assert production == oracle for one (preferred, available, default) input,
/// comparing the canonical winning tag. Includes the full input in the message
/// so a disagreement is self-describing.
fn check(preferred: &[Locale], available: &[Locale], app_default: Option<&Locale>) {
    let live = negotiate(preferred, available, app_default)
        .as_bcp47()
        .to_string();
    let want = oracle(preferred, available, app_default);
    assert_eq!(
        live,
        want,
        "production negotiate disagreed with the independent oracle:\n  \
         preferred = {:?}\n  available = {:?}\n  default = {:?}\n  \
         production = {live}\n  oracle = {want}",
        tags(preferred),
        tags(available),
        app_default.map(|d| d.as_bcp47().to_string()),
    );
}

fn tags(ls: &[Locale]) -> Vec<&str> {
    ls.iter().map(|l| l.as_bcp47()).collect()
}

// ─── Exhaustive enumeration over the alphabet ────────────────────────────────

/// Single-preference × single-available × both default arms. This is the dense
/// pairwise core: every (pref, avail) pair in the alphabet, with no default and
/// with a fixed Some default — so each tier predicate and each fall-through arm
/// is exercised against every candidate shape (incl. the scripted negatives).
#[test]
fn oracle_matches_over_single_pref_single_avail_pairs() {
    let alpha = alphabet();
    let def = loc("de");
    for p in &alpha {
        for a in &alpha {
            check(std::slice::from_ref(p), std::slice::from_ref(a), None);
            check(std::slice::from_ref(p), std::slice::from_ref(a), Some(&def));
        }
    }
}

/// Two-preference × two-available, drawn from a focused sub-alphabet so the
/// enumeration stays tractable while still exercising tier-dominates-preference,
/// preference-ties-within-a-tier, and multi-candidate tiers. Both default arms.
#[test]
fn oracle_matches_over_two_pref_two_avail_combos() {
    let sub: Vec<Locale> = [
        "en", "en-GB", "en-AU", "fr", "fr-CA", "de", "de-DE", "ja", "ar-EG", "zh-Hans",
    ]
    .iter()
    .map(|t| loc(t))
    .collect();
    let def = loc("ja");

    for p0 in &sub {
        for p1 in &sub {
            for a0 in &sub {
                for a1 in &sub {
                    let pref = [p0.clone(), p1.clone()];
                    let avail = [a0.clone(), a1.clone()];
                    check(&pref, &avail, None);
                    check(&pref, &avail, Some(&def));
                }
            }
        }
    }
}

/// Empty-input arms: empty preferred and empty available, with both default
/// arms — the oracle and production must agree on the rule-4/rule-5 fall-through.
#[test]
fn oracle_matches_on_empty_inputs() {
    let alpha = alphabet();
    let def = loc("fr-FR");

    // Empty preferred.
    for a in &alpha {
        check(&[], std::slice::from_ref(a), None);
        check(&[], std::slice::from_ref(a), Some(&def));
    }
    // Empty available.
    for p in &alpha {
        check(std::slice::from_ref(p), &[], None);
        check(std::slice::from_ref(p), &[], Some(&def));
    }
    // Both empty.
    check(&[], &[], None);
    check(&[], &[], Some(&def));
}

/// The three-preference headline + a few hand-built tier-precedence shapes, run
/// through the SAME oracle so the published examples are also oracle-checked.
#[test]
fn oracle_matches_on_headline_and_precedence_shapes() {
    let cases: &[(&[&str], &[&str], Option<&str>)] = &[
        (
            &["fr-CA", "fr-FR", "en"],
            &["fr-FR", "en-US"],
            Some("en-US"),
        ),
        (&["fr-CA", "de"], &["fr", "de"], Some("en-US")),
        (&["fr-CA", "de-AT"], &["fr", "de"], Some("en-US")),
        (&["en-AU", "fr-CA"], &["en-GB"], Some("de")),
        (&["zh-CN"], &["zh-Hans"], Some("de")),
        (&["en"], &["en-GB"], Some("de")),
        (&["sr-Cyrl-RS"], &["sr-Latn-RS"], Some("de")),
        // ── multi-sibling determinism: canonical-min tie-break (en-CA < en-GB) ──
        (&["en-AU"], &["en-GB", "en-CA"], None),
        (&["en-AU"], &["en-CA", "en-GB"], None),
        // ── seam-(b) totality: extlang / grandfathered / 4-char primary skip ──
        (&["zh-yue"], &["zh-CN", "en-US"], Some("de")),
        (&["en-GB-oed"], &["en-GB", "de"], Some("de")),
        (&["abcd"], &["en", "de"], Some("de")),
        // ── extension prefix matches like its bare prefix ──
        (&["en-u-ca-gregory"], &["en", "de"], Some("de")),
        (&["de-DE"], &["de-DE-u-ca-gregory", "de"], Some("en-US")),
    ];
    for (pref, avail, def) in cases {
        let p: Vec<Locale> = pref.iter().map(|t| loc(t)).collect();
        let a: Vec<Locale> = avail.iter().map(|t| loc(t)).collect();
        let d = def.map(loc);
        check(&p, &a, d.as_ref());
    }
}
