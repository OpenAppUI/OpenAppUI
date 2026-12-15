//! Publication identity across the canonical constructor and popup fixtures.
//! Effects are checked by the AX regressions and the explicit event/value cases.
use crate::style_support::{new_fixture_support, overlay, roster};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{Signal, SignalSetFallback};
use openapp_widget::{Accessible, AxActionTarget, WidgetApp};
use openapp_widgets_testkit::on_main;
use std::collections::HashSet;
const ACTIONS: &[accesskit::Action] = &[
    accesskit::Action::Click,
    accesskit::Action::Focus,
    accesskit::Action::Blur,
    accesskit::Action::Collapse,
    accesskit::Action::Expand,
    accesskit::Action::CustomAction,
    accesskit::Action::Decrement,
    accesskit::Action::Increment,
    accesskit::Action::HideTooltip,
    accesskit::Action::ShowTooltip,
    accesskit::Action::ReplaceSelectedText,
    accesskit::Action::ScrollDown,
    accesskit::Action::ScrollLeft,
    accesskit::Action::ScrollRight,
    accesskit::Action::ScrollUp,
    accesskit::Action::ScrollIntoView,
    accesskit::Action::ScrollToPoint,
    accesskit::Action::SetScrollOffset,
    accesskit::Action::SetTextSelection,
    accesskit::Action::SetSequentialFocusNavigationStartingPoint,
    accesskit::Action::SetValue,
    accesskit::Action::ShowContextMenu,
];
fn published_equals_bound(h: &HeadlessHarness<WidgetApp>, fixture: &str) -> usize {
    let rt = h.app().runtime(h.window_id()).unwrap();
    let tree = rt.publish_full_ax_tree().into_accesskit();
    let arena = rt.arena();
    let state = rt.ax_state_for_test();
    let mut count = 0;
    for (node_id, node) in tree.nodes {
        let published: HashSet<_> = ACTIONS
            .iter()
            .copied()
            .filter(|action| node.supports_action(*action))
            .collect();
        // Fixture id: reverse the ID of an actual published node for this test oracle; missing arena owners are rejected below.
        let owner = state
            .ax_item_owner()
            .get(&node_id)
            .copied()
            .map(|(id, key)| (id, AxActionTarget::Item(key)))
            // A collection presented as a grid publishes its items as the
            // grid's cells: the same host key, resolved through the grid's
            // node table (as the runtime's action dispatch resolves it).
            .or_else(|| {
                state
                    .ax_grid_nodes()
                    .iter()
                    .find_map(|((id, kind), node)| match kind {
                        openapp_widget::GridNodeKey::Cell(_, key) if *node == node_id => {
                            Some((*id, AxActionTarget::Item(*key)))
                        }
                        _ => None,
                    })
            })
            .or_else(|| {
                std::num::NonZeroU64::new(node_id.0)
                    .map(|raw| (openapp_geo::WidgetId::from_raw(raw), AxActionTarget::Node))
            });
        let Some((id, target)) = owner.filter(|(id, _)| arena.get(*id).is_some()) else {
            assert!(
                published.is_empty(),
                "{fixture}: unowned semantic node {:?} has actions {published:?}",
                node.role()
            );
            continue;
        };
        let widget = arena.get(id).unwrap();
        let mut bound: HashSet<_> = widget
            .accessibility_actions(target)
            .actions()
            .map(openapp_widget::AxAction::accesskit)
            .collect();
        let disabled = node.is_disabled()
            || arena.pseudo_state_bits(id) & openapp_widget::pseudo::DISABLED != 0;
        if target == AxActionTarget::Node && widget.is_focusable() {
            bound.insert(accesskit::Action::Focus);
        }
        if disabled {
            bound.retain(|action| *action == accesskit::Action::ScrollIntoView);
        }
        assert_eq!(
            published,
            bound,
            "{fixture}: {} {target:?}, label {:?}: published and bound actions differ",
            widget.type_name(),
            node.label()
        );
        count += published.len();
    }
    count
}
#[test]
fn every_canonical_constructor_and_popup_publishes_exactly_its_bound_actions() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut count = 0;
        for case in roster::roster() {
            // The typed prepare contract owns installation of detached presenters.
            let mut h = overlay::mount(&openapp_style::Theme::light(), case.build);
            new_fixture_support::prepare(&mut h, case.fixture_contract, case.type_name)
                .unwrap_or_else(|error| panic!("{}: {error}", case.name));
            count += published_equals_bound(&h, case.name);
            if let Some(build) = case.build_disabled {
                let disabled = overlay::mount(&openapp_style::Theme::light(), build);
                count += published_equals_bound(&disabled, case.name);
            }
        }
        for case in overlay::overlay_cases() {
            let mut h =
                overlay::mount_with(&openapp_style::Theme::light(), case.build, case.customize);
            let rect = overlay::locate(&h, case.type_name)
                .unwrap_or_else(|| panic!("{}: missing opener", case.name));
            (case.open)(&mut h, rect);
            count += published_equals_bound(&h, case.name);
        }
        assert!(
            count > 100,
            "the actual canonical fixtures must exercise the action vocabulary, got {count}"
        );
    });
}
fn mount(widget: impl openapp_widget::Widget + 'static) -> HeadlessHarness<WidgetApp> {
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(widget));
        let __w606_mount_size = Size {
            width: 360.0,
            height: 240.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}
