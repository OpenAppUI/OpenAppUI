//! Mounted regional pointer, overlay and gesture presentation regressions.
//! Idle scheduling is tested separately through advance_live.

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{CursorIcon, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Styled, WidgetApp};
use openapp_widgets::{Orientation, Splitter, Toast, ToastQueue};
use openapp_widgets_testkit::{on_main, test_box};
use std::{cell::RefCell, rc::Rc, time::Duration};

const SIZE: Size = Size {
    width: 800.0,
    height: 600.0,
};

enum FixtureRuntime {
    Bare(Box<Runtime>),
    App(Box<WidgetApp>),
}
impl std::ops::Deref for FixtureRuntime {
    type Target = Runtime;
    fn deref(&self) -> &Runtime {
        match self {
            Self::Bare(runtime) => runtime,
            Self::App(app) => app.runtime(WindowId::MAIN).expect("fixture MAIN runtime"),
        }
    }
}
impl std::ops::DerefMut for FixtureRuntime {
    fn deref_mut(&mut self) -> &mut Runtime {
        match self {
            Self::Bare(runtime) => runtime,
            Self::App(app) => app
                .runtime_mut(WindowId::MAIN)
                .expect("fixture MAIN runtime"),
        }
    }
}
struct Fixture {
    runtime: FixtureRuntime,
    root: WidgetId,
    calls: Rc<RefCell<Vec<CursorIcon>>>,
}

impl Fixture {
    fn mount(mut runtime: Runtime, widget: Box<dyn openapp_widget::Widget>) -> Self {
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
        runtime.layout(SIZE);
        Self {
            runtime: FixtureRuntime::Bare(Box::new(runtime)),
            root,
            calls,
        }
    }

    fn from_app(mut app: WidgetApp) -> Self {
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        let root = runtime.root().unwrap();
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
        runtime.layout(SIZE);
        Self {
            runtime: FixtureRuntime::App(Box::new(app)),
            root,
            calls,
        }
    }

    fn splitter() -> (Self, Signal<Vec<f32>>) {
        let runtime = Runtime::new(WindowId::MAIN);
        let (widget, weights) = runtime.scope_run(|| {
            let weights = Signal::new(vec![1.0, 1.0]);
            let widget = Splitter::new(vec![test_box(20.0, 20.0), test_box(20.0, 20.0)])
                .orientation(Orientation::Horizontal)
                .sizes(weights.clone());
            (widget, weights)
        });
        (Self::mount(runtime, Box::new(widget)), weights)
    }

    fn toast() -> (Self, ToastQueue) {
        let queue = ToastQueue::new();
        let presenter = queue.clone();
        let app = {
            let detached_app = WidgetApp::new_once(|| {
                WidgetApp::root(openapp_widgets::container().cursor(CursorIcon::IBeam))
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                move || presenter,
            )
        };
        (Self::from_app(app), queue)
    }

    // w6-06b5: the no-input frame is counted directly through the fixture runtime.

    fn expect_cursor(&self, icon: CursorIcon) {
        assert_eq!(self.runtime.last_resolved_cursor(), icon);
        assert_eq!(
            self.calls.borrow().last(),
            Some(&icon),
            "presentation must reach native sink"
        );
    }

    fn show_toast(&mut self, queue: &ToastQueue) {
        self.runtime
            .scope_run(|| queue.push(Toast::message("Saved").action("Undo")));
        self.runtime.drive_reactive_rebuilds_for_test_support();
        self.runtime.layout(SIZE); // Mount the ordinary animation owner, without paint.
        self.runtime.advance_animations(Duration::from_millis(300));
        self.runtime.layout(SIZE);
        assert_eq!(queue.visible_count(), 1);
    }
}

const SEAM: Point = openapp_geo::space::Point::new(400.0, 100.0);
const NEW_SEAM: Point = openapp_geo::space::Point::new(200.0, 100.0);
// Resting toast body [464,784) x [528,584); action occupies final 80px.
const TOAST_BODY: Point = openapp_geo::space::Point::new(500.0, 556.0);

#[test]
fn control_same_bounds_splitter_regions_follow_state_before_paint() {
    on_main(|| {
        let (mut fixture, weights) = Fixture::splitter();
        let before = fixture
            .runtime
            .bounds_for_test_support()
            .get(fixture.root)
            .unwrap();
        {
            let __w606_arg_0 = SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::EwResize);
        weights.set(vec![1.0, 3.0]);
        fixture.runtime.layout(SIZE);
        assert_eq!(
            fixture.runtime.bounds_for_test_support().get(fixture.root),
            Some(before)
        );
        {
            let __w606_arg_0 = SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::Default);
        {
            let __w606_arg_0 = NEW_SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::EwResize);
    });
}

#[test]
fn control_toast_blocks_body_cursor_and_dismissal_restores_underlay_before_paint() {
    on_main(|| {
        let (mut fixture, queue) = Fixture::toast();
        {
            let __w606_arg_0 = TOAST_BODY;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::IBeam);
        fixture.show_toast(&queue);
        {
            let __w606_arg_0 = TOAST_BODY;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::Default);
        queue.dismiss(0);
        assert_eq!(queue.visible_count(), 0);
        {
            let __w606_arg_0 = TOAST_BODY;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::IBeam);
    });
}

#[test]
fn stationary_seam_moving_away_resets_native_cursor() {
    on_main(|| {
        let (mut fixture, weights) = Fixture::splitter();
        {
            let __w606_arg_0 = SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::EwResize);
        weights.set(vec![1.0, 3.0]);
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::Default);
    });
}

