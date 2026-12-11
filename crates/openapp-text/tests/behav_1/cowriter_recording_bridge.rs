//! Consumer construction round trip; native types occur only in the old-path oracle.
#![cfg(feature = "skia")]
use openapp_geo::LayoutDirection;
use openapp_geo::{
    space::{Local, Point, Rect},
    Size,
};
use openapp_paint::{Color, Font, GlyphPaint, Painter, Paragraph, ParagraphRecorder, Stroke};
use openapp_text::{
    FontCollection, FontStyle, FontWeight, LaidOutParagraph, ParagraphOptions, TextLayoutEngine,
    TextStyle,
};
const FACE: &[u8] = include_bytes!("../../test_fonts/NotoSerif-Regular.ttf");
struct Composition {
    paragraph: LaidOutParagraph,
    baseline: f32,
}
impl openapp_paint::__private::ParagraphSeal for Composition {}
impl Paragraph for Composition {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 320.0,
            height: 120.0,
        }
    }
    fn ink_bounds(&self) -> Rect<Local> {
        Rect::new(0.0, 0.0, 320.0, 120.0)
    }
    fn record(&self, recorder: &mut ParagraphRecorder) {
        recorder.with_save(|r| {
            r.translate(
                12.0,
                self.baseline - self.paragraph.first_baseline().unwrap(),
            );
            self.paragraph.record(r);
        });
    }
}
fn native_paragraph(
    face: skia_safe::Typeface,
    size: f32,
    width: f32,
    embolden: bool,
) -> skia_safe::textlayout::Paragraph {
    native_paragraph_for_text(face, size, width, embolden, "O+f")
}
fn native_paragraph_for_text(
    face: skia_safe::Typeface,
    size: f32,
    width: f32,
    embolden: bool,
    text: &str,
) -> skia_safe::textlayout::Paragraph {
    use skia_safe::textlayout::{
        FontCollection, ParagraphBuilder, ParagraphStyle, TextStyle, TypefaceFontProvider,
    };
    let mut face_style = face.font_style();
    if embolden {
        face_style = skia_safe::FontStyle::new(
            skia_safe::font_style::Weight::BOLD,
            face_style.width(),
            face_style.slant(),
        );
    }
    let mut provider = TypefaceFontProvider::new();
    provider.register_typeface(face, Some("G163Face"));
    let mut fonts = FontCollection::new();
    fonts.set_asset_font_manager(Some(provider.into()));
    let mut style = TextStyle::new();
    style.set_font_families(&["G163Face"]);
    style.set_font_size(size);
    style.set_font_style(face_style);
    if openapp_platform_services::font_rendering::font_rendering_policy().is_some()
        && std::env::var("OPENAPP_TEST_FONT_HINTING").as_deref() == Ok("none")
    {
        style.set_font_hinting(skia_safe::FontHinting::None);
    }
    let mut paint = skia_safe::Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(skia_safe::Color::BLACK);
    if width > 0.0 {
        paint.set_style(skia_safe::PaintStyle::StrokeAndFill);
        paint.set_stroke_width(width);
    }
    style.set_foreground_paint(&paint);
    let mut options = ParagraphStyle::new();
    options.set_text_style(&style);
    let mut builder = ParagraphBuilder::new(&options, fonts);
    builder.add_text(text);
    let mut paragraph = builder.build();
    paragraph.layout(f32::MAX);
    paragraph
}
fn public_paragraph(
    bytes: &[u8],
    member: usize,
    style: &TextStyle,
    line_height: f32,
) -> LaidOutParagraph {
    public_paragraph_for_text(bytes, member, style, line_height, "O+f")
}
fn public_paragraph_for_text(
    bytes: &[u8],
    member: usize,
    style: &TextStyle,
    line_height: f32,
    text: &str,
) -> LaidOutParagraph {
    let mut fonts = FontCollection::new();
    fonts.register_font(
        &Font::from_bytes_at_index(bytes, member).unwrap(),
        "G163Face",
    );
    TextLayoutEngine::with_font_collection(fonts).layout_with_paragraph_options(
        text,
        style,
        f32::INFINITY,
        ParagraphOptions::default().with_line_height(Some(line_height)),
        LayoutDirection::Ltr,
    )
}
fn pixels(draw: impl FnOnce(&mut openapp_paint::SkiaPainter<'_>)) -> Vec<u8> {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter, with_test_canvas};
    let info = skia_safe::ImageInfo::new_n32_premul((320, 120), None);
    let mut painter = build_test_painter(skia_safe::surfaces::raster(&info, None, None).unwrap());
    with_test_canvas(&mut painter, |c| {
        c.clear(skia_safe::Color::WHITE);
    });
    draw(&mut painter);
    let mut surface = drain_test_painter(painter).unwrap();
    surface
        .image_snapshot()
        .peek_pixels()
        .unwrap()
        .bytes()
        .unwrap()
        .to_vec()
}
#[test]
fn cowriter_existing_typeface_data_and_public_recording_retain_baseline_and_ink() {
    use openapp_paint::test_support::with_test_canvas;
    let external = std::env::var_os("OPENAPP_G163_FONT_FIXTURE").map(|p| std::fs::read(p).unwrap());
    let face = skia_safe::FontMgr::new()
        .new_from_data(
            skia_safe::Data::new_copy(external.as_deref().unwrap_or(FACE)),
            None,
        )
        .unwrap();
    let (bytes, member) = face.to_font_bytes().unwrap();
    let member = usize::try_from(member).unwrap();
    for size in [12.0, 19.5, 24.0, 48.0] {
        for width in [0.0, 0.3, 0.5] {
            for embolden in [false, true] {
                let native = native_paragraph(face.clone(), size, width, embolden);
                // CoWriter already owns this selected font and its metrics for math
                // placement. Supply its natural line box through the existing option;
                // the framework default deliberately uses a normalized 1.2 em box.
                let font = skia_safe::Font::from_typeface(face.clone(), size);
                let (_, metrics) = font.metrics();
                let line_height = (metrics.descent - metrics.ascent + metrics.leading) / size;
                let mut style = TextStyle::plain(size, Color::rgb(0, 0, 0));
                style.font_family = "G163Face".into();
                style.weight = if embolden
                    || face.font_style().weight() >= skia_safe::font_style::Weight::BOLD
                {
                    FontWeight::Bold
                } else {
                    FontWeight::Regular
                };
                style.style = if face.font_style().slant() == skia_safe::font_style::Slant::Upright
                {
                    FontStyle::Normal
                } else {
                    FontStyle::Italic
                };
                if width > 0.0 {
                    style.glyph_paint =
                        GlyphPaint::fill_and_stroke(Stroke::default().with_width(width)).unwrap();
                }
                let public = public_paragraph(&bytes, member, &style, line_height);
                assert!(
                    (native.max_intrinsic_width() - public.intrinsic_size().width).abs() < 0.01
                );
                let baseline = 80.25;
                let reference = pixels(|p| {
                    with_test_canvas(p, |c| {
                        native.paint(c, (12.0, baseline - native.alphabetic_baseline()))
                    })
                });
                let composition = Composition {
                    paragraph: public,
                    baseline,
                };
                let candidate =
                    pixels(|p| p.draw_recorded_paragraph(&composition.recorded(), Point::ZERO));
                let different = reference
                    .iter()
                    .zip(&candidate)
                    .filter(|(a, b)| a != b)
                    .count();
                if different != 0 {
                    eprintln!("font metrics {metrics:?}, line_height {line_height}, native lines {:?}, public size {:?}",native.get_line_metrics(),composition.paragraph.intrinsic_size());
                }
                assert_eq!(different,0,"exact baseline/face/paint round trip at size {size}, width {width}, embolden {embolden}; native baseline {}, public {}",native.alphabetic_baseline(),composition.paragraph.first_baseline().unwrap());
            }
        }
    }
}

#[test]
fn g257_public_group_preserves_all_192_fractional_native_glyph_placements() {
    let face = skia_safe::FontMgr::new()
        .new_from_data(
            skia_safe::Data::new_copy(include_bytes!("../../test_fonts/STIXTwoText-Italic.otf")),
            None,
        )
        .unwrap();
    let (bytes, member) = face.to_font_bytes().unwrap();
    let member = usize::try_from(member).unwrap();
    let mut cases = 0;
    for size in [18.0 * 0.65, 18.0 * 0.70, 18.0] {
        for text in ["2", "a", "b", "x"] {
            for x in [12.0, 12.25, 12.5, 12.75] {
                for baseline in [70.0, 70.25, 70.5, 70.75] {
                    let native = native_paragraph_for_text(face.clone(), size, 0.0, false, text);
                    let font = skia_safe::Font::from_typeface(face.clone(), size);
                    let (_, metrics) = font.metrics();
                    let mut style = TextStyle::plain(size, Color::rgb(0, 0, 0));
                    style.font_family = "G163Face".into();
                    style.style = FontStyle::Italic;
                    let public = public_paragraph_for_text(
                        &bytes,
                        member,
                        &style,
                        (metrics.descent - metrics.ascent + metrics.leading) / size,
                        text,
                    );
                    let child = public.recorded();
                    let native_baseline = native.alphabetic_baseline();
                    let public_baseline = public.first_baseline().unwrap();
                    let group = openapp_paint::RecordedParagraph::compose(
                        Size {
                            width: 320.0,
                            height: 120.0,
                        },
                        Rect::new(0.0, 0.0, 320.0, 120.0),
                        (0.0, 0.0),
                        |r| r.draw_paragraph(&child, Point::new(x, baseline - public_baseline)),
                    )
                    .unwrap();
                    drop(public);
                    drop(child);
                    let expected = pixels(|p| {
                        openapp_paint::test_support::with_test_canvas(p, |c| {
                            native.paint(c, (x, baseline - native_baseline))
                        })
                    });
                    let actual = pixels(|p| p.draw_recorded_paragraph(&group, Point::ZERO));
                    assert_eq!(expected,actual,"grouped selected face/member at {size}, {text}, x={x}, baseline={baseline}");
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 192);
}

#[test]
fn g257_grouped_math_keeps_one_outer_origin_under_receiving_transform_and_clip() {
    use openapp_paint::{test_support::with_test_canvas, Paint, RecordedParagraph};
    let face = skia_safe::FontMgr::new()
        .new_from_data(
            skia_safe::Data::new_copy(include_bytes!("../../test_fonts/STIXTwoText-Italic.otf")),
            None,
        )
        .unwrap();
    let (bytes, member) = face.to_font_bytes().unwrap();
    let member = usize::try_from(member).unwrap();
    let specifications = [
        ("a", 18.0, 12.25, 50.75),
        ("b", 18.0, 12.5, 76.25),
        ("x", 18.0, 65.75, 69.5),
        ("2", 18.0 * 0.65, 76.25, 55.75),
    ];
    let native: Vec<_> = specifications
        .iter()
        .map(|(text, size, _, _)| native_paragraph_for_text(face.clone(), *size, 0.0, false, text))
        .collect();
    let shaped: Vec<_> = specifications
        .iter()
        .map(|(text, size, _, _)| {
            let font = skia_safe::Font::from_typeface(face.clone(), *size);
            let (_, metrics) = font.metrics();
            let mut style = TextStyle::plain(*size, Color::rgb(0, 0, 0));
            style.font_family = "G163Face".into();
            style.style = FontStyle::Italic;
            public_paragraph_for_text(
                &bytes,
                member,
                &style,
                (metrics.descent - metrics.ascent + metrics.leading) / size,
                text,
            )
        })
        .collect();
    let children: Vec<_> = shaped
        .iter()
        .map(|p| (p.recorded(), p.first_baseline().unwrap()))
        .collect();
    let triangle = openapp_paint::PathBuilder::<Local>::new()
        .move_to(Point::new(90.25, 55.5))
        .line_to(Point::new(100.75, 65.25))
        .line_to(Point::new(90.25, 75.5))
        .close()
        .build();
    let group = RecordedParagraph::compose(
        Size {
            width: 120.0,
            height: 100.0,
        },
        Rect::new(0.0, 0.0, 120.0, 100.0),
        (0.0, 0.0),
        |r| {
            r.clip_rect(Rect::new(0.0, 0.0, 115.5, 99.25));
            for ((child, baseline), (_, _, x, y)) in children.iter().zip(&specifications) {
                r.draw_paragraph(child, Point::new(*x, *y - *baseline));
            }
            r.fill_rect(
                Rect::new(10.25, 55.25, 20.5, 0.75),
                &Paint::Solid(Color::rgb(0, 0, 0)),
            );
            r.fill_circle(
                Point::new(50.25, 64.75),
                1.25,
                &Paint::Solid(Color::rgb(0, 0, 0)),
            );
            r.fill_path(&triangle, &Paint::Solid(Color::rgb(0, 0, 0)));
        },
    )
    .unwrap();
    drop(shaped);
    drop(children);
    drop(triangle);
    assert_eq!(group.glyph_count(), 4);
    for dpi in [1.0, 1.5, 2.0] {
        for phase in [0.0, 0.25, 0.75] {
            for rotation in [0.0, 0.08_f32] {
                let setup = |p: &mut openapp_paint::SkiaPainter<'_>| {
                    with_test_canvas(p, |c| {
                        c.translate((phase + 20.0, phase + 2.0));
                        c.scale((dpi, dpi));
                        c.rotate(rotation.to_degrees(), None);
                        c.clip_rect(
                            skia_safe::Rect::from_xywh(0.0, 0.0, 180.0, 108.0),
                            None,
                            true,
                        );
                    })
                };
                let actual = pixels(|p| {
                    setup(p);
                    p.draw_recorded_paragraph(&group, Point::new(8.25, 1.75));
                });
                let expected = pixels(|p| {
                    setup(p);
                    // Independent native-device oracle: round only the OUTER placement,
                    // then invert the receiving affine map. Child baselines remain exact.
                    let origin = with_test_canvas(p, |canvas| {
                        let matrix = canvas.local_to_device_as_3x3();
                        let mut v = [0.0; 9];
                        matrix.get_9(&mut v);
                        let [a, b, tx, c, d, ty, _, _, _] = v.map(f64::from);
                        let x = (a * 8.25 + b * 1.75 + tx).round() - tx;
                        let y = (c * 8.25 + d * 1.75 + ty).round() - ty;
                        let determinant = a * d - b * c;
                        Point::<openapp_geo::space::Committed>::new(
                            ((d * x - b * y) / determinant) as f32,
                            ((a * y - c * x) / determinant) as f32,
                        )
                    });
                    p.save();
                    p.translate(origin.x, origin.y);
                    p.clip_rect(Rect::new(0.0, 0.0, 115.5, 99.25));
                    with_test_canvas(p, |canvas| {
                        for (paragraph, (_, _, x, y)) in native.iter().zip(&specifications) {
                            paragraph.paint(canvas, (*x, *y - paragraph.alphabetic_baseline()));
                        }
                    });
                    p.fill_rect(
                        Rect::new(10.25, 55.25, 20.5, 0.75),
                        &Paint::Solid(Color::rgb(0, 0, 0)),
                    );
                    p.fill_circle(
                        Point::new(50.25, 64.75),
                        1.25,
                        &Paint::Solid(Color::rgb(0, 0, 0)),
                    );
                    let triangle = openapp_paint::PathBuilder::new()
                        .move_to(Point::new(90.25, 55.5))
                        .line_to(Point::new(100.75, 65.25))
                        .line_to(Point::new(90.25, 75.5))
                        .close()
                        .build();
                    p.fill_path(&triangle, &Paint::Solid(Color::rgb(0, 0, 0)));
                    p.restore();
                });
                assert_eq!(actual,expected,"one group origin, fractional children and native vector coverage at dpi={dpi},phase={phase},rotation={rotation}");
            }
        }
    }
    {
        let mut pdf = Vec::new();
        let encoded = openapp_paint::pdf::encode_pdf(
            &mut pdf,
            &[Size {
                width: 120.0,
                height: 100.0,
            }],
            &Default::default(),
            Default::default(),
            |_, p| {
                p.draw_recorded_paragraph(&group, Point::ZERO);
                Ok(())
            },
        );
        match encoded {
            Err(openapp_paint::pdf::PdfError::BackendUnavailable) => {
                assert!(pdf.is_empty());
                return;
            }
            Ok(_) => {}
            Err(error) => panic!("native grouped PDF: {error}"),
        }
        assert!(pdf.windows(5).any(|v| v == b"/Font"));
        assert!(
            !pdf.windows(15).any(|v| v == b"/Subtype /Image"),
            "glyphs and vector marks must not become raster image objects"
        );
        if let Some(dir) = std::env::var_os("OPENAPP_DUMP_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                std::path::Path::new(&dir).join("g257-grouped-native-vector.pdf"),
                pdf,
            )
            .unwrap();
        }
    }
}
