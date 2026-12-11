//! All roster members, with no per-widget exemption list. Text is excluded by
//! Painter operation, not by masking guessed rectangles in a finished image.
use crate::common::on_main;
use crate::style_support::roster::{
    roster, Case, HorizontalKeys, InvariantStroke, KeyboardEntry, Rtl,
};
use openapp_geo::{LayoutDirection, Rect, Size};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::Accessible as _;

#[path = "../support/rtl_stroke_reference.rs"]
mod stroke_reference;
const W: i32 = 360;
const H: i32 = 262;
#[derive(Debug)]
struct ImageComponent {
    rect: Rect,
    local_quad: [(f32, f32); 4],
    bytes: Vec<u8>,
    stroke: Option<stroke_reference::Reference>,
}
#[derive(Default, Debug)]
struct PaintObservation {
    fills: Vec<(Rect, openapp_paint::Color)>,
    paragraphs: Vec<openapp_geo::Point>,
}
struct WithoutText<'a> {
    painter: &'a mut dyn Painter,
    image_indices: &'static [usize],
    image_index: usize,
    stroke_recipes: &'static [InvariantStroke],
    stroke_index: usize,
    // Still used by the roster-declared ColorWell NoneRow slash.
    separate_marks: bool,
    include_text: bool,
    last_box: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    images: Vec<ImageComponent>,
    observation: PaintObservation,
    matrix: skia_safe::Matrix,
    stack: Vec<skia_safe::Matrix>,
}
impl<'a> WithoutText<'a> {
    fn new(painter: &'a mut dyn Painter, image_indices: &'static [usize]) -> Self {
        Self {
            painter,
            image_indices,
            image_index: 0,
            stroke_recipes: &[],
            stroke_index: 0,
            separate_marks: false,
            include_text: false,
            last_box: None,
            images: Vec::new(),
            observation: PaintObservation::default(),
            matrix: skia_safe::Matrix::new_identity(),
            stack: Vec::new(),
        }
    }
    fn component(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        bytes: Vec<u8>,
    ) {
        let source =
            skia_safe::Rect::from_xywh(r.origin.x, r.origin.y, r.size.width, r.size.height);
        let (mapped, _) = self.matrix.map_rect(source);
        self.images.push(ImageComponent {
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
            bytes,
            stroke: None,
        });
    }
}
fn image_bytes(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width() as i32, image.height() as i32);
    assert!(
        w > 0 && h > 0,
        "declared artwork must be decoded and nonempty"
    );
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    painter.draw_image(
        image,
        openapp_geo::space::Rect::new(0.0, 0.0, w as f32, h as f32),
    );
    let mut surface = drain_test_painter(painter).unwrap();
    let mut bytes = vec![0; (w * h * 4) as usize];
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut bytes, w as usize * 4, (0, 0)));
    assert!(
        bytes.chunks_exact(4).any(|px| px[3] != 0),
        "declared artwork cannot disappear"
    );
    bytes
}
impl openapp_paint::PainterSealForTest for WithoutText<'_> {}
impl Painter for WithoutText<'_> {
    fn save(&mut self) {
        self.stack.push(self.matrix);
        self.painter.save();
    }
    fn restore(&mut self) {
        self.matrix = self.stack.pop().expect("balanced painter save");
        self.painter.restore();
    }
    fn translate(&mut self, x: f32, y: f32) {
        self.matrix.pre_translate((x, y));
        self.painter.translate(x, y);
    }
    fn scale(&mut self, x: f32, y: f32) {
        self.matrix.pre_scale((x, y), None);
        self.painter.scale(x, y);
    }
    fn rotate(&mut self, r: f32) {
        self.matrix.pre_rotate(r.to_degrees(), None);
        self.painter.rotate(r);
    }
    fn clip_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.painter.clip_rect(r);
    }
    fn clip_rrect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>, c: f32) {
        self.painter.clip_rrect(r, c);
    }
    fn fill_rect(&mut self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>, p: &Paint) {
        if let Paint::Solid(color) = p {
            let source =
                skia_safe::Rect::from_xywh(r.origin.x, r.origin.y, r.size.width, r.size.height);
            let (mapped, _) = self.matrix.map_rect(source);
            self.observation.fills.push((
                Rect::new(mapped.left, mapped.top, mapped.width(), mapped.height()),
                *color,
            ));
        }
        self.painter.fill_rect(r, p);
    }
    fn fill_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        c: f32,
        p: &Paint,
    ) {
        self.last_box = Some(r);
        self.painter.fill_rrect(r, c, p);
    }
    fn stroke_rect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        p: &Paint,
        s: &Stroke,
    ) {
        self.painter.stroke_rect(r, p, s);
    }
    fn stroke_rrect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        c: f32,
        p: &Paint,
        s: &Stroke,
    ) {
        if openapp_env::env_flag("OPENAPP_RTL_TRACE_STROKES", openapp_env::Default::Off) {
            eprintln!("RTL stroke {r:?} radius={c} width={}", s.width);
        }
        self.painter.stroke_rrect(r, c, p, s);
    }
    fn fill_path(&mut self, path: &Path, p: &Paint) {
        self.painter.fill_path(path, p);
    }
    fn stroke_path(&mut self, path: &Path, p: &Paint, s: &Stroke) {
        if !self.stroke_recipes.is_empty() {
            let recipe = *self
                .stroke_recipes
                .get(self.stroke_index)
                .expect("unexpected extra artwork stroke");
            self.stroke_index += 1;
            let (rect, reference, actual) =
                stroke_reference::observe(recipe, self.last_box, path, p, s);
            self.component(rect, actual);
            self.images.last_mut().unwrap().stroke = Some(reference);
        } else if self.separate_marks {
            let r = self
                .last_box
                .expect("declared mark must follow its painted box");
            let (w, h) = (r.size.width.ceil() as i32, r.size.height.ceil() as i32);
            assert!(w > 0 && h > 0);
            let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
            let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
            surface.canvas().clear(skia_safe::Color::TRANSPARENT);
            let mut painter = build_test_painter(surface);
            painter.translate(-r.origin.x, -r.origin.y);
            painter.stroke_path(path, p, s);
            let mut surface = drain_test_painter(painter).unwrap();
            let mut bytes = vec![0; (w * h * 4) as usize];
            let info = skia_safe::ImageInfo::new(
                (w, h),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
                None,
            );
            assert!(surface.read_pixels(&info, &mut bytes, w as usize * 4, (0, 0)));
            assert!(
                bytes.chunks_exact(4).any(|px| px[3] != 0),
                "declared mark cannot disappear"
            );
            self.component(r, bytes);
        } else {
            self.painter.stroke_path(path, p, s);
        }
    }
    fn fill_circle(
        &mut self,
        c: openapp_geo::space::Point<openapp_geo::space::Committed>,
        r: f32,
        p: &Paint,
    ) {
        self.painter.fill_circle(c, r, p);
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let p = self
            .matrix
            .map_rect_to_quad(skia_safe::Rect::from_xywh(origin.x, origin.y, 1.0, 1.0))[0];
        self.observation
            .paragraphs
            .push(openapp_geo::Point::new(p.x, p.y));
        if self.include_text {
            self.painter.draw_paragraph(paragraph, origin);
        }
    }
    fn draw_recorded_paragraph(
        &mut self,
        paragraph: &openapp_paint::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let p = self
            .matrix
            .map_rect_to_quad(skia_safe::Rect::from_xywh(origin.x, origin.y, 1.0, 1.0))[0];
        self.observation
            .paragraphs
            .push(openapp_geo::Point::new(p.x, p.y));
        if self.include_text {
            self.painter.draw_recorded_paragraph(paragraph, origin);
        }
    }
    fn draw_recorded_paragraph_cached(
        &mut self,
        paragraph: openapp_paint::RecordedParagraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let p = self
            .matrix
            .map_rect_to_quad(skia_safe::Rect::from_xywh(origin.x, origin.y, 1.0, 1.0))[0];
        self.observation
            .paragraphs
            .push(openapp_geo::Point::new(p.x, p.y));
        if self.include_text {
            self.painter
                .draw_recorded_paragraph_cached(paragraph, origin);
        }
    }
    fn draw_image(
        &mut self,
        image: &Image,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let separate = self.image_indices.contains(&self.image_index);
        self.image_index += 1;
        if separate {
            self.component(r, image_bytes(image));
        } else {
            self.painter.draw_image(image, r);
        }
    }
    fn push_layer(&mut self, opacity: f32) {
        self.stack.push(self.matrix);
        self.painter.push_layer(opacity);
    }
    fn pop_layer(&mut self) {
        self.matrix = self.stack.pop().expect("balanced painter layer");
        self.painter.pop_layer();
    }
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        self.painter.draw_shadow(path, shadow);
    }

    fn fill_rect_effect(
        &mut self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        params: &openapp_paint::EffectParams,
    ) {
        self.painter.fill_rect_effect(r, params);
    }
}

fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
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
}
fn mount(
    build: impl Fn() -> Box<dyn Widget> + 'static,
    direction: LayoutDirection,
    customize: fn(WidgetApp) -> WidgetApp,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            openapp_widgets::column()
                .align(openapp_layout::AlignItems::Center)
                .width(W as f32)
                .height(H as f32)
                .child(build()),
        )
    })
    .with_find_bar(openapp_widgets::find_bar_surface)
    .theme(Signal::new(Theme::light()));
    let mut h = HeadlessHarness::new(
        customize(app),
        Size {
            width: W as f32,
            height: (H - 1) as f32,
        },
    );
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}
fn frame(build: fn() -> Box<dyn Widget>, direction: LayoutDirection, key: Option<Key>) -> Vec<u8> {
    let mut h = mount(build, direction, |app| app);
    if let Some(key) = key {
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Tab;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = key;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
    }
    capture(&mut h)
}
fn capture(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    capture_components(h, &[], false).0
}
fn capture_components(
    h: &mut HeadlessHarness<WidgetApp>,
    image_indices: &'static [usize],
    separate_marks: bool,
) -> (Vec<u8>, Vec<ImageComponent>) {
    capture_pixels(h, image_indices, separate_marks, false, &[])
}
fn capture_full(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    capture_pixels(h, &[], false, true, &[]).0
}
fn capture_pixels(
    h: &mut HeadlessHarness<WidgetApp>,
    image_indices: &'static [usize],
    separate_marks: bool,
    include_text: bool,
    stroke_recipes: &'static [InvariantStroke],
) -> (Vec<u8>, Vec<ImageComponent>) {
    let (pixels, components, _) = capture_observed(
        h,
        image_indices,
        separate_marks,
        include_text,
        stroke_recipes,
    );
    (pixels, components)
}
fn capture_observed(
    h: &mut HeadlessHarness<WidgetApp>,
    image_indices: &'static [usize],
    separate_marks: bool,
    include_text: bool,
    stroke_recipes: &'static [InvariantStroke],
) -> (Vec<u8>, Vec<ImageComponent>, PaintObservation) {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::WHITE);
    let mut painter = build_test_painter(surface);
    let runtime = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    // This capture is an explicit fixture frame boundary, including source
    // writes made by caret/decoration controls without advancing animation time.
    runtime.flush_signals();
    // Force real full-window layout/paint; unchanged damage must not hide ink.
    runtime.layout(Size {
        width: W as f32,
        height: H as f32,
    });
    // The changed capture viewport may publish fresh prepared caret inputs.
    // Settle their derived consumers before paint, as a normal frame boundary
    // does; geometry preparation itself deliberately never settles them.
    runtime.flush_signals();
    assert!(runtime.mark_root_paint_dirty_window_scoped());
    let mut filtered = WithoutText::new(&mut painter, image_indices);
    filtered.separate_marks = separate_marks;
    filtered.stroke_recipes = stroke_recipes;
    filtered.include_text = include_text;
    runtime.paint(&mut filtered);
    let components = filtered.images;
    let observation = filtered.observation;

    let mut surface = drain_test_painter(painter).unwrap();
    let mut pixels = vec![0; (W * H * 4) as usize];
    let read_info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(surface.read_pixels(&read_info, &mut pixels, W as usize * 4, (0, 0)));
    (pixels, components, observation)
}
/// Channel tolerance on a FLAT pixel (no anti-aliasing at play): channel
/// noise only.
const FLAT_TOLERANCE: u8 = 4;
/// Channel tolerance on an ANTI-ALIASED pixel — one whose value differs from a
/// 4-neighbour by more than [`FLAT_TOLERANCE`] in either frame. Skia's coverage
/// on a MIRRORED large-radius arc is not mirror-symmetric (w3-08 addendum
/// 2026-09-25: the focused Chip's pill corners came in exact mirror pairs 5–11
/// levels apart), so an edge pixel may differ by an AA coverage step without
/// the geometry differing. A GEOMETRY mis-mirror still fails: shifting a mark by
/// one pixel turns a full-coverage pixel into background (or the reverse), a
/// difference far beyond this band, on every edge of the mark.
const AA_TOLERANCE: u8 = 16;
fn is_edge(px: &[u8], width: usize, height: usize, x: usize, y: usize) -> bool {
    let at = |x: usize, y: usize| &px[(y * width + x) * 4..(y * width + x) * 4 + 4];
    let here = at(x, y);
    let mut neighbours = Vec::with_capacity(4);
    if x > 0 {
        neighbours.push(at(x - 1, y));
    }
    if x + 1 < width {
        neighbours.push(at(x + 1, y));
    }
    if y > 0 {
        neighbours.push(at(x, y - 1));
    }
    if y + 1 < height {
        neighbours.push(at(x, y + 1));
    }
    neighbours.into_iter().any(|n| {
        here.iter()
            .zip(n.iter())
            .any(|(a, b)| a.abs_diff(*b) > FLAT_TOLERANCE)
    })
}
/// Pixels of `left` whose horizontal mirror in `right` differs beyond the
/// tolerance: [`FLAT_TOLERANCE`] on flat pixels, [`AA_TOLERANCE`] where either
/// frame has an anti-aliased edge at that pixel (see the constants).
fn mirror_failures(left: &[u8], right: &[u8], width: usize) -> usize {
    assert_eq!(left.len(), right.len());
    assert_eq!(left.len() % (width * 4), 0);
    let height = left.len() / (width * 4);
    let mut bad = 0;
    for y in 0..height {
        for x in 0..width {
            let mx = width - 1 - x;
            let a = &left[(y * width + x) * 4..(y * width + x) * 4 + 4];
            let b = &right[(y * width + mx) * 4..(y * width + mx) * 4 + 4];
            let tolerance =
                if is_edge(left, width, height, x, y) || is_edge(right, width, height, mx, y) {
                    AA_TOLERANCE
                } else {
                    FLAT_TOLERANCE
                };
            if a.iter()
                .zip(b.iter())
                .any(|(a, b)| a.abs_diff(*b) > tolerance)
            {
                bad += 1;
            }
        }
    }
    bad
}
/// [`mirror_failures`] for a frame with content regions that keep their own
/// orientation: outside them the two frames are reflections; each left-to-right
/// region has a right-to-left twin at its mirrored box, and the pixels inside
/// are the same picture moved by the box's translation. `Err`: a region has no
/// twin at its mirrored box.
fn contract_failures(
    left: &[u8],
    right: &[u8],
    width: usize,
    ltr: &[Rect],
    rtl: &[Rect],
) -> Result<usize, String> {
    if ltr.is_empty() && rtl.is_empty() {
        return Ok(mirror_failures(left, right, width));
    }
    let height = left.len() / (width * 4);
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
    // Each region's pixel columns/rows in its own frame, and the column shift
    // to its twin.
    let span = |r: &Rect| {
        (
            (r.origin.x.floor().max(0.0) as usize).min(width),
            (r.origin.y.floor().max(0.0) as usize).min(height),
            ((r.origin.x + r.size.width).ceil().max(0.0) as usize).min(width),
            ((r.origin.y + r.size.height).ceil().max(0.0) as usize).min(height),
        )
    };
    let mut pairs = Vec::new();
    if ltr.len() != rtl.len() {
        return Err(format!(
            "content regions differ by direction: Ltr {ltr:?}, Rtl {rtl:?}"
        ));
    }
    for l in ltr {
        let mirrored_x = width as f32 - l.origin.x - l.size.width;
        let Some(r) = rtl.iter().find(|r| {
            near(r.origin.x, mirrored_x)
                && near(r.origin.y, l.origin.y)
                && near(r.size.width, l.size.width)
                && near(r.size.height, l.size.height)
        }) else {
            return Err(format!(
                "content region {l:?} has no twin at its mirrored box (x {mirrored_x}) among {rtl:?}"
            ));
        };
        pairs.push((span(l), span(r), (r.origin.x - l.origin.x).round() as isize));
    }
    let inside = |(x0, y0, x1, y1): (usize, usize, usize, usize), x: usize, y: usize| {
        x >= x0 && x < x1 && y >= y0 && y < y1
    };
    let differs = |x: usize, y: usize, other: usize| {
        let a = &left[(y * width + x) * 4..(y * width + x) * 4 + 4];
        let b = &right[(y * width + other) * 4..(y * width + other) * 4 + 4];
        let tolerance =
            if is_edge(left, width, height, x, y) || is_edge(right, width, height, other, y) {
                AA_TOLERANCE
            } else {
                FLAT_TOLERANCE
            };
        a.iter()
            .zip(b.iter())
            .any(|(a, b)| a.abs_diff(*b) > tolerance)
    };
    let mut bad = 0;
    for y in 0..height {
        for x in 0..width {
            if let Some((_, _, shift)) = pairs.iter().find(|(l, _, _)| inside(*l, x, y)) {
                let moved = x as isize + shift;
                if (0..width as isize).contains(&moved) && differs(x, y, moved as usize) {
                    bad += 1;
                }
                continue;
            }
            let mirrored = width - 1 - x;
            // A boundary column of a fractional region belongs to the region.
            if pairs.iter().any(|(_, r, _)| inside(*r, mirrored, y)) {
                continue;
            }
            if differs(x, y, mirrored) {
                bad += 1;
            }
        }
    }
    Ok(bad)
}
#[test]
fn the_content_region_judge_rejects_reflected_content_and_unmirrored_chrome() {
    const WIDE: usize = 40;
    const TALL: usize = 8;
    // Chrome: a mark at the window's start. Content: a ramp inside the region.
    let frame = |region_x: usize, reflected: bool, chrome_x: usize| {
        let mut px = vec![255u8; WIDE * TALL * 4];
        for y in 0..TALL {
            for dx in 0..10 {
                let step = if reflected { 9 - dx } else { dx };
                let value = step as u8 * 20;
                let at = (y * WIDE + region_x + dx) * 4;
                px[at..at + 3].copy_from_slice(&[value, value, value]);
            }
            for dx in 0..3 {
                let at = (y * WIDE + chrome_x + dx) * 4;
                px[at..at + 3].copy_from_slice(&[0, 0, 200]);
            }
        }
        px
    };
    let region = |x: f32| vec![Rect::new(x, 0.0, 10.0, TALL as f32)];
    let ltr = frame(6, false, 0);
    let judge = |rtl: &[u8], rtl_region: f32| {
        contract_failures(&ltr, rtl, WIDE, &region(6.0), &region(rtl_region))
    };
    assert_eq!(judge(&frame(24, false, 37), 24.0), Ok(0));
    assert!(judge(&frame(24, true, 37), 24.0).is_ok_and(|bad| bad != 0));
    assert!(judge(&frame(24, false, 0), 24.0).is_ok_and(|bad| bad != 0));
    assert!(judge(&frame(6, false, 37), 6.0).is_err());
    assert!(contract_failures(&ltr, &frame(24, false, 37), WIDE, &region(6.0), &[]).is_err());
}
fn dump(name: &str, kind: &str, bytes: &[u8]) {
    let Some(root) = std::env::var_os("OPENAPP_RTL_CAPTURE_DIR") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    std::fs::create_dir_all(&root).unwrap();
    let name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    std::fs::write(root.join(format!("{name}-{kind}.rgba")), bytes).unwrap();
}
fn image_component_failures(
    left: &[ImageComponent],
    right: &[ImageComponent],
    expected: usize,
) -> usize {
    if left.len() != expected || right.len() != expected {
        return 1;
    }
    left.iter()
        .zip(right)
        .filter(|(a, b)| {
            let reflected = reflected_rect_oracle(
                LayoutDirection::Rtl,
                openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
                a.rect,
            );
            let geometry = [
                (reflected.origin.x, b.rect.origin.x),
                (reflected.origin.y, b.rect.origin.y),
                (reflected.size.width, b.rect.size.width),
                (reflected.size.height, b.rect.size.height),
            ];
            geometry.iter().any(|(x, y)| (x - y).abs() > 0.0001)
                || !stroke_reference::artwork_matches(
                    &a.bytes,
                    a.stroke.as_ref(),
                    &b.bytes,
                    b.stroke.as_ref(),
                )
                || a.local_quad
                    .iter()
                    .zip(b.local_quad.iter())
                    .any(|((ax, ay), (bx, by))| {
                        (ax - bx).abs() > 0.0001 || (ay - by).abs() > 0.0001
                    })
        })
        .count()
}
fn fixture_bounds(h: &mut HeadlessHarness<WidgetApp>, case: &Case) -> Rect {
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    let id = rt
        .descendants(rt.root().unwrap())
        .into_iter()
        .find(|id| {
            rt.arena().get(*id).is_some_and(|w| {
                crate::style_support::overlay::short(w.type_name()) == case.type_name
            })
        })
        .expect("fixture widget mounted");
    h.widget_bounds(id).expect("fixture widget laid out")
}
// Signed RGBA changes at editor-local pixel coordinates.
type DecorationPixels = Vec<(i32, i32, [i16; 4])>;
/// The intensity-weighted mean column of `d` (the ink's centre; a fractional
/// move shifts it by exactly that fraction, whatever the anti-aliasing).
fn centroid_x(d: &DecorationPixels) -> Option<f32> {
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for &(x, _, c) in d {
        let w = c
            .iter()
            .take(3)
            .map(|v| f32::from(v.unsigned_abs()))
            .sum::<f32>();
        sum += x as f32 * w;
        weight += w;
    }
    (weight > 0.0).then(|| sum / weight)
}

/// Decoration primitives follow the actual paragraph paint origin, with the
/// same extent, color and vertical phase. Font grid fitting can move a glyph's
/// raster centroid by more than half a pixel under a fractional translation;
/// it is not a measurement of the paragraph's translation. Keep the pixel
/// presence/row/span checks and measure placement at the real Painter boundary.
fn moves_with_its_text(
    a: &DecorationPixels,
    b: &DecorationPixels,
    text_a: &DecorationPixels,
    text_b: &DecorationPixels,
    left: Option<&PaintObservation>,
    right: Option<&PaintObservation>,
) -> bool {
    if a.is_empty() && b.is_empty() {
        return left.is_none() && right.is_none();
    }
    let rows = |d: &DecorationPixels| {
        d.iter()
            .map(|p| p.1)
            .collect::<std::collections::BTreeSet<i32>>()
    };
    let span = |d: &DecorationPixels| {
        d.iter().map(|p| p.0).max().unwrap_or(0) - d.iter().map(|p| p.0).min().unwrap_or(0)
    };
    !a.is_empty()
        && !b.is_empty()
        && !text_a.is_empty()
        && !text_b.is_empty()
        && rows(a) == rows(b)
        && (span(a) - span(b)).abs() <= 1
        && left
            .zip(right)
            .is_some_and(|(l, r)| decoration_geometry_follows_text(l, r))
}
fn decoration_geometry_follows_text(left: &PaintObservation, right: &PaintObservation) -> bool {
    if left.fills.is_empty()
        || left.fills.len() != right.fills.len()
        || left.paragraphs.is_empty()
        || left.paragraphs.len() != right.paragraphs.len()
    {
        return false;
    }
    let dx = right.paragraphs[0].x - left.paragraphs[0].x;
    let near = |a: f32, b: f32| (a - b).abs() <= 0.0001;
    left.paragraphs
        .iter()
        .zip(&right.paragraphs)
        .all(|(l, r)| near(r.x - l.x, dx) && near(l.y, r.y))
        && left
            .fills
            .iter()
            .zip(&right.fills)
            .all(|((l, lc), (r, rc))| {
                lc == rc
                    && near(r.origin.x - l.origin.x, dx)
                    && near(l.origin.y, r.origin.y)
                    && near(l.size.width, r.size.width)
                    && near(l.size.height, r.size.height)
            })
}
fn decoration_observation(
    mut decorated: PaintObservation,
    plain: PaintObservation,
) -> PaintObservation {
    assert_eq!(
        decorated.paragraphs, plain.paragraphs,
        "a decoration must not move/replace its paragraph"
    );
    for fill in plain.fills {
        let index = decorated
            .fills
            .iter()
            .position(|f| *f == fill)
            .expect("decoration must preserve the plain paint operations");
        decorated.fills.remove(index);
    }
    assert!(
        !decorated.fills.is_empty(),
        "declared decoration must emit real solid primitives"
    );
    decorated
}

