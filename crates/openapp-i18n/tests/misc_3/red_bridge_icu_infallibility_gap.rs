//! RED WITNESS (AP#15) — `to_icu_locale` is NOT "infallible by construction":
//! there exist tags that `openapp_geo::Locale::from_str` ACCEPTS but
//! `icu_locale::Locale::try_from_str` REJECTS, on which the bridge PANICS.
//!
//! ## The contradiction this pins
//!
//! `bridge.rs:113-116` documents `to_icu_locale` as *"Infallible by construction
//! (the tag is already canonical); panics with the offending tag on the
//! **unreachable** error path."* That claim rests on the premise that a geo
//! `Locale` tag is "already RFC 5646 canonical" so the icu parse "never fails".
//!
//! But `openapp-geo`'s `FromStr` is, by its own contract,
//! *"std-only **syntactic** canonicalization, **NOT semantic validation** (see
//! the module docs / D-C1-2)"* (openapp-geo/src/locale.rs:282-283). It splits on
//! `-`, case-folds each subtag by shape, and rejects only gross malformed shapes
//! — it does **NOT** validate the internal grammar of a `-u-`/`-t-` extension
//! section. So it accepts tags whose extension section is structurally invalid
//! per RFC 6067 (`-u-`) / RFC 6497 (`-t-`):
//!
//!   * `"en-u-a"`   — a `-u-` Unicode extension whose only subtag `a` is a bare
//!                    1-char attribute, not a `2alnum key + value` keyword.
//!   * `"en-t-dp3"` — a `-t-` transform extension whose first subtag `dp3` is
//!                    neither a `tlang` nor a `key+value` `tfield`.
//!
//! `icu_locale::Locale::try_from_str` enforces those grammars and returns
//! `Err(Invalid extension)`. The bridge's `.unwrap_or_else(|e| panic!(...))`
//! (bridge.rs:136-138) — documented as the "unreachable" path — is therefore
//! REACHABLE from a perfectly ordinary geo `Locale`, and the bridge PANICS
//! instead of being total.
//!
//! ## Why this is a real defect, not an out-of-domain input
//!
//! The bridge's totality is justified *by* the geo `Locale` type: every
//! `to_icu_locale` caller holds a `&Locale` (the C4 formatter wrappers cache one
//! per locale). Any `Locale` such a caller can hold is a value `Locale::from_str`
//! produced — and `from_str` produces these. Negotiation, OS-locale ingestion
//! (`-u-…` calendar/numbering preferences are common in real OS locale strings),
//! and `Locale::from_bcp47` (infallible, falls back to `EN_US` only on a
//! `from_str` Err — these tags do NOT Err, so they sail through) can all hand the
//! bridge one of these tags. A `to_icu_locale` that panics on a live `Locale` is
//! a crash, not "infallible by construction".
//!
//! ## Greening contract (DO NOT FIX production this phase — REPORT only)
//!
//! This witness greens when the contradiction is reconciled, by EITHER:
//!   (a) `openapp-geo::Locale::from_str` validates `-u-`/`-t-` extension-section
//!       grammar (rejecting `"en-u-a"` / `"en-t-dp3"`), making the bridge's
//!       premise true — then these `.parse::<Locale>()` calls Err and the test's
//!       "geo accepts it" precondition must be retargeted; OR
//!   (b) `to_icu_locale` stops being a panic on the icu-`Err` path (returns a
//!       `Result`, or canonicalizes/strips the offending extension, or the doc is
//!       corrected and the bridge made total) — then the bridge no longer panics
//!       and the assertions below pass as written.
//!
//! Until then it stands un-`#[ignore]`'d and RED. AP#18: it does not weaken any
//! existing assertion; the GREEN `prop_bridge_roundtrip.rs` generator is
//! deliberately constrained to well-formed extensions (the in-domain space where
//! the claim holds), and this file pins the out-of-the-doc-but-in-the-type gap.

use openapp_geo::Locale;
use openapp_i18n::bridge::to_icu_locale;

/// A geo `Locale` that `from_str` ACCEPTS but whose `-u-` extension section is
/// grammatically invalid per RFC 6067 — `to_icu_locale` must NOT panic on it
/// (the "infallible by construction" contract). It DOES panic today → RED.
#[test]
fn red_to_icu_locale_panics_on_geo_accepted_malformed_unicode_extension() {
    // Precondition: geo's lenient syntactic parser accepts this tag.
    let loc: Locale = "en-u-a"
        .parse()
        .expect("openapp-geo::Locale::from_str accepts the lenient syntactic shape \"en-u-a\"");
    assert_eq!(
        loc.as_bcp47(),
        "en-u-a",
        "geo stores the tag verbatim (syntactic-only canonicalization, D-C1-2)",
    );

    // Contract under test: to_icu_locale is documented infallible-by-construction
    // for any geo Locale. It must return a value, not panic. (It panics today at
    // bridge.rs:137 with `Invalid extension` — this is the RED.)
    let icu = to_icu_locale(&loc);
    // If the bridge were total, the only sane total behaviors are: round-trip the
    // tag, or canonicalize away the malformed extension to a still-valid tag whose
    // language is preserved. Assert the weakest defensible total contract.
    let out = icu.to_string();
    assert!(
        out.starts_with("en"),
        "to_icu_locale must produce a value whose language is preserved for a geo-accepted \
         Locale (got {out:?}); it must not panic on the documented-unreachable error path",
    );
}

/// Same defect via a `-t-` transform extension whose payload geo accepts but icu
/// rejects. Proves the gap is not specific to `-u-`.
#[test]
fn red_to_icu_locale_panics_on_geo_accepted_malformed_transform_extension() {
    let loc: Locale = "en-t-dp3"
        .parse()
        .expect("openapp-geo::Locale::from_str accepts the lenient syntactic shape \"en-t-dp3\"");
    assert_eq!(loc.as_bcp47(), "en-t-dp3");

    let icu = to_icu_locale(&loc);
    let out = icu.to_string();
    assert!(
        out.starts_with("en"),
        "to_icu_locale must produce a value (language preserved) for the geo-accepted Locale \
         {:?}, not panic on the documented-unreachable error path (got {out:?})",
        loc.as_bcp47(),
    );
}
