//! Keyboard, stable semantics and reveal use the same production scene paths.
use openapp_geo::{
    space::{Committed, Local, Rect},
    Affine, Size, WidgetId,
};
use openapp_platform::{input_recipe, EventResult, Key, UiEvent};
use openapp_scene::{SceneNode, SceneNodeId, SceneNodeSemantics, SceneView, Viewport};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget};
use std::{cell::Cell, rc::Rc};

struct Node {
    id: u64,
    name: Signal<String>,
    bounds: Rect<Local>,
    transform: Affine,
    activated: Rc<Cell<u32>>,
    broad_hit: bool,
}
impl Node {
    fn new(id: u64, x: f32) -> Self {
        Self {
            id,
            name: Signal::new(format!("Node {id}")),
            bounds: Rect::new(x, 20.0, 40.0, 30.0),
            transform: Affine::IDENTITY,
            activated: Rc::new(Cell::new(0)),
            broad_hit: false,
        }
    }
}
impl Renderable for Node {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for Node {
    fn scene_hit_test(&self, point: openapp_geo::space::Point<Local>) -> bool {
        self.broad_hit || self.bounds.contains(point)
    }
    fn scene_bounds(&self) -> Rect<Local> {
        self.bounds
    }
    fn scene_transform(&self) -> Affine {
        self.transform
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn scene_semantics(&self) -> Option<SceneNodeSemantics> {
        Some(
            SceneNodeSemantics::new(SceneNodeId(self.id), self.name.get())
                .description("Test object")
                .connections(if self.id == 10 {
                    vec![SceneNodeId(20)]
                } else {
                    vec![]
                }),
        )
    }
    fn activate_scene(&self, _: &mut EventCtx<'_>) {
        self.activated.set(self.activated.get() + 1);
    }
}

/// A native control in a node: it takes a press and the focus.
struct Control;
impl Renderable for Control {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Control {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(&self, _: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
}

/// Widgets next to each other, each as wide as given and [`SideBySide::HEIGHT`] high.
struct SideBySide {
    waiting: Vec<(f32, Box<dyn Widget>)>,
    placed: Vec<(f32, WidgetId)>,
}
impl SideBySide {
    const HEIGHT: f32 = 150.0;

    fn new(waiting: Vec<(f32, Box<dyn Widget>)>) -> Self {
        Self {
            waiting,
            placed: Vec::new(),
        }
    }
    fn size(&self) -> Size {
        Size {
            width: self.placed.iter().map(|(width, _)| width).sum(),
            height: Self::HEIGHT,
        }
    }
}
impl Renderable for SideBySide {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for SideBySide {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.placed.iter().map(|(_, id)| id));
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        for (width, child) in self.waiting.drain(..) {
            self.placed.push((width, arena.insert_dyn(child).0));
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Fixed(self.size()),
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        _: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let mut x = 0.0;
        let children = self.placed.iter().map(|&(width, id)| {
            let bounds = Rect::new(x, 0.0, width, Self::HEIGHT);
            x += width;
            openapp_widget::StructuralChildPlacement::new(id, bounds)
        });
        Some(
            openapp_widget::StructuralPlacement::new(children.collect()).with_own_size(self.size()),
        )
    }
}

fn run(test: impl FnOnce(&SignalScope) + Send + 'static) {
    openapp_test_worker::on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_i18n::install_translator(Rc::new(
                openapp_i18n::FluentTranslator::from_static_roots(&[
                    openapp_scene::BUNDLED_SCENE_CATALOGS,
                ]),
            ));
            test(&scope);
        });
    });
}

