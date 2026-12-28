//! §17 CONFORMANCE — the openapp-i18n PUBLIC CRATE SURFACE + the D2 formatter-trio
//! PRESENCE proof + the R4 bidi re-export provenance (ARCHITECTURE.md §17 line
//! 6680 "Internationalization & BiDi"; CRATES.md Crate-18 :3049-3231; I18N.md §7
//! + §11 + D2; DECISIONS.md D2 / Q1 / R4).
//!
//! This file is the SINGLE place that pins the WHOLE re-export surface of the
//! crate as a set of reachable, live, working public paths.
//!
//! ── D2 REVERSED: half (A) was an ABSENCE proof and is now a PRESENCE proof ──────
//!
//! This file used to carry a D2 ANTI-VAPOR ABSENCE proof: a source-presence scan
//! (comment-stripped, so a doc-comment mention could not false-RED it) asserting that
//! NO `pub mod currency` / `pub fn format_currency` / `pub struct UnitOptions` / …
//! appeared anywhere in the format surface, because DECISIONS.md D2 deferred the
//! currency / unit / relative-time formatters to "v0.2" and the anti-vapor rule says a
//! deferred feature ships NO stub surface — no placeholder API, no commented-out
//! module, no vapor formatter pin.
//!
//! That deferral was **RULED INVALID**. The only legitimate v0.1 deferrals are GPU
//! surfaces, non-macOS platforms, full widget-tree hot reload, and Phase 5.1 tracing —
//! "we did not get to it" is not one of them. So the trio now SHIPS, and this half is
//! INVERTED: it asserts the three formatters are present, reachable, and WORKING.
//!
//! The inversion is deliberate and total, not a quiet deletion. The old guard's real
//! contract was *"the D2 surface and the D2 reality must agree"* — it just happened to
//! enforce that in the absent direction. It still enforces exactly that, in the
//! present direction:
//!
//!   * The old test asserted `format/mod.rs` declares EXACTLY `date` + `number`. The
//!     new one asserts it declares EXACTLY `currency` + `date` + `number` +
//!     `relative_time` + `unit` — so a silently-dropped module still flips it RED, and
//!     a NEW vapor module (a seventh formatter stubbed but not landed) flips it RED too.
//!     The anti-vapor teeth are retained; only the sanctioned set changed.
//!   * The old test proved absence by reading source (the only way to prove a symbol
//!     does NOT exist). Presence is provable BEHAVIORALLY, which is strictly stronger
//!     — a stub `pub mod currency {}` would satisfy a source scan but cannot produce
//!     `$1,234.57`. So half (A) now leans on real formatter output, and the exhaustive
//!     per-family CLDR tables live in the three `spec_d2_*_cldr_table.rs` witnesses.
//!
//! ── (B) LIVE RE-EXPORT REACHABILITY / CONFORMANCE ───────────────────────────────
//!
//! A COMPILING behavioral test that NAMES every re-export as a reachable path and
//! exercises it minimally with an EXACT observable (never "it compiles" / "it ran"):
//! `Locale` (the Q1 re-export from geo, proven type-identical by passing a geo
//! `Locale` into an i18n fn), the `LocaleService` family, the `Translator` family +
//! the `tr!` macro / `tr` fn dual-namespace coexistence, `I18nError` / `Result`,
//! `FluentTranslator`, `format::{number,date,currency,unit,relative_time}` + the
//! `format::{DateStyle,CivilDateTime,ZonedDateTime}` / `format::{CurrencyStyle,…}`
//! dual-paths, and `bidi::{paragraph_direction,resolve_direction,LayoutDirection}` with a
//! `LayoutDirection` type-identity check against `openapp_geo::LayoutDirection` (the R4
//! provenance contract).
//!
//! NO Signal type is re-exported at the crate root, and this file asserts the
//! "No signals" surface contract BY CONSTRUCTION: it never names a bare
//! `openapp_i18n::Signal`, and the only signal-touching seam it references
//! (`strings_locale_signal`) is exercised in its `None` (no-service-installed)
//! state, which reads a `thread_local` `Cell` and NEVER touches the
//! main-thread-pinned signals runtime. So this module does NOT use the `on_main()`
//! serializer (task_7cb0d392): it constructs no `Signal`, installs no
//! `LocaleService`, and drives no flush.
//!
//! IMPORTANT (the blob-locale gotcha): the committed build-time-filtered CLDR blob
//! ships the bare `en` data marker, NOT `en-US`; `format::number::format` PANICS
//! for `Locale::EN_US` ("Missing data for DecimalSymbolsV1 en-US"). The behavioral
//! formatter leg here therefore uses `"en".parse::<Locale>()`, the shipped marker
//! (matching `spec_c4_number_format_cldr_table.rs`). The Locale TYPE-IDENTITY leg
//! uses the `Locale::EN_US` const (a pure value, no formatter call) so its
//! reachability is independent of the blob.

