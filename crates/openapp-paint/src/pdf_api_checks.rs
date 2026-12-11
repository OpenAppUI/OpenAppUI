use super::*;
#[test]
fn invalid_physical_inputs_never_write_or_enter_the_renderer() {
    let metadata = PdfMetadata::default();
    for size in [
        Size {
            width: 0.0,
            height: 72.0,
        },
        Size {
            width: 72.0,
            height: f32::NAN,
        },
        Size {
            width: f32::INFINITY,
            height: 72.0,
        },
    ] {
        let mut bytes = Vec::new();
        assert!(matches!(
            encode_pdf(
                &mut bytes,
                &[size],
                &metadata,
                Default::default(),
                |_, _| panic!("invalid geometry entered drawing")
            ),
            Err(PdfError::InvalidPageSize(0))
        ));
        assert!(bytes.is_empty());
    }
    for dpi in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut bytes = Vec::new();
        assert!(matches!(
            encode_pdf(
                &mut bytes,
                &[Size {
                    width: 72.0,
                    height: 72.0
                }],
                &metadata,
                PdfOptions { raster_dpi: dpi },
                |_, _| panic!("invalid DPI entered drawing")
            ),
            Err(PdfError::InvalidRasterDpi)
        ));
        assert!(bytes.is_empty());
    }
    assert!(matches!(
        encode_pdf(
            &mut Vec::new(),
            &[],
            &metadata,
            Default::default(),
            |_, _| panic!("empty document entered drawing")
        ),
        Err(PdfError::EmptyDocument)
    ));
}
#[cfg(feature = "pdf")]
#[test]
fn native_pdf_refuses_invalid_layer_state_without_panicking_or_reporting_success() {
    for invalid_opacity in [true, false] {
        let result = encode_pdf(
            &mut Vec::new(),
            &[Size {
                width: 72.0,
                height: 72.0,
            }],
            &Default::default(),
            Default::default(),
            |_, painter| {
                if invalid_opacity {
                    painter.push_layer(f32::NAN);
                }
                painter.pop_layer();
                Ok(())
            },
        );
        assert!(
            matches!(result, Err(PdfError::DrawingFailed { page: 0, .. })),
            "{result:?}"
        );
    }
}

#[cfg(feature = "pdf")]
#[test]
fn rust_drawing_panic_aborts_the_document_and_returns_a_typed_error() {
    let result = encode_pdf(
        &mut Vec::new(),
        &[Size {
            width: 72.0,
            height: 72.0,
        }],
        &Default::default(),
        Default::default(),
        |_, _| panic!("drawing failure"),
    );
    assert!(matches!(result, Err(PdfError::RenderPanicked(0))));
}

#[cfg(feature = "pdf")]
#[test]
fn g244_fractional_physical_paper_is_independent_of_raster_backing() {
    for dpi in [72.0, 144.0, 300.0, 117.5] {
        let pages = [
            Size {
                width: 595.2756,
                height: 841.8898,
            },
            Size {
                width: 841.8898,
                height: 595.2756,
            },
            Size {
                width: 612.0,
                height: 792.0,
            },
        ];
        let mut bytes = Vec::new();
        encode_pdf(
            &mut bytes,
            &pages,
            &Default::default(),
            PdfOptions { raster_dpi: dpi },
            |_, _| Ok(()),
        )
        .unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        let boxes: Vec<_> = raw
            .split("/MediaBox")
            .skip(1)
            .map(|part| {
                let inside = part.split('[').nth(1).unwrap().split(']').next().unwrap();
                inside
                    .split_whitespace()
                    .map(|n| n.parse::<f32>().unwrap())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(boxes.len(), pages.len());
        for (rect, page) in boxes.iter().zip(pages) {
            assert_eq!(rect.len(), 4);
            assert!((rect[2] - page.width).abs() < 0.002, "dpi={dpi}, {rect:?}");
            assert!((rect[3] - page.height).abs() < 0.002, "dpi={dpi}, {rect:?}");
        }
    }
}

#[cfg(feature = "pdf")]
#[test]
fn g244_links_and_destinations_use_the_exact_fractional_physical_origin() {
    for dpi in [72.0, 144.0, 300.0, 117.5] {
        let paper = Size {
            width: 595.2756,
            height: 841.8898,
        };
        let mut bytes = Vec::new();
        encode_pdf(
            &mut bytes,
            &[paper],
            &Default::default(),
            PdfOptions { raster_dpi: dpi },
            |_, painter| {
                let target = crate::PdfDestination::in_document(242244);
                painter.annotate_destination(openapp_geo::space::Point::new(13.25, 17.5), target);
                painter.annotate_destination_link(
                    openapp_geo::space::Rect::new(10.25, 20.5, 31.5, 12.25),
                    target,
                );
                Ok(())
            },
        )
        .unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        let destination = raw.split("/XYZ").nth(1).unwrap().split(']').next().unwrap();
        let coords: Vec<f32> = destination
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        assert!((coords[0] - 13.25).abs() < 0.002);
        assert!(
            (coords[1] - (paper.height - 17.5)).abs() < 0.002,
            "dpi={dpi}, {destination}"
        );
        let rect = raw
            .split("/Rect")
            .nth(1)
            .unwrap()
            .split('[')
            .nth(1)
            .unwrap()
            .split(']')
            .next()
            .unwrap();
        let coords: Vec<f32> = rect
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        assert!((coords[0] - 10.25).abs() < 0.002);
        assert!((coords[1] - (paper.height - 32.75)).abs() < 0.002);
        assert!(
            (coords[3] - (paper.height - 20.5)).abs() < 0.002,
            "dpi={dpi}, {rect}"
        );
    }
}
