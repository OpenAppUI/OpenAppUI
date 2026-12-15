//! §17 CONFORMANCE — Q4 `Locale` ↔ `langid`/`icu_locale` bridges
//! (`crates/openapp-i18n/src/bridge.rs`; ARCHITECTURE.md §17 line 6694;
//! DECISIONS.md Q4 lines 175–209).
//!
//! ONE GREEN `#[test]` per documented bridge contract (BR-1 … BR-10), each
//! carrying a `/// DOC:` spec anchor and asserting the **behavioral
//! consequence** through the public (test-exposed) seam
//! `openapp_i18n::bridge::{to_langid, to_icu_locale}` driven over a real
//! `openapp_geo::Locale`. No private field is read; every contract is observed
//! via the foreign value's `Display` (exact byte-for-byte strings) and via
//! `Locale`'s own public accessors.
//!
//! This is the SPEC-ANCHOR conformance layer. It complements (does NOT
//! duplicate) `spec_p5i18n_q4_bridges_roundtrip.rs` — that file is the
//! table-driven byte-identity roundtrip seam; this file pins the discrete
//! per-contract claims (extension-strip vs extension-preserve, infallibility,
//! the canonical-tag-as-sole-source contract, the cfg-dual visibility) one test
//! at a time, citing each `bridge.rs` doc anchor.
//!
//! All ground-truth strings below were derived empirically against the live
//! geo + bridge pipeline (stable 1.96) and are asserted EXACTLY — never
//! substring/contains, never case-insensitive.

use openapp_geo::Locale;
use openapp_i18n::bridge::{to_icu_locale, to_langid};

/// Parse a well-formed canonical tag into the production geo `Locale`. A tag in
/// these tests is RFC 5646 well-formed, so the parse must succeed.
fn loc(tag: &str) -> Locale {
    tag.parse::<Locale>()
        .unwrap_or_else(|e| panic!("test tag {tag:?} must parse via Locale::from_str: {e}"))
}

// ── BR-1 — to_langid bridges to a langid prefix; extension-free ⇒ byte-identical ──

/// DOC: bridge.rs:41-53 — `to_langid` re-parses ONLY the
/// language-script-region(-variant) prefix; for an extension-FREE tag its
/// `Display` equals `loc.as_bcp47()` byte-for-byte (the langid prefix of a
/// canonical tag is itself canonical). (ARCHITECTURE.md §17:6694; DECISIONS.md
/// Q4:182.)
#[test]
fn conf_br1_langid_extension_free_is_byte_identical() {
    // Every shipped + script/region/variant tag (no -u-/-t-/-x- section) must
    // round-trip the FULL tag through the fluent-side bridge.
    for tag in [
        "en",
        "fr",
        "de",
        "ja",
        "ar",
        "en-US",
        "sr-Cyrl-RS",
        "zh-Hant",
        "de-CH-1996",
        "es-419",
        "ca-ES-valencia",
    ] {
        let l = loc(tag);
        assert_eq!(
            to_langid(&l).to_string(),
            l.as_bcp47(),
            "to_langid({tag:?}).to_string() must equal as_bcp47() for an extension-free tag",
        );
    }
}