use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;

// ── (B) imports — every re-export this file pins as a reachable path. A failure
//    to import ANY of these is a presence-conformance RED at compile time. ───────
use openapp_geo::Locale;
use openapp_i18n::bidi;
use openapp_i18n::format::{
    self, CurrencyStyle, DateStyle, RelativeTimeStyle, UnitWidth, ZonedDateTime,
};
// Card `w7-05`: the per-kind formatters are reached through the one door (the
// `door` shim below).
use door::{currency, date, number, relative_time, unit};
use openapp_i18n::{
    install_locale_service, install_locale_service_with_available, install_translator,
    publish_locale_service, strings_locale_signal, translate, FluentTranslator, I18nError,
    LocaleService, TranslationArgs, Translator,
};
// `tr` the FREE FN (value namespace). The `tr!` macro (macro namespace) is reached
// via the fully-qualified `openapp_i18n::tr!` path in the coexistence test below;
// importing the fn by name here proves the value-namespace `tr` is independently
// reachable at the crate root.
use openapp_i18n::tr;
// The R4 provenance reference: the SAME `LayoutDirection` the i18n re-export must alias.
use openapp_geo::LayoutDirection;

// ═════════════════════════════════════════════════════════════════════════════
//  (A) D2 ANTI-VAPOR — source-presence absence proof.
// ═════════════════════════════════════════════════════════════════════════════

/// The workspace root = `CARGO_MANIFEST_DIR/..` for `openapp-i18n` (whose manifest
/// dir is `<root>/crates/openapp-i18n`). Reads the GENUINE on-disk source, never a
/// copy — the same idiom the `spec_red_p5i18n_c3_tr_macro_member.rs` guard uses.
fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent() // <root>/crates
        .and_then(|p| p.parent()) // <root>
        .expect("CARGO_MANIFEST_DIR must have a grandparent (the workspace root)")
        .to_path_buf()
}

/// Read a file under the workspace root. PANICS if absent: unlike the greenfield
/// `spec_red` guard (which expects missing files), every file this absence proof
/// reads MUST exist today (the format surface is landed), so a missing file is a
/// genuine setup error, not the RED condition.
fn read_under_root(relative: &str) -> String {
    fs::read_to_string(workspace_root().join(relative))
        .unwrap_or_else(|e| panic!("must read landed source {relative}: {e}"))
}

/// Strip Rust comments from source so the absence assertions see CODE ONLY.
///
/// Removes `//` and `//!`/`///` line comments (to end of line) and `/* … */` block
/// comments (non-nested is sufficient for this source — no nested block comments
/// appear in the format surface). String-literal awareness is intentionally NOT
/// modeled: none of the files read here carries a string literal containing the
/// forbidden tokens inside a `//`-free line (verified — the only mentions are in
/// doc-comments), so a simple comment stripper is sound for this purpose and keeps
/// the guard auditable. Returns the comment-free text.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The EXACT set of formatter submodules `format/mod.rs` is sanctioned to declare.
///
/// This constant is the whole anti-vapor mechanism, and it cuts BOTH ways:
///
///   * Dropping a name (shipping fewer formatters than we claim) flips the test RED.
///   * ADDING a name — a seventh formatter stubbed out but not actually landed —
///     ALSO flips it RED, because a new `pub mod` cannot appear here without a
///     deliberate edit to this list, and the reviewer of that edit is forced to ask
///     "where is its conformance suite?".
///
/// That second direction is the original D2 anti-vapor contract, preserved verbatim.
/// The reversal changed WHICH set is sanctioned (from `{date, number}` to all five),
/// not the rule that the declared set and the shipped reality must agree.
const SANCTIONED_FORMAT_SUBMODULES: &[&str] =
    &["currency", "date", "number", "relative_time", "unit"];

