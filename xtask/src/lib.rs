//! OpenApp test-runner library — public surface consumed by the `xtask`
//! binary AND by registered test functions in `tests`.
//!
//! ## Why xtask exists
//!
//! `cargo test` runs tests on a worker thread; macOS winit's `EventLoop` is
//! main-thread-only. Tests that need the **production AppKit / NSTextInput
//! path** (e.g., Phase 2's IME smoke tests) cannot run under `cargo test`.
//! This crate is a tiny binary that **owns** the macOS main thread, drives
//! a real `winit::event_loop::EventLoop`, and runs registered test
//! functions against `RealWinitHarness`.
//!
//! Resolves Q29 (P0.5 macOS main-thread test fallback): the lifecycle-only
//! synthetic-event harness in `crates/openapp-platform/src/run_synthetic.rs`
//! stays for tests that don't need real AppKit; xtask is the canonical
//! path for tests that do.
//!
//! ## Foreign-type discipline (test-runner exemption)
//!
//! README §"Public API discipline" forbids foreign types
//! (`winit::*` / `objc2::*` / `softbuffer::*`) in **framework** public
//! signatures, with a sanctioned escape hatch for `Painter::skia_scope`
//! and a __test-support gate (Q18) for items behind
//! `#[cfg(any(test, feature = "__test-support"))]`.
//!
//! `xtask` is **a test runner, not framework code** — it sits outside the
//! `crates/openapp-*` tree. The exemption is broader: foreign types ARE
//! allowed in `xtask`'s `pub` surface (e.g.,
//! `RealWinitHarness::open_window` returns a `winit::window::WindowId`).
//! The verifier confirms via this rationale, NOT via a foreign-type grep
//! on `xtask/src/`.
//!
//! See `docs/build/impl/p1-6-2-xtask-test-real-winit.md` §"Foreign-type
//! discipline (test-runner exemption)" for the full record.
//!
//! ## macOS-only (v0.1)
//!
//! The `RealWinitHarness` body, the `event_post` module, and the registered
//! tests are all gated `#[cfg(target_os = "macos")]`. Non-macOS builds
//! compile a stub binary that prints "skipping (macOS-only in v0.1)" and
//! exits 0 (NOT 1 — non-Mac CI passes are not failures, just skips).
//! Linux / Windows runners land in a follow-on card.
//!
//! ## Reachability (anti-pattern #8)
//!
//! Every `pub fn` in this crate is reachable from `xtask::main` (the
//! `run_test_real_winit` driver) or from one of the registered test
//! functions in `tests`. The reachability map is recorded in the
//! impl doc.

#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]

/// A workspace-relative path rendered `/`-separated on every OS (Windows-port
/// Wave 0, dev-03).
///
/// The audits bucket files by string prefix (`crates/<name>/…`, `tests/…`);
/// `Path::to_string_lossy` keeps the native separator, so on Windows every entry
/// fell into the "other" bucket and `crate_for` resolved nothing. This helper is
/// the single normalisation: `Path::components()` splits on the native
/// separator, and a literal backslash is folded too so fixtures spelled the
/// Windows way behave identically on Unix.
pub fn rel_posix(path: &std::path::Path) -> String {
    let mut out = String::new();
    for component in path.components() {
        match component {
            std::path::Component::RootDir => out.push('/'),
            std::path::Component::CurDir => {}
            other => {
                if !out.is_empty() && !out.ends_with('/') {
                    out.push('/');
                }
                out.push_str(&other.as_os_str().to_string_lossy());
            }
        }
    }
    out.replace('\\', "/")
}

#[cfg(test)]
mod rel_posix_tests {
    use super::rel_posix;
    use std::path::Path;

    #[test]
    fn forward_slash_paths_are_unchanged() {
        assert_eq!(
            rel_posix(Path::new("crates/openapp-devtools/tests/x.rs")),
            "crates/openapp-devtools/tests/x.rs"
        );
        assert_eq!(rel_posix(Path::new("tests/v23_x.rs")), "tests/v23_x.rs");
        assert_eq!(rel_posix(Path::new("x.rs")), "x.rs");
    }

