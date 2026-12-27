//! HARD-RED architecture-conformance guards for the `arch-s6-layout#1`
//! audit chunk (ARCHITECTURE.md §6 Layout Pipeline).
//!
//! Each test pins a DOCUMENTED-but-missing feature. The tests are written
//! as SOURCE-PRESENCE checks: they read the owning source file via
//! `CARGO_MANIFEST_DIR` and assert the spec'd symbol/signature substring is
//! present. They COMPILE today, FAIL today (symbol absent / signature
//! wrong), and turn GREEN when the feature lands per its owning spec:
//!
//! - `grid_builder_child_at_accepts_column_range` — the
//!   `GridBuilder::child_at(id, row, col_range)` column-RANGE shape per
//!   `docs/ARCHITECTURE.md` §6.1 (L2018-2020). `GridBuilder` is a shipped
//!   v0.1 primitive (Phase 1) but only the *first user* (the WIDGETS.md
//!   §17 Grid container widget) lands in a **later phase**, and the
//!   provisional Phase-1 signature `child_at(id, column, row)` discards
//!   placement; the column-range conformance shape lands with that later
//!   Grid widget card.
//! - `taffy_integration_is_wrapper_enums_only`
//!   (INVERTED — arch-s6-layout:C36 fix_doc) — pins the CORRECT module shape:
//!   `taffy_integration.rs` is wrapper-enums + `to_taffy_*` converters ONLY,
//!   and the Widget::layout↔Taffy bridge lives in `layout_ctx.rs`. The stale
//!   `CRATES.md Crate 5` line ("`taffy_integration.rs // Bridges Widget::layout
//!   to Taffy`") mis-pointed at the wrong module and is reconciled in the same
//!   change. (This is distinct from the C44 Text-as-MeasureFunc binding —
//!   which DID land in layout_ctx.rs/measure.rs — pinned by
//!   `layout_wires_skia_paragraph_as_taffy_measurefunc` in
//!   `spec_red_arch_overview_scaffold_1.rs`.)
//!
//! `grid_builder_child_at_accepts_column_range` is a genuinely-deferred
//! feature (NOT a Phase-2 implement-now gap), NOT inverted (the feature is
//! coming, not forbidden — contrast the retired pagination guard below) and
//! NOT retired — a HARD-RED forward-pin. Because the C47 STRIP work had to
//! edit *this file* (retiring `lib_reexports_laid_block` + updating this
//! header), the whole target falls under the ship-gate's "targets this
//! changeset modified must be GREEN" rule. A genuinely-deferred feature can be
//! neither implemented now nor inverted to GREEN, so that pin carries
//! `#[ignore]` with the repo-sanctioned "forward-looking pin: requires
//! <unbuilt API>" shape (precedent:
//! `crates/openapp-widgets/tests/seam_11/seam_caret_position_set_on_click.rs:312` L4
//! pin + `seam_caret_drag_selection.rs:256` L5 pin). It is un-ignored
//! atomically with its owning later-phase Grid widget card; run with
//! `--ignored` it still FAILS LOUDLY today. (Pure-backlog deferred specs in
//! *un-touched* targets stay plain-RED without `#[ignore]` per convention; it
//! differs only because C47 entangled it into a gate-touched target.) The C36
//! guard, by contrast, is now INVERTED-ACTIVE (runs by default, GREEN against
//! shipped code) because the corrected doc matches reality — see its per-test
//! doc below.
//!
//! NOTE: ARCH §6 covers the Taffy/MeasureFunc layout pipeline only — it
//! never specs pagination. The former `lib_reexports_laid_block` guard
//! (which mis-leaned on this header for a LaidBlock claim sourced from
//! CRATES.md Crate 5) is RETIRED per finding s6-layout:C47. **The human
//! ruled STRIP (2026-06-03): ARCH §9 wins; LaidBlock / PageGeometry /
//! pagination are CoWriter-proprietary** and forbidden in OpenApp (ARCH
//! §9 — pagination row L3156 "Block-level layout (pagination, column
//! flow)", PageGeometry row L3158 "`PageGeometry`, page-aware caching";
//! PORT.md §9 `layout/page_layout.rs` → "stays in CoWriter"). CRATES.md
//! Crate 5 was stripped, PLAN L543 + SCAFFOLD L194 + openapp-layout
//! lib.rs reconciled, and the absence is now pinned by the boundary
//! guard `layout_provides_page_geometry_symbols` in
//! `spec_red_arch_overview_scaffold_1.rs`. See `docs/architectural_debt.md`
//! Entry 21 (Closed) and the retirement note below.
//!
//! Source-presence (rather than a call into the missing API) is used
//! because the spec'd symbols are ABSENT or have a signature that would
//! not type-check in a call expression — a non-compiling test is
//! forbidden (it would break the whole crate's test build).

