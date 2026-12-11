//! G161: native original unit edges, no opposing cell writes or app painter.
use openapp_geo::LayoutDirection;
use openapp_model::{CellAddr, CellRect};
use openapp_paint::Color;
use openapp_platform::{
    headless::{Frame, HeadlessHarness},
    WindowId,
};
use openapp_text::*;
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
type Harness = HeadlessHarness<WidgetApp>;
fn red() -> DocCellBorder {
    DocCellBorder::Solid {
        color: Color::rgb(210, 30, 40),
        width: 2.0,
    }
}
fn blue() -> DocCellBorder {
    DocCellBorder::Solid {
        color: Color::rgb(30, 60, 200),
        width: 2.0,
    }
}
pub(super) fn green() -> DocCellBorder {
    DocCellBorder::Solid {
        color: Color::rgb(30, 180, 60),
        width: 6.0,
    }
}
fn model() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_table(3, 2);
    for row in 0..3 {
        assert!(m.resize_row(0, row, 32.0));
    }
    m
}
fn mount(raw: RichDocModel) -> (Harness, SharedRichDocModel, RichDocAreaHandle) {
    let model = SharedRichDocModel::new(raw);
    let area = rich_doc_area_shared(model.clone()).font_size(12.0);
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 500.0,
        height: 240.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    for _ in 0..3 {
        h.tick();
    }
    (h, model, handle)
}
pub(super) fn bounds(h: &Harness, row: usize, col: usize) -> accesskit::Rect {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    tree.nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::Cell
                && node.row_index() == Some(row)
                && node.column_index() == Some(col)
        })
        .unwrap()
        .1
        .bounds()
        .unwrap()
}
pub(super) fn pixel(frame: &Frame, x: f64, y: f64) -> [u8; 4] {
    frame.pixel(x.round() as u32, y.round() as u32)
}
fn original_cells(m: &SharedRichDocModel) -> Vec<(String, DocCellProps)> {
    let m = m.borrow_untracked();
    let t = m.block(0).as_table().unwrap();
    (0..3)
        .flat_map(|row| {
            (0..2).map(move |col| {
                let c = t.cell_or_default(row, col);
                (c.flat_text(), c.props)
            })
        })
        .collect()
}
#[test]
fn canonical_unit_keys_share_one_source_policy_and_preserve_explicit_theme_intent() {
    let mut m = model();
    let t = m.block(0).as_table().unwrap();
    let table = t.id();
    let key = t
        .border_segment(
            CellAddr::new(1, 0),
            DocCellSide::Right,
            LayoutDirection::Ltr,
        )
        .unwrap();
    assert_eq!(
        Some(key),
        t.border_segment(CellAddr::new(1, 1), DocCellSide::Left, LayoutDirection::Ltr)
    );
    assert_eq!(
        Some(key),
        t.border_segment(CellAddr::new(1, 0), DocCellSide::Left, LayoutDirection::Rtl)
    );
    assert_eq!(
        m.set_table_border_segments(table, &[(key, Some(green()))]),
        Ok(true)
    );
    assert_eq!(
        m.block(0).as_table().unwrap().border_segment_policy(&key),
        Some(green())
    );
    assert_eq!(m.block(0).as_table().unwrap().border_segments().len(), 1);
    let revision = m.version();
    assert_eq!(
        m.set_table_border_segments(table, &[(key, Some(green()))]),
        Ok(false)
    );
    assert_eq!(m.version(), revision);
    assert_eq!(
        m.set_table_border_segments(table, &[(key, Some(DocCellBorder::Inherit))]),
        Ok(true)
    );
    assert_eq!(
        m.block(0).as_table().unwrap().border_segment_policy(&key),
        Some(DocCellBorder::Inherit)
    );
    assert_eq!(m.set_table_border_segments(table, &[(key, None)]), Ok(true));
    let revision = m.version();
    assert_eq!(
        m.set_table_border_segments(table, &[(key, None)]),
        Ok(false)
    );
    assert_eq!(m.version(), revision);
    assert!(m.block(0).as_table().unwrap().border_segments().is_empty());
}
#[test]
fn segment_batches_validate_every_original_axis_and_width_before_any_publication() {
    let mut m = model();
    let t = m.block(0).as_table().unwrap();
    let table = t.id();
    let key = t
        .border_segment(
            CellAddr::new(1, 0),
            DocCellSide::Right,
            LayoutDirection::Ltr,
        )
        .unwrap();
    let column = t.col_id(0).unwrap();
    m.push_table(1, 1);
    let foreign = m.block(1).as_table().unwrap().row_id(0).unwrap();
    let invalid = DocTableBorderSegment::Horizontal {
        row: DocTableBoundary::Before(foreign),
        column,
    };
    let revision = m.version();
    assert_eq!(
        m.set_table_border_segments(table, &[(key, Some(green())), (invalid, Some(blue()))]),
        Err(DocStyleError::InvalidSelection)
    );
    assert_eq!(m.version(), revision);
    assert!(m.block(0).as_table().unwrap().border_segments().is_empty());
    assert_eq!(
        m.set_table_border_segments(
            table,
            &[
                (key, Some(green())),
                (
                    key,
                    Some(DocCellBorder::Solid {
                        color: Color::rgb(0, 0, 0),
                        width: f32::NAN
                    })
                )
            ]
        ),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(m.version(), revision);
    assert_eq!(
        m.set_table_border_segments(table, &[(key, Some(red())), (key, None)]),
        Ok(false),
        "net no-op batch adds no phantom version"
    );
    assert_eq!(m.version(), revision);
}
#[test]
fn staggered_merged_middle_changes_alone_and_native_undo_retains_every_original() {
    openapp_widgets_testkit::on_main(|| {
        let mut m = model();
        for (row, col, text) in [
            (0, 0, "left"),
            (1, 1, "right"),
            (1, 0, "covered left"),
            (2, 1, "covered right"),
        ] {
            assert!(m.set_table_cell(
                0,
                CellAddr::new(row, col),
                StyledParagraphCell::with_text(text, RichStyle::plain())
            ));
        }
        assert!(m.set_table_cell_props(
            0,
            CellAddr::new(0, 0),
            DocCellProps::default().with_borders(DocCellBorders::default().with_right(red()))
        ));
        assert!(m.set_table_cell_props(
            0,
            CellAddr::new(1, 1),
            DocCellProps::default().with_borders(DocCellBorders::default().with_left(blue()))
        ));
        assert!(m.merge_table_cells(
            0,
            CellRect {
                r0: 0,
                c0: 0,
                r1: Some(1),
                c1: Some(0)
            }
        ));
        assert!(m.merge_table_cells(
            0,
            CellRect {
                r0: 1,
                c0: 1,
                r1: Some(2),
                c1: Some(1)
            }
        ));
        let (mut h, model, handle) = mount(m);
        let a = bounds(&h, 0, 0);
        let b = bounds(&h, 1, 1);
        let x = a.x1;
        let ys = [
            (a.y0 + b.y0) / 2.0,
            (b.y0 + a.y1) / 2.0,
            (a.y1 + b.y1) / 2.0,
        ];
        let before = h.snapshot();
        let originals = original_cells(&model);
        assert_eq!(pixel(&before, x, ys[0]), [210, 30, 40, 255]);
        assert_eq!(pixel(&before, x, ys[2]), [30, 60, 200, 255]);
        let (table, key) = {
            let m = model.borrow_untracked();
            let t = m.block(0).as_table().unwrap();
            (
                t.id(),
                t.border_segment(
                    CellAddr::new(1, 0),
                    DocCellSide::Right,
                    LayoutDirection::Ltr,
                )
                .unwrap(),
            )
        };
        assert!(
            handle
                .set_table_border_segments(model.revision(), table, &[(key, Some(green()))])
                .unwrap()
                .changed
        );
        for _ in 0..3 {
            h.tick();
        }
        let after = h.snapshot();
        assert_eq!(pixel(&after, x, ys[1]), [30, 180, 60, 255]);
        assert_eq!(pixel(&after, x, ys[0]), pixel(&before, x, ys[0]));
        assert_eq!(pixel(&after, x, ys[2]), pixel(&before, x, ys[2]));
        assert_eq!(original_cells(&model), originals);
        if let Some(path) = std::env::var_os("OPENAPP_G161_EVIDENCE_DIR") {
            let path = std::path::PathBuf::from(path);
            std::fs::create_dir_all(&path).unwrap();
            before.write_png(&path.join("staggered-before.png"));
            after.write_png(&path.join("staggered-after.png"));
        }
        assert!(handle.undo());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(h.snapshot().rgba(), before.rgba());
        assert_eq!(original_cells(&model), originals);
        assert!(handle.redo());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(h.snapshot().rgba(), after.rgba());
        assert!(!handle.redo());
    });
}
#[test]
fn ordinary_unit_override_does_not_change_any_pixel_outside_the_requested_edge() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, model, handle) = mount(model());
        let cell = bounds(&h, 1, 0);
        let before = h.snapshot();
        let (table, key) = {
            let m = model.borrow_untracked();
            let t = m.block(0).as_table().unwrap();
            (
                t.id(),
                t.border_segment(
                    CellAddr::new(1, 0),
                    DocCellSide::Right,
                    LayoutDirection::Ltr,
                )
                .unwrap(),
            )
        };
        handle
            .set_table_border_segments(model.revision(), table, &[(key, Some(green()))])
            .unwrap();
        for _ in 0..3 {
            h.tick();
        }
        let after = h.snapshot();
        assert_eq!(
            pixel(&after, cell.x1, (cell.y0 + cell.y1) / 2.0),
            [30, 180, 60, 255]
        );
        let width = before.width() as usize;
        let mut changed = 0;
        for (index, (a, b)) in before
            .rgba()
            .chunks_exact(4)
            .zip(after.rgba().chunks_exact(4))
            .enumerate()
        {
            if a != b {
                changed += 1;
                let x = (index % width) as f64 + 0.5;
                let y = (index / width) as f64 + 0.5;
                assert!(
                    (x - cell.x1).abs() <= 4.0 && y >= cell.y0 - 2.0 && y <= cell.y1 + 2.0,
                    "unrequested pixel changed at {x},{y}"
                );
            }
        }
        assert!(changed > 80);
        assert!(handle.undo());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(h.snapshot().rgba(), before.rgba());
    });
}
