//! The platform skia feature reaches the actual native raster frame path.
#![cfg(feature = "skia")]
use openapp_geo::space::{Committed, Rect};
use openapp_geo::Size;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{headless::HeadlessHarness, App, EventResult, UiEvent, WindowId};
struct NativeFill;
impl App for NativeFill {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, p: &mut dyn Painter, size: Size) {
        p.fill_rect(
            Rect::<Committed>::new(0.0, 0.0, size.width, size.height),
            &Paint::Solid(Color::rgb(12, 34, 56)),
        );
    }
}
#[test]
fn skia_feature_produces_the_authored_native_frame_pixels() {
    openapp_test_worker::on_main(|| {
        let mut h = HeadlessHarness::new(
            NativeFill,
            Size {
                width: 16.0,
                height: 16.0,
            },
        );
        h.tick();
        let frame = h.snapshot();
        assert_eq!((frame.width(), frame.height()), (16, 16));
        assert_eq!(frame.rgba().get(0..4), Some([12, 34, 56, 255].as_slice()));
        assert!(frame
            .rgba()
            .chunks_exact(4)
            .all(|pixel| pixel == [12, 34, 56, 255]));
    });
}