/// DOC: bridge.rs:48-53 — for an extension-BEARING tag `to_langid` `Display`s to
/// the extension-STRIPPED prefix (the fluent-relevant identifier). The `-u-`,
/// `-t-`, and `-x-` sections are dropped before the parse because
/// `LanguageIdentifier` (0.9) has no extension field (bridge.rs:45-47).
#[test]
fn conf_br1_langid_strips_extension_to_prefix() {
    // (input tag, expected extension-stripped langid prefix) — exact strings.
    for (tag, expected_prefix) in [
        ("en-u-nu-arab", "en"),                  // -u- unicode extension
        ("fr-t-de", "fr"),                       // -t- transform extension
        ("zh-Hant-x-private", "zh-Hant"),        // -x- privateuse
        ("de-DE-u-ca-gregory", "de-DE"),         // -u- with a keyword
        ("de-DE-u-ca-gregory-nu-latn", "de-DE"), // -u- with two keywords
        ("en-GB-u-ca-gregory", "en-GB"),
    ] {
        let l = loc(tag);
        let via_langid = to_langid(&l).to_string();
        assert_eq!(
            via_langid, expected_prefix,
            "to_langid({tag:?}) must Display to the extension-stripped prefix {expected_prefix:?}",
        );
        // The dual: the stripped form carries NO singleton section at all.
        assert!(
            !via_langid.contains("-u-")
                && !via_langid.contains("-t-")
                && !via_langid.contains("-x-"),
            "to_langid({tag:?}) must not carry any -u-/-t-/-x- section, got {via_langid:?}",
        );
    }
}

// ── BR-2 — to_langid is infallible by construction (no panic for canonical) ──

/// DOC: bridge.rs:21-24 + :49-50 — `to_langid` is infallible by construction
/// (the langid prefix of a canonical geo `Locale` tag is itself canonical and
/// always parses); the `.unwrap_or_else(|e| panic!(...))` path (bridge.rs:76-84)
/// is unreachable. Behavioral consequence: NO canonical geo `Locale` makes
/// `to_langid` panic — assert it returns normally for the whole witnessed set.
#[test]
fn conf_br2_langid_infallible_for_every_canonical_locale() {
    for tag in [
        "en",
        "fr",
        "de",
        "ja",
        "ar",
        "en-US",
        "sr-Cyrl-RS",
        "zh-Hant-x-private",
        "en-u-nu-arab",
        "fr-t-de",
        "de-DE-u-ca-gregory",
        "de-DE-u-ca-gregory-nu-latn",
        "es-419",
        "de-CH-1996",
        "ca-ES-valencia",
    ] {
        let l = loc(tag);
        // The langid prefix must be non-empty and itself a parse fixpoint (the
        // observable consequence of "infallible by construction").
        let prefix = to_langid(&l).to_string();
        assert!(
            !prefix.is_empty(),
            "langid prefix for {tag:?} must be non-empty"
        );
        assert_eq!(
            prefix
                .parse::<unic_langid::LanguageIdentifier>()
                .unwrap()
                .to_string(),
            prefix,
            "the langid prefix {prefix:?} must be a parse fixpoint (canonical ⇒ never panics)",
        );
    }
}

// ── BR-7 — to_icu_locale preserves the FULL tag incl. -u-ca-gregory ──

/// DOC: bridge.rs:112-118 — `to_icu_locale` re-parses the FULL canonical tag via
/// `IcuLocale::try_from_str`, PRESERVING the `-u-ca-gregory` Unicode extension;
/// its `Display` equals `loc.as_bcp47()` byte-for-byte, extension included.
/// (DECISIONS.md Q4:184.)
#[test]
fn conf_br7_icu_preserves_full_tag_byte_identically() {
    for tag in [
        "en",
        "en-US",
        "sr-Cyrl-RS",
        "de-CH-1996",
        "es-419",
        "zh-Hant-x-private",  // icu carries privateuse too
        "de-DE-u-ca-gregory", // the headline Q4 extension
        "en-GB-u-ca-gregory",
        "en-u-nu-arab",
        "fr-t-de",
    ] {
        let l = loc(tag);
        assert_eq!(
            to_icu_locale(&l).to_string(),
            l.as_bcp47(),
            "to_icu_locale({tag:?}).to_string() must equal as_bcp47() byte-for-byte",
        );
    }
}

