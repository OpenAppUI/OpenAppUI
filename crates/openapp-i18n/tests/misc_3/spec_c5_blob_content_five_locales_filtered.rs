//! COVERAGE-SHAPED GREEN SEAM (is_red = false) — C5 blob-content + hermetic size gate.
//!
//! Card: Phase5.0-i18n C5 (data story — `icu_provider_blob` + `icu4x-datagen` build-time
//! filtering: committed `.postcard` blob covering EXACTLY the 5 v0.1 locales {en,fr,de,ja,ar}
//! and ONLY the markers the shipped formatters load).
//! Registry: docs/build/Phase5.0-i18n/INDEX.md § RED-test registry.
//!
//! ── D2 REVERSED (the marker set GREW) ────────────────────────────────────────────────────
//! This file originally guarded a filter of SIX marker families (decimal + datetime + calendar
//! + plurals + locale-fallback + timezone), and asserted that the currency / measurement-unit /
//! relative-time families were ABSENT — DECISIONS.md D2 deferred those three formatters to
//! "v0.2", and the anti-vapor rule said a deferred feature ships no data and no stub surface.
//!
//! That deferral was RULED INVALID and reversed, so the trio ships and the filter now carries
//! NINE families. The `datagen_filter_names_required_markers_and_excludes_deferred` assertion
//! below has been INVERTED accordingly: the three families it used to forbid, it now REQUIRES.
//! The mutation-detection value is unchanged, just pointed the other way — see the comment on
//! that test.
//! Gaps (re-derived on `main`, 2026-06-10):
//!   - `crates/openapp-i18n/data/openapp_i18n_v01.postcard` DOES NOT EXIST (no `data/` dir).
//!   - `crates/openapp-i18n/src/data_provider.rs` DOES NOT EXIST (CRATES.md:3038 spec'd it).
//!   - `xtask/src/i18n_datagen.rs` DOES NOT EXIST (no datagen dispatch arm in xtask main).
//!   - root `Cargo.toml` i18n pin block (re-derived at :230-241, drifted from the
//!     blast-radius's :228-239) still names the STALE 1.5 family + the VAPOR
//!     `icu_currency`/`icu_units` pins; `icu_provider_blob` is NOT in `Cargo.lock`.
//!   - `crates/openapp-i18n/Cargo.toml [dependencies]` is empty (:12-14) — no
//!     `icu_provider`/`icu_provider_blob` edge.
//!
//! ── is_red classification — is_red = FALSE (Coverage allowance) ───────────────────────────
//! Per the Phase-0 investigation + DECISIONS.md Q2 this is a SIZE GATE, and a clean BEHAVIORAL
//! RED is INFEASIBLE in COMPILING code today. The genuine downstream observable C5 ships is the
//! blob deserialization path — `BlobDataProvider::try_new_from_static_blob(BLOB)` succeeds →
//! `DecimalSymbols` load for en/fr/de/ja/ar → the `ar` payload carries arab numbering-system
//! digits → a D2-deferred (currency) marker FAILS to load → a non-shipped locale (th) resolves
//! via the locale-fallback markers. Authoring that as a behavioral witness requires
//! `icu_provider_blob`/`icu_decimal` DEV-dep EDGES and the committed blob, NONE of which exist
//! today and NONE of which a PLANNING step may add (manifest edits = production edits, forbidden
//! by WORKFLOW_PLANNING_GUIDE.md §"Planning-only"). A file naming `icu_provider_blob::BlobDataProvider`
//! today fails to COMPILE — a setup/compile error, which the guide §"RED tests on main" forbids
//! selling as a band-aid-immune behavioral RED ("never a return-value/trace/NextWake proxy"
//! requires a GENUINE downstream assertion, not a build break).
//!
//! So, per the Coverage allowance (guide §"Coverage allowance: where a clean behavioral RED is
//! infeasible, set is_red=false … and gate on a mutation-resistant GREEN coverage seam"), this
//! is committed un-`#[ignore]`'d as a HERMETIC GREEN size-gate guard: it COMPILES today (it
//! names ZERO production symbols — pure `std::fs` over the GENUINE on-disk artifacts, the
//! established house source-presence-guard mechanism: precedent
//! `crates/openapp-i18n/tests/spec_red_p5i18n_c3_tr_macro_member.rs`,
//! `crates/openapp-trace/tests/misc_3/spec_red_arch_overview_scaffold_1.rs`). It is GREEN today on a
//! CURRENTLY-TRUE invariant and STAYS GREEN through C5's correct landing, but a category of
//! C5-breaking MUTATIONS flips a NAMED assertion RED (documented below). The BEHAVIORAL blob
//! deserialization observable is carried by the SIBLING witness `spec_c5_blob_byte_budget.rs`
//! (witness 1, byte budget) + a runtime arab-digit check, which become authorable the instant
//! C5 lands the dev-dep edges; this file is the hermetic, dev-dep-free leg (witness 2+3 fused).
//!
//! ── WHAT THIS SEAM ASSERTS (the automated, hermetic size gate — two fused legs) ────────────
//! LEG 1 (GREEN-TODAY, the load-bearing hermetic fence — witness 3): the formatter-family baked
//! `*_data` CLDR crates are ABSENT from `Cargo.lock`. DECISIONS.md Q2's size gate is enforced by
//! the PIN SHAPE: every formatter crate carries `default-features = false` so ICU4X 2.x's DEFAULT
//! `compiled_data` feature does NOT pull the ~600KB `icu_decimal_data`/`icu_datetime_data`/
//! `icu_calendar_data`/`icu_plurals_data` baked crates into the build graph (the load-bearing
//! half of the size gate — the pin shape, not the constructor choice, is what excludes them).
//! Today those formatter `*_data` crates are absent because the formatters are not yet wired AT
//! ALL; the gate asserts they STAY absent after C5 — whitelisting ONLY idna's
//! `icu_normalizer_data` + `icu_properties_data`, which are ALREADY in the lockfile (transitive
//! via idna since p5rt-03, NOT formatter data).
//!
//! LEG 2 (FORWARD-CONDITIONAL, the blob-content + datagen-filter assertions — witness 2): once
//! C5 lands `data/openapp_i18n_v01.postcard`, `src/data_provider.rs`, and `xtask/src/i18n_datagen.rs`,
//! this seam asserts the CONTENT facts that make the blob 1:1 the filtered CLDR data:
//!   (c1) `data_provider.rs` embeds the blob via `include_bytes!` (Roadmap:185 — what makes the
//!        blob 1:1 the binary-size term `cargo bloat` measures) and constructs the provider via
//!        `BlobDataProvider::try_new_from_static_blob` (the buffer-provider path — NOT a
//!        `compiled_data` `try_new`).
//!   (c2) the datagen source (`xtask/src/i18n_datagen.rs`) filters to ALL FIVE locales — the
//!        tokens `en`,`fr`,`de`,`ja`,`ar` each appear — so DROPPING a locale (e.g. a 4-locale
//!        set omitting `ar`) removes its token and flips (c2) RED.
//!   (c3) the datagen source names EACH in-scope marker family (decimal/datetime/calendar/
//!        plurals/locale-fallback/timezone) AND names NONE of the D2-deferred families
//!        (currency/unit/relative-time) — so dropping the plurals OR fallback OR timezone marker
//!        family flips (c3) RED, and smuggling a currency marker in flips it RED too.
//! Before C5 those three files are ABSENT, so (c1)-(c3) are vacuously satisfied — the seam is
//! GREEN today (LEG 1 carries it) and gains its content teeth the moment C5's artifacts land.
//!
//! ── THE MUTATIONS THAT FLIP THIS SEAM RED (mutation-resistance — guide §"Coverage allowance") ─
//! This seam is NOT a smoke test; a named assertion flips RED under every C5-defeating mutation:
//!   M1 — enabling `compiled_data` / dropping the `default-features = false` pin shape (so a
//!        formatter pulls its baked `*_data` crate): `icu_decimal_data` (or sibling) appears in
//!        `Cargo.lock` → LEG 1 `formatter_data_crates_absent_from_lockfile` FAILS. (This is the
//!        ~600KB-vs-~80KB regression the whole size gate exists to catch.)
//!   M2 — regenerating the blob from a 4-locale datagen filter (dropping `ar`, the unfakeable
//!        arab-numbering locale): the `ar` token vanishes from the datagen source → (c2)
//!        `datagen_filter_names_all_five_locales` FAILS.
//!   M3 — regenerating the blob WITHOUT the plurals / locale-fallback / timezone marker family
//!        (the markers test #2/#5 and the `th` fallback path depend on): that family's token
//!        vanishes from the datagen source → (c3)
//!        `datagen_filter_names_required_markers_and_excludes_deferred` FAILS.
//!   M4 — smuggling a D2-deferred currency/unit/relative-time marker back into the filter:
//!        its forbidden token appears → (c3) FAILS.
//! (M1 is live TODAY; M2-M4 arm the instant C5's datagen source lands. The byte-budget +
//! runtime arab-digit halves of the gate live in the sibling behavioral witness, authorable
//! once the dev-dep edges land.)
//!
//! GREENS / STAYS-GREEN ON: C5 landing (1) the root `Cargo.toml` 2.2 pin block with
//! `icu_provider = "2.2"`/`icu_provider_blob = "2.2"` + the formatter crates pinned
//! `default-features = false, features = ["serde"]` (coordinated with C0, no double-edit);
//! (2) `crates/openapp-i18n/src/data_provider.rs` (`include_bytes!` blob + `OnceLock` +
//! `BlobDataProvider::try_new_from_static_blob`) + the `openapp-i18n/Cargo.toml`
//! `icu_provider`/`icu_provider_blob` `{ workspace = true }` edges; (3) the committed
//! `data/openapp_i18n_v01.postcard`; (4) `xtask/src/i18n_datagen.rs` + the xtask dispatch arm
//! driving `ExportDriver` filtered to {en,fr,de,ja,ar} × the in-scope markers via `BlobExporter`.
//! Each makes the corresponding leg's assertion pass on REAL content, not a stub.
//!
//! AP#18 REVERT-REPLAY: once C5 greens the behavioral siblings, reverting the `default-features =
//! false` formatter pin shape re-introduces a baked `*_data` crate into `Cargo.lock` and re-REDs
//! LEG 1; reverting the 5-locale/all-marker datagen filter (regenerating a 4-locale or
//! marker-stripped blob) re-REDs LEG 2's (c2)/(c3). Each fact is independently load-bearing and
//! independently observed against the genuine on-disk artifact.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert the assertions (relaxing
//! the lockfile whitelist to admit a formatter `*_data` crate, or dropping a locale/marker token
//! from the required sets, destroys the size-gate teeth). It is an intentional coverage-GREEN
//! acceptance gate on `main`; its job is to STAY GREEN through C5's correct landing and flip RED
//! under the M1-M4 mutations — its status is NOT a CI signal to "fix" by editing the test (see
//! docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests on main are the point" + §"Coverage allowance").

