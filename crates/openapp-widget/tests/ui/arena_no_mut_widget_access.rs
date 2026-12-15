//! **Compile-fail witness — `WidgetArena` exposes NO mutable widget-access path.**
//!
//! ARCHITECTURE.md §3.2 L132 ("Because all three trait methods take `&self`
//! ... the runtime never needs to take widgets out of the slotmap to dispatch
//! events") + L299/L348 ("They never hold raw mutable state" / "all state
//! changes flow through signals"; "the rendering pass and the interaction
//! pass cannot alias because they don't share a mutable surface").
//!
//! The invariant has a NEGATIVE half the positive `get(&self) -> Option<&dyn
//! Widget>` accessor cannot witness: there must be NO
//! `WidgetArena::get_mut(&mut self) -> Option<&mut dyn Widget>` (or any other
//! `&mut dyn Widget` dispatch path). All observable widget state lives in
//! signals + `&self` interior-mutable sidecars, so the runtime never borrows a
//! widget mutably to dispatch.
//!
//! This file calls a hypothetical `WidgetArena::get_mut(id) -> Option<&mut dyn
//! Widget>`. Today no such method exists, so this fails to compile — the
//! `compile_fail` expectation is GREEN. The moment a maker adds a
//! mutable-access path (the documented violation), this compiles and the
//! `compile_fail` expectation flips RED, catching the regression.

use openapp_geo::Size;
use openapp_widget::{
    AccessibilityNode, PaintCtx, Renderable, Widget,
    WidgetArena, WidgetId,
};

struct Stub;

impl Renderable for Stub {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _b: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
}
impl Widget for Stub {
    fn intrinsic_size(&self, _: &openapp_widget::MeasureCtx<'_>) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _o: &mut Vec<WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }

}

fn main() {
    let mut a = WidgetArena::new();
    let (id, _h) = a.insert(Box::new(Stub));
    // FORBIDDEN mutable-access path. No such method today → does not
    // compile (compile_fail GREEN). Adding it flips the expectation RED.
    let _w: &mut dyn Widget = a.get_mut(id).unwrap();
}