#[test]
fn keys_reveal_activate_and_leave_tab_to_the_runtime() {
    run(|scope| {
        let second = Node::new(20, 500.0);
        let activated = second.activated.clone();
        let view = SceneView::with_nodes(vec![Node::new(10, 20.0), second]);
        let bounds = Signal::new(Some(Rect::new(37.0, 53.0, 200.0, 150.0)));
        let _binding = view.geometry().unwrap().bind(bounds.read_only());
        let mut stack = openapp_widget::InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut stack, &mut effects);
        view.handle(&mut ctx, &UiEvent::FocusGained);
        assert_eq!(view.focused_node(), Some(SceneNodeId(10)));
        assert_eq!(
            view.handle(
                &mut ctx,
                &input_recipe::KeyDown::new(Key::ArrowRight).build()
            ),
            EventResult::Handled
        );
        assert_eq!(view.focused_node(), Some(SceneNodeId(20)));
        assert_eq!(activated.get(), 0, "navigation must not activate");
        let items = view.accessibility_items().unwrap();
        let rect = items.items[1].rect.unwrap();
        assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= 200.0);
        assert_eq!(items.focus, Some(20));
        assert!(items.items[0]
            .node
            .value
            .as_ref()
            .unwrap()
            .contains("Connected to: Node 20"));
        assert!(items.items[1]
            .node
            .value
            .as_ref()
            .unwrap()
            .contains("Connected from: Node 10"));
        view.handle(&mut ctx, &input_recipe::KeyDown::new(Key::Enter).build());
        assert_eq!(activated.get(), 1);
        let repeat = input_recipe::KeyDown {
            key: Key::Enter,
            repeat: true,
            modifiers: Default::default(),
        }
        .build();
        view.handle(&mut ctx, &repeat);
        assert_eq!(activated.get(), 1);
        assert_eq!(
            view.handle(&mut ctx, &input_recipe::KeyDown::new(Key::Tab).build()),
            EventResult::Ignored
        );
        view.handle(&mut ctx, &UiEvent::FocusLost);
        assert_eq!(view.focused_node(), Some(SceneNodeId(20)));
        view.handle(&mut ctx, &input_recipe::KeyDown::new(Key::Home).build());
        assert_eq!(view.focused_node(), Some(SceneNodeId(10)));
    });
}

#[test]
fn identity_survives_reorder_and_offscreen_publication_and_rejects_duplicates() {
    run(|_| {
        let view = SceneView::with_nodes(vec![Node::new(10, 0.0), Node::new(20, 5000.0)]);
        assert!(view.focus_node(SceneNodeId(20)));
        view.set_nodes(vec![Node::new(20, 5000.0), Node::new(10, 0.0)]);
        assert_eq!(view.focused_node(), Some(SceneNodeId(20)));
        assert_eq!(
            view.accessibility_items()
                .unwrap()
                .items
                .iter()
                .map(|i| i.key)
                .collect::<Vec<_>>(),
            vec![20, 10]
        );
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            view.push(Node::new(10, 1.0))
        }));
        assert!(failed.is_err());
        assert_eq!(view.node_count(), 2, "invalid update is atomic");
        view.set_nodes(vec![Node::new(10, 0.0)]);
        assert_eq!(view.focused_node(), Some(SceneNodeId(10)));
        assert!(view
            .accessibility_actions(openapp_widget::AxActionTarget::Item(20))
            .actions()
            .next()
            .is_none());
        assert!(!view.focus_node(SceneNodeId(99)));
        view.set_nodes(vec![]);
        assert_eq!(view.focused_node(), None);
        assert!(view.accessibility_items().is_none());
    });
}

#[test]
fn reveal_uses_four_corners_and_handles_oversized_and_singular_nodes() {
    run(|_| {
        let mut node = Node::new(10, 300.0);
        node.transform = Affine::rotate(0.7).compose(Affine::scale(1.3, 0.8));
        let view = SceneView::with_nodes(vec![node]);
        let bounds = Signal::new(Some(Rect::new(91.0, 43.0, 200.0, 180.0)));
        let _binding = view.geometry().unwrap().bind(bounds.read_only());
        for zoom in [0.1, 1.0, 10.0] {
            view.set_viewport(
                Viewport::IDENTITY
                    .with_zoom(openapp_scene::Zoom::new(zoom))
                    .with_rotation(0.4),
            );
            assert!(view.reveal_node(SceneNodeId(10)));
            let r = view.accessibility_items().unwrap().items[0].rect.unwrap();
            for (start, len, extent) in [(r[0], r[2], 200.0), (r[1], r[3], 180.0)] {
                if len <= extent {
                    assert!(start >= -0.001 && start + len <= extent + 0.001);
                } else {
                    assert!(
                        start < extent && start + len > 0.0,
                        "shared reveal preserves an overlapping oversized object"
                    );
                }
            }
            let before = view.viewport_peek();
            view.reveal_node(SceneNodeId(10));
            assert!((before.pan().x - view.viewport_peek().pan().x).abs() < 0.001);
        }
        let mut singular = Node::new(20, 0.0);
        singular.transform = Affine::scale(0.0, 1.0);
        view.set_nodes(vec![singular]);
        assert!(!view.focus_node(SceneNodeId(20)));
        assert!(!view.reveal_node(SceneNodeId(20)));
        let ax = view.accessibility_items().unwrap();
        assert!(ax.items[0].node.state.disabled);
        assert!(ax.items[0].rect.is_none());
    });
}

