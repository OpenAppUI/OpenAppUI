//! P3.7.20 Quirk #2 — Row/Column post-registration `c.constrain(c.max)`
//! cross-axis defect catalog entry.
//!
//! # Status
//!
//! **OPEN at landing** as a documented quirk (per the verifier's
//! `examples/todo` PNG-dump drift recorded in `docs/compaction_temp.md`
//! §10 as `#ColumnLayout-1`). Wave G4 (P3.7.27 todo final polish)
//! carries the production closure scope. Until G4 lands, this test is
//! the layout-engine-level minimal repro pinning the design intent at
//! the catalog boundary.
//!
//! # Defect surface
//!
//! Post-registration (children migrated from `self.children` to
//! `self.child_ids`), `Row::layout` and `Column::layout` return
//! `c.constrain(c.max)` as their OWN intrinsic size — see
//! `crates/openapp-widgets/src/row.rs:167-170` +
//! `crates/openapp-widgets/src/column.rs:198-201`. This is correct for
//! the root-flex-container case (the Runtime calls
//! `widget.layout(viewport_constraints)` and the row/column SHOULD
//! fill the viewport), but it can produce surprises when the row/column
//! is nested inside another flex container's pre-measure cascade.
//!
//! # Maker-honesty finding
//!
//! At the layout-engine-level minimal repro (this test), the defect
//! does NOT manifest through the Runtime's bounds sidecar because the
//! SA32 contract has the OUTER parent's `__lay_out_children` override
//! allocate per-child rects (see `crates/openapp-widget/src/runtime.rs:
//! 5263-5460` for `layout_subtree_children`). The runtime stores the
//! outer-allocated rect, not the inner Column's own `Renderable::layout`
//! return value. The user-observable `examples/todo` drift therefore
//! comes from a DEEPER cascade pattern than a single nesting level.
//!
//! See `docs/build/impl/p3-7-20-taffy-quirk-catalog.md` §"Quirk #2" for
//! the full root-cause analysis, the 3 candidate fix paths Wave G4
//! evaluates, and the recommended fix path.
//!
//! # What this test pins
//!
//! The CORE design intent: a vertical `Column { Button, Spacer, Button }`
//! at the root MUST distribute slack via the Spacer's `flex_grow: 1.0`
//! emission, NOT crush the intrinsic-sized buttons on the main axis
//! (height). This is the cross-axis (vertical) mirror of the
//! horizontal-flex Quirk #1 contract. If a future regression on the
//! arena `__lay_out_children` path mirrored the pre-fix3 horizontal
//! defect for the vertical axis, this test would panic.
//!
//! Additionally, the test pins that the Spacer absorbs >= half the
//! available slack at a generous viewport — the witness for the
//! flex-grow seam being live on the vertical axis.
//!
//! # Catalog cross-reference
//!
//! `docs/build/impl/p3-7-20-taffy-quirk-catalog.md` §"Quirk #2"
//! enumerates the documented composition shapes that surface the
//! `#ColumnLayout-1` drift (per the impl doc's "3 candidate
//! manifestation shapes"). Wave G4 closure includes a flip-RED minimal
//! repro pinning those shapes at the consumer scope.
//!
//! # Revert-to-RED witness (AP#18)
//!
//! Revert `Spacer::layout` (`crates/openapp-widgets/src/spacer.rs:107`)
//! to `c.constrain(c.max)` (the pre-fix3 horizontal defect's vertical-
//! axis equivalent) → this test panics on the
//! `Bot.y > Top.bottom + spacer_extent` assertion.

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

const SLACK_EPS: f32 = 1.0;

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
                "P3.7.20 Quirk #2 — widget `{label}` (id {raw}) missing \
                 from WidgetBounds sidecar after Runtime::layout.",
                raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=diagnostic; mechanism=Vertical Column with Spacer absorbs slack at root composition without crushing intrinsic-sized Button siblings — the cross-axis mirror of Quirk #1 horizontal-flex contract; the catalog impl doc documents the post-registration c.constrain(c.max) defect Wave G4 P3.7.27 closes; per Phase 3.7 D1 kind stays diagnostic until G4 lands the production fix and the catalog Quirk #2 status flips from OPEN to CLOSED atomically per closure-sharing protocol §5
