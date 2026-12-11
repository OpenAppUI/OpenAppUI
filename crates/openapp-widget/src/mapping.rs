//! Declarative inputs and one resolved mapping for paint and interaction.
use crate::{ChildClip, Frame, MaybeSignal, StickyEdge, WidgetArena};
#[cfg(test)]
use openapp_geo::Point;
use openapp_geo::{Affine, LayoutDirection, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::{ReadSignal, Signal};
use std::rc::Rc;

type MappingReader<T> = dyn Fn(Rect, LayoutDirection, Option<&Frame<'_>>) -> T;

/// A mapping input. Source reads belong to the framework, not the projection.
/// Arbitrary computed properties are conservatively reevaluated at each boundary.
#[derive(Clone)]
pub struct MappingValue<T: Clone + 'static> {
    read: Rc<MappingReader<T>>,
    volatile: bool,
    requires_frame: bool,
}
impl<T: Clone + 'static> MappingValue<T> {
    /// Evaluate an arbitrary bounds-dependent computation at every preparation
    /// boundary. Use explicit source projections for cached evaluation.
    pub fn computed(f: impl Fn(Rect) -> T + 'static) -> Self {
        Self {
            read: Rc::new(move |b, _, _| f(b)),
            volatile: true,
            requires_frame: false,
        }
    }

    /// Project supplied values without allocating a derived signal or flush phase.
    /// The function must depend only on its arguments.
    pub fn map<U: Clone + 'static>(self, f: fn(T) -> U) -> MappingValue<U> {
        MappingValue {
            volatile: self.volatile,
            requires_frame: self.requires_frame,
            read: Rc::new(move |b, d, frame| f((self.read)(b, d, frame))),
        }
    }
    /// Resolve a bounds-dependent value using the committed node rectangle.
    /// The function must depend only on its arguments.
    pub fn with_bounds<U: Clone + 'static>(self, f: fn(T, Rect) -> U) -> MappingValue<U> {
        MappingValue {
            volatile: self.volatile,
            requires_frame: self.requires_frame,
            read: Rc::new(move |b, d, frame| f((self.read)(b, d, frame), b)),
        }
    }
    /// Project supplied values using the runtime's resolved layout direction.
    /// The projection is pure; a direction change invalidates the shared mapping.
    pub fn with_direction<U: Clone + 'static>(
        self,
        f: fn(T, LayoutDirection) -> U,
    ) -> MappingValue<U> {
        MappingValue {
            volatile: self.volatile,
            requires_frame: self.requires_frame,
            read: Rc::new(move |b, d, frame| f((self.read)(b, d, frame), d)),
        }
    }
    /// Project an input using this mounted node's current coordinate frame.
    ///
    /// The function must depend only on its arguments. The frame is borrowed
    /// only for this projection; the owned result cannot retain that borrow.
    /// Clones of this input share one result within an entry publication;
    /// that result is released when the borrowed frame is released.
    /// An unmounted declaration with no frame resolves hidden. A singular
    /// ancestor transform is represented by fallible frame conversions.
    /// This projection cannot define this node's own sticky edge: sticky
    /// placement is an input to its frame, so that declaration is circular
    /// and is rejected during mounted publication in every build.
    ///
    /// Owned projected geometry can leave the callback:
    /// ```
    /// use openapp_widget::MappingValue;
    /// let _local = MappingValue::from(()).with_frame(|(), frame| frame.local_bounds());
    /// ```
    /// A borrowed Frame cannot escape as a retained mapping value:
    /// ```compile_fail
    /// use openapp_widget::{Frame, MappingValue};
    /// fn retain<'a, 'b>(_: (), frame: &'a Frame<'b>) -> &'a Frame<'b> { frame }
    /// let _retained = MappingValue::from(()).with_frame(retain);
    /// ```
    pub fn with_frame<U: Clone + 'static>(self, f: fn(T, &Frame<'_>) -> U) -> MappingValue<U> {
        let projection = Rc::new(());
        MappingValue {
            volatile: self.volatile,
            requires_frame: true,
            read: Rc::new(move |b, d, frame| {
                let frame = frame.expect("frame-dependent mapping requires mounted publication");
                frame.project(&projection, || f((self.read)(b, d, Some(frame)), frame))
            }),
        }
    }
    /// Combine inputs, retaining conservative evaluation for any computed input.
    pub fn zip<U: Clone + 'static>(
        self,
        other: impl Into<MappingValue<U>>,
    ) -> MappingValue<(T, U)> {
        let other = other.into();
        MappingValue {
            volatile: self.volatile || other.volatile,
            requires_frame: self.requires_frame || other.requires_frame,
            read: Rc::new(move |b, d, frame| ((self.read)(b, d, frame), (other.read)(b, d, frame))),
        }
    }
}
impl<T: Clone + 'static> From<T> for MappingValue<T> {
    fn from(value: T) -> Self {
        Self {
            read: Rc::new(move |_, _, _| value.clone()),
            volatile: false,
            requires_frame: false,
        }
    }
}
impl<T: Clone + 'static> From<Signal<T>> for MappingValue<T> {
    fn from(value: Signal<T>) -> Self {
        Self::from(value.read_only())
    }
}
impl<T: Clone + 'static> From<ReadSignal<T>> for MappingValue<T> {
    fn from(value: ReadSignal<T>) -> Self {
        Self {
            read: Rc::new(move |_, _, _| value.get()),
            volatile: false,
            requires_frame: false,
        }
    }
}
impl<T: Clone + 'static> From<MaybeSignal<T>> for MappingValue<T> {
    fn from(value: MaybeSignal<T>) -> Self {
        let volatile = value.is_computed();
        Self {
            read: Rc::new(move |_, _, _| value.get()),
            volatile,
            requires_frame: false,
        }
    }
}

/// A widget's mapping declaration. Defaults have no sources or observers.
/// Declare once at mounting; dynamic values must use signal inputs. Computed
/// properties remain correct through conservative reevaluation.
#[derive(Clone, Default)]
pub struct Mapping {
    transform: Option<MappingValue<Affine>>,
    scroll: Option<MappingValue<Option<openapp_geo::space::Point<openapp_geo::space::Content>>>>,
    clip: Option<MappingValue<Option<ChildClip>>>,
    sticky: Option<MappingValue<Option<StickyEdge>>>,
    skip: Option<MappingValue<bool>>,
    hit_self: Option<MappingValue<bool>>,
    visible: Option<MappingValue<bool>>,
    children: Option<MappingValue<Vec<WidgetId>>>,
    surface: Option<MappingValue<Option<Rect>>>,
    clip_surface: bool,
}
macro_rules! builder {
    ($name:ident,$field:ident,$ty:ty,$doc:literal) => {
        #[doc=$doc]
        pub fn $name(mut self, value: impl Into<MappingValue<$ty>>) -> Self {
            self.$field = Some(value.into());
            self
        }
    };
}
impl Mapping {
    /// Identity mapping with ordinary child ownership and no child clip.
    pub fn new() -> Self {
        Self::default()
    }
    builder!(
        transform,
        transform,
        Affine,
        "Transform applied to children about the node origin."
    );

