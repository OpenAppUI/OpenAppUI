//! SOURCE-ONLY native signed-budget diagnostic. Not a selected production mechanism.
#![forbid(unsafe_code)]
use super::*;
use skia_safe::textlayout::{Paragraph, ParagraphBuilder, PlaceholderStyle, TextBaseline};

#[derive(Debug)]
struct Glyph {
    row: usize,
    source_utf8: u32,
    font: u32,
    size: f32,
    id: u16,
    x: f32,
    y: f32,
    // VisitorInfo::advance_x is the blob clip-right edge in pinned Skia,
    // not an intrinsic final-glyph advance. Keep it named honestly.
    blob_clip_right: f32,
}

fn glyphs(p: &mut Paragraph) -> Vec<Glyph> {
    let mut out = Vec::new();
    p.visit(|row, info| {
        if let Some(info) = info {
            for i in 0..info.count() {
                out.push(Glyph {
                    row,
                    source_utf8: info.utf8_starts()[i],
                    font: info.font().typeface().unique_id(),
                    size: info.font().size(),
                    id: info.glyphs()[i],
                    x: info.origin().x + info.positions()[i].x,
                    y: info.origin().y + info.positions()[i].y,
                    blob_clip_right: info.advance_x(),
                });
            }
        }
    });
    out
}

fn native(
    engine: &TextLayoutEngine,
    items: &[StyledLayoutItem],
    style: &TextStyle,
    width: f32,
) -> Paragraph {
    engine
        .layout_styled_items_with_options(
            items,
            style,
            width,
            ParagraphOptions::default(),
            crate::LayoutDirection::Ltr,
        )
        .into_native()
        .expect("actual native engine oracle")
}

fn signed_native(
    engine: &TextLayoutEngine,
    items: &[StyledLayoutItem],
    style: &TextStyle,
    width: f32,
    prefix_width: f32,
) -> Paragraph {
    let original = styled_items_retained_text(items);
    // Resolve direction from ORIGINAL source before adding a neutral transport.
    let base = resolved_style(style, &original, crate::Direction::Ltr);
    let opts = ParagraphOptions::default();
    let paragraph_style = translate_paragraph_style(&base, &original, &opts, false);
    let mut b = ParagraphBuilder::new(&paragraph_style, &engine.font_collection);
    b.add_placeholder(&PlaceholderStyle::new(
        prefix_width,
        0.0,
        skia_placeholder_alignment(PlaceholderVerticalAlign::Baseline),
        TextBaseline::Alphabetic,
        0.0,
    ));
    for item in items {
        match item {
            StyledLayoutItem::Text { text, style } => {
                let mut native_style =
                    resolved_over_base_to_skia(style, &base, &engine.font_collection);
                apply_rich_run_line_box(&mut native_style, opts.line_height, style);
                b.push_style(&native_style);
                b.add_text(text);
                b.pop();
            }
            StyledLayoutItem::Placeholder {
                size,
                align,
                baseline_offset,
            } => {
                b.add_placeholder(&PlaceholderStyle::new(
                    size.width,
                    size.height,
                    skia_placeholder_alignment(*align),
                    TextBaseline::Alphabetic,
                    placeholder_baseline_offset(size.height, *align, *baseline_offset),
                ));
            }
        }
    }
    let mut p = b.build();
    p.layout(width);
    p
}

fn raster(p: Paragraph, text: &str, width: i32, height: i32) -> Vec<u8> {
    use openapp_paint::Painter as _;
    let paragraph = crate::LaidOutParagraph::__p2_3_from_skia_parts(p, text.to_owned());
    let surface = skia_safe::surfaces::raster_n32_premul((width, height)).unwrap();
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.clear_active_clip(openapp_paint::Color::rgb(255, 255, 255));
    painter.draw_paragraph(&paragraph, openapp_geo::space::Point::ZERO);
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (width, height),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut bytes = vec![0; width as usize * height as usize * 4];
    assert!(surface.read_pixels(&info, &mut bytes, width as usize * 4, (0, 0)));
    bytes
}

