//! **Compile-pass sibling — the legitimate shared widget-access path.**
//!
//! Companion to `arena_no_mut_widget_access.rs`. The positive half of the
//! invariant (ARCHITECTURE.md §3.2 L132) is that widgets are reachable via a
//! SHARED borrow: `WidgetArena::get(&self) -> Option<&dyn Widget>`. This file
//! exercises that path; it compiles cleanly, proving the `compile_fail`
//! sibling's failure is the absence of a `&mut dyn Widget` path specifically
//! (not a trivially-uninhabitable gate).

use openapp_geo::Size;

use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

struct Stub;

impl Renderable for Stub {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Stub {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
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

/// Card `w5-58`: this was a trybuild compile-PASS fixture (a nested cargo
/// build per loop). It compiles with this family target and runs in-process,
/// so "it compiles and runs" is true by construction.
#[test]
fn arena_shared_widget_access_compiles_and_runs() {
    let mut a = WidgetArena::new();
    let (id, _h) = a.insert(Box::new(Stub));
    // Legitimate shared-borrow access — the only documented widget-access
    // path. Compiles cleanly.
    let _w: &dyn Widget = a.get(id).unwrap();
}
