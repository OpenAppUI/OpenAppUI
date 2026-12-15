//! Painter-independent inputs for prepared interaction geometry.

use crate::WidgetInternals;
#[cfg(test)]
use std::cell::Cell;
use std::{cell::RefCell, rc::Rc};

use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{LayoutDirection, Rect, WidgetId};
use openapp_signals::ReadSignal;
use openapp_style::{ComputedStyle, Theme};

use crate::WidgetArena;

/// Common preparation context. No painter is available: preparing geometry
/// cannot depend on emitting pixels. The runtime supplies the same cascaded
/// style and application theme that painting consumes.
pub struct GeometryCtx<'a> {
    pub(crate) detached_allocation: Option<&'a SpaceRect<Committed>>,
    pub(crate) inherited_frame: Option<&'a crate::Frame<'a>>,
    /// Borrowed owner-bound publication; absent only in explicit detached preparation.
    pub committed_bounds: Option<crate::Frame<'a>>,
    /// Receiving native window viewport, including its logical origin.
    pub viewport: Rect,
    /// Cascaded generic style for the current node.
    pub theme: &'a ComputedStyle,
    /// Application theme, including any enclosing theme scope.
    pub app_theme: &'a Theme,
    /// Mounted node metadata and pseudo-state sidecars.
    pub arena: &'a WidgetArena,
    /// Identity of the node being prepared.
    pub(crate) widget_id: WidgetId,
    /// Window device scale factor.
    pub scale_factor: f32,
    /// Resolved window layout direction.
    pub direction: LayoutDirection,
}

/// The single canonical diagnostic for an interaction-geometry read that
/// reached a widget before its geometry was prepared. Shared by every loud
/// guard ([`assert_geometry_prepared`] and [`GeometryBounds::require_prepared`])
/// so the framework speaks with ONE voice: a paint or hit-test that observes an
/// unprepared prepared-geometry cache is a bug, not a silent origin-zero.
pub const UNPREPARED_GEOMETRY_MSG: &str =
    "geometry queried before preparation; call prepare_geometry or use the testkit's prepare helper";

/// **The framework-wide loud guard for a "must be prepared" geometry read.**
///
/// The runtime prepares every widget's interaction geometry (segment, tab
/// and option bands, menu and list row metrics, committed bounds) in its
/// preparation pass, after layout and before input and paint, so a mounted
/// widget's prepared caches are never observed empty. Only a detached test
/// fixture that paints or hit-tests a widget WITHOUT preparing it first can
/// reach a prepared-geometry read while the cache is still empty.
///
/// Pass whether the prepared cache is present: in DEBUG a `false` panics with
/// [`UNPREPARED_GEOMETRY_MSG`]; in RELEASE it is a no-op (production always
/// prepares first, so the guard adds no production panic path).
/// `#[track_caller]` points the panic at the querying widget, not this shim.
///
/// The prepared reads themselves surface `Option`, and the many background
/// readers that legitimately tolerate an unmounted `None` keep doing so;
/// loudness is OPT-IN at the specific "I require prepared geometry" read
/// sites (a widget's paint band read, its interaction hit-test), which this
/// guard and [`GeometryBounds::require_prepared`] express.
#[track_caller]
#[inline]
pub fn assert_geometry_prepared(prepared: bool) {
    debug_assert!(prepared, "{UNPREPARED_GEOMETRY_MSG}");
}

/// Shared read-only binding to the runtime's authoritative committed bounds.
/// Stores a handle, never a second rectangle. Clones (e.g. caret callbacks)
/// observe the same binding. Unmounted/unlaid-out nodes have no rectangle.
///
/// The handle is a [`MountBound`](crate::MountBound): a widget
/// mints effects before it is mounted (a menu's anchor bridge), and the
/// runtime binds the handle later. A tracking read of an UNBOUND handle
/// subscribes to the bind, so the effect re-runs when the handle binds and
/// from then on tracks the bounds — no read of this handle is ever a dead end.
#[derive(Clone, Default)]
pub struct GeometryBounds {
    source: crate::MountBound<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>,
    binding: Rc<RefCell<Option<crate::GeometryBinding>>>,
}

impl GeometryBounds {
    pub(crate) fn popup_owner(&self) -> Option<crate::geometry_mount::GeometryOwner> {
        self.source.track_binding();
        self.binding.borrow().as_ref()?.owner.clone()
    }

    /// Connect this handle to the mounted runtime's read-only bounds source.
    /// Re-runs every tracking reader of this handle (see the type docs).
    #[track_caller]
    pub fn bind(
        &self,
        source: ReadSignal<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>,
    ) {
        self.bind_geometry(source.into());
    }

