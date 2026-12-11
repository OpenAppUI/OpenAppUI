//! Private glyph witness adapter: preserve mock chrome/text records and inspect
//! actual image bytes in RGBA8888 Unpremul. No production or testkit API.
#![allow(dead_code)]

use openapp_geo::{Point, Rect};
use openapp_icons::OpenIcon;
use openapp_paint::test_support::{build_test_painter, drain_test_painter, MockPainter};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};

#[derive(Debug)]
pub(crate) struct ImageRecord {
    pub rect: Rect,
    pub local_quad: [(f32, f32); 4],
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub(crate) fn image_bytes(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width() as i32, image.height() as i32);
    assert!(w > 0 && h > 0, "glyph image must have decoded dimensions");
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    painter.draw_image(
        image,
        openapp_geo::space::Rect::new(0.0, 0.0, w as f32, h as f32),
    );
    let mut surface = drain_test_painter(painter).unwrap();
    let mut rgba = vec![0; (w * h * 4) as usize];
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut rgba, w as usize * 4, (0, 0)));
    assert!(
        rgba.chunks_exact(4).any(|p| p[3] != 0),
        "glyph image must carry visible ink"
    );
    rgba
}

pub(crate) fn canonical_bytes(glyph: OpenIcon, side: f32, scale: f32, ink: Color) -> Vec<u8> {
    let image = openapp_icons::shared_icon(glyph)
        .rasterized_image_or_tinted(side, side, scale, openapp_paint::IconInk::inherited(ink))
        .expect("canonical glyph rasterizes");
    image_bytes(&image)
}

impl ImageRecord {
    /// The glyph box contract: a square of whole device pixels, the nearest
    /// to `side` (one fewer where a halfway centre would otherwise break the
    /// right-to-left mirror), with its origin on the device pixel grid.
    fn assert_device_aligned(&self, side: f32, scale: f32) {
        let on_grid = |v: f32| ((v * scale) - (v * scale).round()).abs() < 1e-3;
        let r = self.rect;
        assert!(
            (r.size.width - r.size.height).abs() < 1e-4,
            "glyph box {r:?} must be square"
        );
        assert!(
            on_grid(r.origin.x) && on_grid(r.origin.y) && on_grid(r.size.width),
            "glyph box {r:?} must lie on the device pixel grid at scale {scale}"
        );
        let pixels = (r.size.width * scale).round();
        let nearest = (side * scale).round().max(1.0);
        assert!(
            pixels == nearest || pixels == nearest - 1.0,
            "glyph box {r:?} must be the nearest whole device pixels to side {side}"
        );
    }
    /// The drawn glyph is the canonical asset, in the resolved ink, rasterized
    /// at its device-aligned box (see [`Self::assert_device_aligned`]), so it
    /// lands 1:1 on the device pixels.
    pub(crate) fn assert_canonical(&self, glyph: OpenIcon, side: f32, scale: f32, ink: Color) {
        self.assert_device_aligned(side, scale);
        let drawn = self.rect.size.width;
        let image = openapp_icons::shared_icon(glyph)
            .rasterized_image_or_tinted(drawn, drawn, scale, openapp_paint::IconInk::inherited(ink))
            .expect("canonical glyph rasterizes");
        assert_eq!(
            (self.width, self.height),
            (image.width(), image.height()),
            "glyph raster size"
        );
        assert_eq!(
            self.rgba,
            image_bytes(&image),
            "glyph must be the canonical asset in the resolved ink"
        );
    }
    /// The device-aligned glyph box is centred on `center` to within half a
    /// device pixel.
    pub(crate) fn assert_centered(&self, center: Point, side: f32, scale: f32) {
        self.assert_device_aligned(side, scale);
        let r = self.rect;
        let half_pixel = 0.5 / scale + 1e-4;
        for (got, want) in [
            (r.origin.x + r.size.width * 0.5, center.x),
            (r.origin.y + r.size.height * 0.5, center.y),
        ] {
            assert!(
                (got - want).abs() <= half_pixel,
                "glyph box {r:?} must be centred on {center:?} within half a device pixel"
            );
        }
    }
}