#[test]
fn primary_control_bindings_fire_the_real_event_or_bound_value() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let clicked = Signal::new(0usize);
        let seen = clicked.clone();
        let button = openapp_widgets::button("Activate");
        button
            .clicked()
            .listen(move |_| seen.update(|count| *count += 1));
        let mut h = mount(button);
        assert_eq!(h.ax_press("Activate"), Ok(()));
        assert_eq!(
            clicked.peek(),
            1,
            "one actual button event, no duplicate pointer path"
        );
        for build in [
            (|value| {
                Box::new(openapp_widgets::checkbox("Toggle", value))
                    as Box<dyn openapp_widget::Widget>
            }) as fn(Signal<bool>) -> Box<dyn openapp_widget::Widget>,
            |value| Box::new(openapp_widgets::toggle_button("Toggle", value)),
            |value| Box::new(openapp_widgets::switch(value).accessibility_label("Toggle")),
        ] {
            let value = Signal::new(false);
            let mut h = mount(build(value.clone()));
            assert_eq!(h.ax_press("Toggle"), Ok(()));
            assert!(value.peek());
            assert_eq!(h.ax_press("Toggle"), Ok(()));
            assert!(!value.peek());
        }
    });
}
#[test]
fn menu_row_activation_and_expansion_use_the_shared_live_dispatch_data() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let seen = Signal::new(0usize);
        let fired = seen.clone();
        let menu = openapp_widgets::menu(vec![
            {
        let __u48_label = "Execute";
        let __u48_shortcut = None;
        let __u48_callback = move || fired.update(|count| *count += 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        openapp_platform_services::MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_47.behav_w609_binding_roster.rs:102", __u48_sink)
    },
            openapp_platform_services::MenuItem::submenu(openapp_platform_services::MenuDef::new("More", vec![
                openapp_platform_services::MenuItem::item("Deep", None, "u48.fixture.crates.openapp-widgets.tests.behav_47.behav_w609_binding_roster.rs:104", openapp_signals::Event::new()),
            ])),
        ]);
        let mut h = mount(menu);
        assert_eq!(h.ax_press("Execute"), Ok(()));
        assert_eq!(seen.peek(), 1);
        let window = h.window_id();
        let tree = h
            .app()
            .runtime(window)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let target = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("More"))
            .unwrap()
            .0;
        assert!(tree
            .nodes
            .iter()
            .find(|(id, _)| *id == target)
            .unwrap()
            .1
            .supports_action(accesskit::Action::Expand));
        openapp_widgets_testkit::queue_ax_request(
            h.app_mut().runtime_mut(window).unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::Expand,
                target_tree: accesskit::TreeId::ROOT,
                target_node: target,
                data: None,
            },
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(h.app().runtime(window).unwrap().popup_stack_depth() > 0);
        let tree = h
            .app()
            .runtime(window)
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        let node = &tree.nodes.iter().find(|(id, _)| *id == target).unwrap().1;
        assert!(node.supports_action(accesskit::Action::Collapse));
        assert!(!node.supports_action(accesskit::Action::Expand));
        openapp_widgets_testkit::queue_ax_request(
            h.app_mut().runtime_mut(window).unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::Collapse,
                target_tree: accesskit::TreeId::ROOT,
                target_node: target,
                data: None,
            },
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.app().runtime(window).unwrap().popup_stack_depth(), 0);
    });
}

