#![cfg(feature = "ui-testing")]
use openapp::{prelude::*, testing::run};
use openapp_geo::LayoutDirection;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_widget::{drag::DragEvent, WidgetApp};
use std::{cell::Cell, rc::Rc};

fn fixture() -> (
    WidgetApp,
    WindowId,
    Signal<bool>,
    Signal<bool>,
    Rc<Cell<u32>>,
) {
    let first = Signal::new(false);
    let second = Signal::new(false);
    let drops = Rc::new(Cell::new(0));
    let a = first.clone();
    let count = drops.clone();
    let mut app = WidgetApp::new(move || {
        let count = count.clone();
        WidgetApp::root(container().width(300.0).height(300.0).drop_target(
            DropDecl::new(move |_: u64, _| count.set(count.get() + 1)).hovered(a.clone()),
        ))
    });
    let size = Size {
        width: 300.0,
        height: 300.0,
    };
    app.draw(WindowId::MAIN, &mut MockPainter::default(), size);
    let secondary = app.create_window(WindowConfig::default());
    let count = drops.clone();
    let target = container().width(300.0).height(300.0).drop_target(
        DropDecl::new(move |_: u64, _| count.set(count.get() + 1)).hovered(second.clone()),
    );
    let runtime = app.runtime_mut(secondary).unwrap();
    let id = runtime.arena_mut().insert_dyn(Box::new(target)).0;
    runtime.set_root(id);
    runtime.tick(&[], size, &mut MockPainter::default());
    (app, secondary, first, second, drops)
}
fn start(app: &mut WidgetApp, window: WindowId) {
    let source_id = app.runtime(window).unwrap().root().unwrap();
    assert!(app.dispatch_drag_event(
        window,
        DragEvent::Start {
            source_id,
            payload: 42u64,
            cursor: Point::new(50.0, 50.0)
        }
    ));
}
fn over(app: &mut WidgetApp, window: WindowId) {
    assert!(app.dispatch_drag_event::<u64>(
        window,
        DragEvent::Over {
            cursor: Point::new(50.0, 50.0)
        }
    ));
}
fn drop_at(app: &mut WidgetApp, window: WindowId) -> bool {
    app.dispatch_drag_event::<u64>(
        window,
        DragEvent::Drop {
            cursor: Point::new(50.0, 50.0),
        },
    )
}

#[test]
fn transfer_balances_hover_and_cancel_reaches_the_payload_owner() {
    run(|| {
        let (mut app, other, a, b, drops) = fixture();
        start(&mut app, WindowId::MAIN);
        over(&mut app, WindowId::MAIN);
        assert!(a.peek());
        over(&mut app, other);
        assert!(!a.peek(), "old receiving window must leave on transfer");
        assert!(b.peek());
        app.dispatch_drag_event::<u64>(WindowId::MAIN, DragEvent::Cancel);
        assert!(
            !b.peek(),
            "cancel addressed to origin still cancels the receiver"
        );
        assert!(!drop_at(&mut app, other));
        assert_eq!(drops.get(), 0);
    });
}

#[test]
fn source_retirement_after_transfer_revokes_destination_payload() {
    run(|| {
        let (mut app, other, _, b, drops) = fixture();
        start(&mut app, WindowId::MAIN);
        over(&mut app, other);
        assert!(b.peek());
        let source = app.runtime(WindowId::MAIN).unwrap().root().unwrap();
        app.runtime_mut(WindowId::MAIN)
            .unwrap()
            .remove_widget(source);
        app.about_to_wait();
        assert!(!b.peek());
        assert!(!drop_at(&mut app, other));
        assert_eq!(drops.get(), 0);
    });
}

#[test]
fn source_window_close_cancels_transferred_drag_and_restart_is_independent() {
    run(|| {
        let (mut app, other, _, b, drops) = fixture();
        start(&mut app, WindowId::MAIN);
        over(&mut app, other);
        assert!(b.peek());
        app.on_window_close(WindowId::MAIN);
        assert!(!b.peek());
        assert!(!drop_at(&mut app, other));
        start(&mut app, other);
        over(&mut app, other);
        assert!(drop_at(&mut app, other));
        assert!(!b.peek());
        assert_eq!(drops.get(), 1);
        assert!(!drop_at(&mut app, other), "drop consumes the session");
    });
}