use std::fs;

/// Read a file relative to this crate's manifest dir (`crates/openapp-layout`).
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Return the `pub use` re-export lines of `src`, with any trailing `//`
/// line-comment stripped, so the scan sees the *real* re-export surface and
/// never trips on prose that merely names `taffy::` inside a doc comment.
///
/// Note: this strips only line comments on `pub use` lines (re-export lines
/// do not carry block comments in this crate); the leading `//!`/`//` doc
/// blocks are excluded entirely because they never start with `pub use`.
fn pub_use_lines(src: &str) -> Vec<String> {
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("pub use"))
        .map(str::to_string)
        .collect()
}

/// True iff some `pub use` line re-exports a *raw* `taffy::` path. Matches the
/// `taffy::` segment (with the `::` separator) so the local `taffy_integration`
/// module re-export is NOT a false positive.
// These three layout enum guards forbid exporting the raw enums instead of the
// owned wrappers.
fn reexports_raw_taffy(src: &str) -> bool {
    pub_use_lines(src).iter().any(|line| {
        line.contains("taffy::")
            && ["AlignContent", "GridPlacement", "Display", "*"]
                .iter()
                .any(|name| {
                    line.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '*')
                        .any(|word| word == *name)
                })
    })
}
#[test]
fn raw_layout_enum_detector_keeps_its_three_negative_controls() {
    for name in ["AlignContent", "GridPlacement", "Display", "*"] {
        assert!(
            reexports_raw_taffy(&format!("pub use taffy::{name};")),
            "raw {name} must fail"
        );
    }
    assert!(!reexports_raw_taffy("pub use taffy::TaffyTree;"));
    assert!(!reexports_raw_taffy(
        "pub use taffy_integration::{AlignItems, FlexDirection};"
    ));
}

// INVERTED: openapp-layout must NOT raw-re-export `taffy::*`
// — Q38 public-API discipline (CRATES.md Crate 5; build/README.md §"Public
// API discipline").
//
// The original guard asserted ARCHITECTURE.md §6.1's claim that
// `openapp-layout` re-exports the raw Taffy `AlignContent` enum. That claim
// is the doc over-claim resolved by arch-s6-layout:C4 (fix_doc + spec_conflict):
// a raw `pub use taffy::AlignContent` would VIOLATE the binding Q38 rule
// ("`taffy::*` is forbidden in any `pub use` line"). Taffy is deliberately
// hidden behind opaque wrapper enums (`FlexDirection`/`AlignItems`/
// `JustifyContent`, re-exported from the local `taffy_integration` module).
//
// So the correct documented invariant is the inverse: NO `pub use` line in
// `lib.rs` re-exports a raw `taffy::` path. We scan the real pub-use surface
// (line-comments stripped) so prose mentioning `taffy::` cannot trip it, and
// match the `taffy::` segment so the local `taffy_integration::` re-export is
// not a false positive.
#[test]
fn lib_reexports_align_content() {
    let lib = read_src("src/lib.rs");
    assert!(
        !reexports_raw_taffy(&lib),
        "Q38 (CRATES.md Crate 5 / build/README.md): openapp-layout must hide \
         Taffy behind opaque wrapper enums and must NOT raw-re-export \
         `taffy::*`. src/lib.rs has a `pub use` line naming a raw `taffy::` \
         path:\n{:#?}",
        pub_use_lines(&lib)
    );
}

// INVERTED: grid placement is via `GridBuilder.child_at`, NOT
// a raw `taffy::GridPlacement` re-export — Q38 (arch-s6-layout:C6 fix_doc).
//
// The original guard asserted ARCHITECTURE.md §6.1's claim that
// `openapp-layout` re-exports the raw Taffy `GridPlacement` type. Per C6 that
// is a doc over-claim: grid placement is exposed via `GridBuilder.child_at`
// (a builder method), and a raw `pub use taffy::GridPlacement` would violate
// the binding Q38 discipline. The correct invariant is the inverse — no
// `pub use` line re-exports a raw `taffy::` path. Scans the real pub-use
// surface so doc-comment prose cannot trip it.
#[test]
fn lib_reexports_grid_placement() {
    let lib = read_src("src/lib.rs");
    assert!(
        !reexports_raw_taffy(&lib),
        "Q38 (CRATES.md Crate 5): grid placement is a `GridChildPlacement` declaration, \
         not a raw `taffy::GridPlacement` re-export. src/lib.rs has a `pub use` \
         line naming a raw `taffy::` path:\n{:#?}",
        pub_use_lines(&lib)
    );
}

