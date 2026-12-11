//! Ship-gate: trybuild runs only in the full gate (card `w5-58`).
//!
//! A `trybuild::TestCases` case spawns a nested cargo build of a fixture
//! crate against the whole dependency graph. In the five-crate loop, the ten
//! slowest tests (90–355 s EACH) were such cases, and they serialised on
//! trybuild's own target directory. So:
//!
//! - a compile-PASS control or a runtime probe is an ordinary in-process test.
//!   It compiles with its family target once, and it is "executable" by
//!   construction;
//! - a compile-FAIL witness keeps trybuild, in ONE standalone driver per
//!   crate that the nextest default filter excludes and `scripts/staff_test.sh`
//!   runs as its gate leg.
//!
//! Decided from the tree (AP#15 source-presence): which files call trybuild,
//! where they sit, what they call, and what the filter and the gate script say.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// The one driver allowed to keep compile-PASS cases, and why: those
/// fixtures cannot compile in-process.
const PASS_ALLOWED: &[(&str, &str)] = &[(
    "crates/openapp-i18n/tests/ui_tr.rs",
    "`tr!` reads OPENAPP_I18N_DIR at the fixture's COMPILE time: in-process it would \
     bake that env into a shared-target test crate (the shared-target i18n poison)",
)];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(read) = fs::read_dir(dir) {
        for e in read.flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    walk(&p, out);
                }
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
}

/// Every test source that drives trybuild, as a workspace-relative path.
/// A fixture under a `ui*` directory is compiled BY trybuild, not a driver.
fn trybuild_drivers() -> Vec<(String, String)> {
    let root = root();
    let mut dirs = vec![root.join("tests")];
    if let Ok(read) = fs::read_dir(root.join("crates")) {
        for e in read.flatten() {
            dirs.push(e.path().join("tests"));
        }
    }
    let mut out = Vec::new();
    for dir in dirs {
        let mut files = Vec::new();
        walk(&dir, &mut files);
        for f in files {
            let src = fs::read_to_string(&f).unwrap_or_default();
            // Comments are blanked by the one lexer (`xtask::walk`).
            let code: String = xtask::walk::lex(&src)
                .expect("source-presence input must lex")
                .without_comments()
                .to_owned();
            if code.contains("trybuild::") || code.contains("TestCases::new") {
                let rel = f
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                // This gate names the API in its own strings.
                if rel == "tests/misc_1/conf_trybuild_is_gate_only.rs"
                    || rel == "tests/misc_1/conf_no_stray_per_file_test_targets.rs"
                {
                    continue;
                }
                out.push((rel, code));
            }
        }
    }
    out.sort();
    out
}

/// A driver's nextest binary name: a standalone `tests/<stem>.rs` target.
/// `None` for a module inside a family directory.
fn standalone_stem(rel: &str) -> Option<String> {
    let parts: Vec<&str> = rel.split('/').collect();
    let n = parts.len();
    (n >= 2 && parts[n - 2] == "tests").then(|| parts[n - 1].trim_end_matches(".rs").to_string())
}

/// **No compile-PASS trybuild case outside the gate.** A `.pass(` case is a
/// control or a runtime probe: it belongs in-process, in its family target.
/// A trybuild call inside a family target runs in every loop.
///
/// RED before w5-58: conf_4 `conf_styleable_ranges` and
/// `conf_token_valued_lengths` (12 `.pass`), spec_2's duplicate, and the
/// openapp-widget / openapp-model drivers' `.pass` cases.
#[test]
fn no_trybuild_pass_case_outside_the_gate() {
    let mut offenders = Vec::new();
    for (rel, code) in trybuild_drivers() {
        if standalone_stem(&rel).is_none() {
            offenders.push(format!(
                "{rel}: drives trybuild from inside a family target (it runs in every loop)"
            ));
            continue;
        }
        let passes = code.matches(".pass(").count();
        if passes > 0 && !PASS_ALLOWED.iter().any(|(p, _)| *p == rel) {
            offenders.push(format!(
                "{rel}: {passes} compile-PASS case(s) — move each fixture in-process as a \
                 module with a #[test] that calls it"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} trybuild case site(s) outside the gate-only compile-fail drivers:\n  {}\n\
         (allowed to keep .pass: {})",
        offenders.len(),
        offenders.join("\n  "),
        PASS_ALLOWED
            .iter()
            .map(|(p, why)| format!("{p} — {why}"))
            .collect::<Vec<_>>()
            .join("; ")
    );
}

/// **Every trybuild driver is gate-only**: the nextest default filter
/// excludes its binary, and `scripts/staff_test.sh`'s gate leg names it. The
/// loop never spawns a nested cargo build; the full gate still runs every
/// compile-fail witness.
///
/// RED before w5-58: all five drivers ran in every loop.
#[test]
fn every_trybuild_binary_is_gate_only() {
    let root = root();
    let nextest = fs::read_to_string(root.join(".config/nextest.toml")).expect("nextest.toml");
    let filter = nextest
        .lines()
        .find(|l| l.trim_start().starts_with("default-filter"))
        .unwrap_or("")
        .to_string();
    let staff = xtask::audit_all::staff_commands(&root)
        .expect("parsed executable staff legs")
        .join("\n");
    let mut offenders = Vec::new();
    for (rel, _) in trybuild_drivers() {
        let Some(stem) = standalone_stem(&rel) else {
            continue; // named by the other arm
        };
        let bin = format!("binary({stem})");
        if !filter.contains(&format!("not {bin}")) {
            offenders.push(format!(
                "{rel}: `{bin}` is not excluded by the nextest default-filter"
            ));
        }
        if !staff.contains(&bin) {
            offenders.push(format!(
                "{rel}: `{bin}` is not run by the executable staff roster"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} trybuild driver(s) are not gate-only:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
