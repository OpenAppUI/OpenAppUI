//! **P3.7.9 — Column-layout-defect diagnostic carrier (T5).**
//!
//! # AP#15 BINDING shape
//!
//! Per Phase 3.7 D1 + P3.7.9 spec §2: tests assert design intent.
//! This file pins the invariant that a Column nested inside another
//! Column MUST report an INTRINSIC height (sum of child heights +
//! gaps) from its `Renderable::layout` impl when pre-measured by the
//! outer container — NOT the full `c.max.height`.
//!
//! # The defect
//!
//! Per `crates/openapp-widgets/src/column.rs:198-201` (and the
//! symmetric `row.rs:167-170`):
//!
//! ```rust,ignore
//! if !self.child_ids.is_empty() {
//!     let _ = ctx;
//!     return c.constrain(c.max);    // ← THE DEFECT LINE
//! }
//! ```
//!
//! Post-registration (i.e., once the Column has been inserted into
//! the arena via `WidgetArena::insert_dyn` and its inline children
//! drained into `child_ids`), the `Renderable::layout` impl returns
//! `c.constrain(c.max)` — claiming ALL available main-axis space.
//!
//! When such a Column is a CHILD of another flex container, the
//! parent's `compute_child_layouts_from_arena` pre-measure calls the
//! child Column's `layout(...)` and receives `c.max`. The parent's
//! flex computation then treats that Column as wanting `c.max.height`
//! of space — yet Taffy's default flex_shrink will then redistribute
//! everything, causing the visual layout drift the verifier surfaced
//! in `examples/todo` ("large empty vertical gap between action row
//! and item list").
//!
//! # What this test asserts
//!
//! A post-registered Column with two small intrinsic-sized leaf
//! children + a small gap must report a height ≈ `(child_height * 2
//! + gap)` — its INTRINSIC content height — NOT the full
//! `c.max.height`. If production diverges, the test panics RED on
//!   disk per AP#15.
//!
//! # AP#19 kind classification
//!
//! `kind=diagnostic`. This is a Phase 3.7 D1 RED-on-landing carrier:
//! the defect IS in production on main HEAD `1c1173f` per the
//! verifier's recorded `examples/todo` finding ("large empty vertical
//! gap between action row and item list"). The test lands RED on
//! disk; the production fix lands in a follow-on card (P3.7.27 G4
//! per the card § Cross-references) and atomically flips this test
//! GREEN per the closure-sharing protocol §5.
//!
//! # AP#18 load-bearing analysis
//!
//! Replace `column.rs:200` with the correct flex pre-measure path
//! (e.g., a call to `compute_child_layouts_from_arena` +
//! `lay_out_flex` on `child_ids`, mirroring the pre-registration
//! branch above) → the inner column reports its intrinsic content
//! height → this test flips GREEN.
//!
//! # Wave consumer references
//!
//! - **Wave E.E4 (Taffy quirk catalog):** consumes this diagnostic as
//!   a Taffy cross-axis flex-shrink-vs-grow quirk class.
//! - **Wave G.G4 / P3.7.27 (todo final polish):** lands the production
//!   fix + flips this test GREEN per closure-sharing protocol §5.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, column};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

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

/// Locate the inner Column (the only non-root Column) in the arena
/// traversal. Returns its `WidgetId`.
fn find_inner_column_id(arena: &WidgetArena, root: WidgetId) -> Option<WidgetId> {
    let mut all_ids = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    // Skip root (index 0) — return the first non-root Column.
    for id in all_ids.iter().skip(1) {
        if let Some(widget) = arena.get(*id) {
            if widget.type_name() == "Column" {
                return Some(*id);
            }
        }
    }
    None
}

// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=diagnostic; mechanism=Column nested inside another Column reports the OUTER Column's full c.max.height from its post-registration Renderable::layout impl (the c.constrain(c.max) defect at column.rs:200) instead of its intrinsic content height; the visual symptom in examples/todo is "large empty vertical gap between action row and item list" — Phase 3.7 D1 RED-on-landing carrier for the P3.7.27 G4 follow-on fix card
#[test]
fn nested_column_pre_measured_height_matches_intrinsic_not_parent_max() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Outer column hosts an inner column (with two small
            // buttons + a tiny gap). The viewport is generous so the
            // inner column's intrinsic content height is MUCH smaller
            // than the parent's c.max.height.
            let viewport = Size {
                width: 600.0,
                height: 800.0,
            };

            let mut runtime = make_runtime(0x150A_0500);
            let inner_col =
                runtime.scope_run(|| column().gap(4.0).child(button("A")).child(button("B")));

            let outer_col = runtime.scope_run(|| column().gap(8.0).child(inner_col));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(outer_col));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let inner_id = find_inner_column_id(&runtime.arena(), root_id)
                .expect("P3.7.9 T5 — expected to find the inner Column in arena traversal");

            let inner_rect = runtime
                .bounds_for_test_support()
                .get(inner_id)
                .unwrap_or_else(|| {
                    panic!(
                        "P3.7.9 T5 — inner Column (id {id_raw}) has no \
                         bounds sidecar entry after Runtime::layout({viewport:?}).",
                        id_raw = inner_id.raw().get(),
                    )
                });

            // The intrinsic content height of the inner column is
            // approximately `button_height * 2 + gap` — for default
            // buttons this is roughly 60-80 px total (each Button is
            // ~26-32 px tall under default font + padding). The
            // viewport's c.max.height is 800 px. A correctly
            // pre-measured inner Column must report a height much
            // closer to ~60-80 px than to ~800 px.
            //
            // Threshold: assert inner column height < 200 px (a
            // generous upper bound that still cleanly separates
            // intrinsic from c.max). The pre-Wave-A defect surface
            // produces ~800 px for the inner column (the full c.max);
            // a correct intrinsic pre-measure produces << 100 px.
            //
            // If this test PANICS, the column-layout defect at
            // column.rs:200 is confirmed reproducible on this build —
            // file the follow-on production fix card (Wave G.G4 /
            // P3.7.27) per Phase 3.7 D1 RED-on-landing protocol.
            const INTRINSIC_UPPER_BOUND_PX: f32 = 200.0;

            assert!(
                inner_rect.size.height < INTRINSIC_UPPER_BOUND_PX,
                "P3.7.9 T5 — column-layout-defect diagnostic carrier \
                 (AP#15 BINDING, Phase 3.7 D1 RED-on-landing carrier).\n\
                 \n\
                 Inner Column with two intrinsic-sized Button children \
                 + 4.0 gap should pre-measure to its INTRINSIC content \
                 height (~60-80 px under default button styling).\n\
                 \n\
                   Inner column resolved height: {inner_h} px\n\
                   Expected upper bound:         {bound} px\n\
                   Parent viewport c.max.height: {viewport_h} px\n\
                 \n\
                 If `inner_h ≈ viewport_h` (= {viewport_h} px), this \
                 is the column-layout defect at \
                 crates/openapp-widgets/src/column.rs:200 \
                 (`return c.constrain(c.max);` in the post-registration \
                 branch of `Column::layout`) — the inner Column claims \
                 the full c.max instead of its intrinsic content \
                 height. The visual symptom in `examples/todo` is the \
                 ~440 px empty vertical gap between the action row \
                 and the item list. The production fix lands in \
                 P3.7.27 G4 per the closure-sharing protocol §5; this \
                 test flips GREEN atomically with the fix.\n\
                 \n\
                 See also seam_p3_7_c5_column_with_spacer_stays_within_parent_bounds.rs \
                 (T1+T2) for the systematic regression net; the two \
                 cover overlapping invariants at different \
                 granularities (T1+T2 = vertical mirror of the \
                 horizontal Row+Spacer witness; T5 = focused \
                 diagnostic carrier for the c.max defect shape).",
                inner_h = inner_rect.size.height,
                bound = INTRINSIC_UPPER_BOUND_PX,
                viewport_h = viewport.height,
            );
        });
    });
}
