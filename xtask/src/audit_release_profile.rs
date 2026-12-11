//! `cargo xtask audit-release-profile` — the standing gate against
//! **release-profile test rot**.
//!
//! # The rot this exists to catch
//!
//! A `#[cfg(not(debug_assertions))]` test body is compiled to *nothing* by the
//! default dev profile. Every workspace gate the house runs — `cargo nextest
//! run --workspace`, `scripts/staff_test.sh`, the CI `cargo build --workspace
//! --all-targets` step — runs the DEV profile. So a release-only test arm can
//! stop compiling and every gate stays green.
//!
//! That is not hypothetical. Signals-V2 made `Signal<T>` a non-`Copy` owning
//! handle. The migration to `{ let a = a.clone(); move || .. }` ran on the
//! `#[cfg(debug_assertions)]` twins and was skipped on the
//! `#[cfg(not(debug_assertions))]` twins *in the same files, in the same
//! commit* — twenty lines apart. `cargo build -p openapp-signals --release
//! --tests` had not compiled since, in three targets:
//!
//! ```text
//! error[E0382]: use of moved value: `a`
//!   --> tests/spec_flush-cycles_three_node_derived_only_cycle_caps_bounded.rs
//! error[E0382]: borrow of moved value: `c`
//!   --> tests/harden_flush-coalesce-cycles_cycle_cap_release_terminates_counted.rs
//! error[E0507]: cannot move out of index of `Vec<openapp_signals::Signal<i64>>`
//!   --> tests/spec_runaway_acyclic_effect_chain_classified_as_cycle.rs
//! ```
//!
//! ONE broken target fails the whole `--release` build, so the crate's ENTIRE
//! release-profile coverage — the cycle-cap termination contract, the
//! `assert_main_thread` release-no-op contract, the release thread-affinity
//! matrix — was unreachable, and no gate said so. Five adversarial waves
//! reported nothing about release for exactly this reason.
//!
//! # Why THIS placement (and not the two obvious alternatives)
//!
//! **Not an in-corpus `#[test]` that shells out to cargo.** Cargo takes an
//! exclusive advisory lock on the target directory. A `cargo build` spawned
//! from inside a test binary that `cargo nextest` itself launched blocks on
//! that lock until the outer run finishes — which cannot happen while the test
//! is waiting. That is a guaranteed deadlock, not a flake. Structurally
//! disqualifying.
//!
//! **Not a source-scan witness alone.** `adv_break_v2_wave6_release.rs::w3`
//! is exactly that, and its own verify pass
//! (`adv_break_v2_wave6_release_verify.rs::w1`) caught it under-reporting: `w3`
//! looked for two hard-coded `Copy`-era spellings and missed the third target
//! entirely, because that one rotted with a *different* error class (E0507
//! indexing-move rather than E0382 capture-move). A grep can only ever find
//! the constructs somebody already thought of. **Compiling it is the only
//! sound detector**, and the compiler enumerates the failure modes for free.
//!
//! **An xtask subcommand** is the house's established home for a gate that
//! must invoke the toolchain (`audit-mechanism-witness` already re-runs tests
//! with a mechanism reverted). It runs OUT of any nextest process, so there is
//! no target-lock conflict; it gives one canonical command a developer can run
//! locally *today* rather than a gate that only exists on a CI that is not yet
//! wired; and it can enforce its own membership, which a per-crate CI step
//! cannot (see `CRATES`: the crate list is still a hand list, so enrolment is
//! a diff a reviewer sees, but a release-only arm in an UNENROLLED crate now
//! fails the gate instead of going unnoticed — which is how the
//! `openapp-widget` arm had gone uncompiled since the V2 redesign).
//!
//! It is additionally wired as its own CI step, following the
//! `openapp-trace — release thread-affinity leg` precedent already in
//! `.github/workflows/ci.yml` — the same class of gap, closed the same way.
//! That leg is now SUBSUMED: `openapp-trace` is enrolled here, with the
//! features its witness needs, and this gate runs its whole release suite.
//!
//! # BUILD **and** RUN — and why the run took a second commit
//!
//! The first revision of this gate stopped at "it compiles", on the argument
//! that a witness whose observable is a `debug_assert`-backed diagnostic is
//! legitimately red in release, so sorting genuine regressions from designed
//! divergence is per-witness work rather than gate work.
//!
//! That argument was right about the work and wrong about the destination. The
//! per-witness work has since been done: the first release run of the repaired
//! profile had 31 reds, every one of them classified — 28 witnesses whose
//! observable is one of the crate's three `#[cfg(debug_assertions)]`
//! diagnostics are now gated to the profile that carries them (each with its
//! reason written at the site, and the RELEASE side of all three divergences
//! pinned from both sides by
//! `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`), two
//! were rewritten to pin a contract a later fix changed, and one was a recorded
//! council deferral, red in BOTH profiles, that has since been ADJUDICATED (the
//! owner ruled for the incumbent reclaim-FREEZE semantics) and re-baselined
//! onto the ruling — so it is green in both profiles now and its exclusion
//! entry is gone. With that done the release
//! suite is at parity with the debug suite, so the gate can assert the thing
//! that actually matters — the release profile PASSES — instead of the weakest
//! observable available at the time.
//!
//! A build-only gate would still have let every one of those 31 rot back in
//! silently: they all compiled.
//!
//! # The exclusion table is the whole of the gate's discretion
//!
//! `EXCLUDED` is ONE entry with a written reason, and it is the only thing
//! standing between "the release suite is green" and this gate's exit code.
//! Adding an entry is a diff a reviewer sees. Nothing here is allowed to
//! exclude a test that is red only in release — that is precisely the rot this
//! command exists to catch.
//!
//! It shrank from two entries to one when the wave-6 W6-PT reclaim-freeze
//! deferral was adjudicated: a deferral entry is a lease, not a home, and it is
//! deleted in the same commit as the ruling that ends it.
//!
//! # Cost — read this before wiring it somewhere that has to be fast
//!
//! A COLD run is measured in tens of minutes, and almost all of it is
//! `openapp-widget`: the release profile compiles its ~500 integration-test
//! binaries at `opt-level=3` with `lto=thin` and `codegen-units=1`. That is the
//! price of the coverage — those binaries are exactly where the release-only arm
//! this gate exists for lives, and nothing cheaper actually compiles it. A WARM
//! run (nothing touched) is seconds: the builds are no-ops and the suites are
//! the same nextest runs the debug gates make. The membership check runs FIRST
//! and is pure file reading, so an unenrolled crate fails in under a second
//! instead of after the build.
//!
//! # Exit codes
//!
//! `0` = every declared crate's release test profile compiles AND passes.
//! `1` = a crate fails to compile, or a release test fails (the underlying
//! tool's own output is forwarded verbatim).
//! `2` = tool error (cargo/nextest could not be invoked), OR a crate that
//! carries release-only test arms is not enrolled (see `Enrolled`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// One enrolled crate: the package name, and the cargo features its
/// release-relevant test targets need in order to EXIST.
///
/// The features field is not a nicety. `openapp-trace`'s release witness is
/// `#![cfg(feature = "testing")]` + `#![cfg(feature = "instrumentation")]` at
/// the file level, so a plain `cargo nextest run -p openapp-trace --release`
/// compiles that whole target to an empty crate and reports a green run that
/// exercised nothing. A gate that enrolls a crate and then runs it without the
/// features its arms live behind is vacuous in exactly the way this command
/// exists to prevent, one level up — so [`check_membership`] refuses to run
/// when a discovered arm sits behind a feature the entry does not declare.
struct Enrolled {
    krate: &'static str,
    /// Passed as `--features` to BOTH the build and the run. Empty = default
    /// features only.
    features: &'static [&'static str],
}

