//! GR3-e — grid cell-node geometry translation witness (phase7.7, D11
//! deferred-authoring behavioral leg of card p7-7-34).
//!
//! ## What it pins (band-aid-immune BEHAVIORAL — getter readback, not a grep)
//! The source-presence sibling (`spec_red_gr3_grid_ax_roles.rs`) pins the
//! VOCABULARY SURFACE (four grid `AxRole` variants + their `accesskit::Role`
//! mapping arms). THIS file pins the coupled GEOMETRY leg: a synthetic grid
//! [`AxRole::Cell`] node carrying [`AxState::row_index`] / [`AxState::col_index`]
//! must translate, through the PRODUCTION [`ax_node_to_accesskit`], onto the
//! REAL accesskit `RowIndex` / `ColumnIndex` properties — read back via the
//! genuine `accesskit::Node::row_index()` / `column_index()` getters, NOT a
//! source-string grep and NOT a mirror of the production stamping.
//!
//! This is the "row_index/col_index readback off a REAL translated
//! accesskit::Node" half of card p7-7-34's leg-2 acceptance spec: with a grid
//! cell at model address (202, 3), the emitted cell node reads
//! `row_index() == Some(202)` AND `column_index() == Some(3)`. (The
//! focus-on-`begin_edit` half is a live windowed-publish concern — `focused`
//! resolves per-window, not onto the node in `ax_node_to_accesskit` — so it is
//! witnessed by the downstream grid-host consumer, GR5 `p7-7-28` / GR6, not at
//! this leaf-crate translation seam.)
//!
//! ## AP#18 revert-replay
//! Reverting the `set_row_index` / `set_column_index` stamping in
//! `ax_node_to_accesskit` (or replacing either with a constant) re-REDs the
//! corresponding `Some(_)` readback below; the `None`-default arm short-circuit
//! keeps a non-grid node's indices unstamped, so the two `if let Some` arms are
//! individually load-bearing.

#![forbid(unsafe_code)]

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxRole, AxState};

/// A synthetic grid cell node at model address `(row, col)` — role `Cell`, with
/// the grid-cell geometry stamped onto its state (everything else default).
fn cell_node(role: AxRole, row: usize, col: usize) -> AccessibilityNode {
    AccessibilityNode::new(role).with_state(
        AxState::default()
            .with_row_index(Some(row))
            .with_col_index(Some(col)),
    )
}

// SEAM-TEST-TAXONOMY: cell=grid-cell-geometry×translator-unit; kind=behavioral;
// mechanism=ax_node_to_accesskit maps AxState.row_index==Some(202) /
// col_index==Some(3) onto set_row_index(202) / set_column_index(3) so the
// translated accesskit::Node reads row_index()==Some(202) & column_index()==
// Some(3); load-bearing mutation = deleting either stamping arm collapses that
// index to None → re-RED; an off-by-one rewrite REDs the exact value.
#[test]
fn grid_cell_node_translates_row_and_col_index() {
    let ak = ax_node_to_accesskit(&cell_node(AxRole::Cell, 202, 3));

    // The role must translate to the real accesskit grid-cell role (couples the
    // geometry leg to the vocabulary leg).
    assert_eq!(
        ak.role(),
        accesskit::Role::Cell,
        "GR3-e: a grid Cell node must translate to accesskit::Role::Cell."
    );
    assert_eq!(
        ak.row_index(),
        Some(202),
        "GR3-e (phase7.7 p7-7-34): AxState.row_index == Some(202) must stamp \
         accesskit RowIndex so the translated cell node reads \
         row_index() == Some(202) (AT announces the absolute grid row even for \
         a virtualized cell). Reverting the set_row_index arm collapses it."
    );
    assert_eq!(
        ak.column_index(),
        Some(3),
        "GR3-e (phase7.7 p7-7-34): AxState.col_index == Some(3) must stamp \
         accesskit ColumnIndex so the translated cell node reads \
         column_index() == Some(3). Reverting the set_column_index arm \
         collapses it."
    );
}

// SEAM-TEST-TAXONOMY: cell=grid-header-geometry×translator-unit; kind=behavioral;
// mechanism=a ColumnHeader cell carries the same RowIndex/ColumnIndex geometry
// (header cells are addressable too); pins the geometry stamping is role-agnostic
// (any grid cell/header node with the indices set translates them).
#[test]
fn grid_column_header_node_translates_geometry() {
    let ak = ax_node_to_accesskit(&cell_node(AxRole::ColumnHeader, 0, 7));
    assert_eq!(ak.role(), accesskit::Role::ColumnHeader);
    assert_eq!(
        ak.row_index(),
        Some(0),
        "GR3-e: a ColumnHeader node stamps its row_index too."
    );
    assert_eq!(
        ak.column_index(),
        Some(7),
        "GR3-e: a ColumnHeader node stamps its col_index too."
    );
}

// SEAM-TEST-TAXONOMY: cell=grid-geometry×none-default; kind=guard;
// mechanism=a non-grid node (default AxState, row_index/col_index == None) must
// NOT stamp any accesskit RowIndex/ColumnIndex — the `if let Some` short-circuit
// leaves them cleared; a mutant that stamps a constant regardless of the Option
// dies here.
#[test]
fn non_grid_node_leaves_indices_unstamped() {
    let ak = ax_node_to_accesskit(&AccessibilityNode::new(AxRole::Button));
    assert_eq!(
        ak.row_index(),
        None,
        "GR3-e: a node with row_index == None must not stamp accesskit RowIndex \
         (the `if let Some` short-circuit is load-bearing)."
    );
    assert_eq!(
        ak.column_index(),
        None,
        "GR3-e: a node with col_index == None must not stamp accesskit \
         ColumnIndex."
    );
}

#[test]
fn merged_cell_spans_translate_without_changing_physical_anchor_indices() {
    let ak = ax_node_to_accesskit(
        &AccessibilityNode::new(AxRole::Cell)
            .with_name(Some("Merged title".into()))
            .with_value(None)
            .with_state({
                let mut sync_init = AxState::default();
                sync_init.row_index = Some(4);
                sync_init.col_index = Some(2);
                sync_init.row_span = Some(3);
                sync_init.col_span = Some(5);
                sync_init
            }),
    );
    assert_eq!(ak.row_index(), Some(4));
    assert_eq!(ak.column_index(), Some(2));
    assert_eq!(ak.row_span(), Some(3));
    assert_eq!(ak.column_span(), Some(5));
    let plain = ax_node_to_accesskit(
        &AccessibilityNode::new(AxRole::Cell)
            .with_name(None)
            .with_value(None)
            .with_state(AxState::default()),
    );
    assert_eq!(plain.row_span(), None);
    assert_eq!(plain.column_span(), None);
}
