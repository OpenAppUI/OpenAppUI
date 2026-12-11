//! **AP#15 diagnostic — Row containing intrinsic-sized children plus a
//! Spacer MUST keep every child visually positioned within the parent's
//! clip rect at every viewport size we ship-gate against.**
//!
//! # Why this test exists (AP#15 BINDING)
//!
//! The button-text-overflow defect
//! (`crates/openapp-widgets/tests/seam_button_text_overflow_within_bounds.rs`)
//! was RED on main HEAD `b9a9ac8` ahead of the P3.5.1-fix2 attempt. A
//! prior fix attempt (P3.5.1-fix2, commit `eab9ca9`, reverted at
//! `8a30c48`) closed that defect by stamping `flex_shrink:0.0` on
//! intrinsic-sized leaves — but this broke FOUR ship-gates by trading
//! "buttons crushed" for "row overflows parent's clip rect at narrow
//! viewports — main content blank."
//!
//! Per STAFF_GUIDE AP#15: a fix must not break invariants the existing
//! suite already pins, AND any invariant the fix would break MUST have a
//! diagnostic capturing it BEFORE the fix lands. This file captures the
//! invariant the P3.5.1-fix2 attempt broke, so the next fix attempt can
//! be dispatched with the entire invariant surface visible.
//!
//! # The four ship-gates that regressed under P3.5.1-fix2
//!
//! All four imply the same framework-level invariant: a `Row` + `Spacer`
//! must keep ALL children visually positioned within the parent's clip
//! rect at every viewport size in the ship-gate matrix.
//!
//! 1. `seam_p3_5_5_action_row_right_alignment_cross_window_size` —
//!    FormDialog action-row right-alignment at viewports 600×450,
//!    800×600, 1200×900. Under P3.5.1-fix2, Apply's right edge at
//!    600×450 lands at x≈615 while the content rect's right edge sits
//!    at x≈480 — a 135 px overflow.
//! 2. V-23 todo binary carrier #1 — `tests/v23_todo_user_binary.rs`
//!    action-row alignment (Add Item / Mark Done / Clear Completed
//!    visible within the window). Under P3.5.1-fix2 the row sums to
//!    800+ px on an 800 px window so the Clear Completed button falls
//!    off the right edge.
//! 3. V-23 todo binary carrier #2 — main content visibility (items
//!    rendered in the central pane). When the action row overflows, the
//!    parent's clip rect drops the entire body and the window
//!    "goes blank" past the action row.
//! 4. V-23 todo binary carrier #3 — sidebar + main split visual
//!    integrity. Same cascade: the row overflows its parent's clip rect
//!    so the painted background extends past the sidebar boundary and
//!    the user sees no separator between sidebar and main pane.
//!
//! All four ship-gates collapse to one framework-level invariant:
//! `Row(intrinsic-sized children + Spacer)` must respect the parent's
//! clip rect. This file pins that invariant directly at the framework
//! level — independent of FormDialog, independent of the todo binary,
//! independent of any consumer-specific composition.
//!
//! # 3-viewport coverage rationale
//!
//! Matches `seam_p3_5_5_action_row_right_alignment_cross_window_size`'s
//! viewport matrix exactly:
//!
//! - **600×450** — narrowest ship-gate viewport. Under P3.5.1-fix2 the
//!   row sums (button widths + 8 px gaps) exceed parent width by ~135
//!   px. This is the SMOKING-GUN viewport — a fix that asserts
//!   `flex_shrink:0.0` everywhere fails decisively here.
//! - **800×600** — production todo binary viewport
//!   (`openapp_platform::headless::DEFAULT_SIZE`). The user-observed
//!   smoke test ran at this size; the fix must hold here.
//! - **1200×900** — wide ship-gate viewport. Even at this width the row
//!   must stay within the parent's clip rect (the row contracts
//!   correctly when slack is plentiful; this viewport pins the
//!   "non-overflow at slack" half of the invariant).
//!
//! # Numerical proof the test would catch P3.5.1-fix2
//!
//! At viewport 600×450 with the Add Item / Mark Done / Clear Completed
//! action-row shape, intrinsic widths under default body font 14pt +
//! Insets { left: 12, right: 12 } are approximately:
//!
//! - "Add Item"        : intrinsic ≈ ~80 px
//! - "Mark Done"        : intrinsic ≈ ~95 px
//! - "Clear Completed"  : intrinsic ≈ ~130 px
//! - 3 × gap(8.0)       : 24 px
//! - spacer at f32::INFINITY ≈ parent_max width = 600 px
//!
//! Sum if every child is honored at intrinsic = 80+95+130+24+600 = 929
//! px. Under P3.5.1-fix2 with `flex_shrink:0.0`, Taffy lets the row
//! grow to 929 px — placing Clear Completed at origin.x ≈ ~800 and
//! Apply.right ≈ 929 — both DECISIVELY past the parent's right edge
//! (600 px). The verifier's recorded finding for the dialog variant
//! ("Apply.right=615 vs content_rect.right=480 at 600×450") shows the
//! same mechanism at the FormDialog scale: Apply's right edge exceeded
//! the content rect's right edge by 135 px.
//!
//! Under the reverted (current main HEAD) state, the row proportionally
//! shrinks children to fit parent — buttons are visually "crushed"
//! (text overflows their painted background) but the row's geometric
//! bounds stay within the parent's clip rect. This file's tests pass
//! on current main and would fail under any future fix that lets the
//! row geometry exceed parent.
//!
//! # SEAM-TEST-TAXONOMY annotation
//!
//! `cell=D3×L5; kind=ship-gate; mechanism=row-with-spacer-keeps-all-
//! children-within-parent-clip-rect-at-multiple-viewport-widths`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, row, spacer};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// 1 px slack tolerance for floating-point comparison of child right
/// edges against the parent's right edge. Mirrors the
/// `seam_button_text_overflow_within_bounds.rs::WIDTH_EPS` convention
/// — sub-pixel rounding noise from the layout chain plus paragraph
/// shaping leaves a tiny drift that is not user-observable.
const RIGHT_EDGE_EPS: f32 = 1.0;

