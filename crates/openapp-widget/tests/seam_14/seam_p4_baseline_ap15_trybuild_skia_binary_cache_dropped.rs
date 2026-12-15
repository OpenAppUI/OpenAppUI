//! **P4 baseline #2 — AP#15 diagnostic for trybuild skia-bindings failure mechanism.**
//!
//! Audits the baseline failure of
//! [`crate::ui_drag_typed_pair_compile_fail::drag_typed_pair_compile_fail_and_pass_ui`]
//! (file: `crates/openapp-widget/tests/ui_drag_typed_pair_compile_fail.rs`)
//! captured in `/tmp/phase4-baseline-test.log` at line 2864:
//!
//! ```text
//! /opt/homebrew/Cellar/python@3.13/.../Python: can't open file
//!   '~/.cargo/registry/src/index.crates.io-6f17d22bba15001f/
//!    skia-bindings-0.93.1/skia/tools/git-sync-deps':
//!   [Errno 2] No such file or directory
//! thread 'main' panicked at .../build_support/skia/config.rs:289:9:
//! `skia/tools/git-sync-deps` failed
//! ```
//!
//! # Hypothesis (chosen after AP#15 evidence-gathering)
//!
//! **The failure is NOT pure env state.** The baseline-audit doc's initial
//! classification — "Pre-existing baseline — trybuild env / registry source
//! state … build-cache state, not framework code." — is partially correct
//! (the registry source IS missing `skia/`), but the structural CAUSE is
//! the workspace's feature configuration of `skia-safe`.
//!
//! ## Mechanism (verbatim)
//!
//! Read `skia-bindings-0.93.1`'s `build.rs` + `build_support/skia/config.rs`:
//!
//! 1. The crates.io tarball of `skia-bindings` 0.93.1 ships the build script,
//!    `build_support/*`, and src/, but **deliberately does NOT include the
//!    `skia/` git submodule**. Confirmed via probe:
//!    `ls ~/.cargo/registry/src/index.crates.io-6f17d22bba15001f/skia-bindings-0.93.1/`
//!    shows no `skia/` directory — only `build.rs`, `build_support/`, `src/`,
//!    `tests/`, `Cargo.toml`, and metadata files.
//!
//! 2. `skia-bindings`'s `build.rs` chooses one of two paths when
//!    `SKIA_SOURCE_DIR` is unset (line 99–146):
//!
//!    - If the `binary-cache` cargo feature is ON: `try_prepare_download`
//!      attempts a pre-built tarball; on success `build_skia = false` and
//!      no `skia/` is needed.
//!    - If `binary-cache` is OFF: `build_skia = true` (line 105) and
//!      `build_from_source` is invoked.
//!
//! 3. `build_from_source` calls `skia::build(.., offline=false, ..)` which
//!    in `build_support/skia/config.rs:285-303` runs:
//!
//!    ```ignore
//!    if !offline {
//!        println!("Synchronizing Skia dependencies");
//!        #[cfg(feature = "binary-cache")]
//!        crate::build_support::binary_cache::resolve_dependencies();
//!        assert!(
//!            Command::new(python).arg("skia/tools/git-sync-deps")
//!                .status().unwrap().success(),
//!            "`skia/tools/git-sync-deps` failed"
//!        );
//!    }
//!    ```
//!
//!    `resolve_dependencies()` is the function that downloads `skia/` from
//!    `codeload.github.com/rust-skia/skia` on cargo-crate-mode builds — but
//!    it is **`#[cfg(feature = "binary-cache")]`-gated**. Without that
//!    feature, the call is silently skipped and the next-line `assert!`
//!    invokes the non-existent `skia/tools/git-sync-deps`.
//!
//! 4. **The workspace declares** (in `Cargo.toml` line 134):
//!
//!    ```toml
//!    skia-safe = { version = "0.93", default-features = false,
//!                  features = ["textlayout", "pdf"] }
//!    ```
//!
//!    `default-features = false` drops `binary-cache` (which is in
//!    skia-safe 0.93.1's `default = ["binary-cache", "embed-icudtl", "pdf"]`).
//!    Confirmed via fingerprint probe:
//!    `target/release/.fingerprint/skia-bindings-*/lib-skia_bindings.json`
//!    shows features `["jpeg","jpeg-decode","jpeg-encode","pdf","textlayout"]` —
//!    `binary-cache` is absent.
//!
//! 5. The main workspace build **happens to succeed today** because some
//!    earlier build (May 20) ran with `skia/` present in the registry source
//!    (likely populated by a different worktree or earlier feature-config),
//!    and the resulting rlib was cached in `target/release/`. The crates.io
//!    registry source was then re-extracted on May 24 (per `.cargo-ok`
//!    timestamp), wiping `skia/`. Subsequent main-workspace `cargo check`
//!    invocations re-use the cached rlib without re-invoking `build.rs`.
//!
//! 6. The trybuild integration test (`ui_drag_typed_pair_compile_fail.rs`)
//!    spawns a synthetic crate at `target/tests/trybuild/openapp-widget/`
//!    with its own separate target dir
//!    (`target/tests/trybuild/{debug,aarch64-apple-darwin/debug}/`).
//!    There is **no cached rlib**, so `build.rs` runs fresh — hits the
//!    `binary-cache`-disabled path — invokes the missing `git-sync-deps` —
//!    `panic` — trybuild reports "tests failed" — outer test FAILED.
//!
//! ## Hypotheses considered and rejected
//!
//! - **A. Pure env (registry source incomplete by accident).** Partial truth —
//!   `skia/` is absent — but the REASON it stays absent under default builds
//!   is the `binary-cache`-off workspace config, not random user corruption.
//!   The workspace's `default-features = false` actively suppresses
//!   `resolve_dependencies()`. So even after `cargo clean -p skia-bindings` +
//!   `cargo fetch -p skia-bindings`, the failure re-appears because the
//!   tarball-extract step does not populate `skia/`. Rejected as root cause.
//!
//! - **B. Upstream version defect (skia-bindings 0.93.1 broken).** Rejected.
//!   skia-bindings 0.93.1 builds correctly under default features; the
//!   workspace's deliberate `default-features = false` removes the
//!   auto-fetch path. Pinning a different version would not fix the
//!   feature-graph mismatch.
//!
//! - **C. Build-script invariant (chosen).** With `binary-cache` disabled,
//!   skia-bindings's full-build path REQUIRES `skia/tools/git-sync-deps`,
//!   which the crates.io tarball does not ship. This is the structural
//!   cause.
//!
//! - **D. trybuild misconfig.** Partial truth — trybuild compiles a
//!   synthetic crate that transitively re-pulls `skia-bindings` via the
//!   workspace's `openapp-paint` / `openapp-widget` dev-dep chain.
//!   Trimming the trybuild compile-target's dep graph (e.g. exclude
//!   `openapp-paint`/`openapp-widget`'s skia activation when only
//!   `DragSource<T>` / `DropTarget<T>` are being type-gated) would
//!   sidestep the failure, BUT the underlying cause remains the
//!   `binary-cache`-off workspace config. Trimming is a workaround, not
//!   a fix.
//!
//! # Pre-fix expectation
//!
//! On main `6b0569d` (and any HEAD where the workspace `Cargo.toml` skia-safe
//! declaration retains `default-features = false` without re-adding
//! `"binary-cache"`), this test is **RED** because:
//!
//! - Probe 1 (filesystem): `skia/tools/git-sync-deps` is MISSING from
//!   `~/.cargo/registry/src/index.crates.io-*/skia-bindings-0.93.1/`.
//! - Probe 2 (workspace config): the workspace `Cargo.toml` skia-safe
//!   line has `default-features = false` AND features list does NOT
//!   contain `"binary-cache"`.
//!
//! Both conditions together guarantee the trybuild compile-fail test
//! panics with the observed error.
//!
//! # Post-fix expectation
//!
//! This test will turn **GREEN** if either:
//!
//! - **(F1, recommended)** The workspace adds `"binary-cache"` to the
//!   `skia-safe` features list at `Cargo.toml` line 134:
//!   `features = ["textlayout", "pdf", "binary-cache"]`. This restores
//!   the `resolve_dependencies()` path and auto-populates `skia/` on
//!   first build of any target dir.
//! - **(F2, transient)** Someone manually populates `skia/` in the
//!   registry source dir (via `git submodule update` of a rust-skia
//!   clone, or by running a `binary-cache`-enabled build first). This
//!   makes Probe 1 pass but is not durable — registry re-extracts will
//!   wipe it again.
//!
//! ## Evidence captured during AP#15 audit (2026-05-27)
//!
//! - Reproduction transcript: `/tmp/p4-baseline-audit-trybuild-repro.log`
//! - Direct filesystem probe (current state, RED):
//!   ```text
//!   $ ls ~/.cargo/registry/src/index.crates.io-6f17d22bba15001f/skia-bindings-0.93.1/
//!   .cargo-ok  .cargo_vcs_info.json  Cargo.lock  Cargo.toml  Cargo.toml.orig
//!   README.md  build.rs  build_support/  build_support.rs  src/  tests/
//!   # NO skia/ directory.
//!   ```
//! - Workspace Cargo.toml skia-safe declaration (current state, RED):
//!   `skia-safe = { version = "0.93", default-features = false,
//!     features = ["textlayout", "pdf"] }` (line 134)
//! - skia-safe 0.93.1's default feature set (from registry):
//!   `default = ["binary-cache", "embed-icudtl", "pdf"]`.
//! - Workspace fingerprint of skia-bindings:
//!   `features = ["jpeg", "jpeg-decode", "jpeg-encode", "pdf", "textlayout"]`
//!   — `binary-cache` absent.
//! - Workspace Cargo.lock skia-bindings:
//!   `version = "0.93.1"`,
//!   `checksum = "2359f7e30c9da3f322f8ca3d4ec0abbc12a40035ce758309db0cdab07b5d4476"`.
//! - Build path triggered (verbatim from skia-bindings/build_support/skia/config.rs:285-303):
//!   `Synchronizing Skia dependencies` → `[skipped: binary_cache::resolve_dependencies]`
//!   → `python skia/tools/git-sync-deps` → `[Errno 2]` → panic.
//!
//! ## Baseline-audit doc cross-reference
//!
//! Reframes the "build-cache state, not framework code" initial
//! classification from the baseline audit doc. The defect is in the
//! workspace's feature graph for `skia-safe`, which IS framework code
//! (workspace-level `Cargo.toml`). The remediation is a one-token edit
//! adding `"binary-cache"` to the features list.

