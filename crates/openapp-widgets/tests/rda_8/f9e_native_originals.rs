//! Prepared after metadata API, before vertical-origin or paint consumers.
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{
    DocCellBorder, DocCellBorders, DocCellProps, DocCellVerticalAlign, RichDocModel, RichStyle,
    SharedRichDocModel, StyledParagraphCell, TABLE_CELL_PADDING,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
type Harness = HeadlessHarness<WidgetApp>;
fn fixture() -> (Harness, SharedRichDocModel, RichDocAreaHandle) {
    openapp_text::install_default_text_model_registry_factory();
    let mut m = RichDocModel::new();
    m.push_table(1, 2);
    assert!(m.resize_row(0, 0, 120.0));
    assert!(m.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("vertical", RichStyle::plain())
    ));
    m.push_paragraph("parked body", RichStyle::plain());
    let m = SharedRichDocModel::new(m);
    let area = rich_doc_area_shared(m.clone()).font_size(16.0);
    let handle = area.handle();
    handle.set_spellcheck(false);
    let h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 300.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    (h, m, handle)
}
fn cell_rect(h: &Harness, column: usize) -> accesskit::Rect {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    tree.nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(0)
                && n.column_index() == Some(column)
        })
        .unwrap()
        .1
        .bounds()
        .unwrap()
}
fn enter(h: &mut Harness, handle: &RichDocAreaHandle) {
    let b = cell_rect(h, 0);
    h.click_at(Point::new((b.x0 + 20.0) as f32, (b.y0 + 12.0) as f32));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
}
fn active_ax_y(h: &Harness) -> f32 {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let root = rt.root().unwrap();
    let arena = rt.arena();
    let surface = arena
        .get(root)
        .unwrap()
        .accessibility_text()
        .expect("actual active original-cell text");
    surface.runs[0]
        .bounds
        .expect("actual native character bounds")[1]
}
fn pixel(h: &mut Harness, p: Point) -> [u8; 4] {
    let frame = h.snapshot();
    let x = p.x.floor() as usize;
    let y = p.y.floor() as usize;
    assert!(x < frame.width() as usize && y < frame.height() as usize);
    let at = (y * frame.width() as usize + x) * 4;
    frame.rgba()[at..at + 4].try_into().unwrap()
}
#[test]
fn actual_tall_cell_center_and_bottom_move_the_native_caret_by_prepared_free_space() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        enter(&mut h, &handle);
        let before = handle.caret_rect_signal().peek().unwrap();
        let cell = cell_rect(&h, 0);
        let free =
            ((cell.y1 - cell.y0) as f32 - 2.0 * TABLE_CELL_PADDING - before.size.height).max(0.0);
        assert!(
            free > 50.0,
            "actual native one-line content must leave meaningful original row space"
        );
        let parked = handle.caret();
        openapp_widgets_testkit::dump(&mut h, "f9e-caret-top-original").unwrap();
        for (align, ratio, name) in [
            (DocCellVerticalAlign::Center, 0.5, "center"),
            (DocCellVerticalAlign::Bottom, 1.0, "bottom"),
        ] {
            assert!(handle
                .set_table_cell_properties(
                    handle.version_signal().peek(),
                    handle.block_id_for_test(0),
                    &[(
                        CellAddr::new(0, 0),
                        DocCellProps::default().with_vertical_align(align)
                    )]
                )
                .is_ok_and(|outcome| outcome.changed));
            h.tick_until_idle();
            assert_eq!(
                m.borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(0, 0)
                    .props
                    .vertical_align,
                align
            );
            let after = handle.caret_rect_signal().peek().unwrap();
            openapp_widgets_testkit::dump(&mut h, &format!("f9e-caret-{name}-original")).unwrap();
            assert!((after.origin.y-before.origin.y-free*ratio).abs()<0.5,"authored cell alignment must move the actual native caret: before={before:?},after={after:?},free={free}");
            assert_eq!(handle.caret(), parked);
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
            );
        }
    });
}
#[test]
fn actual_tall_cell_center_moves_original_accessibility_character_bounds_by_the_same_free_space() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        enter(&mut h, &handle);
        let caret = handle.caret_rect_signal().peek().unwrap();
        let b = cell_rect(&h, 0);
        let free = ((b.y1 - b.y0) as f32 - 2.0 * TABLE_CELL_PADDING - caret.size.height).max(0.0);
        assert!(free > 50.0);
        let before = active_ax_y(&h);
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_vertical_align(DocCellVerticalAlign::Center)
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props
                .vertical_align,
            DocCellVerticalAlign::Center
        );
        let after = active_ax_y(&h);
        openapp_widgets_testkit::dump(&mut h, "f9e-ax-center-original").unwrap();
        assert!((after-before-free*0.5).abs()<0.5,"original active-cell AX bounds must share authored vertical origin: before={before},after={after},free={free}");
    });
}
#[test]
fn original_unselected_empty_cell_fill_reaches_actual_native_pixels() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        let b = cell_rect(&h, 1);
        let sample = Point::new(
            ((b.x0 + b.x1) * 0.5) as f32,
            (b.y0 + (b.y1 - b.y0) * 0.7) as f32,
        );
        let expected = [173, 33, 211, 255];
        assert_ne!(pixel(&mut h, sample), expected);
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 1),
                    DocCellProps::default().with_fill(Some(Color::rgb(173, 33, 211)))
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 1)
                .props
                .fill,
            Some(Color::rgb(173, 33, 211))
        );
        assert_eq!(handle.active_cell(), None);
        let actual = pixel(&mut h, sample);
        openapp_widgets_testkit::dump(&mut h, "f9e-fill-original").unwrap();
        assert_eq!(
            actual, expected,
            "stored authored cell fill must paint inside its actual empty cell"
        );
    });
}
#[test]
fn wider_authored_shared_border_owns_the_actual_physical_native_edge() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        let b = cell_rect(&h, 0);
        let sample = Point::new(b.x1 as f32, ((b.y0 + b.y1) * 0.5) as f32);
        let blue = Color::rgb(13, 67, 221);
        let red = Color::rgb(220, 14, 7);
        assert_ne!(pixel(&mut h, sample), [13, 67, 221, 255]);
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_borders(DocCellBorders::default().with_right(
                        DocCellBorder::Solid {
                            color: red,
                            width: 4.0
                        }
                    ))
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 1),
                    DocCellProps::default().with_borders(DocCellBorders::default().with_left(
                        DocCellBorder::Solid {
                            color: blue,
                            width: 8.0
                        }
                    ))
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 1)
                .props
                .borders
                .left,
            DocCellBorder::Solid {
                color: blue,
                width: 8.0
            }
        );
        let actual = pixel(&mut h, sample);
        openapp_widgets_testkit::dump(&mut h, "f9e-border-original").unwrap();
        assert_eq!(
            actual,
            [13, 67, 221, 255],
            "larger explicit solid must own the shared original-cell edge"
        );
    });
}
#[test]
fn default_cell_property_control_is_version_and_pixel_silent() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        let before = h.snapshot();
        let version = m.revision();
        assert!(!handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(CellAddr::new(0, 1), DocCellProps::default())]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        let after = h.snapshot();
        assert_eq!(m.revision(), version);
        assert_eq!(before.rgba(), after.rgba());
        assert!(!handle.undo());
    });
}