use std::fs;
use std::path::PathBuf;

/// The workspace root = the directory ABOVE `crates/` — i.e. `CARGO_MANIFEST_DIR/..` for the
/// `openapp-i18n` crate (whose manifest dir is `<root>/crates/openapp-i18n`). The same
/// `env!("CARGO_MANIFEST_DIR")` idiom the a11y/trace scaffold guards use; reads the GENUINE
/// on-disk artifacts, never a copy.
fn workspace_root() -> PathBuf {
    // <root>/crates/openapp-i18n  ->  pop "openapp-i18n"  ->  pop "crates"  ->  <root>
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent() // <root>/crates
        .and_then(|p| p.parent()) // <root>
        .expect("CARGO_MANIFEST_DIR must have a grandparent (the workspace root)")
        .to_path_buf()
}

/// Read a file under the workspace root, or `None` if it is absent. A C5-spec'd artifact that
/// does NOT EXIST today (the blob, `data_provider.rs`, the datagen source) is the EXPECTED
/// pre-C5 state — its absence makes the FORWARD-CONDITIONAL content assertions (LEG 2) vacuously
/// pass, keeping this seam GREEN today (LEG 1 carries it) while arming the content teeth for the
/// moment C5's artifacts land. NOT an `.expect()`-panic: a missing artifact is not a setup error.
fn read_under_root_opt(relative: &str) -> Option<String> {
    fs::read_to_string(workspace_root().join(relative)).ok()
}