#[test]
fn native_item_actions_route_focus_reveal_and_activation_through_runtime() {
    run(|_| {
        use openapp_geo::Size;
        use openapp_platform::{AxGesture, AxTarget, WindowId};
        use openapp_widget::Runtime;
        let second = Node::new(20, 500.0);
        let activated = second.activated.clone();
        let first = Node::new(10, 20.0);
        let first_name = first.name.clone();
        let view = SceneView::with_nodes(vec![first, second]);
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(view));
        runtime.set_root(id);
        let mut painter = openapp_paint::test_support::MockPainter::default();
        let size = Size {
            width: 200.0,
            height: 150.0,
        };
        runtime.tick(&[], size, &mut painter);
        let before = runtime.publish_full_ax_tree().into_accesskit();
        let target_id = before
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Node 20"))
            .unwrap()
            .0;
        assert!(runtime.ax_enqueue_action(AxTarget::Item { owner: id, key: 20 }, AxGesture::Focus));
        runtime.tick(&[], size, &mut painter);
        assert_eq!(activated.get(), 0);
        assert_eq!(runtime.focus().focused().unwrap().id(), id);
        let after = runtime.publish_full_ax_tree().into_accesskit();
        assert_eq!(after.focus, target_id);
        let rect = after
            .nodes
            .iter()
            .find(|(key, _)| *key == target_id)
            .unwrap()
            .1
            .bounds()
            .unwrap();
        assert!(rect.x0 >= 0.0 && rect.x1 <= 200.0);
        let publications = runtime.ax_publish_build_count_for_test();
        first_name.set("Renamed offscreen object".into());
        openapp_signals::SignalRuntime::flush();
        runtime.tick(&[], size, &mut painter);
        assert!(
            runtime.ax_publish_build_count_for_test() > publications,
            "semantic-only changes on culled objects must republish accessibility"
        );
        assert!(runtime
            .publish_full_ax_tree()
            .into_accesskit()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Renamed offscreen object")));

        assert!(runtime.ax_enqueue_action(AxTarget::Item { owner: id, key: 20 }, AxGesture::Press));
        runtime.tick(&[], size, &mut painter);
        assert_eq!(activated.get(), 1);
        assert!(!runtime.ax_enqueue_action(
            AxTarget::Item {
                owner: id,
                key: 999
            },
            AxGesture::Press
        ));
    });
}

