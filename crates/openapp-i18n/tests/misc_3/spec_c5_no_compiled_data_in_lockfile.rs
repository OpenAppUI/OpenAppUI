//! SPEC (COVERAGE SEAM — GREEN BY DESIGN) — Phase 5.0-i18n entry **C5** (data
//! story; greened/held by production card **p5i18n-09** — the `default-features = false`
//! + `features = ["serde"]` pin discipline on the icu formatter family). This is the
//! standing Cargo.lock no-formatter-`*_data` fence: witness 3 of the three-witness C5 size
//! gate (witness 1 = byte budget; witness 2 = blob-content; both in
//! `spec_c5_blob_committed_and_size_bounded.rs` + the blob-content sibling).
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md § RED-test registry (entry C5 / card p5i18n-09).
//! Design inputs: DECISIONS.md Q2 ("do NOT enable `compiled_data`"; ship the
//! `icu_provider_blob` + `icu4x-datagen` build-time-filtered path); blast-radius
//! I18N_BUILDOUT_BLAST_RADIUS.md (entry C5; pins now at root Cargo.toml:230-241).
//!
//! ## Why this seam is GREEN, not RED (is_red = false — mutation-resistant fence)
//!
//! The thing C5 must PREVENT — `compiled_data` enablement on any icu formatter crate — is
//! already absent on `main` today: the formatter family (`icu_decimal` / `icu_datetime` /
//! `icu_calendar` / `icu_plurals` / `icu_time`) is not yet inherited at all, so its
//! baked-data sidecar crates (`icu_decimal_data` / `icu_datetime_data` / `icu_calendar_data`
//! / `icu_plurals_data` / `icu_time_data`) are NOT in `Cargo.lock`. A "RED" witness here
//! would have to assert the PRESENCE of something the spec forbids and the card must keep
//! out forever — which is not a gap to be greened but a regression to be fenced. Per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("Coverage allowance"): where a clean behavioral
//! RED is infeasible, gate on a **mutation-resistant GREEN seam** that runs GREEN today and
//! flips RED the moment the forbidden condition re-materializes.
//!
//! This seam parses the REAL workspace `Cargo.lock` (std-only, no toml dep — same
//! `CARGO_MANIFEST_DIR/../..` workspace-root idiom the sibling C3 scaffold guard uses) and
//! asserts, against genuine build-graph state, that NO `[[package]]` entry exists for any of
//! the five formatter `*_data` crates. It is band-aid-immune in the AP#15 sense: the
//! observable is the actual resolved dependency graph (`Cargo.lock` is the build's source of
//! truth — not a return value, a trace, a constant, or a `NextWake` proxy), so the ONLY way
//! to make a forbidden `*_data` crate appear is to genuinely enable `compiled_data`
//! somewhere in the graph. Any band-aid that "greens" the formatters by flipping on
//! `compiled_data` (dropping `default-features = false`, or adding `features =
//! ["compiled_data"]`) re-resolves the lockfile, re-materializes the `*_data` package, and
//! trips this fence.
//!
//! ## The whitelist (load-bearing — NOT ours to exclude)
//!
//! `icu_normalizer_data` and `icu_properties_data` ARE in the lockfile today (Cargo.lock,
//! re-derived 2026-06-10) — pulled transitively via `idna` (since p5rt-03, the same path
//! that put icu 2.2 core in the lockfile before this phase even started). They are CORE
//! data crates the normalizer/properties stack requires unconditionally and are not the
//! ~600KB formatter-CLDR path Q2 forbids. Asserting "no `*_data` at all" would false-RED on
//! these pre-existing, not-ours-to-exclude crates. The fence is therefore SPECIFIC to the
//! five FORMATTER `*_data` crates and explicitly EXEMPTS the two idna-derived ones. A
//! `whitelist_is_actually_in_lockfile` sanity leg pins that the whitelist names a REAL
//! present condition (not two dead strings that silently weaken the fence) — if idna's data
//! crates ever leave the graph, the whitelist must be re-derived, and this leg surfaces that.
//!
//! ## The mutation this seam catches (how it flips RED — AP#18 revert-replay)
//!
//! GREENS-STAYS-GREEN ON: p5i18n-09 landing the formatter pins with `default-features =
//! false` + `features = ["serde"]` (serde gates the buffer-provider deserialization path the
//! `try_new_with_buffer_provider` constructors use; `compiled_data` is a DEFAULT feature on
//! every ICU4X-2.x formatter crate, so `default-features = false` is the load-bearing half of
//! the size gate — the constructor choice alone does NOT exclude the `*_data` crates from the
//! build graph; the PIN SHAPE does).
//!
//! FLIPS RED ON (the mutations it kills):
//!   1. A formatter pin added/edited WITHOUT `default-features = false` → its `compiled_data`
//!      default feature pulls the matching `*_data` crate into `Cargo.lock` → RED.
//!   2. Any crate in the graph explicitly enabling `features = ["compiled_data"]` on a
//!      formatter → same `*_data` materialization → RED.
//!   3. A maker "fixing" a formatter test by switching a constructor from
//!      `try_new_with_buffer_provider` to the `compiled_data` `try_new` AND turning the
//!      feature on to make it compile → RED (the exact band-aid the ~80KB gate forbids).
//!
//! Because the observable is the resolved lockfile, the mutation-resistance is in the
//! build-graph reality, not in any in-test mock: a maker cannot green a formatter via
//! `compiled_data` without also re-RED-ing this fence, and editing this file to add a
//! formatter `*_data` crate to the whitelist (to silence it) is precisely the AP#18
//! revert-replay defect the verifier catches.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT add any of the five formatter
//! `*_data` crates to `WHITELISTED_DATA_CRATES`, weaken the exact-name match to a
//! substring/prefix that admits them, or invert the assertion — those are exactly the
//! band-aids this seam exists to forbid. Its GREEN status is the standing regression guard
//! for the Q2 "do NOT enable `compiled_data`" clause; it must flip RED if `compiled_data`
//! is ever enabled (see docs/build/WORKFLOW_PLANNING_GUIDE.md § "RED tests on main are the
//! point" + "Coverage allowance").

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// The five FORMATTER baked-data sidecar crates that `compiled_data` (the DEFAULT feature on
/// every ICU4X-2.x formatter crate) would drag into the build graph — the ~600KB-per-crate
/// CLDR path Q2 forbids. NONE of these may appear as a `[[package]]` in `Cargo.lock`. The
/// v0.1 number + date formatters reach their CLDR data exclusively through the committed
/// `BlobDataProvider` blob (C5 witnesses 1+2), never through these baked crates.
const FORBIDDEN_FORMATTER_DATA_CRATES: &[&str] = &[
    "icu_decimal_data",  // DecimalFormatter compiled_data — number::format path
    "icu_datetime_data", // DateTimeFormatter compiled_data — date::format path
    "icu_calendar_data", // calendar compiled_data — date::format path
    "icu_plurals_data",  // PluralRules compiled_data — plural-selector path (Q5)
    "icu_time_data",     // timezone compiled_data — date zoned/DST path (Q3)
    // `icu_experimental` homes the currency / measurement-unit / relative-time
    // formatters (ICU4X 2.x has no stable `icu_currency`/`icu_units`/
    // `icu_relativetime`). Those three shipped when the D2 deferral was reversed,
    // which put a SIXTH `compiled_data`-defaulting crate into the build graph — and
    // its baked sidecar is the biggest of the lot. The runtime + xtask edges both
    // pin it `default-features = false`; this entry is the fence that keeps them
    // honest, exactly as the five above do for the original formatters.
    "icu_experimental_data",
];

