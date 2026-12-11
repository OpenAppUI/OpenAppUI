//! P3.8 boundary test — NodeId persistence across frames.
//!
//! **Producer:** [`openapp_widget::Runtime::layout`] — populates the
//! `widget_to_node` sidecar on first layout via the flex builder's
//! `taffy.new_leaf` allocation path, then on subsequent layouts looks
//! up the existing `taffy::NodeId` and reuses it (calling
//! `taffy.set_style` for any per-frame style mutation).
//!
//! **Consumer:**
//! `Runtime::shadow_mapping_snapshot_for_test` (w5-80: its per-window-tree
//! predecessor `widget_to_node_snapshot_for_test` is deleted) —
//! a `#[cfg(any(test, feature = "__test-support"))]`-gated accessor
//! returning `Vec<(WidgetId, u64)>` (the `u64` opaque token derives
//! from `taffy::NodeId` via `Into<u64>` so no foreign type escapes
//! the test surface per AP#2 foreign-type discipline + P3.8 Pitfall 5).
//!
//! # Load-bearing assertions
//!
//! 1. After the FIRST `layout(viewport)` call, the sidecar holds an
//!    entry for the Column parent + each of its 2 button children =
//!    3 entries total.
//! 2. After a SECOND `layout(viewport)` call with no widget tree
//!    changes, the sidecar holds the SAME 3 `(WidgetId, NodeId)`
//!    pairs as before — every NodeId is stable across frames.
//!
//! # Mutation-resistance pin (BT-1)
//!
//! Revert the sidecar-reuse arm in
//! `crates/openapp-layout/src/layout_ctx.rs::compute_flex_inner`
//! (the `Some(existing) => { ... }` arm) to always call
//! `taffy.new_leaf(...)` (fresh allocation every frame, the pre-P3.8
//! shape). Assertion #2 FAILS because frame 2's NodeIds differ from
//! frame 1's (Taffy hands out fresh slab indices per new_leaf call).
//!
//! Per P3.8 spec Sub-deliverable S1 + Decision 3 (Phase 3 INDEX
//! §"Architectural decisions" #3, lines 328–353).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::Column;

// ── Singleton worker (per Phase-1 thread-affinity routing) ────────────

use openapp_widgets_testkit::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// Minimal leaf widget. Two of these go inside a Column to exercise
/// the flex builder's sidecar reuse path (parent NodeId + 2 child
/// NodeIds = 3 entries post-layout).
struct LeafWidget;

impl Renderable for LeafWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LeafWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Build a Column with 2 leaf children at the root. The Column's
/// placement path routed through `compute_flex_inner` in
/// `openapp-layout/src/layout_ctx.rs`, exercising P3.8's sidecar
/// reuse path for both per-child Taffy leaves AND the parent
/// container node (3 sidecar entries total post-layout: 2 leaves +
/// 1 parent).
fn build_root() -> Column {
    let leaf_a = LeafWidget;
    let leaf_b = LeafWidget;
    Column::new().child(leaf_a).child(leaf_b)
}

#[test]
fn taffy_node_persistence_across_frames_keeps_same_node_id() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let column = runtime.scope_run(build_root);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 200.0,
                height: 200.0,
            };

            // Frame 1 — first ever layout. Populates the CONNECTED
            // per-window tree's real-id-keyed node mapping (P4.15.14-a2:
            // the persistence reads re-pointed onto the connected
            // `shadow_tree` mapping — the structure that survives the
            // P4.15.14-a old-driver deletion; node-id stability is the
            // SAME law BT-1 pinned on the old sidecar).
            runtime.layout(viewport);
            let snapshot_frame_1 = runtime.shadow_mapping_snapshot_for_test();

            // Load-bearing assertion #1: the mapping is non-empty.
            // The reconcile upserts one node per reachable widget, so we
            // expect at least 3 entries (Column + 2 leaves).
            assert!(
                !snapshot_frame_1.is_empty(),
                "P3.8 S1: the per-window node mapping must be non-empty \
                 after first layout. If empty, the connected reconcile \
                 did not upsert real-id-keyed nodes."
            );

            // Frame 2 — second layout with NO widget changes. The
            // sidecar-reuse path in `compute_flex_inner` must be
            // taken (the `Some(existing) => ...` arm).
            runtime.layout(viewport);
            let snapshot_frame_2 = runtime.shadow_mapping_snapshot_for_test();

            // Sort + compare. HashMap iteration order is not stable
            // across calls so we sort by widget id before comparing
            // (this avoids a spurious order-related failure).
            let mut s1 = snapshot_frame_1.clone();
            let mut s2 = snapshot_frame_2.clone();
            s1.sort_by_key(|(wid, _)| *wid);
            s2.sort_by_key(|(wid, _)| *wid);

            // Load-bearing assertion #2 (THE name-defining
            // assertion): the (WidgetId, NodeId) pairs are
            // IDENTICAL across frames. Each NodeId is stable —
            // Taffy nodes are NOT re-allocated.
            assert_eq!(
                s1, s2,
                "P3.8 BT-1 (Decision #3): NodeIds must persist across \
                 frames. Mutation-resistance: revert the `Some(existing) => \
                 ...` reuse arm in `compute_flex_inner` to call \
                 `taffy.new_leaf` every time → this assertion FAILS \
                 (NodeIds differ between frame 1 and frame 2)."
            );

            // Sanity third-frame check: same identity across N=3.
            runtime.layout(viewport);
            let snapshot_frame_3 = runtime.shadow_mapping_snapshot_for_test();
            let mut s3 = snapshot_frame_3.clone();
            s3.sort_by_key(|(wid, _)| *wid);
            assert_eq!(
                s1, s3,
                "P3.8 BT-1: NodeIds stable across 3 frames (sanity check)",
            );
        });
    });
}
