//! Custom rulers checked through actual native geometry and recorded drawing.
use super::*;
use crate::{BytePos, LayoutDirection, ParagraphTabs, TabAlignment, TabLeader, TabStop};
use openapp_paint::Color;
fn base(rtl: bool) -> TextStyle {
    TextStyle {
        direction: if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        },
        ..TextStyle::plain(16.0, Color::rgb(0, 0, 0))
    }
}
fn ruler(alignment: TabAlignment, leader: TabLeader) -> ParagraphTabs {
    ParagraphTabs::new(
        [TabStop {
            position: 150.0,
            alignment,
            leader,
        }],
        Some(48.0),
    )
}
fn shape(text: &str, rtl: bool, first: f32, tabs: &ParagraphTabs) -> LaidOutParagraph {
    TextLayoutEngine::new().layout_styled_items_with_tab_stops(
        &[StyledLayoutItem::Text {
            text: text.into(),
            style: Default::default(),
        }],
        &base(rtl),
        300.0,
        ParagraphOptions {
            first_line: first,
            ..Default::default()
        },
        tabs,
        if rtl {
            crate::LayoutDirection::Rtl
        } else {
            crate::LayoutDirection::Ltr
        },
    )
}
fn bounds(p: &LaidOutParagraph, range: core::ops::Range<usize>) -> (f32, f32) {
    let boxes = p.selection_rects(range);
    assert!(!boxes.is_empty());
    (
        boxes
            .iter()
            .map(|b| b.origin.x)
            .fold(f32::INFINITY, f32::min),
        boxes
            .iter()
            .map(|b| b.origin.x + b.size.width)
            .fold(f32::NEG_INFINITY, f32::max),
    )
}
#[test]
fn all_field_anchors_follow_the_native_signed_first_line_in_both_directions() {
    for rtl in [false, true] {
        let text = if rtl { "אב\t123,45" } else { "ab\t123,45" };
        let start = text.find('\t').unwrap() + 1;
        let decimal = text.find(',').unwrap();
        for first in [-30.0, 0.0, 30.0] {
            for alignment in [
                TabAlignment::Leading,
                TabAlignment::Center,
                TabAlignment::Trailing,
                TabAlignment::Decimal(','),
            ] {
                let p = shape(text, rtl, first, &ruler(alignment, TabLeader::None));
                assert_eq!(p.line_count(), 1);
                assert_eq!(p.text_byte_len(), text.len());
                let (left, right) = bounds(&p, start..text.len());
                let actual = match alignment {
                    TabAlignment::Leading => {
                        if rtl {
                            right
                        } else {
                            left
                        }
                    }
                    TabAlignment::Trailing => {
                        if rtl {
                            left
                        } else {
                            right
                        }
                    }
                    TabAlignment::Center => (left + right) * 0.5,
                    TabAlignment::Decimal(_) => {
                        let (l, r) = bounds(&p, decimal..decimal + 1);
                        (l + r) * 0.5
                    }
                };
                let expected = if rtl {
                    300.0 - first - 150.0
                } else {
                    first + 150.0
                };
                assert!(
                    (actual - expected).abs() < 0.08,
                    "rtl={rtl} first={first} align={alignment:?}: {actual} vs {expected}"
                );
            }
        }
    }
}
#[test]
fn explicit_unicode_decimal_and_mixed_styles_use_the_same_native_field() {
    let e = TextLayoutEngine::new();
    let b = base(false);
    let text = "x\t12٫45";
    let separator = text.find('٫').unwrap();
    let items = [
        StyledLayoutItem::Text {
            text: "x\t12".into(),
            style: Default::default(),
        },
        StyledLayoutItem::Text {
            text: "٫45".into(),
            style: crate::ResolvedRunStyle {
                size: Some(30.0),
                ..Default::default()
            },
        },
    ];
    let p = e.layout_styled_items_with_tab_stops(
        &items,
        &b,
        300.0,
        Default::default(),
        &ruler(TabAlignment::Decimal('٫'), TabLeader::None),
        crate::LayoutDirection::Ltr,
    );
    let (left, right) = bounds(&p, separator..separator + '٫'.len_utf8());
    assert!(((left + right) * 0.5 - 150.0).abs() < 0.08);
    assert_eq!(p.text_byte_len(), text.len());
    for (byte, _) in text.char_indices() {
        let r = p.caret_rect(BytePos(byte));
        assert!(r.origin.x.is_finite());
    }
}
#[test]
fn consecutive_tabs_advance_and_then_use_the_fallback_interval() {
    let tabs = ParagraphTabs::new(
        [40.0, 80.0].map(|position| TabStop {
            position,
            alignment: TabAlignment::Leading,
            leader: TabLeader::None,
        }),
        Some(30.0),
    );
    let p = shape("\t\t\tx", false, 0.0, &tabs);
    for (byte, expected) in [(1, 40.0), (2, 80.0), (3, 110.0)] {
        assert!((p.caret_rect(BytePos(byte)).origin.x - expected).abs() < 0.08);
    }
}
#[test]
fn custom_tabs_wrap_against_each_native_row_and_preserve_all_source() {
    let text = "word word word word word\t12.5 word word word word\t25.75 word word";
    for rtl in [false, true] {
        let p = TextLayoutEngine::new().layout_styled_items_with_tab_stops(
            &[StyledLayoutItem::Text {
                text: text.into(),
                style: Default::default(),
            }],
            &base(rtl),
            170.0,
            ParagraphOptions {
                first_line: -20.0,
                ..Default::default()
            },
            &ParagraphTabs::new(
                [TabStop {
                    position: 100.0,
                    alignment: TabAlignment::Decimal('.'),
                    leader: TabLeader::Dots,
                }],
                None,
            ),
            if rtl {
                crate::LayoutDirection::Rtl
            } else {
                crate::LayoutDirection::Ltr
            },
        );
        assert!(p.line_count() > 1);
        let mut covered = 0;
        for line in 0..p.line_count() {
            let range = p.line_range(line);
            assert_eq!(range.start, covered);
            covered = range.end;
        }
        assert_eq!(covered, text.len());
        assert_eq!(p.authored_placeholder_rects().len(), 0);
        for (byte, _) in text.char_indices() {
            let rect = p.caret_rect(BytePos(byte));
            assert!(rect.origin.x.is_finite() && rect.origin.y.is_finite());
        }
    }
}
#[test]
fn aligned_field_measures_embedded_objects_and_keeps_only_authored_object_slots() {
    let e = TextLayoutEngine::new();
    let items = [
        StyledLayoutItem::Text {
            text: "x\t12".into(),
            style: Default::default(),
        },
        StyledLayoutItem::Placeholder {
            size: openapp_geo::Size {
                width: 40.0,
                height: 45.0,
            },
            align: PlaceholderVerticalAlign::Baseline,
            baseline_offset: None,
        },
        StyledLayoutItem::Text {
            text: "34".into(),
            style: Default::default(),
        },
    ];
    let source = styled_items_retained_text(&items);
    let p = e.layout_styled_items_with_tab_stops(
        &items,
        &base(false),
        300.0,
        Default::default(),
        &ruler(TabAlignment::Trailing, TabLeader::Dashes),
        crate::LayoutDirection::Ltr,
    );
    let (_, right) = bounds(&p, 2..source.len());
    assert!((right - 150.0).abs() < 0.08);
    let objects = p.authored_placeholder_rects();
    assert_eq!(objects.len(), 1);
    let object = objects[0].unwrap();
    assert!((object.size.width - 40.0).abs() < 0.08);
    assert!(p.line_box(0).1 >= 45.0);
    assert_eq!(p.text_byte_len(), source.len());
}
#[test]
fn leaders_are_vector_ink_and_do_not_add_text_or_change_carets() {
    use openapp_geo::space::{Committed, Point};
    use openapp_paint::Painter as _;
    for rtl in [false, true] {
        let text = if rtl { "אב\tגד" } else { "ab\tcd" };
        let after = text.find('\t').unwrap() + 1;
        let mut previous = None;
        for (name, leader) in [
            ("none", TabLeader::None),
            ("dots", TabLeader::Dots),
            ("dashes", TabLeader::Dashes),
            ("line", TabLeader::Line),
        ] {
            let p = shape(text, rtl, 0.0, &ruler(TabAlignment::Leading, leader));
            assert_eq!(p.text_byte_len(), text.len());
            assert_eq!(p.authored_placeholder_rects().len(), 0);
            let caret = p.caret_rect(BytePos(after));
            if let Some(previous) = previous {
                assert_eq!(caret, previous);
            } else {
                previous = Some(caret);
            }
            let mut surface = skia_safe::surfaces::raster_n32_premul((340, 70)).unwrap();
            surface.canvas().clear(skia_safe::Color::WHITE);
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            painter.draw_recorded_paragraph(&p.recorded(), Point::<Committed>::new(20.0, 20.0));
            let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
            let info = skia_safe::ImageInfo::new(
                (340, 70),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut rgba = vec![0; 340 * 70 * 4];
            assert!(surface.read_pixels(&info, &mut rgba, 340 * 4, (0, 0)));
            // Locate the authored gap from its prepared native selection band.
            // A fixed screen strip assumes a particular fallback font and
            // alignment; it can miss a valid RTL leader entirely.
            let tab = text.find('\t').unwrap();
            let (before, after) = bounds(&p, tab..after);
            let left = (20.0 + before + 4.0).ceil() as usize;
            let right = (20.0 + after - 4.0).floor() as usize;
            assert!(
                right > left,
                "the authored native tab gap must be measurable"
            );
            // Sum coverage instead of requiring a dark pixel. A thin dotted
            // leader at a fractional baseline can distribute all its coverage
            // across pale antialiased pixels, especially with RTL fallback fonts.
            let ink: usize = (20..50)
                .flat_map(|y| (left..right).map(move |x| (y * 340 + x) * 4 + 3))
                .map(|at| usize::from(255 - rgba[at - 3]))
                .sum();
            if let Ok(dir) = std::env::var("OPENAPP_B_TAB_CAPTURES") {
                let png = surface
                    .image_snapshot()
                    .encode(None, skia_safe::EncodedImageFormat::PNG, None)
                    .unwrap();
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("{name}-rtl-{rtl}.png")),
                    png.as_bytes(),
                )
                .unwrap();
            }
            if leader == TabLeader::None {
                assert_eq!(ink, 0);
            } else {
                assert!(
                    ink > (right - left) * 8,
                    "{name} rtl={rtl}; native gap {before}..{after}; coverage {ink}"
                );
            }
        }
    }
}

