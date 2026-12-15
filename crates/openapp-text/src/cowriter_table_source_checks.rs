//! G219/G222/G223/G224 source and physical preparation contracts.
use crate::*;
fn before(block: BlockId) -> DocAddress {
    DocAddress::Document {
        block,
        pos: BytePos(0),
        affinity: Affinity::Downstream,
    }
}
#[test]
fn exact_geometry_keeps_signed_small_source_and_resize_pair_budgets() {
    let mut m = RichDocModel::new();
    let table = m.push_table(1, 2);
    let source = DocTableGeometry {
        sizing: TableSizing::Fixed,
        widths: vec![1.0, 1.0],
        x_offset: -12.5,
    };
    assert!(m.restore_table_geometry(table, &source));
    assert_eq!(m.block(0).as_table().unwrap().geometry_source(), source);
    let version = m.version();
    assert!(!m.resize_col(0, 0, 20.0));
    assert_eq!(m.version(), version);
    assert!(m.resize_col(0, 0, 1.0));
    assert_eq!(m.version(), version);
    for bad in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
        let mut s = source.clone();
        s.widths[0] = bad;
        assert!(!m.restore_table_geometry(table, &s));
    }
    assert_eq!(m.block(0).as_table().unwrap().geometry_source(), source);
    let source = DocTableGeometry {
        widths: vec![1.0, 192.0],
        ..source
    };
    assert!(m.restore_table_geometry(table, &source));
    assert!(m.resize_col(0, 0, 20.0));
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.col_width(0) + t.col_width(1), 193.0);
}
#[test]
fn atomic_section_graph_keeps_real_blocks_and_rejects_atomic_text_anchors() {
    let mut m = RichDocModel::new();
    let table = m.push_table(2, 2);
    let rule = m.push_rule();
    let ids: Vec<_> = m.blocks().map(|b| b.id()).collect();
    assert!(m
        .create_anchor(before(table), AnchorGravity::Before)
        .is_err());
    let section = m
        .create_section(before(table), DocSectionProperties::default())
        .unwrap();
    assert_eq!(m.sections()[0].start, before(table));
    assert_eq!(m.blocks().map(|b| b.id()).collect::<Vec<_>>(), ids);
    assert!(m
        .create_section(before(table), DocSectionProperties::default())
        .is_err());
    let graph = m.target_graph();
    let mut copy = m.clone();
    let mapped = copy.restore_target_graph(&graph).unwrap();
    assert_eq!(copy.sections().len(), 1);
    assert_eq!(copy.sections()[0].start, before(table));
    assert!(mapped.sections.contains_key(&section.get()));
    let mut named = graph.clone();
    named
        .anchors
        .iter_mut()
        .find(|a| a.key == section.get())
        .unwrap()
        .name = Some("not a text target".into());
    let version = copy.version();
    assert!(copy.restore_target_graph(&named).is_err());
    assert_eq!(copy.version(), version);
    let mut trailing = before(rule);
    if let DocAddress::Document { affinity, .. } = &mut trailing {
        *affinity = Affinity::Upstream;
    }
    assert!(m
        .create_section(trailing, DocSectionProperties::default())
        .is_err());
    assert!(m.remove_section(&section).unwrap());
    assert_eq!(m.blocks().map(|b| b.id()).collect::<Vec<_>>(), ids);
}
#[test]
fn atomic_sections_detach_on_original_deletion_and_restore_with_native_history() {
    let mut m = RichDocModel::new();
    m.push_paragraph("before", RichStyle::plain());
    let table = m.push_table(1, 1);
    m.push_paragraph("after", RichStyle::plain());
    let section = m
        .create_section(before(table), DocSectionProperties::default())
        .unwrap();
    let state = DocEditState {
        selection: DocSelection {
            caret: before(m.block(0).id()),
            anchor: None,
        },
        body_return: before(m.block(0).id()),
        selected_atomic: None,
        region_occurrence: None,
    };
    let mut history = DocHistory::new();
    history.snapshot_state(&m, state, SnapshotSource::Structural);
    m.delete_range(
        DocCaret {
            block: 0,
            pos: BytePos(6),
        },
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
    );
    assert!(m.sections().is_empty());
    assert!(history.undo_state(&mut m, state).is_some());
    assert_eq!(m.sections()[0].id, section);
    assert_eq!(m.sections()[0].start, before(table));
}
#[test]
fn fill_offsets_and_subpixel_tracks_obey_the_native_measure() {
    openapp_test_worker::on_main(|| {
        for (width, offset) in [(624.0, 17.0), (624.0, 999.0), (1.0, 0.0)] {
            let mut m = RichDocModel::new();
            let table = m.push_table(1, 2);
            assert!(m.restore_table_geometry(
                table,
                &DocTableGeometry {
                    sizing: TableSizing::Fill,
                    widths: vec![1.0, 192.0],
                    x_offset: offset
                }
            ));
            let mut index = DocLayoutIndex::new();
            index.relayout(
                &m,
                &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                width,
            );
            let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
                panic!("native table")
            };
            let left = rows[0].cells.iter().map(|c| c.x).reduce(f32::min).unwrap();
            let right = rows[0]
                .cells
                .iter()
                .map(|c| c.x + c.width)
                .reduce(f32::max)
                .unwrap();
            assert!(
                left >= 0.0 && right <= width + 0.001,
                "{width}/{offset}: {left}..{right}"
            );
            assert_eq!(m.block(0).as_table().unwrap().x_offset(), offset);
        }
    });
}

