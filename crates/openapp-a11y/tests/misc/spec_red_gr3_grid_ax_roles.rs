//! GR3 — grid AX vocabulary source-presence witness (AP#15 diagnostic).
//!
//! ============================ INTENTIONAL RED ============================
//! EXPECTED TO FAIL until phase7.7 GR3-e (grid AxRole variants + accesskit
//! Role mapping arms). This file lands UN-`#[ignore]`'d and STAYS RED until
//! the execution phase wires the production code that greens it.
//!
//! ## What it pins (band-aid-immune SOURCE-PRESENCE + mapping)
//! GR3's cells-host-widgets + grid/cell a11y story (ENTRIES.md §GR3 — "the
//! a11y grid/cell node story") requires the framework AX vocabulary to grow
//! four grid roles so a Word/Excel/Notion-class editable grid is enumerable
//! and operable by an assistive technology (Grid container → Row → Cell,
//! plus ColumnHeader for sheet/table headers). This witness reads
//! `crates/openapp-a11y/src/lib.rs`, strips comments (so a doc-comment
//! MENTION of "grid"/"cell" cannot false-green it), and asserts:
//!   1. the `AxRole` enum DECLARES `Grid`, `Row`, `Cell`, `ColumnHeader`
//!      variants (a bare-variant line, not a comment), AND
//!   2. `ax_role_to_accesskit` NAMES a mapping arm for each
//!      (`AxRole::Grid => accesskit::Role::Grid`, `Row → Row`, `Cell → Cell`,
//!      `ColumnHeader → ColumnHeader`) — the four accesskit roles exist in
//!      accesskit-0.24.1 (`Cell` src/lib.rs:66, `Row` :70, `ColumnHeader`
//!      :94, `Grid` :150), so the mapping is real, not aspirational.
//!
//! ## Why it is RED today
//! `AxRole` (gap: `crates/openapp-a11y/src/lib.rs:92`, enum decl) ends at
//! `MultilineTextField` — no `Grid`/`Row`/`Cell`/`ColumnHeader` variant — and
//! `ax_role_to_accesskit` (gap: `crates/openapp-a11y/src/lib.rs:449`, the
//! no-wildcard `match role`) has no arm naming any of them. Both assertions
//! fail at the genuine downstream `assert!` (not a compile / setup / proxy
//! error): this file references NO crate symbols — only `std::fs` + the
//! `CARGO_MANIFEST_DIR` env — so it always COMPILES and fails only because
//! the spec'd source is absent.
//!
//! ## Scope boundary (surface + mapping ONLY — behavior is GR3-e's other legs)
//! This witness pins the VOCABULARY SURFACE + the role→accesskit MAPPING. The
//! behavioral emission (a live grid publishing rowindex/colindex, editable,
//! focused-on-begin_edit through the publish path) is a SEPARATE
//! execution-phase leg (GR3-e), witnessed behaviorally elsewhere — this file
//! deliberately does not reach into `openapp-widget`/`openapp-platform` (the
//! publish path) because `openapp-a11y` is a vocabulary-only LEAF crate
//! (cf. `spec_red_crates-widgets-spec-scaffold.rs`) and cannot depend on them
//! without the documented dependency cycle.
//!
//! ## AP#18 revert-replay
//! Once GR3-e lands the four variants + the four mapping arms, this greens.
//! Reverting EITHER the enum variants OR the `ax_role_to_accesskit` arms
//! re-REDs it (the enum revert also hard-fails the crate's no-wildcard
//! `match role` — the closed-set exhaustiveness anchor — so the mapping arms
//! cannot outlive the variants). That two-way flip is the AP#18 proof this
//! witness tracks the real gap, not a constant.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken
//! Per docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point": this
//! RED is a falsifiable executable acceptance gate on the phase branch, NOT a
//! CI failure to be "fixed" by editing the test. Do not add `#[ignore]`,
//! delete it, comment it out, or invert/weaken the assertions. Flip it GREEN
//! ONLY by landing the GR3-e production wiring.
//!
//! ## Registry
//! docs/build/phase7.7/INDEX.md — GR3 (Cell-edit lifecycle + cells-host-widgets),
//! RED-test registry.
//! ========================================================================

