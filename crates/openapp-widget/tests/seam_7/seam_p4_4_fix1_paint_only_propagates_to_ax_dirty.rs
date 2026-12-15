//! P4.4-fix1 Sub-deliverable D — **PaintOnly signal write on an
//! AccessKit-published widget MUST insert the widget into the per-
//! window `ax_dirty_set`.**
//!
//! # What this pins
//!
//! Pre-P4.4-fix1: the PaintOnly arm of
//! [`openapp_widget::Runtime::apply_pending_signal_dirty`] flipped
//! ONLY `paint_dirty` on the widget. The LayoutAffecting arm ALSO
//! inserted into `ax_state.ax_dirty_set` (so layout-affecting writes
//! re-publish the widget's AccessibilityNode). The PaintOnly arm did
//! NOT — counter's `count` increment is a derived signal that may
//! flow through PaintOnly (depending on whether the consuming Text
//! widget's `layout()` body reads the signal at all); without the
//! Sub-deliverable D extension, PaintOnly-only signal writes on
//! AccessKit-published widgets are STRUCTURALLY shielded from
//! AccessKit republish.
//!
//! Per Sub-deliverable D (Path A, BINDING per the P4.4-fix1 card),
//! the PaintOnly arm now ALSO inserts AccessKit-published widgets
//! into `ax_state.ax_dirty_set`. The gate is `has_published_ax(widget_id)`
//! so widgets that opt out of AccessKit publishing (the default) pay
//! no per-frame cost beyond the HashMap lookup.
//!
//! # Mechanism witness
//!
//! Build a Runtime + a PaintOnly-reader widget that opts into
//! AccessKit publishing via `Widget::accessibility() → Some(...)`.
//! Drive an initial publish so the widget's `ax_published_nodes`
//! entry is established (`has_published_ax` returns `true`). Write
//! the PaintOnly signal. After `flush_signals`, assert
//! `ax_state.ax_dirty_set` contains the widget id. Subsequent
//! `publish_ax` emits the widget's node.
//!
//! # AP#18 mutation-resistance pin
//!
//! Revert the
//! `if applied && self.has_published_ax(widget_id) { self.ax_state.borrow_mut().ax_dirty_set.insert(widget_id); }`
//! arm in [`Runtime::apply_pending_signal_dirty`]'s PaintOnly branch
//! → this test goes RED with diagnostic
//! `"PaintOnly write on AX-published widget must mark ax_dirty_set: \
//!  expected widget in ax_dirty_set after flush_signals, got empty set"`
//! → restore the arm → GREEN. Recorded in the P4.4-fix1 impl doc §
//! "AP#18 load-bearing audit (Sub-deliverable D)".

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_test_worker::on_main;

// ── Fixture widget — paints-only-subscribes + AccessKit-publishes ─────
//
// The widget's `paint()` body reads `color` (the act registers a
// PaintOnly edge). The widget's `layout()` body does NOT read `color`
// (no LayoutAffecting edge). The widget's `Widget::accessibility()`
// override returns `Some(_)` so the per-window publish-step records
// an `ax_published_nodes` entry on the first publish.

struct PaintOnlyAxPublishedReader {
    color: Signal<u32>,
}

impl Renderable for PaintOnlyAxPublishedReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // PaintOnly subscription registered here.
        let _ = self.color.get();
    }
}

impl Widget for PaintOnlyAxPublishedReader {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Paragraph)
                .with_name(Some("PaintOnly AT-published reader".to_string())),
        )
    }
}

