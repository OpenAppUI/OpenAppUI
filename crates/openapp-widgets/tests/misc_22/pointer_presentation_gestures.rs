//! Runtime-owned cursor gesture lifetimes; maintenance must not fabricate input.
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{CursorIcon, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Runtime, StyleProps, Widget};
use openapp_widgets_testkit::on_main;
use std::{cell::Cell, rc::Rc};

const SIZE: Size = Size {
    width: 200.0,
    height: 100.0,
};
const INSIDE: Point = Point::new(20.0, 20.0);
const OUTSIDE: Point = Point::new(300.0, 200.0);

struct GestureOwner {
    props: StyleProps,
    calls: Rc<Cell<usize>>,
}
impl Renderable for GestureOwner {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GestureOwner {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(SIZE))
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        Some(&self.props)
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.calls.set(self.calls.get() + 1);
        if matches!(
            event,
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            }
        ) {
            ctx.hold_cursor_until_release(CursorIcon::EwResize);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
}
struct Fixture {
    rt: Runtime,
    owner: WidgetId,
    calls: Rc<Cell<usize>>,
}
impl Fixture {
    fn new(explicit: bool) -> (Self, Signal<CursorIcon>) {
        let mut rt = Runtime::new(WindowId::MAIN);
        let icon = rt.scope_run(|| Signal::new(CursorIcon::Pointer));
        let calls = Rc::new(Cell::new(0));
        let mut props = StyleProps::default();
        if explicit {
            props.cursor = Some(icon.clone().into());
        }
        let (owner, _) = rt.insert_dyn_scoped(Box::new(GestureOwner {
            props,
            calls: calls.clone(),
        }));
        rt.set_root(owner);
        rt.bind_window_sink(std::rc::Rc::new(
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
        rt.layout(SIZE);
        (Self { rt, owner, calls }, icon)
    }

    fn start(&mut self) {
        {
            let __w606_arg_0 = INSIDE;
            let __w606_receiver = &mut *self;
            let pos: Point = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        self.rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: INSIDE,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_arg_0 = OUTSIDE;
            let __w606_receiver = &mut *self;
            let pos: Point = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
    }

    // w6-06b5: the no-input frame is counted directly through the fixture runtime.
    fn expect(&self, icon: CursorIcon) {
        assert_eq!(self.rt.last_resolved_cursor(), icon);
    }
}

#[test]
fn held_cursor_tracks_explicit_owner_declaration_without_synthetic_input() {
    on_main(|| {
        let (mut f, icon) = Fixture::new(true);
        f.start();
        f.expect(CursorIcon::Pointer);
        let before = f.calls.get();
        icon.set(CursorIcon::Crosshair);
        f.rt.tick(&[], SIZE, &mut MockPainter::new());
        f.expect(CursorIcon::Crosshair);
        assert_eq!(
            f.calls.get(),
            before,
            "cursor maintenance must not replay handlers"
        );
        {
            let __w606_arg_0 = MouseButton::Left;
            let __w606_receiver = &mut f;
            let button: MouseButton = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: OUTSIDE,
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        f.expect(CursorIcon::Default);
    });
}

#[test]
fn only_initiating_button_release_retires_hold() {
    on_main(|| {
        let (mut f, _) = Fixture::new(false);
        f.start();
        f.expect(CursorIcon::EwResize);
        {
            let __w606_arg_0 = MouseButton::Right;
            let __w606_receiver = &mut f;
            let button: MouseButton = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: OUTSIDE,
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        f.expect(CursorIcon::EwResize);
        {
            let __w606_arg_0 = MouseButton::Left;
            let __w606_receiver = &mut f;
            let button: MouseButton = __w606_arg_0;
            __w606_receiver.rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: OUTSIDE,
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        f.expect(CursorIcon::Default);
    });
}

#[test]
fn cancellation_and_focus_loss_retire_hold() {
    on_main(|| {
        for terminal in [UiEvent::InternalDragCancelled, UiEvent::FocusLost] {
            let (mut f, _) = Fixture::new(false);
            f.start();
            f.expect(CursorIcon::EwResize);
            f.rt.dispatch_event(&terminal);
            // Re-entry supplies an authoritative position after focus loss.
            {
                let __w606_arg_0 = OUTSIDE;
                let __w606_receiver = &mut f;
                let pos: Point = __w606_arg_0;
                __w606_receiver.rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            f.expect(CursorIcon::Default);
        }
    });
}

#[test]
fn pending_owner_removal_retires_hold_without_input_replay() {
    on_main(|| {
        let (mut f, _) = Fixture::new(false);
        f.start();
        f.expect(CursorIcon::EwResize);
        let before = f.calls.get();
        f.rt.remove_widget(f.owner);
        f.rt.tick(&[], SIZE, &mut MockPainter::new());
        f.expect(CursorIcon::Default);
        assert_eq!(f.calls.get(), before);
    });
}

#[test]
fn modal_takeover_retires_background_gesture_without_input_replay() {
    on_main(|| {
        let (mut f, _) = Fixture::new(false);
        f.start();
        f.expect(CursorIcon::EwResize);
        let before = f.calls.get();
        let (modal, _) = f.rt.insert_dyn_scoped(Box::new(GestureOwner {
            props: StyleProps::default(),
            calls: Rc::new(Cell::new(0)),
        }));
        f.rt.push_dialog(
            modal,
            Default::default(),
            Some(Rect::new(0.0, 0.0, 100.0, 100.0)),
            Box::new(|| {}),
        );
        f.rt.tick(&[], SIZE, &mut MockPainter::new());
        f.expect(CursorIcon::Default);
        assert_eq!(f.calls.get(), before);
    });
}

#[test]
fn splitter_cancellation_hook_stops_later_moves_without_committing_release() {
    on_main(|| {
        use openapp_widgets::{Orientation, Splitter};
        use openapp_widgets_testkit::test_box;
        let mut rt = Runtime::new(WindowId::MAIN);
        let (widget, weights) = rt.scope_run(|| {
            let weights = Signal::new(vec![1.0, 1.0]);
            let widget = Splitter::new(vec![test_box(20.0, 20.0), test_box(20.0, 20.0)])
                .orientation(Orientation::Horizontal)
                .sizes(weights.clone());
            (widget, weights)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        rt.layout(SIZE);
        let seam = Point::new(100.0, 30.0);
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: seam,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: seam,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            ),
            EventResult::Handled
        );
        // Native release without a valid position cannot invoke MouseUp. Its
        // non-spatial cancellation hook must still disarm the concrete widget.
        rt.arena().get(root).unwrap().cancel_pointer_gesture();
        let before = weights.peek();
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(160.0, 30.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            weights.peek(),
            before,
            "cancelled resize must not resume on re-entry"
        );
    });
}