/// DOC: bridge.rs:117-118 — the `-u-ca-gregory` keyword survives the icu bridge
/// in its exact form (not rewritten to `greg`, not re-ordered) AND a SECOND
/// `-u-` keyword preserves its ordering. Pins bug-hypothesis "icu re-emits the
/// extension in a different keyword order or normalizes `gregory`→`greg`".
#[test]
fn conf_br7_icu_extension_keyword_order_and_spelling_preserved() {
    let one = loc("de-DE-u-ca-gregory");
    assert_eq!(
        to_icu_locale(&one).to_string(),
        "de-DE-u-ca-gregory",
        "single -u- keyword must survive verbatim (no gregory->greg rewrite)",
    );
    let two = loc("de-DE-u-ca-gregory-nu-latn");
    assert_eq!(
        to_icu_locale(&two).to_string(),
        "de-DE-u-ca-gregory-nu-latn",
        "two -u- keywords must survive in their stored order (ca before nu)",
    );
}

// ── #11 — the foreign types CANONICALIZE order; byte-identity is narrowed ──

/// DOC: bridge.rs:14-23 (#11 byte-identity narrowing) — `unic_langid` reorders
/// MULTIPLE variant subtags into its own canonical order, so `to_langid` of a
/// multi-variant tag does NOT Display to the input verbatim. The geo carrier
/// stores `sl-rozaj-biske` (input order); the langid bridge re-emits the
/// canonical `sl-biske-rozaj`. The byte-stable claim holds for the lang/script/
/// region prefix (here `sl`), NOT for the variant suffix order. This pins that
/// the doc no longer overclaims raw `== as_bcp47()` for multi-variant tags.
#[test]
fn conf_br1_langid_canonicalizes_multi_variant_order() {
    let l = loc("sl-rozaj-biske");
    // Geo stored the input order (permissive carrier).
    assert_eq!(
        l.as_bcp47(),
        "sl-rozaj-biske",
        "geo stores the multi-variant tag in input order (permissive carrier)",
    );
    // unic-langid re-orders the variants → its canonical order; NOT == as_bcp47().
    assert_eq!(
        to_langid(&l).to_string(),
        "sl-biske-rozaj",
        "to_langid re-emits unic-langid's canonical variant order (biske before \
         rozaj), so the bridge is prefix-stable but NOT byte-identical for a \
         multi-variant tag",
    );
    // The language/script/region PREFIX (here `sl`) is preserved.
    assert!(
        to_langid(&l).to_string().starts_with("sl"),
        "the language prefix survives the variant reordering",
    );
}

/// DOC: bridge.rs:14-23 (#11 byte-identity narrowing) — `icu_locale` reorders the
/// extension-singleton SECTIONS into its own canonical order (`t` before `u`), so
/// `to_icu_locale` of a tag carrying BOTH a `-u-` and a `-t-` section does NOT
/// Display to the input verbatim. geo stores `en-u-ca-gregory-t-en` (input
/// order); icu re-emits `en-t-en-u-ca-gregory`. Pins that the doc's byte-identity
/// claim is narrowed to the prefix, not the multi-extension section order.
#[test]
fn conf_br7_icu_canonicalizes_extension_section_order() {
    let l = loc("en-u-ca-gregory-t-en");
    // Geo stored the input section order.
    assert_eq!(
        l.as_bcp47(),
        "en-u-ca-gregory-t-en",
        "geo stores the multi-extension tag in input order (permissive carrier)",
    );
    // icu re-orders the sections (transform `-t-` before unicode `-u-`).
    assert_eq!(
        to_icu_locale(&l).to_string(),
        "en-t-en-u-ca-gregory",
        "to_icu_locale re-emits icu's canonical section order (-t- before -u-), so \
         the bridge is prefix-stable but NOT byte-identical for a multi-extension tag",
    );
    // Both sections survived (no extension was dropped), and the lang prefix held.
    let out = to_icu_locale(&l).to_string();
    assert!(
        out.starts_with("en") && out.contains("-t-") && out.contains("-u-"),
        "the language prefix survives and BOTH extension sections are preserved \
         (only re-ordered), got {out:?}",
    );
}

