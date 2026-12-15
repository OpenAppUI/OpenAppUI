//! Original graph, conditional text, named defaults and closed source controls.
use super::*;
use crate::{DocTableEdgeBorders, DocTableStyleText};
fn body(m: &RichDocModel, index: usize, byte: usize) -> DocAddress {
    DocAddress::Document {
        block: m.block(index).id(),
        pos: BytePos(byte),
        affinity: Affinity::Downstream,
    }
}
fn table(m: &mut RichDocModel) -> usize {
    let id = m.push_table(3, 2);
    m.blocks().position(|b| b.id() == id).unwrap()
}
fn text_style(bold: bool) -> DocTableStyleText {
    DocTableStyleText::new(
        DocParagraphDefaults::default(),
        RichStyle::plain().with_bold(bold),
    )
}
fn definition(name: &str, region: DocTableStyleRegion, bold: bool) -> DocTableStyle {
    DocTableStyle::default()
        .with_name(name.into())
        .with_rules(vec![DocTableStyleRule::new(
            region,
            DocCellProps::default(),
        )
        .with_text(text_style(bold))])
}
#[test]
fn g289_parent_graph_is_raw_scoped_immutable_and_updates_descendants() {
    let mut m = RichDocModel::new();
    let t = table(&mut m);
    let root = m
        .create_table_style(definition("same label", DocTableStyleRegion::Whole, true))
        .unwrap();
    let child = m
        .create_table_style(
            DocTableStyle::default()
                .with_name("same label".into())
                .with_parent(Some(root.clone())),
        )
        .unwrap();
    m.bind_table_style(t, Some(&child)).unwrap();
    let captured = m
        .block(t)
        .as_table()
        .unwrap()
        .style_binding()
        .unwrap()
        .clone();
    assert_eq!(captured.authored_graph().len(), 2);
    assert_ne!(root, child);
    assert!(captured.authored_definition().rules.is_empty());
    assert_eq!(captured.authored_definition().parent, Some(root.clone()));
    let revision = m.version();
    assert_eq!(
        m.set_table_style_parent(&root, Some(child.clone())),
        Err(DocStyleError::Cycle)
    );
    assert_eq!(m.version(), revision);
    assert_eq!(m.remove_table_style(&root), Err(DocStyleError::InUse));
    let mut foreign = RichDocModel::new();
    let other = foreign
        .create_table_style(DocTableStyle::default().with_name("same label".into()))
        .unwrap();
    assert_eq!(
        m.set_table_style_parent(&child, Some(other)),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(m.version(), revision);
    assert!(m
        .update_table_style(
            &root,
            definition("same label", DocTableStyleRegion::Whole, false)
        )
        .unwrap());
    let live = m.block(t).as_table().unwrap().cell_or_default(0, 0);
    assert!(
        !live.paras[0]
            .formatting
            .effective_run(live.paras[0].props, &RichStyle::plain())
            .bold
    );
    assert!(
        captured.definition().rules[0]
            .text
            .as_ref()
            .unwrap()
            .character
            .bold
    );
    let revision = m.version();
    assert!(!m.set_table_style_parent(&child, Some(root)).unwrap());
    assert_eq!(m.version(), revision);
}
#[test]
fn g290_conditional_context_is_inherited_not_baked_and_respects_direct_neutral() {
    let mut m = RichDocModel::new();
    let t = table(&mut m);
    let style = m
        .create_table_style(definition("header", DocTableStyleRegion::FirstRow, true))
        .unwrap();
    m.bind_table_style(t, Some(&style)).unwrap();
    m.set_table_style_look(t, DocTableStyleLook::default().with_first_row(true))
        .unwrap();
    assert!(m.set_table_cell(
        t,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("header", RichStyle::plain())
    ));
    let cell = m.block(t).as_table().unwrap().cell_or_default(0, 0);
    let p = &cell.paras[0];
    let raw = p
        .text
        .source_runs_in(BytePos(0)..BytePos(1))
        .next()
        .unwrap()
        .1;
    assert!(!raw.bold);
    assert!(p.formatting.effective_run(p.props, raw).bold);
    assert_eq!(p.formatting.table_context().len(), 1);
    let stored = m
        .block(t)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(0, 0))
        .unwrap();
    assert!(stored.paras[0].formatting.table_context().is_empty());
    let ordinary = m.block(t).as_table().unwrap().cell_or_default(1, 0);
    assert!(
        !ordinary.paras[0]
            .formatting
            .effective_run(ordinary.paras[0].props, &RichStyle::plain())
            .bold
    );
    let mut direct = RichStyle::plain();
    direct.direct.insert(crate::RunStyleField::Bold);
    assert!(!p.formatting.effective_run(p.props, &direct).bold);
    let addr = m
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(t, 0, 0, BytePos(0)),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    assert!(
        m.run_format(DocSelection::new(addr))
            .unwrap()
            .insertion_style()
            .unwrap()
            .bold
    );
    m.edit_text(DocSelection::new(addr), DocTextEdit::Insert("x"))
        .unwrap();
    let original = m
        .block(t)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(0, 0))
        .unwrap();
    assert!(original.paras[0].formatting.table_context().is_empty());
    let after = m.block(t).as_table().unwrap().cell_or_default(0, 0);
    assert!(
        after.paras[0]
            .formatting
            .effective_run(after.paras[0].props, &RichStyle::plain())
            .bold
    );
}
#[test]
fn g290_explicit_region_order_uses_one_cascade_and_invalid_orders_refuse() {
    let mut m = RichDocModel::new();
    let t = table(&mut m);
    let mut value = definition("overlap", DocTableStyleRegion::FirstRow, true);
    let mut off = RichStyle::plain();
    off.direct.insert(crate::RunStyleField::Bold);
    value.rules.push(
        DocTableStyleRule::new(DocTableStyleRegion::FirstColumn, DocCellProps::default())
            .with_text(DocTableStyleText::new(Default::default(), off)),
    );
    let style = m.create_table_style(value.clone()).unwrap();
    m.bind_table_style(t, Some(&style)).unwrap();
    m.set_table_style_look(
        t,
        DocTableStyleLook::default()
            .with_first_row(true)
            .with_first_column(true),
    )
    .unwrap();
    let read = |m: &RichDocModel| {
        let c = m.block(t).as_table().unwrap().cell_or_default(0, 0);
        c.paras[0]
            .formatting
            .effective_run(c.paras[0].props, &RichStyle::plain())
            .bold
    };
    assert!(read(&m));
    let mut order = DocTableStyleRegion::ALL.to_vec();
    let a = order
        .iter()
        .position(|r| *r == DocTableStyleRegion::FirstRow)
        .unwrap();
    let b = order
        .iter()
        .position(|r| *r == DocTableStyleRegion::FirstColumn)
        .unwrap();
    order.swap(a, b);
    value.region_order = Some(order);
    m.update_table_style(&style, value.clone()).unwrap();
    assert!(!read(&m));
    value.region_order = Some(vec![DocTableStyleRegion::Whole]);
    let v = m.version();
    assert_eq!(
        m.update_table_style(&style, value),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(m.version(), v);
}
#[test]
fn g291_named_outer_inside_defaults_keep_source_padding_and_direct_precedence() {
    let mut m = RichDocModel::new();
    let t = table(&mut m);
    let color = Color::rgb(240, 20, 30);
    let edge = DocCellBorder::Solid { color, width: 2. };
    let borders = DocTableEdgeBorders::default()
        .with_top(edge)
        .with_bottom(DocCellBorder::None)
        .with_inside_horizontal(DocCellBorder::None)
        .with_inside_vertical(DocCellBorder::None);
    let value = DocTableStyle::default()
        .with_name("edges".into())
        .with_border_defaults(Some(DocTableBorderDefaults::Edges(borders)))
        .with_inset_defaults(DocCellInsets::all(13.));
    let id = m.create_table_style(value).unwrap();
    m.bind_table_style(t, Some(&id)).unwrap();
    let source = m.block(t).as_table().unwrap();
    assert!(source.cell(CellAddr::new(0, 0)).is_none());
    assert_eq!(
        source
            .resolved_cell_props(CellAddr::new(0, 0))
            .unwrap()
            .borders
            .top,
        edge
    );
    assert_eq!(
        source
            .resolved_cell_props(CellAddr::new(1, 0))
            .unwrap()
            .borders
            .top,
        DocCellBorder::None
    );
    assert_eq!(
        source
            .resolved_cell_props(CellAddr::new(0, 0))
            .unwrap()
            .insets
            .top,
        Some(13.)
    );
    let tid = source.id();
    m.set_table_direct_insets(tid, Some(DocCellInsets::all(0.)))
        .unwrap();
    m.set_table_border_fallback(
        tid,
        Some(DocTableBorderDefaults::Edges(
            DocTableEdgeBorders::default().with_top(DocCellBorder::None),
        )),
    )
    .unwrap();
    let source = m.block(t).as_table().unwrap();
    assert_eq!(
        source
            .resolved_cell_props(CellAddr::new(0, 0))
            .unwrap()
            .borders
            .top,
        DocCellBorder::None
    );
    assert_eq!(
        source
            .resolved_cell_props(CellAddr::new(0, 0))
            .unwrap()
            .insets
            .top,
        Some(0.)
    );
    assert!(source.cell(CellAddr::new(0, 0)).is_none());
}
#[test]
fn g287_authored_root_and_section_plans_use_native_fields_and_refuse_invalid_source() {
    for section in [false, true] {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let at = body(&m, 0, 0);
        let mut text = StyledString::with_text("Page ", RichStyle::plain().with_italic(true));
        text.insert_object(
            BytePos(5),
            RichDocModel::stored_field_payload(DocFieldKind::PageNumber, None).unwrap(),
        );
        let content = RegionParagraphContent::default()
            .with_text(text.clone())
            .with_props(ParagraphProps::default());
        let sources = if section {
            let id = m
                .create_section(at, DocSectionProperties::default())
                .unwrap();
            m.author_section_stories(DocSectionStoryPlan {
                sources: vec![DocSectionStorySource::Authored(vec![content])],
                bindings: vec![DocSectionStoryBinding::new(
                    id,
                    PageRegionRole::Footer,
                    None,
                    0,
                    Default::default(),
                )],
            })
            .unwrap()
        } else {
            m.author_root_stories(DocRootStoryPlan::new(
                vec![DocSectionStorySource::Authored(vec![content])],
                vec![DocRootStoryBinding::new(
                    PageRegionRole::Footer,
                    None,
                    DocRootStoryChoice::Source(0, Default::default()),
                )],
            ))
            .unwrap()
        };
        let id = sources[0].id();
        let p = &m.region(id).unwrap().paragraphs()[0];
        assert_eq!(p.text().as_str(), text.as_str());
        let addr = DocAddress::Region {
            region: id,
            block: p.id(),
            pos: BytePos(5),
            affinity: Affinity::Downstream,
        };
        assert_eq!(m.field_at_address(addr), Some(DocFieldKind::PageNumber));
        let v = m.version();
        let bad = RegionParagraphContent::default().with_props(ParagraphProps {
            line_spacing: f32::NAN,
            ..Default::default()
        });
        assert!(m
            .author_root_stories(DocRootStoryPlan::new(
                vec![DocSectionStorySource::Authored(vec![bad])],
                vec![DocRootStoryBinding::new(
                    PageRegionRole::Header,
                    None,
                    DocRootStoryChoice::Source(0, Default::default())
                )]
            ))
            .is_err());
        assert_eq!(m.version(), v);
        assert!(m.region(id).is_some());
    }
}
#[test]
fn g294_selected_range_inside_section_retains_original_and_independent_targets() {
    for reverse in [false, true] {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "Original paragraph");
        let start = body(&m, 0, 0);
        let cut = body(&m, 0, 4);
        let keep = body(&m, 0, 8);
        let original = m.block(0).id();
        let section = m
            .create_section(start, DocSectionProperties::default())
            .unwrap();
        let bookmark = m.create_bookmark("independent", keep).unwrap();
        let selection = if reverse {
            DocSelection {
                caret: start,
                anchor: Some(cut),
            }
        } else {
            DocSelection {
                caret: cut,
                anchor: Some(start),
            }
        };
        let (inserted, _) = m
            .insert_block_selection(
                selection,
                DocBlockPlacement::AtSelectionInsideSection,
                DocBlockInsert::Table {
                    rows: 1,
                    columns: 1,
                },
            )
            .unwrap();
        assert_eq!(m.block(1).id(), original);
        assert_eq!(m.paragraph(1).text().as_str(), "inal paragraph");
        assert_eq!(m.sections()[0].id, section);
        assert!(matches!(m.sections()[0].start,DocAddress::Document{block,..}if block==inserted));
        assert_eq!(
            m.anchor(bookmark),
            Some(AnchorState::Attached(body(&m, 1, 4)))
        );
    }
}

