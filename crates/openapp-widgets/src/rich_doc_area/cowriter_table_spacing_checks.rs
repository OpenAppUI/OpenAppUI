//! Native property and history controls and shared prepared border controls.
use super::*;
use openapp_text::{
    DocTableBorderDefaults, DocTableEdgeBorders, DocTableGeometry, DocTableSpacing,
};
#[test]
fn spacing_property_command_preserves_pending_and_redo_and_refuses_borrowed() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let table = m.push_table(2, 2);
        let shared = openapp_text::SharedRichDocModel::new(m);
        let handle = rich_doc_area_shared(shared.clone()).handle();
        handle
            .edit_characters(
                shared.revision(),
                openapp_text::RunEdit::FontSize(Some(31.0)),
            )
            .unwrap();
        let pending = handle.pending_format.borrow().clone();
        let state = handle.edit_state();
        let source = {
            let mut sync_fixture = DocTableSpacing::default();
            sync_fixture.table = Some(12.0);
            sync_fixture
        };
        assert!(
            handle
                .set_table_spacing(shared.revision(), table, &source)
                .unwrap()
                .changed
        );
        assert!(*handle.pending_format.borrow() == pending);
        assert_eq!(handle.edit_state(), state);
        assert!(handle.undo());
        let revision = shared.revision();
        assert!(
            !handle
                .set_table_spacing(revision, table, &DocTableSpacing::default())
                .unwrap()
                .changed
        );
        assert!(handle.redo());
        assert_eq!(
            shared
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .spacing_source(),
            source
        );
        let revision = shared.revision();
        let hold = shared.borrow_mut();
        assert!(handle
            .set_table_spacing(revision, table, &DocTableSpacing::default())
            .is_err());
        drop(hold);
        assert_eq!(shared.revision(), revision);
        assert!(*handle.pending_format.borrow() == pending);
        assert!(handle
            .set_table_spacing(0, table, &DocTableSpacing::default())
            .is_err());
        assert_eq!(shared.revision(), revision);
    });
}
#[cfg(feature = "skia")]
#[test]
fn separated_cell_faces_and_table_outline_share_native_border_ink() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        let table = m.push_table(2, 2);
        let red = Color::rgb(220, 20, 20);
        let blue = Color::rgb(20, 20, 220);
        let outer = openapp_text::DocCellBorder::Solid {
            color: blue,
            width: 2.0,
        };
        let cell_border = openapp_text::DocCellBorder::Solid {
            color: red,
            width: 1.0,
        };
        m.set_table_border_fallback(
            table,
            Some(DocTableBorderDefaults::Edges({
                let mut sync_fixture = DocTableEdgeBorders::default();
                sync_fixture.top = outer;
                sync_fixture.right = outer;
                sync_fixture.bottom = outer;
                sync_fixture.left = outer;
                sync_fixture
            })),
        )
        .unwrap();
        let mut cell =
            openapp_text::StyledParagraphCell::with_text("native cell", RichStyle::plain());
        cell.props.borders = {
            let mut sync_fixture = openapp_text::DocCellBorders::default();
            sync_fixture.top = cell_border;
            sync_fixture.right = cell_border;
            sync_fixture.bottom = cell_border;
            sync_fixture.left = cell_border;
            sync_fixture
        };
        assert!(m.set_table_cell(0, CellAddr::new(0, 0), cell));
        m.set_table_spacing(table, &{
            let mut sync_fixture = DocTableSpacing::default();
            sync_fixture.table = Some(12.0);
            sync_fixture
        })
        .unwrap();
        assert!(m.restore_table_geometry(
            table,
            &DocTableGeometry::new(openapp_text::TableSizing::Fixed, vec![96.0, 192.0], -12.5)
        ));
        let mut index = DocLayoutIndex::new();
        index.relayout(&m, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 600.0);
        let layout = &index.entries()[0];
        let capture = PreparedTableFragment::capture(
            layout,
            None,
            Point::new(0.0, 0.0),
            1.0,
            Rect::new(-20.0, 0.0, 700.0, 500.0),
            openapp_geo::LayoutDirection::Ltr,
            (m.version(), None, None),
        )
        .unwrap();
        let faces = capture.cells();
        assert_eq!(faces.len(), 4);
        assert!(faces[0].rect.origin.x > capture.rect.origin.x);
        let ink = capture.border_ink(Color::rgb(0, 0, 0));
        assert!(ink
            .iter()
            .any(|edge| matches!(edge,PreparedTableBorder::Fill{color,..}if *color==red)));
        assert!(ink
            .iter()
            .any(|edge| matches!(edge,PreparedTableBorder::Fill{color,..}if *color==blue)));
        assert_eq!(
            capture.border_ink(Color::rgb(0, 0, 0)),
            ink,
            "immutable receipt replays exactly without a live model"
        );
    });
}

