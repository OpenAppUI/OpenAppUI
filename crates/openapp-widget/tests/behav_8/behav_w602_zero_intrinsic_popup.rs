//! A zero intrinsic axis is an empty popup extent, not a second layout engine.
use openapp_geo::{Point, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::App;
use openapp_test_worker::on_main;
use openapp_widget::{OverlayOrigin, PaintCtx, Popup, PopupAnchor, Renderable, Widget, WidgetApp};
const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};
// Heat 3 / U5-1 c — `Renderable::layout` is gone, so the legacy-layout
// counter this fixture carried ("never invoked") is structural now.
struct DeclaredLeaf {
    intrinsic: Size,
}
impl Renderable for DeclaredLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DeclaredLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(self.intrinsic))
    }
}
fn check(intrinsic: Size) {
    on_main(move || {
        let mut app = WidgetApp::new(|| WidgetApp::root(DeclaredLeaf { intrinsic: VIEW }));
        let window = app.primary_window();
        app.draw(window, &mut MockPainter::new(), VIEW);
        let popup = app.runtime_mut(window).unwrap().push_popup(
            Popup::new(DeclaredLeaf { intrinsic })
                .anchor(PopupAnchor::AtPoint(Point::new(40.0, 30.0))),
            OverlayOrigin::Window,
        );
        app.draw(window, &mut MockPainter::new(), VIEW);
        let runtime = app.runtime(window).unwrap();
        assert_eq!(runtime.popup_stack_depth(), 1, "the real popup is mounted");
        let rect = runtime
            .bounds_for_test_support()
            .get(popup.widget_id())
            .expect("popup has committed bounds");
        assert_eq!(
            rect.size, intrinsic,
            "zero is a legitimate intrinsic axis, not a fallback sentinel"
        );
    });
}
#[test]
fn zero_width_popup_uses_its_declared_intrinsic_size() {
    check(Size {
        width: 0.0,
        height: 24.0,
    });
}
#[test]
fn zero_height_popup_uses_its_declared_intrinsic_size() {
    check(Size {
        width: 80.0,
        height: 0.0,
    });
}
#[test]
fn nonempty_popup_control_uses_the_same_intrinsic_path() {
    check(Size {
        width: 80.0,
        height: 24.0,
    });
}
