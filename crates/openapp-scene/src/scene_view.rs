//! [`SceneView<N>`] — host widget for a [`crate::SceneNode`] graph.
//!
//! Owns:
//!
//! 1. A `Vec<N>` of scene nodes (one monomorphized node type).
//! 2. A `viewport: Signal<Viewport>` exposing the current pan + zoom +
//!    rotation as a reactive read-side (mini-map / overlay consumers
//!    subscribe via [`SceneView::viewport_signal`]).
//! 3. A `viewport_cell: Cell<Viewport>` mirroring the viewport for the
//!    SceneView's own `&self` paint / event bodies (signal-runtime
//!    invariant: writes happen via [`SceneView::pan_by`] /
//!    [`SceneView::zoom_at`] / [`SceneView::set_viewport`] from the
//!    interactive layer; the mirror dodges a graph borrow inside
//!    paint).
//! 4. A `z_sort_cache: RefCell<Vec<(i32, usize)>>` — the SAME stable-sorted
//!    index permutation used by BOTH paint (bottom-up: `iter()`) AND
//!    hit-test (top-down: `iter().rev()`) — the paint-AND-hit-
//!    test consistency contract.
//!
//! Canvas-only views remain arena leaves. `with_widget_nodes` opts semantic
//! objects into real keyed widget subtrees. The inline node buffer remains the
//! single scene model; ItemRows owns only the native controls. Declarative
//! Mapping supplies the viewport and node transforms to the ordinary runtime's
//! paint, input, accessibility and caret paths.

#[path = "scene_content.rs"]
mod content;
#[path = "scene_controls.rs"]
mod controls;
#[path = "scene_navigation.rs"]
mod navigation;
use controls::SceneController;
pub use controls::{ScenePixelUnit, SceneViewHandle, SceneViewMode};

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Point, Rect};
#[cfg(test)]
use openapp_geo::Size;
use openapp_geo::{Affine, WidgetId};
use openapp_platform::{EventResult, MouseButton, UiEvent};
use openapp_signals::ReadSignal;
use openapp_signals::Signal;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetArena};

use crate::scene_node::SceneNode;
use crate::viewport::{ScrollAction, Viewport, ViewportGestures, ZoomCurve};

/// Half-pixel cull tolerance applied to a node's screen-space AABB before the
/// viewport-intersection test in [`Renderable::paint`]. Gives a degenerate
/// (zero-width or zero-height) axis a tiny positive extent so an ON-viewport
/// thin axis / connector / divider node is not false-culled by
/// [`openapp_geo::Rect::intersects`] (which rejects any zero-extent rect),
/// while remaining far too small to keep a genuinely off-viewport node.
const CULL_EPS: f32 = 0.5;

/// Host widget that paints + hit-tests a [`SceneNode`] graph under a
/// viewport transform (pan + zoom).
///
/// `SceneView<N>` is monomorphized over a single node type `N`. Mixed-
/// type consumers wrap their nodes in a sum-type enum
/// (`MyNode = BoxNode | ConnectorNode | ...`) and implement `SceneNode`
/// for the enum, writing the enum dispatch by hand. The monomorphized
/// loop avoids virtual dispatch for canvas painting and hit testing. Semantic
/// payload construction and retained native controls add work per object;
/// large-graph performance depends on the node implementation.
///
/// # Canvas and widget content
///
/// By default the view is an arena leaf and owns canvas painting and input.
/// [`Self::with_widget_nodes`] adds normal widget content keyed by semantic ID.
/// Controls stay mounted offscreen, preserving focus and editing state; removing
/// their object retires them through the normal runtime lifecycle. Content paints
/// above canvas decorations. Use a clipping container inside the template when
/// controls must not overflow their node. The viewport clips all native content.
///
/// # Public API
///
/// - [`SceneView::new`] / [`SceneView::with_nodes`] — constructors.
/// - [`SceneView::push`] / [`SceneView::set_nodes`] — node-set edits,
///   valid in every lifecycle state.
/// - [`SceneView::pan_by`] / [`SceneView::zoom_at`] /
///   [`SceneView::set_viewport`] — viewport mutation.
/// - [`SceneView::viewport_signal`] — reactive read-side.
/// - [`SceneView::hit_test_window_point`] — top-down z-ordered hit-test.
///   Returns the index into the node list of the topmost node whose
///   `scene_hit_test` accepts the inverse-transformed point, or `None`.
///
/// # Keyboard and accessibility
///
/// The view is one Tab stop. With the focus on it, the keys are the same on
/// every platform: the arrow keys pan (a larger step with Shift), `+` / `=`
/// and `-` zoom about the view centre inside [`ViewportGestures::zoom_bounds`],
/// `0` shows the content at actual size in logical pixels (zoom 1, centred,
/// rotation kept) and Shift+`0` at actual size in device pixels. When the scene
/// publishes navigable objects ([`crate::SceneNode::scene_semantics`]), the
/// plain arrow keys, Home, End, Enter and Space act on the objects instead and
/// Shift+arrow pans.
///
/// [`Self::viewing_keys`] adds keys to that set and never changes what one of
/// them does: Home fits the content, and with the platform accelerator (Cmd
/// on macOS, Ctrl elsewhere) `0` fits the content, `1` shows actual size (with
/// Alt, in device pixels), `+` / `=` and `-` zoom, `[` and `]` rotate a quarter
/// turn and Backspace resets the rotation. An opted-in view is a viewer: its
/// keys come before object navigation, so the plain arrows pan and Home fits
/// even when the scene publishes objects (End, Enter and Space still act on
/// them). A view without such
/// objects announces itself as a named canvas whose value is the zoom
/// percentage; the shared accessibility builder ([`openapp_widget::Accessible`])
/// names it, gives it a role or hides it.
#[must_use = "a scene view shows nothing until it is placed in the widget tree"]
pub struct SceneView<N: SceneNode> {
    /// The inline scene-node buffer — the sole, permanent node store
    /// (the canvas contract: scene nodes never enter the arena, so this
    /// buffer survives arena registration and stays editable through
    /// [`SceneView::push`] / [`SceneView::set_nodes`] for the widget's
    /// whole life).
    nodes: Rc<RefCell<Vec<Rc<N>>>>,
    content: Option<content::WidgetNodes>,
    active_node: Rc<Cell<Option<crate::SceneNodeId>>>,
    control: Rc<SceneController>,
    /// The up-front handle this view attaches to when it mounts.
    handle: Option<SceneViewHandle>,
    _fit_observe: openapp_signals::EffectHandle,
    sizing: openapp_widget::LayoutStyle,
    // Retains node identity until its button is released or input is cancelled.
    // Removed nodes are cancelled on the next pointer dispatch (which supplies EventCtx).
    pointer_capture: RefCell<Option<(Rc<N>, MouseButton)>>,
    /// Stable-sorted index permutation of `nodes`, keyed by
    /// `z_index()`. Resorted per frame in [`Renderable::paint`]; one
    /// cache, and paint and hit-test walk the SAME permutation in
    /// reversed directions.
    z_sort_cache: RefCell<Vec<(i32, usize)>>,
    /// The mounted node this view paints under (`None` before mount): a node
    /// mutation made while THAT node's paint body runs is shown by the frame
    /// being painted and owes no further one.
    mounted_id: Cell<Option<WidgetId>>,
    /// The accessibility declaration the shared builder writes.
    ax: openapp_widget::AxDecl,
}