#[test]
fn spacing_cascade_preserves_explicit_zero_and_original_row_identity() {
    let mut m = RichDocModel::new();
    let id = m.push_table(3, 2);
    let rows = (0..3)
        .map(|r| m.block(0).as_table().unwrap().row_id(r).unwrap())
        .collect::<Vec<_>>();
    let style = m
        .create_table_style(DocTableStyle {
            name: "Spaced".into(),
            cell_spacing: Some(9.0),
            ..Default::default()
        })
        .unwrap();
    m.bind_table_style(0, Some(&style)).unwrap();
    let source = DocTableSpacing {
        table: Some(5.0),
        exceptions: vec![(rows[1], 7.0)],
        rows: vec![(rows[2], 0.0)],
    };
    assert!(m.set_table_spacing(id, &source).unwrap());
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.row_spacing(rows[0]), Some((5.0, false)));
    assert_eq!(t.row_spacing(rows[1]), Some((7.0, false)));
    assert_eq!(t.row_spacing(rows[2]), Some((0.0, true)));
    let version = m.version();
    assert!(!m.set_table_spacing(id, &source).unwrap());
    assert_eq!(m.version(), version);
    let mut invalid = source.clone();
    invalid.rows.push((rows[0], f32::NAN));
    assert!(m.set_table_spacing(id, &invalid).is_err());
    assert_eq!(m.version(), version);
    invalid = source.clone();
    invalid.rows.push((rows[2], 1.0));
    assert!(m.set_table_spacing(id, &invalid).is_err());
    assert_eq!(m.version(), version);
    invalid = source.clone();
    invalid.table = Some(f32::MAX);
    assert!(m.set_table_spacing(id, &invalid).is_err());
    assert_eq!(m.version(), version);
    assert!(m.move_table_rows(0, 1, 0, 1));
    assert_eq!(m.block(0).as_table().unwrap().row_id(0), Some(rows[1]));
    assert_eq!(
        m.block(0).as_table().unwrap().row_spacing(rows[1]),
        Some((7.0, false))
    );
    assert!(m.delete_row(0, 0));
    assert!(!m
        .block(0)
        .as_table()
        .unwrap()
        .spacing_source()
        .exceptions
        .iter()
        .any(|(r, _)| *r == rows[1]));
    assert!(m.insert_row(0, 1));
    assert!(m.insert_col(0, 1));
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.row_spacing(t.row_id(1).unwrap()), Some((5.0, false)));
    m.set_table_spacing(id, &DocTableSpacing::default())
        .unwrap();
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.row_spacing(t.row_id(0).unwrap()), Some((9.0, false)));
    m.set_table_spacing(
        id,
        &DocTableSpacing {
            table: Some(0.0),
            ..Default::default()
        },
    )
    .unwrap();
    let t = m.block(0).as_table().unwrap();
    assert_eq!(t.row_spacing(t.row_id(0).unwrap()), Some((0.0, false)));
}
#[test]
fn native_spacing_expands_fixed_outer_margins_but_direct_rows_use_existing_width() {
    openapp_test_worker::on_main(|| {
        let mut m = RichDocModel::new();
        let id = m.push_table(2, 2);
        let row = m.block(0).as_table().unwrap().row_id(0).unwrap();
        assert!(m.restore_table_geometry(
            id,
            &DocTableGeometry {
                sizing: TableSizing::Fixed,
                widths: vec![96.0, 192.0],
                x_offset: 0.0
            }
        ));
        let base = TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0));
        let mut index = DocLayoutIndex::new();
        m.set_table_spacing(
            id,
            &DocTableSpacing {
                table: Some(10.0),
                ..Default::default()
            },
        )
        .unwrap();
        index.relayout(&m, &base, 600.0);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("table")
        };
        assert!((rows[0].cells.iter().map(|c| c.width).sum::<f32>() - 318.0).abs() < 0.01);
        let faces =
            crate::doc_page_layout::CellRowProjections::whole(rows, index.entries()[0].table_rule)
                .next()
                .unwrap()
                .cells()
                .map(|c| c.slot())
                .collect::<Vec<_>>();
        assert!((faces[0].size.width - 96.0).abs() < 0.01);
        assert!((faces[1].size.width - 192.0).abs() < 0.01);
        assert!((faces[1].origin.x - faces[0].origin.x - faces[0].size.width - 10.0).abs() < 0.01);
        m.set_table_spacing(
            id,
            &DocTableSpacing {
                rows: vec![(row, 10.0)],
                ..Default::default()
            },
        )
        .unwrap();
        index.relayout(&m, &base, 600.0);
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("table")
        };
        assert!((rows[0].cells.iter().map(|c| c.width).sum::<f32>() - 288.0).abs() < 0.01);
    });
}
#[test]
fn table_first_section_changes_native_paper_without_a_synthetic_paragraph() {
    openapp_test_worker::on_main(|| {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "front");
        let table = m.push_table(2, 2);
        let mut landscape = m.page_setup();
        landscape.page_width = 960.0;
        landscape.page_height = 480.0;
        m.create_section(
            before(table),
            DocSectionProperties {
                page_setup: landscape,
                ..Default::default()
            },
        )
        .unwrap();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        let count = m.blocks().count();
        index
            .prepare_pages(
                &m,
                &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                &mut pages,
                m.page_setup(),
                None,
                None,
            )
            .unwrap();
        let page = pages.page_for_block(table).unwrap();
        assert!(page > 0);
        assert_eq!(pages.pages()[page].page_setup().page_width, 960.0);
        assert_eq!(m.blocks().count(), count);
    });
}

