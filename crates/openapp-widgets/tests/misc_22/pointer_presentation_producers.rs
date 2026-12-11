//! Mounted stationary coverage for the editor cursor producer family.
use crate::rda_source;
use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{CursorIcon, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Styled, Widget};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

#[test]
fn editor_family_explicit_cursor_updates_at_stationary_pointer() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for family in [
            "TextField",
            "TextArea",
            "RichTextField",
            "RichTextArea",
            "CodeArea",
            "RichDocArea",
        ] {
            let mut runtime = Runtime::new(WindowId::MAIN);
            let (widget, icon): (Box<dyn Widget>, _) = runtime.scope_run(|| {
                let icon = Signal::new(CursorIcon::IBeam);
                let value = Signal::new("document".to_owned());
                let widget: Box<dyn Widget> = match family {
                    "TextField" => Box::new(
                        openapp_widgets::text_field_bound(value)
                            .cursor(icon.clone())
                            .build(),
                    ),
                    "TextArea" => Box::new(
                        openapp_widgets::text_area_bound(value)
                            .cursor(icon.clone())
                            .build(),
                    ),
                    "RichTextField" => Box::new(
                        openapp_widgets::rich_text_field_bound(value)
                            .cursor(icon.clone())
                            .build(),
                    ),
                    "RichTextArea" => Box::new(
                        openapp_widgets::rich_text_area_bound(value)
                            .cursor(icon.clone())
                            .build(),
                    ),
                    "CodeArea" => Box::new(
                        openapp_widgets::code_area(openapp_text::EditHistory::new(
                            openapp_text::GapBuffer::from("document".to_owned()),
                        ))
                        .cursor(icon.clone()),
                    ),
                    "RichDocArea" => {
                        Box::new(openapp_widgets::rich_doc_area().cursor(icon.clone()))
                    }
                    _ => unreachable!(),
                };
                (widget, icon)
            });
            let (root, _) = runtime.insert_dyn_scoped(widget);
            runtime.set_root(root);
            let calls = Rc::new(RefCell::new(Vec::new()));
            let sink = calls.clone();
            runtime.bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                        Rc::new(move |icon| sink.borrow_mut().push(icon));
                    std::rc::Rc::new(move |event| match event {
                        openapp_widgets_testkit::WindowSinkEvent::CursorIcon(value) => {
                            callback(value);
                            true
                        }
                        _ => true,
                    })
                }),
            ));
            let size = Size {
                width: 500.0,
                height: 200.0,
            };
            runtime.layout(size);
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(10.0, 10.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::IBeam,
                "{family}"
            );
            icon.set(CursorIcon::Crosshair);
            runtime.tick(&[], size, &mut MockPainter::new());
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Crosshair,
                "{family}"
            );
            assert_eq!(
                calls.borrow().last(),
                Some(&CursorIcon::Crosshair),
                "{family}: native sink"
            );
            let count = calls.borrow().len();
            runtime.tick(&[], size, &mut MockPainter::new());
            assert_eq!(
                calls.borrow().len(),
                count,
                "{family}: unchanged result deduplicates"
            );
        }
    });
}

fn mounted(widget: Box<dyn Widget>, mut runtime: Runtime, size: Size) -> Runtime {
    let (root, _) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(root);
    runtime.bind_window_sink(std::rc::Rc::new(
        openapp_widgets_testkit::RecordingWindowSink::with_observer({
            let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> = Rc::new(|_| {});
            std::rc::Rc::new(move |event| match event {
                openapp_widgets_testkit::WindowSinkEvent::CursorIcon(value) => {
                    callback(value);
                    true
                }
                _ => true,
            })
        }),
    ));
    runtime.layout(size);
    runtime
}

fn idle_expect(runtime: &mut Runtime, size: Size, icon: CursorIcon) {
    runtime.tick(&[], size, &mut MockPainter::new());
    assert_eq!(runtime.last_resolved_cursor(), icon);
}

