//! Structurally hidden bodies must enter/leave the actual AT tree coherently.
//! The adapter consumes every production-forwarded update with AccessKit's real
//! consumer. No manually built update or replica child validator is involved.
#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::Size;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{
    headless::HeadlessHarness, App as _, Key, Modifiers, WindowConfig, WindowId,
};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterDemand, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{Accessible, WidgetApp};
use openapp_widgets::{column, container, disclosure_group, tab_panel, text};
use std::{cell::RefCell, rc::Rc, sync::Arc};

fn tick_frames(harness: &mut HeadlessHarness<WidgetApp>, count: usize) {
    for _ in 0..count {
        let _ = harness.tick();
    }
}

#[derive(Default)]
struct ConsumerState {
    tree: Option<accesskit_consumer::Tree>,
    updates: usize,
    deliveries: Vec<(bool, Vec<String>)>,
}

struct IgnoreNotifications;
impl accesskit_consumer::TreeChangeHandler for IgnoreNotifications {
    fn node_added(&mut self, _: &accesskit_consumer::Node) {}
    fn node_updated(&mut self, _: &accesskit_consumer::Node, _: &accesskit_consumer::Node) {}
    fn focus_moved(
        &mut self,
        _: Option<&accesskit_consumer::Node>,
        _: Option<&accesskit_consumer::Node>,
    ) {
    }
    fn node_removed(&mut self, _: &accesskit_consumer::Node) {}
}

struct ConsumerBackend(Rc<RefCell<ConsumerState>>);
impl openapp_widget::AdapterBackendSeal for ConsumerBackend {}
impl AdapterBackend for ConsumerBackend {
    fn demand(&self) -> AdapterDemand {
        if self.0.borrow().tree.is_none() {
            AdapterDemand::FullTree
        } else {
            AdapterDemand::Incremental
        }
    }
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        let delivery = (
            update.tree.is_some(),
            update
                .nodes
                .iter()
                .filter_map(|(_, node)| node.label().map(str::to_owned))
                .collect(),
        );
        let mut state = self.0.borrow_mut();
        if let Some(tree) = &mut state.tree {
            // This is the same consumer update entry point used by native
            // adapters: an unknown referenced child fails inside AccessKit.
            tree.update_and_process_changes(update, &mut IgnoreNotifications);
        } else {
            assert!(update.tree.is_some(), "activation must be self-contained");
            state.tree = Some(accesskit_consumer::Tree::new(update, true));
        }
        state.updates += 1;
        state.deliveries.push(delivery);
    }
}

fn assert_visible_body(state: &ConsumerState, expected_body: &str, expected_tab: &str) {
    let tree = state.tree.as_ref().expect("active consumer");
    let mut stack = vec![tree.state().root()];
    let mut labels = Vec::new();
    let mut selected_tabs = Vec::new();
    while let Some(node) = stack.pop() {
        if let Some(label) = node.label() {
            if node.role() == accesskit::Role::Tab && node.is_selected() == Some(true) {
                selected_tabs.push(label.clone());
            }
            labels.push(label);
        }
        stack.extend(node.children());
    }
    for body in ["body-a-deep", "body-b-deep"] {
        assert_eq!(
            labels.iter().filter(|label| label.as_str() == body).count(),
            usize::from(body == expected_body),
            "only the active deep body must be resident in the real consumer: {labels:?}"
        );
    }
    assert_eq!(
        selected_tabs,
        [expected_tab],
        "actual Tab selection must follow the visible body"
    );
}

// SEAM-TEST-TAXONOMY: cell=TabPanel-hidden-body-reveal-x-active-consumer; kind=ship-gate; mechanism=public WidgetApp and native-shaped Tab/arrow dispatch forward real Runtime updates into accesskit_consumer::Tree; deeply wrapped static publishing bodies must become resident, disappear, and reappear without dangling child IDs; deleting hidden-transition descendant publication must fail the actual consumer or visible-label membership.
#[test]
fn tab_switch_reveals_hides_and_reveals_deep_publishing_body_coherently() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(0usize);
            let mut app = WidgetApp::new(move || {
                WidgetApp::root(
                    tab_panel(selected.clone())
                        .tab(
                            0,
                            "General",
                            column().child(container().body(column().child(text("body-a-deep")))),
                        )
                        .tab(
                            1,
                            "Advanced",
                            column().child(container().body(column().child(text("body-b-deep")))),
                        ),
                )
            });
            app.window_created(
                WindowId::MAIN,
                &WindowConfig::default().title("tab-consumer-reveal"),
                &empty_window_handle_for_test_support(WindowId::MAIN),
            );
            let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
                width: 480.0,
                height: 320.0,
            })
            .unpainted()
            .install(app);
            tick_frames(&mut harness, 3);
            let state = Rc::new(RefCell::new(ConsumerState::default()));
            harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .set_adapter_handle(AdapterHandle::new(
                    Box::new(ConsumerBackend(Rc::clone(&state))),
                    Arc::new(register_action_handler(|_| {})),
                ));
            tick_frames(&mut harness, 1);
            assert_visible_body(&state.borrow(), "body-a-deep", "General");

            // Focus through the public keyboard route before switching. This
            // makes the panel known to the incremental channel, matching the
            // native failure after a long Tab walk to the General tab strip.
            harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            tick_frames(&mut harness, 2);
            assert_eq!(
                state
                    .borrow()
                    .tree
                    .as_ref()
                    .unwrap()
                    .state()
                    .focus_in_tree()
                    .role(),
                accesskit::Role::TabList,
                "Tab must focus the actual panel"
            );
            assert_visible_body(&state.borrow(), "body-a-deep", "General");

            for (key, body, tab) in [
                (Key::ArrowRight, "body-b-deep", "Advanced"),
                (Key::ArrowLeft, "body-a-deep", "General"),
                (Key::ArrowRight, "body-b-deep", "Advanced"),
            ] {
                let before = state.borrow().updates;
                harness.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                tick_frames(&mut harness, 2);
                assert!(
                    state.borrow().updates > before,
                    "the switch must reach the real consumer"
                );
                assert_visible_body(&state.borrow(), body, tab);
            }
        });
    });
}