    #[test]
    fn backslash_paths_normalise_to_forward_slashes_on_every_host() {
        assert_eq!(
            rel_posix(Path::new(r"crates\openapp-devtools\tests\x.rs")),
            "crates/openapp-devtools/tests/x.rs"
        );
    }
}

/// `cargo xtask audit-ap11` — Anti-Pattern #11 "shipped-but-unwired"
/// audit tool. Foundation landed under P3.3.4a; consumer integration +
/// reference-scope extension (`tests/v23_*.rs`, cross-crate framework)
/// + `// AP#11-DEFERRED` marker support landed under **P3.3.4b**.
/// Cross-platform; consumed by the `xtask` binary's
/// non-test-real-winit subcommand path on all hosts AND by the
/// `tests/phase3_3_audit_ap11.rs` workspace ship-gate.
pub mod audit_ap11;

/// Source without its function bodies, for scans that read items only.
pub mod outline;
/// One Cargo metadata member/target/feature roster for every gate.
pub mod roster;
/// What a source scan found in each file, kept between test processes.
pub mod scan_store;
/// One fail-closed source walk, workspace resolver and Rust lexer.
pub use openapp_test_source::walk;

// V-22 sketch-admission audit modules (P3.3.6). Platform-independent;
// pure stdlib (no winit / objc2 / softbuffer). See module rustdoc for
// the V-22 four-step grep pipeline + STAFF_GUIDE §4 AP#16 BINDING.
pub mod ap11_widgets;

/// `cargo xtask audit-peek-in-reactive-scope` — D5 static analyzer
/// foundation (P3.3.5a). Detects `.peek()` calls inside `derived(||...)`
/// / `effect(||...)` / `derived_with_scope(||...)` closure bodies.
/// Cross-platform; consumed by the binary's subcommand path on all
/// hosts. Foundation for P3.3.5b (framework + CI integration) and
/// P3.3.5c (application-side audit run).
pub mod audit_peek_in_reactive_scope;
pub mod audit_sketches;

/// `cargo xtask audit-foreign-types` — Dependency_Roadmap §Fix #3 /
/// v0.2-backlog AP#10 foreign-type / public-API CI lint. Scans the
/// `crates/openapp-*/src/` framework surface for `pub` items whose
/// signatures / fields reference a foreign external-dependency type
/// (`skia_safe::*` / `winit::*` / `taffy::*` / `objc2_*::*` / … per
/// `docs/build/README.md` §"Public API discipline"), honoring the sole
/// with no escape hatch
/// and the documented exemptions (an evaluated __test-support gate,
/// restricted visibility, a platform / non-default-feature cfg-gate, a
/// workspace-only `__private` module). Cross-platform; consumed
/// by the binary's subcommand path on all hosts, by the `audit-all`
/// umbrella for local completeness, and (once wired — pending the
/// workflow-scope push) by `.github/workflows/ci.yml`. See
/// `crate::audit_foreign_types`.
pub mod audit_foreign_types;

/// `cargo xtask audit-host-neutral` — public-API audit policy P4: no host-only
/// `pub` item on the umbrella, no cfg-gated enum variant reachable from it, no
/// cfg-selected `pub type Platform…` alias in openapp-platform-services. The CI
/// twin of `tests/misc_13/conf_api_host_neutral.rs`. See
/// `crate::audit_host_neutral`.
pub mod audit_host_neutral;

/// `cargo xtask api-baseline` — the public-API ceiling (audit S2, hazard A16):
/// renders the umbrella's public API (two feature worlds) from nightly rustdoc
/// JSON and diffs it against the checked-in `api/openapp[.devtools].txt`. See
/// `crate::api_baseline`.
pub mod api_baseline;

/// `cargo xtask semver-checks` — cargo-semver-checks against the last `v*`
/// release tag, explicit feature sets only; a skip until the first tag. See
/// `crate::semver_checks`.
pub mod semver_checks;

/// `cargo xtask audit-publishable` — public API audit stage S1 (A1): `cargo
/// package --workspace --no-verify`, failing on any packaging error and saying
/// so distinctly when the registry index is unreachable. The packaging twin of
/// `tests/misc_13/conf_api_publishable.rs`. See `crate::audit_publishable`.
pub mod audit_publishable;