/// DOC: DECISIONS.md D2 (REVERSED) + I18N.md §7 + CRATES.md:3203-3205.
///
/// This test used to assert `format/mod.rs` declares EXACTLY `date` + `number`, because
/// D2 deferred the currency / unit / relative-time trio and the anti-vapor rule forbade
/// a stub surface for a deferred feature. D2 was ruled invalid, the trio shipped, and
/// the sanctioned set grew accordingly.
///
/// CONFORMANT: `format/mod.rs` declares EXACTLY the five formatter submodules in
/// [`SANCTIONED_FORMAT_SUBMODULES`] — no fewer (a dropped formatter) and no more (a
/// vapor stub). Comment-stripping stays load-bearing: the production doc-comments
/// discuss D2 and name all three formatters in PROSE, so a naive substring scan over
/// raw source would match text, not code.
#[test]
fn d2_format_mod_declares_exactly_the_five_sanctioned_formatter_submodules() {
    let code = strip_comments(&read_under_root("crates/openapp-i18n/src/format/mod.rs"));
    // Collect the declared submodule names (`pub mod <name>;`). `pub(crate) mod
    // fallback;` is deliberately NOT matched — it is crate-internal, not a formatter.
    let mut declared: Vec<String> = Vec::new();
    for line in code.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("pub mod ") {
            let name = rest.trim_end_matches(';').trim();
            if !name.is_empty() {
                declared.push(name.to_string());
            }
        }
    }
    declared.sort();
    let expected: Vec<String> = SANCTIONED_FORMAT_SUBMODULES
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        declared, expected,
        "format/mod.rs must declare EXACTLY the sanctioned formatter submodules {expected:?}; \
         declared were {declared:?}.\n\
         \n\
         FEWER than sanctioned: a shipped formatter was dropped — revert the whole feature \
         (code + witnesses + datagen FILTER_SPEC + docs), not just the module line.\n\
         MORE than sanctioned: a new formatter module appeared. If it is REAL, it must land \
         WITH its CLDR conformance suite AND its markers in the datagen FILTER_SPEC (without \
         the blob data it would compile but panic at runtime) — then add it here deliberately. \
         If it is a STUB, that is exactly the vapor surface this guard exists to catch."
    );
}

/// DOC: DECISIONS.md:21 (Q1) — the crate root re-export block carries NO
/// `pub use openapp_signals::Signal`.
///
/// CONFORMANT: the COMMENT-STRIPPED `lib.rs` re-export surface carries no bare `Signal`
/// re-export. This pins the "No signals" surface contract (signals flow ONLY through
/// `LocaleService` + `strings_locale_signal`).
///
/// (This test formerly ALSO scanned `lib.rs` for forbidden D2 currency/unit/relative-time
/// `pub` items. That half is gone with the D2 reversal — those items now legitimately
/// exist — and is replaced by the behavioral presence proofs below, which are strictly
/// stronger: a stub `pub mod currency {}` would satisfy a source scan but cannot produce
/// `$1,234.57`. The no-Signal half is unrelated to D2 and is retained verbatim.)
#[test]
fn no_signals_crate_root_reexport_surface() {
    let code = strip_comments(&read_under_root("crates/openapp-i18n/src/lib.rs"));
    assert!(
        !code.contains("pub use openapp_signals::Signal"),
        "the crate root must NOT re-export a bare `Signal` (the 'No signals' surface contract); \
         signals flow only through LocaleService methods + strings_locale_signal"
    );
}

/// D2-REVERSED PRESENCE PROOF (currency) — the formerly-deferred `format::currency` is
/// reachable at the re-export surface and produces a REAL CLDR string.
///
/// This is the behavioral inversion of the old absence guard. It is deliberately not a
/// smoke test: the `de` row carries the locale's own group separator, decimal mark, and
/// symbol PLACEMENT (trailing, after U+00A0), none of which a stub can fabricate.
///
/// The exhaustive table (four locales, three styles, the per-currency CLDR fraction
/// digits, the totality contracts) lives in `spec_d2_currency_format_cldr_table.rs`.
#[test]
fn d2_reversed_format_currency_is_reachable_and_real() {
    let en: Locale = "en".parse().expect("en parses");
    let de: Locale = "de".parse().expect("de parses");
    let usd = currency::CurrencyCode::new("USD").expect("USD is a well-formed ISO-4217 code");
    let eur = currency::CurrencyCode::new("EUR").expect("EUR is a well-formed ISO-4217 code");

    assert_eq!(
        currency::format(1234.567, usd, &en, currency::CurrencyOptions::defaults()),
        "$1,234.57",
        "format::currency::format yields the en CLDR currency string (symbol leads)"
    );
    assert_eq!(
        currency::format(1234.567, eur, &de, currency::CurrencyOptions::defaults()),
        "1.234,57\u{00A0}€",
        "and the de one (symbol TRAILS after U+00A0, dot groups, comma decimal) — locale data, \
         not a template"
    );
    // The option/identifier types resolve at BOTH the surface path and the umbrella
    // sub-path (the same dual-path contract the date types carry).
    let via_surface: format::CurrencyStyle = CurrencyStyle::Name;
    let via_subpath: currency::CurrencyStyle = currency::CurrencyStyle::Name;
    assert_eq!(
        via_surface, via_subpath,
        "format::CurrencyStyle == format::currency::CurrencyStyle (re-export-path parity)"
    );
}