#[test]
fn one_named_ruler_shapes_body_cell_and_region_and_roundtrips_native_history() {
    use crate::{
        DocAddress, DocCaret, DocHistory, DocLayoutIndex, DocParagraphStyle, DocSelection,
        PageRegionBinding, PageRegionRole, PageRegionSettings, ParagraphFormatting,
        RegionParagraphContent, RichDocModel, RichStyle, SnapshotSource, StyledParagraphCell,
        StyledString,
    };
    let mut m = RichDocModel::new();
    let body = m.push_paragraph("x\ty", RichStyle::plain());
    m.push_table(1, 1);
    let style = m
        .create_paragraph_style(DocParagraphStyle {
            name: "Tabs".into(),
            paragraph: Default::default(),
            character: RichStyle::plain(),
            tab_stops: ruler(TabAlignment::Leading, TabLeader::Dots),
        })
        .unwrap();
    let binding = m.paragraph_style_binding(&style).unwrap();
    let selection = DocSelection {
        caret: DocAddress::Document {
            block: body,
            pos: BytePos(0),
            affinity: crate::Affinity::Downstream,
        },
        anchor: None,
    };
    m.bind_paragraph_style(selection, Some(&style)).unwrap();
    let mut cell = StyledParagraphCell::with_text("x\ty", RichStyle::plain());
    cell.paras[0].formatting.named_style = Some(binding.clone());
    assert!(m.set_table_cell(1, openapp_model::CellAddr::new(0, 0), cell));
    let region = m
        .create_region(vec![RegionParagraphContent {
            text: StyledString::with_text("x\ty", RichStyle::plain()),
            formatting: ParagraphFormatting {
                named_style: Some(binding),
                ..Default::default()
            },
            props: Default::default(),
        }])
        .unwrap();
    m.set_page_region(
        PageRegionRole::Header,
        Some(PageRegionBinding {
            region,
            settings: PageRegionSettings::default(),
        }),
    )
    .unwrap();
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    let check = |m: &RichDocModel, index: &mut DocLayoutIndex, body_x: f32, inherited: f32| {
        index.relayout(m, &base(false), 600.0);
        assert!(
            (index.entries()[0]
                .shaped()
                .unwrap()
                .caret_rect(BytePos(2))
                .origin
                .x
                - body_x)
                .abs()
                < 0.08
        );
        let crate::BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
            panic!()
        };
        assert!(
            (rows[0].cells[0].paras[0]
                .shaped
                .caret_rect(BytePos(2))
                .origin
                .x
                - inherited)
                .abs()
                < 0.08
        );
        let prepared = index
            .page_regions()
            .sources
            .get(&region)
            .unwrap()
            .as_ref()
            .unwrap();
        assert!(
            (prepared.entries[0]
                .shaped()
                .unwrap()
                .caret_rect(BytePos(2))
                .origin
                .x
                - inherited)
                .abs()
                < 0.08
        );
    };
    check(&m, &mut index, 150.0, 150.0);
    let mut history = DocHistory::new();
    history.snapshot(&m, DocCaret::start(), SnapshotSource::Structural);
    assert_eq!(
        m.set_paragraph_tabs(selection, Some(ParagraphTabs::default())),
        Ok(true)
    );
    index.relayout(&m, &base(false), 600.0);
    assert!(
        index.entries()[0]
            .shaped()
            .unwrap()
            .caret_rect(BytePos(2))
            .origin
            .x
            < 50.0
    );
    history.undo(&mut m, DocCaret::start()).unwrap();
    check(&m, &mut index, 150.0, 150.0);
    let mut definition = m.paragraph_style(&style).unwrap().clone();
    definition.tab_stops = ParagraphTabs::new(
        [TabStop {
            position: 200.0,
            alignment: TabAlignment::Leading,
            leader: TabLeader::Line,
        }],
        None,
    );
    m.update_paragraph_style(&style, definition).unwrap();
    check(&m, &mut index, 200.0, 200.0);
}