    /// The child scroll translation of a declared `children` scroll viewport:
    /// the half the runtime composes a declaration into; never a
    /// widget door. A widget declares its viewport
    /// (`MountCtx::scroll_viewport` + `ScrollViewport::children`); the in-crate
    /// consumer tests feed it arbitrary offsets directly.
    pub(crate) fn child_scroll(
        mut self,
        value: MappingValue<Option<openapp_geo::space::Point<openapp_geo::space::Content>>>,
    ) -> Self {
        self.scroll = Some(value);
        self
    }
    builder!(
        clip,
        clip,
        Option<ChildClip>,
        "Clip children in the node's untransformed frame."
    );
    builder!(
        sticky,
        sticky,
        Option<StickyEdge>,
        "Sticky edge for this node."
    );
    builder!(
        skip_hits,
        skip,
        bool,
        "Exclude this node and its descendants from hit testing."
    );
    builder!(
        hit_self,
        hit_self,
        bool,
        "Whether this node can be the hit target. False keeps it in a descendant hit path but lets gaps fall through; skip_hits still excludes the entire subtree."
    );
    builder!(
        visible,
        visible,
        bool,
        "When false, suppress child painting and skip this subtree's hits."
    );
    builder!(
        hit_children,
        children,
        Vec<WidgetId>,
        "Selected hit children; ordinary ownership remains on the widget."
    );
    builder!(
        surface,
        surface,
        Option<Rect>,
        "Prepared inner surface shared by painting and modal interaction."
    );
    /// Clip children to the prepared surface, retaining full node/scrim bounds.
    pub fn clip_to_surface(mut self) -> Self {
        self.clip_surface = true;
        self
    }
    /// Resolve the declaration directly for an unmounted or standalone caller.
    /// Mounted consumers use the arena's published mapping instead.
    pub fn resolve(&self, direction: LayoutDirection, bounds: Rect) -> ResolvedMapping {
        self.resolve_in(direction, bounds, None, None, None)
    }
    fn resolve_in(
        &self,
        direction: LayoutDirection,
        bounds: Rect,
        frame: Option<&Frame<'_>>,
        resolved_sticky: Option<Option<StickyEdge>>,
        scroll_reader: Option<WidgetId>,
    ) -> ResolvedMapping {
        if self.requires_frame() && frame.is_none() {
            return ResolvedMapping {
                visible: false,
                skip: true,
                clip: Some(ChildClip::square(Rect::new(
                    bounds.origin.x,
                    bounds.origin.y,
                    0.0,
                    0.0,
                ))),
                ..ResolvedMapping::default()
            };
        }
        let mut value = ResolvedMapping {
            visible: self
                .visible
                .as_ref()
                .is_none_or(|s| (s.read)(bounds, direction, frame)),
            transform: self
                .transform
                .as_ref()
                .map_or(Affine::IDENTITY, |s| (s.read)(bounds, direction, frame)),
            scroll: self.scroll.as_ref().and_then(|s| {
                // A scroll offset moves content; it does not change what the
                // node itself paints. The runtime repaints or moves the
                // pixels when the published offset changes, so the read keeps
                // the wake-up without marking the node paint-dirty.
                let _scoped = scroll_reader
                    .map(|id| SignalRuntime::push_widget_tracking(id, FieldTag::ContentScoped));
                (s.read)(bounds, direction, frame)
            }),
            clip: self
                .clip
                .as_ref()
                .and_then(|s| (s.read)(bounds, direction, frame)),
            sticky: resolved_sticky.unwrap_or_else(|| {
                self.sticky
                    .as_ref()
                    .and_then(|s| (s.read)(bounds, direction, frame))
            }),
            skip: self
                .skip
                .as_ref()
                .is_some_and(|s| (s.read)(bounds, direction, frame)),
            hit_self: self
                .hit_self
                .as_ref()
                .is_none_or(|s| (s.read)(bounds, direction, frame)),
            hit_children: self
                .children
                .as_ref()
                .map(|s| (s.read)(bounds, direction, frame)),
            surface: self
                .surface
                .as_ref()
                .and_then(|s| (s.read)(bounds, direction, frame)),
        };
        if self.clip_surface {
            value.clip = value.surface.map(ChildClip::square);
        }
        if !value.visible {
            value.skip = true;
            value.clip = Some(ChildClip::square(Rect::new(
                bounds.origin.x,
                bounds.origin.y,
                0.0,
                0.0,
            )));
        }
        value
    }
    fn requires_frame(&self) -> bool {
        macro_rules! needs {
            ($f:ident) => {
                self.$f.as_ref().is_some_and(|s| s.requires_frame)
            };
        }
        needs!(transform)
            || needs!(scroll)
            || needs!(clip)
            || needs!(sticky)
            || needs!(skip)
            || needs!(hit_self)
            || needs!(visible)
            || needs!(children)
            || needs!(surface)
    }
    pub(crate) fn is_default(&self) -> bool {
        self.transform.is_none()
            && self.scroll.is_none()
            && self.clip.is_none()
            && self.sticky.is_none()
            && self.skip.is_none()
            && self.hit_self.is_none()
            && self.visible.is_none()
            && self.children.is_none()
            && self.surface.is_none()
    }
    pub(crate) fn volatile(&self) -> bool {
        macro_rules! v {
            ($f:ident) => {
                self.$f.as_ref().is_some_and(|s| s.volatile)
            };
        }
        v!(transform)
            || v!(scroll)
            || v!(clip)
            || v!(sticky)
            || v!(skip)
            || v!(hit_self)
            || v!(visible)
            || v!(children)
            || v!(surface)
    }
}
/// The derived publication of a widget's [`Mapping`] declaration.
///
/// Paint and interaction consume the same values in the coordinate frame of
/// the bounds supplied during preparation. Input signals and committed bounds
/// remain authoritative; this record is not a separately writable state owner.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ResolvedMapping {
    /// Published visibility of this node, distinct from clipping its children.
    pub visible: bool,
    /// Child transform anchored at the node origin.
    pub transform: Affine,
    /// Child scroll translation.
    pub scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
    /// Child clip in the node frame.
    pub clip: Option<ChildClip>,
    /// Sticky edge.
    pub sticky: Option<StickyEdge>,
    /// Whether this subtree is excluded from hits.
    pub skip: bool,
    /// Whether this node can be the target; false still retains it in a descendant hit path.
    pub hit_self: bool,
    /// Explicit hit-child selection, or None for ordinary owned children.
    pub hit_children: Option<Vec<WidgetId>>,
    /// Prepared inner surface, if declared.
    pub surface: Option<Rect>,
}
impl Default for ResolvedMapping {
    fn default() -> Self {
        Self {
            visible: true,
            transform: Affine::IDENTITY,
            scroll: None,
            clip: None,
            sticky: None,
            skip: false,
            hit_self: true,
            hit_children: None,
            surface: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests_support::on_main;
    use openapp_signals::ReadObserver;
    use std::cell::Cell;
    const B: Rect = Rect {
        origin: openapp_geo::space::Point::new(10.0, 20.0),
        size: openapp_geo::Size {
            width: 100.0,
            height: 200.0,
        },
    };
    #[test]
    fn identity_has_no_registration() {
        let m = Mapping::new();
        assert!(m.is_default());
        assert_eq!(
            m.resolve(LayoutDirection::Ltr, B),
            ResolvedMapping::default()
        );
    }
    #[test]
    fn signal_source_is_tracked_without_flush() {
        on_main(|| {
            let s = Signal::new(1.0);
            let m = Mapping::new()
                .transform(MappingValue::<f32>::from(s.clone()).map(|x| Affine::translate(x, 0.0)));
            let o = ReadObserver::new();
            let rev = o.revision();
            o.track(|| m.resolve(LayoutDirection::Ltr, B));
            o.acknowledge(rev);
            assert!(!o.is_dirty());
            s.set(5.0);
            assert!(o.is_dirty());
            assert_eq!(
                m.resolve(LayoutDirection::Ltr, B).transform,
                Affine::translate(5.0, 0.0)
            );
        });
    }
    #[test]
    fn computed_property_stays_volatile_through_projection() {
        on_main(|| {
            let cell = Rc::new(Cell::new(1.0));
            let read = cell.clone();
            let value = MappingValue::<f32>::from(MaybeSignal::computed(move || read.get()))
                .zip(2.0f32)
                .map(|(a, b)| a + b);
            let m = Mapping::new().transform(value.map(|x| Affine::translate(x, 0.0)));
            assert!(m.volatile());
            cell.set(4.0);
            assert_eq!(
                m.resolve(LayoutDirection::Ltr, B).transform,
                Affine::translate(6.0, 0.0)
            );
        });
    }
    #[test]
    fn closed_surface_clips_without_changing_scrim_bounds() {
        let m = Mapping::new()
            .visible(false)
            .surface(Some(B))
            .clip_to_surface();
        let r = m.resolve(LayoutDirection::Ltr, B);
        assert!(r.skip);
        assert_eq!(r.surface, Some(B));
        assert_eq!(r.clip.unwrap().band, Rect::new(10.0, 20.0, 0.0, 0.0));
    }
    #[test]
    fn surface_does_not_implicitly_clip_or_skip() {
        let r = Mapping::new()
            .surface(Some(B))
            .resolve(LayoutDirection::Ltr, B);
        assert!(r.clip.is_none());
        assert!(!r.skip);
    }
    #[test]
    fn bounds_projection_is_not_cached_as_a_constant() {
        let m = Mapping::new()
            .clip(MappingValue::from(3.0).with_bounds(|r, b| Some(ChildClip::rounded(b, r))));
        assert_eq!(m.resolve(LayoutDirection::Ltr, B).clip.unwrap().band, B);
        let next = Rect::new(0.0, 0.0, 1.0, 1.0);
        assert_eq!(
            m.resolve(LayoutDirection::Ltr, next).clip.unwrap().band,
            next
        );
    }
}

use openapp_signals::{FieldTag, ReadObserver, SignalRuntime};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
};
struct Entry {
    declaration: Mapping,
    resolved: RefCell<Option<ResolvedMapping>>,
}
impl Entry {
    fn visible(&self, resolved: Option<&ResolvedMapping>) -> bool {
        // Preserve ordinary boundless metadata. A Frame projection explicitly
        // cannot publish visible geometry until a mounted frame is available.
        resolved.map_or(!self.declaration.requires_frame(), |value| value.visible)
    }
}

/// A bounded immutable publication view. Only AX decision/delivery holds this
/// guard; signal writes remain dirty and are served by the next publication.
/// It is separate from the reentrant-publication `preparing` guard.
pub(crate) struct MappingPublication<'a> {
    readers: &'a Cell<usize>,
}
impl Drop for MappingPublication<'_> {
    fn drop(&mut self) {
        self.readers.set(self.readers.get() - 1);
    }
}
// Bare arenas do not allocate a signal merely by being constructed. Mounted
// runtimes install a read handle to their one owned direction source.
enum MappingDirection {
    Bare(LayoutDirection),
    Mounted(ReadSignal<LayoutDirection>),
}
impl Default for MappingDirection {
    fn default() -> Self {
        Self::Bare(LayoutDirection::default())
    }
}
impl MappingDirection {
    fn get(&self) -> LayoutDirection {
        match self {
            Self::Bare(value) => *value,
            Self::Mounted(source) => source.get(),
        }
    }
    fn peek(&self) -> LayoutDirection {
        match self {
            Self::Bare(value) => *value,
            Self::Mounted(source) => source.peek(),
        }
    }
}

/// Mount-owned declarations; identity nodes allocate no entries or observers.
#[derive(Default)]
pub(crate) struct MappingRegistry {
    owner: Cell<Option<u64>>,
    direction: RefCell<MappingDirection>,
    #[cfg(test)]
    pub(crate) evaluations: Cell<usize>,
    entries: RefCell<crate::widget_id_map::WidgetIdMap<Rc<Entry>>>,
    observer: RefCell<Option<Rc<ReadObserver>>>,
    revision: Cell<u64>,
    published_revision: Cell<u64>,
    structural: Cell<u64>,
    served_structural: Cell<u64>,
    served_bounds: Cell<Option<u64>>,
    served_bounds_identity: RefCell<Option<Rc<()>>>,
    volatile: Cell<usize>,
    preparing: Cell<bool>,
    publication_readers: Cell<usize>,
    // Changed IDs only. Canonical visibility stays in the resolved declaration.
    visibility_changes: RefCell<HashSet<WidgetId>>,
}
impl MappingRegistry {
    pub(crate) fn bind_direction(&self, source: ReadSignal<LayoutDirection>) {
        *self.direction.borrow_mut() = MappingDirection::Mounted(source);
        self.structural_changed();
    }

