//! Native comparative diagnostic child. No production mechanism selected.
#![forbid(unsafe_code)]
use super::*;
use skia_safe::textlayout::{Paragraph, ParagraphBuilder};
#[derive(Debug)]
struct NativeLine {
    source: std::ops::Range<usize>,
    end_index: usize,
    end_excluding_whitespace: usize,
    ascent: f64,
    descent: f64,
    unscaled_ascent: f64,
    left: f64,
    hard: bool,
    height: f64,
    baseline: f64,
    width: f64,
}
#[derive(Clone, Debug, PartialEq)]
struct Glyph {
    row: usize,
    source: u32,
    font: u32,
    size: f32,
    id: u16,
    x: f32,
    y: f32,
    advance: f32,
}
#[derive(Debug)]
struct Measurement {
    lines: Vec<NativeLine>,
    glyphs: Vec<Glyph>,
    width: f32,
    min_content: f32,
    height: f32,
}
fn capture(p: &mut Paragraph) -> Measurement {
    let lines = p
        .get_line_metrics()
        .into_iter()
        .map(|l| NativeLine {
            source: l.start_index..l.end_including_newline,
            end_index: l.end_index,
            end_excluding_whitespace: l.end_excluding_whitespaces,
            ascent: l.ascent,
            descent: l.descent,
            unscaled_ascent: l.unscaled_ascent,
            left: l.left,
            hard: l.hard_break,
            height: l.height,
            baseline: l.baseline,
            width: l.width,
        })
        .collect();
    let mut glyphs = Vec::new();
    p.visit(|row, info| {
        if let Some(info) = info {
            let origin = info.origin();
            let positions = info.positions();
            for i in 0..info.count() {
                let advance = if i + 1 < info.count() {
                    positions[i + 1].x - positions[i].x
                } else {
                    info.advance_x() - origin.x - positions[i].x
                };
                glyphs.push(Glyph {
                    row,
                    source: info.utf8_starts()[i],
                    font: info.font().typeface().unique_id(),
                    size: info.font().size(),
                    id: info.glyphs()[i],
                    x: origin.x + positions[i].x,
                    y: origin.y + positions[i].y,
                    advance,
                });
            }
        }
    });
    Measurement {
        lines,
        glyphs,
        width: p.max_width(),
        min_content: p.min_intrinsic_width(),
        height: p.height(),
    }
}
fn zero_prefix(
    engine: &TextLayoutEngine,
    text: &str,
    style: &TextStyle,
    cut: usize,
    width: f32,
) -> Paragraph {
    assert!(text.is_char_boundary(cut));
    let opts = ParagraphOptions::default();
    let resolved = resolved_style(style, text, crate::Direction::Ltr);
    let para_style = translate_paragraph_style(&resolved, text, &opts, false);
    let normal = translate_text_style(&resolved, &opts, &engine.font_collection);
    let mut zero = normal.clone();
    zero.set_font_size(0.0);
    let mut builder = ParagraphBuilder::new(&para_style, &engine.font_collection);
    builder.push_style(&zero);
    builder.add_text(&text[..cut]);
    builder.pop();
    builder.push_style(&normal);
    builder.add_text(&text[cut..]);
    builder.pop();
    let mut p = builder.build();
    p.layout(width);
    p
}
fn raw(
    engine: &TextLayoutEngine,
    text: &str,
    style: &TextStyle,
    width: f32,
    cap: bool,
) -> Paragraph {
    engine
        .layout_with_paragraph_options(
            text,
            style,
            width,
            ParagraphOptions {
                max_lines: cap.then_some(1),
                ..Default::default()
            },
            crate::LayoutDirection::Ltr,
        )
        .into_native()
        .expect("actual pinned native paragraph")
}
fn first_signature(m: &Measurement) -> Vec<(u32, u32, u32, u16, u32, u32, u32)> {
    m.glyphs
        .iter()
        .filter(|g| g.row == 0)
        .map(|g| {
            (
                g.source,
                g.font,
                g.size.to_bits(),
                g.id,
                g.x.to_bits(),
                g.y.to_bits(),
                g.advance.to_bits(),
            )
        })
        .collect()
}
fn native_pixels(native: Paragraph, text: &str, width: i32, height: i32) -> Vec<u8> {
    use openapp_paint::Painter as _;
    let paragraph = crate::LaidOutParagraph::__p2_3_from_skia_parts(native, text.to_owned());
    let surface =
        skia_safe::surfaces::raster_n32_premul((width, height)).expect("native measurement raster");
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.clear_active_clip(openapp_paint::Color::rgb(255, 255, 255));
    painter.draw_paragraph(
        &paragraph,
        openapp_geo::space::Point::<openapp_geo::space::Committed>::ZERO,
    );
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (width, height),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut rgba = vec![0; width as usize * height as usize * 4];
    assert!(surface.read_pixels(&info, &mut rgba, width as usize * 4, (0, 0)));
    rgba
}
fn tail_signature(measurement: &Measurement, cut: usize) -> Vec<(u32, u32, u32, u16, u32)> {
    let mut signature: Vec<_> = measurement
        .glyphs
        .iter()
        .filter(|glyph| glyph.source as usize >= cut)
        .map(|glyph| {
            (
                glyph.source,
                glyph.font,
                glyph.size.to_bits(),
                glyph.id,
                glyph.advance.to_bits(),
            )
        })
        .collect();
    signature.sort_unstable();
    signature
}
fn compare(label: &str, text: &str, style: TextStyle, first_width: f32, ordinary_width: f32) {
    let engine = TextLayoutEngine::new();
    let oracle = capture(&mut raw(&engine, text, &style, first_width, false));
    let capped = capture(&mut raw(&engine, text, &style, first_width, true));
    let ordinary = capture(&mut raw(&engine, text, &style, ordinary_width, false));
    assert!(
        !oracle.lines.is_empty() && !oracle.glyphs.is_empty(),
        "native corpus must actually shape"
    );
    assert!(
        oracle
            .glyphs
            .iter()
            .all(|g| g.x.is_finite() && g.y.is_finite() && g.advance.is_finite()),
        "native paint positions must be finite"
    );
    eprintln!("F4A2_ENGINE_BUDGET label={label} effective_native_width={} min_content={} native_height={}",oracle.width,oracle.min_content,oracle.height);
    assert!(
        oracle.lines.iter().all(|l| l.height.is_finite()
            && l.baseline.is_finite()
            && l.width.is_finite()
            && l.ascent.is_finite()
            && l.descent.is_finite()
            && l.unscaled_ascent.is_finite()
            && l.left.is_finite()),
        "real finite native line metrics"
    );
    let native_ends: Vec<_> = oracle
        .lines
        .iter()
        .map(|line| {
            (
                line.source.clone(),
                line.end_index,
                line.end_excluding_whitespace,
            )
        })
        .collect();
    eprintln!("F4A2_NATIVE_UTF16_LINE_ENDS label={label} ranges_end_whitespace={native_ends:?}");
    eprintln!(
        "F4A2_HARD_BREAKS label={label} count={}",
        oracle.lines.iter().filter(|l| l.hard).count()
    );
    assert!(
        oracle
            .glyphs
            .iter()
            .all(|g| (g.source as usize) <= text.len() && text.is_char_boundary(g.source as usize)),
        "actual native UTF8 cluster identity"
    );
    // LineMetrics is UTF16; VisitorInfo source clusters are UTF8. Retain both explicitly.
    let cut = crate::layout_types::byte_for_utf16_units(text, oracle.lines[0].source.end);
    let row_height = oracle.lines[0].height.ceil() as i32;
    let pixel_width = oracle
        .width
        .max(ordinary.width)
        .max(384.0)
        .ceil()
        .min(8192.0) as i32;
    assert!(row_height > 0 && row_height < 4096);
    let original_pixels = native_pixels(
        raw(&engine, text, &style, first_width, false),
        text,
        pixel_width,
        row_height,
    );
    let capped_pixels = native_pixels(
        raw(&engine, text, &style, first_width, true),
        text,
        pixel_width,
        row_height,
    );
    let changed_pixels = original_pixels
        .chunks_exact(4)
        .zip(capped_pixels.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    eprintln!("F4A2_FIRST_PIXELS label={label} width={pixel_width} height={row_height} changed_pixels={changed_pixels}");
    if let Some(dir) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let dir = std::path::PathBuf::from(dir).join(format!("f4a2-probe-{label}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("original-first.rgba"), original_pixels).unwrap();
        std::fs::write(dir.join("capped-first.rgba"), capped_pixels).unwrap();
        std::fs::write(
            dir.join("rgba-size.txt"),
            format!("{pixel_width} {row_height} RGBA8888 premultiplied\n"),
        )
        .unwrap();
    }

    assert!(text.is_char_boundary(cut));
    eprintln!("F4A2_NATIVE_SOURCE label={label} source={text:?} first={first_width} ordinary={ordinary_width} first_cut_utf8={cut} raw_first_range_utf16={:?}",oracle.lines[0].source);
    eprintln!(
        "F4A2_FIRST_CAP label={label} first_paint_matches={} oracle={oracle:?} capped={capped:?}",
        first_signature(&oracle) == first_signature(&capped)
    );
    if cut == 0 || cut == text.len() {
        eprintln!(
            "F4A2_REJECT label={label} reason=no_native_continuation_cut ordinary={ordinary:?}"
        );
        if let Some(dir) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            let dir = std::path::PathBuf::from(dir).join(format!("f4a2-probe-{label}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("native-measurement.txt"),format!("source={text:?}\nfirst_requested={first_width}\nordinary_requested={ordinary_width}\nfirst_cut_utf8={cut}\nreject=no_native_continuation_cut\noracle={oracle:#?}\ncapped={capped:#?}\nordinary={ordinary:#?}\n")).unwrap();
        }
        return;
    }
    let candidate = capture(&mut zero_prefix(&engine, text, &style, cut, ordinary_width));
    let expected = tail_signature(&ordinary, cut);
    let actual = tail_signature(&candidate, cut);
    let first_painted_tail = candidate
        .glyphs
        .iter()
        .filter(|glyph| glyph.source as usize >= cut && glyph.size > 0.0)
        .min_by_key(|glyph| glyph.row)
        .map(|glyph| (glyph.row, glyph.source, glyph.x, glyph.y));
    let candidate_height = candidate.height.ceil().clamp(1.0, 4096.0) as i32;
    let candidate_raster_valid = candidate.height.is_finite() && candidate.height > 0.0;
    let candidate_pixels = candidate_raster_valid.then(|| {
        native_pixels(
            zero_prefix(&engine, text, &style, cut, ordinary_width),
            text,
            pixel_width,
            candidate_height,
        )
    });
    let hidden_painted = candidate
        .glyphs
        .iter()
        .any(|g| (g.source as usize) < cut && g.size > 0.0);
    eprintln!("F4A2_ZERO_PREFIX label={label} tail_cluster_font_glyph_advance_identity={} hidden_nonzero_glyph={} ordinary={ordinary:?} candidate={candidate:?}",expected==actual,hidden_painted);
    if let Some(dir) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let dir = std::path::PathBuf::from(dir).join(format!("f4a2-probe-{label}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("candidate-raster-status.txt"),format!("valid_native_height={} native_height={}; invalid height is a mechanism REJECT, never featureRED\n",candidate_raster_valid,candidate.height)).unwrap();
        if let Some(rgba) = candidate_pixels {
            std::fs::write(dir.join("raw-zero-prefix.rgba"), rgba).unwrap();
        }
        std::fs::write(dir.join("raw-zero-prefix-size.txt"),format!("{pixel_width} {candidate_height} RGBA8888 premultiplied; raster limited to8192x4096; native metrics retain full dimensions\n")).unwrap();

        std::fs::write(dir.join("native-measurement.txt"),format!("source={text:?}\nfirst_requested={first_width}\nordinary_requested={ordinary_width}\nfirst_cut_utf8={cut}\nfirst_capped_identity={}\ntail_identity={}\nhidden_nonzero_glyphs={hidden_painted}\noracle={oracle:#?}\ncapped={capped:#?}\nordinary={ordinary:#?}\nraw_zero_prefix={candidate:#?}\nfirst_painted_tail={first_painted_tail:?}\nraw_candidate_raster_height={candidate_height}\ncompatibility=raw diagnostic only; CSS min-content, complete query/recording and PDF remain unproved\n",first_signature(&oracle)==first_signature(&capped),expected==actual)).unwrap();
    }

    // Compatibility outcomes are diagnostics, not assertions manufacturing a feature RED.
    // This stage supplies no composed LaidOutParagraph, geometry, source edit or export promise.
}
fn base() -> TextStyle {
    TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0))
}
const LATIN: &str =
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma";
#[test]
fn native_capped_first_and_zero_prefix_latin_widths_and_justify() {
    for delta in [-40.0, 40.0] {
        for justify in [false, true] {
            let mut s = base();
            if justify {
                s.align = crate::TextAlign::Justify;
            }
            compare(
                &format!("latin-delta{delta}-justify{justify}"),
                LATIN,
                s,
                180.0 - delta,
                180.0,
            );
        }
    }
}
#[test]
fn native_capped_first_and_zero_prefix_rtl_mixed_full_source_context() {
    for direction in [crate::LayoutDirection::Rtl, crate::LayoutDirection::Auto] {
        let mut s = base();
        s.direction = direction;
        compare(&format!("rtl-{direction:?}"),"مرحبا بالعالم هذا نص عربي 123 mixed words ثم نص عربي آخر لاختبار السياق والاتجاه والأرقام 456",s,140.0,180.0);
    }
}
#[test]
fn native_capped_first_and_zero_prefix_cluster_boundaries() {
    compare("clusters","office affine e\u{301} cafe\u{301} 👩‍👩‍👧‍👦 alpha βήτα gamma delta office affine e\u{301} cafe\u{301} 👩‍👩‍👧‍👦 alpha βήτα gamma",base(),140.0,180.0);
}
#[test]
fn native_capped_first_and_zero_prefix_whitespace_hardbreaks() {
    for (index, text) in [
        "   alpha  beta gamma\n\n delta epsilon zeta eta theta iota kappa\n",
        "alpha beta\r\ngamma delta epsilon zeta eta theta iota kappa lambda",
    ]
    .into_iter()
    .enumerate()
    {
        compare(&format!("whitespace-{index}"), text, base(), 140.0, 180.0);
    }
}
#[test]
fn native_capped_first_and_zero_prefix_oversized_native_overflow_control() {
    compare("unbreakable","abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 alpha beta gamma delta epsilon zeta",base(),40.0,60.0);
}
fn styled_raw(
    engine: &TextLayoutEngine,
    items: &[StyledLayoutItem],
    base: &TextStyle,
    width: f32,
    cut: usize,
    cap: bool,
) -> Paragraph {
    let text = styled_items_retained_text(items);
    let base = resolved_style(base, &text, crate::Direction::Ltr);
    let opts = ParagraphOptions {
        max_lines: cap.then_some(1),
        ..Default::default()
    };
    let para_style = translate_paragraph_style(&base, &text, &opts, false);
    let mut b = ParagraphBuilder::new(&para_style, &engine.font_collection);
    let mut offset = 0;
    for item in items {
        match item {
            StyledLayoutItem::Text { text, style } => {
                let middle = cut.saturating_sub(offset).min(text.len());
                assert!(text.is_char_boundary(middle));
                let mut normal = resolved_over_base_to_skia(style, &base, &engine.font_collection);
                apply_rich_run_line_box(&mut normal, opts.line_height, style);
                if middle > 0 {
                    let mut zero = normal.clone();
                    zero.set_font_size(0.0);
                    b.push_style(&zero);
                    b.add_text(&text[..middle]);
                    b.pop();
                }
                if middle < text.len() {
                    b.push_style(&normal);
                    b.add_text(&text[middle..]);
                    b.pop();
                }
                offset += text.len();
            }
            StyledLayoutItem::Placeholder {
                size,
                align,
                baseline_offset,
            } => {
                let hidden = offset < cut;
                let size = if hidden {
                    openapp_geo::Size {
                        width: 0.0,
                        height: 0.0,
                    }
                } else {
                    *size
                };
                let slot = skia_safe::textlayout::PlaceholderStyle::new(
                    size.width,
                    size.height,
                    skia_placeholder_alignment(*align),
                    skia_safe::textlayout::TextBaseline::Alphabetic,
                    if hidden {
                        0.0
                    } else {
                        placeholder_baseline_offset(size.height, *align, *baseline_offset)
                    },
                );
                b.add_placeholder(&slot);
                offset += '\u{fffc}'.len_utf8();
            }
        }
    }
    assert_eq!(
        offset,
        text.len(),
        "original source bytes stay unchanged in the raw builder"
    );
    let mut p = b.build();
    p.layout(width);
    p
}
#[test]
fn native_capped_first_and_zero_prefix_styled_original_placeholder_slots() {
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
    let engine = TextLayoutEngine::new();
    let base = base();
    let text = styled_items_retained_text(&items);
    let mut oracle = styled_raw(&engine, &items, &base, 140.0, 0, false);
    let om = capture(&mut oracle);
    assert!(
        om.lines.len() > 1 && oracle.min_intrinsic_width() < 140.0,
        "native object corpus wraps without raw-builder min-content mismatch"
    );
    let cut = crate::layout_types::byte_for_utf16_units(&text, om.lines[0].source.end);
    assert!(cut > 0 && cut < text.len());
    let mut capped = styled_raw(&engine, &items, &base, 140.0, 0, true);
    let cm = capture(&mut capped);
    let row_height = om.lines[0].height.ceil() as i32;
    let pixel_width = om.width.max(384.0).ceil().min(8192.0) as i32;
    assert!(row_height > 0 && row_height < 4096);
    let original_pixels = native_pixels(
        styled_raw(&engine, &items, &base, 140.0, 0, false),
        &text,
        pixel_width,
        row_height,
    );
    let capped_pixels = native_pixels(
        styled_raw(&engine, &items, &base, 140.0, 0, true),
        &text,
        pixel_width,
        row_height,
    );
    let changed_pixels = original_pixels
        .chunks_exact(4)
        .zip(capped_pixels.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    let mut candidate = styled_raw(&engine, &items, &base, 180.0, cut, false);
    let tail = capture(&mut candidate);
    let ordinary = capture(&mut styled_raw(&engine, &items, &base, 180.0, 0, false));
    let source_object_bytes: Vec<_> = text
        .char_indices()
        .filter(|(_, ch)| *ch == '\u{fffc}')
        .map(|(byte, _)| byte)
        .collect();
    let tail_identity = tail_signature(&ordinary, cut) == tail_signature(&tail, cut);
    let tail_height = tail.height.ceil().clamp(1.0, 4096.0) as i32;
    let tail_raster_valid = tail.height.is_finite() && tail.height > 0.0;
    let tail_pixels = tail_raster_valid.then(|| {
        native_pixels(
            styled_raw(&engine, &items, &base, 180.0, cut, false),
            &text,
            pixel_width,
            tail_height,
        )
    });

    let slots: Vec<_> = oracle
        .get_rects_for_placeholders()
        .iter()
        .map(|s| (s.rect.left, s.rect.top, s.rect.width(), s.rect.height()))
        .collect();
    let tail_slots: Vec<_> = candidate
        .get_rects_for_placeholders()
        .iter()
        .map(|s| (s.rect.left, s.rect.top, s.rect.width(), s.rect.height()))
        .collect();
    assert_eq!(
        slots.len(),
        2,
        "actual authored object slots before deciding compatibility"
    );
    eprintln!("F4A2_STYLED_OBJECTS source={text:?} cut_utf8={cut} capped_first_matches={} original_slots={slots:?} zero_prefix_slots={tail_slots:?} oracle={om:?} candidate={tail:?}",first_signature(&om)==first_signature(&cm));
    if let Some(dir) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let dir = std::path::PathBuf::from(dir).join("f4a2-probe-styled-objects");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("original-first.rgba"), original_pixels).unwrap();
        std::fs::write(dir.join("capped-first.rgba"), capped_pixels).unwrap();
        std::fs::write(
            dir.join("rgba-size.txt"),
            format!("{pixel_width} {row_height} RGBA8888 premultiplied\n"),
        )
        .unwrap();
        std::fs::write(dir.join("candidate-raster-status.txt"),format!("valid_native_height={} native_height={}; invalid height is a mechanism REJECT, never featureRED\n",tail_raster_valid,tail.height)).unwrap();
        if let Some(rgba) = tail_pixels {
            std::fs::write(dir.join("raw-zero-prefix.rgba"), rgba).unwrap();
        }
        std::fs::write(dir.join("raw-zero-prefix-size.txt"),format!("{pixel_width} {tail_height} RGBA8888 premultiplied; raster limited to8192x4096; native metrics retain full dimensions\n")).unwrap();

        std::fs::write(dir.join("native-measurement.txt"),format!("source={text:?}\ncut_utf8={cut}\nfirst_capped_identity={}\nfirst_changed_pixels={changed_pixels}\noriginal_slots={slots:?}\nraw_zero_prefix_slots={tail_slots:?}\noriginal_object_source_bytes={source_object_bytes:?}\ntail_glyph_identity={tail_identity}\nordinary={ordinary:#?}\noracle={om:#?}\ncapped={cm:#?}\nraw_zero_prefix={tail:#?}\n",first_signature(&om)==first_signature(&cm))).unwrap();
    }
}