/// `cargo xtask audit-msrv` — public API audit stage S1 (A34): `cargo +<the
/// declared rust-version> check --workspace` when that toolchain is installed,
/// "toolchain absent" otherwise; never installs, never cross-targets. See
/// `crate::audit_msrv`.
pub mod audit_msrv;

/// `cargo xtask audit-api-shape` — public-API audit stage S2 (API heat 1
/// census, enum rules inverted by API heat 2): policy P1 (enums exhaustive by
/// default, `#[non_exhaustive]` only on a `growable_enums.txt` entry; all-pub
/// structs `#[non_exhaustive]` outside `closed_set_structs.txt`) and policy P2 (every umbrella-reachable trait is sealed or
/// marked `User-implementable:`). The CI twin of
/// `tests/misc_13/conf_api_non_exhaustive.rs` and
/// `tests/misc_13/conf_api_trait_markers.rs`, which run the same rules over
/// the w6-10 graph. See `crate::audit_api_shape`.
pub mod audit_api_shape;

/// API heat 3 lane P (audit A31, A35): the contract census `cargo xtask
/// audit-api-shape` also runs — every umbrella-reachable fn's `# Panics`
/// claim matches its body, no part-style builder rejects a field of its
/// kind at runtime, and `WidgetId` is minted only through the runtime door.
/// The CI twin of `tests/misc_13/conf_api_panic_contracts.rs`. See
/// `crate::audit_api_contracts`.
pub mod audit_api_contracts;

/// API residue lane (audit A25 stage b, A26, A8, A38, A13, A40): the census
/// `cargo xtask audit-api-shape` also runs — an opaque `MaybeSignal`, no
/// reachable `#[non_exhaustive]` tuple struct with a public field, a typed trace origin, gated
/// test and platform plumbing, no enumeration array consts, and the accessor
/// naming table. The CI twin of `tests/misc_13/conf_api_residue.rs`. See
/// `crate::audit_api_residue`.
pub mod audit_api_residue;

/// `cargo xtask audit-resource-budgets` — Phase 3.3 D11 resource-budget
/// tracker foundation (P3.3.11a). Parses
/// `docs/build/phase3.3/RESOURCE_BUDGETS.md` and provides the
/// `BudgetTracker::assert_within` consumer API consumed by P3.3.11b/c.
/// Cross-platform; pure stdlib markdown parser (no new dependency).
pub use openapp_test_source::audit_resource_budgets;
/// V-27 widget rustdoc claim audit (P3.3.13a-1 foundation; D13).
/// Heuristic linter that flags widgets whose rustdoc claims user-
/// visible content the paint body does not produce. Platform-
/// independent; pure stdlib. See module rustdoc for the V-27 four-
/// step heuristic + AP#15 waiver framing via caret.rs:477-478 +
/// Class E #24.
pub mod audit_rustdoc;

/// `cargo xtask audit-test-taxonomy` — Phase 3.3 D14 test-taxonomy
/// attribute mechanism FOUNDATION (P3.3.14a). Comment-based
/// convention (`// SEAM-TEST-TAXONOMY: cell=Dn × Lm; kind=...; mechanism=...`);
/// the foundation card enumerates every workspace test +
/// reports annotation coverage informationally. Consumer cards
/// P3.3.14b (mechanism-witness audit step) / P3.3.14c (per-test cell
/// mapping) / P3.3.14d (flake quarantine + fix1 protocol) build on
/// the API surface here. Cross-platform; pure stdlib. See STAFF_GUIDE
/// §4 AP#17 for the BINDING discipline + AP#15 BINDING via Class
/// E #24 fix1 (`42ab8f1`) as the live witness.
///
/// **P3.3.14b update.** This module also gained a fixture-scope
/// filter (`audit_test_taxonomy::line_starts_in_string_literal`)
/// that excludes `#[test]` tokens appearing inside `"..."` /
/// `r#"..."#` literals — closes AP#11 forward obligation #1 from 14a.
pub mod audit_test_taxonomy;