impl<N: SceneNode> SceneView<N> {
    /// Construct an empty `SceneView<N>` with the identity viewport
    /// transform. Add nodes via [`SceneView::push`] before inserting
    /// into a [`WidgetArena`].
    pub fn new() -> Self {
        let nodes: Rc<RefCell<Vec<Rc<N>>>> = Rc::new(RefCell::new(Vec::new()));
        let weak_nodes = Rc::downgrade(&nodes);
        let control = Rc::new(SceneController::new(move || {
            let nodes = weak_nodes.upgrade()?;
            Rect::union_all(
                nodes
                    .borrow()
                    .iter()
                    .filter_map(|n| {
                        content::mapped_bounds(n.scene_fit_bounds()?, n.scene_transform())
                    })
                    .filter(|b| b.size.width > 0. && b.size.height > 0.),
            )
        }));
        let weak = Rc::downgrade(&control);
        let observe = openapp_signals::guarded_root_effect(move || {
            if let Some(c) = weak.upgrade() {
                c.follow_content();
            }
        });
        Self {
            nodes,
            content: None,
            active_node: Rc::new(Cell::new(None)),
            control,
            handle: None,
            _fit_observe: observe,
            sizing: Default::default(),
            pointer_capture: RefCell::new(None),
            z_sort_cache: RefCell::new(Vec::new()),
            mounted_id: Cell::new(None),
            ax: openapp_widget::AxDecl::default(),
        }
    }

    /// Retain commands before moving this scene into the widget tree: a
    /// handle attached to this view now. For a handle that must exist before
    /// the view (or outlive a rebuild), use [`Self::with_handle`].
    pub fn view_handle(&self) -> SceneViewHandle {
        SceneViewHandle::attached(self.control.clone())
    }

    /// Attach `handle` to this view when it mounts. The handle exists before
    /// the view and survives it: a rebuilt view given the same handle takes
    /// over (see [`SceneViewHandle`] for the before/after-mount contract).
    pub fn with_handle(mut self, handle: &SceneViewHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }

    /// Opt into the viewing keys on the focused canvas: fit, actual size and
    /// rotation chords on top of the canvas keys, whose meaning they never
    /// change (see the type's "Keyboard and accessibility" section). Native
    /// descendants retain their own editing keys. Enabled by the single-widget
    /// adapter.
    pub fn viewing_keys(self, enabled: bool) -> Self {
        self.control.viewing_keys.set(enabled);
        self
    }

    /// Mount ordinary widgets inside semantic nodes, keyed by stable scene ID.
    /// The factory runs once per added ID; bind it to persistent model signals.
    /// Pan/zoom and geometry edits retain focus, selection, composition and undo.
    /// Content paints above the canvas decorations and remains mounted offscreen.
    /// A pointer press inside the content activates its semantic object without
    /// requesting host focus; the native control keeps its own focus behavior.
    pub fn with_widget_nodes<W: Widget>(
        mut self,
        factory: impl Fn(crate::SceneNodeId) -> W + 'static,
    ) -> Self {
        let nodes = self.nodes.clone();
        let active = self.active_node.clone();
        let repaint = self.control.repaint.clone();
        self.content = Some(content::WidgetNodes::new(move |id| {
            content::NodeContent::new(
                nodes.clone(),
                id,
                factory(id),
                active.clone(),
                repaint.clone(),
            )
        }));
        self
    }

    /// Set the gesture → viewport-action map (builder). Chains after
    /// [`SceneView::new`] / [`SceneView::with_nodes`] to choose what scroll /
    /// pinch / rotation do; see [`ViewportGestures`]. Defaults: plain scroll
    /// pans, accelerator-scroll zooms, pinch zooms, rotation off. The current
    /// viewport is clamped into the new zoom band.
    pub fn gestures(self, gestures: ViewportGestures) -> Self {
        self.control.gestures.set(gestures);
        self.control.publish(
            self.control
                .clamped_to_band(self.control.viewport_cell.get()),
        );
        self.control.refresh_auto();
        self
    }

    /// Construct a `SceneView<N>` pre-populated with `nodes`.
    pub fn with_nodes(nodes: Vec<N>) -> Self {
        let view = Self::new();
        view.set_nodes(nodes);
        view
    }

    /// Append a scene node to the live node set. Valid in every
    /// lifecycle state — before or after the SceneView is inserted into
    /// a [`WidgetArena`] (the canvas contract: the inline buffer is the
    /// sole node store and is never drained). Invalidates the z-sort
    /// permutation cache (next paint / hit-test refreshes it).
    pub fn push(&self, node: N) {
        self.mutate_nodes(|nodes| nodes.push(Rc::new(node)));
    }

    /// Replace the inline scene-node buffer with `nodes`. Invalidates
    /// the z-sort permutation cache (next paint / hit-test refreshes
    /// via `refresh_z_sort`).
    ///
    /// Requests paint after mounting, except from inside the mounted node's
    /// own paint body: a wrapper that projects its model there and then
    /// forwards to [`SceneView::paint`] shows the new nodes in that very frame
    /// and owes no further one (a projection that is NOT followed by this
    /// view's paint in the same body is first shown by the next frame something
    /// else requests). [`Self::paint_nodes`] is the same projection with node
    /// identity retained across frames.
    pub fn set_nodes(&self, nodes: Vec<N>) {
        self.mutate_nodes(|current| *current = nodes.into_iter().map(Rc::new).collect());
    }

    /// Replace the canvas list with semantic keys, retaining surviving Rcs and
    /// pointer gestures. Unkeyed decorative nodes are removed. The existing node
    /// store remains authoritative.
    pub fn reconcile_nodes(
        &self,
        keys: &[crate::SceneNodeId],
        mut factory: impl FnMut(crate::SceneNodeId) -> N,
    ) {
        let current: Vec<_> = self
            .nodes
            .borrow()
            .iter()
            .filter_map(|n| n.scene_semantics().map(|s| s.id))
            .collect();
        if current == keys && current.len() == self.nodes.borrow().len() {
            return;
        }
        self.mutate_nodes(|nodes| {
            let mut old: std::collections::HashMap<_, _> = nodes
                .iter()
                .filter_map(|n| n.scene_semantics().map(|s| (s.id, n.clone())))
                .collect();
            *nodes = keys
                .iter()
                .map(|id| old.remove(id).unwrap_or_else(|| Rc::new(factory(*id))))
                .collect();
        });
    }

    fn mutate_nodes(&self, edit: impl FnOnce(&mut Vec<Rc<N>>)) {
        assert!(
            self.content.is_none() || !self.inside_own_paint(),
            "widget node topology must change outside paint"
        );
        let mut next = self.nodes.borrow().clone();
        edit(&mut next);
        Self::validate_semantic_ids(&next);
        *self.nodes.borrow_mut() = next;
        if !self.inside_own_paint() {
            self.control.follow_content();
        } else if self.control.mode.peek() != SceneViewMode::Manual {
            if let Some(r) = self.control.repaint.borrow().as_ref() {
                r.layout();
            }
        }
        self.reconcile_active_node();
        self.z_sort_cache.borrow_mut().clear();
        // Inside the owning node's paint body the frame being painted shows
        // these nodes; owing another frame here repainted for ever (RC review
        // 2026-10-29: the documented projecting-wrapper pattern never idled).
        if self.content.is_some() {
            if let Some(handle) = self.control.repaint.borrow().as_ref() {
                handle.layout();
            }
        }
        if !self.inside_own_paint() {
            self.request_self_repaint();
        }
    }

    /// Whether the mounted node's own paint body is running (the paint walk's
    /// widget-tracking top names it).
    fn inside_own_paint(&self) -> bool {
        self.mounted_id.get().is_some_and(|id| {
            openapp_signals::SignalRuntime::current_widget_tracking()
                == Some((id, openapp_signals::FieldTag::PaintOnly))
        })
    }

