//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  COVERAGE SEAM (is_red = false) — GREEN executable spec for C1            ║
//! ║  RFC 4647 locale negotiation. Greenfield: the production mechanism does   ║
//! ║  not exist yet, so a clean behavioral RED is INFEASIBLE (it would be a    ║
//! ║  compile error, not a right-reason assertion failure). Per the Coverage  ║
//! ║  allowance in docs/build/WORKFLOW_PLANNING_GUIDE.md this ships a          ║
//! ║  mutation-resistant GREEN seam instead of an INTENTIONAL-RED witness.    ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! # Witness for Phase5.0-i18n card **C1** (locale-core)
//!
//! Entry **C1** of `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` (§8 cluster table)
//! — the RFC 4647 lookup half of locale-core. This seam pins the **negotiation
//! contract** as an executable specification so the production
//! `openapp-i18n::negotiation::negotiate` (landing in card **p5i18n-03**) is
//! checked against a frozen reference table the instant it compiles.
//!
//! ## Why a coverage seam, not an INTENTIONAL-RED witness
//!
//! The band-aid-immune observable is *"the returned geo `Locale`'s
//! `as_bcp47()` literal"* (DECISIONS.md Q1: geo `Locale` is the carrier;
//! Q4: negotiation re-wraps the winner into that type). But **neither
//! `openapp_geo::Locale` nor `openapp_i18n::negotiation` exists today** — geo
//! has no `locale.rs` (`crates/openapp-geo/src/lib.rs:50-57` exports
//! Affine..WidgetId, no `Locale`) and `openapp-i18n/src/lib.rs` is the 8-line
//! Phase-0 placeholder. A test calling the real API would fail to **compile**,
//! not fail an assertion — which the doctrine forbids as a proxy RED
//! ("fails at a compile error" is NOT right-reason RED). So per the Coverage
//! allowance this is `is_red = false`: a GREEN seam over a **local reference
//! model** that encodes the five spec rules, behaviorally frozen.
//!
//! ## What this pins (band-aid-immune observable: the `as_bcp47()` string)
//!
//! The five RFC 4647 lookup rules, in priority order, are spelled out at
//! **docs/I18N.md:134-139** and the headline case at **docs/CRATES.md:3132**:
//!
//! 1. **Exact match** — `fr-CA` requested, `fr-CA` available → `fr-CA`.
//! 2. **Language-region fallback** — `fr-CA` requested, `fr` available → `fr`.
//! 3. **Same-language sibling region** — `en-AU` requested, `en-GB` available
//!    → `en-GB` (I18N.md:138 uses `en-AU` req / `en-GB` avail).
//! 4. **App default** — no language match at all → the app's configured
//!    default locale.
//! 5. **`en-US` final fallback** — no match and no app default → `en-US`.
//!
//! Plus the **CRATES.md:3132 headline**: preferred `[fr-CA, fr-FR, en]` vs
//! available `[fr-FR, en-US]` resolves to **`fr-FR`** (the first preferred
//! entry that finds *any* match — `fr-CA` misses both exact and language
//! fallback because only `fr-FR` is available; `fr-FR` then matches exactly).
//!
//! Plus **permutation-determinism** (CRATES.md:3132 / I18N.md:134
//! "negotiation deterministic across input order permutations"): for a fixed
//! preference list the winner is invariant under reordering of the **available**
//! list. This seam proves it **exhaustively** over every permutation of the
//! available list (the lists are tiny — ≤ 4! orderings), which is strictly
//! stronger than a sampled proptest and needs **no extra dev-dependency**
//! (keeps the witness compiling before C0 rewrites the dead `icu_*=1.5` /
//! `unic-langid` pin block at root `Cargo.toml:230-241`).
//!
//! ## The mutation that flips this RED (mutation-resistance contract)
//!
//! Any of these edits to the reference model below MUST turn this test RED —
//! that is what makes the seam load-bearing rather than tautological:
//! - **Drop / reorder any of the five rules** (e.g. skip the language-region
//!   fallback so `fr-CA` req / `fr` avail returns the app default) → the
//!   `region_fallback` case fails.
//! - **Change tie-break to last-match-wins** instead of first-preference-wins
//!   → the CRATES.md:3132 case returns `en-US` instead of `fr-FR`.
//! - **Make the lookup order-sensitive** (return the *first available* that
//!   matches *any* preference, rather than honoring preference priority) →
//!   `permutation_determinism` fails on a reordered `available`.
//! - **Botch BCP-47 normalization** (e.g. emit `fr-fr` instead of `fr-FR`) →
//!   every `as_bcp47()` literal assertion fails.
//!
//! ## Production hand-off (greenability — DECISIONS.md Q1/Q4, BLAST §8 C1)
//!
//! When card **p5i18n-03** lands `crates/openapp-i18n/src/negotiation.rs`, the
//! five rules move from the local `model` module here onto the real
//! `unic_langid::LanguageIdentifier` lookup that re-wraps the winner into
//! `openapp_geo::Locale` (Q4). The **execution-time edit** is mechanical:
//! delete `mod model`, add `use openapp_geo::Locale;` +
//! `use openapp_i18n::negotiation::negotiate;`, and re-point `negotiate_tags`
//! at the production fn. The assertion table — the spec — does not move. If
//! the production fn disagrees with this table, THIS test fails: that is the
//! AP#15 band-aid-immunity (it asserts the real `as_bcp47()` string, never a
//! return-code / trace / `NextWake` proxy) and the greenability trace
//! (the planned `negotiation.rs` mechanism reproduces exactly these five
//! rules over `unic-langid`, so it *can* green this table).
//!
//! ## DO NOT
//!
//! Do **NOT** `#[ignore]`, delete, weaken, or invert this seam, and do **NOT**
//! relax the `model` rules to make a future production diff pass — green it by
//! making `negotiation.rs` honor the table. AP#18 revert-replay: once
//! re-pointed at production, reverting the negotiation wiring must re-break
//! this test.
//!
//! ## Registry
//!
//! Phase index: `docs/build/Phase5.0-i18n/INDEX.md` (card C1 / p5i18n-03).
//! Companion carried witness: `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs`.

