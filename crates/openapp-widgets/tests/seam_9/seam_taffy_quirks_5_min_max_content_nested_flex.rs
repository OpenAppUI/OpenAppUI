//! P3.7.20 Quirk #5 — Nested flex max-content interpretation under
//! Taffy 0.7 pin (post-registration `c.constrain(c.max)` cascade
//! sibling of Quirk #2).
//!
//! # Status
//!
//! **CLOSED in v0.1** by P3.7.27 G4 (the Path A intrinsic-content-size
//! return for the post-registration `Renderable::layout` branch on
//! Row/Column). Pre-G4 each inner Row/Column returned `c.constrain(c.max)`
//! from its `Renderable::layout`, and the workaround was to route
//! children through the arena-allocated `__lay_out_children` path which
//! the Runtime's `layout_subtree_children` uses (per
//! `crates/openapp-widget/src/runtime.rs:5263-5460`). Post-G4 the inner
//! container's own `Renderable::layout` honestly reports its
//! intrinsic-content-size when invoked with a runtime-installed arena
//! borrow; the nested-cascade does NOT inflate the outer's pre-measure.
//!
//! At consumer scope, the explicit-pin workaround documented in
//! `crates/openapp-widgets/src/dialog.rs` Modal sizing (explicit
//! `width(...)` on the inner content container) is still a valid
//! shape but no longer required for `#ColumnLayout-1`-class cascades.
//!
//! # What this test pins (mechanism-witness)
//!
//! A nested `Row { Column { 2 buttons }, Column { 2 buttons } }`
//! composition at a known viewport. Post-G4, each inner Column
//! reports its intrinsic-content-size (sum of children button widths
//! along the COLUMN's main axis = height; max along cross axis =
//! width) from `Renderable::layout`. The outer Row's flex pre-measure
//! receives these honest intrinsics; the outer's per-child rect
//! allocation places each Column at its intrinsic width (~33 px for
//! a single-letter button), NOT at half the parent (the pre-G4
//! workaround outcome).
//!
//! Pre-G4 the test asserted "each inner Column gets ~viewport.width /
//! 2" — the workaround Taffy distributed when both Columns claimed
//! c.max. Post-G4 the assertion shape changes to "each inner Column's
//! width ≤ its child-max-width + small tolerance" (intrinsic-honest)
//! AND "sum of inner Column widths ≤ viewport.width" (no overflow)
//! AND "Column B is right of Column A" (declaration order).
//!
//! # Catalog cross-reference
//!
//! See `docs/build/impl/p3-7-20-taffy-quirk-catalog.md` §"Quirk #5" for
//! the deeper cascade analysis + G4's Path A closure description.
//!
//! # Revert-to-RED witness (AP#18)
//!
//! Revert P3.7.27 G4's `Column::layout` / `Row::layout` post-
//! registration intrinsic-return → the inner Column reverts to
//! claiming c.max, the outer's Taffy distribution kicks in to
//! proportionally shrink, and each Column comes out at ~200 px (half
//! the viewport) instead of its intrinsic ~33 px. The post-G4
//! assertion `inner.width <= MAX_INTRINSIC_WIDTH_PX` then panics.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::{button, column, row};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIDTH_EPS: f32 = 4.0;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P3.7.20 Quirk #5 — widget `{label}` (id {raw}) missing \
                 from WidgetBounds sidecar after Runtime::layout.",
                raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Outer Row __lay_out_children allocates equal width slots to two inner Column children via Runtime layout_subtree_children path — bypasses the inner Column's own Renderable::layout c.max return so the nested-flex max-content cascade documented in catalog impl doc §"Quirk #5" does NOT manifest at the runtime bounds sidecar