    /// Project model nodes and paint them in the current frame. Unlike
    /// [`Self::set_nodes`], this paint-time projection requests no later frame.
    /// Reactive wrappers read their model here and forward the same paint ctx.
    /// Retain and reuse each node's `Rc` across frames to preserve gesture identity.
    /// Removing or replacing a captured node cancels its gesture.
    ///
    /// # Panics
    /// On a widget-mounted view: this door is for canvas use, and widget
    /// content changes through [`Self::set_nodes`] outside paint.
    pub fn paint_nodes(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: Rect<openapp_geo::space::Committed>,
        nodes: Vec<Rc<N>>,
    ) {
        assert!(
            self.content.is_none(),
            "paint_nodes is canvas-only; use set_nodes outside paint for widget content"
        );
        Self::validate_semantic_ids(&nodes);
        *self.nodes.borrow_mut() = nodes;
        self.reconcile_active_node();
        self.z_sort_cache.borrow_mut().clear();
        self.paint(ctx, bounds);
    }

    /// Number of scene nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.borrow().len()
    }

    /// Reactive read-side of the viewport.
    ///
    /// Consumers (a mini-map widget, an overlay reporting "current
    /// zoom: 1.5x") subscribe via `viewport_signal().get()` inside a
    /// `derived(...)` / `effect(...)` body, reading `pan()` / `zoom()` /
    /// `rotation()` off the typed [`Viewport`].
    pub fn viewport_signal(&self) -> ReadSignal<Viewport> {
        self.control.viewport.read_only()
    }

    /// Current viewport (snapshot — does NOT subscribe).
    pub fn viewport_peek(&self) -> Viewport {
        self.control.viewport_cell.get()
    }

    /// The zoom band this view clamps every zoom into
    /// ([`ViewportGestures::zoom_bounds`]), the same value
    /// [`SceneViewHandle::zoom_bounds`] reads.
    pub fn zoom_bounds(&self) -> crate::ZoomBounds {
        self.control.gestures.get().zoom_bounds
    }

    /// Replace the viewport, its zoom clamped into this view's band
    /// ([`ViewportGestures::zoom_bounds`]) — the same band every gesture and
    /// key zooms within, so a programmatic viewport never sits outside it.
    ///
    /// Explicit viewport changes reset the unsnapped rotation gesture accumulator.
    /// A changed viewport requests paint through this view's mounted handle.
    /// Before mounting the first paint simply renders the current viewport.
    pub fn set_viewport(&self, viewport: Viewport) {
        self.view_handle().set_viewport(viewport);
    }
    fn publish_viewport(&self, viewport: Viewport) {
        self.control.manual_publish(viewport);
    }
    fn request_self_repaint(&self) {
        self.control.request_paint();
    }
    /// Pan by logical screen pixels through the retained command owner.
    pub fn pan_by(&self, dx: f32, dy: f32) {
        self.view_handle().pan_by(dx, dy);
    }
    /// Relative focal zoom through the retained command owner.
    pub fn zoom_at(&self, focal: Point<openapp_geo::space::Local>, factor: f32) {
        self.view_handle().zoom_at(focal, factor);
    }
    /// Focal rotation through the retained command owner.
    pub fn rotate_at(&self, focal: Point<openapp_geo::space::Local>, delta: f32) {
        self.view_handle().rotate_at(focal, delta);
    }

    /// Anchor a WINDOW-GLOBAL gesture focal `pos` to the SceneView's allotted
    /// rect by subtracting the last-painted `bounds.origin` — EXACTLY as
    /// [`SceneView::hit_test_window_point`] (scene_view.rs:374) and the
    /// [`Widget::handle`] MouseDown arm do before
    /// [`Viewport::screen_to_scene`].
    ///
    /// The zoom/pinch/rotate gestures all keep the scene point under the focal
    /// fixed on screen via [`Viewport::zoomed_at`] / [`Viewport::rotated_at`],
    /// whose `screen_to_scene` operates in the SAME origin-anchored local frame
    /// paint composes (`translate(bounds.origin) · viewport`). The runtime
    /// delivers window-global event positions (dispatch.rs:385 — no widget-local
    /// translation), so a raw `pos` would pin the WRONG scene point and the
    /// content would drift under the cursor by ~`origin·(1 − 1/factor)` at a
    /// non-zero `bounds.origin`. Subtracting the recorded origin keeps the
    /// focal in the painted frame — closing the paint↔gesture consistency at a
    /// non-zero origin (before the first paint the cell is zero-origin, so this
    /// is a no-op and the zero-origin path is unchanged).
    ///
    /// (Pan is NOT routed through here: [`SceneView::apply_scroll_pan`] consumes
    /// a screen-space *delta*, not a focal point — a delta is origin-invariant.)
    fn focal_local(
        &self,
        pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> openapp_geo::space::Point<openapp_geo::space::Local> {
        self.control.geometry.to_local(pos)
    }

    // ── gesture → viewport apply helpers (private; driven by `self.gestures`) ──
    //
    // Each funnels through the clamped mutators above, so an arbitrary config
    // value (or a hostile gesture delta) can never produce a degenerate or
    // non-finite viewport — the apply layer holds no raw-`Affine` escape.

    /// Pan from a scroll delta. Negated by default (scroll down/right reveals
    /// content below/right — the `ScrollArea` convention); `invert_pan` flips it.
    fn apply_scroll_pan(&self, dx: f32, dy: f32) {
        let sign = if self.control.gestures.get().invert_pan {
            1.0
        } else {
            -1.0
        };
        self.pan_by(sign * dx, sign * dy);
    }

    /// Zoom from a scroll delta. Scroll UP (`dy < 0`) zooms IN; the configured
    /// [`ZoomCurve`] + `zoom_rate` map the scroll distance to a factor.
    fn apply_scroll_zoom(
        &self,
        focal: openapp_geo::space::Point<openapp_geo::space::Local>,
        dy: f32,
    ) {
        let rate = self.control.gestures.get().zoom_rate;
        let factor = match self.control.gestures.get().zoom_curve {
            ZoomCurve::Exponential => (-dy * rate).exp(),
            // Floor at 0 so a large scroll can't drive the factor negative;
            // `Zoom::new` then clamps the result into the hard range anyway.
            ZoomCurve::Linear => (1.0 - dy * rate).max(0.0),
        };
        self.apply_zoom_factor(focal, factor);
    }

    /// Zoom from a trackpad pinch. winit's `Magnify.delta` is an incremental
    /// scale change, so the factor is `1 + delta` (a 0.1 delta = +10%).
    fn apply_magnify(
        &self,
        focal: openapp_geo::space::Point<openapp_geo::space::Local>,
        delta: f32,
    ) {
        self.apply_zoom_factor(focal, 1.0 + delta);
    }

    /// Apply a zoom `factor` at `focal`. The configured band
    /// (`zoom_bounds`) clamps the TARGET zoom inside [`Viewport::zoomed_at_within`]
    /// — the focal stays fixed for any factor, so the clamp can't break the
    /// zoom-toward-cursor invariant.
    fn apply_zoom_factor(
        &self,
        focal: openapp_geo::space::Point<openapp_geo::space::Local>,
        factor: f32,
    ) {
        self.zoom_at(focal, factor);
    }

    /// Rotate from a trackpad gesture, honouring `rotate_snap_deg`. Snap is
    /// applied to the TARGET rotation (focal stays fixed for any delta).
    fn apply_rotate(
        &self,
        focal: openapp_geo::space::Point<openapp_geo::space::Local>,
        delta: f32,
    ) {
        if !delta.is_finite() {
            return;
        }
        let current = self.control.viewport_cell.get().rotation();
        let continuous = self
            .control
            .rotation_continuous
            .get()
            .unwrap_or(f64::from(current))
            + f64::from(delta);
        self.control.rotation_continuous.set(Some(continuous));
        let target = match self.control.gestures.get().rotate_snap_deg {
            Some(step) if step.is_finite() && step > 0.0 => {
                let step = f64::from(step).to_radians();
                (continuous / step).round() * step
            }
            _ => continuous,
        };
        self.publish_viewport(
            self.control
                .viewport_cell
                .get()
                .rotated_at(focal, (target - f64::from(current)) as f32),
        );
    }

    fn node_position(
        &self,
        node: &N,
        pos: Point<openapp_geo::space::Committed>,
    ) -> Option<Point<openapp_geo::space::Local>> {
        let scene = self
            .control
            .viewport_cell
            .get()
            .screen_to_scene(self.control.geometry.to_local(pos));
        node.scene_transform()
            .invert()
            .map(|inverse| inverse.transform_point(scene))
    }

    // Canonical scene bounds for painting/culling, logical focus, reveal and AX.
    // Keep node-space validation here and the affine math in the shared mapper.
    fn node_view_bounds(
        &self,
        bounds: Rect<openapp_geo::space::Local>,
        node_transform: Affine,
    ) -> Option<Rect<openapp_geo::space::Local>> {
        content::mapped_bounds(
            bounds,
            self.control
                .viewport_cell
                .get()
                .to_affine()
                .compose(node_transform),
        )
    }

    /// Tell the control whether a node holds a press.
    fn note_press(&self) {
        if self.control.is_live() {
            let pressed = self.pointer_capture.borrow().is_some();
            self.control.pressed.set_if_changed(pressed);
        }
    }

    fn cancel_capture(&self) -> EventResult {
        let captured = self.pointer_capture.borrow_mut().take();
        self.note_press();
        if let Some((node, _)) = captured {
            node.cancel_pointer_gesture();
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn dispatch_pointer(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let captured = self.pointer_capture.borrow().clone();
        let was_captured = captured.is_some();
        if let Some((node, _)) = &captured {
            if !self.nodes.borrow().iter().any(|n| Rc::ptr_eq(n, node)) {
                self.cancel_capture();
                return EventResult::Ignored;
            }
        }
        if matches!(event, UiEvent::PointerCancelled | UiEvent::FocusLost) {
            return self.cancel_capture();
        }
        let pos = match event {
            UiEvent::MouseDown { pos, .. }
            | UiEvent::MouseUp { pos, .. }
            | UiEvent::MouseMove { pos, .. } => *pos,
            _ => return EventResult::Ignored,
        };
        let node = if let Some((node, _)) = captured {
            node
        } else {
            let Some((_, node, _)) = self.resolve_hit(pos) else {
                return EventResult::Ignored;
            };
            node
        };
        let Some(pos) = self.node_position(&node, pos) else {
            return self.cancel_capture();
        };
        // Use the shared exhaustive coordinate conversion so native event
        // metadata survives dispatch. Override only the position with the
        // scene/node-local crossing, including for an ongoing capture.
        let mut local = self.control.geometry.localize(event);
        match &mut local {
            UiEvent::MouseDown {
                pos: local_pos,
                button,
                ..
            } => {
                *local_pos = pos;
                if self.pointer_capture.borrow().is_none() {
                    *self.pointer_capture.borrow_mut() = Some((Rc::clone(&node), *button));
                }
            }
            UiEvent::MouseUp {
                pos: local_pos,
                button,
                ..
            } => {
                *local_pos = pos;
                let release = self
                    .pointer_capture
                    .borrow()
                    .as_ref()
                    .is_some_and(|(_, held)| held == button);
                if release {
                    self.pointer_capture.borrow_mut().take();
                }
            }
            UiEvent::MouseMove { pos: local_pos, .. } => *local_pos = pos,
            _ => unreachable!(),
        }
        if matches!(
            event,
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            }
        ) {
            if let Some(semantics) = node.scene_semantics() {
                // A press retains its pointer coordinates: do not pan beneath it.
                self.active_node.set(Some(semantics.id));
                self.request_host_focus(ctx);
                self.request_self_repaint();
            }
        }
        let result = node.handle_scene(ctx, &local);
        if matches!(event, UiEvent::MouseDown { .. }) && result == EventResult::Handled {
            ctx.hold_pointer_gesture();
        }
        if !was_captured
            && matches!(event, UiEvent::MouseDown { .. })
            && result != EventResult::Handled
        {
            self.pointer_capture.borrow_mut().take();
        }
        let removed = self
            .pointer_capture
            .borrow()
            .as_ref()
            .is_some_and(|(node, _)| !self.nodes.borrow().iter().any(|n| Rc::ptr_eq(n, node)));
        if removed {
            self.cancel_capture();
        }
        self.note_press();
        result
    }

    /// Hit-test a point in window (committed) coordinates — the space event
    /// positions arrive in — against the scene. Returns the index into the
    /// node list of the topmost node whose `scene_hit_test` accepts the
    /// inverse-transformed point, or `None`.
    ///
    /// The walk is top-down on the SAME sorted permutation that
    /// [`Renderable::paint`] uses bottom-up (the paint-AND-
    /// hit-test consistency contract). The permutation cache is
    /// refreshed before the walk.
    pub fn hit_test_window_point(
        &self,
        window_point: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> Option<usize> {
        self.resolve_hit(window_point).map(|(index, _, _)| index)
    }

    // The sole committed → host-local → scene → node-local crossing shared
    // by public hit testing and dispatch. Reverse z-order matches painting.
    fn resolve_hit(
        &self,
        screen_point: Point<openapp_geo::space::Committed>,
    ) -> Option<(usize, Rc<N>, Point<openapp_geo::space::Local>)> {
        let scene = self
            .control
            .viewport_cell
            .get()
            .screen_to_scene(self.control.geometry.to_local(screen_point));
        self.resolve_scene_hit(scene)
    }

    /// The semantic identity of the topmost node at a scene point: the node a
    /// press there would reach, found with the same z-order and per-node
    /// inverse/hit shape as pointer dispatch. Useful for captured connection
    /// drags.
    ///
    /// `None` when no node is hit, and also when the topmost node hit is a
    /// decoration (its [`SceneNode::scene_semantics`] is `None`): a decoration
    /// covers the objects below it here, as it does for the pointer. The search
    /// does not continue to a semantic node underneath.
    pub fn hit_test_scene_object(
        &self,
        scene: Point<openapp_geo::space::Local>,
    ) -> Option<crate::SceneNodeId> {
        self.resolve_scene_hit(scene)
            .and_then(|(_, node, _)| node.scene_semantics().map(|s| s.id))
    }

    fn resolve_scene_hit(
        &self,
        scene: Point<openapp_geo::space::Local>,
    ) -> Option<(usize, Rc<N>, Point<openapp_geo::space::Local>)> {
        self.refresh_z_sort();
        let nodes = self.nodes.borrow().clone();
        let cache = self.z_sort_cache.borrow().clone();
        for &(_, i) in cache.iter().rev() {
            if let Some(node) = nodes.get(i) {
                let Some(local_point) = node
                    .scene_transform()
                    .invert()
                    .map(|inverse| inverse.transform_point(scene))
                else {
                    continue;
                };
                if node.scene_hit_test(local_point) {
                    return Some((i, Rc::clone(node), local_point));
                }
            }
        }
        None
    }

    /// Recompute the z-sort cache from the current node list. Stable
    /// sort by `z_index()` ascending — the same key paint and
    /// hit-test consume. Idempotent.
    fn refresh_z_sort(&self) {
        let nodes = self.nodes.borrow().clone();
        // Sample live keys once per refresh, not once per comparison. Keep a
        // stable sort on z alone: equal keys retain declaration order, and
        // already-sorted / few-layer scenes retain the sort's fast paths.
        // Do not reuse keys across calls: nodes may change z through signals
        // or interior mutability without replacing the node list.
        let mut cache: Vec<_> = nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.z_index(), i))
            .collect();
        cache.sort_by_key(|&(z, _)| z);
        *self.z_sort_cache.borrow_mut() = cache;
    }
}