// ───────────────────────────────────────────────────────────────────────────
// RETARGETED ONTO PRODUCTION (p5i18n-03).
//
// The local `mod model` reference scaffold was DELETED at execution time per the
// header recipe; `negotiate_tags` now drives the real
// `openapp_i18n::negotiation::negotiate` over the production geo `Locale`. The
// frozen spec table below did not move — it is now a live behavioral assertion
// against the production five-rule lookup (AP#18: reverting/reordering a rule in
// `negotiation.rs` re-REDs this file).
// ───────────────────────────────────────────────────────────────────────────
use openapp_geo::Locale;
use openapp_i18n::negotiation::negotiate;

/// Thin harness: parse BCP-47 string lists into the production geo `Locale`,
/// negotiate via the production lookup, and return the winner's canonical tag.
/// Mis-cased inputs (e.g. `FR_ca`) are normalized by `Locale::from_str` exactly
/// as a real caller's tags would be (the witnessed `winner_is_canonical_bcp47`
/// case feeds `FR_ca` / `EN_us`).
fn negotiate_tags(preferred: &[&str], available: &[&str], app_default: Option<&str>) -> String {
    fn parse(tag: &str) -> Locale {
        // The witnessed inputs use `_` as well as `-` separators (BCP-47 allows
        // either as a user/OS spelling); normalize to `-` so the production
        // `FromStr` (which splits on `-`) canonicalizes them.
        tag.replace('_', "-")
            .parse::<Locale>()
            .unwrap_or_else(|e| panic!("witnessed tag {tag:?} must parse: {e}"))
    }
    let pref: Vec<Locale> = preferred.iter().map(|t| parse(t)).collect();
    let avail: Vec<Locale> = available.iter().map(|t| parse(t)).collect();
    let def = app_default.map(parse);
    negotiate(&pref, &avail, def.as_ref())
        .as_bcp47()
        .to_string()
}

// ── Rule-by-rule spec table (asserts the `as_bcp47()` literal) ──────────────

#[test]
fn crates_md_3132_headline_case() {
    // docs/CRATES.md:3132 — the published headline negotiation example.
    // preferred [fr-CA, fr-FR, en] vs available [fr-FR, en-US] → fr-FR.
    // (fr-CA misses both rule 1 and rule 2 because only fr-FR is available;
    //  fr-FR then matches exactly under rule 1.)
    assert_eq!(
        negotiate_tags(
            &["fr-CA", "fr-FR", "en"],
            &["fr-FR", "en-US"],
            Some("en-US")
        ),
        "fr-FR",
    );
}

#[test]
fn rule1_exact_match() {
    // I18N.md:135 — exact match. fr-CA requested, fr-CA available → fr-CA.
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["fr-CA", "en-US"], Some("en-US")),
        "fr-CA",
    );
}

#[test]
fn rule2_language_region_fallback() {
    // I18N.md:136 — language match with region fallback.
    // fr-CA requested, fr available → fr.
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["fr", "en-US"], Some("en-US")),
        "fr",
    );
}

#[test]
fn rule3_same_language_sibling_region() {
    // I18N.md:137 — same-language sibling region.
    // en-AU requested, en-GB available → en-GB.
    assert_eq!(
        negotiate_tags(&["en-AU"], &["en-GB", "fr-FR"], Some("fr-FR")),
        "en-GB",
    );
}

#[test]
fn rule4_app_default() {
    // I18N.md:138 — app default locale, when no language matches at all.
    // ja requested, only de/fr available, app default = de-DE → de-DE.
    assert_eq!(
        negotiate_tags(&["ja"], &["de-DE", "fr-FR"], Some("de-DE")),
        "de-DE",
    );
}