    pub(crate) fn paint_binding(&self) -> Option<crate::GeometryBinding> {
        self.source.track_binding();
        self.binding.borrow().clone()
    }

    pub(crate) fn bind_geometry(&self, binding: crate::GeometryBinding) {
        // Install metadata before notifying existing bounds/bind readers.
        debug_assert!(
            !self.source.is_bound(),
            "geometry bound twice while mounted"
        );
        let source = binding.bounds.clone();
        *self.binding.borrow_mut() = Some(binding);
        self.source.bind(source);
    }

    /// The live resolved direction, tracking the canonical source and the
    /// existing mount binding notification. No rectangle read is subscribed.
    pub fn direction(&self) -> Option<LayoutDirection> {
        self.source.track_binding();
        let binding = self.binding.borrow().clone();
        binding.map(|binding| binding.direction.get())
    }

    /// Read the canonical node cascade publication. A not-yet-resolved or
    /// retired binding returns None; derived geometry must wait for its inputs.
    pub fn style(&self) -> Option<ComputedStyle> {
        self.source.track_binding();
        let binding = self.binding.borrow().clone()?;
        binding.style.get().map(|publication| publication.style)
    }

    /// The app theme from the same canonical cascade publication as style().
    pub fn app_theme(&self) -> Option<Rc<Theme>> {
        self.source.track_binding();
        let binding = self.binding.borrow().clone()?;
        binding.style.get()?.app_theme
    }

    /// Track the existing arena-owned pseudo source, decoded. Its lazy
    /// promotion is requested only by geometry consumers that actually depend
    /// on state.
    pub fn pseudo_state(&self) -> Option<crate::PseudoStateRead> {
        self.source.track_binding();
        let binding = self.binding.borrow().clone()?;
        (binding.pseudo)().map(|source| crate::PseudoStateRead::decode(source.get()))
    }

    /// Convert a point from its declared receiving window to this handle's
    /// local coordinates, through the current borrowed recipient frame.
    ///
    /// A foreign window, node, bounds store, stale frame, absent binding or
    /// singular transform returns `None`. Detached fixtures cannot claim a
    /// mounted window frame. Inline bounds projections retain the recipient
    /// identity while subtracting their own current derived origin once.
    ///
    /// A point already localized by dispatch cannot enter the window door again:
    /// ```compile_fail
    /// use openapp_geo::space::{Point, Committed};
    /// fn double_conversion(bounds: &openapp_widget::GeometryBounds,
    ///     frame: &openapp_widget::Frame<'_>, window: openapp_platform::WindowId,
    ///     point: Point<Committed>) {
    ///     bounds.window_to_local(frame, window, point);
    /// }
    /// ```
    pub fn window_to_local(
        &self,
        frame: &crate::Frame<'_>,
        window: openapp_platform::WindowId,
        point: openapp_geo::space::Point<openapp_geo::space::Window>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        self.source.track_binding();
        let binding = self.binding.borrow().clone()?;
        if !frame.accepts_geometry_owner(binding.owner.as_ref()?, window) {
            return None;
        }
        let bounds = binding.bounds.get()?;
        frame.window_to_local_at(
            point,
            openapp_geo::space::Point::new(bounds.origin.x, bounds.origin.y),
        )
    }

    /// Disconnect on removal of the mounted node (see [`crate::MountBound`]).
    pub(crate) fn unbind(&self) {
        self.binding.borrow_mut().take();
        self.source.unbind();
    }

    /// Whether a source is bound. Untracked.
    pub fn is_bound(&self) -> bool {
        self.source.is_bound()
    }

    /// Read current bounds, tracking the caller when a reactive context is
    /// active — the bind (while unbound) and the bounds (once bound).
    pub fn get(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        self.source.get().flatten()
    }