#[test]
fn split_view_fraction_moves_seam_away_and_back_without_mousemove() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        let (widget, fraction) = runtime.scope_run(|| {
            let fraction = Signal::new(vec![0.5, 1.0 - (0.5)]);
            (
                openapp_widgets::Splitter::new_boxed(vec![
                    (openapp_widgets_testkit::test_box(20.0, 20.0)).into_boxed_widget(),
                    (openapp_widgets_testkit::test_box(20.0, 20.0)).into_boxed_widget(),
                ])
                .sizes(fraction.clone()),
                fraction,
            )
        });
        let size = Size {
            width: 800.0,
            height: 200.0,
        };
        let mut runtime = mounted(Box::new(widget), runtime, size);
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = Point::new(400.0, 100.0);
            let runtime: &mut Runtime = __w606_input_0;
            let point: Point = __w606_input_1;
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: point,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(runtime.last_resolved_cursor(), CursorIcon::EwResize);
        fraction.set(vec![0.25, 1.0 - (0.25)]);
        idle_expect(&mut runtime, size, CursorIcon::Default);
        fraction.set(vec![0.5, 1.0 - (0.5)]);
        idle_expect(&mut runtime, size, CursorIcon::EwResize);
    });
}

#[test]
fn sidebar_width_moves_each_attachment_edge_without_mousemove() {
    on_main(|| {
        use openapp_widget::Sizable;
        for position in [
            openapp_widgets::SidebarPosition::Leading,
            openapp_widgets::SidebarPosition::Trailing,
        ] {
            let runtime = Runtime::new(WindowId::MAIN);
            let (widget, width) = runtime.scope_run(|| {
                let width = Signal::new(200.0);
                (
                    openapp_widgets::Sidebar::new(openapp_widgets_testkit::test_box(20.0, 20.0))
                        .position(position)
                        .resizable(true)
                        .resizable_width_range(0.0..=f32::INFINITY)
                        .resizable_width(width.clone())
                        .width(openapp_style::Dimension::Px(400.0)),
                    width,
                )
            });
            let size = Size {
                width: 400.0,
                height: 200.0,
            };
            let mut runtime = mounted(Box::new(widget), runtime, size);
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = Point::new(200.0, 100.0);
                let runtime: &mut Runtime = __w606_input_0;
                let point: Point = __w606_input_1;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: point,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(runtime.last_resolved_cursor(), CursorIcon::EwResize);
            width.set(280.0);
            runtime.layout(size); // target arms the existing Sidebar tween
            runtime.advance_animations(std::time::Duration::from_secs(1));
            idle_expect(&mut runtime, size, CursorIcon::Default);
            width.set(200.0);
            runtime.layout(size);
            runtime.advance_animations(std::time::Duration::from_secs(1));
            idle_expect(&mut runtime, size, CursorIcon::EwResize);
        }
    });
}

#[test]
fn sheet_model_resize_moves_header_regions_without_mousemove() {
    on_main(|| {
        for column in [true, false] {
            let runtime = Runtime::new(WindowId::MAIN);
            let widget = runtime.scope_run(|| {
                openapp_widgets::SheetView::new(openapp_model::SparseGridModel::new())
            });
            let size = Size {
                width: 600.0,
                height: 300.0,
            };
            let mut runtime = mounted(Box::new(widget), runtime, size);
            let (native_header_w, native_header_h) =
                with_sheet(&runtime, |sheet| sheet.header_bands_for_test());
            let (point, icon) = if column {
                (
                    Point::new(native_header_w + 3.0 * 80.0, native_header_h * 0.5),
                    CursorIcon::EwResize,
                )
            } else {
                // Row 2's bottom divider at the stock sheet row (the cells'
                // content size × the density).
                (
                    Point::new(
                        native_header_w * 0.5,
                        native_header_h + 3.0 * openapp_widgets_testkit::stock_small_row(),
                    ),
                    CursorIcon::NsResize,
                )
            };
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = point;
                let runtime: &mut Runtime = __w606_input_0;
                let point: Point = __w606_input_1;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: point,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(runtime.last_resolved_cursor(), icon);
            if column {
                with_sheet(&runtime, |sheet| {
                    sheet.model().set_col_width(2, 120.0);
                });
            } else {
                with_sheet(&runtime, |sheet| {
                    sheet.model().set_row_height(2, 35.0);
                });
            }
            idle_expect(&mut runtime, size, CursorIcon::Default);
            if column {
                with_sheet(&runtime, |sheet| {
                    sheet.model().set_col_width(2, 80.0);
                });
            } else {
                with_sheet(&runtime, |sheet| {
                    sheet
                        .model()
                        .set_row_height(2, openapp_widgets_testkit::stock_small_row());
                });
            }
            idle_expect(&mut runtime, size, icon);
        }
    });
}

