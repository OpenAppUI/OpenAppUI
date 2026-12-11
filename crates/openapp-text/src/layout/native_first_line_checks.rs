//! Regression checks through the actual candidate owner and native SDK.
use super::*;
use crate::{BytePos, Direction, LayoutDirection, ResolvedRunStyle};
use openapp_paint::{Color, Paragraph as _};

fn base(rtl: bool) -> TextStyle {
    let mut s = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    s.direction = if rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    };
    s
}
const TEXT: &str =
    "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma";
#[test]
fn first_break_and_caret_match_an_independent_native_first_budget() {
    let e = TextLayoutEngine::new();
    for (rtl,text) in [(false,TEXT),(true,"مرحبا بالعالم هذا نص عربي مع كلمات كثيرة وأرقام 123 وبعض الكلمات الأخرى لاختبار السطر الأول والسطور التالية")] {
        let b=base(rtl);let fallback=if rtl {Direction::Rtl} else {Direction::Ltr};
        for first in [40.0,-40.0] {
            let actual=e.layout_with_paragraph_options(text,&b,180.0,ParagraphOptions {first_line:first,..Default::default()},fallback.into());
            let independent=e.layout(text,&b,180.0-first,fallback.into());
            assert_eq!(actual.text_byte_len(),text.len());
            assert_eq!(actual.line_range(0),independent.line_range(0),"rtl={rtl}, first={first}");
            let expected=independent.caret_rect(BytePos(0)).origin.x+if rtl {0.0} else {first};
            assert!((actual.caret_rect(BytePos(0)).origin.x-expected).abs()<0.02,"rtl={rtl}, first={first}, actual={}, expected={expected}",actual.caret_rect(BytePos(0)).origin.x);
        }
    }
}
#[test]
fn native_indent_preserves_a_small_first_font() {
    let e = TextLayoutEngine::new();
    let b = base(false);
    let items = [StyledLayoutItem::Text {
        text: TEXT.into(),
        style: ResolvedRunStyle {
            size: Some(8.0),
            ..Default::default()
        },
    }];
    let actual = e.layout_styled_items_with_options(
        &items,
        &b,
        180.0,
        ParagraphOptions {
            first_line: 40.0,
            ..Default::default()
        },
        crate::LayoutDirection::Ltr,
    );
    let independent = e.layout_styled_items(&items, &b, 140.0, crate::LayoutDirection::Ltr);
    assert_eq!(actual.line_range(0), independent.line_range(0));
    assert!(
        (actual.caret_rect(BytePos(0)).origin.y - independent.caret_rect(BytePos(0)).origin.y)
            .abs()
            < 0.02
    );
    assert!(
        (actual.caret_rect(BytePos(0)).size.height
            - independent.caret_rect(BytePos(0)).size.height)
            .abs()
            < 0.02
    );
}
#[test]
fn leading_oversized_authored_object_stays_on_the_first_row() {
    let e = TextLayoutEngine::new();
    let b = base(false);
    for width in [150.0, 600.0] {
        let items = [
            StyledLayoutItem::Placeholder {
                size: openapp_geo::Size {
                    width,
                    height: 20.0,
                },
                align: PlaceholderVerticalAlign::Baseline,
                baseline_offset: None,
            },
            StyledLayoutItem::Text {
                text: " alpha beta gamma".into(),
                style: Default::default(),
            },
        ];
        let actual = e.layout_styled_items_with_options(
            &items,
            &b,
            180.0,
            ParagraphOptions {
                first_line: 40.0,
                ..Default::default()
            },
            crate::LayoutDirection::Ltr,
        );
        assert!(
            actual.line_range(0).end >= 3,
            "authored object belongs on first row"
        );
        let objects = actual.authored_placeholder_rects();
        assert_eq!(objects.len(), 1);
        assert!((objects[0].unwrap().size.width - width).abs() < 0.02);
    }
}
#[test]
fn empty_source_keeps_the_original_native_height_and_applies_indent() {
    let e = TextLayoutEngine::new();
    for rtl in [false, true] {
        let b = base(rtl);
        let fallback = if rtl { Direction::Rtl } else { Direction::Ltr };
        let ordinary = e.layout("", &b, 180.0, fallback.into());
        let actual = e.layout_with_paragraph_options(
            "",
            &b,
            180.0,
            ParagraphOptions {
                first_line: 40.0,
                ..Default::default()
            },
            fallback.into(),
        );
        assert_eq!(
            actual.intrinsic_size().height,
            ordinary.intrinsic_size().height
        );
        assert_eq!(actual.text_byte_len(), 0);
        assert_eq!(
            actual.caret_rect(BytePos(0)).origin.x,
            ordinary.caret_rect(BytePos(0)).origin.x + if rtl { -40.0 } else { 40.0 }
        );
    }
}

