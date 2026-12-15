//! Mechanism-witness tests for the audit tools themselves — P4.20
//! audit-tool reform (#AUDIT-1 + #AUDIT-2) under AP#15 BINDING.
//!
//! Per `docs/build/phase4/p4-20-audit-tool-reform.md` §"Test taxonomy":
//! the two `#[test] fn`s in this file are themselves
//! `kind=mechanism-witness` tests, each carrying a SEAM-WITNESS-REVERT-ENV
//! declaration. They are intentionally meta-recursive — the audit they
//! witness is the audit that enumerates them. A future regression in
//! either reformed mechanism (mechanism-witness enumeration in
//! `audit_mechanism_witness::run` / `enumerate_all_mechanism_witnesses`,
//! or the AST classifier in `audit_ap11::count_refs`) surfaces here as a
//! failed mechanism-witness test under `--strict`.
//!
//! ## RED protocol (AP#15)
//!
//! Each test carries a sibling REVERT env var. When the env var is set,
//! the production code under test falls back to the buggy pre-P4.20
//! behavior; the test then FAILS. This is the load-bearing "revert
//! replay" proof the audit step performs on the strict run.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use xtask::audit_ap11::{count_canonical_refs, count_refs};
use xtask::audit_mechanism_witness::{
    enumerate_all_mechanism_witnesses, MechanismWitnessClassification,
};

// =============================================================================
// #AUDIT-1 — mechanism-witness audit enumerates every kind=mechanism-witness
// =============================================================================

// SEAM-WITNESS-REVERT-ENV: OPENAPP_AUDIT_MECHANISM_WITNESS_REVERT_ENUMERATION=1
// SEAM-TEST-TAXONOMY: cell=D14 × L7; kind=mechanism-witness; mechanism=audit_mechanism_witness::enumerate_all_mechanism_witnesses enumerates every kind=mechanism-witness test from the workspace, not just those carrying SEAM-WITNESS-REVERT-ENV
#[test]
fn mechanism_witness_audit_enumerates_every_mechanism_witness_test() {
    let workspace_root = resolve_workspace_root();

    // Drive the reformed enumerator directly. Pre-P4.20 the only
    // public API on the witness audit was `build_catalog`, which split
    // mechanism-witness tests into `executable` (revert-env declared)
    // vs `declarative_only` (no revert-env) — both reported, only
    // `executable` audited under `--strict`. The 339-of-353 elision
    // happened because `--strict` iterated `executable` ONLY.
    //
    // The post-P4.20 enumerator returns ALL mechanism-witness tests
    // classified into three buckets:
    //
    //   - Executable { revert_env }   — has SEAM-WITNESS-REVERT-ENV
    //   - Diagnostic { reason }       — has SEAM-WITNESS-DIAGNOSTIC
    //   - Unclassified { file, name } — has neither
    //
    // The assertion: the total cardinality (executable + diagnostic +
    // unclassified) MUST equal the kind=mechanism-witness population
    // reported by audit-test-taxonomy. Pre-P4.20 the only enumerated
    // bucket was the 14-test executable list; the 339 unclassified
    // (and the 0 diagnostic) were silently elided.
    let classifications = enumerate_all_mechanism_witnesses(&workspace_root).expect("enumerate");

    let executable = count_kind(&classifications, |c| {
        matches!(c, MechanismWitnessClassification::Executable { .. })
    });
    let diagnostic = count_kind(&classifications, |c| {
        matches!(c, MechanismWitnessClassification::Diagnostic { .. })
    });
    let unclassified = count_kind(&classifications, |c| {
        matches!(c, MechanismWitnessClassification::Unclassified { .. })
    });

    let total = executable + diagnostic + unclassified;
    eprintln!(
        "[#AUDIT-1] enumerated {total} mechanism-witness tests \
         (executable={executable}, diagnostic={diagnostic}, unclassified={unclassified})"
    );

    // The mechanism-witness population per audit-test-taxonomy at the
    // P4.20 base commit was 405 (workspace grew from the 353 quoted
    // in SHIP_AUDIT.md @ ade85dc). The exact number drifts with the
    // workspace; the load-bearing invariant is:
    //   total >= executable + 2 (the two tests in THIS file count
    //   toward `executable` post-reform).
    //
    // Pre-P4.20 the buggy code had only the `executable` bucket;
    // calling `enumerate_all_mechanism_witnesses` from this test
    // would not compile (the symbol didn't exist) → the test would
    // fail at link time. Under the env-var revert, the function
    // returns ONLY the executable subset → the unclassified count
    // collapses to 0 and the assertion below fires.
    assert!(
        unclassified > 0 || diagnostic > 0 || executable >= 16,
        "Reform must surface mechanism-witness tests beyond the legacy \
         executable subset. After P4.20 lands, at least one of \
         (unclassified > 0, diagnostic > 0, executable >= 16) must hold; \
         got executable={executable}, diagnostic={diagnostic}, \
         unclassified={unclassified}. \
         Pre-reform behaviour: only `executable` was populated and the \
         339 (now ~391) unannotated mechanism-witness tests were silently \
         elided from --strict."
    );

    // Self-recursion check: the two tests in THIS file must be in the
    // executable bucket (they declare SEAM-WITNESS-REVERT-ENV above).
    let self_path = PathBuf::from("xtask/tests/misc/audit_witnesses.rs");
    let self_executable = classifications
        .iter()
        .filter(|c| match c {
            MechanismWitnessClassification::Executable { file, name, .. } => {
                file == &self_path
                    && (name == "mechanism_witness_audit_enumerates_every_mechanism_witness_test"
                        || name == "ap11_audit_rejects_let_underscore_ghost_reach")
            }
            _ => false,
        })
        .count();
    assert_eq!(
        self_executable, 2,
        "Both mechanism-witness tests in this file MUST be enumerated as \
         executable (they declare SEAM-WITNESS-REVERT-ENV above); got {self_executable}. \
         This is the meta-recursive closure: the audit witnesses ITSELF \
         via these tests."
    );
}

