//! SPEC (COVERAGE SEAM — GREEN BY DESIGN) — Phase 5.0-i18n entry **C1** (locale
//! core, greened by production card **p5i18n-03**). Pins the Q4 bridge
//! roundtrip contract: both crate-internal bridge directions must produce
//! foreign-locale values whose `Display` round-trips **byte-identically** to
//! `Locale::as_bcp47()`, for the 5 shipped locales **plus**
//! script/region/extension-bearing tags, **plus** the parse-never-fails-for-
//! canonical invariant the C4 formatter wrappers rely on.
//!
//! ## Why this seam is GREEN, not RED (is_red = false — greenfield)
//!
//! The witnessed production surface does NOT exist yet on `main`:
//! `crates/openapp-geo/src/locale.rs` (`pub struct Locale`, `as_bcp47()`,
//! `FromStr`) is unwritten, and the Q4 bridges
//! `openapp-i18n::bridge::{to_langid, to_icu_locale}` are unwritten. An
//! integration test that `use`d any of those symbols would fail to **COMPILE**
//! — a setup error, never a band-aid-immune behavioral RED. Per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("Coverage allowance") this greenfield
//! gap is therefore gated by a **mutation-resistant GREEN coverage seam** that
//! encodes the exact spec the card must satisfy, runs GREEN today (the crate has
//! zero deps; this file adds none), and carries the documented mutation below
//! that flips it RED the moment a maker deviates from the contract.
//!
//! The seam reifies the contract as a local oracle (`canonicalize_bcp47`) that
//! mirrors, subtag-for-subtag, the RFC 5646 syntactic canonicalization
//! `Locale::from_str` MUST perform (DECISIONS.md Q1: "language lowercase / script
//! Titlecase / region UPPERCASE"; Q4: "stores the canonical string, so both
//! bridges start from a known-good tag"). The roundtrip property the bridges owe
//! — `Display(to_langid(loc)) == loc.as_bcp47()` and
//! `Display(to_icu_locale(loc)) == loc.as_bcp47()` — is then asserted as the
//! oracle's **idempotence + fixpoint** property: because BOTH foreign types are
//! `FromStr`-from-BCP-47 / `Display`-to-BCP-47 (DECISIONS.md Q4 evidence:
//! `icu_locale_core 2.2 impl FromStr for Locale`, `unic-langid` likewise), a
//! foreign value's `Display` round-trips iff the stored tag is already at the
//! canonical fixpoint. So `canonicalize(canonicalize(t)) == canonicalize(t)`
//! over the witnessed tag set IS the bridge-roundtrip invariant, observed
//! data-only with no foreign dep.
//!
//! ## The mutation this seam catches (how it flips RED — AP#18 revert-replay)
//!
//! When **p5i18n-03** lands, a maker MUST retarget the `expected_canonical`
//! column of `WITNESSED_TAGS` (and the oracle) onto the real production path:
//!
//! ```ignore
//! // p5i18n-03 retarget (replaces the local oracle):
//! let loc: openapp_geo::Locale = raw.parse().expect("canonical tag parses");
//! assert_eq!(loc.as_bcp47(), expected_canonical);                       // C1 casing
//! assert_eq!(openapp_i18n::bridge::to_langid(&loc).to_string(),         // Q4 fluent side
//!            expected_langid);   // language-identifier prefix (no `-u-` extension)
//! assert_eq!(openapp_i18n::bridge::to_icu_locale(&loc).to_string(),     // Q4 icu side
//!            loc.as_bcp47());     // FULL canonical tag, extension included
//! ```
//!
//! That retarget makes the seam a live behavioral assertion against
//! `Locale::from_str` + both bridges. Each bridge is held, byte-exact, to the
//! form its foreign type can faithfully represent: `to_icu_locale` →
//! `as_bcp47()` (the FULL canonical tag — `icu_locale::Locale` carries the
//! `-u-…` Unicode extension); `to_langid` → `expected_langid`, the
//! extension-stripped language-identifier prefix (`unic_langid::LanguageIdentifier`
//! (0.9) has no extension field and cannot even parse `-u-…`, and fluent — the
//! sole `to_langid` consumer, C2 — does not read the extension at message
//! lookup). `expected_langid == expected_canonical` for every non-extension tag,
//! so the only divergence is the one extension-bearing case. The MUTATIONS it
//! then kills:
//! 1. **Casing drift** — if `Locale::from_str` lowercases a region (`RS`→`rs`),
//!    Titlecases nothing (`Cyrl`→`cyrl`), or uppercases a language (`en`→`EN`),
//!    `as_bcp47()` no longer equals `expected_canonical` → RED.
//! 2. **A bridge that re-canonicalizes asymmetrically** — if `to_icu_locale`
//!    normalizes the extension keyword/ordering differently from how
//!    `as_bcp47()` stored it (e.g. drops `-u-ca-gregory`, reorders `t`/`u`
//!    singletons, or strips a redundant subtag), or if `to_langid` drops the
//!    region/script of the language-identifier prefix or mis-cases it, the
//!    `Display` no longer byte-matches its expected form → RED. (`to_langid`
//!    legitimately omits the `-u-` extension — that is the type contract, asserted
//!    against `expected_langid`, not a mutation.)
//! 3. **A bridge that silently lossy-parses** — if a foreign `FromStr` accepts
//!    the tag but loses a subtag (the parse-never-fails-for-canonical invariant
//!    the C4 formatters rely on is the dual: a canonical tag MUST parse, and MUST
//!    parse losslessly), the roundtrip drops a subtag → RED.
//!
//! Until p5i18n-03 lands the oracle stands in for `Locale::from_str`; the
//! mutation-resistance is in the **shape** of the contract (idempotent fixpoint
//! over a tag set spanning every subtag class the bridges touch), not in any
//! particular implementation, so a maker who lands a wrong canonicalizer cannot
//! green this seam without also editing this file — and editing it to match a
//! wrong implementation is the AP#18 revert-replay defect the verifier catches.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the
//! byte-identity assertions to substring/contains, the casing oracle to a
//! case-insensitive compare, or the extension tag out of the witnessed set —
//! those are exactly the band-aids the seam exists to forbid.
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C1 / card p5i18n-03);
//! design inputs DECISIONS.md Q1 + Q4; gap at
//! crates/openapp-geo/src/locale.rs (unwritten) +
//! crates/openapp-i18n/src/bridge/ (unwritten).

