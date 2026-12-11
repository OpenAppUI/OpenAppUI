use crate::common;
use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{Key, Modifiers};
use openapp_widgets::SheetView;
use std::{cell::RefCell, rc::Rc};
#[test]
fn mounted_tab_enter_and_commits_preserve_selection_and_wrap_both_ways() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let model = Rc::new(SparseGridModel::new());
        let kept = Rc::clone(&model);
        let mut h = common::mount_at(
            Size {
                width: 700.,
                height: 500.,
            },
            Size {
                width: 600.,
                height: 400.,
            },
            move || {
                let selection =
                    openapp_signals::Signal::new(openapp_grid::engine::Selection2D::default());
                let view = SheetView::from_shared_model(model)
                    .selection(selection.clone())
                    .auto_focus(true)
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.));
                *sink.borrow_mut() = Some((selection, view.edit_session()));
                view
            },
        );
        let (selection, editor) = slot.borrow_mut().take().unwrap();
        selection.update(|s| {
            s.click(Cell { row: 1, col: 1 });
            s.extend_to(Cell { row: 2, col: 2 });
            s.set_active_cell(Cell { row: 1, col: 1 });
        });
        h.tick();
        let rects = selection.get().rects().to_vec();
        let anchor = selection.get().anchor();
        for cell in [
            Cell { row: 1, col: 2 },
            Cell { row: 2, col: 1 },
            Cell { row: 2, col: 2 },
            Cell { row: 1, col: 1 },
        ] {
            h.press_key(Key::Tab);
            h.tick();
            assert_eq!(selection.get().active(), cell);
            assert_eq!(selection.get().rects(), rects);
            assert!(!editor.is_editing());
        }
        h.chord(Modifiers::default().with_shift(true), Key::Tab);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 2, col: 2 });
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 1, col: 1 });
        assert!(!editor.is_editing());
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 2, col: 1 });
        h.chord(Modifiers::default().with_shift(true), Key::Enter);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 1, col: 1 });
        h.type_str("42");
        h.tick();
        assert!(editor.is_editing());
        h.press_key(Key::Tab);
        h.tick();
        assert_eq!(
            kept.cell(CellAddr::new(1, 1)),
            Some(CellContent::Value(CellValue::Int(42)))
        );
        assert_eq!(selection.get().active(), Cell { row: 1, col: 2 });
        assert_eq!(selection.get().rects(), rects);
        assert_eq!(selection.get().anchor(), anchor);
        h.type_str("99");
        h.tick();
        h.press_key(Key::Enter);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 2, col: 2 });
        assert_eq!(selection.get().rects(), rects);
    });
}
#[test]
fn hidden_tracks_and_disjoint_areas_are_skipped_without_collapsing_the_range() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 700.,
                height: 500.,
            },
            Size {
                width: 600.,
                height: 400.,
            },
            move || {
                let mut rows = AxisMetrics::new(100, 30.);
                rows.set_hidden_ranges(std::iter::once(2..99));
                let selection =
                    openapp_signals::Signal::new(openapp_grid::engine::Selection2D::default());
                let view = SheetView::new(SparseGridModel::new())
                    .selection(selection.clone())
                    .auto_focus(true)
                    .row_axis(rows)
                    .col_axis(AxisMetrics::new(100, 80.));
                *sink.borrow_mut() = Some(selection);
                view
            },
        );
        let selection = slot.borrow_mut().take().unwrap();
        selection.update(|s| {
            s.click(Cell { row: 1, col: 1 });
            s.extend_to(Cell { row: 99, col: 2 });
            s.add_disjoint(Cell { row: 0, col: 5 });
            s.set_active_cell(Cell { row: 1, col: 1 });
        });
        h.tick();
        for cell in [
            Cell { row: 1, col: 2 },
            Cell { row: 99, col: 1 },
            Cell { row: 99, col: 2 },
            Cell { row: 0, col: 5 },
            Cell { row: 1, col: 1 },
        ] {
            h.press_key(Key::Tab);
            h.tick();
            assert_eq!(selection.get().active(), cell);
        }
    });
}
#[test]
fn merged_covered_cells_jump_without_enumeration_and_single_merge_still_edits() {
    common::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let model = SparseGridModel::new();
        model
            .replace_spans(&[openapp_model::Span::new(CellAddr::new(1, 1), 99_998, 2)])
            .unwrap();
        let mut h = common::mount_at(
            Size {
                width: 700.,
                height: 500.,
            },
            Size {
                width: 600.,
                height: 400.,
            },
            move || {
                let selection =
                    openapp_signals::Signal::new(openapp_grid::engine::Selection2D::default());
                let view = SheetView::new(model)
                    .selection(selection.clone())
                    .auto_focus(true)
                    .row_axis(AxisMetrics::new(100_000, 30.))
                    .col_axis(AxisMetrics::new(10, 80.));
                *sink.borrow_mut() = Some((selection, view.edit_session()));
                view
            },
        );
        let (selection, editor) = slot.borrow_mut().take().unwrap();
        selection.update(|s| {
            s.click(Cell { row: 1, col: 1 });
            s.extend_to(Cell {
                row: 99_998,
                col: 2,
            });
            s.add_disjoint(Cell { row: 0, col: 4 });
            s.set_active_cell(Cell { row: 1, col: 1 });
        });
        h.tick();
        let rects = selection.get().rects().to_vec();
        h.press_key(Key::Tab);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 0, col: 4 });
        h.press_key(Key::Tab);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 1, col: 1 });
        assert_eq!(selection.get().rects(), rects);
        selection.update(|s| {
            s.click(Cell { row: 1, col: 1 });
            s.extend_to(Cell {
                row: 99_998,
                col: 2,
            });
            s.set_active_cell(Cell { row: 1, col: 1 });
        });
        h.tick();
        h.press_key(Key::Enter);
        h.tick();
        assert!(editor.is_editing());
        h.press_key(Key::Escape);
        h.tick();
    });
}
#[test]
fn disabled_cell_search_is_bounded_and_reports_exhaustion_without_moving() {
    common::on_main(|| {
        let queries = Rc::new(std::cell::Cell::new(0));
        let q = queries.clone();
        let exhausted = Rc::new(std::cell::Cell::new(0));
        let e = exhausted.clone();
        let slot = Rc::new(RefCell::new(None));
        let sink = slot.clone();
        let mut h = common::mount_at(
            Size {
                width: 700.,
                height: 500.,
            },
            Size {
                width: 600.,
                height: 400.,
            },
            move || {
                let selection =
                    openapp_signals::Signal::new(openapp_grid::engine::Selection2D::default());
                let view = SheetView::new(SparseGridModel::new())
                    .selection(selection.clone())
                    .auto_focus(true)
                    .row_axis(AxisMetrics::new(100_000, 30.))
                    .col_axis(AxisMetrics::new(10, 80.))
                    .cell_enabled(move |_| {
                        q.set(q.get() + 1);
                        false
                    });
                view.navigation_exhausted()
                    .listen(move |_| e.set(e.get() + 1));
                *sink.borrow_mut() = Some(selection);
                view
            },
        );
        let selection = slot.borrow_mut().take().unwrap();
        selection.update(|s| s.select_col(0));
        h.tick();
        let before = selection.get();
        let count = queries.get();
        h.press_key(Key::Tab);
        h.tick();
        assert_eq!(selection.get(), before);
        assert_eq!(exhausted.get(), 1);
        assert!(
            queries.get() - count >= 4096 && queries.get() - count < 10_000,
            "search must stop well before scanning the 100,000-row selection"
        );
    });
}
