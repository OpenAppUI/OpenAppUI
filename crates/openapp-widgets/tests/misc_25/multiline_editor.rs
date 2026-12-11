//! Canonical multiline editing, synchronous binding and sheet lifecycle.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{Accessible, Sizable, SubmitKey, WidgetApp};
use openapp_widgets::{
    text_area_bound, KeyClaim, PlainTextEditorHandle, SheetEditSession, SheetView,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn area_handle_publishes_bound_source_before_an_immediate_submit() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("seed".to_string());
        let slot = Rc::new(RefCell::new(None));
        let field = slot.clone();
        let source = value.clone();
        let app = WidgetApp::new(move || {
            let area = text_area_bound(source.clone()).accessibility_label("Input");
            *field.borrow_mut() = Some(area.handle());
            WidgetApp::root(area.build().width(320.0).height(120.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 220.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let field = slot.borrow().clone().unwrap();
        field.set_text("line one\ncafé");
        assert_eq!(value.peek(), "line one\ncafé"); // No event flush between mutation/read.
        field.replace(0..4, "first").unwrap();
        assert_eq!(value.peek(), "first one\ncafé");
    });
}
#[test]
fn multiline_sheet_newline_navigation_commit_cancel_and_local_history_share_one_editor() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_platform::clipboard::with_mock_backend(|| {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model.set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::Text("First".into())),
            );
            let selection = Signal::new(Selection2D::default());
            let session: Rc<RefCell<Option<SheetEditSession>>> = Rc::new(RefCell::new(None));
            let bind = session.clone();
            let selected = selection.clone();
            let data = model.clone();
            let app = WidgetApp::new(move || {
                let sheet = SheetView::from_shared_model(data.clone())
                    .editor_multiline(true)
                    .selection(selected.clone())
                    .row_axis(AxisMetrics::new(20, 30.0))
                    .col_axis(AxisMetrics::new(8, 90.0));
                *bind.borrow_mut() = Some(sheet.edit_session());
                WidgetApp::root(sheet.width(450.0).height(260.0))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 300.0,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            let cell = h
                .find(openapp_platform::query::Query::role(
                    openapp_a11y::AxRole::Cell,
                    None,
                ))
                .into_ax()
                .into_iter()
                .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
                .unwrap();
            let cell_bounds = cell.bounds.unwrap();
            h.click_hit(&cell);
            h.press_key(Key::F2);
            h.tick_until_idle();
            let session = session.borrow().clone().unwrap();
            assert!(matches!(
                session.text_editor(),
                Some(PlainTextEditorHandle::Area(_))
            ));
            assert!(session.text_field().is_none());
            let editor_bounds = h
                .find(openapp_platform::query::Query::label("Cell editor"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            assert_eq!(
                editor_bounds, cell_bounds,
                "multiline capability must not enlarge an ordinary cell edit"
            );
            h.chord(Modifiers::default().with_alt(true), Key::Enter);
            h.type_str("Second");
            h.tick_until_idle();
            assert_eq!(session.text(), "First\nSecond");
            let editor_bounds = h
                .find(openapp_platform::query::Query::label("Cell editor"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            assert_eq!(
                editor_bounds, cell_bounds,
                "hard lines scroll within the cell instead of moving its bounds"
            );
            let caret = h
                .app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .focused_caret_window_rect_for_test()
                .unwrap();
            assert!(
                caret.origin.y >= editor_bounds.origin.y - 0.1
                    && caret.origin.y + caret.size.height
                        <= editor_bounds.origin.y + editor_bounds.size.height + 0.1,
                "caret={caret:?} editor={editor_bounds:?}"
            );
            assert_eq!(selection.peek().active(), Cell { row: 0, col: 0 });
            h.press_key(Key::ArrowUp);
            h.press_key(Key::Home);
            h.type_str("Top ");
            h.tick_until_idle();
            assert_eq!(session.text(), "Top First\nSecond");
            h.press_key(Key::Enter);
            h.tick_until_idle();
            assert!(!session.is_editing());
            assert_eq!(selection.peek().active(), Cell { row: 1, col: 0 });
            assert_eq!(
                model.cell(CellAddr::new(0, 0)),
                Some(CellContent::Value(CellValue::Text(
                    "Top First\nSecond".into()
                )))
            );
            h.press_key(Key::F2);
            h.tick_until_idle();
            h.type_str("cancel");
            h.press_key(Key::Escape);
            h.tick_until_idle();
            assert!(!session.is_editing());
            assert!(model.cell(CellAddr::new(1, 0)).is_none());
            h.press_key(Key::F2);
            h.tick_until_idle();
            h.type_str("move up");
            h.chord(Modifiers::default().with_shift(true), Key::Enter);
            h.tick_until_idle();
            assert_eq!(selection.peek().active(), Cell { row: 0, col: 0 });
            assert_eq!(
                model.cell(CellAddr::new(1, 0)),
                Some(CellContent::Value(CellValue::Text("move up".into())))
            );
        });
    });
}
#[test]
fn area_reactive_completion_keys_preserve_modifier_shortcuts_and_normal_multiline_navigation() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("first\nsecond".to_string());
        let claims = Signal::new(KeyClaim::Only(vec![Key::Tab, Key::ArrowDown]));
        let count = Signal::new(0usize);
        let source = value.clone();
        let keys = claims.clone();
        let events = count.clone();
        let app = WidgetApp::new(move || {
            let area = text_area_bound(source.clone())
                .keys(keys.clone())
                .accessibility_label("Input")
                .submit_key(SubmitKey::AnyEnter)
                .alt_enter_newline(true);
            let n = events.clone();
            area.key_claimed().listen(move |_| n.update(|n| *n += 1));
            WidgetApp::root(area.build().width(320.0).height(180.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 250.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.click_hit(
            &h.find(openapp_platform::query::Query::label("Input"))
                .unique_ax()
                .unwrap(),
        );
        h.tick_until_idle();
        h.press_key(Key::Tab);
        h.tick_until_idle();
        assert_eq!(count.peek(), 1);
        h.chord(
            Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            Key::Character("a".into()),
        );
        h.tick_until_idle();
        h.type_str("replacement");
        h.tick_until_idle();
        assert_eq!(value.peek(), "replacement");
        h.chord(Modifiers::default().with_alt(true), Key::Enter);
        h.type_str("next");
        h.tick_until_idle();
        assert_eq!(value.peek(), "replacement\nnext");
        assert_eq!(count.peek(), 1);
        claims.set(KeyClaim::Observe);
        h.tick_until_idle();
        h.press_key(Key::ArrowUp);
        h.press_key(Key::Home);
        h.type_str("top ");
        h.tick_until_idle();
        assert_eq!(value.peek(), "top replacement\nnext");
    });
}
#[test]
fn editor_undo_owns_registered_accelerators_and_uppercase_redo_until_focus_leaves() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("seed".to_string());
        let count = Signal::new(0usize);
        let n = count.clone();
        openapp_platform_services::register_action(
            openapp_platform_services::ActionDef::new("multiline-test.undo", "Document undo")
                .shortcut(openapp_platform::Shortcut::new(
                    Modifiers::ACCELERATOR,
                    Key::Character("z".into()),
                )),
        )
        .listen(move |_| n.update(|n| *n += 1));
        let def = openapp_platform_services::MenuDef::new(
            "Edit",
            vec![openapp_platform_services::MenuItem::command(
                "multiline-test.undo",
            )],
        );
        let source = value.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                openapp_widgets::column()
                    .child(
                        text_area_bound(source.clone())
                            .accessibility_label("Input")
                            .build()
                            .width(320.0)
                            .height(120.0),
                    )
                    .child(openapp_widgets::button("Leave editor")),
            )
        })
        .with_menu_bar(def);
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 250.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.click_hit(
            &h.find(openapp_platform::query::Query::label("Input"))
                .unique_ax()
                .unwrap(),
        );
        h.tick_until_idle();
        h.chord(
            Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            Key::Character("a".into()),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "changed".into(),
            }
            .build(),
        );
        h.tick_until_idle();
        h.chord(
            Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            Key::Character("z".into()),
        );
        h.tick_until_idle();
        assert_eq!(value.peek(), "seed");
        assert_eq!(count.peek(), 0);
        let mut shift = Modifiers::accelerator_concrete(openapp_geo::Platform::current());
        shift.shift = true;
        h.chord(shift, Key::Character("Z".into()));
        h.tick_until_idle();
        assert_eq!(value.peek(), "changed");
        assert_eq!(count.peek(), 0);
        h.click_hit(
            &h.find(openapp_platform::query::Query::label("Leave editor"))
                .unique_ax()
                .unwrap(),
        );
        h.tick_until_idle();
        h.chord(
            Modifiers::accelerator_concrete(openapp_geo::Platform::current()),
            Key::Character("z".into()),
        );
        h.tick_until_idle();
        assert_eq!(count.peek(), 1);
        drop(h);
        openapp_platform_services::unregister_action(&openapp_platform_services::ActionId::from(
            "multiline-test.undo",
        ));
        {
            let mut resets = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut resets,
                openapp_platform_services::__test_resets(),
            )
            .unwrap();
            resets
                .reset_selected(&["openapp_platform_services::menu::registry"])
                .unwrap();
        }
    });
}
#[test]
fn area_context_menu_paste_synchronously_updates_the_bound_multiline_source() {
    on_main(|| {
        {
            let mut resets = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut resets,
                openapp_platform_services::__test_resets(),
            )
            .unwrap();
            resets
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .unwrap();
        }
        openapp_platform::clipboard::with_mock_backend(|| {
            openapp_text::install_default_text_model_registry_factory();
            openapp_platform_services::set_context_menu_policy(
                openapp_platform::ContextMenuPolicy::InCanvas,
            )
            .unwrap();
            openapp_platform::Clipboard::set_text("first\nsecond").unwrap();
            let value = Signal::new("seed".to_string());
            let source = value.clone();
            let handle = Rc::new(RefCell::new(None));
            let bind = handle.clone();
            let app = WidgetApp::new(move || {
                let area = text_area_bound(source.clone()).accessibility_label("Input");
                *bind.borrow_mut() = Some(area.handle());
                WidgetApp::root(area.build().width(320.0).height(120.0))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 400.0,
                height: 240.0,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            let input = h
                .find(openapp_platform::query::Query::label("Input"))
                .unique_ax()
                .unwrap();
            h.click_hit(&input);
            h.tick_until_idle();
            handle.borrow().as_ref().unwrap().select_all();
            h.tick_until_idle();
            let bounds = input.bounds.unwrap();
            h.right_click_at(openapp_geo::Point::new(
                bounds.origin.x + 12.0,
                bounds.origin.y + 12.0,
            ));
            h.tick_until_idle();
            let paste = h
                .find(openapp_platform::query::Query::role(
                    openapp_a11y::AxRole::MenuItem,
                    Some("Paste"),
                ))
                .unique_ax()
                .unwrap();
            h.click_hit(&paste);
            assert_eq!(value.peek(), "first\nsecond");
        });
        {
            let mut resets = openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                &mut resets,
                openapp_platform_services::__test_resets(),
            )
            .unwrap();
            resets
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .unwrap();
        }
    });
}
#[test]
fn multiline_editor_keeps_ime_preedit_out_of_the_bound_source_and_suppresses_completion() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let value = Signal::new("漢".to_string());
        let events = Signal::new(0usize);
        let slot = Rc::new(RefCell::new(None));
        let bind = slot.clone();
        let source = value.clone();
        let count = events.clone();
        let app = WidgetApp::new(move || {
            let area = text_area_bound(source.clone())
                .keys(KeyClaim::All)
                .accessibility_label("Input");
            *bind.borrow_mut() = Some(area.handle());
            let n = count.clone();
            area.key_claimed().listen(move |_| n.update(|n| *n += 1));
            WidgetApp::root(area.build().width(320.0).height(120.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 220.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        h.click_hit(
            &h.find(openapp_platform::query::Query::label("Input"))
                .unique_ax()
                .unwrap(),
        );
        h.tick_until_idle();
        slot.borrow().as_ref().unwrap().select(1..1);
        h.compose("字", Some((3, 3)));
        h.tick_until_idle();
        assert!(slot
            .borrow()
            .as_ref()
            .unwrap()
            .composition_range()
            .is_some());
        assert_eq!(value.peek(), "漢");
        h.press_key(Key::F4);
        h.tick_until_idle();
        assert_eq!(events.peek(), 0);
        assert_eq!(value.peek(), "漢");
        h.commit("字");
        h.tick_until_idle();
        assert_eq!(value.peek(), "漢字");
    });
}
#[test]
fn multiline_overlay_at_the_bottom_right_stays_inside_the_sheet_and_keeps_long_source_editable() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let text = (1..=20)
            .map(|n| format!("Line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        model.set_cell(
            CellAddr::new(6, 3),
            CellContent::Value(CellValue::Text(text.clone())),
        );
        let slot = Rc::new(RefCell::new(None));
        let bind = slot.clone();
        let data = model.clone();
        let app = WidgetApp::new(move || {
            let sheet = SheetView::from_shared_model(data.clone())
                .editor_multiline(true)
                .row_axis(AxisMetrics::new(20, 30.0))
                .col_axis(AxisMetrics::new(8, 90.0));
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(450.0).height(260.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let cell = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(6) && c.node.state.col_index == Some(3))
            .unwrap();
        h.click_hit(&cell);
        h.press_key(Key::F2);
        h.tick_until_idle();
        let editor = h
            .find(openapp_platform::query::Query::label("Cell editor"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        let root = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .root()
            .unwrap();
        let grid = h.widget_bounds(root).unwrap();
        assert!(
            editor.origin.x >= grid.origin.x - 0.1 && editor.origin.y >= grid.origin.y - 0.1,
            "editor={editor:?} grid={grid:?}"
        );
        assert!(
            editor.origin.x + editor.size.width <= grid.origin.x + grid.size.width + 0.1,
            "editor={editor:?} grid={grid:?}"
        );
        assert!(
            editor.origin.y + editor.size.height <= grid.origin.y + grid.size.height + 0.1,
            "editor={editor:?} grid={grid:?}"
        );
        h.type_str("!");
        h.tick_until_idle();
        assert_eq!(slot.borrow().as_ref().unwrap().text(), format!("{text}!"));
        let caret = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .focused_caret_window_rect_for_test()
            .unwrap();
        assert!(
            caret.origin.y >= editor.origin.y - 0.1,
            "caret={caret:?} editor={editor:?}"
        );
        assert!(
            caret.origin.y + caret.size.height <= editor.origin.y + editor.size.height + 0.1,
            "caret={caret:?} editor={editor:?}"
        );
        h.press_key(Key::Tab);
        h.tick_until_idle();
        assert_eq!(
            model.cell(CellAddr::new(6, 3)),
            Some(CellContent::Value(CellValue::Text(format!("{text}!"))))
        );
    });
}

#[test]
fn accessory_popup_preserves_the_cell_editor_trap_focus_and_typing() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("First".into())),
        );
        let slot = Rc::new(RefCell::new(None));
        let bind = slot.clone();
        let data = model.clone();
        let open = Signal::new(false);
        let shown = open.clone();
        let app = WidgetApp::new(move || {
            let sheet = SheetView::from_shared_model(data.clone())
                .editor_multiline(true)
                .row_axis(AxisMetrics::new(20, 30.0))
                .col_axis(AxisMetrics::new(8, 90.0));
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(
                openapp_widgets::column()
                    .child(openapp_widgets::button("Outside editor"))
                    .child(sheet.width(450.0).height(260.0))
                    .child(openapp_widget::PopupWhen::from_popup(shown.clone(), || {
                        openapp_widget::Popup::new(openapp_widgets::button("Candidate"))
                            .anchor(openapp_widget::PopupAnchor::at_point(
                                openapp_geo::Point::new(180.0, 150.0),
                            ))
                            .focus_role(openapp_widget::PopupFocus::Accessory)
                    })),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 340.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let cell = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap();
        h.click_hit(&cell);
        h.press_key(Key::F2);
        h.tick_until_idle();
        let session = slot.borrow().clone().unwrap();
        let field = session.text_editor().unwrap().widget_id().unwrap();
        assert_eq!(h.focused_widget(), Some(field));
        open.set(true);
        h.tick_until_idle();
        assert_eq!(
            h.focused_widget(),
            Some(field),
            "an accessory must retain its detached editor's focus"
        );
        let candidate = h
            .find(openapp_platform::query::Query::label("Candidate"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let outside = h
            .find(openapp_platform::query::Query::label("Outside editor"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let ring = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .tab_order();
        assert!(ring.contains(&field) && ring.contains(&candidate));
        assert!(
            !ring.contains(&outside),
            "the editor's trapping scope remains effective under its accessory"
        );
        h.type_str("X");
        h.tick_until_idle();
        assert_eq!(session.text(), "FirstX");
        open.set(false);
        h.tick_until_idle();
        assert_eq!(h.focused_widget(), Some(field));
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert_eq!(
            model.cell(CellAddr::new(0, 0)),
            Some(CellContent::Value(CellValue::Text("FirstX".into())))
        );
        assert!(h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .tab_order()
            .contains(&outside));
    });
}

#[test]
fn single_line_cell_keeps_its_geometry_focus_commit_and_cancel_with_one_edit_frame() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let slot = Rc::new(RefCell::new(None));
        let bind = slot.clone();
        let data = model.clone();
        let app = WidgetApp::new(move || {
            let sheet = SheetView::from_shared_model(data.clone())
                .editor_multiline(false)
                .row_axis(AxisMetrics::new(20, 30.0))
                .col_axis(AxisMetrics::new(8, 126.0));
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(450.0).height(260.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let cell = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap();
        let before = cell.bounds.unwrap();
        h.click_hit(&cell);
        h.press_key(Key::F2);
        h.tick_until_idle();
        let field = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::TextField,
                Some("Cell editor"),
            ))
            .unique_ax()
            .unwrap();
        assert_eq!(h.focused_widget(), field.widget_id());
        let editing = field.bounds.unwrap();
        assert_eq!(editing, before);
        h.type_str("42");
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(3.0, before.origin.y + 10.0),
            h.pixel_at_logical(8.0, before.origin.y + 10.0),
            "keyboard editing must not retain a second focus ring around the whole sheet"
        );
        if let Some(path) = Some(openapp_env::dump_dir("ledger/multiline_editor").into_os_string())
        {
            h.snapshot()
                .write_png(&std::path::PathBuf::from(path).join("single_line_cell_frame.png"));
        }
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert_eq!(
            model.cell(CellAddr::new(0, 0)),
            Some(CellContent::Value(CellValue::Int(42)))
        );
        let session = slot.borrow().clone().unwrap();
        assert!(!session.is_editing());
        assert_ne!(
            h.pixel_at_logical(3.0, before.origin.y + 10.0),
            h.pixel_at_logical(8.0, before.origin.y + 10.0),
            "normal grid keyboard navigation must retain its visible focus ring"
        );
        h.press_key(Key::F2);
        h.type_str("discard");
        h.press_key(Key::Escape);
        h.tick_until_idle();
        assert!(!session.is_editing());
        assert!(model.cell(CellAddr::new(1, 0)).is_none());
    });
}