#[test]
fn g290_partial_cell_clip_retains_inherited_context_and_roundtrips_public_source() {
    let mut source = RichDocModel::new();
    let t = table(&mut source);
    let style = source
        .create_table_style(definition("header", DocTableStyleRegion::FirstRow, true))
        .unwrap();
    source.bind_table_style(t, Some(&style)).unwrap();
    source
        .set_table_style_look(t, DocTableStyleLook::default().with_first_row(true))
        .unwrap();
    assert!(source.set_table_cell(
        t,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("header", RichStyle::plain())
    ));
    let at = |byte| {
        source
            .address_of(ResolvedDocAddress::Cell {
                caret: CellCaret::new(t, 0, 0, BytePos(byte)),
                affinity: Affinity::Downstream,
            })
            .unwrap()
    };
    let clip = source
        .slice_selection(DocSelection {
            caret: at(4),
            anchor: Some(at(1)),
        })
        .unwrap();
    assert_eq!(clip.text, "ead");
    assert!(!clip.runs[0].2.bold);
    let context = clip.runs[0].2.default_context.as_ref().unwrap();
    assert_eq!(context.table_style_context().len(), 1);
    assert!(
        clip.paragraphs.is_empty(),
        "partial selection must not author a paragraph packet"
    );
    let mut target = RichDocModel::new();
    target.insert_text(DocCaret::start(), "xy");
    let restored = target
        .import_defaults_context(
            &context.origin(),
            context.authored_definition().cloned(),
            context.character_defaults().cloned(),
            context.ambient_defaults().cloned(),
        )
        .unwrap();
    let restored = target
        .import_table_style_context(&restored, context.table_style_context().to_vec())
        .unwrap();
    assert_eq!(&restored, context);
    let version = target.version();
    let mut invalid = context.table_style_context().to_vec();
    invalid[0].character.font_size = Some(f32::NAN);
    assert!(target
        .import_table_style_context(&restored, invalid)
        .is_err());
    assert_eq!(target.version(), version);
    let _end = target
        .paste_selection(DocSelection::new(body(&target, 0, 1)), &clip)
        .unwrap();
    assert_eq!(target.paragraph(0).text().as_str(), "xeady");
    let p = target.paragraph(0);
    let raw = p
        .text()
        .source_runs_in(BytePos(1)..BytePos(2))
        .next()
        .unwrap()
        .1;
    assert!(!raw.bold);
    assert!(p.formatting().effective_run(p.props(), raw).bold);
    assert!(
        target
            .run_format(DocSelection::new(body(&target, 0, 2)))
            .unwrap()
            .insertion_style()
            .unwrap()
            .bold
    );
    // Existing direct off intent stays above captured inherited conditional text.
    let mut off = raw.clone();
    off.direct.insert(crate::RunStyleField::Bold);
    assert!(!p.formatting().effective_run(p.props(), &off).bold);
    source
        .update_table_style(
            &style,
            definition("header", DocTableStyleRegion::FirstRow, false),
        )
        .unwrap();
    assert!(p.formatting().effective_run(p.props(), raw).bold);
}

