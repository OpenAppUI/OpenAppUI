//! Arena content uses the same keyed rows, ownership and mapping pipeline as collections.
use super::*;
use crate::SceneNodeId;
use openapp_geo::space::{Committed, Local};
use openapp_widget::{
    ChildSlot, ItemRows, ItemState, Mapping, MappingValue, RowState, RowTemplate,
};

pub(super) struct WidgetNodes {
    pub rows: ItemRows<SceneNodeId>,
    pub state: RowState<SceneNodeId>,
    pub template: RowTemplate<SceneNodeId>,
}
impl WidgetNodes {
    pub fn new<W: Widget>(factory: impl Fn(SceneNodeId) -> W + 'static) -> Self {
        Self {
            rows: ItemRows::with_ax_key(|id: &SceneNodeId| id.0),
            state: Rc::new(|_| ItemState::default()),
            template: Rc::new(move |id, _| Box::new(factory(*id))),
        }
    }
}

pub(super) fn node_aabb<N: SceneNode>(node: &N) -> Option<Rect<Local>> {
    mapped_bounds(node.scene_bounds(), node.scene_transform())
}

pub(super) fn mapped_bounds(b: Rect<Local>, tx: Affine) -> Option<Rect<Local>> {
    tx.invert()?;
    if !tx.as_array().iter().all(|v| v.is_finite())
        || ![b.origin.x, b.origin.y, b.size.width, b.size.height]
            .iter()
            .all(|v| v.is_finite())
    {
        return None;
    }
    let r = openapp_widget::map_rect_aabb(tx, b);
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
        .iter()
        .all(|v| v.is_finite())
        .then_some(r)
}

pub(super) struct NodeContent<N: SceneNode> {
    nodes: Rc<RefCell<Vec<Rc<N>>>>,
    key: SceneNodeId,
    // Shared by layout and mapping, but only a position hint. Every lookup
    // validates the current node's ID and reads the live node from the list.
    index: Rc<Cell<Option<usize>>>,
    child: ChildSlot,
    active: Rc<Cell<Option<SceneNodeId>>>,
    repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
}
impl<N: SceneNode> NodeContent<N> {
    pub fn new(
        nodes: Rc<RefCell<Vec<Rc<N>>>>,
        key: SceneNodeId,
        child: impl Widget,
        active: Rc<Cell<Option<SceneNodeId>>>,
        repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    ) -> Self {
        Self {
            nodes,
            key,
            index: Rc::new(Cell::new(None)),
            child: ChildSlot::new(child),
            active,
            repaint,
        }
    }
    fn node(&self) -> Option<Rc<N>> {
        find_node(&self.nodes, self.key, &self.index)
    }
}
fn find_node<N: SceneNode>(
    nodes: &RefCell<Vec<Rc<N>>>,
    key: SceneNodeId,
    index: &Cell<Option<usize>>,
) -> Option<Rc<N>> {
    let nodes = nodes.borrow();
    if let Some(node) = index.get().and_then(|i| nodes.get(i)) {
        if node.scene_semantics().is_some_and(|s| s.id == key) {
            return Some(node.clone());
        }
    }
    let found = nodes
        .iter()
        .enumerate()
        .find(|(_, node)| node.scene_semantics().is_some_and(|s| s.id == key));
    index.set(found.as_ref().map(|(i, _)| *i));
    found.map(|(_, node)| node.clone())
}
impl<N: SceneNode> Renderable for NodeContent<N> {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl<N: SceneNode> Widget for NodeContent<N> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.id());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
    fn capture(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        // The runtime already chose this keyed row by mapped hit testing.
        // Repeating the canvas hit test here can pick another overlapping node.
        if matches!(
            event,
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            }
        ) {
            if let Some(node) = self.node() {
                self.active.set(Some(self.key));
                node.activate_scene(ctx);
                if let Some(repaint) = self.repaint.borrow().as_ref() {
                    repaint.paint();
                }
            }
        }
        EventResult::Ignored
    }
    fn mapping(&self) -> Mapping {
        let nodes = self.nodes.clone();
        let key = self.key;
        let index = self.index.clone();
        Mapping::new()
            .hit_self(false)
            .transform(MappingValue::computed(move |_| {
                let Some(node) = find_node(&nodes, key, &index) else {
                    return Affine::IDENTITY;
                };
                let transform = node.scene_transform();
                // Translation around the AABB origin cancels for identity.
                // Read the live transform on every publication (including
                // reactive dependencies), but avoid inversion and corner maps
                // for the common untransformed node.
                if transform == Affine::IDENTITY {
                    return Affine::IDENTITY;
                }
                let Some(aabb) = mapped_bounds(node.scene_bounds(), transform) else {
                    return Affine::IDENTITY;
                };
                // The runtime tests the row's AABB before descending. Its
                // child retains the original node rectangle; conjugating the
                // node transform around the AABB origin keeps both in the
                // same scene frame without a second pointer/paint pipeline.
                let p = aabb.origin;
                Affine::translate(-p.x, -p.y)
                    .compose(transform)
                    .compose(Affine::translate(p.x, p.y))
            }))
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        size: openapp_geo::Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let node = self.node()?;
        let aabb = node_aabb(node.as_ref())?;
        let b = node.scene_bounds();
        let placements = self
            .child
            .id()
            .into_iter()
            .map(|id| {
                openapp_widget::StructuralChildPlacement::new(
                    id,
                    Rect::new(
                        b.origin.x - aabb.origin.x,
                        b.origin.y - aabb.origin.y,
                        b.size.width,
                        b.size.height,
                    ),
                )
            })
            .collect();
        Some(openapp_widget::StructuralPlacement::new(placements).with_own_size(size))
    }
}