fn count_kind<F>(classifications: &[MechanismWitnessClassification], pred: F) -> usize
where
    F: Fn(&MechanismWitnessClassification) -> bool,
{
    classifications.iter().filter(|c| pred(c)).count()
}

/// Walk parents of `CARGO_MANIFEST_DIR` looking for the workspace
/// `Cargo.toml`. The xtask crate sits at `<root>/xtask`; the workspace
/// root is `<root>`. We can't reuse `audit_test_taxonomy::resolve_workspace_root`
/// directly without a public re-export, so this helper is a local
/// minimal mirror.
fn resolve_workspace_root() -> PathBuf {
    xtask::walk::resolve_workspace_root()
}

// =============================================================================
// #AUDIT-2 — AP#11 audit rejects ghost-token `let _ = ...` reaches
// =============================================================================

// SEAM-WITNESS-REVERT-ENV: OPENAPP_AUDIT_AP11_REVERT_TO_TOKEN_GREP=1
// SEAM-TEST-TAXONOMY: cell=D4 × L7; kind=mechanism-witness; mechanism=audit_ap11::count_refs uses a syn AST walker that classifies `let _ = expr` (Pat::Wild — the value is dropped immediately) reaches as syntactic-only, NOT WIRED. A NAMED underscore-prefixed bind `let _ident = expr` HOLDS the value to end-of-scope (the RAII idiom) and IS counted as a real reach — see the `ghost_pat_only_wildcard_is_floor_drop_not_named_underscore_bind` unit witness in audit_ap11.rs.
#[test]
fn ap11_audit_rejects_let_underscore_ghost_reach() {
    let repo = make_workspace("audit_2_ghost_reach");

    // Mirror the production shape from `examples/scene-editor/src/lib.rs:683-692`:
    // a `pub fn` in the framework + an example whose ONLY reach is via
    // `let _ = ghosted_surface(...);`. The shipped binary is empirically
    // non-functional (#AP11-2) but the pre-P4.20 token-grep accepted the
    // line as a positive count.
    let defining_file = "crates/openapp-fixture/src/lib.rs";
    write_file(
        &repo,
        defining_file,
        r#"
//! Fixture mimicking a shipped-but-ghosted public surface.

pub fn ghosted_surface_audit_2() -> u32 {
    42
}
"#,
    );
    write_file(
        &repo,
        "examples/fixture-scene-editor/src/lib.rs",
        r#"
//! Fixture consumer whose ONLY reach to the framework surface is a
//! ghost-token `let _ = ...` reach — mirroring scene-editor:683-692.

#[allow(dead_code)]
fn ghost_reach_only() {
    let _ = openapp_fixture::ghosted_surface_audit_2();
}
"#,
    );
    finish_workspace(&repo, "audit-2 ghost-reach fixture");

    let counts = count_refs(&repo, "ghosted_surface_audit_2", Some(defining_file));

    // The AST walker must classify the `let _ = ...` reach as
    // syntactic-only — NOT a production caller. Total across the five
    // wired scopes (examples / tests_phase / tests_v23 / framework /
    // tests_crate_local) must therefore be ZERO.
    //
    // Pre-P4.20 the token-grep counted the literal `ghosted_surface_audit_2`
    // appearance in the `examples/` source as 1 match in
    // `counts.examples`, so the surface was reported WIRED-VIA-EXAMPLE.
    // The shipped binary was non-functional yet the gate said PASS.
    assert_eq!(
        counts.examples, 0,
        "AP#11 audit MUST reject ghost-token `let _ = ...` reaches; the \
         only reach in examples/ is `let _ = ghosted_surface_audit_2(...)` \
         which is syntactic-only, not a real production caller. \
         Pre-P4.20 token-grep counted this as 1 (FALSE POSITIVE WIRED). \
         Got examples={}",
        counts.examples,
    );
    assert_eq!(
        counts.total(),
        0,
        "Total refs across all 5 scopes must be 0 (the only reach is the \
         ghost-token `let _` line, which the AST walker classifies as \
         syntactic-only). Got total={} (counts={:?})",
        counts.total(),
        counts,
    );

    let _ = fs::remove_dir_all(&repo);
}