/// `cargo xtask audit-mechanism-witness` — Phase 3.3 D14 mechanism-
/// witness audit step (P3.3.14b). Consumes the
/// `audit_test_taxonomy` foundation: enumerates each
/// `kind=mechanism-witness` annotated test, parses an optional
/// companion `// SEAM-WITNESS-REVERT-ENV: <var>` declaration, and
/// (under `--strict`) runs each test twice — baseline (must PASS) +
/// revert (env var set; must FAIL). Tests that PASS under revert are
/// masking findings (Class E #24 fix1 carrier class). Cross-platform;
/// pure stdlib parser + `std::process::Command` driver. See module
/// rustdoc for the manual-annotation rationale + STAFF_GUIDE §4 AP#17
/// verifier-step-4 BINDING activation.
pub mod audit_mechanism_witness;

/// V-27 cross-crate rustdoc claim audit (P3.3.13b-1 foundation;
/// D13 × {L1, L2} this card). Sibling module to `audit_rustdoc`
/// that extends the V-27 heuristic to non-widget API surfaces:
/// caller-claim accuracy (e.g., `Called by ` / `Production callers:`)
/// against the actual workspace caller corpus. Reuses
/// `audit_rustdoc`'s shared infra primitives without
/// re-architecture. See module rustdoc for the conservative
/// caller-claim heuristic + AP#15 waiver framing.
pub mod audit_rustdoc_cross_crate;

/// `cargo xtask audit-anti-vapor` — workspace anti-vapor audit
/// (Phase 4 P4.26b). Two detectors composed: (1) anti-deferred-stub
/// — sentinel grep over `///` rustdoc on `pub` items + `eprintln!` /
/// `println!` / `log::*!` invocations inside `#[cfg(feature = "...")]`
/// blocks; (2) feature-flag behavioral-coverage — every non-default
/// `[features]` entry with a non-empty body must have at least one
/// integration test asserting an `Ok(_)` / `Some(_)` outcome.
/// Configurable via `.audit-anti-vapor-waivers.toml` at workspace root.
/// Cross-platform; pure-stdlib + `toml` parsing. See module rustdoc
/// for the AP#15 binding + STAFF_GUIDE §5.x doctrine fold.
pub mod audit_anti_vapor;

/// `cargo xtask audit-widgets-doc` — WIDGETS.md ↔ shipped-surface drift
/// auditor (CARD 6). Asserts every `pub fn NAME` written inside a
/// ```` ```rust ```` block of `docs/WIDGETS.md` resolves to a `pub fn NAME`
/// in the widget-crate sources (openapp-widgets / openapp-widget /
/// openapp-platform / openapp-platform-services / openapp-style `src/`).
/// Exempts `(v0.N)` / `RETIRED` sections + `HISTORICAL` / `not implemented`
/// subsections; carries a `(section, method)`-scoped waiver ledger
/// (`.audit-widgets-doc-waivers.toml`) seeding the pre-existing drifted
/// sections (§23/§28/§29/§31/§32) so it lands GREEN and blocks NEW drift.
/// Resolution is NAME-based (documented blind spot). Cross-platform;
/// pure-stdlib + `toml` parsing. See module rustdoc.
pub mod audit_widgets_doc;

/// `cargo xtask audit-all` — umbrella subcommand (Phase 3.3 P3.3.15c).
/// Invokes the four currently-PR-blocking workspace audits
/// (`audit_sketches` + `audit_peek_in_reactive_scope` +
/// `audit_rustdoc` + `audit_rustdoc_cross_crate`) in sequence,
/// short-circuiting on the first non-zero exit. Replaces the
/// four-step inline invocation that previously repeated the audit
/// binary names verbatim in both `.githooks/pre-commit` and
/// `.github/workflows/ci.yml`. Sibling cards P3.3.15a (worktree-leak
/// detector) + P3.3.15b (shared `CARGO_TARGET_DIR`) are the
/// foundation mechanizations; 15c flips D15×L8 ◐ → ✓ atomically
/// per parent umbrella P3.3.15 Sub-deliverable E.
pub mod audit_all;

