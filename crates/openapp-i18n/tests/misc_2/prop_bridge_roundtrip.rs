//! PROPTEST — Q4 bridge invariants over generated well-formed canonical BCP-47
//! tags (`crates/openapp-i18n/src/bridge.rs`; DECISIONS.md Q4:175-209).
//!
//! Generates `lang [+script] [+region] [+variant] [+ -u-/-t-/-x- extension]`
//! tags, each constrained to a shape `openapp_geo::Locale::from_str` ACCEPTS
//! (the in-domain contract — no leading singleton, no stray `-`, valid subtag
//! lengths), then asserts the universal bridge invariants:
//!
//!   (P1) `Display(to_icu_locale(loc)) == loc.as_bcp47()` — icu round-trips the
//!        FULL canonical tag byte-for-byte, extension included (BR-7/BR-10).
//!   (P2) `Display(to_langid(loc))` == the extension-free prefix of
//!        `loc.as_bcp47()` (cut at the first singleton), and that prefix carries
//!        NO `-u-/-t-/-x-` singleton section (BR-1/BR-3/BR-4/BR-5). The prefix
//!        is computed by an INDEPENDENT from-scratch splitter (`expected_prefix`)
//!        — the live `language_identifier_prefix` must match it.
//!   (P3) `to_langid(loc)` output is itself a parse fixpoint (re-parsing the
//!        langid Display yields the same string) — the langid prefix is canonical
//!        (BR-2).
//!   (P4) Neither bridge panics for any geo-parseable tag — totality, the
//!        observable consequence of "infallible by construction" (BR-2/BR-8).
//!
//! The `canonical_tag` generator emits only IN-DOMAIN tags (geo's `from_str`
//! accepts them, icu's `try_from_str` accepts them), so P1's byte-identity claim
//! holds. A SEPARATE `hard_tag` generator (P5) covers the seam-(b) panic class —
//! geo-accepted tags whose STRICT foreign parse fails: a malformed `-u-`/`-t-`
//! extension, a numeric singleton (`en-0-foo`), an extlang (`zh-yue`), a
//! grandfathered tag (`en-GB-oed`), a 4-char primary (`abcd`). Over those, both
//! bridges must be TOTAL (never panic) and degrade exactly as the production code
//! does — to the bare language, else `und` — re-derived by an INDEPENDENT oracle.
//!
//! This module touches NO signals runtime — no `on_main()` needed.

use openapp_geo::Locale;
use openapp_i18n::bridge::{to_icu_locale, to_langid};
use proptest::prelude::*;
use unic_langid::LanguageIdentifier;

// ───────────────────────────────────────────────────────────────────────────
// INDEPENDENT ORACLE: the extension-free language-identifier prefix of a tag,
// re-implemented from scratch (does NOT call the SUT). Cut at the first SINGLETON
// subtag — a 1-char subtag at a NON-primary boundary (the -u-/-t-/-x- marker).
// ───────────────────────────────────────────────────────────────────────────
fn expected_prefix(tag: &str) -> &str {
    let mut start = 0usize;
    for (idx, part) in tag.split('-').enumerate() {
        // `idx > 0` ⇒ not the primary subtag; a length-1 subtag is a singleton.
        if idx > 0 && part.len() == 1 {
            // Cut at the `-` preceding this singleton.
            return &tag[..start - 1];
        }
        start += part.len() + 1; // +1 for the `-` delimiter
    }
    tag
}

// ───────────────────────────────────────────────────────────────────────────
// GENERATORS — each component constrained to a shape geo's from_str accepts.
// We emit canonical CASING directly (lower lang / Title script / UPPER region /
// lower extension) so the generated string equals `as_bcp47()`; the invariants
// are nonetheless re-derived from `as_bcp47()` (P1/P2) so they hold regardless.
// ───────────────────────────────────────────────────────────────────────────

