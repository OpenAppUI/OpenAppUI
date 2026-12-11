//! Typed prerequisites are independent of role; no refusal enqueues an action.
use openapp_a11y::{AccessibilityNode, AxRole};
use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::Painter;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{
    App, AxHit, AxPressRefused, AxPublishedActions, AxTarget, EventResult, UiEvent, WindowId,
};
use std::num::NonZeroU64;

struct LookupOnly {
    hits: Vec<AxHit>,
}
impl App for LookupOnly {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
    fn ax_hits(&self, _: WindowId) -> Option<Vec<AxHit>> {
        Some(self.hits.clone())
    }
    // No ax_perform override: this is a non-widget app's honest default.
}
fn hit() -> AxHit {
    AxHit::new(
        AxTarget::Widget(WidgetId::from_raw(NonZeroU64::new(1).unwrap())),
        AxPublishedActions::NONE.press(),
        AccessibilityNode::new(AxRole::Button).with_name(Some("Run".into())),
        Some("Run".into()),
        Some(Rect::new(0.0, 0.0, 100.0, 30.0)),
        None,
    )
}
fn refusal(hits: Vec<AxHit>) -> Result<(), AxPressRefused> {
    HeadlessHarness::new(
        LookupOnly { hits },
        Size {
            width: 120.0,
            height: 60.0,
        },
    )
    .ax_press("Run")
}
#[test]
fn missing_name_is_no_such_name() {
    assert_eq!(refusal(Vec::new()), Err(AxPressRefused::NoSuchName));
}
#[test]
fn disabled_node_is_disabled() {
    let mut node = hit();
    node.node.state.disabled = true;
    assert_eq!(refusal(vec![node]), Err(AxPressRefused::Disabled));
}
#[test]
fn button_role_without_published_click_is_no_press_action() {
    let mut node = hit();
    node.actions = AxPublishedActions::NONE;
    assert_eq!(refusal(vec![node]), Err(AxPressRefused::NoPressAction));
}
#[test]
fn absent_empty_or_nonfinite_bounds_are_not_laid_out() {
    for bounds in [
        None,
        Some(Rect::new(0.0, 0.0, 0.0, 30.0)),
        Some(Rect::new(f32::NAN, 0.0, 100.0, 30.0)),
        Some(Rect::new(0.0, 0.0, 100.0, f32::INFINITY)),
    ] {
        let mut node = hit();
        node.bounds = bounds;
        assert_eq!(refusal(vec![node]), Err(AxPressRefused::NotLaidOut));
    }
}
#[test]
fn published_click_without_widget_router_is_no_widget_tree() {
    // A role never substitutes for the actual Click read, in either direction.
    let mut node = hit();
    node.node.role = AxRole::Heading;
    assert_eq!(refusal(vec![node]), Err(AxPressRefused::NoWidgetTree));
}