use std::fs;

/// Read a file relative to this crate's manifest dir (`crates/openapp-a11y`).
fn read_rel(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("must be readable: {path}: {e}"))
}

/// `crates/openapp-a11y/src/lib.rs`, with comments removed.
///
/// Cuts each line at its first `//` (dropping line + doc + trailing inline
/// comments) so a doc-comment MENTION of `Grid`/`Cell`/`Row` etc. — of which
/// there are many in the rustdoc — can never satisfy a source-presence
/// assertion. There are no `://`-bearing string literals in the enum / match
/// code region, so first-`//` cutting is safe for this file.
fn a11y_lib_code() -> String {
    openapp_test_source::walk::lex(&read_rel("src/lib.rs"))
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// True iff a NON-COMMENT line declares the bare enum variant `variant`
/// (trims to exactly `Grid,` or `Grid`) — the enum-declaration line, never a
/// `AxRole::Grid => …` match arm and never a comment.
fn declares_variant(code: &str, variant: &str) -> bool {
    let with_comma = format!("{variant},");
    code.lines().any(|l| {
        let t = l.trim();
        t == with_comma || t == variant
    })
}

/// Collapse all whitespace runs to single spaces (leaving `::` intact) so a
/// match arm split across indentation reads as one canonical token stream:
/// `AxRole::Grid => accesskit::Role::Grid`.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The four grid roles GR3 adds, paired with their accesskit-0.24.1 analogue.
const GRID_ROLE_ARMS: &[(&str, &str)] = &[
    ("Grid", "accesskit::Role::Grid"),
    ("Row", "accesskit::Role::Row"),
    ("Cell", "accesskit::Role::Cell"),
    ("ColumnHeader", "accesskit::Role::ColumnHeader"),
];

/// Surface leg — the `AxRole` enum must DECLARE the four grid variants.
///
/// RED today: `AxRole` (`crates/openapp-a11y/src/lib.rs:92`) has no
/// `Grid`/`Row`/`Cell`/`ColumnHeader` variant. Greens when GR3-e adds them.
#[test]
fn axrole_declares_grid_row_cell_columnheader_variants() {
    let code = a11y_lib_code();
    for (variant, _) in GRID_ROLE_ARMS {
        assert!(
            declares_variant(&code, variant),
            "GR3 (phase7.7 GR3-e): AxRole must declare a `{variant}` variant so a \
             grid/table/sheet is enumerable by an AT (ENTRIES.md §GR3 — the a11y \
             grid/cell node story). Absent at crates/openapp-a11y/src/lib.rs:92."
        );
    }
}

/// Mapping leg — `ax_role_to_accesskit` must NAME an arm per grid role.
///
/// RED today: the no-wildcard `match role` at
/// `crates/openapp-a11y/src/lib.rs:449` has no arm for any grid role. Greens
/// when GR3-e adds `AxRole::Grid => accesskit::Role::Grid` (and Row/Cell/
/// ColumnHeader). Each accesskit target is a real 0.24.1 `Role` variant.
#[test]
fn ax_role_to_accesskit_maps_each_grid_role() {
    let norm = normalize_ws(&a11y_lib_code());
    for (variant, ak_role) in GRID_ROLE_ARMS {
        let arm = format!("AxRole::{variant} => {ak_role}");
        assert!(
            norm.contains(&arm),
            "GR3 (phase7.7 GR3-e): ax_role_to_accesskit must map `{variant}` — \
             expected the arm `{arm}` in the no-wildcard `match role` at \
             crates/openapp-a11y/src/lib.rs:449. Absent today."
        );
    }
}