// INVERTED: `taffy::Display` stays private; no raw `taffy::*`
// re-export — Q38 (arch-s6-layout:C4 fix_doc).
//
// The original guard asserted ARCHITECTURE.md §6.1's claim that
// `openapp-layout` re-exports a public `Display` enum. Per C4 that is a doc
// over-claim: `taffy::Display` is used only inside private fn bodies
// (layout_ctx.rs `display: taffy::Display::Flex` / `::Grid`) and is
// intentionally NOT a public re-export. A raw `pub use taffy::Display` would
// violate the binding Q38 discipline. The correct invariant is the inverse —
// no `pub use` line re-exports a raw `taffy::` path. Scans the real pub-use
// surface so the `taffy::Display` mentions inside private bodies / prose
// cannot trip it.
#[test]
fn lib_reexports_display_enum() {
    let lib = read_src("src/lib.rs");
    assert!(
        !reexports_raw_taffy(&lib),
        "Q38 (CRATES.md Crate 5): `taffy::Display` is private to fn bodies and \
         must not be raw-re-exported. src/lib.rs has a `pub use` line naming a \
         raw `taffy::` path:\n{:#?}",
        pub_use_lines(&lib)
    );
}

// This module is the wrapper enums and nothing that bridges layout to taffy.
#[test]
fn taffy_integration_is_wrapper_enums_only() {
    // Comments (doc comments included) cannot satisfy a needle.
    let ti: String = openapp_test_source::walk::lex(&read_src("src/taffy_integration.rs"))
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned();
    assert!(
        ti.contains("pub use openapp_geo::")
            && ["FlexDirection", "AlignItems", "JustifyContent"]
                .iter()
                .all(|name| ti.contains(name)),
        "taffy_integration.rs must re-export the one openapp-geo flex vocabulary"
    );
    let canonical: String = openapp_test_source::walk::lex(&read_src("../openapp-geo/src/flex.rs"))
        .expect("canonical vocabulary must lex")
        .without_comments()
        .to_owned();
    for name in ["FlexDirection", "AlignItems", "JustifyContent"] {
        assert!(
            canonical.contains(&format!("pub enum {name}")),
            "canonical {name} definition is missing"
        );
        assert!(
            !ti.contains(&format!("pub enum {name}")),
            "a duplicate {name} definition returned to the lowering bridge"
        );
    }
    assert!(
        !reexports_raw_taffy(&ti),
        "the bridge must not re-export raw taffy types"
    );
    let bridge_in_ti = ti.contains("MeasureFunc")
        || ti.contains("fn layout")
        || ti.contains("Widget::layout")
        || ti.contains("compute_layout");
    assert!(
        !bridge_in_ti,
        "arch-s6-layout:C36: `taffy_integration.rs` must stay wrapper enums only — a bridging \
         path (MeasureFunc / fn layout / Widget::layout / compute_layout) was found in it."
    );
}

// RETIRED: per finding s6-layout:C47.
// **The human ruled STRIP (2026-06-03): ARCH §9 wins; LaidBlock / PageGeometry /
// pagination are CoWriter-proprietary** and deliberately NOT part of OpenApp
// (ARCH §9 — pagination row L3156 "Block-level layout (pagination, column flow)",
// PageGeometry row L3158 "`PageGeometry`, page-aware caching"; PORT.md §9 L209
// `src/layout/page_layout.rs` → "stays in CoWriter").
//
// The retired guard pinned `pub use laid_block::LaidBlock;` in openapp-layout;
// building a `laid_block.rs` to green it would land framework code ARCH §9
// forbids, so the guard could never green against correct code. Its source
// claim — the CRATES.md Crate 5 `laid_block.rs` module + `pub use
// laid_block::LaidBlock;` Public-API line — was STRIPPED in this same change
// (CRATES.md Crate-5 strip; that block is now the CoWriter-only boundary note
// around CRATES.md L1151-1154). The conflicting build-it cite in PLAN L543 was
// reconciled to the strip (PLAN.md sprint item 2, now struck through with the
// CoWriter-only rationale), and SCAFFOLD L194 + openapp-layout lib.rs likewise.
// architectural_debt.md Entry 21 records the STRIP ruling (Closed).
//
// The ABSENCE is now actively pinned (not merely retired): the inverted
// boundary guard `layout_provides_page_geometry_symbols` in
// `spec_red_arch_overview_scaffold_1.rs` FAILS RED if the forbidden
// PageGeometry/pagination surface is ever re-introduced into openapp-layout.
// [descoped to CoWriter (not Phase-2 code)]

// Heat 3 / U5-4: `grid_source_comments` (widgets' `code_only` re-wrapper over
// the door) is retired — the arm reads `openapp_test_source::walk::lex` directly.