#[cfg(feature = "skia")]
#[test]
fn signed_table_margin_admission_reuses_native_clip_and_rejects_spacing_gaps() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = RichDocModel::new();
        let table = m.push_table(1, 2);
        assert!(m.restore_table_geometry(
            table,
            &DocTableGeometry::new(openapp_text::TableSizing::Fixed, vec![96.0, 192.0], -12.5)
        ));
        let mut index = DocLayoutIndex::new();
        index.relayout(&m, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 400.0);
        let entry = &index.entries()[0];
        let setup = (openapp_text::PageSetup::default())
            .with_page_width(500.0)
            .with_margin_left(50.0)
            .with_margin_right(50.0);
        let column = Rect::<Local>::new(50.0, 20.0, 400.0, 100.0);
        let clip = super::content::table_fragment_clip(column, setup, 0, 1.0, entry);
        assert!((clip.origin.x - 37.5).abs() < 0.01);
        assert!((clip.origin.x + clip.size.width - 450.0).abs() < 0.01);
        m.set_table_spacing(table, &{
            let mut sync_fixture = DocTableSpacing::default();
            sync_fixture.table = Some(12.0);
            sync_fixture
        })
        .unwrap();
        index.relayout(&m, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 400.0);
        let entry = &index.entries()[0];
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            panic!("table")
        };
        let tx = DocViewTransform::<Local>::new(Rect::new(0.0, 0.0, 500.0, 300.0), 0.0);
        let face = rows[0].cells[0].face_rect(rows[0].top, rows[0].height, (true, true));
        let hit = tx.entry_rect_to_view(entry, face);
        assert_eq!(
            tx.cell_addr(
                entry,
                Point::new(
                    hit.origin.x + hit.size.width / 2.0,
                    hit.origin.y + hit.size.height / 2.0
                ),
                openapp_geo::LayoutDirection::Ltr
            ),
            Some(CellAddr::new(0, 0))
        );
        let gap =
            tx.entry_rect_to_view(entry, Rect::new(rows[0].cells[0].x, rows[0].top, 0.0, 0.0));
        assert_eq!(
            tx.cell_addr(entry, gap.origin, openapp_geo::LayoutDirection::Ltr),
            None
        );
    });
}
#[cfg(feature = "skia")]
#[test]
fn spacing_command_refuses_real_ime_before_source_or_history_publication() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::{Sizable as _, WidgetApp};
        openapp_text::install_default_text_model_registry_factory();
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let table = m.push_table(1, 1);
        let shared = openapp_text::SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(shared.clone()).height(260.0);
        let handle = area.handle();
        let app = WidgetApp::new_once(move || WidgetApp::root(area));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 350.0,
        })
        .install(app);
        h.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        h.tick_until_idle();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((2, 2)),
        });
        h.tick_until_idle();
        assert!(handle.preedit.is_active());
        let state = handle.edit_state();
        let history = handle.history_checkpoint();
        let revision = shared.revision();
        let source = shared.borrow_untracked().full_text();
        assert!(handle
            .set_table_spacing(revision, table, &{
                let mut sync_fixture = DocTableSpacing::default();
                sync_fixture.table = Some(12.0);
                sync_fixture
            })
            .is_err());
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.history_checkpoint(), history);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(shared.borrow_untracked().full_text(), source);
        assert!(handle.preedit.is_active());
        h.commit("你");
        h.tick_until_idle();
        assert!(shared.borrow_untracked().full_text().contains('你'));
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), source);
        openapp_widgets_testkit::dump(&mut h, "g220-real-ime-spacing-refusal").unwrap();
    });
}

