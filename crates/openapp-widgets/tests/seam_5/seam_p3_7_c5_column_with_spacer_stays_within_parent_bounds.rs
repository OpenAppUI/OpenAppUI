//! **P3.7.9 — Column × Spacer composition stays within parent bounds
//! at multiple viewport sizes (T1+T2).**
//!
//! Vertical mirror of
//! `crates/openapp-widgets/tests/seam_10/seam_row_with_spacer_stays_within_parent_bounds.rs`
//! per the P3.5.1-fix3 spacer-(0, 0) contract. The horizontal witness
//! pinned the MAIN-axis case (Row's flex direction = row → main axis
//! horizontal → Spacer absorbs HORIZONTAL slack); this file lifts to
//! the VERTICAL case (Column's flex direction = column → main axis
//! vertical → Spacer absorbs VERTICAL slack).
//!
//! # What this pins
//!
//! Spacer's pre-measure reports `(0, 0)` on BOTH axes per the
//! P3.5.1-fix3 contract; slack absorption is driven by `flex_grow:
//! 1.0` on the Taffy leaf node emitted by
//! `flex_helper::constrain_child_for_flex` when `Widget::type_name() ==
//! "Spacer"`. Vertical Column with intrinsic-sized children + a
//! Spacer MUST keep every child's bounds rect within the parent's
//! [0..viewport.height] y-range.
//!
//! # 3-viewport coverage rationale
//!
//! Transposes the horizontal witness's viewport matrix to
//! height-prioritized variants (Column stress is on the height axis):
//!
//! - **450×600** — narrowest height ship-gate viewport. Stresses the
//!   vertical Column the way 600×450 stresses the horizontal Row.
//! - **600×800** — production todo binary viewport.
//! - **900×1200** — wide + tall. Pins non-overflow under plentiful
//!   slack (the row contracts correctly when slack is plentiful; this
//!   viewport pins the "non-overflow at slack" half of the
//!   invariant).
//!
//! # AP#15 disposition
//!
//! Per Phase 3.7 D1: this test asserts the design intent (Column +
//! Spacer keeps all children within parent bounds). Disposition is
//! data-dependent at landing time; the maker reports the observed
//! disposition in the impl doc + commit message.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert Spacer's `Renderable::layout` body from the `c.constrain(
//! Size::default())` return to `c.constrain(c.max)` (the pre-P3.5.1-
//! fix3 simplification) → vertical Column composition with `[Button,
//! Spacer, Button]` pre-measures to `sum(button_heights) +
//! parent_max.height`; Taffy's default `flex_shrink: 1.0`
//! proportionally crushes every child → buttons get crushed → at
//! viewport 450×600 the bottom button's `origin.y + height` overflows
//! 600 → these tests panic.
//!
//! # SEAM-TEST-TAXONOMY annotation
//!
//! See per-test annotations below. Cell D4×L5; kind=mechanism-witness;
//! the column-layout-defect diagnostic carrier shape lives in
//! `seam_p3_7_c5_column_layout_defect_diagnostic.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, column, spacer};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// 1 px slack tolerance for floating-point comparison of child bottom
/// edges against the parent's bottom edge. Mirrors the horizontal
/// witness's `RIGHT_EDGE_EPS` convention exactly (sub-pixel rounding
/// noise from layout + paragraph shaping).
const BOTTOM_EDGE_EPS: f32 = 1.0;

/// The 3 viewports for the column-composition matrix. Transposes the
/// horizontal witness viewport matrix to height-prioritized variants:
/// the horizontal version uses 600×450 / 800×600 / 1200×900; the
/// vertical version uses 450×600 / 600×800 / 900×1200 — narrow-TALL
/// variants stress the vertical Column the way narrow-WIDE variants
/// stressed the horizontal Row.
const VIEWPORTS: &[Size] = &[
    Size {
        width: 450.0,
        height: 600.0,
    },
    Size {
        width: 600.0,
        height: 800.0,
    },
    Size {
        width: 900.0,
        height: 1200.0,
    },
];

/// Mint a per-test `Runtime` with a no-op repaint callback. Same shape
/// as the horizontal witness's `make_runtime` — see that file for the
/// per-seed isolation rationale.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Recursively collect every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` traversal, in pre-order. Mirror of the
/// horizontal witness's helper verbatim.
fn collect_descendants_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(arena, child_id, out);
    }
}

