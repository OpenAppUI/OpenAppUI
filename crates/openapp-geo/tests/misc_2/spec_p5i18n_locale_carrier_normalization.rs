//! C1 / p5i18n-02 — `openapp_geo::Locale` is a std-only BCP-47 carrier whose
//! `FromStr` performs syntactic canonicalization (RFC 5646 ABNF subtag split:
//! language lowercase / script Titlecase / region UPPERCASE), with cheap
//! accessors, a byte-identical `Display` round-trip, `Default == EN_US`, and
//! `const` constructors.
//!
//! ## Classification: GREEN-coverage seam (`is_red = false`).
//!
//! This is NOT an INTENTIONAL-RED behavioral witness. The production type
//! `openapp_geo::Locale` does **not exist yet** (there is no
//! `crates/openapp-geo/src/locale.rs`, and `lib.rs` exports no `Locale`), so a
//! file naming it cannot *compile* today — it fails with `E0432
//! unresolved import`, a COMPILE error, not a genuine downstream assertion.
//! Per the WORKFLOW_PLANNING_GUIDE.md coverage allowance, a gap where a clean
//! behavioral RED is infeasible ships a **mutation-resistant GREEN seam** that
//! flips GREEN the instant the production mechanism lands, and stays RED-to-the-
//! compiler until then. The card greens it by landing
//! `crates/openapp-geo/src/locale.rs` (std-only `FromStr` canonicalizer +
//! accessors + consts) and registering it at `crates/openapp-geo/src/lib.rs`
//! (`pub mod locale; pub use locale::Locale;`).
//!
//! ## Band-aid immunity — the literal-table contract.
//!
//! Every expected value below is a **hand-written literal string** (`"en-US"`,
//! `"sr-Cyrl-RS"`, `"en"`, `"Cyrl"`, `"RS"`), NOT a recomputation of the
//! normalizer's own output. A maker cannot satisfy this file by making the test
//! mirror whatever `Locale` happens to produce — the answers are pinned to the
//! RFC 5646 case-normalization spec independently of the implementation. The
//! casing of each subtag is asserted separately (language *lowercase*, script
//! *Titlecase*, region *UPPERCASE*) so that an impl which normalizes only some
//! subtag kinds (e.g. lowercases everything, or leaves the input verbatim)
//! fails a specific, named assertion rather than sliding through.
//!
//! ## Mutations this seam catches (each flips it RED once production lands).
//!
//! - **Drop language lowercasing** (`"EN-us".parse()` keeps `"EN"`): fails
//!   `en_us_canonicalizes_case` at `as_bcp47()` and `language()`.
//! - **Drop script Titlecasing** (`"sr-cyrl-RS"` keeps `"cyrl"`): fails
//!   `script_titlecases` at `script()` and the full-tag assert.
//! - **Drop region uppercasing** (`"en-us"` keeps `"us"`): fails the
//!   `region()` / `as_bcp47()` asserts.
//! - **Accessor returns the wrong slice** (e.g. `region()` returns the script):
//!   fails the per-subtag `assert_eq!`s.
//! - **`Display` diverges from `as_bcp47()`** (e.g. re-lowercases, or emits the
//!   raw input): fails `display_round_trips_byte_identically`.
//! - **`Default` is not `EN_US`** (e.g. empty, or `und`): fails
//!   `default_is_en_us_const`.
//! - **`FromStr` accepts malformed tags** (empty / `"x-"` privateuse-only /
//!   a 9-char primary subtag that violates the 1*8ALPHA language rule): fails
//!   `malformed_tags_are_rejected` — the `parse()` must return `Err`, not a
//!   lenient best-effort tag.
//!
//! ## AP#18 revert-replay.
//!
//! Once `crates/openapp-geo/src/locale.rs` lands and this seam is GREEN,
//! reverting that module (or removing the `pub use locale::Locale;` export) must
//! send this file back to a hard COMPILE failure — proving the seam is wired to
//! the real production carrier and not to a local shim.
//!
//! ## Greenability trace (planned mechanism → this observable).
//!
//! - NEW `crates/openapp-geo/src/locale.rs`: `pub struct Locale(LocaleRepr)` over
//!   an owned normalized BCP-47 tag (zero new geo deps — std only); `impl FromStr`
//!   does the ABNF subtag split + per-kind case fold; `language()/script()/region()`
//!   return the cached subtag slices; `as_bcp47() -> &str`; `impl Display`;
//!   `Default = en-US`; `const EN_US`/`FR`/`DE`/`JA`/`AR`. Registered beside the
//!   existing `pub use` block at `crates/openapp-geo/src/lib.rs:50-57`.
//! - Geo's `[dependencies]` stays empty (hard invariant; Q1 of the design
//!   council homes the carrier in geo *because* it can be done std-only).
//!
//! ## DO NOT delete, `#[ignore]`, weaken, or invert this file.
//!
//! It is the executable acceptance gate for the geo `Locale` carrier. It is
//! intentionally compile-RED on `main` until p5i18n-02 lands the production
//! module, then becomes a GREEN regression seam. Editing it to compile against a
//! stand-in, or relaxing the literal expectations, defeats the gate.
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (card p5i18n-02 / cluster C1).
//! Decisions: docs/build/Phase5.0-i18n/DECISIONS.md Q1 (geo home, carrier-only)
//! + Q4 (canonical BCP-47 string is the single representation).
//! Gap today: `crates/openapp-geo/src/lib.rs:41-57` — no `mod locale` /
//! `pub use locale::Locale;`; `crates/openapp-geo/src/locale.rs` does not exist.

