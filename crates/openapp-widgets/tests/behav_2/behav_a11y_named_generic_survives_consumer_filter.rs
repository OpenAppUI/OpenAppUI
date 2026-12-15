//! **a11y NS-tier — live-VoiceOver finding #3: NAMED generics must SURVIVE
//! `accesskit_consumer::common_filter`; anonymous wrappers must keep HOISTING.**
//!
//! Every real AT sees the tree THROUGH `common_filter`: the vendored macOS
//! adapter's `isAccessibilityElement` is literally `filter(node) == Include`.
//! The filter unconditionally hoists `Role::GenericContainer`
//! (accesskit_consumer `filters.rs:32`) — exactly right for anonymous layout
//! wrappers (column/container noise vanishes for AT), but it silently ERASED
//! every labeled section group and made childless labeled generics (avatars)
//! VANISH from VoiceOver entirely, flattening the live tree the user dumped.
//!
//! The fix is the NAMED-GENERIC PROMOTION in `ax_node_to_accesskit`: a
//! `AxRole::Generic` node carrying a name translates to `accesskit::Role::
//! Group` (survives the filter, `AXGroup` on macOS); an anonymous Generic
//! stays `GenericContainer` and keeps being hoisted. THIS witness pins the
//! class through the SAME filter the adapter runs — the oracle that was
//! missing for this whole tier.
//!
//! Live-VO follow-up: the avatar leg moved off the promotion — alt-texted
//! imagery now publishes `AxRole::Image` → `accesskit::Role::Image`
//! (`AXImage`), which the filter never hoists, so VoiceOver announces
//! "Alice Cooper, image" instead of "…, group". The childless-NAMED-generic
//! promotion shape the avatar used to cover is kept by the empty labeled
//! column fixture.
//!
//! AP#18: neutering the promotion (`ax_node_to_accesskit`'s named-Generic arm
//! → always `ax_role_to_accesskit`) re-REDs the Include assertions here;
//! reverting the `AxRole::Image` arm to `GenericContainer` re-REDs the
//! avatar leg.

#![forbid(unsafe_code)]

use openapp_widget::Sizable as _;
use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use accesskit_consumer::{common_filter, FilterResult};
use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::{avatar, column, text};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE: Size = Size {
    width: 400.0,
    height: 300.0,
};

#[test]
fn named_groups_and_avatars_survive_the_filter_and_anonymous_wrappers_hoist() {
    on_main(|| {
        SignalScope::new().run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF1_7E).unwrap()));
            let root = runtime.scope_run(|| {
                // A NAMED section group, an avatar (name-from-content, now
                // AxRole::Image), a childless NAMED generic (the promotion
                // shape the avatar used to cover), and an ANONYMOUS wrapper
                // column around a text — the shapes from the live dump.
                column()
                    .child(
                        column()
                            .accessibility_label("Typography")
                            .child(text("Display")),
                    )
                    .child(avatar("Alice Cooper"))
                    .child(column().height(24.0).accessibility_label("Badge cluster"))
                    .child(column().child(text("wrapped"))) // anonymous: publishes NO node at all
            });
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(SURFACE);
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter as &mut dyn Painter);

            let update = runtime.publish_full_ax_tree().into_accesskit();
            let tree = accesskit_consumer::Tree::new(update, false);
            let state = tree.state();

            let mut named_group_included = false;
            let mut avatar_included = false;
            let mut childless_group_included = false;
            let mut stack = vec![state.root().id()];
            while let Some(id) = stack.pop() {
                let node = state.node_by_id(id).expect("resident node");
                let verdict = common_filter(&node);
                match (node.role(), node.label()) {
                    (accesskit::Role::Group, Some(l)) if l == "Typography" => {
                        assert_eq!(
                            verdict,
                            FilterResult::Include,
                            "a NAMED section group must be a real AT element — \
                             pre-promotion it was GenericContainer and the \
                             filter hoisted it (flattened live tree)"
                        );
                        named_group_included = true;
                    }
                    (accesskit::Role::Image, Some(l)) if l == "Alice Cooper" => {
                        assert_eq!(
                            verdict,
                            FilterResult::Include,
                            "alt-texted imagery (avatar) must be a real AT \
                             element with the IMAGE role — as Generic it \
                             VANISHED, and as promoted Group it announced \
                             '…, group' instead of '…, image'"
                        );
                        avatar_included = true;
                    }
                    (accesskit::Role::Group, Some(l)) if l == "Badge cluster" => {
                        assert_eq!(
                            verdict,
                            FilterResult::Include,
                            "a childless NAMED generic must be a real AT \
                             element — pre-promotion it VANISHED entirely"
                        );
                        childless_group_included = true;
                    }
                    (accesskit::Role::GenericContainer, _) => {
                        panic!(
                            "no GenericContainer may reach a published tree: an \
                             anonymous widget publishes NO node, and a named one \
                             promotes to Group — {:?}",
                            node.label()
                        );
                    }
                    _ => {}
                }
                for child in node.children() {
                    stack.push(child.id());
                }
            }
            assert!(named_group_included, "the named section group must publish");
            assert!(avatar_included, "the avatar must publish as Image");
            assert!(
                childless_group_included,
                "the childless named generic must publish as Group"
            );
        });
    });
}

/// The HOIST half of the contract, pinned directly against the filter: a
/// `GenericContainer` node (the shape an anonymous generic WOULD translate to,
/// and the diagnostic publisher's placeholder shape) is `ExcludeNode` — the
/// consumer hoists it, erasing wrapper noise for AT. Synthetic tree because a
/// production publish never emits one (anonymous widgets publish nothing).
#[test]
fn generic_container_is_hoisted_by_the_consumer_filter() {
    let root_id = accesskit::NodeId(1);
    let wrapper_id = accesskit::NodeId(2);
    let leaf_id = accesskit::NodeId(3);
    let mut root = accesskit::Node::new(accesskit::Role::Window);
    root.set_children(vec![wrapper_id]);
    let mut wrapper = accesskit::Node::new(accesskit::Role::GenericContainer);
    wrapper.set_children(vec![leaf_id]);
    let mut leaf = accesskit::Node::new(accesskit::Role::Label);
    leaf.set_label("inside");
    let update = accesskit::TreeUpdate {
        nodes: vec![(root_id, root), (wrapper_id, wrapper), (leaf_id, leaf)],
        tree: Some(accesskit::Tree::new(root_id)),
        tree_id: accesskit::TreeId::ROOT,
        focus: root_id,
    };
    let tree = accesskit_consumer::Tree::new(update, false);
    let state = tree.state();
    let wrapper = state
        .node_by_tree_local_id(wrapper_id, accesskit::TreeId::ROOT)
        .expect("wrapper resident");
    assert_eq!(
        common_filter(&wrapper),
        FilterResult::ExcludeNode,
        "an anonymous GenericContainer must keep hoisting (wrapper noise \
         erased for AT) — the promotion must NEVER extend to unnamed generics"
    );
    let leaf = state
        .node_by_tree_local_id(leaf_id, accesskit::TreeId::ROOT)
        .expect("leaf resident");
    assert_eq!(
        common_filter(&leaf),
        FilterResult::Include,
        "the hoisted wrapper's CHILD stays a real AT element"
    );
}
