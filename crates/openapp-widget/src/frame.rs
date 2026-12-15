//! Borrowed coordinates for one mounted Mapping publication.
use crate::hit_test::{RecipientMapping, WidgetBounds};
use crate::{StickyEdge, WidgetArena};
use openapp_geo::{space, LayoutDirection, Point, WidgetId};
use openapp_platform::WindowId;
use std::{
    any::Any,
    cell::{OnceCell, RefCell},
    collections::HashMap,
    num::NonZeroU64,
    rc::Rc,
};

// This key describes existing owners/publication identities. It is neither a
// new geometry epoch nor a writable coordinate store.
struct FrameKey {
    arena: *const WidgetArena,
    window: WindowId,
    widget: WidgetId,
    bounds_identity: Rc<()>,
    bounds_generation: u64,
    mapping_state: (Option<u64>, LayoutDirection, u64, u64),
}

/// A node's borrowed frame during a [`crate::MappingValue::with_frame`] projection.
///
/// Committed coordinates are the recipient's layout bounds space before its
/// ancestor transforms/scroll/sticky placement. Local coordinates subtract the
/// recipient's committed origin exactly once. This node's child transform is
/// not part of its own frame. Conversions return `None` for a singular mapping
/// or a no-longer-current publication. Typed points distinguish spaces; callers
/// carrying an external window identity must also compare it with [`Self::window`].
/// Frames cannot be constructed by callers or retained by an owned projection
/// result. Their direction is the receiving runtime's currently resolved value.
pub struct Frame<'a> {
    arena: &'a WidgetArena,
    bounds: &'a WidgetBounds,
    key: FrameKey,
    rect: space::Rect<space::Committed>,
    // Borrowed-publication memo: Frame::is_current() guards every query. The first
    // query folds existing published mapping state; None is cached too. The
    // result cannot survive this Frame or become a second live mapping source.
    mapping: OnceCell<Option<RecipientMapping>>,
    // Per-Frame projection reuse by actual MappingValue identity; owning the
    // identity token prevents address reuse while this borrowed memo is alive.
    projections: RefCell<FrameProjections>,
}

type FrameProjections = HashMap<usize, (Rc<()>, Rc<dyn Any>)>;

impl<'a> Frame<'a> {
    pub(crate) fn for_mapping(
        arena: &'a WidgetArena,
        bounds: &'a WidgetBounds,
        widget: WidgetId,
        chain: &[WidgetId],
        sticky: Option<StickyEdge>,
    ) -> Option<Self> {
        let raw = NonZeroU64::new(arena.owning_window_raw()?)?;
        if chain.last() != Some(&widget)
            || chain.iter().any(|id| {
                arena.get(*id).is_none()
                    || arena.in_dropping_subtree(*id)
                    || bounds.get(*id).is_none()
            })
        {
            return None;
        }
        let mapping_state = arena.mappings.frame_state();
        if mapping_state.0 != Some(raw.get()) {
            return None;
        }
        Some(Self {
            arena,
            bounds,
            projections: RefCell::new(HashMap::new()),
            key: FrameKey {
                arena: arena as *const WidgetArena,
                window: WindowId::from_raw(raw),
                widget,
                bounds_identity: Rc::clone(&bounds.identity),
                bounds_generation: bounds.generation(),
                mapping_state,
            },
            rect: bounds.get(widget)?,
            mapping: OnceCell::from(Some(crate::hit_test::recipient_mapping_for_chain(
                arena,
                bounds,
                chain,
                Some(sticky),
            )?)),
        })
    }

    /// Capture the already-published mounted preparation boundary without
    /// evaluating Mapping sources or computing unused ancestry. Runtime must
    /// publish once before constructing this pass's contexts.
    pub(crate) fn for_geometry(
        arena: &'a WidgetArena,
        bounds: &'a WidgetBounds,
        widget: WidgetId,
    ) -> Option<Self> {
        let raw = NonZeroU64::new(arena.owning_window_raw()?)?;
        if arena.get(widget).is_none() || arena.in_dropping_subtree(widget) {
            return None;
        }
        let mapping_state = arena.mappings.frame_state();
        if mapping_state.0 != Some(raw.get()) {
            return None;
        }
        Some(Self {
            arena,
            bounds,
            projections: RefCell::new(HashMap::new()),
            key: FrameKey {
                arena: arena as *const WidgetArena,
                window: WindowId::from_raw(raw),
                widget,
                bounds_identity: Rc::clone(&bounds.identity),
                bounds_generation: bounds.generation(),
                mapping_state,
            },
            rect: bounds.get(widget)?,
            mapping: OnceCell::new(),
        })
    }

    fn mapping(&self) -> Option<&RecipientMapping> {
        if !self.is_current() {
            return None;
        }
        self.mapping
            .get_or_init(|| {
                crate::hit_test::recipient_mapping_from_published(
                    self.arena,
                    self.bounds,
                    self.key.widget,
                )
            })
            .as_ref()
    }

