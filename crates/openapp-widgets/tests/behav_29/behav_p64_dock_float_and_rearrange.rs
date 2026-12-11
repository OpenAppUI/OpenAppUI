//! Phase 6.4 (p64-03) — BEHAVIORAL acceptance witness for the `DockArea`
//! float + drag-rearrange interaction, driven through the CONNECTED PRODUCTION
//! drag-dispatch + re-solve path.
//!
//! # The gap this witness drives (the band-aid-immune OBSERVABLE)
//!
//! p64-01 landed the `DockArea` core (the `DockLayout` tree + the recursive
//! N-region carve in `structural_placement` reading `self.layout.get()`); p64-02
//! added the tabify slot. THIS card (p64-03) wires the INTERACTION half: each
//! `DockPanel` is a `DragSource<DockPanelId>` + a region `DropTarget<DockPanelId>`
//! whose `on_drop` EDITS the shared `Signal<DockLayout>`, and the host re-reads
//! the mutated tree on re-solve so the dragged panel's **resolved arena rect
//! MOVES**. The observable is the REAL resolved rect read from
//! `Runtime::bounds_for_test_support()` — NOT a `dispatch_drag_event`
//! return-value / `drag::drop` trace proxy.
//!
//!   * `drag_into_region_moves_resolved_rect` — a panel dropped onto a DIFFERENT
//!     panel's region; its `bounds_for_test_support()` rect MOVES into the drop
//!     region (it now resides past the viewport midline, in the right half). A
//!     no-op `on_drop` leaves the rect identical ⇒ RED.
//!   * `tear_to_float_moves_panel_into_overlay` — a panel dropped onto its OWN
//!     interior (the tear/float zone) leaves the docked grid; its resolved rect
//!     becomes the in-window FLOAT rect, materially changed from the docked
//!     left-strip. A no-op tear `on_drop` leaves it docked ⇒ RED.
//!
//! This drives the exact production chain `set_root` → `layout` →
//! `dispatch_drag_event::<DockPanelId>(Start/Over/Drop)` → `flush_signals` →
//! re-`layout` → read bounds (the `tests/damage_idle_skip_tree_reorder_paints.rs`
//! drag-driven-mutation shape applied to the dock surface).
//!
//! # Why SELF-MANAGING (the P0 trap)
//!
//! `DockArea` reads its `Signal<DockLayout>` IN-PLACE in its own
//! `structural_placement` (the `Splitter`/`DisclosureGroup` idiom), NEVER a
//! `dynamic()`/`show` reactive subtree-swap node (DEAD on the real prod mount;
//! MEMORY react-gap P0). This witness mounts a REAL `Runtime` and reads the
//! connected arena, so it cannot false-green a prod-dead path. The drop's
//! `Signal<DockLayout>` write is applied by `flush_signals()`; the next
//! `runtime.layout(VIEWPORT)` re-reads the mutated tree.
//!
//! # AP#18 revert-replay (falsifiable)
//!
//! Reverting the region `on_drop` body's `move_panel` edit (make `on_drop` a
//! no-op) re-REDs `drag_into_region_moves_resolved_rect` (`after == before`).
//! Reverting the float-zone `on_drop`'s `float_panel` re-home re-REDs
//! `tear_to_float_moves_panel_into_overlay` (`floated_rect == docked_rect`).
//! GREEN ⇔ the region/float `on_drop` edits the `Signal<DockLayout>` AND the
//! core re-reads it on re-solve so the rect moves. DO NOT delete or `#[ignore]`
//! this witness; do not weaken the assertions.
//! Registry: docs/build/phase6.4-ProAppStructural/INDEX.md (card p64-03).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::drag::DragEvent;
use openapp_widget::Runtime;
use openapp_widgets::{dock_area, dock_panel, DockArea, DockAxis, DockLayout, DockNode};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Two stable panel ids — the `DockLayout::Leaf` keys.
const PANEL_L: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
const PANEL_R: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");

