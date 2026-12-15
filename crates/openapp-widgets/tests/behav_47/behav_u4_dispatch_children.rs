//! U4 dispatch: real mounted composites leave handled events to their children.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size};
use openapp_model::{
    ColumnSpec, ColumnWidth, ModelPublisher, Notifier, Selection, SelectionMode, TableChange,
    TableModel, VecModel,
};
use openapp_platform::{headless::HeadlessHarness, query::Query, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, MountSpec};
use std::{cell::Cell, rc::Rc};
fn mount(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new_once(move || WidgetApp::root(build()));
    let mut h = MountSpec::new(Size {
        width: 400.0,
        height: 260.0,
    })
    .unpainted()
    .install(app);
    h.tick_until_idle();
    h
}
fn button_centre(h: &HeadlessHarness<WidgetApp>, label: &str) -> Point {
    let b = h
        .ax_hits()
        .into_iter()
        .find(|hit| {
            hit.announced_label.as_deref() == Some(label)
                && hit.node.role == openapp_widget::AxRole::Button
        })
        .expect("the named child button")
        .bounds
        .unwrap();
    Point::new(
        b.origin.x + b.size.width * 0.5,
        b.origin.y + b.size.height * 0.5,
    )
}
#[test]
fn container_click_does_not_preempt_its_button() {
    on_main(|| {
        let child = Rc::new(Cell::new(0));
        let parent = Rc::new(Cell::new(0));
        let (c, p) = (child.clone(), parent.clone());
        let mut h = mount(move || {
            let b = button("Inner button");
            b.clicked().listen(move |_| c.set(c.get() + 1));
            let host = container().body(b);
            host.clicked().listen(move |_| p.set(p.get() + 1));
            Box::new(host)
        });
        let pos = button_centre(&h, "Inner button");
        h.click_at(pos);
        h.tick_until_idle();
        assert_eq!((child.get(), parent.get()), (1, 0));
    });
}
#[test]
fn labeled_column_leaves_caret_placement_to_its_field() {
    on_main(|| {
        let handle = Rc::new(std::cell::RefCell::new(None));
        let output = handle.clone();
        let mut h = mount(move || {
            let f = text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("alpha beta"),
            ));
            *output.borrow_mut() = Some(f.handle());
            Box::new(labeled(
                "Email",
                f.accessibility_label("Inner field").build(),
            ))
        });
        assert!(h.ax_focus("Inner field"));
        h.press_key(openapp_platform::Key::End);
        h.tick_until_idle();
        let b = h
            .find(Query::label("Inner field"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        h.click_at(Point::new(
            b.origin.x + 8.0,
            b.origin.y + b.size.height * 0.5,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle
                .borrow()
                .as_ref()
                .unwrap()
                .caret()
                .unwrap()
                .position_value()
                .0,
            0,
            "the field receives the real press and places its caret at the start"
        );
    });
}
#[test]
fn selectable_row_leaves_handled_activation_to_the_button() {
    on_main(|| {
        let child = Rc::new(Cell::new(0));
        let parent = Rc::new(Cell::new(0));
        let (c, p) = (child.clone(), parent.clone());
        let mut h = mount(move || {
            let b = button("Row button");
            b.clicked().listen(move |_| c.set(c.get() + 1));
            let row = selectable_row(b);
            row.activated().listen(move |_| p.set(p.get() + 1));
            Box::new(row)
        });
        let pos = button_centre(&h, "Row button");
        h.click_at(pos);
        h.tick_until_idle();
        assert_eq!((child.get(), parent.get()), (1, 0));
    });
}
#[test]
fn combobox_capture_opens_and_the_same_press_focuses_its_field() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(
                Combobox::new(Signal::new("alpha".to_owned()))
                    .options(Signal::new(vec!["alpha".to_owned(), "beta".to_owned()]))
                    .option_label(|s: &String| s.clone()),
            )
        });
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let field = rt.find(Query::type_name("TextField"))[0];
        let b = h.widget_bounds(field).unwrap();
        h.click_at(Point::new(
            b.origin.x + 8.0,
            b.origin.y + b.size.height * 0.5,
        ));
        h.tick_until_idle();
        assert_eq!(h.focused_widget(), Some(field));
        assert_eq!(
            h.app().runtime(WindowId::MAIN).unwrap().popup_stack_depth(),
            1,
            "explicit capture opens the accessory popup before the field handles the press"
        );
    });
}
fn selected() -> Signal<Selection<String>> {
    Signal::new(Selection::new(SelectionMode::Single))
}
#[test]
fn list_selects_the_row_and_lets_its_button_act() {
    on_main(|| {
        let sel = Signal::new(Selection::new(SelectionMode::Multiple));
        let selected = sel.clone();
        let clicked = Rc::new(Cell::new(0));
        let count = clicked.clone();
        let mut h = mount(move || {
            Box::new(
                list_view(
                    VecModel::from(vec!["List cell".to_owned()]),
                    move |v: &String, _| {
                        let b = button(v.clone());
                        let count = count.clone();
                        b.clicked().listen(move |_| count.set(count.get() + 1));
                        b
                    },
                )
                .selection(selected, |v: &String| v.clone())
                .height(120.0),
            )
        });
        let pos = button_centre(&h, "List cell");
        h.click_at(pos);
        h.tick_until_idle();
        assert_eq!(clicked.get(), 1);
        assert!(sel.peek().contains(&"List cell".to_owned()));
        let pos = button_centre(&h, "List cell");
        h.click_at(pos);
        h.tick_until_idle();
        assert_eq!(clicked.get(), 2);
        assert!(
            !sel.peek().contains(&"List cell".to_owned()),
            "one selection toggle per press"
        );
    });
}
struct Rows {
    columns: Vec<ColumnSpec<u8>>,
    notifier: Notifier<TableChange>,
}
impl TableModel for Rows {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        1
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, _: usize, _: u8) -> Option<String> {
        Some("Table cell".into())
    }
}
impl ModelPublisher for Rows {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}
#[test]
fn table_selects_the_row_and_lets_its_button_act() {
    on_main(|| {
        let sel = Signal::new(Selection::new(SelectionMode::Multiple));
        let selected = sel.clone();
        let clicked = Rc::new(Cell::new(0));
        let count = clicked.clone();
        let mut h = mount(move || {
            Box::new(
                table_view(Rows {
                    columns: vec![ColumnSpec::new(0, "Header", ColumnWidth::Fixed(260.0))],
                    notifier: Notifier::new(),
                })
                .cell_template(move |_, _, v| {
                    let b = button(v.clone());
                    let c = count.clone();
                    b.clicked().listen(move |_| c.set(c.get() + 1));
                    b
                })
                .selection(selected, |row: &TableRow<'_, Rows>| row.cell(0).unwrap())
                .height(160.0),
            )
        });
        let pos = button_centre(&h, "Table cell");
        h.click_at(pos);
        h.tick_until_idle();
        assert_eq!(clicked.get(), 1);
        assert!(sel.peek().contains(&"Table cell".to_owned()));
        let pos = button_centre(&h, "Table cell");
        h.click_at(pos);
        h.tick_until_idle();
        assert_eq!(clicked.get(), 2);
        assert!(
            !sel.peek().contains(&"Table cell".to_owned()),
            "one selection toggle per press"
        );
    });
}
struct PolicyRestore(openapp_test_worker::reset_registry::Registry);
impl Drop for PolicyRestore {
    fn drop(&mut self) {
        self.0
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
    }
}
#[test]
fn inner_editor_context_menu_wins_over_its_outer_host() {
    on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
        openapp_platform_services::set_context_menu_policy(
            openapp_platform::ContextMenuPolicy::InCanvas,
        )
        .unwrap();
        let _restore = PolicyRestore(registry);
        openapp_platform::clipboard::with_mock_backend(|| {
            // Two hosts share the capability vocabulary, not a second policy on one editor.
            let mut h = mount(|| {
                Box::new(
                    container()
                        .body(
                            text_field(openapp_text::EditHistory::new(
                                openapp_text::GapBuffer::from("alpha"),
                            ))
                            .spellcheck(false)
                            .context_menu(|_, d| {
                                Some(Menu::new(vec![d.item("Inner action", "inner")]))
                            })
                            .accessibility_label("Editor menu")
                            .build(),
                        )
                        .context_menu(|_, d| {
                            Some(Menu::new(vec![d.item("Outer action", "outer")]))
                        }),
                )
            });
            let b = h
                .find(Query::label("Editor menu"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            h.right_click_at(Point::new(b.origin.x + 8.0, b.origin.y + 8.0));
            h.tick_until_idle();
            assert!(h.find(Query::label("Inner action")).unique_ax().is_some());
            assert!(h.find(Query::label("Outer action")).unique_ax().is_none());
        });
    });
}

fn editable_cell_press(table: bool) {
    let sel = selected();
    let selection = sel.clone();
    let mut h = mount(move || {
        let field = || {
            text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("alpha"),
            ))
            .accessibility_label("Editable cell")
            .build()
        };
        if table {
            Box::new(
                table_view(Rows {
                    columns: vec![ColumnSpec::new(0, "Header", ColumnWidth::Fixed(260.0))],
                    notifier: Notifier::new(),
                })
                .cell_template(move |_, _, _| field())
                .selection(selection, |row: &TableRow<'_, Rows>| row.cell(0).unwrap())
                .height(160.0),
            )
        } else {
            Box::new(
                list_view(
                    VecModel::from(vec!["List cell".to_owned()]),
                    move |_: &String, _| field(),
                )
                .selection(selection, |v: &String| v.clone())
                .height(120.0),
            )
        }
    });
    let b = h
        .find(Query::label("Editable cell"))
        .unique_ax()
        .unwrap()
        .bounds
        .unwrap();
    h.mouse_down(Point::new(
        b.origin.x + 12.0,
        b.origin.y + b.size.height * 0.5,
    ));
    h.tick_until_idle();
    assert!(
        sel.peek().contains(&if table {
            "Table cell".into()
        } else {
            "List cell".into()
        }),
        "the host selects even though the TextField handles the press"
    );
    assert_eq!(
        h.focused_widget(),
        h.find(Query::label("Editable cell"))
            .unique_ax()
            .unwrap()
            .widget_id()
    );
}
#[test]
fn list_selects_before_an_editable_cell_handles_the_press() {
    on_main(|| editable_cell_press(false));
}
#[test]
fn table_selects_before_an_editable_cell_handles_the_press() {
    on_main(|| editable_cell_press(true));
}

