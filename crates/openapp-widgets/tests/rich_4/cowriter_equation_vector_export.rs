//! Public construction/composition/export; no native text construction escape.
use openapp_geo::LayoutDirection;
use openapp_geo::{
    space::{Local, Point, Rect},
    Size,
};
use openapp_paint::{Color, Font, GlyphPaint, Paint, Paragraph, ParagraphRecorder, Stroke};
use openapp_text::{FontCollection, LaidOutParagraph, TextLayoutEngine, TextStyle};
struct Equation {
    glyphs: Vec<(LaidOutParagraph, Point<Local>)>,
}
impl openapp_paint::__private::ParagraphSeal for Equation {}
impl Paragraph for Equation {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 300.0,
            height: 140.0,
        }
    }
    fn ink_bounds(&self) -> Rect<Local> {
        Rect::new(0.0, 0.0, 300.0, 140.0)
    }
    fn record(&self, r: &mut ParagraphRecorder) {
        for (glyph, at) in &self.glyphs {
            r.with_save(|r| {
                r.translate(at.x, at.y - glyph.first_baseline().unwrap());
                glyph.record(r);
            });
        }
        r.fill_rect(
            Rect::new(85.0, 69.0, 60.0, 0.8),
            &Paint::Solid(Color::rgb(0, 0, 0)),
        );
    }
}
fn equation() -> Equation {
    let mut fonts = FontCollection::new();
    fonts.register_font(
        &Font::from_bytes(include_bytes!(
            "../../../openapp-text/test_fonts/NotoSerif-Regular.ttf"
        ))
        .unwrap(),
        "Equation exact face",
    );
    let engine = TextLayoutEngine::with_font_collection(fonts);
    // Math layout supplies each character's position; the shaper cannot turn
    // separate f/i boxes into one ligature or replace the caller's advances.
    let mut glyphs = Vec::new();
    for (text, x, y, size, width) in [
        ("x", 16.0, 78.0, 32.0, 0.5),
        ("=", 48.0, 78.0, 32.0, 0.0),
        ("a", 103.0, 58.0, 24.0, 0.3),
        ("b", 103.0, 102.0, 24.0, 0.3),
        ("+", 163.0, 78.0, 32.0, 0.0),
        ("f", 205.0, 78.0, 32.0, 0.5),
        ("i", 225.0, 78.0, 32.0, 0.5),
    ] {
        let mut style = TextStyle::plain(size, Color::rgb(0, 0, 0));
        style.font_family = "Equation exact face".into();
        if width > 0.0 {
            style.glyph_paint =
                GlyphPaint::fill_and_stroke(Stroke::default().with_width(width)).unwrap();
        }
        glyphs.push((
            engine.layout(text, &style, f32::INFINITY, LayoutDirection::Ltr),
            Point::new(x, y),
        ));
    }
    Equation { glyphs }
}
#[test]
fn cowriter_public_equation_composition_records_vector_pdf_and_screen_ink() {
    use openapp_paint::pdf::{encode_pdf, PdfMetadata, PdfOptions};
    use openapp_paint::test_support::{build_test_painter, drain_test_painter, with_test_canvas};
    use openapp_paint::Painter;
    let equation = equation();
    let recorded = equation.recorded();
    let mut pdf = Vec::new();
    let report = encode_pdf(
        &mut pdf,
        &[equation.intrinsic_size()],
        &PdfMetadata::default(),
        PdfOptions::default(),
        |_, p| {
            p.draw_recorded_paragraph(&recorded, Point::ZERO);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(report.pages, 1);
    assert!(pdf.starts_with(b"%PDF-"));
    let info = skia_safe::ImageInfo::new_n32_premul((300, 140), None);
    let mut painter = build_test_painter(skia_safe::surfaces::raster(&info, None, None).unwrap());
    with_test_canvas(&mut painter, |c| {
        c.clear(skia_safe::Color::WHITE);
    });
    painter.draw_recorded_paragraph(&recorded, Point::ZERO);
    let mut surface = drain_test_painter(painter).unwrap();
    let image = surface.image_snapshot();
    assert!(
        image
            .peek_pixels()
            .unwrap()
            .bytes()
            .unwrap()
            .chunks_exact(4)
            .filter(|p| p[0] < 180)
            .count()
            > 300
    );
    if let Some(path) = std::env::var_os("OPENAPP_G163_EVIDENCE_DIR") {
        let path = std::path::Path::new(&path);
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("equation.pdf"), pdf).unwrap();
        let png = image
            .encode(None, skia_safe::EncodedImageFormat::PNG, None)
            .unwrap();
        std::fs::write(path.join("equation-screen.png"), png.as_bytes()).unwrap();
    }
}
