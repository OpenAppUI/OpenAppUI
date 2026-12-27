//! Architecture-ownership conformance guards for `openapp-a11y`.
//!
//! # History — these were the "spec_red" guards
//!
//! Originally (commit `f64f0846`) this file held FIVE source-presence tests that
//! were RED-by-design. They pinned API that `docs/CRATES.md` §Crate 11
//! *documented* as living in `openapp-a11y` — a `Publisher` trait, a `build_tree`
//! fn, and `openapp-geo` / `log` / `accesskit_macos` dependencies — none of which
//! ever shipped here.
//!
//! The drift was in the DOC, not the code. `openapp-a11y` is, by the deliberate
//! P4.4 *relocate-not-redefine* decision, a pure **vocabulary + per-node
//! translator** LEAF crate (`AxRole` / `AxState` / `AccessibilityNode` +
//! `ax_node_to_accesskit`). The accesskit *publishing* path lives in
//! `openapp-widget` + `openapp-platform` — and it CANNOT live here without a Cargo
//! dependency cycle: the spec'd `build_tree(roots, runtime)` needs `Runtime` /
//! `WidgetArena`, which are `openapp-widget` internals, and `openapp-widget`
//! already depends on `openapp-a11y` for the vocabulary.
//!
//! `docs/CRATES.md` §Crate 11 has now been reconciled to that reality (see the
//! "Publishing path" subsection), so these tests are repurposed from "RED:
//! feature missing here" into GREEN **anti-drift witnesses** that assert each
//! piece lives in its REAL home — and that `openapp-a11y` stays a vocab-only
//! leaf. A regression that moves/deletes one of these symbols, or that grows
//! `openapp-a11y` back toward owning the publish path, turns the matching guard
//! RED.
//!
//! # Why still source-presence (not behavioral)
//!
//! `openapp-a11y` is a leaf crate; it cannot `use openapp_widget` /
//! `use openapp_platform` to assert behaviorally without re-introducing the very
//! dependency cycle these guards document. So each guard reads a sibling-crate
//! file via `CARGO_MANIFEST_DIR` and asserts a real, specific **definition**
//! (`fn` / `struct` / `trait` on a non-comment line, or a real dependency line),
//! never a bare substring that a doc-comment could satisfy.
//!
//! # Filename
//!
//! The `spec_red_`-prefixed filename is retained (not renamed) because five phase
//! records under `docs/build/` reference it by name; renaming would dangle those
//! cross-refs. The tests within are GREEN.

use std::fs;

/// Read a workspace file relative to this crate's manifest dir
/// (`crates/openapp-a11y`). `../openapp-widget/...` reaches a sibling crate.
fn read_rel(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("must be readable: {path}: {e}"))
}

fn a11y_lib() -> String {
    read_rel("src/lib.rs")
}
fn a11y_cargo() -> String {
    read_rel("Cargo.toml")
}
fn widget_publish() -> String {
    read_rel("../openapp-widget/src/accessibility_publish.rs")
}
fn widget_adapter() -> String {
    read_rel("../openapp-widget/src/adapter_handle.rs")
}
fn widget_cargo() -> String {
    read_rel("../openapp-widget/Cargo.toml")
}
fn platform_shim() -> String {
    read_rel("../openapp-platform/src/macos/accesskit_adapter.rs")
}
fn platform_cargo() -> String {
    read_rel("../openapp-platform/Cargo.toml")
}

/// True iff some NON-COMMENT line contains `needle`. Excludes `//`/`//!` doc
/// comments and `#` TOML comments so a historical doc-comment mention cannot
/// false-green a "symbol exists" assertion.
fn code_has(src: &str, needle: &str) -> bool {
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .any(|l| {
            let t = l.trim_start();
            !t.starts_with('#') && t.contains(needle)
        })
}

/// True iff some NON-COMMENT line declares a dependency named `dep`
/// (line starts with the dep name and references `workspace`/`path`).
fn declares_dep(cargo: &str, dep: &str) -> bool {
    cargo.lines().any(|l| {
        let t = l.trim_start();
        !t.starts_with('#') && t.starts_with(dep) && (t.contains("workspace") || t.contains("path"))
    })
}

