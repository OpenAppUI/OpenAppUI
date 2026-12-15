//! P4.4 AP#15 diagnostic 3 — slotmap-drop-handler REMOVAL contract.
//!
//! # What this pins
//!
//! Per the parent card `docs/build/phase4/p4-4-accesskit-incremental-publish.md`
//! § Sub-deliverable D (diagnostic 3) and ARCH §12.6 (lines
//! 4826-4841) + INDEX D3 line 156 + P4.4 § Binding contract #7:
//! a widget removed from the arena mid-frame MUST have its
//! AccessKit `NodeId` evicted from `WindowAxState.ax_published_nodes`
//! AND the dropped `NodeId` MUST flow through the step-10
//! `TreeUpdate`'s removal-signalling shape via
//! `WindowAxState.ax_dropped_this_frame` (the canonical tracker per
//! ARCH §12.6:4806).
//!
//! ARCH §12.6 verbatim (lines 4836-4842):
//!
//! ```text
//!     // 2. Walk widgets dropped from the slotmap this frame (deletion path).
//!     //    Their entries have already been removed from ax_published_nodes by
//!     //    the slotmap drop handler; collect their removed_node_ids here.
//!     update.removed_node_ids.extend(window.ax_dropped_this_frame.drain(..));
//! ```
//!
//! P4.4 card § Binding contract #7 (verbatim, lines 112-116):
//!
//! ```text
//! `accessibility()` returns `None` ⇒ removal path. A widget whose
//! `accessibility()` previously returned `Some(_)` and now returns
//! `None` is removed from `ax_published_nodes` AND its
//! `accesskit::NodeId` is pushed into `removed_node_ids` in the
//! step-10 `TreeUpdate`. ARCH §12.6 lines 4826-4833. Diagnostic 3 is
//! the proof.
//! ```
//!
//! # accesskit-0.18 spec divergence
//!
//! ARCH §12.6's pseudo-code references `update.removed_node_ids`; the
//! workspace-pinned `accesskit = "0.18"` (per workspace `Cargo.toml:149`)
//! has NO such field — removals are signalled through parent
//! re-parenting per the accesskit-0.18 `TreeUpdate` shape. The
//! canonical tracking location for "dropped this frame" remains
//! [`openapp_widget::WindowAxState::ax_dropped_this_frame`]
//! per ARCH §12.6:4806 + P4.4 card § Sub-deliverable B field list.
//!
//! # Mechanism witness (the PRODUCER, not a fake)
//!
//! The prior shape of this test hand-built a `WindowAxState` struct
//! literal and MANUALLY did `state.ax_dropped_this_frame.push(...)`,
//! then called the CONSUMER (`publish_ax_incremental`). That exercised
//! only the consumer-side drain — deleting the production PRODUCER (the
//! slotmap-drop arm in `Runtime::remove_widget` at
//! `crates/openapp-widget/src/runtime.rs` lines 6602-6611, per
//! P4.4-fix1 Sub-deliverable C) left the test green because the test
//! faked the push itself.
//!
//! This test now drives the REAL producer through a `Runtime`:
//!
//! 1. Build a `Runtime`, insert a widget whose `accessibility()`
//!    returns `Some(_)`, set it as root.
//! 2. Seed it into `ax_dirty_set` + `publish_ax()` so it lands in
//!    `ax_published_nodes` (capture its published `accesskit::NodeId`).
//! 3. Remove it through the canonical removal path
//!    [`openapp_widget::Runtime::remove_widget`] — the slotmap-drop arm
//!    reads the widget's published `NodeId` and pushes it into
//!    `ax_dropped_this_frame` (the PRODUCER under test).
//! 4. BEFORE the next publish, assert `ax_dropped_this_frame` contains
//!    the dropped `NodeId` — **this assertion FAILS the moment the
//!    `runtime.rs:6602-6611` producer block is deleted.**
//! 5. `publish_ax()` drains `ax_dropped_this_frame` and evicts the
//!    entry from `ax_published_nodes`; assert both post-conditions.
//!
//! # Coverage taxonomy
//!
//! Cell: D3 × L8. Kind: `revert-witness`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget};

// ── Singleton main-thread worker (Runtime + remove_widget require the
//    registered thread for SignalScope + signal-runtime trampolines). ──

use openapp_test_worker::on_main;

// ── Fixture widget — opts into AccessKit publishing so the runtime's
//    publish step records an `ax_published_nodes` entry on first publish,
//    and the slotmap-drop producer has a NodeId to push on removal. ──

struct AxPublishedLeaf;

impl Renderable for AxPublishedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for AxPublishedLeaf {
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

