//! [`SceneNode`] — the scene extension trait.
//!
//! `SceneNode: Widget` — every `SceneNode` impl is also a `Widget`
//! impl, so a node speaks the standard widget event protocol
//! ([`Widget::handle`] receives the forwarded, inverse-transformed
//! pointer events from [`crate::SceneView`]) and the SAME type can be
//! mounted in the regular widget tree when arena residency is wanted.
//! As CANVAS CONTENT inside a [`crate::SceneView`], however, nodes do
//! NOT enter the per-window `WidgetArena`: the view owns their canvas walks.
//! Associate native controls through [`crate::SceneView::with_widget_nodes`]
//! when a semantic object needs child focus, editing or IME. Those controls
//! enter the ordinary widget tree and share the scene's declared transforms.

use openapp_geo::space::{Local, Point, Rect};
use openapp_geo::Affine;
use openapp_widget::Widget;

/// Extension trait: a [`Widget`] that participates in a [`crate::SceneView`]
/// as a 2D scene-graph node.
///
/// Implementors provide their bounds (in scene-graph local coordinates),
/// optional custom hit-test, optional Z order, and an optional per-node
/// affine transform composed on top of the viewport transform.
///
/// # Defaults
///
/// - [`Self::scene_hit_test`] — axis-aligned containment against
///   [`Self::scene_bounds`]. Override for non-rectangular nodes (a
///   circle node, a path-based node, etc.).
/// - [`Self::z_index`] — `0`. Override to control paint + hit-test
///   ordering (higher z paints on top and hit-tests first).
/// - [`Self::scene_transform`] — [`Affine::IDENTITY`]. Override to
///   apply a per-node rotation / scale / translation in scene-local
///   coordinates (composed on top of the viewport transform by
///   [`crate::SceneView`]).
///
/// # Same widget protocol, canvas-owned lifecycle
///
/// `SceneNode` extends `Widget`, so a node speaks the standard widget
/// surfaces. [`crate::SceneView`] delivers inverse-transformed pointer events
/// through [`Self::handle_scene`] as `UiEvent<Local>`; `Widget::handle` remains
/// the committed-coordinate entry for ordinary mounted widgets. Canvas drawing
/// uses `paint_scene` in its typed local context; mounted drawing keeps the ordinary committed
/// `Renderable::paint` entry. As canvas content the node does NOT
/// enter the `WidgetArena`; optional widget content has its own keyed subtree.
///
/// # Why an extension trait, not a parallel surface
///
/// One trait keeps a node type dual-use: pushed into a `SceneView` as
/// canvas content, or mounted directly in the widget tree (via its own
/// `register_children`) when first-class focus / IME / a11y is wanted
/// — same type, no parallel widget-like hierarchy to maintain.
///
/// # Example
///
/// ```
/// use openapp_geo::{Affine, Size, WidgetId};
/// use openapp_geo::space::{Local, Committed, Point, Rect};
/// use openapp_paint::{Color, Paint};
/// use openapp_platform::{EventResult, UiEvent};
/// use openapp_scene::SceneNode;
/// use openapp_widget::{
///     EventCtx, IntrinsicSize, MeasureCtx, PaintCtx, Renderable, Widget,
/// };
///
/// /// A simple colored-rectangle scene node.
/// pub struct Box2D {
///     bounds: Rect<Local>,
///     geometry: openapp_widget::GeometryBounds,
///     color: Color,
/// }
///
/// impl Renderable for Box2D {
///     fn paint(&self, ctx: &mut PaintCtx<'_>, _bounds: Rect<Committed>) {
///         ctx.with_local_ctx(&self.geometry, |local| self.paint_scene(local, self.bounds));
///     }
/// }
/// impl Widget for Box2D {
///     fn intrinsic_size(&self, _: &MeasureCtx<'_>) -> Option<IntrinsicSize> {
///         Some(IntrinsicSize::new(self.bounds.size))
///     }
///     fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
///         Some(openapp_widget::GeometryMount::bounds(&self.geometry))
///     }
///     fn style_properties(&self) -> Option<&openapp_widget::StyleProps> { None }
///     fn handle(&self, _ctx: &mut EventCtx<'_>, _ev: &UiEvent<Committed>) -> EventResult {
///         EventResult::Ignored
///     }
/// }
/// impl SceneNode for Box2D {
///     fn paint_scene(&self, ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, _bounds: Rect<Local>) {
///         ctx.painter.fill_rect(self.bounds, &Paint::Solid(self.color));
///     }
///     fn scene_bounds(&self) -> Rect<Local> { self.bounds }
/// }
/// ```
///
/// User-implementable: required `paint_scene`, `scene_bounds`; every other item has a default.
pub trait SceneNode: Widget {
    /// Opt into keyboard navigation and synthetic accessibility publication.
    /// Keep the ID unique and immutable for this object's lifetime. All semantic
    /// objects remain published even when painting is culled offscreen.
    fn scene_semantics(&self) -> Option<crate::SceneNodeSemantics> {
        None
    }

