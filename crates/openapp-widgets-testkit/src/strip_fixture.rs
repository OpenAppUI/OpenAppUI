//! U4-2 a: mounted fixture for the three item strips' pointer regressions.
//! Owns the widget once; geometry/paint/input use its actual arena node.
//! This module serves only scoped strip fixture re-points, not composite retirement.
use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_widget::{Runtime, Sizable};
use std::cell::RefCell;

/// Owns a strip and drives its mounted runtime and ItemHost.
pub struct MountedStrip<W: openapp_widget::Widget + Sizable> {
    pending: RefCell<Option<W>>,
    scene: RefCell<Option<(Runtime, openapp_geo::WidgetId, Size)>>,
}
impl<W: openapp_widget::Widget + Sizable> MountedStrip<W> {
    pub fn new(widget: W) -> Self {
        Self {
            pending: RefCell::new(Some(widget)),
            scene: RefCell::new(None),
        }
    }
    fn prepare<S>(&self, bounds: openapp_geo::space::Rect<S>) {
        if self.scene.borrow().is_some() {
            return;
        }
        let view = self.pending.borrow_mut().take().expect("mount once");
        let size = Size {
            width: bounds.origin.x.max(0.0) + bounds.size.width,
            height: bounds.origin.y.max(0.0) + bounds.size.height,
        };
        let mut rt = Runtime::new(WindowId::MAIN);
        let tree = rt.scope_run(|| {
            Box::new(
                openapp_widgets::column()
                    .width(size.width)
                    .height(size.height)
                    .child(openapp_widgets::spacer().height(bounds.origin.y.max(0.0)))
                    .child(
                        openapp_widgets::row()
                            .child(openapp_widgets::spacer().width(bounds.origin.x.max(0.0)))
                            .child(view.width(bounds.size.width).height(bounds.size.height)),
                    ),
            ) as Box<dyn openapp_widget::Widget>
        });
        let root = rt.insert_dyn_scoped(tree).0;
        rt.set_root(root);
        let mut painter = MockPainter::new();
        for _ in 0..3 {
            rt.tick(&[], size, &mut painter);
        }
        let id = rt.find(openapp_platform::query::Query::of::<W>())[0];
        *self.scene.borrow_mut() = Some((rt, id, size));
    }
    /// Capture the production subtree paint after its connected layout settles.
    pub fn paint<S>(&self, bounds: openapp_geo::space::Rect<S>) -> MockPainter {
        let mut painter = MockPainter::new();
        self.paint_with(bounds, &mut painter);
        painter
    }
    pub fn paint_with<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
        painter: &mut dyn openapp_paint::Painter,
    ) {
        self.prepare(bounds);
        let mut scene = self.scene.borrow_mut();
        let (rt, _, size) = scene.as_mut().unwrap();
        let mut scratch = MockPainter::new();
        for _ in 0..3 {
            rt.tick(&[], *size, &mut scratch);
        }
        rt.mark_window_paint_dirty_for_test();
        rt.paint(painter);
    }
    /// Inspect the actual mounted strip without copying its state.
    pub fn inspect<T>(&self, read: impl FnOnce(&W) -> T) -> T {
        if let Some(view) = self.pending.borrow().as_ref() {
            return read(view);
        }
        let scene = self.scene.borrow();
        let (rt, id, _) = scene.as_ref().expect("mounted scene");
        let arena = rt.arena();
        let view = (arena.get(*id).expect("view") as &dyn std::any::Any)
            .downcast_ref::<W>()
            .expect("mounted strip");
        read(view)
    }
    pub fn dispatch<S>(&self, event: &UiEvent<S>) -> EventResult {
        let mut scene = self.scene.borrow_mut();
        let (rt, id, _) = scene
            .as_mut()
            .expect("paint the mounted scene before dispatch");
        let event: UiEvent = match event {
            UiEvent::MouseDown {
                pos,
                button,
                modifiers,
                click_count,
            } => openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(pos.x, pos.y),
                button: *button,
                modifiers: *modifiers,
                click_count: *click_count,
            }
            .build(),
            UiEvent::MouseUp {
                pos,
                button,
                modifiers,
            } => openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(pos.x, pos.y),
                button: *button,
                modifiers: *modifiers,
            }
            .build(),
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
            } => {
                rt.set_focus(Some(*id));
                openapp_platform::input_recipe::KeyDown {
                    key: key.clone(),
                    modifiers: *modifiers,
                    repeat: *repeat,
                }
                .build()
            }
            UiEvent::MouseMove { pos, modifiers } => openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(pos.x, pos.y),
                modifiers: *modifiers,
            }
            .build(),
            _ => panic!("strip fixture only drives press/release and navigation"),
        };
        rt.dispatch_event(&event)
    }
}

