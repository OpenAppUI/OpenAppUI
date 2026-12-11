//! Scene audit: typed input and mounted repaint scheduling.
use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{Affine, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_scene::{SceneNode, SceneView, Viewport};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};
use std::{cell::Cell, rc::Rc};

struct Node(Rc<Cell<Option<Point<Local>>>>);
impl Renderable for Node {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(&self, _: &mut EventCtx<'_>, _: &UiEvent<Committed>) -> EventResult {
        panic!("scene input must not masquerade as committed input")
    }
}
impl SceneNode for Node {
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(0.0, 0.0, 20.0, 20.0)
    }
    fn scene_transform(&self) -> Affine {
        Affine::translate(11.0, 17.0)
            .compose(Affine::rotate(0.3))
            .compose(Affine::scale(1.5, 0.75))
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn handle_scene(&self, _: &mut EventCtx<'_>, event: &UiEvent<Local>) -> EventResult {
        let UiEvent::MouseDown {
            pos,
            button,
            modifiers,
            click_count,
        } = event
        else {
            panic!("mouse down")
        };
        assert_eq!(*button, MouseButton::Left);
        assert_eq!(*modifiers, Modifiers::SHIFT);
        assert_eq!(*click_count, 2);
        self.0.set(Some(*pos));
        EventResult::Handled
    }
}

#[test]
fn hit_and_dispatch_agree_under_origin_zoom_rotation_and_node_transform() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let received = Rc::new(Cell::new(None));
            let node = Node(received.clone());
            let tx = node.scene_transform();
            let view = SceneView::with_nodes(vec![node]);
            let bounds = Signal::new(Some(Rect::<Committed>::new(37.0, 53.0, 300.0, 200.0)));
            let _binding = view.geometry().unwrap().bind(bounds.read_only());
            let viewport = Viewport::IDENTITY
                .panned_by(23.0, 31.0)
                .with_zoom(openapp_scene::Zoom::new(2.0))
                .with_rotation(0.7);
            view.set_viewport(viewport);
            let expected = Point::<Local>::new(7.0, 9.0);
            let painted = viewport.to_affine().compose(tx).transform_point(expected);
            let pos = Point::<Committed>::new(painted.x + 37.0, painted.y + 53.0);
            assert_eq!(view.hit_test_window_point(pos), Some(0));
            let mut stack = openapp_widget::InterceptionStack::new();
            let mut effects = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
            let result = view.handle(
                &mut ctx,
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::SHIFT,
                    click_count: 2,
                }
                .build(),
            );
            assert_eq!(result, EventResult::Handled);
            let actual = received.get().expect("hit node received local event");
            assert!(
                (actual.x - expected.x).abs() < 0.0001 && (actual.y - expected.y).abs() < 0.0001
            );
        });
    });
}

struct Wrap(Rc<SceneView<Node>>);
impl Renderable for Wrap {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.0.paint(ctx, bounds);
    }
}
impl Widget for Wrap {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.0.geometry()
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.0.mount(mount);
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(
            Size {
                width: 200.0,
                height: 200.0,
            }
            .into(),
        )
    }
}

#[test]
fn mounted_content_edits_schedule_paint_without_an_event() {
    openapp_test_worker::on_main(|| {
        let view = Rc::new(SceneView::<Node>::new());
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (id, _handle) = runtime.insert_dyn_scoped(Box::new(Wrap(view.clone())));
        runtime.set_root(id);
        openapp_signals::SignalRuntime::flush();
        runtime.apply_pending_signal_dirty();
        for replace in [false, true] {
            Runtime::clear_pending_signal_dirty();
            assert!(
                openapp_signals::SignalRuntime::peek_pending_widget_dirty_for(
                    WindowId::MAIN.raw().get()
                )
                .is_empty()
            );
            let node = Node(Rc::new(Cell::new(None)));
            if replace {
                view.set_nodes(vec![node]);
            } else {
                view.push(node);
            }
            let requests = openapp_signals::SignalRuntime::peek_pending_widget_dirty_for(
                WindowId::MAIN.raw().get(),
            );
            assert!(
                requests
                    .iter()
                    .any(|(target, tag)| *target == id
                        && *tag == openapp_signals::FieldTag::PaintOnly)
            );
            assert!(openapp_signals::SignalRuntime::owner_has_pending_paint(
                WindowId::MAIN.raw().get()
            ));
        }
    });
}

#[test]
fn a_scene_node_can_replace_its_own_scene_during_input() {
    struct SelfEditing(std::rc::Weak<SceneView<SelfEditing>>);
    impl Renderable for SelfEditing {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
    }
    impl Widget for SelfEditing {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }
    impl SceneNode for SelfEditing {
        fn scene_bounds(&self) -> Rect<Local> {
            Rect::new(0.0, 0.0, 20.0, 20.0)
        }
        fn scene_transform(&self) -> Affine {
            Affine::IDENTITY
        }
        fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
        fn handle_scene(&self, _: &mut EventCtx<'_>, _: &UiEvent<Local>) -> EventResult {
            let view = self.0.upgrade().unwrap();
            view.set_nodes(vec![]);
            assert_eq!(view.node_count(), 0);
            EventResult::Handled
        }
    }
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let view = Rc::new(SceneView::new());
            view.push(SelfEditing(Rc::downgrade(&view)));
            let bounds = Signal::new(Some(Rect::<Committed>::new(0.0, 0.0, 100.0, 100.0)));
            let _binding = view.geometry().unwrap().bind(bounds.read_only());
            let mut stack = openapp_widget::InterceptionStack::new();
            let mut effects = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
            assert_eq!(
                view.handle(
                    &mut ctx,
                    &openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(1.0, 1.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1
                    }
                    .build()
                ),
                EventResult::Handled
            );
            assert_eq!(view.node_count(), 0);
        });
    });
}