impl<N: SceneNode> Default for SceneView<N> {
    fn default() -> Self {
        Self::new()
    }
}

// ───────────────────────────────────────────────────────────────────────────
// Widget impl for SceneView<N>
// ───────────────────────────────────────────────────────────────────────────

impl<N: SceneNode> Renderable for SceneView<N> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.track_semantics();
        // SceneView paints through the viewport transform over a transparent
        // backdrop; the parent container fills the visible region.
        //
        // Refresh the z-sort cache + walk nodes bottom-up.
        self.refresh_z_sort();
        // Record the allotted rect so the INPUT path (hit_test_window_point +
        // the handle MouseDown arm) can subtract the SAME bounds.origin paint
        // anchors to — keeping a click at screen (origin + p) mapping to the
        // scene point paint rendered there (the established Cell<Rect> "handle
        // needs my bounds" idiom — ScrollArea/Slider/SplitView).
        if self.control.geometry.is_bound() {
            debug_assert_eq!(self.control.geometry.require_prepared(), bounds);
        } else {
            let frame = ctx
                .detached_frame()
                .expect("unbound SceneView requires scoped detached paint");
            debug_assert_eq!(frame.to_committed_rect(frame.local()), bounds);
        }
        let nodes = self.nodes.borrow().clone();
        let cache = self.z_sort_cache.borrow().clone();
        for &(_, i) in cache.iter() {
            if let Some(node) = nodes.get(i) {
                let node_bounds = node.scene_bounds();
                let node_tx = node.scene_transform();
                let Some(node_local) = self.node_view_bounds(node_bounds, node_tx) else {
                    continue;
                };
                // Cross the host's local/committed boundary through its owner
                // geometry, exactly as paint does. Detached fixtures use their
                // prepared frame rather than inventing a second origin mapping.
                let node_screen = if self.control.geometry.is_bound() {
                    self.control
                        .geometry
                        .to_committed_rect_with_offset(node_local, 0.0, 0.0)
                } else {
                    ctx.detached_frame()
                        .expect("prepared detached frame")
                        .to_committed_rect(node_local)
                };
                // Zero-extent tolerance. A thin axis / connector / divider node
                // — `scene_bounds` with zero width (a vertical rule) or zero
                // height (a horizontal rule) — maps to a `node_screen` with a
                // ZERO-extent axis. `openapp_geo::Rect::intersects`
                // (rect.rs:104-110) returns `false` for ANY zero-extent rect,
                // so such a node would be culled from PAINT even when it sits
                // dead-center on the viewport — while the INPUT path
                // (`hit_test_window_point` / the MouseDown arm) does NO area
                // cull, so a thin node with a tolerance-band `scene_hit_test`
                // stays CLICKABLE. That is the clickable-but-never-painted
                // inverse of the rotated-viewport false-cull, and it breaks the
                // paint↔hit-test consistency ship-gate (PLAN §8.5 #2) exactly as
                // the painted-but-not-clickable cases the cull guards against.
                //
                // Inflate the AABB by `CULL_EPS` on each side BEFORE the cull so
                // a degenerate axis gains a tiny positive extent: an ON-viewport
                // thin node now intersects (its band shows on screen, matching
                // hit-test), while a FAR-off thin node still culls — the inflate
                // is a fraction of a pixel, far too small to pull a node
                // thousands of px away into a ~200px viewport. (A non-degenerate
                // node's cull decision is unchanged to within `CULL_EPS`; the
                // cull is a perf gate, so a sub-pixel-conservative keep is
                // harmless.)
                let node_screen = node_screen.inset(-CULL_EPS);
                if !bounds.intersects(node_screen) {
                    continue;
                }
                // Paint applies the same viewport × node transform used by
                // node_view_bounds; the local paint context owns the host origin.
                let draw =
                    |local: &mut openapp_widget::LocalPaintCtx<'_, '_>| {
                        // with_local_ctx installs the host origin exactly once.
                        // The scene's existing nonzero node coordinates remain intact.
                        // A node is cut at the view's box, as the view's mounted
                        // children are (`Self::mapping`): a node that straddles
                        // the edge, or a stroke centred on it, leaves no ink on
                        // whatever stands beside the view.
                        local.painter.clip_rect(openapp_geo::space::Rect::<
                            openapp_geo::space::Local,
                        >::new(
                            0.0, 0.0, bounds.size.width, bounds.size.height
                        ));
                        local.painter.concat(
                            self.control
                                .viewport_cell
                                .get()
                                .to_affine()
                                .compose(node_tx),
                        );
                        node.paint_scene(local, node_bounds);
                    };
                if self.control.geometry.is_bound() {
                    ctx.with_local_ctx(&self.control.geometry, draw);
                } else {
                    ctx.with_detached_local_ctx(draw);
                }
            }
        }
        self.paint_active_ring(ctx);
    }
}