#[test]
fn structural_declaration_consumers_refresh_stationary_native_cursor() {
    on_main(|| {
        use openapp_widget::Sizable;
        for family in [
            "Column",
            "Row",
            "Text",
            "GroupBox",
            "Image",
            "Toolbar",
            "Icon",
            "LcdDisplay",
            // badge-chip-styled: both carry a `StyleProps` now, so a declared
            // cursor reaches the pointer through it like any other.
            "Badge",
            "Chip",
            "DatePicker",
        ] {
            let runtime = Runtime::new(WindowId::MAIN);
            let (widget, icon): (Box<dyn Widget>, _) = runtime.scope_run(|| {
                let icon = Signal::new(CursorIcon::Pointer);
                macro_rules! sized {
                    ($widget:expr) => {
                        Box::new(
                            $widget
                                .cursor(icon.clone())
                                .width(openapp_style::Dimension::Px(300.0))
                                .height(openapp_style::Dimension::Px(100.0)),
                        ) as Box<dyn Widget>
                    };
                }
                let widget = match family {
                    "Column" => sized!(openapp_widgets::column()),
                    "Row" => sized!(openapp_widgets::row()),
                    "Text" => sized!(openapp_widgets::text("text")),
                    "GroupBox" => sized!(openapp_widgets::group_box("Group")),
                    // Empty local bytes exercise the placeholder; no network or filesystem I/O.
                    "Image" => sized!(openapp_widgets::image(openapp_paint::ImageSource::Bytes(
                        std::sync::Arc::from([])
                    ))),
                    "Toolbar" => sized!(openapp_widgets::toolbar()),
                    "Icon" => sized!(openapp_widgets::icon(
                        openapp_paint::Icon::template(
                            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>"#,
                        )
                        .unwrap()
                    )),
                    "LcdDisplay" => sized!(openapp_widgets::lcd_display("8")),
                    "Badge" => sized!(openapp_widgets::Badge::count(5u32)),
                    "Chip" => sized!(openapp_widgets::chip("Tag")),
                    "DatePicker" => sized!(openapp_widgets::date_picker(Signal::new(Some(
                        openapp_widgets::CalendarDate {
                            year: 2026,
                            month: 9,
                            day: 20,
                        }
                    )))),
                    _ => unreachable!(),
                };
                (widget, icon)
            });
            let size = Size {
                width: 300.0,
                height: 100.0,
            };
            let mut runtime = mounted(widget, runtime, size);
            let calls = Rc::new(RefCell::new(Vec::new()));
            let sink = calls.clone();
            runtime.bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                        Rc::new(move |icon| sink.borrow_mut().push(icon));
                    std::rc::Rc::new(move |event| match event {
                        openapp_widgets_testkit::WindowSinkEvent::CursorIcon(value) => {
                            callback(value);
                            true
                        }
                        _ => true,
                    })
                }),
            ));
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = Point::new(10.0, 10.0);
                let runtime: &mut Runtime = __w606_input_0;
                let point: Point = __w606_input_1;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: point,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Pointer,
                "{family}"
            );
            icon.set(CursorIcon::Crosshair);
            idle_expect(&mut runtime, size, CursorIcon::Crosshair);
            assert_eq!(
                calls.borrow().last(),
                Some(&CursorIcon::Crosshair),
                "{family}"
            );
        }
    });
}

#[test]
fn sheet_fill_grip_moves_with_model_column_width_without_mousemove() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        let widget = runtime.scope_run(|| {
            let widget = openapp_widgets::SheetView::new(openapp_model::SparseGridModel::new())
                .with_fill_handle(true);
            let mut selection = openapp_grid::engine::Selection2D::default();
            selection.click(openapp_model::CellAddr { row: 0, col: 0 });
            widget.set_selection_for_test(selection);
            widget
        });
        let size = Size {
            width: 600.0,
            height: 300.0,
        };
        let mut runtime = mounted(Box::new(widget), runtime, size);
        let (native_header_w, native_header_h) =
            with_sheet(&runtime, |sheet| sheet.header_bands_for_test());
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = Point::new(
                native_header_w + 80.0,
                native_header_h + openapp_widgets_testkit::stock_small_row(),
            );
            let runtime: &mut Runtime = __w606_input_0;
            let point: Point = __w606_input_1;
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: point,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Crosshair);
        with_sheet(&runtime, |sheet| {
            sheet.model().set_col_width(0, 120.0);
        });
        idle_expect(&mut runtime, size, CursorIcon::Default);
        with_sheet(&runtime, |sheet| {
            sheet.model().set_col_width(0, 80.0);
        });
        idle_expect(&mut runtime, size, CursorIcon::Crosshair);
    });
}

