//! Mounted cell-action geometry, input, editor guards and bounded publication.
use crate::common::on_main;
use crate::sheet_policy;
use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, Size};
use openapp_grid::engine::{AxisMetrics, Frozen, Selection2D};
use openapp_icons::OpenIcon;
use openapp_model::{CellAddr, CellContent, CellValue, Span, SparseGridModel};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{ScrollController, SheetCellAction, SheetCellActions, SheetView};
use std::{cell::RefCell, rc::Rc};

fn action(label: &str) -> SheetCellAction {
    SheetCellAction::new(label, OpenIcon::ChevronDown)
}
#[test]
fn cell_buttons_share_pointer_keyboard_ax_and_frozen_scroll_geometry_without_changing_selection() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("City".into())),
        );
        let mut map = SheetCellActions::new();
        map.insert(CellAddr::new(0, 0), action("Filter City"));
        map.insert(CellAddr::new(0, 1), action("Filter Amount"));
        for r in 1000..5096 {
            map.insert(CellAddr::new(r, 0), action("Offscreen"));
        }
        let actions = Rc::new(map);
        let projected = actions.clone();
        let selected = Signal::new(Selection2D::default());
        let selection = selected.clone();
        let events = Signal::new(Vec::<CellAddr>::new());
        let output = events.clone();
        let scroll = ScrollController::new();
        let scrolling = scroll.clone();
        let grid = model.clone();
        let region = Rc::new(RefCell::new(None));
        let store_region = region.clone();
        let app = WidgetApp::new(move || {
            let s = SheetView::from_shared_model(grid.clone())
                .cell_actions(projected.clone())
                .selection(selection.clone())
                .scroll(scrolling.clone())
                .frozen(Frozen::new(1, 1))
                .width(420.0)
                .height(240.0);
            *store_region.borrow_mut() = Some(s.cell_action_region_factory()(CellAddr::new(0, 1)));
            let out = output.clone();
            s.cell_action_activated()
                .listen(move |a| out.update(|v| v.push(*a)));
            WidgetApp::root(openapp_widgets::container().padding(24.0).body(s))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 440.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        assert_eq!(
            h.find(openapp_platform::query::Query::role(AxRole::Button, None))
                .into_ax()
                .len(),
            2
        );
        assert_eq!(
            region
                .borrow()
                .as_ref()
                .unwrap()
                .local_rect()
                .unwrap()
                .size
                .width,
            24.0
        );
        let target = h
            .find(openapp_platform::query::Query::role(
                AxRole::Button,
                Some("Filter Amount"),
            ))
            .unique_ax()
            .unwrap();
        let rect = target.bounds.unwrap();
        let mut dark = 0;
        for y in rect.origin.y.ceil() as usize..(rect.origin.y + rect.size.height).floor() as usize
        {
            for x in
                rect.origin.x.ceil() as usize..(rect.origin.x + rect.size.width).floor() as usize
            {
                let p = h.pixel_at_logical(x as f32, y as f32);
                dark += usize::from(p[0] < 120 && p[1] < 120 && p[2] < 120);
            }
        }
        assert!(
            dark > 5,
            "native icon ink must fall inside its published button bounds"
        );
        let before = selected.peek();
        h.click_hit(&target);
        h.tick_until_idle();
        assert!(selected.peek() == before);
        assert_eq!(events.peek(), vec![CellAddr::new(0, 1)]);
        h.chord(Modifiers::default().with_alt(true), Key::ArrowDown);
        h.tick_until_idle();
        assert_eq!(events.peek().last(), Some(&CellAddr::new(0, 0)));
        h.ax_press("Filter City").expect("published filter action");
        h.tick_until_idle();
        assert_eq!(events.peek().len(), 3);
        let pinned = h
            .find(openapp_platform::query::Query::role(
                AxRole::Button,
                Some("Filter City"),
            ))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        scroll.scroll_to(openapp_geo::space::Point::new(160.0, 80.0));
        h.tick_until_idle();
        assert_eq!(
            h.find(openapp_platform::query::Query::role(
                AxRole::Button,
                Some("Filter City")
            ))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap(),
            pinned
        );
        assert!(h
            .find(openapp_platform::query::Query::role(
                AxRole::Button,
                Some("Filter Amount")
            ))
            .unique_ax()
            .is_none());
        assert!(region.borrow().as_ref().unwrap().local_rect().is_none());
        assert!(
            h.find(openapp_platform::query::Query::role(AxRole::Cell, None))
                .into_ax()
                .len()
                < 200
        );
        assert_eq!(
            h.find(openapp_platform::query::Query::role(AxRole::Button, None))
                .into_ax()
                .len(),
            1,
            "4096 distant actions stay offscreen"
        );
    });
}
#[test]
fn hidden_covered_and_rtl_cell_actions_keep_operable_native_bounds() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model
                .replace_spans(&[Span::new(CellAddr::new(1, 1), 2, 2)])
                .unwrap();
            let mut map = SheetCellActions::new();
            for (addr, label) in [
                (CellAddr::new(0, 0), "Hidden"),
                (CellAddr::new(1, 1), "Merged action"),
                (CellAddr::new(1, 2), "Covered"),
            ] {
                map.insert(addr, action(label));
            }
            let actions = Rc::new(map);
            let grid = model.clone();
            let calls = Signal::new(0);
            let counter = calls.clone();
            let app = WidgetApp::new(move || {
                let mut rows = AxisMetrics::new(100, 30.0);
                rows.set_hidden_ranges(std::iter::once(0..1));
                let mut cols = AxisMetrics::new(100, 100.0);
                cols.set_hidden_ranges(std::iter::once(0..1));
                let s = SheetView::from_shared_model(grid.clone())
                    .cell_actions(actions.clone())
                    .row_axis(rows)
                    .col_axis(cols)
                    .width(420.0)
                    .height(240.0);
                let n = counter.clone();
                s.cell_action_activated()
                    .listen(move |_| n.update(|n| *n += 1));
                WidgetApp::root(s)
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 440.0,
                height: 260.0,
            })
            .unpainted()
            .install(app);
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            h.tick_until_idle();
            assert_eq!(
                h.find(openapp_platform::query::Query::role(AxRole::Button, None))
                    .into_ax()
                    .len(),
                1
            );
            let merged = h
                .find(openapp_platform::query::Query::role(AxRole::Cell, None))
                .into_ax()
                .into_iter()
                .find(|c| c.node.state.row_span == Some(2))
                .unwrap()
                .bounds
                .unwrap();
            let button = h
                .find(openapp_platform::query::Query::role(
                    AxRole::Button,
                    Some("Merged action"),
                ))
                .unique_ax()
                .unwrap();
            let b = button.bounds.unwrap();
            assert!(
                b.origin.x >= merged.origin.x
                    && b.origin.x + b.size.width <= merged.origin.x + merged.size.width
            );
            if direction == LayoutDirection::Ltr {
                assert!(b.origin.x > merged.origin.x + merged.size.width * 0.5);
            } else {
                assert!(b.origin.x < merged.origin.x + merged.size.width * 0.5);
            }
            h.click_hit(&button);
            h.tick_until_idle();
            assert_eq!(calls.peek(), 1);
        }
    });
}
#[test]
fn rejected_preparation_retains_native_editor_buffer_and_emits_no_action() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model.set_cell(
            CellAddr::new(0, 1),
            CellContent::Value(CellValue::Text("Original".into())),
        );
        let mut map = SheetCellActions::new();
        map.insert(CellAddr::new(0, 0), action("Open header"));
        let actions = Rc::new(map);
        let allowed = Signal::new(false);
        let gate = allowed.clone();
        let calls = Signal::new(0);
        let count = calls.clone();
        let grid = model.clone();
        let session = Rc::new(RefCell::new(None));
        let handle = session.clone();
        let app = WidgetApp::new(move || {
            let a = gate.clone();
            let s = SheetView::from_shared_model(grid.clone())
                .cell_actions(actions.clone())
                .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::action(move |_| {
                    a.peek()
                })))
                .width(420.0)
                .height(240.0);
            *handle.borrow_mut() = Some(s.edit_session());
            let n = count.clone();
            s.cell_action_activated()
                .listen(move |_| n.update(|n| *n += 1));
            WidgetApp::root(s)
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 440.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let b = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(1))
            .unwrap();
        h.click_hit(&b);
        h.type_str("Pending");
        h.tick_until_idle();
        let target = h
            .find(openapp_platform::query::Query::role(
                AxRole::Button,
                Some("Open header"),
            ))
            .unique_ax()
            .unwrap();
        h.click_hit(&target);
        h.tick_until_idle();
        let editor = session.borrow().clone().unwrap();
        assert!(editor.is_editing());
        assert_eq!(editor.text(), "Pending");
        assert_eq!(calls.peek(), 0);
        assert_eq!(
            model.cell(CellAddr::new(0, 1)),
            Some(CellContent::Value(CellValue::Text("Original".into())))
        );
        allowed.set(true);
        h.click_hit(&target);
        h.tick_until_idle();
        assert!(!editor.is_editing());
        assert_eq!(calls.peek(), 1);
        assert_eq!(
            model.cell(CellAddr::new(0, 1)),
            Some(CellContent::Value(CellValue::Text("Pending".into())))
        );
    });
}

