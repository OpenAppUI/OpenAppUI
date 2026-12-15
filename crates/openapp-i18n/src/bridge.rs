//! Q4 crate-internal locale bridges — `Locale` ↔ the two foreign locale types.
//!
//! The public [`openapp_geo::Locale`] stores ONE normalized BCP-47 tag as its
//! single canonical representation. Neither foreign locale
//! type is embedded in it. The two bridge directions are **crate-internal cached
//! string round-trips** that re-parse `loc.as_bcp47()` into the foreign type the
//! consumer needs:
//!
//! - `to_langid` → [`unic_langid::LanguageIdentifier`] — consumed once at
//!   `FluentBundle` construction (C2), cached on the translator.
//! - `to_icu_locale` → [`icu_locale::Locale`] — consumed by the ICU4X 2.x
//!   formatters (C4), cached per-locale on the formatter wrappers.
//!
//! Both foreign types are `FromStr`-from-BCP-47 / `Display`-to-BCP-47. For the
//! language / script / region **prefix** of a canonical tag the round-trip is
//! byte-stable. The two foreign types DO canonicalize sections geo stores
//! verbatim, so byte-identity is NOT claimed for the whole tag: `unic-langid`
//! reorders multiple variant subtags (`sl-rozaj-biske` → `sl-biske-rozaj`) and
//! `icu_locale` reorders extension-singleton sections (`…-u-…-t-…` → `…-t-…-u-…`)
//! into their own canonical order. The byte-stable claim therefore holds for the
//! language/script/region prefix; the suffix (variants / extension order) is
//! whatever the foreign canonicalizer emits. The Q4 round-trip witnesses
//! (`tests/spec_p5i18n_q4_bridges_roundtrip.rs`, `tests/conf_s17_bridge.rs`)
//! assert that prefix-stable contract plus the foreign-canonical result for the
//! reorderable cases — not raw `== as_bcp47()` for multi-variant / multi-extension
//! tags.
//!
//! # Totality
//!
//! `openapp-geo`'s `FromStr` is a *permissive syntactic carrier*: it splits on
//! `-` and case-folds by subtag shape, but does NOT validate the internal grammar
//! of a `-u-` / `-t-` extension section, nor that an extlang / grandfathered /
//! 4-char-primary tag is a registered identifier. So a perfectly ordinary geo
//! `Locale` can carry a tag the stricter foreign parsers reject (`en-u-a`,
//! `en-t-dp3`, `zh-yue`, `en-GB-oed`, `abcd`). The i18n bridges are the
//! authoritative validator and are **TOTAL**: they parse the language-identifier
//! prefix; on failure they fall back to the bare language subtag; on a final
//! failure they fall back to the `und` undefined-locale carrier. They NEVER
//! panic for any value [`openapp_geo::Locale`] can produce.
//!
//! # Visibility
//!
//! The two functions are crate-internal: `pub(crate)` on a normal build, but
//! re-exposed `pub` under `#[cfg(any(test, feature = "__test-support"))]` so the
//! Q4 roundtrip witness (an integration test that `use`s
//! `openapp_i18n::bridge::{to_langid, to_icu_locale}`) can assert
//! `Display(bridge(loc)) == loc.as_bcp47()` against the live conversions. The
//! crate's own dev-build enables `__test-support` on itself (see `Cargo.toml`
//! `[dev-dependencies] openapp-i18n` self-edge), matching the house
//! `*_for_test_support` precedent (`openapp-signals` `id_for_test_support`).

use icu_locale::Locale as IcuLocale;
use openapp_geo::Locale;
use unic_langid::LanguageIdentifier;

/// Bridge a geo [`Locale`] to a [`unic_langid::LanguageIdentifier`] (the fluent
/// side).
///
/// Re-parses the **language-script-region** portion of the canonical BCP-47 tag
/// stored in `loc`. `unic_langid::LanguageIdentifier` (0.9) carries only
/// language / script / region / variants — it has **no extension field** — which
/// is exactly what Fluent's `FluentBundle` consumes (the `-u-…` unicode
/// extension is irrelevant to message lookup). Any `-u-`/`-t-`/`-x-` extension on
/// the tag is therefore dropped before the parse. For the common extension-free
/// or well-formed-extension tag the result `Display`s back to the prefix of
/// `loc.as_bcp47()`; for an extension-bearing tag it `Display`s to the
/// extension-stripped prefix (the fluent-relevant identifier).
///
/// **TOTAL**: the prefix of a *permissive* geo tag may still
/// fail the `LanguageIdentifier` parse (an extlang `zh-yue`, a grandfathered
/// `en-GB-oed`, a 4-char primary `abcd`). On that failure the bridge falls back
/// to the bare language subtag; if even that fails it falls back to the `und`
/// undefined-locale identifier. It never panics.
// Consumed by the C2 FluentTranslator (`p5i18n-04/05`); landed here per the Q4
// card so the bridge + its roundtrip witness ship together. `allow(dead_code)`
// until the C2 consumer lands (the `test`/`__test-support` re-exposure below IS
// exercised by the Q4 witness today).
#[cfg(not(any(test, feature = "__test-support")))]
pub(crate) fn to_langid(loc: &Locale) -> LanguageIdentifier {
    to_langid_impl(loc)
}

