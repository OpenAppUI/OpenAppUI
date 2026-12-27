//! **DECLARED == HANDLED invariant for the inbound accesskit action surface.**
//!
//! The P0 action-freeze fix has two halves that must stay coupled:
//!
//! 1. `openapp_a11y::ax_node_to_accesskit` DECLARES a role/state-appropriate
//!    action set (`Focus` / `Click` / `Increment` / `Decrement` / `SetValue`).
//! 2. `Runtime::tick` step-1a inbound drain HANDLES each declared action with
//!    an observable effect.
//!
//! A declared-but-unhandled action is a silently-inert AT gesture (the exact
//! regression this campaign kills); a handled action that can never be
//! declared is dead code. This file pins BOTH directions:
//!
//! * **DECLARED ⊆ {Focus, Click, Increment, Decrement, SetValue}** — the live
//!   translator, scanned across every role and every relevant state, declares
//!   NOTHING outside the set the runtime routes (band-aid-immune: the real
//!   `Node::supports_action` getter over a broad action enumeration; a stray
//!   future `add_action(ScrollUp)` with no dispatch arm would fail here).
//! * **Each declared action is HANDLED, observably** — driven end-to-end
//!   through the real runtime against a spy widget: `Click` reaches the target
//!   handler; `Focus` focuses the target; `Increment`/`Decrement`/`SetValue`
//!   reach the numeric hook. A NON-declared action (`ScrollUp`) dispatched to
//!   the same node is a NO-OP (drained, never routed) — the converse guard.
//!
//! AP#18: reverting any runtime dispatch arm (Click/Focus/Increment/Decrement/
//! SetValue) REDs the corresponding handled-direction assertion; adding a
//! stray `add_action` in the translator with no arm REDs the DECLARED-subset
//! assertion.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{
    AccessibilityNode, AxExpandAction, AxNumeric, AxRole, AxState, AxValueAction, EventCtx,
    PaintCtx, Renderable, Widget, WidgetApp,
};

// ── Singleton main-thread worker (the signal runtime is `!Send` + thread-
//    affine). Same idiom as spec_red_a11y_action_wake_gap.rs. ─────────────
use openapp_test_worker::on_main;

/// `NodeId(id) == WidgetId.raw()` — the invertible publish derivation.
fn node_id_for(id: openapp_geo::WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(id.raw().get())
}

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _u: openapp_widget::AxTreeUpdate) {}
}

fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

// ════════════════════════════════════════════════════════════════════════
// DIRECTION 1 — DECLARED ⊆ the runtime's handled set.
// ════════════════════════════════════════════════════════════════════════

/// Every accesskit action the translator could plausibly declare — a broad
/// scan superset so a stray `add_action` for anything OUTSIDE the handled set
/// is caught.
const SCANNED_ACTIONS: &[accesskit::Action] = &[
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

// All role variants are covered even though their semantic conversion owns no bindings.
fn every_role() -> [AxRole; 33] {
    [
        AxRole::Button,
        AxRole::Checkbox,
        AxRole::RadioButton,
        AxRole::TextField,
        AxRole::Slider,
        AxRole::Switch,
        AxRole::Dialog,
        AxRole::Menu,
        AxRole::MenuItem,
        AxRole::ListItem,
        AxRole::Heading,
        AxRole::Paragraph,
        AxRole::Generic,
        AxRole::Decorative,
        AxRole::Separator,
        AxRole::Splitter,
        AxRole::TabList,
        AxRole::Tab,
        AxRole::Toolbar,
        AxRole::SpinButton,
        AxRole::Navigation,
        AxRole::ComboBox,
        AxRole::ListBox,
        AxRole::ListBoxOption,
        AxRole::Tree,
        AxRole::TreeItem,
        AxRole::Alert,
        AxRole::ProgressIndicator,
        AxRole::ColorWell,
        AxRole::MultilineTextField,
        AxRole::SearchField,
        AxRole::AlertDialog,
        AxRole::Link,
    ]
}

fn numeric_state() -> AxState {
    AxState::default().with_numeric(Some(
        AxNumeric::default()
            .with_value(Some(5.0))
            .with_min(Some(0.0))
            .with_max(Some(10.0))
            .with_step(Some(1.0)),
    ))
}

#[test]
fn semantic_conversion_never_invents_a_dispatch_binding() {
    // Scan every role across the states that can unlock actions: neutral,
    // numeric-enabled, and numeric-disabled. Collect the union of declared
    // actions from the LIVE translator.
    let mut declared: Vec<accesskit::Action> = Vec::new();
    for role in every_role() {
        let states = [
            AxState::default(),
            numeric_state(),
            numeric_state().with_disabled(true),
            // Collapsible directions — `Some(false)` unlocks Expand,
            // `Some(true)` unlocks Collapse; a disabled expandable declares
            // NEITHER (the disabled early-return in `declare_inbound_actions`).
            AxState::default().with_expanded(Some(false)),
            AxState::default().with_expanded(Some(true)),
            AxState::default()
                .with_expanded(Some(false))
                .with_disabled(true),
        ];
        for state in states {
            let node = AccessibilityNode::new(role).with_state(state);
            let ak = openapp_a11y::__private::ax_node_to_accesskit(&node);
            for &action in SCANNED_ACTIONS {
                if ak.supports_action(action) && !declared.contains(&action) {
                    declared.push(action);
                }
            }
        }
    }

    // A pure semantic translator contributes no action; real binding effects
    // are pinned below through the production runtime and in the widget roster.
    assert!(
        declared.is_empty(),
        "semantic conversion invented unbound actions: {declared:?}"
    );
}

// ════════════════════════════════════════════════════════════════════════
// DIRECTION 2 — each declared action is HANDLED, observably.
// ════════════════════════════════════════════════════════════════════════

/// A Button-shaped leaf that flips a spy when its `handle()` runs (Click) and
/// is focusable (Focus).
struct ClickSpy {
    handled: Rc<Cell<bool>>,
}
impl Renderable for ClickSpy {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ClickSpy {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|_ctx| self.handled.set(true))
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.handled.set(true);
        EventResult::Handled
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("Spy".to_string())))
    }
}