/// `cargo xtask i18n-datagen [--check]` — Phase 5.0-i18n **C5 data story (a)**.
/// Generates (`run`, feature-gated behind the xtask-only `i18n-datagen`
/// feature; needs network) and freshness-verifies (`check`, NOT feature-gated
/// — runs in the default audit build) the committed, build-time-filtered
/// ICU4X `.postcard` data blob the number + date formatters load through
/// `BlobDataProvider`. Filtered to the 5 v0.1 locales `{en, fr, de, ja, ar}`
/// × the number / datetime / calendar / plurals / locale-fallback / timezone
/// markers (Q3/Q5; NO currency / unit / relative-time — D2). The blob ships
/// with a tri-binding sidecar manifest (`filter_spec_hash` + `datagen_version`
/// + `blob_sha256`) so `check()` proves the committed blob is the one the
/// in-code `FILTER_SPEC` produced. Cross-platform (it drives
/// `icu_provider_export`, not winit). See module rustdoc for the DECISIONS.md
/// Q2 build-time-filtering rationale + the D-C5-1/D-C5-3 mechanics.
pub mod i18n_datagen;

/// `cargo xtask audit-i18n [--strict | --warn-fallback | --ignore-fallback]`
/// — Phase 5.0-i18n **Q8 cross-locale `.ftl` validator** (ruling R14).
/// Walks every `crates/*/i18n/<locale>/<bundle>.ftl` catalog set and makes
/// four assertions against the en-US source locale: (1) every bundle parses
/// with `fluent-syntax 0.12`; (2) every en-US key exists in every shipped
/// locale OR carries an explicit fallback annotation; (3) every `{ $var }` in
/// a shipped message exists in its en-US source definition; (4) every
/// select-variant identifier key is a valid CLDR plural category. Honors the
/// I18N.md §8 modes — Strict (default; any finding fails) / WarnFallback
/// (fallback-coverable missing key warns) / IgnoreFallback. Reads ONLY in-repo
/// `.ftl`; emits NO XLIFF; adds NO runtime dep (Q8 fences,
/// `DECISIONS.md:401-411`). Cross-platform; pure-stdlib + `fluent-syntax`.
/// See module rustdoc for the four assertions + the Q8/R14 rationale.
pub mod audit_i18n;

/// `cargo xtask audit-release-profile` — the standing gate against
/// release-profile TEST ROT. Compiles the `--release --tests` targets of every
/// crate that carries `#[cfg(not(debug_assertions))]` test arms, because the
/// dev profile compiles those bodies to nothing and therefore cannot tell you
/// they stopped compiling. Cross-platform; invokes cargo (so it must run
/// OUTSIDE a nextest process — see the module rustdoc's placement argument).
pub mod audit_release_profile;

/// `cargo xtask hot <app>` — run an app under `dx serve --hot-patch` (hot
/// reload tier 3) with the layout checks and settings patching needs.
pub mod hot;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod error;
#[cfg(target_os = "macos")]
#[cfg(feature = "probes")]
pub mod event_post;
#[cfg(target_os = "macos")]
pub mod input_source;
#[cfg(target_os = "macos")]
#[cfg(feature = "probes")]
pub mod runner;
#[cfg(target_os = "macos")]
#[cfg(feature = "probes")]
pub mod tests;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use error::TestError;
#[cfg(target_os = "macos")]
#[cfg(feature = "probes")]
pub use runner::{HarnessEvent, RealWinitHarness};

/// Discover fixed presentation inputs across all widget sources.
pub mod audit_presentation_values;

#[cfg(all(target_os = "linux", feature = "probes"))]
#[path = "event_post_linux.rs"]
pub mod event_post;
/// Shared Cargo-target module graph and feature-world inventory.
pub mod feature_test_inventory;
#[cfg(all(target_os = "linux", feature = "probes"))]
pub mod linux_probes;

/// Bounded Windows real-winit HWND/present/teardown smoke.
#[cfg(all(windows, feature = "probes"))]
pub mod windows_probes;

/// Linux desktop metadata and Debian package generation.
#[cfg(all(target_os = "linux", feature = "probes"))]
pub mod package_linux;
