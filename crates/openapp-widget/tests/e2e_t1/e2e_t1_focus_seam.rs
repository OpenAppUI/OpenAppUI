//! **Card T1 — A1-04(ii): an inbound AccessKit `Action::Focus` moves the focus
//! pointer via a BARE `FocusManager::focus()`, outside the transition choke
//! point.** The tick inbound-action loop (`runtime.rs:18846-18856`) runs
//! `self.focus.focus(WidgetHandle::from_id(target_id))` directly — bypassing
//! `apply_focus_transition_pseudo_state` (`runtime.rs:11350-11420`), the ONLY
//! setter of the `:focus` pseudo bit + caret arm + paint/AX-dirty +
//! `focus_changed_this_frame`. So a VoiceOver / Accessibility-Inspector "focus"
//! action moves focus but paints no ring, arms no caret, and never republishes
//! the AX tree that frame.
//!
//! # Driven through the real stack
//!
//! Focus is delivered by enqueuing a real `accesskit::ActionRequest` on the
//! production `ActionRequestRouter` and draining it through `Runtime::tick`'s
//! inbound-action step — never `Widget::handle`. Observables: the production
//! `FocusManager::focused()` and the arena's `pseudo_state_bits`.
//!
//! # Teeth (self-contained discrimination)
//!
//! The GREEN half of the assertion proves the action was HONORED —
//! `focused()` moves to the target, so the inbound-focus code path definitely
//! ran. The RED half is that the SAME frame left the target's `:focus` pseudo
//! bit unset. A focus that moved the pointer but set no bit is exactly the
//! defect; a vacuous test could not also show the pointer moving.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::pseudo;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Runtime, Widget};

use crate::harness::on_main;

struct AxButton {
    label: &'static str,
    handled: Rc<Cell<bool>>,
}
impl Renderable for AxButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AxButton {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.handled.set(true);
        EventResult::Handled
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.label.to_string())))
    }
}

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

fn node_id_for(id: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(id.raw().get())
}
fn win(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}
fn tick(runtime: &mut Runtime) {
    let mut painter = openapp_paint::test_support::MockPainter::default();
    runtime.tick(
        &[],
        Size {
            width: 300.0,
            height: 200.0,
        },
        &mut painter,
    );
}

#[test]
fn a1_04_ii_ax_focus_action_sets_the_focus_pseudo_bit() {
    on_main(|| {
        let mut runtime = Runtime::new(win(9401));
        let button_id = {
            let (id, _h) = runtime.arena_mut().insert(Box::new(AxButton {
                label: "Target",
                handled: Rc::new(Cell::new(false)),
            }));
            id
        };
        runtime.set_root(button_id);

        // Install the production action router + adapter, publish the tree.
        let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
        let router_for_test = Arc::clone(&router);
        runtime.set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
        tick(&mut runtime);

        let publication = runtime.publish_full_ax_tree();
        let node = &publication
            .nodes
            .iter()
            .find(|(id, _)| *id == node_id_for(button_id))
            .expect("actual focus target published")
            .1;
        assert!(node.supports_action(accesskit::Action::Focus));

        // Precondition: nothing focused, no :focus bit.
        assert!(
            runtime.focus().focused().is_none(),
            "precondition: no widget focused before the AX action"
        );
        assert_eq!(
            runtime.arena().pseudo_state_bits(button_id) & pseudo::FOCUS,
            0,
            "precondition: the target carries no :focus bit before the AX action"
        );

        // Deliver an inbound AccessKit Action::Focus targeting the button.
        router_for_test.at_thread_send(accesskit::ActionRequest {
            action: accesskit::Action::Focus,
            target_tree: accesskit::TreeId::ROOT,
            target_node: node_id_for(button_id),
            data: None,
        });
        assert!(
            runtime.has_pending_ax_actions(),
            "premise: the enqueued Focus action is pending before the drain frame"
        );

        // The drain frame: tick step-1a dispatches the inbound Focus action.
        tick(&mut runtime);

        // GREEN half — the action was HONORED: focus moved to the target. This
        // proves the inbound-focus code path ran (so the RED half below is not
        // vacuous).
        let focused = runtime.focus().focused().map(|h| h.id());
        assert_eq!(
            focused,
            Some(button_id),
            "the inbound AX Focus action must move the focus pointer to the target (got \
             {focused:?}); if it did not, the pseudo-bit assertion below would be vacuous"
        );

        // RED half at HEAD — the same frame left the target's :focus pseudo bit
        // unset, because the AX route called a bare FocusManager::focus outside
        // apply_focus_transition_pseudo_state.
        let bits = runtime.arena().pseudo_state_bits(button_id);
        assert_ne!(
            bits & pseudo::FOCUS,
            0,
            "A1-04(ii) BINDING: an inbound AccessKit Action::Focus moved the focus pointer to the \
             target but left its :focus pseudo bit UNSET (pseudo_state_bits & FOCUS == 0). The tick \
             inbound-action loop (runtime.rs:18846-18856) calls a bare self.focus.focus(..) outside \
             apply_focus_transition_pseudo_state — the only path that sets the :focus bit, arms the \
             caret, and marks paint/AX dirty — so VoiceOver focus moves with no ring, no caret, and \
             no AX republish that frame. (pseudo_state_bits = {bits:#010b})"
        );
    });
}