#[test]
fn leading_object_matrix_preserves_source_and_width_in_both_directions() {
    let e = TextLayoutEngine::new();
    for rtl in [false, true] {
        let b = base(rtl);
        let fallback = if rtl { Direction::Rtl } else { Direction::Ltr };
        for width in [0.0, 27.0, 150.0, 600.0] {
            for first in [-200.0, -40.0, 0.0, 40.0, 200.0] {
                let items = [
                    StyledLayoutItem::Placeholder {
                        size: openapp_geo::Size {
                            width,
                            height: 20.0,
                        },
                        align: PlaceholderVerticalAlign::Baseline,
                        baseline_offset: None,
                    },
                    StyledLayoutItem::Text {
                        text: if rtl {
                            " مرحبا بالعالم هذا نص عربي طويل".into()
                        } else {
                            " alpha beta gamma delta epsilon".into()
                        },
                        style: Default::default(),
                    },
                ];
                let opts = ParagraphOptions {
                    first_line: first,
                    ..Default::default()
                };
                let actual =
                    e.layout_styled_items_with_options(&items, &b, 180.0, opts, fallback.into());
                let mut raw = build_styled_skia_paragraph(
                    &e.font_collection,
                    &items,
                    &b,
                    &ParagraphOptions::default(),
                    false,
                );
                let floor = styled_min_content_width(&e.font_collection, &items, &b) * 1.001 + 1.0;
                raw.layout((180.0f32.max(floor) - first).max(0.0));
                let independent = LaidOutParagraph::__p2_3_from_skia_parts(
                    raw,
                    styled_items_retained_text(&items),
                );
                independent.set_rtl_base(rtl);
                assert_eq!(
                    actual.line_range(0),
                    independent.line_range(0),
                    "rtl={rtl} width={width} first={first}"
                );
                let object = actual.authored_placeholder_rects()[0].unwrap();
                assert!(
                    (object.size.width - width).abs() < 0.02,
                    "rtl={rtl} width={width} first={first}: {object:?}"
                );
                if rtl && first != 0.0 {
                    assert!((object.origin.x+object.size.width-(180.0f32.max(floor)-first)).abs()<0.03,
                        "RTL leading edge must include indentation even for an overflowing object: width={width} first={first} object={object:?}");
                } else {
                    let expected =
                        independent.caret_rect(BytePos(0)).origin.x + if rtl { 0.0 } else { first };
                    assert!(
                        (actual.caret_rect(BytePos(0)).origin.x - expected).abs() < 0.03,
                        "rtl={rtl} width={width} first={first}"
                    );
                }
            }
        }
    }
}

#[test]
fn bidi_objects_retain_their_authored_ordinals() {
    let e = TextLayoutEngine::new();
    let b = base(true);
    let object = |width| StyledLayoutItem::Placeholder {
        size: openapp_geo::Size {
            width,
            height: 20.0,
        },
        align: PlaceholderVerticalAlign::Baseline,
        baseline_offset: None,
    };
    let items = [
        StyledLayoutItem::Text {
            text: "مرحبا ".into(),
            style: Default::default(),
        },
        object(27.0),
        StyledLayoutItem::Text {
            text: " عالم ".into(),
            style: Default::default(),
        },
        object(43.0),
        // Keep the final source bidi region explicit; native's trailing-object
        // fallback level is independently outside this source-identity witness.
        StyledLayoutItem::Text {
            text: " نهاية".into(),
            style: Default::default(),
        },
    ];
    for first in [-40.0, 0.0, 40.0] {
        let actual = e.layout_styled_items_with_options(
            &items,
            &b,
            400.0,
            ParagraphOptions {
                first_line: first,
                ..Default::default()
            },
            crate::LayoutDirection::Rtl,
        );
        let rects = actual.authored_placeholder_rects();
        assert_eq!(rects.len(), 2);
        assert!((rects[0].unwrap().size.width - 27.0).abs() < 0.02);
        assert!((rects[1].unwrap().size.width - 43.0).abs() < 0.02);
        assert!(
            rects[0].unwrap().origin.x > rects[1].unwrap().origin.x,
            "visual order differs from source order: first={first} rects={rects:?}"
        );
    }
}

#[test]
fn tabs_keep_their_grid_relative_to_the_original_first_line_start() {
    let e = TextLayoutEngine::new();
    for rtl in [false, true] {
        let b = base(rtl);
        let fallback = if rtl { Direction::Rtl } else { Direction::Ltr };
        for first in [-40.0, 0.0, 40.0] {
            let text = "A\tB\tC";
            let opts = ParagraphOptions {
                first_line: first,
                tab_width: Some(48.0),
                ..Default::default()
            };
            let actual = e.layout_with_paragraph_options(text, &b, 300.0, opts, fallback.into());
            let start = if rtl { 300.0 - first } else { first };
            let field = actual.caret_rect(BytePos(2)).origin.x;
            let advance = e.measure_intrinsic_max_width("B", &b);
            let expected = if rtl {
                start - 48.0 - advance
            } else {
                start + 48.0
            };
            assert!(
                (field - expected).abs() < 0.03,
                "rtl={rtl} first={first} field={field} expected={expected}"
            );
            assert_eq!(actual.text_byte_len(), 5);
            assert!(actual.authored_placeholder_rects().is_empty());
        }
    }
}

