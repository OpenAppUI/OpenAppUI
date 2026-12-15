use crate::common;
use openapp_geo::{Point, Size};
use openapp_grid::engine::{AxisMetrics, Frozen};
use openapp_model::CellAddr as Cell;
use openapp_model::SparseGridModel;
use openapp_platform::{Key, Modifiers};
use openapp_widgets::SheetView;
use std::{cell::RefCell, rc::Rc};

#[test]
fn mounted_pages_use_actual_viewport_and_preserve_screen_position() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let view = SheetView::new(SparseGridModel::new())
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.));
                *sink.borrow_mut() =
                    Some((view.controller().clone(), view.selection_signal().clone()));
                view
            },
        );
        let (scroll, selection) = slot.borrow_mut().take().unwrap();
        h.mouse_down(Point::new(70., 35.));
        h.mouse_up(Point::new(70., 35.));
        let viewport = scroll.viewport_size_signal().get();
        assert!(viewport.height > 0. && viewport.height < 300.);
        let expected_row = (viewport.height / 30.).round() as usize;
        h.press_key(Key::PageDown);
        h.tick();
        assert_eq!(
            selection.get().active(),
            Cell {
                row: u32::try_from(expected_row).unwrap_or(u32::MAX),
                col: 0
            }
        );
        assert!((scroll.offset_signal().get().y - expected_row as f32 * 30.).abs() < 0.5);
        h.chord(Modifiers::default().with_shift(true), Key::PageDown);
        h.tick();
        assert_eq!(selection.get().active().row as usize, expected_row * 2);
        assert!(selection.get().contains(Cell {
            row: u32::try_from(expected_row).unwrap_or(u32::MAX),
            col: 0
        }));
        h.press_key(Key::PageUp);
        h.tick();
        assert_eq!(selection.get().active().row as usize, expected_row);
        h.chord(
            Modifiers::default().with_alt(true).with_shift(true),
            Key::PageDown,
        );
        h.tick();
        let expected_col = (viewport.width / 80.).round() as usize;
        assert_eq!(
            selection.get().active(),
            Cell {
                row: u32::try_from(expected_row).unwrap_or(u32::MAX),
                col: u32::try_from(expected_col).unwrap_or(u32::MAX)
            }
        );
        assert!(selection.get().contains(Cell {
            row: u32::try_from(expected_row).unwrap_or(u32::MAX),
            col: 0
        }));
        h.chord(Modifiers::default().with_alt(true), Key::PageUp);
        h.tick();
        assert_eq!(
            selection.get().active(),
            Cell {
                row: u32::try_from(expected_row).unwrap_or(u32::MAX),
                col: 0
            }
        );
    });
}
#[test]
fn frozen_variable_hidden_and_disabled_tracks_use_visible_page_geometry() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut rows = AxisMetrics::new(100, 30.);
        rows.set_extent(4, 70.);
        rows.set_hidden_ranges(std::iter::once(5..10));
        let expected_axis = rows.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let view = SheetView::new(SparseGridModel::new())
                    .row_axis(rows)
                    .col_axis(AxisMetrics::new(20, 80.))
                    .frozen(Frozen::new(2, 1))
                    .cell_enabled(|cell| !(10..16).contains(&cell.addr().row));
                *sink.borrow_mut() =
                    Some((view.controller().clone(), view.selection_signal().clone()));
                view
            },
        );
        let (scroll, selection) = slot.borrow_mut().take().unwrap();
        h.mouse_down(Point::new(140., 100.));
        h.mouse_up(Point::new(140., 100.));
        let from = selection.get().active();
        assert!(from.row >= 2 && from.col >= 1);
        let distance = scroll.viewport_size_signal().get().height - 60.;
        // Independently find the closest visible start for this small fixture.
        let desired = expected_axis.offset_of((from.row) as usize) + distance;
        let expected = (from.row + 1..100)
            .filter(|&i| expected_axis.extent_of((i) as usize) > 0.)
            .min_by(|&a, &b| {
                (expected_axis.offset_of((a) as usize) - desired)
                    .abs()
                    .total_cmp(&(expected_axis.offset_of((b) as usize) - desired).abs())
            })
            .unwrap();
        assert!(
            (10..16).contains(&expected),
            "fixture must exercise disabled targets"
        );
        let expected = 16;
        h.press_key(Key::PageDown);
        h.tick();
        assert_eq!(
            selection.get().active(),
            Cell {
                row: expected,
                col: from.col
            }
        );
        assert!(
            (scroll.offset_signal().get().y
                - (expected_axis.offset_of((expected) as usize)
                    - expected_axis.offset_of((from.row) as usize)))
            .abs()
                < 0.5
        );
    });
}
#[test]
fn live_editors_and_reserved_page_chords_keep_the_grid_selection() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let view = SheetView::new(SparseGridModel::new())
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.));
                *sink.borrow_mut() =
                    Some((view.selection_signal().clone(), view.editing_cell_signal()));
                view
            },
        );
        let (selection, editing) = slot.borrow_mut().take().unwrap();
        h.mouse_down(Point::new(70., 35.));
        h.mouse_up(Point::new(70., 35.));
        let before = selection.get();
        for modifiers in [
            Modifiers::default().with_ctrl(true),
            Modifiers::default().with_cmd(true),
            Modifiers::default().with_accelerator(true),
        ] {
            h.chord(modifiers, Key::PageDown);
            h.tick();
            assert_eq!(selection.get(), before);
        }
        h.press_key(Key::Enter);
        h.tick();
        assert!(editing.get().is_some());
        h.press_key(Key::PageDown);
        h.tick();
        assert_eq!(selection.get(), before);
        assert!(editing.get().is_some());
        h.press_key(Key::Escape);
        h.tick();
        assert!(editing.get().is_none());
    });
}