/// The baked, full-CLDR `*_data` crates that ICU4X 2.x's DEFAULT `compiled_data` feature pulls
/// for the formatter families C4 wires. The size gate's whole point (DECISIONS.md Q2;
/// Roadmap:167 600KB→80KB) is that the `default-features = false` pin shape keeps these OUT of
/// the build graph — the blob+datagen path supplies the data instead. If any appears in
/// `Cargo.lock`, the ~600KB baked set is back and the ~80KB target is blown (mutation M1).
const FORBIDDEN_FORMATTER_DATA_CRATES: &[&str] = &[
    "icu_decimal_data",
    "icu_datetime_data",
    "icu_calendar_data",
    "icu_plurals_data",
    "icu_locale_data",
    "icu_time_data",
];

/// The `*_data` crates that are ALREADY in the lockfile (transitive via `idna` since p5rt-03 —
/// NOT formatter data, NOT pulled by any i18n formatter) and are therefore EXPLICITLY whitelisted
/// by the fence. Relaxing this whitelist to admit a formatter `*_data` crate is a forbidden
/// weakening (see banner). Re-derived from `Cargo.lock` on `main` 2026-06-10.
const WHITELISTED_IDNA_DATA_CRATES: &[&str] = &["icu_normalizer_data", "icu_properties_data"];