#[test]
fn stationary_seam_arrival_sets_native_cursor() {
    on_main(|| {
        let (mut fixture, weights) = Fixture::splitter();
        {
            let __w606_arg_0 = NEW_SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(fixture.runtime.last_resolved_cursor(), CursorIcon::Default);
        weights.set(vec![1.0, 3.0]);
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::EwResize);
    });
}

#[test]
fn stationary_toast_appearance_blocks_underlay_cursor() {
    on_main(|| {
        let (mut fixture, queue) = Fixture::toast();
        {
            let __w606_arg_0 = TOAST_BODY;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::IBeam);
        fixture.show_toast(&queue);
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::Default);
    });
}

#[test]
fn stationary_toast_dismissal_restores_underlay_cursor() {
    on_main(|| {
        let (mut fixture, queue) = Fixture::toast();
        fixture.show_toast(&queue);
        {
            let __w606_arg_0 = TOAST_BODY;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(fixture.runtime.last_resolved_cursor(), CursorIcon::Default);
        queue.dismiss(0);
        assert_eq!(queue.visible_count(), 0);
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::IBeam);
    });
}

#[test]
fn captured_splitter_resize_holds_outside_and_releases_without_extra_move() {
    on_main(|| {
        let (mut fixture, weights) = Fixture::splitter();
        {
            let __w606_arg_0 = SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_arg_0 = SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        let outside = openapp_geo::space::Point::new(480.0, 650.0);
        {
            let __w606_arg_0 = outside;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let actual = weights.peek();
        assert!(
            (actual[0] - 1.2).abs() < 0.0001 && (actual[1] - 0.8).abs() < 0.0001,
            "real captured drag must resize the panes: {actual:?}"
        );
        fixture.expect_cursor(CursorIcon::EwResize);
        {
            let __w606_arg_0 = outside;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::Default);
    });
}

#[test]
fn removing_pressed_splitter_clears_cursor_without_mousemove() {
    on_main(|| {
        let (mut fixture, _) = Fixture::splitter();
        {
            let __w606_arg_0 = SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_arg_0 = SEAM;
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        fixture.expect_cursor(CursorIcon::EwResize);
        fixture.runtime.remove_widget(fixture.root);
        fixture.runtime.drain_drop_queue_for_test_support();
        assert!(fixture.runtime.arena().get(fixture.root).is_none());
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::Default);
    });
}

#[test]
fn control_menu_keyboard_selection_survives_redundant_preparation_and_idle_tick() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::MAIN);
        let (menu, highlighted) = runtime.scope_run(|| {
            let menu = openapp_widgets::Menu::new(vec![
                openapp_platform_services::MenuItem::item("First", None, "u48.fixture.crates.openapp-widgets.tests.misc_23.pointer_presentation_regions_readiness.rs:331", openapp_signals::Event::new()),
                openapp_platform_services::MenuItem::item("Second", None, "u48.fixture.crates.openapp-widgets.tests.misc_23.pointer_presentation_regions_readiness.rs:332", openapp_signals::Event::new()),
            ]);
            let highlighted = menu.cursor_signal();
            (menu, highlighted)
        });
        let mut fixture = Fixture::mount(runtime, Box::new(menu));
        fixture.runtime.set_focus(Some(fixture.root));
        {
            let __w606_arg_0 = openapp_geo::space::Point::new(20.0, 16.0);
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(
            highlighted.peek(),
            Some(0),
            "real pointer selects first row"
        );
        fixture.runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            highlighted.peek(),
            Some(1),
            "real ArrowDown selects second row"
        );
        fixture.runtime.layout(SIZE);
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        assert_eq!(
            highlighted.peek(),
            Some(1),
            "presentation refresh must not replay pointer selection over keyboard navigation"
        );
    });
}

// Model geometry mutations publish ColumnsChanged through their declared substrate.
// The cursor consumes the mounted derived columns without changing widget bounds.
struct ChangingColumns {
    wide: Signal<bool>,
    narrow_columns: Vec<openapp_model::ColumnSpec<u8>>,
    wide_columns: Vec<openapp_model::ColumnSpec<u8>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}