/// Read a `DockPanel`'s resolved arena rect from the production
/// `bounds_for_test_support` sidecar (the band-aid-immune observable), resolving
/// the panel's `WidgetId` via `DockArea::panel_node_id_for_test_support` (this
/// card's accessor).
fn panel_rect(
    runtime: &Runtime,
    dock_id: WidgetId,
    panel: openapp_widgets::DockPanelId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let node = DockArea::panel_node_id_for_test_support(runtime, dock_id, panel)
        .expect("DockArea must record a WidgetId for each placed DockPanel");
    runtime
        .bounds_for_test_support()
        .get(node)
        .expect("placed DockPanel must have a resolved arena rect")
}

/// HEADLINE — dropping the LEFT panel onto the RIGHT panel's region MOVES the
/// LEFT panel's resolved arena rect into the right half (the drag-rearrange
/// `on_drop` edited the `Signal<DockLayout>` + the host re-read it).
#[test]
fn drag_into_region_moves_resolved_rect() {
    on_main(|| {
        // A horizontal split: Leaf(L) | Leaf(R). L occupies the left half, R the
        // right half.
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
            DockNode::new(DockLayout::leaf(PANEL_R), 1.0),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6401_D0C4).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(PANEL_L, test_box(50.0, 50.0)))
                .panel(dock_panel(PANEL_R, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        // L starts in the LEFT half.
        let before = panel_rect(&runtime, dock_id, PANEL_L);
        assert!(
            before.origin.x < VIEWPORT.width * 0.5,
            "premise: LEFT panel starts in the left half, got origin.x={}",
            before.origin.x
        );

        // Cursor over the RIGHT region — the drop target the LEFT panel is being
        // dragged into. (Right half of the viewport.)
        let right_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.75, VIEWPORT.height * 0.5);
        let header_source = runtime
            .root()
            .expect("the mounted root is the live drag source");

        // The production drag lifecycle: Start (snapshot LEFT's id), Over
        // (hit-test the RIGHT region), Drop (fire the RIGHT region's on_drop →
        // move_panel(LEFT, RIGHT) editing Signal<DockLayout>).
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: header_source,
            payload: PANEL_L,
            cursor: right_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Over {
            cursor: right_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: right_cursor,
        });

        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = panel_rect(&runtime, dock_id, PANEL_L);

        // THE WITNESS (band-aid-immune): the dragged panel's resolved arena rect
        // MOVED. A no-op on_drop (AP#18 revert) leaves `after == before` ⇒ RED.
        let moved = (after.origin.x - before.origin.x).abs() > 1.0
            || (after.origin.y - before.origin.y).abs() > 1.0
            || (after.size.width - before.size.width).abs() > 1.0
            || (after.size.height - before.size.height).abs() > 1.0;
        assert!(
            moved,
            "p64-03 dock: dropping LEFT onto the RIGHT region must MOVE its \
             resolved arena rect, but it was unchanged ({before:?} → {after:?}). \
             The drop did not mutate the layout, or the host did not re-read the \
             Signal<DockLayout> on re-solve."
        );
        // Direction sanity: the moved panel now lives in the right half.
        assert!(
            after.origin.x >= VIEWPORT.width * 0.5 - 1.0,
            "p64-03 dock: the moved LEFT panel must reside in the RIGHT region \
             (origin.x past the midline {}), got origin.x={}",
            VIEWPORT.width * 0.5,
            after.origin.x
        );
    });
}

