//! PROVE bug #05 [P2] — a11y tree keeps a GHOST CHILD after a child
//! unmounts (the parent is never re-published).
//!
//! # The defect (origin/main b2227b214)
//!
//! `Runtime::remove_widget_now` (`crates/openapp-widget/src/runtime.rs`
//! ~11758) evicts the dropped child's `accesskit::NodeId` from
//! `WindowAxState.ax_published_nodes` (via the `ax_dropped_this_frame`
//! producer + the publish-time drain) but it NEVER inserts the child's
//! *parent* into `WindowAxState.ax_dirty_set`. accesskit has no
//! `removed_node_ids` channel in this workspace (accesskit 0.24 — see
//! `accessibility_publish.rs` module rustdoc): removal of a node is
//! signalled ONLY by the parent re-publishing its `children` list
//! WITHOUT the dead child. The parent's published node's children list
//! is rebuilt from the LIVE arena inside
//! `publish_ax_incremental_with_lookup` (`accessibility_publish.rs:564`)
//! — but ONLY for widgets that are in `ax_dirty_set`. Since removal
//! never dirties the parent, a publish following the removal does NOT
//! re-emit the parent, so the AccessKit consumer keeps the stale parent
//! node that still lists the now-dead child: a GHOST.
//!
//! # Realistic trigger (a genuine app path, not a private-internal poke)
//!
//! A publishing parent `P` (a group/row — `accessibility() == Some`)
//! with one publishing child `C` (a Button — `accessibility() == Some`).
//! A dynamic / `for_each` row-drop removes `C`: the new render produces a
//! parent whose `children()` no longer lists `C`, and the framework
//! queues `C` for teardown via the canonical `Runtime::remove_widget`
//! deferral path (drained at the top of the next frame). We drive that
//! EXACT path (`remove_widget` + the genuine frame-N+1
//! `drain_drop_queue_for_test_support`, the same `remove_widget_now`
//! drain `tick` runs), then publish.
//!
//! # What this asserts (Style-A RED witness — asserts the CORRECT
//!   post-fix behavior)
//!
//! After the post-removal publish, the parent `P` MUST be re-emitted in
//! the `TreeUpdate.nodes` with a children list that NO LONGER contains
//! `C`'s `NodeId` (the only way accesskit 0.24 can signal `C`'s removal
//! to the consumer). On buggy origin/main the removal never dirties `P`,
//! so `P` is ABSENT from `update.nodes` entirely — the assertion that
//! `P` is present (re-published) FAILS, proving the ghost persists.
//!
//! # Why this is NOT a tautology
//!
//! The first publish is asserted to genuinely list `C` under `P`
//! (precondition — proves the parent really did parent the child, so
//! there is a real ghost to leave behind). The test never seeds `P`
//! into `ax_dirty_set` for the post-removal publish — the ONLY way `P`
//! can re-appear is if the PRODUCTION removal path dirties it. So the
//! assertion fails iff the production producer is missing exactly the
//! "dirty the parent on child unmount" step that bug #05 names. A
//! band-aid that dirties `P` but still lists `C` would also fail the
//! second clause (children must not contain `C`).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget};

// ── Singleton main-thread worker (Runtime + remove_widget require the
//    registered thread for SignalScope + signal-runtime trampolines).
//    Copied verbatim from seam_p4_4_ax_drop_on_unmount.rs. ──

use openapp_test_worker::on_main;

// ── Fixtures ────────────────────────────────────────────────────────

/// A publishing **parent** group/row. Its `children()` returns the
/// CURRENT live child list held behind a shared `Rc<RefCell<..>>` —
/// mirroring a real dynamic/for_each container whose re-render drops a
/// row from its children. The test holds a clone of the same cell and
/// flips it to model the new render's shape (the parent without the
/// dropped row). `accessibility()` returns `Some` (a Group), so it is a
/// real node in the AX tree and parents its children's NodeIds at publish.
struct PublishingGroup {
    children: Rc<RefCell<Vec<WidgetId>>>,
}

impl Renderable for PublishingGroup {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PublishingGroup {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PublishingGroup"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(
                // `Generic` is the layout-only-container role (there is no
                // `Group` variant in AxRole); a real row/group publishes a
                // Generic node that parents its rows.
                AxRole::Generic,
            )
            .with_name(Some("row group".to_string())),
        )
    }
}

/// A publishing **child** button (the row that gets dropped).
struct PublishingButton;

impl Renderable for PublishingButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PublishingButton {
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

    fn type_name(&self) -> &'static str {
        "PublishingButton"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("row button".to_string())))
    }
}

