use crate::common::on_main;
use crate::sheet_policy;
use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_grid::engine::{AxisMetrics, Frozen, Selection2D, SelectionAxis};
use openapp_model::{CellAddr, CellContent, SparseGridModel};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_platform_services::MenuItem;
use openapp_signals::Signal;
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{SheetContext, SheetContextTarget, SheetView};
use std::{cell::RefCell, rc::Rc};
fn cell(h: &HeadlessHarness<WidgetApp>, row: usize, col: usize) -> openapp_platform::AxHit {
    h.find(openapp_platform::query::Query::role(AxRole::Cell, None))
        .into_ax()
        .into_iter()
        .find(|n| n.node.state.row_index == Some(row) && n.node.state.col_index == Some(col))
        .unwrap()
}
fn center(n: &openapp_platform::AxHit) -> Point {
    let b = n.bounds.unwrap();
    Point::new(
        b.origin.x + b.size.width / 2.,
        b.origin.y + b.size.height / 2.,
    )
}

#[test]
fn pointer_preserves_ranges_targets_outside_cells_closes_and_restores_keyboard_focus() {
    on_main(|| {
        let grid = Rc::new(SparseGridModel::<CellContent>::new());
        let selected = Signal::new(Selection2D::default());
        let selection = selected.clone();
        let calls = Rc::new(RefCell::new(Vec::<SheetContext>::new()));
        let seen = calls.clone();
        let activated = Signal::new(0);
        let ran = activated.clone();
        let app = WidgetApp::new_once(move || {
            let seen = seen.clone();
            let ran = ran.clone();
            WidgetApp::root(
                openapp_widgets::container().padding(24.).body(
                    SheetView::from_shared_model(grid.clone())
                        .selection(selection.clone())
                        .context_menu_items(move |request| {
                            seen.borrow_mut().push(request);
                            let ran = ran.clone();
                            let activated = openapp_signals::Event::new();
                            activated.listen(move |_| ran.update(|n| *n += 1));
                            vec![MenuItem::item("Run", None, "sheet.run", activated)]
                        })
                        .width(420.)
                        .height(240.),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 480.,
            height: 300.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.click_hit(&cell(&h, 0, 0));
        h.tick_until_idle();
        selected.update(|s| s.extend_to(openapp_model::CellAddr { row: 1, col: 1 }));
        h.tick_until_idle();
        let original = selected.peek();
        h.right_click_at(center(&cell(&h, 0, 1)));
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        assert_eq!(calls.borrow().last().unwrap().addr, CellAddr::new(0, 1));
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_some());
        h.press_key(Key::Escape);
        h.tick_until_idle();
        assert_eq!(activated.peek(), 0);
        h.press_key(Key::ArrowRight);
        h.tick_until_idle();
        assert_eq!(
            selected.peek().active().col,
            2,
            "Escape restores grid focus"
        );
        h.right_click_at(center(&cell(&h, 2, 0)));
        h.tick_until_idle();
        assert_eq!(
            selected.peek().active(),
            openapp_model::CellAddr { row: 2, col: 0 }
        );
        h.click_hit(
            &h.find(openapp_platform::query::Query::role(
                AxRole::MenuItem,
                Some("Run"),
            ))
            .unique_ax()
            .unwrap(),
        );
        h.tick_until_idle();
        assert_eq!(activated.peek(), 1);
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_none());
        h.chord(Modifiers::default().with_shift(true), Key::F10);
        h.tick_until_idle();
        assert_eq!(calls.borrow().last().unwrap().addr, CellAddr::new(2, 0));
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_some());
        h.press_key(Key::Home);
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert_eq!(activated.peek(), 2);
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_none());
        h.chord(Modifiers::default().with_shift(true), Key::F10);
        h.tick_until_idle();
        h.click_at(Point::new(470., 290.));
        h.tick_until_idle();
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_none());
    });
}
#[test]
fn headers_preserve_only_matching_axis_bands_and_publish_fresh_context() {
    on_main(|| {
        let selected = Signal::new(Selection2D::default());
        let selection = selected.clone();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let seen = calls.clone();
        let app = WidgetApp::new_once(move || {
            let seen = seen.clone();
            WidgetApp::root(
                SheetView::new(SparseGridModel::<CellContent>::new())
                    .selection(selection.clone())
                    .context_menu_items(move |c| {
                        seen.borrow_mut().push(c);
                        vec![MenuItem::item(
                            "Command",
                            None,
                            "misc3.menu.noop",
                            openapp_signals::Event::new(),
                        )]
                    })
                    .width(420.)
                    .height(240.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 440.,
            height: 260.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        selected.update(|s| {
            s.select_row(1);
            s.extend_row(3)
        });
        h.tick_until_idle();
        let original = selected.peek();
        let first = cell(&h, 2, 0);
        let owner = match first.target {
            openapp_platform::AxTarget::Widget(id)
            | openapp_platform::AxTarget::Item { owner: id, .. } => id,
        };
        let grid = h.widget_bounds(owner).unwrap();
        h.right_click_at(Point::new(
            (grid.origin.x + first.bounds.unwrap().origin.x) / 2.,
            center(&first).y,
        ));
        h.tick_until_idle();
        assert_eq!(selected.peek(), original);
        assert_eq!(
            calls.borrow().last().unwrap().target,
            SheetContextTarget::Row
        );
        h.press_key(Key::Escape);
        h.tick_until_idle();
        h.chord(Modifiers::default().with_shift(true), Key::F10);
        h.tick_until_idle();
        assert_eq!(
            calls.borrow().last().unwrap().target,
            SheetContextTarget::Row
        );
        h.press_key(Key::Escape);
        h.tick_until_idle();
        let hit = h
            .find(openapp_platform::query::Query::role(
                AxRole::ColumnHeader,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|n| n.node.state.col_index == Some(1))
            .unwrap();
        h.right_click_at(center(&hit));
        h.tick_until_idle();
        assert_eq!(selected.peek().mode(), SelectionAxis::Cols);
        assert_eq!(selected.peek().rects().len(), 1);
        assert_eq!(selected.peek().active().col, 1);
        assert_eq!(
            calls.borrow().last().unwrap().target,
            SheetContextTarget::Column
        );
    });
}
#[test]
fn preparation_rejection_preserves_pending_editor_and_selection() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let grid = Rc::new(SparseGridModel::<CellContent>::new());
        let selected = Signal::new(Selection2D::default());
        let selection = selected.clone();
        let allowed = Signal::new(false);
        let gate = allowed.clone();
        let calls = Signal::new(0);
        let seen = calls.clone();
        let app = WidgetApp::new_once(move || {
            let s = SheetView::from_shared_model(grid.clone()).selection(selection.clone());
            let session = s.edit_session();
            let gate = gate.clone();
            let seen = seen.clone();
            WidgetApp::root(
                s.interaction_policy(std::rc::Rc::new(sheet_policy::Policy::context(move || {
                    gate.peek() && (!session.is_editing() || session.commit())
                })))
                .context_menu_items(move |_| {
                    seen.update(|n| *n += 1);
                    vec![MenuItem::item(
                        "Command",
                        None,
                        "misc3.menu.noop",
                        openapp_signals::Event::new(),
                    )]
                })
                .width(420.)
                .height(240.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 440.,
            height: 260.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.click_hit(&cell(&h, 0, 0));
        h.press_key(Key::F2);
        h.type_str("pending");
        h.tick_until_idle();
        let before = selected.peek();
        h.right_click_at(center(&cell(&h, 1, 1)));
        h.tick_until_idle();
        assert_eq!(selected.peek(), before);
        assert_eq!(calls.peek(), 0);
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_none());
        assert!(h
            .find(openapp_platform::query::Query::role(
                AxRole::TextField,
                None
            ))
            .unique_ax()
            .is_some());
        allowed.set(true);
        h.right_click_at(center(&cell(&h, 1, 1)));
        h.tick_until_idle();
        assert_eq!(calls.peek(), 1);
        assert_eq!(
            selected.peek().active(),
            openapp_model::CellAddr { row: 1, col: 1 }
        );
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_some());
    });
}
#[test]
fn frozen_hidden_rtl_cells_and_keyboard_anchors_use_committed_geometry() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let selected = Signal::new(Selection2D::default());
            let selection = selected.clone();
            let calls = Rc::new(RefCell::new(Vec::new()));
            let seen = calls.clone();
            let app = WidgetApp::new_once(move || {
                let mut rows = AxisMetrics::new(100, 30.);
                rows.set_hidden_ranges(std::iter::once(1..2));
                let mut cols = AxisMetrics::new(100, 90.);
                cols.set_hidden_ranges(std::iter::once(1..2));
                let seen = seen.clone();
                WidgetApp::root(
                    openapp_widgets::container().padding(24.).body(
                        SheetView::new(SparseGridModel::<CellContent>::new())
                            .selection(selection.clone())
                            .row_axis(rows)
                            .col_axis(cols)
                            .frozen(Frozen::new(1, 1))
                            .context_menu_items(move |c| {
                                seen.borrow_mut().push(c);
                                vec![MenuItem::item(
                                    "Command",
                                    None,
                                    "misc3.menu.noop",
                                    openapp_signals::Event::new(),
                                )]
                            })
                            .width(420.)
                            .height(240.),
                    ),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 480.,
                height: 300.,
            })
            .unpainted()
            .install(app);
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            h.tick_until_idle();
            let hit = cell(&h, 2, 2);
            h.click_hit(&hit);
            h.right_click_at(center(&hit));
            h.tick_until_idle();
            assert_eq!(calls.borrow().last().unwrap().addr, CellAddr::new(2, 2));
            h.press_key(Key::Escape);
            h.tick_until_idle();
            h.chord(Modifiers::default().with_shift(true), Key::F10);
            h.tick_until_idle();
            assert_eq!(calls.borrow().last().unwrap().addr, CellAddr::new(2, 2));
            let bounds = h
                .find(openapp_platform::query::Query::role(AxRole::Menu, None))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            assert!(
                bounds.origin.x >= 0.
                    && bounds.origin.y >= 0.
                    && bounds.origin.x + bounds.size.width <= 480.
                    && bounds.origin.y + bounds.size.height <= 300.
            );
        }
    });
}

#[test]
fn merged_owners_mac_control_click_and_menu_end_skip_non_actions() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .replace_spans(&[openapp_model::Span::new(CellAddr::new(1, 1), 1, 2)])
            .unwrap();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let seen = calls.clone();
        let activated = Signal::new(0);
        let action = activated.clone();
        let app = WidgetApp::new_once(move || {
            let seen = seen.clone();
            let action = action.clone();
            WidgetApp::root(
                SheetView::from_shared_model(model.clone())
                    .context_menu_items(move |request| {
                        seen.borrow_mut().push(request);
                        let action = action.clone();
                        let activated = openapp_signals::Event::new();
                        activated.listen(move |_| action.update(|n| *n += 1));
                        vec![
                            MenuItem::disabled("Heading"),
                            MenuItem::item(
                                "First",
                                None,
                                "misc3.menu.noop",
                                openapp_signals::Event::new(),
                            ),
                            MenuItem::separator(),
                            MenuItem::item("Last", None, "sheet.last", activated),
                            MenuItem::separator(),
                            MenuItem::disabled("Unavailable"),
                        ]
                    })
                    .width(460.)
                    .height(260.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 480.,
            height: 280.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let merged = cell(&h, 1, 1);
        let bounds = merged.bounds.unwrap();
        let point = Point::new(
            bounds.origin.x + bounds.size.width * 0.75,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        if cfg!(target_os = "macos") {
            h.click_with(point, Modifiers::default().with_ctrl(true));
        } else {
            h.right_click_at(point);
        }
        h.tick_until_idle();
        assert_eq!(calls.borrow().last().unwrap().addr, CellAddr::new(1, 1));
        h.press_key(Key::End);
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert_eq!(activated.peek(), 1);
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .is_none());
    });
}

#[test]
fn ancestor_scroll_maps_pointer_and_keyboard_menu_anchors_to_window_space() {
    on_main(|| {
        let scroll = openapp_widgets::ScrollController::new();
        let controller = scroll.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                openapp_widgets::ScrollArea::new(
                    openapp_widgets::column()
                        .child(openapp_widgets::spacer().height(100.))
                        .child(
                            SheetView::new(SparseGridModel::<CellContent>::new())
                                .context_menu_items(|_| {
                                    vec![MenuItem::item(
                                        "Command",
                                        None,
                                        "misc3.menu.noop",
                                        openapp_signals::Event::new(),
                                    )]
                                })
                                .width(420.)
                                .height(240.),
                        )
                        .height(380.),
                )
                .with_controller(controller.clone())
                .width(440.)
                .height(240.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 480.,
            height: 280.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        scroll.scroll_to(openapp_geo::space::Point::new(0., 70.));
        h.tick_until_idle();
        let hit = cell(&h, 2, 2);
        let point = center(&hit);
        h.click_hit(&hit);
        h.right_click_at(point);
        h.tick_until_idle();
        let menu = h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        assert!(
            (menu.origin.y - point.y).abs() < 8.,
            "pointer anchor: {menu:?}, click: {point:?}"
        );
        h.press_key(Key::Escape);
        h.tick_until_idle();
        let active = cell(&h, 2, 2).bounds.unwrap();
        h.chord(Modifiers::default().with_shift(true), Key::F10);
        h.tick_until_idle();
        let menu = h
            .find(openapp_platform::query::Query::role(AxRole::Menu, None))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        assert!(
            (menu.origin.y - active.origin.y - active.size.height).abs() < 8.,
            "keyboard anchor: {menu:?}, cell: {active:?}"
        );
    });
}

#[test]
fn mixed_ranges_do_not_impersonate_whole_bands_and_keyboard_uses_the_active_area() {
    on_main(|| {
        let selected = Signal::new(Selection2D::default());
        let selection = selected.clone();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let seen = calls.clone();
        let app = WidgetApp::new_once(move || {
            let seen = seen.clone();
            WidgetApp::root(
                SheetView::new(SparseGridModel::<CellContent>::new())
                    .selection(selection.clone())
                    .context_menu_items(move |request| {
                        seen.borrow_mut().push(request);
                        vec![MenuItem::item(
                            "Command",
                            None,
                            "misc3.menu.noop",
                            openapp_signals::Event::new(),
                        )]
                    })
                    .width(420.)
                    .height(240.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 440.,
            height: 260.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        selected.update(|s| {
            s.click(openapp_model::CellAddr { row: 0, col: 0 });
            s.extend_to(openapp_model::CellAddr { row: 1, col: 1 });
            s.select_row(3);
            s.extend_row(4);
        });
        h.tick_until_idle();
        let first = cell(&h, 0, 0);
        let owner = match first.target {
            openapp_platform::AxTarget::Widget(id)
            | openapp_platform::AxTarget::Item { owner: id, .. } => id,
        };
        let bounds = h.widget_bounds(owner).unwrap();
        h.right_click_at(Point::new(
            (bounds.origin.x + first.bounds.unwrap().origin.x) / 2.,
            center(&first).y,
        ));
        h.tick_until_idle();
        assert_eq!(selected.peek().rects().len(), 1);
        assert_eq!(selected.peek().active().row, 0);
        h.press_key(Key::Escape);
        h.tick_until_idle();
        selected.update(|s| {
            s.click(openapp_model::CellAddr { row: 0, col: 0 });
            s.select_row(3);
            s.set_active_cell(openapp_model::CellAddr { row: 0, col: 0 });
        });
        h.tick_until_idle();
        assert_eq!(
            selected.peek().active(),
            openapp_model::CellAddr { row: 0, col: 0 }
        );
        let before_calls = calls.borrow().len();
        h.chord(Modifiers::default().with_shift(true), Key::F10);
        h.tick_until_idle();
        assert_eq!(
            calls.borrow().len(),
            before_calls + 1,
            "keyboard must open a fresh context"
        );
        assert_eq!(
            calls.borrow().last().unwrap().target,
            SheetContextTarget::Cell
        );
    });
}

#[test]
fn session_keyboard_focus_is_live_only_while_its_sheet_is_mounted() {
    on_main(|| {
        let sheet = SheetView::from_shared_model(Rc::new(SparseGridModel::<CellContent>::new()));
        let session = sheet.edit_session();
        assert_eq!(session.keyboard_focus(), openapp_widget::SubmitFocus::Keep);
        let mut sheet = Some(sheet);
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(sheet.take().unwrap().width(420.).height(240.))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 480.,
            height: 300.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        assert!(matches!(
            session.keyboard_focus(),
            openapp_widget::SubmitFocus::To(_)
        ));
        drop(h);
        assert_eq!(session.keyboard_focus(), openapp_widget::SubmitFocus::Keep);
    });
}
