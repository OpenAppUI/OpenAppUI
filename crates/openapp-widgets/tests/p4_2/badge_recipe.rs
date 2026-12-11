//! w7-02: declared recipe, actual submissions, independently placed complete pixels.
//! No call to Badge's placement or ParagraphPlacement::origin_in in the reference.
use openapp_geo::space::{Committed, Point, Rect};
use openapp_paint::test_support::scene::{SceneOperation, SceneRecorder};
use openapp_paint::test_support::{build_test_painter, drain_test_painter, MockPainter};
use openapp_paint::{Color, Paint, Painter, Paragraph, Stroke};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::Widget;
use openapp_widgets::Badge;

#[derive(Clone, Copy, Debug)]
enum PlacementRecipe {
    InkCentre,
    AdvanceCentre,
}
struct CountRecipe<'a> {
    theme: &'a Theme,
    label: &'a str,
    count: u32,
    scale: f32,
    bounds: Rect<Committed>,
    font_size: f32,
    family: String,
    ink: Color,
    radius: f32,
    fill: Color,
    placement: PlacementRecipe,
}
#[derive(Clone, Copy, Debug)]
enum Mutation {
    Clean,
    AdvanceMode,
    Translate,
    FontSize,
    FontFamily,
    Ink,
    MissingParagraph,
    ExtraParagraph,
    PillSize,
    Radius,
    Material,
    Matrix,
    Clip,
}
struct Observation {
    ops: Vec<SceneOperation>,
    paragraphs: usize,
    pixels: Vec<u8>,
}
impl CountRecipe<'_> {
    fn paragraph(&self) -> openapp_text::LaidOutParagraph {
        if self.family.is_empty() {
            openapp_text::LaidOutParagraph::from_simple_string(
                self.label,
                self.font_size,
                self.ink,
                openapp_geo::LayoutDirection::Ltr,
            )
        } else {
            let mut style = openapp_text::TextStyle::plain(self.font_size, self.ink);
            style.font_family = self.family.clone();
            openapp_text::TextLayoutEngine::new().layout(
                self.label,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
        }
    }
    fn origin(&self, paragraph: &dyn Paragraph) -> Point<Committed> {
        let ink = paragraph.ink_bounds();
        let advance = paragraph.intrinsic_size();
        let (offset, size) = match self.placement {
            PlacementRecipe::InkCentre => (ink.origin, ink.size),
            PlacementRecipe::AdvanceCentre => (openapp_geo::space::Point::new(0.0, 0.0), advance),
        };
        // Both stock horizontal insets are equal: their centre is the allocation's centre.
        // The existing logical declaration is quantised to a 1/64px text grid,
        // before the renderer's separate nearest DEVICE grid decision.
        // Reproduce that declared recipe mathematically; never call origin_in.
        let quantise = |value: f32| (value * 64.0).round() / 64.0;
        Point::new(
            quantise(self.bounds.origin.x + (self.bounds.size.width - size.width) * 0.5 - offset.x),
            quantise(
                self.bounds.origin.y + (self.bounds.size.height - size.height) * 0.5 - offset.y,
            ),
        )
    }
    fn draw(&self, p: &mut dyn Painter, snapped: bool, mutation: Mutation) {
        let mut bounds = self.bounds;
        if matches!(mutation, Mutation::PillSize) {
            bounds.size.width += 1.0;
        }
        let radius = if matches!(mutation, Mutation::Radius) {
            self.radius - 1.0
        } else {
            self.radius
        };
        let fill = if matches!(mutation, Mutation::Material) {
            Color::rgb(23, 80, 190)
        } else {
            self.fill
        };
        if matches!(mutation, Mutation::Matrix) {
            p.translate(1.0, 0.0);
        }
        p.fill_rrect(bounds, radius, &Paint::Solid(fill));
        // Independent declared stock 1px boundary recipe; not paint_box_border.
        p.save();
        p.clip_rrect(bounds, radius);
        p.stroke_rrect(
            Rect::new(
                bounds.origin.x + 0.5,
                bounds.origin.y + 0.5,
                bounds.size.width - 1.0,
                bounds.size.height - 1.0,
            ),
            radius - 0.5,
            &Paint::Solid(openapp_style::defaults::border(self.theme)),
            &Stroke::default().with_width(1.0),
        );
        p.restore();
        let paragraph = self.paragraph();
        let mut origin = self.origin(&paragraph);
        if matches!(mutation, Mutation::AdvanceMode) {
            let size = paragraph.intrinsic_size();
            origin = Point::new(
                self.bounds.origin.x + (self.bounds.size.width - size.width) * 0.5,
                self.bounds.origin.y + (self.bounds.size.height - size.height) * 0.5,
            );
        }
        if matches!(mutation, Mutation::Translate) {
            origin.x += 1.0;
        }
        if snapped {
            // Independent device-grid calculation, never the production origin helper.
            origin.x = (f64::from(origin.x) * f64::from(self.scale)).round() as f32 / self.scale;
            origin.y = (f64::from(origin.y) * f64::from(self.scale)).round() as f32 / self.scale;
        }
        p.save();
        let mut clip = self.bounds;
        if matches!(mutation, Mutation::Clip) {
            clip.size.width -= 1.0;
        }
        p.clip_rect(clip);
        let altered;
        let paragraph: &dyn Paragraph = if matches!(
            mutation,
            Mutation::FontSize | Mutation::FontFamily | Mutation::Ink
        ) {
            let mut style = openapp_text::TextStyle::plain(
                self.font_size
                    + if matches!(mutation, Mutation::FontSize) {
                        1.0
                    } else {
                        0.0
                    },
                if matches!(mutation, Mutation::Ink) {
                    Color::rgb(210, 20, 130)
                } else {
                    self.ink
                },
            );
            if matches!(mutation, Mutation::FontFamily) {
                style.font_family = "OpenApp Mono".into();
            }
            altered = openapp_text::TextLayoutEngine::new().layout(
                self.label,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            );
            &altered
        } else {
            &paragraph
        };
        if !matches!(mutation, Mutation::MissingParagraph) {
            p.draw_paragraph(paragraph, origin);
        }
        if matches!(mutation, Mutation::ExtraParagraph) {
            p.draw_paragraph(paragraph, origin);
        }
        p.restore();
    }
}
fn capture(recipe: &CountRecipe<'_>, draw: impl FnOnce(&mut dyn Painter)) -> Observation {
    let side = (120.0 * recipe.scale) as i32;
    let info = skia_safe::ImageInfo::new(
        (side, side),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    let bg = recipe.theme.background;
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, bg.r(), bg.g(), bg.b()));
    surface.canvas().scale((recipe.scale, recipe.scale));
    let mut painter = build_test_painter(surface);
    let mut mock = MockPainter::new();
    let (ops, count, _scene) = {
        let mut recorder = SceneRecorder::new(&mut painter, &mut mock);
        draw(&mut recorder);
        recorder.finish()
    };
    assert_eq!(count, mock.paragraph_records().len());
    let mut surface = drain_test_painter(painter).unwrap();
    let mut pixels = vec![0; side as usize * side as usize * 4];
    assert!(surface.read_pixels(&info, &mut pixels, (side * 4) as usize, (0, 0)));
    Observation {
        ops,
        paragraphs: mock.paragraph_records().len(),
        pixels,
    }
}
fn validate(recipe: &CountRecipe<'_>, actual: &Observation) -> Result<(), String> {
    let submitted = capture(recipe, |p| recipe.draw(p, false, Mutation::Clean));
    if actual.paragraphs != 1 {
        return Err(format!("paragraph count {} != 1", actual.paragraphs));
    }
    if actual.ops.len() != submitted.ops.len() {
        return Err(format!(
            "operation count {} != {}",
            actual.ops.len(),
            submitted.ops.len()
        ));
    }
    for (index, (a, b)) in actual.ops.iter().zip(&submitted.ops).enumerate() {
        if a.operation != b.operation || a.matrix != b.matrix || a.clip != b.clip {
            return Err(format!("operation {index}: actual {a:?}; declared {b:?}"));
        }
    }
    let paragraph = recipe.paragraph();
    let origin = recipe.origin(&paragraph);
    for logical in [origin.x, origin.y] {
        let device = f64::from(logical) * f64::from(recipe.scale);
        assert!(
            (device.round() - device).abs() <= 0.5,
            "nearest device origin displacement"
        );
    }
    let reference = capture(recipe, |p| recipe.draw(p, true, Mutation::Clean));
    if actual.pixels != reference.pixels {
        return Err(format!(
            "complete frame differs at {} pixels",
            actual
                .pixels
                .chunks_exact(4)
                .zip(reference.pixels.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count()
        ));
    }
    Ok(())
}
fn recipe(theme: &Theme, count: u32, scale: f32, y: f32) -> CountRecipe<'_> {
    let label = match count {
        1 => "1",
        5 => "5",
        8 => "8",
        12 => "12",
        _ => "99+",
    };
    let computed = ComputedStyle::from_theme(theme);
    let font_size = computed.type_scale.caption;
    let paragraph = openapp_text::LaidOutParagraph::from_simple_string(
        label,
        font_size,
        theme.on_error,
        openapp_geo::LayoutDirection::Ltr,
    );
    let advance = paragraph.intrinsic_size();
    let height = (advance.height + 16.0 - 11.0).max(16.0);
    let width = (advance.width + 2.0 * openapp_style::defaults::badge_padding_x(&computed.spacing))
        .max(height);
    CountRecipe {
        theme,
        label,
        count,
        scale,
        bounds: Rect::new(10.0, y, width, height),
        font_size,
        family: String::new(),
        ink: theme.on_error,
        radius: height * 0.5,
        fill: openapp_style::defaults::badge_fill(theme),
        placement: PlacementRecipe::InkCentre,
    }
}
pub(super) fn assert_stock_badge(theme: &Theme, count: u32, scale: f32, y: f32) {
    let recipe = recipe(theme, count, scale, y);
    let badge = Badge::count(recipe.count);
    assert_eq!(
        Widget::intrinsic_size(
            &badge,
            &openapp_widget::MeasureCtx::new(
                &ComputedStyle::from_theme(theme),
                openapp_geo::LayoutDirection::Ltr,
                1.0
            )
        )
        .map(|i| i.size()),
        Some(recipe.bounds.size),
        "declared pill allocation"
    );
    let actual = capture(&recipe, |p| {
        let fixture = openapp_widgets_testkit::PaintFixture::new(theme).scale_factor(scale);
        openapp_widgets_testkit::paint_prepared_fixture(
            (&badge as &dyn Widget, recipe.bounds, &fixture),
            p,
        );
    });
    validate(&recipe, &actual)
        .unwrap_or_else(|e| panic!("Badge {count}, scale {scale}, y {y}: {e}"));
}
#[test]
fn canonical_badge_recipe_matches_actual_submissions_and_complete_pixels() {
    crate::common::on_main(|| {
        for theme in [Theme::light(), Theme::dark()] {
            for count in [1, 5, 8, 12, 100] {
                for scale in [1.0, 2.0] {
                    for y in [10.0, 10.25, 10.5, 10.75] {
                        assert_stock_badge(&theme, count, scale, y);
                    }
                }
            }
        }
    });
}
fn control(mutation: Mutation) {
    crate::common::on_main(move || {
        let theme = Theme::light();
        let recipe = recipe(&theme, 1, 1.0, 10.25);
        let actual = capture(&recipe, |p| recipe.draw(p, false, mutation));
        // RED-first transcript: every malformed submission failed as valid.
        // Permanent control: it must continue to be refused, without a tolerance.
        assert!(
            validate(&recipe, &actual).is_err(),
            "{mutation:?} escaped the recipe oracle"
        );
    });
}
macro_rules! controls {($($name:ident => $mutation:ident),* $(,)?)=>{$(#[test] fn $name(){control(Mutation::$mutation);})*};}
controls! {
    rejects_advance_placement=>AdvanceMode, rejects_one_pixel_translation=>Translate,
    rejects_wrong_font_size=>FontSize,rejects_wrong_font_family=>FontFamily,
    rejects_missing_paragraph=>MissingParagraph,rejects_extra_paragraph=>ExtraParagraph,
    rejects_wrong_pill_size=>PillSize,rejects_wrong_radius=>Radius,rejects_wrong_material=>Material,
    rejects_altered_ctm=>Matrix,rejects_altered_clip=>Clip,
}
#[test]
fn declared_advance_and_ink_recipes_are_distinct() {
    crate::common::on_main(|| {
        let theme = Theme::light();
        let mut r = recipe(&theme, 1, 1.0, 10.25);
        let p = r.paragraph();
        let ink = r.origin(&p);
        r.placement = PlacementRecipe::AdvanceCentre;
        assert_ne!(ink, r.origin(&p));
    });
}

#[test]
fn rejects_wrong_ink() {
    crate::common::on_main(|| {
        let theme = Theme::light();
        let r = recipe(&theme, 1, 1.0, 10.25);
        let actual = capture(&r, |p| r.draw(p, false, Mutation::Ink));
        assert!(
            validate(&r, &actual).is_err(),
            "wrong ink escaped the recipe oracle"
        );
    });
}