// ── #1 totality — the bridges never panic on a permissive-but-strict-invalid tag ──

/// DOC: bridge.rs (seam (b) totality) — a geo `Locale` carrying a tag the strict
/// foreign parsers REJECT (malformed extension / extlang / grandfathered /
/// 4-char-primary) must NOT panic either bridge; each degrades to a value whose
/// language is preserved where the language itself parses, else to `und`. This is
/// the conformance face of `red_bridge_icu_infallibility_gap.rs` plus the langid
/// side and the extlang/grandfathered/numeric-singleton cases.
#[test]
fn conf_bridges_are_total_on_strict_invalid_geo_locales() {
    // (tag, expected langid Display, expected icu Display) — exact totals.
    // Malformed `-u-`/`-t-` / numeric singleton: extension stripped → prefix.
    // Extlang / grandfathered: prefix rejected too → bare language.
    // 4-char primary: bare language also rejected → `und`.
    for (tag, want_langid, want_icu) in [
        ("en-u-a", "en", "en"),    // malformed -u- → strip to en
        ("en-t-dp3", "en", "en"),  // malformed -t- → strip to en
        ("en-0-foo", "en", "en"),  // numeric singleton -0- → strip to en
        ("zh-yue", "zh", "zh"),    // extlang → bare language zh
        ("en-GB-oed", "en", "en"), // grandfathered → bare language en
        ("abcd", "und", "und"),    // 4-char primary → und
    ] {
        let l = loc(tag);
        assert_eq!(
            l.as_bcp47(),
            tag,
            "precondition: geo accepts the permissive tag {tag:?} verbatim",
        );
        assert_eq!(
            to_langid(&l).to_string(),
            want_langid,
            "to_langid({tag:?}) must be TOTAL and degrade to {want_langid:?} (no panic)",
        );
        assert_eq!(
            to_icu_locale(&l).to_string(),
            want_icu,
            "to_icu_locale({tag:?}) must be TOTAL and degrade to {want_icu:?} (no panic)",
        );
    }
}

// ── BR-8 — to_icu_locale is infallible by construction (no panic for canonical) ──

/// DOC: bridge.rs:113-116 — `to_icu_locale` is infallible by construction (the
/// geo tag is already RFC 5646 canonical); the `.unwrap_or_else(|e| panic!(...))`
/// path (bridge.rs:136-138) is unreachable. Behavioral consequence: NO canonical
/// geo `Locale` makes `to_icu_locale` panic.
#[test]
fn conf_br8_icu_infallible_for_every_canonical_locale() {
    for tag in [
        "en",
        "fr",
        "de",
        "ja",
        "ar",
        "en-US",
        "sr-Cyrl-RS",
        "zh-Hant-x-private",
        "en-u-nu-arab",
        "fr-t-de",
        "de-DE-u-ca-gregory",
        "de-DE-u-ca-gregory-nu-latn",
        "es-419",
        "de-CH-1996",
        "ca-ES-valencia",
    ] {
        let l = loc(tag);
        // The icu Display must reproduce the stored tag (never empty, never a
        // fallback) — the observable consequence of "infallible by construction".
        assert_eq!(
            to_icu_locale(&l).to_string(),
            l.as_bcp47(),
            "to_icu_locale({tag:?}) must return the canonical tag (never panic / fallback)",
        );
    }
}

// ── BR-9 — cfg-dual visibility: bridges are reachable `pub` under test ──