#[test]
fn quirk_2_column_with_spacer_distributes_vertical_slack_without_crushing_intrinsics() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Vertical Column at the root with intrinsic-sized buttons
            // + a Spacer in the middle. Viewport height is generous
            // enough to allow the Spacer to absorb non-trivial slack.
            //
            // Post-fix3 contract: the Runtime calls
            // `Column::__lay_out_children` which routes through
            // `lay_out_flex_with_rects_runtime` (the proper flex-aware
            // path), so the Spacer's flex_grow:1.0 emission absorbs
            // slack and the two buttons settle at their intrinsic
            // heights. The Column's OWN `Renderable::layout` return
            // value of `c.max` is fine here because the Column is the
            // root — its parent (the runtime) gives it the viewport as
            // its constraint set and the Column appropriately fills.
            //
            // This is the cross-axis (vertical) mirror of Quirk #1's
            // horizontal contract. The catalog impl doc §"Quirk #2"
            // documents the nested-composition cascade where the
            // post-registration `c.constrain(c.max)` return interacts
            // with deeper parent flex pre-measure in ways that produce
            // the verifier-observed `#ColumnLayout-1` drift in
            // `examples/todo`.

            let viewport = Size {
                width: 200.0,
                height: 200.0,
            };

            let mut runtime = make_runtime(0x7720_0002);
            let col = runtime.scope_run(|| {
                column()
                    .gap(0.0)
                    .child(button("Top"))
                    .child(spacer())
                    .child(button("Bot"))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let button_ids = find_buttons_in_order(&runtime.arena(), root_id);
            assert_eq!(
                button_ids.len(),
                2,
                "P3.7.20 Quirk #2 — expected 2 Button children, found {}.",
                button_ids.len(),
            );

            let top_rect = bounds_of(&runtime, button_ids[0], "Top");
            let bot_rect = bounds_of(&runtime, button_ids[1], "Bot");

            // Each button must be ≥ a non-trivial intrinsic height
            // (post-fix3 contract — proper flex-with-spacer routing
            // on the main axis = height for Column).
            const MIN_BUTTON_HEIGHT: f32 = 16.0;

            assert!(
                top_rect.size.height >= MIN_BUTTON_HEIGHT - SLACK_EPS,
                "P3.7.20 Quirk #2 — Top button height {h} < \
                 MIN_BUTTON_HEIGHT ({m}). Vertical Column + Spacer + \
                 intrinsic-sized button siblings must NOT crush \
                 intrinsics on the main axis (height). If this fires, \
                 a regression on the arena __lay_out_children path \
                 has mirrored the pre-fix3 horizontal defect for the \
                 vertical axis — Wave G4 closure target. See \
                 column.rs:285-330 (`__lay_out_children` post-\
                 registration path) + flex_helper.rs:301-318 \
                 (`flex_grow:1.0` emission for Spacer leaves).",
                h = top_rect.size.height,
                m = MIN_BUTTON_HEIGHT,
            );
            assert!(
                bot_rect.size.height >= MIN_BUTTON_HEIGHT - SLACK_EPS,
                "P3.7.20 Quirk #2 — Bot button height {h} < \
                 MIN_BUTTON_HEIGHT ({m}).",
                h = bot_rect.size.height,
                m = MIN_BUTTON_HEIGHT,
            );

            // Spacer must push Bot below Top by more than the buttons'
            // combined heights — i.e., the Spacer has absorbed
            // non-trivial vertical slack.
            let top_bottom_edge = top_rect.origin.y + top_rect.size.height;
            assert!(
                bot_rect.origin.y > top_bottom_edge + SLACK_EPS,
                "P3.7.20 Quirk #2 — Bot button must be positioned \
                 below Top with non-degenerate Spacer slack absorbed \
                 between them. Top.bottom = {top_bot}; Bot.y = {bot_y}.",
                top_bot = top_bottom_edge,
                bot_y = bot_rect.origin.y,
            );

            // Specifically: Spacer must absorb at least half the
            // viewport minus the two button heights — i.e., the spacer
            // is doing real work. If the Column's flex-grow seam
            // misfired the Bot would be glued near Top.
            let spacer_extent = bot_rect.origin.y - top_bottom_edge;
            let expected_min_spacer =
                (viewport.height - top_rect.size.height - bot_rect.size.height) * 0.5;
            assert!(
                spacer_extent >= expected_min_spacer - SLACK_EPS,
                "P3.7.20 Quirk #2 — Spacer absorbed extent {s} is less \
                 than half the available slack ({e}). \
                 viewport.height={vh}, top.h={th}, bot.h={bh}. The \
                 root Column must distribute slack via the Spacer's \
                 flex_grow:1.0 emission on the vertical axis.",
                s = spacer_extent,
                e = expected_min_spacer,
                vh = viewport.height,
                th = top_rect.size.height,
                bh = bot_rect.size.height,
            );
        });
    });
}