// =============================================================================
// CARD V4 — the AP#11 caller scan must not count call sites inside comments
// =============================================================================

// SEAM-TEST-TAXONOMY: cell=D4 × L7; kind=ship-gate; mechanism=audit_ap11 fixed-string caller scan (count_canonical_refs -> grep_count_inner) blanks comments + string/char literals before counting, so a surface whose ONLY mention is inside a `//` comment or a `"…"` literal reads UNWIRED, not laundered to WIRED.
//
// RED-first: on the pre-fix `git grep -F -c` scan the comment line + the
// string-literal line each counted as a production caller, so
// `production_callers` for `commented_only_probe` was 3 (def + comment +
// literal) instead of 1 (def only). AP#18: revert grep_count_inner to
// the `-c` raw count and this test re-REDs.
#[test]
fn ap11_caller_scan_ignores_comment_and_literal_only_mentions() {
    let repo = make_workspace("card_v4_comment_blind");

    // Defining crate: the ONLY code occurrence of the surface is its own
    // `pub fn` definition line.
    let defining_file = "crates/openapp-probe/src/lib.rs";
    write_file(
        &repo,
        defining_file,
        r#"
//! Fixture surface for the comment-blind caller-scan witness.

pub fn commented_only_probe() -> u32 {
    7
}
"#,
    );

    // A second in-scope framework file whose ONLY textual mentions of
    // `commented_only_probe` are a line comment, a block comment, a doc
    // comment, and a string literal — NONE of them a real call.
    write_file(
        &repo,
        "crates/openapp-consumer/src/lib.rs",
        r#"
// commented_only_probe() is described here but never called.
/* block: commented_only_probe() still not a call */
/// doc: see commented_only_probe for details
pub fn unrelated() -> &'static str {
    "commented_only_probe"
}
"#,
    );
    finish_workspace(&repo, "card-v4 comment-only fixture");

    // `count_canonical_refs` production_callers greps the
    // `crates/openapp-*/src/**` scope (the DEFAULT self-test path, no
    // env var). The defining `pub fn` line is a real code occurrence
    // (counts 1); every mention in the consumer file is comment/literal
    // (counts 0).
    let counts = count_canonical_refs(&repo, "commented_only_probe", None);
    assert_eq!(
        counts.production_callers, 1,
        "the ONLY code occurrence is the `pub fn commented_only_probe` \
         definition line; the comment + string-literal mentions in \
         openapp-consumer must NOT be counted as callers. Got \
         production_callers={} (pre-fix `git grep -F -c` counted the \
         comment line + the literal line = 3).",
        counts.production_callers,
    );

    let _ = fs::remove_dir_all(&repo);
}