/// The shared accessibility builder (label, role, hidden) writes this view's
/// declaration; the arena reads it once at insert.
impl<N: SceneNode> openapp_widget::Accessible for SceneView<N> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<N: SceneNode> Widget for SceneView<N> {
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _: Rect<openapp_geo::space::Committed>,
    ) {
        if self.control.is_live() && ctx.scale_factor.is_finite() && ctx.scale_factor > 0. {
            self.control.scale.set_if_changed(ctx.scale_factor);
        }
        self.control.follow_content();
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }
    fn accessibility(&self) -> Option<openapp_a11y::AccessibilityNode> {
        self.graph_accessibility()
    }
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        self.graph_accessibility_items()
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        self.graph_accessibility_actions(target)
    }

    fn cancel_pointer_gesture(&self) {
        self.cancel_capture();
    }
    // Heat 3 / U5-1 c — fills the box its parent assigns.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(if self.content.is_some() {
            openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Auto,
                Vec::new(),
            )
        } else {
            openapp_widget::TaffyStyleContribution::IntrinsicFill
        })
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(
            &self.control.geometry,
        ))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let descendant = ctx.target().is_some() && ctx.target() != ctx.widget_id();
        if descendant
            && !matches!(
                event,
                UiEvent::Scroll { .. } | UiEvent::Magnify { .. } | UiEvent::Rotate { .. }
            )
        {
            return EventResult::Ignored;
        }
        // The viewing keys are an opt-in viewer: they take their keys ahead
        // of object navigation (Enter, Space and End still reach it).
        if self.control.viewing_keys.get()
            && let UiEvent::KeyDown { key, modifiers, .. } = event
            && self.handle_view_key(key, *modifiers) == EventResult::Handled
        {
            return EventResult::Handled;
        }
        if let Some(result) = self.handle_navigation(ctx, event) {
            return result;
        }
        match event {
            UiEvent::KeyDown { key, modifiers, .. } => self.handle_view_key(key, *modifiers),
            UiEvent::MouseDown { .. }
            | UiEvent::MouseMove { .. }
            | UiEvent::MouseUp { .. }
            | UiEvent::PointerCancelled
            | UiEvent::FocusLost => self.dispatch_pointer(ctx, event),
            // Scroll → pan OR zoom per `self.gestures` (ARCH §10.3). The
            // accelerator-held axis (`Cmd`+scroll on macOS, `Ctrl` elsewhere)
            // is read off the event's `modifiers` and selects `accel_scroll`
            // (default Zoom); a plain scroll selects `plain_scroll` (default
            // Pan). Pan is screen-space (a wheel notch moves the scene the same
            // on-screen distance at any zoom); zoom is toward the cursor.
            UiEvent::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
                ..
            } => {
                if *delta_x == 0.0 && *delta_y == 0.0 {
                    return EventResult::Ignored; // empty scroll — no viewport write
                }
                let action = if modifiers.accelerator {
                    self.control.gestures.get().accel_scroll
                } else {
                    self.control.gestures.get().plain_scroll
                };
                match action {
                    ScrollAction::Pan => {
                        self.apply_scroll_pan(*delta_x, *delta_y);
                        EventResult::Handled
                    }
                    ScrollAction::Zoom => {
                        // Anchor the window-global focal to bounds.origin, same
                        // as hit-test / MouseDown (zoom is toward the cursor).
                        self.apply_scroll_zoom(self.focal_local(*pos), *delta_y);
                        EventResult::Handled
                    }
                    ScrollAction::Ignore => EventResult::Ignored,
                }
            }
            // Trackpad pinch → zoom toward the gesture focal point, gated by
            // `gestures.pinch_zoom` (default on).
            UiEvent::Magnify { pos, delta, .. } => {
                if self.control.gestures.get().pinch_zoom && *delta != 0.0 {
                    // Anchor the window-global focal to bounds.origin, same as
                    // hit-test / MouseDown (pinch zooms toward the cursor).
                    self.apply_magnify(self.focal_local(*pos), *delta);
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            // Trackpad two-finger rotation → rotate about the focal point,
            // gated by `gestures.rotate_gesture` (default OFF — most apps don't
            // want it; a drafting / CAD view opts in).
            UiEvent::Rotate {
                pos, delta, phase, ..
            } => {
                if self.control.gestures.get().rotate_gesture {
                    if *phase == openapp_platform::ScrollPhase::Started {
                        self.control.rotation_continuous.set(None);
                    }
                    // Anchor the window-global focal to bounds.origin, same as
                    // hit-test / MouseDown (rotate is about the cursor).
                    self.apply_rotate(self.focal_local(*pos), *delta);
                    if *phase == openapp_platform::ScrollPhase::Ended {
                        self.control.rotation_continuous.set(None);
                    }
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        // One Tab stop for the canvas; semantic objects use logical focus.
        // Non-semantic consumers can still extend host keyboard handling.
        true
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(content) = &self.content {
            content.rows.children(out);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        if let Some(content) = &self.content {
            content.rows.forget(id);
        }
    }

    /// A scene is physical: its pan/zoom space keeps its orientation in a
    /// right-to-left window (time and scene x grow rightwards); the chrome
    /// around the view mirrors.
    fn content_direction(&self) -> Option<openapp_geo::LayoutDirection> {
        Some(openapp_geo::LayoutDirection::Ltr)
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        if self.content.is_none() {
            return openapp_widget::Mapping::new();
        }
        openapp_widget::Mapping::new()
            .transform(
                openapp_widget::MappingValue::<Viewport>::from(self.control.viewport.read_only())
                    .map(|v| v.to_affine()),
            )
            .clip(
                openapp_widget::MappingValue::from(())
                    .with_bounds(|(), b| Some(openapp_widget::ChildClip::square(b))),
            )
    }

    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        size: openapp_geo::Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let content = self.content.as_ref()?;
        self.refresh_z_sort();
        let nodes = self.nodes.borrow();
        // Build one pass-local lookup while reading semantic IDs for row order.
        // Searching the node list independently for every mounted row makes a
        // host placement quadratic and repeatedly constructs semantic labels.
        let mut by_id = std::collections::HashMap::with_capacity(nodes.len());
        let keys = self
            .z_sort_cache
            .borrow()
            .iter()
            .filter_map(|&(_, i)| {
                let id = nodes[i].scene_semantics()?.id;
                by_id.insert(id, &nodes[i]);
                Some(id)
            })
            .collect();
        content
            .rows
            .want(keys, Some(0), &content.state, &content.template);
        let placements = content.rows.placements(|id| {
            let node = by_id.get(id)?;
            content::node_aabb(node.as_ref())
                .map(|r| Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height))
        });
        Some(openapp_widget::StructuralPlacement::new(placements).with_own_size(size))
    }

    fn reveal_child_rect(
        &self,
        rect: Rect<openapp_geo::space::Local>,
    ) -> Rect<openapp_geo::space::Local> {
        self.reveal_view_rect(rect).unwrap_or(rect)
    }

    fn capture(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::Scroll { modifiers, .. } if modifiers.accelerator => self.handle(ctx, event),
            UiEvent::Magnify { .. } | UiEvent::Rotate { .. } => self.handle(ctx, event),
            _ => EventResult::Ignored,
        }
    }

    fn type_name(&self) -> &'static str {
        "SceneView"
    }

    /// Declare programmatic viewport repaint under the receiving identity.
    /// Inline wrappers forward this hook because they own the painted node.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(content) = &self.content {
            content.rows.bind(mount);
        }
        *self.control.repaint.borrow_mut() = Some(mount.repaint_handle());
        self.mounted_id.set(Some(mount.widget_id()));
        if let Some(handle) = &self.handle {
            handle.slot.attach(self.control.clone());
        }
    }

    fn register_children(&mut self, _arena: &mut WidgetArena) {
        // Canvas nodes never drain. Optional ItemRows reconcile after layout
        // through the runtime's canonical deferred keyed-mount commit.
    }
}