    /// Current local rectangle (origin zero), tracking the canonical bounds.
    pub fn local(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        self.get().map(|bounds| {
            openapp_geo::space::Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height)
        })
    }

    /// Current local rectangle without subscribing.
    pub fn local_peek(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        self.peek().map(|bounds| {
            openapp_geo::space::Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height)
        })
    }

    /// Read current bounds without adding a dependency.
    pub fn peek(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        self.source.peek().flatten()
    }

    /// Localize the committed position delivered by Widget::handle once.
    /// An unprepared read follows the existing loud geometry guard.
    ///
    /// ```compile_fail
    /// use openapp_geo::space::{Local, Point};
    /// fn twice(bounds: &openapp_widget::GeometryBounds, already_local: Point<Local>) {
    ///     bounds.to_local(already_local);
    /// }
    /// ```
    pub fn to_local(
        &self,
        pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> openapp_geo::space::Point<openapp_geo::space::Local> {
        let bounds = self.require_prepared();
        crate::frame::committed_to_local(pos, bounds.origin)
    }

    /// Localize a committed subrectangle through this owner's canonical origin.
    /// Size is unchanged; an unprepared owner follows the normal loud guard.
    ///
    /// ```compile_fail
    /// use openapp_geo::space::{Local, Rect};
    /// fn twice(owner: &openapp_widget::GeometryBounds, rect: Rect<Local>) {
    ///     owner.to_local_rect(rect);
    /// }
    /// ```
    pub fn to_local_rect(
        &self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        crate::frame::committed_rect_to_local(rect, self.require_prepared().origin)
    }

    /// Lift a local point into this node's committed coordinates once.
    ///
    /// Unprepared bounds (no geometry pass has published them yet) fail a
    /// debug assertion, like every prepared-geometry read; release builds
    /// read origin-zero bounds.
    #[track_caller]
    pub fn to_committed(
        &self,
        pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
        let bounds = self.require_prepared_tracked();
        crate::frame::local_to_committed(pos, bounds.origin)
    }

    /// Place local ink with a paint-only displacement of the owner's origin.
    /// Offset is applied before adding local geometry, preserving animation math.
    ///
    /// Unprepared bounds (no geometry pass has published them yet) fail a
    /// debug assertion, like every prepared-geometry read; release builds
    /// read origin-zero bounds.
    #[track_caller]
    pub fn to_committed_rect_with_offset(
        &self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
        dx: f32,
        dy: f32,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        let bounds = self.require_prepared_tracked();
        crate::frame::local_rect_to_committed(rect, bounds.origin, dx, dy)
    }

    /// Place an already direction-mapped rectangle at this owner's origin.
    ///
    /// Unprepared bounds (no geometry pass has published them yet) fail a
    /// debug assertion, like every prepared-geometry read; release builds
    /// read origin-zero bounds.
    #[track_caller]
    pub fn to_committed_visual_rect(
        &self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Visual>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        let bounds = self.require_prepared_tracked();
        crate::frame::visual_rect_to_committed(rect, bounds.origin)
    }

    /// Test a physical local pointer against already direction-mapped artwork.
    /// Both are relative to this owner; the pointer must not be reflected again.
    ///
    /// Unprepared bounds (no geometry pass has published them yet) fail a
    /// debug assertion, like every prepared-geometry read; release builds
    /// read origin-zero bounds.
    #[track_caller]
    pub fn visual_contains(
        &self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Visual>,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> bool {
        let _ = self.require_prepared_tracked();
        point.x >= rect.origin.x
            && point.y >= rect.origin.y
            && point.x < rect.origin.x + rect.size.width
            && point.y < rect.origin.y + rect.size.height
    }

    /// Lift local coordinates through the same owner-validated borrowed frame.
    pub fn to_window(
        &self,
        frame: &crate::Frame<'_>,
        pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Window>> {
        self.source.track_binding();
        let binding = self.binding.borrow().clone()?;
        let owner = binding.owner.as_ref()?;
        if !frame.accepts_geometry_owner(owner, owner.window) {
            return None;
        }
        let bounds = binding.bounds.get()?;
        frame.local_to_window_at(
            pos,
            openapp_geo::space::Point::new(bounds.origin.x, bounds.origin.y),
        )
    }

    /// Reflect a local rectangle within an explicit local subregion using the
    /// frame's live direction. Content/track padding retains its own mirror box.
    /// This preserves the old visual_x arithmetic and never clamps coordinates.
    ///
    /// Unprepared bounds (no geometry pass has published them yet) fail a
    /// debug assertion, like every prepared-geometry read; release builds
    /// read origin-zero bounds.
    #[track_caller]
    pub fn visual(
        &self,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
        let direction = match self.direction() {
            Some(direction) => direction,
            None => {
                assert_geometry_prepared(false);
                LayoutDirection::Ltr
            }
        };
        direction.visual(bounds, rect)
    }

    /// Own the event after the committed-to-local crossing. Non-spatial payloads
    /// are cloned explicitly: borrowing `UiEvent<Committed>` as `UiEvent<Local>` is
    /// not a valid optimization across distinct types.
    ///
    /// ```compile_fail
    /// fn double_localize(bounds: &openapp_widget::GeometryBounds,
    ///     event: &openapp_platform::UiEvent<openapp_geo::space::Local>) {
    ///     bounds.localize(event);
    /// }
    /// ```
    pub fn localize(
        &self,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::UiEvent<openapp_geo::space::Local> {
        crate::event_projection::map_positions(event, |pos| self.to_local(pos))
    }

    /// Read the committed bounds of a widget that MUST have been prepared —
    /// the interaction hit-test / paint origin of a widget whose prepared
    /// geometry the caller is about to consume. In DEBUG an unprepared read
    /// (source unbound, or bound but not yet laid out) panics loudly via
    /// [`assert_geometry_prepared`]; in RELEASE it degrades to the origin-zero
    /// rectangle production never reaches (the mounted runtime always binds
    /// committed bounds before it dispatches). This REPLACES the silent
    /// `peek().unwrap_or_else(|| cached_bounds.get())` / `.unwrap_or_default()`
    /// fallbacks: an unprepared detached fixture is now loud, not quiet.
    #[track_caller]
    pub fn require_prepared(&self) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        Self::prepared_or_zero(self.peek())
    }

    /// [`Self::require_prepared`] through the TRACKING read (the conversion
    /// methods subscribe their reactive caller to the bounds).
    #[track_caller]
    fn require_prepared_tracked(&self) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        Self::prepared_or_zero(self.get())
    }

    /// The one voice: debug panic with [`UNPREPARED_GEOMETRY_MSG`], release
    /// origin-zero.
    #[track_caller]
    fn prepared_or_zero(
        bounds: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        match bounds {
            Some(bounds) => bounds,
            None => {
                assert_geometry_prepared(false);
                openapp_geo::space::Rect::default()
            }
        }
    }
}

impl<'a> GeometryCtx<'a> {
    /// The scroll offset a widget that paints its content in bands places
    /// it by; see [`crate::PaintCtx::band_offset`]. It is on the device
    /// pixel grid and never below zero.
    #[must_use]
    pub fn band_offset(
        &self,
        controller: &crate::ScrollController,
    ) -> openapp_geo::space::Point<openapp_geo::space::Content> {
        let offset = self
            .arena
            .scoped_scroll_read(self.widget_id, &controller.offset_signal());
        crate::arena::ScrollBand::snapped(offset, self.scale_factor)
    }

    /// This geometry pass's own canonical widget identity.
    pub fn widget_id(&self) -> WidgetId {
        self.widget_id
    }

    /// Read a participating direct child's canonical committed allocation.
    /// `GeometryMount::observe_child` guarantees a reactive canonical entry;
    /// a child with its own bounds consumer may already have one. The tracked
    /// read schedules preparation and invalidates its key when allocation changes.
    /// Detached contexts have no mounted children.
    /// A live participating child without a publication is an error.
    pub fn child_bounds(&self, child: WidgetId) -> Option<SpaceRect<Committed>> {
        let frame = self.committed_bounds.as_ref()?;
        frame.assert_recipient(self.arena, self.widget_id);
        frame.child_bounds(child)
    }

    /// Construct painter-independent inputs for an explicit detached preparation.
    /// This alone grants no allocation frame; prepare_detached supplies its
    /// actual clamped allocation for the duration of the widget callback.
    pub fn new_detached(
        theme: &'a ComputedStyle,
        app_theme: &'a Theme,
        arena: &'a WidgetArena,
        widget_id: WidgetId,
        viewport: Rect,
        scale_factor: f32,
        direction: LayoutDirection,
    ) -> Self {
        Self {
            detached_allocation: None,
            inherited_frame: None,
            committed_bounds: None,
            viewport,
            theme,
            app_theme,
            arena,
            widget_id,
            scale_factor,
            direction,
        }
    }

    /// Override only the preparation cascade while borrowing the same allocation
    /// and visibility publication. Used by inline row ink without cloning Frame.
    pub fn with_style<'scope>(&'scope self, theme: &'scope ComputedStyle) -> GeometryCtx<'scope> {
        GeometryCtx {
            detached_allocation: self.detached_allocation,
            inherited_frame: self.committed_bounds.as_ref().or(self.inherited_frame),
            committed_bounds: None,
            viewport: self.viewport,
            theme,
            app_theme: self.app_theme,
            arena: self.arena,
            widget_id: self.widget_id,
            scale_factor: self.scale_factor,
            direction: self.direction,
        }
    }

    /// Borrow this transient preparation's actual allocation. It has no window
    /// identity, painter or registered-node capability.
    pub fn detached_frame(&self) -> Option<DetachedGeometryFrame<'_>> {
        self.detached_allocation
            .map(|allocation| DetachedGeometryFrame { allocation })
    }

    /// Conservative visible rectangle in this recipient's committed coordinate
    /// space, clipped by the window and every published ancestor clip. Rounded
    /// and transformed clips use their bounding rectangle for virtualization;
    /// the painter still applies their exact shape.
    pub fn visible_rect(&self, rect: SpaceRect<Committed>) -> Option<SpaceRect<Committed>> {
        let Some(frame) = self.committed_bounds.as_ref().or(self.inherited_frame) else {
            // Explicit detached preparation uses the fixture's identity canvas:
            // no mounted Mapping chain exists. Clip numerically at that boundary,
            // keeping the output in the fixture's committed drawing coordinates.
            if rect.size.width <= 0.0
                || rect.size.height <= 0.0
                || self.viewport.size.width <= 0.0
                || self.viewport.size.height <= 0.0
                || !(rect.origin.x < self.viewport.origin.x + self.viewport.size.width
                    && self.viewport.origin.x < rect.origin.x + rect.size.width
                    && rect.origin.y < self.viewport.origin.y + self.viewport.size.height
                    && self.viewport.origin.y < rect.origin.y + rect.size.height)
            {
                return None;
            }
            let left = rect.origin.x.max(self.viewport.origin.x);
            let top = rect.origin.y.max(self.viewport.origin.y);
            let right = (rect.origin.x + rect.size.width)
                .min(self.viewport.origin.x + self.viewport.size.width);
            let bottom = (rect.origin.y + rect.size.height)
                .min(self.viewport.origin.y + self.viewport.size.height);
            return (right > left && bottom > top)
                .then(|| SpaceRect::new(left, top, right - left, bottom - top));
        };
        frame.assert_recipient(self.arena, self.widget_id);
        frame.content_of(self.viewport, rect)
    }

    /// Prepare one leaf at an explicit allocation through its ordinary geometry
    /// hook. No child traversal, layout solve or drawing occurs here.
    pub fn prepare_detached(&self, widget: &dyn crate::Widget, bounds: SpaceRect<Committed>) {
        let scope = widget.theme_scope();
        let parent = scope.as_ref().map(|s| &s.root).unwrap_or(self.theme);
        let style = crate::styled::cascade_node_font(
            widget,
            parent,
            crate::styled::StyleRead::Paint,
            false,
        );
        let ctx = GeometryCtx {
            detached_allocation: Some(&bounds),
            inherited_frame: self.committed_bounds.as_ref().or(self.inherited_frame),
            committed_bounds: None,
            viewport: self.viewport,
            theme: &style,
            app_theme: scope
                .as_ref()
                .map(|s| s.theme.as_ref())
                .unwrap_or(self.app_theme),
            arena: self.arena,
            widget_id: self.widget_id,
            scale_factor: self.scale_factor,
            direction: self.direction,
        };
        // Card `w5-14b` — the detached preparation of an ARENA node (the
        // widget IS the node at `widget_id`, not a nested detached child
        // sharing its id) commits the node's declared scroll viewport first,
        // exactly as the runtime's walk does before the widget's preparation.
        let is_node = self.arena.get(self.widget_id).is_some_and(|node| {
            std::ptr::addr_eq(
                node as *const dyn crate::Widget,
                widget as *const dyn crate::Widget,
            )
        });
        if is_node {
            if let Some(viewport) = self.arena.scroll_viewport_for(self.widget_id) {
                viewport.commit(&ctx, bounds);
            }
        }
        widget.prepare_geometry(&ctx, bounds);
    }
}

