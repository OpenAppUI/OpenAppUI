//! **Card X2 — A1-04(i): a popup body that raises a `focus_request` from its
//! key handler moves the focus pointer via a BARE `FocusManager::focus()`,
//! outside the transition choke point.** `dispatch_to_topmost_popup_body`
//! (`runtime.rs`, the popup non-spatial key route) honours the body's
//! `focus_request` with a direct `self.focus.focus(..)` and returns BEFORE the
//! generic dispatch's T3 post-dispatch focus comparison — so it never reaches
//! `apply_focus_transition_pseudo_state`, the ONLY setter of the `:focus`
//! pseudo bit + caret arm + paint/AX-dirty. A custom menu/palette body that
//! moves focus on ArrowDown therefore paints no ring and republishes no AX
//! tree that frame.
//!
//! # Driven through the real stack
//!
//! A `Popup` is pushed via the production `Runtime::push_popup` wrapper; the
//! key is delivered through `Runtime::dispatch_event(&KeyDown)` (the production
//! entry), which routes a non-Esc `KeyDown` to the topmost popup body FIRST.
//! Observables: the production `FocusManager::focused()` and the arena's
//! `pseudo_state_bits`.
//!
//! # Teeth (self-contained discrimination)
//!
//! The GREEN half proves the request was HONORED — `focused()` moves to the
//! target, so the popup-body focus route definitely ran. The RED half is that
//! the SAME dispatch left the target's `:focus` bit unset. A focus that moved
//! the pointer but set no bit is exactly the defect; a vacuous test could not
//! also show the pointer moving.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{
    pseudo, EventCtx, PaintCtx, Popup, Renderable, Runtime, Widget, WidgetHandle,
};

use crate::harness::{make_painter, on_main};

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 200.0,
};

/// A focusable leaf — the focus target the popup body points at.
struct TargetLeaf;
impl Renderable for TargetLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TargetLeaf {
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

    fn type_name(&self) -> &'static str {
        "TargetLeaf"
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

/// A popup body whose key handler raises a `focus_request` for `target` — the
/// "arrow-key nav in a custom menu/palette body" reach A1-04(i) names.
struct FocusRequestingBody {
    target: WidgetId,
}
impl Renderable for FocusRequestingBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusRequestingBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FocusRequestingBody"
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { .. } = event {
            ctx.request_focus(WidgetHandle::<dyn Widget>::from_id(self.target));
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}

fn win(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}
fn tick(runtime: &mut Runtime) {
    let mut painter = make_painter();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

#[test]
fn a1_04_i_popup_body_focus_request_sets_the_focus_pseudo_bit() {
    on_main(|| {
        let mut runtime = Runtime::new(win(9411));
        let target_id = {
            let (id, _h) = runtime.arena_mut().insert(Box::new(TargetLeaf));
            id
        };
        runtime.set_root(target_id);
        tick(&mut runtime);

        // Push a popup whose body will request focus on the target from its
        // KeyDown handler.
        let _pid = runtime.push_popup(
            Popup::new(FocusRequestingBody { target: target_id }),
            openapp_widget::OverlayOrigin::Window,
        );
        tick(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "premise: the popup is mounted (depth 1) so its body owns the key"
        );

        // Precondition: nothing focused, no :focus bit on the target.
        assert!(
            runtime.focus().focused().is_none(),
            "precondition: no widget focused before the key"
        );
        assert_eq!(
            runtime.arena().pseudo_state_bits(target_id) & pseudo::FOCUS,
            0,
            "precondition: the target carries no :focus bit before the key"
        );

        // Deliver ArrowDown through the production dispatch entry — a non-Esc
        // KeyDown routes to the topmost popup body FIRST.
        let handled = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            handled,
            EventResult::Handled,
            "premise: the popup body consumed the KeyDown (so the focus-request \
             route ran)"
        );

        // GREEN half — the request was HONORED: focus moved to the target. This
        // proves the popup-body focus route ran (so the RED half is not vacuous).
        let focused = runtime.focus().focused().map(|h| h.id());
        assert_eq!(
            focused,
            Some(target_id),
            "the popup body's focus_request must move the focus pointer to the target \
             (got {focused:?}); if it did not, the pseudo-bit assertion below would be \
             vacuous"
        );

        // RED half at HEAD — the same dispatch left the target's :focus pseudo
        // bit unset, because the popup-body route called a bare
        // FocusManager::focus outside apply_focus_transition_pseudo_state.
        let bits = runtime.arena().pseudo_state_bits(target_id);
        assert_ne!(
            bits & pseudo::FOCUS,
            0,
            "A1-04(i) BINDING: a popup body's focus_request moved the focus pointer to the \
             target but left its :focus pseudo bit UNSET (pseudo_state_bits & FOCUS == 0). \
             dispatch_to_topmost_popup_body honours the request with a bare self.focus.focus(..) \
             and returns before the T3 post-dispatch comparison — outside \
             apply_focus_transition_pseudo_state, the only path that sets the :focus bit, arms \
             the caret, and marks paint/AX dirty. (pseudo_state_bits = {bits:#010b})"
        );
    });
}