/// Whether an EMPTY field's caret (`b`, right-to-left window) stands where its
/// caret in a left-to-right window (`a`) stands, mirrored about the field
/// (`width` px): the empty line's caret stands at the window's start, inside
/// the field. Every overlay case with a content caret focuses an EMPTY field
/// (measured: the FindBar's query, the Combobox's and the FontPicker's filter
/// fields); a case that focuses a field with text needs its text's move here
/// instead (see [`moves_with_its_text`]).
fn mirrors_about_the_field(a: &DecorationPixels, b: &DecorationPixels, width: f32) -> bool {
    let w = width.round() as i32;
    let mut mirrored: DecorationPixels = a.iter().map(|&(x, y, c)| (w - 1 - x, y, c)).collect();
    let mut b = b.clone();
    mirrored.sort_unstable();
    b.sort_unstable();
    !b.is_empty() && mirrored == b
}
fn decoration_delta(decorated: &[u8], plain: &[u8], bounds: Rect) -> DecorationPixels {
    assert_eq!(decorated.len(), plain.len());
    let mut delta = Vec::new();
    for (i, (a, b)) in decorated
        .chunks_exact(4)
        .zip(plain.chunks_exact(4))
        .enumerate()
    {
        if a == b {
            continue;
        }
        let (x, y) = ((i % W as usize) as i32, (i / W as usize) as i32);
        // A pixel is an area: a half-covered boundary pixel has its center
        // on the box's exclusive edge. Wholly outside pixels still fail.
        assert!(
            bounds
                .intersection(Rect::new(x as f32, y as f32, 1.0, 1.0))
                .is_some(),
            "decoration delta at ({x}, {y}) escaped the actual editor bounds {bounds:?}"
        );
        delta.push((
            x - bounds.origin.x.floor() as i32,
            y - bounds.origin.y.floor() as i32,
            std::array::from_fn(|c| a[c] as i16 - b[c] as i16),
        ));
    }
    assert!(
        !delta.is_empty(),
        "declared decoration must paint nonempty ink"
    );
    delta
}
/// A case's frame, its image components, and — for a decorated case — the
/// decoration's pixels and its TEXT's ink pixels (editor-local).
type CaseFrame = (
    Vec<u8>,
    Vec<ImageComponent>,
    DecorationPixels,
    DecorationPixels,
    Option<f32>,
    Option<PaintObservation>,
    // The regions whose content keeps its own orientation (window pixels).
    Vec<Rect>,
);
fn case_frame(case: &Case, direction: LayoutDirection) -> CaseFrame {
    let mut h = mount(case.build, direction, |app| app);
    let regions = crate::style_support::roster::content_regions(&h);
    let caret = if case.content_caret {
        assert!(
            case.without_decorations.is_none(),
            "a case declares one independent content delta"
        );
        // The content caret's owner, focused in both directions (w6-04a2b G2:
        // a caret paints only while focused).
        let id = h.focused_widget().unwrap_or_else(|| {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let mut ids = runtime.descendants(runtime.root().expect("fixture root"));
            if !ids.contains(&runtime.root().unwrap()) {
                ids.push(runtime.root().unwrap());
            }
            let owners: Vec<_> = ids
                .into_iter()
                .filter(|id| runtime.arena().caret_view_for(*id, |_| ()).is_some())
                .collect();
            assert_eq!(
                owners.len(),
                1,
                "declared resting caret requires one real registered owner"
            );
            owners[0]
        });
        if h.focused_widget() != Some(id) {
            h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .set_focus(Some(id));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        let bounds = h
            .widget_bounds(id)
            .expect("registered content owner geometry");
        let runtime = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let text = runtime
            .arena()
            .get(id)
            .unwrap()
            .accessibility_text()
            .expect("empty-caret fixture must publish actual text content");
        assert!(text.runs.iter().all(|run| run.text.is_empty()),
            "window-start caret oracle requires empty content; nonempty text needs its first-strong oracle");
        let visible = runtime
            .arena()
            .caret_view_for(id, |view| view.visible_writer_for_test())
            .expect("declared content caret must be registered");
        visible(true);
        Some((visible, bounds))
    } else {
        None
    };
    let (pixels, images, observed) = capture_observed(
        &mut h,
        case.invariant_image_ops,
        false,
        false,
        case.invariant_stroked_marks,
    );
    if openapp_env::configured("OPENAPP_RTL_CAPTURE_DIR") {
        dump(
            case.name,
            &format!("full-{direction:?}"),
            &capture_full(&mut h),
        );
    }
    if let Some((visible, bounds)) = caret {
        visible(false);
        let (chrome, plain_images) = capture_pixels(
            &mut h,
            case.invariant_image_ops,
            false,
            false,
            case.invariant_stroked_marks,
        );
        assert_eq!(
            images.len(),
            plain_images.len(),
            "caret must not replace artwork"
        );
        let delta = decoration_delta(&pixels, &chrome, bounds);
        visible(true);
        (
            chrome,
            images,
            delta,
            Vec::new(),
            Some(bounds.size.width),
            None,
            regions,
        )
    } else if let Some(reference) = &case.without_decorations {
        let bounds = fixture_bounds(&mut h, case);
        let mut plain_h = mount(reference.plain, direction, |app| app);
        let (chrome, plain_images, plain_observed) = capture_observed(
            &mut plain_h,
            case.invariant_image_ops,
            false,
            false,
            case.invariant_stroked_marks,
        );
        let observation = decoration_observation(observed, plain_observed);
        if openapp_env::configured("OPENAPP_RTL_CAPTURE_DIR") {
            dump(
                case.name,
                &format!("full-{direction:?}"),
                &capture_full(&mut h),
            );
        }
        assert_eq!(
            bounds,
            fixture_bounds(&mut plain_h, case),
            "decoration must not change layout"
        );
        assert_eq!(
            images.len(),
            plain_images.len(),
            "decoration must not replace artwork"
        );
        let delta = decoration_delta(&pixels, &chrome, bounds);
        // The text's ink: the FULL frame (the component capture leaves text
        // out) with the text, against the same widget without it.
        let mut bare_h = mount(reference.without_text, direction, |app| app);
        assert_eq!(
            bounds,
            fixture_bounds(&mut bare_h, case),
            "text must not change layout"
        );
        let text = decoration_delta(
            &capture_full(&mut plain_h),
            &capture_full(&mut bare_h),
            bounds,
        );
        (
            chrome,
            images,
            delta,
            text,
            None,
            Some(observation),
            regions,
        )
    } else {
        (pixels, images, Vec::new(), Vec::new(), None, None, regions)
    }
}
fn report_mirror_tiers(name: &str, left: &[u8], right: &[u8]) {
    let mut histogram = [[0usize; 256]; 2];
    for y in 0..H as usize {
        for x in 0..W as usize {
            let mx = W as usize - 1 - x;
            let a = &left[(y * W as usize + x) * 4..][..4];
            let b = &right[(y * W as usize + mx) * 4..][..4];
            let edge = is_edge(left, W as usize, H as usize, x, y)
                || is_edge(right, W as usize, H as usize, mx, y);
            let delta = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            histogram[usize::from(edge)][delta as usize] += 1;
        }
    }
    eprintln!(
        "RTL calibration {name}: flat={:?} edge={:?}",
        histogram[0]
            .iter()
            .enumerate()
            .filter(|(_, n)| **n != 0)
            .collect::<Vec<_>>(),
        histogram[1]
            .iter()
            .enumerate()
            .filter(|(_, n)| **n != 0)
            .collect::<Vec<_>>()
    );
}
#[test]
fn decoration_geometry_rejects_lost_shifted_recolored_or_reshaped_ink() {
    let make = |dx: f32| PaintObservation {
        paragraphs: vec![openapp_geo::Point::new(7.0 + dx, 5.0)],
        fills: vec![
            (
                Rect::new(8.25 + dx, 20.0, 2.0, 2.0),
                openapp_paint::Color::from_rgba_u32(0x00_00_00_ff),
            ),
            (
                Rect::new(11.25 + dx, 18.5, 1.25, 2.0),
                openapp_paint::Color::from_rgba_u32(0x00_00_00_ff),
            ),
        ],
    };
    let left = make(0.0);
    for dx in [0.125, 0.25, 0.76, 11.875, 312.76] {
        assert!(
            decoration_geometry_follows_text(&left, &make(dx)),
            "fractional translation {dx}"
        );
        let mut shifted = make(dx);
        shifted.fills[0].0.origin.x += 1.0;
        assert!(!decoration_geometry_follows_text(&left, &shifted));
    }
    let mut lost = make(12.0);
    lost.fills.pop();
    assert!(!decoration_geometry_follows_text(&left, &lost));
    let mut changed = make(12.0);
    changed.fills[0].1 = openapp_paint::Color::from_rgba_u32(0xff_ff_ff_ff);
    assert!(!decoration_geometry_follows_text(&left, &changed));
    let mut resized = make(12.0);
    resized.fills[0].0.size.width += 0.125;
    assert!(!decoration_geometry_follows_text(&left, &resized));
    let mut phase = make(12.0);
    phase.fills[0].0.origin.y += 1.5;
    assert!(!decoration_geometry_follows_text(&left, &phase));
    let mut stationary_text = make(12.0);
    stationary_text.paragraphs[0].x = 7.0;
    assert!(!decoration_geometry_follows_text(&left, &stationary_text));
}

#[test]
fn component_oracle_rejects_missing_shifted_mirrored_or_changed_artwork() {
    let make = |x| ImageComponent {
        rect: openapp_geo::space::Rect::new(x, 3.0, 8.0, 8.0),
        local_quad: [(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)],
        bytes: vec![1, 2, 3, 255],
        stroke: None,
    };
    assert_eq!(
        image_component_failures(&[make(10.0)], &[make(342.0)], 1),
        0
    );
    assert_ne!(image_component_failures(&[], &[], 1), 0);
    assert_ne!(
        image_component_failures(&[make(10.0)], &[make(341.0)], 1),
        0
    );
    let mut mirrored = make(342.0);
    mirrored.local_quad.reverse();
    assert_ne!(image_component_failures(&[make(10.0)], &[mirrored], 1), 0);
    let mut changed = make(342.0);
    changed.bytes[0] = 2;
    assert_ne!(image_component_failures(&[make(10.0)], &[changed], 1), 0);
}
#[test]
fn every_roster_widget_mirrors_its_non_text_ink_in_rtl() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for case in roster() {
            let (
                ltr,
                ltr_images,
                ltr_decorations,
                ltr_text,
                ltr_width,
                ltr_observation,
                ltr_regions,
            ) = case_frame(&case, LayoutDirection::Ltr);
            let (
                rtl,
                rtl_images,
                rtl_decorations,
                rtl_text,
                rtl_width,
                rtl_observation,
                rtl_regions,
            ) = case_frame(&case, LayoutDirection::Rtl);
            if image_component_failures(
                &ltr_images,
                &rtl_images,
                case.invariant_image_ops.len() + case.invariant_stroked_marks.len(),
            ) != 0
            {
                failures.push(format!(
                    "{}: image placement, artwork or op count changed",
                    case.name
                ));
            }
            // Window-aligned spelling follows its text; an empty editor caret
            // follows window start, as in the overlay oracle.
            let decoration_matches = if case.content_caret {
                ltr_width == rtl_width
                    && mirrors_about_the_field(
                        &ltr_decorations,
                        &rtl_decorations,
                        ltr_width.expect("empty caret owner width"),
                    )
            } else {
                moves_with_its_text(
                    &ltr_decorations,
                    &rtl_decorations,
                    &ltr_text,
                    &rtl_text,
                    ltr_observation.as_ref(),
                    rtl_observation.as_ref(),
                )
            };
            if !decoration_matches {
                let span = |d: &DecorationPixels| {
                    (d.iter().map(|p| p.0).min(), d.iter().map(|p| p.0).max())
                };
                failures.push(format!(
                    "{}: the decoration did not move with its text — decoration columns Ltr {:?} Rtl {:?} (centre {:?} → {:?}), \
                     text columns Ltr {:?} Rtl {:?} (centre {:?} → {:?})",
                    case.name,
                    span(&ltr_decorations),
                    span(&rtl_decorations),
                    centroid_x(&ltr_decorations),
                    centroid_x(&rtl_decorations),
                    span(&ltr_text),
                    span(&rtl_text),
                    centroid_x(&ltr_text),
                    centroid_x(&rtl_text)
                ));
            }
            report_mirror_tiers(case.name, &ltr, &rtl);
            let bad = match case.rtl {
                // Chrome mirrors; a region whose content keeps its own
                // orientation (`Widget::content_direction`) sits at its
                // mirrored box and shows the same picture, not its reflection.
                Rtl::Mirror | Rtl::Symmetric => {
                    match contract_failures(&ltr, &rtl, W as usize, &ltr_regions, &rtl_regions) {
                        Ok(bad) => bad,
                        Err(reason) => {
                            failures.push(format!("{}: {reason}", case.name));
                            0
                        }
                    }
                }
                Rtl::Invariant { reason } => {
                    assert!(!reason.is_empty(), "invariance requires its ruled reason");
                    ltr.chunks_exact(4)
                        .zip(rtl.chunks_exact(4))
                        .filter(|(a, b)| a != b)
                        .count()
                }
            };
            dump(case.name, "ltr", &ltr);
            dump(case.name, "rtl", &rtl);
            if bad != 0 {
                failures.push(format!(
                    "{}: {bad} non-text pixels violate the declared RTL contract \
                     (content regions Ltr {ltr_regions:?}, Rtl {rtl_regions:?})",
                    case.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "RTL roster (content exceptions require coordinator rulings):\n{}",
            failures.join("\n")
        );
    });
}
fn key_snapshot(
    h: &mut HeadlessHarness<WidgetApp>,
    contract: HorizontalKeys,
    activated: &std::cell::Cell<Option<usize>>,
) -> Vec<String> {
    let mut facts: Vec<_> = h
        .ax_hits()
        .into_iter()
        .map(|hit| {
            format!(
                "{:?}:{:?}:{:?}:{:?}:{:?}",
                hit.node.name,
                hit.node.value,
                hit.node.state.selected,
                hit.node.state.expanded,
                hit.node.state.numeric.map(|n| n.value)
            )
        })
        .collect();
    facts.sort();
    if contract == HorizontalKeys::Mirrored {
        // Roving composites change the actual focused member; compare its
        // announced label, not arena IDs.
        let focused = h
            .focused_widget()
            .and_then(|id| {
                h.ax_hits()
                    .into_iter()
                    .find(|hit| hit.widget_id() == Some(id))
            })
            .and_then(|hit| hit.announced_label);
        facts.push(format!("focused-member={focused:?}"));
    }
    if contract == HorizontalKeys::ContentLtr {
        let id = h
            .focused_widget()
            .expect("horizontal editor fixture must receive focus");
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let selection = rt
            .arena()
            .get(id)
            .unwrap()
            .accessibility_text()
            .and_then(|text| text.selection)
            .expect("focused editor must publish its caret");
        facts.push(format!("caret={selection:?}"));
    }
    if contract == HorizontalKeys::Grid {
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let active = rt
            .descendants(rt.root().unwrap())
            .into_iter()
            .find_map(|id| {
                let arena = rt.arena();
                (arena.get(id)? as &dyn std::any::Any)
                    .downcast_ref::<openapp_widgets::SheetView>()
                    .map(|sheet| sheet.selection_signal().peek().active())
            })
            .expect("grid fixture must expose its authoritative selection");
        facts.push(format!("grid-active={active:?}"));
    }
    if contract == HorizontalKeys::Popup {
        facts.push(format!(
            "popup-depth={}",
            h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .popup_stack_depth()
        ));
    }
    if contract == HorizontalKeys::Breadcrumb {
        facts.push(format!("activated={:?}", activated.get()));
    }
    facts
}
fn visual_key(direction: LayoutDirection, logical: Key, contract: HorizontalKeys) -> Key {
    if direction.is_rtl()
        && !matches!(
            contract,
            HorizontalKeys::ContentLtr | HorizontalKeys::Physical
        )
    {
        match logical {
            Key::ArrowLeft => Key::ArrowRight,
            Key::ArrowRight => Key::ArrowLeft,
            key => key,
        }
    } else {
        logical
    }
}
#[test]
fn horizontal_keys_follow_the_mirrored_roster_geometry() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        let mut exercised = 0;
        for case in roster() {
            let contract = case.horizontal_keys;
            if contract == HorizontalKeys::None {
                continue;
            }
            for logical in [Key::ArrowRight, Key::ArrowLeft] {
                let mut results = Vec::new();
                for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    let activated = std::rc::Rc::new(std::cell::Cell::new(None));
                    let sink = activated.clone();
                    let build = match &case.entry {
                        KeyboardEntry::Trigger { trigger, .. } => *trigger,
                        _ => case.build,
                    };
                    let mut h = mount(
                        move || {
                            let widget = build();
                            if contract == HorizontalKeys::Breadcrumb {
                                let crumb = (widget.as_ref() as &dyn std::any::Any)
                                    .downcast_ref::<openapp_widgets::Breadcrumb<String>>()
                                    .expect("breadcrumb fixture type");
                                let sink = sink.clone();
                                crumb.clicked().listen(move |(index, _): &(usize, String)| {
                                    sink.set(Some(*index))
                                });
                            }
                            widget
                        },
                        direction,
                        |app| app,
                    );
                    match &case.entry {
                        KeyboardEntry::Tab => {
                            let __w606_input_0 = &mut h;
                            let __w606_input_1 = Key::Tab;
                            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                            let key: Key = __w606_input_1;
                            let _ = h.dispatch_event(
                                &openapp_platform::input_recipe::KeyDown {
                                    key,
                                    modifiers: Modifiers::NONE,
                                    repeat: false,
                                }
                                .build(),
                            );
                            {
                                let __w606_frame_count: u64 = 2;
                                let _ = h.now();
                                for _ in 0..__w606_frame_count {
                                    let _ = h.tick();
                                }
                            };
                        }
                        KeyboardEntry::Keys(keys) => {
                            for key in *keys {
                                {
                                    let __w606_input_0 = &mut h;
                                    let __w606_input_1 = key.clone();
                                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                    let key: Key = __w606_input_1;
                                    let _ = h.dispatch_event(
                                        &openapp_platform::input_recipe::KeyDown {
                                            key,
                                            modifiers: Modifiers::NONE,
                                            repeat: false,
                                        }
                                        .build(),
                                    );
                                    {
                                        let __w606_frame_count: u64 = 2;
                                        let _ = h.now();
                                        for _ in 0..__w606_frame_count {
                                            let _ = h.tick();
                                        }
                                    };
                                };
                            }
                        }
                        KeyboardEntry::Trigger { keys, .. } => {
                            for key in *keys {
                                {
                                    let __w606_input_0 = &mut h;
                                    let __w606_input_1 = key.clone();
                                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                    let key: Key = __w606_input_1;
                                    let _ = h.dispatch_event(
                                        &openapp_platform::input_recipe::KeyDown {
                                            key,
                                            modifiers: Modifiers::NONE,
                                            repeat: false,
                                        }
                                        .build(),
                                    );
                                    {
                                        let __w606_frame_count: u64 = 2;
                                        let _ = h.now();
                                        for _ in 0..__w606_frame_count {
                                            let _ = h.tick();
                                        }
                                    };
                                };
                            }
                        }
                    }
                    if contract == HorizontalKeys::Popup {
                        assert_eq!(
                            h.app_mut()
                                .runtime_mut(WindowId::MAIN)
                                .unwrap()
                                .popup_stack_depth(),
                            1,
                            "{}: menu trigger must open exactly one popup",
                            case.name
                        );
                    } else {
                        assert!(
                            h.focused_widget().is_some(),
                            "{}: keyboard fixture has no focus",
                            case.name
                        );
                    }
                    match contract {
                        HorizontalKeys::ContentLtr | HorizontalKeys::Breadcrumb => {
                            {
                                let __w606_input_0 = &mut h;
                                let __w606_input_1 = if logical == Key::ArrowRight {
                                    Key::Home
                                } else {
                                    Key::End
                                };
                                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                let key: Key = __w606_input_1;
                                let _ = h.dispatch_event(
                                    &openapp_platform::input_recipe::KeyDown {
                                        key,
                                        modifiers: Modifiers::NONE,
                                        repeat: false,
                                    }
                                    .build(),
                                );
                                {
                                    let __w606_frame_count: u64 = 2;
                                    let _ = h.now();
                                    for _ in 0..__w606_frame_count {
                                        let _ = h.tick();
                                    }
                                };
                            };
                            if contract == HorizontalKeys::Breadcrumb {
                                {
                                    let __w606_input_0 = &mut h;
                                    let __w606_input_1 = Key::Enter;
                                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                    let key: Key = __w606_input_1;
                                    let _ = h.dispatch_event(
                                        &openapp_platform::input_recipe::KeyDown {
                                            key,
                                            modifiers: Modifiers::NONE,
                                            repeat: false,
                                        }
                                        .build(),
                                    );
                                    {
                                        let __w606_frame_count: u64 = 2;
                                        let _ = h.now();
                                        for _ in 0..__w606_frame_count {
                                            let _ = h.tick();
                                        }
                                    };
                                };
                            }
                        }
                        HorizontalKeys::Tree => {
                            {
                                let __w606_input_0 = &mut h;
                                let __w606_input_1 = Key::Home;
                                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                let key: Key = __w606_input_1;
                                let _ = h.dispatch_event(
                                    &openapp_platform::input_recipe::KeyDown {
                                        key,
                                        modifiers: Modifiers::NONE,
                                        repeat: false,
                                    }
                                    .build(),
                                );
                                {
                                    let __w606_frame_count: u64 = 2;
                                    let _ = h.now();
                                    for _ in 0..__w606_frame_count {
                                        let _ = h.tick();
                                    }
                                };
                            };
                            let opposite = if logical == Key::ArrowLeft {
                                Key::ArrowRight
                            } else {
                                Key::ArrowLeft
                            };
                            {
                                let __w606_input_0 = &mut h;
                                let __w606_input_1 = visual_key(direction, opposite, contract);
                                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                let key: Key = __w606_input_1;
                                let _ = h.dispatch_event(
                                    &openapp_platform::input_recipe::KeyDown {
                                        key,
                                        modifiers: Modifiers::NONE,
                                        repeat: false,
                                    }
                                    .build(),
                                );
                                {
                                    let __w606_frame_count: u64 = 2;
                                    let _ = h.now();
                                    for _ in 0..__w606_frame_count {
                                        let _ = h.tick();
                                    }
                                };
                            };
                        }
                        HorizontalKeys::Columns | HorizontalKeys::Popup
                            if logical == Key::ArrowLeft =>
                        {
                            let __w606_input_0 = &mut h;
                            let __w606_input_1 = visual_key(direction, Key::ArrowRight, contract);
                            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                            let key: Key = __w606_input_1;
                            let _ = h.dispatch_event(
                                &openapp_platform::input_recipe::KeyDown {
                                    key,
                                    modifiers: Modifiers::NONE,
                                    repeat: false,
                                }
                                .build(),
                            );
                            {
                                let __w606_frame_count: u64 = 2;
                                let _ = h.now();
                                for _ in 0..__w606_frame_count {
                                    let _ = h.tick();
                                }
                            };
                        }
                        _ => {}
                    }
                    let before = key_snapshot(&mut h, contract, &activated);
                    {
                        let __w606_input_0 = &mut h;
                        let __w606_input_1 = visual_key(direction, logical.clone(), contract);
                        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                        let key: Key = __w606_input_1;
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::KeyDown {
                                key,
                                modifiers: Modifiers::NONE,
                                repeat: false,
                            }
                            .build(),
                        );
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                    };
                    if contract == HorizontalKeys::Breadcrumb {
                        {
                            let __w606_input_0 = &mut h;
                            let __w606_input_1 = Key::Enter;
                            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                            let key: Key = __w606_input_1;
                            let _ = h.dispatch_event(
                                &openapp_platform::input_recipe::KeyDown {
                                    key,
                                    modifiers: Modifiers::NONE,
                                    repeat: false,
                                }
                                .build(),
                            );
                            {
                                let __w606_frame_count: u64 = 2;
                                let _ = h.now();
                                for _ in 0..__w606_frame_count {
                                    let _ = h.tick();
                                }
                            };
                        };
                    }
                    let after = key_snapshot(&mut h, contract, &activated);
                    if before == after {
                        failures.push(format!("{} {direction:?} {logical:?}: no observed value/selection/focus/caret change", case.name));
                    }
                    if openapp_env::env_flag("OPENAPP_RTL_TRACE_STROKES", openapp_env::Default::Off)
                    {
                        eprintln!("RTL trace {} {logical:?} {direction:?}", case.name);
                    }
                    let pixels = capture(&mut h);
                    dump(
                        case.name,
                        &format!("key-{logical:?}-{direction:?}"),
                        &pixels,
                    );
                    results.push((before, after, pixels));
                    exercised += 1;
                }
                if results[0].0 != results[1].0 || results[0].1 != results[1].1 {
                    failures.push(format!("{} {logical:?}: directional semantic outcomes differ\nLTR {:?} -> {:?}\nRTL {:?} -> {:?}", case.name,
                        results[0].0, results[0].1, results[1].0, results[1].1));
                }
                // English text keeps its first-strong caret direction. Its
                // chrome/decorations are checked by the separate component gate.
                if contract != HorizontalKeys::ContentLtr {
                    let bad = if contract == HorizontalKeys::Physical {
                        results[0]
                            .2
                            .chunks_exact(4)
                            .zip(results[1].2.chunks_exact(4))
                            .filter(|(a, b)| a != b)
                            .count()
                    } else {
                        mirror_failures(&results[0].2, &results[1].2, W as usize)
                    };
                    if bad != 0 {
                        failures.push(format!("{} {logical:?}: {bad} changed-state pixels do not follow the key contract", case.name));
                    }
                }
            }
        }
        assert!(
            exercised > 0,
            "the keyboard roster must exercise actual transitions"
        );
        assert!(
            failures.is_empty(),
            "horizontal-key failures:\n{}",
            failures.join("\n")
        );
    });
}
#[test]
fn mirror_detector_rejects_an_unmirrored_asymmetric_mark() {
    let a = [
        255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255,
    ];
    assert_ne!(mirror_failures(&a, &a, 4), 0);
    let b: Vec<_> = a.chunks_exact(4).rev().flatten().copied().collect();
    assert_eq!(mirror_failures(&a, &b, 4), 0);
    assert_eq!(
        mirror_failures(&[128; 16], &[130; 16], 4),
        0,
        "small channel noise is tolerated"
    );
}
#[test]
fn mirror_detector_tolerates_aa_coverage_on_an_edge_but_not_a_shifted_edge() {
    // A 1-px dark mark on white, 4 wide × 1 high: the mark pixel and its
    // neighbours are EDGE pixels in both frames.
    let mark = |ink: u8| -> Vec<u8> {
        let mut px = vec![255u8; 16];
        px[4..7].copy_from_slice(&[ink, ink, ink]);
        px
    };
    let mirror = |px: &[u8]| -> Vec<u8> { px.chunks_exact(4).rev().flatten().copied().collect() };
    // The mirrored mark with an AA coverage difference of 12 levels on the
    // edge pixel: within the AA band, no failure (the w3-08 Chip datum).
    let ltr = mark(58);
    let rtl = mirror(&mark(70));
    assert_eq!(
        mirror_failures(&ltr, &rtl, 4),
        0,
        "AA coverage on an edge is tolerated"
    );
    // The same 12-level difference across a FLAT region (no edge in either
    // frame) is not tolerated: flat pixels keep the 4-level tolerance.
    assert_ne!(
        mirror_failures(&[128u8; 16], &[140u8; 16], 4),
        0,
        "a flat region keeps the 4-level tolerance"
    );
    // A mark shifted by one pixel is a geometry failure, whatever the band.
    let mut shifted = vec![255u8; 16];
    shifted[8..11].copy_from_slice(&[58, 58, 58]);
    assert_ne!(
        mirror_failures(&ltr, &mirror(&shifted), 4),
        0,
        "a shifted edge fails"
    );
}
#[test]
fn range_arrow_right_changes_the_value_toward_the_visual_right() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for range in [false, true] {
                let value = Signal::new(0.4_f32);
                let pair = Signal::new((0.3_f32, 0.7_f32));
                let (v, p) = (value.clone(), pair.clone());
                let app = WidgetApp::new(move || {
                    let widget: Box<dyn Widget> = if range {
                        Box::new(
                            openapp_widgets::range_slider(p.clone())
                                .range(0.0, 1.0)
                                .step(0.1)
                                .accessibility_label("RTL range"),
                        )
                    } else {
                        Box::new(
                            openapp_widgets::slider(v.clone())
                                .range(0.0, 1.0)
                                .step(0.1)
                                .accessibility_label("RTL range"),
                        )
                    };
                    WidgetApp::root(widget)
                })
                .with_find_bar(openapp_widgets::find_bar_surface);
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 240.0,
                        height: 48.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                h.app_mut().set_layout_direction(WindowId::MAIN, dir);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let hit = h
                    .find(openapp_platform::query::Query::label("RTL range"))
                    .unique_ax()
                    .expect("unique accessible target");
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = Key::Tab;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                assert_eq!(
                    h.focused_widget(),
                    hit.widget_id(),
                    "keyboard target must be the named range"
                );
                let before = if range { pair.get().0 } else { value.get() };
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = Key::ArrowRight;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let after = if range { pair.get().0 } else { value.get() };
                let expected = if dir == LayoutDirection::Rtl {
                    -0.1
                } else {
                    0.1
                };
                if ((after - before) - expected).abs() > 0.001 {
                    failures.push(format!(
                        "{} {dir:?}: {before} -> {after}, expected delta {expected}",
                        if range { "RangeSlider" } else { "Slider" }
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn open_overlays_mirror_non_text_geometry_and_actually_open() {
    on_main(|| {
        setup();
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_platform::Clipboard::set_text("RTL fixture clipboard").unwrap();
            let mut failures = Vec::new();
            for case in crate::style_support::overlay::overlay_cases() {
                let mut images = Vec::new();
                let mut components = Vec::new();
                let mut carets = Vec::new();
                let mut caret_field_width = 0.0;
                for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    let mut h = mount(case.build, direction, case.customize);
                    let id = {
                        let runtime = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                        let ids = runtime.descendants(runtime.root().unwrap());
                        let arena = runtime.arena();
                        ids.into_iter()
                            .find(|id| {
                                arena.get(*id).is_some_and(|w| {
                                    crate::style_support::overlay::short(w.type_name())
                                        == case.type_name
                                })
                            })
                            .unwrap_or_else(|| panic!("{}: trigger did not mount", case.name))
                    };
                    let bounds = h.widget_bounds(id).expect("mounted trigger bounds");
                    let resting = capture(&mut h);
                    (case.open)(&mut h, bounds);
                    if case.name == "FontPicker" {
                        // The selected installed family seeds a nonempty filter.
                        // This arm measures an EMPTY caret at the window's start;
                        // clear through real editor events before measuring it.
                        // (The harness takes the input recipe and one typed query.)
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::KeyDown {
                                key: Key::Character("a".into()),
                                modifiers: Modifiers::accelerator_concrete(
                                    openapp_geo::Platform::current(),
                                ),
                                repeat: false,
                            }
                            .build(),
                        );
                        let _ = h.dispatch_event(
                            &openapp_platform::input_recipe::KeyDown {
                                key: Key::Backspace,
                                modifiers: Modifiers::NONE,
                                repeat: false,
                            }
                            .build(),
                        );
                        let filter = h
                            .find(openapp_platform::query::Query::role(
                                openapp_a11y::AxRole::ComboBox,
                                None,
                            ))
                            .unique_ax()
                            .expect("opened font picker has its real filter field");
                        assert_eq!(
                            filter.node.value.as_deref(),
                            Some(""),
                            "empty-caret oracle requires an empty query"
                        );
                    }
                    assert_ne!(
                        case.mounted_popup,
                        case.announcement.is_some(),
                        "overlay presence must be declared once"
                    );
                    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                    if case.mounted_popup {
                        assert!(
                            rt.popup_stack_depth() > 0,
                            "{}: its real popup did not mount",
                            case.name
                        );
                    }
                    if let Some(label) = case.announcement {
                        assert!(
                            rt.publish_full_ax_tree()
                                .into_accesskit()
                                .nodes
                                .iter()
                                .any(|(_, node)| node.label() == Some(label)),
                            "{}: the overlay's live announcement did not appear",
                            case.name
                        );
                    }
                    let caret = if case.content_caret {
                        let id = h
                            .focused_widget()
                            .expect("declared content caret must have focus");
                        let bounds = h.widget_bounds(id).expect("focused field bounds");
                        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                        let visible = rt
                            .arena()
                            .caret_view_for(id, |v| v.visible_writer_for_test())
                            .expect("declared content caret must exist");
                        visible(true);
                        Some((visible, bounds))
                    } else {
                        None
                    };
                    let (with_caret, parts) = capture_components(
                        &mut h,
                        case.invariant_images,
                        case.invariant_marks != 0,
                    );
                    let opened = if let Some((visible, bounds)) = caret {
                        visible(false);
                        let (without, _) = capture_components(
                            &mut h,
                            case.invariant_images,
                            case.invariant_marks != 0,
                        );
                        dump(case.name, &format!("caret-on-{direction:?}"), &with_caret);
                        dump(case.name, &format!("caret-off-{direction:?}"), &without);
                        assert!(with_caret != without, "{} {direction:?}: declared caret must change actual ink inside {bounds:?}", case.name);
                        carets.push(decoration_delta(&with_caret, &without, bounds));
                        caret_field_width = bounds.size.width;
                        visible(true);
                        // Finish the restored caret's frame before tearing down
                        // this direction's fixture. Diagnostic captures used to
                        // do this incidentally, making the census depend on them.
                        h.tick();
                        without
                    } else {
                        with_caret
                    };
                    components.push(parts);
                    // Keep the complete scene observation in the binding protocol.
                    // Enabling diagnostic output must not add a paint to only one
                    // execution of this paired-direction fixture.
                    let full = capture_full(&mut h);
                    if openapp_env::configured("OPENAPP_RTL_CAPTURE_DIR") {
                        dump(case.name, &format!("open-full-{direction:?}"), &full);
                    }
                    if resting == opened {
                        failures.push(format!("{} {direction:?}: opener produced no non-text change; fixture did not exercise the overlay", case.name));
                    }
                    dump(
                        case.name,
                        if direction == LayoutDirection::Ltr {
                            "open-ltr"
                        } else {
                            "open-rtl"
                        },
                        &opened,
                    );
                    images.push(opened);
                }
                if image_component_failures(
                    &components[0],
                    &components[1],
                    case.invariant_images.len() + case.invariant_marks,
                ) != 0
                {
                    failures.push(format!(
                        "{}: overlay artwork placement, local bytes or count changed",
                        case.name
                    ));
                }
                if case.content_caret
                    && !mirrors_about_the_field(&carets[0], &carets[1], caret_field_width)
                {
                    failures.push(format!("{}: content-local caret delta changed", case.name));
                }
                let bad = mirror_failures(&images[0], &images[1], W as usize);
                if bad != 0 {
                    if let Some(directory) = std::env::var_os("OPENAPP_RTL_FAILURE_DIR") {
                        let directory = std::path::PathBuf::from(directory);
                        std::fs::create_dir_all(&directory).unwrap();
                        for (label, bytes) in [("ltr", &images[0]), ("rtl", &images[1])] {
                            std::fs::write(
                                directory.join(format!("{}-{label}.rgba", case.name)),
                                bytes,
                            )
                            .unwrap();
                        }
                    }
                    failures.push(format!(
                        "{}: {bad} open-overlay pixels do not mirror",
                        case.name
                    ));
                }
            }
            assert!(
                failures.is_empty(),
                "open-overlay RTL findings:\n{}",
                failures.join("\n")
            );
        });
    });
}

