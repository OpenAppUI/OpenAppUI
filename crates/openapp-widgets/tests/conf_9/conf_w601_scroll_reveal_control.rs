//! Actual mounted reveal preserves Content offsets and idle observation work.
use crate::common::on_main;
use openapp_geo::{
    space::{Committed, Content, Local, Point, Rect},
    LayoutDirection, Size,
};
use openapp_signals::ReadObserver;
use openapp_widget::{MountedNode, PaintCtx, Renderable, Widget, WidgetApp};
use std::{cell::Cell, rc::Rc};
struct ContentLeaf(Rc<Cell<Option<MountedNode>>>);
impl Renderable for ContentLeaf {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for ContentLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.0.set(Some(mount.mounted_node()));
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 600.0,
            height: 400.0,
        }))
    }
}
#[test]
fn content_reveal_live_direction_literal_offsets_and_idle_read_work() {
    on_main(|| {
        use openapp_widget::Sizable;
        let controller = openapp_widgets::ScrollController::new();
        let scroll = controller.clone();
        let owner = Rc::new(Cell::new(None));
        let sink = owner.clone();
        // The default interactive strip reserves 12px of the body; this
        // reveal-only fixture keeps its 200x100 viewport.
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                openapp_widgets::scroll_area(ContentLeaf(sink))
                    .horizontal(true)
                    .show_scrollbar(openapp_widgets::ScrollbarMode::Never)
                    .with_controller(scroll)
                    .width(200.0)
                    .height(100.0),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 200.0,
                height: 100.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            controller.content_size_signal().peek(),
            Size {
                width: 600.0,
                height: 400.0
            }
        );
        assert_eq!(
            controller.viewport_size_signal().peek(),
            Size {
                width: 200.0,
                height: 100.0
            }
        );
        let child = Rect::<Local>::new(410.0, 30.0, 40.0, 20.0);
        // The actual content owner submits Local geometry; the receiving
        // runtime owns the Content lift.
        owner.get().expect("actual content mount").reveal(child);
        h.tick();
        assert_eq!(
            controller.offset_signal().peek(),
            Point::<Content>::new(250.0, 0.0)
        );
        let observer = ReadObserver::new();
        let revision = observer.revision();
        observer.track(|| controller.offset_signal().get());
        observer.acknowledge(revision);
        for _ in 0..4 {
            assert_eq!(controller.offset_signal().peek().x, 250.0);
        }
        assert_eq!(observer.revision(), revision);
        assert!(!observer.is_dirty());
        let window = h.window_id();
        h.app_mut()
            .set_layout_direction(window, LayoutDirection::Rtl);
        owner.get().unwrap().reveal(child);
        h.tick();
        // Physical x=410,width=40 in content width600 => logical x150.
        assert_eq!(
            controller.offset_signal().peek(),
            Point::<Content>::new(150.0, 0.0)
        );
        assert!(
            observer.revision() > revision,
            "real scroll change must invalidate its reader"
        );
        h.app_mut()
            .set_layout_direction(window, LayoutDirection::Ltr);
        owner.get().unwrap().reveal(child);
        h.tick();
        assert_eq!(
            controller.offset_signal().peek(),
            Point::<Content>::new(250.0, 0.0)
        );
    });
}