fn measure(label: &str, items: &[StyledLayoutItem], style: TextStyle, width: f32, delta: f32) {
    let original = styled_items_retained_text(items);
    let transport = format!("\u{fffc}{original}");
    let engine = TextLayoutEngine::new();
    let mut ordinary = native(&engine, items, &style, width);
    let mut first = native(&engine, items, &style, width - delta);
    let first_width = first.max_width();
    let first_native_height = first.height();
    let ordinary_native_height = ordinary.height();
    let original_is_empty = original.is_empty();
    let ordinary_width = ordinary.max_width();
    assert!(first_width.is_finite() && ordinary_width.is_finite());
    assert!(first.height().is_finite() && ordinary.height().is_finite());
    // This transports the EFFECTIVE native budgets. It does not silently
    // claim authored placement when native min-content expands either budget.
    let prefix = ordinary_width - first_width;
    let residual = delta - prefix;
    let mut candidate = signed_native(&engine, items, &style, ordinary_width, prefix);
    let first_glyphs = glyphs(&mut first);
    let ordinary_glyphs = glyphs(&mut ordinary);
    let candidate_glyphs = glyphs(&mut candidate);
    let first_lines = first.get_line_metrics();
    let ordinary_lines = ordinary.get_line_metrics();
    let candidate_lines = candidate.get_line_metrics();
    assert!(
        original_is_empty || (!first_lines.is_empty() && !ordinary_lines.is_empty()),
        "nonempty native oracle must expose actual line metrics"
    );
    // Empty native paragraphs legitimately expose no line metrics. Their
    // source cut is zero; do not invent an authored native row.
    let first_cut = first_lines.first().map_or(0, |line| {
        crate::layout_types::byte_for_utf16_units(&original, line.end_including_newline)
    });
    let candidate_cut = candidate_lines.first().map(|line| {
        crate::layout_types::byte_for_utf16_units(
            &original,
            line.end_including_newline.saturating_sub(1),
        )
    });
    let first_slots: Vec<_> = first
        .get_rects_for_placeholders()
        .iter()
        .map(|r| r.rect)
        .collect();
    let candidate_slots: Vec<_> = candidate
        .get_rects_for_placeholders()
        .iter()
        .map(|r| r.rect)
        .collect();
    let source_objects: Vec<_> = original
        .char_indices()
        .filter(|(_, c)| *c == '\u{fffc}')
        .map(|(b, _)| b)
        .collect();
    let shape_key =
        |g: &Glyph, offset: u32| (g.source_utf8 - offset, g.font, g.size.to_bits(), g.id);
    let first_keys: Vec<_> = first_glyphs
        .iter()
        .filter(|g| g.row == 0)
        .map(|g| shape_key(g, 0))
        .collect();
    let candidate_keys: Vec<_> = candidate_glyphs
        .iter()
        .filter(|g| g.row == 0 && g.source_utf8 >= 3)
        .map(|g| shape_key(g, 3))
        .collect();
    let resolved = resolved_style(&style, &original, crate::Direction::Ltr);
    let native_direction =
        translate_paragraph_style(&resolved, &original, &ParagraphOptions::default(), false)
            .text_direction();
    let first_x_shift = if native_direction == skia_safe::textlayout::TextDirection::RTL {
        0.0
    } else {
        prefix
    };
    let original_first: Vec<_> = first_glyphs.iter().filter(|g| g.row == 0).collect();
    let candidate_first: Vec<_> = candidate_glyphs
        .iter()
        .filter(|g| g.row == 0 && g.source_utf8 >= 3)
        .collect();
    let first_position_delta = (first_keys == candidate_keys).then(|| {
        original_first
            .iter()
            .zip(&candidate_first)
            .fold((0.0_f32, 0.0_f32), |(dx, dy), (a, b)| {
                (
                    dx.max((a.x + first_x_shift - b.x).abs()),
                    dy.max((a.y - b.y).abs()),
                )
            })
    });
    let finite_positions = |gs: &[Glyph]| {
        gs.iter()
            .all(|g| g.x.is_finite() && g.y.is_finite() && g.blob_clip_right.is_finite())
    };
    assert!(
        finite_positions(&first_glyphs) && finite_positions(&ordinary_glyphs),
        "real oracle positions/clip edges finite"
    );
    let candidate_positions_finite = finite_positions(&candidate_glyphs);
    let candidate_width = candidate.max_width();
    let candidate_height = candidate.height();
    let candidate_min_content = candidate.min_intrinsic_width();
    let valid = candidate_height.is_finite() && candidate_height > 0.0;
    let artifact = format!(
        "original_source={original:?}\ntransport_source={transport:?}\nrequested_ordinary={width}\nauthored_delta={delta}\neffective_first={first_width}\neffective_ordinary={ordinary_width}\nfirst_native_height={first_native_height}\nordinary_native_height={ordinary_native_height}\noriginal_is_empty={original_is_empty}\nsigned_prefix_width={prefix}\nauthored_minus_effective_prefix={residual}\nresolved_native_direction={native_direction:?}\nfirst_cut_utf8={first_cut}\ncandidate_first_cut_utf8={candidate_cut:?}\nfirst_ordered_cluster_font_size_glyph_identity={}\nexpected_native_first_x_shift={first_x_shift}\nfirst_max_position_delta_xy={first_position_delta:?}\ncandidate_positions_finite={candidate_positions_finite}\ncandidate_native_width={candidate_width}\ncandidate_native_height={candidate_height}\ncandidate_native_min_content={candidate_min_content}\noriginal_object_bytes={source_objects:?}\nfirst_slots={first_slots:?}\ncandidate_slots_including_transport={candidate_slots:?}\nfirst_lines={first_lines:#?}\nordinary_lines={ordinary_lines:#?}\ncandidate_lines={candidate_lines:#?}\nfirst_glyphs={first_glyphs:#?}\nordinary_glyphs={ordinary_glyphs:#?}\ncandidate_glyphs={candidate_glyphs:#?}\nvalid_candidate_height={valid}\nqualification=diagnostic only; native prefix byte3/UTF16unit1 and ordinal1 must be removed from original-source queries; residual first-row placement and ink/PDF remain unproved\n",
        first_keys == candidate_keys,
    );
    eprintln!("F4A2_SIGNED_BUDGET {label}\n{artifact}");
    if let Some(root) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let dir = std::path::PathBuf::from(root).join(format!("f4a2-signed-budget-{label}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("native-measurement.txt"), artifact).unwrap();
        // Finite diagnostics record a cropped band plus a complete-height
        // raster up to declared limits. Negative overhang remains unproved.
        let raster_width = ordinary_width
            .max(first_width)
            .max(384.0)
            .ceil()
            .min(8192.0) as i32;
        let first_height = first_lines
            .first()
            .map_or(f64::from(first_native_height), |line| line.height)
            .ceil()
            .clamp(1.0, 4096.0) as i32;
        std::fs::write(
            dir.join("first-oracle.rgba"),
            raster(
                native(&engine, items, &style, width - delta),
                &original,
                raster_width,
                first_height,
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("first-oracle-size.txt"),
            format!("{raster_width} {first_height} RGBA8888 premultiplied\n"),
        )
        .unwrap();
        if valid {
            let height = candidate.height().ceil().clamp(1.0, 4096.0) as i32;
            std::fs::write(
                dir.join("candidate.rgba"),
                raster(
                    signed_native(&engine, items, &style, ordinary_width, prefix),
                    &transport,
                    raster_width,
                    height,
                ),
            )
            .unwrap();
            std::fs::write(dir.join("candidate-size.txt"), format!("{raster_width} {height} RGBA8888 premultiplied; limited8192x4096; negative overhang outside origin unproved\n")).unwrap();
        }
    }
    // Compatibility is reported; no assertion invents a feature RED.
}

fn base() -> TextStyle {
    TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0))
}
fn plain(text: &str) -> Vec<StyledLayoutItem> {
    vec![StyledLayoutItem::Text {
        text: text.into(),
        style: crate::resolved_style::ResolvedRunStyle::default(),
    }]
}
const LATIN: &str =
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma";