/// One authoritative prepared output for either a mounted reactive widget or a
/// transient widget. Transient preparation allocates no signal or arena node.
/// The two modes are exclusive: detached preparation never replaces a mounted
/// read-only derived source with a separately writable copy.
///
/// The mounted source is a [`MountBound`](crate::MountBound):
/// a tracking read made before mount subscribes to the bind, so an effect over
/// the prepared output re-runs when the runtime binds it.
pub struct PreparedGeometry<T: Clone + 'static> {
    reactive: crate::MountBound<Option<T>>,
    detached: RefCell<Option<T>>,
}

impl<T: Clone + 'static> Default for PreparedGeometry<T> {
    fn default() -> Self {
        Self {
            reactive: crate::MountBound::new(),
            detached: RefCell::new(None),
        }
    }
}

impl<T: Clone + 'static> PreparedGeometry<T> {
    /// Install the mounted widget's authoritative read-only derived output.
    /// A transient output published before the bind is dropped: the mounted
    /// source replaces it, as the modes are exclusive.
    #[track_caller]
    pub fn bind(&self, source: ReadSignal<Option<T>>) {
        self.detached.borrow_mut().take();
        self.reactive.bind(source);
    }

    /// Disconnect on removal of the mounted node (see [`crate::MountBound`]).
    pub(crate) fn unbind(&self) {
        self.reactive.unbind();
    }

    /// Whether this output is supplied by a mounted reactive derivation.
    pub fn is_reactive(&self) -> bool {
        self.reactive.is_bound()
    }

    /// Publish a transient output. A mounted reactive source is never replaced.
    pub fn set_detached(&self, value: T) {
        if !self.is_reactive() {
            *self.detached.borrow_mut() = Some(value);
        }
    }

    /// Read the prepared output and track its reactive dependencies — the
    /// bind while unmounted, the derived source once mounted.
    pub fn get(&self) -> Option<T> {
        match self.reactive.get() {
            Some(mounted) => mounted,
            None => self.detached.borrow().clone(),
        }
    }

    /// Read the prepared output without subscribing the current computation.
    pub fn peek(&self) -> Option<T> {
        match self.reactive.peek() {
            Some(mounted) => mounted,
            None => self.detached.borrow().clone(),
        }
    }
}