pub(crate) struct GlyphCapture {
    pub mock: MockPainter,
    pub images: Vec<ImageRecord>,
    pub image_resources: Vec<Image>,
    pub filled_paths: usize,
    matrix: skia_safe::Matrix,
    stack: Vec<skia_safe::Matrix>,
}
impl GlyphCapture {
    pub(crate) fn new() -> Self {
        Self {
            mock: MockPainter::new(),
            images: Vec::new(),
            image_resources: Vec::new(),
            filled_paths: 0,
            matrix: skia_safe::Matrix::new_identity(),
            stack: Vec::new(),
        }
    }
}
impl std::ops::Deref for GlyphCapture {
    type Target = MockPainter;
    fn deref(&self) -> &MockPainter {
        &self.mock
    }
}
impl openapp_paint::PainterSealForTest for GlyphCapture {}
impl Painter for GlyphCapture {
    fn save(&mut self) {
        self.stack.push(self.matrix);
        self.mock.save();
    }
    fn restore(&mut self) {
        self.matrix = self.stack.pop().expect("balanced glyph save");
        self.mock.restore();
    }
    fn translate(&mut self, x: f32, y: f32) {
        self.matrix.pre_translate((x, y));
        self.mock.translate(x, y);
    }
    fn scale(&mut self, x: f32, y: f32) {
        self.matrix.pre_scale((x, y), None);
        self.mock.scale(x, y);
    }
    fn rotate(&mut self, angle: f32) {
        self.matrix.pre_rotate(angle.to_degrees(), None);
        self.mock.rotate(angle);
    }
    fn clip_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.mock.clip_rect(r);
    }
    fn clip_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.mock.clip_rrect(r, radius);
    }
    fn fill_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>, p: &Paint) {
        self.mock.fill_rect(r, p);
    }
    fn fill_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
    ) {
        self.mock.fill_rrect(r, radius, p);
    }
    fn stroke_rect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        p: &Paint,
        s: &Stroke,
    ) {
        self.mock.stroke_rect(r, p, s);
    }
    fn stroke_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
        s: &Stroke,
    ) {
        self.mock.stroke_rrect(r, radius, p, s);
    }
    fn fill_path(&mut self, path: &Path, p: &Paint) {
        self.filled_paths += 1;
        self.mock.fill_path(path, p);
    }
    fn stroke_path(&mut self, path: &Path, p: &Paint, s: &Stroke) {
        self.mock.stroke_path(path, p, s);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
    ) {
        self.mock.fill_circle(center, radius, p);
    }
    fn draw_paragraph(
        &mut self,
        p: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.mock.draw_paragraph(p, origin);
    }
    fn draw_image(
        &mut self,
        image: &Image,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let source =
            skia_safe::Rect::from_xywh(r.origin.x, r.origin.y, r.size.width, r.size.height);
        let (mapped, _) = self.matrix.map_rect(source);
        self.images.push(ImageRecord {
            rect: openapp_geo::space::Rect::new(
                mapped.left,
                mapped.top,
                mapped.width(),
                mapped.height(),
            ),
            local_quad: self
                .matrix
                .map_rect_to_quad(source)
                .map(|p| (p.x - mapped.left, p.y - mapped.top)),
            width: image.width(),
            height: image.height(),
            rgba: image_bytes(image),
        });
        self.image_resources.push(image.clone());
        self.mock.draw_image(image, r);
    }
    fn push_layer(&mut self, opacity: f32) {
        self.stack.push(self.matrix);
        self.mock.push_layer(opacity);
    }
    fn pop_layer(&mut self) {
        self.matrix = self.stack.pop().expect("balanced glyph layer");
        self.mock.pop_layer();
    }
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        self.mock.draw_shadow(path, shadow);
    }

    fn fill_rect_effect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        p: &openapp_paint::EffectParams,
    ) {
        self.mock.fill_rect_effect(r, p);
    }
}

pub(crate) fn paint_into_capture(
    w: &dyn openapp_widget::Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> GlyphCapture {
    let mut capture = GlyphCapture::new();
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    openapp_widgets_testkit::paint_prepared_fixture((w, bounds, &fixture), &mut capture);
    capture
}