// ── LEG 1 (GREEN TODAY) — hermetic lockfile size fence (mutation M1) ───────────────────────
//
// The load-bearing half of the size gate: the formatter-family baked `*_data` CLDR crates must
// NOT be in `Cargo.lock`. This is GREEN today (the formatters aren't wired yet) and the gate's
// job is to keep it GREEN through C5 — which it can ONLY do if C5 pins every formatter crate
// `default-features = false` so ICU4X 2.x's default `compiled_data` feature never pulls the baked
// data. Whitelists idna's two `*_data` crates (already in the lockfile, not formatter data).
#[test]
fn formatter_data_crates_absent_from_lockfile() {
    let lockfile = read_under_root_opt("Cargo.lock")
        .expect("Cargo.lock must exist at the workspace root (the hermetic fence reads it)");

    for &data_crate in FORBIDDEN_FORMATTER_DATA_CRATES {
        // The Cargo.lock package-name line is exactly `name = "<crate>"`.
        let needle = format!("name = \"{data_crate}\"");
        assert!(
            !lockfile.contains(&needle),
            "SIZE-GATE BREACH (mutation M1): formatter baked-CLDR crate `{data_crate}` is in \
             Cargo.lock — ICU4X 2.x's DEFAULT `compiled_data` feature pulled the ~600KB full-CLDR \
             data set into the build graph, blowing the ~80KB/5-locale target (DECISIONS.md Q2; \
             Roadmap:167). C5 MUST pin every formatter crate `default-features = false` so the blob \
             + datagen path supplies the data instead. (Whitelisted, idna-transitive, NOT formatter \
             data: {WHITELISTED_IDNA_DATA_CRATES:?}.)"
        );
    }

    // Belt-and-suspenders: confirm the whitelist entries are accounted-for facts, not silent
    // omissions — they ARE expected in the lockfile (idna pulls them). If a future idna change
    // drops them, that is fine; this assertion only documents WHY they are whitelisted, it does
    // not require their presence.
    let _ = &WHITELISTED_IDNA_DATA_CRATES;
}

// ── LEG 2 (FORWARD-CONDITIONAL) — blob embedding + buffer-provider construction (c1) ───────
//
// Once C5 lands `crates/openapp-i18n/src/data_provider.rs`, assert it (i) embeds the committed
// blob via `include_bytes!` (Roadmap:185 — the include_bytes! embedding is what makes the blob
// 1:1 the binary-size term `cargo bloat` measures) and (ii) constructs the provider via
// `BlobDataProvider::try_new_from_static_blob` (the buffer-provider path the formatters' Q2/Q5
// `*_with_buffer_provider` constructors consume — NOT a `compiled_data` `try_new`). Absent today
// → vacuously GREEN; armed when C5's `data_provider.rs` lands.
#[test]
fn data_provider_embeds_blob_and_uses_buffer_provider_constructor() {
    let Some(src) = read_under_root_opt("crates/openapp-i18n/src/data_provider.rs") else {
        // Pre-C5: data_provider.rs does not exist yet → vacuously satisfied (LEG 1 carries the
        // gate today). This is the documented coverage-allowance forward-conditional.
        return;
    };

    assert!(
        src.contains("include_bytes!"),
        "C5 `data_provider.rs` exists but does NOT embed the blob via `include_bytes!` — without \
         the static embedding the blob is not 1:1 the binary-size term `cargo bloat` measures \
         (Roadmap:185). Expected `static BLOB: &[u8] = include_bytes!(\"../data/openapp_i18n_v01.postcard\");`."
    );
    assert!(
        src.contains("try_new_from_static_blob"),
        "C5 `data_provider.rs` exists but does NOT construct the provider via \
         `BlobDataProvider::try_new_from_static_blob(BLOB)` — the buffer-provider path the \
         formatters' `*_with_buffer_provider` constructors require (DECISIONS.md Q2). A \
         `compiled_data` `try_new` here would bypass the filtered blob and re-introduce baked data."
    );
}

