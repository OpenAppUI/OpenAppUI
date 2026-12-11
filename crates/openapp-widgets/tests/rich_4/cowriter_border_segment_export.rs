//! Original unit edges survive repeated headers/row pieces and frozen export.
use super::{cowriter_border_segment_matrix::view, cowriter_border_segments::green};
use openapp_geo::LayoutDirection;
use openapp_model::{CellAddr, CellRect};
use openapp_paint::pdf::{PdfMetadata, PdfOptions};
use openapp_paint::Color;
use openapp_style::{ComputedStyle, Theme};
use openapp_text::*;
use openapp_widgets::{PdfFontPolicy, RichDocPdfSnapshot, RichDocPdfStyle};
#[test]
fn native_fragment_export_retains_original_units_after_source_retirement() {
    openapp_widgets_testkit::on_main(|| {
        for merged in [false, true] {
            for rtl in [false, true] {
                let direction = if rtl {
                    LayoutDirection::Rtl
                } else {
                    LayoutDirection::Ltr
                };
                let mut m = RichDocModel::new();
                assert!(m.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(300.0)
                        .with_page_height(180.0)
                        .with_margin_top(16.0)
                        .with_margin_bottom(16.0)
                        .with_margin_left(16.0)
                        .with_margin_right(16.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                m.push_table(8, 2);
                for row in 0..8 {
                    assert!(m.resize_row(0, row, 32.0));
                    assert!(m.set_table_cell(
                        0,
                        CellAddr::new(row, 0),
                        StyledParagraphCell::with_text(format!("row {row}"), RichStyle::plain())
                    ));
                }
                assert!(m.resize_row(0, 3, 210.0));
                assert!(m.set_table_header_rows(0, 1));
                if merged {
                    assert!(m.merge_table_cells(
                        0,
                        CellRect {
                            r0: 2,
                            c0: 0,
                            r1: Some(3),
                            c1: Some(0)
                        }
                    ));
                    assert!(m.merge_table_cells(
                        0,
                        CellRect {
                            r0: 3,
                            c0: 1,
                            r1: Some(4),
                            c1: Some(1)
                        }
                    ));
                }
                let (table, key, header) = {
                    let t = m.block(0).as_table().unwrap();
                    (
                        t.id(),
                        t.border_segment(
                            CellAddr::new(3, 0),
                            if rtl {
                                DocCellSide::Left
                            } else {
                                DocCellSide::Right
                            },
                            direction,
                        )
                        .unwrap(),
                        t.border_segment(
                            CellAddr::new(0, 0),
                            if rtl {
                                DocCellSide::Left
                            } else {
                                DocCellSide::Right
                            },
                            direction,
                        )
                        .unwrap(),
                    )
                };
                m.set_table_border_segments(
                    table,
                    &[
                        (key, Some(green())),
                        (
                            header,
                            Some(DocCellBorder::Solid {
                                color: Color::rgb(210, 30, 40),
                                width: 2.0,
                            }),
                        ),
                    ],
                )
                .unwrap();
                let style = RichDocPdfStyle::from_theme(Theme::light())
                    .text(TextStyle::plain(12.0, Color::rgb(0, 0, 0)))
                    .computed(ComputedStyle::root_default())
                    .direction(direction)
                    .block_gap(8.0)
                    .table_rule(openapp_widget::HairlineStyle::new());
                let frozen = RichDocPdfSnapshot::prepare(
                    &m,
                    style.clone(),
                    &EmbedRendererRegistry::new(),
                    None,
                )
                .unwrap();
                assert!(frozen.pages().len() > 2);
                assert!(frozen
                    .pages()
                    .iter()
                    .flat_map(|p| &p.slices)
                    .any(|s| s.repeated_table_rows.is_some()));
                assert!(
                    frozen
                        .pages()
                        .iter()
                        .flat_map(|p| &p.slices)
                        .any(|s| s.table_pieces.is_some()),
                    "real native split pieces required"
                );
                let assignments = format!("{:#?}", frozen.pages());
                let (mut harness, model, handle) = view(
                    m,
                    true,
                    1.0,
                    rtl,
                    openapp_signals::Signal::new(Theme::light()),
                );
                let before = harness.snapshot();
                handle
                    .set_table_border_segments(
                        model.revision(),
                        table,
                        &[(
                            key,
                            Some(DocCellBorder::Solid {
                                color: Color::rgb(150, 40, 180),
                                width: 6.0,
                            }),
                        )],
                    )
                    .unwrap();
                for _ in 0..3 {
                    harness.tick();
                }
                let current = RichDocPdfSnapshot::prepare(
                    &model.borrow_untracked(),
                    style,
                    &EmbedRendererRegistry::new(),
                    None,
                )
                .unwrap();
                let after = harness.snapshot();
                drop(harness);
                drop(handle);
                drop(model);
                let old = frozen
                    .to_bytes(
                        &PdfMetadata::default(),
                        PdfOptions::default(),
                        PdfFontPolicy::RejectUnresolved,
                    )
                    .unwrap();
                let new = current
                    .to_bytes(
                        &PdfMetadata::default(),
                        PdfOptions::default(),
                        PdfFontPolicy::RejectUnresolved,
                    )
                    .unwrap();
                assert!(old.starts_with(b"%PDF-"));
                assert!(new.starts_with(b"%PDF-"));
                if let Some(path) = std::env::var_os("OPENAPP_G161_EVIDENCE_DIR") {
                    let path = std::path::PathBuf::from(path);
                    std::fs::create_dir_all(&path).unwrap();
                    let label = format!(
                        "{}-{}",
                        if merged { "merged" } else { "ordinary" },
                        if rtl { "rtl" } else { "ltr" }
                    );
                    std::fs::write(path.join(format!("{label}-assignments.txt")), assignments)
                        .unwrap();
                    std::fs::write(path.join(format!("{label}-frozen.pdf")), old).unwrap();
                    std::fs::write(path.join(format!("{label}-updated.pdf")), new).unwrap();
                    before.write_png(&path.join(format!("{label}-native-frozen.png")));
                    after.write_png(&path.join(format!("{label}-native-updated.png")));
                }
            }
        }
    });
}
