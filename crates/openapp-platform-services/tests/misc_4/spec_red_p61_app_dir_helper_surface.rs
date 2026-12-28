//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.1 App Primitives,
//! work-area C3 (app-data-dir helper).
//!
//! **EXPECTED TO FAIL until phase6.1 p61-06 lands the zero-new-dependency
//! app-dir helper in `crates/openapp-platform-services/src/app_dir.rs` (the
//! `app_data_dir` / `app_config_dir` / `app_cache_dir` free functions) and the
//! `src/lib.rs` re-exports.**
//!
//! # Gap (file:line — re-derived on the current tree @ 142b10c5)
//!
//! `DECISIONS.md` §D-C3 (and `WEATHER_APP_FRAMEWORK_NEEDS.md` §C3) call for a
//! first-party app-dir helper generalizing the EXISTING hand-rolled lockfile
//! path code. That hand-roll lives at
//! `crates/openapp-platform-services/src/macos/single_instance.rs:408-425`
//! (`MacosSingleInstanceService::lockfile_path`): it reads `std::env::var("HOME")`,
//! does `PathBuf::from(home)` then `.push("Library") / .push("Application Support")
//! / .push(app_id)` — **NO `dirs` crate** — and the caller does
//! `std::fs::create_dir_all(&dir)` at `single_instance.rs:525`. There is NO public
//! `app_data_dir` / `app_config_dir` / `app_cache_dir`: `src/app_dir.rs` does not
//! exist and `src/lib.rs` declares no such module / re-export (re-derived
//! comment-stripped; `grep` for `fn app_data_dir` over `src/` returns nothing).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard, the established house shape for a greenfield API surface
//! that has no symbol to link against yet (direct precedent in THIS crate:
//! `tests/spec_red_p5ps_url_service_surface.rs`,
//! `tests/spec_red_p5i18n_locale_source_surface.rs`). It uses only `std::fs`, so it
//! compiles today with no new API named and no dev-dependency. Each assertion
//! strips line/block comments before matching (the AP#15 idiom —
//! `feedback_ap15_red_witness_idiom`) so a signature appearing only inside a
//! doc-comment can NOT false-green it; only a real `pub fn` item satisfies it. A
//! missing target file is read as `""` (NOT `.expect()`-ed) so each failure lands
//! at its genuine source-presence claim ("the spec'd symbol is absent"), never a
//! file-not-found panic.
//!
//! The BEHAVIORAL observable (DECISIONS §D-C3: `app_data_dir("x")` returns the
//! OS-correct `~/Library/Application Support/x` path AND creates it) is authored by
//! the EXECUTION maker when the symbol exists — see card p61-06. This witness
//! guards the SHAPE so the signature can't drift from the frozen surface.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **p61-06** greens this by landing `src/app_dir.rs` with the three
//! `pub fn app_*_dir(app_id: &str) -> Result<std::path::PathBuf, PlatformError>`
//! free functions (per-OS branch shaped for macOS now, Windows/Linux later;
//! `create_dir_all` internally; HOME built by hand — same pattern as
//! `lockfile_path`) + `src/lib.rs` `pub mod app_dir;` and the crate-root re-exports.
//! Reverting that module / the re-exports re-REDs every assertion below (the
//! substrings vanish with the symbols).
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p61-06 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (RED-test registry; work-area
//! C3-appdir, card p61-06). Binding decisions:
//! `docs/build/phase6.1-AppPrimitives/DECISIONS.md` §D-C3 + §Crate layering
//! (home crate = `openapp-platform-services`). Sibling shape:
//! `tests/spec_red_p5ps_url_service_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet (the greenfield case this witness is RED for — a missing file IS the
/// absence the gap asserts, so we map it to `""` rather than `.expect()`-ing).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment can not false-green a
/// source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Comment-stripped `src/app_dir.rs` (empty string until the module exists).
fn app_dir_src_code() -> String {
    strip_comments(&read_crate_src("src/app_dir.rs"))
}

/// Comment-stripped `src/lib.rs`.
fn lib_src_code() -> String {
    strip_comments(&read_crate_src("src/lib.rs"))
}

// SPEC-RED (a): `pub fn app_data_dir(app_id: &str) -> Result<PathBuf, PlatformError>`.
#[test]
fn app_data_dir_fn_is_declared_per_decisions_d_c3() {
    let src = app_dir_src_code();
    assert!(
        src.contains("pub fn app_data_dir(app_id: &str) -> Result<PathBuf, PlatformError>"),
        "phase6.1 C3 (DECISIONS §D-C3) requires \
         `pub fn app_data_dir(app_id: &str) -> Result<PathBuf, PlatformError>` in \
         `src/app_dir.rs`, generalizing the hand-rolled lockfile path at \
         `macos/single_instance.rs:408-425` (NO `dirs` crate). Absent today \
         (checked comment-stripped). Land card p61-06."
    );
}

// SPEC-RED (b): `pub fn app_config_dir(app_id: &str) -> Result<PathBuf, PlatformError>`.
#[test]
fn app_config_dir_fn_is_declared_per_decisions_d_c3() {
    let src = app_dir_src_code();
    assert!(
        src.contains("pub fn app_config_dir(app_id: &str) -> Result<PathBuf, PlatformError>"),
        "phase6.1 C3 (DECISIONS §D-C3) requires \
         `pub fn app_config_dir(app_id: &str) -> Result<PathBuf, PlatformError>` in \
         `src/app_dir.rs`. Absent today (checked comment-stripped). Land card p61-06."
    );
}

// SPEC-RED (c): `pub fn app_cache_dir(app_id: &str) -> Result<PathBuf, PlatformError>`.
#[test]
fn app_cache_dir_fn_is_declared_per_decisions_d_c3() {
    let src = app_dir_src_code();
    assert!(
        src.contains("pub fn app_cache_dir(app_id: &str) -> Result<PathBuf, PlatformError>"),
        "phase6.1 C3 (DECISIONS §D-C3) requires \
         `pub fn app_cache_dir(app_id: &str) -> Result<PathBuf, PlatformError>` in \
         `src/app_dir.rs`. Absent today (checked comment-stripped). Land card p61-06."
    );
}

// SPEC-RED (d): the hand-rolled per-OS branch is present (zero new dep — same
// `std::env::var("HOME")` + `create_dir_all` pattern as the lockfile code).
#[test]
fn app_dir_is_hand_rolled_zero_dep_per_d_dep() {
    let src = app_dir_src_code();
    // Windows-port Wave 2 (svc-02): the composer reads the root variable
    // (`HOME` on macOS, `APPDATA` / `LOCALAPPDATA` on Windows) through an
    // injected `std::env::var_os` reader, so the invariant is "names the root
    // variables + creates the dir + no `dirs` crate", not one call spelling.
    let reads_home = src.contains("\"HOME\"");
    let reads_windows_roots = src.contains("\"APPDATA\"") && src.contains("\"LOCALAPPDATA\"");
    let binds_shared_env = src.contains("openapp_env::var_os(key)");
    let creates = src.contains("create_dir_all");
    let zero_dep = !src.contains("dirs::") && !src.contains("directories::");
    assert!(
        reads_home && reads_windows_roots && binds_shared_env && creates && zero_dep,
        "phase6.1 C3 (DECISIONS §D-C3 / §D-DEP) requires `src/app_dir.rs` to hand-roll \
         the OS-correct path from the root environment variable (`HOME`; `APPDATA` / \
         `LOCALAPPDATA` since svc-02) via the shared OS-value reader and `std::fs::create_dir_all` \
         (NO `dirs` crate — the same pattern as `macos/single_instance.rs`). \
         Today: reads-HOME={reads_home}, windows-roots={reads_windows_roots}, \
         shared-env={binds_shared_env}, create_dir_all={creates}, zero-dep={zero_dep} \
         (checked comment-stripped)."
    );
}

// SPEC-RED (e): lib.rs declares the module + re-exports the three free functions.
#[test]
fn lib_reexports_app_dir_helpers_per_crate_root_precedent() {
    let src = lib_src_code();
    let has_mod = src.contains("pub mod app_dir");
    let reexports = src.contains("app_data_dir")
        && src.contains("app_config_dir")
        && src.contains("app_cache_dir");
    assert!(
        has_mod && reexports,
        "phase6.1 C3 requires `src/lib.rs` to `pub mod app_dir;` and `pub use` the three \
         app-dir helpers at the crate root, mirroring the `pub use power::{{..}}` / \
         `pub use filesystem::{{..}}` re-export precedent (lib.rs:236,321). Today: \
         pub-mod-app_dir={has_mod}, names-all-three={reexports} (checked comment-stripped). \
         Land card p61-06."
    );
}