// ── Guard 1 — openapp-a11y is a vocabulary-only LEAF crate ──
// Replaces the former RED `a11y_depends_on_openapp_geo_per_crates_md` +
// `a11y_depends_on_log_per_crates_md`. CRATES.md §11 listed `openapp-geo` (for a
// fictional `bounds: Rect` field) and `log` (for the publisher wiring); both
// belong to the publish path that lives elsewhere. This pins the leaf boundary:
// deps are exactly accesskit + uuid, no geo/log/widget dep, no per-OS target
// section, and no Publisher/build_tree defined here. Reds if the crate grows
// back toward owning the publish path.
#[test]
fn a11y_is_vocabulary_only_leaf_crate() {
    let cargo = a11y_cargo();
    assert!(
        declares_dep(&cargo, "accesskit"),
        "openapp-a11y must depend on accesskit (the foreign type it translates into)"
    );
    assert!(
        declares_dep(&cargo, "uuid"),
        "openapp-a11y must depend on uuid (the accesskit-graph TreeId MSRV anchor)"
    );
    assert!(
        !declares_dep(&cargo, "openapp-geo"),
        "openapp-a11y is geometry-free (bounds are resolved widget-side) — it must NOT depend on openapp-geo. \
         CRATES.md §11 only listed it for a fictional `bounds: Rect` field that never shipped here."
    );
    assert!(
        !declares_dep(&cargo, "openapp-widget"),
        "openapp-a11y is a LEAF — depending on openapp-widget would create the very dependency cycle that \
         keeps the publish path out of this crate."
    );
    assert!(
        !declares_dep(&cargo, "log"),
        "a pure translator has no logging — openapp-a11y must NOT depend on log (the publish-path logging lives in openapp-widget)."
    );
    assert!(
        !cargo.contains("[target."),
        "the per-OS accesskit backends live in openapp-widget/openapp-platform — openapp-a11y must NOT carry a [target.…] section."
    );
    let lib = a11y_lib();
    assert!(
        !code_has(&lib, "trait Publisher"),
        "the 'Publisher' role lives in openapp-widget (AdapterBackend/AdapterHandle), not openapp-a11y."
    );
    assert!(
        !code_has(&lib, "fn build_tree"),
        "the tree builder lives in openapp-widget (publish_ax_incremental*), not openapp-a11y."
    );
}

// ── Guard 2 — the TreeUpdate builder lives in openapp-widget ──
// Replaces the former RED `a11y_defines_build_tree_per_crates_md`. The whole-tree
// builder CRATES.md §11 spec'd as `build_tree(roots, runtime) -> TreeUpdate`
// exists as the INCREMENTAL publisher in openapp-widget (it needs Runtime/
// WidgetArena, which a11y must not depend on). Targets the REAL symbols
// `publish_ax_incremental` / `publish_ax_incremental_with_lookup` + WindowAxState
// — NOT a literal `fn build_tree` (which would false-green on a test helper).
#[test]
fn treeupdate_builder_lives_in_openapp_widget() {
    let src = widget_publish();
    assert!(
        code_has(&src, "fn publish_ax_incremental("),
        "openapp-widget must define publish_ax_incremental (the per-dirty-set TreeUpdate builder)."
    );
    assert!(
        code_has(&src, "publish_ax_incremental_with_lookup"),
        "openapp-widget must define publish_ax_incremental_with_lookup (the arena-resolving TreeUpdate builder — the real `build_tree`)."
    );
    assert!(
        code_has(&src, "struct WindowAxState"),
        "openapp-widget owns the per-window WindowAxState (ax_dirty_set / ax_published_nodes / ax_dropped_this_frame)."
    );
    assert!(
        code_has(&src, "accesskit::TreeUpdate"),
        "the openapp-widget builder returns accesskit::TreeUpdate."
    );
    // And it is NOT a whole-tree build_tree(roots, runtime) in a11y.
    assert!(
        !code_has(&a11y_lib(), "fn build_tree"),
        "the builder is incremental + widget-resident; openapp-a11y must not host a build_tree."
    );
}