// SEAM-TEST-TAXONOMY: cell=P4-baseline-audit × L1; kind=AP#15-diagnostic;
// mechanism=workspace `skia-safe` `default-features = false` drops
// `binary-cache` → `skia-bindings::build_support::skia::config::build`
// skips `resolve_dependencies()` → invokes missing
// `skia/tools/git-sync-deps` → trybuild compile-target build script
// panics → outer trybuild test fails.

use std::fs;
use std::path::{Path, PathBuf};

/// Probe 1 — direct filesystem assertion: the skia-bindings crates.io
/// tarball does NOT include `skia/tools/git-sync-deps`. RED-on-disk
/// today because no `binary-cache`-enabled build has populated `skia/`.
///
/// When Probe 1 is `true` (file missing), it proves the trybuild
/// build-script panic is mechanically guaranteed — unless Probe 2
/// reveals a feature-cfg that would invoke `resolve_dependencies()`.
fn probe_git_sync_deps_present() -> Vec<PathBuf> {
    let home = match dirs_home() {
        Some(h) => h,
        None => return Vec::new(),
    };
    let registry_src = home.join(".cargo/registry/src");
    let mut found = Vec::new();
    let entries = match fs::read_dir(&registry_src) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with("index.crates.io-") {
            let candidate = entry
                .path()
                .join("skia-bindings-0.93.1")
                .join("skia")
                .join("tools")
                .join("git-sync-deps");
            if candidate.is_file() {
                found.push(candidate);
            }
        }
    }
    found
}