#[test]
fn runtime_focus_cause_controls_scene_reveal_and_focus_ring() {
    run(|_| {
        use openapp_geo::Size;
        use openapp_platform::{Modifiers, MouseButton, WindowId};
        use openapp_widget::{PseudoStateRead, Runtime};
        let view = SceneView::with_nodes(vec![Node::new(10, 190.0)]);
        let viewport = view.viewport_signal();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(view));
        runtime.set_root(id);
        let size = Size {
            width: 200.0,
            height: 150.0,
        };
        let mut painter = openapp_paint::test_support::MockPainter::default();
        runtime.tick(&[], size, &mut painter);
        painter.stroke_rects.clear();
        runtime.tick(
            &[input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(195.0, 25.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()],
            size,
            &mut painter,
        );
        assert_eq!(runtime.focus().focused().unwrap().id(), id);
        assert_eq!(
            viewport.peek(),
            Viewport::IDENTITY,
            "pointer arrival must not reveal"
        );
        assert!(!PseudoStateRead::read_arena(&runtime.arena(), id).focus_ring());
        assert!(
            painter.stroke_rects.is_empty(),
            "pointer focus must not paint a keyboard ring"
        );
        runtime.tick(
            &[input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(195.0, 25.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()],
            size,
            &mut painter,
        );
        painter.stroke_rects.clear();
        runtime.tick(
            &[input_recipe::KeyDown::new(Key::Home).build()],
            size,
            &mut painter,
        );
        assert_ne!(
            viewport.peek(),
            Viewport::IDENTITY,
            "keyboard navigation must reveal"
        );
        assert!(PseudoStateRead::read_arena(&runtime.arena(), id).focus_ring());
        assert!(
            painter
                .stroke_rects
                .iter()
                .any(|stroke| stroke.rect.size.width < 100.0 && stroke.rect.size.height < 100.0),
            "runtime modality must enable the object ring, not merely a host outline"
        );
        runtime.set_focus(None);
        painter.stroke_rects.clear();
        runtime.tick(&[], size, &mut painter);
        assert!(
            painter.stroke_rects.is_empty(),
            "blur must remove the ring without a local flag"
        );
    });
}

#[test]
fn oversized_reveal_preserves_overlap_then_aligns_a_fully_offscreen_object() {
    run(|_| {
        let mut node = Node::new(10, -100.0);
        node.bounds.size.width = 400.0;
        let view = SceneView::with_nodes(vec![node]);
        let bounds = Signal::new(Some(Rect::new(0.0, 0.0, 200.0, 150.0)));
        let _binding = view.geometry().unwrap().bind(bounds.read_only());
        assert!(view.reveal_node(SceneNodeId(10)));
        assert_eq!(view.viewport_peek(), Viewport::IDENTITY);
        view.pan_by(600.0, 0.0);
        assert!(view.reveal_node(SceneNodeId(10)));
        assert_eq!(
            view.accessibility_items().unwrap().items[0].rect.unwrap()[0],
            0.0
        );
        let revealed = view.viewport_peek();
        assert!(view.reveal_node(SceneNodeId(10)));
        assert_eq!(
            view.viewport_peek(),
            revealed,
            "a second reveal must be a no-op"
        );
    });
}

#[test]
fn pointer_focus_redirected_from_another_widget_still_reveals_the_graph_object() {
    run(|_| {
        use openapp_platform::{Modifiers, MouseButton, WindowId};
        use openapp_widget::{FocusArrival, Runtime, WidgetHandle};

        struct Redirect(Rc<Cell<Option<WidgetId>>>);
        impl Renderable for Redirect {
            fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
        }
        impl Widget for Redirect {
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
                if matches!(event, UiEvent::MouseDown { .. }) {
                    ctx.request_focus(WidgetHandle::<dyn Widget>::from_id(self.0.get().unwrap()));
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
        }
        struct Capture {
            view: SceneView<Node>,
            id: Rc<Cell<Option<WidgetId>>>,
            cause: Rc<Cell<Option<(FocusArrival, bool)>>>,
        }
        impl Renderable for Capture {
            fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
                self.view.paint(ctx, bounds);
            }
        }
        impl Widget for Capture {
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
                self.view.geometry()
            }
            fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
                self.id.set(Some(mount.widget_id()));
                self.view.mount(mount);
            }
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                self.view.taffy_style_contribution()
            }
            fn is_focusable(&self) -> bool {
                self.view.is_focusable()
            }
            fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
                if let Some(arrival) = ctx.focus_arrival() {
                    self.cause.set(Some((arrival, ctx.focus_reveal_allowed())));
                }
                self.view.handle(ctx, event)
            }
        }
        let target = Rc::new(Cell::new(None));
        let cause = Rc::new(Cell::new(None));
        let view = SceneView::with_nodes(vec![Node::new(10, 500.0)]);
        let viewport = view.viewport_signal();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let root_id = runtime
            .scope_run(|| {
                let root = SideBySide::new(vec![
                    (100.0, Box::new(Redirect(target.clone()))),
                    (
                        200.0,
                        Box::new(Capture {
                            view,
                            id: target.clone(),
                            cause: cause.clone(),
                        }),
                    ),
                ]);
                openapp_widget::WidgetApp::root(root)
            })
            .id();
        runtime.set_root(root_id);
        let size = Size {
            width: 300.0,
            height: 150.0,
        };
        let mut painter = openapp_paint::test_support::MockPainter::default();
        runtime.tick(&[], size, &mut painter);
        runtime.tick(
            &[input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()],
            size,
            &mut painter,
        );
        assert_eq!(runtime.focus().focused().map(|h| h.id()), target.get());
        assert_eq!(cause.get(), Some((FocusArrival::Pointer, true)));
        assert_eq!(
            viewport.peek().pan().x,
            -340.0,
            "a pointer request off its hit path must use the shared reveal policy"
        );
    });
}

