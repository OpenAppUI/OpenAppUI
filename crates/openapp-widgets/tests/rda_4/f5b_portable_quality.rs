//! Original public import paths, real native geometry and native model history.
use openapp_geo::Size;
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    Affinity, AnchorGravity, BytePos, CharacterStyleBinding, DocAddress, DocCaret, DocCellBorder,
    DocCharacterStyle, DocFormatScope, DocLayoutIndex, DocParagraphStyle, DocPaste, DocSelection,
    ParagraphFormatting, ParagraphProps, RegionParagraphContent, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell, StyledString, StyledTextModel as _, TextStyle,
};
use std::{any::Any, rc::Rc};
fn character(size: f32) -> DocCharacterStyle {
    DocCharacterStyle::new("Portable".into()).with_character(
        RichStyle::plain()
            .with_font_size(Some(size))
            .with_bold(true),
    )
}
fn retired(size: f32) -> CharacterStyleBinding {
    let mut source = RichDocModel::new();
    let id = source.create_character_style(character(size)).unwrap();
    source.character_style_binding(&id).unwrap()
}
fn body(d: &RichDocModel, block: usize, pos: usize) -> DocAddress {
    DocAddress::Document {
        block: d.block(block).id(),
        pos: BytePos(pos),
        affinity: Affinity::Downstream,
    }
}
fn point(caret: DocAddress) -> DocSelection {
    DocSelection::new(caret)
}
fn span(d: &RichDocModel, block: usize, lo: usize, hi: usize) -> DocSelection {
    DocSelection::new(body(d, block, hi)).with_anchor(Some(body(d, block, lo)))
}
fn height(d: &RichDocModel, cell: bool) -> f32 {
    let mut index = DocLayoutIndex::new();
    index.relayout(d, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 500.0);
    if cell {
        let openapp_text::BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table")
        };
        rows[0].cells[0].paras[0].shaped.height()
    } else {
        index.entries()[0].shaped().unwrap().height()
    }
}
fn expected(size: f32) -> f32 {
    let mut d = RichDocModel::new();
    d.push_paragraph(
        "native",
        RichStyle::plain()
            .with_font_size(Some(size))
            .with_bold(true),
    );
    height(&d, false)
}
fn counts(d: &RichDocModel) -> (usize, usize) {
    (d.character_styles().count(), d.paragraph_styles().count())
}
fn stored(d: &RichDocModel, block: usize) -> CharacterStyleBinding {
    d.paragraph(block)
        .text()
        .style_at(BytePos(0))
        .named_style
        .clone()
        .unwrap()
}

fn dump(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    label: &str,
) {
    if let Some(root) = std::env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let dir = std::path::PathBuf::from(root).join(label);
        std::fs::create_dir_all(&dir).unwrap();
        openapp_widgets_testkit::dump::dump_with_traces(h, &dir, None).expect("evidence dump");
    }
}