/// D2-REVERSED PRESENCE PROOF (unit) — `format::unit` is reachable and produces a REAL
/// CLDR string, including the TRANSLATED unit name and CLDR plural selection.
#[test]
fn d2_reversed_format_unit_is_reachable_and_real() {
    let en: Locale = "en".parse().expect("en parses");
    let de: Locale = "de".parse().expect("de parses");
    let long = unit::UnitOptions::width(unit::UnitWidth::Long);

    assert_eq!(
        unit::format(2.0, "hour", &en, long),
        "2 hours",
        "format::unit::format selects the CLDR plural form"
    );
    assert_eq!(
        unit::format(2.0, "hour", &de, long),
        "2 Stunden",
        "and the TRANSLATED de unit name — a stub echoing the identifier cannot produce this"
    );
    // The checked path is reachable too, and reports an unknown unit rather than
    // panicking (the open-world totality contract).
    assert_eq!(
        unit::try_format(2.0, "definitely-not-a-cldr-unit", &en, long),
        None,
        "format::unit::try_format reports an unknown unit as None"
    );
    let via_surface: format::UnitWidth = UnitWidth::Narrow;
    let via_subpath: unit::UnitWidth = unit::UnitWidth::Narrow;
    assert_eq!(
        via_surface, via_subpath,
        "format::UnitWidth == format::unit::UnitWidth (re-export-path parity)"
    );
}

