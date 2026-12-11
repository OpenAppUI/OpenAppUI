//! tests/v23/v23_examples_peek_in_reactive_scope_clean.rs
//!
//! **P3.3.5c L8 ship-gate.** Workspace-level integration test that
//! shells out to `cargo xtask audit-peek-in-reactive-scope` and asserts
//! exit code 0 (PASS) — the D5×L8 cell-flip evidence carrier per
//! TEST_MATRIX §4.
//!
//! ## Why a separate test file (and not a reuse of P3.3.5b's CI step)
//!
//! P3.3.5b wired the audit into `.github/workflows/ci.yml` + the
//! `.githooks/pre-commit` hook. Those wirings catch the analyzer's
//! whole-workspace verdict in CI / on commit. This test file is the
//! L8 carrier — it lands the analyzer's verdict as a `cargo test`
//! ship-gate so the `cargo test --workspace` regression bus picks
//! up a Symptom-D-class defect even on a developer machine where the
//! pre-commit hook may be skipped via `OPENAPP_SKIP_PRECOMMIT=1` (the
//! escape hatch P3.3.5b shipped).
//!
//! The `v23_` prefix matches the V-23 todo-binary observation surface
//! (`docs/test_failures.md` §3 V-23) because the canonical D5×L8
//! defect (Symptom D — `examples/todo`'s `list_body` calling
//! `it.done.peek()` inside a `derived` body) was a todo-binary user
//! observation closed by P3.13-fix2. This test mechanizes the
//! "no Symptom-D-class regression in `examples/*/src/`" assertion.
//!
//! ## What this asserts
//!
//! 1. `cargo xtask audit-peek-in-reactive-scope` runs to completion.
//! 2. The exit code is 0 — i.e., PASS verdict: zero unsuppressed
//!    `.peek()` calls inside `derived(|| ...)` / `effect(|| ...)` /
//!    `derived_with_scope(|| ...)` closure bodies anywhere in the
//!    workspace (which INCLUDES `examples/*/src/`).
//!
//! ## What this does NOT assert
//!
//! - The exact file-by-file decomposition (the audit's own output
//!   names every hit; this ship-gate only cares about the verdict).
//! - Examples-only scope. The analyzer naturally enumerates
//!   `git ls-files *.rs` — examples are a strict subset. A failure
//!   in framework code or in tests would also fail this gate; that
//!   is intended (D5 is a class-level concern, not layer-bounded
//!   in mechanism).
//!
//! ## Worktree-isolated CARGO_TARGET_DIR escape hatch
//!
//! Per the P3.3.15b shared-target-dir convention, this test runs
//! `cargo xtask audit-peek-in-reactive-scope` inheriting the parent
//! invocation's `CARGO_TARGET_DIR` (no override). If the parent set
//! `CARGO_TARGET_DIR=/tmp/...` to escape the shared-target lock race,
//! the child invocation honors it transitively.
//!
//! See: `docs/build/impl/p3-3-5c-d5-l8-application-side-audit-run.md`

// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=ship-gate; mechanism=cargo xtask audit-peek-in-reactive-scope subprocess invocation against examples/* tree returns exit 0 with 0 unsuppressed hits — application-side analyzer ship-gate
#[test]
fn examples_tree_peek_in_reactive_scope_clean() {
    // In-process since 2026-09-04 (like the AP11 gate): the analyzer is a library
    // call, so this binary no longer spawns `cargo xtask …` (99 s of the serialized
    // cargo-subprocess floor: the alias builds xtask with its framework probes) and
    // runs in parallel with the suite. Its report goes to this test's captured stdout.
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    assert!(
        std::env::set_current_dir(manifest_dir).is_ok(),
        "tests/v23/v23_examples_peek_in_reactive_scope_clean.rs: cannot chdir to the workspace root"
    );
    let code = xtask::audit_peek_in_reactive_scope::run_with_args(&[]);
    eprintln!("---- audit-peek-in-reactive-scope exit code: {code} ----");
    assert!(
        code == 0,
        "`cargo xtask audit-peek-in-reactive-scope` verdict is FAIL (exit code {code}): an \
         example reads a Signal inside a reactive scope with `.peek()` — see the report above."
    );
}