/// DOC: bridge.rs:26-35 + :58-68 + :121-131 — both bridges are `pub(crate)` on a
/// normal build but re-exposed `pub` under `#[cfg(any(test, feature =
/// "__test-support"))]` so an integration test can `use
/// openapp_i18n::bridge::{to_langid, to_icu_locale}`. The behavioral
/// consequence: THIS FILE (an integration test) compiles and calls both
/// functions through the public path — proven by every other test here. This
/// test additionally takes a function pointer to each, pinning the `pub`
/// signature shape `fn(&Locale) -> Foreign`.
#[test]
fn conf_br9_bridges_are_publicly_reachable_under_test() {
    let f_langid: fn(&Locale) -> unic_langid::LanguageIdentifier = to_langid;
    let f_icu: fn(&Locale) -> icu_locale::Locale = to_icu_locale;
    let l = loc("de-DE-u-ca-gregory");
    assert_eq!(f_langid(&l).to_string(), "de-DE");
    assert_eq!(f_icu(&l).to_string(), "de-DE-u-ca-gregory");
}

// ── BR-10 — both *_impl source input solely from loc.as_bcp47(); no re-canon ──

/// DOC: bridge.rs:5-7 + :14-19 + :72 + :135 — both `*_impl` functions read input
/// SOLELY from `loc.as_bcp47()` (the single canonical string representation
/// Q1/Q4 mandate) and neither re-canonicalizes the tag beyond what the foreign
/// `FromStr` does. Behavioral consequence: feeding the bridge a `Locale` and
/// feeding `as_bcp47()` of that same `Locale` back into a fresh `Locale` yields
/// identical bridge output (the bridge is a pure function of `as_bcp47()`), and
/// the icu side never alters the language/script/region subtags relative to the
/// stored tag. (DECISIONS.md Q4:177-181.)
#[test]
fn conf_br10_bridge_is_a_pure_function_of_as_bcp47() {
    for tag in ["sr-Cyrl-RS", "de-DE-u-ca-gregory", "es-419", "de-CH-1996"] {
        let l1 = loc(tag);
        // Re-parse the STORED canonical string into a fresh Locale (the only
        // input the bridge is documented to read).
        let l2 = loc(l1.as_bcp47());
        assert_eq!(
            to_langid(&l1).to_string(),
            to_langid(&l2).to_string(),
            "to_langid must depend only on as_bcp47() for {tag:?}",
        );
        assert_eq!(
            to_icu_locale(&l1).to_string(),
            to_icu_locale(&l2).to_string(),
            "to_icu_locale must depend only on as_bcp47() for {tag:?}",
        );
        // No re-canonicalization: the icu Display is exactly the stored tag, and
        // the langid prefix is a literal leading slice of the stored tag.
        let stored = l1.as_bcp47();
        assert_eq!(to_icu_locale(&l1).to_string(), stored);
        let prefix = to_langid(&l1).to_string();
        assert!(
            stored.starts_with(&prefix),
            "the langid prefix {prefix:?} must be a leading slice of the stored tag {stored:?} \
             (no re-casing / re-ordering of language/script/region)",
        );
    }
}

/// DOC: bridge.rs:46-53 + DECISIONS.md Q4:182-185 — the two bridges DISAGREE only
/// on the extension section: for an extension-bearing tag `to_langid` strips it
/// and `to_icu_locale` preserves it, but both agree byte-for-byte on the
/// language/script/region prefix (no asymmetric re-canonicalization of the
/// non-extension subtags). The single discrete contract that distinguishes the
/// two directions.
#[test]
fn conf_br1_vs_br7_directions_diverge_only_on_extension() {
    let l = loc("de-DE-u-ca-gregory");
    let via_langid = to_langid(&l).to_string();
    let via_icu = to_icu_locale(&l).to_string();
    assert_eq!(via_langid, "de-DE", "langid drops the extension");
    assert_eq!(via_icu, "de-DE-u-ca-gregory", "icu preserves the extension");
    assert!(
        via_icu.starts_with(&via_langid),
        "the icu Display {via_icu:?} must begin with the langid prefix {via_langid:?}",
    );
    // For an extension-FREE tag the two directions are fully equal.
    let plain = loc("sr-Cyrl-RS");
    assert_eq!(
        to_langid(&plain).to_string(),
        to_icu_locale(&plain).to_string(),
        "extension-free tag: both bridges Display identically",
    );
}