    pub(crate) fn assert_recipient(&self, arena: &WidgetArena, widget: WidgetId) {
        assert!(
            std::ptr::eq(self.arena, arena) && self.key.widget == widget,
            "preparation Frame belongs to another recipient: node {:?}, window {:?}",
            self.key.widget,
            self.key.window
        );
    }

    pub(crate) fn child_bounds(&self, child: WidgetId) -> Option<space::Rect<space::Committed>> {
        self.assert_current();
        direct_child_bounds(self.arena, self.bounds, self.key.widget, child, true)
    }

    /// Visible committed content under the receiving native viewport. Clips
    /// and transforms come from one shared recipient publication descent.
    pub fn content_of(
        &self,
        viewport: space::Rect<space::Window>,
        rect: space::Rect<space::Committed>,
    ) -> Option<space::Rect<space::Committed>> {
        self.mapping()?.content_of(viewport, rect)
    }

    /// Observe this owner's allocation through its published transform, without
    /// visibility clipping. Degenerate allocations remain valid layout facts.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn allocation_window_rect(&self) -> Option<space::Rect<space::Window>> {
        let mapping = self.mapping()?;
        let rect = self.rect;
        if !mapping.is_invertible()
            || rect.size.width < 0.0
            || rect.size.height < 0.0
            || ![
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ]
            .iter()
            .all(|value| value.is_finite())
        {
            return None;
        }
        let native = mapping.map_rect_to_window(rect);
        [
            native.origin.x,
            native.origin.y,
            native.size.width,
            native.size.height,
        ]
        .iter()
        .all(|value| value.is_finite())
        .then_some(native)
    }

    /// Visible native bounds using the same cached recipient publication.
    /// This boundary rejects singular maps and does not inverse-project clips.
    pub(crate) fn visible_window_rect(
        &self,
        viewport: space::Rect<space::Window>,
        rect: space::Rect<space::Committed>,
    ) -> Option<space::Rect<space::Window>> {
        let mapping = self.mapping()?;
        if !mapping.is_invertible() {
            return None;
        }
        let visible = mapping.visible_window_rect(viewport, rect)?;
        [
            visible.origin.x,
            visible.origin.y,
            visible.size.width,
            visible.size.height,
        ]
        .iter()
        .all(|value| value.is_finite())
        .then_some(visible)
    }

    /// Project a native viewport box into this recipient's committed frame.
    /// Unlike content_of, this does not clip to the recipient's own box.
    pub fn window_rect_to_committed(
        &self,
        rect: space::Rect<space::Window>,
    ) -> Option<space::Rect<space::Committed>> {
        let mapping = self.mapping()?;
        if !mapping.is_invertible() {
            return None;
        }
        let values = [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ];
        if !values.iter().all(|v| v.is_finite()) {
            return None;
        }
        let projected = mapping.window_rect_to_committed(rect);
        [
            projected.origin.x,
            projected.origin.y,
            projected.size.width,
            projected.size.height,
        ]
        .iter()
        .all(|v| v.is_finite())
        .then_some(projected)
    }

    // Clones of one with_frame value share a private identity. This memo is
    // dropped with the borrowed entry publication; it is not a geometry cache
    // or a new generation owner. No caller code runs under the map borrow.
    pub(crate) fn project<U: Clone + 'static>(
        &self,
        key: &Rc<()>,
        evaluate: impl FnOnce() -> U,
    ) -> U {
        self.assert_current();
        let identity = Rc::as_ptr(key) as usize;
        let cached = self
            .projections
            .borrow()
            .get(&identity)
            .map(|(_, value)| value.clone());
        if let Some(cached) = cached {
            return cached
                .downcast_ref::<U>()
                .expect("frame projection identity has one result type")
                .clone();
        }
        let value = evaluate();
        self.assert_current();
        let cached: Rc<dyn Any> = Rc::new(value.clone());
        self.projections
            .borrow_mut()
            .insert(identity, (key.clone(), cached));
        value
    }

    fn is_current(&self) -> bool {
        std::ptr::eq(self.key.arena, self.arena)
            && self.arena.owning_window_raw() == Some(self.key.window.raw().get())
            && self.arena.get(self.key.widget).is_some()
            && !self.arena.in_dropping_subtree(self.key.widget)
            && self.bounds.get(self.key.widget).is_some()
            && Rc::ptr_eq(&self.key.bounds_identity, &self.bounds.identity)
            && self.key.bounds_generation == self.bounds.generation()
            && self.key.mapping_state == self.arena.mappings.frame_state()
    }
    pub(crate) fn accepts_geometry_owner(
        &self,
        owner: &crate::geometry_mount::GeometryOwner,
        receiving_window: WindowId,
    ) -> bool {
        self.is_current()
            && owner.window == receiving_window
            && self.window() == receiving_window
            && self.key.widget == owner.widget
            && Rc::ptr_eq(&self.key.bounds_identity, &owner.bounds_identity)
    }

    fn assert_current(&self) {
        assert!(
            self.is_current(),
            "stale Frame: node {:?}, window {:?}",
            self.key.widget,
            self.key.window
        );
    }
    /// The receiving window, from the mounted arena's canonical owner binding.
    pub fn window(&self) -> WindowId {
        self.assert_current();
        self.key.window
    }
    /// The layout direction resolved by the receiving runtime for this publication.
    pub fn direction(&self) -> LayoutDirection {
        self.assert_current();
        self.key.mapping_state.1
    }
    /// This node's own box, with a zero local origin and its committed size.
    pub fn local_bounds(&self) -> space::Rect<space::Local> {
        self.assert_current();
        space::Rect::new(0.0, 0.0, self.rect.size.width, self.rect.size.height)
    }
    /// Convert an actual window point to this recipient's committed-bounds space.
    pub fn window_to_committed(
        &self,
        point: space::Point<space::Window>,
    ) -> Option<space::Point<space::Committed>> {
        if !self.is_current() {
            return None;
        }
        self.mapping()?.try_map_position(point)
    }
    // The handle validates provenance and supplies its canonical (or
    // inline-derived) origin to this private arithmetic step.
    pub(crate) fn window_to_local_at(
        &self,
        point: space::Point<space::Window>,
        origin: space::Point<space::Committed>,
    ) -> Option<space::Point<space::Local>> {
        let point = self.window_to_committed(point)?;
        let local = committed_to_local(point, origin);
        (local.x.is_finite() && local.y.is_finite()).then_some(local)
    }

    pub(crate) fn local_to_window_at(
        &self,
        point: space::Point<space::Local>,
        origin: space::Point<space::Committed>,
    ) -> Option<space::Point<space::Window>> {
        let mapping = self.mapping()?;
        if !mapping.is_invertible() {
            return None;
        }
        let committed = local_to_committed(point, origin);
        let window = committed_to_window(mapping.window_map, mapping.delta, committed);
        (window.x.is_finite() && window.y.is_finite()).then_some(window)
    }
}

