//! §17 CONFORMANCE — RFC 4647 locale negotiation (the five-rule lookup in
//! `crates/openapp-i18n/src/negotiation.rs`).
//!
//! Spec: `docs/I18N.md:135-140` (the five rules + the "RFC 4647 lookup with
//! unic-langid matching" header) and `docs/ARCHITECTURE.md` §17. The published
//! determinism headline is `docs/CRATES.md:3268` ("User preferred
//! `[fr-CA, fr-FR, en]` against available `[fr-FR, en-US]` resolves to `fr-FR`;
//! negotiation deterministic across input order permutations").
//!
//! Every `#[test]` GREEN-asserts ONE discrete contract through the PUBLIC
//! surface: it drives the production [`negotiate`] over real geo [`Locale`]s and
//! asserts the *behavioral consequence* — the winner's `as_bcp47()` literal (an
//! exact, normalized string), never a private field or a structural proxy
//! (PR#14 / phase5.0-a11y "assert the behavioral consequence" idiom).
//!
//! This file COMPLEMENTS the existing `spec_p5i18n_negotiation_rfc4647.rs`
//! (which pins the rule-by-rule table + the headline + headline determinism);
//! here we add the spec-anchored conformance layer and close the under-covered
//! rule-4/rule-5 fall-through edges, the rule-3-strictly-beats-app-default edge,
//! the negative predicate branches (script-blind rule-2 rejection, bare-language
//! pref not sibling-matching), the empty-input fall-through, and the
//! winner-is-canonical normalization observable. It does NOT duplicate the
//! existing literal cases.
//!
//! This module does NOT touch the openapp-signals runtime, so it does NOT use
//! the on_main() serializer (no Signal / LocaleService / hot-reload).

use openapp_geo::Locale;
use openapp_i18n::negotiation::negotiate;

/// Parse a BCP-47 string (allowing `_` as an alternate separator a user/OS might
/// emit) into the production geo [`Locale`]. Panics loudly on a malformed tag so
/// a typo in a witness is never silently swallowed.
fn loc(tag: &str) -> Locale {
    tag.replace('_', "-")
        .parse::<Locale>()
        .unwrap_or_else(|e| panic!("witness tag {tag:?} must parse: {e}"))
}

/// Negotiate over string tags and return the winner's canonical BCP-47 literal.
fn negotiate_tags(preferred: &[&str], available: &[&str], app_default: Option<&str>) -> String {
    let pref: Vec<Locale> = preferred.iter().map(|t| loc(t)).collect();
    let avail: Vec<Locale> = available.iter().map(|t| loc(t)).collect();
    let def = app_default.map(loc);
    negotiate(&pref, &avail, def.as_ref())
        .as_bcp47()
        .to_string()
}

// ── NEG-C1 .. NEG-C5: one test per spec rule (the behavioral consequence) ────

/// DOC: docs/I18N.md:136 — Rule 1, exact match. A preferred tag whose
/// language+script+region all equal an available tag returns that available
/// locale. fr-CA req, fr-CA avail → fr-CA.
#[test]
fn conf_rule1_exact_match() {
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["de-DE", "fr-CA", "fr"], Some("de-DE")),
        "fr-CA",
        "rule 1: an exact (lang+region) match is returned verbatim",
    );
}

/// DOC: docs/I18N.md:137 — Rule 2, language-region fallback. A regioned
/// preferred tag with no exact match falls back to the bare-language available
/// form. fr-CA req, fr avail → fr.
#[test]
fn conf_rule2_language_region_fallback() {
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["de-DE", "fr", "en-US"], Some("de-DE")),
        "fr",
        "rule 2: regioned pref with no exact match takes the bare-language form",
    );
}

/// DOC: docs/I18N.md:138 — Rule 3, same-language sibling region. When only a
/// DIFFERENT region of the same language is available, return it. en-AU req,
/// en-GB avail → en-GB.
#[test]
fn conf_rule3_sibling_region() {
    assert_eq!(
        negotiate_tags(&["en-AU"], &["de-DE", "en-GB"], Some("de-DE")),
        "en-GB",
        "rule 3: a same-language sibling region is the next-best match",
    );
}

/// DOC: docs/I18N.md:139 — Rule 4, app default. When NO preferred tag matches
/// any available under rules 1-3, return the configured app_default if Some.
/// ja req, only de/fr avail, default de-DE → de-DE.
#[test]
fn conf_rule4_app_default_when_nothing_matches() {
    assert_eq!(
        negotiate_tags(&["ja"], &["de-DE", "fr-FR"], Some("de-DE")),
        "de-DE",
        "rule 4: app_default is returned when no rule-1..3 match exists",
    );
}