    fn children(&self, _out: &mut Vec<openapp_geo::WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Paragraph)
                .with_name(Some("ax-published drop-on-unmount fixture".to_string())),
        )
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=revert-witness; mechanism=Runtime::remove_widget's slotmap-drop arm (runtime.rs:6602-6611) pushes the dropped widget's published accesskit::NodeId into WindowAxState.ax_dropped_this_frame; the next publish_ax drains it and evicts the entry from ax_published_nodes (ARCH §12.6:4826-4841 + P4.4-fix1 Sub-deliverable C)
#[test]
fn seam_p4_4_ax_drop_on_unmount_evicts_published_node() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (id, _h) = rt.arena_mut().insert(Box::new(AxPublishedLeaf));
            rt.set_root(id);

            // Frame 1: lay out + publish so the widget lands in
            // ax_published_nodes. Seed ax_dirty_set through the
            // documented __test-support accessor (production reaches it via
            // the dirty-propagation arms); publish_ax's lookup-or-mint
            // arm then records the widget's NodeId because
            // `accessibility()` returns Some.
            rt.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            rt.ax_state_for_test().ax_dirty_set_mut().insert(id);
            let _initial = rt.publish_ax().into_accesskit();

            // Capture the published NodeId — the producer must later push
            // exactly this id into ax_dropped_this_frame.
            let nid = rt
                .ax_state_for_test()
                .ax_published_nodes()
                .get(&id)
                .copied()
                .expect("pre-condition: widget must be in ax_published_nodes after first publish");

            // Drive the REAL removal path. ARCH §4.3:738 / runtime.rs
            // rustdoc: `remove_widget` is the canonical removal entry
            // point (NOT `arena_mut().remove(id)`, which bypasses the
            // ax_state producer, and NOT `set_root(other)`, which does
            // not dispose the old root). Its slotmap-drop arm
            // (runtime.rs:6602-6611) reads the widget's published NodeId
            // and pushes it into ax_dropped_this_frame.
            rt.remove_widget(id);
            // P4.10.15: `remove_widget` now RECORDS the removal intent
            // and defers the genuine teardown — including the
            // slotmap-drop arm's `ax_dropped_this_frame` push — to step
            // 1 of the next frame (ARCH §12.8 note 12). Drive that
            // frame-N+1 drain (the SAME `remove_widget_now` path the
            // runtime's `tick` step-1 drain runs) so the producer push
            // fires before the load-bearing assertion below. The drain
            // runs at the TOP of the frame, BEFORE the AX publish, so
            // the deferred push is visible to the next `publish_ax`.
            rt.drain_drop_queue_for_test_support();

            // ── Load-bearing PRODUCER assertion (revert-witness). ──────
            //
            // BEFORE the next publish, the dropped NodeId MUST already be
            // in ax_dropped_this_frame — emitted by the production
            // producer, not faked by this test. Delete the
            // runtime.rs:6602-6611 push (the pre-fix1 FLOOR-DROP shape:
            // capability declared, no producer) and this assertion goes
            // RED with an empty vec.
            assert!(
                rt.ax_state_for_test()
                    .ax_dropped_this_frame()
                    .contains(&nid),
                "slotmap drop PRODUCER must push the dropped widget's published \
                 NodeId into ax_dropped_this_frame (Runtime::remove_widget, \
                 runtime.rs:6602-6611) — got ax_dropped_this_frame = {:?}, \
                 expected to contain {:?}. Deleting that producer block (the \
                 pre-fix1 FLOOR-DROP shape) flips this RED.",
                rt.ax_state_for_test().ax_dropped_this_frame(),
                nid
            );

            // ── Step-10 publish drains + evicts (CONSUMER side). ───────
            let _update = rt.publish_ax().into_accesskit();

            // Post-condition #1 — ax_published_nodes no longer maps the
            // dropped NodeId (slotmap-drop-handler eviction per ARCH
            // §12.6:4826-4841).
            assert!(
                !rt.ax_state_for_test()
                    .ax_published_nodes()
                    .values()
                    .any(|v| *v == nid),
                "post-publish: ax_published_nodes must NOT retain the dropped \
                 NodeId (slotmap drop-handler eviction arm, ARCH §12.6:4826-4841)"
            );

            // Post-condition #2 — ax_dropped_this_frame drained to zero
            // (step-10 consumes it into the outgoing TreeUpdate's removal-
            // signalling shape, ARCH §12.6:4838-4841).
            assert_eq!(
                rt.ax_state_for_test().ax_dropped_this_frame().len(),
                0,
                "post-publish: ax_dropped_this_frame must be drained to 0 \
                 (step-10 consumes it; ARCH §12.6:4838-4841)"
            );
        });
    });
}