/// A disclosure-shaped leaf publishing an `expanded` tri-state that records
/// every `set_accessibility_expand_action` it receives and flips its own
/// published `expanded` per the request (returns `true` — reactively handled,
/// so the runtime never falls back to click-synthesis).
struct ExpandSpy {
    log: Rc<RefCell<Vec<AxExpandAction>>>,
    expanded: Rc<Cell<bool>>,
}
impl Renderable for ExpandSpy {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ExpandSpy {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Button)
                .with_name(Some("Disc".to_string()))
                .with_state(AxState::default().with_expanded(Some(self.expanded.get()))),
        )
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default().expansion(self.expanded.get(), |action, _ctx| {
            self.log.borrow_mut().push(action);
            self.expanded.set(matches!(action, AxExpandAction::Expand));
        })
    }
}

/// A Slider-shaped leaf publishing a numeric range that records every
/// `set_accessibility_value_action` it receives.
struct NumericSpy {
    log: Rc<RefCell<Vec<AxValueAction>>>,
}
impl Renderable for NumericSpy {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NumericSpy {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Slider)
                .with_name(Some("Vol".to_string()))
                .with_value(Some("5".to_string()))
                .with_state(numeric_state()),
        )
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default().values(|action, _ctx| {
            self.log.borrow_mut().push(action);
        })
    }
}

#[test]
fn click_and_focus_reach_the_target() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let handled = Rc::new(Cell::new(false));
            let spy_handled = Rc::clone(&handled);
            let body = move || {
                WidgetApp::root(ClickSpy {
                    handled: Rc::clone(&spy_handled),
                })
            };
            let app = WidgetApp::new(body);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 200.0,
                    height: 120.0,
                };
                openapp_widget::test_support::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let router = install_at(&mut h);
            let _ = h.tick();
            let root = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .root()
                .expect("root present");
            let target = node_id_for(root);
            let publication = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let node = &publication
                .nodes
                .iter()
                .find(|(id, _)| *id == target)
                .expect("actual Click/Focus target published")
                .1;
            assert!(node.supports_action(accesskit::Action::Click));
            assert!(node.supports_action(accesskit::Action::Focus));

            // Click → the target's handler runs.
            send(&router, accesskit::Action::Click, target);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            SignalRuntime::flush();
            assert!(
                handled.get(),
                "inbound Click must reach the target widget's handle()"
            );

            // Focus → the focus manager focuses the target.
            send(&router, accesskit::Action::Focus, target);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            SignalRuntime::flush();
            let focused = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .focus()
                .focused_signal()
                .peek();
            assert_eq!(
                focused,
                Some(root),
                "inbound Focus must focus the target widget"
            );
        });
    });
}

