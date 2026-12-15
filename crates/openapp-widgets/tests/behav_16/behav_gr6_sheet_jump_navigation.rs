use crate::common;
use openapp_geo::Size;
use openapp_grid::engine::{AxisMetrics, CellDirection};
use openapp_model::CellAddr as Cell;
use openapp_model::SparseGridModel;
use openapp_platform::{EventResult, Key, Modifiers};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::{ScrollController, SheetJump, SheetView};
use std::cell::Cell as Count;
use std::rc::Rc;
fn dispatch(scope: &SignalScope, w: &SheetView, key: Key, modifiers: Modifiers) -> EventResult {
    common::refresh_widget_geometry(
        w,
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0., 0.),
            size: Size {
                width: 500.,
                height: 300.,
            },
        },
    );
    let _ = common::paint_into_mock(
        w,
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0., 0.),
            size: Size {
                width: 500.,
                height: 300.,
            },
        },
    );
    let mut interception = InterceptionStack::default();
    let mut effects = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut effects);
    w.handle(
        &mut ctx,
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers,
            repeat: false,
        }
        .build(),
    )
}
#[test]
fn jump_chords_use_one_selection_extend_and_leave_plain_arrows_alone() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let count = Rc::new(Count::new(0));
            let observed = count.clone();
            let scroll = ScrollController::default();
            let mut w = SheetView::new(SparseGridModel::new())
                .scroll(scroll.clone())
                .row_axis(AxisMetrics::new(100, 30.))
                .col_axis(AxisMetrics::new(20, 100.))
                .jump_navigation(move |from, request| {
                    observed.set(observed.get() + 1);
                    Some(match request {
                        SheetJump::DataEdge(CellDirection::Down) => Cell {
                            row: 30,
                            col: from.col,
                        },
                        SheetJump::LastUsedCell => Cell { row: 90, col: 15 },
                        _ => from,
                    })
                });
            let _geometry = common::prepare_widget_geometry(
                &mut w,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0., 0.),
                    size: Size {
                        width: 500.,
                        height: 300.,
                    },
                },
            );
            dispatch(&scope, &w, Key::ArrowDown, Modifiers::default());
            assert_eq!(w.selection_signal().get().active(), Cell { row: 1, col: 0 });
            assert_eq!(count.get(), 0);
            dispatch(
                &scope,
                &w,
                Key::ArrowDown,
                Modifiers::default().with_ctrl(true).with_shift(true),
            );
            let selection = w.selection_signal().get();
            assert_eq!(selection.active(), Cell { row: 30, col: 0 });
            assert!(selection.contains(Cell { row: 1, col: 0 }));
            dispatch(&scope, &w, Key::End, Modifiers::default().with_cmd(true));
            assert_eq!(
                w.selection_signal().get().active(),
                Cell { row: 90, col: 15 }
            );
            assert_eq!(count.get(), 2);
            dispatch(&scope, &w, Key::Home, Modifiers::default().with_ctrl(true));
            assert_eq!(w.selection_signal().get().active(), Cell::default());
        });
    });
}
#[test]
fn invalid_hidden_disabled_or_absent_jump_targets_do_not_change_selection() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for target in [
                Some(Cell { row: 100, col: 0 }),
                Some(Cell { row: 3, col: 0 }),
                Some(Cell { row: 4, col: 0 }),
                None,
            ] {
                let mut rows = AxisMetrics::new(10, 30.);
                rows.set_hidden_ranges(std::iter::once(4..5));
                let mut w = SheetView::new(SparseGridModel::new())
                    .row_axis(rows)
                    .col_axis(AxisMetrics::new(10, 100.))
                    .cell_enabled(|cell| cell.addr().row != 3)
                    .jump_navigation(move |_, _| target);
                let _geometry = common::prepare_widget_geometry(
                    &mut w,
                    openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::new(0., 0.),
                        size: Size {
                            width: 500.,
                            height: 300.,
                        },
                    },
                );
                dispatch(&scope, &w, Key::End, Modifiers::default().with_ctrl(true));
                assert_eq!(w.selection_signal().get().active(), Cell::default());
            }
        });
    });
}
#[test]
fn live_editor_and_alt_chords_do_not_call_the_jump_resolver() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let count = Rc::new(Count::new(0));
            let observed = count.clone();
            let mut w = SheetView::new(SparseGridModel::new())
                .row_axis(AxisMetrics::new(100, 30.))
                .col_axis(AxisMetrics::new(20, 100.))
                .jump_navigation(move |_, _| {
                    observed.set(observed.get() + 1);
                    Some(Cell { row: 50, col: 0 })
                });
            let _geometry = common::prepare_widget_geometry(
                &mut w,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0., 0.),
                    size: Size {
                        width: 500.,
                        height: 300.,
                    },
                },
            );
            dispatch(
                &scope,
                &w,
                Key::ArrowDown,
                Modifiers::default().with_ctrl(true).with_alt(true),
            );
            assert_eq!(count.get(), 0);
            dispatch(&scope, &w, Key::Enter, Modifiers::default());
            assert!(w.editing_cell_signal().get().is_some());
            dispatch(
                &scope,
                &w,
                Key::ArrowDown,
                Modifiers::default().with_ctrl(true),
            );
            assert_eq!(count.get(), 0);
            let active = w.selection_signal().get().active();
            dispatch(&scope, &w, Key::Home, Modifiers::default().with_ctrl(true));
            assert_eq!(w.selection_signal().get().active(), active);
        });
    });
}

#[test]
fn mounted_jump_scroll_follows_the_actual_committed_viewport() {
    common::on_main(|| {
        let slot = Rc::new(std::cell::RefCell::new(None));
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
                    .col_axis(AxisMetrics::new(20, 100.))
                    .jump_navigation(|from, _| {
                        Some(Cell {
                            row: 30,
                            col: from.col,
                        })
                    });
                *sink.borrow_mut() =
                    Some((view.controller().clone(), view.selection_signal().clone()));
                view
            },
        );
        let (scroll, selection) = slot.borrow_mut().take().unwrap();
        h.mouse_down(openapp_geo::Point::new(70., 35.));
        h.mouse_up(openapp_geo::Point::new(70., 35.));
        h.chord(Modifiers::default().with_ctrl(true), Key::ArrowDown);
        h.tick();
        assert_eq!(selection.get().active(), Cell { row: 30, col: 0 });
        let offset = scroll.offset_signal().get().y;
        let viewport = scroll.viewport_size_signal().get().height;
        assert!(offset > 0. && viewport > 0.);
        assert!(offset <= 900. && 930. <= offset + viewport);
    });
}
