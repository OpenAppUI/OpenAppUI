//! Typed graph editor composed from SceneView and native property controls.
mod model;
use crate::bundled_i18n::live_message;
use crate::canvas_editor::{DocumentSession, EdgePan, EditorCanvas};
use crate::{
    Column, Property, PropertyError, PropertyErrorKind, PropertyInspector, PropertyValueState,
};
pub use model::*;
use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_paint::{Paint, PathBuilder, Stroke};
use openapp_platform::{Key, MouseButton, UiEvent};
use openapp_scene::{SceneNode, SceneNodeId, SceneNodeSemantics, SceneView};
use openapp_signals::{EffectHandle, MaybeSignal, ReadSignal, Signal};
use openapp_widget::{EventCtx, EventResult, Renderable, Sizable, Styled, Widget};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Arc,
};
fn width() -> f32 {
    190. * crate::typography::content_scale().max(1.)
}
fn header() -> f32 {
    36. * crate::typography::content_scale().max(1.)
}
fn port_row() -> f32 {
    26. * crate::typography::content_scale().max(1.)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Object {
    Node(usize),
    Port(usize),
    Edge(usize),
}
#[derive(Default, PartialEq, Eq)]
struct Index {
    objects: HashMap<u64, Object>,
    ports: HashMap<u64, Vec<usize>>,
    slot: HashMap<u64, usize>,
    outgoing: HashMap<u64, Vec<SceneNodeId>>,
}
impl Index {
    fn new(d: &GraphDocument) -> Self {
        let mut i = Self::default();
        for (idx, n) in d.nodes.iter().enumerate() {
            i.objects.insert(n.id.get(), Object::Node(idx));
        }
        let mut rows = HashMap::<(u64, bool), usize>::new();
        for (idx, p) in d.ports.iter().enumerate() {
            i.objects.insert(p.id.get(), Object::Port(idx));
            i.ports.entry(p.node.get()).or_default().push(idx);
            let row = rows
                .entry((p.node.get(), p.direction == PortDirection::Output))
                .or_default();
            i.slot.insert(p.id.get(), *row);
            *row += 1;
        }
        for (idx, e) in d.edges.iter().enumerate() {
            i.objects.insert(e.id.get(), Object::Edge(idx));
            i.outgoing
                .entry(e.from.get())
                .or_default()
                .push(SceneNodeId(e.to.get()));
        }
        i
    }
}
struct Drag {
    base: GraphDocument,
    id: u64,
    anchor: Point<Local>,
}
struct State {
    edit: DocumentSession<GraphDocument>,
    view: Rc<SceneView<CanvasNode>>,
    bounds: Rc<openapp_widget::GeometryBounds>,
    index: ReadSignal<Arc<Index>>,
    selection: Signal<Option<u64>>,
    /// `selection` as a typed object, minted once for every handle.
    selected_object: Signal<Option<GraphObject>>,
    drag: RefCell<Option<Drag>>,
    pending: Signal<Option<(u64, u64)>>,
    pointer: Signal<Option<(f32, f32)>>,
    last_id: Cell<u64>,
}
impl State {
    /// Select the raw document-wide `id` and publish it as a typed object.
    fn set_selection(&self, id: Option<u64>) {
        self.selection.set_if_changed(id);
        let d = self.edit.document();
        let object = id.and_then(|id| {
            None.or_else(|| {
                d.nodes
                    .iter()
                    .any(|o| o.id.get() == id)
                    .then(|| GraphObject::Node(GraphNodeId::new(id)))
            })
            .or_else(|| {
                d.ports
                    .iter()
                    .any(|o| o.id.get() == id)
                    .then(|| GraphObject::Port(GraphPortId::new(id)))
            })
            .or_else(|| {
                d.edges
                    .iter()
                    .any(|o| o.id.get() == id)
                    .then(|| GraphObject::Edge(GraphEdgeId::new(id)))
            })
        });
        self.selected_object.set_if_changed(object);
    }
    fn node<'a>(&self, d: &'a GraphDocument, id: u64) -> Option<&'a GraphNode> {
        match self.index.get().objects.get(&id) {
            Some(Object::Node(i)) => d.nodes.get(*i),
            _ => None,
        }
    }
    fn port<'a>(&self, d: &'a GraphDocument, id: u64) -> Option<&'a GraphPort> {
        match self.index.get().objects.get(&id) {
            Some(Object::Port(i)) => d.ports.get(*i),
            _ => None,
        }
    }
    fn edge<'a>(&self, d: &'a GraphDocument, id: u64) -> Option<&'a GraphEdge> {
        match self.index.get().objects.get(&id) {
            Some(Object::Edge(i)) => d.edges.get(*i),
            _ => None,
        }
    }
    fn node_bounds(&self, n: &GraphNode, d: &GraphDocument) -> Rect<Local> {
        let i = self.index.get();
        let rows = i
            .ports
            .get(&n.id.get())
            .into_iter()
            .flatten()
            .map(|idx| i.slot[&d.ports[*idx].id.get()] + 1)
            .max()
            .unwrap_or(1);
        Rect::new(n.x, n.y, width(), header() + rows as f32 * port_row() + 12.)
    }
    fn endpoint(&self, p: &GraphPort, d: &GraphDocument) -> Point<Local> {
        let n = self.node(d, p.node.get()).unwrap();
        let row = self.index.get().slot.get(&p.id.get()).copied().unwrap_or(0);
        Point::new(
            n.x + if p.direction == PortDirection::Output {
                width()
            } else {
                0.
            },
            n.y + header() + row as f32 * port_row() + port_row() / 2.,
        )
    }
    fn route(&self, e: &GraphEdge, d: &GraphDocument) -> Option<[Point<Local>; 4]> {
        let a = self.endpoint(self.port(d, e.from.get())?, d);
        let b = self.endpoint(self.port(d, e.to.get())?, d);
        let x = (a.x + b.x) / 2.;
        Some([a, Point::new(x, a.y), Point::new(x, b.y), b])
    }
    fn command(&self, c: GraphEdit) -> Result<bool, PropertyError> {
        let r = if self.drag.borrow().is_some() {
            Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("graph-error-finish-node-edit-first"),
            ))
        } else {
            self.edit.edit(|d| c.apply_after(d, self.last_id.get()))
        };
        if let Ok(true) = r {
            if let Ok(d) = self.edit.source() {
                self.last_id.set(self.last_id.get().max(model::max_id(&d)));
            }
        }
        if let Err(e) = &r {
            self.edit.property.report_error(e.clone());
        }
        r
    }
    fn cancel(&self) {
        self.drag.borrow_mut().take();
        self.pending.set_if_changed(None);
        self.pointer.set_if_changed(None);
        self.edit.cancel();
    }
    fn begin_move(&self, id: u64, anchor: Point<Local>) -> Result<(), PropertyError> {
        if self.drag.borrow().is_some() {
            return Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("graph-error-node-edit-active"),
            ));
        }
        if self.pending.peek().is_some() {
            return Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("graph-error-finish-connection-first"),
            ));
        }
        let base = self.edit.begin()?;
        let n = base
            .nodes
            .iter()
            .find(|n| n.id.get() == id)
            .ok_or_else(|| {
                model::error(
                    PropertyErrorKind::Missing,
                    crate::bundled_i18n::tr!("graph-error-node-removed"),
                )
            })?;
        if n.locked {
            return Err(model::error(
                PropertyErrorKind::Locked,
                crate::bundled_i18n::tr!("graph-error-node-locked"),
            ));
        }
        *self.drag.borrow_mut() = Some(Drag { base, id, anchor });
        Ok(())
    }
    fn update(&self, pos: Point<Local>) {
        if self.pending.peek().is_some() {
            self.pointer.set_if_changed(Some((pos.x, pos.y)));
            return;
        }
        let drag = self.drag.borrow();
        if let Some(d) = drag.as_ref() {
            let n = d.base.nodes.iter().find(|n| n.id.get() == d.id).unwrap();
            let result = self.edit.preview(&d.base, |next| {
                GraphEdit::MoveNode {
                    id: GraphNodeId::new(d.id),
                    x: n.x + pos.x - d.anchor.x,
                    y: n.y + pos.y - d.anchor.y,
                }
                .apply(next)
            });
            if let Err(e) = result {
                self.edit.property.report_error(e);
            }
        }
    }
    fn finish_move(&self) -> Result<bool, PropertyError> {
        if self.drag.borrow_mut().take().is_none() {
            return Ok(false);
        }
        if self.edit.property.error_signal().peek().is_some() {
            self.edit.property.rollback_after_failure();
            return Err(model::error(
                PropertyErrorKind::Rejected,
                crate::bundled_i18n::tr!("editor-error-gesture-rejected"),
            ));
        }
        self.edit.commit()
    }
    fn start_connection(&self, from: u64) -> Result<(), PropertyError> {
        if self.drag.borrow().is_some() {
            return Err(model::error(
                PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("graph-error-finish-node-edit"),
            ));
        }
        let base = self.edit.begin()?;
        let p = base
            .ports
            .iter()
            .find(|p| p.id.get() == from)
            .ok_or_else(|| {
                model::error(
                    PropertyErrorKind::Missing,
                    crate::bundled_i18n::tr!("graph-error-output-port-removed"),
                )
            })?;
        if p.direction != PortDirection::Output {
            return Err(model::error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("graph-error-start-from-output"),
            ));
        }
        if base
            .nodes
            .iter()
            .any(|n| n.id.get() == p.node.get() && n.locked)
        {
            return Err(model::error(
                PropertyErrorKind::Locked,
                crate::bundled_i18n::tr!("graph-error-node-locked"),
            ));
        }
        self.pending.set_if_changed(Some((from, base.revision)));
        self.pointer.set_if_changed(None);
        Ok(())
    }
    fn connect(&self, from: u64, to: u64) -> Result<bool, PropertyError> {
        let d = self.edit.source()?;
        if self
            .pending
            .peek()
            .is_some_and(|(_, rev)| rev != d.revision)
        {
            self.pending.set_if_changed(None);
            return Err(model::error(
                PropertyErrorKind::Stale,
                crate::bundled_i18n::tr!("graph-error-connection-changed"),
            ));
        }
        let r = self.command(GraphEdit::Connect(GraphEdge {
            id: GraphEdgeId::new(model::next_id_after(&d, self.last_id.get())?),
            from: GraphPortId::new(from),
            to: GraphPortId::new(to),
        }));
        self.pending.set_if_changed(None);
        self.pointer.set_if_changed(None);
        r
    }
    fn activate_port(&self, id: u64) -> Result<(), PropertyError> {
        let d = self.edit.document();
        let p = self.port(&d, id).ok_or_else(|| {
            model::error(
                PropertyErrorKind::Missing,
                crate::bundled_i18n::tr!("graph-error-port-removed"),
            )
        })?;
        if p.direction == PortDirection::Output {
            self.start_connection(id)
        } else if let Some((from, _)) = self.pending.peek() {
            self.connect(from, id).map(|_| ())
        } else {
            Err(model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-choose-output-port"),
            ))
        }
    }
    fn remove_selected(&self) -> Result<bool, PropertyError> {
        let id = self.selection.peek().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("editor-error-select-object"),
            )
        })?;
        let kind = self.index.get().objects.get(&id).copied().ok_or_else(|| {
            model::error(
                PropertyErrorKind::Missing,
                crate::bundled_i18n::tr!("editor-error-object-removed"),
            )
        })?;
        self.command(match kind {
            Object::Node(_) => GraphEdit::RemoveNode(GraphNodeId::new(id)),
            Object::Port(_) => GraphEdit::RemovePort(GraphPortId::new(id)),
            Object::Edge(_) => GraphEdit::Disconnect(GraphEdgeId::new(id)),
        })
    }
    fn nudge(&self, dx: f32, dy: f32) -> Result<bool, PropertyError> {
        let id = self.selection.peek().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-select-node"),
            )
        })?;
        let d = self.edit.document();
        let n = self.node(&d, id).ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-select-node"),
            )
        })?;
        self.command(GraphEdit::MoveNode {
            id: GraphNodeId::new(id),
            x: n.x + dx,
            y: n.y + dy,
        })
    }
    fn copy(&self) -> Result<(), PropertyError> {
        let id = self.selection.peek().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-select-node"),
            )
        })?;
        let s =
            GraphFragment::from_nodes(&self.edit.source()?, &[GraphNodeId::new(id)])?.to_json()?;
        openapp_platform::Clipboard::set_text(&s)
            .map_err(|e| PropertyError::new(PropertyErrorKind::Platform, e.to_string()))
    }
    fn paste(&self) -> Result<bool, PropertyError> {
        let s = openapp_platform::Clipboard::get_text().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-clipboard-empty"),
            )
        })?;
        self.command(GraphEdit::Paste {
            fragment: GraphFragment::from_json(&s)?,
            dx: 24.,
            dy: 24.,
        })
    }
    fn report<T>(&self, r: Result<T, PropertyError>) {
        if let Err(e) = r {
            self.edit.property.report_error(e);
        }
    }
}
struct CanvasNode {
    state: Weak<State>,
    id: u64,
    sizing: openapp_widget::LayoutStyle,
}
impl openapp_widget::Sizable for CanvasNode {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Renderable for CanvasNode {
    fn paint(&self, _: &mut openapp_widget::PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for CanvasNode {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn cancel_pointer_gesture(&self) {
        if let Some(s) = self.state.upgrade() {
            s.cancel();
        }
    }
}
fn route_path(points: &[Point<Local>]) -> openapp_paint::Path<Local> {
    let mut p = PathBuilder::new().move_to(points[0]);
    for pt in &points[1..] {
        p = p.line_to(*pt);
    }
    p.build()
}
impl SceneNode for CanvasNode {
    fn scene_semantics(&self) -> Option<SceneNodeSemantics> {
        let s = self.state.upgrade()?;
        let d = s.edit.document();
        let (name, description, connections) = if let Some(n) = s.node(&d, self.id) {
            (
                n.label.clone(),
                format!(
                    "{}; x {}; y {}; {}",
                    crate::bundled_i18n::tr!("graph-node").into_owned(),
                    n.x,
                    n.y,
                    if n.locked {
                        crate::bundled_i18n::tr!("editor-locked").into_owned()
                    } else {
                        String::new()
                    }
                ),
                s.index
                    .get()
                    .ports
                    .get(&n.id.get())
                    .into_iter()
                    .flatten()
                    .map(|i| SceneNodeId(d.ports[*i].id.get()))
                    .collect(),
            )
        } else if let Some(p) = s.port(&d, self.id) {
            (
                format!(
                    "{}; {}; {}",
                    p.label,
                    if p.direction == PortDirection::Input {
                        crate::bundled_i18n::tr!("graph-input")
                    } else {
                        crate::bundled_i18n::tr!("graph-output")
                    }
                    .into_owned(),
                    p.type_key
                ),
                crate::bundled_i18n::tr!("graph-port-help").into_owned(),
                s.index
                    .get()
                    .outgoing
                    .get(&p.id.get())
                    .cloned()
                    .unwrap_or_default(),
            )
        } else {
            let e = s.edge(&d, self.id)?;
            let a = s.port(&d, e.from.get())?;
            let b = s.port(&d, e.to.get())?;
            (
                format!(
                    "{}: {} → {}",
                    crate::bundled_i18n::tr!("graph-edge").into_owned(),
                    a.label,
                    b.label
                ),
                format!("{} → {}", e.from.get(), e.to.get()),
                vec![SceneNodeId(e.from.get()), SceneNodeId(e.to.get())],
            )
        };
        Some(
            SceneNodeSemantics::new(SceneNodeId(self.id), name)
                .description(description)
                .connections(connections)
                .selected(s.selection.get() == Some(self.id)),
        )
    }
    fn activate_scene(&self, _: &mut EventCtx<'_>) {
        if let Some(s) = self.state.upgrade() {
            s.set_selection(Some(self.id));
            if s.port(&s.edit.document(), self.id).is_some() {
                s.report(s.activate_port(self.id));
            }
        }
    }
    fn scene_bounds(&self) -> Rect<Local> {
        let Some(s) = self.state.upgrade() else {
            return Rect::new(0., 0., 0., 0.);
        };
        let d = s.edit.document();
        if let Some(n) = s.node(&d, self.id) {
            return s.node_bounds(n, &d);
        }
        if let Some(p) = s.port(&d, self.id) {
            let at = s.endpoint(p, &d);
            return {
                let half = (10. * crate::typography::content_scale().max(1.))
                    .max(10. / s.view.viewport_peek().zoom().get());
                Rect::new(at.x - half, at.y - half, 2. * half, 2. * half)
            };
        }
        if let Some(points) = s.edge(&d, self.id).and_then(|e| s.route(e, &d)) {
            let a = points[0];
            let b = points[3];
            let pad = 8. / s.view.viewport_peek().zoom().get();
            return Rect::new(
                a.x.min(b.x) - pad,
                a.y.min(b.y) - pad,
                (a.x - b.x).abs() + 2. * pad,
                (a.y - b.y).abs() + 2. * pad,
            );
        }
        Rect::new(0., 0., 0., 0.)
    }
    /// The nodes, and the ports as they are drawn: an edge runs between two of
    /// them. What a press may miss them by is on the screen, not in the scene.
    fn scene_fit_bounds(&self) -> Option<Rect<Local>> {
        let s = self.state.upgrade()?;
        let d = s.edit.document();
        if let Some(n) = s.node(&d, self.id) {
            return Some(s.node_bounds(n, &d));
        }
        let at = s.endpoint(s.port(&d, self.id)?, &d);
        let half = 10. * crate::typography::content_scale().max(1.);
        Some(Rect::new(at.x - half, at.y - half, 2. * half, 2. * half))
    }
    fn scene_hit_test(&self, p: Point<Local>) -> bool {
        let Some(s) = self.state.upgrade() else {
            return false;
        };
        let d = s.edit.document();
        if let Some(route) = s.edge(&d, self.id).and_then(|e| s.route(e, &d)) {
            let pad = 7. / s.view.viewport_peek().zoom().get();
            return route.windows(2).any(|pair| {
                let a = pair[0];
                let b = pair[1];
                let dx = b.x - a.x;
                let dy = b.y - a.y;
                let den = dx * dx + dy * dy;
                let t = if den == 0. {
                    0.
                } else {
                    ((p.x - a.x) * dx + (p.y - a.y) * dy) / den
                }
                .clamp(0., 1.);
                (p.x - a.x - t * dx).hypot(p.y - a.y - t * dy) <= pad
            });
        }
        let b = self.scene_bounds();
        p.x >= b.origin.x
            && p.y >= b.origin.y
            && p.x <= b.origin.x + b.size.width
            && p.y <= b.origin.y + b.size.height
    }
    fn z_index(&self) -> i32 {
        self.state
            .upgrade()
            .and_then(|s| s.index.get().objects.get(&self.id).copied())
            .map_or(0, |o| match o {
                Object::Node(_) => 10,
                Object::Port(_) => 20,
                Object::Edge(_) => 0,
            })
    }
    fn paint_scene(&self, c: &mut openapp_widget::LocalPaintCtx<'_, '_>, b: Rect<Local>) {
        let Some(s) = self.state.upgrade() else {
            return;
        };
        let d = s.edit.document();
        let theme = c.app_theme();
        let selected = s.selection.get() == Some(self.id);
        let primary = theme.primary;
        let ink = if selected {
            theme.on_selection
        } else {
            theme.on_background
        };
        let fill = if selected {
            theme.selection
        } else {
            theme.surface
        };
        let line = Paint::Solid(primary);
        let zoom = s.view.viewport_peek().zoom().get();
        if let Some(n) = s.node(&d, self.id) {
            c.painter.fill_rect(b, &Paint::Solid(fill));
            c.painter.stroke_path(
                &route_path(&[
                    b.origin,
                    Point::new(b.origin.x + b.size.width, b.origin.y),
                    Point::new(b.origin.x + b.size.width, b.origin.y + b.size.height),
                    Point::new(b.origin.x, b.origin.y + b.size.height),
                    b.origin,
                ]),
                &line,
                &Stroke::default().with_width(if selected { 3. } else { 1. } / zoom),
            );
            crate::canvas_editor::label(
                c,
                &if n.locked {
                    crate::bundled_i18n::tr!("graph-node-locked-label", label = n.label.clone())
                        .into_owned()
                } else {
                    n.label.clone()
                },
                n.x + 12.,
                n.y + 10.,
                ink,
                (1., 1.),
                Some(b),
            );
            for idx in s.index.get().ports.get(&n.id.get()).into_iter().flatten() {
                let p = &d.ports[*idx];
                let at = s.endpoint(p, &d);
                let (x, width) = if p.direction == PortDirection::Input {
                    (n.x + 12., width() / 2. - 14.)
                } else {
                    (n.x + width() / 2. + 4., width() / 2. - 16.)
                };
                let scale = crate::typography::content_scale().max(1.);
                let clip = Rect::new(x, at.y - 10. * scale, width, 20. * scale);
                crate::canvas_editor::label(
                    c,
                    &format!("{}: {}", p.label, p.type_key),
                    x,
                    at.y - 8. * scale,
                    ink,
                    (1., 1.),
                    Some(clip),
                );
            }
        } else if let Some(p) = s.port(&d, self.id) {
            let at = s.endpoint(p, &d);
            let rect = Rect::new(at.x - 5., at.y - 5., 10., 10.);
            c.painter.fill_rect(
                rect,
                &Paint::Solid(
                    if selected || s.pending.get().is_some_and(|(from, _)| from == p.id.get()) {
                        primary
                    } else {
                        fill
                    },
                ),
            );
            c.painter.stroke_path(
                &route_path(&[
                    rect.origin,
                    Point::new(at.x + 5., at.y - 5.),
                    Point::new(at.x + 5., at.y + 5.),
                    Point::new(at.x - 5., at.y + 5.),
                    rect.origin,
                ]),
                &line,
                &Stroke::default().with_width(2. / zoom),
            );
            if s.pending.get().is_some_and(|(from, _)| from == p.id.get()) {
                if let Some((x, y)) = s.pointer.get() {
                    c.painter.stroke_path(
                        &route_path(&[at, Point::new(x, y)]),
                        &line,
                        &Stroke::default().with_width(2. / zoom),
                    );
                }
            }
        } else if let Some(route) = s.edge(&d, self.id).and_then(|e| s.route(e, &d)) {
            c.painter.stroke_path(
                &route_path(&route),
                &line,
                &Stroke::default().with_width(if selected { 4. } else { 2. } / zoom),
            );
        }
    }
    fn handle_scene(&self, _: &mut EventCtx<'_>, event: &UiEvent<Local>) -> EventResult {
        let Some(s) = self.state.upgrade() else {
            return EventResult::Ignored;
        };
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                s.set_selection(Some(self.id));
                let d = s.edit.document();
                if s.node(&d, self.id).is_some() {
                    s.report(s.begin_move(self.id, *pos));
                } else if let Some(p) = s.port(&d, self.id) {
                    s.report(s.activate_port(p.id.get()));
                }
                return EventResult::Handled;
            }
            UiEvent::MouseMove { pos, .. } => {
                s.update(*pos);
                return EventResult::Handled;
            }
            UiEvent::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some((from, _)) = s.pending.peek() {
                    if let Some(target) = s.view.hit_test_scene_object(*pos) {
                        if target.0 != from {
                            s.report(s.connect(from, target.0));
                        } else {
                            s.pointer.set_if_changed(None);
                        }
                    } else {
                        s.pending.set_if_changed(None);
                        s.pointer.set_if_changed(None);
                    }
                } else {
                    s.update(*pos);
                    s.report(s.finish_move());
                }
                return EventResult::Handled;
            }
            _ => {}
        }
        EventResult::Ignored
    }
}
/// Semantic commands and observation. The host's Property callback owns history.
///
/// Create one up front with [`NodeGraphHandle::new`] and give it to a graph
/// with [`NodeGraph::with_handle`], or take one
/// from a built graph with [`NodeGraph::handle`].
///
/// - **Before** a graph given this handle mounts, it is inert: commands refuse
///   with [`PropertyErrorKind::Unavailable`],
///   `select` returns `false`, [`Self::view_handle`] is inert (its own before-mount contract), and the
///   signals read no selection and no error.
/// - **On a rebuild**, the new graph given the same handle attaches when it
///   mounts; signals and events taken before the first attach follow it.
/// - **After unmount**, the handle keeps the last graph; nothing it does
///   reaches the live tree.
///
/// The `*_signal()` accessors mint nothing per call: attached, they return the
/// graph's own signals; before the first attach, one cached signal per
/// accessor that follows the attach. A signal taken while attached belongs to
/// that graph: after a rebuild, take it again.
#[derive(Clone)]
pub struct NodeGraphHandle {
    slot: openapp_widget::__private::HandleSlot<State>,
    applied: Rc<crate::property_inspector::HandleEvent<GraphDocument>>,
    /// The canvas's view commands, attached to its SceneView with the widget.
    view: openapp_scene::SceneViewHandle,
}
impl Default for NodeGraphHandle {
    fn default() -> Self {
        Self::new()
    }
}
impl NodeGraphHandle {
    /// A handle with no graph yet: inert until a graph given it with
    /// [`NodeGraph::with_handle`] mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
            applied: crate::property_inspector::HandleEvent::new(),
            view: openapp_scene::SceneViewHandle::new(),
        }
    }
    fn attach(&self, state: &Rc<State>) {
        self.slot.attach(state.clone());
        openapp_scene::__private::attach_view_handle(&self.view, &state.view.view_handle());
        let source = state.clone();
        self.applied.follow(Rc::as_ptr(state) as usize, move || {
            source.edit.property.applied()
        });
    }
    fn state(&self) -> Result<Rc<State>, PropertyError> {
        self.slot
            .current()
            .ok_or_else(crate::property_inspector::unattached_handle_error)
    }
    /// Authoritative document, excluding previews.
    pub fn document(&self) -> Result<GraphDocument, PropertyError> {
        self.state()?.edit.source()
    }
    /// The selected node, port or edge.
    pub fn selection_signal(&self) -> ReadSignal<Option<GraphObject>> {
        self.slot
            .signal("selection", |s| s.selected_object.read_only(), || None)
    }
    /// Select an existing node, port or edge. `true` means it is now the
    /// selection; `false` means the document has no such object, or no graph
    /// is attached. The canvas's keyboard position moves to it and, once the
    /// graph is laid out, it is scrolled into view. Keyboard focus stays where
    /// it is (an inspector field keeps it).
    pub fn select(&self, object: GraphObject) -> bool {
        let Ok(state) = self.state() else {
            return false;
        };
        let id = object.raw();
        if !state.index.get().objects.contains_key(&id) {
            return false;
        }
        state.set_selection(Some(id));
        // Best effort: an object not laid out yet is revealed on focus entry.
        let _ = state.view.focus_node(SceneNodeId(id));
        true
    }
    /// Apply one validated command and publish at most once.
    pub fn edit(&self, command: GraphEdit) -> Result<bool, PropertyError> {
        self.state()?.command(command)
    }
    /// Begin a move transaction at the node's current position.
    pub fn begin_node_move(&self, id: GraphNodeId) -> Result<(), PropertyError> {
        let state = self.state()?;
        let id = id.get();
        let d = state.edit.document();
        let n = state.node(&d, id).ok_or_else(|| {
            model::error(
                PropertyErrorKind::Missing,
                crate::bundled_i18n::tr!("graph-error-node-removed"),
            )
        })?;
        state.begin_move(id, Point::new(n.x, n.y))
    }
    /// Preview a position against the gesture's original source snapshot.
    pub fn preview_node_position(&self, x: f32, y: f32) -> Result<(), PropertyError> {
        let state = self.state()?;
        let drag = state.drag.borrow();
        let d = drag.as_ref().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-no-active-move"),
            )
        })?;
        state.edit.preview(&d.base, |doc| {
            GraphEdit::MoveNode {
                id: GraphNodeId::new(d.id),
                x,
                y,
            }
            .apply(doc)
        })
    }
    /// Commit a move once. Rejected callbacks restore the authoritative source.
    pub fn commit(&self) -> Result<bool, PropertyError> {
        self.state()?.finish_move()
    }
    /// Cancel node previews and pending connections.
    pub fn cancel(&self) {
        if let Some(state) = self.slot.current() {
            state.view.cancel_pointer_gesture();
            state.cancel();
        }
    }
    /// Start a connection without a pointer drag.
    pub fn start_connection(&self, output: GraphPortId) -> Result<(), PropertyError> {
        self.state()?.start_connection(output.get())
    }
    /// Finish a connection using the same validation as drag release.
    pub fn finish_connection(&self, input: GraphPortId) -> Result<bool, PropertyError> {
        let state = self.state()?;
        let (from, _) = state.pending.peek().ok_or_else(|| {
            model::error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-choose-output"),
            )
        })?;
        state.connect(from, input.get())
    }
    /// Copy selected application node IDs to portable JSON.
    pub fn copy_nodes(&self, ids: &[GraphNodeId]) -> Result<String, PropertyError> {
        GraphFragment::from_nodes(&self.document()?, ids)?.to_json()
    }
    /// Paste JSON atomically, allocating fresh IDs and offsetting positions.
    pub fn paste_json(&self, json: &str, dx: f32, dy: f32) -> Result<bool, PropertyError> {
        self.edit(GraphEdit::Paste {
            fragment: GraphFragment::from_json(json)?,
            dx,
            dy,
        })
    }
    /// The graph canvas's view commands: pan, zoom, fit and the viewport
    /// signal, shared with every other SceneView. The same handle before
    /// mount (inert), while mounted and across a rebuild: it follows the graph.
    pub fn view_handle(&self) -> openapp_scene::SceneViewHandle {
        self.view.clone()
    }
    /// Existing Property validation/conflict channel; `None` while there is nothing to report.
    pub fn error_signal(&self) -> ReadSignal<Option<PropertyError>> {
        self.slot
            .signal("error", |s| s.edit.property.error_signal(), || None)
    }
    /// One event per effective document commit.
    pub fn applied(&self) -> openapp_signals::Event<GraphDocument> {
        match self.slot.current() {
            Some(state) => state.edit.property.applied(),
            None => self.applied.event(),
        }
    }
}
/// A bounded typed node-and-port canvas with precise native editing controls.
///
/// Built by [`node_graph`](fn@crate::node_graph); [`NodeGraph::handle`] gives programmatic commands and observation.
///
/// # Accessibility
///
/// The view is a group holding its toolbar, the graph canvas and the
/// inspector. An accessibility name or description declared on the view names
/// that group. The canvas inside keeps its own name from the catalog
/// ("Node graph"), and its nodes, ports and connections are its items; the
/// view has no builder that renames the canvas.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct NodeGraph {
    body: Column,
    state: Rc<State>,
    handle: Option<NodeGraphHandle>,
    _observe: EffectHandle,
}
impl NodeGraph {
    /// Construct in an ordinary widget build session from an application signal.
    pub fn new(
        source: impl Into<openapp_signals::SignalBinding<GraphDocument>>,
    ) -> Result<Self, PropertyError> {
        let source = source.into();

        Self::from_property(Property::bound(
            "graph-document",
            crate::bundled_i18n::live_tr!("graph-title"),
            source,
        ))
    }
    /// Use an existing Property callback for persistence, validation and host history.
    pub fn from_property(property: Property<GraphDocument>) -> Result<Self, PropertyError> {
        let edit = DocumentSession::new(property, validate_graph)?;
        let view = Rc::new(SceneView::new());
        let draft = edit.property.draft_cell();
        let index = openapp_signals::derived_with_eq(
            |a: &Arc<Index>, b| a == b,
            move || Arc::new(Index::new(&draft.get())),
        );
        let last_id = Cell::new(model::max_id(&edit.document()));
        let selection = Signal::new(None);
        let state = Rc::new(State {
            last_id,
            edit,
            view: view.clone(),
            bounds: Rc::new(Default::default()),
            selected_object: Signal::new(None),
            index,
            selection,
            drag: RefCell::new(None),
            pending: Signal::new(None),
            pointer: Signal::new(None),
        });
        let weak = Rc::downgrade(&state);
        let observe = openapp_signals::guarded_root_effect(move || {
            let Some(s) = weak.upgrade() else {
                return;
            };
            s.edit.property.sync_if_clean();
            let source = s.edit.source().ok();
            if let Some(d) = &source {
                s.last_id.set(s.last_id.get().max(model::max_id(d)));
            }
            let stale = s.drag.borrow().as_ref().is_some_and(|d| {
                source
                    .as_ref()
                    .is_none_or(|v| v.revision != d.base.revision)
            }) || s
                .pending
                .get()
                .is_some_and(|(_, rev)| source.as_ref().is_none_or(|v| v.revision != rev));
            if stale {
                s.view.cancel_pointer_gesture();
                s.drag.borrow_mut().take();
                s.pending.set_if_changed(None);
                s.pointer.set_if_changed(None);
                s.edit.property.report_error(model::error(
                    PropertyErrorKind::Stale,
                    crate::bundled_i18n::tr!("graph-error-graph-changed"),
                ));
                s.edit.property.rollback_after_failure();
            }
            let d = s.edit.document();
            let keys = if s.edit.validate_current() {
                d.nodes
                    .iter()
                    .map(|n| SceneNodeId(n.id.get()))
                    .chain(d.ports.iter().map(|p| SceneNodeId(p.id.get())))
                    .chain(d.edges.iter().map(|e| SceneNodeId(e.id.get())))
                    .collect::<Vec<_>>()
            } else {
                vec![]
            };
            if s.selection
                .peek()
                .is_some_and(|id| !s.index.get().objects.contains_key(&id))
            {
                s.set_selection(None);
            }
            let w = Rc::downgrade(&s);
            s.view.reconcile_nodes(&keys, move |id| CanvasNode {
                state: w.clone(),
                id: id.0,
                sizing: openapp_widget::LayoutStyle::default(),
            });
        });
        let active = Rc::downgrade(&state);
        let update = active.clone();
        let edge = EdgePan::new(
            view.clone(),
            state.bounds.clone(),
            move || {
                active.upgrade().is_some_and(|s| {
                    s.drag.borrow().is_some()
                        || s.pending.peek().is_some() && s.pointer.peek().is_some()
                })
            },
            move |p| {
                if let Some(s) = update.upgrade() {
                    s.update(p);
                }
            },
        );
        let weak = Rc::downgrade(&state);
        let cancel = weak.clone();
        let canvas = EditorCanvas {
            sizing: openapp_widget::LayoutStyle::default(),
            view,
            bounds: state.bounds.clone(),
            edge,
            label: crate::bundled_i18n::live_tr!("graph-title"),
            cancel: Rc::new(move || {
                if let Some(s) = cancel.upgrade() {
                    s.cancel();
                }
            }),
            key: Rc::new(move |_, e| {
                let Some(s) = weak.upgrade() else {
                    return EventResult::Ignored;
                };
                match e {
                    UiEvent::KeyDown {
                        key: Key::Escape, ..
                    } => {
                        s.view.cancel_pointer_gesture();
                        s.cancel();
                    }
                    UiEvent::KeyDown {
                        key: Key::Delete | Key::Backspace,
                        ..
                    } => s.report(s.remove_selected()),
                    UiEvent::KeyDown { key, modifiers, .. } if modifiers.alt => {
                        let delta = match key {
                            Key::ArrowLeft => (-1., 0.),
                            Key::ArrowRight => (1., 0.),
                            Key::ArrowUp => (0., -1.),
                            Key::ArrowDown => (0., 1.),
                            _ => return EventResult::Ignored,
                        };
                        s.report(s.nudge(delta.0, delta.1));
                    }
                    UiEvent::KeyDown { key, modifiers, .. } => {
                        match openapp_platform::EditCommand::from_key(
                            key,
                            *modifiers,
                            crate::editor::caret_edit::nav_platform(),
                        ) {
                            Some(openapp_platform::EditCommand::Copy) => s.report(s.copy()),
                            Some(openapp_platform::EditCommand::Paste) => s.report(s.paste()),
                            _ => return EventResult::Ignored,
                        }
                    }
                    _ => return EventResult::Ignored,
                }
                EventResult::Handled
            }),
        };
        let h = state.clone();
        let mut toolbar = crate::toolbar();
        for (key, action) in [
            ("editor-zoom-in", 0),
            ("editor-zoom-out", 1),
            ("editor-delete", 2),
            ("editor-copy", 3),
            ("editor-paste", 4),
            ("editor-cancel", 5),
        ] {
            let b = crate::button(live_message(key)).variant(crate::ButtonVariant::Toolbar);
            let h = h.clone();
            b.clicked().listen(move |_| match action {
                // About the middle of the canvas, so what the user looks at stays put.
                0 => h.view.zoom_at(h.view.view_handle().viewport_center(), 1.25),
                1 => h.view.zoom_at(h.view.view_handle().viewport_center(), 0.8),
                2 => h.report(h.remove_selected()),
                3 => h.report(h.copy()),
                4 => h.report(h.paste()),
                _ => {
                    h.view.cancel_pointer_gesture();
                    h.cancel();
                }
            });
            toolbar = toolbar.child(b);
        }
        let read = state.clone();
        let build = state.clone();
        let inspector = openapp_widget::for_each(
            move || read.selection.get().into_iter().collect::<Vec<_>>(),
            |id| *id,
            move |id| node_inspector(build.clone(), *id),
        );
        let read = state.clone();
        let build = state.clone();
        let connect = openapp_widget::for_each(
            move || vec![read.edit.document().ports.clone()],
            Clone::clone,
            move |ports| connection_form(build.clone(), ports.clone()),
        );
        let status = state.clone();
        let pending = crate::text(MaybeSignal::computed(move || {
            if let Some((id, _)) = status.pending.get() {
                format!(
                    "{}: {}",
                    crate::bundled_i18n::tr!("graph-connecting").into_owned(),
                    id
                )
            } else {
                crate::bundled_i18n::tr!("graph-connect-help").into_owned()
            }
        }));
        let body = crate::column()
            .fill()
            .gap(4.)
            .child(toolbar)
            .child(
                crate::row().fill().gap(8.).child(canvas).child(
                    crate::scroll_area(
                        crate::column()
                            .gap(12.)
                            .padding(8.)
                            .child(pending)
                            .child(connect)
                            .child(inspector),
                    )
                    .width(280.)
                    .height(openapp_widget::Dimension::Percent(1.)),
                ),
            )
            .child(crate::form_error_summary(state.edit.property.error_text()));
        Ok(Self {
            body,
            state,
            handle: None,
            _observe: observe,
        })
    }
    /// A [`NodeGraphHandle`] attached to this graph now. For a handle that
    /// must exist before the graph (or outlive a rebuild), use [`Self::with_handle`].
    pub fn handle(&self) -> NodeGraphHandle {
        let handle = NodeGraphHandle::new();
        handle.attach(&self.state);
        handle
    }
    /// Attach `handle` to this graph when it mounts (see [`NodeGraphHandle`]
    /// for the before/after-mount contract).
    pub fn with_handle(mut self, handle: &NodeGraphHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}
fn connection_form(state: Rc<State>, ports: Vec<GraphPort>) -> Column {
    let from = Signal::new(0u64);
    let to = Signal::new(0u64);
    let options = |direction| {
        ports
            .iter()
            .filter(|p| p.direction == direction)
            .map(|p| {
                (
                    p.id.get(),
                    MaybeSignal::value(format!("{} [{}]: {}", p.label, p.id.get(), p.type_key)),
                )
            })
            .collect::<Vec<_>>()
    };
    let a = crate::labeled(
        crate::bundled_i18n::live_tr!("graph-output"),
        crate::dropdown(from.clone())
            .options(options(PortDirection::Output))
            .placeholder(crate::bundled_i18n::live_tr!("graph-output")),
    );
    let b = crate::labeled(
        crate::bundled_i18n::live_tr!("graph-input"),
        crate::dropdown(to.clone())
            .options(options(PortDirection::Input))
            .placeholder(crate::bundled_i18n::live_tr!("graph-input")),
    );
    let connect = crate::button(crate::bundled_i18n::live_tr!("graph-connect"));
    connect
        .clicked()
        .listen(move |_| state.report(state.connect(from.peek(), to.peek())));
    crate::column().gap(4.).child(a).child(b).child(connect)
}
fn node_inspector(state: Rc<State>, id: u64) -> Column {
    if state.node(&state.edit.document(), id).is_none() {
        let s = state.clone();
        return crate::column().child(crate::text(MaybeSignal::computed(move || {
            s.view.focused_node().map_or_else(
                || crate::bundled_i18n::tr!("editor-no-selection").into_owned(),
                |_| {
                    let d = s.edit.document();
                    if let Some(p) = s.port(&d, id) {
                        format!(
                            "{}; {}; {}",
                            p.label,
                            p.type_key,
                            p.capacity.map_or_else(
                                || crate::bundled_i18n::tr!("graph-unlimited").into_owned(),
                                |n| n.to_string()
                            )
                        )
                    } else if let Some(e) = s.edge(&d, id) {
                        format!("{} → {}", e.from.get(), e.to.get())
                    } else {
                        crate::bundled_i18n::tr!("editor-no-selection").into_owned()
                    }
                },
            )
        })));
    }
    let mut inspector = PropertyInspector::new();
    let read = state.clone();
    let apply = state.clone();
    let version = state.clone();
    let name = Property::new(
        format!("{id}-name"),
        crate::bundled_i18n::live_tr!("editor-name"),
        String::new(),
        move || {
            read.node(&read.edit.document(), id)
                .map(|n| PropertyValueState::Value(n.label.clone()))
                .unwrap_or(PropertyValueState::Unavailable(
                    crate::bundled_i18n::tr!("editor-no-selection").into_owned(),
                ))
        },
        move |_, label| {
            apply
                .command(GraphEdit::RenameNode {
                    id: GraphNodeId::new(id),
                    label,
                })
                .map(|_| ())
        },
    )
    .versioned(move || version.edit.source().map_or(0, |d| d.revision));
    inspector = inspector
        .property_session(name, |p| p.text())
        .expect("the editor inspector's property ids are distinct by construction");
    for (axis, label) in [("x", "graph-position-x"), ("y", "graph-position-y")] {
        let read = state.clone();
        let apply = state.clone();
        let version = state.clone();
        let p = Property::new(
            format!("{id}-{axis}"),
            live_message(label),
            0f32,
            move || {
                read.node(&read.edit.document(), id)
                    .map(|n| PropertyValueState::Value(if axis == "x" { n.x } else { n.y }))
                    .unwrap_or(PropertyValueState::Unavailable(
                        crate::bundled_i18n::tr!("editor-no-selection").into_owned(),
                    ))
            },
            move |_, value| {
                let d = apply.edit.document();
                let n = apply.node(&d, id).ok_or_else(|| {
                    model::error(
                        PropertyErrorKind::Missing,
                        crate::bundled_i18n::tr!("graph-error-node-removed"),
                    )
                })?;
                apply
                    .command(GraphEdit::MoveNode {
                        id: GraphNodeId::new(id),
                        x: if axis == "x" { value } else { n.x },
                        y: if axis == "y" { value } else { n.y },
                    })
                    .map(|_| ())
            },
        )
        .versioned(move || version.edit.source().map_or(0, |d| d.revision));
        inspector = inspector
            .property_session(p, |p| p.number())
            .expect("the editor inspector's property ids are distinct by construction");
    }
    inspector.build()
}
impl openapp_widget::Renderable for NodeGraph {
    fn paint(
        &self,
        c: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(c, b)
    }
}
impl openapp_widget::Widget for NodeGraph {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        if let Some(handle) = &self.handle {
            handle.attach(&self.state);
        }
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn prepare_geometry(
        &self,
        c: &openapp_widget::GeometryCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.prepare_geometry(c, b)
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.body.ax_decl()
    }
    fn children(&self, o: &mut Vec<openapp_geo::WidgetId>) {
        openapp_widget::Widget::children(&self.body, o)
    }
    fn register_children(&mut self, a: &mut openapp_widget::WidgetArena) {
        self.body.register_children(a)
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.body.forget_child(id)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        c: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.body.layout_style_resolved(c)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.body.taffy_style_contribution()
    }
}
impl openapp_widget::Sizable for NodeGraph {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing(&self.body)
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing_mut(&mut self.body)
    }
}
impl openapp_style::Styleable for NodeGraph {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots(&self.body)
    }
    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots_mut(&mut self.body)
    }
    fn supports(&self, t: openapp_style::StyleTarget) -> bool {
        openapp_style::Styleable::supports(&self.body, t)
    }
}
impl openapp_widget::Accessible for NodeGraph {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        openapp_widget::Accessible::ax_decl_mut(&mut self.body)
    }
}

/// Construct a typed node graph from an application-owned document signal.
///
/// The same widget as [`NodeGraph::new`]; an invalid initial document is refused with a [`PropertyError`].
pub fn node_graph(
    source: impl Into<openapp_signals::SignalBinding<GraphDocument>>,
) -> Result<NodeGraph, PropertyError> {
    let source = source.into();

    NodeGraph::new(source)
}
