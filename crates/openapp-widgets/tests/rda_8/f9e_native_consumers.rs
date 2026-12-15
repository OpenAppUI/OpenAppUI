//! Private child of the unchanged native originals; proposed after paint grant.
use super::*;
use openapp_geo::LayoutDirection;

fn border(width: f32, color: Color) -> DocCellBorder {
    DocCellBorder::Solid { color, width }
}
#[test]
fn physical_shared_edge_ties_and_none_precedence_follow_actual_ltr_and_rtl_cells() {
    on_main(|| {
        for rtl in [false, true] {
            let (mut h, m, handle) = fixture();
            h.app_mut().set_layout_direction(
                WindowId::MAIN,
                if rtl {
                    LayoutDirection::Rtl
                } else {
                    LayoutDirection::Ltr
                },
            );
            h.tick_until_idle();
            let a = cell_rect(&h, 0);
            let b = cell_rect(&h, 1);
            let left = usize::from(a.x0 > b.x0);
            let right = 1 - left;
            let left_box = cell_rect(&h, left);
            let sample = Point::new(
                left_box.x1 as f32,
                ((left_box.y0 + left_box.y1) * 0.5) as f32,
            );
            let red = Color::rgb(220, 14, 7);
            let blue = Color::rgb(13, 67, 221);
            for (first, second, expected) in [
                (border(6.0, red), border(6.0, blue), [220, 14, 7, 255]),
                (border(6.0, red), border(8.0, blue), [13, 67, 221, 255]),
                (
                    DocCellBorder::Inherit,
                    DocCellBorder::None,
                    [255, 255, 255, 255],
                ),
                (DocCellBorder::None, border(6.0, blue), [13, 67, 221, 255]),
                (border(6.0, red), DocCellBorder::None, [220, 14, 7, 255]),
            ] {
                let _ = handle
                    .set_table_cell_properties(
                        handle.version_signal().peek(),
                        handle.block_id_for_test(0),
                        &[(
                            CellAddr::new(0, left as u32),
                            DocCellProps::default()
                                .with_borders(DocCellBorders::default().with_right(first)),
                        )],
                    )
                    .is_ok_and(|outcome| outcome.changed);
                let _ = handle
                    .set_table_cell_properties(
                        handle.version_signal().peek(),
                        handle.block_id_for_test(0),
                        &[(
                            CellAddr::new(0, right as u32),
                            DocCellProps::default()
                                .with_borders(DocCellBorders::default().with_left(second)),
                        )],
                    )
                    .is_ok_and(|outcome| outcome.changed);
                h.tick_until_idle();
                assert_eq!(
                    m.borrow_untracked()
                        .block(0)
                        .as_table()
                        .unwrap()
                        .cell_or_default(0, left as u32)
                        .props
                        .borders
                        .right,
                    first
                );
                assert_eq!(
                    m.borrow_untracked()
                        .block(0)
                        .as_table()
                        .unwrap()
                        .cell_or_default(0, right as u32)
                        .props
                        .borders
                        .left,
                    second
                );
                assert_eq!(
                    pixel(&mut h, sample),
                    expected,
                    "actual physical shared edge; rtl={rtl},first={first:?},second={second:?}"
                );
                assert_eq!(m.borrow_untracked().block(0).as_table().unwrap().rows(), 1);
            }
            openapp_widgets_testkit::dump(&mut h, &format!("f9e-physical-edge-rtl{rtl}")).unwrap();
        }
    });
}
#[test]
fn four_authored_outer_sides_paint_inside_unchanged_native_cell_allocations() {
    on_main(|| {
        let (mut h, _m, handle) = fixture();
        let a = cell_rect(&h, 0);
        let b = cell_rect(&h, 1);
        let red = Color::rgb(220, 14, 7);
        let blue = Color::rgb(13, 67, 221);
        let green = Color::rgb(17, 181, 61);
        let magenta = Color::rgb(173, 33, 211);
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_borders(
                        DocCellBorders::default()
                            .with_top(border(4.0, green))
                            .with_bottom(border(4.0, magenta))
                            .with_left(border(4.0, red))
                    )
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 1),
                    DocCellProps::default()
                        .with_borders(DocCellBorders::default().with_right(border(4.0, blue)))
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        assert_eq!(cell_rect(&h, 0), a);
        assert_eq!(cell_rect(&h, 1), b);
        for (sample, expected) in [
            (
                Point::new(((a.x0 + a.x1) * 0.5) as f32, (a.y0 + 1.0) as f32),
                [17, 181, 61, 255],
            ),
            (
                Point::new(((a.x0 + a.x1) * 0.5) as f32, (a.y1 - 1.0) as f32),
                [173, 33, 211, 255],
            ),
            (
                Point::new((a.x0 + 1.0) as f32, ((a.y0 + a.y1) * 0.5) as f32),
                [220, 14, 7, 255],
            ),
            (
                Point::new((b.x1 - 1.0) as f32, ((b.y0 + b.y1) * 0.5) as f32),
                [13, 67, 221, 255],
            ),
        ] {
            assert_eq!(pixel(&mut h, sample), expected);
        }
        openapp_widgets_testkit::dump(&mut h, "f9e-four-outer-sides").unwrap();
    });
}
#[test]
fn authored_fill_stays_below_native_text_and_existing_active_cell_selection() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        let fill = Color::rgb(173, 33, 211);
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_fill(Some(fill))
                )]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        let b = cell_rect(&h, 0);
        let sample = Point::new(
            ((b.x0 + b.x1) * 0.5) as f32,
            (b.y0 + (b.y1 - b.y0) * 0.7) as f32,
        );
        assert_eq!(pixel(&mut h, sample), [173, 33, 211, 255]);
        let frame = h.snapshot();
        let black = frame
            .rgba()
            .chunks_exact(4)
            .enumerate()
            .filter(|(n, p)| {
                let x = (n % (frame.width() as usize)) as f64;
                let y = (n / (frame.width() as usize)) as f64;
                x > b.x0
                    && x < b.x0 + 120.0
                    && y > b.y0
                    && y < b.y0 + 40.0
                    && p[0] < 60
                    && p[1] < 60
                    && p[2] < 60
            })
            .count();
        assert!(
            black > 15,
            "actual original text ink survives above authored fill"
        );
        h.click_at(sample);
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        assert_ne!(
            pixel(&mut h, sample),
            [173, 33, 211, 255],
            "existing active-cell selection paints above authored fill"
        );
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .props
                .fill,
            Some(fill)
        );
        openapp_widgets_testkit::dump(&mut h, "f9e-fill-selection-layering").unwrap();
    });
}
#[test]
fn same_normalized_authored_fill_keeps_the_actual_native_frame_and_revision() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        let props = DocCellProps::default().with_fill(Some(Color::rgb(173, 33, 211)));
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(CellAddr::new(0, 1), props)]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        let before = h.snapshot();
        let version = m.revision();
        assert!(!handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(CellAddr::new(0, 1), props)]
            )
            .is_ok_and(|outcome| outcome.changed));
        h.tick_until_idle();
        let after = h.snapshot();
        assert_eq!(m.revision(), version);
        assert_eq!(before.rgba(), after.rgba());
        assert_eq!(handle.active_cell(), None);
    });
}
#[test]
fn paged_authored_fill_and_shared_width_use_actual_zoomed_physical_cells_once() {
    on_main(|| {
        for zoom in [1.0_f32, 2.0] {
            for rtl in [false, true] {
                openapp_text::install_default_text_model_registry_factory();
                let mut doc = RichDocModel::new();
                doc.push_table(1, 2);
                assert!(doc.resize_row(0, 0, 120.0));
                assert!(doc.set_page_setup(
                    (openapp_text::PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(400.0)
                        .with_page_height(200.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                let model = SharedRichDocModel::new(doc);
                let area = rich_doc_area_shared(model.clone())
                    .font_size(16.0)
                    .paged(true)
                    .page_zoom(zoom);
                let handle = area.handle();
                handle.set_spellcheck(false);
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 1000.0,
                    height: 600.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                h.app_mut().set_layout_direction(
                    WindowId::MAIN,
                    if rtl {
                        LayoutDirection::Rtl
                    } else {
                        LayoutDirection::Ltr
                    },
                );
                h.tick_until_idle();
                let a = cell_rect(&h, 0);
                let b = cell_rect(&h, 1);
                let left = usize::from(a.x0 > b.x0);
                let right = 1 - left;
                let physical = cell_rect(&h, left);
                assert!(
                    ((physical.y1 - physical.y0) as f32 - 120.0 * zoom).abs() < 0.01,
                    "actual native allocation applies zoom once"
                );
                let red = Color::rgb(220, 14, 7);
                let blue = Color::rgb(13, 67, 221);
                let fill = Color::rgb(173, 33, 211);
                assert!(handle
                    .set_table_cell_properties(
                        handle.version_signal().peek(),
                        handle.block_id_for_test(0),
                        &[(
                            CellAddr::new(0, left as u32),
                            DocCellProps::default().with_fill(Some(fill)).with_borders(
                                DocCellBorders::default().with_right(border(4.0, red))
                            )
                        )]
                    )
                    .is_ok_and(|outcome| outcome.changed));
                assert!(handle
                    .set_table_cell_properties(
                        handle.version_signal().peek(),
                        handle.block_id_for_test(0),
                        &[(
                            CellAddr::new(0, right as u32),
                            DocCellProps::default().with_borders(
                                DocCellBorders::default().with_left(border(8.0, blue))
                            )
                        )]
                    )
                    .is_ok_and(|outcome| outcome.changed));
                h.tick_until_idle();
                assert_eq!(cell_rect(&h, left), physical);
                let x = physical.x1 as f32;
                let y = ((physical.y0 + physical.y1) * 0.5) as f32;
                for dx in [-3.0_f32, 0.0, 3.0] {
                    assert_eq!(
                        pixel(&mut h, Point::new(x + dx * zoom, y)),
                        [13, 67, 221, 255],
                        "real eight-unit edge at zoom={zoom},rtl={rtl}"
                    );
                }
                assert_eq!(
                    pixel(&mut h, Point::new(x - 5.0 * zoom, y)),
                    [173, 33, 211, 255]
                );
                assert_eq!(
                    pixel(&mut h, Point::new(x + 5.0 * zoom, y)),
                    [255, 255, 255, 255]
                );
                openapp_widgets_testkit::dump(&mut h, &format!("f9e-paged-zoom{zoom}-rtl{rtl}"))
                    .unwrap();
            }
        }
    });
}
#[test]
fn authoring_only_one_interior_edge_preserves_every_other_native_pixel_including_outer_corners() {
    on_main(|| {
        let (mut h, m, handle) = fixture();
        let cell = cell_rect(&h, 0);
        let before = h.snapshot();
        assert!(handle
            .set_table_cell_properties(
                handle.version_signal().peek(),
                handle.block_id_for_test(0),
                &[(
                    CellAddr::new(0, 0),
                    DocCellProps::default().with_borders(
                        DocCellBorders::default().with_right(border(8.0, Color::rgb(13, 67, 221)))
                    )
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
                .borders
                .right,
            border(8.0, Color::rgb(13, 67, 221))
        );
        let after = h.snapshot();
        assert_eq!(
            (before.width(), before.height()),
            (after.width(), after.height())
        );
        for (index, (a, b)) in before
            .rgba()
            .chunks_exact(4)
            .zip(after.rgba().chunks_exact(4))
            .enumerate()
        {
            let x = (index % (before.width() as usize)) as f64;
            if x < cell.x1 - 8.0 || x > cell.x1 + 8.0 {
                assert_eq!(
                    a, b,
                    "only the authored shared-edge band may change; pixel={index}"
                );
            }
        }
        let sample = Point::new(cell.x1 as f32, ((cell.y0 + cell.y1) * 0.5) as f32);
        assert_eq!(pixel(&mut h, sample), [13, 67, 221, 255]);
        openapp_widgets_testkit::dump(&mut h, "f9e-inherited-outer-corners").unwrap();
    });
}
