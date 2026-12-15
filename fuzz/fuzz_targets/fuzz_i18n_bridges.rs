#![no_main]

//! Fuzz target: the Q4 locale bridges
//! ([`openapp_i18n::bridge::to_langid`] / [`to_icu_locale`], DECISIONS.md Q4) over
//! arbitrary geo-accepted BCP-47 tags.
//!
//! ## Why this target
//!
//! The airtight bug hunt found the bridges PANICKED on a `FromStr`-valid `Locale`
//! whose language-identifier prefix `unic-langid` / `icu` rejected (a 4-char primary
//! `abcd`, a grandfathered `en-GB-oed`, a malformed `-u-`/`-t-` extension body, a
//! numeric singleton `en-0-foo`). The seam-(b) fix made both bridges TOTAL (parse
//! the prefix → fall back to the bare language → `und`/`UNKNOWN`, never panic). This
//! target is the coverage-guided proof of that totality across the full tag space —
//! it greens the same defect class `red_bridge_icu_infallibility_gap` pinned by example.
//!
//! ## Invariants asserted (libfuzzer surfaces any panic as a crash)
//!
//! 1. **Totality** — `to_langid` and `to_icu_locale` never panic for any
//!    geo-accepted `Locale`.
//! 2. **Well-formed output** — both bridged forms render to a non-empty tag (the
//!    `und` fallback is non-empty), so a caller always gets a usable identifier.
//!
//! ## SUT
//!
//! `openapp_i18n::bridge::{to_langid, to_icu_locale}`
//! (`crates/openapp-i18n/src/bridge.rs`) are `pub(crate)` in the non-test build, so
//! `fuzz/src/lib.rs` re-exposes `pub` wrappers (`fuzz_to_langid`/`fuzz_to_icu_locale`).
//! The module is PURE (`openapp-geo` + `unic-langid` + `icu_locale`, no skia), so the
//! `#[path]` re-mount is byte-for-byte canonical.

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use openapp_fuzz::{fuzz_to_icu_locale, fuzz_to_langid};
use openapp_geo::Locale;

/// Typed fuzz input — one arbitrary BCP-47 tag string.
#[derive(Debug, Arbitrary)]
struct Input {
    /// Candidate tag; `Locale::from_bcp47` degrades a malformed tag to EN_US, so a
    /// syntactically-valid-but-foreign-rejected tag survives to exercise the bridges.
    tag: String,
}

fuzz_target!(|input: Input| {
    let loc = Locale::from_bcp47(&input.tag);

    // Invariant 1 — totality: neither bridge may panic for any geo-accepted Locale.
    let langid = fuzz_to_langid(&loc);
    let icu = fuzz_to_icu_locale(&loc);

    // Invariant 2 — well-formed (non-empty) output, including the `und` fallback.
    assert!(
        !langid.to_string().is_empty(),
        "to_langid produced an empty identifier for geo Locale {:?}",
        loc.as_bcp47(),
    );
    assert!(
        !icu.to_string().is_empty(),
        "to_icu_locale produced an empty identifier for geo Locale {:?}",
        loc.as_bcp47(),
    );
});