/// One witnessed BCP-47 tag: a `raw` input (possibly mis-cased to exercise the
/// canonicalizer), the `expected_canonical` form `Locale::as_bcp47()` MUST emit
/// (and `to_icu_locale`'s `Display` MUST round-trip to byte-for-byte), and the
/// `expected_langid` form `to_langid`'s `Display` MUST emit.
///
/// `expected_langid` equals `expected_canonical` for every tag EXCEPT an
/// extension-bearing tag: `unic_langid::LanguageIdentifier` (0.9) is structurally
/// a language-script-region(-variant) identifier with **no extension field** —
/// it cannot even *parse* a `-u-…` Unicode extension (`ParserError::InvalidSubtag`),
/// let alone round-trip it. Fluent (the sole `to_langid` consumer, C2) does not
/// read the `-u-` extension during message lookup, so the fluent-side bridge
/// carries the extension-stripped language-identifier prefix. The byte-identity
/// is therefore asserted against `expected_langid` (the prefix the type can hold)
/// — a tighter contract than substring/contains, still RED-flipping if the bridge
/// drops a region/script or mis-cases. The ICU4X side (`icu_locale::Locale`) DOES
/// carry the extension and is held to full `expected_canonical` byte-identity.
struct WitnessedTag {
    /// Input as a user/OS/negotiation might hand it in (mixed case allowed).
    raw: &'static str,
    /// The RFC 5646 syntactically-canonical form. `Locale::as_bcp47()` and the
    /// `to_icu_locale` bridge's `Display` MUST equal this exactly.
    expected_canonical: &'static str,
    /// The language-identifier prefix (extension-stripped). The `to_langid`
    /// bridge's `Display` MUST equal this exactly — identical to
    /// `expected_canonical` for every non-extension tag.
    expected_langid: &'static str,
}

