//! Paint-time projection must not enqueue another frame.
use crate::common::RectNode;
use openapp_geo::{
    space::{Committed, Rect},
    Size,
};
use openapp_scene::SceneView;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use std::{cell::Cell, rc::Rc};

struct Projection {
    view: SceneView<RectNode>,
    paints: Rc<Cell<usize>>,
}
impl Renderable for Projection {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.paints.set(self.paints.get() + 1);
        self.view.paint_nodes(
            ctx,
            bounds,
            vec![Rc::new(RectNode::rect(5.0, 5.0, 20.0, 20.0))],
        );
    }
}
impl Widget for Projection {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.view.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.view.geometry()
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.view.mount(mount);
    }
}
#[test]
fn paint_time_projection_does_not_schedule_a_second_frame() {
    openapp_test_worker::on_main(|| {
        let paints = Rc::new(Cell::new(0));
        let mut runtime = Runtime::new(openapp_platform::WindowId::MAIN);
        let (root, _handle) = runtime.insert_dyn_scoped(Box::new(Projection {
            view: SceneView::new(),
            paints: paints.clone(),
        }));
        runtime.set_root(root);
        let mut painter = openapp_paint::test_support::MockPainter::new();
        let size = Size {
            width: 200.0,
            height: 200.0,
        };
        runtime.tick(&[], size, &mut painter);
        assert_eq!(paints.get(), 1);
        assert!(
            openapp_signals::SignalRuntime::peek_pending_widget_dirty_for(
                openapp_platform::WindowId::MAIN.raw().get()
            )
            .is_empty()
        );
        runtime.tick(&[], size, &mut painter);
        assert_eq!(paints.get(), 1, "projection must not perpetually repaint");
    });
}
