//! COVERAGE — `language_identifier_prefix` branch coverage
//! (`crates/openapp-i18n/src/bridge.rs:90-110`) driven through the public
//! `to_langid` seam.
//!
//! `language_identifier_prefix` is a PRIVATE `fn` (no `pub`), so it cannot be
//! called from an integration test and production is FROZEN this phase (the
//! function cannot be re-exposed). Every reachable branch is therefore exercised
//! INDIRECTLY: `to_langid(&Locale)` calls `to_langid_impl` which calls
//! `language_identifier_prefix(loc.as_bcp47())`, and the prefix is the (only)
//! thing whose `Display` `to_langid` reproduces (`LanguageIdentifier` has no
//! extension field, so its `Display` == the prefix the function returned).
//! Observing `to_langid(&l).to_string()` is therefore an EXACT observation of
//! `language_identifier_prefix`'s return value.
//!
//! Branches of `language_identifier_prefix` (bridge.rs:90-110):
//!   - outer `while i < len` loop body (every tag enters it)
//!   - inner `while j < len && bytes[j] != b'-'` subtag scan
//!   - the CUT branch `if subtag_start > 0 && subtag_len == 1` → returns
//!     `&tag[..subtag_start - 1]` (taken for -u-/-t-/-x- singletons)
//!   - the NO-CUT fall-through `i = j + 1` (taken for the primary + every
//!     multi-char subtag)
//!   - the loop-exhaustion fall-through `tag` (whole tag, no extension)
//!
//! Strong behavioral oracle: every assertion is an EXACT expected prefix string,
//! never "it ran". Ground truth derived empirically on stable 1.96.
//!
//! ## Lines NOT reachable through this (public) seam — documented, not faked:
//!   * The `subtag_start - 1` underflow only fires if a singleton is the FIRST
//!     subtag (`subtag_start == 0`); the `subtag_start > 0` conjunct guards it.
//!     A geo `Locale` can NEVER carry a leading singleton — `Locale::from_str`
//!     REJECTS `"x-..."`, a bare `"x"`, `"1"`, and `"u-ca-gregory"` with
//!     `ParseLocaleError` (openapp-geo/src/locale.rs:300-306). The
//!     primary-not-cut guard (BR-6) is thus structurally unreachable via the
//!     public bridge; `cov_prefix_primary_singleton_is_rejected_upstream` pins
//!     that the input is rejected before the bridge ever sees it.
//!   * A trailing lone singleton (`"en-u"`, `"en-"`) is likewise rejected by
//!     `Locale::from_str` (`"en-"` → "empty subtag (stray `-`)"), so the
//!     "singleton is the final subtag" loop-terminus path cannot be reached with
//!     a real geo `Locale` either.
//!   * The `#[cfg(not(any(test, feature = "__test-support")))]` `pub(crate)`
//!     wrappers (bridge.rs:58-62, :121-125) are compiled OUT under `test` /
//!     `__test-support`, so they are unreachable in any test build — the documented
//!     89% ceiling. They are exercised only by the normal-build C2/C4 consumers
//!     once those land.

use openapp_geo::Locale;
use openapp_i18n::bridge::to_langid;

/// The prefix `language_identifier_prefix` returns, observed via `to_langid`.
fn prefix_of(tag: &str) -> String {
    let l: Locale = tag
        .parse()
        .unwrap_or_else(|e| panic!("test tag {tag:?} must parse: {e}"));
    to_langid(&l).to_string()
}

// ── CUT branch: subtag_start > 0 && subtag_len == 1 — one per singleton kind ──

/// `-u-` (Unicode extension) singleton ⇒ cut at the `-` before `u`.
#[test]
fn cov_prefix_cut_at_unicode_extension() {
    assert_eq!(prefix_of("en-u-nu-arab"), "en");
    assert_eq!(prefix_of("de-DE-u-ca-gregory"), "de-DE");
    // Two -u- keywords still cut at the singleton 'u', not later.
    assert_eq!(prefix_of("de-DE-u-ca-gregory-nu-latn"), "de-DE");
}

/// `-t-` (transform extension) singleton ⇒ cut at the `-` before `t`. The
/// function keys ONLY on `subtag_len == 1` (singleton-agnostic), so `-t-` must
/// cut identically to `-u-` (pins the "special-cased to `u`" bug hypothesis).
#[test]
fn cov_prefix_cut_at_transform_extension() {
    assert_eq!(prefix_of("fr-t-de"), "fr");
}

/// `-x-` (privateuse) singleton ⇒ cut at the `-` before `x`, keeping the full
/// language-script prefix before it.
#[test]
fn cov_prefix_cut_at_privateuse() {
    assert_eq!(prefix_of("zh-Hant-x-private"), "zh-Hant");
}