/// DOC: docs/I18N.md:140 — Rule 5, en-US final fallback. When nothing matches
/// and app_default is None, return Locale::EN_US. ja req, only de/fr avail,
/// no default → en-US.
#[test]
fn conf_rule5_en_us_final_fallback() {
    let got = negotiate_tags(&["ja"], &["de-DE", "fr-FR"], None);
    assert_eq!(got, "en-US", "rule 5: en-US is the final fallback");
    // And it is *exactly* the canonical EN_US constant.
    let winner = negotiate(&[loc("ja")], &[loc("de-DE"), loc("fr-FR")], None);
    assert_eq!(
        winner,
        Locale::EN_US,
        "rule 5 returns the Locale::EN_US carrier"
    );
}

// ── NEG-C6/C7/C8: rule-tier priority + preference priority ───────────────────

/// DOC: crates/openapp-i18n/src/negotiation.rs:18-26 (preference-priority block)
/// + docs/I18N.md:135-140 — rule tiers are strictly ordered. A stronger rule
/// beats a weaker one EVEN for the same preference: exact (1) beats
/// region-fallback (2). fr-CA req vs [fr, fr-CA] avail → fr-CA, not fr.
#[test]
fn conf_rule1_beats_rule2_for_same_pref() {
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["fr", "fr-CA"], Some("en-US")),
        "fr-CA",
        "exact (tier 1) must win over the bare-language fallback (tier 2)",
    );
}

/// DOC: crates/openapp-i18n/src/negotiation.rs:20-23 — rule tier DOMINATES
/// preference order. A stronger rule for a LOWER-priority preference beats a
/// weaker rule for a higher-priority preference. pref [fr-CA, de] vs
/// avail [fr, de] → de (de exact-matches tier 1 while fr-CA only reaches
/// tier 2's fr). This is the RFC 4647 tier-by-tier lookup shape.
#[test]
fn conf_tier_dominates_preference_order() {
    assert_eq!(
        negotiate_tags(&["fr-CA", "de"], &["fr", "de"], Some("en-US")),
        "de",
        "a tier-1 match for the 2nd pref beats a tier-2 match for the 1st pref",
    );
}

/// DOC: crates/openapp-i18n/src/negotiation.rs:20-23 — WITHIN one tier, the
/// higher-priority (earlier) preference wins. pref [fr-CA, de-AT] vs
/// avail [fr, de] → fr (both resolve only at tier 2; fr-CA is listed first).
#[test]
fn conf_preference_breaks_ties_within_a_tier() {
    assert_eq!(
        negotiate_tags(&["fr-CA", "de-AT"], &["fr", "de"], Some("en-US")),
        "fr",
        "within tier 2 the earlier preference (fr-CA) wins over de-AT",
    );
}

// ── NEG-C9: the published headline determinism case ──────────────────────────

/// DOC: docs/CRATES.md:3268 — headline. preferred [fr-CA, fr-FR, en] vs
/// available [fr-FR, en-US] resolves to fr-FR (fr-CA misses tiers 1-2 since only
/// fr-FR is available; fr-FR then exact-matches under tier 1).
#[test]
fn conf_crates_md_headline_resolves_to_fr_fr() {
    assert_eq!(
        negotiate_tags(
            &["fr-CA", "fr-FR", "en"],
            &["fr-FR", "en-US"],
            Some("en-US")
        ),
        "fr-FR",
        "CRATES.md:3268 published headline negotiation result",
    );
}

// ── Rule-4 edge: rule 3 strictly beats a PRESENT app_default ─────────────────

/// DOC: docs/I18N.md:138-139 — rule 3 (sibling region) strictly precedes rule 4
/// (app default). Even with app_default=Some(de), a rule-3 sibling match must
/// win. pref [en-AU] vs avail [en-GB], default de → en-GB (NOT de). This pins
/// that the rule-3 loop (negotiation.rs:114-118) short-circuits BEFORE the
/// app_default arm (119-122) — a refactor moving the default ahead of tier 3
/// would wrongly return de.
#[test]
fn conf_rule3_beats_present_app_default() {
    assert_eq!(
        negotiate_tags(&["en-AU"], &["en-GB"], Some("de")),
        "en-GB",
        "a rule-3 sibling match dominates a present app_default",
    );
}

/// DOC: docs/I18N.md:137-139 — likewise rule 2 strictly beats a present
/// app_default. pref [fr-CA] vs avail [fr], default de → fr (NOT de).
#[test]
fn conf_rule2_beats_present_app_default() {
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["fr"], Some("de")),
        "fr",
        "a rule-2 bare-language fallback dominates a present app_default",
    );
}