/// The crates whose release-profile TEST targets this gate compiles AND runs.
///
/// # Membership
///
/// A crate belongs here when it has release coverage the dev-profile gates
/// cannot reach. Two routes:
///
/// 1. **Mechanical** — at least one `#[cfg(not(debug_assertions))]` test arm.
///    The dev profile compiles those bodies to nothing, so they can rot
///    invisibly. This route is *enforced*: [`discover_release_arms`] scans the
///    workspace for such arms and [`check_membership`] FAILS the gate when it
///    finds one in a crate that is not enrolled. The hand list below stays a
///    hand list on purpose — enrolment should be a diff a reviewer sees — but
///    it can no longer silently fall behind the tree.
/// 2. **Judgement** — a test whose CONTRACT is release-specific even though it
///    is not spelled with a cfg. `openapp-trace` is the case: its witness
///    asserts that `assert_main_thread()` panics in BOTH profiles, and the
///    whole point of the card that wrote it is that the release half used to
///    compile to a no-op (audit C4 hole #2). The test is green in debug by
///    construction; only the release run means anything. No scan can decide
///    that — it is a human call, so route 2 is advisory, not enforced, and
///    each entry says why it is here.
///
/// This gate SUBSUMES the CI leg the module docs used to point at for
/// `openapp-trace` (`cargo test -p openapp-trace --features testing
/// --release`): that leg runs one profile of one crate, this runs the whole
/// release suite of every enrolled crate and asserts it passes.
const CRATES: &[Enrolled] = &[
    // Route 1, founding member. Its release arms pin the ARCH §4.3 cycle-cap
    // TERMINATION contract (as against the debug panic) and the release side of
    // the thread-affinity matrix.
    Enrolled {
        krate: "openapp-signals",
        features: &[],
    },
    // Route 2 (judgement). Until Y8 (A5-04, 2026-09-05) this was a Route 1
    // member: the reentrancy-guard witnesses had a `debug_assert` panic arm and
    // a release "drop the mutation" arm. Y8 made the contract profile-blind —
    // a re-entrant mutation is queued and delivered in BOTH profiles, and only
    // unbounded recursion panics, in BOTH — so the `cfg(not(debug_assertions))`
    // arms are gone and the scanner no longer finds any here. The crate stays
    // enrolled because the bug Y8 closed lived ONLY in release (the debug half
    // panicked before it could corrupt anything): the re-pinned DD5 witnesses
    // and `misc_7/y8_reentrant_queue_and_cap` are green in debug by
    // construction, and the release run is the half that proves the proxy
    // chains stay in sync where they used to desync.
    Enrolled {
        krate: "openapp-model",
        features: &[],
    },
    // Route 1. `seam_edge_c1_signal_cycle_detection.rs`'s release arm — the
    // openapp-widget-side half of the §4.3 cycle contract (flush RETURNS,
    // bounded, instead of panicking). It had not compiled since the V2
    // non-`Copy` handle migration; nothing said so, because the dev profile
    // compiles it to nothing.
    Enrolled {
        krate: "openapp-widget",
        features: &[],
    },
    // Route 2 (judgement). `release_thread_affinity_enforced.rs` — the C4
    // hole #2 witness: `assert_main_thread()` was `#[cfg(debug_assertions)]`
    // only, so a cross-thread slot touch in RELEASE was silent UB. The witness
    // asserts the panic in both profiles; the debug half was already green
    // before the fix, so the release run is the entire load. Both features are
    // required for the target to exist at all — `testing` for the subscriber
    // surface, `instrumentation` so the emit macros expand to real work.
    Enrolled {
        krate: "openapp-trace",
        features: &["testing", "instrumentation"],
    },
];