#[test]
fn atomic_section_and_spacing_clipboard_remap_the_same_original_graph() {
    let mut source = RichDocModel::new();
    source.push_paragraph("before", RichStyle::plain());
    let table = source.push_table(2, 2);
    let end = source.push_paragraph("after", RichStyle::plain());
    assert!(source.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::with_text("Original table source", RichStyle::plain())
    ));
    let row = source.block(1).as_table().unwrap().row_id(1).unwrap();
    let first = source.block(1).as_table().unwrap().row_id(0).unwrap();
    source
        .set_table_spacing(
            table,
            &DocTableSpacing {
                table: Some(9.0),
                rows: vec![(first, 0.0), (row, 3.0)],
                ..Default::default()
            },
        )
        .unwrap();
    source
        .create_section(before(table), DocSectionProperties::default())
        .unwrap();
    assert!(source.move_table_rows(1, 1, 0, 1));
    let slice = source
        .slice_selection(DocSelection {
            caret: before(end),
            anchor: Some(before(table)),
        })
        .unwrap();
    let mut target = RichDocModel::new();
    target.push_paragraph("target", RichStyle::plain());
    target.push_rule();
    let prior_ids = target.blocks().map(|b| b.id()).collect::<Vec<_>>();
    let at = before(target.block(0).id());
    target
        .paste_selection(
            DocSelection {
                caret: at,
                anchor: None,
            },
            &slice,
        )
        .unwrap();
    let copied = target.blocks().find_map(DocBlock::as_table).unwrap();
    let copied_id = copied.id();
    assert!(!prior_ids.contains(&copied_id));
    assert_eq!(
        copied.row_spacing(copied.row_id(0).unwrap()),
        Some((3.0, true))
    );
    assert_eq!(target.sections().len(), 1);
    assert_eq!(target.sections()[0].start, before(copied_id));
    assert_eq!(
        copied.cell_or_default(1, 0).paras[0].text.as_str(),
        "Original table source"
    );
    let source = copied.spacing_source();
    let version = target.version();
    assert!(!target.set_table_spacing(copied_id, &source).unwrap());
    assert_eq!(target.version(), version);
}