/// A transient fragment's borrowed allocation during explicit preparation.
/// It cannot be retained beyond its context or used for native-window input.
///
/// The allocation cannot be forged by a caller:
/// ```compile_fail
/// use openapp_geo::space::{Committed, Rect};
/// use openapp_widget::DetachedGeometryFrame;
/// let allocation = Rect::<Committed>::new(10.0,20.0,30.0,40.0);
/// let frame = DetachedGeometryFrame { allocation: &allocation };
/// ```
/// A borrowed preparation frame cannot escape its context:
/// ```compile_fail
/// use openapp_widget::{DetachedGeometryFrame, GeometryCtx};
/// fn escape(ctx: &GeometryCtx<'_>) -> DetachedGeometryFrame<'static> {
///     ctx.detached_frame().unwrap()
/// }
/// ```
/// Native-window rectangles cannot enter the local-allocation crossing:
/// ```compile_fail
/// use openapp_geo::space::{Rect, Window};
/// use openapp_widget::DetachedGeometryFrame;
/// fn wrong_space(frame: &DetachedGeometryFrame<'_>, rect: Rect<Window>) {
///     frame.to_committed_rect(rect);
/// }
/// ```
pub struct DetachedGeometryFrame<'scope> {
    allocation: &'scope SpaceRect<Committed>,
}
impl DetachedGeometryFrame<'_> {
    /// Actual local extent of the clamped fragment allocation.
    pub fn local(&self) -> SpaceRect<openapp_geo::space::Local> {
        SpaceRect::new(
            0.0,
            0.0,
            self.allocation.size.width,
            self.allocation.size.height,
        )
    }
    /// Invert the exact allocation before direction mapping child geometry.
    pub fn to_local_rect(
        &self,
        rect: SpaceRect<Committed>,
    ) -> SpaceRect<openapp_geo::space::Local> {
        crate::frame::committed_rect_to_local(rect, self.allocation.origin)
    }
    /// Lift a prepared local child allocation without a second layout solve.
    pub fn to_committed_rect(
        &self,
        rect: SpaceRect<openapp_geo::space::Local>,
    ) -> SpaceRect<Committed> {
        crate::frame::local_rect_to_committed(rect, self.allocation.origin, 0.0, 0.0)
    }
    /// Lift an already reflected child allocation using the same origin.
    pub fn to_committed_visual_rect(
        &self,
        rect: SpaceRect<openapp_geo::space::Visual>,
    ) -> SpaceRect<Committed> {
        crate::frame::visual_rect_to_committed(rect, self.allocation.origin)
    }
}