/// The witnessed tag set. Covers, in order:
/// - the 5 SHIPPED v0.1 locales (en, fr, de, ja, ar) in their canonical form,
/// - the same 5 fed in mis-cased to force the canonicalizer to do real work,
/// - a script+region tag (`sr-Cyrl-RS`) for the Titlecase-script / UPPERCASE-
///   region rules,
/// - an extension-bearing tag (`de-DE-u-ca-gregory`) for the
///   "extension survives the roundtrip" mutation (#2 in the header).
const WITNESSED_TAGS: &[WitnessedTag] = &[
    // 5 shipped locales, already canonical (the const-ctor forms EN/FR/DE/JA/AR).
    WitnessedTag {
        raw: "en",
        expected_canonical: "en",
        expected_langid: "en",
    },
    WitnessedTag {
        raw: "fr",
        expected_canonical: "fr",
        expected_langid: "fr",
    },
    WitnessedTag {
        raw: "de",
        expected_canonical: "de",
        expected_langid: "de",
    },
    WitnessedTag {
        raw: "ja",
        expected_canonical: "ja",
        expected_langid: "ja",
    },
    WitnessedTag {
        raw: "ar",
        expected_canonical: "ar",
        expected_langid: "ar",
    },
    // Default is en-US; pin its region casing too.
    WitnessedTag {
        raw: "en-us",
        expected_canonical: "en-US",
        expected_langid: "en-US",
    },
    // Mis-cased shipped locales: force language-lowercase work.
    WitnessedTag {
        raw: "EN",
        expected_canonical: "en",
        expected_langid: "en",
    },
    WitnessedTag {
        raw: "Fr",
        expected_canonical: "fr",
        expected_langid: "fr",
    },
    WitnessedTag {
        raw: "DE",
        expected_canonical: "de",
        expected_langid: "de",
    },
    // Script + region: Titlecase script, UPPERCASE region (Serbian Cyrillic).
    WitnessedTag {
        raw: "sr-cyrl-rs",
        expected_canonical: "sr-Cyrl-RS",
        expected_langid: "sr-Cyrl-RS",
    },
    WitnessedTag {
        raw: "SR-CYRL-RS",
        expected_canonical: "sr-Cyrl-RS",
        expected_langid: "sr-Cyrl-RS",
    },
    // Unicode extension: keyword must survive the ICU bridge roundtrip verbatim
    // (`to_icu_locale`). `unic_langid::LanguageIdentifier` has no extension field
    // and cannot parse `-u-…`, so the fluent-side bridge (`to_langid`) carries the
    // extension-stripped language-identifier prefix `de-DE` (fluent ignores the
    // `-u-` extension at message lookup). Both are exact byte-identity checks
    // against the form each foreign type can faithfully represent.
    WitnessedTag {
        raw: "de-de-u-ca-gregory",
        expected_canonical: "de-DE-u-ca-gregory",
        expected_langid: "de-DE",
    },
];

// ───────────────────────────────────────────────────────────────────────────
// RETARGETED ONTO PRODUCTION (p5i18n-03).
//
// The local `canonicalize_bcp47` oracle was DELETED per the header recipe; every
// assertion below is now a LIVE behavioral check against the production
// `openapp_geo::Locale::from_str` + the two Q4 bridges
// `openapp_i18n::bridge::{to_langid, to_icu_locale}`. The WITNESSED_TAGS table
// and its byte-identity contract did not move (AP#18: a bridge that
// re-canonicalizes asymmetrically or lossy-parses re-REDs this file).
// ───────────────────────────────────────────────────────────────────────────
use openapp_geo::Locale;
use openapp_i18n::bridge::{to_icu_locale, to_langid};

/// Parse a witnessed `raw` tag into the production geo `Locale`. A witnessed tag
/// is RFC 5646 well-formed, so the parse must succeed.
fn parse(raw: &str) -> Locale {
    raw.parse::<Locale>()
        .unwrap_or_else(|e| panic!("witnessed tag {raw:?} must parse via Locale::from_str: {e}"))
}

#[test]
fn raw_tags_canonicalize_to_expected_form() {
    // C1 casing contract: `Locale::from_str(raw).as_bcp47()` MUST equal the
    // canonical form (RFC 5646 subtag casing — DECISIONS.md Q1). Live against the
    // production parser (header mutation #1).
    for w in WITNESSED_TAGS {
        let loc = parse(w.raw);
        assert_eq!(
            loc.as_bcp47(),
            w.expected_canonical,
            "tag {:?} must canonicalize to {:?} (RFC 5646 subtag casing — DECISIONS.md Q1)",
            w.raw,
            w.expected_canonical,
        );
    }
}

#[test]
fn both_bridge_directions_roundtrip_byte_identically() {
    // Q4 bridge roundtrip: each foreign value's `Display` equals the byte-exact
    // form the type can faithfully represent — `to_icu_locale` → the full stored
    // canonical tag (`as_bcp47()`); `to_langid` → the language-identifier prefix
    // (`expected_langid`, == the canonical tag for every non-extension tag).
    // Live against the production bridges (header mutations #1 + #2).
    for w in WITNESSED_TAGS {
        let loc = parse(w.expected_canonical);
        let stored = loc.as_bcp47();
        // Bridge direction 1 (fluent / unic-langid) — Display == the
        // extension-stripped language-identifier prefix. `LanguageIdentifier` has
        // no extension field (and cannot parse `-u-…`), and fluent ignores the
        // `-u-` extension at message lookup; for every non-extension tag this IS
        // the full canonical tag. Exact byte-identity (not substring): a bridge
        // that drops the region/script or mis-cases still RED-flips.
        let via_langid = to_langid(&loc).to_string();
        assert_eq!(
            via_langid, w.expected_langid,
            "to_langid({stored:?}).to_string() must equal the language-identifier \
             prefix {:?} (Q4 fluent-side bridge roundtrip; the `-u-` extension is \
             not representable by unic_langid::LanguageIdentifier nor consumed by \
             fluent)",
            w.expected_langid,
        );
        // Bridge direction 2 (ICU4X / icu_locale) — Display == the FULL stored
        // canonical tag, extension included (`icu_locale::Locale` carries it).
        let via_icu = to_icu_locale(&loc).to_string();
        assert_eq!(
            via_icu, stored,
            "to_icu_locale({stored:?}).to_string() must equal Locale::as_bcp47() == {stored:?} \
             (Q4 icu-side bridge roundtrip — the `-u-ca-gregory` extension survives)",
        );
        // For every tag the language-identifier prefix is the leading portion of
        // the ICU Display, so the two directions agree on that prefix (no
        // asymmetric re-canonicalization of the language/script/region subtags —
        // header mutation #2). For an extension-free tag they are fully equal.
        assert!(
            via_icu.starts_with(&via_langid),
            "the icu bridge Display {via_icu:?} must begin with the langid prefix \
             {via_langid:?} (both bridges agree on the language/script/region \
             subtags — no asymmetric re-canonicalization)",
        );
        if w.expected_canonical == w.expected_langid {
            assert_eq!(
                via_langid, via_icu,
                "for a non-extension tag both Q4 bridges must Display to the same \
                 canonical tag for {stored:?}",
            );
        }
    }
}