#[test]
fn same_key_and_name_never_redirect_foreign_definition_and_exact_owned_id_wins() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        let current = d.create_character_style(character(36.0)).unwrap();
        d.push_paragraph(
            "native",
            RichStyle::plain().with_named_style(Some(retired(28.0))),
        );
        assert_eq!(height(&d, false), expected(28.0));
        let imported = stored(&d, 0);
        assert_ne!(imported.id(), &current);
        assert_eq!(
            d.character_style(imported.id()),
            Some(imported.definition())
        );
        assert_eq!(counts(&d), (2, 0));
        let duplicate = d.create_character_style(character(28.0)).unwrap();
        let own = d.character_style_binding(&duplicate).unwrap();
        d.push_paragraph("native", RichStyle::plain().with_named_style(Some(own)));
        assert_eq!(
            stored(&d, 1).id(),
            &duplicate,
            "an exact owned allocation wins over another equal definition"
        );
        let count = counts(&d);
        d.push_paragraph(
            "native",
            RichStyle::plain().with_named_style(Some(retired(28.0))),
        );
        assert_eq!(counts(&d), count);
        assert_eq!(
            stored(&d, 2).id(),
            imported.id(),
            "foreign exact definition reuse follows stable receiving allocation order"
        );
    });
}
#[test]
fn one_whole_cell_can_import_two_captured_definitions_of_the_same_id_and_keep_object_identity() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        let id = d.create_character_style(character(28.0)).unwrap();
        let old = d.character_style_binding(&id).unwrap();
        d.update_character_style(&id, character(36.0)).unwrap();
        let current = d.character_style_binding(&id).unwrap();
        let mut cell = StyledParagraphCell::with_text(
            "native",
            RichStyle::plain().with_named_style(Some(old)),
        );
        let original = Rc::new(82_u64);
        let payload: Rc<dyn Any> = original.clone();
        let object = cell.paras[0].text.insert_object(BytePos(6), payload);
        cell.paras.push(
            openapp_text::CellParagraph::default()
                .with_text(StyledString::with_text(
                    "native",
                    RichStyle::plain().with_named_style(Some(current)),
                ))
                .unwrap(),
        );
        d.push_table(1, 1);
        assert!(d.set_table_cell(0, CellAddr::new(0, 0), cell));
        let c = d.block(0).as_table().unwrap().cell_or_default(0, 0);
        let a = c.paras[0]
            .text
            .style_at(BytePos(0))
            .named_style
            .as_ref()
            .unwrap();
        let b = c.paras[1]
            .text
            .style_at(BytePos(0))
            .named_style
            .as_ref()
            .unwrap();
        assert_ne!(a.id(), b.id());
        assert_eq!(b.id(), &id);
        assert_eq!(d.character_style(a.id()), Some(a.definition()));
        assert_eq!(d.character_style(b.id()), Some(b.definition()));
        assert_eq!(counts(&d), (2, 0));
        let (actual, _, payload) = c.paras[0].text.objects().next().unwrap();
        assert_eq!(actual, object);
        assert!(Rc::ptr_eq(&payload.downcast::<u64>().unwrap(), &original));
        let mut index = DocLayoutIndex::new();
        index.relayout(&d, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 500.0);
        let openapp_text::BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            unreachable!()
        };
        assert_eq!(rows[0].cells[0].paras[1].shaped.height(), expected(36.0));
        assert!(
            rows[0].cells[0].paras[0].shaped.height() < rows[0].cells[0].paras[1].shaped.height()
        );
    });
}
#[test]
fn actual_empty_native_insertion_sentinel_is_adopted_while_none_stays_inherited() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        d.push_table(1, 1);
        let cell = StyledParagraphCell::with_text(
            "",
            RichStyle::plain().with_named_style(Some(retired(48.0))),
        );
        assert!(d.set_table_cell(0, CellAddr::new(0, 0), cell));
        let c = d.block(0).as_table().unwrap().cell_or_default(0, 0);
        let binding = c.paras[0]
            .text
            .style_at(BytePos(0))
            .named_style
            .as_ref()
            .unwrap();
        assert_eq!(d.character_style(binding.id()), Some(binding.definition()));
        assert!(height(&d, true) > 40.0);
        let mut plain = RichDocModel::new();
        plain.push_paragraph("native", RichStyle::plain());
        plain.push_table(1, 1);
        assert!(plain.set_table_cell(
            1,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text("", RichStyle::plain())
        ));
        assert_eq!(counts(&plain), (0, 0));
        assert!(plain
            .paragraph(0)
            .text()
            .style_at(BytePos(0))
            .named_style
            .is_none());
    });
}
#[test]
fn rejected_imports_and_collapsed_or_cross_story_format_keep_bank_revision_and_anchor_exact() {
    crate::common::on_main(|| {
        let mut source = RichDocModel::new();
        source.push_paragraph(
            "native",
            RichStyle::plain().with_named_style(Some(retired(48.0))),
        );
        let sample = source.format_at(body(&source, 0, 0)).unwrap();
        let mut d = RichDocModel::new();
        d.push_paragraph("native", RichStyle::plain());
        d.push_table(1, 1);
        let address = body(&d, 0, 2);
        let anchor = d.create_anchor(address, AnchorGravity::After).unwrap();
        let original = d.anchor(anchor);
        let revision = d.version();
        let bank = counts(&d);
        let mut cell = StyledParagraphCell::with_text("native", sample.style().clone());
        cell.props.borders.top = DocCellBorder::Solid {
            color: Color::rgb(0, 0, 0),
            width: f32::NAN,
        };
        assert!(!d.set_table_cell(1, CellAddr::new(0, 0), cell));
        assert!(!d.set_table_cell(
            90,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text("native", sample.style().clone())
        ));
        assert_eq!(
            d.apply_format(span(&d, 0, 0, 6), &sample, DocFormatScope::Paragraph),
            Some(false),
            "paragraph-only sample cannot import an unused character definition"
        );
        assert_eq!(
            d.apply_format(point(address), &sample, DocFormatScope::Character),
            Some(false)
        );
        let table = d.block(1).as_table().unwrap();
        let cell = DocAddress::Cell {
            table: table.id(),
            row: table.row_id(0).unwrap(),
            col: table.col_id(0).unwrap(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        assert_eq!(
            d.apply_format(
                DocSelection::new(cell).with_anchor(Some(address)),
                &sample,
                DocFormatScope::Both
            ),
            None
        );
        assert_eq!(
            d.paste_special(
                DocSelection::new(cell).with_anchor(Some(address)),
                DocPaste::Source(&source.slice_in_range(
                    DocCaret::start(),
                    DocCaret {
                        block: 0,
                        pos: BytePos(6)
                    }
                ))
            ),
            None
        );
        assert_eq!(d.version(), revision);
        assert_eq!(counts(&d), bank);
        assert_eq!(d.anchor(anchor), original);
    });
}
#[test]
fn mounted_old_format_sample_adopts_captured_appearance_with_one_native_undo_and_redo() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        let id = d.create_character_style(character(28.0)).unwrap();
        d.push_paragraph(
            "native",
            RichStyle::plain().with_named_style(Some(d.character_style_binding(&id).unwrap())),
        );
        let sample = d.format_at(body(&d, 0, 0)).unwrap();
        d.update_character_style(&id, character(36.0)).unwrap();
        assert_eq!(height(&d, false), expected(36.0));
        let model = SharedRichDocModel::new(d);
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 240.0,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        handle.select(
            DocCaret::start()..DocCaret {
                block: 0,
                pos: BytePos(6),
            },
        );
        let state = handle.edit_state();
        dump(&mut h, "f5b-portable-sample-before36");
        handle
            .apply_format(model.revision(), &sample, DocFormatScope::Character)
            .unwrap();
        h.tick();
        let adopted = stored(&model.borrow_untracked(), 0);
        assert_ne!(adopted.id(), &id);
        assert_eq!(height(&model.borrow_untracked(), false), expected(28.0));
        assert_eq!(counts(&model.borrow_untracked()), (2, 0));
        assert_eq!(handle.edit_state(), state);
        dump(&mut h, "f5b-portable-sample-after28");
        assert!(handle.undo());
        h.tick();
        assert_eq!(stored(&model.borrow_untracked(), 0).id(), &id);
        assert_eq!(counts(&model.borrow_untracked()), (1, 0));
        assert_eq!(height(&model.borrow_untracked(), false), expected(36.0));
        dump(&mut h, "f5b-portable-sample-undo36");
        assert!(handle.redo());
        h.tick();
        dump(&mut h, "f5b-portable-sample-redo28");
        let d = model.borrow_untracked();
        assert_eq!(stored(&d, 0), adopted);
        assert_eq!(d.character_style(adopted.id()), Some(adopted.definition()));
        assert_eq!(height(&d, false), expected(28.0));
    });
}
#[test]
fn source_and_destination_paste_import_only_reached_runs_and_keep_native_payloads() {
    crate::common::on_main(|| {
        let mut source = RichDocModel::new();
        source.push_paragraph(
            "native",
            RichStyle::plain().with_named_style(Some(retired(48.0))),
        );
        let original = Rc::new(91_u64);
        let payload: Rc<dyn Any> = original.clone();
        source.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(6),
            },
            payload,
        );
        let clip = source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(9),
            },
        );
        let mut preserving = RichDocModel::new();
        preserving
            .paste_special(point(body(&preserving, 0, 0)), DocPaste::Source(&clip))
            .unwrap();
        assert_eq!(height(&preserving, false), expected(48.0));
        let binding = stored(&preserving, 0);
        assert_eq!(
            preserving.character_style(binding.id()),
            Some(binding.definition())
        );
        let (_, _, payload) = preserving.paragraph(0).text().objects().next().unwrap();
        assert!(Rc::ptr_eq(&payload.downcast::<u64>().unwrap(), &original));
        let mut matching = RichDocModel::new();
        matching.push_paragraph(
            "x",
            RichStyle::plain()
                .with_font_size(Some(28.0))
                .with_bold(true),
        );
        matching
            .paste_special(point(body(&matching, 0, 0)), DocPaste::Destination(&clip))
            .unwrap();
        assert_eq!(counts(&matching), (0, 0));
        assert_eq!(height(&matching, false), expected(28.0));
        assert!(matching
            .paragraph(0)
            .text()
            .style_at(BytePos(0))
            .named_style
            .is_none());
        let (_, _, payload) = matching.paragraph(0).text().objects().next().unwrap();
        assert!(Rc::ptr_eq(&payload.downcast::<u64>().unwrap(), &original));
    });
}
#[test]
fn native_region_replacement_adopts_owned_paragraph_and_run_carriers_and_refuses_deleted_source() {
    crate::common::on_main(|| {
        let paragraph = {
            let mut source = RichDocModel::new();
            let id = source
                .create_paragraph_style(
                    DocParagraphStyle::new("Portable paragraph".into())
                        .with_tab_stops(Default::default())
                        .with_paragraph(ParagraphProps::default().with_font_size(Some(48.0)))
                        .with_character(RichStyle::plain()),
                )
                .unwrap();
            source.paragraph_style_binding(&id).unwrap()
        };
        let content = RegionParagraphContent::default()
            .with_formatting(ParagraphFormatting::default().with_named_style(Some(paragraph)))
            .with_text(StyledString::with_text(
                "native",
                RichStyle::plain().with_named_style(Some(retired(28.0))),
            ));
        let mut d = RichDocModel::new();
        let id = d.create_region(vec![content.clone()]).unwrap();
        let p = &d.region(id).unwrap().paragraphs()[0];
        let paragraph = p.formatting().named_style.as_ref().unwrap();
        let run = p.text().style_at(BytePos(0)).named_style.as_ref().unwrap();
        assert_eq!(
            d.paragraph_style(paragraph.id()),
            Some(paragraph.definition())
        );
        assert_eq!(d.character_style(run.id()), Some(run.definition()));
        assert_eq!(counts(&d), (1, 1));
        let paragraph_id = p.id();
        d.set_page_region(
            openapp_text::PageRegionRole::Header,
            Some(openapp_text::PageRegionBinding::new(id).with_settings(Default::default())),
        )
        .unwrap();
        let mut index = DocLayoutIndex::new();
        index.relayout(
            &d,
            &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
            d.page_setup().column_width(),
        );
        let mut pages = openapp_text::DocPageLayout::new();
        pages.try_paginate(&index, d.page_setup()).unwrap();
        let (_, _, entries) = pages.pages()[0]
            .region_layout(openapp_text::PageRegionRole::Header)
            .unwrap();
        assert_eq!(entries[0].id, paragraph_id);
        assert!(
            entries[0].shaped().unwrap().height() > 20.0,
            "actual prepared region publishes the imported original glyph carrier"
        );
        d.replace_region_content(id, vec![content.clone()]).unwrap();
        assert_eq!(counts(&d), (1, 1));
        d.remove_region(id);
        let before = (d.version(), counts(&d));
        let mut unknown = content;
        unknown.text = StyledString::with_text(
            "native",
            RichStyle::plain().with_named_style(Some(retired(56.0))),
        );
        assert!(d.replace_region_content(id, vec![unknown]).is_err());
        assert_eq!((d.version(), counts(&d)), before);
    });
}
#[test]
fn native_styled_insert_and_whole_table_clip_share_definition_adoption_and_outer_props() {
    crate::common::on_main(|| {
        let mut d = RichDocModel::new();
        let style = RichStyle::plain().with_named_style(Some(retired(48.0)));
        d.insert_styled_text(DocCaret::start(), "native", &style);
        assert_eq!(height(&d, false), expected(48.0));
        let binding = stored(&d, 0);
        assert_eq!(d.character_style(binding.id()), Some(binding.definition()));
        let mut source = RichDocModel::new();
        source.push_table(1, 1);
        let mut cell = StyledParagraphCell::with_text("native", style);
        cell.props.fill = Some(Color::rgb(31, 141, 81));
        let props = cell.props;
        assert!(source.set_table_cell(0, CellAddr::new(0, 0), cell));
        let clip = source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
        );
        let mut target = RichDocModel::new();
        target.insert_slice(DocCaret::start(), &clip);
        let t = target
            .blocks()
            .find_map(|b| b.as_table())
            .expect("whole native table payload retained");
        let cell = t.cell_or_default(0, 0);
        assert_eq!(cell.props, props);
        let binding = cell.paras[0]
            .text
            .style_at(BytePos(0))
            .named_style
            .as_ref()
            .unwrap();
        assert_eq!(
            target.character_style(binding.id()),
            Some(binding.definition())
        );
        assert_eq!(counts(&target), (1, 0));
    });
}