/// `(nextest test-name substring, reason)` — the ONLY tests this gate does not
/// require to pass in release.
///
/// The single entry is red in the DEBUG profile too, so it hides no
/// release-specific rot and stays owned by the ordinary crate gate. A test that
/// is red ONLY in release is exactly what this command exists to report and
/// must never be added here.
///
/// A second entry used to sit here: the wave-6 W6-PT deferral
/// `w2_reclaiming_a_tracked_dep_must_re_run_its_subscriber_not_freeze_it`,
/// deliberately red in both profiles while the doctrine question it raised was
/// open. The owner has since ADJUDICATED that question — a reclaimed tracked
/// dependency FREEZES its subscriber, finally — and the witness was re-baselined
/// onto the ruling at full strength (now
/// `w2_reclaiming_a_tracked_dep_freezes_its_subscriber_finally_and_never_reruns_it`,
/// plus a generated property arm). It passes in both profiles, so it is gated
/// like every other test and this table is back to its one host-artifact entry.
const EXCLUDED: &[(&str, &str)] = &[(
    "signal_cascade_within_budget_p99",
    "Wall-clock p99 budget; a known host artifact that is excluded from \
     the house's debug crate gate for the same reason. It measures the \
     machine, not the code.",
)];

/// Locate the workspace root by walking up from `CARGO_MANIFEST_DIR` until a
/// directory holds both a `Cargo.toml` and an `xtask/` directory. Mirrors
/// `audit_i18n::resolve_workspace_root`.
fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

