//! Selected-day identity and live override, exercised through the runtime.
#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::App as _;
use openapp_signals::Signal;
use openapp_widget::{InkSurfaceStyle, Sizable, WidgetApp};
use openapp_widgets::{calendar_view, CalendarDate};
const FIRST: Color = Color::rgb(0x12, 0xe4, 0x7b);
const SECOND: Color = Color::rgb(0xe4, 0x12, 0xb8);
fn pixels(style: Option<InkSurfaceStyle>) -> Vec<u8> {
    let app = WidgetApp::new_once(move || {
        let day = calendar_view(Signal::new(CalendarDate::from_ymd(2026, 1, 15)))
            .width(300.0)
            .height(200.0);
        WidgetApp::root(match style {
            Some(style) => day.selected_day_style(style),
            None => day,
        })
    });
    let mut h = crate::common::MountSpec::new(Size {
        width: 360.0,
        height: 240.0,
    })
    .unpainted()
    .install(app);
    h.tick();
    h.framebuffer_rgba()
}
fn count(pixels: &[u8], color: Color) -> usize {
    pixels
        .chunks_exact(4)
        .filter(|p| p[0] == color.r() && p[1] == color.g() && p[2] == color.b() && p[3] == 255)
        .count()
}
#[test]
fn an_unset_selected_day_part_is_pixel_identical_to_stock() {
    crate::common::on_main(|| assert_eq!(pixels(None), pixels(Some(InkSurfaceStyle::new()))));
}
#[test]
fn a_live_selected_day_fill_changes_in_the_one_woken_frame() {
    crate::common::on_main(|| {
        let fill = Signal::new(FIRST);
        let declaration = fill.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                calendar_view(Signal::new(CalendarDate::from_ymd(2026, 1, 15)))
                    .width(300.0)
                    .height(200.0)
                    .selected_day_style(InkSurfaceStyle::new().background(declaration)),
            )
        });
        let mut h = crate::common::MountSpec::new(Size {
            width: 360.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        h.tick();
        let initial = h.framebuffer_rgba();
        assert!(count(&initial, FIRST) > 100);
        assert_eq!(count(&initial, SECOND), 0);
        fill.set(SECOND);
        h.app_mut().about_to_wait();
        assert!(
            h.app().window_needs_redraw(h.window_id()),
            "live part write owes a frame before the tick"
        );
        h.tick();
        let actual = h.framebuffer_rgba();
        assert_eq!(count(&actual, FIRST), 0);
        assert!(count(&actual, SECOND) > 100);
        assert_eq!(
            actual,
            pixels(Some(InkSurfaceStyle::new().background(SECOND))),
            "live part equals a fresh declaration after one tick"
        );
    });
}