    #[cfg(test)]
    pub(crate) fn set_direction(&self, direction: LayoutDirection) {
        assert!(
            matches!(*self.direction.borrow(), MappingDirection::Bare(_)),
            "mounted direction is written only by its Runtime"
        );
        let previous = self.direction.borrow().peek();
        *self.direction.borrow_mut() = MappingDirection::Bare(direction);
        if previous != direction {
            self.structural_changed();
        }
    }

    pub fn retire(&self) {
        if let Some(observer) = self.observer.borrow_mut().take() {
            observer.suspend();
        }
        self.entries.borrow_mut().clear();
        self.visibility_changes.borrow_mut().clear();
        *self.direction.borrow_mut() = MappingDirection::default();
        self.volatile.set(0);
        self.structural_changed();
    }

    pub fn set_owner(&self, owner: u64) {
        if self.owner.replace(Some(owner)) != Some(owner) {
            self.structural_changed();
        }
    }
    pub fn structural_changed(&self) {
        self.structural.set(self.structural.get().wrapping_add(1));
        self.revision.set(self.revision.get().wrapping_add(1));
    }
    pub fn insert(&self, id: WidgetId, declaration: Mapping) {
        self.remove(id);
        if !declaration.is_default() {
            if declaration.volatile() {
                self.volatile.set(self.volatile.get() + 1);
            }
            self.entries.borrow_mut().insert(
                id,
                Rc::new(Entry {
                    declaration,
                    resolved: RefCell::new(None),
                }),
            );
        }
        self.structural_changed();
    }
    pub fn remove(&self, id: WidgetId) {
        if let Some(entry) = self.entries.borrow_mut().remove(&id) {
            if !entry.visible(entry.resolved.borrow().as_ref()) {
                self.visibility_changes.borrow_mut().insert(id);
            }
            if entry.declaration.volatile() {
                self.volatile.set(self.volatile.get() - 1);
            }
        }
        // Release old observer dependencies at the lifetime boundary; remaining
        // declarations are resubscribed by the next publication.
        if let Some(observer) = self.observer.borrow_mut().take() {
            observer.suspend();
        }
        self.structural_changed();
    }
    pub(crate) fn frame_state(&self) -> (Option<u64>, LayoutDirection, u64, u64) {
        (
            self.owner.get(),
            self.direction.borrow().peek(),
            self.revision.get(),
            self.structural.get(),
        )
    }
    pub(crate) fn hold_publication(
        &self,
        arena: &WidgetArena,
        bounds: &crate::hit_test::WidgetBounds,
    ) -> MappingPublication<'_> {
        self.publish(arena, bounds);
        self.publication_readers.set(
            self.publication_readers
                .get()
                .checked_add(1)
                .expect("mapping publication reader overflow"),
        );
        MappingPublication {
            readers: &self.publication_readers,
        }
    }
    /// Every change to a stored declaration or resolved value advances this
    /// revision, including partial publication. `published_visible` reads only
    /// those stored values; it never evaluates a pending signal or callback.
    pub(crate) fn visibility_revision(&self) -> u64 {
        self.revision.get()
    }
    pub(crate) fn published_visible(&self, id: WidgetId) -> bool {
        self.entries
            .borrow()
            .get(&id)
            .is_none_or(|entry| entry.visible(entry.resolved.borrow().as_ref()))
    }
    // Structural placement changes visibility through Lifecycle, even when
    // this node has no Mapping declaration. Reuse the same changed-root journal;
    // the AX consumer reads canonical state and reconciles the subtree once.
    /// Every node that publishes a child scroll, with its content offset,
    /// in a stable order.
    pub(crate) fn scrolled(&self) -> Vec<(WidgetId, (f32, f32))> {
        let mut out: Vec<_> = self
            .entries
            .borrow()
            .iter()
            .filter_map(|(id, entry)| {
                let offset = entry.resolved.borrow().as_ref()?.scroll?;
                Some((*id, (offset.x, offset.y)))
            })
            .collect();
        out.sort_by_key(|(id, _)| id.raw().get());
        out
    }
    /// Whether this node declares a child scroll at all.
    /// Whether `id` paints itself and its children where their committed
    /// rectangles say: it declares no transform, scroll, sticky edge, child
    /// list, surface or skip. A clip, hit and visibility declaration move
    /// nothing.
    pub(crate) fn paints_in_place(&self, id: WidgetId) -> bool {
        self.entries.borrow().get(&id).is_none_or(|entry| {
            let d = &entry.declaration;
            d.transform.is_none()
                && d.scroll.is_none()
                && d.sticky.is_none()
                && d.skip.is_none()
                && d.children.is_none()
                && d.surface.is_none()
        })
    }
    pub(crate) fn declares_scroll(&self, id: WidgetId) -> bool {
        self.entries
            .borrow()
            .get(&id)
            .is_some_and(|entry| entry.declaration.scroll.is_some())
    }
    pub(crate) fn structural_visibility_changed(&self, id: WidgetId) {
        self.visibility_changes.borrow_mut().insert(id);
    }
    pub(crate) fn take_visibility_changes(&self) -> Vec<WidgetId> {
        let mut changed: Vec<_> = std::mem::take(&mut *self.visibility_changes.borrow_mut())
            .into_iter()
            .collect();
        changed.sort_by_key(|id| id.raw().get());
        changed
    }
    pub fn publish(&self, arena: &WidgetArena, bounds: &crate::hit_test::WidgetBounds) -> u64 {
        // A single AX update must not recompute volatile mappings between its
        // eligibility decision and bounds/payload readers. This does not clear
        // observer dirt or suppress mutation processing outside the AX view.
        if self.publication_readers.get() != 0 {
            return self.revision.get();
        }
        let _owner = self.owner.get().map(SignalRuntime::push_subscription_owner);
        if self.preparing.replace(true) {
            return self.revision.get();
        }
        // w6-03a: a pending-drop change invalidates the served resolutions,
        // as the retired `excluded` snapshot's publication did.
        bounds.observe_drop_epoch(arena.drop_epoch());
        struct Guard<'a>(&'a Cell<bool>);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        let _guard = Guard(&self.preparing);
        if self.entries.borrow().is_empty() {
            return self.finish(bounds);
        }
        let observer = {
            let mut cell = self.observer.borrow_mut();
            cell.get_or_insert_with(|| Rc::new(ReadObserver::new()))
                .clone()
        };
        let dirty = self.cache_invalidated(bounds);
        if !dirty && self.volatile.get() == 0 {
            return self.revision.get();
        }
        // A volatile ancestor may move an otherwise pure frame projection.
        // Include frame dependents in that same publication, retaining the
        // clean nonvolatile fast path above and the existing single observer.
        let entries: Vec<_> = self
            .entries
            .borrow()
            .iter()
            .filter(|(_, e)| dirty || e.declaration.volatile() || e.declaration.requires_frame())
            .map(|(id, e)| (*id, e.clone(), Vec::new()))
            .collect();
        let resolve = || self.resolve_entries(arena, bounds, entries);
        if dirty {
            let revision = observer.revision();
            observer.track(resolve);
            observer.acknowledge(revision);
        } else {
            resolve();
        }
        self.served_structural.set(self.structural.get());
        self.finish(bounds)
    }
    fn resolve_entries(
        &self,
        arena: &WidgetArena,
        bounds: &crate::hit_test::WidgetBounds,
        mut entries: Vec<(WidgetId, Rc<Entry>, Vec<WidgetId>)>,
    ) {
        if entries
            .iter()
            .any(|(_, entry, _)| entry.declaration.requires_frame())
        {
            // Reuse recipient ancestry, including overlay root boundaries.
            // The same chain then feeds the conversion; no second geometry
            // traversal or rectangle cache supplies Frame's coordinates.
            // Only a frame projection reads its ancestry. Every other entry
            // resolves from its own rectangle and direction alone, so it needs
            // no chain and sorts ahead of all projections: an ancestor is then
            // always published before the frame that converts through it.
            for (id, entry, chain) in &mut entries {
                if entry.declaration.requires_frame() {
                    *chain = crate::hit_test::recipient_ancestry(arena, bounds, *id);
                }
            }
            entries.sort_by_key(|(id, entry, chain)| {
                (
                    entry.declaration.requires_frame(),
                    chain.len(),
                    id.raw().get(),
                )
            });
        }

        for (id, entry, chain) in entries {
            #[cfg(test)]
            self.evaluations.set(self.evaluations.get() + 1);
            assert!(
                !entry
                    .declaration
                    .sticky
                    .as_ref()
                    .is_some_and(|s| s.requires_frame),
                "frame-dependent sticky is circular: node {:?}, window {:?}",
                id,
                self.owner.get()
            );
            let next = bounds
                .get(id)
                .filter(|_| !arena.in_dropping_subtree(id))
                .map(|rect| {
                    let _tracking = SignalRuntime::push_widget_tracking(id, FieldTag::PaintOnly);
                    if entry.declaration.requires_frame() {
                        // Own sticky participates in recipient conversion;
                        // evaluate it once before Frame and reuse it below.
                        let sticky = entry
                            .declaration
                            .sticky
                            .as_ref()
                            .and_then(|s| (s.read)(rect, self.direction.borrow().get(), None));
                        let frame = Frame::for_mapping(arena, bounds, id, &chain, sticky);
                        entry.declaration.resolve_in(
                            self.direction.borrow().get(),
                            rect,
                            frame.as_ref(),
                            Some(sticky),
                            Some(id),
                        )
                    } else {
                        entry.declaration.resolve_in(
                            self.direction.borrow().get(),
                            rect,
                            None,
                            None,
                            Some(id),
                        )
                    }
                });
            if entry.visible(entry.resolved.borrow().as_ref()) != entry.visible(next.as_ref()) {
                self.visibility_changes.borrow_mut().insert(id);
            }
            if !same_mapping(entry.resolved.borrow().as_ref(), next.as_ref()) {
                *entry.resolved.borrow_mut() = next;
                self.revision.set(self.revision.get().wrapping_add(1));
            }
        }
    }

    /// Bootstrap new entries without re-evaluating any established mapping or
    /// clearing its observer dirt. The next normal publication still owns all
    /// pending old inputs and subscribes the new entries through the shared observer.
    pub(crate) fn publish_new_subtree(
        &self,
        arena: &WidgetArena,
        bounds: &crate::hit_test::WidgetBounds,
        ids: &HashSet<WidgetId>,
    ) -> u64 {
        assert_eq!(
            self.publication_readers.get(),
            0,
            "cannot initialize mapping during a frozen publication"
        );
        assert!(
            !self.preparing.replace(true),
            "recursive fresh mapping publication"
        );
        struct Guard<'a>(&'a Cell<bool>);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        let _guard = Guard(&self.preparing);
        let _owner = self.owner.get().map(SignalRuntime::push_subscription_owner);
        let entries: Vec<_> = self
            .entries
            .borrow()
            .iter()
            .filter(|(id, _)| ids.contains(id))
            .map(|(id, entry)| {
                assert!(
                    entry.resolved.borrow().is_none(),
                    "fresh publication cannot revisit established mapping {:?}",
                    id
                );
                (*id, entry.clone(), Vec::new())
            })
            .collect();
        self.resolve_entries(arena, bounds, entries);
        if self.published_revision.replace(self.revision.get()) != self.revision.get() {
            bounds.invalidate_geometry();
        }
        // Deliberately do not acknowledge the aggregate observer, served bounds
        // or structural generation: a partial initialization is not a full flush.
        self.revision.get()
    }

    fn finish(&self, bounds: &crate::hit_test::WidgetBounds) -> u64 {
        if self.published_revision.replace(self.revision.get()) != self.revision.get() {
            bounds.invalidate_geometry();
        }
        self.served_structural.set(self.structural.get());
        self.served_bounds.set(Some(bounds.generation()));
        *self.served_bounds_identity.borrow_mut() = Some(bounds.identity.clone());
        self.revision.get()
    }
    fn cache_invalidated(&self, bounds: &crate::hit_test::WidgetBounds) -> bool {
        self.served_bounds.get() != Some(bounds.generation())
            || self
                .served_bounds_identity
                .borrow()
                .as_ref()
                .is_none_or(|id| !Rc::ptr_eq(id, &bounds.identity))
            || self.structural.get() != self.served_structural.get()
            || self
                .observer
                .borrow()
                .as_ref()
                .is_some_and(|o| o.is_dirty())
    }
    pub fn needs_publication(&self, bounds: &crate::hit_test::WidgetBounds) -> bool {
        self.volatile.get() != 0 || self.cache_invalidated(bounds)
    }
    /// Re-resolve the volatile mappings when they are the ONLY reason a
    /// publication is due (nothing structural, no bounds change, no observed
    /// write). `Some(moved)` reports whether any resolved mapping changed;
    /// `None` means this was not such a publication and nothing ran — the
    /// caller owes the full preparation.
    pub(crate) fn publish_volatile_only(
        &self,
        arena: &WidgetArena,
        bounds: &crate::hit_test::WidgetBounds,
    ) -> Option<bool> {
        if self.volatile.get() == 0
            || self.publication_readers.get() != 0
            || self.preparing.get()
            || self.cache_invalidated(bounds)
        {
            return None;
        }
        let before = self.revision.get();
        Some(self.publish(arena, bounds) != before)
    }
    /// Published values only: diagnostics must never execute mapping closures.
    pub(crate) fn published(&self, id: WidgetId) -> Option<ResolvedMapping> {
        self.entries.borrow().get(&id).map_or_else(
            || Some(ResolvedMapping::default()),
            |entry| entry.resolved.borrow().clone(),
        )
    }
    pub fn get(&self, id: WidgetId, rect: Rect) -> ResolvedMapping {
        self.entries
            .borrow()
            .get(&id)
            .map_or_else(ResolvedMapping::default, |entry| {
                entry.resolved.borrow().clone().unwrap_or_else(|| {
                    entry.declaration.resolve_in(
                        self.direction.borrow().get(),
                        rect,
                        None,
                        None,
                        Some(id),
                    )
                })
            })
    }
}
fn bits(v: f32) -> u32 {
    if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}