// ─────────────────────────────────────────────────────────────────────────────
// Membership discovery — route 1 of [`CRATES`], enforced rather than trusted.
// ─────────────────────────────────────────────────────────────────────────────

/// What one crate's test code carries, as found by the scan.
#[derive(Default)]
struct Arms {
    /// `path:line` of every release-only test arm found.
    sites: Vec<String>,
    /// Features named by FILE-LEVEL `#![cfg(feature = "…")]` attributes in the
    /// files that carry those arms. An arm behind a feature the gate does not
    /// enable does not exist in the gate's build.
    gate_features: BTreeSet<String>,
}

/// Every RUST file that is test code, paired with the line the scan may start
/// at.
///
/// * everything under `tests/` is test code from line 0;
/// * a `src/` file is test code from its first `#[cfg(test)]` attribute onward
///   (the `#[cfg(test)] mod tests { … }` idiom — `openapp-signals`'
///   `signal.rs` really does keep a release arm inside one).
///
/// A `src/` file with no `#[cfg(test)]` is skipped entirely, which is what
/// keeps `openapp-platform`'s production `#[cfg(not(debug_assertions))]`
/// branches — and this file's own prose — out of the result.
fn test_code_files(crate_dir: &Path) -> Vec<(PathBuf, usize)> {
    let mut out = Vec::new();
    for directory in ["tests", "src"] {
        let path = crate_dir.join(directory);
        match std::fs::metadata(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => panic!("release source directory: {error}"),
        }
        let mut files = Vec::new();
        crate::walk::collect_rs_files(&path, &mut files).expect("release source walk");
        for file in files {
            if directory == "tests" {
                out.push((file, 0));
                continue;
            }
            let source = crate::walk::read_source(&file).expect("release test source");
            if let Some(from) = source
                .code()
                .lines()
                .position(|line| line.trim_start().starts_with("#[cfg(test)]"))
            {
                out.push((file, from));
            }
        }
    }
    out
}

/// Scan the workspace for release-only test arms, grouped by package name.
///
/// The match is on the ATTRIBUTE spelling (`#[cfg(not(debug_assertions))]` /
/// `#![cfg(…)]`), and a line whose first non-space characters begin a comment
/// is skipped — otherwise every paragraph in this very file that NAMES the
/// attribute would enrol `xtask`. The filter is deliberately one-sided: a
/// trailing `// #[cfg(not(debug_assertions))]` on a code line still counts,
/// because over-reporting costs a reviewer one look while under-reporting is
/// the silence this command exists to break.
fn discover_release_arms(root: &Path) -> BTreeMap<String, Arms> {
    const NEEDLE: &str = "cfg(not(debug_assertions))]";

    let roster = crate::roster::load(root).expect("release Cargo roster");
    let mut found: BTreeMap<String, Arms> = BTreeMap::new();
    for member in &roster.members {
        let dir = &member.directory;
        let name = &member.name;
        for (file, from) in test_code_files(dir) {
            let source = crate::walk::read_source(&file).expect("release test source");
            let text = source.without_comments();
            let rel = file
                .strip_prefix(root)
                .unwrap_or(&file)
                .display()
                .to_string();
            let mut hit_here = false;
            for (i, line) in source.code().lines().enumerate().skip(from) {
                let t = line.trim_start();
                if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                    continue;
                }
                if line.contains(&format!("#[{NEEDLE}")) || line.contains(&format!("#![{NEEDLE}")) {
                    hit_here = true;
                    found
                        .entry(name.clone())
                        .or_default()
                        .sites
                        .push(format!("{rel}:{}", i + 1));
                }
            }
            if hit_here {
                let entry = found.entry(name.clone()).or_default();
                for feat in file_level_cfg_features(text) {
                    entry.gate_features.insert(feat);
                }
            }
        }
    }
    found
}