#[test]
fn g289_clip_two_children_keeps_one_shared_parent_and_distinct_same_label_nodes() {
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "start");
    let parent = source
        .create_table_style(definition("same", DocTableStyleRegion::Whole, true))
        .unwrap();
    let a = source
        .create_table_style(
            DocTableStyle::default()
                .with_name("same".into())
                .with_parent(Some(parent.clone())),
        )
        .unwrap();
    let b = source
        .create_table_style(
            DocTableStyle::default()
                .with_name("same".into())
                .with_parent(Some(parent)),
        )
        .unwrap();
    let t1 = table(&mut source);
    let t2 = table(&mut source);
    source.push_paragraph("end", RichStyle::plain());
    source.bind_table_style(t1, Some(&a)).unwrap();
    source.bind_table_style(t2, Some(&b)).unwrap();
    let last = source.block_count() - 1;
    let clip = source
        .slice_selection(DocSelection {
            caret: body(&source, last, 3),
            anchor: Some(body(&source, 0, 0)),
        })
        .unwrap();
    let mut target = RichDocModel::new();
    target
        .paste_selection(DocSelection::new(body(&target, 0, 0)), &clip)
        .unwrap();
    let bindings: Vec<_> = target
        .blocks()
        .filter_map(|b| b.as_table()?.style_binding())
        .collect();
    assert_eq!(bindings.len(), 2);
    assert_ne!(bindings[0].id(), bindings[1].id());
    assert_eq!(
        bindings[0].authored_definition().parent,
        bindings[1].authored_definition().parent
    );
    assert_eq!(bindings[0].authored_graph().len(), 2);
    assert_eq!(bindings[1].authored_graph().len(), 2);
}