#[test]
fn expand_and_collapse_reach_the_hook_and_republish_the_flipped_state() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let log = Rc::new(RefCell::new(Vec::new()));
            let expanded = Rc::new(Cell::new(false));
            let spy_log = Rc::clone(&log);
            let spy_expanded = Rc::clone(&expanded);
            let body = move || {
                WidgetApp::root(ExpandSpy {
                    log: Rc::clone(&spy_log),
                    expanded: Rc::clone(&spy_expanded),
                })
            };
            let app = WidgetApp::new(body);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 200.0,
                    height: 120.0,
                };
                openapp_widget::test_support::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let router = install_at(&mut h);
            let _ = h.tick();
            let root = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .root()
                .expect("root present");
            let target = node_id_for(root);

            // Collapsed → the published node DECLARES Expand (not Collapse).
            let update = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            let node = &update
                .nodes
                .iter()
                .find(|(id, _)| *id == target)
                .expect("spy node published")
                .1;
            assert!(
                node.supports_action(accesskit::Action::Expand),
                "a collapsed disclosure must DECLARE Expand"
            );
            assert!(
                !node.supports_action(accesskit::Action::Collapse),
                "a collapsed disclosure must NOT declare Collapse (the no-op direction)"
            );

            // Expand → the hook receives it, the published state flips to true.
            send(&router, accesskit::Action::Expand, target);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            SignalRuntime::flush();
            assert_eq!(
                *log.borrow(),
                vec![AxExpandAction::Expand],
                "inbound Expand must reach set_accessibility_expand_action"
            );
            assert!(
                expanded.get(),
                "the spy must have flipped its state to expanded"
            );
            let update = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree()
                .into_accesskit();
            let node = &update
                .nodes
                .iter()
                .find(|(id, _)| *id == target)
                .expect("spy node published")
                .1;
            assert_eq!(
                node.is_expanded(),
                Some(true),
                "the republished node must carry expanded=true"
            );
            assert!(
                node.supports_action(accesskit::Action::Collapse),
                "now-expanded, the node must DECLARE Collapse"
            );

            // Collapse → the hook receives it, state flips back to false.
            send(&router, accesskit::Action::Collapse, target);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            SignalRuntime::flush();
            assert_eq!(
                *log.borrow(),
                vec![AxExpandAction::Expand, AxExpandAction::Collapse],
                "inbound Collapse must reach the hook after Expand"
            );
            assert!(
                !expanded.get(),
                "the spy must have flipped its state to collapsed"
            );
        });
    });
}

#[test]
fn numeric_actions_reach_the_hook_and_nondeclared_is_a_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let log = Rc::new(RefCell::new(Vec::new()));
            let spy_log = Rc::clone(&log);
            let body = move || {
                WidgetApp::root(NumericSpy {
                    log: Rc::clone(&spy_log),
                })
            };
            let app = WidgetApp::new(body);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 200.0,
                    height: 120.0,
                };
                openapp_widget::test_support::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let router = install_at(&mut h);
            let _ = h.tick();
            let root = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .root()
                .expect("root present");
            let target = node_id_for(root);
            let publication = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let node = &publication
                .nodes
                .iter()
                .find(|(id, _)| *id == target)
                .expect("actual numeric target published")
                .1;
            for action in [
                accesskit::Action::Increment,
                accesskit::Action::Decrement,
                accesskit::Action::SetValue,
            ] {
                assert!(
                    node.supports_action(action),
                    "numeric action must actually be declared: {action:?}"
                );
            }
            assert!(!node.supports_action(accesskit::Action::ScrollUp));

            send(&router, accesskit::Action::Increment, target);
            send(&router, accesskit::Action::Decrement, target);
            router.at_thread_send(accesskit::ActionRequest {
                action: accesskit::Action::SetValue,
                target_tree: accesskit::TreeId::ROOT,
                target_node: target,
                data: Some(accesskit::ActionData::NumericValue(3.0)),
            });
            // A NON-declared action targeting the same node must be inert.
            send(&router, accesskit::Action::ScrollUp, target);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            SignalRuntime::flush();

            assert_eq!(
                *log.borrow(),
                vec![
                    AxValueAction::Increment,
                    AxValueAction::Decrement,
                    AxValueAction::SetValue(3.0),
                ],
                "Increment/Decrement/SetValue must each reach the numeric hook \
                 in order, and the non-declared ScrollUp must NOT (it would \
                 appear as an extra entry)"
            );
        });
    });
}