#[test]
fn range_controls_are_not_blank_mirror_controls() {
    on_main(|| {
        setup();
        for case in roster()
            .into_iter()
            .filter(|case| matches!(case.name, "Slider" | "RangeSlider" | "Dial"))
        {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let pixels = frame(case.build, direction, None);
                let colors: std::collections::BTreeSet<_> = pixels.chunks_exact(4).collect();
                assert!(
                    colors.len() > 1,
                    "{} {direction:?}: a blank fixture must never pass the mirror sweep",
                    case.name
                );
            }
        }
    });
}

#[test]
fn mirrored_range_pointer_positions_write_the_same_value_away_from_the_origin() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for range in [false, true] {
            let mut values = Vec::new();
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let value = Signal::new(0.5_f32);
                let pair = Signal::new((0.3_f32, 0.7_f32));
                let (v, p) = (value.clone(), pair.clone());
                let app = WidgetApp::new(move || {
                    let control: Box<dyn Widget> = if range {
                        Box::new(
                            openapp_widgets::range_slider(p.clone())
                                .width(240.0)
                                .height(40.0)
                                .accessibility_label("RTL pointer"),
                        )
                    } else {
                        Box::new(
                            openapp_widgets::slider(v.clone())
                                .width(240.0)
                                .height(40.0)
                                .accessibility_label("RTL pointer"),
                        )
                    };
                    WidgetApp::root(
                        openapp_widgets::column()
                            .width(300.0)
                            .height(120.0)
                            .padding(openapp_geo::Insets::symmetric(20.0, 30.0))
                            .child(control),
                    )
                })
                .with_find_bar(openapp_widgets::find_bar_surface);
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 300.0,
                        height: 120.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let id = h
                    .find(openapp_platform::query::Query::label("RTL pointer"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let bounds = h.widget_bounds(id).unwrap();
                assert!(
                    bounds.origin.x >= 30.0 && bounds.origin.y >= 20.0,
                    "fixture must be offset: {bounds:?}"
                );
                let before = if range { pair.peek().0 } else { value.peek() };
                let fraction = if direction == LayoutDirection::Rtl {
                    0.8
                } else {
                    0.2
                };
                let _ = h.click_at(openapp_geo::space::Point::new(
                    bounds.origin.x + bounds.size.width * fraction,
                    bounds.origin.y + bounds.size.height * 0.5,
                ));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let after = if range { pair.peek().0 } else { value.peek() };
                if (after - before).abs() <= 0.05 {
                    failures.push(format!("range={range} {direction:?}: pointer did not change the bound value, {before} -> {after}"));
                }
                if range {
                    assert_eq!(
                        pair.peek().1,
                        0.7,
                        "the engaged logical lower handle alone must move"
                    );
                }
                values.push(after);
            }
            if (values[0] - values[1]).abs() >= 0.0001 {
                failures.push(format!("range={range}: mirrored pointer locations must choose the same logical value: {values:?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn icon_artwork_mirrors_only_when_declared_directional() {
    fn build(directional: bool) -> Box<dyn Widget> {
        let resource = openapp_paint::Icon::template(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 2H8V16H22V22H2Z" fill="currentColor"/></svg>"##,
        ).unwrap();
        Box::new(
            openapp_widgets::icon(resource)
                .width(W as f32)
                .height(H as f32)
                .flip_in_rtl(directional),
        )
    }
    on_main(|| {
        setup();
        let ordinary_ltr = frame(|| build(false), LayoutDirection::Ltr, None);
        let ordinary_rtl = frame(|| build(false), LayoutDirection::Rtl, None);
        let directional_ltr = frame(|| build(true), LayoutDirection::Ltr, None);
        let directional_rtl = frame(|| build(true), LayoutDirection::Rtl, None);
        assert_eq!(
            ordinary_ltr, ordinary_rtl,
            "non-directional artwork is invariant"
        );
        assert_eq!(
            ordinary_ltr, directional_ltr,
            "the declaration preserves LTR"
        );
        assert!(
            mirror_failures(&ordinary_ltr, &ordinary_rtl, W as usize) > 100,
            "asymmetric visible artwork must distinguish mirroring from invariance"
        );
        assert_eq!(
            mirror_failures(&directional_ltr, &directional_rtl, W as usize),
            0
        );
    });
}

#[test]
fn horizontal_radio_keys_change_the_observed_choice_in_visual_order() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for key in [Key::ArrowLeft, Key::ArrowRight] {
                let selected = Signal::new(1_u8);
                let source = selected.clone();
                let app = WidgetApp::new(move || {
                    WidgetApp::root(
                        openapp_widgets::radio_group(source.clone())
                            .orientation(openapp_widgets::Orientation::Horizontal)
                            .option(0, "A")
                            .option(1, "B")
                            .option(2, "C")
                            .accessibility_label("RTL radio"),
                    )
                })
                .with_find_bar(openapp_widgets::find_bar_surface);
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 300.0,
                        height: 60.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let target = h
                    .find(openapp_platform::query::Query::label("RTL radio"))
                    .unique_ax()
                    .unwrap()
                    .widget_id();
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = Key::Tab;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                assert_eq!(h.focused_widget(), target);
                let increase = (key == Key::ArrowRight) != direction.is_rtl();
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = key.clone();
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let expected = if increase { 2 } else { 0 };
                if selected.peek() != expected {
                    failures.push(format!(
                        "{direction:?} {key:?}: 1 -> {}, expected {expected}",
                        selected.peek()
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn breadcrumb_mirrored_chip_hits_keep_logical_path_identity_after_direction_change() {
    on_main(|| {
        setup();
        let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = observed.clone();
        let app = WidgetApp::new(move || {
            let breadcrumb =
                openapp_widgets::breadcrumb(Signal::new(vec!["Home", "Docs"]), |s| s.to_string())
                    .width(200.0)
                    .height(24.0)
                    .accessibility_label("RTL path");
            let sink = sink.clone();
            breadcrumb.clicked().listen(move |entry: &(usize, &str)| {
                sink.borrow_mut().push((entry.0, entry.1.to_string()));
            });
            WidgetApp::root(
                openapp_widgets::column()
                    .width(300.0)
                    .height(80.0)
                    .padding(openapp_geo::Insets::symmetric(10.0, 20.0))
                    .child(breadcrumb),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 300.0,
                height: 80.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Ltr,
        ] {
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let id = h
                .find(openapp_platform::query::Query::label("RTL path"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let bounds = h.widget_bounds(id).unwrap();
            assert!(bounds.origin.x > 0.0 && bounds.origin.y > 0.0);
            let local_x = if direction.is_rtl() {
                bounds.size.width - 12.0
            } else {
                12.0
            };
            let _ = h.click_at(openapp_geo::space::Point::new(
                bounds.origin.x + local_x,
                bounds.origin.y + 12.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        assert_eq!(*observed.borrow(), vec![(0, "Home".to_string()); 3]);
    });
}

#[test]
fn number_field_stepper_and_editor_move_together_when_direction_changes() {
    on_main(|| {
        setup();
        let value = Signal::new(Some(5.0_f64));
        let source = value.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::number_field(source.clone())
                    .step(1.0)
                    .width(200.0)
                    .height(36.0)
                    .accessibility_label("RTL number"),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 200.0,
                height: 36.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let mut editor_positions = Vec::new();
        let mut failures = Vec::new();
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Ltr,
        ] {
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let id = h
                .find(openapp_platform::query::Query::label("RTL number"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let bounds = h.widget_bounds(id).unwrap();
            let editor = {
                let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                rt.descendants(id)
                    .into_iter()
                    .find(|id| {
                        rt.arena()
                            .get(*id)
                            .is_some_and(|w| w.type_name() == "TextField")
                    })
                    .expect("the real embedded editor must mount")
            };
            editor_positions.push(h.widget_bounds(editor).unwrap());
            let before = value.peek().unwrap();
            let x = if direction.is_rtl() {
                12.0
            } else {
                bounds.size.width - 12.0
            };
            let _ = h.click_at(openapp_geo::space::Point::new(
                bounds.origin.x + x,
                bounds.origin.y + 9.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if value.peek().unwrap() != before + 1.0 {
                failures.push(format!(
                    "{direction:?}: mirrored stepper click {before} -> {}",
                    value.peek().unwrap()
                ));
            }
        }
        if editor_positions[1].origin.x <= editor_positions[0].origin.x {
            failures.push(format!(
                "editor did not move out of the RTL stepper region: {editor_positions:?}"
            ));
        }
        assert_eq!(
            editor_positions[0], editor_positions[2],
            "direction round trip restores editor geometry"
        );
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn split_controls_place_logical_leading_panes_and_move_seams_visually_right() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for multi in [false, true] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let fraction = Signal::new(vec![0.3_f32, 0.7]);
                let weights = Signal::new(vec![0.3_f32, 0.7]);
                let (f, w) = (fraction.clone(), weights.clone());
                let app = WidgetApp::new(move || {
                    let first = openapp_widgets::text("first").accessibility_label("leading pane");
                    let last = openapp_widgets::text("last").accessibility_label("trailing pane");
                    let widget: Box<dyn Widget> = if multi {
                        Box::new(openapp_widgets::splitter(vec![first, last]).sizes(w.clone()))
                    } else {
                        Box::new(
                            openapp_widgets::Splitter::new_boxed(vec![
                                (first).into_boxed_widget(),
                                (last).into_boxed_widget(),
                            ])
                            .sizes(f.clone()),
                        )
                    };
                    WidgetApp::root(widget)
                })
                .with_find_bar(openapp_widgets::find_bar_surface);
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 300.0,
                        height: 80.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let first = h
                    .find(openapp_platform::query::Query::label("leading pane"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let last = h
                    .find(openapp_platform::query::Query::label("trailing pane"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let a = h.widget_bounds(first).unwrap();
                let b = h.widget_bounds(last).unwrap();
                if (a.origin.x > b.origin.x) != direction.is_rtl() {
                    failures.push(format!(
                        "multi={multi} {direction:?}: leading={a:?}, trailing={b:?}"
                    ));
                }
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = Key::Tab;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let root = h.app_mut().runtime_mut(WindowId::MAIN).unwrap().root();
                assert_eq!(
                    h.focused_widget(),
                    root,
                    "the split control receives the key"
                );
                let before = if multi {
                    weights.peek()[0]
                } else {
                    fraction.peek()[0]
                };
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = Key::ArrowRight;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let after = if multi {
                    weights.peek()[0]
                } else {
                    fraction.peek()[0]
                };
                if !((after - before).abs() > 0.0001 && ((after > before) != direction.is_rtl())) {
                    failures.push(format!(
                        "multi={multi} {direction:?} ArrowRight: {before} -> {after}"
                    ));
                }
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = Key::ArrowLeft;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let restored = if multi {
                    weights.peek()[0]
                } else {
                    fraction.peek()[0]
                };
                assert!(
                    (restored - before).abs() < 0.0001,
                    "opposite key restores the observed share"
                );
                let pane = h.widget_bounds(first).unwrap();
                let x = if direction.is_rtl() {
                    pane.origin.x
                } else {
                    pane.origin.x + pane.size.width
                };
                let from =
                    openapp_geo::space::Point::new(x, pane.origin.y + pane.size.height * 0.5);
                let _ = h.drag(from, openapp_geo::space::Point::new(x + 30.0, from.y), 3);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let dragged = if multi {
                    weights.peek()[0]
                } else {
                    fraction.peek()[0]
                };
                if !((dragged - restored).abs() > 0.05
                    && ((dragged > restored) != direction.is_rtl()))
                {
                    failures.push(format!(
                        "multi={multi} {direction:?} drag right: {restored} -> {dragged}"
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn color_picker_horizontal_keys_and_pointer_preserve_logical_color_channels() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        let mut clicked = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let color = Signal::new(openapp_paint::Color::from_hsv(120.0, 0.5, 0.8, 1.0));
            let source = color.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    openapp_widgets::color_picker(source.clone())
                        .width(200.0)
                        .height(200.0)
                        .accessibility_label("RTL color"),
                )
            })
            .with_find_bar(openapp_widgets::find_bar_surface);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 200.0,
                    height: 200.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let target = h
                .find(openapp_platform::query::Query::label("RTL color"))
                .unique_ax()
                .unwrap()
                .widget_id();
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::Tab;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            assert_eq!(h.focused_widget(), target);
            for key in [Key::ArrowRight, Key::ArrowLeft] {
                let before = color.peek();
                let increase = (key == Key::ArrowRight) != direction.is_rtl();
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = key.clone();
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let after = color.peek();
                if !((after.saturation() - before.saturation()).abs() > 0.005
                    && ((after.saturation() > before.saturation()) == increase))
                {
                    failures.push(format!(
                        "{direction:?} {key:?}: saturation {} -> {}",
                        before.saturation(),
                        after.saturation()
                    ));
                }
                assert!((after.hue() - before.hue()).abs() < 1.0);
                assert_eq!(after.a(), before.a());
            }
            let before = color.peek();
            let _ = h.click_at(openapp_geo::space::Point::new(
                if direction.is_rtl() { 160.0 } else { 40.0 },
                40.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_ne!(
                color.peek(),
                before,
                "pointer arm must write the bound color"
            );
            clicked.push(color.peek());
        }
        if clicked[0] != clicked[1] {
            failures.push(format!("mirrored SV clicks differ: {clicked:?}"));
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn tab_panel_keys_and_mirrored_header_clicks_change_the_bound_tab() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let selected = Signal::new(1_u8);
            let source = selected.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    openapp_widgets::tab_panel(source.clone())
                        .width(300.0)
                        .height(120.0)
                        .tab(0, "A", openapp_widgets::text("first"))
                        .tab(1, "B", openapp_widgets::text("middle"))
                        .tab(2, "C", openapp_widgets::text("last")),
                )
            })
            .with_find_bar(openapp_widgets::find_bar_surface);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 300.0,
                    height: 120.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::Tab;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let root = h.app_mut().runtime_mut(WindowId::MAIN).unwrap().root();
            assert_eq!(h.focused_widget(), root);
            for key in [Key::ArrowRight, Key::ArrowLeft] {
                selected.set(1);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let increase = (key == Key::ArrowRight) != direction.is_rtl();
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = key.clone();
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let expected = if increase { 2 } else { 0 };
                if selected.peek() != expected {
                    failures.push(format!(
                        "{direction:?} {key:?}: 1 -> {}, expected {expected}",
                        selected.peek()
                    ));
                }
            }
            selected.set(1);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.click_at(openapp_geo::space::Point::new(
                if direction.is_rtl() { 288.0 } else { 12.0 },
                12.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if selected.peek() != 0 {
                failures.push(format!(
                    "{direction:?}: mirrored leading header click kept {}",
                    selected.peek()
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn horizontal_scroll_starts_at_the_logical_leading_content_in_both_directions() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let first = Signal::new(false);
            let last = Signal::new(false);
            let (a, b) = (first.clone(), last.clone());
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    openapp_widgets::scroll_area(
                        openapp_widgets::row()
                            .width(300.0)
                            .height(40.0)
                            .child(
                                openapp_widgets::checkbox("First", a.clone())
                                    .width(150.0)
                                    .height(40.0),
                            )
                            .child(
                                openapp_widgets::checkbox("Last", b.clone())
                                    .width(150.0)
                                    .height(40.0),
                            ),
                    )
                    .horizontal(true)
                    .width(100.0)
                    .height(60.0)
                    .show_scrollbar(openapp_widgets::ScrollbarMode::Never),
                )
            })
            .with_find_bar(openapp_widgets::find_bar_surface);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 100.0,
                    height: 60.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.click_at(openapp_geo::space::Point::new(50.0, 20.0));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if !first.peek() || last.peek() {
                failures.push(format!(
                    "{direction:?}: leading viewport click set First={}, Last={}",
                    first.peek(),
                    last.peek()
                ));
            }
            let opposite = if direction.is_rtl() {
                LayoutDirection::Ltr
            } else {
                LayoutDirection::Rtl
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, opposite);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.click_at(openapp_geo::space::Point::new(50.0, 20.0));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if first.peek() || last.peek() {
                let first_id = h
                    .find(openapp_platform::query::Query::label("First"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let last_id = h
                    .find(openapp_platform::query::Query::label("Last"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let geometry = (h.widget_bounds(first_id), h.widget_bounds(last_id));
                let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                let mapping = rt
                    .arena()
                    .get(rt.root().unwrap())
                    .unwrap()
                    .mapping()
                    .resolve(opposite, openapp_geo::space::Rect::default());
                failures.push(format!("direction change {direction:?} -> {opposite:?}: First={}, Last={}, bounds={geometry:?}, scroll={:?}", first.peek(), last.peek(), mapping.scroll));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn code_area_gutter_hits_follow_direction_while_code_keys_keep_ltr_order() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let handle = std::rc::Rc::new(std::cell::RefCell::new(None));
            let sink = handle.clone();
            let app = WidgetApp::new(move || {
                let code = openapp_widgets::code_area(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("abcdefgh".to_string()),
                ))
                .width(300.0)
                .height(80.0)
                .accessibility_label("RTL code");
                sink.replace(Some(code.handle()));
                WidgetApp::root(code)
            })
            .with_find_bar(openapp_widgets::find_bar_surface);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 300.0,
                    height: 80.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let handle = handle.borrow_mut().take().unwrap();
            handle.set_caret(5);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.click_at(openapp_geo::space::Point::new(
                if direction.is_rtl() { 295.0 } else { 5.0 },
                10.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if handle.caret() != 0 {
                failures.push(format!(
                    "{direction:?}: gutter click moved byte 5 -> {}, expected line start",
                    handle.caret()
                ));
            }
            handle.set_caret(3);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowRight;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            assert_eq!(
                handle.caret(),
                4,
                "code is explicitly LTR in either UI direction"
            );
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowLeft;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            assert_eq!(handle.caret(), 3);
            assert_eq!(handle.text(), "abcdefgh");
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn date_time_halves_reorder_on_a_live_direction_change() {
    on_main(|| {
        setup();
        let selected = Signal::new(openapp_widgets::DateTime::new(
            openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
            openapp_widgets::Time::from_hms(10, 30, 0),
        ));
        let source = selected.clone();
        let original = selected.peek();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::date_time_picker(source.clone())
                    .width(300.0)
                    .height(40.0),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 300.0,
                height: 40.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let mut failures = Vec::new();
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Ltr,
        ] {
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let ids = {
                let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                let mut date = None;
                let mut time = None;
                for id in rt.descendants(rt.root().unwrap()) {
                    match crate::style_support::overlay::short(
                        rt.arena().get(id).unwrap().type_name(),
                    ) {
                        "DatePicker" => date = Some(id),
                        "TimePicker" => time = Some(id),
                        _ => {}
                    }
                }
                (
                    date.expect("mounted date half"),
                    time.expect("mounted time half"),
                )
            };
            let date = h.widget_bounds(ids.0).unwrap();
            let time = h.widget_bounds(ids.1).unwrap();
            assert!(date.size.width > 0.0 && time.size.width > 0.0);
            if (date.origin.x > time.origin.x) != direction.is_rtl() {
                failures.push(format!("{direction:?}: date={date:?}, time={time:?}"));
            }
            assert_eq!(
                selected.peek(),
                original,
                "layout never changes the selected date/time"
            );
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn tree_disclosure_keys_and_pointer_change_the_observed_expansion_in_rtl() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let expanded = Signal::new(std::collections::HashSet::<u32>::new());
            let source = expanded.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    openapp_widgets::Tree::new(
                        crate::style_support::roster::sweep_tree(),
                        openapp_widgets::TreeCell::display,
                    )
                    .expanded(source.clone())
                    .selection(Signal::new(openapp_model::Selection::single(0_u32)))
                    .width(300.0)
                    .height(120.0),
                )
            })
            .with_find_bar(openapp_widgets::find_bar_surface);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 300.0,
                    height: 120.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::Tab;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let root = h.app_mut().runtime_mut(WindowId::MAIN).unwrap().root();
            assert_eq!(h.focused_widget(), root);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = if direction.is_rtl() {
                    Key::ArrowLeft
                } else {
                    Key::ArrowRight
                };
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            if !expanded.peek().contains(&0) {
                failures.push(format!(
                    "{direction:?}: visual expansion key did not expand the root"
                ));
            }
            expanded.set([0_u32].into_iter().collect());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = if direction.is_rtl() {
                    Key::ArrowRight
                } else {
                    Key::ArrowLeft
                };
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            if expanded.peek().contains(&0) {
                failures.push(format!(
                    "{direction:?}: visual collapse key did not collapse the root"
                ));
            }
            expanded.set(std::collections::HashSet::new());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.click_at(openapp_geo::space::Point::new(
                if direction.is_rtl() { 292.0 } else { 8.0 },
                10.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if !expanded.peek().contains(&0) {
                failures.push(format!(
                    "{direction:?}: mirrored disclosure click did not expand the root"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn color_well_popup_children_use_the_resolved_popup_width() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = mount(
                || {
                    Box::new(
                        openapp_widgets::color_well(Signal::new(Some(openapp_paint::Color::rgb(
                            160, 40, 120,
                        ))))
                        .width(40.0)
                        .height(24.0)
                        .accessibility_label("popup width trigger"),
                    )
                },
                direction,
                |app| app,
            );
            let id = h
                .find(openapp_platform::query::Query::label("popup width trigger"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let bounds = h.widget_bounds(id).unwrap();
            let _ = h.click_at(openapp_geo::space::Point::new(
                bounds.origin.x + bounds.size.width * 0.5,
                bounds.origin.y + bounds.size.height * 0.5,
            ));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let (popup, picker) = {
                let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                let ids = rt.mounted_popup_ids();
                assert_eq!(ids.len(), 1, "the real panel must open");
                let picker = rt
                    .descendants(ids[0])
                    .into_iter()
                    .find(|id| {
                        rt.arena()
                            .get(*id)
                            .is_some_and(|w| w.type_name() == "ColorPicker")
                    })
                    .expect("the popup must contain the real HSV picker");
                (ids[0], picker)
            };
            let popup = h.widget_bounds(popup).unwrap();
            let picker = h.widget_bounds(picker).unwrap();
            assert!(popup.size.width > 0.0 && picker.size.width > 0.0);
            if picker.origin.x < popup.origin.x - 0.01
                || picker.origin.x + picker.size.width > popup.origin.x + popup.size.width + 0.01
            {
                failures.push(format!(
                    "{direction:?}: picker={picker:?} escapes resolved popup={popup:?}"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn column_view_columns_keys_and_item_hits_follow_live_direction_at_an_offset() {
    on_main(|| {
        setup();
        let selected = Signal::new(openapp_model::Selection::single(10u64));
        let source = selected.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::column()
                    .width(440.0)
                    .height(160.0)
                    .padding(20.0)
                    .child(
                        openapp_widgets::column_view(
                            crate::style_support::roster::miller(),
                            openapp_widgets::TreeCell::display,
                        )
                        .selection(source.clone())
                        .column_width(100.0)
                        .width(300.0)
                        .height(100.0)
                        .accessibility_label("RTL columns"),
                    ),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 440.0,
                height: 160.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let mut failures = Vec::new();
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Ltr,
        ] {
            selected.set(openapp_model::Selection::single(10));
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let id = h
                .find(openapp_platform::query::Query::label("RTL columns"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let bounds = h.widget_bounds(id).unwrap();
            assert!(bounds.origin.x > 0.0 && bounds.origin.y > 0.0);
            let items = h.ax_hits();
            let apple = items
                .iter()
                .find(|hit| hit.node.name.as_deref() == Some("Apples"))
                .unwrap();
            let child = items
                .iter()
                .find(|hit| hit.node.name.as_deref() == Some("Granny Smith"))
                .unwrap();
            if (apple.bounds.unwrap().origin.x < child.bounds.unwrap().origin.x)
                == direction.is_rtl()
            {
                failures.push(format!("{direction:?}: AX columns did not reflect"));
            }
            if h.focused_widget() != Some(id) {
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = Key::Tab;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
            }
            assert_eq!(h.focused_widget(), Some(id));
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = if direction.is_rtl() {
                    Key::ArrowLeft
                } else {
                    Key::ArrowRight
                };
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            if selected.peek().first() != Some(&100) {
                failures.push(format!(
                    "{direction:?}: entering child gave {:?}",
                    selected.peek()
                ));
            }
            // Reset the intended state so the reverse arm cannot be vacuous.
            selected.set(openapp_model::Selection::single(100));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = if direction.is_rtl() {
                    Key::ArrowRight
                } else {
                    Key::ArrowLeft
                };
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            if selected.peek().first() != Some(&10) {
                failures.push(format!(
                    "{direction:?}: leaving child gave {:?}",
                    selected.peek()
                ));
            }
            selected.set(openapp_model::Selection::single(10));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // Row two of the logical first column, away from all boundaries.
            let point = openapp_geo::space::Point::new(
                reflected_x_oracle(direction, bounds, bounds.origin.x + 50.0, 0.0),
                bounds.origin.y + apple.bounds.unwrap().size.height * 1.5,
            );
            let _ = h.click_at(point);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if selected.peek().first() != Some(&11) {
                failures.push(format!(
                    "{direction:?}: mirrored click gave {:?}",
                    selected.peek()
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn toast_logical_anchors_and_action_hits_follow_direction() {
    on_main(|| {
        setup();
        use openapp_widgets::{Toast, ToastPosition, ToastQueue};
        let mut failures = Vec::new();
        for position in [
            ToastPosition::TopLeading,
            ToastPosition::TopCenter,
            ToastPosition::TopTrailing,
            ToastPosition::BottomLeading,
            ToastPosition::BottomCenter,
            ToastPosition::BottomTrailing,
        ] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::button("host")))
                    .with_find_bar(openapp_widgets::find_bar_surface);
                let q = ToastQueue::new().position(position);
                let calls = std::rc::Rc::new(std::cell::Cell::new(0));
                let sink = calls.clone();
                let toast = Toast::info("Saved").action("Undo");
                toast
                    .action_activated()
                    .listen(move |_: &()| sink.set(sink.get() + 1));
                q.push(toast);
                let mut h = HeadlessHarness::new(
                    {
                        let detached_app = app;
                        let receiving_window = detached_app.primary_window();
                        detached_app.with_detached(
                            receiving_window,
                            openapp_widget::OverlayOrigin::Window,
                            {
                                let queue = q.clone();
                                move || queue
                            },
                        )
                    },
                    Size {
                        width: 800.0,
                        height: 600.0,
                    },
                );
                h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                for _ in 0..4 {
                    let _ = h.advance(std::time::Duration::from_millis(200));
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                }
                let margin = openapp_style::defaults::toast_margin(&Theme::light().spacing);
                let x = match position {
                    ToastPosition::TopLeading | ToastPosition::BottomLeading => margin,
                    ToastPosition::TopCenter | ToastPosition::BottomCenter => {
                        (800.0 - ToastQueue::TOAST_WIDTH) * 0.5
                    }
                    _ => 800.0 - ToastQueue::TOAST_WIDTH - margin,
                };
                let y = match position {
                    ToastPosition::TopLeading
                    | ToastPosition::TopCenter
                    | ToastPosition::TopTrailing => margin,
                    _ => 600.0 - ToastQueue::TOAST_HEIGHT - margin,
                };
                // The action is a measured part a gutter from the trailing edge,
                // its label padded by the button padding — one padding inside its
                // trailing end is inside it.
                let spacing = Theme::light().spacing;
                let logical_action_x = x + ToastQueue::TOAST_WIDTH
                    - openapp_style::defaults::toast_glyph_gutter(&spacing)
                    - openapp_style::defaults::button_padding(
                        &spacing,
                        openapp_style::ControlSize::Small,
                    )
                    .right;
                let point = openapp_geo::space::Point::new(
                    reflected_x_oracle(
                        direction,
                        openapp_geo::space::Rect::<openapp_geo::space::Window>::new(
                            0.0, 0.0, 800.0, 600.0,
                        ),
                        logical_action_x,
                        0.0,
                    ),
                    y + ToastQueue::TOAST_HEIGHT * 0.5,
                );
                let _ = h.click_at(point);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if calls.get() != 1 {
                    failures.push(format!(
                        "{position:?} {direction:?}: action fired {} times",
                        calls.get()
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn find_bar_live_direction_replaces_field_bounds_and_control_hit_regions() {
    on_main(|| {
        setup();
        use openapp_widget::FindBarRegion as R;
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                openapp_widgets::text_area(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("hello hello".to_string()),
                ))
                .accessibility_label("RTL document")
                .build(),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 800.0,
                height: 600.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Tab;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let _ = h.chord(Modifiers::ACCELERATOR, Key::Character("f".into()));
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let regions = [
            R::Disclosure,
            R::SearchField,
            R::Counter,
            R::NavPrev,
            R::NavNext,
            R::Close,
        ];
        let ltr: Vec<_> = regions
            .iter()
            .map(|region| {
                h.app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .unwrap()
                    .find_bar_region_rect_for_test(*region, false)
                    .unwrap()
            })
            .collect();
        let ltr_field = h.widget_bounds(h.focused_widget().unwrap()).unwrap();
        let window = openapp_geo::space::Rect::new(0.0, 0.0, 800.0, 600.0);
        let mut failures = Vec::new();
        h.app_mut()
            .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for (region, before) in regions.iter().zip(&ltr) {
            let actual = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .find_bar_region_rect_for_test(*region, false)
                .unwrap();
            let expected = reflected_rect_oracle(LayoutDirection::Rtl, window, *before);
            if actual != expected {
                failures.push(format!("{region:?}: {actual:?} != {expected:?}"));
            }
        }
        let rtl_field = h.widget_bounds(h.focused_widget().unwrap()).unwrap();
        if rtl_field != reflected_rect_oracle(LayoutDirection::Rtl, window, ltr_field) {
            failures.push("mounted editing field did not move with its chrome".into());
        }
        let disclosure = reflected_rect_oracle(LayoutDirection::Rtl, window, ltr[0]);
        let _ = h.click_at(openapp_geo::space::Point::new(
            disclosure.origin.x + disclosure.size.width * 0.5,
            disclosure.origin.y + disclosure.size.height * 0.5,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if !h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .find_bar_mut()
            .unwrap()
            .is_replace_mode()
        {
            failures.push("mirrored disclosure click did not open replacement controls".into());
        }
        let close = reflected_rect_oracle(LayoutDirection::Rtl, window, *ltr.last().unwrap());
        let _ = h.click_at(openapp_geo::space::Point::new(
            close.origin.x + close.size.width * 0.5,
            close.origin.y + close.size.height * 0.5,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .find_bar_content_bounds_for_test()
            .is_some()
        {
            failures.push("mirrored close click did not dismiss the bar".into());
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn decoration_bounds_include_partial_pixel_coverage_at_a_fractional_edge() {
    let plain = vec![0; (W * H * 4) as usize];
    let mut decorated = plain.clone();
    decorated[((36 * W + 1) * 4) as usize] = 128;
    let delta = decoration_delta(
        &decorated,
        &plain,
        openapp_geo::space::Rect::new(1.0, 23.5, 205.0, 13.0),
    );
    assert_eq!(delta, vec![(0, 13, [128, 0, 0, 0])]);
}

#[test]
#[should_panic(expected = "escaped the actual editor bounds")]
fn decoration_bounds_reject_pixels_wholly_outside_the_editor() {
    let plain = vec![0; (W * H * 4) as usize];
    let mut decorated = plain.clone();
    decorated[((37 * W + 1) * 4) as usize] = 128;
    let _ = decoration_delta(
        &decorated,
        &plain,
        openapp_geo::space::Rect::new(1.0, 23.5, 205.0, 13.0),
    );
}

#[test]
fn table_columns_and_resize_hits_share_direction_away_from_the_origin() {
    on_main(|| {
        setup();
        type CellPaintObservations = std::rc::Rc<
            std::cell::RefCell<
                Vec<(
                    u8,
                    usize,
                    openapp_geo::space::Rect<openapp_geo::space::Committed>,
                )>,
            >,
        >;
        struct CellProbe {
            column: u8,
            row: usize,
            rects: CellPaintObservations,
        }
        impl openapp_widget::Renderable for CellProbe {
            fn paint(
                &self,
                _: &mut openapp_widget::PaintCtx<'_>,
                bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
                self.rects
                    .borrow_mut()
                    .push((self.column, self.row, bounds));
            }
        }
        impl Widget for CellProbe {
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
        }
        let mut failures = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let rects = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let sink = rects.clone();
            let app = WidgetApp::new(move || {
                let sink = sink.clone();
                WidgetApp::root(
                    openapp_widgets::column()
                        .width(400.0)
                        .height(180.0)
                        .padding(20.0)
                        .child(
                            openapp_widgets::table_view(
                                crate::style_support::roster::sweep_table_filled(),
                            )
                            .width(300.0)
                            .height(120.0)
                            .accessibility_label("RTL table")
                            .cell_template(move |row, col, _| CellProbe {
                                row,
                                column: col.0,
                                rects: sink.clone(),
                            }),
                        ),
                )
            })
            .with_find_bar(openapp_widgets::find_bar_surface);
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 400.0,
                    height: 180.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let id = h
                .find(openapp_platform::query::Query::label("RTL table"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let bounds = h.widget_bounds(id).unwrap();
            assert!(bounds.origin.x > 0.0 && bounds.origin.y > 0.0);
            let cell = |column| {
                rects
                    .borrow()
                    .iter()
                    .rev()
                    .find(|(c, r, _)| *c == column && *r == 0)
                    .unwrap()
                    .2
            };
            let first = cell(0);
            let second = cell(1);
            if (first.origin.x < second.origin.x) == direction.is_rtl() {
                failures.push(format!("{direction:?}: cell order did not reflect"));
            }
            let pointer = openapp_geo::space::Point::new(
                reflected_x_oracle(direction, bounds, bounds.origin.x + first.size.width, 0.0),
                bounds.origin.y + (first.origin.y - bounds.origin.y) * 0.5,
            );
            let moved = openapp_geo::space::Point::new(
                pointer.x + if direction.is_rtl() { -20.0 } else { 20.0 },
                pointer.y,
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: pointer,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: moved,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: moved,
                    button: openapp_platform::MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if (cell(0).size.width - first.size.width - 20.0).abs() > 0.01 {
                failures.push(format!(
                    "{direction:?}: leading column resize {} -> {}",
                    first.size.width,
                    cell(0).size.width
                ));
            }
            assert_eq!(
                cell(1).size.width,
                second.size.width,
                "resizing one column must preserve the other's width"
            );
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn sheet_grid_pointer_frozen_cells_and_editor_anchor_follow_live_direction() {
    on_main(|| {
        setup();
        crate::w601602_rtl_capture_support::capture_if_requested();
        crate::w601602_capture_support::capture_if_requested();
        use openapp_grid::engine::{Frozen, Selection2D};
        use openapp_model::CellAddr;
        let selected = Signal::new(Selection2D::default());
        let source = selected.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::column()
                    .width(400.0)
                    .height(240.0)
                    .padding(20.0)
                    .child(
                        crate::style_support::roster::sweep_sheet()
                            .selection(source.clone())
                            .frozen(Frozen::new(1, 1)),
                    ),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 240.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (id, scroll) = {
            let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            rt.descendants(rt.root().unwrap())
                .into_iter()
                .find_map(|id| {
                    let arena = rt.arena();
                    (arena.get(id)? as &dyn std::any::Any)
                        .downcast_ref::<openapp_widgets::SheetView>()
                        .map(|sheet| (id, sheet.controller().clone()))
                })
                .unwrap()
        };
        let cell = |h: &mut HeadlessHarness<WidgetApp>, row, col| {
            let bounds = h.widget_bounds(id).unwrap();
            let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let grids = rt.arena().get(id).unwrap().accessibility_grids();
            let rect = grids
                .into_iter()
                .flat_map(|(_, grid)| grid.rows)
                .flat_map(|row| row.cells.items)
                .find(|item| {
                    item.node.role == openapp_a11y::AxRole::Cell
                        && item.node.state.row_index == Some(row)
                        && item.node.state.col_index == Some(col)
                })
                .and_then(|item| item.rect)
                .expect("visible grid cell must publish real bounds");
            openapp_geo::space::Rect::new(
                bounds.origin.x + rect[0],
                bounds.origin.y + rect[1],
                rect[2],
                rect[3],
            )
        };
        let first_bounds = h.widget_bounds(id).unwrap();
        assert!(first_bounds.origin.x > 0.0 && first_bounds.origin.y > 0.0);
        let logical_cell =
            cell(&mut h, 1, 1).offset(-first_bounds.origin.x, -first_bounds.origin.y);
        let mut failures = Vec::new();
        for direction in [
            LayoutDirection::Ltr,
            LayoutDirection::Rtl,
            LayoutDirection::Ltr,
        ] {
            scroll.scroll_to(openapp_geo::space::Point::ZERO);
            selected.update(|s| s.click(CellAddr { row: 2, col: 2 }));
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let bounds = h.widget_bounds(id).unwrap();
            let expected = reflected_rect_oracle(
                direction,
                openapp_geo::space::Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
                logical_cell,
            )
            .offset(bounds.origin.x, bounds.origin.y);
            if cell(&mut h, 1, 1) != expected {
                failures.push(format!(
                    "{direction:?}: published grid cell did not reflect"
                ));
            }
            let _ = h.click_at(openapp_geo::space::Point::new(
                expected.origin.x + expected.size.width * 0.5,
                expected.origin.y + expected.size.height * 0.5,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if selected.peek().active() != (CellAddr { row: 1, col: 1 }) {
                failures.push(format!(
                    "{direction:?}: click selected {:?}",
                    selected.peek().active()
                ));
            }
            let frozen = cell(&mut h, 0, 0);
            let moving = cell(&mut h, 2, 2);
            scroll.scroll_to(openapp_geo::space::Point::new(20.0, 10.0));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                cell(&mut h, 0, 0),
                frozen,
                "the frozen corner must remain pinned"
            );
            let moved = cell(&mut h, 2, 2);
            let expected_dx = if direction.is_rtl() { 20.0 } else { -20.0 };
            if (moved.origin.x - moving.origin.x - expected_dx).abs() > 0.01 {
                failures.push(format!(
                    "{direction:?}: scrolled column moved the wrong way"
                ));
            }
            assert!((moved.origin.y - moving.origin.y + 10.0).abs() < 0.01);
            selected.update(|s| s.click(CellAddr { row: 1, col: 1 }));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::F2;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let editor = h
                .focused_widget()
                .expect("F2 must focus the mounted cell editor");
            assert_ne!(editor, id, "F2 must create and focus an editing field");
            let editor_bounds = h.widget_bounds(editor);
            // AX reports the visible pane fragment. The editor remains on
            // the full native cell, independently obtained before scrolling.
            let visible_cell = cell(&mut h, 1, 1);
            let cell_bounds: openapp_geo::Rect = expected.offset(expected_dx, -10.0);
            let (left, right) = if direction.is_rtl() {
                (bounds.origin.x, frozen.origin.x)
            } else {
                (
                    frozen.origin.x + frozen.size.width,
                    bounds.origin.x + bounds.size.width,
                )
            };
            let top = frozen.origin.y + frozen.size.height;
            let pane = openapp_geo::Rect::new(
                left,
                top,
                right - left,
                bounds.origin.y + bounds.size.height - top,
            );
            assert_eq!(
                visible_cell,
                cell_bounds
                    .intersection(pane)
                    .expect("selected cell has a visible pane fragment"),
                "AX must publish exactly the clipped part of the native full cell"
            );
            // The editor sits on its cell: its LEADING edge on the cell's
            // leading edge per direction, covering the cell's height, and it
            // may overhang a narrow cell like a spreadsheet editor — a
            // documented size band is a floor everywhere (w3-34 / w3-34b; the
            // coordinator's ruling (a) at the wave-4 reconcile).
            let on_its_cell = editor_bounds.is_some_and(|e| {
                let leading = if direction.is_rtl() {
                    ((e.origin.x + e.size.width) - (cell_bounds.origin.x + cell_bounds.size.width))
                        .abs()
                        < 0.01
                } else {
                    (e.origin.x - cell_bounds.origin.x).abs() < 0.01
                };
                leading
                    && (e.origin.y - cell_bounds.origin.y).abs() < 0.01
                    && e.size.width + 0.01 >= cell_bounds.size.width
                    && e.size.height + 0.01 >= cell_bounds.size.height
            });
            if !on_its_cell {
                let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let parent =
                    rt.bounds_snapshot_for_test()
                        .into_iter()
                        .find_map(|(candidate, _)| {
                            let mut children = Vec::new();
                            arena.get(candidate)?.children(&mut children);
                            children.contains(&editor).then_some(candidate)
                        });
                let parent_bounds = parent.and_then(|id| rt.bounds_for_test_support().get(id));
                let anchor = arena
                    .get(id)
                    .and_then(|widget| widget.as_grid_edit_control())
                    .and_then(|control| (control.anchor)());
                failures.push(format!("{direction:?}: editor {:?} {:?} bounds {editor_bounds:?}; parent {parent:?} bounds {parent_bounds:?}; declared anchor {anchor:?}; real cell {cell_bounds:?}",
                    editor, arena.get(editor).map(|widget| widget.type_name())));
            }
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::Escape;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let key: Key = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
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

fn reflected_x_oracle<S>(
    direction: LayoutDirection,
    region: openapp_geo::space::Rect<S>,
    x: f32,
    width: f32,
) -> f32 {
    if direction == LayoutDirection::Rtl {
        region.origin.x + (region.size.width - width - (x - region.origin.x))
    } else {
        x
    }
}

#[test]
fn non_text_filter_excludes_recorded_and_cached_text_before_replay() {
    struct TextProgram;
    impl openapp_paint::__private::ParagraphSeal for TextProgram {}
    impl Paragraph for TextProgram {
        fn intrinsic_size(&self) -> Size {
            Size {
                width: 8.0,
                height: 8.0,
            }
        }
        fn record(&self, painter: &mut openapp_paint::ParagraphRecorder) {
            let origin = openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO;
            painter.fill_rect(
                openapp_geo::space::Rect::new(origin.x, origin.y, 8.0, 8.0),
                &Paint::Solid(openapp_paint::Color::rgb(11, 57, 193)),
            );
        }
    }
    let recorded = TextProgram.recorded();
    for include_text in [false, true] {
        let mut backend = openapp_paint::test_support::MockPainter::new();
        let mut filtered = WithoutText::new(&mut backend, &[]);
        filtered.include_text = include_text;
        let origin = openapp_geo::space::Point::new(17.0, 23.0);
        filtered.draw_recorded_paragraph(&recorded, origin);
        filtered.draw_recorded_paragraph_cached(recorded.clone(), origin);
        assert!(
            filtered.images.is_empty(),
            "text replay must not become invariant image artwork"
        );
        drop(filtered);
        if include_text {
            assert_eq!(
                backend.paragraph_records.len(),
                2,
                "full captures retain both text operations"
            );
        } else {
            assert!(
                backend.calls.is_empty(),
                "non-text captures must discard text before recorded commands replay"
            );
        }
    }
}

#[test]
fn hairline_pixel_snap_reflects_fractional_positions_at_multiple_scales() {
    on_main(|| {
        use openapp_paint::test_support::{MockPainter, PaintCall};
        use openapp_widget::{HairlineStyle, WidgetArena};
        let theme = Theme::light();
        let arena = WidgetArena::new();
        for scale in [1.0, 1.25, 2.0] {
            let width = 128.0 / scale;
            for near in [-12.75, -12.5, -12.25, 0.0, 12.0, 12.25, 12.5, 12.75] {
                for thickness in [0.5, 1.0, 2.0] {
                    let capture = |direction: LayoutDirection, x: f32| {
                        let mut painter = MockPainter::new();
                        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                            &mut painter,
                            &theme,
                            scale,
                            openapp_geo::WidgetId::from_raw(
                                std::num::NonZeroU64::new(9001).unwrap(),
                            ),
                            &arena,
                        );
                        ctx.direction = direction;
                        HairlineStyle::fill_rule(
                            &mut ctx,
                            openapp_geo::space::Rect::new(x, 4.0, thickness, 12.0),
                            openapp_paint::Color::rgb(20, 80, 140),
                        );
                        match painter.calls.as_slice() {
                            [PaintCall::FillRect { rect, .. }] => *rect,
                            calls => panic!("one nonempty rule must paint exactly once: {calls:?}"),
                        }
                    };
                    let ltr = capture(LayoutDirection::Ltr, near);
                    let rtl = capture(LayoutDirection::Rtl, width - near - thickness);
                    assert!(
                        (rtl.origin.x - (width - ltr.origin.x - ltr.size.width)).abs() < 0.001,
                        "scale {scale}, near {near}, thickness {thickness}: {ltr:?} / {rtl:?}"
                    );
                    assert_eq!(ltr.size, rtl.size);
                    assert!((ltr.size.width * scale).fract().abs() < 0.001);
                }
            }
        }
    });
}