#[test]
fn g290_source_paragraph_paste_retains_captured_conditional_paragraph_and_run_context() {
    let definition = |name: &str, after: f32, bold: bool| {
        let mut props = ParagraphProps::default();
        props.spacing.after = after;
        let context = DocTableStyleText::new(
            DocParagraphDefaults::default().with_paragraph(props),
            RichStyle::plain().with_bold(bold),
        );
        DocTableStyle::default()
            .with_name(name.into())
            .with_rules(vec![DocTableStyleRule::new(
                DocTableStyleRegion::Whole,
                Default::default(),
            )
            .with_text(context)])
    };
    let mut source = RichDocModel::new();
    let t = table(&mut source);
    let id = source
        .create_table_style(definition("source", 24., true))
        .unwrap();
    source.bind_table_style(t, Some(&id)).unwrap();
    assert!(source.set_table_cell(
        t,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("source", RichStyle::plain())
    ));
    let at = |m: &RichDocModel, t, byte| {
        m.address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(t, 0, 0, BytePos(byte)),
            affinity: Affinity::Downstream,
        })
        .unwrap()
    };
    let clip = source
        .slice_selection(DocSelection {
            caret: at(&source, t, 6),
            anchor: Some(at(&source, t, 0)),
        })
        .unwrap();
    assert_eq!(clip.paragraphs.len(), 1);
    assert_eq!(
        clip.paragraphs[0]
            .2
            .document_defaults
            .as_ref()
            .unwrap()
            .table_style_context()
            .len(),
        1
    );
    let mut target = RichDocModel::new();
    let t = table(&mut target);
    let id = target
        .create_table_style(definition("target", 80., false))
        .unwrap();
    target.bind_table_style(t, Some(&id)).unwrap();
    let selection = DocSelection::new(at(&target, t, 0));
    target
        .paste_special(selection, DocPaste::SourceParagraphs(&clip))
        .unwrap();
    let cell = target.block(t).as_table().unwrap().cell_or_default(0, 0);
    let p = &cell.paras[0];
    assert_eq!(p.formatting.effective(p.props).spacing.after, 24.);
    let raw = p
        .text
        .source_runs_in(BytePos(0)..BytePos(1))
        .next()
        .unwrap()
        .1;
    assert!(!raw.bold);
    assert!(p.formatting.effective_run(p.props, raw).bold);
    let original = target
        .block(t)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(0, 0))
        .unwrap();
    assert!(original.paras[0].formatting.table_context().is_empty());
    assert_eq!(original.paras[0].props.spacing.after, 0.);
    assert!(target
        .update_table_style(&id, definition("target", 90., false))
        .unwrap());
    let cell = target.block(t).as_table().unwrap().cell_or_default(0, 0);
    assert_eq!(
        cell.paras[0]
            .formatting
            .effective(cell.paras[0].props)
            .spacing
            .after,
        24.
    );
}