#[cfg(feature = "pdf")]
#[test]
fn physical_spacing_and_table_first_sections_use_the_same_immutable_pdf_preparation() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::pdf::{PdfMetadata, PdfOptions};
        use std::path::PathBuf;
        let out = std::env::var_os("OPENAPP_DUMP_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!("g220-pdf-{}", std::process::id()))
            });
        std::fs::create_dir_all(&out).unwrap();
        for direction in [
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::LayoutDirection::Rtl,
        ] {
            for inside in [false, true] {
                let mut m = RichDocModel::new();
                assert!(m.set_page_setup(
                    (openapp_text::PageSetup::default())
                        .with_page_width(400.0)
                        .with_page_height(300.0)
                        .with_margin_left(40.0)
                        .with_margin_right(40.0)
                        .with_margin_top(40.0)
                        .with_margin_bottom(40.0)
                ));
                m.push_paragraph("Portrait introduction", RichStyle::plain());
                let table = m.push_table(4, 2);
                let red = openapp_text::DocCellBorder::Solid {
                    color: Color::rgb(220, 20, 20),
                    width: 1.0,
                };
                let blue = openapp_text::DocCellBorder::Solid {
                    color: Color::rgb(20, 20, 220),
                    width: 2.0,
                };
                m.set_table_border_fallback(
                    table,
                    Some(DocTableBorderDefaults::Edges({
                        let mut sync_fixture = DocTableEdgeBorders::default();
                        sync_fixture.top = blue;
                        sync_fixture.right = blue;
                        sync_fixture.bottom = blue;
                        sync_fixture.left = blue;
                        sync_fixture
                    })),
                )
                .unwrap();
                for row in 0..4 {
                    for col in 0..2 {
                        let mut cell = openapp_text::StyledParagraphCell::with_text(
                            format!("R{row}C{col} native source"),
                            RichStyle::plain(),
                        );
                        cell.props.borders = {
                            let mut sync_fixture = openapp_text::DocCellBorders::default();
                            sync_fixture.top = red;
                            sync_fixture.right = red;
                            sync_fixture.bottom = red;
                            sync_fixture.left = red;
                            sync_fixture
                        };
                        assert!(m.set_table_cell(1, CellAddr::new(row, col), cell));
                    }
                }
                let row_ids = (0..4)
                    .map(|row| m.block(1).as_table().unwrap().row_id(row).unwrap())
                    .collect::<Vec<_>>();
                let spacing = if inside {
                    {
                        let mut sync_fixture = DocTableSpacing::default();
                        sync_fixture.rows = row_ids.into_iter().map(|row| (row, 8.0)).collect();
                        sync_fixture
                    }
                } else {
                    {
                        let mut sync_fixture = DocTableSpacing::default();
                        sync_fixture.table = Some(12.0);
                        sync_fixture
                    }
                };
                m.set_table_spacing(table, &spacing).unwrap();
                assert!(m.restore_table_geometry(
                    table,
                    &DocTableGeometry::new(
                        openapp_text::TableSizing::Fixed,
                        vec![96.0, 192.0],
                        -12.5
                    )
                ));
                let landscape = (openapp_text::PageSetup::default())
                    .with_page_width(600.0)
                    .with_page_height(240.0)
                    .with_margin_left(40.0)
                    .with_margin_right(40.0)
                    .with_margin_top(40.0)
                    .with_margin_bottom(40.0);
                m.create_section(
                    openapp_text::DocAddress::Document {
                        block: table,
                        pos: BytePos(0),
                        affinity: openapp_text::Affinity::Downstream,
                    },
                    {
                        let mut sync_fixture = openapp_text::DocSectionProperties::default();
                        sync_fixture.page_setup = landscape;
                        sync_fixture
                    },
                )
                .unwrap();
                let style = RichDocPdfStyle {
                    page_numbers: None,
                    text: TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
                    computed: openapp_style::ComputedStyle::root_default(),
                    theme: openapp_style::Theme::light(),
                    direction,
                    field_labels: Default::default(),
                    block_gap: 8.0,
                    table_rule: openapp_widget::HairlineStyle::new(),
                };
                let version = m.version();
                let snapshot =
                    RichDocPdfSnapshot::prepare(&m, style, &EmbedRendererRegistry::new(), None)
                        .unwrap()
                        .with_points_per_unit(0.75)
                        .unwrap();
                assert!(snapshot.pages().len() >= 2);
                assert_eq!(m.version(), version);
                let count = m.blocks().count();
                assert_eq!(count, 2, "no synthetic section paragraph");
                let expected = snapshot
                    .pages()
                    .iter()
                    .map(|page| {
                        vec![
                            page.page_setup().page_width * 0.75,
                            page.page_setup().page_height * 0.75,
                        ]
                    })
                    .collect::<Vec<_>>();
                let label = format!(
                    "g220-{}-{}",
                    if inside { "row" } else { "table" },
                    if direction == openapp_geo::LayoutDirection::Ltr {
                        "ltr"
                    } else {
                        "rtl"
                    }
                );
                // The writer owns immutable accepted source/resources after the model drops.
                drop(m);
                let bytes = snapshot
                    .to_bytes(
                        &{
                            let mut sync_fixture = PdfMetadata::default();
                            sync_fixture.title = label.clone();
                            sync_fixture
                        },
                        PdfOptions::default(),
                        PdfFontPolicy::RejectUnresolved,
                    )
                    .unwrap();
                assert!(bytes.starts_with(b"%PDF-"));
                std::fs::write(out.join(format!("{label}.pdf")), bytes).unwrap();
                std::fs::write(out.join(format!("{label}-expected.json")),serde_json::to_vec_pretty(&serde_json::json!({"page_sizes":expected,"native_points_per_unit":0.75,"signed_offset":-12.5,"direct_row":inside,"direction":format!("{direction:?}")})).unwrap()).unwrap();
            }
        }
    });
}