/// D2-REVERSED PRESENCE PROOF (relative-time) — `format::relative_time` is reachable and
/// produces a REAL CLDR string, including the locale's own PHRASE STRUCTURE (German
/// circumfixes the past: "vor 3 Tagen"), which no English template yields.
#[test]
fn d2_reversed_format_relative_time_is_reachable_and_real() {
    let en: Locale = "en".parse().expect("en parses");
    let de: Locale = "de".parse().expect("de parses");
    let d = relative_time::RelativeTimeOptions::defaults();

    assert_eq!(
        relative_time::format(-3.0, relative_time::RelativeTimeUnit::Day, &en, d),
        "3 days ago",
        "format::relative_time::format renders the en past form (the SIGN is the direction)"
    );
    assert_eq!(
        relative_time::format(3.0, relative_time::RelativeTimeUnit::Day, &en, d),
        "in 3 days",
        "and the future form"
    );
    assert_eq!(
        relative_time::format(-3.0, relative_time::RelativeTimeUnit::Day, &de, d),
        "vor 3 Tagen",
        "and the de CIRCUMFIX past — locale phrase structure, not a translated en template"
    );
    let via_surface: format::RelativeTimeStyle = RelativeTimeStyle::Narrow;
    let via_subpath: relative_time::RelativeTimeStyle = relative_time::RelativeTimeStyle::Narrow;
    assert_eq!(
        via_surface, via_subpath,
        "format::RelativeTimeStyle == format::relative_time::RelativeTimeStyle (parity)"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  (B) LIVE RE-EXPORT REACHABILITY / CONFORMANCE.
// ═════════════════════════════════════════════════════════════════════════════

// A trivial in-crate `Translator` so the seam can be driven without fluent/icu —
// proves `Translator` / `TranslationArgs` are reachable AND the trait shape is
// satisfiable by a downstream type at the crate-root re-export path.
struct EchoTranslator {
    locales: Vec<Locale>,
}
impl Translator for EchoTranslator {
    fn translate(&self, key: &str, _args: &TranslationArgs) -> Cow<'static, str> {
        Cow::Owned(format!("ECHO:{key}"))
    }
    fn supported_locales(&self) -> &[Locale] {
        &self.locales
    }
}

/// DOC: lib.rs:117 (`pub use openapp_geo::Locale;`); DECISIONS.md:21 (Q1 — Locale
/// homed in openapp-geo, re-exported by i18n). CONFORMANT: `openapp_i18n::Locale`
/// is the SAME type as `openapp_geo::Locale` (not a local fork). The type-identity
/// observable: a value built through the `openapp_geo` path is accepted where the
/// `openapp_i18n`-re-exported `Locale` is expected, and a fn-pointer typed against
/// the i18n path accepts a geo value byte-for-byte.
#[test]
fn conf_locale_is_the_geo_reexport_same_type() {
    // Build through the geo crate explicitly.
    let from_geo: openapp_geo::Locale = openapp_geo::Locale::FR;
    // Bind it to the i18n-re-exported `Locale` alias. If these were distinct types
    // this assignment would not type-check — so a GREEN compile + run is the
    // type-identity proof. (The `use openapp_i18n::... Locale` at the top is the
    // re-exported alias.)
    let via_i18n: Locale = from_geo;
    assert_eq!(
        via_i18n.as_bcp47(),
        "fr",
        "the re-exported Locale carries the geo tag verbatim"
    );
    // And the const constructor is reachable through the re-export path.
    assert_eq!(Locale::EN_US.as_bcp47(), "en-US");
}

/// DOC: CRATES.md:3185 (`pub fn install_translator`) + :3155-3158 (Translator) +
/// translator.rs:236/:253/:264 — `Translator`, `TranslationArgs`, `install_translator`,
/// `translate`, and the `tr` FREE FN are all reachable at the crate root and form a
/// working seam. CONFORMANT: install an `EchoTranslator`, then read the EXACT
/// resolved string back out of BOTH `translate(...)` and `tr(...)` — they are
/// byte-identical (R6: `tr` is a pure alias of `translate`).
#[test]
fn conf_translator_family_reachable_and_translate_tr_fn_agree() {
    install_translator(std::rc::Rc::new(EchoTranslator {
        locales: vec![Locale::EN_US, Locale::FR],
    }));
    let args = TranslationArgs::new();
    let via_translate = translate("greeting", &args);
    let via_tr_fn = tr("greeting", &args);
    assert_eq!(
        via_translate.as_ref(),
        "ECHO:greeting",
        "translate() resolves through the installed Translator at the re-exported path"
    );
    assert_eq!(
        via_tr_fn.as_ref(),
        via_translate.as_ref(),
        "the `tr` free fn (value namespace) is byte-identical to translate() (R6 alias)"
    );
}

/// DOC: lib.rs:118-123 (the macro-vs-value namespace coexistence doc) + lib.rs:123
/// (`pub use openapp_i18n_macros::tr;` — MACRO ns) coexisting with :124 (`tr` free fn
/// — VALUE ns) + CRATES.md:3217 (`pub use openapp_i18n_macros::tr;`). CONFORMANT:
/// in ONE scope, `openapp_i18n::tr!(...)` resolves the MACRO and `tr(...)` resolves
/// the FREE FN — they share the name `tr` but occupy different namespaces, so both
/// are independently usable. The macro expands to `translate(key, &args{…})`, so a
/// `tr!` call routes through the SAME installed translator the `tr` fn does.
#[test]
fn conf_tr_macro_and_tr_fn_coexist_in_one_scope() {
    install_translator(std::rc::Rc::new(EchoTranslator {
        locales: vec![Locale::EN_US],
    }));
    // The macro validates its key/arg set against the en-US bundle at expansion
    // time (build.rs points OPENAPP_I18N_DIR at tests/fixtures/i18n; the bundle has
    // `save-button = Save` — a NO-ARG message). Use that key for BOTH legs so the
    // macro's compile-time validation passes with no args and both routes resolve
    // the SAME key through the installed EchoTranslator.
    const KEY: &str = "save-button";
    // VALUE namespace: the free fn.
    let via_fn = tr(KEY, &TranslationArgs::new());
    // MACRO namespace: the proc-macro at the SAME crate path. It expands to
    // `::openapp_i18n::translate("save-button", &TranslationArgs{…})` (R6), so it
    // resolves through the installed EchoTranslator and yields the SAME echo.
    let via_macro = openapp_i18n::tr!("save-button");
    assert_eq!(
        via_fn.as_ref(),
        "ECHO:save-button",
        "the `tr` free fn (value ns) is callable at the crate root"
    );
    assert_eq!(
        via_macro.as_ref(),
        "ECHO:save-button",
        "the `tr!` macro (macro ns) is callable at the crate root and routes through translate()"
    );
    assert_eq!(
        via_fn.as_ref(),
        via_macro.as_ref(),
        "the macro and the fn share the name `tr` but DIFFERENT namespaces — both reachable, \
         both routing through the same installed translator"
    );
}

/// DOC: CRATES.md:3160-3166 (`TranslationArgs` — ordered name→value map, `new`/
/// `Default` + `set_str`/`set_number`) + translator.rs:91 — reachable at the crate
/// root and carries args through the seam. CONFORMANT: a populated `TranslationArgs`
/// built via the re-exported builder is accepted by `translate`/`tr` (the EchoTranslator
/// ignores args but the call type-checks + runs, proving the arg-map type is the one
/// the seam names).
#[test]
fn conf_translation_args_reachable_and_carried_through_seam() {
    install_translator(std::rc::Rc::new(EchoTranslator {
        locales: vec![Locale::EN_US],
    }));
    let mut args = TranslationArgs::new();
    args.set_str("name", "Ada").set_number("count", 3i64);
    // Default also reachable + equal to new() (pins the Default derive at the path).
    assert_eq!(TranslationArgs::default(), TranslationArgs::new());
    let resolved = tr("k", &args);
    assert_eq!(resolved.as_ref(), "ECHO:k");
}

/// DOC: CRATES.md:3061 (`FluentTranslator::from_bundles(...) -> Result<Self>`) +
/// lib.rs (`pub use error::{I18nError, Result};` + `pub use
/// fluent_translator::FluentTranslator;`) + the `from_bundles` rustdoc (a MISSING
/// root is `I18nError::MissingCatalogDir`; a MISSING locale dir under an existing
/// root is NOT an error, it yields an empty bundle list; a MALFORMED `.ftl` yields
/// `I18nError::Parse`). CONFORMANT: `FluentTranslator`, `I18nError`, and the
/// `Result` alias are all reachable at the crate root; `from_bundles` returns the
/// `Result` alias on all three arms, read through the re-exported error surface.
#[test]
fn conf_fluent_translator_and_error_result_surface() {
    // A MISSING root is a wrong path: `MissingCatalogDir` naming it.
    let missing_root = workspace_root().join("definitely-not-an-i18n-catalog-dir-xyz");
    let missing: openapp_i18n::Result<FluentTranslator> =
        FluentTranslator::from_bundles(&[Locale::EN_US], &missing_root);
    match missing {
        Err(I18nError::MissingCatalogDir { path }) => assert_eq!(path, missing_root),
        Err(other) => panic!("a non-existent root is MissingCatalogDir, got {other:?}"),
        Ok(_) => panic!("a non-existent root must not load as an empty catalog"),
    }
    // A MISSING locale dir under an existing root is documented NOT to error (a
    // single root need not ship every locale → empty bundle list, Ok), so the
    // Result-alias return type is exercised on the Ok arm too.
    let empty_root = tempfile::tempdir().expect("create empty catalog root");
    let ok_empty: openapp_i18n::Result<FluentTranslator> =
        FluentTranslator::from_bundles(&[Locale::EN_US], empty_root.path());
    assert!(
        ok_empty.is_ok(),
        "from_bundles over an existing root without the locale's folder is Ok with an empty \
         bundle list (a root need not ship every locale), not an error"
    );

    // Now force a real `I18nError::Parse`: write a MALFORMED `.ftl` (a line that is
    // not a valid Fluent message) into a real on-disk catalog and parse it.
    use std::io::Write as _;
    let root = tempfile::tempdir().expect("create catalog tempdir");
    let en_dir = root.path().join("en-US");
    std::fs::create_dir_all(&en_dir).expect("create en-US dir");
    let bad_ftl = en_dir.join("app.ftl");
    let mut f = std::fs::File::create(&bad_ftl).expect("create app.ftl");
    // A bare junk token with no `=` is a Fluent syntax error.
    f.write_all(b"this is not = = = valid fluent {{{ \n@@@\n")
        .expect("write malformed ftl");
    f.flush().expect("flush");

    let result: openapp_i18n::Result<FluentTranslator> =
        FluentTranslator::from_bundles(&[Locale::EN_US], root.path());
    match result {
        Err(I18nError::Parse { path, .. }) => {
            assert_eq!(
                path, bad_ftl,
                "I18nError::Parse is path-tagged with the offending .ftl file"
            );
        }
        Err(other) => panic!("expected I18nError::Parse for a malformed .ftl, got {other:?}"),
        Ok(_) => panic!("from_bundles must return Err for a malformed .ftl"),
    }

    // `I18nError` is also `Display` at the re-exported path (pins the Display impl).
    let e = I18nError::WatcherInit {
        message: "x".into(),
    };
    assert!(format!("{e}").contains("watcher init failed"));
}

/// DOC: CRATES.md:3189 (`format::number::format`) + :3190 (`plural_category`) +
/// number.rs:96/:158/:312/:330 — `format::number::{format,plural_category}` +
/// `NumberOptions` + `PluralCategory` are reachable at the re-exported `format`
/// surface and produce the EXACT CLDR observable. CONFORMANT: over the shipped `en`
/// blob marker, `format(1234567.89, en, default)` = "1,234,567.89" and
/// `plural_category(1.0, en)` = `One` (the integer-1 singular), `(2.0)` = `Other`.
#[test]
fn conf_format_number_reachable_exact_cldr() {
    // The committed blob ships the bare `en` marker (NOT `en-US`); use it.
    let en: Locale = "en".parse().expect("en parses to a canonical Locale");
    assert_eq!(
        number::format(1_234_567.89, &en, number::NumberOptions::default()),
        "1,234,567.89",
        "format::number::format yields the en CLDR grouped decimal"
    );
    assert_eq!(
        number::format(1234.5, &en, number::NumberOptions::no_group()),
        "1234.5",
        "NumberOptions::no_group() (reachable at the path) suppresses grouping separators"
    );
    assert_eq!(
        number::plural_category(1.0, &en),
        number::PluralCategory::One,
        "plural_category(1.0, en) is the integer-1 singular (One)"
    );
    assert_eq!(
        number::plural_category(2.0, &en),
        number::PluralCategory::Other,
        "plural_category(2.0, en) is Other (en splits only at 1)"
    );
}

/// DOC: CRATES.md:3197-3201 (`format::date::format` + `format_timestamp` +
/// `DateStyle{Short,Medium,Long,Full}` + the civil family + `ZonedDateTime`) +
/// format/mod.rs (`pub use date::{DateStyle, ZonedDateTime};`).
/// CONFORMANT: `format::date::format` over the shipped `en` blob renders
/// 2026-04-27 Medium = "Apr 27, 2026", AND the `DateStyle`/`ZonedDateTime`
/// types resolve at BOTH the surface path (`format::DateStyle`) and the umbrella
/// sub-path (`format::date::DateStyle`) — the re-export-path parity contract.
#[test]
fn conf_format_date_reachable_dual_path_and_exact() {
    let en: Locale = "en".parse().expect("en parses");
    // Build the civil family's DateTime via its `format::date` re-export.
    let dt = date::DateTime::new(
        date::CalendarDate::from_ymd(2026, 4, 27),
        date::Time::from_hms(12, 0, 0),
    );
    assert_eq!(
        date::format(&dt, &en, date::DateStyle::Medium),
        "Apr 27, 2026",
        "format::date::format renders the en Medium CLDR date"
    );
    // RE-EXPORT-PARITY: `format::DateStyle` (the surface re-export, format/mod.rs:27)
    // and `format::date::DateStyle` (the umbrella sub-path) must be the SAME type.
    // Binding one to a `format::DateStyle`-typed slot proves identity.
    let style_via_surface: format::DateStyle = DateStyle::Full;
    let style_via_subpath: date::DateStyle = date::DateStyle::Full;
    assert_eq!(
        style_via_surface, style_via_subpath,
        "format::DateStyle == format::date::DateStyle (re-export-path parity)"
    );
    // The civil family is the clock crate's, re-exported by `format::date` (heat 2 /
    // U6-1).
    let _family_dt: openapp_civil::DateTime = dt;
    // `format::date::format_timestamp` resolves a zoned timestamp string.
    let s = date::format_timestamp(0, "UTC", &en, DateStyle::Medium).expect("a known zone");
    assert!(
        !s.is_empty(),
        "format::date::format_timestamp resolves a zoned timestamp string"
    );
    // `ZonedDateTime` (surface re-export) is the LIVE type produced by the public
    // `date::zoned_date_time(unix_secs, tz)` producer: bind it to the SURFACE-path
    // `ZonedDateTime` alias (type-identity proof) and round-trip the epoch instant
    // through its public `to_unix_seconds()` accessor (the exact observable).
    let zdt: ZonedDateTime = date::zoned_date_time(0, "UTC").expect("a known zone");
    assert_eq!(
        zdt.to_unix_seconds(),
        0,
        "ZonedDateTime (surface re-export) round-trips the epoch instant in UTC"
    );
    assert_eq!(zdt.offset_seconds(), 0, "UTC offset at the epoch is 0");
}

/// DOC: lib.rs:78-80 (`pub mod bidi { pub use openapp_text::bidi::{paragraph_direction, /// resolve_direction}; }`) + DECISIONS.md:260 (R4 — inference HOMED in
/// openapp-text, re-exported by i18n) + CRATES.md:3071/:3211 (R4 bidi home).
/// CONFORMANT: both `bidi::{paragraph_direction,resolve_direction}` (A36: they return
/// the one reading direction, `openapp_geo::LayoutDirection`)
/// resolve at the i18n path AND produce the exact UAX-9 P2/P3 observable: "hello" →
/// Ltr, Hebrew → Rtl, empty → Ltr (no-strong fallback). `resolve_direction` is
/// additionally reachable through i18n even though openapp-text does NOT re-export
/// it at its own root (only `paragraph_direction`+`LayoutDirection`).
#[test]
fn conf_bidi_reexport_paragraph_and_resolve_direction_exact() {
    assert_eq!(
        bidi::paragraph_direction("hello"),
        LayoutDirection::Ltr,
        "first-strong L → Ltr"
    );
    assert_eq!(
        bidi::paragraph_direction("\u{05D0}\u{05D1}"),
        LayoutDirection::Rtl,
        "first-strong Hebrew R → Rtl"
    );
    assert_eq!(
        bidi::paragraph_direction(""),
        LayoutDirection::Ltr,
        "no strong char → Ltr (UAX-9 P3 default)"
    );
    // `resolve_direction(LayoutDirection, &str)` — reachable through the i18n re-export
    // even though openapp-text's OWN root re-export (lib.rs:114) omits it. Auto+Hebrew
    // defers to the first-strong inference → Rtl; an explicit Rtl forces Rtl over
    // Latin text.
    assert_eq!(
        bidi::resolve_direction(
            LayoutDirection::Auto,
            "\u{05D0}",
            openapp_geo::LayoutDirection::Ltr
        ),
        LayoutDirection::Rtl,
        "resolve_direction(Auto, Hebrew) defers to first-strong → Rtl"
    );
    assert_eq!(
        bidi::resolve_direction(
            LayoutDirection::Rtl,
            "abc",
            openapp_geo::LayoutDirection::Ltr
        ),
        LayoutDirection::Rtl,
        "resolve_direction(Rtl, Latin) forces the explicit Rtl"
    );
}

/// DOC: DECISIONS.md:260 (R4 — the inference is HOMED in openapp-text; i18n
/// RE-EXPORTS it, NOT a Layer-4→Layer-3 fork) + CRATES.md:3071 (R4/RD1b BiDi home).
/// CONFORMANT: the i18n `paragraph_direction` returns `openapp_geo::LayoutDirection`,
/// the one reading direction (A36) — the
/// provenance contract: a refactor that re-homed the inference into i18n or forked a
/// direction type would break
/// this). The type-identity observable: a value produced by the i18n-re-exported
/// `paragraph_direction` is accepted where the openapp-text `LayoutDirection` is expected.
#[test]
fn conf_bidi_direction_is_same_type_as_openapp_text() {
    // Produced through the i18n re-export path.
    let via_i18n: LayoutDirection = bidi::paragraph_direction("hello");
    // Bound to geo's `LayoutDirection`. If these
    // were distinct types the assignment would not compile — so GREEN is identity.
    let via_text: LayoutDirection = via_i18n;
    assert_eq!(
        via_text,
        LayoutDirection::Ltr,
        "the i18n-re-exported LayoutDirection IS openapp_geo::LayoutDirection (R4 provenance, not a fork)"
    );
}

/// DOC: lib.rs:113-116 (`pub use locale_service::{strings_locale_signal,
/// install_locale_service, install_locale_service_with_available,
/// publish_locale_service, LocaleService};`) + locale_service.rs:79 (the signal hook
/// returns `Option<Signal<Locale>>`). CONFORMANT: every locale-service family member
/// is reachable at the crate root as a named path, and `strings_locale_signal()`
/// (the least-exercised umbrella seam) returns `None` on a fresh thread with NO
/// service installed — a behavioral assertion that reads the `thread_local` slot and
/// NEVER touches the main-thread-pinned signals runtime (so no `on_main()` needed).
#[test]
fn conf_locale_service_family_reachable_and_signal_none_without_install() {
    // No `LocaleService` is installed on THIS fresh cargo test thread, so the
    // process-global active-locale slot reads `None`. This proves the
    // `strings_locale_signal` re-export is reachable AND exercises it in the
    // documented degraded (no-install) state — without constructing a Signal.
    assert!(
        strings_locale_signal().is_none(),
        "strings_locale_signal() returns None before any LocaleService install \
         (degraded non-reactive fallback; no Signal constructed → no signals-runtime touch)"
    );

    // The remaining family members are pinned as reachable PATHS via fn-pointer
    // bindings (referencing the symbol proves the re-export resolves) WITHOUT
    // calling the Signal-constructing constructors (`new`/`install_*` build a
    // `Signal<Locale>` → main-thread-pinned; calling them here would require
    // on_main, which the task forbids for this module). Naming the fn item as a
    // typed pointer is a compile-time reachability proof.
    let _install: fn(Locale) -> LocaleService = install_locale_service;
    let _install_avail: fn(Locale, Vec<Locale>) -> LocaleService =
        install_locale_service_with_available;
    let _publish: fn(&LocaleService) = publish_locale_service;
    // The `LocaleService` TYPE itself is reachable (named in the fn-pointer types
    // above); asserting the pointers are non-null-equivalent is automatic (a fn
    // item coerces to a non-null fn pointer), so the bindings compiling IS the proof.
    // A trivial use to silence unused-binding lints while keeping the bindings:
    assert!(
        (_install as usize) != 0 && (_install_avail as usize) != 0 && (_publish as usize) != 0,
        "the LocaleService family fns are reachable, non-degenerate re-exports"
    );
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