/// Crude `$HOME` resolver — `std::env::home_dir` is deprecated and
/// the `dirs` crate isn't a dev-dep here. The `HOME` env var is set
/// on macOS/Linux for cargo-test workers; absence falls through to
/// a `None` that makes Probe 1 vacuously pass (we cannot probe the
/// registry without it).
fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Probe 2 — workspace `Cargo.toml` declaration: locate the workspace
/// `skia-safe` line and inspect its `default-features` flag plus the
/// `features` list. RED-on-disk today: `default-features = false` AND
/// `"binary-cache"` absent from the features list.
///
/// Returns `(default_features_disabled, binary_cache_in_features)`.
fn probe_workspace_skia_safe_decl() -> (bool, bool) {
    // CARGO_MANIFEST_DIR points at the openapp-widget crate; ascend to
    // the workspace root.
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
        .expect("CARGO_MANIFEST_DIR must be set under cargo test");
    let crate_root = Path::new(&manifest_dir);
    // Workspace root is two levels up: `crates/openapp-widget/` → `crates/` → root.
    let workspace_root = crate_root
        .parent()
        .and_then(Path::parent)
        .expect("workspace root reachable from CARGO_MANIFEST_DIR");
    let workspace_cargo_toml = workspace_root.join("Cargo.toml");
    let body = fs::read_to_string(&workspace_cargo_toml).unwrap_or_else(|e| {
        panic!(
            "failed to read workspace Cargo.toml at {}: {}",
            workspace_cargo_toml.display(),
            e
        )
    });

    // Find the `skia-safe` workspace.dependencies line. The current
    // form is a single-line inline-table:
    //   skia-safe = { version = "0.93", default-features = false, features = [...] }
    // We tolerate whitespace variations but require it appear under
    // `[workspace.dependencies]` (the only place `skia-safe` is
    // declared workspace-wide).
    let line = body
        .lines()
        .find(|l| {
            let trimmed = l.trim_start();
            trimmed.starts_with("skia-safe") && trimmed.contains('=') && trimmed.contains('{')
        })
        .unwrap_or_else(|| {
            panic!(
                "could not locate inline skia-safe workspace declaration in {}",
                workspace_cargo_toml.display()
            )
        });

    let default_features_disabled =
        line.contains("default-features = false") || line.contains("default-features=false");
    let binary_cache_in_features = line.contains("\"binary-cache\"");
    (default_features_disabled, binary_cache_in_features)
}