use std::str::FromStr;

use openapp_geo::Locale;

/// `"EN-us"` (mixed/wrong case) canonicalizes to `"en-US"`: language lowercased,
/// region uppercased. Every expected value is a fixed literal, not a re-derivation.
#[test]
fn en_us_canonicalizes_case() {
    let loc: Locale = "EN-us".parse().expect("`EN-us` is a valid BCP-47 tag");
    assert_eq!(
        loc.as_bcp47(),
        "en-US",
        "FromStr must lowercase language + uppercase region"
    );
    assert_eq!(
        loc.language(),
        "en",
        "language() subtag must be lowercase `en`"
    );
    assert_eq!(loc.region(), "US", "region() subtag must be UPPERCASE `US`");
}

/// `"sr-cyrl-RS"` canonicalizes to `"sr-Cyrl-RS"`: the 4-letter script subtag is
/// Titlecased while language stays lowercase and region stays uppercase. This is
/// the band-aid-killer — an impl that only lowercases (or only touches region)
/// produces the wrong script casing and fails here.
#[test]
fn script_titlecases() {
    let loc: Locale = "sr-cyrl-RS"
        .parse()
        .expect("`sr-cyrl-RS` is a valid BCP-47 tag");
    assert_eq!(
        loc.as_bcp47(),
        "sr-Cyrl-RS",
        "script subtag must be Titlecased"
    );
    assert_eq!(loc.language(), "sr", "language() must be lowercase `sr`");
    assert_eq!(loc.script(), "Cyrl", "script() must be Titlecase `Cyrl`");
    assert_eq!(loc.region(), "RS", "region() must be UPPERCASE `RS`");
}

/// `Display` must round-trip byte-identically to `as_bcp47()` — same canonical
/// form, not the raw input and not a re-lowercasing. Checked on a mixed-case
/// input so a `Display` impl that emits the original string would diverge.
#[test]
fn display_round_trips_byte_identically() {
    let loc: Locale = "EN-us".parse().expect("`EN-us` parses");
    assert_eq!(
        loc.to_string(),
        "en-US",
        "Display must emit the canonical tag"
    );
    assert_eq!(
        loc.to_string(),
        loc.as_bcp47(),
        "Display must equal as_bcp47() byte-for-byte"
    );

    let sr: Locale = "sr-cyrl-RS".parse().expect("`sr-cyrl-RS` parses");
    assert_eq!(sr.to_string(), "sr-Cyrl-RS");
    assert_eq!(sr.to_string(), sr.as_bcp47());
}

/// `Locale::default()` is exactly the `EN_US` const carrier (canonical `"en-US"`),
/// asserted via both value equality and the rendered tag so neither a wrong const
/// nor a wrong `Default` slides through.
#[test]
fn default_is_en_us_const() {
    assert_eq!(
        Locale::default(),
        Locale::EN_US,
        "Default must be the EN_US const"
    );
    assert_eq!(
        Locale::default().as_bcp47(),
        "en-US",
        "EN_US const must render `en-US`"
    );
}

/// Each shipped `const` constructor carries the expected canonical tag. Literal
/// pins per const — a maker that swaps two consts (e.g. `FR` holding `de`) fails
/// the specific row.
#[test]
fn const_constructors_carry_canonical_tags() {
    assert_eq!(Locale::EN_US.as_bcp47(), "en-US");
    assert_eq!(Locale::FR.as_bcp47(), "fr");
    assert_eq!(Locale::DE.as_bcp47(), "de");
    assert_eq!(Locale::JA.as_bcp47(), "ja");
    assert_eq!(Locale::AR.as_bcp47(), "ar");
}

/// Malformed tags MUST return `Err` from `FromStr` — the carrier is a strict
/// RFC 5646 parser, not a lenient best-effort wrapper. Empty, a privateuse-only
/// `"x-"` fragment, and a 9-character primary subtag (the language ABNF caps the
/// primary subtag at 8 ALPHA) each violate the grammar.
#[test]
fn malformed_tags_are_rejected() {
    assert!(
        "".parse::<Locale>().is_err(),
        "empty string is not a BCP-47 tag"
    );
    assert!(
        "x-".parse::<Locale>().is_err(),
        "a bare privateuse `x-` prefix is malformed"
    );
    assert!(
        "abcdefghi".parse::<Locale>().is_err(),
        "a 9-char primary subtag exceeds the 1*8ALPHA language rule"
    );
    // Cross-check via the explicit `FromStr` path (the `parse()` calls above
    // route through the same impl, but pinning it directly guards against a
    // `parse`-only convenience shim that doesn't share the validation).
    assert!(Locale::from_str("x-").is_err());
}