#[test]
fn g289_historical_child_captures_keep_distinct_parent_snapshots_in_one_adoption() {
    let mut source = RichDocModel::new();
    source.insert_text(DocCaret::start(), "start");
    let parent = source
        .create_table_style(definition("same", DocTableStyleRegion::Whole, true))
        .unwrap();
    let child = source
        .create_table_style(
            DocTableStyle::default()
                .with_name("same".into())
                .with_parent(Some(parent.clone())),
        )
        .unwrap();
    let first = table(&mut source);
    source.bind_table_style(first, Some(&child)).unwrap();
    let historical = source
        .block(first)
        .as_table()
        .unwrap()
        .style_binding()
        .unwrap()
        .clone();
    assert!(source
        .update_table_style(
            &parent,
            definition("same", DocTableStyleRegion::Whole, false)
        )
        .unwrap());
    let second = table(&mut source);
    source.bind_table_style(second, Some(&child)).unwrap();
    source.push_paragraph("end", RichStyle::plain());
    let mut clip = source
        .slice_selection(DocSelection {
            caret: body(&source, source.block_count() - 1, 3),
            anchor: Some(body(&source, 0, 0)),
        })
        .unwrap();
    // Compose two immutable native captures of the same scoped child. The raw
    // child source is equal, while its parent snapshots intentionally differ.
    let DocBlock::Table(first) = &mut clip.atomics[0].1 else {
        panic!("first captured table")
    };
    first.style_binding = Some(historical);
    let mut target = RichDocModel::new();
    target
        .paste_selection(DocSelection::new(body(&target, 0, 0)), &clip)
        .unwrap();
    let tables: Vec<_> = target.blocks().filter_map(DocBlock::as_table).collect();
    assert_eq!(tables.len(), 2);
    let a = tables[0].style_binding().unwrap();
    let b = tables[1].style_binding().unwrap();
    assert_ne!(a.id(), b.id());
    assert_ne!(
        a.authored_definition().parent,
        b.authored_definition().parent
    );
    let bold = |table: &DocTable| {
        let cell = table.cell_or_default(0, 0);
        cell.paras[0]
            .formatting
            .effective_run(cell.paras[0].props, &RichStyle::plain())
            .bold
    };
    assert!(bold(tables[0]));
    assert!(!bold(tables[1]));
}
