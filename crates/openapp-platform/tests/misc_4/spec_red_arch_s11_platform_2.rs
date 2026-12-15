//! HARD-RED architecture-conformance guards for chunk `arch-s11-platform#2`
//! (the `openapp-platform`-owned structural findings).
//!
//! Each test pins a DOCUMENTED structural placement:
//!
//! * C61 (RECONCILED — INVERTED, fix_doc) — the macOS app-global menu (NSMenu
//!   via objc2, used only when `MenuPolicy::Native` is opted into) ships as
//!   an `openapp-platform-services` subsystem, NOT a ~50 LOC `openapp-platform`
//!   primitive. ARCH §11.3's own code block records this ("v0.1 shipped shape
//!   (P4.8 main, crates/openapp-platform-services/src/menu.rs)"); the original
//!   §11.3 prose + CRATES.md sketch describe the superseded pre-P4.8 design.
//!   The shipped backend is a ~1,260-LOC `MenuDef` subsystem in
//!   `openapp-platform-services`; these guards are inverted to pin that correct
//!   placement (the stale prose is reconciled in the same change). See the
//!   per-test rationale below.
//!
//! * C113 (INVERTED — fix_doc) — the Phase-3 `SystemThemeBackend` test double
//!   actually lives in `src/macos/appearance.rs` inside a `pub mod
//!   test_support`, gated `#[cfg(any(test, feature = "__test-support"))]`. It is
//!   a `pub` (not a `tests/support/`) module precisely so sibling crates'
//!   integration tests can import it cross-crate as
//!   `openapp_platform::macos::appearance::test_support::SystemThemeBackend`
//!   (an integration-test `tests/support/` module is structurally invisible
//!   cross-crate). The lone dissenting doc, `CRATES.md §Crate1 Test Strategy`
//!   ("lives in this crate's `tests/support/` module"), is being reconciled to
//!   the landed placement (finding arch-s11-platform:C113). The original guard
//!   asserted `tests/support/` MUST exist and failed against correct shipped
//!   code — pinning the wrong (doc-as-truth) direction; it is INVERTED below to
//!   assert the real `src/macos/appearance.rs::test_support` placement (sibling
//!   precedent: the C2/C31 inverted-active guards in
//!   `spec_red_arch-s4-signals.rs`).
//!
//! Mechanism: SOURCE-PRESENCE / structure. The C61 menu tests resolve paths
//! relative to this crate's manifest dir and assert the NSMenu backend is
//! ABSENT from `openapp-platform/src/macos/` and PRESENT in the sibling
//! `openapp-platform-services` (inverted to the landed/shipped-shape placement,
//! GREEN). The C113 test reads `src/macos/appearance.rs` and asserts the shipped
//! `test_support`-module placement. Compiles today (only `std::fs` /
//! `std::path`).

use std::fs;
use std::path::Path;

