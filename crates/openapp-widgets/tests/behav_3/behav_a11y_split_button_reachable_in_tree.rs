//! **a11y-airtight (widget-role-state) — SplitButton is reachable by AT.**
//!
//! `SplitButton` is a11y-transparent BY DESIGN (the FontPicker / BadgedWidget
//! composite-transparent precedent): the wrapper's own `accessibility()`
//! returns `None`, and its two INTERACTIVE children — the primary
//! `ToggleButton` and the disclosure `MenuButton` — are the accessible surface.
//! A Wave-1 finding read `SplitButton::accessibility() == None` in ISOLATION
//! and mis-concluded "invisible to AT"; in reality the runtime re-parents the
//! two publishing children past the transparent wrapper onto the window root.
//!
//! This witness proves the REAL observable that matters — the assembled
//! `publish_full_ax_tree()` `TreeUpdate` that VoiceOver actually consumes — by
//! asserting BOTH halves appear as reachable, correctly-named `Button` nodes
//! parented under the window root. Publishing a redundant wrapper node instead
//! would inject a phantom actionable node (the wrapper hit-tests nothing), so
//! the transparent design is the correct one; this guards it end-to-end.
//!
//! Regression guard: if the wrapper stopped re-parenting its children (or a
//! child stopped publishing), a half would vanish from the tree and this REDs.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::split_button;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// The published label of the first `Button` node with the given label, if any.
fn button_labels(update: &accesskit::TreeUpdate) -> Vec<String> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::Button)
        .filter_map(|(_, n)| n.label().map(|s| s.to_string()))
        .collect()
}

#[test]
fn both_halves_are_reachable_named_buttons_in_the_published_tree() {
    on_main(|| {
        SignalScope::new().run(|| {
            let menu = MenuDef::new(
                "List style",
                vec![
                    MenuItem::item("Bulleted", None, "u48.fixture.crates.openapp-widgets.tests.behav_3.behav_a11y_split_button_reachable_in_tree.rs:59", openapp_signals::Event::new()),
                    MenuItem::item("Numbered", None, "u48.fixture.crates.openapp-widgets.tests.behav_3.behav_a11y_split_button_reachable_in_tree.rs:60", openapp_signals::Event::new()),
                ],
            );
            let sb = split_button(Signal::new(false), menu);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5B_10).unwrap()));
            let root = runtime.scope_run(|| openapp_widgets::column().child(sb));
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(id);
            let mut painter = MockPainter::new();
            runtime.tick(&[], SURFACE, &mut painter);
            runtime.layout(SURFACE);
            runtime.paint(&mut painter as &mut dyn Painter);

            let update = runtime.publish_full_ax_tree().into_accesskit();

            // Both halves publish Button nodes with their names (the primary
            // defaults its name to the MenuDef label; the disclosure to
            // "Show options").
            let labels = button_labels(&update);
            assert!(
                labels.iter().any(|l| l == "List style"),
                "the primary half must publish a named Button node in the tree; got {labels:?}"
            );
            assert!(
                labels.iter().any(|l| l == "Show options"),
                "the disclosure half must publish a named Button node in the tree; got {labels:?}"
            );

            // Reachability: the window root must PARENT both Button nodes (a
            // node absent from the root's child walk is orphaned/unreachable to
            // VoiceOver — the transparent wrapper must re-parent its children).
            let root_id = update.tree.as_ref().expect("tree present").root;
            let (_, root_node) = update
                .nodes
                .iter()
                .find(|(nid, _)| *nid == root_id)
                .expect("the window root node must be published");
            let button_ids: Vec<accesskit::NodeId> = update
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == accesskit::Role::Button)
                .map(|(nid, _)| *nid)
                .collect();
            assert_eq!(
                button_ids.len(),
                2,
                "exactly the two half-buttons publish (no phantom wrapper Button node)"
            );
            for bid in button_ids {
                assert!(
                    root_node.children().contains(&bid),
                    "each half-button must be reachable as a child of the window root \
                     (re-parented past the transparent wrapper); {bid:?} was orphaned"
                );
            }
        });
    });
}
