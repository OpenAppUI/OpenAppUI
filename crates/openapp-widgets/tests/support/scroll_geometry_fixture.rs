//! Native observations of a real declared viewport; no identity-space casts.
use openapp_geo::{Rect, WidgetId};
use openapp_widget::Runtime;
pub(crate) fn body(rt: &Runtime, id: WidgetId) -> Option<Rect> {
    let allocation = rt.bounds_for_test_support().get(id)?;
    let body = rt.scroll_viewport_body_for_test(id, allocation)?;
    rt.committed_rect_to_window_for_test(id, body)
}
type NativeTrackAndThumb = (Rect, Rect);
pub(crate) type NativeScrollbarSnapshot = (bool, [Option<NativeTrackAndThumb>; 2]);

pub(crate) fn bars(rt: &Runtime, id: WidgetId) -> Option<NativeScrollbarSnapshot> {
    let allocation = rt.bounds_for_test_support().get(id)?;
    let (shown, bands) = rt.scroll_viewport_bars_for_test(id, allocation)?;
    Some((
        shown,
        bands.map(|band| {
            band.map(|(track, thumb)| {
                (
                    rt.committed_rect_to_window_for_test(id, track)
                        .expect("live viewport track owner"),
                    rt.committed_rect_to_window_for_test(id, thumb)
                        .expect("live viewport thumb owner"),
                )
            })
        }),
    ))
}