#[test]
fn embedded_press_uses_native_row_identity_not_canvas_hit_shape() {
    run(|_| {
        // The second node's canvas hit shape overlaps the first control, while
        // its native content is elsewhere. Native dispatch owns the recipient.
        let first = Node::new(10, 20.0);
        let first_activated = first.activated.clone();
        let mut second = Node::new(20, 120.0);
        second.broad_hit = true;
        let second_activated = second.activated.clone();
        let view = SceneView::with_nodes(vec![first, second]).with_widget_nodes(|_| Control);
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(view));
        runtime.set_root(id);
        let size = openapp_geo::Size {
            width: 200.0,
            height: 150.0,
        };
        let mut painter = openapp_paint::test_support::MockPainter::default();
        runtime.tick(&[], size, &mut painter);
        runtime.tick(
            &[input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(30.0, 30.0),
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build()],
            size,
            &mut painter,
        );
        assert_eq!(first_activated.get(), 1);
        assert_eq!(second_activated.get(), 0);
        let arena = runtime.arena();
        let view = (arena.get(id).unwrap() as &dyn std::any::Any)
            .downcast_ref::<SceneView<Node>>()
            .unwrap();
        assert_eq!(view.focused_node(), Some(SceneNodeId(10)));
        assert_ne!(runtime.focus().focused().unwrap().id(), id);
    });
}

#[test]
fn native_and_logical_reveal_share_empty_allocation_and_pan_rules() {
    run(|_| {
        let view = SceneView::with_nodes(vec![Node::new(10, 500.0)]);
        let bounds = Signal::new(Some(Rect::new(37.0, 53.0, 0.0, 0.0)));
        let _binding = view.geometry().unwrap().bind(bounds.read_only());
        let target = Rect::new(500.0, 20.0, 40.0, 30.0);
        assert_eq!(view.reveal_child_rect(target), target);
        assert!(!view.reveal_node(SceneNodeId(10)));
        assert_eq!(view.viewport_peek(), Viewport::IDENTITY);
        bounds.set(Some(Rect::new(37.0, 53.0, 200.0, 150.0)));
        let shown = view.reveal_child_rect(target);
        let native_viewport = view.viewport_peek();
        assert_eq!(shown.origin.x + shown.size.width, 200.0);
        view.set_viewport(Viewport::IDENTITY);
        assert!(view.reveal_node(SceneNodeId(10)));
        assert_eq!(view.viewport_peek(), native_viewport);
    });
}

#[test]
fn graph_readouts_follow_locale_and_app_catalog_overrides() {
    run(|_| {
        use openapp_geo::Locale;
        use openapp_i18n::{install_locale_service, install_translator, FluentTranslator};
        let locale = install_locale_service(Locale::from_bcp47("en-US"));
        let view = SceneView::with_nodes(vec![Node::new(10, 20.0), Node::new(20, 80.0)]);
        assert_eq!(
            view.accessibility().unwrap().name.as_deref(),
            Some("Scene graph")
        );
        locale.set_locale(Locale::from_bcp47("de"));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            view.accessibility().unwrap().name.as_deref(),
            Some("Szenengraph")
        );
        assert!(view
            .accessibility()
            .unwrap()
            .value
            .unwrap()
            .contains("Pfeiltasten"));
        let items = view.accessibility_items().unwrap();
        assert!(items.items[0]
            .node
            .value
            .as_ref()
            .unwrap()
            .contains("Verbunden mit: Node 20."));
        assert!(items.items[1]
            .node
            .value
            .as_ref()
            .unwrap()
            .contains("Verbunden von: Node 10."));
        locale.set_locale(Locale::from_bcp47("ar"));
        openapp_signals::SignalRuntime::flush();
        let value = view.accessibility_items().unwrap().items[0]
            .node
            .value
            .clone()
            .unwrap();
        assert!(value.contains("متصل إلى: Node 20."));
        assert!(!value.contains(['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}']));
        const APP: &[(&str, &str)] = &[("en-US", "scene-graph-name = Application graph")];
        install_translator(Rc::new(FluentTranslator::from_static_roots(&[
            APP,
            openapp_scene::BUNDLED_SCENE_CATALOGS,
        ])));
        locale.set_locale(Locale::from_bcp47("en-US"));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            view.accessibility().unwrap().name.as_deref(),
            Some("Application graph")
        );
        assert!(view.accessibility_items().unwrap().items[0]
            .node
            .value
            .as_ref()
            .unwrap()
            .contains("Connected to: Node 20."));
    });
}
