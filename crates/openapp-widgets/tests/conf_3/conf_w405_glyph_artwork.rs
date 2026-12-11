//! w4-05: real raster artwork and direction contracts; no golden-byte constants.
//! OPENAPP_W405_CAPTURE_DIR + OPENAPP_W405_CAPTURE_LEG=G1|G2 opt into raw
//! RGBA/metadata exports. The entire matrix is captured before the first artwork
//! assertion. Landed tick paths and canonical chevron images share the same
//! nonempty, ink, scaling, direction, and independent overlap controls.
use openapp_geo::LayoutDirection;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_icons::OpenIcon;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform_services::{register_action, unregister_action, ActionDef, MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{GroundRole, Theme};
use openapp_widget::Widget;
use openapp_widgets_testkit::{new_skia_surface, on_main, paint_prepared_fixture, PaintFixture};

use crate::w405_glyph_capture::{image_bytes, ImageRecord as Artwork};

const W: u32 = 320;
const H: u32 = 112;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Unchecked,
    Check,
    Dash,
    MenuPlain,
    MenuCheck,
    Submenu,
    ActionSideOpening,
    CommandSideOpening,
    SubmenuDynamic,
    Number,
}
const CASES: [Case; 10] = [
    Case::Unchecked,
    Case::Check,
    Case::Dash,
    Case::MenuPlain,
    Case::MenuCheck,
    Case::Submenu,
    Case::ActionSideOpening,
    Case::CommandSideOpening,
    Case::SubmenuDynamic,
    Case::Number,
];
const COMMAND_ID: &str = "w4-05.artwork.side-opening";
fn horizontal_chevron(case: Case) -> bool {
    matches!(
        case,
        Case::Submenu | Case::ActionSideOpening | Case::CommandSideOpening | Case::SubmenuDynamic
    )
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    Base,
    Font,
    Ink,
}
const VARIANTS: [Variant; 3] = [Variant::Base, Variant::Font, Variant::Ink];
#[derive(Debug)]
struct TickArtwork {
    rect: openapp_geo::space::Rect<openapp_geo::space::Window>,
    ink: Color,
    stroke: Stroke,
    rgba: Vec<u8>,
    expected_rgba: Vec<u8>,
}
#[derive(Debug)]
struct Frame {
    case: Case,
    dark: bool,
    scale: u32,
    variant: Variant,
    direction: LayoutDirection,
    bounds: Rect,
    reflection_bounds: openapp_geo::space::Rect<openapp_geo::space::Window>,
    check_box: Option<openapp_geo::space::Rect<openapp_geo::space::Window>>,
    images: Vec<Artwork>,
    strokes: usize,
    ticks: Vec<TickArtwork>,
    fills: Vec<(openapp_geo::space::Rect<openapp_geo::space::Window>, Color)>,
    paragraphs: Vec<openapp_geo::space::Rect<openapp_geo::space::Window>>,
    visible_image_pixels: usize,
    visible_pixels_by_image: Vec<usize>,
    text_mask_pixels: usize,
    image_mask_pixels: usize,
    image_text_overlap_pixels: usize,
}
fn pixels(surface: &mut skia_safe::Surface, w: u32, h: u32) -> Vec<u8> {
    let mut rgba = vec![0; (w * h * 4) as usize];
    let info = skia_safe::ImageInfo::new(
        (w as i32, h as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut rgba, w as usize * 4, (0, 0)));
    rgba
}
struct Recorder<'a> {
    case: Case,
    tick_font: f32,
    source_boxes: Vec<Rect>,
    full: &'a mut dyn Painter,
    without_images: &'a mut dyn Painter,
    text_mask: &'a mut dyn Painter,
    image_mask: &'a mut dyn Painter,
    matrix: skia_safe::Matrix,
    stack: Vec<skia_safe::Matrix>,
    images: Vec<Artwork>,
    strokes: usize,
    ticks: Vec<TickArtwork>,
    fills: Vec<(openapp_geo::space::Rect<openapp_geo::space::Window>, Color)>,
    paragraphs: Vec<openapp_geo::space::Rect<openapp_geo::space::Window>>,
    rounded_surfaces: Vec<openapp_geo::space::Rect<openapp_geo::space::Window>>,
}
impl Recorder<'_> {
    // Apply this recorder's actual canvas CTM at the Committed→Window boundary.
    fn map(
        &self,
        r: Rect,
    ) -> (
        openapp_geo::space::Rect<openapp_geo::space::Window>,
        [(f32, f32); 4],
    ) {
        let r = skia_safe::Rect::from_xywh(r.origin.x, r.origin.y, r.size.width, r.size.height);
        let (mapped, _) = self.matrix.map_rect(r);
        (
            openapp_geo::space::Rect::new(mapped.left, mapped.top, mapped.width(), mapped.height()),
            self.matrix
                .map_rect_to_quad(r)
                .map(|p| (p.x - mapped.left, p.y - mapped.top)),
        )
    }
}
macro_rules! both {
    ($s:ident, $method:ident($($arg:expr),*)) => {{
        $s.full.$method($($arg),*);
        $s.without_images.$method($($arg),*);
    }};
}
// Observation masks receive the identical canvas stack and geometry, but
// only their own content draw. Chrome never contributes to either mask.
macro_rules! all_canvases {
    ($s:ident, $method:ident($($arg:expr),*)) => {{
        both!($s, $method($($arg),*));
        $s.text_mask.$method($($arg),*);
        $s.image_mask.$method($($arg),*);
    }};
}
impl openapp_paint::PainterSealForTest for Recorder<'_> {}
impl Painter for Recorder<'_> {
    fn save(&mut self) {
        self.stack.push(self.matrix);
        all_canvases!(self, save());
    }
    fn restore(&mut self) {
        self.matrix = self.stack.pop().expect("balanced save");
        all_canvases!(self, restore());
    }
    fn translate(&mut self, x: f32, y: f32) {
        self.matrix.pre_translate((x, y));
        all_canvases!(self, translate(x, y));
    }
    fn scale(&mut self, x: f32, y: f32) {
        self.matrix.pre_scale((x, y), None);
        all_canvases!(self, scale(x, y));
    }
    fn rotate(&mut self, r: f32) {
        self.matrix.pre_rotate(r.to_degrees(), None);
        all_canvases!(self, rotate(r));
    }
    fn clip_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        all_canvases!(self, clip_rect(r));
    }
    fn clip_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        all_canvases!(self, clip_rrect(r, radius));
    }
    fn fill_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>, p: &Paint) {
        if let Paint::Solid(c) = p {
            self.fills.push((self.map(r).0, *c));
        }
        both!(self, fill_rect(r, p));
    }
    fn fill_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
    ) {
        self.source_boxes.push(r);
        self.rounded_surfaces.push(self.map(r).0);
        both!(self, fill_rrect(r, radius, p));
    }
    fn stroke_rect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        p: &Paint,
        s: &Stroke,
    ) {
        both!(self, stroke_rect(r, p, s));
    }
    fn stroke_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
        s: &Stroke,
    ) {
        both!(self, stroke_rrect(r, radius, p, s));
    }
    fn fill_path(&mut self, path: &Path, p: &Paint) {
        both!(self, fill_path(path, p));
    }
    fn stroke_path(&mut self, path: &Path, p: &Paint, s: &Stroke) {
        // Tick paths are observed as real artwork, independently masked.
        self.strokes += 1;
        let Paint::Solid(ink) = p else {
            panic!("fixture tick must use resolved solid ink")
        };
        let rect = path.bounds().expect("tick path cannot be empty");
        // An absolute f32 path loses different low bits at different x.
        // Translation cannot recover them. Pin exact artwork independently at
        // EACH real committed placement, then separately pin box reflection.
        let expected = match self.case {
            Case::Check => {
                let box_rect = self.source_boxes[0];
                let side = box_rect.size.width;
                let point = |x, y| {
                    openapp_geo::space::Point::new(
                        box_rect.origin.x + side * x,
                        box_rect.origin.y + side * y,
                    )
                };
                openapp_paint::PathBuilder::new()
                    .move_to(point(0.25, 0.55))
                    .line_to(point(0.44, 0.71))
                    .line_to(point(0.76, 0.29))
                    .build()
            }
            Case::MenuCheck => {
                let cx = rect.origin.x + rect.size.width * 0.5;
                let cy = rect.origin.y + rect.size.height * 0.5;
                let w = self.tick_font * 0.72;
                let h = self.tick_font * 0.52;
                openapp_paint::PathBuilder::new()
                    .move_to(openapp_geo::space::Point::new(cx - w * 0.5, cy - h * 0.16))
                    .line_to(openapp_geo::space::Point::new(
                        cx - w * 0.5 + w * 0.30,
                        cy + h * 0.5,
                    ))
                    .line_to(openapp_geo::space::Point::new(cx + w * 0.5, cy - h * 0.5))
                    .build()
            }
            _ => panic!("unexpected stroked artwork"),
        };
        self.ticks.push(TickArtwork {
            rect: self.map(rect).0,
            ink: *ink,
            stroke: *s,
            rgba: tick_raster(path, p, s),
            expected_rgba: tick_raster(&expected, p, s),
        });
        self.full.stroke_path(path, p, s);
        self.image_mask.stroke_path(path, p, s);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        p: &Paint,
    ) {
        both!(self, fill_circle(center, radius, p));
    }
    fn draw_paragraph(
        &mut self,
        p: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let size = p.intrinsic_size();
        self.paragraphs.push(
            self.map(openapp_geo::space::Rect::new(
                origin.x,
                origin.y,
                size.width,
                size.height,
            ))
            .0,
        );
        both!(self, draw_paragraph(p, origin));
        self.text_mask.draw_paragraph(p, origin);
    }
    fn draw_image(
        &mut self,
        image: &Image,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let (rect, quad) = self.map(r);
        self.images.push(Artwork {
            rect,
            local_quad: quad,
            width: image.width(),
            height: image.height(),
            rgba: image_bytes(image),
        });
        self.full.draw_image(image, r);
        self.image_mask.draw_image(image, r);
    }
    fn push_layer(&mut self, opacity: f32) {
        self.stack.push(self.matrix);
        all_canvases!(self, push_layer(opacity));
    }
    fn pop_layer(&mut self) {
        self.matrix = self.stack.pop().expect("balanced layer");
        all_canvases!(self, pop_layer());
    }
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        both!(self, draw_shadow(path, shadow));
    }

    fn fill_rect_effect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        p: &openapp_paint::EffectParams,
    ) {
        both!(self, fill_rect_effect(r, p));
    }
}
fn tick_raster(path: &Path, paint: &Paint, stroke: &Stroke) -> Vec<u8> {
    use openapp_paint::Painter;
    let rect = path.bounds().expect("recorded stroke has geometry");
    let pad = stroke.width.max(1.0) * 2.0 + 2.0;
    let width = ((rect.size.width + pad * 2.0) * 4.0).ceil() as u32;
    let height = ((rect.size.height + pad * 2.0) * 4.0).ceil() as u32;
    let mut surface = openapp_widgets_testkit::new_skia_surface(width, height);
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.scale(4.0, 4.0);
    painter.translate(pad - rect.origin.x, pad - rect.origin.y);
    painter.stroke_path(path, paint, stroke);
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut rgba = vec![0; (width * height * 4) as usize];
    assert!(surface.read_pixels(&info, &mut rgba, width as usize * 4, (0, 0)));
    assert!(
        rgba.chunks_exact(4).any(|pixel| pixel[3] != 0),
        "stroke must contribute actual ink"
    );
    rgba
}
fn theme(dark: bool, variant: Variant) -> Theme {
    let mut t = if dark { Theme::dark() } else { Theme::light() };
    if variant == Variant::Font {
        for value in [
            &mut t.type_scale.caption,
            &mut t.type_scale.small,
            &mut t.type_scale.body,
            &mut t.type_scale.title,
            &mut t.type_scale.heading,
        ] {
            *value *= 1.5;
        }
    }
    if variant == Variant::Ink {
        // Deliberately different role inks expose accidental sharing/frozen tint.
        t.on_primary = Color::rgb(237, 61, 133);
        t.on_background = Color::rgb(31, 153, 91);
        t.on_secondary = Color::rgb(51, 113, 229);
    }
    t
}
fn build(case: Case) -> Box<dyn Widget> {
    match case {
        Case::Unchecked | Case::Check | Case::Dash => Box::new(openapp_widgets::checkbox("Widget label", Signal::new(match case {
                Case::Check => openapp_widgets::TriState::On,
                Case::Dash => openapp_widgets::TriState::Indeterminate,
                _ => openapp_widgets::TriState::Off,
            }))),
        Case::MenuPlain | Case::MenuCheck => Box::new(openapp_widgets::menu(vec![
            MenuItem::item("Widget label", None, "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w405_glyph_artwork.rs:226", openapp_signals::Event::new()).checked(Signal::new(case == Case::MenuCheck))])),
        Case::Submenu => Box::new(openapp_widgets::menu(vec![MenuItem::submenu(MenuDef::new("Widget label",
            vec![MenuItem::item("Child", None, "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w405_glyph_artwork.rs:228", openapp_signals::Event::new())]))])),
        Case::ActionSideOpening => Box::new(openapp_widgets::menu(vec![
            MenuItem::item("Widget label", None, "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w405_glyph_artwork.rs:230", openapp_signals::Event::new()).side_opening()])),
        Case::CommandSideOpening => Box::new(openapp_widgets::menu(vec![
            MenuItem::command(COMMAND_ID).side_opening()])),
        Case::SubmenuDynamic => Box::new(openapp_widgets::menu(vec![MenuItem::submenu_dynamic(
            "Widget label", Signal::new_shared_payload(vec![MenuItem::item("Child", None, "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w405_glyph_artwork.rs:234", openapp_signals::Event::new())]))])),
        Case::Number => Box::new(openapp_widgets::number_field(Signal::new(Some(17_i32)))),
    }
}
fn export(frame: &Frame, full: &[u8], without: &[u8], text_mask: &[u8], image_mask: &[u8]) {
    let Some(root) = std::env::var_os("OPENAPP_W405_CAPTURE_DIR") else {
        return;
    };
    let leg =
        std::env::var("OPENAPP_W405_CAPTURE_LEG").expect("capture requires explicit G1 or G2 leg");
    assert!(
        matches!(leg.as_str(), "G1" | "G2"),
        "capture leg must be G1 or G2"
    );
    let dir = std::path::PathBuf::from(root).join(leg);
    std::fs::create_dir_all(&dir).unwrap();
    let name = format!(
        "{:?}-{}-{}x-{:?}-{:?}",
        frame.case,
        if frame.dark { "dark" } else { "light" },
        frame.scale,
        frame.variant,
        frame.direction
    );
    std::fs::write(dir.join(format!("{name}.rgba")), full).unwrap();
    std::fs::write(dir.join(format!("{name}.without-images.rgba")), without).unwrap();
    std::fs::write(dir.join(format!("{name}.text-mask.rgba")), text_mask).unwrap();
    std::fs::write(dir.join(format!("{name}.image-mask.rgba")), image_mask).unwrap();
    fn rect<S>(r: openapp_geo::space::Rect<S>) -> [f32; 4] {
        [r.origin.x, r.origin.y, r.size.width, r.size.height]
    }
    for (i, image) in frame.images.iter().enumerate() {
        std::fs::write(dir.join(format!("{name}.image-{i}.rgba")), &image.rgba).unwrap();
    }
    let metadata = serde_json::json!({
        "case": format!("{:?}", frame.case), "theme": if frame.dark { "dark" } else { "light" },
        "scale": frame.scale, "variant": format!("{:?}", frame.variant), "direction": format!("{:?}", frame.direction),
        "width": W * frame.scale, "height": H * frame.scale, "format": "RGBA8888 unpremultiplied",
        "logical_bounds": rect(frame.bounds), "reflection_bounds": rect(frame.reflection_bounds),
        "stroke_path_ops": frame.strokes,
        "mask_semantics": "images and stroked ticks; independent text mask",
        "ticks": frame.ticks.iter().map(|t| serde_json::json!({"rect":rect(t.rect), "ink":format!("{:?}",t.ink), "stroke":format!("{:?}",t.stroke)})).collect::<Vec<_>>(),
        "visible_image_pixels": frame.visible_image_pixels, "visible_pixels_by_image": frame.visible_pixels_by_image,
        "text_mask_pixels": frame.text_mask_pixels, "image_mask_pixels": frame.image_mask_pixels,
        "image_text_overlap_pixels": frame.image_text_overlap_pixels,
        "images": frame.images.iter().map(|i| serde_json::json!({"rect":rect(i.rect), "local_quad":i.local_quad,
            "width":i.width, "height":i.height})).collect::<Vec<_>>(),
        "paragraphs": frame.paragraphs.iter().copied().map(rect).collect::<Vec<_>>()
    });
    std::fs::write(
        dir.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&metadata).unwrap(),
    )
    .unwrap();
}
fn capture(
    case: Case,
    dark: bool,
    scale: u32,
    variant: Variant,
    direction: LayoutDirection,
) -> Frame {
    let t = theme(dark, variant);
    let fixture = PaintFixture::new(&t)
        .scale_factor(scale as f32)
        .direction(direction)
        .inherited(|s| {
            if variant == Variant::Font {
                s.font_family = "monospace".into();
            }
        });
    let widget = build(case);
    let bounds = openapp_geo::space::Rect::new(24.0, 24.0, 272.0, 56.0);
    let surface = || {
        let mut s = new_skia_surface(W * scale, H * scale);
        let c = t.background;
        s.canvas()
            .clear(skia_safe::Color::from_argb(c.a(), c.r(), c.g(), c.b()));
        s
    };
    let mut full = build_test_painter(surface());
    let mut without = build_test_painter(surface());
    let mask_surface = || {
        let mut s = new_skia_surface(W * scale, H * scale);
        s.canvas().clear(skia_safe::Color::TRANSPARENT);
        s
    };
    let mut text_mask = build_test_painter(mask_surface());
    let mut image_mask = build_test_painter(mask_surface());
    // Physical scale belongs to the backend; recorder coordinates stay logical.
    full.scale(scale as f32, scale as f32);
    without.scale(scale as f32, scale as f32);
    text_mask.scale(scale as f32, scale as f32);
    image_mask.scale(scale as f32, scale as f32);
    let mut recorder = Recorder {
        case,
        tick_font: t.type_scale.small,
        source_boxes: Vec::new(),
        full: &mut full,
        without_images: &mut without,
        text_mask: &mut text_mask,
        image_mask: &mut image_mask,
        matrix: skia_safe::Matrix::new_identity(),
        stack: Vec::new(),
        images: Vec::new(),
        strokes: 0,
        ticks: Vec::new(),
        fills: Vec::new(),
        paragraphs: Vec::new(),
        rounded_surfaces: Vec::new(),
    };
    paint_prepared_fixture((widget.as_ref(), bounds, &fixture), &mut recorder);
    assert!(
        recorder.stack.is_empty(),
        "paint must balance transforms/layers"
    );
    // Detached Menu resolves a 200 px panel inside the requested viewport.
    // Its actual panel is the reflection frame; using the outer viewport
    // would diagnose a correct 200 px reflection as a 72 px displacement.
    let reflection_bounds =
        if matches!(case, Case::MenuPlain | Case::MenuCheck) || horizontal_chevron(case) {
            assert_eq!(
                recorder.rounded_surfaces.len(),
                1,
                "menu fixture must paint one panel"
            );
            recorder.rounded_surfaces[0]
        } else {
            recorder.map(bounds).0
        };
    let check_box = (case == Case::Check).then(|| recorder.rounded_surfaces[0]);
    let mut frame = Frame {
        case,
        dark,
        scale,
        variant,
        direction,
        bounds,
        reflection_bounds,
        check_box,
        images: recorder.images,
        strokes: recorder.strokes,
        ticks: recorder.ticks,
        fills: recorder.fills,
        paragraphs: recorder.paragraphs,
        visible_image_pixels: 0,
        visible_pixels_by_image: Vec::new(),
        text_mask_pixels: 0,
        image_mask_pixels: 0,
        image_text_overlap_pixels: 0,
    };
    let full = pixels(&mut drain_test_painter(full).unwrap(), W * scale, H * scale);
    let without = pixels(
        &mut drain_test_painter(without).unwrap(),
        W * scale,
        H * scale,
    );
    let text_mask = pixels(
        &mut drain_test_painter(text_mask).unwrap(),
        W * scale,
        H * scale,
    );
    let image_mask = pixels(
        &mut drain_test_painter(image_mask).unwrap(),
        W * scale,
        H * scale,
    );
    frame.text_mask_pixels = text_mask.chunks_exact(4).filter(|p| p[3] != 0).count();
    frame.image_mask_pixels = image_mask.chunks_exact(4).filter(|p| p[3] != 0).count();
    frame.image_text_overlap_pixels = alpha_mask_overlap(&text_mask, &image_mask);
    frame.visible_pixels_by_image = vec![0; frame.images.len()];
    for (i, (a, b)) in full
        .chunks_exact(4)
        .zip(without.chunks_exact(4))
        .enumerate()
    {
        if a == b {
            continue;
        }
        frame.visible_image_pixels += 1;
        let x = (i % (W * scale) as usize) as f32 / scale as f32;
        let y = (i / (W * scale) as usize) as f32 / scale as f32;
        let pixel = openapp_geo::space::Rect::new(x, y, 1.0 / scale as f32, 1.0 / scale as f32);
        for (count, image) in frame.visible_pixels_by_image.iter_mut().zip(&frame.images) {
            if image.rect.intersection(pixel).is_some() {
                *count += 1;
            }
        }
    }
    export(&frame, &full, &without, &text_mask, &image_mask);
    frame
}
// Transparent, independently rendered RGBA8888 Unpremul masks. This is
// exact coverage intersection (alpha > 0), not a color/background heuristic:
// opaque same-color overdraw is a collision even when full pixels do not change.
fn alpha_mask_overlap(text: &[u8], images: &[u8]) -> usize {
    assert_eq!(text.len(), images.len());
    assert_eq!(text.len() % 4, 0);
    text.chunks_exact(4)
        .zip(images.chunks_exact(4))
        .filter(|(label, glyph)| label[3] != 0 && glyph[3] != 0)
        .count()
}