/// The 3 viewports the FormDialog ship-gate uses, in the same order so
/// failure messages line up cross-test. Mirrors
/// `seam_p3_5_5_action_row_right_alignment_cross_window_size`'s
/// `viewports` array verbatim.
const VIEWPORTS: &[Size] = &[
    Size {
        width: 600.0,
        height: 450.0,
    },
    Size {
        width: 800.0,
        height: 600.0,
    },
    Size {
        width: 1200.0,
        height: 900.0,
    },
];

/// Mint a per-test `Runtime` with a no-op repaint callback. The seed
/// keeps internal state isolated when many tests run in the same
/// singleton scope (sibling-test pattern from
/// `seam_p3_5_5_formdialog_action_row_horizontal.rs::make_runtime`).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Recursively collect every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` traversal, in pre-order (parent before
/// children). The returned vec preserves declaration order, which the
/// tests use to identify each button by its position within the row.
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

/// Find the Button widgets among the row's children in declaration
/// order. Mirrors
/// `seam_p3_5_5_formdialog_action_row_horizontal.rs::find_cancel_apply_button_ids`
/// but returns every Button id rather than pinning to the last two.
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
/// Panics with a clear diagnostic if missing (post-`Runtime::layout`
/// every registered widget must have an entry per the `WidgetBounds`-
/// vs-runtime invariant).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "AP#15 row-within-parent — widget `{label}` (id {id_raw}) \
                 has NO entry in the WidgetBounds sidecar after \
                 Runtime::layout({viewport:?}). The row's __lay_out_children \
                 path did not reach this widget. See \
                 row.rs::Row::__lay_out_children + flex_helper.rs::\
                 lay_out_flex_with_rects_runtime.",
                id_raw = id.raw().get(),
            )
        })
}