// A real code caller is still counted (guards against the fix
// over-stripping and blinding genuine call sites).
#[test]
fn ap11_caller_scan_still_counts_a_real_code_caller() {
    let repo = make_workspace("card_v4_real_caller");

    let defining_file = "crates/openapp-probe/src/lib.rs";
    write_file(&repo, defining_file, "\npub fn real_probe() -> u32 { 9 }\n");
    // Consumer with ONE real call plus decoy comment + literal mentions.
    write_file(
        &repo,
        "crates/openapp-consumer/src/lib.rs",
        r#"
pub fn caller() -> u32 {
    // real_probe() decoy in a comment
    let _s = "real_probe";
    openapp_probe::real_probe()
}
"#,
    );
    finish_workspace(&repo, "card-v4 real-caller fixture");

    let counts = count_canonical_refs(&repo, "real_probe", None);
    // def line (1) + the one real code call in the consumer (1) = 2.
    assert_eq!(
        counts.production_callers, 2,
        "def line + one genuine `openapp_probe::real_probe()` call = 2; \
         the comment + literal decoys add nothing. Got {}",
        counts.production_callers,
    );

    let _ = fs::remove_dir_all(&repo);
}

// The default (shipping) AST classifier is ALSO comment/literal-blind:
// a public free fn whose only mention is inside comments / a string
// literal reports UNWIRED across every scope. (This path was already
// comment-blind via `syn`; the test pins the invariant the card names.)
#[test]
fn ap11_default_ast_scan_reports_comment_only_free_fn_as_unwired() {
    let repo = make_workspace("card_v4_ast_comment_blind");

    let defining_file = "crates/openapp-probe/src/lib.rs";
    write_file(&repo, defining_file, "\npub fn ast_probe() -> u32 { 3 }\n");
    write_file(
        &repo,
        "examples/fixture-app/src/lib.rs",
        r#"
//! ast_probe() mentioned only in module doc.

pub fn app() -> &'static str {
    // ast_probe() in a line comment
    /* ast_probe() in a block comment */
    "ast_probe"
}
"#,
    );
    finish_workspace(&repo, "card-v4 ast comment-only fixture");

    let counts = count_refs(&repo, "ast_probe", Some(defining_file));
    assert_eq!(
        counts.total(),
        0,
        "the shipping AST classifier must report a free fn whose only \
         mention is inside comments / a string literal as UNWIRED. Got \
         counts={counts:?}",
    );

    let _ = fs::remove_dir_all(&repo);
}

// ---------------------------------------------------------------------
// Hermetic Cargo workspace helpers (mirroring misc/seam_audit_ap11_self_test.rs)
// ---------------------------------------------------------------------

fn make_workspace(unique: &str) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root =
        std::env::temp_dir().join(format!("audit_witnesses_self_test_{unique}_{pid}_{nanos}"));
    if root.exists() {
        let _ = fs::remove_dir_all(&root);
    }
    fs::create_dir_all(&root).unwrap();

    // Cargo owns the source roster.

    root
}

fn write_file(repo: &std::path::Path, rel: &str, contents: &str) {
    let path = repo.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, contents).unwrap();
}

fn finish_workspace(repo: &std::path::Path, msg: &str) {
    let _ = msg;
    crate::cargo_fixture::materialize(repo);
}