#[derive(Clone)]
struct LeafTree {
    /// Shared by the clones (the publisher a `ModelReactivity` handle was).
    notifier: std::rc::Rc<openapp_model::TreeNotifier>,
}
impl LeafTree {
    fn label(&self) -> &str {
        "Leaf"
    }
    fn is_expandable(&self) -> bool {
        false
    }
}

impl std::fmt::Display for LeafTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
impl openapp_model::TreeNavigation for LeafTree {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, _: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(vec![])
    }
}

impl openapp_model::ModelPublisher for LeafTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        (*self.notifier).clone()
    }
}

impl openapp_model::TreeModel for LeafTree {
    type Item = Self;

    fn parent_untracked(&self, _id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, _id)
    }

    fn item_untracked(&self, _id: u32) -> Option<Self> {
        let node: &Self = { self };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, _id: u32) -> bool {
        let node: &Self = { self };
        node.is_expandable()
    }
}

#[test]
fn inherited_cursor_producers_preserve_reactive_parent_declaration() {
    on_main(|| {
        // This exact fixture mounts FindBar's real embedded editable field.
        openapp_text::install_default_text_model_registry_factory();
        for family in ["ListView", "Tree", "InlineFilePicker", "FindBar"] {
            let runtime = Runtime::new(WindowId::MAIN);
            let (widget, icon): (Box<dyn Widget>, _) = runtime.scope_run(|| {
                let child: Box<dyn Widget> = match family {
                    "ListView" => Box::new(openapp_widgets::list_view(
                        openapp_model::RangeModel::new(0..1),
                        |_, _| openapp_widgets_testkit::test_box(100.0, 24.0),
                    )),
                    "Tree" => Box::new(openapp_widgets::Tree::new(
                        LeafTree {
                            notifier: Default::default(),
                        },
                        openapp_widgets::TreeCell::display,
                    )),
                    "InlineFilePicker" => Box::new(openapp_widgets::inline_file_picker(
                        std::env::temp_dir().join("openapp-cursor-no-such-fixture-root"),
                    )),
                    "FindBar" => Box::new(openapp_widgets::find_bar().build()),
                    _ => unreachable!(),
                };
                let icon = Signal::new(CursorIcon::Pointer);
                (
                    Box::new(
                        openapp_widgets::container()
                            .cursor(icon.clone())
                            .body(child),
                    ) as Box<dyn Widget>,
                    icon,
                )
            });
            let size = Size {
                width: 500.0,
                height: 200.0,
            };
            let mut runtime = mounted(widget, runtime, size);
            // Top-left chrome avoids the FindBar's embedded TextField, which
            // deliberately owns an intrinsic IBeam rather than inheriting.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = Point::new(2.0, 2.0);
                let runtime: &mut Runtime = __w606_input_0;
                let point: Point = __w606_input_1;
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: point,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Pointer,
                "{family}"
            );
            icon.set(CursorIcon::Crosshair);
            idle_expect(&mut runtime, size, CursorIcon::Crosshair);
        }
    });
}

fn with_sheet<R>(runtime: &Runtime, f: impl FnOnce(&openapp_widgets::SheetView) -> R) -> R {
    let arena = runtime.arena();
    let sheet = (arena.get(runtime.root().unwrap()).unwrap() as &dyn std::any::Any)
        .downcast_ref::<openapp_widgets::SheetView>()
        .unwrap();
    f(sheet)
}

