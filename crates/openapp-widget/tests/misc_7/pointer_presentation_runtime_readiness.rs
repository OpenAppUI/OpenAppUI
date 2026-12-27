//! Window-owned pointer presentation regression contracts.
//! Tick provides a full update opportunity here; it is NOT an idle-wake oracle.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{CursorIcon, EventResult, Modifiers, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, MaybeSignal, PaintCtx, Renderable, Runtime, StyleProps, Widget};
use std::cell::Cell;
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_test_worker::on_main;

struct Leaf {
    props: StyleProps,
    moves: Rc<Cell<usize>>,
}
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        Some(&self.props)
    }
    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(e, UiEvent::MouseMove { .. }) {
            self.moves.set(self.moves.get() + 1);
        }
        EventResult::Ignored
    }
}
struct Fixture {
    runtime: Runtime,
    root: WidgetId,
    choose_left: Signal<bool>,
    left: Signal<CursorIcon>,
    right: Signal<CursorIcon>,
    queries: Rc<Cell<usize>>,
    moves: Rc<Cell<usize>>,
    applied: Rc<RefCell<Vec<CursorIcon>>>,
}
impl Fixture {
    fn new(window: u64) -> Self {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window).unwrap()));
        let queries = Rc::new(Cell::new(0));
        let moves = Rc::new(Cell::new(0));
        let (choose_left, left, right, props) = runtime.scope_run(|| {
            let choose_left = Signal::new(true);
            let left = Signal::new(CursorIcon::Wait);
            let right = Signal::new(CursorIcon::Crosshair);
            let (choice, a, b, count) = (
                choose_left.clone(),
                left.clone(),
                right.clone(),
                queries.clone(),
            );
            let props = StyleProps::default().with_cursor(MaybeSignal::computed(move || {
                count.set(count.get() + 1);
                if choice.get() {
                    a.get()
                } else {
                    b.get()
                }
            }));
            (choose_left, left, right, props)
        });
        let (root, _) = runtime.arena_mut().insert_dyn(Box::new(Leaf {
            props,
            moves: moves.clone(),
        }));
        runtime.set_root(root);
        let applied = Rc::new(RefCell::new(Vec::new()));
        let sink = applied.clone();
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                    Rc::new(move |icon| sink.borrow_mut().push(icon));
                std::rc::Rc::new(move |event| match event {
                    openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        let mut f = Self {
            runtime,
            root,
            choose_left,
            left,
            right,
            queries,
            moves,
            applied,
        };
        f.tick();
        {
            let __w606_receiver = &mut f;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(f.applied.borrow().as_slice(), &[CursorIcon::Wait]);
        f
    }
    fn tick(&mut self) {
        self.runtime.tick(
            &[],
            Size {
                width: 160.0,
                height: 80.0,
            },
            &mut MockPainter::new(),
        );
    }
}

#[test]
fn conditional_cursor_movement_control_and_native_dedup() {
    on_main(|| {
        let mut f = Fixture::new(0x2401);
        f.choose_left.set(false);
        {
            let __w606_receiver = &mut f;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(f.runtime.last_resolved_cursor(), CursorIcon::Crosshair);
        f.right.set(CursorIcon::Pointer);
        {
            let __w606_receiver = &mut f;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_receiver = &mut f;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(
            f.applied.borrow().as_slice(),
            &[CursorIcon::Wait, CursorIcon::Crosshair, CursorIcon::Pointer]
        );
        assert_eq!(
            f.moves.get(),
            4,
            "only the four actual movements reach the widget"
        );
    });
}

#[test]
fn leaving_then_updating_does_not_query_or_synthesize_movement() {
    on_main(|| {
        let mut f = Fixture::new(0x2402);
        f.runtime.dispatch_event(&UiEvent::MouseLeave);
        let queries = f.queries.get();
        let moves = f.moves.get();
        f.left.set(CursorIcon::Pointer);
        f.tick();
        assert_eq!(f.runtime.last_resolved_cursor(), CursorIcon::Default);
        assert_eq!(f.queries.get(), queries);
        assert_eq!(f.moves.get(), moves);
        assert_eq!(
            f.applied.borrow().as_slice(),
            &[CursorIcon::Wait, CursorIcon::Default]
        );
    });
}

#[test]
fn replacement_sink_control_receives_a_different_icon() {
    on_main(|| {
        let mut f = Fixture::new(0x2403);
        let replacement = Rc::new(RefCell::new(Vec::new()));
        let sink = replacement.clone();
        f.runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                    Rc::new(move |icon| sink.borrow_mut().push(icon));
                std::rc::Rc::new(move |event| match event {
                    openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        f.left.set(CursorIcon::Pointer);
        {
            let __w606_receiver = &mut f;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(replacement.borrow().as_slice(), &[CursorIcon::Pointer]);
        assert_eq!(f.applied.borrow().as_slice(), &[CursorIcon::Wait]);
    });
}

#[test]
fn conditional_cursor_changes_after_input_free_update() {
    on_main(|| {
        let mut f = Fixture::new(0x2411);
        f.choose_left.set(false);
        f.tick();
        assert_eq!(
            f.runtime.last_resolved_cursor(),
            CursorIcon::Crosshair,
            "stationary conditional cursor must refresh"
        );
        assert_eq!(
            f.moves.get(),
            1,
            "maintenance cannot dispatch synthetic movement"
        );
    });
}

#[test]
fn active_dependency_refreshes_and_inactive_dependency_stays_detached() {
    on_main(|| {
        let mut f = Fixture::new(0x2412);
        f.choose_left.set(false);
        {
            let __w606_receiver = &mut f;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }; // Establish the new branch through a real query.
        let queries = f.queries.get();
        f.left.set(CursorIcon::Default);
        f.tick();
        assert_eq!(
            f.queries.get(),
            queries,
            "inactive branch must not rerun the query"
        );
        f.right.set(CursorIcon::Pointer);
        f.tick();
        assert_eq!(
            f.runtime.last_resolved_cursor(),
            CursorIcon::Pointer,
            "active branch must refresh without movement"
        );
        assert_eq!(f.moves.get(), 2);
    });
}

#[test]
fn replacement_sink_reapplies_same_icon_at_safe_update_boundary() {
    on_main(|| {
        let mut f = Fixture::new(0x2413);
        let replacement = Rc::new(RefCell::new(Vec::new()));
        let sink = replacement.clone();
        f.runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                    Rc::new(move |icon| sink.borrow_mut().push(icon));
                std::rc::Rc::new(move |event| match event {
                    openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        f.tick();
        assert_eq!(
            replacement.borrow().as_slice(),
            &[CursorIcon::Wait],
            "new sink must receive unchanged desired cursor"
        );
        f.tick();
        assert_eq!(
            replacement.borrow().len(),
            1,
            "same sink/ownership must deduplicate"
        );
    });
}

#[test]
fn removed_root_restores_default_without_synthetic_input() {
    on_main(|| {
        let mut f = Fixture::new(0x2414);
        f.runtime.remove_widget(f.root);
        f.tick();
        assert!(f.runtime.root().is_none(), "actual teardown ran");
        assert_eq!(
            f.runtime.last_resolved_cursor(),
            CursorIcon::Default,
            "removed cursor owner cannot remain published"
        );
        assert_eq!(f.moves.get(), 1);
    });
}

#[test]
fn colliding_widget_ids_keep_moving_cursor_queries_window_local() {
    on_main(|| {
        let mut a = Fixture::new(0x2421);
        let mut b = Fixture::new(0x2422);
        assert_ne!(a.root, b.root, "live arenas mint process-unique ids");
        a.choose_left.set(false);
        b.left.set(CursorIcon::Pointer);
        let b_queries = b.queries.get();
        {
            let __w606_receiver = &mut a;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(a.runtime.last_resolved_cursor(), CursorIcon::Crosshair);
        assert_eq!(b.runtime.last_resolved_cursor(), CursorIcon::Wait);
        assert_eq!(b.queries.get(), b_queries);
        {
            let __w606_receiver = &mut b;
            __w606_receiver.runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(20.0, 20.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(b.runtime.last_resolved_cursor(), CursorIcon::Pointer);
        assert_eq!(
            a.applied.borrow().as_slice(),
            &[CursorIcon::Wait, CursorIcon::Crosshair]
        );
        assert_eq!(
            b.applied.borrow().as_slice(),
            &[CursorIcon::Wait, CursorIcon::Pointer]
        );
    });
}

#[test]
fn input_free_updates_preserve_other_windows_pending_cursor_work() {
    on_main(|| {
        let mut a = Fixture::new(0x2423);
        let mut b = Fixture::new(0x2424);
        assert_ne!(a.root, b.root, "live arenas mint process-unique ids");
        a.choose_left.set(false);
        b.left.set(CursorIcon::Pointer);
        a.tick();
        assert_eq!(
            a.runtime.last_resolved_cursor(),
            CursorIcon::Crosshair,
            "window A must serve its own cursor work"
        );
        assert_eq!(
            b.applied.borrow().as_slice(),
            &[CursorIcon::Wait],
            "A must not apply B's cursor"
        );
        b.tick();
        assert_eq!(
            b.runtime.last_resolved_cursor(),
            CursorIcon::Pointer,
            "A's update cannot consume B's pending cursor work"
        );
        assert_eq!((a.moves.get(), b.moves.get()), (1, 1));
    });
}
