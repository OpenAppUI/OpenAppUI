//! CARD-7 — Umbrella reachability seam (COMPILE-TIME witness, band-aid-immune).
//!
//! Every widget symbol below is named ONLY through `openapp::` paths — the
//! umbrella crate is the sole sanctioned consumer boundary (P0.13 binding), so a
//! symbol that is not explicitly re-exported at the umbrella root is *unnameable*
//! here and the file FAILS TO COMPILE (E0432/E0433/E0599). That compile failure
//! is the RED witness for a reachability gap: unlike a source-presence grep, it
//! cannot be band-aided green — the only way to compile this file is to make the
//! symbols genuinely resolve through `openapp`.
//!
//! Pins the seven CARD-7 reachability bugs:
//!   umbrella-core:listview-unreachable      — list_view / ListView
//!   umbrella-core:tableview-unreachable     — table_view / TableView
//!   umbrella-core:virtuallist-unreachable   — virtual_list / VirtualList
//!   umbrella-core:splitbutton-unreachable   — split_button / SplitButton
//!   umbrella-core:controlsize-unreachable   — SegmentedControl::size(ControlSize)
//!   umbrella-core:custompaint-unreachable   — custom_paint / CustomPaint
//!   umbrella-core:pct-trait-unreachable     — the `Pct` sizing sugar (`40.pct()`)
//!
//! RED at HEAD (unfixed umbrella), GREEN once the re-exports land. The mechanical
//! completeness gate that guards against the NEXT missing re-export lives in the
//! sibling `apih_umbrella_surface_gate.rs`.
//!
//! The `_reach_*` helper bodies are type-checked at definition (Rust checks every
//! fn body against its bounds regardless of call sites), so each `openapp::` path
//! is resolved even though the helpers are never invoked — constructing live
//! Signals/models would need a runtime scope this compile-only witness omits.

#![allow(dead_code)]

// Import EVERY CARD-7 symbol through the umbrella. A single missing re-export
// makes this `use` fail with E0432 — the whole binary goes RED.
use openapp::{
    container, custom_paint, list_view, segmented_control, split_button, table_view, virtual_list,
    ControlSize, CustomPaint, Dimension, ListModel, ListView, MenuDef, Pct, SegmentedControl,
    Signal, Sizable, Size, SplitButton, TableModel, TableView, VecModel, VirtualList, Widget,
};

// ── P5.3 model-view family ──────────────────────────────────────────────────
// Generic helpers resolve BOTH the free constructor and its returned view type
// through `openapp` without any model plumbing: they type-check iff the symbols
// are reachable. `ListModel` / `TableModel` / `Widget` must ALSO be umbrella-
// reachable for the bounds to name — they already are (model + widget blocks).

fn _reach_virtual_list<M, W>(
    m: M,
    tpl: impl Fn(&M::Item, openapp::ReadSignal<openapp::ItemState>) -> W + 'static,
) -> VirtualList<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    virtual_list(m, tpl)
}

fn _reach_list_view<M, W>(
    m: M,
    tpl: impl Fn(&M::Item, openapp::ReadSignal<openapp::ItemState>) -> W + 'static,
) -> ListView<M, W>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    list_view(m, tpl)
}

fn _reach_table_view<M: TableModel>(m: M) -> TableView<M>
where
    M::Item: Clone + 'static,
    M::ColumnId: Send,
{
    table_view(m)
}

// A concrete construction over the umbrella-reachable `VecModel` — proves the
// list family is not just nameable but callable end-to-end through `openapp`.
fn _construct_list_view() -> ListView<VecModel<i32>, impl Widget> {
    list_view(VecModel::from(vec![1, 2, 3]), |_item: &i32, _| container())
}

// ── split_button / SplitButton ──────────────────────────────────────────────
fn _reach_split_button(state: Signal<bool>, menu: MenuDef) -> SplitButton {
    split_button(state, menu)
}

// ── custom_paint / CustomPaint ──────────────────────────────────────────────
fn _reach_custom_paint(size: Size) -> CustomPaint {
    // The closure's `&mut dyn Painter` / `Size` params are inferred from the
    // umbrella-reachable `custom_paint` signature — no direct Painter import.
    custom_paint(size, |_painter, _size| {})
}

// ── SegmentedControl::size(ControlSize) — the documented §35 size lever ──────
fn _reach_control_size(selected: Signal<u8>) -> SegmentedControl<u8> {
    // `.size(ControlSize::Large)` requires naming `ControlSize` umbrella-only.
    segmented_control(selected).size(ControlSize::Large)
}

// ── Pct sizing sugar — `.width(40.pct())` postfix form (§ Dimension sugar) ───
fn _reach_pct_width() -> impl Widget {
    // `40.pct()` needs the `Pct` trait in scope (umbrella-only); `.width(..)`
    // needs `Sizable`. Both must resolve through `openapp` alone.
    let pct: Dimension = 40.pct();
    container().width(pct)
}

/// This test passing is a side effect — the load-bearing fact is that the file
/// *compiled*, which means every `openapp::` reachability path above resolved.
#[test]
fn umbrella_model_view_family_is_reachable() {
    // Nothing to assert at runtime: reachability is proven by compilation. The
    // `#[test]` gives the harness a green result to report once the fix lands.
}
