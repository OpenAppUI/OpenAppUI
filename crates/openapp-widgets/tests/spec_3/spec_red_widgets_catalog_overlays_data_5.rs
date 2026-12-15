//! HARD-RED architecture-conformance guards for chunk
//! `widgets-catalog-overlays-data#5` (openapp-widgets findings).
//!
//! Each test is a SOURCE-PRESENCE guard: the documented API symbol is
//! ABSENT from the owning source file today (status=missing), so we
//! cannot call it in compiling code. Instead we read the target source
//! via `std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"),
//! ...))` and assert the spec'd signature substring is present. These
//! COMPILE today, FAIL today, and turn GREEN when the documented symbol
//! is added per docs/WIDGETS.md.

use std::fs;

/// Read a source file relative to this crate's manifest dir.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

// SPEC-RED: Chip::icon(self, icon: Icon) -> Self builder — ARCH docs/WIDGETS.md §42 L1797
// Finding widgets-catalog-overlays-data:C127 — Chip has variant/color/size/
// removable/selected/disabled/on_remove/on_click/accessibility builders but
// NO `icon(Icon)` method. Greens when the documented `pub fn icon` builder is
// added to `impl Chip`.
#[test]
fn chip_has_icon_builder() {
    let src = read_src("src/chip/chip_widget.rs");
    assert!(
        src.contains("pub fn icon("),
        "docs/WIDGETS.md §42 L1797 documents `Chip::icon(self, icon: Icon) -> Self`, \
         but chip_widget.rs has no `pub fn icon(` builder method"
    );
}

// w4-10 re-points C128: the unused avatar builder is retired; its old
// documentation claim must be removed by the consolidated WIDGETS docs card.
#[test]
fn chip_has_avatar_builder() {
    let src = read_src("src/chip/chip_widget.rs");
    assert!(
        !src.contains("pub fn avatar("),
        "Chip::avatar must remain retired"
    );
}

// SPEC-RED: TreeNode::id(&self) -> TreeNodeId — ARCH docs/WIDGETS.md §43 L1871
// Finding widgets-catalog-overlays-data:C152 — the doc'd `TreeNode` trait
// carries `fn id(&self) -> TreeNodeId`, with a `pub struct TreeNodeId`. The
// in-crate `BasicTreeModel`/`BasicTreeNodeView` surface uses a model-supplied
// associated `NodeId` type and has no `TreeNodeId`. Greens when the documented
// `TreeNodeId` row-id type lands in the tree model module.
#[test]
fn tree_model_defines_tree_node_id_type() {
    let src = read_src("src/tree/model.rs");
    assert!(
        src.contains("TreeNodeId"),
        "docs/WIDGETS.md §43 L1871 documents `TreeNode::id(&self) -> TreeNodeId` \
         (and `pub struct TreeNodeId`), but tree/model.rs references no `TreeNodeId`"
    );
}

// SPEC-RED → re-anchored: TreeNode::icon(&self) -> Option<&Icon> { None } — ARCH docs/WIDGETS.md §43 L1872
// Finding widgets-catalog-overlays-data:C153 — the doc'd `TreeNode` trait
// has a default-`None` `icon()` accessor. The shipped accessor correctly
// returns a BORROWED `Option<&openapp_paint::Icon>` (not by-value) because
// `Icon` is not `Clone` (the node keeps ownership; the widget only reads it
// — see tree/model.rs:164). This guard pins the presence of that default
// accessor against its true shipped borrowed signature.
#[test]
fn tree_node_view_has_icon_accessor() {
    let src = read_src("src/tree/model.rs");
    assert!(
        src.contains("fn icon(&self) -> Option<&openapp_paint::Icon>"),
        "docs/WIDGETS.md §43 L1872 documents a default-`None` `TreeNode::icon()` \
         accessor; production ships it as `fn icon(&self) -> Option<&openapp_paint::Icon>` \
         (borrowed — `Icon` is not `Clone`), but tree/model.rs no longer carries that accessor"
    );
}

// Owner ruling #1 (audit 2026-09, A6-15) INVERTS finding C158: selection is
// STATE — the tree binds `selection(Signal<Option<Id>>)` and exposes
// `selection_signal()`; a consumer observes it with an `effect`. There is
// deliberately NO `on_select(closure)` builder (same source-presence idiom).
#[test]
fn tree_selection_is_a_signal_not_a_callback() {
    let src = read_src("src/tree/widget.rs");
    assert!(
        src.contains("pub fn selection_signal(&self)"),
        "ruling #1: tree/widget.rs must expose `selection_signal()`"
    );
    assert!(
        !src.contains("pub fn on_select("),
        "ruling #1: no `on_select(closure)` builder may survive in tree/widget.rs"
    );
}

// Owner ruling #1 (audit 2026-09, A6-15) INVERTS finding C159: expansion is
// STATE — `expanded(Signal<HashSet<Id>>)` / `expanded_signal()`; a lazy-load
// consumer observes the collapsed→expanded edge with an `effect`. There is
// deliberately NO `on_expand(closure)` builder (same source-presence idiom).
#[test]
fn tree_expansion_is_a_signal_not_a_callback() {
    let src = read_src("src/tree/widget.rs");
    assert!(
        src.contains("pub fn expanded_signal(&self)"),
        "ruling #1: tree/widget.rs must expose `expanded_signal()`"
    );
    assert!(
        !src.contains("pub fn on_expand("),
        "ruling #1: no `on_expand(closure)` builder may survive in tree/widget.rs"
    );
}