#[test]
fn parent_drops_ghost_child_from_ax_tree_after_unmount() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Build the realistic publishing parent P with one publishing
            // child C. P.children() = [C]. The test keeps a clone of the
            // parent's child-list cell so it can model the for_each
            // re-render that drops the row (clear the cell), exactly as a
            // real container's rebuild would.
            let (child_id, _ch) = rt.arena_mut().insert(Box::new(PublishingButton));
            let parent_children: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(vec![child_id]));
            let (parent_id, _ph) = rt.arena_mut().insert(Box::new(PublishingGroup {
                children: Rc::clone(&parent_children),
            }));
            rt.set_root(parent_id);

            // Deterministic NodeIds (node_id_for(id) == NodeId(id.raw())).
            let parent_nid = accesskit::NodeId(parent_id.raw().get());
            let child_nid = accesskit::NodeId(child_id.raw().get());

            // ── Frame 1: lay out + publish so BOTH P and C land in
            //    ax_published_nodes and P's published node lists C as a
            //    child. We seed both into ax_dirty_set (production reaches
            //    this via step-4 dirty propagation on first mount). ──
            rt.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            {
                let mut st = rt.ax_state_for_test();
                st.ax_dirty_set_mut().insert(parent_id);
                st.ax_dirty_set_mut().insert(child_id);
            }
            let first = rt.publish_ax().into_accesskit();

            // PRECONDITION (not a tautology): the first publish genuinely
            // emits P's node AND lists C under it. If this fails the test
            // is mis-built; it is NOT the bug-#05 assertion.
            let first_parent = first
                .nodes
                .iter()
                .find(|(nid, _)| *nid == parent_nid)
                .map(|(_, node)| node)
                .expect("precondition: first publish must emit the parent node P");
            assert!(
                first_parent.children().contains(&child_nid),
                "precondition: first publish must list child C ({child_nid:?}) under \
                 parent P's children = {:?} (there must be a real child to ghost)",
                first_parent.children()
            );
            // And the child must be published.
            assert!(
                rt.ax_state_for_test()
                    .ax_published_nodes()
                    .contains_key(&child_id),
                "precondition: child C must be in ax_published_nodes after first publish"
            );

            // ── Dynamic / for_each row-drop: the re-render produces a
            //    parent WITHOUT C, and the framework queues C for the
            //    canonical deferred teardown. We drive the GENUINE app
            //    path — NOT arena_mut().remove (which bypasses the
            //    ax_state producer) and NOT a direct private-internal
            //    poke. ──
            //
            // 1) New render: P's live child list loses C (the parent now
            //    parents zero rows). The widget reads this SAME cell from
            //    its `children()`, so the next publish's `children_of(P)`
            //    sees the post-render shape.
            parent_children.borrow_mut().clear();

            // 2) Canonical removal of C (deferred-drop seam). This is the
            //    path runtime.rs rustdoc blesses as THE removal entry
            //    point; remove_widget_now (the producer at ~11758) runs in
            //    the frame-N+1 drain below.
            rt.remove_widget(child_id);
            rt.drain_drop_queue_for_test_support();

            // Sanity: C is gone from the arena and from ax_published_nodes
            // (the dropped-node producer + publish drain evicted it — that
            // half of the contract IS implemented). The ghost lives in the
            // PARENT, which was never re-published.
            assert!(
                rt.arena_mut().get(child_id).is_none(),
                "C must be torn down from the arena by the removal drain"
            );

            // ── Post-removal publish. We DO NOT seed ax_dirty_set here:
            //    the ONLY way P can re-appear (and thus drop C from its
            //    children) is if the PRODUCTION removal path dirtied P.
            //    That missing step IS bug #05. ──
            let second = rt.publish_ax().into_accesskit();

            // ── LOAD-BEARING RED-WITNESS ASSERTION ──────────────────────
            //
            // Correct post-fix behavior: removing C dirties its parent P,
            // so P is re-emitted with a children list that no longer
            // contains C — the only accesskit-0.24 signal that C is gone.
            //
            // On buggy origin/main: removal never inserts P into
            // ax_dirty_set, so P is ABSENT from `second.nodes` entirely;
            // the consumer keeps P's stale node still listing C (the
            // ghost). This `expect` therefore PANICS on origin/main — the
            // cargo failure + panic location is the evidence.
            let second_parent = second
                .nodes
                .iter()
                .find(|(nid, _)| *nid == parent_nid)
                .map(|(_, node)| node)
                .expect(
                    "BUG #05: after C unmounts, the parent P must be RE-PUBLISHED so the \
                     AX tree drops the ghost child — but origin/main never inserts P into \
                     ax_dirty_set on child removal, so P is absent from the post-removal \
                     TreeUpdate and C lives on as a ghost child in the consumer's tree.",
                );

            // If a fix re-publishes P, it must publish the CORRECT (C-free)
            // children list — a band-aid that re-emits P but still lists C
            // is also a ghost.
            assert!(
                !second_parent.children().contains(&child_nid),
                "BUG #05: the re-published parent P must NOT list the unmounted child C \
                 ({child_nid:?}) — got P.children = {:?}",
                second_parent.children()
            );
        });
    });
}