fn rect_bits(r: Rect) -> [u32; 4] {
    [
        bits(r.origin.x),
        bits(r.origin.y),
        bits(r.size.width),
        bits(r.size.height),
    ]
}
fn same_mapping(a: Option<&ResolvedMapping>, b: Option<&ResolvedMapping>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return a.is_none() && b.is_none();
    };
    a.transform.as_array().map(bits) == b.transform.as_array().map(bits)
        && a.scroll.map(|p| [bits(p.x), bits(p.y)]) == b.scroll.map(|p| [bits(p.x), bits(p.y)])
        && a.clip.map(|c| (rect_bits(c.band), bits(c.corner_radius)))
            == b.clip.map(|c| (rect_bits(c.band), bits(c.corner_radius)))
        && a.surface.map(rect_bits) == b.surface.map(rect_bits)
        && a.visible == b.visible
        && a.skip == b.skip
        && a.hit_self == b.hit_self
        && a.sticky == b.sticky
        && a.hit_children == b.hit_children
}

#[cfg(test)]
mod registry_tests {
    use super::*;
    use crate::hit_test::WidgetBounds;
    use crate::{runtime::tests_support::on_main, PaintCtx, Renderable, Widget, WidgetArena};

    struct Node(Mapping);
    impl Renderable for Node {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Node {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn mapping(&self) -> Mapping {
            self.0.clone()
        }
    }
    fn setup(m: Mapping) -> (WidgetArena, WidgetBounds, WidgetId) {
        let mut arena = WidgetArena::new();
        let id = arena.insert_dyn(Box::new(Node(m))).0;
        let mut bounds = WidgetBounds::new();
        bounds.insert(id, Rect::new(0.0, 0.0, 100.0, 100.0));
        arena.mappings.publish(&arena, &bounds);
        (arena, bounds, id)
    }
    #[test]
    fn new_subtree_publication_preserves_existing_dirty_and_volatile_mapping_inputs() {
        on_main(|| {
            let source = Signal::new(11.0f32);
            let reads = Rc::new(Cell::new(0));
            let seen = reads.clone();
            let input = source.clone();
            let old = Mapping::new().transform(MappingValue::computed(move |_| {
                seen.set(seen.get() + 1);
                Affine::translate(input.get(), 0.0)
            }));
            let (mut arena, mut bounds, old_id) = setup(old);
            let before = reads.get();
            let old_value = arena.mappings.published(old_id).unwrap();
            source.set(37.0);
            let new_reads = Rc::new(Cell::new(0));
            let count = new_reads.clone();
            let new_id = arena
                .insert_dyn(Box::new(Node(Mapping::new().transform(
                    MappingValue::computed(move |_| {
                        count.set(count.get() + 1);
                        Affine::translate(7.0, 9.0)
                    }),
                ))))
                .0;
            bounds.insert(new_id, Rect::new(20.0, 30.0, 40.0, 50.0));
            arena
                .mappings
                .publish_new_subtree(&arena, &bounds, &HashSet::from([new_id]));
            assert_eq!(new_reads.get(), 1, "new mapping resolved exactly once");
            assert_eq!(
                reads.get(),
                before,
                "existing dirty/volatile callback must not execute"
            );
            assert_eq!(
                arena.mappings.published(old_id).unwrap().transform,
                old_value.transform,
                "existing published geometry remains frozen"
            );
            assert_eq!(
                arena.mappings.published(new_id).unwrap().transform,
                Affine::translate(7.0, 9.0)
            );
            assert!(
                arena.mappings.needs_publication(&bounds),
                "partial publication cannot acknowledge old pending work"
            );
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                arena
                    .mappings
                    .publish_new_subtree(&arena, &bounds, &HashSet::from([old_id]));
            }));
            assert!(
                result.is_err(),
                "fresh-only door rejects an established owner"
            );
            assert_eq!(reads.get(), before);
            arena.mappings.publish(&arena, &bounds);
            assert!(
                reads.get() > before,
                "ordinary publication still consumes existing pending input"
            );
            assert_eq!(
                arena.mappings.published(old_id).unwrap().transform,
                Affine::translate(37.0, 0.0)
            );
        });
    }
    #[test]
    fn direction_republishes_cached_projections_without_leaking_between_arenas() {
        on_main(|| {
            let declaration = Mapping::new().child_scroll(
                MappingValue::from(12.0_f32).with_direction(|x, direction| {
                    Some(
                        openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                            if direction.is_rtl() { 100.0 - x } else { x },
                            0.0,
                        ),
                    )
                }),
            );
            let (a, bounds_a, id_a) = setup(declaration.clone());
            let (b, bounds_b, id_b) = setup(declaration);
            let original = a.mapping_for(id_a, Rect::default()).scroll.unwrap();
            a.mappings.set_direction(LayoutDirection::Rtl);
            assert!(a.mappings.needs_publication(&bounds_a));
            a.mappings.publish(&a, &bounds_a);
            assert_eq!(a.mapping_for(id_a, Rect::default()).scroll.unwrap().x, 88.0);
            b.mappings.publish(&b, &bounds_b);
            assert_eq!(
                b.mapping_for(id_b, Rect::default()).scroll.unwrap(),
                original
            );
            a.mappings.set_direction(LayoutDirection::Ltr);
            a.mappings.publish(&a, &bounds_a);
            assert_eq!(
                a.mapping_for(id_a, Rect::default()).scroll.unwrap(),
                original
            );
        });
    }
    #[test]
    fn inert_nodes_allocate_no_mapping_records() {
        on_main(|| {
            let (arena, bounds, _) = setup(Mapping::new());
            assert!(arena.mappings.entries.borrow().is_empty());
            assert!(arena.mappings.observer.borrow().is_none());
            let generation = bounds.generation();
            for _ in 0..1000 {
                arena.mappings.publish(&arena, &bounds);
            }
            assert_eq!(generation, bounds.generation());
        });
    }
    #[test]
    fn tracked_publication_skips_unchanged_and_ignores_unrelated_writes() {
        on_main(|| {
            let x = Signal::new(1.0);
            let (arena, bounds, id) = setup(Mapping::new().transform(
                MappingValue::<f32>::from(x.clone()).map(|x| Affine::translate(x, 0.0)),
            ));
            let generation = bounds.generation();
            assert!(!arena.mappings.needs_publication(&bounds));
            Signal::new(2).set(3);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(generation, bounds.generation());
            x.set(4.0);
            assert!(arena.mappings.needs_publication(&bounds));
            arena.mappings.publish(&arena, &bounds);
            assert!(bounds.generation() > generation);
            assert_eq!(
                arena.mapping_for(id, Rect::default()).transform,
                Affine::translate(4.0, 0.0)
            );
            let generation = bounds.generation();
            x.set(4.0);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(generation, bounds.generation());
        });
    }
    #[test]
    fn volatile_computation_cannot_hide_a_cell_write() {
        on_main(|| {
            let x = Rc::new(Cell::new(1.0));
            let read = x.clone();
            let (arena, bounds, id) =
                setup(Mapping::new().transform(MappingValue::computed(move |_| {
                    Affine::translate(read.get(), 0.0)
                })));
            let generation = bounds.generation();
            x.set(5.0);
            arena.mappings.publish(&arena, &bounds);
            assert!(bounds.generation() > generation);
            assert_eq!(
                arena.mapping_for(id, Rect::default()).transform,
                Affine::translate(5.0, 0.0)
            );
        });
    }
    #[test]
    fn volatile_only_publication_reports_whether_a_mapping_moved() {
        on_main(|| {
            let x = Rc::new(Cell::new(1.0));
            let read = x.clone();
            let (arena, mut bounds, id) =
                setup(Mapping::new().transform(MappingValue::computed(move |_| {
                    Affine::translate(read.get(), 0.0)
                })));
            // Unchanged inputs: re-read, nothing moved, no generation bump.
            let generation = bounds.generation();
            assert_eq!(
                arena.mappings.publish_volatile_only(&arena, &bounds),
                Some(false)
            );
            assert_eq!(bounds.generation(), generation);
            // A cell write is seen and reported.
            x.set(5.0);
            assert_eq!(
                arena.mappings.publish_volatile_only(&arena, &bounds),
                Some(true)
            );
            assert!(bounds.generation() > generation);
            assert_eq!(
                arena.mapping_for(id, Rect::default()).transform,
                Affine::translate(5.0, 0.0)
            );
            // Anything beyond volatility (here: moved bounds) is not this
            // publication: nothing runs, the caller owes the full pass.
            bounds.insert(id, Rect::new(1.0, 2.0, 30.0, 40.0));
            assert_eq!(arena.mappings.publish_volatile_only(&arena, &bounds), None);
            // No volatile mapping at all: likewise not this publication.
            let (arena, bounds, _) = setup(Mapping::new());
            assert_eq!(arena.mappings.publish_volatile_only(&arena, &bounds), None);
        });
    }
    #[test]
    fn removed_declaration_releases_observer_dependencies() {
        on_main(|| {
            let x = Signal::new(true);
            let (mut arena, bounds, id) = setup(Mapping::new().visible(x.clone()));
            arena.remove(id);
            arena.mappings.publish(&arena, &bounds);
            let generation = bounds.generation();
            x.set(false);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(generation, bounds.generation());
            assert!(arena.mappings.observer.borrow().is_none());
            assert!(arena.mappings.entries.borrow().is_empty());
        });
    }
    #[test]
    fn bounds_change_recomputes_clip_and_stabilizes() {
        on_main(|| {
            let (arena, mut bounds, id) = setup(
                Mapping::new()
                    .clip(MappingValue::from(()).with_bounds(|(), b| Some(ChildClip::square(b)))),
            );
            let next = Rect::new(10.0, 20.0, 30.0, 40.0);
            bounds.insert(id, next);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(arena.mapping_for(id, next).clip.unwrap().band, next);
            let generation = bounds.generation();
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(generation, bounds.generation());
        });
    }
    #[test]
    fn same_signal_in_two_windows_publishes_independently() {
        on_main(|| {
            let x = Signal::new(true);
            let (a, ba, ia) = setup(Mapping::new().visible(x.clone()));
            let (b, bb, ib) = setup(Mapping::new().visible(x.clone()));
            x.set(false);
            a.mappings.publish(&a, &ba);
            assert!(a.mapping_for(ia, Rect::default()).skip);
            assert!(!b.mapping_for(ib, Rect::default()).skip);
            b.mappings.publish(&b, &bb);
            assert!(b.mapping_for(ib, Rect::default()).skip);
        });
    }
    #[test]
    fn stable_nan_and_signed_zero_do_not_churn_generations() {
        on_main(|| {
            let x = Rc::new(Cell::new(f32::NAN));
            let read = x.clone();
            let (arena, bounds, _) =
                setup(Mapping::new().transform(MappingValue::computed(move |_| {
                    Affine::translate(read.get(), 0.0)
                })));
            let generation = bounds.generation();
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(generation, bounds.generation());
            x.set(0.0);
            arena.mappings.publish(&arena, &bounds);
            let generation = bounds.generation();
            x.set(-0.0);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(generation, bounds.generation());
        });
    }
    #[test]
    fn replacing_declaration_detaches_previous_source() {
        on_main(|| {
            let old = Signal::new(true);
            let next = Signal::new(true);
            let (arena, bounds, id) = setup(Mapping::new().visible(old.clone()));
            arena
                .mappings
                .insert(id, Mapping::new().visible(next.clone()));
            arena.mappings.publish(&arena, &bounds);
            let evaluations = arena.mappings.evaluations.get();
            old.set(false);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(arena.mappings.evaluations.get(), evaluations);
            assert!(!arena.mapping_for(id, Rect::default()).skip);
            next.set(false);
            arena.mappings.publish(&arena, &bounds);
            assert!(arena.mapping_for(id, Rect::default()).skip);
        });
    }
    #[test]
    fn write_during_evaluation_remains_pending_for_next_publication() {
        on_main(|| {
            let signal = Signal::new(1.0f32);
            let read = signal.clone();
            let first = Cell::new(true);
            let (arena, bounds, id) =
                setup(Mapping::new().transform(MappingValue::computed(move |_| {
                    let value = read.get();
                    if first.replace(false) {
                        read.set(2.0);
                    }
                    Affine::translate(value, 0.0)
                })));
            assert_eq!(
                arena.mapping_for(id, Rect::default()).transform,
                Affine::translate(1.0, 0.0)
            );
            assert!(arena
                .mappings
                .observer
                .borrow()
                .as_ref()
                .unwrap()
                .is_dirty());
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                arena.mapping_for(id, Rect::default()).transform,
                Affine::translate(2.0, 0.0)
            );
            assert!(!arena
                .mappings
                .observer
                .borrow()
                .as_ref()
                .unwrap()
                .is_dirty());
        });
    }
    #[test]
    fn equal_generation_bounds_stores_are_not_interchangeable() {
        on_main(|| {
            let (arena, bounds, id) = setup(
                Mapping::new()
                    .clip(MappingValue::from(()).with_bounds(|(), b| Some(ChildClip::square(b)))),
            );
            let original = bounds.get(id).unwrap();
            let changed = Rect::new(5.0, 7.0, 30.0, 40.0);
            let mut snapshot = bounds.snapshot();
            snapshot.insert(id, changed);
            bounds.invalidate_geometry();
            assert_eq!(bounds.generation(), snapshot.generation());
            arena.mappings.publish(&arena, &bounds);
            arena.mappings.publish(&arena, &snapshot);
            assert_eq!(arena.mapping_for(id, changed).clip.unwrap().band, changed);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(arena.mapping_for(id, original).clip.unwrap().band, original);
        });
    }

    #[test]
    fn hit_self_default_is_inert_but_false_declaration_is_published() {
        on_main(|| {
            assert!(Mapping::new().is_default());
            assert!(ResolvedMapping::default().hit_self);
            assert!(!Mapping::new().hit_self(false).is_default());
            let (arena, bounds, id) = setup(Mapping::new().hit_self(false));
            assert!(
                arena.mappings.entries.borrow().contains_key(&id),
                "the sole hit policy cannot be discarded as an identity declaration"
            );
            assert!(!arena.mapping_for(id, Rect::default()).hit_self);
            assert!(
                crate::hit_test::hit_test(&arena, &bounds, id, Point::new(10.0, 10.0)).is_empty()
            );
            let (identity, _, _) = setup(Mapping::new());
            assert!(identity.mappings.entries.borrow().is_empty());
            assert!(identity.mappings.observer.borrow().is_none());
        });
    }

    #[test]
    fn hit_self_signal_republishes_hits_without_repeated_work() {
        on_main(|| {
            let enabled = Signal::new(true);
            let (mut arena, bounds, id) = setup(Mapping::new().hit_self(enabled.clone()));
            let fixed_rect = bounds.get(id);
            let p = Point::new(10.0, 10.0);
            assert_eq!(crate::hit_test::hit_test(&arena, &bounds, id, p), vec![id]);
            for value in [false, true] {
                let generation = bounds.generation();
                let evaluations = arena.mappings.evaluations.get();
                enabled.set(value);
                assert!(arena.mappings.needs_publication(&bounds));
                arena.mappings.publish(&arena, &bounds);
                assert_eq!(arena.mapping_for(id, Rect::default()).hit_self, value);
                assert!(
                    bounds.generation() > generation,
                    "same_mapping must publish self-hit changes even when every rectangle is fixed"
                );
                assert_eq!(bounds.get(id), fixed_rect);
                assert_eq!(arena.mappings.evaluations.get(), evaluations + 1);
                let settled_generation = bounds.generation();
                let expected = if value { vec![id] } else { Vec::new() };
                assert_eq!(crate::hit_test::hit_test(&arena, &bounds, id, p), expected);
                arena.mappings.publish(&arena, &bounds);
                assert_eq!(bounds.generation(), settled_generation);
                assert_eq!(
                    arena.mappings.evaluations.get(),
                    evaluations + 1,
                    "stable hit queries must reuse the publication"
                );
            }
            arena.remove(id);
            arena.mappings.publish(&arena, &bounds);
            let generation = bounds.generation();
            enabled.set(false);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(bounds.generation(), generation);
            assert!(arena.mappings.entries.borrow().is_empty());
            assert!(arena.mappings.observer.borrow().is_none());
        });
    }

    #[test]
    fn hit_self_computed_input_keeps_volatile_semantics() {
        on_main(|| {
            let enabled = Rc::new(Cell::new(true));
            let read = Rc::clone(&enabled);
            let declaration = Mapping::new().hit_self(MappingValue::computed(move |_| read.get()));
            assert!(declaration.volatile());
            let (arena, bounds, id) = setup(declaration);
            let generation = bounds.generation();
            enabled.set(false);
            arena.mappings.publish(&arena, &bounds);
            assert!(!arena.mapping_for(id, Rect::default()).hit_self);
            assert!(bounds.generation() > generation);
            let generation = bounds.generation();
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                bounds.generation(),
                generation,
                "equal computed results must not churn the hit generation"
            );
        });
    }

    // Explicit origin of this publication fixture. Production local crossings
    // use GeometryBounds provenance; kernel tests exercise the arithmetic step
    // with their declared origin, without reviving a second Frame-only door.
    const FRAME_CHILD_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Committed> =
        openapp_geo::space::Point::new(30.0, 40.0);

    struct FrameParent {
        child: WidgetId,
        declaration: Mapping,
    }
    impl Renderable for FrameParent {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for FrameParent {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn mapping(&self) -> Mapping {
            self.declaration.clone()
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.push(self.child);
        }
    }
    fn frame_tree(
        parent: Mapping,
        child: Mapping,
    ) -> (WidgetArena, WidgetBounds, WidgetId, WidgetId) {
        let mut arena = WidgetArena::new();
        arena.set_owning_window_raw(17);
        // Allocate the recipient first: ID order is not ancestor order.
        let child = arena.insert_dyn(Box::new(Node(child))).0;
        let parent = arena
            .insert_dyn(Box::new(FrameParent {
                child,
                declaration: parent,
            }))
            .0;
        assert_eq!(arena.parent_of(child), Some(parent));
        let mut bounds = WidgetBounds::new();
        bounds.insert(parent, Rect::new(10.0, 20.0, 200.0, 160.0));
        bounds.insert(
            child,
            Rect::new(FRAME_CHILD_ORIGIN.x, FRAME_CHILD_ORIGIN.y, 50.0, 30.0),
        );
        (arena, bounds, parent, child)
    }
    fn local_translation(
        point: openapp_geo::space::Point<openapp_geo::space::Window>,
        frame: &Frame<'_>,
    ) -> Affine {
        let local = frame
            .window_to_local_at(point, FRAME_CHILD_ORIGIN)
            .expect("fixture has an invertible ancestor chain");
        Affine::translate(local.x, local.y)
    }

    #[test]
    fn frame_projection_uses_current_ancestors_and_reuses_clean_publication() {
        on_main(|| {
            let transform = Signal::new(Affine::translate(12.0, 8.0));
            let declaration = Mapping::new().transform(
                MappingValue::from(
                    openapp_geo::space::Point::<openapp_geo::space::Window>::new(70.0, 95.0),
                )
                .with_frame(local_translation),
            );
            let (arena, bounds, parent, child) = frame_tree(
                Mapping::new().transform(transform.clone()).child_scroll(
                    crate::MappingValue::from(Some(openapp_geo::space::Point::<
                        openapp_geo::space::Content,
                    >::new(4.0, 6.0))),
                ),
                declaration,
            );
            assert!(child.raw().get() < parent.raw().get());
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                arena.mapping_for(child, Rect::default()).transform,
                Affine::translate(32.0, 53.0)
            );
            transform.set(Affine::translate(24.0, 16.0));
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                arena.mapping_for(child, Rect::default()).transform,
                Affine::translate(20.0, 45.0),
                "the first publication after an ancestor write must use its new mapping"
            );
            let evaluations = arena.mappings.evaluations.get();
            let generation = bounds.generation();
            for _ in 0..20 {
                arena.mappings.publish(&arena, &bounds);
            }
            assert_eq!(arena.mappings.evaluations.get(), evaluations);
            assert_eq!(bounds.generation(), generation);
        });
    }

    #[test]
    fn frame_projection_refreshes_after_a_volatile_ancestor_without_a_signal_write() {
        on_main(|| {
            let offset = Rc::new(Cell::new(5.0));
            let read = offset.clone();
            let (arena, bounds, _, child) = frame_tree(
                Mapping::new().transform(MappingValue::computed(move |_| {
                    Affine::translate(read.get(), 0.0)
                })),
                Mapping::new().transform(
                    MappingValue::from(
                        openapp_geo::space::Point::<openapp_geo::space::Window>::new(70.0, 95.0),
                    )
                    .with_frame(local_translation),
                ),
            );
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                arena.mapping_for(child, Rect::default()).transform,
                Affine::translate(35.0, 55.0)
            );
            offset.set(25.0);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                arena.mapping_for(child, Rect::default()).transform,
                Affine::translate(15.0, 55.0)
            );
        });
    }

    #[test]
    fn ordinary_sticky_is_resolved_once_before_frame_projection() {
        on_main(|| {
            let reads = Rc::new(Cell::new(0));
            let count = reads.clone();
            let child = Mapping::new()
                .sticky(MappingValue::computed(move |_| {
                    count.set(count.get() + 1);
                    Some(StickyEdge::Top)
                }))
                .transform(
                    MappingValue::from(
                        openapp_geo::space::Point::<openapp_geo::space::Window>::new(30.0, 20.0),
                    )
                    .with_frame(local_translation),
                );
            let (arena, bounds, _, child) = frame_tree(
                Mapping::new().child_scroll(crate::MappingValue::from(Some(
                    openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 60.0),
                ))),
                child,
            );
            arena.mappings.publish(&arena, &bounds);
            // Own committed y40, viewport y20, scroll60 -> pin40. Window y20
            // is committed y40 and therefore local y0. The value cannot come
            // from the previous (absent) sticky publication.
            assert_eq!(
                arena.mapping_for(child, Rect::default()).transform,
                Affine::IDENTITY
            );
            assert_eq!(
                arena.mapping_for(child, Rect::default()).sticky,
                Some(StickyEdge::Top)
            );
            assert_eq!(reads.get(), 1);
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                reads.get(),
                2,
                "one ordinary sticky read per volatile preparation"
            );
        });
    }

    #[test]
    fn frame_dependent_sticky_is_rejected_with_node_and_window_in_all_builds() {
        on_main(|| {
            let (arena, bounds, _, child) = frame_tree(
                Mapping::new(),
                Mapping::new()
                    .sticky(MappingValue::from(()).with_frame(|(), _| Some(StickyEdge::Top))),
            );
            let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                arena.mappings.publish(&arena, &bounds);
            }))
            .expect_err("a frame cannot depend on its own sticky placement");
            let message = error
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| error.downcast_ref::<&str>().copied())
                .unwrap_or("");
            assert_eq!(
                message,
                format!(
                    "frame-dependent sticky is circular: node {:?}, window Some(17)",
                    child
                )
            );
        });
    }

    #[test]
    fn absent_frame_and_singular_ancestor_hide_without_changing_dispatch_fallback() {
        on_main(|| {
            let value = MappingValue::from(
                openapp_geo::space::Point::<openapp_geo::space::Window>::new(40.0, 50.0),
            )
            .with_frame(|point, frame| frame.window_to_local_at(point, FRAME_CHILD_ORIGIN));
            let declaration =
                Mapping::new()
                    .visible(value.clone().map(|point| point.is_some()))
                    .transform(value.map(|point| {
                        point.map_or(Affine::IDENTITY, |p| Affine::translate(p.x, p.y))
                    }));
            let standalone =
                declaration.resolve(LayoutDirection::Ltr, Rect::new(10.0, 20.0, 100.0, 200.0));
            assert!(!standalone.visible && standalone.skip);
            let (arena, bounds, _, child) = frame_tree(
                Mapping::new().transform(Affine::scale(0.0, 1.0)),
                declaration,
            );
            arena.mappings.publish(&arena, &bounds);
            let published = arena.mapping_for(child, Rect::default());
            assert!(!published.visible && published.skip);
            assert_eq!(published.transform, Affine::IDENTITY);
            let mapping =
                crate::hit_test::recipient_mapping_from_published(&arena, &bounds, child).unwrap();
            let point = Point::new(40.0, 50.0);
            assert_eq!(mapping.try_map_position(point), None);
            assert_eq!(
                mapping.map_position(point),
                openapp_geo::space::Point::<openapp_geo::space::Committed>::new(40.0, 50.0),
                "legacy captured-event fallback stays unchanged"
            );
        });
    }

    #[test]
    fn frame_key_rejects_stale_publication_and_preserves_receiving_window_direction() {
        on_main(|| {
            let (arena, bounds, _, child) = frame_tree(Mapping::new(), Mapping::new());
            let chain = crate::hit_test::recipient_ancestry(&arena, &bounds, child);
            arena.mappings.set_direction(LayoutDirection::Rtl);
            let frame = Frame::for_mapping(&arena, &bounds, child, &chain, None).unwrap();
            assert_eq!(frame.window().raw().get(), 17);
            assert_eq!(frame.direction(), LayoutDirection::Rtl);
            assert_eq!(
                frame.local_bounds(),
                openapp_geo::space::Rect::new(0.0, 0.0, 50.0, 30.0)
            );
            let point = openapp_geo::space::Point::new(35.0, 47.0);
            assert_eq!(
                frame.window_to_committed(point),
                Some(openapp_geo::space::Point::new(35.0, 47.0))
            );
            assert_eq!(
                frame.window_to_local_at(point, FRAME_CHILD_ORIGIN),
                Some(openapp_geo::space::Point::new(5.0, 7.0))
            );
            bounds.invalidate_geometry();
            assert_eq!(
                frame.window_to_local_at(point, FRAME_CHILD_ORIGIN),
                None,
                "borrowed provenance must not silently accept a stale generation"
            );
            let second = Frame::for_mapping(&arena, &bounds, child, &chain, None).unwrap();
            arena.mappings.set_direction(LayoutDirection::Ltr);
            assert_eq!(
                second.window_to_local_at(point, FRAME_CHILD_ORIGIN),
                None,
                "direction is part of the same publication identity"
            );
        });
    }

    #[test]
    fn cloned_frame_projection_reads_and_derives_once_per_entry_publication() {
        on_main(|| {
            let reads = Rc::new(Cell::new(0));
            let projections = Rc::new(Cell::new(0));
            let source_reads = reads.clone();
            let projection_reads = projections.clone();
            let placement = MappingValue::computed(move |_| {
                source_reads.set(source_reads.get() + 1);
                (
                    projection_reads.clone(),
                    openapp_geo::space::Point::<openapp_geo::space::Window>::new(70.0, 95.0),
                )
            })
            .with_frame(|(count, point), frame| {
                count.set(count.get() + 1);
                frame.window_to_local_at(point, FRAME_CHILD_ORIGIN)
            });
            let declaration =
                Mapping::new()
                    .visible(placement.clone().map(|point| point.is_some()))
                    .transform(placement.map(|point| {
                        point.map_or(Affine::IDENTITY, |p| Affine::translate(p.x, p.y))
                    }));
            let (arena, bounds, _, child) = frame_tree(
                Mapping::new().transform(Affine::translate(12.0, 8.0)),
                declaration.clone(),
            );
            arena.mappings.publish(&arena, &bounds);
            assert!(arena.mapping_for(child, Rect::default()).visible);
            assert_eq!(
                arena.mapping_for(child, Rect::default()).transform,
                Affine::translate(28.0, 47.0)
            );
            assert_eq!(
                (reads.get(), projections.get()),
                (1, 1),
                "visible and transform consume one shared frame projection result"
            );
            arena.mappings.publish(&arena, &bounds);
            assert_eq!((reads.get(), projections.get()), (2, 2),
                "volatile source recomputes at a new publication; its result is not a persistent cache");
            let (mut other, other_bounds, _, other_child) = frame_tree(
                Mapping::new().transform(Affine::translate(14.0, 8.0)),
                declaration,
            );
            other.set_owning_window_raw(19);
            assert_ne!(
                child, other_child,
                "live arenas mint process-unique ids; the two recipients are distinct"
            );
            other.mappings.publish(&other, &other_bounds);
            assert_eq!(
                other.mapping_for(other_child, Rect::default()).transform,
                Affine::translate(26.0, 47.0)
            );
            assert_eq!(
                (reads.get(), projections.get()),
                (3, 3),
                "shared declaration identity cannot reuse another recipient's Frame result"
            );
        });
    }

    #[test]
    fn visibility_journal_tracks_actual_transitions_not_pointer_transparency() {
        on_main(|| {
            let shown = Signal::new(true);
            let skip = Signal::new(false);
            let (arena, bounds, id) = setup(
                Mapping::new()
                    .visible(shown.clone())
                    .skip_hits(skip.clone()),
            );
            assert!(arena.mappings.take_visibility_changes().is_empty());
            skip.set(true);
            arena.mappings.publish(&arena, &bounds);
            assert!(arena.mapping_for(id, Rect::default()).skip);
            assert!(arena.mappings.published_visible(id));
            assert!(arena.mappings.take_visibility_changes().is_empty());
            for visible in [false, true] {
                shown.set(visible);
                arena.mappings.publish(&arena, &bounds);
                assert_eq!(arena.mappings.published_visible(id), visible);
                assert_eq!(arena.mappings.take_visibility_changes(), vec![id]);
                assert!(
                    arena.mappings.take_visibility_changes().is_empty(),
                    "one drain consumes the actual change"
                );
                arena.mappings.publish(&arena, &bounds);
                assert!(
                    arena.mappings.take_visibility_changes().is_empty(),
                    "equal publication is not a new transition"
                );
            }
        });
    }

    #[test]
    fn visibility_journal_catches_frame_result_changes_from_an_ancestor() {
        on_main(|| {
            let transform = Signal::new(Affine::IDENTITY);
            let child = Mapping::new().visible(
                MappingValue::from(
                    openapp_geo::space::Point::<openapp_geo::space::Window>::new(40.0, 50.0),
                )
                .with_frame(|point, frame| {
                    frame
                        .window_to_local_at(point, FRAME_CHILD_ORIGIN)
                        .is_some()
                }),
            );
            let (arena, bounds, parent, child) =
                frame_tree(Mapping::new().transform(transform.clone()), child);
            arena.mappings.publish(&arena, &bounds);
            assert!(arena.mappings.published_visible(child));
            assert_eq!(arena.mappings.take_visibility_changes(), vec![child]);
            for (mapping, visible) in [(Affine::scale(0.0, 1.0), false), (Affine::IDENTITY, true)] {
                transform.set(mapping);
                arena.mappings.publish(&arena, &bounds);
                assert!(arena.mappings.published_visible(parent));
                assert_eq!(arena.mappings.published_visible(child), visible);
                assert_eq!(arena.mappings.take_visibility_changes(), vec![child],
                    "the resolved child transition owns the notification, not the changed ancestor signal");
            }
        });
    }

    #[test]
    fn visibility_journal_replacement_and_retirement_follow_the_mapping_owner() {
        on_main(|| {
            let (arena, bounds, id) = setup(Mapping::new().visible(false));
            assert_eq!(arena.mappings.take_visibility_changes(), vec![id]);
            arena.mappings.insert(id, Mapping::new());
            arena.mappings.publish(&arena, &bounds);
            assert!(arena.mappings.published_visible(id));
            assert_eq!(
                arena.mappings.take_visibility_changes(),
                vec![id],
                "removing the hidden declaration restores identity visibility"
            );
            arena.mappings.insert(id, Mapping::new().visible(false));
            arena.mappings.publish(&arena, &bounds);
            assert!(!arena.mappings.published_visible(id));
            arena.mappings.retire();
            assert!(
                arena.mappings.take_visibility_changes().is_empty(),
                "retired owner retains no deferred AX work"
            );
        });
    }

    #[test]
    fn publication_view_nests_unwinds_and_preserves_the_next_change() {
        on_main(|| {
            let shown = Signal::new(true);
            let (arena, bounds, id) = setup(Mapping::new().visible(shown.clone()));
            let outer = arena.mappings.hold_publication(&arena, &bounds);
            assert_eq!(arena.mappings.publication_readers.get(), 1);
            shown.set(false);
            let nested = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _inner = arena.mappings.hold_publication(&arena, &bounds);
                assert_eq!(arena.mappings.publication_readers.get(), 2);
                assert!(
                    arena.mappings.published_visible(id),
                    "one AX view remains immutable through nested bounds reads"
                );
                panic!("publication view unwind control");
            }));
            assert!(nested.is_err());
            assert_eq!(arena.mappings.publication_readers.get(), 1);
            assert!(arena.mappings.take_visibility_changes().is_empty());
            drop(outer);
            assert_eq!(arena.mappings.publication_readers.get(), 0);
            assert!(
                arena.mappings.needs_publication(&bounds),
                "source dirt must survive the read-only view"
            );
            arena.mappings.publish(&arena, &bounds);
            assert!(!arena.mappings.published_visible(id));
            assert_eq!(arena.mappings.take_visibility_changes(), vec![id]);
            let escaped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _view = arena.mappings.hold_publication(&arena, &bounds);
                shown.set(true);
                panic!("outer publication view unwind control");
            }));
            assert!(escaped.is_err());
            assert_eq!(arena.mappings.publication_readers.get(), 0);
            arena.mappings.publish(&arena, &bounds);
            assert!(arena.mappings.published_visible(id));
            assert_eq!(arena.mappings.take_visibility_changes(), vec![id]);
        });
    }

    #[test]
    fn ax_visibility_uses_recipient_roots_and_keeps_skip_hits_independent() {
        on_main(|| {
            let (arena, mut bounds, _, child) = frame_tree(
                Mapping::new().visible(false),
                Mapping::new().skip_hits(true),
            );
            arena.mappings.publish(&arena, &bounds);
            assert!(!crate::hit_test::mapping_visible_from_published(
                &arena, &bounds, child
            ));
            arena.transition(
                child,
                crate::lifecycle::Transition::Root {
                    kind: crate::OverlayKind::Popup,
                    active: true,
                },
            );
            bounds.push_overlay_z(child);
            assert!(crate::hit_test::mapping_visible_from_published(&arena, &bounds, child),
                "an independently mounted visual root does not inherit its declaration parent's Mapping visibility");
            assert!(
                arena.mapping_for(child, Rect::default()).skip,
                "pointer transparency remains true and does not suppress AX"
            );
        });
    }

    #[test]
    fn geometry_handle_window_crossing_rejects_foreign_owner_store_and_retirement() {
        on_main(|| {
            let (arena, mut bounds, parent, child) = frame_tree(
                Mapping::new()
                    .transform(Affine::translate(12.0, 8.0))
                    .child_scroll(crate::MappingValue::from(Some(
                        openapp_geo::space::Point::<openapp_geo::space::Content>::new(4.0, 6.0),
                    ))),
                Mapping::new(),
            );
            let window =
                openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(17).unwrap());
            let other_window =
                openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(18).unwrap());
            let direction = Signal::new(LayoutDirection::Ltr);
            let source = bounds.observe(child);
            let geometry = crate::GeometryBounds::default();
            let unbind =
                crate::GeometryMount::bounds(&geometry).bind(crate::GeometryBinding::mounted(
                    source.clone(),
                    direction.read_only(),
                    Signal::new_shared_payload(None).read_only(),
                    Rc::new(|| None),
                    window,
                    child,
                    bounds.identity.clone(),
                ));
            let other_node = crate::GeometryBounds::default();
            crate::GeometryMount::bounds(&other_node).bind(crate::GeometryBinding::mounted(
                bounds.observe(parent),
                direction.read_only(),
                Signal::new_shared_payload(None).read_only(),
                Rc::new(|| None),
                window,
                parent,
                bounds.identity.clone(),
            ));
            let detached = crate::GeometryBounds::default();
            crate::GeometryMount::bounds(&detached).bind(source);
            arena.mappings.publish(&arena, &bounds);
            let mut foreign = bounds.snapshot();
            assert_eq!(
                foreign.generation(),
                bounds.generation(),
                "numeric generations deliberately collide"
            );
            let other_store = crate::GeometryBounds::default();
            crate::GeometryMount::bounds(&other_store).bind(crate::GeometryBinding::mounted(
                foreign.observe(child),
                direction.read_only(),
                Signal::new_shared_payload(None).read_only(),
                Rc::new(|| None),
                window,
                child,
                foreign.identity.clone(),
            ));
            let chain = crate::hit_test::recipient_ancestry(&arena, &bounds, child);
            let frame = Frame::for_mapping(&arena, &bounds, child, &chain, None).unwrap();
            let point = openapp_geo::space::Point::new(70.0, 95.0);
            assert_eq!(
                geometry.window_to_local(&frame, window, point),
                Some(openapp_geo::space::Point::new(32.0, 53.0))
            );
            assert_eq!(
                geometry.to_window(&frame, openapp_geo::space::Point::new(32.0, 53.0)),
                Some(point)
            );
            assert_eq!(
                other_node.to_window(&frame, openapp_geo::space::Point::new(0.0, 0.0)),
                None
            );
            assert_eq!(
                geometry.window_to_local(&frame, other_window, point),
                None,
                "foreign source window"
            );
            assert_eq!(
                other_node.window_to_local(&frame, window, point),
                None,
                "another real node cannot use this frame"
            );
            assert_eq!(
                other_store.window_to_local(&frame, window, point),
                None,
                "same window/node/generation does not authorize another bounds store"
            );
            assert_eq!(
                detached.window_to_local(&frame, window, point),
                None,
                "a fixture cannot claim a mounted frame"
            );
            assert_eq!(
                crate::GeometryBounds::default().window_to_local(&frame, window, point),
                None,
                "unbound handle"
            );
            bounds.invalidate_geometry();
            assert_eq!(
                geometry.window_to_local(&frame, window, point),
                None,
                "stale publication"
            );
            let current = Frame::for_mapping(&arena, &bounds, child, &chain, None).unwrap();
            assert!(geometry.window_to_local(&current, window, point).is_some());
            unbind.run();
            assert_eq!(
                geometry.window_to_local(&current, window, point),
                None,
                "withdrawn mounted binding"
            );
        });
    }

    #[test]
    fn geometry_handle_projection_uses_its_derived_origin_and_singular_has_no_fallback() {
        on_main(|| {
            let transform = Signal::new(Affine::scale(0.0, 1.0));
            let (arena, mut bounds, _, child) =
                frame_tree(Mapping::new().transform(transform.clone()), Mapping::new());
            let window =
                openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(17).unwrap());
            let direction = Signal::new(LayoutDirection::Ltr);
            let geometry = crate::GeometryBounds::default();
            let input = crate::GeometryBinding::mounted(
                bounds.observe(child),
                direction.read_only(),
                Signal::new_shared_payload(None).read_only(),
                Rc::new(|| None),
                window,
                child,
                bounds.identity.clone(),
            );
            crate::GeometryMount::bounds(&geometry).bind(input.map_bounds(|source| {
                openapp_signals::derived_with_eq(
                    |a, b| a == b,
                    move || {
                        source.get().map(|mut rect| {
                            rect.origin.x += 5.0;
                            rect.origin.y += 7.0;
                            rect
                        })
                    },
                )
            }));
            SignalRuntime::settle_derived();
            let chain = crate::hit_test::recipient_ancestry(&arena, &bounds, child);
            arena.mappings.publish(&arena, &bounds);
            let singular = Frame::for_mapping(&arena, &bounds, child, &chain, None).unwrap();
            let point = openapp_geo::space::Point::new(40.0, 55.0);
            assert_eq!(geometry.window_to_local(&singular, window, point), None);
            assert_eq!(
                geometry.to_window(&singular, openapp_geo::space::Point::new(0.0, 0.0)),
                None
            );
            transform.set(Affine::IDENTITY);
            arena.mappings.publish(&arena, &bounds);
            let restored = Frame::for_mapping(&arena, &bounds, child, &chain, None).unwrap();
            assert_eq!(
                geometry.window_to_local(&restored, window, point),
                Some(openapp_geo::space::Point::new(5.0, 8.0)),
                "the inline origin is subtracted once after the shared inverse mapping"
            );
        });
    }

    #[test]
    fn popup_region_uses_one_live_owner_mapping_and_rejects_retirement() {
        on_main(|| {
            let transform = Signal::new(Affine::translate(12.0, 8.0));
            let (mut arena, mut bounds, parent, child) = frame_tree(
                Mapping::new().transform(transform.clone()).child_scroll(
                    crate::MappingValue::from(Some(openapp_geo::space::Point::<
                        openapp_geo::space::Content,
                    >::new(4.0, 6.0))),
                ),
                Mapping::new(),
            );
            let window =
                openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(17).unwrap());
            let direction = Signal::new(LayoutDirection::Ltr);
            let geometry = crate::GeometryBounds::default();
            let unbind =
                crate::GeometryMount::bounds(&geometry).bind(crate::GeometryBinding::mounted(
                    bounds.observe(child),
                    direction.read_only(),
                    Signal::new_shared_payload(None).read_only(),
                    Rc::new(|| None),
                    window,
                    child,
                    bounds.identity.clone(),
                ));
            let inset = Signal::new(2.0_f32);
            let reads = Rc::new(Cell::new(0));
            let read_inset = inset.clone();
            let read_count = reads.clone();
            let region = crate::PopupRegion::new(geometry.clone(), move |_| {
                read_count.set(read_count.get() + 1);
                Some(openapp_geo::space::Rect::new(
                    read_inset.get(),
                    3.0,
                    10.0,
                    5.0,
                ))
            });
            arena.mappings.publish(&arena, &bounds);
            let before = arena.mappings.evaluations.get();
            assert_eq!(
                region.resolve(&arena, &bounds),
                Some((openapp_geo::Rect::new(40.0, 45.0, 10.0, 5.0), false))
            );
            assert_eq!(reads.get(), 1, "one live region evaluation per resolve");
            assert_eq!(
                arena.mappings.evaluations.get(),
                before,
                "resolution reads published mappings, never reruns producers"
            );
            transform.set(Affine::translate(24.0, 16.0));
            arena.mappings.publish(&arena, &bounds);
            assert_eq!(
                region.resolve(&arena, &bounds).unwrap().0.origin,
                openapp_geo::Point::new(52.0, 53.0)
            );
            inset.set(7.0);
            assert_eq!(
                region.resolve(&arena, &bounds).unwrap().0.origin,
                openapp_geo::Point::new(57.0, 53.0),
                "live row input, no preparation snapshot"
            );
            let trailing = region.clone().trailing_point();
            assert_eq!(trailing.resolve(&arena, &bounds).unwrap().0.origin.x, 67.0);
            direction.set(LayoutDirection::Rtl);
            assert_eq!(trailing.resolve(&arena, &bounds).unwrap().0.origin.x, 57.0);
            transform.set(Affine::scale(0.0, 1.0));
            arena.mappings.publish(&arena, &bounds);
            assert!(
                region.resolve(&arena, &bounds).is_none(),
                "singular owner has no origin fallback"
            );
            transform.set(Affine::IDENTITY);
            arena.mappings.publish(&arena, &bounds);
            let mut other_store = WidgetBounds::new();
            other_store.insert(parent, bounds.get(parent).unwrap());
            other_store.insert(child, bounds.get(child).unwrap());
            assert!(
                region.resolve(&arena, &other_store).is_none(),
                "equal numeric IDs cannot authorize another bounds domain"
            );
            arena.set_owning_window_raw(18);
            assert!(
                region.resolve(&arena, &bounds).is_none(),
                "foreign receiving window"
            );
            arena.set_owning_window_raw(17);
            unbind.run();
            let retired_reads = reads.get();
            assert!(region.resolve(&arena, &bounds).is_none());
            assert_eq!(
                reads.get(),
                retired_reads,
                "retired region must not read disposed widget inputs"
            );
        });
    }
}