impl openapp_model::TableModel for ChangingColumns {
    type Item = u8;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        1
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        if self.wide.peek() {
            &self.wide_columns
        } else {
            &self.narrow_columns
        }
    }
    fn cell_untracked(&self, row: usize, col: u8) -> Option<u8> {
        (row == 0).then_some(col)
    }
}

impl openapp_model::ModelPublisher for ChangingColumns {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}
fn table_fixture() -> (
    Fixture,
    Signal<bool>,
    openapp_model::Notifier<openapp_model::TableChange>,
) {
    use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange};
    let runtime = Runtime::new(WindowId::MAIN);
    let (table, wide, notifier) = runtime.scope_run(|| {
        let wide = Signal::new(false);
        let notifier = Notifier::<TableChange>::new();
        let columns = |width| {
            vec![
                ColumnSpec::new(0, "Resize", ColumnWidth::Fixed(width)).with_resizable(true),
                ColumnSpec::new(1, "Remainder", ColumnWidth::Flex(1)),
            ]
        };
        let table = openapp_widgets::TableView::new(ChangingColumns {
            wide: wide.clone(),
            narrow_columns: columns(120.0),
            wide_columns: columns(240.0),
            notifier: notifier.clone(),
        })
        .cell_template(|_, _, _| test_box(10.0, 10.0));
        (table, wide, notifier)
    });
    (Fixture::mount(runtime, Box::new(table)), wide, notifier)
}
fn assert_table_prepared_at_new_edge(f: &Fixture) {
    use openapp_widget::Widget;
    let table = f
        .runtime
        .widget::<openapp_widgets::TableView<ChangingColumns>>(f.root)
        .unwrap();
    assert_eq!(
        table.cursor_icon(openapp_geo::space::Point::new(120.0, 10.0)),
        None,
        "old edge no longer belongs to prepared columns"
    );
    assert_eq!(
        table.cursor_icon(openapp_geo::space::Point::new(240.0, 10.0)),
        Some(CursorIcon::EwResize),
        "new prepared edge is independently known"
    );
}
#[test]
fn control_table_cached_regions_follow_model_with_unchanged_bounds() {
    on_main(|| {
        let (mut f, wide, notifier) = table_fixture();
        {
            let __w606_arg_0 = openapp_geo::space::Point::new(120.0, 10.0);
            let __w606_receiver = &mut f;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        f.expect_cursor(CursorIcon::EwResize);
        let bounds = f.runtime.bounds_for_test_support().get(f.root);
        wide.set(true);
        notifier.notify(&openapp_model::TableChange::ColumnsChanged);
        f.runtime.prepare_geometry();
        assert_eq!(f.runtime.bounds_for_test_support().get(f.root), bounds);
        assert_table_prepared_at_new_edge(&f);
        {
            let __w606_arg_0 = openapp_geo::space::Point::new(120.0, 10.0);
            let __w606_receiver = &mut f;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        f.expect_cursor(CursorIcon::Default);
        {
            let __w606_arg_0 = openapp_geo::space::Point::new(240.0, 10.0);
            let __w606_receiver = &mut f;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        f.expect_cursor(CursorIcon::EwResize);
    });
}
#[test]
fn stationary_table_cursor_refreshes_when_cached_columns_change() {
    on_main(|| {
        let (mut f, wide, notifier) = table_fixture();
        {
            let __w606_arg_0 = openapp_geo::space::Point::new(120.0, 10.0);
            let __w606_receiver = &mut f;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        f.expect_cursor(CursorIcon::EwResize);
        let bounds = f.runtime.bounds_for_test_support().get(f.root);
        wide.set(true);
        notifier.notify(&openapp_model::TableChange::ColumnsChanged);
        f.runtime.tick(&[], SIZE, &mut MockPainter::new());
        assert_eq!(f.runtime.bounds_for_test_support().get(f.root), bounds);
        assert_table_prepared_at_new_edge(&f);
        f.expect_cursor(CursorIcon::Default);
    });
}

#[test]
fn cursor_signal_refresh_preserves_real_menu_keyboard_selection_without_actions() {
    on_main(|| {
        use openapp_platform_services::{MenuDef, MenuItem};
        let runtime = Runtime::new(WindowId::MAIN);
        let activations = Rc::new(std::cell::Cell::new(0));
        let (widget, highlighted, icon) = runtime.scope_run(|| {
            let first = activations.clone();
            let second = activations.clone();
            let nested = activations.clone();
            let menu = openapp_widgets::Menu::new(vec![
                {
        let __u48_label = "First";
        let __u48_shortcut = None;
        let __u48_callback = move || first.set(first.get() + 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_23.pointer_presentation_regions_readiness.rs:520", __u48_sink)
    },
                {
        let __u48_label = "Second";
        let __u48_shortcut = None;
        let __u48_callback = move || second.set(second.get() + 1);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_23.pointer_presentation_regions_readiness.rs:521", __u48_sink)
    },
                MenuItem::submenu(MenuDef::new(
                    "More",
                    vec![{
        let __u48_label = "Nested";
        let __u48_shortcut = None;
        let __u48_callback = move || {
                        nested.set(nested.get() + 1)
                    };
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.misc_23.pointer_presentation_regions_readiness.rs:524", __u48_sink)
    }],
                )),
            ]);
            let highlighted = menu.cursor_signal();
            let icon = Signal::new(CursorIcon::Pointer);
            let widget = openapp_widgets::container()
                .cursor(icon.clone())
                .body(menu);
            (widget, highlighted, icon)
        });
        let mut fixture = Fixture::mount(runtime, Box::new(widget));
        let menu_id = {
            let arena = fixture.runtime.arena();
            let mut children = Vec::new();
            arena.get(fixture.root).unwrap().children(&mut children);
            children[0]
        };
        fixture.runtime.set_focus(Some(menu_id));
        {
            let __w606_arg_0 = openapp_geo::space::Point::new(20.0, 16.0);
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(highlighted.peek(), Some(0));
        fixture.runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(highlighted.peek(), Some(1));
        fixture.expect_cursor(CursorIcon::Pointer);
        assert_eq!(fixture.runtime.popup_stack_depth(), 0);
        icon.set(CursorIcon::Crosshair);
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::Crosshair);
        assert_eq!(
            highlighted.peek(),
            Some(1),
            "cursor refresh must preserve Arrow-selected row"
        );
        assert_eq!(
            fixture.runtime.popup_stack_depth(),
            0,
            "cursor refresh must not open a submenu"
        );
        assert_eq!(
            activations.get(),
            0,
            "cursor refresh must not activate a menu item"
        );
    });
}

#[test]
fn cursor_refresh_preserves_tooltip_dwell_and_departure_clears_it() {
    struct TooltipCursor(openapp_widget::StyleProps);
    impl openapp_widget::Renderable for TooltipCursor {
        fn paint(
            &self,
            _: &mut openapp_widget::PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl openapp_widget::Widget for TooltipCursor {
        fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
            Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            Some(&self.0)
        }
        fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
            mount.tooltip("Existing dwell");
        }
    }
    on_main(|| {
        let start = std::time::Instant::now();

        let _clock = openapp_platform::clock_scope::ClockOwner::new();
        _clock.set(start);
        let cursor = Signal::new(CursorIcon::Pointer);
        let source = cursor.clone();
        let app = {
            let detached_app = WidgetApp::new_once(move || {
                WidgetApp::root(TooltipCursor(
                    openapp_widget::StyleProps::default().with_cursor(source),
                ))
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                || {
                    let mut tooltip = openapp_widgets::TooltipOverlay::new();
                    tooltip.set_delay(Duration::from_millis(500));
                    tooltip
                },
            )
        };
        let mut fixture = Fixture::from_app(app);
        {
            let __w606_arg_0 = openapp_geo::space::Point::new(30.0, 30.0);
            let __w606_receiver = &mut fixture;
            let pos: Point = __w606_arg_0;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        fixture.runtime.flush_signals();
        _clock.set(start + Duration::from_millis(300));
        assert!(
            !fixture
                .runtime
                .advance_intervals_at(start + Duration::from_millis(300))
                .0
        );
        assert!(!fixture
            .runtime
            .ax_hits()
            .iter()
            .any(|hit| hit.node.name.as_deref() == Some("Existing dwell")));
        cursor.set(CursorIcon::Crosshair);
        fixture.runtime.tick(&[], SIZE, &mut MockPainter::new());
        fixture.expect_cursor(CursorIcon::Crosshair);
        _clock.set(start + Duration::from_millis(501));
        assert!(
            fixture
                .runtime
                .advance_intervals_at(start + Duration::from_millis(501))
                .0
        );
        fixture.runtime.layout(SIZE);
        assert_eq!(
            fixture
                .runtime
                .ax_hits()
                .iter()
                .filter(|hit| hit.node.name.as_deref() == Some("Existing dwell"))
                .count(),
            1,
            "cursor maintenance must preserve the original dwell start"
        );
        fixture.runtime.dispatch_event(&UiEvent::MouseLeave);
        assert!(
            !fixture
                .runtime
                .ax_hits()
                .iter()
                .any(|hit| hit.node.name.as_deref() == Some("Existing dwell")),
            "actual departure cancels dwell"
        );
    });
}