#[test]
fn workspace_binary_cache_dropped_and_registry_missing_git_sync_deps() {
    // ── Probe 1 — proximate runtime cause ──────────────────────────
    let found_git_sync_deps = probe_git_sync_deps_present();
    let git_sync_deps_present = !found_git_sync_deps.is_empty();

    // ── Probe 2 — structural workspace cause ────────────────────────
    let (default_features_disabled, binary_cache_in_features) = probe_workspace_skia_safe_decl();

    // ── Diagnostic predicate ────────────────────────────────────────
    //
    // The failure mechanism fires when BOTH:
    //   - the registry source is missing `skia/tools/git-sync-deps`, AND
    //   - the workspace's skia-safe declaration disables
    //     `binary-cache` (so `resolve_dependencies()` is skipped at
    //     compile time of the build script).
    //
    // Either condition being inverted lifts the defect:
    //   - `git-sync-deps` present (binary-cache-OK historical run, or
    //     manual population) makes the full-build path runnable.
    //   - `binary-cache` re-enabled makes `resolve_dependencies()` an
    //     active call in the build script, repopulating `skia/` on
    //     first invocation in any target dir.
    //
    // RED-on-disk means this `assert!` panics (defect present).
    // GREEN-after-fix means the workspace adds `"binary-cache"` to
    // the features list (Probe 2's `binary_cache_in_features` flips
    // to true) and the registry source self-populates on next build.

    let defect_present =
        !git_sync_deps_present && default_features_disabled && !binary_cache_in_features;

    assert!(
        !defect_present,
        "AP#15 P4 baseline #2 diagnostic — trybuild skia-bindings defect mechanism CONFIRMED RED:\n\
         \n\
         Probe 1 (registry filesystem): `skia/tools/git-sync-deps` present? {}\n\
         Probe 2a (workspace skia-safe `default-features = false`)?       {}\n\
         Probe 2b (workspace skia-safe features contains \"binary-cache\")? {}\n\
         \n\
         With Probe 1 == false AND Probe 2a == true AND Probe 2b == false, \
         `skia-bindings`'s full-build path (chosen because `binary-cache` \
         is disabled) tries to invoke `skia/tools/git-sync-deps` which the \
         crates.io tarball does not ship, and `resolve_dependencies()` is \
         `#[cfg(feature = \"binary-cache\")]`-gated so it is not called. \
         The trybuild compile-target (`target/tests/trybuild/openapp-widget`) \
         has its own target dir with no cached rlib, so `build.rs` runs \
         fresh and panics — propagating up to a trybuild \"tests failed\" \
         outer-test failure (`crates/openapp-widget/tests/ui_drag_typed_pair_compile_fail.rs`).\n\
         \n\
         REMEDIATION: add `\"binary-cache\"` to the workspace `skia-safe` \
         features list at `Cargo.toml` line 134. This re-enables \
         `resolve_dependencies()` which auto-fetches the `skia/` tree \
         from `codeload.github.com/rust-skia/skia` on first build in any \
         target dir. See module rustdoc for full mechanism analysis.",
        git_sync_deps_present,
        default_features_disabled,
        binary_cache_in_features,
    );
}
