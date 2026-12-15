//! Selection vetoes cover the actual grid input routes and sparse providers.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, SparseGridModel};
use openapp_platform::{headless::HeadlessHarness, query::Query, Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{ScrollController, SheetStep, SheetView};
use std::rc::Rc;

fn cell(h: &HeadlessHarness<WidgetApp>, row: usize, col: usize) -> openapp_platform::app::AxHit {
    h.find(Query::role(AxRole::Cell, None))
        .into_ax()
        .into_iter()
        .find(|hit| hit.node.state.row_index == Some(row) && hit.node.state.col_index == Some(col))
        .unwrap()
}
fn center(hit: &openapp_platform::app::AxHit) -> Point {
    let b = hit.bounds.unwrap();
    Point::new(
        b.origin.x + b.size.width / 2.,
        b.origin.y + b.size.height / 2.,
    )
}
#[test]
fn selection_veto_covers_headers_drag_shift_select_all_context_and_editor_navigation() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let selected = Signal::new(Selection2D::default());
        selected.update(|s| s.click(Cell { row: 1, col: 1 }));
        let selection = selected.clone();
        let grid = model.clone();
        let calls = Rc::new(std::cell::Cell::new(0));
        let seen = calls.clone();
        let app = WidgetApp::new(move || {
            let calls = seen.clone();
            WidgetApp::root(
                openapp_widgets::container().padding(24.).body(
                    SheetView::from_shared_model(grid.clone())
                        .auto_focus(true)
                        .selection(selection.clone())
                        .row_axis(AxisMetrics::new(100, 30.))
                        .col_axis(AxisMetrics::new(100, 80.))
                        .selection_prepare(move |s| {
                            calls.set(calls.get() + 1);
                            s.rects().iter().all(|r| {
                                r.c0 == 1
                                    && r.c1 == Some(1)
                                    && r.r0 >= 1
                                    && r.r1.is_some_and(|e| e <= 2)
                            })
                        })
                        .context_menu_items(|_| Vec::new())
                        .width(440.)
                        .height(280.),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.,
            height: 340.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.click_hit(&cell(&h, 1, 1));
        h.tick_until_idle();
        let original = selected.peek();
        h.click_with(center(&cell(&h, 1, 2)), Modifiers::SHIFT);
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        h.drag(center(&cell(&h, 1, 1)), center(&cell(&h, 1, 2)), 4);
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        let header = h
            .find(Query::role(AxRole::ColumnHeader, None))
            .into_ax()
            .into_iter()
            .next()
            .unwrap();
        h.click_hit(&header);
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        h.click_at(Point::new(
            header.bounds.unwrap().origin.x - 12.,
            center(&cell(&h, 1, 1)).y,
        ));
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        h.click_hit(&cell(&h, 1, 1));
        h.chord(
            Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            Key::Character("a".into()),
        );
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        h.right_click_at(center(&cell(&h, 1, 2)));
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        h.click_hit(&cell(&h, 1, 1));
        h.press_key(Key::F2);
        h.type_str("42");
        h.press_key(Key::Tab);
        h.tick_until_idle();
        assert_eq!(
            selected.peek(),
            original,
            "commit must not navigate into vetoed C2"
        );
        assert!(
            model.cell(CellAddr::new(1, 1)).is_some(),
            "vetoed navigation still commits valid editor input"
        );
        h.press_key(Key::ArrowDown);
        h.tick_until_idle();
        assert_eq!(selected.peek().active(), Cell { row: 2, col: 1 });
        let before_drag = selected.peek();
        h.advance(std::time::Duration::from_millis(500));
        h.mouse_down(center(&cell(&h, 2, 1)));
        h.mouse_move(Point::new(490., 330.));
        h.advance(std::time::Duration::from_millis(160));
        h.mouse_up(Point::new(490., 330.));
        h.tick_until_idle();
        assert_eq!(
            selected.peek(),
            before_drag,
            "edge autoscroll must not publish a vetoed range"
        );
        assert!(calls.get() >= 7, "actual input routes consulted the policy");
    });
}
#[test]
fn disabled_cells_refuse_editor_input_and_invalid_navigation_providers_do_not_scan() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let selected = Signal::new(Selection2D::default());
        selected.update(|s| s.click(Cell { row: 0, col: 0 }));
        let selection = selected.clone();
        let grid = model.clone();
        let calls = Rc::new(std::cell::Cell::new(0));
        let seen = calls.clone();
        let resolves = Signal::new(0usize);
        let resolved = resolves.clone();
        let app = WidgetApp::new(move || {
            let resolved = resolved.clone();
            let calls = seen.clone();
            WidgetApp::root(
                SheetView::from_shared_model(grid.clone())
                    .auto_focus(true)
                    .selection(selection.clone())
                    .row_axis(AxisMetrics::new(1_048_576, 30.))
                    .col_axis(AxisMetrics::new(16_384, 80.))
                    .cell_enabled(move |cell| {
                        if cell.addr().row > 64 {
                            calls.set(calls.get() + 1);
                        }
                        false
                    })
                    .cell_navigation(move |_, reason| {
                        resolved.update(|n| *n += 1);
                        assert!(matches!(
                            reason,
                            SheetStep::Direction(_) | SheetStep::Page(_) | SheetStep::Tab(_)
                        ));
                        Some(Cell {
                            row: u32::try_from(usize::MAX).unwrap_or(u32::MAX),
                            col: 0,
                        })
                    })
                    .width(440.)
                    .height(280.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.,
            height: 340.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        assert!(
            cell(&h, 0, 0).node.state.disabled,
            "synthetic AX cells expose eligibility"
        );
        h.click_hit(&cell(&h, 0, 0));
        let before = selected.peek();
        let count = calls.get();
        h.press_key(Key::F2);
        h.type_str("999");
        h.press_key(Key::Enter);
        h.press_key(Key::ArrowDown);
        h.press_key(Key::PageDown);
        h.press_key(Key::Tab);
        h.tick_until_idle();
        assert_eq!(selected.peek(), before);
        assert!(model.cell(CellAddr::new(0, 0)).is_none());
        assert_eq!(
            resolves.peek(),
            3,
            "arrow, Page and plain Tab reach the configured sparse provider"
        );
        assert!(
            calls.get() - count < 100,
            "sparse provider must not fall back to a million disabled-cell probes"
        );
    });
}

#[test]
fn sparse_provider_accepts_visible_merged_footprints_with_hidden_anchors() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for hidden_rows in [true, false] {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model
                .replace_spans(&[openapp_model::Span::new(CellAddr::new(1, 1), 2, 2)])
                .unwrap();
            let before = if hidden_rows {
                Cell { row: 0, col: 1 }
            } else {
                Cell { row: 1, col: 0 }
            };
            let merged = Cell { row: 1, col: 1 };
            let selected = Signal::new(Selection2D::default());
            selected.update(|s| s.click(before));
            let chosen = selected.clone();
            let grid = model.clone();
            let scroll = ScrollController::new();
            let scrolling = scroll.clone();
            let app = WidgetApp::new(move || {
                let mut rows = AxisMetrics::new(100, 30.);
                let mut cols = AxisMetrics::new(100, 80.);
                if hidden_rows {
                    rows.set_hidden_ranges(std::iter::once(1..2));
                } else {
                    cols.set_hidden_ranges(std::iter::once(1..2));
                }
                WidgetApp::root(
                    SheetView::from_shared_model(grid.clone())
                        .auto_focus(true)
                        .selection(chosen.clone())
                        .scroll(scrolling.clone())
                        .row_axis(rows)
                        .col_axis(cols)
                        .cell_navigation(move |candidate, reason| {
                            if matches!(reason, SheetStep::Page(_) | SheetStep::Tab(_)) {
                                Some(merged)
                            } else {
                                Some(candidate)
                            }
                        })
                        .jump_navigation(move |_, _| Some(merged))
                        .width(440.)
                        .height(280.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.,
                height: 340.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            h.click_hit(&cell(&h, before.row as usize, before.col as usize));
            h.press_key(if hidden_rows {
                Key::ArrowDown
            } else {
                Key::ArrowRight
            });
            h.tick_until_idle();
            assert_eq!(
                selected.peek().active(),
                merged,
                "arrow enters the visible part of a merge"
            );
            h.press_key(if hidden_rows {
                Key::ArrowRight
            } else {
                Key::ArrowDown
            });
            h.tick_until_idle();
            assert_eq!(
                selected.peek().active(),
                if hidden_rows {
                    Cell { row: 2, col: 3 }
                } else {
                    Cell { row: 3, col: 2 }
                },
                "exiting a merge uses its visible cross axis"
            );

            selected.update(|s| s.click(before));
            scroll.scroll_to_top();
            h.tick_until_idle();
            h.press_key(Key::PageDown);
            h.tick_until_idle();
            assert_eq!(
                selected.peek().active(),
                merged,
                "paging accepts the visible merged footprint"
            );
            selected.update(|s| s.click(before));
            scroll.scroll_to_top();
            h.tick_until_idle();
            h.chord(Modifiers::CTRL, Key::ArrowDown);
            h.tick_until_idle();
            assert_eq!(
                selected.peek().active(),
                merged,
                "data-edge jump uses the same visibility rule"
            );
            selected.update(|s| s.click(before));
            scroll.scroll_to_top();
            h.tick_until_idle();
            h.click_hit(&cell(&h, before.row as usize, before.col as usize));
            h.press_key(Key::F2);
            h.type_str("7");
            h.press_key(Key::Tab);
            h.tick_until_idle();
            assert_eq!(
                selected.peek().active(),
                merged,
                "editor navigation accepts a partially visible merge"
            );
            assert!(model.cell(CellAddr::new(before.row, before.col)).is_some());
        }
    });
}

#[test]
fn pages_leave_hidden_anchor_merges_on_visible_rows_and_columns() {
    on_main(|| {
        for hidden_rows in [true, false] {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model
                .replace_spans(&[openapp_model::Span::new(CellAddr::new(1, 1), 2, 2)])
                .unwrap();
            let selected = Signal::new(Selection2D::default());
            selected.update(|s| s.click(Cell { row: 1, col: 1 }));
            let chosen = selected.clone();
            let grid = model.clone();
            let scroll = ScrollController::new();
            let scrolling = scroll.clone();
            let app = WidgetApp::new(move || {
                let mut rows = AxisMetrics::new(100, 30.);
                let mut cols = AxisMetrics::new(100, 80.);
                if hidden_rows {
                    rows.set_hidden_ranges(std::iter::once(1..2));
                } else {
                    cols.set_hidden_ranges(std::iter::once(1..2));
                }
                WidgetApp::root(
                    SheetView::from_shared_model(grid.clone())
                        .auto_focus(true)
                        .selection(chosen.clone())
                        .scroll(scrolling.clone())
                        .row_axis(rows)
                        .col_axis(cols)
                        .width(440.)
                        .height(280.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.,
                height: 340.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            h.press_key(Key::PageDown);
            h.tick_until_idle();
            let active = selected.peek().active();
            assert!(active.row > 2, "paging must leave the merged footprint");
            assert_eq!(active.col, if hidden_rows { 1 } else { 2 });
            assert!(
                cell(&h, active.row as usize, active.col as usize)
                    .bounds
                    .is_some(),
                "the destination has visible geometry"
            );
            selected.update(|s| s.click(Cell { row: 1, col: 1 }));
            scroll.scroll_to(openapp_geo::space::Point::new(0., 0.));
            h.tick_until_idle();
            h.chord(Modifiers::ALT, Key::PageDown);
            h.tick_until_idle();
            let active = selected.peek().active();
            assert!(active.col > 2);
            assert_eq!(active.row, if hidden_rows { 2 } else { 1 });
            assert!(cell(&h, active.row as usize, active.col as usize)
                .bounds
                .is_some());
        }
    });
}
