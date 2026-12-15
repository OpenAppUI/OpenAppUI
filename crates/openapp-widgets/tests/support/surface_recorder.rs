type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};
// MockPainter drops shadow paths. Preserve them locally without changing its API.
#[derive(Default)]
pub struct Recorder {
    pub mock: MockPainter,
    pub circles: Vec<(Point, f32)>,
    pub silhouettes: Vec<Path>,
    pub strokes: Vec<(Rect, f32, Paint, Stroke)>,
}
impl openapp_paint::PainterSealForTest for Recorder {}
impl Painter for Recorder {
    fn save(&mut self) {
        self.mock.save();
    }
    fn restore(&mut self) {
        self.mock.restore();
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.mock.translate(dx, dy);
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.mock.scale(sx, sy);
    }
    fn rotate(&mut self, radians: f32) {
        self.mock.rotate(radians);
    }
    fn clip_rect(&mut self, rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.mock.clip_rect(rect);
    }
    fn clip_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.mock.clip_rrect(rect, radius);
    }
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        self.mock.fill_rect(rect, paint);
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.mock.fill_rrect(rect, radius, paint);
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.mock.stroke_rect(rect, paint, stroke);
    }
    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.strokes.push((rect, radius, paint.clone(), *stroke));
        self.mock.stroke_rrect(rect, radius, paint, stroke);
    }
    fn fill_path(&mut self, path: &Path, paint: &Paint) {
        self.mock.fill_path(path, paint);
    }
    fn stroke_path(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.mock.stroke_path(path, paint, stroke);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.circles.push((center, radius));
        self.mock.fill_circle(center, radius, paint);
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.mock.draw_paragraph(paragraph, origin);
    }
    fn draw_image(
        &mut self,
        image: &Image,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.mock.draw_image(image, dst);
    }
    fn push_layer(&mut self, opacity: f32) {
        self.mock.push_layer(opacity);
    }
    fn pop_layer(&mut self) {
        self.mock.pop_layer();
    }
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        self.silhouettes.push(path.clone());
        self.mock.draw_shadow(path, shadow);
    }
}

// Compare rasterized path geometry, not Debug output or private Skia internals.
#[allow(dead_code)] // Shared by integration targets with different viewport sizes.
pub fn silhouette_pixels(path: &Path) -> Vec<u8> {
    silhouette_pixels_sized(path, 400, 300)
}
pub fn silhouette_pixels_sized(path: &Path, width: usize, height: usize) -> Vec<u8> {
    let info = ImageInfo::new(
        (width as i32, height as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut surface = surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    painter.fill_path(path, &Paint::Solid(Color::rgb(255, 255, 255)));
    let mut surface = drain_test_painter(painter).unwrap();
    let mut bytes = vec![0; width * height * 4];
    assert!(surface.read_pixels(&info, &mut bytes, width * 4, (0, 0)));
    bytes
}
