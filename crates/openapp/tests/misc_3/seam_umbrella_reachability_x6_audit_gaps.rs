//! Card **X6** — umbrella reachability for the audit 2026-09 gaps A3-12, A5-10,
//! A6-08, A5-09.
//!
//! **Producer:** the `pub use openapp_X::Y` chain in `crates/openapp/src/lib.rs`
//! (+ the widgets-root rename `invalidate as url_image_invalidate`).
//! **Consumer:** external code writing `use openapp::Y;` — the v0.1 stable
//! boundary is the umbrella crate alone (ARCH §3 / SA24 / SA25).
//!
//! ## Compilation IS the assertion
//!
//! Every symbol imported below resolves through the umbrella's `pub use` chain.
//! If a future rename or removal regresses umbrella reachability, this file
//! fails to compile — the band-aid-immune shape of the SA24/SA25 seam. On the
//! pre-fix tree each path is UNRESOLVED (the audit's "0 hits in the umbrella"),
//! so this is the RED witness for the re-export fixes.
//!
//! Covered gaps:
//!   - **A3-12** — widgets-root symbols with no umbrella route: url-image
//!     `url_image_invalidate` (the only retry path for a `Failed` fetch),
//!     the motion token `MotionScale` /
//!     /
//!     `MotionEasing`,
//!     `action_palette_items_keyed` /
//!     `CommandEntry`, `CommandPalette::visible_rows`, `tree_widget`,
//!     `WIDGET_CATALOG_*`. The find-bar region key is a __test-support
//!     geometry seam, not app vocabulary, so the umbrella must NOT name it;
//!     `findbar_region_is_absent_from_the_umbrella` below pins the absence.
//!   - **A5-10** — `CoalescingListModel` (the only list proxy not re-exported),
//!     at its one path, the root (card api-root-only).
//!   - **A6-08** — the layout vocabulary custom container widgets need
//!     umbrella-only: the contribution they declare to the connected solve
//!     (`TaffyStyleContribution`, `StructuralPlacement`) and the opaque track /
//!     alignment enums.
//!   - **A5-09** — the umbrella controls a macro-support re-export path
//!     (`openapp::__macro_support::{openapp_model, openapp_i18n}`) that
//!     `#[derive(ModelRow)]` / `tr!` fall back to from an umbrella-only consumer.

#![forbid(unsafe_code)]

// ── A3-12 — widgets-root symbols reachable via the umbrella alone ─────────────
#[allow(unused_imports)]
use openapp::{
    action_palette_items_keyed, tree, url_image_invalidate, CommandEntry, CommandPalette,
    MotionEasing, MotionScale, WIDGET_CATALOG_AR, WIDGET_CATALOG_DE, WIDGET_CATALOG_EN_US,
    WIDGET_CATALOG_ES, WIDGET_CATALOG_FR, WIDGET_CATALOG_IT, WIDGET_CATALOG_JA,
};

// ── A5-10 — CoalescingListModel at the root ───────────────────────────────────
#[allow(unused_imports)]
use openapp::CoalescingListModel;

// ── A6-08 — layout vocabulary for building custom containers umbrella-only ────
#[allow(unused_imports)]
use openapp::{AlignItems, GridTrack, JustifyContent, StructuralPlacement, TaffyStyleContribution};

/// A3-12 / A5-10 / A6-08: naming every gap symbol via `openapp::` compiles only
/// once the umbrella re-exports (and the widgets-root `invalidate` rename) land.
/// The imports above are the assertion; this test additionally pins the SHAPE of
/// the load-bearing ones so a signature-changing regression is caught too.
#[test]
fn audit_gap_symbols_reachable_via_umbrella() {
    // url-image retry path: a plain `fn(&ImageSource)` reload entry point.
    let _invalidate = url_image_invalidate;

    // The motion token has its documented shape.
    let _scale: std::time::Duration = MotionScale::baseline().standard;
    let _easing: MotionEasing = MotionScale::baseline().easing;
    // The results viewport cap is a builder door, not a constant (card
    // api-tuning-consts).
    let _cap: fn(CommandPalette<String>, usize) -> CommandPalette<String> =
        CommandPalette::visible_rows;

    // Action-palette item builders + the bundled catalogs are values.
    let _items_keyed: fn(openapp::Signal<bool>) -> _ = action_palette_items_keyed;
    let _en: &str = WIDGET_CATALOG_EN_US;

    // Type-position uses of the re-exported types (drop-in reachability).
    fn _entry(_: Option<CommandEntry>) {}
    fn _contribution(_: Option<TaffyStyleContribution>, _: Option<StructuralPlacement>) {}
    fn _tracks(_: Option<GridTrack>, _: Option<AlignItems>, _: Option<JustifyContent>) {}
    fn _coalesce<M: openapp::ListModel>(_: Option<CoalescingListModel<M>>) {}
}