// ── Guard 3 — the Publisher role lives in openapp-widget ──
// Replaces the former RED `a11y_defines_publisher_trait_per_crates_md`. The
// "Publisher" role (publish + handle_action_request) exists in openapp-widget as
// the AdapterBackend/AdapterHandle seam (publish side) + the ActionRequestRouter
// (the action-request / handle_action_request side), NOT as a `trait Publisher`
// in a11y.
#[test]
fn publisher_role_lives_in_openapp_widget() {
    let adapter = widget_adapter();
    assert!(
        code_has(&adapter, "trait AdapterBackend"),
        "openapp-widget owns the cross-platform AdapterBackend (the 'Publisher' publish side)."
    );
    assert!(
        code_has(&adapter, "struct AdapterHandle"),
        "openapp-widget owns AdapterHandle (the per-window publisher handle)."
    );
    assert!(
        code_has(&adapter, "MacosAdapterBackend"),
        "openapp-widget owns the macOS AdapterBackend impl."
    );
    let publish = widget_publish();
    assert!(
        code_has(&publish, "struct ActionRequestRouter"),
        "openapp-widget owns the AT-thread ActionRequestRouter (the 'handle_action_request' side)."
    );
    assert!(
        code_has(&publish, "fn register_action_handler"),
        "openapp-widget owns register_action_handler (installs the main-thread action handler)."
    );
    assert!(
        code_has(&publish, "fn drain_pending_actions"),
        "openapp-widget owns drain_pending_actions (main-thread drain of AT-thread action requests)."
    );
}

// ── Guard 4 — the accesskit_macos Adapter backend lives in widget + platform ──
// Replaces the former RED `a11y_has_macos_accesskit_macos_target_dep_per_crates_md`.
// The accesskit_macos macOS target dependency + the NSView pointer shim live in
// openapp-widget (the outbound Adapter) + openapp-platform (the winit->NSView*
// extraction), NOT in a11y. Pins the macOS target-section header (dodging
// false-green from comment mentions) + the real dep lines + the shim fn.
#[test]
fn macos_adapter_backend_lives_in_widget_and_platform() {
    let wc = widget_cargo();
    assert!(
        wc.contains("[target.'cfg(target_os = \"macos\")'.dependencies]"),
        "openapp-widget must declare a macOS target dependency section (the outbound accesskit_macos::Adapter home)."
    );
    assert!(
        declares_dep(&wc, "accesskit_macos"),
        "openapp-widget's macOS target section must pull accesskit_macos (the outbound Adapter)."
    );
    let pc = platform_cargo();
    assert!(
        declares_dep(&pc, "accesskit_macos"),
        "openapp-platform must pull accesskit_macos for the per-window Adapter view-pointer wiring."
    );
    let shim = platform_shim();
    assert!(
        code_has(&shim, "fn ns_view_ptr_from_winit"),
        "openapp-platform owns the winit->NSView* pointer shim (ns_view_ptr_from_winit) — a11y has no view pointer."
    );
    // And a11y itself declares no per-OS accesskit backend.
    assert!(
        !declares_dep(&a11y_cargo(), "accesskit_macos"),
        "openapp-a11y must NOT declare accesskit_macos — the per-OS backend belongs to widget/platform."
    );
}

// ── Guard 5 — Runtime::publish_ax wiring lives in openapp-widget ──
// New companion (no 1:1 RED predecessor): pins the step-10 publish entry point
// in the widget Runtime, completing the "publishing path lives in widget"
// boundary documented in CRATES.md §11.
#[test]
fn runtime_publish_ax_wiring_lives_in_openapp_widget() {
    let runtime = read_rel("../openapp-widget/src/runtime.rs");
    assert!(
        code_has(&runtime, "fn publish_ax"),
        "openapp-widget's Runtime owns publish_ax (the step-10 publish wiring that drains ax_dirty_set into a TreeUpdate)."
    );
}