struct PointerNode(Rc<std::cell::RefCell<Vec<UiEvent<Local>>>>);
impl Renderable for PointerNode {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for PointerNode {
    fn cancel_pointer_gesture(&self) {
        self.0.borrow_mut().push(UiEvent::PointerCancelled);
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for PointerNode {
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(0.0, 0.0, 20.0, 20.0)
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn handle_scene(&self, _: &mut EventCtx<'_>, event: &UiEvent<Local>) -> EventResult {
        self.0.borrow_mut().push(event.clone());
        EventResult::Handled
    }
}
#[test]
fn scene_capture_delivers_outside_moves_release_and_removed_node_cancellation() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let events=Rc::new(std::cell::RefCell::new(Vec::new()));
            let scene=SceneView::with_nodes(vec![PointerNode(events.clone())]);
            let bounds = Signal::new(Some(Rect::<Committed>::new(0.0, 0.0, 100.0, 100.0)));
            let _binding = scene.geometry().unwrap().bind(bounds.read_only());
            let mut stack=openapp_widget::InterceptionStack::new();
            let mut effects=openapp_widget::DispatchEffects::default();
            let mut ctx=EventCtx::new(&scope,&mut stack,&mut effects);
            let down=openapp_platform::input_recipe::MouseDown {pos:Point::new(5.0,5.0),button:MouseButton::Right,modifiers:Modifiers::NONE,click_count:1}.build();
            scene.handle(&mut ctx,&down);
            scene.handle(&mut ctx,&openapp_platform::input_recipe::MouseMove {pos:Point::new(200.0,300.0),modifiers:Modifiers::NONE}.build());
            scene.handle(&mut ctx,&openapp_platform::input_recipe::MouseUp {pos:Point::new(200.0,300.0),button:MouseButton::Right,modifiers:Modifiers::NONE}.build());
            assert!(matches!(events.borrow()[1],UiEvent::MouseMove{pos,..} if pos.x==200.0 && pos.y==300.0));
            assert!(matches!(events.borrow()[2],UiEvent::MouseUp{button:MouseButton::Right,..}));
            assert_eq!(scene.handle(&mut ctx,&openapp_platform::input_recipe::MouseMove {pos:Point::new(200.0,300.0),modifiers:Modifiers::NONE}.build()),EventResult::Ignored);
            scene.handle(&mut ctx,&down);
            scene.set_nodes(Vec::new());
            scene.handle(&mut ctx,&openapp_platform::input_recipe::MouseMove {pos:Point::new(5.0,5.0),modifiers:Modifiers::NONE}.build());
            assert!(matches!(events.borrow().last(),Some(UiEvent::PointerCancelled)));
        });
    });
}
#[test]
fn rotation_snapping_accumulates_deltas_and_resets_at_gesture_boundaries() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let gestures = openapp_scene::ViewportGestures::default()
                .rotate_gesture(true)
                .rotate_snap_deg(Some(15.0));
            let scene = SceneView::<PointerNode>::new().gestures(gestures);
            let bounds = Signal::new(Some(Rect::<Committed>::new(0.0, 0.0, 100.0, 100.0)));
            let _binding = scene.geometry().unwrap().bind(bounds.read_only());
            let mut stack = openapp_widget::InterceptionStack::new();
            let mut effects = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut stack, &mut effects);
            for i in 0..30 {
                scene.handle(
                    &mut ctx,
                    &UiEvent::Rotate {
                        pos: Point::new(0.0, 0.0),
                        delta: 1.0_f32.to_radians(),
                        modifiers: Modifiers::NONE,
                        phase: if i == 0 {
                            openapp_platform::ScrollPhase::Started
                        } else {
                            openapp_platform::ScrollPhase::Moved
                        },
                    },
                );
            }
            assert!((scene.viewport_peek().rotation().to_degrees() - 30.0).abs() < 0.001);
            scene.set_viewport(Viewport::IDENTITY);
            for phase in [
                openapp_platform::ScrollPhase::Started,
                openapp_platform::ScrollPhase::Ended,
                openapp_platform::ScrollPhase::Started,
            ] {
                scene.handle(
                    &mut ctx,
                    &UiEvent::Rotate {
                        pos: Point::new(0.0, 0.0),
                        delta: 3.0_f32.to_radians(),
                        modifiers: Modifiers::NONE,
                        phase,
                    },
                );
            }
            assert_eq!(scene.viewport_peek().rotation(), 0.0);
        });
    });
}