#[derive(Clone, Copy)]
enum Control {
    Correct,
    Missing,
    Noop,
    WrongState,
}
struct EffectControl {
    mode: Control,
    expected: Signal<usize>,
    other: Signal<usize>,
}
impl openapp_widget::Renderable for EffectControl {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for EffectControl {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 32.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::Button)
                .with_name(Some("Effect control".to_string())),
        )
    }
    fn accessibility_actions(&self, target: AxActionTarget) -> openapp_widget::AxActionTable<'_> {
        if target != AxActionTarget::Node || matches!(self.mode, Control::Missing) {
            return Default::default();
        }
        openapp_widget::AxActionTable::default().click(|_ctx| match self.mode {
            Control::Correct => self.expected.update(|value| *value += 1),
            Control::WrongState => self.other.update(|value| *value += 1),
            Control::Missing | Control::Noop => {}
        })
    }
}
fn effect_oracle(mode: Control) -> Result<(), &'static str> {
    let expected = Signal::new(0);
    let other = Signal::new(0);
    let mut h = mount(EffectControl {
        mode,
        expected: expected.clone(),
        other,
    });
    h.ax_press("Effect control")
        .map_err(|_| "missing declaration/binding")?;
    if expected.peek() == 1 {
        Ok(())
    } else {
        Err("declared callback missed its required effect")
    }
}
#[test]
fn effect_oracle_rejects_missing_noop_and_wrong_state_bindings() {
    on_main(|| {
        assert_eq!(effect_oracle(Control::Correct), Ok(()));
        assert_eq!(
            effect_oracle(Control::Missing),
            Err("missing declaration/binding")
        );
        assert_eq!(
            effect_oracle(Control::Noop),
            Err("declared callback missed its required effect")
        );
        assert_eq!(
            effect_oracle(Control::WrongState),
            Err("declared callback missed its required effect")
        );
    });
}
#[test]
fn duplicate_action_entries_are_refused_by_name() {
    let panic = std::panic::catch_unwind(|| {
        let _ = openapp_widget::AxActionTable::default()
            .click(|_| {})
            .click(|_| {});
    })
    .expect_err("a duplicate binding must refuse loudly");
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap();
    assert!(message.contains("duplicate accessibility binding: Click"));
}
#[test]
fn a_window_router_only_invokes_its_own_binding_when_node_ids_overlap() {
    on_main(|| {
        let first = Signal::new(0usize);
        let first_seen = first.clone();
        let second = Signal::new(0usize);
        let second_seen = second.clone();
        let first_button = openapp_widgets::button("First");
        first_button
            .clicked()
            .listen(move |_| first_seen.update(|value| *value += 1));
        let second_button = openapp_widgets::button("Second");
        second_button
            .clicked()
            .listen(move |_| second_seen.update(|value| *value += 1));
        let mut a = mount(first_button);
        let mut b = mount(second_button);
        let target = b
            .app()
            .runtime(b.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Second"))
            .unwrap()
            .0;
        // Node IDs are scoped by the receiving window's channel. Two arenas
        // deliberately mint the same local ID; the channel must select only B.
        let a_target = a
            .app()
            .runtime(a.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit()
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("First"))
            .unwrap()
            .0;
        assert_ne!(
            a_target, target,
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );
        let window = b.window_id();
        openapp_widgets_testkit::queue_ax_request(
            b.app_mut().runtime_mut(window).unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: target,
                data: None,
            },
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = b.now();
            for _ in 0..__w606_frame_count {
                let _ = b.tick();
            }
        };
        assert_eq!(first.peek(), 0);
        assert_eq!(second.peek(), 1);
        assert_eq!(a.ax_press("First"), Ok(()));
        assert_eq!(first.peek(), 1);
        assert_eq!(second.peek(), 1);
    });
}