/// Find the Button widgets among the column's children in declaration
/// order. Mirror of the horizontal witness's helper.
fn find_button_ids_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);

    let mut button_ids: Vec<WidgetId> = Vec::new();
    for id in &all_ids {
        if let Some(widget) = arena.get(*id) {
            if widget.type_name() == "Button" {
                button_ids.push(*id);
            }
        }
    }
    button_ids
}

/// Read a widget's bounds rect from the runtime's bounds sidecar.
/// Mirrors the horizontal witness's `bounds_of` with the same panic
/// shape, except orientation of the diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P3.7.9 column-within-parent — widget `{label}` (id {id_raw}) \
                 has NO entry in the WidgetBounds sidecar after \
                 Runtime::layout({viewport:?}). The column's __lay_out_children \
                 path did not reach this widget. See \
                 column.rs::Column::__lay_out_children + flex_helper.rs::\
                 lay_out_flex_with_rects_runtime.",
                id_raw = id.raw().get(),
            )
        })
}

/// Assert every child's bounds rect fits within the parent's
/// [0..viewport.height] y-range, with `BOTTOM_EDGE_EPS` slack on the
/// bottom-edge comparison. Vertical analog of the horizontal witness's
/// `assert_child_within_parent_bounds`.
fn assert_child_within_parent_vertical_bounds(
    label: &str,
    bounds: Rect,
    parent_height: f32,
    viewport: Size,
) {
    let child_bottom = bounds.origin.y + bounds.size.height;
    let overflow_bottom = child_bottom - parent_height;
    let underflow_top = -bounds.origin.y;

    assert!(
        bounds.origin.y >= 0.0,
        "P3.7.9 column-within-parent — child `{label}` is positioned \
         offscreen ABOVE the viewport at {viewport:?}.\n\
         \n\
           Resolved bounds:                {bounds:?}\n\
           Parent height:                  {parent_height} px\n\
           Underflow (top edge offscreen): {underflow_top} px\n\
         \n\
         The Column + Spacer composition gave this child an \
         origin.y < 0 — the layout chain placed the child above the \
         parent's clip rect. See column.rs::__lay_out_children + \
         flex_helper.rs::lay_out_flex_with_rects_runtime.",
    );

    assert!(
        child_bottom <= parent_height + BOTTOM_EDGE_EPS,
        "P3.7.9 column-within-parent — child `{label}` OVERFLOWS the \
         parent's bottom edge at viewport {viewport:?}.\n\
         \n\
           Resolved bounds:      {bounds:?}\n\
           Child bottom edge:    {child_bottom} px\n\
           Parent height:        {parent_height} px\n\
           Overflow (bottom):    {overflow_bottom} px (epsilon = {BOTTOM_EDGE_EPS})\n\
         \n\
         The Column + Spacer composition let this child extend past \
         the parent's bottom edge. This is the VERTICAL analog of \
         the P3.5.1-fix2 horizontal regression that the row+spacer \
         witness pins. See spacer.rs:79 `Spacer::layout` (P3.5.1-fix3 \
         contract — main-axis (0,0) intrinsic; flex_grow:1.0 on the \
         leaf absorbs slack) + flex_helper.rs::constrain_child_for_flex \
         (the leaf-style mapper).",
    );
}