fn assert_top_level_body(state: &ConsumerState, expected_label: &str, visible: bool) {
    let tree = state.tree.as_ref().expect("active consumer");
    let root = tree.state().root();
    assert_eq!(root.role(), accesskit::Role::Window);
    let mut stack = vec![root];
    let mut matches = 0;
    while let Some(node) = stack.pop() {
        if let Some(label) = node
            .label()
            .filter(|label| label.starts_with("top-level-deep-body"))
        {
            matches += 1;
            assert_eq!(
                label, expected_label,
                "the consumer must contain the current body label"
            );
            assert_eq!(
                node.parent().expect("body parent").id(),
                root.id(),
                "transparent wrappers must float the publisher directly under Window"
            );
        }
        stack.extend(node.children());
    }
    assert_eq!(
        matches,
        usize::from(visible),
        "the actual consumer must remove and restore the floated body, without a ghost"
    );
}

// SEAM-TEST-TAXONOMY: cell=structural-hide-x-floated-window-child; kind=ship-gate; mechanism=public suppressed DisclosureGroup and caller-owned expanded/content Signals forward real Runtime updates into accesskit_consumer::Tree; two content changes prove incremental body emission before a deeply wrapped publisher leaves and rejoins the synthesized Window children in the very first transition frame, including repeated transitions and stable warm frames.
#[test]
fn transparent_disclosure_hides_and_reveals_window_child_without_consumer_ghost() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(true);
            let bound_expanded = expanded.clone();
            let content = Signal::new("top-level-deep-body".to_owned());
            let bound_content = content.clone();
            let mut app = WidgetApp::new(move || {
                WidgetApp::root(
                    column().child(
                        disclosure_group("Transparent disclosure", bound_expanded.clone())
                            .accessibility_hidden()
                            .animate(false)
                            .body(column().child(
                                container().body(column().child(text(bound_content.clone()))),
                            )),
                    ),
                )
            });
            app.window_created(
                WindowId::MAIN,
                &WindowConfig::default().title("window-child-consumer-hide"),
                &empty_window_handle_for_test_support(WindowId::MAIN),
            );
            let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
                width: 480.0,
                height: 320.0,
            })
            .unpainted()
            .install(app);
            tick_frames(&mut harness, 3);
            let state = Rc::new(RefCell::new(ConsumerState::default()));
            harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .set_adapter_handle(AdapterHandle::new(
                    Box::new(ConsumerBackend(Rc::clone(&state))),
                    Arc::new(register_action_handler(|_| {})),
                ));
            tick_frames(&mut harness, 1);
            assert_top_level_body(&state.borrow(), "top-level-deep-body", true);
            // A full activation snapshot alone need not populate incremental
            // bookkeeping. Prime this specific publisher through real content
            // changes, then require its second emission to have tree: None.
            content.set("top-level-deep-body-primed".to_owned());
            tick_frames(&mut harness, 1);
            assert_top_level_body(&state.borrow(), "top-level-deep-body-primed", true);
            let before = state.borrow().updates;
            content.set("top-level-deep-body".to_owned());
            tick_frames(&mut harness, 1);
            assert_top_level_body(&state.borrow(), "top-level-deep-body", true);
            {
                let state = state.borrow();
                assert!(
                    state.updates > before,
                    "the second content change must be delivered"
                );
                let (full_tree, labels) = state.deliveries.last().expect("second content delivery");
                assert!(
                    !full_tree,
                    "the primed body must be emitted through the actual incremental channel"
                );
                assert!(
                    labels.iter().any(|label| label == "top-level-deep-body"),
                    "the incremental update must emit this body, not merely an unrelated node"
                );
            }
            tick_frames(&mut harness, 2);
            assert_top_level_body(&state.borrow(), "top-level-deep-body", true);

            for visible in [false, true, false, true] {
                let before = state.borrow().updates;
                expanded.set(visible);
                tick_frames(&mut harness, 1);
                assert!(
                    state.borrow().updates > before,
                    "the structural transition must reach the real consumer"
                );
                assert_top_level_body(&state.borrow(), "top-level-deep-body", visible);
                // No subsequent warm frame may resurrect a removed body or
                // lose a revealed one through stale publication bookkeeping.
                tick_frames(&mut harness, 2);
                assert_top_level_body(&state.borrow(), "top-level-deep-body", visible);
            }
        });
    });
}