    /// Activate this object from Enter/Space or an accessibility click. The host
    /// has already focused and revealed it. Implement the same model command as
    /// pointer activation; no synthetic pointer events are sent.
    fn activate_scene(&self, _ctx: &mut openapp_widget::EventCtx<'_>) {}

    /// Draw in the host-owner-checked scene-local canvas. The host installs
    /// its origin, viewport, and node transform; retain nonzero scene bounds.
    fn paint_scene(&self, ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, bounds: Rect<Local>);

    /// Handle a scene pointer event in the same node-local coordinates as
    /// [`Self::scene_hit_test`] and [`Self::paint_scene`]. The host's viewport
    /// and this node's transform have already been inverted. `EventCtx` still
    /// belongs to the host widget; its committed/window conversions do not
    /// apply to these local positions. Returning `Handled` for a press takes
    /// the host runtime gesture hold through its matching release. Implement
    /// [`Widget::cancel_pointer_gesture`] to retire node state on cancellation,
    /// focus loss, removal or a superseding press. Default: ignore the event.
    fn handle_scene(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_platform::UiEvent<Local>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }

    /// Bounding rectangle of this node in **scene-local** coordinates.
    ///
    /// Scene-local: relative to the origin of the scene-graph
    /// coordinate system, NOT the parent [`crate::SceneView`]'s
    /// pixel coordinates. The SceneView composes the viewport
    /// transform (pan + zoom) on top of these bounds at paint and
    /// hit-test time.
    fn scene_bounds(&self) -> Rect<Local>;

    /// What a fit of the view shows of this node, in the coordinates of
    /// [`Self::scene_bounds`]. It must not depend on where the view is: a fit
    /// moves the view, and would then have something else to fit. `None` for a
    /// node whose place follows the view, such as a ruler along its edge.
    #[doc(hidden)]
    fn scene_fit_bounds(&self) -> Option<Rect<Local>> {
        Some(self.scene_bounds())
    }

    /// Hit-test a point in **node-local** coordinates (i.e. AFTER the
    /// inverse of [`Self::scene_transform`] has been applied to the
    /// scene-local point).
    ///
    /// Default: axis-aligned containment against [`Self::scene_bounds`].
    /// Non-rectangular nodes override.
    fn scene_hit_test(&self, point: Point<Local>) -> bool {
        self.scene_bounds().contains(point)
    }

    /// Z order. Higher values paint on top of lower values and
    /// hit-test first.
    ///
    /// Default: `0`. The [`crate::SceneView`] uses a stable sort
    /// keyed by this value; nodes with identical `z_index` preserve
    /// their insertion order (paint AND hit-test walk the SAME sorted
    /// permutation in reversed directions).
    fn z_index(&self) -> i32 {
        0
    }

    /// Per-node affine transform in **scene-local** coordinates.
    ///
    /// Default: [`Affine::IDENTITY`]. Override to apply a per-node
    /// rotation / scale / translation. The [`crate::SceneView`]
    /// composes this transform on top of the viewport transform at
    /// paint time and inverts it (along with the viewport transform)
    /// at hit-test time so a click on a rotated node still routes
    /// to that node's [`Self::scene_hit_test`].
    fn scene_transform(&self) -> Affine {
        Affine::IDENTITY
    }
}