// ── NO-CUT fall-through: multi-char non-primary subtag advances `i = j + 1` ──

/// A multi-char VARIANT (`1996`, `valencia`, `1901`) is NOT a singleton — the
/// scan advances past it; the whole tag is returned. Pins the bug hypothesis
/// "a `subtag_len <= 1` test or byte-level scan would wrongly cut `de-CH-1996`".
#[test]
fn cov_prefix_no_cut_on_multichar_variant() {
    assert_eq!(prefix_of("de-CH-1996"), "de-CH-1996");
    assert_eq!(prefix_of("de-CH-1901"), "de-CH-1901");
    assert_eq!(prefix_of("ca-ES-valencia"), "ca-ES-valencia");
    assert_eq!(prefix_of("de-DE-1996"), "de-DE-1996");
}

/// A 2-char REGION (`US`, `CH`, `RS`) and a 3-DIGIT NUMERIC region (`419`) must
/// NOT be mis-detected as singletons (`subtag_len == 2` / `== 3`).
#[test]
fn cov_prefix_no_cut_on_region_and_numeric_region() {
    assert_eq!(prefix_of("en-US"), "en-US");
    assert_eq!(prefix_of("sr-Cyrl-RS"), "sr-Cyrl-RS");
    assert_eq!(prefix_of("es-419"), "es-419");
}

/// A 4-char SCRIPT (`Hant`, `Cyrl`) must NOT be mis-detected as a singleton.
#[test]
fn cov_prefix_no_cut_on_script() {
    assert_eq!(prefix_of("zh-Hant"), "zh-Hant");
    assert_eq!(prefix_of("sr-Cyrl-RS"), "sr-Cyrl-RS");
}

// ── Loop-exhaustion fall-through: no singleton anywhere ⇒ whole tag ──

/// A bare primary language (`en`) returns the whole tag: the outer loop runs
/// once, the subtag is len 2, the cut guard is skipped, `i` advances past the
/// end, and the function falls through to `tag`. Pins the bug hypothesis "a lone
/// short language truncated to ''".
#[test]
fn cov_prefix_bare_language_returns_whole_tag() {
    assert_eq!(prefix_of("en"), "en");
    assert_eq!(prefix_of("fr"), "fr");
    assert_eq!(prefix_of("de"), "de");
    assert_eq!(prefix_of("ja"), "ja");
    assert_eq!(prefix_of("ar"), "ar");
}

/// Multi-subtag tag with NO extension: every subtag is multi-char, so the cut
/// branch is never taken and the whole tag returns (the common shipped case).
#[test]
fn cov_prefix_no_extension_returns_whole_tag() {
    assert_eq!(prefix_of("sr-Cyrl-RS"), "sr-Cyrl-RS");
    assert_eq!(prefix_of("de-CH-1996"), "de-CH-1996");
}

// ── The cut keeps everything BEFORE the singleton, including a trailing run ──

/// The cut returns ONLY the prefix up to the singleton; subtags AFTER the
/// singleton (`gregory`, `latn`, `private`, `arab`) are dropped entirely — the
/// `&tag[..subtag_start - 1]` slice excludes them. Confirms the cut is at the
/// FIRST singleton and the trailing extension payload never re-appears.
#[test]
fn cov_prefix_drops_everything_from_first_singleton_onward() {
    for (tag, expected) in [
        ("en-u-nu-arab", "en"),
        ("zh-Hant-x-private", "zh-Hant"),
        ("de-DE-u-ca-gregory-nu-latn", "de-DE"),
    ] {
        let p = prefix_of(tag);
        assert_eq!(p, expected);
        // Nothing past the singleton survived.
        assert!(!p.contains("nu") && !p.contains("private") && !p.contains("latn"));
    }
}

// ── Documented unreachable-via-public-seam: the leading-singleton degenerate ──

/// BR-6 (bridge.rs:102-103; openapp-geo/src/locale.rs:300-306): the cut requires
/// `subtag_start > 0`, so the function never cuts at the primary subtag and the
/// `subtag_start - 1` slice never underflows. The leading-singleton inputs that
/// would test that guard (`"x-priv"`, `"x"`, `"u-ca-gregory"`, `"en-"`) are all
/// REJECTED by `Locale::from_str` BEFORE the bridge runs — so the bridge is
/// structurally never handed one. We pin that rejection (the behavioral
/// consequence: the underflow path is unreachable through the public surface).
#[test]
fn cov_prefix_primary_singleton_is_rejected_upstream() {
    for bad in ["x-priv", "x", "1", "u-ca-gregory", "en-", "en-u-"] {
        assert!(
            bad.parse::<Locale>().is_err(),
            "Locale::from_str must reject {bad:?} so the bridge never sees a leading/trailing \
             singleton (the subtag_start-1 underflow guard is unreachable via the public seam)",
        );
    }
}