/// Mount a strip state witness through the same ItemHost producer as input.
/// Concrete callers declare their own disabled input before mounting.
pub fn strip_state_runtime<W: openapp_widget::Widget + Sizable>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    theme: &openapp_style::Theme,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Window>,
    view: Size,
    pointer: openapp_geo::space::Point<openapp_geo::space::Window>,
    background: openapp_paint::Color,
) -> Runtime {
    strip_state_runtime_built(
        move || widget,
        bit,
        theme,
        bounds,
        view,
        pointer,
        background,
    )
}

/// Build the strip owner inside its receiving runtime's mount scope.
pub fn strip_state_runtime_built<W: openapp_widget::Widget + Sizable>(
    build: impl FnOnce() -> W,
    bit: openapp_widget::PseudoBits,
    theme: &openapp_style::Theme,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Window>,
    view: Size,
    pointer: openapp_geo::space::Point<openapp_geo::space::Window>,
    background: openapp_paint::Color,
) -> Runtime {
    use openapp_widget::Styled as _;
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(openapp_signals::Signal::new(theme.clone()));
    let tree = rt.scope_run(|| -> Box<dyn openapp_widget::Widget> {
        let control = build().width(bounds.size.width).height(bounds.size.height);
        Box::new(
            openapp_widgets::container()
                .width(view.width)
                .height(view.height)
                .background(background)
                .body(
                    openapp_widgets::column()
                        .child(openapp_widgets::spacer().height(bounds.origin.y))
                        .child(
                            openapp_widgets::row()
                                .child(openapp_widgets::spacer().width(bounds.origin.x))
                                .child(openapp_widgets::container().body(control)),
                        ),
                ),
        )
    });
    let root = rt.insert_dyn_scoped(tree).0;
    rt.set_root(root);
    let mut scratch = MockPainter::new();
    for _ in 0..3 {
        rt.tick(&[], view, &mut scratch);
    }
    if bit & openapp_widget::pseudo::FOCUS != 0 {
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Tab,
                modifiers: openapp_platform::Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
    }
    if bit & openapp_widget::pseudo::PRESSED != 0 {
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: pointer,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
    } else if bit & openapp_widget::pseudo::HOVER != 0 {
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: pointer,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
    }
    for _ in 0..2 {
        rt.tick(&[], view, &mut scratch);
    }
    rt.mark_window_paint_dirty_for_test();
    rt
}

/// Segmented control declaration within the shared mounted fixture protocol.
/// The concrete disabled input remains the runtime's producer.
pub fn segmented_state_runtime<T: Clone + Eq + 'static>(
    widget: openapp_widgets::SegmentedControl<T>,
    bit: openapp_widget::PseudoBits,
    theme: &openapp_style::Theme,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Window>,
    view: Size,
    pointer: openapp_geo::space::Point<openapp_geo::space::Window>,
    background: openapp_paint::Color,
) -> Runtime {
    strip_state_runtime(
        widget.disabled(bit & openapp_widget::pseudo::DISABLED != 0),
        bit,
        theme,
        bounds,
        view,
        pointer,
        background,
    )
}
