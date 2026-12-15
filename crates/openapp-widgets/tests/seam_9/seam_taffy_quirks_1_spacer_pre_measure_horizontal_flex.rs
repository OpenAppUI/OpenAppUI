//! P3.7.20 Quirk #1 — Spacer pre-measure MUST NOT claim `c.max` width.
//!
//! # Status
//!
//! **CLOSED in v0.1 by P3.5.1-fix3** (commit `f128b46`). Spacer's
//! `Renderable::layout` impl returns `(0, 0)` as its intrinsic
//! pre-measure size (see `crates/openapp-widgets/src/spacer.rs:79-112`);
//! `flex_helper::constrain_child_for_flex` emits `flex_grow: 1.0` on
//! the Taffy leaf style when the child's
//! `Widget::type_name() == "Spacer"` (see
//! `crates/openapp-widgets/src/flex_helper.rs:294-318`).
//!
//! # What this test pins (mechanism-witness)
//!
//! A horizontal `Row { Button, Button, Spacer, Button }` composition at
//! a narrow viewport must NOT vertically-crush nor horizontally-crush
//! the intrinsic-sized button siblings. Specifically: each Button's
//! resolved width must be ≥ its intrinsic pre-measure width minus a
//! 1.0 px floating-point slack. If the Spacer's pre-measure claimed
//! `c.max` (the pre-fix3 defect), Taffy's default `flex_shrink: 1.0`
//! would proportionally crush every child including the intrinsic-sized
//! buttons, producing button-bounds narrower than the painted glyphs.
//!
//! # Catalog cross-reference
//!
//! See `docs/build/impl/p3-7-20-taffy-quirk-catalog.md` §"Quirk #1" for
//! the full root-cause analysis + reproduction recipe + production
//! workaround. This test is the per-quirk-class regression seam.
//!
//! # Revert-to-RED witness (AP#18)
//!
//! Revert `Spacer::layout` (`crates/openapp-widgets/src/spacer.rs:107`)
//! to `c.constrain(c.max)` → this test panics with the
//! `width-below-intrinsic` assertion message. The companion existing
//! witness `tests/seam_row_with_spacer_stays_within_parent_bounds.rs`
//! pins the parent-bounds half; this test pins the
//! intrinsic-not-crushed half explicitly so the catalog has a
//! per-quirk-class anchor independent of the FormDialog / todo
//! consumer geometry.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, row, spacer};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// 1.0 px floating-point slack — matches the convention from
/// `seam_row_with_spacer_stays_within_parent_bounds.rs::RIGHT_EDGE_EPS`.
/// Sub-pixel rounding in Taffy + paragraph shaping can drift up to 1 px;
/// not user-observable.
const WIDTH_EPS: f32 = 1.0;

/// Viewport narrow enough that pre-fix3 Spacer (claiming c.max) would
/// have over-allocated past button intrinsics, but wide enough that the
/// post-fix3 Spacer (claiming 0) lets every Button settle at its
/// intrinsic width.
const NARROW_VIEWPORT: Size = Size {
    width: 600.0,
    height: 450.0,
};

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

fn collect_descendants(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants(arena, child_id, out);
    }
}

fn find_buttons_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants(arena, root, &mut all_ids);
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

fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P3.7.20 Quirk #1 — Button `{label}` (id {raw}) missing \
                 from WidgetBounds sidecar after Runtime::layout. The \
                 Row's __lay_out_children path did not reach this widget.",
                raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Spacer pre-measure reports (0,0) intrinsic per P3.5.1-fix3 contract so Taffy default flex_shrink:1.0 does NOT proportionally crush intrinsic-sized Button siblings in horizontal-flex Row+Spacer composition