// Checks shaped text: the stub paragraph backend (no `skia` feature) does not shape.
#[cfg(feature = "skia")]
#[test]
fn spaced_merged_rows_repeat_only_headers_and_consume_native_body_windows_once() {
    openapp_test_worker::on_main(|| {
        for direction in [Direction::Ltr, Direction::Rtl] {
            let mut m = RichDocModel::new();
            let id = m.push_table(4, 2);
            for row in 0..4 {
                for col in 0..2 {
                    assert!(m.set_table_cell(
                        0,
                        openapp_model::CellAddr::new(row, col),
                        StyledParagraphCell::with_text(
                            format!("row{row} column{col}"),
                            RichStyle::plain()
                        )
                    ));
                }
            }
            let long = StyledParagraphCell {
                paras: (0..14)
                    .map(|n| CellParagraph {
                        text: StyledString::with_text(
                            format!("original native paragraph {n}"),
                            RichStyle::plain(),
                        ),
                        props: Default::default(),
                        formatting: Default::default(),
                    })
                    .collect(),
                ..Default::default()
            };
            assert!(m.set_table_cell(0, openapp_model::CellAddr::new(1, 0), long));
            assert!(m.merge_table_cells(0, openapp_model::CellRect::new(0, 0, 0, 1)));
            assert!(m.merge_table_cells(0, openapp_model::CellRect::new(1, 0, 2, 0)));
            assert!(m.set_table_header_rows(0, 1));
            assert!(m.set_table_row_can_split(0, 0, false));
            m.set_table_spacing(
                id,
                &DocTableSpacing {
                    table: Some(8.0),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(m.restore_table_geometry(
                id,
                &DocTableGeometry {
                    sizing: TableSizing::Fixed,
                    widths: vec![96.0, 192.0],
                    x_offset: 0.0
                }
            ));
            let setup = (crate::PageSetup::default())
                .with_page_width(360.0)
                .with_page_height(160.0)
                .with_margin_top(8.0)
                .with_margin_bottom(8.0)
                .with_margin_left(8.0)
                .with_margin_right(8.0);
            assert!(m.set_page_setup(setup.clone()));
            let mut index = DocLayoutIndex::new();
            index.set_window_direction(direction.into());
            let mut pages = DocPageLayout::new();
            index
                .prepare_pages(
                    &m,
                    &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                    &mut pages,
                    setup,
                    None,
                    None,
                )
                .unwrap();
            assert!(pages.pages().len() > 2);
            let entry = &index.entries()[0];
            let BlockLayoutKind::Table(rows) = &entry.kind else {
                panic!("table")
            };
            let mut expected = std::collections::BTreeSet::new();
            for (row, r) in rows.iter().enumerate().skip(1) {
                for (col, cell) in r.cells.iter().enumerate() {
                    if !cell.is_covered() {
                        for (paragraph, p) in cell.paras.iter().enumerate() {
                            for line in 0..p.shaped.line_count() {
                                expected.insert((row as u32, col as u32, paragraph, line));
                            }
                        }
                    }
                }
            }
            let mut actual = std::collections::BTreeSet::new();
            let mut header_copies = 0;
            let mut partial_bands = 0;
            for page in pages.pages() {
                for slice in &page.slices {
                    let entry = page.prepared_layout(slice).unwrap_or(entry);
                    for row in
                        crate::doc_page_layout::CellRowProjections::fragment(entry, slice).unwrap()
                    {
                        for cell in row.cells() {
                            let face = cell.slot();
                            assert!([
                                face.origin.x,
                                face.origin.y,
                                face.size.width,
                                face.size.height
                            ]
                            .iter()
                            .all(|v| v.is_finite()));
                            assert!(face.size.width >= 0.0 && face.size.height >= 0.0);
                            if cell.addr.row == 0 {
                                header_copies += 1;
                                assert!((face.size.width - 296.0).abs() < 0.01);
                                assert_eq!(cell.source_edges(), (true, true));
                                continue;
                            }
                            if !cell.source_edges().0 {
                                partial_bands += 1;
                                assert_eq!(
                                    face.origin.y, cell.row_top,
                                    "internal cut does not invent a leading spacing band"
                                );
                            }
                            for paragraph in cell.paragraphs() {
                                for line in paragraph.lines {
                                    assert!(
                                        actual.insert((
                                            cell.addr.row,
                                            cell.addr.col,
                                            paragraph.paragraph,
                                            line
                                        )),
                                        "original body window repeated"
                                    );
                                }
                            }
                        }
                    }
                }
            }
            assert!(header_copies > 1 && partial_bands > 0);
            assert_eq!(actual,expected,"all original noncovered body lines survive spacing and merged continuations exactly once");
        }
    });
}