#[test]
fn narrow_headers_keep_keyboard_popup_attachments_and_reactive_actions_retire() {
    on_main(|| {
        let enabled = Signal::new(true);
        let read = enabled.clone();
        let actions = openapp_signals::derived_with_eq(
            |a: &Rc<SheetCellActions>, b: &Rc<SheetCellActions>| a.len() == b.len(),
            move || {
                let mut actions = SheetCellActions::new();
                if read.get() {
                    actions.insert(CellAddr::new(0, 0), action("Narrow action"));
                }
                Rc::new(actions)
            },
        );
        let region = Rc::new(RefCell::new(None));
        let store = region.clone();
        let calls = Signal::new(0);
        let output = calls.clone();
        let app = WidgetApp::new(move || {
            let grid = SheetView::new(SparseGridModel::<CellContent>::new())
                .cell_actions(actions.clone())
                .col_axis(AxisMetrics::new(10, 10.0))
                .width(300.0)
                .height(200.0);
            *store.borrow_mut() = Some(grid.cell_action_region_factory()(CellAddr::new(0, 0)));
            let out = output.clone();
            grid.cell_action_activated()
                .listen(move |_| out.update(|n| *n += 1));
            WidgetApp::root(grid)
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 220.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        assert!(h
            .find(openapp_platform::query::Query::role(
                AxRole::Button,
                Some("Narrow action")
            ))
            .unique_ax()
            .is_none());
        assert_eq!(
            region
                .borrow()
                .as_ref()
                .unwrap()
                .local_rect()
                .unwrap()
                .size
                .width,
            10.0
        );
        // Focus the grid through a real cell, preserving the active A1 header.
        let target = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap();
        h.click_hit(&target);
        h.chord(Modifiers::default().with_alt(true), Key::ArrowDown);
        h.tick_until_idle();
        assert_eq!(calls.peek(), 1);
        enabled.set(false);
        h.tick_until_idle();
        assert!(region.borrow().as_ref().unwrap().local_rect().is_none());
        h.chord(Modifiers::default().with_alt(true), Key::ArrowDown);
        h.tick_until_idle();
        assert_eq!(calls.peek(), 1);
    });
}

#[test]
fn compact_imported_rows_keep_cell_actions_visible_and_operable_in_both_directions() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for (height, vertical_padding) in [
                (17.9904, 0.),
                (16., 4.),
                (17.9904, 4.),
                (18., 4.),
                (15.29184, 4.),
            ] {
                let model = Rc::new(SparseGridModel::<CellContent>::new());
                let mut map = SheetCellActions::new();
                map.insert(CellAddr::new(0, 0), action("Compact filter"));
                let actions = Rc::new(map);
                let calls = Signal::new(0usize);
                let count = calls.clone();
                let scroll = ScrollController::new();
                let moving = scroll.clone();
                let region = Rc::new(RefCell::new(None));
                let attach = region.clone();
                let app = WidgetApp::new(move || {
                    let sheet = SheetView::from_shared_model(model.clone())
                        .row_axis(AxisMetrics::new(20, height))
                        .cell_style(
                            openapp_widget::InkSurfaceStyle::new()
                                .padding(openapp_geo::Insets::symmetric(vertical_padding, 4.)),
                        )
                        .col_axis(AxisMetrics::new(4, 100.))
                        .cell_actions(actions.clone())
                        .scroll(moving.clone())
                        .width(420.)
                        .height(240.);
                    *attach.borrow_mut() =
                        Some(sheet.cell_action_region_factory()(CellAddr::new(0, 0)));
                    let out = count.clone();
                    sheet
                        .cell_action_activated()
                        .listen(move |_| out.update(|v| *v += 1));
                    WidgetApp::root(openapp_widgets::container().padding(20.).body(sheet))
                });
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 480.,
                    height: 300.,
                })
                .unpainted()
                .install(app);
                h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                h.tick_until_idle();
                let button = h
                    .find(openapp_platform::query::Query::role(
                        AxRole::Button,
                        Some("Compact filter"),
                    ))
                    .unique_ax()
                    .unwrap_or_else(|| {
                        panic!("missing compact filter at {height}px, {direction:?}")
                    });
                let b = button.bounds.unwrap();
                let cell = h
                    .find(openapp_platform::query::Query::role(AxRole::Cell, None))
                    .into_ax()
                    .into_iter()
                    .find(|c| {
                        c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0)
                    })
                    .unwrap()
                    .bounds
                    .unwrap();
                assert!(
                    b.size.height >= 10.
                        && b.origin.y >= cell.origin.y
                        && b.origin.y + b.size.height <= cell.origin.y + cell.size.height + 0.01
                );
                assert!(
                    b.origin.x >= cell.origin.x
                        && b.origin.x + b.size.width <= cell.origin.x + cell.size.width + 0.01
                );
                assert!(region.borrow().as_ref().unwrap().local_rect().is_some());
                let ink = (b.origin.y.ceil() as usize
                    ..(b.origin.y + b.size.height).floor() as usize)
                    .flat_map(|y| {
                        (b.origin.x.ceil() as usize..(b.origin.x + b.size.width).floor() as usize)
                            .map(move |x| (x, y))
                    })
                    .filter(|(x, y)| {
                        let p = h.pixel_at_logical(*x as f32, *y as f32);
                        p[0] < 160 && p[1] < 160 && p[2] < 160
                    })
                    .count();
                assert!(
                    ink > 2,
                    "compact native glyph ink: {ink} at {height}px, {direction:?}"
                );
                h.click_hit(&button);
                h.tick_until_idle();
                assert_eq!(calls.peek(), 1);
                h.ax_press("Compact filter")
                    .expect("published compact filter action");
                h.tick_until_idle();
                assert_eq!(calls.peek(), 2);
                scroll.scroll_to(openapp_geo::space::Point::new(0., height * 0.5));
                h.tick_until_idle();
                assert!(
                    h.find(openapp_platform::query::Query::role(
                        AxRole::Button,
                        Some("Compact filter")
                    ))
                    .unique_ax()
                    .is_none(),
                    "partly clipped buttons must not publish an operable AX target"
                );
                scroll.scroll_to(openapp_geo::space::Point::new(0., height * 3.));
                h.tick_until_idle();
                assert!(h
                    .find(openapp_platform::query::Query::role(
                        AxRole::Button,
                        Some("Compact filter")
                    ))
                    .unique_ax()
                    .is_none());
                assert!(region.borrow().as_ref().unwrap().local_rect().is_none());
            }
        }
    });
}