/// Primary language: 2*3 lowercase ALPHA (the common ISO 639 shapes).
fn lang() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z]{2}".prop_map(String::from),
        "[a-z]{3}".prop_map(String::from),
    ]
}

/// Optional script: 4 ALPHA, Titlecased.
fn script() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[a-z][a-z][a-z][a-z]".prop_map(|s: String| {
        let mut c = s.chars();
        let head = c.next().unwrap().to_ascii_uppercase();
        format!("{head}{}", c.as_str())
    }))
}

/// Optional region: 2 ALPHA UPPER, or 3 DIGIT numeric.
fn region() -> impl Strategy<Value = Option<String>> {
    prop::option::of(prop_oneof![
        "[a-z]{2}".prop_map(|s: String| s.to_ascii_uppercase()),
        "[0-9]{3}".prop_map(String::from),
    ])
}

/// Optional variant: 5*8 ALPHANUM, or DIGIT + 3 ALPHANUM (lowercased) — a
/// MULTI-char subtag that must NOT trigger a singleton cut.
fn variant() -> impl Strategy<Value = Option<String>> {
    prop::option::of(prop_oneof![
        "[a-z0-9]{5,8}".prop_map(|s: String| s.to_ascii_lowercase()),
        "[0-9][a-z0-9]{3}".prop_map(|s: String| s.to_ascii_lowercase()),
    ])
}

/// Optional extension/privateuse section, constrained to a WELL-FORMED grammar
/// that BOTH geo's lenient `from_str` AND `icu_locale::Locale::try_from_str`
/// accept (the in-domain contract: the bridge's "infallible by construction"
/// claim holds for tags whose extension section is grammatically valid):
///   - `-u-<2alnum-key>-<3..8 alnum value>` (one or two keyword pairs), or
///   - `-x-<1..8 alnum>` privateuse payload.
///
/// `-t-` (transform) is exercised by the deterministic `cov_bridge_prefix.rs`
/// (literal `fr-t-de`); its RFC-6497 `tlang`/`tfield` grammar is awkward to
/// generate reliably, and a MALFORMED `-t-`/`-u-` payload that geo accepts but
/// icu rejects is pinned separately by `red_to_icu_locale_panics_on_*`. Keeping
/// this generator in-domain means a generation that geo *or* icu rejects is a
/// flagged test failure, not silent skipping.
fn extension() -> impl Strategy<Value = Option<String>> {
    // Real CLDR `-u-` keyword pairs (the extensions the product actually emits)
    // plus combinations, all of which icu accepts. Generating arbitrary `-u-`
    // payloads would stray out of icu's stricter keyword grammar (the leniency
    // gap pinned by red_to_icu_locale_panics_on_geo_accepted_malformed_extension).
    let unicode_one = prop_oneof![
        Just("u-ca-gregory"),
        Just("u-nu-latn"),
        Just("u-nu-arab"),
        Just("u-co-phonebk"),
        Just("u-hc-h23"),
    ]
    .prop_map(String::from);
    let unicode_two = prop_oneof![Just("u-ca-gregory-nu-latn"), Just("u-ca-buddhist-nu-thai"),]
        .prop_map(String::from);
    // Privateuse: 1..8 alnum payload (geo + icu both accept this shape).
    let privateuse = "[a-z0-9]{1,8}".prop_map(|p: String| format!("x-{}", p.to_ascii_lowercase()));
    prop::option::of(prop_oneof![unicode_one, unicode_two, privateuse])
}

prop_compose! {
    fn canonical_tag()(
        l in lang(),
        s in script(),
        r in region(),
        v in variant(),
        e in extension(),
    ) -> String {
        let mut tag = l;
        if let Some(s) = s { tag.push('-'); tag.push_str(&s); }
        if let Some(r) = r { tag.push('-'); tag.push_str(&r); }
        if let Some(v) = v { tag.push('-'); tag.push_str(&v); }
        if let Some(e) = e { tag.push('-'); tag.push_str(&e); }
        tag
    }
}

