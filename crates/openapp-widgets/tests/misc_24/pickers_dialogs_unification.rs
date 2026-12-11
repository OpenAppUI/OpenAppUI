//! Cross-host regressions for the U32–U43 shared policies.
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};
use std::{cell::Cell, rc::Rc};

struct MixedFields {
    reads: Rc<Cell<usize>>,
}
impl FormFields for MixedFields {
    type Values = ();
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
    fn fields(&self) -> Vec<FormField> {
        self.reads.set(self.reads.get() + 1);
        let mut fields = vec![
            FormField::section("Heading"),
            FormField::note("Instructions"),
        ];
        for required in [false, true] {
            for help in [false, true] {
                let mut cells = vec![
                    FormField::section("Skipped cell"),
                    FormField::note("Skipped note"),
                ];
                for kind in 0..5 {
                    let name = format!("field-{required}-{help}-{kind}");
                    let kind = match kind {
                        0 => FormFieldKind::text(Signal::new(String::new())),
                        1 => FormFieldKind::password(Signal::new(String::new())),
                        2 => FormFieldKind::toggle(Signal::new(false)),
                        3 => FormFieldKind::number(Signal::new(None)),
                        _ => FormFieldKind::select(
                            Signal::new("A".into()),
                            Signal::new(vec!["A".into()]),
                        ),
                    };
                    let mut field = FormField::new(name, kind, required);
                    if help {
                        field = field.help_text("Field help");
                    }
                    cells.push(field);
                }
                fields.push(FormField::row(cells));
            }
        }
        fields
    }
}
#[test]
fn one_form_snapshot_drives_all_field_mount_and_accessibility_combinations() {
    openapp_test_worker::on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let reads = Rc::new(Cell::new(0));
        let dialog = runtime.scope_run(|| {
            FormDialog::new(
                Signal::new(true),
                MixedFields {
                    reads: reads.clone(),
                },
            )
        });
        dialog.set_last_error_for_test(Some(FormError::row_field(5, 6, "Problem")));
        openapp_signals::SignalRuntime::flush();
        let (root, _) = runtime.insert_dyn_scoped(Box::new(dialog));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 900.0,
            height: 1600.0,
        });
        assert_eq!(
            reads.get(),
            1,
            "construction and AX consume the same field snapshot"
        );
        let arena = runtime.arena();
        let mut stack = vec![root];
        let mut controls = Vec::<WidgetId>::new();
        while let Some(id) = stack.pop() {
            arena.structural_children(id, &mut stack);
            if arena.accessibility_error_message_of(id).is_some() {
                controls.push(id);
            }
        }
        // 20 eligible row cells, plus the inner focus stop of each of the 8
        // composites (4 NumberFields, 4 Comboboxes): a composite's relations
        // are stamped on the composite AND on its actual focus stop
        // (`labeled::associate_error`), so the focused node announces them.
        let inner_stops: Vec<WidgetId> = controls
            .iter()
            .filter(|id| {
                arena
                    .get(**id)
                    .is_some_and(|w| matches!(w.type_name(), "NumberField" | "Combobox"))
            })
            .filter_map(|id| {
                openapp_widget::FocusManager::focus_stops_in(&arena, *id)
                    .first()
                    .copied()
            })
            .filter(|stop| controls.contains(stop))
            .collect();
        assert_eq!(
            inner_stops.len(),
            8,
            "each composite's focus stop is associated once"
        );
        controls.retain(|id| !inner_stops.contains(id));
        assert_eq!(
            controls.len(),
            20,
            "only eligible row cells become controls"
        );
        let mut required = 0;
        let mut described = 0;
        let mut own_labels = 0;
        let mut populated_errors = 0;
        for id in controls {
            required += usize::from(arena.declared_ax_required(id));
            described += usize::from(arena.accessibility_described_by_of(id).is_some());
            if let Some(label) = arena.accessibility_labelled_by_of(id) {
                assert!(arena
                    .get(label)
                    .unwrap()
                    .accessibility()
                    .unwrap()
                    .name
                    .as_deref()
                    .unwrap()
                    .starts_with("field-"));
            } else {
                own_labels += 1;
                assert!(arena
                    .get(id)
                    .unwrap()
                    .accessibility()
                    .unwrap()
                    .name
                    .as_deref()
                    .unwrap()
                    .ends_with("-2"));
            }
            let error = arena.accessibility_error_message_of(id).unwrap();
            if arena
                .get(error)
                .unwrap()
                .accessibility()
                .and_then(|node| node.name)
                .as_deref()
                == Some("Problem")
            {
                populated_errors += 1;
                let label = arena
                    .accessibility_labelled_by_of(id)
                    .expect("the targeted Select has a label");
                assert_eq!(
                    arena
                        .get(label)
                        .unwrap()
                        .accessibility()
                        .unwrap()
                        .name
                        .as_deref(),
                    Some("field-true-true-4")
                );
            }
            assert!(
                arena.get(error).is_some(),
                "every error relation resolves in the rendered cell"
            );
        }
        assert_eq!((required, described, own_labels), (10, 10, 4));
        assert_eq!(
            populated_errors, 1,
            "error identity retains original filtered Row cell indices"
        );
    });
}