#[test]
fn unicode_and_wrapped_tabs_keep_original_byte_ranges() {
    let e = TextLayoutEngine::new();
    let b = base(false);
    let text = "🧑🏽‍💻 e\u{301}\talpha beta gamma\tdelta epsilon\nlast";
    for first in [-40.0, 40.0] {
        let actual = e.layout_with_paragraph_options(
            text,
            &b,
            150.0,
            ParagraphOptions {
                first_line: first,
                tab_width: Some(48.0),
                ..Default::default()
            },
            crate::LayoutDirection::Ltr,
        );
        assert_eq!(actual.text_byte_len(), text.len());
        let mut frontier = 0;
        for row in 0..actual.line_count() {
            let range = actual.line_range(row);
            assert_eq!(range.start, frontier);
            assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
            frontier = range.end;
        }
        assert_eq!(frontier, text.len());
        let first_caret = actual.caret_rect(BytePos(0));
        for at in [4, 8, 11] {
            assert_eq!(
                actual.caret_rect(BytePos(at)),
                first_caret,
                "interior of original emoji grapheme"
            );
        }
    }
}

#[test]
fn later_lines_keep_the_ordinary_width_and_alignment() {
    let e = TextLayoutEngine::new();
    for rtl in [false, true] {
        let fallback = if rtl { Direction::Rtl } else { Direction::Ltr };
        for first in [-40.0, 40.0] {
            let b = base(rtl);
            let tail = if rtl {
                "مرحبا بالعالم هذا نص طويل لاختبار السطور التالية بشكل صحيح"
            } else {
                TEXT
            };
            let text = format!("x\n{tail}");
            let actual = e.layout_with_paragraph_options(
                &text,
                &b,
                180.0,
                ParagraphOptions {
                    first_line: first,
                    ..Default::default()
                },
                fallback.into(),
            );
            let ordinary = e.layout(tail, &b, 180.0, fallback.into());
            assert_eq!(actual.line_count(), ordinary.line_count() + 1);
            for row in 0..ordinary.line_count() {
                let a = actual.line_range(row + 1);
                let o = ordinary.line_range(row);
                assert_eq!(a.start, o.start + 2);
                assert_eq!(a.end, o.end + 2);
                let ax = actual.caret_rect(BytePos(a.start)).origin.x;
                let ox = ordinary.caret_rect(BytePos(o.start)).origin.x;
                assert!((ax - ox).abs() < 0.03, "rtl={rtl} first={first} row={row}");
            }
        }
    }
}

#[test]
fn native_relayout_invalidates_first_line_breaks_and_plain_layout_resets_indent() {
    let e = TextLayoutEngine::new();
    let b = base(false);
    let mut p = build_skia_paragraph(
        &e.font_collection,
        TEXT,
        &b,
        &ParagraphOptions::default(),
        false,
    );
    p.layout(180.0);
    let ordinary = p.get_actual_text_range(0, true);
    p.layout_with_first_line_indent(180.0, 60.0);
    let short = p.get_actual_text_range(0, true);
    assert!(short.end < ordinary.end);
    assert!((p.get_line_metrics()[0].left - 60.0).abs() < 0.03);
    p.layout_with_first_line_indent(180.0, -60.0);
    let wide = p.get_actual_text_range(0, true);
    assert!(wide.end > ordinary.end);
    assert!((p.get_line_metrics()[0].left + 60.0).abs() < 0.03);
    p.layout(180.0);
    assert_eq!(p.get_actual_text_range(0, true), ordinary);
    assert!(p.get_line_metrics()[0].left.abs() < 0.03);
}

#[test]
fn native_intrinsic_width_pays_indent_once_on_the_first_hard_line() {
    let e = TextLayoutEngine::new();
    let b = base(false);
    for text in ["alpha beta gamma delta\nx", "x\nalpha beta gamma delta"] {
        let ordinary = e.measure_intrinsic_max_width(text, &b);
        for first in [-20.0, 20.0] {
            let actual = e.layout_with_paragraph_options(
                text,
                &b,
                150.0,
                ParagraphOptions {
                    first_line: first,
                    ..Default::default()
                },
                crate::LayoutDirection::Ltr,
            );
            let first_width =
                e.measure_intrinsic_max_width(text.split('\n').next().unwrap(), &b) + first;
            let second_width = e.measure_intrinsic_max_width(text.split('\n').nth(1).unwrap(), &b);
            assert!(
                (actual.intrinsic_size().width - first_width.max(second_width)).abs() < 0.03,
                "text={text:?} first={first} ordinary={ordinary} actual={:?}",
                actual.intrinsic_size()
            );
        }
    }
}