#[test]
fn replacement_start_cancels_old_receiver_and_missing_destination_retires_drag() {
    run(|| {
        let (mut app, other, a, b, drops) = fixture();
        start(&mut app, WindowId::MAIN);
        over(&mut app, other);
        start(&mut app, WindowId::MAIN);
        assert!(!b.peek());
        over(&mut app, WindowId::MAIN);
        assert!(a.peek());
        app.on_window_close(other);
        assert!(!app.dispatch_drag_event::<u64>(
            other,
            DragEvent::Over {
                cursor: Point::new(50.0, 50.0)
            }
        ));
        assert!(!a.peek());
        assert!(!drop_at(&mut app, WindowId::MAIN));
        assert_eq!(drops.get(), 0);
    });
}

fn begin_pointer_drag(
    h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>,
    target: Point,
) {
    use openapp_platform::{input_recipe, MouseButton};
    h.dispatch_event(
        &input_recipe::MouseDown {
            pos: Point::new(50.0, 30.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    for pos in [Point::new(70.0, 30.0), target] {
        h.dispatch_event(
            &input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    }
}

#[test]
fn horizontal_autoscroll_follows_reading_direction_and_cancel_stops_timer() {
    use std::time::Duration;
    run(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let controller = ScrollController::new();
            let scroll = controller.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    column()
                        .child(
                            container()
                                .width(300.0)
                                .height(60.0)
                                .body(text("Source"))
                                .drag_source(DragSourceDecl::new(|_| 42u64)),
                        )
                        .child(
                            container()
                                .width(300.0)
                                .height(240.0)
                                .body(
                                    scroll_area(
                                        container()
                                            .width(1200.0)
                                            .height(200.0)
                                            .body(text("Target")),
                                    )
                                    .horizontal(true)
                                    .with_controller(scroll.clone())
                                    .width(300.0)
                                    .height(240.0),
                                )
                                .drop_target(DropDecl::new(|_: u64, _| {}).autoscroll(true)),
                        ),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 300.0,
                height: 300.0,
            })
            .unpainted()
            .install(app);
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            for _ in 0..3 {
                h.tick();
            }
            let x = if direction == LayoutDirection::Ltr {
                290.0
            } else {
                10.0
            };
            begin_pointer_drag(&mut h, Point::new(x, 150.0));
            h.advance(Duration::from_millis(48));
            let offset = controller.offset_signal().peek().x;
            assert!(offset > 0.0, "direction={direction:?}, offset={offset}");
            h.press_key(Key::Escape);
            let stopped = controller.offset_signal().peek();
            h.advance(Duration::from_millis(100));
            assert_eq!(controller.offset_signal().peek(), stopped);
        }
    });
}