#[cfg(test)]
mod borrowed_preparation_frame_controls {
    use super::*;
    use crate::{PaintCtx, Renderable, Widget};
    use openapp_geo::space::{Local, Rect as TypedRect};

    struct AllocationProbe {
        depth: usize,
        seen: Rc<RefCell<Vec<SpaceRect<Committed>>>>,
    }
    impl Renderable for AllocationProbe {
        fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {
            panic!("preparation does not draw");
        }
    }
    impl Widget for AllocationProbe {
        // Heat 3 / U5-1 c — its box is its declared `layout_style` size; the door adds no content.
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(openapp_geo::Size::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn layout_style(&self) -> crate::LayoutStyle {
            let size = if self.depth == 0 {
                (80.0, 50.0)
            } else {
                (1.0, 1.0)
            };
            crate::LayoutStyle {
                width: Some(openapp_style::Dimension::Px(size.0)),
                height: Some(openapp_style::Dimension::Px(size.1)),
                ..Default::default()
            }
        }
        fn prepare_geometry(&self, ctx: &GeometryCtx<'_>, bounds: SpaceRect<Committed>) {
            assert!(
                ctx.committed_bounds.is_none(),
                "transient allocation is not a registered recipient"
            );
            let frame = ctx.detached_frame().expect("actual preparation allocation");
            assert_eq!(frame.to_committed_rect(frame.local()), bounds);
            assert_eq!(frame.to_local_rect(bounds), frame.local());
            let piece = TypedRect::<Local>::new(5.0, 7.0, 10.0, 11.0);
            assert_eq!(
                frame.to_committed_visual_rect(LayoutDirection::Rtl.visual(frame.local(), piece)),
                SpaceRect::new(
                    bounds.origin.x + bounds.size.width - 5.0 - 10.0,
                    bounds.origin.y + 7.0,
                    10.0,
                    11.0
                )
            );
            // Neither the host's box nor this fragment allocation is a clip.
            // Only the actual published ancestor clip and native viewport apply.
            assert_eq!(
                ctx.visible_rect(SpaceRect::new(0.0, 0.0, 160.0, 120.0)),
                Some(SpaceRect::new(0.0, 0.0, 90.0, 70.0))
            );
            self.seen.borrow_mut().push(bounds);
            let mut style = ctx.theme.clone();
            style.font_size = 29.0;
            let styled = ctx.with_style(&style);
            assert_eq!(
                styled
                    .detached_frame()
                    .unwrap()
                    .to_committed_rect(frame.local()),
                bounds
            );
            assert_eq!(
                styled.visible_rect(SpaceRect::new(0.0, 0.0, 160.0, 120.0)),
                Some(SpaceRect::new(0.0, 0.0, 90.0, 70.0))
            );
            if self.depth == 0 {
                let child = AllocationProbe {
                    depth: 1,
                    seen: self.seen.clone(),
                };
                let child_bounds =
                    frame.to_committed_rect(TypedRect::<Local>::new(-20.0, -30.0, 60.0, 80.0));
                styled.prepare_detached(&child, child_bounds);
                assert_eq!(
                    frame.to_committed_rect(frame.local()),
                    bounds,
                    "nested preparation cannot replace the parent's allocation"
                );
            }
        }
    }
    struct Host {
        child: Option<WidgetId>,
        clip: bool,
    }
    impl Renderable for Host {
        fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
    }
    impl Widget for Host {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn children(&self, ids: &mut Vec<WidgetId>) {
            ids.extend(self.child);
        }
        fn mapping(&self) -> crate::Mapping {
            crate::Mapping::new().clip(
                self.clip
                    .then(|| crate::ChildClip::square(SpaceRect::new(0.0, 0.0, 90.0, 70.0))),
            )
        }
    }
    #[test]
    fn initially_hidden_child_keeps_its_canonical_observation_through_reveals() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            let child = arena
                .insert(Box::new(Host {
                    child: None,
                    clip: false,
                }))
                .0;
            let root = arena
                .insert(Box::new(Host {
                    child: Some(child),
                    clip: false,
                }))
                .0;
            let arena = Rc::new(arena);
            arena.record_hidden(root, child, true);
            let mut bounds = crate::WidgetBounds::new();
            bounds.observe(child);
            let bounds = Rc::new(RefCell::new(bounds));
            let seen = Rc::new(Cell::new(None));
            let runs = Rc::new(Cell::new(0));
            let (a, b, s, n) = (arena.clone(), bounds.clone(), seen.clone(), runs.clone());
            let _reader = openapp_signals::guarded_root_effect(move || {
                n.set(n.get() + 1);
                s.set(crate::frame::direct_child_bounds(
                    &a,
                    &b.borrow(),
                    root,
                    child,
                    true,
                ));
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(seen.get(), None);
            let rect = SpaceRect::new(36.0, 46.0, 140.0, 32.0);
            for hidden in [false, true, false] {
                let before = runs.get();
                arena.record_hidden(root, child, hidden);
                // Structural hiding publishes a zero allocation; reveal publishes
                // the real solve. The hidden bit itself is not a signal source.
                let allocation = if hidden {
                    SpaceRect::new(0.0, 0.0, 0.0, 0.0)
                } else {
                    rect
                };
                bounds.borrow_mut().insert(child, allocation);
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    runs.get(),
                    before + 1,
                    "each actual allocation change wakes its existing reader"
                );
                assert_eq!(seen.get(), if hidden { None } else { Some(rect) });
            }
            let before = runs.get();
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                runs.get(),
                before,
                "idle flush does not reevaluate child geometry"
            );
        });
    }
    #[test]
    fn child_observation_rejects_unpublished_and_unrelated_children() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(41002);
            let child = arena
                .insert(Box::new(Host {
                    child: None,
                    clip: false,
                }))
                .0;
            let other = arena
                .insert(Box::new(Host {
                    child: None,
                    clip: false,
                }))
                .0;
            let root = arena
                .insert(Box::new(Host {
                    child: Some(child),
                    clip: false,
                }))
                .0;
            let mut bounds = crate::WidgetBounds::new();
            bounds.insert(root, SpaceRect::new(30.0, 40.0, 200.0, 100.0));
            let source = bounds.observe(child);
            arena.mappings.publish(&arena, &bounds);
            let frame = crate::Frame::for_geometry(&arena, &bounds, root).unwrap();
            assert!(
                std::panic::catch_unwind(
                    std::panic::AssertUnwindSafe(|| frame.child_bounds(child))
                )
                .is_err(),
                "a live participating child must never fall back to its owner allocation"
            );
            assert!(
                std::panic::catch_unwind(
                    std::panic::AssertUnwindSafe(|| frame.child_bounds(other))
                )
                .is_err(),
                "an unrelated node is not a child observation"
            );
            drop(frame);
            let rect = SpaceRect::new(36.0, 46.0, 140.0, 32.0);
            bounds.insert(child, rect);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(source.get(), Some(rect));
            assert_eq!(
                crate::Frame::for_geometry(&arena, &bounds, root)
                    .unwrap()
                    .child_bounds(child),
                Some(rect)
            );
        });
    }
    #[test]
    fn nested_preparation_borrows_literal_allocations_and_only_real_ancestor_clips() {
        crate::runtime::tests_support::on_main(|| {
            let mut arena = WidgetArena::new();
            arena.set_owning_window_raw(41001);
            let host = arena
                .insert(Box::new(Host {
                    child: None,
                    clip: false,
                }))
                .0;
            let root = arena
                .insert(Box::new(Host {
                    child: Some(host),
                    clip: true,
                }))
                .0;
            let mut bounds = crate::WidgetBounds::new();
            bounds.insert(root, SpaceRect::new(0.0, 0.0, 300.0, 200.0));
            bounds.insert(host, SpaceRect::new(30.0, 40.0, 50.0, 30.0));
            arena.mappings.publish(&arena, &bounds);
            let theme = Theme::light();
            let style = ComputedStyle::from_theme(&theme);
            let ctx = GeometryCtx {
                detached_allocation: None,
                inherited_frame: None,
                committed_bounds: Some(crate::Frame::for_geometry(&arena, &bounds, host).unwrap()),
                viewport: Rect::new(0.0, 0.0, 100.0, 80.0),
                theme: &style,
                app_theme: &theme,
                arena: &arena,
                widget_id: host,
                scale_factor: 1.0,
                direction: LayoutDirection::Ltr,
            };
            assert!(ctx.detached_frame().is_none());
            let styled_host = ctx.with_style(&style);
            assert!(
                styled_host.detached_frame().is_none(),
                "style override does not fabricate a transient allocation"
            );
            assert!(
                styled_host.committed_bounds.is_none(),
                "inline style context does not claim registered-node diagnostics"
            );
            let seen = Rc::new(RefCell::new(Vec::new()));
            ctx.prepare_detached(
                &AllocationProbe {
                    depth: 0,
                    seen: seen.clone(),
                },
                SpaceRect::new(37.0, 53.0, 200.0, 140.0),
            );
            assert_eq!(&*seen.borrow(), &[SpaceRect::new(37.0,53.0,200.0,140.0),SpaceRect::new(17.0,23.0,60.0,80.0)],
                "explicit preparation preserves both supplied allocations despite conflicting declarations");
            assert!(ctx.detached_frame().is_none());
            let detached = GeometryCtx::new_detached(
                &style,
                &theme,
                &arena,
                host,
                ctx.viewport,
                1.0,
                LayoutDirection::Ltr,
            );
            assert!(
                detached.detached_frame().is_none(),
                "explicit fixture construction alone grants no frame"
            );
            assert_eq!(detached.visible_rect(SpaceRect::new(0.0,0.0,160.0,120.0)),Some(SpaceRect::new(0.0,0.0,100.0,80.0)),
                "explicit detached fixture has only its supplied viewport, not an invented mounted clip");
        });
    }
}