// ───────────────────────────────────────────────────────────────────────────
// SEAM-(b) HARD TAGS — geo accepts them but the STRICT foreign parsers reject
// the full tag. The bridges must be TOTAL over these (never panic). Covers:
//   - a MALFORMED `-u-`/`-t-` extension whose payload icu's RFC-6067/6497 grammar
//     rejects (a single-char `-u-` attribute, a bad `-t-` first subtag, a numeric
//     singleton `-0-`),
//   - an extlang (`zh-yue`), a grandfathered tag (`en-GB-oed`), a 4-char primary
//     (`abcd`) — none of which `LanguageIdentifier`/`icu_locale` accept even
//     after extension stripping.
// ───────────────────────────────────────────────────────────────────────────
fn hard_tag() -> impl Strategy<Value = String> {
    // A malformed `-u-` payload: a single 1-char attribute icu rejects, on a
    // generated lang(+region) prefix. `prefix-u-<1 alnum>`.
    let malformed_u = (lang(), prop::option::of(region()), "[a-z0-9]").prop_map(
        |(l, r, attr): (String, Option<Option<String>>, String)| {
            let mut t = l;
            if let Some(Some(r)) = r {
                t.push('-');
                t.push_str(&r);
            }
            format!("{t}-u-{attr}")
        },
    );
    // A malformed `-t-` first subtag (icu rejects a non-tlang/tfield head).
    let malformed_t = lang().prop_map(|l| format!("{l}-t-dp3"));
    // A numeric singleton section `-0-foo` (icu rejects digit singletons).
    let numeric_singleton = lang().prop_map(|l| format!("{l}-0-foo"));
    prop_oneof![
        malformed_u,
        malformed_t,
        numeric_singleton,
        Just("zh-yue".to_string()),    // extlang
        Just("en-GB-oed".to_string()), // grandfathered
        Just("abcd".to_string()),      // 4-char primary
    ]
}