// The forward half used by both the frozen dispatch context and borrowed Frame.
// Matrix arithmetic remains in Affine; this function is the named space crossing.
pub(crate) fn committed_to_window(
    map: Option<openapp_geo::Affine>,
    delta: Point,
    point: space::Point<space::Committed>,
) -> space::Point<space::Window> {
    if let Some(map) = map {
        return map.transform_point(Point::new(point.x, point.y));
    }
    Point::new(point.x - delta.x, point.y - delta.y)
}

pub(crate) fn committed_to_local(
    point: space::Point<space::Committed>,
    origin: space::Point<space::Committed>,
) -> space::Point<space::Local> {
    space::Point::new(point.x - origin.x, point.y - origin.y)
}

/// The one numeric local-ink lift, shared by mounted and scoped transient owners.
pub(crate) fn local_to_committed(
    point: space::Point<space::Local>,
    origin: space::Point<space::Committed>,
) -> space::Point<space::Committed> {
    space::Point::new(point.x + origin.x, point.y + origin.y)
}

// These operations preserve the existing offset-before-local arithmetic. Both
// mounted handles and explicitly borrowed transient frames use these helpers.
pub(crate) fn local_rect_to_committed(
    rect: space::Rect<space::Local>,
    origin: space::Point<space::Committed>,
    dx: f32,
    dy: f32,
) -> space::Rect<space::Committed> {
    let x = if dx == 0.0 { origin.x } else { origin.x + dx };
    let y = if dy == 0.0 { origin.y } else { origin.y + dy };
    space::Rect::new(
        rect.origin.x + x,
        rect.origin.y + y,
        rect.size.width,
        rect.size.height,
    )
}
pub(crate) fn visual_rect_to_committed(
    rect: space::Rect<space::Visual>,
    origin: space::Point<space::Committed>,
) -> space::Rect<space::Committed> {
    space::Rect::new(
        rect.origin.x + origin.x,
        rect.origin.y + origin.y,
        rect.size.width,
        rect.size.height,
    )
}
pub(crate) fn committed_rect_to_local(
    rect: space::Rect<space::Committed>,
    origin: space::Point<space::Committed>,
) -> space::Rect<space::Local> {
    space::Rect {
        origin: committed_to_local(rect.origin, origin),
        size: rect.size,
    }
}

// Shared direct-child eligibility validation for preparation and paint. The
// preparation read subscribes to the SAME canonical publication promoted at mount.
pub(crate) fn direct_child_bounds(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    owner: WidgetId,
    child: WidgetId,
    tracked: bool,
) -> Option<space::Rect<space::Committed>> {
    arena.get(child)?;
    assert_eq!(
        arena.parent_of(child),
        Some(owner),
        "geometry read must name a direct child"
    );
    // Subscribe even while hidden: the first reveal publication must wake a
    // reader that has never seen this child participate. Missing publication
    // remains legitimate only until the participation check below succeeds.
    let rect = if tracked {
        bounds.get_observed(child)
    } else {
        bounds.get(child)
    };
    if arena.visibility(child) != crate::Visibility::Shown || arena.in_dropping_subtree(child) {
        return None;
    }
    Some(rect.expect(crate::UNPREPARED_GEOMETRY_MSG))
}