#[test]
fn signed_budget_latin_positive_hanging_justify() {
    for delta in [-40.0, 40.0] {
        for justify in [false, true] {
            let mut style = base();
            if justify {
                style.align = crate::TextAlign::Justify;
            }
            measure(
                &format!("latin-{delta}-{justify}"),
                &plain(LATIN),
                style,
                180.0,
                delta,
            );
        }
    }
}
#[test]
fn signed_budget_full_source_rtl_and_auto() {
    for direction in [crate::LayoutDirection::Rtl, crate::LayoutDirection::Auto] {
        let mut style = base();
        style.direction = direction;
        measure(
            &format!("rtl-{direction:?}"),
            &plain(
                "مرحبا بالعالم هذا نص عربي 123 mixed words ثم نص عربي آخر لاختبار السياق والاتجاه والأرقام 456",
            ),
            style,
            180.0,
            40.0,
        );
    }
}
#[test]
fn signed_budget_clusters_and_hardbreaks() {
    for (label, text) in [
        (
            "clusters",
            "office affine e\u{301} cafe\u{301} 👩‍👩‍👧‍👦 alpha βήτα gamma delta office affine e\u{301}",
        ),
        (
            "lf",
            "   alpha  beta gamma\n\n delta epsilon zeta eta theta iota kappa\n",
        ),
        (
            "crlf",
            "alpha beta\r\ngamma delta epsilon zeta eta theta iota kappa lambda",
        ),
    ] {
        measure(label, &plain(text), base(), 180.0, 40.0);
    }
}
#[test]
fn signed_budget_min_content_exhausted_and_empty() {
    measure(
        "oversized",
        &plain(
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 alpha beta gamma delta epsilon zeta",
        ),
        base(),
        60.0,
        20.0,
    );
    measure("exhausted", &plain(LATIN), base(), 100.0, 80.0);
    measure("empty", &plain(""), base(), 100.0, 40.0);
}
#[test]
fn signed_budget_styled_original_objects() {
    use crate::resolved_style::ResolvedRunStyle;
    let items = vec![
        StyledLayoutItem::Text {
            text: "alpha beta ".into(),
            style: ResolvedRunStyle::default(),
        },
        StyledLayoutItem::Placeholder {
            size: openapp_geo::Size {
                width: 32.0,
                height: 18.0,
            },
            align: PlaceholderVerticalAlign::Baseline,
            baseline_offset: Some(4.0),
        },
        StyledLayoutItem::Text {
            text: " gamma delta epsilon zeta eta theta iota kappa lambda ".into(),
            style: ResolvedRunStyle {
                bold: true,
                size: Some(24.0),
                ..Default::default()
            },
        },
        StyledLayoutItem::Placeholder {
            size: openapp_geo::Size {
                width: 25.0,
                height: 36.0,
            },
            align: PlaceholderVerticalAlign::Baseline,
            baseline_offset: None,
        },
        StyledLayoutItem::Text {
            text: " mu nu xi omicron pi rho sigma".into(),
            style: ResolvedRunStyle::default(),
        },
    ];
    measure("styled-objects", &items, base(), 180.0, 40.0);
}