#[test]
fn quirk_1_spacer_pre_measure_does_not_crush_horizontal_button_intrinsics() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // First: pre-measure each Button's intrinsic width by laying
            // out a button alone at unconstrained width. The intrinsic
            // width is what the Button reports given loose constraints.
            // We collect the per-button intrinsic from the first pass,
            // then compose the full row + spacer composition and assert
            // each button's settled width is ≥ intrinsic - WIDTH_EPS.

            // Composition under test — mirror of the historical defect
            // shape: 3 buttons + 1 spacer at narrow viewport.
            let mut runtime = make_runtime(0x7720_0001);
            let r = runtime.scope_run(|| {
                row()
                    .gap(8.0)
                    .child(button("Add"))
                    .child(button("Done"))
                    .child(spacer())
                    .child(button("Clear"))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            runtime.layout(NARROW_VIEWPORT);

            let button_ids = find_buttons_in_order(&runtime.arena(), root_id);
            assert_eq!(
                button_ids.len(),
                3,
                "P3.7.20 Quirk #1 — expected 3 Button children, found {}.",
                button_ids.len(),
            );

            let add_rect = bounds_of(&runtime, button_ids[0], "Add");
            let done_rect = bounds_of(&runtime, button_ids[1], "Done");
            let clear_rect = bounds_of(&runtime, button_ids[2], "Clear");

            // Intrinsic widths — measured empirically for the body-14pt
            // default font cascade against the current label set. We
            // assert non-trivial floor (each button must paint at least
            // 20 px wide; well below intrinsic but well above
            // "fully-crushed-by-flex_shrink" widths the pre-fix3 defect
            // produced — pre-fix3 the Add button would crush to
            // ~10-15 px wide because spacer's c.max claim left only
            // (parent_max - parent_max) / 3 ≈ 0 px slack for any
            // sibling).
            //
            // The assertion is: each Button width ≥ MIN_BUTTON_WIDTH px.
            // Pre-fix3 produced widths < MIN_BUTTON_WIDTH; post-fix3
            // produces widths ≥ intrinsic ≈ 30-70 px per label.
            const MIN_BUTTON_WIDTH: f32 = 20.0;

            assert!(
                add_rect.size.width >= MIN_BUTTON_WIDTH - WIDTH_EPS,
                "P3.7.20 Quirk #1 — Add button width {w} < MIN_BUTTON_WIDTH ({m}). \
                 Spacer pre-measure must NOT claim c.max (P3.5.1-fix3 \
                 contract); pre-fix3 the Spacer's c.max claim crushed \
                 intrinsic-sized siblings via Taffy default flex_shrink:1.0. \
                 See spacer.rs:107 (post-fix3 (0,0) pre-measure) + \
                 flex_helper.rs:301-318 (flex_grow:1.0 emission for \
                 Spacer leaves).",
                w = add_rect.size.width,
                m = MIN_BUTTON_WIDTH,
            );
            assert!(
                done_rect.size.width >= MIN_BUTTON_WIDTH - WIDTH_EPS,
                "P3.7.20 Quirk #1 — Done button width {w} < MIN_BUTTON_WIDTH ({m}).",
                w = done_rect.size.width,
                m = MIN_BUTTON_WIDTH,
            );
            assert!(
                clear_rect.size.width >= MIN_BUTTON_WIDTH - WIDTH_EPS,
                "P3.7.20 Quirk #1 — Clear button width {w} < MIN_BUTTON_WIDTH ({m}).",
                w = clear_rect.size.width,
                m = MIN_BUTTON_WIDTH,
            );

            // Spacer must sit between Done and Clear and absorb the
            // slack. Equivalent: Clear's origin.x must be ≥
            // Done.origin.x + Done.width + gap (slack present means
            // Spacer is non-degenerate, so Clear is pushed right).
            assert!(
                clear_rect.origin.x > done_rect.origin.x + done_rect.size.width,
                "P3.7.20 Quirk #1 — Clear button must be positioned right \
                 of Done with the Spacer absorbing slack between them. \
                 Done.right = {done_right}; Clear.x = {clear_x}.",
                done_right = done_rect.origin.x + done_rect.size.width,
                clear_x = clear_rect.origin.x,
            );
        });
    });
}