// ─────────────────── A5-09 — macro-support re-export path ────────────────────

/// The umbrella must expose a `__macro_support` module re-exporting the two
/// macro crates as bare paths, so `#[derive(ModelRow)]` / `tr!` expand to a path an
/// umbrella-only consumer can resolve. This pins that the umbrella-controlled
/// fallback path is nameable (`Row` trait + `TranslationArgs` type).
#[test]
fn a5_09_macro_support_path_reachable_via_umbrella() {
    fn _row_bound<T: openapp::__macro_support::openapp_model::ModelRow>() {}
    let _args = openapp::__macro_support::openapp_i18n::TranslationArgs::new();
}

/// A5-09 source-presence companion (mirrors the audit-2026-09/tests structural
/// witness): the umbrella re-exports the macro-support crates as the bare paths
/// `pub use openapp_model;` / `pub use openapp_i18n;` that make the macro
/// expansion's fallback resolve. Reads the real workspace tree.
#[test]
fn a5_09_umbrella_reexports_macro_support_crates_as_bare_paths() {
    let lib = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"),
    )
    .expect("read openapp/src/lib.rs");
    assert!(
        lib.contains("pub use openapp_model;"),
        "the `openapp` umbrella must re-export `openapp_model` as a bare path (e.g. \
         behind `#[doc(hidden)] pub mod __macro_support`) so `#[derive(ModelRow)]` is \
         usable from an umbrella-only crate"
    );
    assert!(
        lib.contains("pub use openapp_i18n;"),
        "the `openapp` umbrella must re-export `openapp_i18n` as a bare path so `tr!` \
         is usable from an umbrella-only crate"
    );
}

// ─────────── api-leftovers-5 — FindBarRegion is NOT on the umbrella ───────────

/// The `pub use` lines of the umbrella source that name `ident` as an exported
/// item (comment-stripped; multi-line statements joined).
fn umbrella_exports_naming(lib: &str, ident: &str) -> Vec<String> {
    let lexed = xtask::walk::lex(lib).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    code.split(';')
        .map(|stmt| stmt.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|stmt| stmt.contains("pub use "))
        .filter(|stmt| {
            stmt.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|word| word == ident)
        })
        .collect()
}

/// **Contract reversed by owner ruling (card api-leftovers-5).** Audit A3-12
/// once required `openapp::FindBarRegion`; the owner ruled the find-bar region
/// key a __test-support geometry seam (it keys `region_rect_for_test`), so no
/// umbrella `pub use` may name it. Witnesses reach it as
/// `openapp_widget::FindBarRegion` under the `__test-support` feature.
#[test]
fn findbar_region_is_absent_from_the_umbrella() {
    let lib = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"),
    )
    .expect("read openapp/src/lib.rs");
    let offenders = umbrella_exports_naming(&lib, "FindBarRegion");
    assert!(
        offenders.is_empty(),
        "the umbrella re-exports the __test-support find-bar region key:\n  {}",
        offenders.join("\n  ")
    );
}

/// Discriminator for the scan above: an exported name is found (single, list
/// and multi-line forms), a commented-out or merely prefixed name is not.
#[test]
fn findbar_region_scan_control() {
    let red =
        "pub use openapp_widgets::FindBarRegion;\npub use a::{\n    B,\n    FindBarRegion,\n};";
    assert_eq!(umbrella_exports_naming(red, "FindBarRegion").len(), 2);
    let green = "// pub use openapp_widgets::FindBarRegion;\npub use a::FindBarRegionKey;\nuse b::FindBarRegion;";
    assert!(umbrella_exports_naming(green, "FindBarRegion").is_empty());
}