/// `test`/`__test-support` re-exposure of [`to_langid`] for the Q4 witness.
#[cfg(any(test, feature = "__test-support"))]
pub fn to_langid(loc: &Locale) -> LanguageIdentifier {
    to_langid_impl(loc)
}

fn to_langid_impl(loc: &Locale) -> LanguageIdentifier {
    let tag = loc.as_bcp47();
    // Strip any extension / privateuse section (everything from the first
    // singleton subtag onward) — `LanguageIdentifier` cannot represent it.
    let lang_id_prefix = language_identifier_prefix(tag);
    if let Ok(li) = lang_id_prefix.parse::<LanguageIdentifier>() {
        return li;
    }
    // TOTAL fallback (seam (b)): the prefix of a permissive geo tag can still be
    // rejected by `LanguageIdentifier` — an extlang (`zh-yue`), grandfathered
    // (`en-GB-oed`), or 4-char-primary (`abcd`) shape. Retry the bare language
    // subtag (geo's cached `language()` accessor), then the `und` carrier. Never
    // panic.
    if let Ok(li) = loc.language().parse::<LanguageIdentifier>() {
        return li;
    }
    LanguageIdentifier::default() // `und`
}

/// The language-script-region(-variant) prefix of a BCP-47 tag: everything up to
/// (but not including) the first singleton subtag (a `-x-`/`-u-`/`-t-` extension
/// or privateuse marker). For a tag with no extension this is the whole tag.
///
/// `pub(crate)` so the SINGLE extension-stripping rule is shared by `to_langid`,
/// negotiation, and `LocaleService::direction_for` (one source of truth for what
/// "the language identifier" of a permissive geo tag is).
pub(crate) fn language_identifier_prefix(tag: &str) -> &str {
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // A singleton subtag is a single alphanumeric between `-` delimiters
        // (i.e. `-X-` where X is one char). Detect it at a subtag boundary.
        let subtag_start = i;
        let mut j = i;
        while j < bytes.len() && bytes[j] != b'-' {
            j += 1;
        }
        let subtag_len = j - subtag_start;
        // `subtag_start > 0` ⇒ this is not the primary language subtag.
        if subtag_start > 0 && subtag_len == 1 {
            // Cut at the `-` preceding this singleton.
            return &tag[..subtag_start - 1];
        }
        i = j + 1; // skip the `-`
    }
    tag
}

/// Bridge a geo [`Locale`] to an [`icu_locale::Locale`] (the ICU4X side).
///
/// Re-parses the canonical BCP-47 tag stored in `loc` via
/// [`IcuLocale::try_from_str`], preserving the `-u-`/`-t-`/`-x-` extension
/// sections (re-ordered into icu's own canonical section order). For a well-formed
/// tag the result `Display`s back to `loc.as_bcp47()` for the language/script/
/// region prefix and the extension content, modulo icu's extension-section
/// reordering.
///
/// **TOTAL**: a permissive geo tag can carry an extension
/// section icu's stricter RFC 6067/6497 grammar rejects (`en-u-a`, `en-t-dp3`,
/// `en-0-foo`), or an extlang / grandfathered / 4-char-primary shape (`zh-yue`,
/// `en-GB-oed`, `abcd`). On the first `Err`, the bridge retries the
/// extension-stripped language-identifier prefix; on a second `Err`, the bare
/// language subtag; on a final `Err`, the `und` undefined-locale carrier. It
/// NEVER panics for any value [`openapp_geo::Locale`] can produce.
// Consumed by the C4 ICU4X formatter wrappers (`p5i18n-09/10`); see the
// `to_langid` note above for the `allow(dead_code)` rationale.
#[cfg(not(any(test, feature = "__test-support")))]
pub(crate) fn to_icu_locale(loc: &Locale) -> IcuLocale {
    to_icu_locale_impl(loc)
}

/// `test`/`__test-support` re-exposure of [`to_icu_locale`] for the Q4 witness.
#[cfg(any(test, feature = "__test-support"))]
pub fn to_icu_locale(loc: &Locale) -> IcuLocale {
    to_icu_locale_impl(loc)
}

fn to_icu_locale_impl(loc: &Locale) -> IcuLocale {
    let tag = loc.as_bcp47();
    // Try the full tag (the common, well-formed path: `de-DE-u-ca-gregory`,
    // `en-x-private`, …).
    if let Ok(l) = IcuLocale::try_from_str(tag) {
        return l;
    }
    // TOTAL fallback (seam (b)). The full tag carried something icu rejects (a
    // malformed `-u-`/`-t-` section, a numeric/unregistered singleton, an
    // extlang / grandfathered / 4-char-primary shape). Retry, in degrading order:
    //   1. the extension-stripped language-identifier prefix (drops the bad
    //      extension but keeps lang/script/region — `en-u-a` → `en`),
    //   2. the bare language subtag (`zh-yue` → `zh`),
    //   3. the `und` undefined-locale carrier.
    let prefix = language_identifier_prefix(tag);
    if prefix != tag {
        if let Ok(l) = IcuLocale::try_from_str(prefix) {
            return l;
        }
    }
    if let Ok(l) = IcuLocale::try_from_str(loc.language()) {
        return l;
    }
    IcuLocale::UNKNOWN // `und`
}