/// `*_data` crates that ARE legitimately in the lockfile today and are NOT ours to exclude:
/// `idna` pulls these transitively via the normalizer/properties stack (the same path that
/// put icu 2.2 core in the lockfile, since p5rt-03 — long before this phase). They are core
/// Unicode data, NOT the formatter-CLDR path Q2 forbids. The fence EXEMPTS them explicitly so
/// it does not false-RED on a pre-existing, not-ours condition.
const WHITELISTED_DATA_CRATES: &[&str] = &["icu_normalizer_data", "icu_properties_data"];

/// The workspace root = `CARGO_MANIFEST_DIR/../..` for the `openapp-i18n` crate (whose
/// manifest dir is `<root>/crates/openapp-i18n`). Same idiom the sibling C3 scaffold guard
/// uses to read the GENUINE on-disk root artifacts, never a copy.
fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent() // <root>/crates
        .and_then(|p| p.parent()) // <root>
        .expect("CARGO_MANIFEST_DIR must have a grandparent (the workspace root)")
        .to_path_buf()
}

/// Parse the set of `[[package]]` names out of the workspace `Cargo.lock`, std-only (no `toml`
/// dev-dep — this crate's `[dev-dependencies]` is empty by design and this seam adds none).
///
/// `Cargo.lock` v4 is a flat TOML table list; each package block opens with `[[package]]`
/// followed by a `name = "..."` line. We read the value of every `name = "..."` line — the
/// lockfile uses this key ONLY for package names — and collect them. Resolving the lockfile is
/// itself a precondition: a missing/unreadable `Cargo.lock` is a genuine setup failure (the
/// repo is always resolved), so we `.expect()` on the read rather than swallowing it into a
/// vacuous green.
fn lockfile_package_names() -> HashSet<String> {
    let lock_path = workspace_root().join("Cargo.lock");
    let contents = fs::read_to_string(&lock_path).unwrap_or_else(|err| {
        panic!(
            "C5 fence: the workspace `Cargo.lock` must be readable at `{}` to assert the \
             resolved build graph carries NO formatter `*_data` crate. A missing/unreadable \
             lockfile is a setup failure, not a pass. (read error: {err:?})",
            lock_path.display(),
        )
    });

    contents
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            // Match exactly `name = "<value>"` (the lockfile's only use of the `name` key).
            let rest = line.strip_prefix("name = \"")?;
            rest.strip_suffix('"').map(str::to_owned)
        })
        .collect()
}