// ─────────────────────────────────────────────────────────────────────
// T1 — three intrinsic buttons + middle spacer in a vertical Column —
// every child within parent vertical bounds across 3 viewports.
//
// Mirror shape of the horizontal witness Test 1, transposed to a
// vertical Column. The composition mimics a vertical action-stack:
// `column().child(button("Add Item")).child(button("Mark Done"))
// .child(spacer()).child(button("Clear Completed"))` — the spacer
// pushes Clear Completed to the bottom of the parent's clip rect.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=mechanism-witness; mechanism=Column with intrinsic-sized children + middle Spacer keeps all children visually positioned within parent's clip rect at viewports 450x600 / 600x800 / 900x1200 — vertical mirror of seam_row_with_spacer_stays_within_parent_bounds.rs per P3.5.1-fix3 spacer-(0,0) contract on the column main axis
#[test]
fn column_with_spacer_three_buttons_all_visible_within_parent_across_viewports() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for (i, viewport) in VIEWPORTS.iter().copied().enumerate() {
                // Reconstruct the column per viewport — Runtime owns
                // arena state so per-viewport runtimes keep test
                // isolation matching the horizontal witness pattern.
                let seed = 0x150A_0200 + i as u64;
                let mut runtime = make_runtime(seed);
                let stack = runtime.scope_run(|| {
                    column()
                        .gap(8.0)
                        .child(button("Add Item"))
                        .child(button("Mark Done"))
                        .child(spacer())
                        .child(button("Clear Completed"))
                });

                let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(stack));
                runtime.set_root(root_id);
                runtime.layout(viewport);

                let button_ids = find_button_ids_in_order(&runtime.arena(), root_id);
                assert_eq!(
                    button_ids.len(),
                    3,
                    "column+spacer 3-button composition must enumerate 3 \
                     Button descendants at viewport {viewport:?}; found \
                     {n}.",
                    n = button_ids.len(),
                );

                let add_rect = bounds_of(&runtime, button_ids[0], "Add Item", viewport);
                let mark_rect = bounds_of(&runtime, button_ids[1], "Mark Done", viewport);
                let clear_rect = bounds_of(&runtime, button_ids[2], "Clear Completed", viewport);

                assert_child_within_parent_vertical_bounds(
                    "Add Item",
                    add_rect,
                    viewport.height,
                    viewport,
                );
                assert_child_within_parent_vertical_bounds(
                    "Mark Done",
                    mark_rect,
                    viewport.height,
                    viewport,
                );
                assert_child_within_parent_vertical_bounds(
                    "Clear Completed",
                    clear_rect,
                    viewport.height,
                    viewport,
                );
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// T2 — leading-spacer Column variant — every child within parent
// vertical bounds AND last button below first button.
//
// Mirror of the horizontal witness Test 2 (FormDialog-style trailing
// spacer + Cancel + Apply): swap orientation, swap leading/trailing.
// Shape: `column().child(spacer()).child(button("Cancel"))
// .child(button("Apply"))` — spacer pushes both buttons to the bottom
// of the parent's clip rect (vertical equivalent of "right-aligned
// action row").
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=mechanism-witness; mechanism=Column with leading Spacer + intrinsic-sized buttons stays within parent vertical bounds AND preserves declaration-order vertical positioning across 3 viewports
#[test]
fn column_with_leading_spacer_two_buttons_bottom_aligned_across_viewports() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for (i, viewport) in VIEWPORTS.iter().copied().enumerate() {
                let seed = 0x150A_0300 + i as u64;
                let mut runtime = make_runtime(seed);
                let stack = runtime.scope_run(|| {
                    column()
                        .gap(8.0)
                        .child(spacer())
                        .child(button("Cancel"))
                        .child(button("Apply"))
                });

                let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(stack));
                runtime.set_root(root_id);
                runtime.layout(viewport);

                let button_ids = find_button_ids_in_order(&runtime.arena(), root_id);
                assert_eq!(
                    button_ids.len(),
                    2,
                    "leading-spacer column composition must enumerate 2 \
                     Button descendants at viewport {viewport:?}; found \
                     {n}.",
                    n = button_ids.len(),
                );

                let cancel_rect = bounds_of(&runtime, button_ids[0], "Cancel", viewport);
                let apply_rect = bounds_of(&runtime, button_ids[1], "Apply", viewport);

                // Primary invariant — every child within parent bounds.
                assert_child_within_parent_vertical_bounds(
                    "Cancel",
                    cancel_rect,
                    viewport.height,
                    viewport,
                );
                assert_child_within_parent_vertical_bounds(
                    "Apply",
                    apply_rect,
                    viewport.height,
                    viewport,
                );

                // Secondary invariant — Apply below Cancel (vertical
                // analog of the horizontal Test 2's "Apply right of
                // Cancel" pin).
                let cancel_center_y = cancel_rect.origin.y + cancel_rect.size.height * 0.5;
                let apply_center_y = apply_rect.origin.y + apply_rect.size.height * 0.5;
                assert!(
                    apply_center_y > cancel_center_y,
                    "P3.7.9 column-within-parent secondary invariant — \
                     Apply must be below Cancel at viewport {viewport:?}. \
                     Apply.center.y = {apply_center_y}; \
                     Cancel.center.y = {cancel_center_y}. \
                     Cancel rect = {cancel_rect:?}, Apply rect = {apply_rect:?}.",
                );
            }
        });
    });
}