// ── Rule-5 edge: empty inputs fall through to app_default / EN_US ────────────

/// DOC: docs/I18N.md:139 — an EMPTY preferred list with a Some app_default falls
/// straight through tiers 1-3 (all loops iterate zero times) to the app default.
/// pref [] vs avail [de-DE], default ja → ja.
#[test]
fn conf_empty_preferred_falls_to_app_default() {
    assert_eq!(
        negotiate_tags(&[], &["de-DE"], Some("ja")),
        "ja",
        "empty preferred → app_default (rule 4)",
    );
}

/// DOC: docs/I18N.md:140 — an EMPTY preferred list with NO app_default falls all
/// the way to the en-US final fallback. pref [] vs avail [de-DE], None → en-US.
#[test]
fn conf_empty_preferred_no_default_falls_to_en_us() {
    assert_eq!(
        negotiate_tags(&[], &["de-DE"], None),
        "en-US",
        "empty preferred + no default → en-US (rule 5)",
    );
}

/// DOC: docs/I18N.md:139 — an EMPTY available list: every tier's find() returns
/// None, so a Some app_default is returned. pref [fr-CA] vs avail [], default de
/// → de.
#[test]
fn conf_empty_available_falls_to_app_default() {
    assert_eq!(
        negotiate_tags(&["fr-CA"], &[], Some("de")),
        "de",
        "empty available → app_default (rule 4)",
    );
}

/// DOC: docs/I18N.md:140 — an EMPTY available list with NO app_default → en-US.
/// pref [fr-CA] vs avail [], None → en-US.
#[test]
fn conf_empty_available_no_default_falls_to_en_us() {
    assert_eq!(
        negotiate_tags(&["fr-CA"], &[], None),
        "en-US",
        "empty available + no default → en-US (rule 5)",
    );
}

/// DOC: docs/I18N.md:140 — both lists empty + no default → en-US.
#[test]
fn conf_both_empty_no_default_is_en_us() {
    assert_eq!(negotiate_tags(&[], &[], None), "en-US");
}

// ── NEG-C11: winner is the canonical available Locale (normalization) ────────

/// DOC: crates/openapp-i18n/src/negotiation.rs:28-31 + docs/CRATES.md:3071 — the
/// returned winner is the ORIGINAL available Locale, already canonical. With a
/// mis-cased/`_`-separated available entry (FR_ca), the negotiated winner's
/// as_bcp47() is the syntactically-canonical fr-CA (lang lower / region UPPER).
#[test]
fn conf_winner_is_canonical_bcp47() {
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["FR_ca", "EN_us"], Some("en-US")),
        "fr-CA",
        "winner is normalized to canonical BCP-47 regardless of input casing",
    );
}

// ── Negative predicate branches (close the rule-2/rule-3 false guards) ───────

/// DOC: crates/openapp-i18n/src/negotiation.rs:68 — Rule 2's `cand.script.is_none()`
/// guard NEGATIVE case: a bare-language-WITH-SCRIPT available tag (zh-Hans) must
/// NOT be accepted as the rule-2 fallback for a regioned preference (zh-CN).
/// With no other match it falls to the app default. pref [zh-CN] vs avail
/// [zh-Hans], default de → de (NOT zh-Hans). This exercises the `is_none()`
/// branch being FALSE, which no existing test drives.
#[test]
fn conf_rule2_rejects_scripted_available_fallback() {
    // Sanity: zh-Hans really does parse with a script and no region.
    let zh_hans = loc("zh-Hans");
    assert_eq!(zh_hans.script(), "Hans", "fixture must carry a script");
    assert_eq!(zh_hans.region(), "", "fixture must carry no region");

    assert_eq!(
        negotiate_tags(&["zh-CN"], &["zh-Hans"], Some("de")),
        "de",
        "rule 2 must reject a script-bearing available tag as a bare fallback",
    );
}

/// DOC: crates/openapp-i18n/src/negotiation.rs:76 — Rule 3's `want.region.is_some()`
/// guard NEGATIVE case: a BARE-language preferred tag (en, no region) must NOT
/// spuriously sibling-match a regioned available (en-GB). With no other match it
/// falls to the app default. pref [en] vs avail [en-GB], default de → de (NOT
/// en-GB).
#[test]
fn conf_bare_pref_does_not_sibling_match_regioned_available() {
    assert_eq!(
        negotiate_tags(&["en"], &["en-GB"], Some("de")),
        "de",
        "a bare-language preference must not trigger rule 3 (want.region is None)",
    );
}