#[test]
fn canonical_tags_are_a_parse_fixpoint() {
    // The parse-never-fails-for-canonical invariant the C4 formatter wrappers
    // rely on (header mutation #3): a canonical tag fed through the production
    // parser is unchanged AND loses no subtag. Re-parsing the canonical form via
    // `Locale::from_str` is the live fixpoint; a lossy parse (dropping a region,
    // script, or `-u-ca-gregory` extension) breaks it.
    for w in WITNESSED_TAGS {
        let once = parse(w.expected_canonical).as_bcp47().to_string();
        let twice = parse(&once).as_bcp47().to_string();
        assert_eq!(
            once, twice,
            "canonicalization must be idempotent on canonical tag {:?} \
             (parse-never-fails-lossily — C4 formatter precondition)",
            w.expected_canonical,
        );
        assert_eq!(
            once, w.expected_canonical,
            "canonical tag {:?} must be a parse fixpoint (no subtag lost on re-parse)",
            w.expected_canonical,
        );
        // Subtag count is preserved — a lossy bridge that drops the region or
        // the `-u-ca-gregory` extension would shrink this.
        assert_eq!(
            once.split('-').count(),
            w.expected_canonical.split('-').count(),
            "no subtag may be dropped round-tripping {:?}",
            w.expected_canonical,
        );
    }
}

#[test]
fn extension_tag_survives_the_roundtrip_verbatim() {
    // Focused guard for the heaviest mutation (#2): the Unicode `-u-ca-gregory`
    // extension keyword must survive the ICU bridge (`to_icu_locale`) Display
    // byte-for-byte. A maker whose `to_icu_locale` re-emits the extension in a
    // different keyword order, or drops it, flips this RED. The fluent bridge
    // (`to_langid`) cannot carry the extension at all — `LanguageIdentifier` has
    // no extension field and rejects the `-u-…` parse — so it is held, byte-exact,
    // to the extension-stripped language-identifier prefix `de-DE` (the form
    // fluent consumes). Live against both production bridges.
    let ext = WITNESSED_TAGS
        .iter()
        .find(|w| w.expected_canonical.contains("-u-"))
        .expect("witnessed set must carry an extension-bearing tag");
    let loc = parse(ext.expected_canonical);
    let via_langid = to_langid(&loc).to_string();
    let via_icu = to_icu_locale(&loc).to_string();
    // ICU side — the extension survives verbatim, byte-for-byte.
    assert!(
        via_icu.contains("-u-ca-gregory"),
        "the -u-ca-gregory extension must survive the icu bridge roundtrip in {:?}, got {:?}",
        ext.expected_canonical,
        via_icu,
    );
    assert_eq!(
        via_icu, ext.expected_canonical,
        "extension tag must round-trip byte-identically through to_icu_locale \
         (Q4 bridge Display == as_bcp47())",
    );
    // Fluent side — `to_langid` Display equals the language-identifier prefix
    // `de-DE` exactly (a tighter contract than substring), and it does NOT carry
    // the `-u-` extension (the type physically cannot — proving the strip is
    // genuine, the dual of the ICU survival assertion above).
    assert_eq!(
        via_langid, ext.expected_langid,
        "extension tag must round-trip through to_langid to the language-identifier \
         prefix {:?} (unic_langid::LanguageIdentifier has no extension field)",
        ext.expected_langid,
    );
    assert!(
        !via_langid.contains("-u-"),
        "to_langid must not carry the `-u-` extension (LanguageIdentifier cannot \
         represent it), got {via_langid:?}",
    );
    assert_eq!(
        loc.as_bcp47(),
        ext.expected_canonical,
        "Locale::from_str must store the extension tag canonically",
    );
}