/// `name` from a manifest's `[package]` table. Deliberately a two-line scan
/// rather than a TOML dependency: the only shape in this workspace is
/// `[package]` followed by `name = "…"`, and a gate should not need a parser to
/// answer a question this small.
#[cfg(test)]
fn package_name(manifest: &Path) -> Option<String> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let mut in_package = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_package = t == "[package]";
            continue;
        }
        if in_package {
            if let Some(rest) = t.strip_prefix("name") {
                let rest = rest.trim_start().strip_prefix('=')?.trim();
                return Some(rest.trim_matches('"').to_string());
            }
        }
    }
    None
}

/// Features named by FILE-LEVEL `#![cfg(feature = "…")]` inner attributes.
/// Only the inner form matters: it gates the WHOLE target out of existence,
/// which is what makes a run of it vacuous.
fn file_level_cfg_features(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix("#![cfg(feature") else {
            continue;
        };
        let Some(open) = rest.find('"') else { continue };
        let after = &rest[open + 1..];
        if let Some(close) = after.find('"') {
            out.push(after[..close].to_string());
        }
    }
    out
}

/// Enforce route 1 of [`CRATES`]: every crate the scan found must be enrolled,
/// and every feature its arms sit behind must be one the gate enables.
///
/// Returns the human-readable violations, empty when membership is sound.
fn check_membership(found: &BTreeMap<String, Arms>) -> Vec<String> {
    let mut problems = Vec::new();
    for (krate, arms) in found {
        match CRATES.iter().find(|e| e.krate == krate) {
            None => problems.push(format!(
                "`{krate}` carries {} release-only test arm(s) and is NOT enrolled in \
                 `CRATES`, so no gate has ever compiled or run them:\n{}\n  \
                 Add an `Enrolled` entry for it (with whatever `--features` its \
                 targets need to exist), then run this command again and fix \
                 whatever it reports. Do NOT delete the arms and do NOT \
                 `#[ignore]` them — an arm is release-only because the contract \
                 it pins is release-specific, so deleting it deletes that \
                 contract's only coverage.",
                arms.sites.len(),
                arms.sites
                    .iter()
                    .map(|s| format!("    * {s}\n"))
                    .collect::<String>()
                    .trim_end()
            )),
            Some(entry) => {
                let missing: Vec<&String> = arms
                    .gate_features
                    .iter()
                    .filter(|f| !entry.features.contains(&f.as_str()))
                    .collect();
                if !missing.is_empty() {
                    problems.push(format!(
                        "`{krate}` is enrolled, but its release-only arms live in \
                         target(s) gated behind cargo feature(s) this gate does not \
                         enable: {missing:?} (enabled: {:?}). Those targets compile \
                         to an EMPTY crate under this command, so it reports a green \
                         run that exercised nothing — the same silence this gate \
                         exists to break, one level up. Add the feature(s) to the \
                         crate's `Enrolled` entry.",
                        entry.features
                    ));
                }
            }
        }
    }
    problems
}

fn print_help() {
    eprintln!(
        "cargo xtask audit-release-profile\n\
         \n\
         Compiles AND RUNS the RELEASE test profile of every crate that\n\
         carries `#[cfg(not(debug_assertions))]` test arms, so neither a\n\
         release-only arm that stops compiling nor a release-only FAILURE can\n\
         hide behind the dev-profile gates.\n\
         \n\
         Crates covered: {crates:?}\n\
         Tests excluded: {excluded:?} (red in debug too — see EXCLUDED)\n\
         \n\
         Exit 0 = all compile and pass. Exit 1 = a crate's release test\n\
         profile is broken. Exit 2 = tool error.",
        crates = CRATES.iter().map(|e| e.krate).collect::<Vec<_>>(),
        excluded = EXCLUDED.iter().map(|(n, _)| *n).collect::<Vec<_>>()
    );
}

/// `--features a,b` for an entry, or nothing when it takes defaults.
fn feature_args(entry: &Enrolled) -> Vec<String> {
    if entry.features.is_empty() {
        Vec::new()
    } else {
        vec!["--features".to_string(), entry.features.join(",")]
    }
}

/// The same thing, for the echoed command line.
fn feature_note(entry: &Enrolled) -> String {
    if entry.features.is_empty() {
        String::new()
    } else {
        format!(" --features {}", entry.features.join(","))
    }
}