#[test]
fn paging_escapes_a_merge_larger_than_the_viewport() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let model = SparseGridModel::new();
                model
                    .replace_spans(&[openapp_model::Span::new(
                        openapp_model::CellAddr::new(0, 0),
                        20,
                        1,
                    )])
                    .unwrap();
                let view = SheetView::new(model)
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(20, 80.));
                *sink.borrow_mut() = Some(view.selection_signal().clone());
                view
            },
        );
        let selection = slot.borrow_mut().take().unwrap();
        h.mouse_down(Point::new(70., 35.));
        h.mouse_up(Point::new(70., 35.));
        h.press_key(Key::PageDown);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 20, col: 0 });
        h.press_key(Key::PageUp);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 0, col: 0 });
    });
}

#[test]
fn paging_visits_partially_visible_merged_cells_once() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let model = SparseGridModel::new();
                model
                    .replace_spans(&[openapp_model::Span::new(
                        openapp_model::CellAddr::new(9, 0),
                        12,
                        1,
                    )])
                    .unwrap();
                let mut rows = AxisMetrics::new(100, 30.);
                rows.set_hidden_ranges(std::iter::once(9..10));
                let view = SheetView::new(model)
                    .row_axis(rows)
                    .col_axis(AxisMetrics::new(20, 80.));
                *sink.borrow_mut() = Some(view.selection_signal().clone());
                view
            },
        );
        let selection = slot.borrow_mut().take().unwrap();
        h.mouse_down(Point::new(70., 35.));
        h.mouse_up(Point::new(70., 35.));
        h.press_key(Key::PageDown);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 9, col: 0 });
        assert!(
            selection.get().contains(Cell { row: 20, col: 0 }),
            "the visible merged footprint is selected"
        );
        h.press_key(Key::PageDown);
        h.tick();
        assert_eq!(
            selection.get().active(),
            Cell { row: 21, col: 0 },
            "paging must leave the oversized merge on the next page"
        );
        h.press_key(Key::PageUp);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 9, col: 0 });
        h.press_key(Key::PageUp);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 0, col: 0 });
    });
}

#[test]
fn paging_skips_wholly_hidden_merged_cells() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 600.,
                height: 400.,
            },
            Size {
                width: 500.,
                height: 300.,
            },
            move || {
                let model = SparseGridModel::new();
                model
                    .replace_spans(&[openapp_model::Span::new(
                        openapp_model::CellAddr::new(9, 0),
                        12,
                        1,
                    )])
                    .unwrap();
                let mut rows = AxisMetrics::new(100, 30.);
                rows.set_hidden_ranges(std::iter::once(9..21));
                let view = SheetView::new(model)
                    .row_axis(rows)
                    .col_axis(AxisMetrics::new(20, 80.));
                *sink.borrow_mut() = Some(view.selection_signal().clone());
                view
            },
        );
        let selection = slot.borrow_mut().take().unwrap();
        h.mouse_down(Point::new(70., 35.));
        h.mouse_up(Point::new(70., 35.));
        h.press_key(Key::PageDown);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 21, col: 0 });
        assert!(!selection.get().contains(Cell { row: 9, col: 0 }));
        h.press_key(Key::PageUp);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 0, col: 0 });
    });
}
