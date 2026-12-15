//! U4-9: ColumnView witnesses own a mounted scene, including column nodes.
use openapp_geo::Size;
use openapp_model::TreeModel;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_widget::{Runtime, Sizable as _};
use openapp_widgets::ColumnView;
use std::{cell::RefCell, marker::PhantomData};

/// Owns the real ColumnView and drives its runtime, rather than borrowing a
/// detached composite that has no mounted column children.
pub struct MountedColumns<M: TreeModel> {
    pending: RefCell<Option<ColumnView<M>>>,
    scene: RefCell<Option<(Runtime, openapp_geo::WidgetId, Size)>>,
    _model: PhantomData<M>,
}
impl<M: TreeModel> MountedColumns<M> {
    pub fn new(widget: ColumnView<M>) -> Self {
        Self {
            pending: RefCell::new(Some(widget)),
            scene: RefCell::new(None),
            _model: PhantomData,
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
        let id = rt.find(openapp_platform::query::Query::of::<ColumnView<M>>())[0];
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
    /// Names from the real published TreeItems, across the column nodes.
    pub fn item_names(&self) -> Vec<String> {
        let scene = self.scene.borrow();
        let (rt, _, _) = scene.as_ref().expect("paint before publication");
        rt.publish_full_ax_tree()
            .into_accesskit()
            .nodes
            .into_iter()
            .filter_map(|(_, node)| {
                (node.role() == accesskit::Role::TreeItem)
                    .then(|| node.label().map(str::to_owned))
                    .flatten()
            })
            .collect()
    }
    pub fn inspect<T>(&self, read: impl FnOnce(&ColumnView<M>) -> T) -> T {
        if let Some(view) = self.pending.borrow().as_ref() {
            return read(view);
        }
        let scene = self.scene.borrow();
        let (rt, id, _) = scene.as_ref().expect("mounted scene");
        let arena = rt.arena();
        let view = (arena.get(*id).expect("view") as &dyn std::any::Any)
            .downcast_ref::<ColumnView<M>>()
            .expect("ColumnView");
        read(view)
    }
    pub fn path_for_test(&self) -> Vec<M::NodeId> {
        self.inspect(|view| view.path_for_test())
    }
    pub fn select_row_for_test(&self, column: usize, row: usize) {
        self.inspect(|view| view.select_row_for_test(column, row));
    }
    pub fn row_pitch_for_test(&self) -> f32 {
        self.inspect(|view| view.row_pitch_for_test())
    }
    pub fn selection_signal(
        &self,
    ) -> openapp_signals::ReadSignal<openapp_model::Selection<M::NodeId>> {
        self.inspect(|view| view.selection_signal())
    }
    /// The test event is a point in the receiving window, so it must pass
    /// through runtime hit routing and ItemHost before the column consumes it.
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
            _ => panic!("ColumnView fixture only drives press/release and navigation"),
        };
        rt.dispatch_event(&event)
    }
}

pub fn paint_columns<M: TreeModel, S>(
    view: &MountedColumns<M>,
    bounds: openapp_geo::space::Rect<S>,
) -> MockPainter {
    view.paint(bounds)
}