#[test]
fn sheet_programmatic_selection_moves_fill_grip_without_mousemove() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        let widget = runtime.scope_run(|| {
            openapp_widgets::SheetView::new(openapp_model::SparseGridModel::new())
                .with_fill_handle(true)
        });
        let size = Size {
            width: 600.0,
            height: 300.0,
        };
        let mut runtime = mounted(Box::new(widget), runtime, size);
        let (native_header_w, native_header_h) =
            with_sheet(&runtime, |sheet| sheet.header_bands_for_test());
        let select = |runtime: &Runtime, col| {
            with_sheet(runtime, |sheet| {
                let mut selection = openapp_grid::engine::Selection2D::default();
                selection.click(openapp_model::CellAddr { row: 0, col });
                sheet.set_selection_for_test(selection);
            })
        };
        select(&runtime, 0);
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = Point::new(
                native_header_w + 80.0,
                native_header_h + openapp_widgets_testkit::stock_small_row(),
            );
            let runtime: &mut Runtime = __w606_input_0;
            let point: Point = __w606_input_1;
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: point,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Crosshair);
        select(&runtime, 1);
        idle_expect(&mut runtime, size, CursorIcon::Default);
        select(&runtime, 0);
        idle_expect(&mut runtime, size, CursorIcon::Crosshair);
    });
}

#[test]
fn cursor_producer_inventory_requires_explicit_accounting_for_new_sources() {
    use std::{collections::BTreeMap, path::Path};
    // The per-widget cursor PRODUCERS: a widget that overrides
    // `Widget::cursor_icon` answers the pointer itself. Updating this list
    // requires updating docs/pointer-producer-coverage.md and adding the
    // appropriate mounted acceptance sequence.
    //
    // The DECLARED cursor is no longer a per-widget fact (card
    // `style-one-storage`): `.cursor(..)` is a property of the one style
    // storage, so EVERY styleable widget can carry one and the runtime reads it
    // through the single `Widget::style_properties` channel — pinned below
    // instead of enumerated here.
    let expected: BTreeMap<String, usize> = [
        ("code_area.rs", 1),
        ("dock/mod.rs", 1),
        ("find_bar.rs", 1),
        // w5-119: `inline_file_picker.rs` is no producer — its pre-drain
        // delegation to the detached Tree is gone; the drained Tree answers.
        ("list_view.rs", 1),
        ("rich_doc_area.rs", 1),
        ("rich_text_area.rs", 1),
        ("rich_text_field.rs", 1),
        ("sheet_view.rs", 1),
        ("sidebar.rs", 1),
        ("splitter.rs", 1),
        ("table_view.rs", 1),
        ("text.rs", 1),
        ("text_area.rs", 1),
        ("text_field.rs", 1),
        ("toast.rs", 1),
        ("tree/widget.rs", 1),
    ]
    .into_iter()
    .map(|(path, count)| (path.to_owned(), count))
    .collect();
    fn scan(root: &Path, directory: &Path, found: &mut BTreeMap<String, usize>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(root, &path, found);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs")
                || rda_source::is_inlined_module(&path)
            {
                continue;
            }
            let source = rda_source::read_to_string(&path).unwrap();
            let overrides = source.matches("fn cursor_icon(").count();
            if overrides != 0 {
                found.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    overrides,
                );
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeMap::new();
    scan(&root, &root, &mut found);
    assert_eq!(found, expected, "cursor source inventory changed: account for the producer and its mounted stationary test in docs/pointer-producer-coverage.md");

    // ONE declaration channel: every widget that declares a cursor does it
    // through its style storage's base slot, which `Widget::style_properties`
    // hands the runtime — no per-widget cursor field, no second reader.
    let widgets = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut declared_beside_the_storage = Vec::new();
    fn scan_cursor_fields(root: &Path, directory: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan_cursor_fields(root, &path, out);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs")
                || rda_source::is_inlined_module(&path)
            {
                continue;
            }
            let source = rda_source::read_to_string(&path).unwrap();
            let production = source.split("#[cfg(test)]").next().unwrap_or("");
            for (n, line) in xtask::walk::lex(production)
                .expect("source-presence input must lex")
                .without_comments()
                .lines()
                .enumerate()
            {
                let line = line.trim();
                if line.starts_with("cursor:") && line.contains("MaybeSignal<CursorIcon>") {
                    out.push(format!(
                        "{}:{}: `{line}`",
                        path.strip_prefix(root).unwrap().display(),
                        n + 1
                    ));
                }
            }
        }
    }
    scan_cursor_fields(&widgets, &widgets, &mut declared_beside_the_storage);
    assert!(
        declared_beside_the_storage.is_empty(),
        "a per-widget cursor field beside the one style storage — declare it \
         through `.cursor(..)` (the property the runtime reads off \
         `Widget::style_properties`):\n  {}",
        declared_beside_the_storage.join("\n  ")
    );
}