#[test]
fn drawing_selection_and_hits_agree_with_native_indented_layout() {
    use openapp_geo::space::{Committed, Point};
    use openapp_paint::Painter as _;
    fn pixels(surface: &mut skia_safe::Surface) -> Vec<u8> {
        let info = skia_safe::ImageInfo::new(
            (512, 256),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut rgba = vec![0; 512 * 256 * 4];
        assert!(surface.read_pixels(&info, &mut rgba, 512 * 4, (0, 0)));
        rgba
    }
    let e = TextLayoutEngine::new();
    for (rtl, text) in [
        (false, TEXT),
        (
            true,
            "مرحبا بالعالم هذا نص عربي طويل مع أرقام 123 وبعض الكلمات الأخرى",
        ),
    ] {
        for first in [-40.0, 40.0] {
            let b = base(rtl);
            let opts = ParagraphOptions {
                first_line: first,
                ..Default::default()
            };
            let actual = e.layout_with_paragraph_options(
                text,
                &b,
                180.0,
                opts,
                if rtl {
                    crate::LayoutDirection::Rtl
                } else {
                    crate::LayoutDirection::Ltr
                },
            );
            let mut native = build_skia_paragraph(&e.font_collection, text, &b, &opts, false);
            native.layout_with_first_line_indent(180.0, first);
            let mut reference = skia_safe::surfaces::raster_n32_premul((512, 256)).unwrap();
            native.paint(reference.canvas(), (100.0, 24.0));
            let surface = skia_safe::surfaces::raster_n32_premul((512, 256)).unwrap();
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            painter
                .draw_recorded_paragraph(&actual.recorded(), Point::<Committed>::new(100.0, 24.0));
            let mut replay = openapp_paint::test_support::drain_test_painter(painter).unwrap();
            let expected = pixels(&mut reference);
            assert!(expected.chunks_exact(4).any(|p| p[3] != 0));
            assert_eq!(pixels(&mut replay), expected, "rtl={rtl} first={first}");
            let boxes = native.get_rects_for_range(
                0..text.encode_utf16().count(),
                skia_safe::textlayout::RectHeightStyle::Tight,
                skia_safe::textlayout::RectWidthStyle::Tight,
            );
            let selection = actual.selection_rects(0..text.len());
            assert_eq!(selection.len(), boxes.len());
            for (a, n) in selection.iter().zip(&boxes) {
                assert!(
                    (a.origin.x - n.rect.left).abs() < 0.03
                        && (a.size.width - n.rect.width()).abs() < 0.03
                );
            }
            for (byte, ch) in text.char_indices().filter(|(_, ch)| !ch.is_whitespace()) {
                let end = byte + ch.len_utf8();
                let boxes = actual.selection_rects(byte..end);
                for rect in boxes {
                    if rect.size.width <= 0.0 {
                        continue;
                    }
                    let point = openapp_geo::space::Point::new(
                        rect.origin.x + rect.size.width * 0.3,
                        rect.origin.y + rect.size.height * 0.5,
                    );
                    let hit = actual.hit_test(point).unwrap();
                    assert!(
                        hit == byte || hit == end,
                        "rtl={rtl} first={first} byte={byte} hit={hit}"
                    );
                }
            }
        }
    }
}

#[test]
fn alignment_uses_the_first_line_budget_in_both_directions() {
    let e = TextLayoutEngine::new();
    for rtl in [false, true] {
        for align in [
            crate::TextAlign::Start,
            crate::TextAlign::End,
            crate::TextAlign::Center,
            crate::TextAlign::Justify,
        ] {
            let mut b = base(rtl);
            b.align = align;
            let fallback = if rtl { Direction::Rtl } else { Direction::Ltr };
            for first in [-40.0, 40.0] {
                let actual = e.layout_with_paragraph_options(
                    TEXT,
                    &b,
                    180.0,
                    ParagraphOptions {
                        first_line: first,
                        ..Default::default()
                    },
                    fallback.into(),
                );
                let independent = e.layout(TEXT, &b, 180.0 - first, fallback.into());
                assert_eq!(actual.line_range(0), independent.line_range(0));
                let expected =
                    independent.caret_rect(BytePos(0)).origin.x + if rtl { 0.0 } else { first };
                assert!(
                    (actual.caret_rect(BytePos(0)).origin.x - expected).abs() < 0.03,
                    "rtl={rtl} align={align:?} first={first}"
                );
            }
        }
    }
}

#[test]
fn wrapped_tabs_and_clipped_objects_preserve_their_authored_slots() {
    let e = TextLayoutEngine::new();
    for rtl in [false, true] {
        let b = base(rtl);
        let fallback = if rtl { Direction::Rtl } else { Direction::Ltr };
        let items = [
            StyledLayoutItem::Text {
                text: if rtl {
                    "مرحبا\t".into()
                } else {
                    "alpha\t".into()
                },
                style: Default::default(),
            },
            StyledLayoutItem::Placeholder {
                size: openapp_geo::Size {
                    width: 27.0,
                    height: 90.0,
                },
                align: PlaceholderVerticalAlign::Baseline,
                baseline_offset: None,
            },
            StyledLayoutItem::Text {
                text: if rtl {
                    " عالم طويل\t123 كلمات أخرى كثيرة ".into()
                } else {
                    " beta gamma\tdelta epsilon zeta eta theta ".into()
                },
                style: Default::default(),
            },
            StyledLayoutItem::Placeholder {
                size: openapp_geo::Size {
                    width: 43.0,
                    height: 20.0,
                },
                align: PlaceholderVerticalAlign::Baseline,
                baseline_offset: None,
            },
        ];
        for first in [-40.0, 40.0] {
            for limit in [None, Some(1)] {
                let actual = e.layout_styled_items_with_options(
                    &items,
                    &b,
                    160.0,
                    ParagraphOptions {
                        first_line: first,
                        tab_width: Some(48.0),
                        max_lines: limit,
                        ..Default::default()
                    },
                    fallback.into(),
                );
                let slots = actual.authored_placeholder_rects();
                assert_eq!(slots.len(), 2);
                for (rect, width) in slots.iter().zip([27.0, 43.0]) {
                    if let Some(rect) = rect {
                        assert!((rect.size.width - width).abs() < 0.03);
                    }
                }
                if limit.is_none() {
                    assert!(slots.iter().all(Option::is_some));
                    assert!(actual.line_count() > 1);
                } else {
                    assert!(
                        slots[1].is_none(),
                        "last object is clipped, not compacted into another ordinal"
                    );
                }
            }
        }
    }
}

#[test]
fn native_single_word_intrinsics_include_signed_indentation() {
    let e = TextLayoutEngine::new();
    let b = base(false);
    for text in ["alpha", "abcdefghij x"] {
        let plain = e.measure_intrinsic_max_width(text, &b);
        for first in [-60.0, -20.0, 20.0, 60.0] {
            let mut native = build_skia_paragraph(
                &e.font_collection,
                text,
                &b,
                &ParagraphOptions::default(),
                false,
            );
            native.layout_with_first_line_indent(180.0, first);
            assert!(
                (native.max_intrinsic_width() - (plain + first).max(0.0)).abs() < 0.03,
                "text={text:?} first={first} max={} min={}",
                native.max_intrinsic_width(),
                native.min_intrinsic_width()
            );
            assert!(native.min_intrinsic_width() <= native.max_intrinsic_width());
        }
    }
}

#[test]
fn wrapped_tab_fields_and_original_objects_own_their_actual_native_rows() {
    let engine = TextLayoutEngine::new();
    let items = [
        StyledLayoutItem::Text {
            text: "MERGED original\t7.25 ".into(),
            style: Default::default(),
        },
        StyledLayoutItem::Placeholder {
            size: openapp_geo::Size {
                width: 22.0,
                height: 22.0,
            },
            align: PlaceholderVerticalAlign::Baseline,
            baseline_offset: None,
        },
        StyledLayoutItem::Placeholder {
            size: openapp_geo::Size {
                width: 42.0,
                height: 34.0,
            },
            align: PlaceholderVerticalAlign::Baseline,
            baseline_offset: None,
        },
    ];
    for rtl in [false, true] {
        let mut base = base(rtl);
        base.font_size = 12.0;
        let actual = engine.layout_styled_items_with_tab_stops(
            &items,
            &base,
            70.666664,
            ParagraphOptions {
                first_line: -5.0,
                ..Default::default()
            },
            &crate::ParagraphTabs::new(
                [crate::TabStop {
                    position: 55.0,
                    alignment: crate::TabAlignment::Trailing,
                    leader: crate::TabLeader::Dashes,
                }],
                None,
            ),
            if rtl {
                crate::LayoutDirection::Rtl
            } else {
                crate::LayoutDirection::Ltr
            },
        );
        let native = actual.native().unwrap();
        for line in native.get_line_metrics() {
            eprintln!("RAW_NATIVE_LINE {line:?}");
        }
        for byte in [16, 21, 24] {
            eprintln!(
                "SOURCE {byte} rects={:?}",
                actual.selection_rects(byte..if byte < 21 { 20 } else { byte + 3 })
            );
        }
        for (ordinal, byte) in [21, 24].into_iter().enumerate() {
            let rect = actual.authored_placeholder_rects()[ordinal].unwrap();
            let center = rect.origin.y + rect.size.height * 0.5;
            let line = (0..actual.line_count())
                .find(|&line| {
                    let (top, height) = actual.line_box(line);
                    center >= top && center < top + height
                })
                .unwrap();
            assert!(actual.line_range(line).contains(&byte),
                "original object byte {byte} must belong to the SAME actual native slot row {line}, range={:?}, rtl={rtl}",actual.line_range(line));
        }
    }
}

// G169: independent raw native widths distinguish breaking from the public
// min-content budget. Raster controls require actual conditional hyphen ink.
fn cowriter_hyphen_base() -> TextStyle {
    let mut style = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    style.font_family = "Arial".into();
    style
}
fn cowriter_hyphen_budget(engine: &TextLayoutEngine, style: &TextStyle) -> f32 {
    let advance = |text| {
        let mut p = build_skia_paragraph(
            &engine.font_collection,
            text,
            style,
            &Default::default(),
            false,
        );
        p.layout(f32::INFINITY);
        p.max_intrinsic_width()
    };
    let width = advance("operate").max(advance("co-")) + 1.5;
    assert!(width < advance("cooperate"));
    width
}
fn cowriter_hyphen_pixels(recorded: &openapp_paint::RecordedParagraph) -> Vec<u8> {
    use openapp_paint::Painter as _;
    let surface = skia_safe::surfaces::raster_n32_premul((256, 100)).unwrap();
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.draw_recorded_paragraph(
        recorded,
        openapp_geo::space::Point::<openapp_geo::space::Committed>::new(12.0, 12.0),
    );
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (256, 100),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut bytes = vec![0; 256 * 100 * 4];
    assert!(surface.read_pixels(&info, &mut bytes, 256 * 4, (0, 0)));
    bytes
}
#[test]
fn cowriter_optional_hyphen_breaks_with_the_actual_native_font_budget() {
    let engine = TextLayoutEngine::new();
    let style = cowriter_hyphen_base();
    let width = cowriter_hyphen_budget(&engine, &style);
    let mut raw = build_skia_paragraph(
        &engine.font_collection,
        "co\u{ad}operate",
        &style,
        &Default::default(),
        false,
    );
    raw.layout(f32::INFINITY);
    let intrinsic = raw.min_intrinsic_width();
    raw.layout(width);
    assert_eq!(
        raw.get_line_metrics().len(),
        2,
        "raw native break control at width={width}, infinite minimum={intrinsic}"
    );
    let actual = engine.layout(
        "co\u{ad}operate",
        &style,
        width,
        crate::LayoutDirection::Ltr,
    );
    assert_eq!((0..actual.line_count()).map(|i|actual.line_range(i)).collect::<Vec<_>>(),[0..4,4..11],"public minimum must retain the same native break opportunity; native infinite minimum={intrinsic}, width={width}");
    let items = [StyledLayoutItem::Text {
        text: "co\u{ad}operate".into(),
        style: Default::default(),
    }];
    let actual = engine.layout_styled_items(&items, &style, width, crate::LayoutDirection::Ltr);
    assert_eq!(
        (0..actual.line_count())
            .map(|i| actual.line_range(i))
            .collect::<Vec<_>>(),
        [0..4, 4..11]
    );
}
#[test]
fn cowriter_optional_hyphen_has_visible_ink_only_when_its_break_is_taken() {
    let engine = TextLayoutEngine::new();
    let style = cowriter_hyphen_base();
    let width = cowriter_hyphen_budget(&engine, &style);
    let wide = engine.layout(
        "co\u{ad}operate",
        &style,
        500.0,
        crate::LayoutDirection::Ltr,
    );
    let ordinary = engine.layout("cooperate", &style, 500.0, crate::LayoutDirection::Ltr);
    assert!(
        cowriter_hyphen_pixels(&wide.recorded()) == cowriter_hyphen_pixels(&ordinary.recorded()),
        "untaken discretionary hyphen is invisible"
    );
    let broken = engine.layout(
        "co\u{ad}operate",
        &style,
        width,
        crate::LayoutDirection::Ltr,
    );
    assert_eq!(
        broken.line_count(),
        2,
        "visible-break witness needs the real break first"
    );
    let prefix = engine.layout("co", &style, width, crate::LayoutDirection::Ltr);
    assert!(
        cowriter_hyphen_pixels(&broken.recorded_line(0).unwrap())
            != cowriter_hyphen_pixels(&prefix.recorded()),
        "a taken soft hyphen must paint visible hyphen ink on the first native line"
    );
}
#[test]
fn cowriter_optional_hyphen_keeps_nonbreaking_and_surrounding_text_controls() {
    let engine = TextLayoutEngine::new();
    let style = cowriter_hyphen_base();
    let width = cowriter_hyphen_budget(&engine, &style);
    let ordinary = engine.layout("cooperate", &style, width, crate::LayoutDirection::Ltr);
    assert_eq!(
        ordinary.line_count(),
        1,
        "normal overflow keeps a genuinely unbreakable word whole"
    );
    let compound = engine.layout(
        "co\u{2011}operate",
        &style,
        width,
        crate::LayoutDirection::Ltr,
    );
    assert_eq!(
        compound.line_count(),
        1,
        "a nonbreaking hyphen must remain unbroken"
    );
    let source = "some co\u{ad}operate end";
    let shaped = engine.layout(source, &style, width, crate::LayoutDirection::Ltr);
    assert!(
        (0..shaped.line_count()).any(|i| shaped.line_range(i).end == 9),
        "surrounded-text soft-hyphen control remains a real break"
    );
}
#[test]
fn cowriter_optional_hyphen_native_selection_hit_and_affinity_follow_its_visible_glyph() {
    let engine = TextLayoutEngine::new();
    let mut style = cowriter_hyphen_base();
    for rtl in [false, true] {
        style.direction = if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        };
        let width = cowriter_hyphen_budget(&engine, &style);
        let shaped = engine.layout(
            "co\u{ad}operate",
            &style,
            width,
            if rtl {
                crate::LayoutDirection::Rtl
            } else {
                crate::LayoutDirection::Ltr
            },
        );
        assert_eq!(shaped.line_count(), 2);
        let visible: Vec<_> = shaped
            .selection_rects(2..4)
            .into_iter()
            .filter(|r| r.size.width > 1.0)
            .collect();
        assert_eq!(
            visible.len(),
            1,
            "taken SHY needs its own source-mapped native box, rtl={rtl}"
        );
        let glyph = visible[0];
        for fraction in [0.2, 0.8] {
            let hit = shaped
                .hit_test(openapp_geo::space::Point::new(
                    glyph.origin.x + fraction * glyph.size.width,
                    glyph.origin.y + glyph.size.height * 0.5,
                ))
                .unwrap();
            assert!(
                hit == 2 || hit == 4,
                "hyphen hit must address its original UTF-8 source: rtl={rtl}, hit={hit}"
            );
        }
        let upstream = shaped.caret_rect_at(BytePos(4), crate::Affinity::Upstream);
        let downstream = shaped.caret_rect_at(BytePos(4), crate::Affinity::Downstream);
        assert!(
            downstream.origin.y > upstream.origin.y,
            "wrap affinity must retain both native placements"
        );
        // This source run is Latin in both paragraph directions, so its taken
        // marker remains on the original run's right-hand trailing edge.
        assert!(
            (upstream.origin.x - (glyph.origin.x + glyph.size.width)).abs() < 0.05,
            "source trailing caret includes actual hyphen advance, rtl={rtl}"
        );
        assert!(
            shaped
                .selection_rects(0..2)
                .iter()
                .all(|prefix| prefix.origin.x + prefix.size.width <= glyph.origin.x + 0.05),
            "original bidi run owns marker placement, rtl={rtl}"
        );
    }
}
#[test]
fn cowriter_optional_hyphen_multiple_opportunities_styled_indent_and_relayout_controls() {
    let engine = TextLayoutEngine::new();
    let style = cowriter_hyphen_base();
    let width = cowriter_hyphen_budget(&engine, &style);
    for first in [-12.0, 0.0, 12.0] {
        let shaped = engine.layout_with_paragraph_options(
            "co\u{ad}operate",
            &style,
            width,
            ParagraphOptions {
                first_line: first,
                ..Default::default()
            },
            crate::LayoutDirection::Ltr,
        );
        assert_eq!(shaped.text_byte_len(), 11);
        assert_eq!(shaped.line_range(0), 0..4, "indent={first}");
        assert!(shaped
            .selection_rects(2..4)
            .iter()
            .any(|r| r.size.width > 1.0));
    }
    let source = "co\u{ad}op\u{ad}erate";
    let shaped = engine.layout(source, &style, width, crate::LayoutDirection::Ltr);
    let mut end = 0;
    for line in 0..shaped.line_count() {
        let range = shaped.line_range(line);
        assert_eq!(range.start, end);
        end = range.end;
    }
    assert_eq!(end, source.len());
    let mut raw = build_skia_paragraph(
        &engine.font_collection,
        "co\u{ad}operate",
        &style,
        &Default::default(),
        false,
    );
    raw.layout(width);
    assert_eq!(raw.get_line_metrics().len(), 2);
    assert!(
        !raw.get_line_metrics()[0].hard_break,
        "a discretionary wrap is a soft boundary"
    );
    raw.layout(500.0);
    assert_eq!(raw.get_line_metrics().len(), 1);
    let boxes = raw.get_rects_for_range(
        2..3,
        skia_safe::textlayout::RectHeightStyle::Tight,
        skia_safe::textlayout::RectWidthStyle::Tight,
    );
    assert!(
        boxes.iter().all(|b| b.rect.width() < 0.05),
        "relayout must retire the taken marker on an untaken break"
    );
}