#[test]
fn independent_alpha_masks_detect_opaque_same_color_overlap() {
    let text = [0, 0, 0, 255, 0, 0, 0, 0];
    // Both operations paint the same fully opaque black: a full/without-images
    // RGB difference would be zero, but the independent masks must fail.
    assert_eq!(alpha_mask_overlap(&text, &text), 1);
    let separated = [0, 0, 0, 0, 0, 0, 0, 255];
    assert_eq!(alpha_mask_overlap(&text, &separated), 0);
    let partial = [255, 0, 255, 1, 0, 0, 0, 0];
    assert_eq!(
        alpha_mask_overlap(&partial, &partial),
        1,
        "even one-level alpha coverage counts; no AA tolerance"
    );
    let transparent = [255, 255, 255, 0, 255, 255, 255, 0];
    assert_eq!(
        alpha_mask_overlap(&text, &transparent),
        0,
        "RGB data in transparent pixels is not painted coverage"
    );
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.001
}
fn same_rect<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>) -> bool {
    close(a.origin.x, b.origin.x)
        && close(a.origin.y, b.origin.y)
        && close(a.size.width, b.size.width)
        && close(a.size.height, b.size.height)
}
fn artwork(frame: &Frame) -> Vec<(OpenIcon, Color)> {
    let t = theme(frame.dark, frame.variant);
    match frame.case {
        Case::Check | Case::MenuCheck => Vec::new(),
        Case::Submenu
        | Case::ActionSideOpening
        | Case::CommandSideOpening
        | Case::SubmenuDynamic => vec![(OpenIcon::ChevronRight, t.on_background)],
        Case::Number => {
            let c = openapp_style::defaults::muted_ink(&t, GroundRole::Secondary).resolve(&t);
            vec![(OpenIcon::ChevronUp, c), (OpenIcon::ChevronDown, c)]
        }
        _ => Vec::new(),
    }
}
fn assert_artwork(frame: &Frame) {
    let expected = artwork(frame);
    let tick = matches!(frame.case, Case::Check | Case::MenuCheck);
    assert!(
        frame.text_mask_pixels > 0,
        "{:?}: fixture label must paint actual ink",
        frame.case
    );
    assert_eq!(
        frame.image_mask_pixels > 0,
        tick || !expected.is_empty(),
        "{:?}: image coverage must match its declared artwork",
        frame.case
    );
    assert_eq!(
        frame.images.len(),
        expected.len(),
        "{:?} {:?} {:?} {}x dark={}: missing/extra image artwork",
        frame.case,
        frame.variant,
        frame.direction,
        frame.scale,
        frame.dark
    );
    assert_eq!(
        frame.strokes,
        usize::from(tick),
        "{:?}: missing/extra tick paths",
        frame.case
    );
    assert_eq!(frame.ticks.len(), usize::from(tick));
    if tick {
        let mark = &frame.ticks[0];
        let t = theme(frame.dark, frame.variant);
        assert_eq!(
            mark.ink,
            if frame.case == Case::Check {
                t.on_primary
            } else {
                t.on_background
            }
        );
        assert_eq!(mark.stroke.cap, openapp_paint::StrokeCap::Round);
        assert_eq!(mark.stroke.join, openapp_paint::StrokeJoin::Round);
        assert!(
            frame.visible_image_pixels > 0,
            "tick must contribute visible native pixels"
        );
        assert!(mark.rgba.chunks_exact(4).any(|p| p[3] != 0));
        assert_eq!(
            mark.rgba, mark.expected_rgba,
            "{:?}: actual path must match independent exact placed artwork",
            frame.case
        );
        if frame.case == Case::MenuCheck {
            assert_eq!(mark.stroke.width, 1.1);
            assert!(close(mark.rect.size.width, t.type_scale.small * 0.72));
            assert!(close(mark.rect.size.height, t.type_scale.small * 0.52));
        } else {
            let box_rect = frame.check_box.expect("actual Checkbox box");
            assert!(close(
                mark.stroke.width,
                (box_rect.size.width * 0.14).max(1.5)
            ));
            assert!(close(mark.rect.size.width, box_rect.size.width * 0.51));
            assert!(close(mark.rect.size.height, box_rect.size.height * 0.42));
        }
    }
    if horizontal_chevron(frame.case) {
        assert_eq!(
            frame.paragraphs.len(),
            1,
            "{:?}: only the row label is text",
            frame.case
        );
    }
    if !expected.is_empty() {
        assert!(
            frame.visible_image_pixels > 0 && frame.visible_pixels_by_image.iter().all(|n| *n > 0),
            "{:?}: an artwork destination has no visible image contribution",
            frame.case
        );
    }
    for (image, (glyph, ink)) in frame.images.iter().zip(expected) {
        assert!(
            image.rgba.chunks_exact(4).any(|px| px[3] != 0),
            "missing decoded artwork"
        );
        assert!(
            image.rect.origin.x.is_finite()
                && image.rect.origin.y.is_finite()
                && image.rect.size.width.is_finite()
                && image.rect.size.width > 0.0
                && close(image.rect.size.width, image.rect.size.height),
            "glyph destination must be a finite square"
        );
        image.assert_canonical(glyph, image.rect.size.width, frame.scale as f32, ink);
    }
}
#[test]
fn glyph_artwork_preserves_direction_ink_size_dash_and_gutters() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let _ = openapp_style::AccessibilityPreferences::signal();
        // A registered, enabled Command reaches the live row-ink route rather
        // than the unresolved-command diagnostic/disabled-ink fallback.
        register_action(ActionDef::new(COMMAND_ID, "Widget label"));
        let mut frames = Vec::new();
        for dark in [false, true] {
            for scale in [1, 2] {
                for variant in VARIANTS {
                    for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                        for case in CASES {
                            frames.push(capture(case, dark, scale, variant, direction));
                        }
                    }
                }
            }
        }
        unregister_action(&COMMAND_ID.into());
        assert_eq!(
            frames.len(),
            240,
            "the complete G1/G2 matrix must be captured before assertions"
        );
        // Deliberately after ALL exports: old strokes generate complete G1 then fail here.
        for frame in &frames {
            assert_artwork(frame);
        }
        let overlaps: Vec<_> = frames
            .iter()
            .filter(|f| f.image_text_overlap_pixels != 0)
            .map(|f| {
                format!(
                    "{:?}-{}-{}x-{:?}-{:?}: {} image pixels overlap label ink",
                    f.case,
                    if f.dark { "dark" } else { "light" },
                    f.scale,
                    f.variant,
                    f.direction,
                    f.image_text_overlap_pixels
                )
            })
            .collect();
        assert!(
            overlaps.is_empty(),
            "independent glyph/label alpha masks overlap:\n{}",
            overlaps.join("\n")
        );
        let find = |case, dark, scale, variant, direction| {
            frames
                .iter()
                .find(|f| {
                    f.case == case
                        && f.dark == dark
                        && f.scale == scale
                        && f.variant == variant
                        && f.direction == direction
                })
                .unwrap()
        };
        for dark in [false, true] {
            for scale in [1, 2] {
                for variant in VARIANTS {
                    for case in CASES {
                        let ltr = find(case, dark, scale, variant, LayoutDirection::Ltr);
                        let rtl = find(case, dark, scale, variant, LayoutDirection::Rtl);
                        assert!(
                            same_rect(ltr.reflection_bounds, rtl.reflection_bounds),
                            "{case:?}: direction must preserve the actual component bounds"
                        );
                        for (a, b) in ltr.images.iter().zip(&rtl.images) {
                            assert!(
                                same_rect(
                                    reflected_rect_oracle(
                                        LayoutDirection::Rtl,
                                        ltr.reflection_bounds,
                                        a.rect
                                    ),
                                    b.rect
                                ),
                                "{case:?}: artwork rect must reflect"
                            );
                            assert_eq!(
                                a.rgba, b.rgba,
                                "{case:?}: source image bytes must be direction-invariant"
                            );
                            for ((ax, ay), (bx, by)) in a.local_quad.iter().zip(&b.local_quad) {
                                let expected_x = if horizontal_chevron(case) {
                                    a.rect.size.width - ax
                                } else {
                                    *ax
                                };
                                assert!(
                                    close(expected_x, *bx) && close(*ay, *by),
                                    "{case:?}: local image orientation is wrong"
                                );
                            }
                        }
                        if matches!(case, Case::Check | Case::MenuCheck) {
                            let (a, b) = (&ltr.ticks[0], &rtl.ticks[0]);
                            // Both directions passed exact placed-artwork raster equality
                            // above; only the component placement reflects, never the tick.
                            if case == Case::Check {
                                // The tick is asymmetric inside its box: reflect the component,
                                // not the content's own tight path bounds.
                                let (a_box, b_box) =
                                    (ltr.check_box.unwrap(), rtl.check_box.unwrap());
                                assert!(same_rect(
                                    reflected_rect_oracle(
                                        LayoutDirection::Rtl,
                                        ltr.reflection_bounds,
                                        a_box
                                    ),
                                    b_box
                                ));
                                assert!(close(
                                    a.rect.origin.x - a_box.origin.x,
                                    b.rect.origin.x - b_box.origin.x
                                ));
                                assert!(close(
                                    a.rect.origin.y - a_box.origin.y,
                                    b.rect.origin.y - b_box.origin.y
                                ));
                            } else {
                                assert!(same_rect(
                                    reflected_rect_oracle(
                                        LayoutDirection::Rtl,
                                        ltr.reflection_bounds,
                                        a.rect
                                    ),
                                    b.rect
                                ));
                            }
                        }
                        if case == Case::Number {
                            assert_eq!(ltr.images.len(), 2);
                            assert!(
                                ltr.images[0].rect.origin.y < ltr.images[1].rect.origin.y,
                                "up must remain above down"
                            );
                            assert_ne!(
                                ltr.images[0].rgba, ltr.images[1].rgba,
                                "both arrows cannot be the same artwork"
                            );
                        }
                        if case == Case::Dash {
                            let ink = theme(dark, variant).on_primary;
                            let bars: Vec<_> = ltr
                                .fills
                                .iter()
                                .filter(|(r, c)| *c == ink && r.size.width > 3.0 * r.size.height)
                                .collect();
                            let reflected: Vec<_> = rtl
                                .fills
                                .iter()
                                .filter(|(r, c)| *c == ink && r.size.width > 3.0 * r.size.height)
                                .collect();
                            assert_eq!(
                                bars.len(),
                                1,
                                "indeterminate must retain one visible horizontal dash"
                            );
                            assert_eq!(reflected.len(), 1);
                            assert!(bars[0].0.size.height > 0.0);
                            assert!(same_rect(
                                reflected_rect_oracle(
                                    LayoutDirection::Rtl,
                                    ltr.reflection_bounds,
                                    bars[0].0
                                ),
                                reflected[0].0
                            ));
                        }
                    }
                }
            }
        }
        for dark in [false, true] {
            for scale in [1, 2] {
                for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    for variant in VARIANTS {
                        let plain = find(Case::MenuPlain, dark, scale, variant, direction);
                        let checked = find(Case::MenuCheck, dark, scale, variant, direction);
                        assert_eq!(
                            plain.paragraphs.len(),
                            1,
                            "menu label is part of the fixture"
                        );
                        assert_eq!(
                            checked.paragraphs, plain.paragraphs,
                            "check visibility must not consume the reserved text gutter"
                        );
                        let label = plain.paragraphs[0];
                        let mark = checked.ticks[0].rect;
                        // Pin the unchanged reserved label column and actual tick center.
                        let center = mark.origin.x + mark.size.width * 0.5;
                        if direction == LayoutDirection::Ltr {
                            assert!(
                                center > checked.reflection_bounds.origin.x
                                    && center < label.origin.x,
                                "check left its leading gutter"
                            );
                        } else {
                            assert!(
                                center
                                    < checked.reflection_bounds.origin.x
                                        + checked.reflection_bounds.size.width
                                    && center > label.origin.x + label.size.width,
                                "RTL check left its leading gutter"
                            );
                        }
                    }
                    for case in [
                        Case::Check,
                        Case::MenuCheck,
                        Case::Submenu,
                        Case::ActionSideOpening,
                        Case::CommandSideOpening,
                        Case::SubmenuDynamic,
                        Case::Number,
                    ] {
                        let base = find(case, dark, scale, Variant::Base, direction);
                        let font = find(case, dark, scale, Variant::Font, direction);
                        let ink = find(case, dark, scale, Variant::Ink, direction);
                        if matches!(case, Case::Check | Case::MenuCheck) {
                            let (a, b, c) = (&base.ticks[0], &font.ticks[0], &ink.ticks[0]);
                            assert!(
                                b.rect.size.width > a.rect.size.width,
                                "{case:?}: tick ignores type ramp"
                            );
                            assert!(same_rect(a.rect, c.rect), "{case:?}: ink change moved tick");
                            assert_ne!(
                                a.rgba, c.rgba,
                                "{case:?}: changed role ink never reached tick"
                            );
                        }
                        for ((a, b), c) in base.images.iter().zip(&font.images).zip(&ink.images) {
                            assert!(
                                b.rect.size.width > a.rect.size.width,
                                "{case:?}: glyph size ignores changed type ramp"
                            );
                            assert!(
                                same_rect(a.rect, c.rect),
                                "{case:?}: an ink change moved artwork"
                            );
                            assert_ne!(
                                a.rgba, c.rgba,
                                "{case:?}: changed role ink did not reach artwork"
                            );
                        }
                    }
                }
            }
        }
    });
}

// Independent test oracle: keep expected reflection separate from production
// geometry consumers so a faulty production direction implementation cannot
// make both sides of the assertion agree. This helper never crosses spaces.
fn reflected_rect_oracle<S>(
    direction: LayoutDirection,
    region: openapp_geo::space::Rect<S>,
    mut rect: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    if direction == LayoutDirection::Rtl {
        rect.origin.x = region.origin.x
            + (region.size.width - rect.size.width - (rect.origin.x - region.origin.x));
    }
    rect
}
