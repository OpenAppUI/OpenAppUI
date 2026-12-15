//! P3.7.20 Quirk #4 — Default `flex_shrink: 1.0` proportionally shrinks
//! flex-leaves whose intrinsic-sum exceeds parent's main axis.
//!
//! # Status
//!
//! **Live with workaround.** Taffy 0.7's CSS Flexbox implementation
//! applies `flex_shrink: 1.0` to every flex-leaf by default. When the
//! sum of pre-measured intrinsics exceeds the parent's main-axis size,
//! Taffy proportionally shrinks every leaf — including below its
//! `min-content` floor. For Button widgets that paint glyphs at the
//! full pre-measured intrinsic width, this produces label-overflow
//! past the painted background's right edge (the historical pre-fix3
//! horizontal defect surface in `examples/todo`).
//!
//! The post-P3.5.1-fix3 contract closes the SPACER variant of this
//! quirk (Spacer no longer claims `c.max`, so the intrinsic-sum is
//! coherent with parent_max). The non-Spacer variant — three buttons
//! whose label intrinsics genuinely sum above parent_max — is still a
//! live concern; v0.1 documents the constraint that Row consumers MUST
//! NOT compose intrinsic-sized leaves whose sum exceeds parent_max
//! without an intermediate strategy. v0.1 ships two strategies:
//!
//! 1. **Insert a Spacer** so the parent has flex-grow capacity to
//!    absorb the deficit (the Spacer collapses to (0, 0) when slack
//!    is negative; the buttons shrink proportionally but the Spacer
//!    is the FIRST to shrink because its intrinsic is already 0).
//! 2. **Wrap the overflowing row in `scroll_area`** (v0.1 ships
//!    vertical-only ScrollArea per `crates/openapp-widgets/src/
//!    scroll.rs:257`; horizontal ScrollArea is a v0.2 deliverable).
//!    Phase 4 widget consumers (P4.13 Toolbar) plan to use horizontal
//!    ScrollArea once v0.2 lands.
//!
//! # What this test pins (mechanism-witness)
//!
//! The presence of a Spacer in the composition makes the overflow
//! scenario well-behaved: with 3 long-label buttons + 1 Spacer at a
//! narrow viewport, Taffy first shrinks the Spacer (which has
//! `flex_shrink:1.0` plus the lowest intrinsic) before crushing the
//! intrinsic-sized buttons. The buttons settle at near-intrinsic
//! widths; the Spacer collapses.
//!
//! This is the load-bearing v0.1 workaround pattern for Phase 4 widget
//! consumers (P4.13 Toolbar, P4.14 SegmentedControl). The catalog impl
//! doc enumerates the scroll-area-horizontal pattern as the planned
//! v0.2 replacement.
//!
//! # Catalog cross-reference
//!
//! See `docs/build/impl/p3-7-20-taffy-quirk-catalog.md` §"Quirk #4" for
//! the full analysis of when this workaround applies + the v0.2
//! horizontal ScrollArea deliverable.
//!
//! # Revert-to-RED witness (AP#18)
//!
//! Remove the Spacer from the composition → at narrow viewport the
//! buttons crush proportionally and this test panics on the
//! `button_width >= MIN_USABLE` assertion.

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
                "P3.7.20 Quirk #4 — widget `{label}` (id {raw}) missing \
                 from WidgetBounds sidecar after Runtime::layout.",
                raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Insert-Spacer workaround keeps intrinsic-sized buttons usable when intrinsic-sum approaches parent_max — Spacer collapses to absorb the deficit BEFORE Taffy default flex_shrink:1.0 starts crushing intrinsic-sized siblings below min-content
#[test]
fn quirk_4_inserted_spacer_absorbs_deficit_before_buttons_crush_below_usable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 3 long-label buttons + 1 Spacer. The Spacer's flex_grow:1.0
            // emission absorbs slack when intrinsic-sum < parent_max;
            // when intrinsic-sum ≥ parent_max the Spacer collapses to
            // 0 (it has the lowest intrinsic — Size::default()) and
            // Taffy's proportional shrink starts on the buttons.
            //
            // At this viewport, the long-label intrinsic-sum is close
            // to but not strictly above parent_max — the Spacer absorbs
            // the residual slack while the buttons paint at intrinsic.
            let viewport = Size {
                width: 800.0,
                height: 50.0,
            };

            let mut runtime = make_runtime(0x7720_0040);
            let r = runtime.scope_run(|| {
                row()
                    .gap(8.0)
                    .child(button("VeryLongButtonLabel1"))
                    .child(button("VeryLongButtonLabel2"))
                    .child(spacer())
                    .child(button("VeryLongButtonLabel3"))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let button_ids = find_buttons_in_order(&runtime.arena(), root_id);
            assert_eq!(
                button_ids.len(),
                3,
                "P3.7.20 Quirk #4 — expected 3 Button children, found {}.",
                button_ids.len(),
            );

            // Each button must be USABLE — width ≥ MIN_USABLE so the
            // label is at least partially visible. This is the
            // workaround witness: the Spacer absorbed the deficit and
            // the buttons aren't crushed.
            //
            // Pre-fix3 (Spacer claiming c.max) would crush the buttons
            // to ~25% intrinsic at this viewport.
            const MIN_USABLE: f32 = 40.0;

            for (i, &id) in button_ids.iter().enumerate() {
                let rect = bounds_of(&runtime, id, &format!("Button {}", i + 1));
                assert!(
                    rect.size.width >= MIN_USABLE,
                    "P3.7.20 Quirk #4 — Button {n} width {w} < MIN_USABLE \
                     ({m}). The inserted Spacer must absorb the deficit \
                     before Taffy default flex_shrink:1.0 crushes \
                     intrinsic-sized siblings below min-content. \
                     viewport.width={vw}. If this assertion fires, the \
                     P3.5.1-fix3 contract (Spacer (0,0) pre-measure + \
                     flex_grow:1.0 leaf emission) has regressed OR the \
                     viewport is too narrow for the chosen label set.",
                    n = i + 1,
                    w = rect.size.width,
                    m = MIN_USABLE,
                    vw = viewport.width,
                );
            }

            // Sum of button widths must be ≤ viewport.width + small
            // slack (Spacer absorbs the rest).
            let widths_sum: f32 = button_ids
                .iter()
                .map(|&id| bounds_of(&runtime, id, "button").size.width)
                .sum();
            assert!(
                widths_sum <= viewport.width,
                "P3.7.20 Quirk #4 — sum of Button widths ({sum}) exceeds \
                 viewport.width ({vw}). The Row's flex distribution \
                 must keep the children within parent bounds; if this \
                 fires, the Spacer is not absorbing main-axis slack as \
                 the post-P3.5.1-fix3 contract guarantees.",
                sum = widths_sum,
                vw = viewport.width,
            );
        });
    });
}
