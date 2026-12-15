//! Native physical side/direction/zoom/theme and remote-pixel qualification.
use super::cowriter_border_segments::{bounds, green, pixel};
use openapp_geo::LayoutDirection;
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_style::Theme;
use openapp_text::*;
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
type Harness = HeadlessHarness<WidgetApp>;
fn raw(rows: u32, cols: u32) -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_table(rows, cols);
    for row in 0..rows {
        assert!(m.resize_row(0, row, 32.0));
    }
    m
}
pub(super) fn view(
    raw: RichDocModel,
    paged: bool,
    zoom: f32,
    rtl: bool,
    theme: openapp_signals::Signal<Theme>,
) -> (Harness, SharedRichDocModel, RichDocAreaHandle) {
    let model = SharedRichDocModel::new(raw);
    let area = rich_doc_area_shared(model.clone())
        .font_size(12.0)
        .paged(paged)
        .page_zoom(zoom);
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 760.0,
        height: 560.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(area)).theme(theme));
    h.app_mut().set_layout_direction(
        WindowId::MAIN,
        if rtl {
            openapp_geo::LayoutDirection::Rtl
        } else {
            openapp_geo::LayoutDirection::Ltr
        },
    );
    for _ in 0..3 {
        h.tick();
    }
    (h, model, handle)
}
#[test]
fn all_physical_sides_use_native_ltr_rtl_and_fractional_zoom_geometry() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            for rtl in [false, true] {
                for zoom in [0.75_f32, 1.0, 1.25] {
                    for address in [
                        CellAddr::new(1, 1),
                        CellAddr::new(0, 0),
                        CellAddr::new(2, 2),
                    ] {
                        for side in [
                            DocCellSide::Top,
                            DocCellSide::Right,
                            DocCellSide::Bottom,
                            DocCellSide::Left,
                        ] {
                            let mut raw = raw(3, 3);
                            assert!(raw.set_page_setup(
                                (PageSetup::default())
                                    .with_column_rule(None)
                                    .with_columns(Default::default())
                                    .with_page_width(403.0)
                                    .with_page_height(320.0)
                                    .with_margin_top(20.0)
                                    .with_margin_bottom(20.0)
                                    .with_margin_left(20.0)
                                    .with_margin_right(20.0)
                                    .with_column_count(1)
                                    .with_column_gap(0.0)
                            ));
                            let (mut h, model, handle) = view(
                                raw,
                                paged,
                                zoom,
                                rtl,
                                openapp_signals::Signal::new(Theme::light()),
                            );
                            let cell = bounds(&h, address.row as usize, address.col as usize);
                            assert!(
                                ((cell.y1 - cell.y0) as f32
                                    - 32.0 * if paged { zoom } else { 1.0 })
                                .abs()
                                    < 0.02
                            );
                            let (table, key) = {
                                let m = model.borrow_untracked();
                                let t = m.block(0).as_table().unwrap();
                                (
                                    t.id(),
                                    t.border_segment(
                                        address,
                                        side,
                                        if rtl {
                                            LayoutDirection::Rtl
                                        } else {
                                            LayoutDirection::Ltr
                                        },
                                    )
                                    .unwrap(),
                                )
                            };
                            let point = match side {
                                DocCellSide::Top => ((cell.x0 + cell.x1) / 2.0, cell.y0),
                                DocCellSide::Bottom => ((cell.x0 + cell.x1) / 2.0, cell.y1),
                                DocCellSide::Left => (cell.x0, (cell.y0 + cell.y1) / 2.0),
                                DocCellSide::Right => (cell.x1, (cell.y0 + cell.y1) / 2.0),
                            };
                            let inset = 2.0 * if paged { f64::from(zoom) } else { 1.0 };
                            let point = match side {
                                DocCellSide::Top if address.row == 0 => (point.0, point.1 + inset),
                                DocCellSide::Bottom if address.row == 2 => {
                                    (point.0, point.1 - inset)
                                }
                                DocCellSide::Left if address.col == if rtl { 2 } else { 0 } => {
                                    (point.0 + inset, point.1)
                                }
                                DocCellSide::Right if address.col == if rtl { 0 } else { 2 } => {
                                    (point.0 - inset, point.1)
                                }
                                _ => point,
                            };
                            let before = h.snapshot();
                            handle
                                .set_table_border_segments(
                                    model.revision(),
                                    table,
                                    &[(key, Some(green()))],
                                )
                                .unwrap();
                            for _ in 0..3 {
                                h.tick();
                            }
                            let after = h.snapshot();
                            assert_eq!(pixel(&after,point.0,point.1),[30,180,60,255],"side={side:?} address={address:?} paged={paged} rtl={rtl} zoom={zoom}");
                            assert_eq!(
                                bounds(&h, address.row as usize, address.col as usize),
                                cell
                            );
                            assert!(handle.undo());
                            for _ in 0..3 {
                                h.tick();
                            }
                            assert_eq!(h.snapshot().rgba(), before.rgba());
                            assert!(handle.redo());
                            for _ in 0..3 {
                                h.tick();
                            }
                            assert_eq!(h.snapshot().rgba(), after.rgba());
                        }
                    }
                }
            }
        }
    });
}
#[test]
fn one_edge_in_a_large_ordinary_grid_preserves_every_remote_pixel() {
    openapp_widgets_testkit::on_main(|| {
        for authored in [false, true] {
            let mut m = raw(8, 3);
            if authored {
                assert!(m.set_table_cell_props(
                    0,
                    CellAddr::new(0, 1),
                    DocCellProps::default().with_borders(DocCellBorders::default().with_right(
                        DocCellBorder::Solid {
                            color: Color::rgb(210, 30, 40),
                            width: 3.0
                        }
                    ))
                ));
                assert!(m.set_table_cell_props(
                    0,
                    CellAddr::new(6, 0),
                    DocCellProps::default().with_borders(DocCellBorders::default().with_bottom(
                        DocCellBorder::Solid {
                            color: Color::rgb(30, 60, 200),
                            width: 4.0
                        }
                    ))
                ));
            }
            let (mut h, model, handle) = view(
                m,
                false,
                1.0,
                false,
                openapp_signals::Signal::new(Theme::light()),
            );
            let cell = bounds(&h, 3, 0);
            let before = h.snapshot();
            let (table, key) = {
                let m = model.borrow_untracked();
                let t = m.block(0).as_table().unwrap();
                (
                    t.id(),
                    t.border_segment(
                        CellAddr::new(3, 0),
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
                        "remote grid pixel changed at {x},{y}: {a:?}->{b:?}"
                    );
                }
            }
            assert!(changed > 80);
        }
    });
}
#[test]
fn explicit_theme_and_hide_override_whole_solid_without_freezing_theme_color() {
    openapp_widgets_testkit::on_main(|| {
        let mut raw = raw(3, 2);
        assert!(raw.set_table_cell_props(
            0,
            CellAddr::new(1, 0),
            DocCellProps::default().with_borders(DocCellBorders::default().with_right(
                DocCellBorder::Solid {
                    color: Color::rgb(210, 30, 40),
                    width: 8.0
                }
            ))
        ));
        let theme = openapp_signals::Signal::new(Theme::light());
        let (mut h, model, handle) = view(raw, false, 1.0, false, theme.clone());
        let cell = bounds(&h, 1, 0);
        let other = bounds(&h, 0, 0);
        let (x, y) = (cell.x1, (cell.y0 + cell.y1) / 2.0);
        let other_y = (other.y0 + other.y1) / 2.0;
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
        assert_eq!(pixel(&h.snapshot(), x, y), [210, 30, 40, 255]);
        handle
            .set_table_border_segments(
                model.revision(),
                table,
                &[(key, Some(DocCellBorder::Inherit))],
            )
            .unwrap();
        for _ in 0..3 {
            h.tick();
        }
        let light = h.snapshot();
        assert_eq!(pixel(&light, x, y), pixel(&light, x, other_y));
        let light_rule = pixel(&light, x, y);
        theme.set(Theme::dark());
        for _ in 0..3 {
            h.tick();
        }
        let dark = h.snapshot();
        assert_ne!(pixel(&dark, x, y), light_rule);
        assert_eq!(pixel(&dark, x, y), pixel(&dark, x, other_y));
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .border_segment_policy(&key),
            Some(DocCellBorder::Inherit)
        );
        handle
            .set_table_border_segments(model.revision(), table, &[(key, Some(DocCellBorder::None))])
            .unwrap();
        for _ in 0..3 {
            h.tick();
        }
        let hidden = h.snapshot();
        assert_eq!(pixel(&hidden, x, y), pixel(&hidden, x + 20.0, y));
        handle
            .set_table_border_segments(model.revision(), table, &[(key, None)])
            .unwrap();
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(pixel(&h.snapshot(), x, y), [210, 30, 40, 255]);
    });
}