/// Assert every child's bounds rect fits within the parent's
/// [0..viewport.width] x-range, with `RIGHT_EDGE_EPS` slack on the
/// right-edge comparison. Failure message names the child label, the
/// resolved bounds, the parent width, and the precise overflow / under-
/// flow in pixels — so a CI failure points directly at the layout
/// regression.
fn assert_child_within_parent_bounds(label: &str, bounds: Rect, parent_width: f32, viewport: Size) {
    let child_right = bounds.origin.x + bounds.size.width;
    let overflow_right = child_right - parent_width;
    let underflow_left = -bounds.origin.x;

    assert!(
        bounds.origin.x >= 0.0,
        "AP#15 row-within-parent — child `{label}` is positioned offscreen \
         at viewport {viewport:?}.\n\
         \n\
           Resolved bounds: {bounds:?}\n\
           Parent width:    {parent_width} px\n\
           Underflow (left edge offscreen): {underflow_left} px\n\
         \n\
         The Row + Spacer composition gave this child an origin.x < 0 — \
         the layout chain has placed the child to the left of the \
         parent's clip rect. See row.rs::__lay_out_children + \
         flex_helper.rs::lay_out_flex_with_rects_runtime.",
    );

    assert!(
        child_right <= parent_width + RIGHT_EDGE_EPS,
        "AP#15 row-within-parent — child `{label}` OVERFLOWS the parent's \
         right edge at viewport {viewport:?}.\n\
         \n\
           Resolved bounds:     {bounds:?}\n\
           Child right edge:    {child_right} px\n\
           Parent width:        {parent_width} px\n\
           Overflow (right):    {overflow_right} px (epsilon = {RIGHT_EDGE_EPS})\n\
         \n\
         The Row + Spacer composition let this child extend past the \
         parent's right edge. THIS IS THE EXACT SYMPTOM P3.5.1-fix2 \
         introduced — `flex_shrink:0.0` on intrinsic-sized leaves told \
         Taffy that children may NOT shrink to fit parent, so the row \
         grew geometrically past parent_max (in the FormDialog case, \
         Apply.right=615 vs content_rect.right=480 at 600×450 — a 135 px \
         overflow). Any fix that grows the row past parent_max must \
         also clip-children-to-parent-bounds or shrink them gracefully. \
         See spacer.rs:86 `Spacer::layout` (unbounded variant returns \
         `c.constrain(c.max)` — this is the line a proper fix should \
         change to a flex-grow basis) + flex_helper.rs:243-279 \
         `constrain_child_for_flex` (the leaf-style mapper).",
    );
}