/// Absolute path under this crate for a manifest-relative subpath.
fn crate_path(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

// SPEC-RECONCILED (INVERTED — fix_doc C61): the macOS NSMenu app-global menu
// backend ships as an `openapp-platform-services` SUBSYSTEM, not as a ~50 LOC
// `openapp-platform` primitive. ARCH §11.3 L4498 + CRATES.md L513.
//
// ARCH §11.3's OWN code block records the landed reality: "v0.1 shipped shape
// (P4.8 main, crates/openapp-platform-services/src/menu.rs)". The original
// §11.3 prose + CRATES.md sketch ("~50 LOC NSMenu in
// openapp-platform/src/macos/menu.rs") describe the pre-P4.8 design; P4.8
// shipped a ~1,260-LOC `MenuDef` subsystem (services/src/menu.rs 724 +
// macos/menu.rs 228 + menu_action_helper.rs 308), whose NSMenu backend consumes
// `crate::menu::MenuDef`. Relocating 25× the sketched LOC down into the
// OS-primitive layer would drag a callback-routing model into `openapp-platform`
// and invert the layering; the spec's own shipped-shape comment is the
// authority. This guard is INVERTED to pin the CORRECT landed placement — same
// precedent as the C113 guard below + the C2/C31 inverted guards in
// `spec_red_arch-s4-signals.rs`. The stale §11.3 prose + CRATES.md L513 line are
// reconciled to point at `openapp-platform-services` in the same change.
#[test]
fn macos_nsmenu_backend_is_a_platform_services_subsystem_per_arch_11_3() {
    // `openapp-platform` must NOT carry a `macos/menu.rs` primitive...
    let platform_menu = crate_path("src/macos/menu.rs");
    assert!(
        !platform_menu.is_file(),
        "the macOS NSMenu Native backend is an `openapp-platform-services` \
         subsystem (ARCH §11.3 'v0.1 shipped shape (P4.8 main, \
         crates/openapp-platform-services/src/menu.rs)'), NOT a primitive at {}. \
         If this file reappeared, the menu subsystem was relocated against the \
         shipped-shape spec — revert the move or re-reconcile the spec.",
        platform_menu.display()
    );
    // ...the backend ships in `openapp-platform-services` instead.
    let services_menu = crate_path("../openapp-platform-services/src/macos/menu.rs");
    assert!(
        services_menu.is_file(),
        "the macOS NSMenu Native backend must ship at {} (ARCH §11.3 \
         v0.1-shipped-shape, P4.8).",
        services_menu.display()
    );
}

// SPEC-RECONCILED (INVERTED — fix_doc C61 corollary): `openapp-platform/src/macos/mod.rs`
// must NOT declare a `menu` submodule — the NSMenu backend lives in
// `openapp-platform-services` (which declares `pub mod menu;` in BOTH its
// `lib.rs` and `macos/mod.rs`). ARCH §11.3 v0.1-shipped-shape; CRATES.md L513.
#[test]
fn platform_macos_mod_does_not_declare_menu_backend_lives_in_services() {
    let mod_rs = fs::read_to_string(crate_path("src/macos/mod.rs"))
        .expect("src/macos/mod.rs must be readable");
    assert!(
        !mod_rs.contains("mod menu"),
        "`openapp-platform/src/macos/mod.rs` must NOT declare a `menu` submodule: \
         the NSMenu Native backend is an `openapp-platform-services` subsystem \
         (ARCH §11.3 v0.1-shipped-shape), not an `openapp-platform` primitive. A \
         `mod menu` here means the subsystem was relocated against the spec."
    );
    let services_mod = crate_path("../openapp-platform-services/src/macos/mod.rs");
    let services_src = fs::read_to_string(&services_mod)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", services_mod.display()));
    assert!(
        services_src.contains("mod menu"),
        "`openapp-platform-services/src/macos/mod.rs` must declare the `menu` \
         submodule — the NSMenu backend's home per ARCH §11.3 v0.1-shipped-shape."
    );
}

// SPEC-RED (INVERTED — fix_doc C113): the Phase-3 `SystemThemeBackend` test
// double lives in `src/macos/appearance.rs` inside a cfg-gated
// `pub mod test_support` — NOT in a `tests/support/` integration module.
//
// The original guard demanded a `tests/support/` directory per the stale
// `CRATES.md §Crate1 Test Strategy` line ("lives in this crate's
// `tests/support/` module"). That direction is WRONG: no `tests/support/`
// directory exists, and the double is — by design — defined in
// `src/macos/appearance.rs` inside `pub mod test_support`, gated
// `#[cfg(any(test, feature = "__test-support"))]`. It must be a `pub` module in
// `src/` (not an integration-test `tests/support/` module) so sibling crates'
// integration tests can import it cross-crate as
// `openapp_platform::macos::appearance::test_support::SystemThemeBackend`
// (e.g. `openapp-style`'s seam tests, wired via its `Cargo.toml` dev-dep
// `features = ["__test-support"]`). An integration-test `tests/support/` module
// is structurally invisible cross-crate, so the doc's old location is not just
// stale — it would be unbuildable for the actual consumers. The CRATES.md line
// is reconciled in the same change. This inverted guard pins the CORRECT
// shipped placement and would fail only if the double were moved away from
// `appearance.rs::test_support`. (Sibling precedent: the C2/C31 inverted-active
// guards in `spec_red_arch-s4-signals.rs`.)
#[test]
fn system_theme_backend_lives_in_appearance_test_support_per_crates() {
    let appearance_rs = crate_path("src/macos/appearance.rs");
    let src = fs::read_to_string(&appearance_rs)
        .unwrap_or_else(|e| panic!("src/macos/appearance.rs must be readable: {e}"));

    // The double lives in a `pub mod test_support` inside appearance.rs ...
    assert!(
        src.contains("pub mod test_support"),
        "CRATES.md §Crate1 Test Strategy documents the Phase-3 `SystemThemeBackend` \
         test double in `src/macos/appearance.rs::test_support`. Expected a \
         `pub mod test_support` in {}; not found. (If this fails the double was \
         moved out of appearance.rs against the cross-crate-import contract.)",
        appearance_rs.display()
    );

    // ... gated so the module is compiled both under `cfg(test)` AND under the
    // `__test-support` feature (the latter is what makes it importable
    // cross-crate by sibling crates' integration tests).
    assert!(
        src.contains("#[cfg(any(test, feature = \"__test-support\"))]"),
        "The `test_support` module must be gated \
         `#[cfg(any(test, feature = \"__test-support\"))]` so sibling crates can \
         import `openapp_platform::macos::appearance::test_support::SystemThemeBackend` \
         cross-crate (dev-dep with `features = [\"__test-support\"]`). Gate not \
         found in {}.",
        appearance_rs.display()
    );

    // ... and it defines the `SystemThemeBackend` double itself.
    assert!(
        src.contains("SystemThemeBackend"),
        "`src/macos/appearance.rs::test_support` must define the \
         `SystemThemeBackend` test double; `SystemThemeBackend` not found in {}.",
        appearance_rs.display()
    );

    // Belt-and-suspenders: the stale `tests/support/` directory the old guard
    // demanded must NOT exist (its absence is now the actively-pinned truth).
    let stale_support_dir = crate_path("tests/support");
    assert!(
        !stale_support_dir.is_dir(),
        "A `tests/support/` directory reappeared at {}. The `SystemThemeBackend` \
         double is intentionally a `pub mod test_support` inside \
         `src/macos/appearance.rs` (cross-crate-importable), not a private \
         integration-test `tests/support/` module — see CRATES.md §Crate1.",
        stale_support_dir.display()
    );
}