#[test]
fn cowriter_optional_hyphen_follows_native_hebrew_break_policy() {
    // Unicode line breaking (UAX #14 LB21a, `HL (HY | HH) × [^HL]`) keeps a
    // Hebrew word together only after a hyphen of class HY or HH. SHY is class
    // BA, so the native backend (ICU 78) admits the Hebrew+SHY boundary. The
    // public layout must take the same break the native paragraph takes, with
    // the hyphen drawn for the taken SHY.
    let engine = TextLayoutEngine::new();
    let mut style = cowriter_hyphen_base();
    style.direction = LayoutDirection::Rtl;
    let advance = |text| {
        let mut p = build_skia_paragraph(
            &engine.font_collection,
            text,
            &style,
            &Default::default(),
            false,
        );
        p.layout(f32::INFINITY);
        p.max_intrinsic_width()
    };
    let width = advance("גדהוזחט").max(advance("אב-")) + 1.5;
    let source = "אב\u{ad}גדהוזחט";
    let mut raw = build_skia_paragraph(
        &engine.font_collection,
        source,
        &style,
        &Default::default(),
        false,
    );
    raw.layout(f32::INFINITY);
    assert!(
        raw.min_intrinsic_width() < raw.max_intrinsic_width() - 1.0,
        "the native minimum admits the SHY boundary"
    );
    raw.layout(width);
    assert_eq!(
        raw.get_actual_text_range(0, false).end,
        6,
        "the native paragraph breaks after the SHY"
    );
    let shaped = engine.layout(source, &style, width, crate::LayoutDirection::Rtl);
    assert_eq!(
        (0..shaped.line_count())
            .map(|i| shaped.line_range(i))
            .collect::<Vec<_>>(),
        [0..6, 6..source.len()],
        "the public layout takes the native break"
    );
    assert!(
        shaped
            .selection_rects(4..6)
            .iter()
            .any(|rect| rect.size.width > 1.0),
        "the taken SHY draws its hyphen"
    );
    assert!(
        cowriter_hyphen_pixels(&shaped.recorded())
            .chunks_exact(4)
            .any(|pixel| pixel[3] != 0),
        "the native Hebrew control really paints text"
    );
}
#[test]
fn cowriter_optional_hyphen_arabic_source_has_native_marker_selection_and_trailing_caret() {
    let engine = TextLayoutEngine::new();
    let mut style = cowriter_hyphen_base();
    style.direction = LayoutDirection::Rtl;
    let advance = |text| {
        let mut p = build_skia_paragraph(
            &engine.font_collection,
            text,
            &style,
            &Default::default(),
            false,
        );
        p.layout(f32::INFINITY);
        p.max_intrinsic_width()
    };
    let width = advance("حبابالعالم").max(advance("مر-")) + 1.5;
    assert!(width < advance("مرحبابالعالم"), "real RTL font budget");
    let shaped = engine.layout(
        "مر\u{ad}حبابالعالم",
        &style,
        width,
        crate::LayoutDirection::Rtl,
    );
    assert_eq!(shaped.line_count(), 2);
    assert_eq!(shaped.line_range(0), 0..6);
    let visible: Vec<_> = shaped
        .selection_rects(4..6)
        .into_iter()
        .filter(|r| r.size.width > 1.0)
        .collect();
    assert_eq!(visible.len(), 1);
    let glyph = visible[0];
    let caret = shaped.caret_rect_at(BytePos(6), crate::Affinity::Upstream);
    assert!(
        (caret.origin.x - glyph.origin.x).abs() < 0.05,
        "RTL source trailing caret follows the visible hyphen"
    );
    assert!(shaped
        .selection_rects(0..4)
        .iter()
        .all(|prefix| prefix.origin.x >= glyph.origin.x + glyph.size.width - 0.05));
    let hit = shaped
        .hit_test(openapp_geo::space::Point::new(
            glyph.origin.x + glyph.size.width * 0.5,
            glyph.origin.y + glyph.size.height * 0.5,
        ))
        .unwrap();
    assert!(hit == 4 || hit == 6);
}