/// Compile one crate's release test targets. `Ok(())` on success, `Err(msg)`
/// when the compiler rejected it.
fn build_release_tests(root: &Path, entry: &Enrolled) -> Result<(), String> {
    let krate = entry.krate;
    let feature_args = feature_args(entry);
    eprintln!(
        "[audit-release-profile] cargo build -p {krate} --release --tests{}",
        feature_note(entry)
    );
    let status = Command::new(
        std::env::var("OPENAPP_CARGO")
            .or_else(|_| std::env::var("CARGO"))
            .unwrap_or_else(|_| "cargo".into()),
    )
    .current_dir(root)
    .args(["build", "-p", krate, "--release", "--tests", "--keep-going"])
    .args(&feature_args)
    .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(format!(
            "`cargo build -p {krate} --release --tests` FAILED.\n\
             \n\
             A `#[cfg(not(debug_assertions))]` test arm in `{krate}` no longer \
             compiles. The dev-profile gates cannot see this: they compile \
             those bodies to nothing. The compiler's diagnostics are above, \
             verbatim.\n\
             \n\
             Fix the arm — do NOT delete it and do NOT `#[ignore]` it. A \
             release-only arm exists because the contract it pins is \
             release-specific (cycle-cap TERMINATION rather than the debug \
             panic; `assert_main_thread` compiling to a no-op). Deleting it \
             deletes the only coverage that contract has."
        )),
        Err(e) => Err(format!("could not invoke cargo: {e}")),
    }
}

/// The nextest filter expression that skips every [`EXCLUDED`] test.
fn exclusion_filter() -> String {
    let terms: Vec<String> = EXCLUDED
        .iter()
        .map(|(name, _)| format!("test({name})"))
        .collect();
    format!("not ({})", terms.join(" or "))
}

/// Run one crate's release test suite. `Ok(())` when every non-excluded test
/// passed.
fn run_release_tests(root: &Path, entry: &Enrolled) -> Result<(), String> {
    let krate = entry.krate;
    let filter = exclusion_filter();
    let feature_args = feature_args(entry);
    eprintln!(
        "[audit-release-profile] cargo nextest run -p {krate} --release{} -E '{filter}'",
        feature_note(entry)
    );
    let status = Command::new(
        std::env::var("OPENAPP_CARGO")
            .or_else(|_| std::env::var("CARGO"))
            .unwrap_or_else(|_| "cargo".into()),
    )
    .current_dir(root)
    .args([
        "nextest",
        "run",
        "-p",
        krate,
        "--release",
        "--no-fail-fast",
        "-E",
        &filter,
    ])
    .args(&feature_args)
    .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => {
            let table: String = EXCLUDED
                .iter()
                .map(|(n, why)| format!("  * `{n}` — {why}\n"))
                .collect();
            Err(format!(
                "`cargo nextest run -p {krate} --release` FAILED.\n\
                 \n\
                 A test that the DEBUG gate reports as passing does not pass in \
                 the release profile. The failures are above, verbatim.\n\
                 \n\
                 Classify it — do NOT delete it, do NOT `#[ignore]` it, and do \
                 NOT add it to this command's exclusion table (that table is \
                 for tests already red in BOTH profiles, and it is ONE entry \
                 long on purpose):\n\
                 \n\
                 * If the test's observable is a `#[cfg(debug_assertions)]` \
                 diagnostic — the leak sentinel, the ARCH §4.3 cap PANIC, the \
                 `MemoEq` reflexivity check — it belongs to the debug profile. \
                 Gate it with `#[cfg(debug_assertions)]` and write the reason \
                 at the site, then check whether the RELEASE side of that \
                 divergence is still pinned by \
                 `spec_release-profile_debug_only_diagnostics_are_absent_by_\
                 design.rs`.\n\
                 * Otherwise it is a REAL release-profile defect, and it is the \
                 exact class this command was built to surface: the profile's \
                 test targets had not compiled since the V2 redesign, so no \
                 gate had run them at all.\n\
                 \n\
                 Currently excluded (red in debug too):\n{table}"
            ))
        }
        Err(e) => Err(format!("could not invoke cargo: {e}")),
    }
}