/// INDEPENDENT oracle for the bridges' total fallback (does NOT call the SUT):
/// the language identifier the bridge degrades to for a hard tag, computed the
/// way production does — prefix, else bare language, else `und`. Returns the
/// expected `to_langid`/`to_icu_locale` Display (they agree on these tags since
/// the fallback drops the extension).
fn expected_total(stored: &str, bare_lang: &str) -> String {
    let prefix = expected_prefix(stored);
    // Prefix that parses (e.g. `en` from `en-u-a`)?
    if prefix != stored && prefix.parse::<LanguageIdentifier>().is_ok() {
        return prefix.to_string();
    }
    // The whole tag's prefix == the tag but it still doesn't parse (extlang /
    // grandfathered): bare language, else `und`.
    if bare_lang.parse::<LanguageIdentifier>().is_ok() {
        return bare_lang.to_string();
    }
    "und".to_string()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// (P1)+(P4) icu side: round-trips the full canonical tag byte-for-byte and
    /// never panics.
    #[test]
    fn prop_icu_roundtrips_full_tag(tag in canonical_tag()) {
        let loc: Locale = tag.parse()
            .map_err(|e| TestCaseError::fail(format!("generated tag {tag:?} must parse: {e}")))?;
        let stored = loc.as_bcp47().to_string();
        prop_assert_eq!(
            to_icu_locale(&loc).to_string(),
            stored,
            "to_icu_locale must Display to the full canonical tag",
        );
    }

    /// (P2)+(P3)+(P4) langid side: Display equals the independently-computed
    /// extension-free prefix, carries no singleton section, is a parse fixpoint,
    /// and never panics.
    #[test]
    fn prop_langid_equals_independent_prefix(tag in canonical_tag()) {
        let loc: Locale = tag.parse()
            .map_err(|e| TestCaseError::fail(format!("generated tag {tag:?} must parse: {e}")))?;
        let stored = loc.as_bcp47().to_string();
        let oracle = expected_prefix(&stored).to_string();

        let via_langid = to_langid(&loc).to_string();
        // (P2) live SUT matches the from-scratch oracle, byte-for-byte.
        prop_assert_eq!(
            via_langid.clone(), oracle,
            "to_langid prefix must equal the independent extension-free prefix of {}",
            stored,
        );
        // (P2) no singleton section survived.
        prop_assert!(
            !via_langid.contains("-u-")
                && !via_langid.contains("-t-")
                && !via_langid.contains("-x-")
                && !via_langid.ends_with("-u")
                && !via_langid.ends_with("-t")
                && !via_langid.ends_with("-x"),
            "langid prefix {via_langid:?} must carry no -u-/-t-/-x- section",
        );
        prop_assert!(!via_langid.is_empty(), "langid prefix must be non-empty");
        // (P3) the langid prefix is a parse fixpoint (canonical).
        let reparsed: LanguageIdentifier = via_langid.parse()
            .map_err(|e| TestCaseError::fail(format!("langid prefix {via_langid:?} must reparse: {e}")))?;
        prop_assert_eq!(
            reparsed.to_string(), via_langid,
            "to_langid output must be a parse fixpoint",
        );
    }

    /// Cross-check: the icu Display always BEGINS with the langid prefix (both
    /// bridges agree on the language/script/region subtags — no asymmetric
    /// re-canonicalization), and they are EQUAL exactly when the tag is
    /// extension-free.
    #[test]
    fn prop_directions_agree_on_prefix(tag in canonical_tag()) {
        let loc: Locale = tag.parse()
            .map_err(|e| TestCaseError::fail(format!("generated tag {tag:?} must parse: {e}")))?;
        let via_langid = to_langid(&loc).to_string();
        let via_icu = to_icu_locale(&loc).to_string();
        prop_assert!(
            via_icu.starts_with(&via_langid),
            "icu Display {via_icu:?} must begin with langid prefix {via_langid:?}",
        );
        let stored = loc.as_bcp47();
        let extension_free = expected_prefix(stored) == stored;
        if extension_free {
            prop_assert_eq!(
                via_langid, via_icu,
                "extension-free tag: both bridges Display identically",
            );
        }
    }

    /// (P5) SEAM-(b) TOTALITY — for a geo-accepted tag the STRICT foreign parsers
    /// reject, NEITHER bridge panics, and BOTH degrade to the language identifier
    /// the independent oracle computes (prefix → bare language → `und`). Covers
    /// the whole panic class (malformed extension, numeric singleton, extlang,
    /// grandfathered, 4-char primary), not just the pinned literals in
    /// red_bridge_icu_infallibility_gap.rs.
    #[test]
    fn prop_bridges_total_on_hard_tags(tag in hard_tag()) {
        let loc: Locale = tag.parse()
            .map_err(|e| TestCaseError::fail(format!("hard tag {tag:?} must parse via geo: {e}")))?;
        let stored = loc.as_bcp47().to_string();
        let want = expected_total(&stored, loc.language());

        // Neither call panics (totality); both Display to the oracle's fallback.
        let via_langid = to_langid(&loc).to_string();
        let via_icu = to_icu_locale(&loc).to_string();
        prop_assert_eq!(
            &via_langid, &want,
            "to_langid({:?}) must be TOTAL and degrade to {:?}", stored, want,
        );
        prop_assert_eq!(
            &via_icu, &want,
            "to_icu_locale({:?}) must be TOTAL and degrade to {:?}", stored, want,
        );
        // The fallback dropped every extension section.
        prop_assert!(
            !via_icu.contains("-u-") && !via_icu.contains("-t-")
                && !via_icu.contains("-x-") && !via_icu.contains("-0-"),
            "the total fallback must carry no extension section, got {via_icu:?}",
        );
    }
}
