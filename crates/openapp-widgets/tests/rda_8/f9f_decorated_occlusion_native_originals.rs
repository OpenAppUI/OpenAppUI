//! Existing native cell fill/object paint-order originals; child of interaction.
use super::*;
fn native_pixel(h: &mut HeadlessHarness<WidgetApp>, point: Point) -> [u8; 4] {
    let frame = h.snapshot();
    let x = point.x.floor() as usize;
    let y = point.y.floor() as usize;
    let offset = (y * frame.width() as usize + x) * 4;
    frame.rgba()[offset..offset + 4].try_into().unwrap()
}
fn spill_fixture() -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    Recorder,
    ObjectId,
    Point,
) {
    let (mut h, model, handle, recorder, id, _) = fixture(false);
    assert!(model
        .borrow_mut()
        .set_table_columns_px(0, &[60.0, 300.0], 0.0));
    h.tick_until_idle();
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let later = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == accesskit::Role::Cell
                && node.row_index() == Some(0)
                && node.column_index() == Some(1)
        })
        .unwrap()
        .1
        .bounds()
        .unwrap();
    let frame = h.snapshot();
    let point = frame
        .rgba()
        .chunks_exact(4)
        .enumerate()
        .find_map(|(index, pixel)| {
            let x = (index % frame.width() as usize) as f32;
            let y = (index / frame.width() as usize) as f32;
            (pixel == [170, 31, 223, 255]
                && x > later.x0 as f32 + 2.0
                && x < later.x1 as f32 - 2.0
                && y > later.y0 as f32 + 2.0
                && y < later.y1 as f32 - 2.0)
                .then_some(Point::new(x, y))
        })
        .expect("actual object ink spills inside the later original cell before authored fill");
    h.mouse_move(point);
    h.tick_until_idle();
    assert_eq!(recorder.hover.target().unwrap().object, Some(id));
    assert_eq!(recorder.handles.get(), 0);
    (h, model, handle, recorder, id, point)
}
#[test]
fn actual_opaque_later_cell_fill_hides_original_object_ink_and_its_hover_target() {
    on_main(|| {
        let (mut h, model, handle, recorder, id, point) = spill_fixture();
        let fill = Color::rgb(21, 177, 83);
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 1),
                    openapp_text::DocCellProps::default().with_fill(Some(fill))
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        assert_eq!(
            native_pixel(&mut h, point),
            [21, 177, 83, 255],
            "actual opaque later fill covers the earlier full native placeholder"
        );
        let before = recorder.measures.get();
        h.mouse_move(point);
        h.tick_until_idle();
        let target = recorder
            .hover
            .target()
            .expect("actual later original cell remains discoverable");
        crate::common::dump(&mut h, "f9f-native-opaque-cell-object-occlusion").unwrap();
        assert_eq!(target.object,None,"native object hover must respect the actual later opaque cell fill which hides its ink");
        assert_eq!(target.cell, Some(CellAddr::new(0, 1)));
        assert_eq!(recorder.measures.get(), before);
        assert_eq!(recorder.handles.get(), 0);
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .text
                .objects()
                .next()
                .unwrap()
                .0,
            id,
            "occlusion preserves original object/source identity"
        );
    });
}
#[test]
fn actual_transparent_later_cell_fill_keeps_original_spill_ink_and_hover_discoverable() {
    on_main(|| {
        let (mut h, model, handle, recorder, id, point) = spill_fixture();
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 1),
                    openapp_text::DocCellProps::default()
                        .with_fill(Some(Color::rgba(21, 177, 83, 0)))
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        assert_eq!(native_pixel(&mut h, point), [170, 31, 223, 255]);
        let before = recorder.measures.get();
        h.mouse_move(point);
        h.tick_until_idle();
        let target = recorder.hover.target().unwrap();
        crate::common::dump(&mut h, "f9f-native-transparent-cell-object-spill").unwrap();
        assert_eq!(target.object, Some(id));
        assert_eq!(target.cell, Some(CellAddr::new(0, 0)));
        assert_eq!(recorder.measures.get(), before);
        assert_eq!(recorder.handles.get(), 0);
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .text
                .objects()
                .next()
                .unwrap()
                .0,
            id
        );
    });
}