// ── FENCE: no FORMATTER `*_data` crate is in the resolved build graph ───────────────────────
//
// The genuine observable: the resolved `Cargo.lock`. GREEN today (the formatter family is not
// yet inherited, so none of its `*_data` sidecars resolved). Flips RED the moment any
// `compiled_data` enablement re-materializes one of them. Exempts the two idna-derived data
// crates via the whitelist — they are core Unicode data, not the formatter-CLDR path Q2 forbids.
#[test]
fn no_formatter_compiled_data_crate_in_lockfile() {
    let packages = lockfile_package_names();

    let offenders: Vec<&str> = FORBIDDEN_FORMATTER_DATA_CRATES
        .iter()
        .copied()
        .filter(|name| packages.contains(*name))
        .collect();

    assert!(
        offenders.is_empty(),
        "C5 (Q2 'do NOT enable compiled_data') VIOLATED: the workspace `Cargo.lock` now \
         contains FORMATTER baked-data crate(s) {offenders:?}. ICU4X 2.x ships `compiled_data` \
         as a DEFAULT feature on every formatter crate; the only way one of these `*_data` \
         crates enters the resolved graph is if a formatter pin was inherited WITHOUT \
         `default-features = false`, or a `features = [\"compiled_data\"]` was turned on, or a \
         constructor was switched to the `compiled_data` `try_new`. That re-materializes the \
         ~600KB-per-crate CLDR path the v0.1 ~80KB size gate forbids — the number + date \
         formatters must reach CLDR data ONLY through the committed `BlobDataProvider` blob \
         (`try_new_with_buffer_provider`). Restore `default-features = false` + \
         `features = [\"serde\"]` on the formatter pins (root Cargo.toml). \
         Whitelisted (legitimately present, idna-derived, NOT formatter data): {whitelist:?}.",
        whitelist = WHITELISTED_DATA_CRATES,
    );
}

// ── WHITELIST SANITY: the exempted crates name a REAL present condition ──────────────────────
//
// Guards the whitelist from silently becoming two dead strings that weaken the fence. The two
// idna-derived data crates ARE in the lockfile today (Cargo.lock, re-derived 2026-06-10). If
// idna's transitive data graph ever changes so one leaves, the whitelist must be re-derived;
// this leg surfaces that drift instead of letting the exemption rot into a no-op. (This is a
// data-only assertion against the same real lockfile — it adds no foreign dep.)
#[test]
fn whitelist_is_actually_in_lockfile() {
    let packages = lockfile_package_names();

    for &allowed in WHITELISTED_DATA_CRATES {
        assert!(
            packages.contains(allowed),
            "C5 fence whitelist drift: `{allowed}` is whitelisted as an idna-derived, \
             not-ours-to-exclude data crate, but it is NOT in the workspace `Cargo.lock` \
             today. The whitelist must name a REAL present condition so it cannot silently \
             weaken the formatter-`*_data` fence into admitting a forbidden crate. Re-derive \
             `WHITELISTED_DATA_CRATES` against the current lockfile (idna's transitive data \
             graph changed) — and DO NOT add any FORMATTER `*_data` crate here to silence the \
             fence (that is the AP#18 revert-replay band-aid this seam exists to forbid).",
        );
    }
}

// ── GUARD-THE-GUARD: the parser actually sees the lockfile's packages ────────────────────────
//
// Forecloses a vacuous green where the parser returns an empty set (e.g. a future refactor
// breaks the `name = "..."` match) and `no_formatter_compiled_data_crate_in_lockfile` passes
// for the WRONG reason — finding zero offenders because it found zero packages at all. Asserts
// the parse yields a substantial package set AND sees a known-present anchor (`icu_provider`,
// the runtime data-plumbing crate already in the lockfile via idna's icu 2.2 core).
#[test]
fn lockfile_parse_is_not_vacuous() {
    let packages = lockfile_package_names();

    assert!(
        packages.len() > 100,
        "C5 fence guard-the-guard: parsed only {} package name(s) from `Cargo.lock` — the \
         workspace resolves to many hundreds. The `name = \"...\"` parse is broken, which \
         would make the formatter-`*_data` fence pass VACUOUSLY (zero offenders because zero \
         packages). Fix `lockfile_package_names`.",
        packages.len(),
    );

    assert!(
        packages.contains("icu_provider"),
        "C5 fence guard-the-guard: `icu_provider` (the ICU4X 2.2 runtime data-plumbing crate \
         already in `Cargo.lock` via idna) was not seen by the parser. The `name = \"...\"` \
         parse is dropping real packages, so the formatter-`*_data` fence cannot be trusted. \
         Fix `lockfile_package_names`.",
    );
}