// ─────────────────────────────────────────────────────────────────────
// Test 1 — three intrinsic buttons + leading spacer-driven layout —
// every child within parent bounds across 3 viewports.
//
// Mirror of `examples/todo/src/lib.rs:919-925` action-row shape:
// `row().gap(8.0).child(add_button).child(spacer()).child(toggle).child(clear)`.
// Uses the same three button labels the production todo binary uses so
// the intrinsic widths match the user-shipped widget population.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=ship-gate; mechanism=row-with-spacer-keeps-all-children-within-parent-clip-rect-at-multiple-viewport-widths
#[test]
fn row_with_spacer_three_buttons_all_visible_within_parent_across_viewports() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for (i, viewport) in VIEWPORTS.iter().copied().enumerate() {
                // Reconstruct the row per viewport — Runtime owns
                // arena state so per-viewport runtimes keep test
                // isolation matching the P3.5.5 pattern.
                let seed = 0x150A_0001 + i as u64;
                let mut runtime = make_runtime(seed);
                let action_row = runtime.scope_run(|| {
                    row()
                        .gap(8.0)
                        .child(button("Add Item"))
                        .child(spacer())
                        .child(button("Mark Done"))
                        .child(button("Clear Completed"))
                });

                let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(action_row));
                runtime.set_root(root_id);
                runtime.layout(viewport);

                let button_ids = find_button_ids_in_order(&runtime.arena(), root_id);
                assert_eq!(
                    button_ids.len(),
                    3,
                    "row+spacer 3-button composition must enumerate 3 \
                     Button descendants at viewport {viewport:?}; found \
                     {n}.",
                    n = button_ids.len(),
                );

                let add_rect = bounds_of(&runtime, button_ids[0], "Add Item", viewport);
                let mark_rect = bounds_of(&runtime, button_ids[1], "Mark Done", viewport);
                let clear_rect = bounds_of(&runtime, button_ids[2], "Clear Completed", viewport);

                assert_child_within_parent_bounds("Add Item", add_rect, viewport.width, viewport);
                assert_child_within_parent_bounds("Mark Done", mark_rect, viewport.width, viewport);
                assert_child_within_parent_bounds(
                    "Clear Completed",
                    clear_rect,
                    viewport.width,
                    viewport,
                );
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Test 2 — FormDialog-style action row (spacer + Cancel + Apply) —
// every child within parent bounds AND Apply right of Cancel across 3
// viewports.
//
// Mirror of `crates/openapp-widgets/src/form_dialog.rs:735-740`:
// `row().gap(8.0).child(spacer()).child(cancel_button).child(apply_button)`.
// Distinct from Test 1's three-button shape because this is the exact
// shape that produced the verifier's recorded smoking-gun finding
// (`Apply.right=615 vs content_rect.right=480 at 600×450`).
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=ship-gate; mechanism=row-with-spacer-keeps-all-children-within-parent-clip-rect-at-multiple-viewport-widths
#[test]
fn row_with_spacer_two_buttons_apply_right_of_cancel_across_viewports() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for (i, viewport) in VIEWPORTS.iter().copied().enumerate() {
                let seed = 0x150A_0100 + i as u64;
                let mut runtime = make_runtime(seed);
                let action_row = runtime.scope_run(|| {
                    row()
                        .gap(8.0)
                        .child(spacer())
                        .child(button("Cancel"))
                        .child(button("Apply"))
                });

                let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(action_row));
                runtime.set_root(root_id);
                runtime.layout(viewport);

                let button_ids = find_button_ids_in_order(&runtime.arena(), root_id);
                assert_eq!(
                    button_ids.len(),
                    2,
                    "FormDialog-style action row must enumerate 2 \
                     Button descendants at viewport {viewport:?}; found \
                     {n}.",
                    n = button_ids.len(),
                );

                let cancel_rect = bounds_of(&runtime, button_ids[0], "Cancel", viewport);
                let apply_rect = bounds_of(&runtime, button_ids[1], "Apply", viewport);

                // Primary invariant — every child within parent bounds.
                assert_child_within_parent_bounds("Cancel", cancel_rect, viewport.width, viewport);
                assert_child_within_parent_bounds("Apply", apply_rect, viewport.width, viewport);

                // Secondary invariant — Apply right of Cancel (HIG).
                // P3.5.1-fix2 broke the primary invariant first; the
                // secondary is asserted here to defend against a future
                // fix that maintains the primary but loses ordering.
                let cancel_center_x = cancel_rect.origin.x + cancel_rect.size.width * 0.5;
                let apply_center_x = apply_rect.origin.x + apply_rect.size.width * 0.5;
                assert!(
                    apply_center_x > cancel_center_x,
                    "AP#15 row-within-parent secondary invariant — Apply \
                     must be right of Cancel at viewport {viewport:?}. \
                     Apply.center.x = {apply_center_x}; \
                     Cancel.center.x = {cancel_center_x}. \
                     Cancel rect = {cancel_rect:?}, Apply rect = {apply_rect:?}.",
                );
            }
        });
    });
}
