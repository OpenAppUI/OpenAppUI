use openapp_geo::space::Rect;
use openapp_paint::__private::compositor::{render_scene_for_test, SceneRecorder};
use openapp_paint::{Color, Paint, Painter};
#[path = "../../examples/support/native_log.rs"]
mod native_log;

pub fn render() -> Result<Vec<u8>, String> {
    native_log::init();
    let mut recorder = SceneRecorder::new((16, 16), 1.)?;
    recorder.fill_rect(
        Rect::new(3., 2., 8., 9.),
        &Paint::Solid(Color::rgb(255, 0, 0)),
    );
    let result = render_scene_for_test(&recorder.finish()?, Color::rgb(0, 0, 255));
    native_log::check();
    result
}

pub fn assert_pixels(bytes: &[u8]) {
    assert_eq!(bytes.len(), 16 * 16 * 4);
    let pixel = |x: usize, y: usize| &bytes[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4];
    assert_eq!(
        pixel(5, 5),
        [255, 0, 0, 255],
        "Skia's shared image must reach wgpu"
    );
    assert_eq!(
        pixel(15, 15),
        [0, 0, 255, 255],
        "untouched pixels retain the compositor clear"
    );
}