/// DOC: docs/I18N.md:135 ("RFC 4647 lookup with unic-langid matching") — the
/// assignment edge: a rule-3 match for a LOW-priority preference is found only
/// after tiers 1-2 sweep the WHOLE preference list (including the unmatchable
/// high-priority fr-CA). pref [en-AU, fr-CA] vs avail [en-GB], default de →
/// en-GB. A "first preference that matches ANY rule" rewrite would also pick
/// en-GB here, so the tier-precedence is pinned harder by
/// conf_tier_dominates_preference_order above; this case fixes the low-priority
/// rule-3 reachability.
#[test]
fn conf_low_priority_pref_reaches_rule3_after_full_tier_sweep() {
    assert_eq!(
        negotiate_tags(&["en-AU", "fr-CA"], &["en-GB"], Some("de")),
        "en-GB",
        "tiers 1-2 sweep all prefs (fr-CA unmatchable) before tier 3 finds en-GB",
    );
}

/// DOC: docs/I18N.md:135 — runs on parsed langid subtags, not raw bytes. A
/// preferred tag written with mixed casing + `_` separator (FR_ca) exact-matches
/// an available fr-CA, proving negotiation composes with canonicalization rather
/// than byte equality. pref [FR_ca] vs avail [fr-CA] → fr-CA (rule 1).
#[test]
fn conf_matching_is_canonical_not_byte_equality() {
    assert_eq!(
        negotiate_tags(&["FR_ca"], &["fr-CA"], Some("de")),
        "fr-CA",
        "mis-cased preference still exact-matches via canonical langid subtags",
    );
}

// ── NEG-C14: R16 shipped-catalog candidate set (ar-EG → ar via rule 2) ───────

/// DOC: docs/build/Phase5.0-i18n/INDEX.md:314-318 (R16) — v0.1 catalogs are bare
/// language candidates (en/fr/de/ja/ar); a regioned Arabic preference resolves to
/// the bare available ar via rule 2. pref [ar-EG] vs avail [ar, en-US] → ar.
#[test]
fn conf_r16_shipped_catalog_ar_eg_resolves_to_bare_ar() {
    assert_eq!(
        negotiate_tags(&["ar-EG"], &["ar", "en-US"], Some("en-US")),
        "ar",
        "R16: ar-EG falls back to the bare shipped ar catalog (rule 2)",
    );
}

// ── RED WITNESS: multi-sibling determinism HOLE (NEG-C10) ────────────────────

/// DOC: docs/CRATES.md:3268 ("negotiation deterministic across input order
/// permutations") + docs/I18N.md:135 — a SPEC-vs-CODE GAP, pinned RED.
///
/// When a SINGLE preferred tag (en-AU) sibling-matches MULTIPLE available
/// entries within rule tier 3 (en-GB AND en-CA), the production
/// `negotiate` returns whichever sibling appears FIRST in the `available` slice
/// (`avail.iter().find(...)` at negotiation.rs:115 — available-LIST-ORDER, not
/// any canonical tie-break). The CRATES.md:3268 determinism claim carves out NO
/// exception for the multi-sibling case, so the winner MUST be invariant under
/// permuting `available` — but it is not.
///
/// Verified ground truth (cargo, 2026-06-15):
///   negotiate([en-AU], [en-GB, en-CA], None) → "en-GB"
///   negotiate([en-AU], [en-CA, en-GB], None) → "en-CA"
///
/// This is the determinism edge the existing
/// `permutation_determinism_across_rules` DELIBERATELY sidesteps with a single
/// sibling (that test's own comment, lines 304-308, says it "avoids encoding a
/// multi-sibling tie-break the spec does not pin"). This witness pins the gap.
///
/// AP#15: this fails for the RIGHT reason (the two orderings disagree). It
/// greens only when negotiation.rs gains a deterministic tie-break for
/// multiple same-tier matches of one preference (e.g. pick the
/// canonical-tag-min sibling, or document a stable rule). Do NOT weaken this to
/// green; fix the production code.
#[test]
fn red_multi_sibling_negotiation_is_order_dependent() {
    let forward = negotiate_tags(&["en-AU"], &["en-GB", "en-CA"], None);
    let reversed = negotiate_tags(&["en-AU"], &["en-CA", "en-GB"], None);
    assert_eq!(
        forward, reversed,
        "CRATES.md:3268 demands order-independence: en-AU vs two sibling regions \
         (en-GB, en-CA) resolved to {forward} in one available order but {reversed} \
         in the reverse order — the winner depends on available-list order",
    );
}
