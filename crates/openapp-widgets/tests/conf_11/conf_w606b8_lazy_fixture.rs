//! A fixture's insertion must establish the session its lazy children use.
use crate::common::on_main;
use openapp_widget::{ChildSlot, PaintCtx, Renderable, Widget, WidgetArena};

struct LazyComposite {
    child: ChildSlot,
}
impl Renderable for LazyComposite {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LazyComposite {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child = ChildSlot::new(openapp_widgets::column().child(openapp_widgets::container()));
        self.child.realize(arena);
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        out.extend(self.child.id());
    }
}
#[test]
fn isolated_paint_recipe_realizes_lazy_composites_in_its_own_build_session() {
    on_main(|| {
        let (arena, root) = WidgetArena::for_detached_widget_paint(
            Box::new(LazyComposite {
                child: ChildSlot::default(),
            }),
            0u16,
        );
        let mut children = Vec::new();
        arena.get(root).unwrap().children(&mut children);
        assert_eq!(children.len(), 1);
        let mut grandchildren = Vec::new();
        arena.get(children[0]).unwrap().children(&mut grandchildren);
        assert_eq!(grandchildren.len(), 1);
        assert!(
            arena.get(grandchildren[0]).is_some(),
            "the real leaf belongs to the same fixture arena"
        );
    });
}
