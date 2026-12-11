#![cfg(feature = "__wgpu-core")]
use openapp_geo::space::Rect;
use openapp_paint::__private::compositor::*;
use openapp_paint::{Color, Paint, Painter};

#[test]
fn viewport_recording_preserves_ui_span_order_without_initializing_a_device() {
    struct NoDevice;
    impl ViewportFactory for NoDevice {
        fn init(&self, _: &gpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
            panic!("recording must not initialize a viewport renderer")
        }
    }
    let recorder = SceneRecorder::new((16, 16), 1.);
    assert!(recorder.is_ok(), "valid recording extent must be accepted");
    let mut recorder = recorder.unwrap();
    recorder.fill_rect(
        Rect::new(0., 0., 4., 4.),
        &Paint::Solid(Color::rgb(255, 0, 0)),
    );
    draw_viewport(
        &mut recorder,
        &Viewport::new(NoDevice, Color::rgb(0, 255, 0)),
        Rect::new(4., 4., 8., 8.),
    );
    recorder.fill_rect(
        Rect::new(12., 12., 4., 4.),
        &Paint::Solid(Color::rgb(0, 0, 255)),
    );
    let recorded = recorder.finish();
    assert!(
        recorded.is_ok(),
        "mixed UI and viewport recording must succeed"
    );
    let kinds: Vec<_> = recorded
        .unwrap()
        .trace(1)
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            TraceEvent::Segment(_) => Some("ui"),
            TraceEvent::Viewport(_) => Some("viewport"),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, ["ui", "viewport", "ui"]);
}
