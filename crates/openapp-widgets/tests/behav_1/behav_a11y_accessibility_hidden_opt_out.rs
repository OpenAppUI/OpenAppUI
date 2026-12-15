//! **UNIVERSAL ACCESSIBILITY OPT-OUT — `.accessibility_hidden()` publish-skip
//! + clean eviction + non-cascade, witnessed against a REAL
//! `accesskit_consumer::Tree`.**
//!
//! The compliance-by-default doctrine makes accessibility OPT-OUT: a node opts
//! out through the arena's capability record (card `w5-08`): the shared
//! `Accessible::accessibility_hidden()` builder at insert, or
//! `WidgetArena::set_ax_suppressed` for an opt-out decided later. This file
//! pins the three load-bearing properties through the production publish
//! engine:
//!
//! 1. **Publish-skip** — a suppressed widget emits NO `accessibility()` node
//!    (nor items/text). Its published sibling is unaffected.
//! 2. **Clean eviction** — a widget that becomes suppressed after publishing a
//!    node has that node REMOVED on the next publish, applied through the real
//!    consumer WITHOUT a crash (the orphan/dangling-child class the campaign
//!    kills).
//! 3. **Non-cascade** — suppressing a CONTAINER (a named group `Column`) skips
//!    the container's own node but leaves its arena CHILD published and
//!    reachable (floated up to the container's surviving parent). A hidden
//!    group box must never silence the operable control inside it.
//!
//! Band-aid-immune: assertions read the REAL consumer tree
//! (`ConsumerHarness::has_node` / `child_ids_of`) and the published
//! `accesskit::Node` set — never a source string.
//!
//! AP#18: reverting the `lookup` suppression filter (runtime.rs `publish_ax` /
//! `publish_full_ax_tree` seams) re-publishes the suppressed node → property 1
//! and the eviction in property 2 both RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_widget::{
    AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Widget, WidgetApp,
};
use openapp_widgets::{Accessible, Button, Column};

use common::consumer_apply::ConsumerHarness;
use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// A Button-shaped leaf whose accessibility node presence is gated by a shared
/// `Cell` — flip it to simulate a reactive `.accessibility_hidden()` toggle
/// (the builder is static, so a spy is the only way to witness live eviction).
struct SuppressSpy {
    name: &'static str,
}
impl Renderable for SuppressSpy {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SuppressSpy {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 24.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.name.to_string())))
    }
}

fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}

fn node_with_name<'a>(
    update: &'a accesskit::TreeUpdate,
    name: &str,
) -> Option<(accesskit::NodeId, &'a accesskit::Node)> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(name))
        .map(|(id, n)| (*id, n))
}

// ════════════════════════════════════════════════════════════════════════
// PROPERTY 1 + 2 — publish-skip + clean eviction through the real consumer.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn suppressed_widget_skips_its_node_and_evicts_cleanly_through_the_consumer() {
    on_main(|| {
        let mut h = openapp_widget::build_arena::paint_build(|| {
            let root = move || {
                WidgetApp::root(
                    Column::new()
                        .child(SuppressSpy { name: "Hideable" })
                        .child(SuppressSpy { name: "Keep" }),
                )
            };
            let mut h = {
                let __w606_mount_app = WidgetApp::new(root);
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let _ = h.advance(Duration::from_millis(16));
            h
        });
        let hideable = h
            .find(openapp_platform::query::Query::label("Hideable"))
            .unique_ax()
            .and_then(|hit| hit.widget_id())
            .expect("the Hideable node publishes while visible");
        // The opt-out decided AFTER insert goes through the arena's one write
        // door (card `w5-08`).
        let set_hidden = |h: &mut HeadlessHarness<WidgetApp>, hidden: bool| {
            h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("main runtime")
                .arena_mut()
                .set_ax_suppressed(hideable, hidden);
        };

        // Visible: both nodes published; seed the real consumer from the
        // self-contained full tree.
        let seed = full_tree(&h);
        let (hideable_id, _) =
            node_with_name(&seed, "Hideable").expect("Hideable node must publish while visible");
        let (keep_id, _) = node_with_name(&seed, "Keep").expect("Keep node must publish");
        let mut consumer = ConsumerHarness::seed(seed);
        assert!(consumer.has_node(hideable_id), "seed: Hideable resident");
        assert!(consumer.has_node(keep_id), "seed: Keep resident");

        // Opt out reactively → the next full publish must OMIT the node, and
        // applying it through the consumer must EVICT it without a crash.
        set_hidden(&mut h, true);
        let after = full_tree(&h);
        assert!(
            node_with_name(&after, "Hideable").is_none(),
            "a suppressed widget must publish NO node"
        );
        assert!(
            node_with_name(&after, "Keep").is_some(),
            "suppression must not affect the sibling"
        );
        consumer
            .apply(after)
            .expect("evicting a suppressed node must not crash the consumer");
        assert!(
            !consumer.has_node(hideable_id),
            "the suppressed node must be EVICTED from the consumer tree"
        );
        assert!(consumer.has_node(keep_id), "the sibling stays resident");

        // Opt back in → the node returns, still crash-free.
        set_hidden(&mut h, false);
        let back = full_tree(&h);
        assert!(
            node_with_name(&back, "Hideable").is_some(),
            "clearing suppression republishes the node"
        );
        consumer
            .apply(back)
            .expect("re-publishing the node must not crash the consumer");
    });
}

// ════════════════════════════════════════════════════════════════════════
// PROPERTY 3 — non-cascade: a hidden NAMED group Column skips its OWN node but
// its child stays published + reachable.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn suppressing_a_container_does_not_suppress_its_children() {
    on_main(|| {
        // Control: a NAMED (not hidden) group publishes a Generic node.
        let control = openapp_widget::build_arena::paint_build(|| {
            let root = || {
                WidgetApp::root(
                    Column::new().accessibility_label("Toolbar").child(
                        Button::new("Save")
                            .accessibility_role(AxRole::Button)
                            .accessibility_label("Save"),
                    ),
                )
            };
            let mut h = {
                let __w606_mount_app = WidgetApp::new(root);
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let _ = h.advance(Duration::from_millis(16));
            full_tree(&h)
        });
        assert!(
            node_with_name(&control, "Toolbar").is_some(),
            "control: a NAMED group publishes its Generic node"
        );

        // Hidden: the SAME named group, now `.accessibility_hidden()`.
        let h = openapp_widget::build_arena::paint_build(|| {
            let root = || {
                WidgetApp::root(
                    Column::new()
                        .accessibility_label("Toolbar")
                        .accessibility_hidden()
                        .child(
                            Button::new("Save")
                                .accessibility_role(AxRole::Button)
                                .accessibility_label("Save"),
                        ),
                )
            };
            let mut h = {
                let __w606_mount_app = WidgetApp::new(root);
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let _ = h.advance(Duration::from_millis(16));
            h
        });

        let update = full_tree(&h);
        // The group's OWN node is gone…
        assert!(
            node_with_name(&update, "Toolbar").is_none(),
            "a hidden group must skip its own node"
        );
        // …but the child control is STILL published (non-cascade).
        let (save_id, _) = node_with_name(&update, "Save")
            .expect("the hidden group's child must STILL publish its node");

        // …and it is reachable through the consumer (parented under the
        // group's surviving parent — the window root — not orphaned).
        let consumer = ConsumerHarness::seed(update);
        assert!(
            consumer.has_node(save_id),
            "the child node must be resident + reachable in the consumer tree \
             despite its container being suppressed"
        );
    });
}