#[test]
fn cowriter_optional_hyphen_before_native_whitespace_does_not_inflate_minimum() {
    let engine = TextLayoutEngine::new();
    let style = cowriter_hyphen_base();
    for separator in [" ", "\n", "\u{2028}"] {
        let minimum = |text: &str| {
            let mut p = build_skia_paragraph(
                &engine.font_collection,
                text,
                &style,
                &Default::default(),
                false,
            );
            p.layout(f32::INFINITY);
            p.min_intrinsic_width()
        };
        let ordinary = minimum(&format!("operate{separator}a"));
        let discretionary = minimum(&format!("operate\u{ad}{separator}a"));
        assert!((ordinary-discretionary).abs()<0.03,"an untaken source hyphen before a native separator reserves no glyph: separator={separator:?}, ordinary={ordinary}, actual={discretionary}");
    }
}
#[test]
fn cowriter_optional_hyphen_emits_one_source_record_for_its_taken_character() {
    let engine = TextLayoutEngine::new();
    for spacing in [0.0, 2.0, -0.5] {
        let mut style = cowriter_hyphen_base();
        style.letter_spacing = spacing;
        let width = cowriter_hyphen_budget(&engine, &style);
        let mut native = build_skia_paragraph(
            &engine.font_collection,
            "co\u{ad}operate",
            &style,
            &Default::default(),
            false,
        );
        native.layout(width);
        assert_eq!(
            native.get_actual_text_range(0, false),
            0..4,
            "spacing={spacing}"
        );
        let mut starts = Vec::new();
        native.visit(|line, info| {
            if line == 0 {
                if let Some(info) = info {
                    starts.extend_from_slice(&info.utf8_starts()[..info.count()]);
                }
            }
        });
        assert_eq!(
            starts.iter().filter(|&&byte| byte == 2).count(),
            1,
            "one visible native record, spacing={spacing}: {starts:?}"
        );
        let shaped = engine.layout(
            "co\u{ad}operate",
            &style,
            width,
            crate::LayoutDirection::Ltr,
        );
        assert_eq!(shaped.line_range(0), 0..4);
        let glyph = shaped
            .selection_rects(2..4)
            .into_iter()
            .find(|rect| rect.size.width > 1.0)
            .unwrap();
        let caret = shaped.caret_rect_at(BytePos(4), crate::Affinity::Upstream);
        assert!(
            (caret.origin.x - glyph.origin.x - glyph.size.width).abs() < 0.05,
            "spacing stays with the source character's one native record"
        );
    }
}
