//! Ship-gate: a test the dev loop skips still runs in the full gate (card `w5-69`).
//!
//! The nextest `default-filter` (`.config/nextest.toml`) keeps a few tests out
//! of the dev loop: the trybuild compile-fail drivers (w5-58), the one
//! wall-clock real-frame smoke (w5-59), the on-screen present-buffer readback
//! (w5-69). Each is gate-only, never dropped: `scripts/staff_test.sh` runs it
//! in a leg of the workspace ship gate. An exclusion no leg names is a test
//! that silently never runs.
//!
//! The trybuild pin (`conf_trybuild_is_gate_only`) checks this for its drivers;
//! this arm generalises it to EVERY exclusion term of the filter.
//!
//! Decided from the tree (AP#15 source-presence): the filter line and the gate
//! script's text.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The filter's exclusion terms, each as the selector atoms it is made of:
/// `not binary(x)` → [`binary(x)`]; `not (binary(x) and test(=y))` →
/// [`binary(x)`, `test(=y)`].
fn exclusions(filter: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut rest = filter;
    while let Some(at) = rest.find("not ") {
        rest = &rest[at + 4..];
        let term = if rest.starts_with('(') {
            let close = rest.find(')').map(|i| {
                // The closing paren of the GROUP, past the atoms' own parens.
                let mut depth = 0usize;
                let mut end = i;
                for (j, c) in rest.char_indices() {
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                end = j;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                end
            });
            let end = close.unwrap_or(rest.len() - 1);
            let t = &rest[1..end];
            rest = &rest[end + 1..];
            t
        } else {
            let end = rest.find(')').map(|i| i + 1).unwrap_or(rest.len());
            let t = &rest[..end];
            rest = &rest[end..];
            t
        };
        let atoms: Vec<String> = term
            .split(" and ")
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect();
        out.push(atoms);
    }
    out
}

/// **Every default-filter exclusion is run by a staff_test leg**: each atom of
/// each excluded term (`binary(..)`, `test(=..)`) appears in
/// `scripts/staff_test.sh`.
///
/// RED at w5-69's base: `binary(seam_p4_16_release_symbol_absence)` was
/// excluded and no leg ran it (w5-68 moves it to `release_symbol_gate.sh`).
#[test]
fn every_default_filter_exclusion_runs_in_a_staff_test_leg() {
    let root = root();
    let nextest = fs::read_to_string(root.join(".config/nextest.toml")).expect("nextest.toml");
    let filter = nextest
        .lines()
        .find(|l| l.trim_start().starts_with("default-filter"))
        .expect("the nextest default-filter line");
    let staff = xtask::audit_all::staff_commands(&root)
        .expect("parsed executable staff legs")
        .join("\n");
    let terms = exclusions(filter);
    assert!(
        !terms.is_empty(),
        "precondition: the default-filter excludes something ({filter})"
    );
    let offenders: Vec<String> = terms
        .iter()
        .filter(|atoms| atoms.iter().any(|a| !staff.contains(a.as_str())))
        .map(|atoms| atoms.join(" and "))
        .collect();
    assert!(
        offenders.is_empty(),
        "{} default-filter exclusion(s) that no executable staff roster leg runs — a test \
         the dev loop skips must run in the full gate:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The parser reads both shapes the filter uses.
#[test]
fn the_exclusion_parser_reads_both_term_shapes() {
    let got = exclusions(
        "default-filter = \"not (binary(a) and test(=b)) and not binary(c) and not binary(d)\"",
    );
    assert_eq!(
        got,
        vec![
            vec!["binary(a)".to_string(), "test(=b)".to_string()],
            vec!["binary(c)".to_string()],
            vec!["binary(d)".to_string()],
        ]
    );
}