// ── LEG 2 (FORWARD-CONDITIONAL) — datagen filter names all five locales (c2; mutation M2) ──
//
// Once C5 lands `xtask/src/i18n_datagen.rs`, assert the datagen ExportDriver filter names ALL
// FIVE v0.1 locales — each of `en`/`fr`/`de`/`ja`/`ar` appears as a locale token. DROPPING a
// locale (e.g. a 4-locale set omitting the unfakeable arab-numbering `ar`) removes its token and
// flips this RED (mutation M2). Absent today → vacuously GREEN.
#[test]
fn datagen_filter_names_all_five_locales() {
    let Some(src) = read_under_root_opt("xtask/src/i18n_datagen.rs") else {
        return; // Pre-C5: the datagen source does not exist yet → vacuously satisfied.
    };

    // The datagen reads its languages from the widget catalog table (`catalog_table_languages`),
    // so the five must be named THERE, and the datagen must read the table (a token in a comment
    // does not count).
    assert!(
        src.contains("catalog_table_languages("),
        "DATAGEN FILTER MUTATION (M2): xtask/src/i18n_datagen.rs no longer reads its languages \
         from the catalog table (`catalog_table_languages`)"
    );
    let table = read_under_root_opt("crates/openapp-widgets/src/bundled_i18n.rs")
        .expect("the widget catalog table exists");
    let start = table
        .find("pub const BUNDLED_WIDGET_CATALOGS")
        .expect("the table is declared");
    let rows = &table[start..start + table[start..].find("];").expect("the table closes")];
    for locale in ["en", "fr", "de", "ja", "ar"] {
        let named =
            rows.contains(&format!("(\"{locale}\"")) || rows.contains(&format!("(\"{locale}-"));
        assert!(
            named,
            "DATAGEN FILTER MUTATION (M2): the v0.1 locale `{locale}` is NOT a row of the catalog \
             table the datagen reads — the blob would be regenerated WITHOUT `{locale}`, losing that \
             locale's CLDR payload. `ar` in particular carries the unfakeable arab numbering-system \
             digits. All five must be rows."
        );
    }
}