#[test]
fn nested_autoscroll_uses_inner_viewport_then_chains_at_its_limit() {
    use std::time::Duration;
    run(|| {
        let inner = ScrollController::new();
        let outer = ScrollController::new();
        let i = inner.clone();
        let o = outer.clone();
        let app = WidgetApp::new(move || {
            let inner = scroll_area(container().width(300.0).height(1200.0).body(text("Target")))
                .with_controller(i.clone())
                .width(300.0)
                .height(300.0);
            let body = column()
                .child(inner)
                .child(container().width(300.0).height(900.0));
            let outer = scroll_area(body)
                .with_controller(o.clone())
                .width(300.0)
                .height(300.0);
            WidgetApp::root(
                column()
                    .child(
                        container()
                            .width(300.0)
                            .height(60.0)
                            .body(text("Source"))
                            .drag_source(DragSourceDecl::new(|_| 42u64)),
                    )
                    .child(
                        container()
                            .width(300.0)
                            .height(300.0)
                            .body(outer)
                            .drop_target(DropDecl::new(|_: u64, _| {}).autoscroll(true)),
                    ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 300.0,
            height: 360.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        begin_pointer_drag(&mut h, Point::new(150.0, 350.0));
        h.advance(Duration::from_millis(48));
        assert!(inner.offset_signal().peek().y > 0.0);
        assert_eq!(outer.offset_signal().peek().y, 0.0);
        inner.scroll_to_bottom();
        h.tick();
        h.advance(Duration::from_millis(48));
        assert!(
            outer.offset_signal().peek().y > 0.0,
            "exhausted inner viewport must hand off to outer"
        );
        h.press_key(Key::Escape);
    });
}

#[test]
fn removing_hovered_target_balances_hover_before_its_registration_disappears() {
    run(|| {
        let (mut app, other, _, b, drops) = fixture();
        start(&mut app, WindowId::MAIN);
        over(&mut app, other);
        assert!(b.peek());
        let target = app.runtime(other).unwrap().root().unwrap();
        app.runtime_mut(other).unwrap().remove_widget(target);
        app.draw(
            other,
            &mut MockPainter::default(),
            Size {
                width: 300.0,
                height: 300.0,
            },
        );
        assert!(!b.peek());
        assert!(!drop_at(&mut app, other));
        assert_eq!(drops.get(), 0);
    });
}

#[test]
fn cross_window_drop_commits_once_and_receiver_close_cancels() {
    run(|| {
        let (mut app, other, a, b, drops) = fixture();
        start(&mut app, WindowId::MAIN);
        over(&mut app, other);
        assert!(b.peek());
        over(&mut app, WindowId::MAIN);
        assert!(a.peek());
        assert!(!b.peek());
        assert!(drop_at(&mut app, other));
        assert!(!a.peek());
        assert!(!b.peek());
        assert_eq!(drops.get(), 1);
        assert!(!drop_at(&mut app, other));
        start(&mut app, WindowId::MAIN);
        over(&mut app, other);
        app.on_window_close(other);
        assert!(!b.peek());
        assert!(!drop_at(&mut app, WindowId::MAIN));
        assert_eq!(drops.get(), 1);
    });
}

#[test]
fn drag_autoscroll_uses_viewport_and_stops_after_drop_or_source_retirement() {
    use openapp_platform::{headless::HeadlessHarness, input_recipe, MouseButton};
    use std::time::Duration;
    run(|| {
        for (opt_in, wrapper) in [(false, false), (true, false), (true, true)] {
            let scroll = ScrollController::new();
            let mounted = Signal::new(true);
            let drops = Rc::new(Cell::new(0));
            let app = WidgetApp::new(clone_capture!([scroll, mounted, drops], move || {
                let content = container().width(300.0).height(1200.0).body(text("Target"));
                let drop = || {
                    DropDecl::new(
                        clone_capture!([drops], move |_: u64, _| drops.set(drops.get() + 1))
                    )
                    .autoscroll(opt_in)
                };
                let content = if wrapper {
                    content
                } else {
                    content.drop_target(drop())
                };
                let viewport = scroll_area(content)
                    .with_controller(scroll.clone())
                    .width(300.0)
                    .height(300.0);
                let target = container().width(300.0).height(300.0).body(viewport);
                let target = if wrapper {
                    target.drop_target(drop())
                } else {
                    target
                };
                WidgetApp::root(
                    row()
                        .child(dynamic(mounted.clone(), (), |mounted, _| {
                            let source =
                                container().width(200.0).height(300.0).body(text("Source"));
                            if *mounted {
                                source.drag_source(DragSourceDecl::new(|_| 42u64))
                            } else {
                                source
                            }
                        }))
                        .child(target),
                )
            }));
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 300.0,
            })
            .unpainted()
            .install(app);
            for _ in 0..3 {
                let _ = h.tick();
            }
            assert!(
                scroll.content_size_signal().peek().height
                    > scroll.viewport_size_signal().peek().height
            );
            let begin = |h: &mut HeadlessHarness<WidgetApp>| {
                let _ = h.dispatch_event(
                    &input_recipe::MouseDown {
                        pos: Point::new(50.0, 50.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                for pos in [Point::new(70.0, 50.0), Point::new(350.0, 290.0)] {
                    let _ = h.dispatch_event(
                        &input_recipe::MouseMove {
                            pos,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                }
            };
            begin(&mut h);
            let _ = h.advance(Duration::from_millis(48));
            let offset = scroll.offset_signal().peek().y;
            assert_eq!(offset > 0.0, opt_in, "opt-in={opt_in}, offset={offset}");
            let _ = h.dispatch_event(
                &input_recipe::MouseUp {
                    pos: Point::new(350.0, 290.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let after_release = scroll.offset_signal().peek().y;
            let _ = h.advance(Duration::from_millis(80));
            assert_eq!(
                scroll.offset_signal().peek().y,
                after_release,
                "offset before release={offset}; after release={after_release}"
            );
            begin(&mut h);
            mounted.set(false);
            let _ = h.tick();
            let _ = h.advance(Duration::from_millis(16));
            let stopped = scroll.offset_signal().peek().y;
            let _ = h.advance(Duration::from_millis(80));
            assert_eq!(scroll.offset_signal().peek().y, stopped);
            let committed = drops.get();
            let _ = h.dispatch_event(
                &input_recipe::MouseUp {
                    pos: Point::new(350.0, 290.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                drops.get(),
                committed,
                "retired source cannot deliver a trailing drop"
            );
        }
    });
}