// ───────────────────────────────────────────────────────────────────────────
// Tests
// ───────────────────────────────────────────────────────────────────────────

#[cfg(test)]
use tests::TestNode as FixtureProbeNode;
#[cfg(test)]
#[path = "../tests/common/scene_fixture.rs"]
mod scene_fixture;

#[cfg(test)]
mod tests {
    use super::scene_fixture::SceneFixture;
    use super::*;
    use crate::viewport::{STOCK_ZOOM_MAX, STOCK_ZOOM_MIN};
    use openapp_geo::{Affine, Size};
    use openapp_paint::{Color, Paint};

    use openapp_widget::{PaintCtx, Renderable, Widget};

    // Per `docs/build/test-template.md` §6a (shared worker import).
    // openapp-signals' main-thread invariant requires every Signal
    // touch to land on the SAME worker thread; libtest workers spawn
    // per-test threads, so we route every signal-touching body
    // through a single-thread singleton worker.

    use openapp_test_worker::on_main;

    /// A simple colored-rectangle scene node used by the unit tests.
    pub(crate) struct TestNode {
        pub bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        pub color: Color,
        pub z: i32,
        pub transform: Affine,
    }

    impl TestNode {
        pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
            Self {
                bounds: openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(x, y),
                    size: Size {
                        width: w,
                        height: h,
                    },
                },
                color: Color::rgba(0xFF, 0x00, 0x00, 0xFF),
                z: 0,
                transform: Affine::IDENTITY,
            }
        }
        pub fn with_z(mut self, z: i32) -> Self {
            self.z = z;
            self
        }
        #[allow(dead_code)]
        pub fn with_transform(mut self, t: Affine) -> Self {
            self.transform = t;
            self
        }
        #[allow(dead_code)]
        pub fn with_color(mut self, c: Color) -> Self {
            self.color = c;
            self
        }
    }

    impl Renderable for TestNode {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for TestNode {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }
    impl SceneNode for TestNode {
        fn paint_scene(
            &self,
            ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) {
            ctx.painter
                .fill_rect(self.bounds, &Paint::Solid(self.color));
        }

        fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
            self.bounds
        }
        fn z_index(&self) -> i32 {
            self.z
        }
        fn scene_transform(&self) -> Affine {
            self.transform
        }
    }

    #[test]
    fn fixture_replacement_allocation_drives_paint_and_committed_hit_probe() {
        on_main(|| {
            use openapp_geo::space::{Committed, Local};
            let view = SceneFixture::new(
                SceneView::new(),
                Rect::<Committed>::new(37.0, 53.0, 200.0, 140.0),
            );
            let color = Color::rgb(17, 31, 79);
            view.push(TestNode::rect(10.0, 20.0, 30.0, 40.0).with_color(color));
            let arena = WidgetArena::new();
            // Fixture id: explicit detached scene fixture, no arena identity is claimed.
            let id = WidgetId::from_raw(std::num::NonZeroU64::new(0x51CF).unwrap());
            for allocation in [
                Rect::<Committed>::new(37.0, 53.0, 200.0, 140.0),
                Rect::<Committed>::new(81.0, 97.0, 200.0, 140.0),
            ] {
                let mut painter = openapp_paint::test_support::MockPainter::new();
                let mut ctx = PaintCtx::new(
                    &mut painter,
                    openapp_style::ComputedStyle::root_default(),
                    1.0,
                    id,
                    &arena,
                );
                view.paint(&mut ctx, allocation);
                drop(ctx);
                let hit = view.committed_point(Point::<Local>::new(15.0, 25.0));
                assert_eq!(
                    hit,
                    Point::<Committed>::new(allocation.origin.x + 15.0, allocation.origin.y + 25.0)
                );
                assert_eq!(view.hit_test_window_point(hit), Some(0));
                assert!(painter.calls.iter().any(|call| matches!(call,
                    openapp_paint::test_support::PaintCall::FillRect { paint: Paint::Solid(c), .. } if *c == color)),
                    "explicit fixture must execute typed scene painting at both live allocations");
            }
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mechanism-witness; mechanism=identity-viewport-AABB-hit-test
    #[test]
    fn identity_viewport_hit_test_matches_scene_bounds() {
        on_main(|| {
            let view: SceneFixture<TestNode> = SceneFixture::new(
                SceneView::new(),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            view.push(TestNode::rect(10.0, 20.0, 30.0, 40.0));
            // Inside the rect.
            assert_eq!(view.hit_test_window_point(Point::new(25.0, 30.0)), Some(0));
            // Outside (right of the rect).
            assert_eq!(view.hit_test_window_point(Point::new(100.0, 30.0)), None);
            // Outside (above the rect).
            assert_eq!(view.hit_test_window_point(Point::new(25.0, 0.0)), None);

            // Exact-edge half-open semantics (ARCHITECTURE.md §10.2 +
            // rect.rs:77-82: top/left inclusive, bottom/right EXCLUSIVE).
            // rect(10,20,30,40) covers x in [10,40), y in [20,60). The
            // probes above are all clear of the exact edges, so a closed
            // (`<=`) Rect::contains would leave them green; these edge
            // probes pin the half-open contract.
            //
            // Top-left corner is INCLUDED.
            assert_eq!(
                view.hit_test_window_point(Point::new(10.0, 20.0)),
                Some(0),
                "top-left corner (10,20) is inclusive under half-open contains"
            );
            // Right edge x==40 is EXCLUDED.
            assert_eq!(
                view.hit_test_window_point(Point::new(40.0, 30.0)),
                None,
                "right edge x=40 (==10+30) is exclusive under half-open contains"
            );
            // Bottom edge y==60 is EXCLUDED.
            assert_eq!(
                view.hit_test_window_point(Point::new(25.0, 60.0)),
                None,
                "bottom edge y=60 (==20+40) is exclusive under half-open contains"
            );
            // Just inside the bottom-right is INCLUDED.
            assert_eq!(
                view.hit_test_window_point(Point::new(39.999, 59.999)),
                Some(0),
                "a point just inside the half-open rect is hit"
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mechanism-witness; mechanism=viewport-pan-shifts-hit-test
    #[test]
    fn pan_shifts_hit_test_in_inverse_direction() {
        on_main(|| {
            let view: SceneFixture<TestNode> = SceneFixture::new(
                SceneView::new(),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            view.push(TestNode::rect(0.0, 0.0, 10.0, 10.0));
            // No pan: point (5, 5) hits.
            assert_eq!(view.hit_test_window_point(Point::new(5.0, 5.0)), Some(0));
            // Pan by (+100, 0): the scene node's screen bounds are now [100..110].
            view.pan_by(100.0, 0.0);
            assert_eq!(view.hit_test_window_point(Point::new(105.0, 5.0)), Some(0));
            // The original (5, 5) screen point now misses (it's in
            // scene-space {-95, 5}).
            assert_eq!(view.hit_test_window_point(Point::new(5.0, 5.0)), None);
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mechanism-witness; mechanism=zoom-clamping
    #[test]
    fn zoom_clamps_to_bounds() {
        on_main(|| {
            let view: SceneFixture<TestNode> = SceneFixture::new(
                SceneView::new(),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            // Zoom in beyond the stock ceiling → clamps to it.
            view.zoom_at(Point::default(), 100.0);
            let z = view.viewport_peek().zoom().get();
            assert!(
                (z - STOCK_ZOOM_MAX).abs() < 1e-4,
                "zoom should clamp to the stock ceiling; got {z}"
            );
            // Reset, then zoom out beyond the stock floor → clamps to it.
            view.set_viewport(Viewport::IDENTITY);
            view.zoom_at(Point::default(), 0.001);
            let z = view.viewport_peek().zoom().get();
            assert!(
                (z - STOCK_ZOOM_MIN).abs() < 1e-4,
                "zoom should clamp to the stock floor; got {z}"
            );

            // The typed Viewport is ALWAYS invertible: anisotropic scale and
            // singular matrices are unrepresentable, so the old `clamp_zoom`
            // "d-escape" / degenerate-viewport bug class is gone by
            // construction. (This previously fed `set_viewport` an anisotropic
            // `Affine` to prove the clamp caught it; such an `Affine` can no
            // longer reach the viewport at all.)
            assert!(
                view.viewport_peek().to_affine().invert().is_some(),
                "a Viewport is always invertible (zoom >= the band's floor > 0)"
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mechanism-witness; mechanism=rotate-at-writes-through-viewport
    #[test]
    fn rotate_at_writes_rotation_through_signal_and_cell() {
        on_main(|| {
            let view: SceneFixture<TestNode> = SceneFixture::new(
                SceneView::new(),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            // Default viewport has no rotation.
            assert_eq!(view.viewport_peek().rotation(), 0.0);

            let theta = std::f32::consts::FRAC_PI_4;
            view.rotate_at(Point::new(50.0, 50.0), theta);

            // Written through the cell (read by paint / hit-test bodies)...
            assert!(
                (view.viewport_peek().rotation() - theta).abs() < 1e-6,
                "rotate_at must write the rotation through to the viewport cell; got {}",
                view.viewport_peek().rotation()
            );
            // ...AND through the reactive signal (mini-map / overlay subscribers).
            assert!(
                (view.viewport_signal().peek().rotation() - theta).abs() < 1e-6,
                "rotate_at must also write through the reactive viewport_signal"
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mechanism-witness; mechanism=programmatic-set_viewport-schedules-self-repaint-on-bound-own_id
    //
    // Pins the repaint-scheduling contract behind the "programmatic pan/zoom
    // moves the model but the pixels freeze" bug (P4.17-fix2). `set_viewport`
    // (the funnel for `pan_by` / `zoom_at` / `rotate_at`) must, when the
    // viewport actually CHANGES, enqueue a `(own_id, PaintOnly)` widget-dirty
    // for the SceneView's bound id — the SAME channel `Widget::mark_dirty` uses
    // — so a mutation issued OUTSIDE any UiEvent dispatch (a "reset view"
    // button, an animation tick, or the V-23 harness calling
    // `state.scene_view_handle.pan_by(...)`) still owes a repaint. The
    // SceneView's paint reads `viewport_cell` directly (never `viewport.get()`),
    // so it self-subscribes to no signal and would otherwise schedule nothing.
    //
    // Three arms:
    //  (a) own_id UNBOUND (`None`, the pre-arena / non-registering-wrapper
    //      shape) → NO enqueue. This is precisely the frozen-pixels gap the
    //      scene-editor adapter closes by forwarding its `widget_id_sink` into
    //      `own_id_cell` — with `own_id` `None`, `request_self_repaint` no-ops.
    //  (b) own_id BOUND + viewport CHANGED → `(id, PaintOnly)` enqueued.
    //  (c) own_id BOUND + viewport UNCHANGED (re-apply identical) → NO enqueue
    //      (the `changed` guard — an idempotent write owes no repaint).
    #[test]
    fn programmatic_set_viewport_schedules_self_repaint_only_when_bound_and_changed() {
        use std::num::NonZeroU64;
        on_main(|| {
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
                NonZeroU64::new(0xACED).unwrap(),
            ));
            let (test_id, _) = runtime
                .arena_mut()
                .insert(Box::new(SceneView::<TestNode>::new()));
            let has_paint_dirty_for = |id: WidgetId| {
                openapp_signals::SignalRuntime::peek_pending_widget_dirty()
                    .into_iter()
                    .any(|(wid, tag)| wid == id && tag == openapp_signals::FieldTag::PaintOnly)
            };
            let changed_vp = Viewport::IDENTITY.panned_by(50.0, 0.0);

            // (a) own_id UNBOUND → a changed set_viewport schedules nothing for
            // our id (the frozen-pixels gap).
            let unbound: SceneFixture<TestNode> = SceneFixture::new(
                SceneView::new(),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            assert!(
                unbound.control.repaint.borrow().is_none(),
                "a fresh SceneView has no bound own_id"
            );
            openapp_signals::SignalRuntime::clear_pending_widget_dirty();
            unbound.set_viewport(changed_vp);
            assert!(
                !has_paint_dirty_for(test_id),
                "own_id UNBOUND: set_viewport must not schedule a repaint for our id — \
                 this is the frozen-pixels gap the wrapper's widget_id_sink closes"
            );

            let mounted_arena = runtime.arena();
            let bound = (mounted_arena.get(test_id).expect("mounted view") as &dyn std::any::Any)
                .downcast_ref::<SceneView<TestNode>>()
                .expect("SceneView");
            openapp_signals::SignalRuntime::clear_pending_widget_dirty();
            bound.set_viewport(changed_vp);
            assert!(
                has_paint_dirty_for(test_id),
                "own_id BOUND + viewport CHANGED: set_viewport must enqueue \
                 (own_id, PaintOnly) so a programmatic pan/zoom re-paints the scene"
            );

            // (c) own_id BOUND + UNCHANGED (re-apply the SAME viewport) → the
            // `changed` guard suppresses the enqueue.
            openapp_signals::SignalRuntime::clear_pending_widget_dirty();
            bound.set_viewport(changed_vp);
            assert!(
                !has_paint_dirty_for(test_id),
                "own_id BOUND + viewport UNCHANGED: an idempotent re-apply owes \
                 no repaint (the `changed` guard)"
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mechanism-witness; mechanism=z-order-top-down-hit-test
    #[test]
    fn higher_z_wins_overlap_hit_test() {
        on_main(|| {
            let view: SceneFixture<TestNode> = SceneFixture::new(
                SceneView::new(),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            // Two overlapping rects; the second has higher z and is
            // declared SECOND in the inline buffer.
            view.push(TestNode::rect(0.0, 0.0, 50.0, 50.0).with_z(0));
            view.push(TestNode::rect(10.0, 10.0, 30.0, 30.0).with_z(10));
            // A point in the overlap region must select the higher-z
            // node (index 1, NOT index 0).
            assert_eq!(view.hit_test_window_point(Point::new(20.0, 20.0)), Some(1));
            // A point outside the higher-z node but inside the lower
            // selects the lower.
            assert_eq!(view.hit_test_window_point(Point::new(45.0, 45.0)), Some(0));

            // Inter-frame z-coherence witness (ARCHITECTURE.md §10.3 L4046
            // "Sort nodes by z_index" + scene_view.rs:187-198,304-314: the
            // z_sort_cache is the single shared permutation; set_nodes
            // clears it and the NEXT hit-test re-sorts via refresh_z_sort).
            // The single-frame assertions above pin a freshly-built cache
            // but never mutate nodes between frames. Here we mutate the
            // z-order via set_nodes (same node COUNT) and require the next
            // hit-test to reflect the NEW z-order. This fails if
            // hit_test_window_point stops calling refresh_z_sort (it would
            // walk the cleared/empty cache and miss the topmost node).
            let view2: SceneFixture<TestNode> = SceneFixture::new(
                SceneView::new(),
                openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
            );
            view2.push(TestNode::rect(0.0, 0.0, 50.0, 50.0).with_z(0));
            view2.push(TestNode::rect(0.0, 0.0, 50.0, 50.0).with_z(10));
            // Frame 1: index 1 has the higher z, so it wins the overlap.
            assert_eq!(
                view2.hit_test_window_point(Point::new(25.0, 25.0)),
                Some(1),
                "frame 1: higher-z node (index 1) wins"
            );
            // Frame 2: swap the z-order (index 0 now has the higher z). The
            // node count is unchanged, so the topmost-index flip is purely
            // a re-sort consequence — refresh_z_sort must rebuild.
            view2.set_nodes(vec![
                TestNode::rect(0.0, 0.0, 50.0, 50.0).with_z(10),
                TestNode::rect(0.0, 0.0, 50.0, 50.0).with_z(0),
            ]);
            assert_eq!(
                view2.hit_test_window_point(Point::new(25.0, 25.0)),
                Some(0),
                "frame 2: after set_nodes swaps z-order, the new topmost \
                 (index 0, z=10) must win — z_sort_cache re-sorted per frame"
            );
        });
    }
}

#[cfg(test)]
mod transient_scene_paint_control {
    use super::*;
    use openapp_geo::space::Committed;
    struct Node(std::rc::Rc<Cell<usize>>);
    impl Renderable for Node {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {
            panic!("scene node must use typed scene callback");
        }
    }
    impl Widget for Node {
        fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
            Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }
    impl SceneNode for Node {
        fn scene_bounds(&self) -> Rect<openapp_geo::space::Local> {
            Rect::new(7.0, 11.0, 13.0, 17.0)
        }
        fn paint_scene(
            &self,
            ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            rect: Rect<openapp_geo::space::Local>,
        ) {
            assert_eq!(rect, self.scene_bounds());
            self.0.set(self.0.get() + 1);
            ctx.painter.fill_rect(
                rect,
                &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(17, 31, 79)),
            );
        }
    }
    struct Host(SceneView<Node>);
    impl Host {
        fn allocation() -> Rect<Committed> {
            Rect::new(37.0, 53.0, 200.0, 140.0)
        }
    }
    impl Renderable for Host {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: Rect<Committed>) {
            ctx.paint_explicit_allocation(&self.0, Self::allocation());
        }
    }
    impl Widget for Host {
        fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
            Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
            Some(openapp_widget::GeometryMount::prepare())
        }
        fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, _: Rect<Committed>) {
            ctx.prepare_detached(&self.0, Self::allocation());
        }
    }
    #[test]
    fn actual_prepared_offset_scene_template_enters_typed_callback() {
        openapp_test_worker::on_main(|| {
            let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            let calls = std::rc::Rc::new(Cell::new(0));
            let host = rt.scope_run(|| {
                let view = SceneView::new();
                view.push(Node(calls.clone()));
                Host(view)
            });
            let (id, _) = rt.insert_dyn_scoped(Box::new(host));
            rt.set_root(id);
            let mut painter = openapp_paint::test_support::MockPainter::new();
            rt.tick(
                &[],
                Size {
                    width: 400.0,
                    height: 300.0,
                },
                &mut painter,
            );
            assert_eq!(calls.get(), 1);
            assert!(!painter.calls.is_empty());
        });
    }
}

impl<N: SceneNode> openapp_widget::Sizable for SceneView<N> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl<N: SceneNode> Drop for SceneView<N> {
    fn drop(&mut self) {
        self.control.alive.set(false);
    }
}