// SEAM-TEST-TAXONOMY: cell=P4.4-fix1 × L4; kind=ship-gate; mechanism=PaintOnly signal change on an AX-published widget inserts into ax_dirty_set; subsequent publish_ax emits a TreeUpdate containing the changed widget's node (P4.4-fix1 Sub-deliverable D — Path A).
#[test]
fn p4_4_fix1_paint_only_text_change_marks_ax_dirty() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(0xff_00_00_ffu32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let widget = PaintOnlyAxPublishedReader {
                color: color.clone(),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            // ── Frame 1: layout + paint + publish_ax. ───────────────
            //
            // This first frame:
            //  - Lays out the widget so the arena has a bounds entry.
            //  - Paints the widget so the PaintOnly edge to `color`
            //    is registered in the widget-side subscription index.
            //  - Calls `publish_ax` to mark the widget's
            //    `ax_published_nodes` entry (so `has_published_ax`
            //    returns `true` on subsequent frames).
            //
            // The LayoutAffecting arm marks the widget as accessibility-
            // dirty on the FIRST frame (every newly-inserted widget
            // takes the LayoutAffecting path through the initial
            // mark-layout). After publish, the widget has an entry in
            // ax_published_nodes.
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
            // Seed the widget directly into ax_dirty_set + invoke
            // publish_ax. The publish-step body's lookup-or-mint arm
            // populates ax_published_nodes for the widget (because
            // `accessibility()` returns Some). The test mutates
            // ax_dirty_set through the __test-support accessor
            // (`ax_state_for_test`) which is the documented escape
            // hatch — production code reaches ax_dirty_set through
            // the dirty-propagation arms (mark_paint_dirty +
            // apply_pending_signal_dirty + focus-transition).
            runtime.ax_state_for_test().ax_dirty_set_mut().insert(id);
            let _initial = runtime.publish_ax().into_accesskit();

            // Verify pre-condition: the widget has been published.
            assert!(
                runtime
                    .ax_state_for_test()
                    .ax_published_nodes()
                    .contains_key(&id),
                "pre-condition: ax_published_nodes must contain widget after \
                 first publish_ax — test seed shape, not the contract assertion"
            );
            // ax_dirty_set should be empty post-publish.
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().is_empty(),
                "pre-condition: ax_dirty_set must be empty post-publish (drained)"
            );

            // ── Frame 2: PaintOnly signal write + flush_signals. ────
            //
            // Now write the PaintOnly signal. The widget's paint-side
            // edge is the ONLY edge to `color`; the strongest-tag merge
            // yields `FieldTag::PaintOnly`.
            color.set(0x00_ff_00_ffu32);

            // Drain the pending dirty queue into the runtime's
            // ax_state. The Sub-deliverable D extension fires here:
            // PaintOnly + has_published_ax(widget_id) → insert into
            // ax_dirty_set.
            let _ = runtime.flush_signals();

            // ── Load-bearing assertion (Sub-deliverable D). ─────────
            //
            // The widget MUST be in ax_dirty_set after the PaintOnly
            // write. AP#18 revert: revert the
            // `if applied && self.has_published_ax(widget_id) {...}`
            // arm in apply_pending_signal_dirty's PaintOnly branch
            // → this assertion FAILS with `ax_dirty_set` empty.
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().contains(&id),
                "P4.4-fix1 Sub-deliverable D: PaintOnly write on AX-published \
                 widget must mark ax_dirty_set; got ax_dirty_set = {:?}. \
                 Mechanism witness: revert the PaintOnly→ax_dirty propagation \
                 arm in Runtime::apply_pending_signal_dirty and this assertion \
                 FAILS at the empty-set output.",
                runtime.ax_state_for_test().ax_dirty_set()
            );

            // ── Downstream witness — publish_ax emits the node. ─────
            //
            // The whole point of marking ax_dirty_set is that the next
            // publish_ax emits the widget's TreeUpdate. Pin this end-
            // to-end: the published TreeUpdate must contain a node
            // for `id`.
            let update = runtime.publish_ax().into_accesskit();
            assert!(
                !update.nodes.is_empty(),
                "P4.4-fix1 Sub-deliverable D end-to-end: publish_ax after a \
                 PaintOnly write on an AX-published widget must emit a TreeUpdate \
                 with the widget's node; got empty nodes Vec. The node-emission \
                 path runs through ax_dirty_set → publish_ax_incremental_with_lookup \
                 → arena.get(id).and_then(|w| w.accessibility()) → Some(node) → \
                 TreeUpdate.nodes.push(...)."
            );
            // The first published node should correspond to this widget
            // (the only widget with an accessibility() Some return).
            let published_node_id = runtime
                .ax_state_for_test()
                .ax_published_nodes()
                .get(&id)
                .copied()
                .expect("widget must be in ax_published_nodes");
            assert!(
                update
                    .nodes
                    .iter()
                    .any(|(node_id, _node)| *node_id == published_node_id),
                "P4.4-fix1 Sub-deliverable D: published TreeUpdate must include the \
                 widget's NodeId; got nodes = {:?}, expected NodeId = {:?}",
                update.nodes.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                published_node_id
            );
        });
    });
}
