//! **Compile-pass sibling — the legitimate `WidgetId` mint path.**
//!
//! Companion to `widget_id_no_user_forge.rs`. The documented invariant
//! (ARCHITECTURE.md §3.2 L350-351) is "no PUBLIC construction" — the
//! framework still hands ids out from the widget arena. This file exercises
//! that legitimate path: `WidgetArena::insert` returns a fresh id and
//! `WidgetId::raw()` reads it. It compiles cleanly, proving the
//! `compile_fail` sibling's failure is a real "user code cannot forge"
//! property, not a trivially-uninhabitable gate.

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
fn widget_id_arena_mint_compiles_and_runs() {
    // Legitimate mint: the arena hands out the id. `raw()` reads it back.
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert(Box::new(Stub));
    let _raw = id.raw();
}