#[test]
fn rule5_en_us_final_fallback() {
    // I18N.md:139 — en-US as the final fallback when nothing matches and no
    // app default is configured.
    assert_eq!(negotiate_tags(&["ja"], &["de-DE", "fr-FR"], None), "en-US");
}

#[test]
fn rule_priority_exact_beats_fallback() {
    // Rule ordering is load-bearing: when BOTH an exact match and a
    // language-only fallback are available, the exact match (rule 1) wins.
    // fr-CA requested, [fr, fr-CA] available → fr-CA (NOT fr).
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["fr", "fr-CA"], Some("en-US")),
        "fr-CA",
    );
}

#[test]
fn rule_tier_beats_preference_order() {
    // Rule tier dominates preference order: a STRONGER rule for a
    // lower-priority preference beats a WEAKER rule for a higher-priority one.
    // preferred [fr-CA, de] vs available [de, fr]:
    //   - rule 1 (exact) sweeps all preferences: fr-CA has no exact (only fr,
    //     de present); de DOES exact-match de → rule 1 returns `de`.
    // So the exact match for the lower-priority `de` wins over `fr-CA`'s mere
    // rule-2 language fallback to `fr`. This pins "rules are tried tier-by-tier
    // across the whole preference list", which is the RFC 4647 lookup shape.
    assert_eq!(
        negotiate_tags(&["fr-CA", "de"], &["de", "fr"], Some("en-US")),
        "de",
    );
}

#[test]
fn preference_order_breaks_ties_within_a_tier() {
    // Within ONE rule tier, the higher-priority preference wins.
    // preferred [fr-CA, de-AT] vs available [fr, de]: both resolve only at
    // rule 2 (language-region fallback) — fr-CA→fr and de-AT→de. fr-CA is
    // listed first, so `fr` wins. Reversing the preference order would yield
    // `de` — that is the mutation tripwire for dropped preference priority.
    assert_eq!(
        negotiate_tags(&["fr-CA", "de-AT"], &["fr", "de"], Some("en-US")),
        "fr",
    );
}

// ── Permutation-determinism (exhaustive over `available` orderings) ─────────

/// All permutations of a slice (Heap's algorithm), for the exhaustive
/// determinism check. The available lists here are ≤ 4 entries (≤ 24 orders),
/// so exhaustive enumeration is cheap and STRICTLY STRONGER than a sampled
/// proptest — every reordering is checked, not a random subset.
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

#[test]
fn permutation_determinism_headline() {
    // CRATES.md:3132 / I18N.md:134 — "negotiation deterministic across input
    // order permutations." The winner must be invariant under EVERY reordering
    // of the available list, for a fixed preference list.
    let preferred = ["fr-CA", "fr-FR", "en"];
    let available = ["fr-FR", "en-US", "de-DE"];
    let app_default = Some("en-US");

    let expected = negotiate_tags(&preferred, &available, app_default);
    assert_eq!(expected, "fr-FR", "baseline order must resolve to fr-FR");

    for perm in permutations(&available) {
        let perm_refs: Vec<&str> = perm.to_vec();
        let got = negotiate_tags(&preferred, &perm_refs, app_default);
        assert_eq!(
            got, expected,
            "negotiation must be order-independent over `available`; \
             order {perm_refs:?} produced {got} but baseline is {expected}",
        );
    }
}

#[test]
fn permutation_determinism_across_rules() {
    // Determinism must hold even when the winning rule is a fallback, not an
    // exact match: en-AU req vs {en-GB, en-CA, fr} — both en-GB and en-CA are
    // sibling regions (rule 3); the result must be STABLE under reordering
    // (preference priority + rule priority pick one deterministically, here the
    // first available sibling-region in canonical preference resolution).
    let preferred = ["en-AU"];
    let app_default = Some("fr-FR");

    // Use a single sibling so the winner is unambiguous and the property is a
    // clean order-independence check (avoids encoding a multi-sibling tie-break
    // the spec does not pin).
    let available = ["en-GB", "fr-FR", "de-DE"];
    let expected = negotiate_tags(&preferred, &available, app_default);
    assert_eq!(expected, "en-GB");

    for perm in permutations(&available) {
        let perm_refs: Vec<&str> = perm.to_vec();
        let got = negotiate_tags(&preferred, &perm_refs, app_default);
        assert_eq!(got, expected, "order {perm_refs:?} drifted to {got}");
    }
}

// ── Canonicalization observable (the `as_bcp47()` literal is normalized) ────

#[test]
fn winner_is_canonical_bcp47() {
    // The returned tag is syntactically canonical regardless of how the
    // available entry was written (rfc 5646 casing: lang lower / script Title /
    // region UPPER). `FR_ca` available, `fr-CA` requested → `fr-CA`. This is
    // the mutation tripwire for botched normalization.
    assert_eq!(
        negotiate_tags(&["fr-CA"], &["FR_ca", "EN_us"], Some("en-US")),
        "fr-CA",
    );
}