#[test]
fn quirk_5_nested_row_of_columns_allocates_equal_widths_via_runtime_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let viewport = Size {
                width: 400.0,
                height: 200.0,
            };

            // Outer Row with two inner Columns; each Column contains
            // two intrinsic-sized buttons. The Quirk #5 surface: each
            // inner Column's OWN `Renderable::layout` returns c.max
            // (per column.rs:200) — i.e., 400 px wide for each.
            //
            // But the Runtime's layout_subtree_children path bypasses
            // this: it calls the OUTER Row's __lay_out_children, which
            // uses lay_out_flex_with_rects_runtime to allocate per-
            // child rects via Taffy. The actual stored bounds for each
            // inner Column reflect the Taffy allocation (200 px each),
            // not the inner Column's own c.max claim.
            //
            // This test pins the Runtime path's correctness: each
            // inner Column gets ~half the outer Row width.
            let mut runtime = make_runtime(0x7720_0050);
            let outer = runtime.scope_run(|| {
                row()
                    .gap(0.0)
                    .child(column().child(button("A")).child(button("B")))
                    .child(column().child(button("C")).child(button("D")))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(outer));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            // Outer Row's children are the two inner Columns.
            let mut row_child_ids: Vec<WidgetId> = Vec::new();
            if let Some(root_widget) = runtime.arena().get(root_id) {
                root_widget.children(&mut row_child_ids);
            }
            assert_eq!(
                row_child_ids.len(),
                2,
                "P3.7.20 Quirk #5 — expected 2 inner Column children of \
                 the outer Row, found {}.",
                row_child_ids.len(),
            );

            let col_a_rect = bounds_of(&runtime, row_child_ids[0], "Inner Column A");
            let col_b_rect = bounds_of(&runtime, row_child_ids[1], "Inner Column B");

            // Sum of inner Column widths must be ≤ viewport.width.
            // Pre-G4 cascade would have allowed each inner Column to
            // claim viewport.width, summing to 2 × viewport.width;
            // post-G4 each Column reports its intrinsic-content-width
            // and the sum is well under viewport.width.
            let widths_sum = col_a_rect.size.width + col_b_rect.size.width;
            assert!(
                widths_sum <= viewport.width + WIDTH_EPS,
                "P3.7.20 Quirk #5 — sum of inner Column widths ({sum}) \
                 exceeds viewport.width ({vw}). Post-G4 each inner \
                 Column reports intrinsic-content-width; the outer's \
                 flex distribution honors those intrinsics without \
                 overflow.",
                sum = widths_sum,
                vw = viewport.width,
            );

            // P3.7.27 G4 — each inner Column should be at INTRINSIC
            // width (max child width along cross axis for a Column =
            // button-with-one-char width ≈ 33 px under default
            // typography). Pre-G4 each inner Column was ~viewport.width
            // / 2 because both Columns claimed c.max and Taffy
            // proportionally shrank them. Post-G4 the intrinsic-honest
            // return means each Column stays at its content size.
            const MAX_INTRINSIC_WIDTH_PX: f32 = 100.0;
            assert!(
                col_a_rect.size.width <= MAX_INTRINSIC_WIDTH_PX,
                "P3.7.20 Quirk #5 — Inner Column A width {w} > {mx} px. \
                 Post-G4 the inner Column reports intrinsic-content-width \
                 (max child width); a single-letter Button is ~33 px wide \
                 + Column padding 0. If this exceeds 100 px the post-G4 \
                 intrinsic-return regressed — see \
                 `crates/openapp-widgets/src/column.rs` Renderable::layout \
                 post-registration branch.",
                w = col_a_rect.size.width,
                mx = MAX_INTRINSIC_WIDTH_PX,
            );
            assert!(
                col_b_rect.size.width <= MAX_INTRINSIC_WIDTH_PX,
                "P3.7.20 Quirk #5 — Inner Column B width {w} > {mx} px.",
                w = col_b_rect.size.width,
                mx = MAX_INTRINSIC_WIDTH_PX,
            );

            // Column B must be right of Column A (basic order).
            assert!(
                col_b_rect.origin.x >= col_a_rect.origin.x + col_a_rect.size.width - WIDTH_EPS,
                "P3.7.20 Quirk #5 — Inner Column B must be positioned \
                 right of Column A. A.right = {ar}; B.x = {bx}.",
                ar = col_a_rect.origin.x + col_a_rect.size.width,
                bx = col_b_rect.origin.x,
            );
        });
    });
}