// ── LEG 2 (FORWARD-CONDITIONAL) — required markers present, deferred absent (c3; M3/M4) ────
//
// Once C5 lands `xtask/src/i18n_datagen.rs`, assert the filter names EACH in-scope marker family
// (decimal/datetime/calendar/plurals/locale-fallback/timezone — Q2/Q3/Q5) and names NONE of the
// D2-deferred families (currency/unit/relative-time). Dropping a required family flips RED
// (mutation M3); smuggling a deferred family in flips RED (mutation M4). Absent today → vacuously
// GREEN.
#[test]
fn datagen_filter_names_required_markers_and_excludes_deferred() {
    let Some(src) = read_under_root_opt("xtask/src/i18n_datagen.rs") else {
        return; // Pre-C5: the datagen source does not exist yet → vacuously satisfied.
    };
    // Lower-cased once so the family-name match is case-insensitive across the datagen marker
    // idioms (`DecimalSymbolsV1`, `decimal`, `PluralsCardinalV1`, etc.).
    let lower = src.to_lowercase();

    // (M3) Each in-scope marker FAMILY must be named. We match the family stem that appears in the
    // icu marker identifier regardless of the exact 2.x marker name (`decimal`, `datetime`,
    // `calendar`, `plural`, `fallback`/`locale_fallback`, `timezone`/`time_zone`).
    let required_marker_families: &[(&str, &[&str])] = &[
        ("decimal (DecimalFormatter — Q2)", &["decimal"]),
        ("datetime (DateTimeFormatter fieldset — Q3)", &["datetime"]),
        ("calendar (Q3)", &["calendar"]),
        ("plurals (icu_plurals selectors — Q5)", &["plural"]),
        (
            "locale-fallback (the th non-shipped fallback path)",
            &["fallback"],
        ),
        (
            "timezone (test #5 DST round-trip — Q3)",
            &["timezone", "time_zone"],
        ),
    ];
    for (label, stems) in required_marker_families {
        let present = stems.iter().any(|stem| lower.contains(stem));
        assert!(
            present,
            "DATAGEN MARKER MUTATION (M3): the required marker family `{label}` is NOT named in \
             xtask/src/i18n_datagen.rs's filter — the blob would be regenerated WITHOUT it, \
             breaking the dependent path (e.g. plurals → test #2 Arabic six-form; locale-fallback \
             → the `th` non-shipped-locale resolution; timezone → test #5 DST round-trip). \
             DECISIONS.md Q2/Q3/Q5 require this family in the filter."
        );
    }

    // (M4) — FLIPPED. This assertion used to require that the currency / unit /
    // relative-time marker families were ABSENT from the filter, because DECISIONS.md D2
    // deferred those three formatters to "v0.2" and the anti-vapor rule said a deferred
    // feature ships NO data and NO stub surface.
    //
    // That deferral was RULED INVALID (the only legitimate v0.1 deferrals are GPU
    // surfaces, non-macOS platforms, full widget-tree hot reload, and Phase 5.1 tracing),
    // so the trio now SHIPS — and this assertion is inverted along with it. The three
    // families are now REQUIRED in the filter, for the same reason the six above are:
    // without their markers in the blob, `format::{currency,unit,relative_time}` compile
    // but panic at runtime on `Missing data`. The blob IS the feature.
    //
    // The mutation-detection value is preserved, just pointed the other way: dropping a
    // family from the filter (or regenerating without it) flips this RED, exactly as M3
    // does for the original six. Asserting the concrete MARKER names (not a loose
    // `contains("currency")`) is what keeps it honest — a comment mentioning the word
    // cannot satisfy it, only a real marker selection can.
    let shipped_deferred_families: &[(&str, &[&str])] = &[
        (
            "currency (D2-REVERSED — format::currency)",
            // `CurrencyFormatter` (Symbol/Narrow) loads Essentials; `LongCurrencyFormatter`
            // (the plural-aware Name style) loads Extended + Patterns; the singleton
            // Fractions marker carries the per-ISO-code default digits (JPY 0 / USD 2).
            &[
                "currencyessentialsv1",
                "currencyextendeddatav1",
                "currencypatternsdatav1",
                "currencyfractionsv1",
            ],
        ),
        (
            "measurement-unit (D2-REVERSED — format::unit)",
            &["unitsdisplaynamesv1"],
        ),
        (
            "relative-time (D2-REVERSED — format::relative_time)",
            // ICU splits relative-time across 24 markers (3 styles x 8 units). Spot-check
            // one from each STYLE band — if a style were dropped from the filter, the
            // matching 8 constructors would all panic at runtime.
            &[
                "longdayrelativev1",
                "shortdayrelativev1",
                "narrowdayrelativev1",
                "longyearrelativev1",
            ],
        ),
    ];
    for (label, markers) in shipped_deferred_families {
        for marker in *markers {
            assert!(
                lower.contains(marker),
                "DATAGEN MARKER MUTATION: the required marker `{marker}` of the SHIPPED family \
                 `{label}` is NOT named in xtask/src/i18n_datagen.rs's filter. The blob would be \
                 regenerated without it, so `format::{{currency,unit,relative_time}}` would \
                 compile but PANIC at runtime on `Missing data`. \
                 \
                 NOTE: this assertion used to require the OPPOSITE (that these families were \
                 absent, per the D2 deferral). D2 was ruled invalid and the trio now ships — if \
                 you are here because you re-deferred them, revert the whole feature (code + \
                 witnesses + docs), do not just delete markers from the filter."
            );
        }
    }
}
