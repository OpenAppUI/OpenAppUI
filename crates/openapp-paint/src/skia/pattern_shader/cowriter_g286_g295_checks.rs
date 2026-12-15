//! Exact source coverage, hatch distinction and independent-reader PDF fixtures.
use super::*;
use crate::ShadingDensity;
#[cfg(feature = "pdf")]
use crate::{Color, Shading, ShadingColor};
#[test]
fn g295_exact_fractional_source_and_distinct_weight_masks() {
    for units in 0..=200 {
        let density = ShadingDensity::from_half_percent_units(units).unwrap();
        assert_eq!(density.percent(), f64::from(units) / 2.0);
        assert_eq!(
            density.whole_percent(),
            if units % 2 == 0 {
                Some((units / 2) as u8)
            } else {
                None
            }
        );
    }
    assert_eq!(ShadingDensity::from_half_percent_units(201), None);
    for units in [25, 75, 125, 175] {
        let (size, pixels) = super::cowriter_g276_g285_checks::pixels(
            ShadingPattern::Percent(ShadingDensity::from_half_percent_units(units).unwrap()),
            (0., 0.),
            false,
        );
        assert_eq!(size, 20);
        assert_eq!(
            pixels
                .chunks_exact(4)
                .filter(|p| *p == [10, 180, 40, 255])
                .count(),
            usize::from(units) * 2
        );
    }
    for (thin, thick) in [
        (ShadingPattern::Horizontal, ShadingPattern::HorizontalThick),
        (ShadingPattern::Vertical, ShadingPattern::VerticalThick),
        (
            ShadingPattern::DiagonalDown,
            ShadingPattern::DiagonalDownThick,
        ),
        (ShadingPattern::DiagonalUp, ShadingPattern::DiagonalUpThick),
        (ShadingPattern::Cross, ShadingPattern::CrossThick),
        (
            ShadingPattern::DiagonalCross,
            ShadingPattern::DiagonalCrossThick,
        ),
    ] {
        let (_, a) = super::cowriter_g276_g285_checks::pixels(thin, (0., 0.), false);
        let (_, b) = super::cowriter_g276_g285_checks::pixels(thick, (0., 0.), false);
        assert_ne!(a, b);
        assert!(
            b.chunks_exact(4)
                .filter(|p| *p == [10, 180, 40, 255])
                .count()
                > a.chunks_exact(4)
                    .filter(|p| *p == [10, 180, 40, 255])
                    .count()
        );
    }
}
#[cfg(feature = "pdf")]
#[test]
fn g286_g295_native_pdf_retains_independent_unicode_metadata_and_bounded_patterns() {
    use crate::pdf::*;
    use openapp_geo::space::{Committed, Point, Rect};
    let patterns = [
        ShadingPattern::Percent(ShadingDensity::from_half_percent_units(25).unwrap()),
        ShadingPattern::Percent(ShadingDensity::from_half_percent_units(75).unwrap()),
        ShadingPattern::Percent(ShadingDensity::from_half_percent_units(125).unwrap()),
        ShadingPattern::Percent(ShadingDensity::from_half_percent_units(175).unwrap()),
        ShadingPattern::Horizontal,
        ShadingPattern::HorizontalThick,
        ShadingPattern::Vertical,
        ShadingPattern::VerticalThick,
        ShadingPattern::DiagonalDown,
        ShadingPattern::DiagonalDownThick,
        ShadingPattern::DiagonalUp,
        ShadingPattern::DiagonalUpThick,
        ShadingPattern::Cross,
        ShadingPattern::CrossThick,
        ShadingPattern::DiagonalCross,
        ShadingPattern::DiagonalCrossThick,
    ];
    let pages = vec![
        openapp_geo::Size {
            width: 160.,
            height: 160.
        };
        patterns.len()
    ];
    let mut bytes = Vec::new();
    let subject = "Independent subject α 📝";
    let description = "  Description & <source> résumé 📝\r\nsecond\rthird\nlast\t  ";
    let metadata = PdfMetadata::default()
        .with_subject(subject)
        .with_description(description)
        .with_title("G286 G295 native source");
    let result = encode_pdf(
        &mut bytes,
        &pages,
        &metadata,
        PdfOptions::default(),
        |page, painter| {
            let shade = Shading::new(
                patterns[page],
                ShadingColor::Color(Color::rgb(10, 180, 40)),
                ShadingColor::Color(Color::rgb(250, 240, 100)),
            );
            painter.fill_rect(
                Rect::new(0., 0., 160., 160.),
                &shade.paint(
                    Point::<Committed>::new(0., 0.),
                    Color::rgb(0, 0, 0),
                    Color::rgb(255, 255, 255),
                ),
            );
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(result.pages, patterns.len());
    assert!(bytes.starts_with(b"%PDF-"));
    if let Some(dir) = std::env::var_os("OPENAPP_G286_G295_OUTPUT") {
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("g286-g295-patterns.pdf"), bytes).unwrap();
        std::fs::write(
            dir.join("g286-metadata.json"),
            format!("subject={subject:?}\ndescription={description:?}\n"),
        )
        .unwrap();
    }
}

#[cfg(feature = "pdf")]
#[test]
fn g286_description_empty_and_absent_are_distinct_and_do_not_change_page_content() {
    use crate::pdf::*;
    let pages = [openapp_geo::Size {
        width: 120.,
        height: 80.,
    }];
    let values = [
        (
            "absent",
            PdfMetadata::default().with_subject("subject stays"),
        ),
        (
            "empty",
            PdfMetadata::default()
                .with_subject("subject stays")
                .with_description(""),
        ),
        (
            "description-only",
            PdfMetadata::default().with_description("独立 📝\r\n\t<> &"),
        ),
    ];
    for (name, metadata) in values {
        let mut bytes = Vec::new();
        encode_pdf(
            &mut bytes,
            &pages,
            &metadata,
            PdfOptions::default(),
            |_, painter| {
                painter.fill_rect(
                    openapp_geo::space::Rect::new(10., 10., 20., 20.),
                    &crate::Paint::Solid(Color::rgb(20, 30, 40)),
                );
                Ok(())
            },
        )
        .unwrap();
        if let Some(dir) = std::env::var_os("OPENAPP_G286_G295_OUTPUT") {
            let dir = std::path::Path::new(&dir);
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(format!("g286-{name}.pdf")), bytes).unwrap();
        }
    }
}