/// Run the gate. See the module docs for exit-code semantics.
pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return 0;
    }
    let root = resolve_workspace_root();
    eprintln!("[audit-release-profile] workspace root: {}", root.display());

    // MEMBERSHIP FIRST. A crate that carries release-only arms and is not
    // enrolled means this command has been reporting on a subset of the tree
    // while reading like a workspace gate — so it is an error, not a warning,
    // and it fires before any expensive build.
    let found = discover_release_arms(&root);
    let problems = check_membership(&found);
    if !problems.is_empty() {
        eprintln!(
            "[audit-release-profile] MEMBERSHIP IS UNSOUND — this gate does not \
             cover what it claims to:\n"
        );
        for p in &problems {
            eprintln!("  * {p}\n");
        }
        return 2;
    }
    for entry in CRATES {
        match found.get(entry.krate) {
            Some(arms) => eprintln!(
                "[audit-release-profile] {} — {} release-only test arm(s) found",
                entry.krate,
                arms.sites.len()
            ),
            // Not an error: route 2 of `CRATES` (a crate enrolled on judgement,
            // whose release coverage is real but is not spelled with a cfg).
            None => eprintln!(
                "[audit-release-profile] {} — no cfg-gated arms; enrolled on \
                 judgement (see its `Enrolled` entry)",
                entry.krate
            ),
        }
    }

    let mut broken: Vec<String> = Vec::new();
    for entry in CRATES {
        let krate = entry.krate;
        // COMPILE first, and skip the run when it fails: a build error already
        // names every rotted arm with the compiler's own diagnostics, and a
        // nextest invocation on top would only repeat them behind a harness.
        let outcome = build_release_tests(&root, entry).and_then(|()| {
            eprintln!("[audit-release-profile] BUILT {krate} — running the release suite");
            run_release_tests(&root, entry)
        });
        match outcome {
            Ok(()) => eprintln!("[audit-release-profile] OK   {krate}"),
            Err(msg) if msg.starts_with("could not invoke cargo") => {
                eprintln!("[audit-release-profile] TOOL ERROR: {msg}");
                return 2;
            }
            Err(msg) => {
                eprintln!("[audit-release-profile] FAIL {krate}\n{msg}");
                broken.push(krate.to_string());
            }
        }
    }

    if broken.is_empty() {
        eprintln!(
            "[audit-release-profile] PASS — release test profile compiles AND \
             passes for {} crate(s): {:?} (excluded: {:?})",
            CRATES.len(),
            CRATES.iter().map(|e| e.krate).collect::<Vec<_>>(),
            EXCLUDED.iter().map(|(n, _)| *n).collect::<Vec<_>>()
        );
        0
    } else {
        eprintln!(
            "[audit-release-profile] FAIL — release test profile is BROKEN in: \
             {broken:?}"
        );
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The release-arm attribute, assembled at RUNTIME rather than written as a
    /// literal.
    ///
    /// This is not squeamishness — it is the scanner working. [`discover_release_arms`]
    /// reads `src/` files from their first `#[cfg(test)]` attribute onward, and
    /// everything below that point in THIS file is test code by that rule. A
    /// literal attribute in a fixture string would therefore enrol `xtask` itself
    /// and fail [`check_membership`], truthfully: the scan cannot tell a fixture
    /// from the real thing, and it should not try.
    fn arm_attr() -> String {
        format!("#[cfg(not(debug_{}))]", "assertions")
    }

    /// ANTI-VACUITY. A guard that silently stops finding anything guards nothing,
    /// and a path typo or a layout change is all it would take. This pins that the
    /// scan still sees the two crates whose release arms we know exist (Y8 moved
    /// `openapp-model` to route 2 — see `CRATES`), and — the
    /// load-bearing half — that the WHOLE tree's discovered set is enrolled, so an
    /// unenrolled crate fails the ordinary `-p xtask` gate without anyone having to
    /// run the expensive command first.
    #[test]
    fn the_scan_still_finds_the_known_arms_and_membership_is_sound() {
        let root = resolve_workspace_root();
        let found = discover_release_arms(&root);

        for expected in ["openapp-signals", "openapp-widget"] {
            let arms = found.get(expected).unwrap_or_else(|| {
                panic!(
                    "the release-arm scan found NO arms in `{expected}`, which is \
                     known to carry them. Either the arms were deleted (check why \
                     — a release-only arm exists because the contract it pins is \
                     release-specific) or `discover_release_arms` has stopped \
                     working, in which case this gate's membership check has been \
                     silently guarding nothing. Discovered: {:?}",
                    found.keys().collect::<Vec<_>>()
                )
            });
            assert!(
                !arms.sites.is_empty(),
                "`{expected}` was discovered with an EMPTY site list"
            );
        }

        let problems = check_membership(&found);
        assert!(
            problems.is_empty(),
            "MEMBERSHIP IS UNSOUND — `cargo xtask audit-release-profile` does not \
             cover what it claims to:\n{}",
            problems
                .iter()
                .map(|p| format!("  * {p}\n"))
                .collect::<String>()
        );
    }

    #[test]
    fn an_unenrolled_crate_with_arms_is_a_membership_violation() {
        let mut found = BTreeMap::new();
        found.insert(
            "openapp-not-enrolled".to_string(),
            Arms {
                sites: vec!["crates/openapp-not-enrolled/tests/a.rs:7".to_string()],
                gate_features: BTreeSet::new(),
            },
        );
        let problems = check_membership(&found);
        assert_eq!(problems.len(), 1, "expected exactly one violation");
        assert!(
            problems[0].contains("openapp-not-enrolled")
                && problems[0].contains("NOT enrolled")
                && problems[0].contains("tests/a.rs:7"),
            "the violation must NAME the crate, say it is unenrolled, and point at \
             the site: {}",
            problems[0]
        );
    }

    #[test]
    fn an_arm_behind_an_unenabled_feature_is_a_membership_violation() {
        // `openapp-signals` IS enrolled, with no features. An arm of its behind a
        // feature the entry does not enable is the vacuous-run hazard: the target
        // compiles to an empty crate and the gate reports green over nothing.
        let mut found = BTreeMap::new();
        found.insert(
            "openapp-signals".to_string(),
            Arms {
                sites: vec!["crates/openapp-signals/tests/x.rs:1".to_string()],
                gate_features: ["some-feature".to_string()].into_iter().collect(),
            },
        );
        let problems = check_membership(&found);
        assert_eq!(problems.len(), 1, "expected exactly one violation");
        assert!(
            problems[0].contains("some-feature") && problems[0].contains("EMPTY crate"),
            "the violation must name the missing feature and say why it matters: {}",
            problems[0]
        );
        // ...and `openapp-trace`, which really does live behind two features, is
        // clean because its entry declares both.
        let mut ok = BTreeMap::new();
        ok.insert(
            "openapp-trace".to_string(),
            Arms {
                sites: vec!["crates/openapp-trace/tests/y.rs:1".to_string()],
                gate_features: ["testing".to_string(), "instrumentation".to_string()]
                    .into_iter()
                    .collect(),
            },
        );
        assert!(check_membership(&ok).is_empty());
    }

    #[test]
    fn only_file_level_cfg_feature_attributes_count() {
        let text = "#![cfg(feature = \"testing\")]\n\
                    #[cfg(feature = \"item-level\")]\n\
                    fn f() {}\n\
                    #![cfg(feature = \"instrumentation\")]\n";
        let feats = file_level_cfg_features(text);
        assert_eq!(feats, vec!["testing", "instrumentation"]);
    }

    #[test]
    fn a_comment_that_names_the_attribute_does_not_enrol_a_crate() {
        // The one-sided filter: a line that IS a comment is skipped, so the prose
        // in this very module's docs cannot enrol `xtask` — but a code line with a
        // trailing comment still counts, because under-reporting is the failure
        // mode this gate exists to break.
        let attr = arm_attr();
        let doc_line = format!("/// see {attr} for the release half");
        let code_line = format!("{attr} // the release arm");
        let is_hit = |l: &str| {
            let t = l.trim_start();
            !(t.starts_with("//") || t.starts_with('*') || t.starts_with("/*")) && l.contains(&attr)
        };
        assert!(!is_hit(&doc_line), "a doc comment must not count");
        assert!(is_hit(&code_line), "a code line must count");
    }

    #[test]
    fn package_name_reads_the_package_table() {
        let root = resolve_workspace_root();
        assert_eq!(
            package_name(&root.join("crates/openapp-signals/Cargo.toml")).as_deref(),
            Some("openapp-signals")
        );
    }
}