/// HEADLINE — dropping the LEFT panel onto its OWN interior (the tear/float zone)
/// tears it out into the in-window floating-overlay layer; its resolved rect
/// becomes the FLOAT rect, materially changed from the docked left-strip.
#[test]
fn tear_to_float_moves_panel_into_overlay() {
    on_main(|| {
        // A single leaf — L fills the whole viewport (its docked region IS the
        // full box; the panel's interior IS the tear/float zone in v0.1).
        let tree = DockLayout::leaf(PANEL_L);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6401_F10A).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(PANEL_L, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        // Premise: the panel starts DOCKED, filling the whole box.
        let docked_rect = panel_rect(&runtime, dock_id, PANEL_L);
        assert!(
            (docked_rect.size.width - VIEWPORT.width).abs() <= 2.0
                && (docked_rect.size.height - VIEWPORT.height).abs() <= 2.0,
            "premise: the sole panel fills the box before the tear, got {docked_rect:?}"
        );

        // Drop on the tear/float zone — over the panel's own interior. The
        // panel-onto-itself gesture is the tear: float_panel re-homes L into the
        // overlay layer.
        let tear_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.5, VIEWPORT.height * 0.4);
        let header_source = runtime
            .root()
            .expect("the mounted root is the live drag source");
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: header_source,
            payload: PANEL_L,
            cursor: tear_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: tear_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // THE WITNESS (band-aid-immune): the panel left the docked region and
        // now resides in the floating-overlay layer — its resolved arena rect is
        // the FLOAT rect, materially changed from the docked full-box placement.
        // A no-op tear on_drop leaves it docked ⇒ unchanged ⇒ RED.
        let floated_rect = panel_rect(&runtime, dock_id, PANEL_L);
        let rehomed = (floated_rect.origin.x - docked_rect.origin.x).abs() > 1.0
            || (floated_rect.origin.y - docked_rect.origin.y).abs() > 1.0
            || (floated_rect.size.width - docked_rect.size.width).abs() > 1.0
            || (floated_rect.size.height - docked_rect.size.height).abs() > 1.0;
        assert!(
            rehomed,
            "p64-03 dock: the torn-out panel's resolved arena rect must become \
             the FLOAT rect (it left the docked region for the overlay layer), \
             but it was unchanged ({docked_rect:?} → {floated_rect:?})."
        );
        // The float rect must be a strictly smaller overlay region (not the full
        // box) — proving it is the floating-overlay placement, not a re-dock.
        assert!(
            floated_rect.size.width < VIEWPORT.width - 1.0
                && floated_rect.size.height < VIEWPORT.height - 1.0,
            "p64-03 dock: the floated panel must occupy a sub-region overlay rect \
             (smaller than the full box), got {floated_rect:?}"
        );
    });
}

/// AP#18 anchor + anti-cheat — a VERTICAL split's drag-rearrange MOVES on the
/// other axis too (a maker who hard-codes the horizontal carve still moves the
/// rect, but this pins that the move is real on both axes / the carve re-reads
/// the mutated tree). Dropping TOP onto BOTTOM's region moves TOP's rect into
/// the bottom half.
#[test]
fn drag_rearrange_reads_mutated_tree_on_vertical_split() {
    on_main(|| {
        let tree = DockLayout::Split {
            axis: DockAxis::Vertical,
            children: vec![
                DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
                DockNode::new(DockLayout::leaf(PANEL_R), 1.0),
            ],
        };
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6401_7E57).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(PANEL_L, test_box(50.0, 50.0)))
                .panel(dock_panel(PANEL_R, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        // TOP starts in the top half.
        let before = panel_rect(&runtime, dock_id, PANEL_L);
        assert!(
            before.origin.y < VIEWPORT.height * 0.5,
            "premise: TOP panel starts in the top half, got origin.y={}",
            before.origin.y
        );

        // Drop TOP onto the BOTTOM region.
        let bottom_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.5, VIEWPORT.height * 0.75);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: runtime
                .root()
                .expect("the mounted root is the live drag source"),
            payload: PANEL_L,
            cursor: bottom_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: bottom_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = panel_rect(&runtime, dock_id, PANEL_L);
        let moved = (after.origin.x - before.origin.x).abs() > 1.0
            || (after.origin.y - before.origin.y).abs() > 1.0
            || (after.size.width - before.size.width).abs() > 1.0
            || (after.size.height - before.size.height).abs() > 1.0;
        assert!(
            moved,
            "p64-03 dock: dropping TOP onto the BOTTOM region must MOVE its rect \
             (the host re-read the mutated tree), but it was unchanged \
             ({before:?} → {after:?})."
        );
    });
}