struct Rows {
    columns: Vec<openapp_model::ColumnSpec<u8>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}
impl Rows {
    fn new() -> Self {
        Rows {
            columns: vec![
                openapp_model::ColumnSpec::new(
                    0,
                    "Resizable",
                    openapp_model::ColumnWidth::Fixed(100.0),
                )
                .with_resizable(true),
                openapp_model::ColumnSpec::new(1, "Other", openapp_model::ColumnWidth::Flex(1)),
            ],
            notifier: openapp_model::Notifier::new(),
        }
    }
}
impl openapp_model::TableModel for Rows {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        2
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _: u8) -> Option<String> {
        (row < 2).then(|| format!("row {row}"))
    }
}
impl openapp_model::ModelPublisher for Rows {
    type Change = openapp_model::TableChange;
    fn notifier(&self) -> openapp_model::Notifier<Self::Change> {
        self.notifier.clone()
    }
}
#[test]
fn rejected_divider_press_still_selects_a_body_row_and_resize_does_not_reselect() {
    openapp_test_worker::on_main(|| {
        use openapp_platform::{input_recipe, Modifiers, MouseButton};
        let mut runtime = Runtime::new(WindowId::MAIN);
        let table = runtime.scope_run(|| {
            openapp_widgets::table_view(Rows::new())
                .row_height(24.0)
                .cell_template(|_, _, value: &String| openapp_widgets::text(value.clone()))
        });
        let selected = table.selection_signal();
        let (root, _) = runtime.insert_dyn_scoped(Box::new(table));
        runtime.set_root(root);
        let mut painter = openapp_paint::test_support::MockPainter::new();
        let size = Size {
            width: 400.0,
            height: 200.0,
        };
        runtime.tick(&[], size, &mut painter);
        let down = |x, y| {
            input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        };
        let up = |x, y| {
            input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        };
        runtime.tick(&[down(40.0, 38.0), up(40.0, 38.0)], size, &mut painter);
        assert_eq!(
            selected.peek().first(),
            Some(&0),
            "a rejected divider press reaches the body item host"
        );
        runtime.tick(
            &[
                down(100.0, 12.0),
                input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(170.0, 65.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
                up(170.0, 65.0),
            ],
            size,
            &mut painter,
        );
        assert_eq!(
            selected.peek().first(),
            Some(&0),
            "the held divider owns motion over another body row"
        );
        runtime.tick(&[down(40.0, 65.0), up(40.0, 65.0)], size, &mut painter);
        assert_eq!(
            selected.peek().first(),
            Some(&1),
            "ordinary selection resumes after divider release"
        );
    });
}

#[test]
fn table_resize_uses_physical_press_baseline_when_direction_changes_while_held() {
    openapp_test_worker::on_main(|| {
        use openapp_platform::{input_recipe, Modifiers, MouseButton};
        use openapp_widget::Widget;
        let mut runtime = Runtime::new(WindowId::MAIN);
        let table = runtime.scope_run(|| openapp_widgets::table_view(Rows::new()).row_height(24.0));
        let (root, _) = runtime.insert_dyn_scoped(Box::new(table));
        runtime.set_root(root);
        let size = Size {
            width: 400.0,
            height: 200.0,
        };
        let mut painter = openapp_paint::test_support::MockPainter::new();
        runtime.tick(&[], size, &mut painter);
        runtime.tick(
            &[input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(100.0, 12.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()],
            size,
            &mut painter,
        );
        runtime.set_direction_for_test(openapp_geo::LayoutDirection::Rtl);
        runtime.tick(
            &[
                input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(110.0, 12.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
                input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(110.0, 12.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ],
            size,
            &mut painter,
        );
        let table = runtime
            .widget::<openapp_widgets::TableView<Rows>>(root)
            .unwrap();
        assert_eq!(
            table.cursor_icon(openapp_geo::space::Point::new(310.0, 12.0)),
            Some(openapp_platform::CursorIcon::EwResize),
            "100px baseline + RTL delta(110-100) = 90px; its mirrored divider is at400-90"
        );
        assert_eq!(table.cursor_icon(openapp_geo::space::Point::new(360.0,12.0)),None,
            "mixing a press-time directed coordinate with a current directed coordinate incorrectly hits the24px floor");
    });
}
