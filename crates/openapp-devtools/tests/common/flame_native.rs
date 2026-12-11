//! Native test observations use the real mounted Flame owner and publication.
use openapp_geo::space::{Committed, Local, Point, Rect, Window};
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_widget::WidgetApp;

fn projected<S>(
    app: &WidgetApp,
    window: WindowId,
    rect: Rect<S>,
    project: impl Fn(
        &openapp_devtools::FrameFlameGraphPane,
        &openapp_widget::Frame<'_>,
        Point<S>,
    ) -> Option<Point<Window>>,
) -> Rect<Window> {
    let runtime = app.runtime(window).expect("mounted fixture runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name(
        "FrameFlameGraphPane",
    ));
    assert_eq!(
        ids.len(),
        1,
        "fixture requires exactly one Flame geometry owner"
    );
    let arena = runtime.arena();
    let widget = arena.get(ids[0]).expect("mounted pane");
    let pane = (widget as &dyn std::any::Any)
        .downcast_ref::<openapp_devtools::FrameFlameGraphPane>()
        .unwrap();
    runtime
        .with_geometry_frame_for_test(ids[0], |frame| {
            let x = rect.origin.x;
            let y = rect.origin.y;
            let w = rect.size.width;
            let h = rect.size.height;
            let corners = [
                Point::new(x, y),
                Point::new(x + w, y),
                Point::new(x, y + h),
                Point::new(x + w, y + h),
            ]
            .map(|point| project(pane, frame, point).expect("live invertible owner mapping"));
            let left = corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
            let top = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
            let right = corners
                .iter()
                .map(|p| p.x)
                .fold(f32::NEG_INFINITY, f32::max);
            let bottom = corners
                .iter()
                .map(|p| p.y)
                .fold(f32::NEG_INFINITY, f32::max);
            Rect::new(left, top, right - left, bottom - top)
        })
        .expect("live geometry registration")
}

pub fn local_rect(h: &HeadlessHarness<WidgetApp>, rect: Rect<Local>) -> Rect<Window> {
    projected(h.app(), WindowId::MAIN, rect, |pane, frame, point| {
        pane.native_point_for_test(frame, point)
    })
}
pub fn committed_rect(h: &HeadlessHarness<WidgetApp>, rect: Rect<Committed>) -> Rect<Window> {
    projected(h.app(), WindowId::MAIN, rect, |pane, frame, point| {
        pane.native_committed_point_for_test(frame, point)
    })
}

/// Explicit receiving-window variant for the multi-window dispatch fixtures.
pub fn local_rect_in(app: &WidgetApp, window: WindowId, rect: Rect<Local>) -> Rect<Window> {
    projected(app, window, rect, |pane, frame, point| {
        pane.native_point_for_test(frame, point)
    })
}