#[path = "f9e_native_consumers.rs"]
mod consumers;

#[test]
fn bottom_alignment_independently_moves_the_actual_native_caret() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        enter(&mut h, &handle);
        let before = handle.caret_rect_signal().peek().unwrap();
        let bounds = cell_rect(&h, 0);
        let free = ((bounds.y1 - bounds.y0) as f32 - 2.0 * TABLE_CELL_PADDING - before.size.height)
            .max(0.0);
        assert!(free > 50.0);
        let parked = handle.caret();
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_vertical_align(DocCellVerticalAlign::Bottom)
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        let after = handle.caret_rect_signal().peek().unwrap();
        openapp_widgets_testkit::dump(&mut h, "f9e-bottom-independent-original").unwrap();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props
                .vertical_align,
            DocCellVerticalAlign::Bottom
        );
        assert!((after.origin.y-before.origin.y-free).abs()<0.5,
            "Bottom must independently move the actual native caret; before={before:?},after={after:?},free={free}");
        assert_eq!(handle.caret(), parked);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
    });
}
#[test]
fn bottom_alignment_hit_inverse_keeps_the_same_original_cell_byte_and_native_click() {
    on_main(|| {
        let (mut h, _m, handle) = fixture();
        enter(&mut h, &handle);
        let bounds = cell_rect(&h, 0);
        let before = handle.caret_rect_signal().peek().unwrap();
        let free = ((bounds.y1 - bounds.y0) as f32 - 2.0 * TABLE_CELL_PADDING - before.size.height)
            .max(0.0);
        assert!(free > 50.0);
        let point = Point::new(
            bounds.x0 as f32 + TABLE_CELL_PADDING + 10.0,
            before.origin.y + before.size.height * 0.5,
        );
        // Queries use the frame published by tick_until_idle; input clicks keep Window points.
        let query_point =
            openapp_geo::space::Point::<openapp_geo::space::Committed>::new(point.x, point.y);
        let offset = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            area.cell_offset_at_point_for_test(0, CellAddr::new(0, 0), query_point)
        };
        assert!(
            offset > 0 && offset < "vertical".len(),
            "the native reference point must be an interior byte, not either clamped edge"
        );
        h.click_at(point);
        h.tick_until_idle();
        let reference = handle.caret_rect_signal().peek().unwrap();
        let parked = handle.caret();
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_vertical_align(DocCellVerticalAlign::Bottom)
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        let translated = Point::new(point.x, point.y + free);
        assert!(translated.y < bounds.y1 as f32 - TABLE_CELL_PADDING);
        let query_translated = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
            translated.x,
            translated.y,
        );
        let after_offset = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let area = (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            assert_eq!(
                area.cell_addr_at_point_for_test(0, query_translated),
                Some(CellAddr::new(0, 0))
            );
            area.cell_offset_at_point_for_test(0, CellAddr::new(0, 0), query_translated)
        };
        openapp_widgets_testkit::dump(&mut h, "f9e-bottom-inverse-original").unwrap();
        assert_eq!(after_offset,offset,"hit testing must invert the authored original-cell origin instead of clamping to the cell text end");
        h.click_at(translated);
        h.tick_until_idle();
        let after = handle.caret_rect_signal().peek().unwrap();
        assert!((after.origin.x - reference.origin.x).abs() < 0.5);
        assert!((after.origin.y - reference.origin.y - free).abs() < 0.5);
        assert_eq!(handle.caret(), parked);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
    });
}

#[path = "f9e_alignment_debt_native_originals.rs"]
mod alignment_debt;

#[path = "f9e_alignment_current_native.rs"]
mod current_alignment;