struct ScopedBinding {
    timer: Signal<Option<std::rc::Rc<openapp_widget::TimerHandle>>>,
    fired: Signal<bool>,
}
impl openapp_widget::Renderable for ScopedBinding {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for ScopedBinding {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 32.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::Button)
                .with_name(Some("Scoped binding".to_string())),
        )
    }
    fn accessibility_actions(&self, target: AxActionTarget) -> openapp_widget::AxActionTable<'_> {
        if target != AxActionTarget::Node {
            return Default::default();
        }
        openapp_widget::AxActionTable::default().click(|ctx| {
            assert!(
                openapp_widget::build_arena::current_build_arena().is_some(),
                "AX binding needs the real build scope"
            );
            assert!(
                openapp_widget::animation::current_animation_registry_len_for_test().is_some(),
                "AX binding needs the window animation scope"
            );
            assert_eq!(openapp_widget::window_size().peek().width, 360.0);
            let fired = self.fired.clone();
            self.timer
                .set(Some(std::rc::Rc::new(openapp_widget::timeout(
                    std::time::Duration::from_secs(1),
                    move || fired.set(true),
                ))));
            // Preserve the AX completion and receiving build scopes through the point-context request.
            ctx.present_context_popup(openapp_widget::ContextPopup::new(
                openapp_geo::Point::new(10.0, 10.0),
                |_| openapp_widgets::column().child(openapp_widgets::text("Scoped popup")),
            ));
        })
    }
}
#[test]
fn an_ax_binding_has_live_build_animation_timer_and_window_size_scopes() {
    on_main(|| {
        let fired = Signal::new(false);
        let timer = Signal::new_shared_payload(None);
        let mut h = mount(ScopedBinding {
            timer,
            fired: fired.clone(),
        });
        assert_eq!(h.ax_press("Scoped binding"), Ok(()));
        let window = h.window_id();
        assert!(h.app().runtime(window).unwrap().popup_stack_depth() > 0);
        assert!(!fired.peek());
        h.advance(std::time::Duration::from_secs(2));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            fired.peek(),
            "the binding's timer belongs to this harness clock"
        );
    });
}

struct CountingTree {
    notifier: openapp_model::TreeNotifier,
    child_reads: Signal<usize>,
}
impl openapp_model::TreeNavigation for CountingTree {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: u32) -> openapp_model::TreeChildren<u32> {
        self.child_reads.set(self.child_reads.peek() + 1);
        openapp_model::TreeChildren::dense(if id < 63 { vec![id + 1] } else { vec![] })
    }
}
impl openapp_model::ModelPublisher for CountingTree {
    type Change = openapp_model::TreeChange;
    fn notifier(&self) -> openapp_model::TreeNotifier {
        self.notifier.clone()
    }
}
impl openapp_model::TreeModel for CountingTree {
    type Item = String;
    fn parent_untracked(&self, id: u32) -> Option<u32> {
        id.checked_sub(1)
    }
    fn item_untracked(&self, id: u32) -> Option<String> {
        (id < 64).then(|| format!("node {id}"))
    }
    fn is_expandable_untracked(&self, id: u32) -> bool {
        id < 63
    }
}
#[test]
fn publishing_item_bindings_does_not_rewalk_the_tree_for_each_item() {
    on_main(|| {
        let reads = Signal::new(0usize);
        let tree = openapp_widgets::tree(
            CountingTree {
                notifier: Default::default(),
                child_reads: reads.clone(),
            },
            openapp_widgets::TreeCell::display,
        )
        .expanded(Signal::new((0..64).collect()))
        .accessibility_label("Counting tree");
        let h = mount(tree);
        reads.set(0);
        let update = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree()
            .into_accesskit();
        assert_eq!(
            update
                .nodes
                .iter()
                .filter(|(_, node)| node.position_in_set().is_some())
                .count(),
            64
        );
        assert!(reads.peek() <= 128, "binding publication must use the existing projection, not a DFS per item: {} child reads for 64 items", reads.peek());
    });
}