#[test]
fn sheet_selects_before_its_widget_cell_field_handles_the_press() {
    on_main(|| {
        use openapp_grid::engine::{AxisMetrics, Selection2D};
        use openapp_model::{CellAddr, CellContent, SparseGridModel};
        let sel = Signal::new(Selection2D::default());
        let selection = sel.clone();
        let mut h = mount(move || {
            let model = SparseGridModel::<CellContent>::new();
            model.set_cell(CellAddr::new(0, 1), model.new_widget_cell());
            Box::new(
                sheet_view(model)
                    .row_axis(AxisMetrics::new(4, 40.0))
                    .col_axis(AxisMetrics::new(3, 140.0))
                    .selection(selection)
                    .widget_cells(|_, _, _| {
                        text_field(openapp_text::EditHistory::new(
                            openapp_text::GapBuffer::from("alpha"),
                        ))
                        .spellcheck(false)
                        .accessibility_label("Sheet field")
                        .build()
                    }),
            )
        });
        let b = h
            .find(Query::label("Sheet field"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        h.mouse_down(Point::new(
            b.origin.x + 12.0,
            b.origin.y + b.size.height * 0.5,
        ));
        h.tick_until_idle();
        assert!(
            sel.peek().contains(CellAddr::new(0, 1)),
            "a handled widget-cell press still selects the cell"
        );
        assert_eq!(
            h.focused_widget(),
            h.find(Query::label("Sheet field"))
                .unique_ax()
                .unwrap()
                .widget_id()
        );
    });
}

struct PassiveFocus;
impl openapp_widget::Renderable for PassiveFocus {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PassiveFocus {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 32.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
}
#[test]
fn selectable_row_handles_an_unhandled_release_even_with_a_child_tab_stop() {
    on_main(|| {
        let activated = Rc::new(Cell::new(0));
        let count = activated.clone();
        let mut h = mount(move || {
            let row = selectable_row(PassiveFocus);
            row.activated().listen(move |_| count.set(count.get() + 1));
            Box::new(row)
        });
        let child = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(Query::of::<PassiveFocus>())[0];
        let b = h.widget_bounds(child).unwrap();
        h.click_at(Point::new(b.origin.x + 10.0, b.origin.y + 10.0));
        h.tick_until_idle();
        assert_eq!(activated.get(), 1);
    });
}
#[test]
fn capture_trace_census_has_no_unlisted_handled_ancestor() {
    on_main(|| {
        let trace = openapp_trace::TestSubscriber::install();
        let mut h = mount(|| {
            Box::new(
                column()
                    .child(container().body(button("Trace child")))
                    .child(labeled(
                        "Trace field label",
                        text_field(openapp_text::EditHistory::new(
                            openapp_text::GapBuffer::from("alpha"),
                        ))
                        .spellcheck(false)
                        .accessibility_label("Trace field")
                        .build(),
                    ))
                    .child(selectable_row(button("Trace row")))
                    .child(
                        Combobox::new(Signal::new("alpha".to_owned()))
                            .options(Signal::new(vec!["alpha".to_owned()]))
                            .option_label(|s: &String| s.clone()),
                    ),
            )
        });
        let pos = button_centre(&h, "Trace child");
        h.click_at(pos);
        h.tick_until_idle();
        let pos = button_centre(&h, "Trace row");
        h.click_at(pos);
        h.tick_until_idle();
        let b = h
            .find(Query::label("Trace field"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        h.click_at(Point::new(b.origin.x + 8.0, b.origin.y + 8.0));
        h.tick_until_idle();
        let field = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(Query::type_name("TextField"))
            .last()
            .copied()
            .unwrap();
        let b = h.widget_bounds(field).unwrap();
        h.click_at(Point::new(b.origin.x + 8.0, b.origin.y + 8.0));
        h.tick_until_idle();
        let records = trace.subscriber().records();
        let field = |r: &openapp_trace::TraceRecord, key: &str| {
            r.fields.iter().find_map(|(k, v)| {
                if k == key {
                    match v {
                        openapp_trace::OwnedFieldValue::Str(s) => Some(s.clone()),
                        _ => None,
                    }
                } else {
                    None
                }
            })
        };
        let mut count = std::collections::BTreeMap::<String, usize>::new();
        let mut handled = Vec::new();
        for r in records.iter().filter(|r| {
            r.name == "widget::handle" && field(r, "phase").as_deref() == Some("capture")
        }) {
            let ty = field(r, "type_name").unwrap();
            *count.entry(ty.clone()).or_default() += 1;
            if records.iter().any(|result| {
                result.name == "widget::handle.result"
                    && result.parent == r.id
                    && field(result, "result").as_deref() == Some("Handled")
            }) {
                handled.push(ty);
            }
        }
        assert!(
            count.get("Combobox").is_some_and(|n| *n > 0),
            "census must exercise the legitimate opener"
        );
        assert!(count.get("Container").is_some_and(|n| *n > 0));
        assert!(count.get("Column").is_some_and(|n| *n > 0));
        assert!(
            handled.is_empty(),
            "all observed capture hooks pass in these non-chrome scenes: {handled:?}"
        );
        let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .parent()
            .unwrap()
            .join("style-axes-evidence/u4-dispatch");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("capture-trace-census.json"),serde_json::to_vec_pretty(&serde_json::json!({"capture_invocations":count,"handled":handled,"record_count":records.len()})).unwrap()).unwrap();
        println!(
            "U4_CAPTURE_CENSUS {:?}",
            out.join("capture-trace-census.json")
        );
    });
}

#[test]
fn disabled_child_leaves_activation_to_an_enabled_parent() {
    on_main(|| {
        for disabled_parent in [false, true] {
            let child = Rc::new(Cell::new(0));
            let parent = Rc::new(Cell::new(0));
            let (c, p) = (child.clone(), parent.clone());
            let mut h = mount(move || {
                let b = button("Disabled inner").disabled(true);
                b.clicked().listen(move |_| c.set(c.get() + 1));
                let host = container().disabled(disabled_parent).body(b);
                host.clicked().listen(move |_| p.set(p.get() + 1));
                Box::new(host)
            });
            let pos = button_centre(&h, "Disabled inner");
            h.click_at(pos);
            h.tick_until_idle();
            assert_eq!(child.get(), 0);
            assert_eq!(
                parent.get(),
                usize::from(!disabled_parent),
                "only enabled ancestors receive activation"
            );
        }
    });
}
