//! No positional booleans or bare zoom numbers on these doors: a modal states
//! its dismissal policies by name, frame repair names what it restores, and an
//! absolute zoom is a `Zoom` after the focal point, like `zoom_at` and
//! `Viewport::zoomed_to`.

use openapp_geo::space::{Local, Point, Rect};
use openapp_geo::Size;
use openapp_platform::{repair_window_frame, FrameRepairMode};
use openapp_scene::{scene_view, SceneViewHandle, Zoom};
use openapp_signals::{Event, Signal, SignalRuntime};
use openapp_widget::{dynamic, ModalCloseNotice, ModalControl, WidgetApp};
use openapp_widgets::text;

#[test]
fn a_modal_control_names_its_policies() {
    openapp_test_worker::on_main(|| {
        let visible = Signal::new(true);
        let control = ModalControl::new(visible.clone())
            .dismiss_on_escape(false)
            .dismiss_on_outside_click(false)
            .close_notice(ModalCloseNotice::new(Event::new()))
            .initial_focus(std::rc::Rc::new(|_| None));
        assert!(control.visible_signal().peek());
        // The defaults need no arguments at all.
        let _plain = ModalControl::new(visible);
    });
}

#[test]
fn frame_repair_names_what_it_restores() {
    let monitors = [Rect::new(0.0, 0.0, 1200.0, 900.0)];
    let size = Size {
        width: 400.0,
        height: 300.0,
    };
    let saved = Some(openapp_geo::Point::new(100.0, 50.0));
    let (origin, kept) =
        repair_window_frame(saved, size, &monitors, 0, FrameRepairMode::PositionAndSize);
    assert_eq!(origin, saved);
    assert_eq!(kept, size);
    let (origin, kept) = repair_window_frame(saved, size, &monitors, 0, FrameRepairMode::SizeOnly);
    assert_eq!(origin, None, "SizeOnly never forces an origin");
    assert_eq!(kept, size);
}

#[test]
fn set_zoom_takes_the_focal_point_then_a_zoom() {
    openapp_test_worker::on_main(|| {
        let handle = SceneViewHandle::new();
        assert!(
            !handle.set_zoom(Point::<Local>::new(0., 0.), Zoom::new(2.)),
            "no view attached"
        );
        let app = {
            let handle = handle.clone();
            WidgetApp::new(move || {
                let handle = handle.clone();
                WidgetApp::root(dynamic(Signal::new(()), (), move |_: &(), _| {
                    scene_view(text("scene"), Rect::<Local>::new(0., 0., 200., 100.))
                        .with_handle(&handle)
                }))
            })
        };
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..4 {
            let _ = h.tick();
        }
        SignalRuntime::flush();
        assert!(handle.set_zoom(handle.viewport_center(), Zoom::new(2.)));
        assert_eq!(handle.viewport_peek().zoom().get(), 2.);
    });
}
