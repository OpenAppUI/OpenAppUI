//! Capabilities share one record owned by the mounted widget's arena.
use crate::{CaretView, TextModelToken, WidgetArena};
use openapp_geo::{Size, WidgetId};
// Private shorthand; public signatures spell `openapp_geo::space::Point<Local>` so the
// umbrella path (`openapp::space::Point`) resolves for builder inputs (w6-10).
type Point = openapp_geo::space::Point<openapp_geo::space::Local>;
use openapp_signals::{ReadSignal, Signal};
use std::{
    any::{Any, TypeId},
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    rc::{Rc, Weak},
};

// Each typed declaration erases once into this private mounted record, shared
// by pointer and typed dispatch.
type DropResolver<T> = Rc<dyn Fn(&T, DropContext) -> Option<DropPlacement>>;
type DropHandler<T> = Rc<dyn Fn(T, DropContext)>;
type DropEnter<T> = Rc<dyn Fn(&T)>;
type ErasedDropResolver = Rc<dyn Fn(&dyn Any, DropContext) -> Option<DropPlacement>>;
type ErasedDropEnter = Rc<dyn Fn(&dyn Any)>;

/// Application operation negotiated by the existing typed drag registry.
/// Move never deletes a source automatically: the accepted handler owns the edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragOperation {
    /// Relocate domain objects in one application operation.
    Move,
    /// Duplicate domain objects without deleting the source.
    Copy,
    /// Create an application-defined reference to the source.
    Link,
}
/// Permitted operations. An explicitly requested unsupported operation is refused,
/// never silently replaced by a destructive move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragOperations(u8);
impl DragOperations {
    /// No operation is permitted.
    pub const NONE: Self = Self(0);
    /// Permit relocation.
    pub const MOVE: Self = Self(1);
    /// Permit duplication.
    pub const COPY: Self = Self(2);
    /// Permit references.
    pub const LINK: Self = Self(4);
    /// Permit all supported operations.
    pub const ALL: Self = Self(7);
    /// Combine permitted operations.
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// Whether this set permits the operation.
    pub const fn contains(self, operation: DragOperation) -> bool {
        self.0
            & (match operation {
                DragOperation::Move => 1,
                DragOperation::Copy => 2,
                DragOperation::Link => 4,
            })
            != 0
    }
    /// Normalize platform modifier intent, then intersect source and target.
    /// macOS: Option copies, Option+Command links. Other hosts: Control copies,
    /// Control+Shift links. Shift requests Move. No modifier prefers Move/Copy/Link.
    pub fn negotiate(
        self,
        target: Self,
        modifiers: openapp_platform::Modifiers,
    ) -> Option<DragOperation> {
        let allowed = Self(self.0 & target.0);
        let copy = if cfg!(target_os = "macos") {
            modifiers.alt
        } else {
            modifiers.ctrl
        };
        let link = copy
            && if cfg!(target_os = "macos") {
                modifiers.cmd
            } else {
                modifiers.shift
            };
        let requested = if link {
            Some(DragOperation::Link)
        } else if copy {
            Some(DragOperation::Copy)
        } else if modifiers.shift {
            Some(DragOperation::Move)
        } else {
            None
        };
        if let Some(op) = requested {
            return allowed.contains(op).then_some(op);
        }
        [
            DragOperation::Move,
            DragOperation::Copy,
            DragOperation::Link,
        ]
        .into_iter()
        .find(|op| allowed.contains(*op))
    }
}
/// One resolved drop decision, in target-local coordinates. The exact final
/// decision is passed to the handler; placement is revalidated at release.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DropContext {
    /// Target-local release/hover position.
    pub position: openapp_geo::space::Point<openapp_geo::space::Local>,
    /// Authoritative native modifier snapshot.
    pub modifiers: openapp_platform::Modifiers,
    /// Effective operation permitted by both source and target.
    pub operation: DragOperation,
    /// Placement resolved for this value, operation and position.
    pub placement: DropPlacement,
}

/// Where a compatible payload will land, returned by [`DropDecl::resolve`].
/// Row rectangles use the target's local coordinates; the runtime owns their
/// indicator and cursor. Returning `None` from the resolver refuses the drop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropPlacement {
    /// Accepted by a target without row-placement chrome.
    Accept,
    /// Insert before the row described in target-local coordinates.
    Before(openapp_geo::space::Rect<openapp_geo::space::Local>),
    /// Insert at the physical left edge of a horizontal target.
    Left(openapp_geo::space::Rect<openapp_geo::space::Local>),
    /// Insert at the physical right edge of a horizontal target.
    Right(openapp_geo::space::Rect<openapp_geo::space::Local>),
    /// Insert into the row described in target-local coordinates.
    Into(openapp_geo::space::Rect<openapp_geo::space::Local>),
    /// Insert after the row described in target-local coordinates.
    After(openapp_geo::space::Rect<openapp_geo::space::Local>),
}

/// One payload-typed source declaration, installed by MountCtx::drag_source.
/// Snapshot and ghost are read at start; allowance is checked at press and start.
pub struct DragSourceDecl<T: 'static> {
    /// `None` declines the drag: the press was not on anything to drag.
    snapshot: Rc<dyn Fn(Point) -> Option<T>>,
    operations: DragOperations,
    allowed: Rc<dyn Fn() -> bool>,
    composed: bool,
    ghost: Rc<dyn Fn(&openapp_style::Theme) -> crate::DragGhost>,
}
// Hand-written: a derive would demand `T: Clone`, and a declaration shares its
// closures (`Rc`), never a payload.
impl<T: 'static> Clone for DragSourceDecl<T> {
    fn clone(&self) -> Self {
        Self {
            snapshot: Rc::clone(&self.snapshot),
            allowed: Rc::clone(&self.allowed),
            operations: self.operations,
            composed: self.composed,
            ghost: Rc::clone(&self.ghost),
        }
    }
}
impl<T: 'static> DragSourceDecl<T> {
    /// Declare the payload snapshot at the original source-local press position.
    /// The source offers [`DragOperations::MOVE`] only until
    /// [`Self::operations`] widens it.
    pub fn new(
        snapshot: impl Fn(openapp_geo::space::Point<openapp_geo::space::Local>) -> T + 'static,
    ) -> Self {
        Self::declining(move |press| Some(snapshot(press)))
    }
    /// The workspace-only door behind `__private::declining_drag_source`.
    pub(crate) fn declining(
        snapshot: impl Fn(openapp_geo::space::Point<openapp_geo::space::Local>) -> Option<T> + 'static,
    ) -> Self {
        Self {
            snapshot: Rc::new(snapshot),
            operations: DragOperations::MOVE,
            allowed: Rc::new(|| true),
            composed: false,
            ghost: Rc::new(|_| crate::DragGhost::Default),
        }
    }
    /// Declare the source's allowed operations, snapshotted at drag start.
    pub fn operations(mut self, operations: DragOperations) -> Self {
        self.operations = operations;
        self
    }
    /// Supply the live allowance; a refused source never snapshots a payload.
    pub fn allowed(mut self, allowed: impl Fn() -> bool + 'static) -> Self {
        self.allowed = Rc::new(allowed);
        self
    }
    /// Allow this source to originate from a hit on a descendant.
    ///
    /// Applies to a source a widget declares itself through
    /// [`MountCtx::drag_source`], which by default starts a drag only from a
    /// press on its own box. A container's `drag_source` is always composed and
    /// sets this itself, so passing it there changes nothing.
    pub fn composed(mut self, composed: bool) -> Self {
        self.composed = composed;
        self
    }
    /// Supply the existing runtime ghost, resolved once from the source's theme.
    pub fn ghost(
        mut self,
        ghost: impl Fn(&openapp_style::Theme) -> crate::DragGhost + 'static,
    ) -> Self {
        self.ghost = Rc::new(ghost);
        self
    }
}
/// One typed reception, verdict and hover declaration per payload.
/// The runtime owns type matching and erasure; the drop handler and the
/// verdict never receive Any.
pub struct DropDecl<T: 'static> {
    handler: DropHandler<T>,
    operations: DragOperations,
    autoscroll: bool,
    resolver: DropResolver<T>,
    hovered: Option<openapp_signals::SignalBinding<bool>>,
    /// Workspace-only synchronous hover hooks (`__private::drop_hover_hooks`):
    /// a framework widget whose drag terminal must land in the dispatch that
    /// ends the hover, before the frame's animation step.
    enter_hook: Option<DropEnter<T>>,
    leave_hook: Option<Rc<dyn Fn()>>,
    /// Workspace-only (`__private::own_drags_only`): take part only in drags
    /// that start at the declaring node.
    own_drags_only: bool,
}
impl<T: 'static> DropDecl<T> {
    /// Declare the drop handler. By default any value is accepted without row
    /// chrome, and the only operation permitted is [`DragOperation::Move`]
    /// ([`DragOperations::MOVE`]), which is also what a
    /// [`DragSourceDecl::new`] source offers.
    ///
    /// The handler is not told the operation, so the target takes part only in
    /// drags that can be a move: a source that offers copy or link without
    /// move never enters it, and a drag whose modifiers ask for a copy or a
    /// link is refused over it rather than turned into a move. The drag then
    /// shows no drop feedback here and the release drops nothing. Widen the
    /// set with [`Self::operations`], or use [`Self::with_operation`] to
    /// permit every operation and be told which one was negotiated.
    pub fn new(
        handler: impl Fn(T, openapp_geo::space::Point<openapp_geo::space::Local>) + 'static,
    ) -> Self {
        Self {
            handler: Rc::new(move |value, context| handler(value, context.position)),
            operations: DragOperations::MOVE,
            autoscroll: false,
            resolver: Rc::new(|_, _| Some(DropPlacement::Accept)),
            hovered: None,
            enter_hook: None,
            leave_hook: None,
            own_drags_only: false,
        }
    }
    /// Declare the one payload/position verdict, shared by feedback and commit.
    pub fn resolve(
        mut self,
        resolver: impl Fn(&T, openapp_geo::space::Point<openapp_geo::space::Local>) -> Option<DropPlacement>
            + 'static,
    ) -> Self {
        self.resolver = Rc::new(move |value, context| resolver(value, context.position));
        self
    }
    /// Operation-aware reception: every operation is permitted
    /// ([`DragOperations::ALL`]) and the handler is told the negotiated one in
    /// [`DropContext::operation`]. The application applies one domain edit using
    /// the final operation/placement, including source removal for a move.
    pub fn with_operation(handler: impl Fn(T, DropContext) + 'static) -> Self {
        let mut declaration = Self::new(|_, _| {});
        declaration.handler = Rc::new(handler);
        declaration.operations = DragOperations::ALL;
        declaration
    }
    /// Opt into drag edge scrolling through the nearest eligible enclosing viewport.
    /// Uses its existing axes, transforms, edge policy and clamped controller.
    pub fn autoscroll(mut self, enabled: bool) -> Self {
        self.autoscroll = enabled;
        self
    }
    /// Set the operations this target permits, checked before the
    /// value/placement resolver is consulted. A drag is offered to the target
    /// only when the negotiated operation ([`DragOperations::negotiate`]: the
    /// source's offer, this set and the modifiers held) is in it.
    pub fn operations(mut self, operations: DragOperations) -> Self {
        self.operations = operations;
        self
    }
    /// Resolve live stable identities and placement for the negotiated operation.
    pub fn resolve_with(
        mut self,
        resolver: impl Fn(&T, DropContext) -> Option<DropPlacement> + 'static,
    ) -> Self {
        self.resolver = Rc::new(resolver);
        self
    }
    /// Declare where this target's hover lands: the runtime writes `true`
    /// when a compatible drag enters the target and `false` when it leaves
    /// or the drag ends (a drop, a cancel, a release elsewhere). Every
    /// `true` is balanced by a `false`. Style or animate from the signal.
    pub fn hovered(mut self, hovered: impl Into<openapp_signals::SignalBinding<bool>>) -> Self {
        self.hovered = Some(hovered.into());
        self
    }
    /// Test support: observe each raw enter with its payload (the runtime's
    /// balance invariant is pinned on these, not on the coalesced signal).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn enter_probe_for_test(mut self, enter: impl Fn(&T) + 'static) -> Self {
        self.enter_hook = Some(Rc::new(enter));
        self
    }
    /// Test support: observe each raw leave.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn leave_probe_for_test(mut self, leave: impl Fn() + 'static) -> Self {
        self.leave_hook = Some(Rc::new(leave));
        self
    }
    /// The workspace-only hook door behind `__private::drop_hover_hooks`.
    pub(crate) fn with_hover_hooks(mut self, enter: DropEnter<T>, leave: Rc<dyn Fn()>) -> Self {
        self.enter_hook = Some(enter);
        self.leave_hook = Some(leave);
        self
    }
    /// The workspace-only door behind `__private::own_drags_only`.
    pub(crate) fn with_own_drags_only(mut self) -> Self {
        self.own_drags_only = true;
        self
    }
}
// Every field is shared, so a clone shares them: a container re-declares the
// same reception on each mount without requiring `T: Clone`.
impl<T: 'static> Clone for DropDecl<T> {
    fn clone(&self) -> Self {
        Self {
            handler: Rc::clone(&self.handler),
            operations: self.operations,
            autoscroll: self.autoscroll,
            resolver: Rc::clone(&self.resolver),
            hovered: self.hovered.clone(),
            enter_hook: self.enter_hook.clone(),
            leave_hook: self.leave_hook.clone(),
            own_drags_only: self.own_drags_only,
        }
    }
}
#[derive(Clone)]
pub(crate) struct RegisteredDrop {
    pub(crate) handler: Rc<dyn Fn(Box<dyn Any>, DropContext)>,
    pub(crate) operations: DragOperations,
    pub(crate) autoscroll: bool,
    pub(crate) resolver: ErasedDropResolver,
    pub(crate) enter: ErasedDropEnter,
    pub(crate) leave: Rc<dyn Fn()>,
    pub(crate) own_drags_only: bool,
}
#[derive(Clone)]
pub(crate) struct RegisteredDragSource {
    pub(crate) kind: TypeId,
    pub(crate) operations: DragOperations,
    pub(crate) snapshot: Rc<dyn Fn(Point) -> Option<Box<dyn Any>>>,
    pub(crate) allowed: Rc<dyn Fn() -> bool>,
    pub(crate) composed: bool,
    pub(crate) ghost: Rc<dyn Fn(&openapp_style::Theme) -> crate::DragGhost>,
}
impl<T: 'static> DragSourceDecl<T> {
    pub(crate) fn erase(self) -> RegisteredDragSource {
        let snapshot = self.snapshot;
        RegisteredDragSource {
            kind: TypeId::of::<T>(),
            operations: self.operations,
            snapshot: Rc::new(move |p| {
                snapshot(p).map(|payload| Box::new(payload) as Box<dyn Any>)
            }),
            allowed: self.allowed,
            composed: self.composed,
            ghost: self.ghost,
        }
    }
}
impl<T: 'static> DropDecl<T> {
    pub(crate) fn erase(self) -> RegisteredDrop {
        let Self {
            handler,
            operations,
            autoscroll,
            resolver,
            hovered,
            enter_hook,
            leave_hook,
            own_drags_only,
        } = self;
        let enter_hover = hovered.clone();
        let leave_hover = hovered;
        RegisteredDrop {
            operations,
            autoscroll,
            own_drags_only,
            handler: Rc::new(move |value, pos| {
                handler(
                    *value
                        .downcast::<T>()
                        .expect("registered drop payload kind invariant"),
                    pos,
                )
            }),
            resolver: Rc::new(move |value, pos| {
                value
                    .downcast_ref::<T>()
                    .and_then(|value| resolver(value, pos))
            }),
            enter: Rc::new(move |value| {
                let value = value
                    .downcast_ref::<T>()
                    .expect("registered enter payload kind invariant");
                if let Some(hovered) = &enter_hover {
                    hovered.set_if_changed(true);
                }
                if let Some(hook) = &enter_hook {
                    hook(value);
                }
            }),
            leave: Rc::new(move || {
                if let Some(hovered) = &leave_hover {
                    hovered.set_if_changed(false);
                }
                if let Some(hook) = &leave_hook {
                    hook();
                }
            }),
        }
    }
}

#[derive(Default)]
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub(crate) struct MountedCapabilities {
    /// The receiving runtime's root layout, when this node owns one. Replacement
    /// retires the old weak ending without accumulating remount callbacks.
    pub(crate) root_layout_retire: Option<Box<dyn FnOnce()>>,
    /// Allocated only for nodes declaring self-repaint. Handles retain a weak
    /// view; this owner retires before any mount-unbind callback can request work.
    repaint_lifetime: Option<Rc<()>>,
    geometry: Option<GeometryRegistration>,
    /// Canonical cascade publication shared by the preparation key and geometry readers.
    pub(crate) geometry_style: Option<Signal<Option<crate::geometry_mount::GeometryStyle>>>,
    #[cfg(debug_assertions)]
    allocation_diagnostics: Vec<crate::surface_chrome::AllocationDiagnostic>,
    pub size: Option<Signal<Size>>,
    pub natural_height: Option<Signal<f32>>,
    pub caret_position: Option<ReadSignal<crate::CaretPlacement>>,
    pub caret_view: Option<Rc<CaretView>>,
    pub ime_model: Option<TextModelToken>,
    pub ime_document: Option<Rc<dyn crate::ImeDocumentAdapter>>,
    /// Mount-owned tooltip text — reactive.
    pub tooltip: Option<crate::MaybeSignal<String>>,
    /// The tooltip's node-local anchor ([`TooltipDecl::anchor`]).
    pub tooltip_anchor:
        Option<ReadSignal<Option<openapp_geo::space::Rect<openapp_geo::space::Local>>>>,
    /// The tooltip's own part ([`TooltipDecl::style`]).
    pub tooltip_style: Option<crate::InkSurfaceStyle>,
    pub follows_tooltip_target: bool,
    pub signal_popup_host: Option<Weak<crate::signal_mounted_popup::PopupHost>>,
    /// The node's declared accessible name (`AxDecl::name`,
    /// read once at insert), folded into its published node by
    /// `runtime::node_accessibility`.
    pub ax_name: Option<crate::MaybeSignal<String>>,
    /// The node's declared role (`AxDecl::role`).
    pub ax_role: Option<openapp_a11y::AxRole>,
    /// Required input declaration, read once from AxDecl.
    pub ax_required: bool,
    pub validation_invalid: Option<ReadSignal<bool>>,
    /// The node is opted out of the accessibility tree (its
    /// `AxDecl::hidden`, read once at insert).
    pub ax_suppressed: bool,
    pub drag_source: Option<RegisteredDragSource>,
    pub drops: HashMap<TypeId, RegisteredDrop>,
    /// What [`MountCtx::bind`] connected, cleared on removal.
    mount_unbinds: Vec<Box<dyn FnOnce()>>,
    /// The node's declared scroll viewport.
    pub scroll_viewport: Option<crate::ScrollViewport>,
    /// The node's declared item host (its rows as keyed items).
    pub(crate) item_host: Option<std::rc::Rc<dyn crate::items::ItemHostDyn>>,
    /// The node is a TYPOGRAPHIC ROOT ([`MountCtx::typographic_root`]).
    pub typographic_root: bool,
}
impl MountedCapabilities {
    /// The ONE clearing door: unbind every mount-bound handle
    /// this node's mount connected (its geometry sinks and the sources bound
    /// through [`MountCtx::bind`]), so a re-mount binds them afresh. Run by
    /// the arena on removal, outside the registry borrow.
    pub(crate) fn unbind_mounted(&mut self) {
        self.repaint_lifetime = None;
        if let Some(retire) = self.root_layout_retire.take() {
            retire();
        }
        if let Some(style) = self.geometry_style.take() {
            style.set(None);
        }
        if let Some(GeometryRegistration::Connected(unbind)) = self.geometry.take() {
            unbind.run();
        }
        for unbind in std::mem::take(&mut self.mount_unbinds) {
            unbind();
        }
    }
}
impl Drop for MountedCapabilities {
    fn drop(&mut self) {
        // Whole-arena teardown must perform the same unbinds as explicit removal.
        // The explicit removal path already took them, so this is idempotent.
        self.unbind_mounted();
    }
}
enum GeometryRegistration {
    Pending(crate::GeometryMount),
    Binding,
    Connected(crate::GeometryUnbind),
}
#[derive(Default)]
struct RegistryData {
    records: crate::widget_id_map::WidgetIdMap<MountedCapabilities>,
    geometry_ids: HashSet<WidgetId>,
    /// The declared scroll viewports — prepared (their extents
    /// committed) like geometry declarers.
    viewport_ids: HashSet<WidgetId>,
    geometry_pending: VecDeque<WidgetId>,
    geometry_epoch: u64,
    #[cfg(debug_assertions)]
    allocation_diagnostic_ids: HashSet<WidgetId>,
    /// The mounted signal-popup hosts. The receiving
    /// runtime's commit step reconciles each one whose binding reads
    /// differently from its last reconcile ([`MountedRegistry::popup_hosts_owing`]).
    popup_hosts: Vec<Weak<crate::signal_mounted_popup::PopupHost>>,
}
#[derive(Default)]
pub(crate) struct MountedRegistry(Rc<RefCell<RegistryData>>);
impl MountedRegistry {
    /// The live mounted hosts whose binding changed since
    /// their last reconcile, in mount order. Retired and dropped hosts leave
    /// the list here.
    pub(crate) fn popup_hosts_owing(&self) -> Vec<Rc<crate::signal_mounted_popup::PopupHost>> {
        let mut data = self.0.borrow_mut();
        data.popup_hosts
            .retain(|host| host.upgrade().is_some_and(|host| !host.is_retired()));
        data.popup_hosts
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|host| host.owes_reconcile())
            .collect()
    }
    /// Whether any mounted host owes a reconcile (the window owes a frame).
    pub(crate) fn has_popup_host_owing(&self) -> bool {
        self.0
            .borrow()
            .popup_hosts
            .iter()
            .filter_map(Weak::upgrade)
            .any(|host| host.owes_reconcile())
    }
    #[cfg(feature = "__runtime-internal")]
    pub(crate) fn repaint_lifetime(&self, id: WidgetId) -> Option<Weak<()>> {
        self.0
            .borrow()
            .records
            .get(&id)?
            .repaint_lifetime
            .as_ref()
            .map(Rc::downgrade)
    }

    pub fn read<T>(&self, id: WidgetId, f: impl FnOnce(&MountedCapabilities) -> T) -> Option<T> {
        self.0.borrow().records.get(&id).map(f)
    }
    // Returning replaced resources lets callers drop them AFTER the registry borrow.
    pub fn update<T>(&self, id: WidgetId, f: impl FnOnce(&mut MountedCapabilities) -> T) -> T {
        let mut data = self.0.borrow_mut();
        let record = data.records.entry(id).or_default();
        f(record)
    }
    #[cfg(debug_assertions)]
    pub(crate) fn set_allocation_diagnostic(
        &self,
        id: WidgetId,
        state: Weak<std::cell::Cell<Option<(Size, openapp_geo::BoxInsets)>>>,
        value: Option<(
            openapp_geo::space::Rect<openapp_geo::space::Committed>,
            openapp_geo::BoxInsets,
        )>,
    ) {
        let mut data = self.0.borrow_mut();
        let record = data.records.entry(id).or_default();
        record
            .allocation_diagnostics
            .retain(|c| !c.state.ptr_eq(&state) && c.state.strong_count() > 0);
        if let Some((bounds, insets)) = value {
            record
                .allocation_diagnostics
                .push(crate::surface_chrome::AllocationDiagnostic {
                    state,
                    bounds,
                    insets,
                });
        }
        if record.allocation_diagnostics.is_empty() {
            data.allocation_diagnostic_ids.remove(&id);
        } else {
            data.allocation_diagnostic_ids.insert(id);
        }
    }
    #[cfg(debug_assertions)]
    pub(crate) fn allocation_diagnostics(
        &self,
    ) -> Vec<(WidgetId, crate::surface_chrome::AllocationDiagnostic)> {
        let data = self.0.borrow();
        data.allocation_diagnostic_ids
            .iter()
            .flat_map(|id| {
                data.records.get(id).into_iter().flat_map(move |record| {
                    record
                        .allocation_diagnostics
                        .iter()
                        .cloned()
                        .map(move |check| (*id, check))
                })
            })
            .collect()
    }
    pub fn remove(&self, id: WidgetId) -> Option<MountedCapabilities> {
        let mut data = self.0.borrow_mut();
        let retired = data.records.remove(&id)?;
        #[cfg(debug_assertions)]
        data.allocation_diagnostic_ids.remove(&id);
        if data.viewport_ids.remove(&id) {
            data.geometry_epoch = data.geometry_epoch.wrapping_add(1);
        }
        if data.geometry_ids.remove(&id) {
            data.geometry_epoch = data.geometry_epoch.wrapping_add(1);
            data.geometry_pending.retain(|pending| *pending != id);
        }
        Some(retired)
    }
    pub(crate) fn register_geometry(&self, id: WidgetId, declaration: crate::GeometryMount) {
        let mut data = self.0.borrow_mut();
        let record = data.records.entry(id).or_default();
        assert!(
            record.geometry.is_none(),
            "geometry declared twice for mounted identity"
        );
        record.geometry = Some(GeometryRegistration::Pending(declaration));
        data.geometry_ids.insert(id);
        data.geometry_pending.push_back(id);
        data.geometry_epoch = data.geometry_epoch.wrapping_add(1);
    }
    pub(crate) fn geometry_epoch(&self) -> u64 {
        self.0.borrow().geometry_epoch
    }
    pub(crate) fn has_geometry(&self, id: WidgetId) -> bool {
        self.0
            .borrow()
            .records
            .get(&id)
            .is_some_and(|r| matches!(r.geometry, Some(GeometryRegistration::Connected(_))))
    }
    pub(crate) fn with_geometry_ids<T>(&self, f: impl FnOnce(&HashSet<WidgetId>) -> T) -> T {
        f(&self.0.borrow().geometry_ids)
    }
    /// Record `id`'s scroll-viewport declaration; the node
    /// joins the prepared set (its extents are committed in preparation).
    pub(crate) fn register_scroll_viewport(&self, id: WidgetId, viewport: crate::ScrollViewport) {
        let mut data = self.0.borrow_mut();
        data.records.entry(id).or_default().scroll_viewport = Some(viewport);
        if data.viewport_ids.insert(id) {
            data.geometry_epoch = data.geometry_epoch.wrapping_add(1);
        }
    }
    /// Record `id`'s item-host declaration.
    pub(crate) fn register_item_host(
        &self,
        id: WidgetId,
        host: std::rc::Rc<dyn crate::items::ItemHostDyn>,
    ) {
        self.0.borrow_mut().records.entry(id).or_default().item_host = Some(host);
    }
    /// Record `id` as a typographic root.
    pub(crate) fn register_typographic_root(&self, id: WidgetId) {
        self.0
            .borrow_mut()
            .records
            .entry(id)
            .or_default()
            .typographic_root = true;
    }
    /// The declared scroll viewports.
    pub(crate) fn with_viewport_ids<T>(&self, f: impl FnOnce(&HashSet<WidgetId>) -> T) -> T {
        f(&self.0.borrow().viewport_ids)
    }
    pub(crate) fn next_geometry(&self) -> Option<(WidgetId, crate::GeometryMount)> {
        self.next_geometry_selected(None)
    }
    /// A fresh root may bind only its newly mounted subtree; unrelated pending
    /// registrations stay in their original queue order for the normal pass.
    pub(crate) fn next_geometry_in(
        &self,
        ids: &HashSet<WidgetId>,
    ) -> Option<(WidgetId, crate::GeometryMount)> {
        self.next_geometry_selected(Some(ids))
    }
    fn next_geometry_selected(
        &self,
        selected: Option<&HashSet<WidgetId>>,
    ) -> Option<(WidgetId, crate::GeometryMount)> {
        let mut data = self.0.borrow_mut();
        loop {
            let id = match selected {
                None => data.geometry_pending.pop_front()?,
                Some(ids) => {
                    let index = data
                        .geometry_pending
                        .iter()
                        .position(|id| ids.contains(id))?;
                    data.geometry_pending
                        .remove(index)
                        .expect("selected pending registration")
                }
            };
            let Some(record) = data.records.get_mut(&id) else {
                continue;
            };
            if let Some(GeometryRegistration::Pending(declaration)) = record.geometry.take() {
                record.geometry = Some(GeometryRegistration::Binding);
                return Some((id, declaration));
            }
        }
    }
    /// Record a finished bind; `unbind` runs when the node is removed (or
    /// now, when the node's registration went away while it was binding).
    pub(crate) fn complete_geometry(&self, id: WidgetId, unbind: crate::GeometryUnbind) {
        let unbind = {
            let mut data = self.0.borrow_mut();
            match data.records.get_mut(&id) {
                Some(record) if matches!(record.geometry, Some(GeometryRegistration::Binding)) => {
                    record.geometry = Some(GeometryRegistration::Connected(unbind));
                    None
                }
                _ => Some(unbind),
            }
        };
        if let Some(unbind) = unbind {
            unbind.run();
        }
    }
    /// Keep what a mount-time bind connected, for removal.
    pub(crate) fn add_mount_unbind(&self, id: WidgetId, unbind: Box<dyn FnOnce()>) {
        self.0
            .borrow_mut()
            .records
            .entry(id)
            .or_default()
            .mount_unbinds
            .push(unbind);
    }
    pub(crate) fn cancel_geometry(&self, id: WidgetId) {
        let retired = {
            let mut data = self.0.borrow_mut();
            let (retired, style) = data
                .records
                .get_mut(&id)
                .map(|r| (r.geometry.take(), r.geometry_style.take()))
                .unwrap_or_default();
            if data.geometry_ids.remove(&id) {
                data.geometry_epoch = data.geometry_epoch.wrapping_add(1);
            }
            (retired, style)
        };
        let (retired, style) = retired;
        if let Some(style) = style {
            style.set(None);
        }
        if let Some(GeometryRegistration::Connected(unbind)) = retired {
            unbind.run();
        }
    }
    pub fn handle(&self) -> MountedCapabilitiesHandle {
        MountedCapabilitiesHandle(Rc::downgrade(&self.0))
    }
}
/// A read-only, non-owning view of mounted capabilities. It does not keep the
/// arena or its registrations alive, and returns None after arena teardown.
#[derive(Clone)]
pub struct MountedCapabilitiesHandle(Weak<RefCell<RegistryData>>);
impl MountedCapabilitiesHandle {
    /// Whether this owner still has its mounted capability record.
    pub fn is_mounted(&self, id: WidgetId) -> bool {
        self.0
            .upgrade()
            .is_some_and(|registry| registry.borrow().records.contains_key(&id))
    }

    /// Clone the canonical caret observation without retaining a registry borrow.
    pub fn caret_position_signal(&self, id: WidgetId) -> Option<ReadSignal<crate::CaretPlacement>> {
        self.0
            .upgrade()?
            .borrow()
            .records
            .get(&id)?
            .caret_position
            .clone()
    }
}

/// An owned IME declaration, installed under the receiving editor's actual ID.
/// Model registration and caret construction happen together at mount; document
/// adapters are owned by the same capability record and retire with it.
pub struct ImeBinding(ImeDeclaration);
type ModelCaretFactory =
    Box<dyn FnOnce(TextModelToken) -> (ReadSignal<crate::CaretPlacement>, CaretView)>;
enum ImeDeclaration {
    Model {
        payload: Box<dyn Any>,
        caret: ModelCaretFactory,
    },
    // api-plumbing-drop: constructed through the `__runtime-internal` door `ImeBinding::document`.
    #[cfg_attr(not(any(test, feature = "__runtime-internal")), allow(dead_code))]
    Document {
        position: ReadSignal<crate::CaretPlacement>,
        view: CaretView,
        adapter: Rc<dyn crate::ImeDocumentAdapter>,
    },
}
impl ImeBinding {
    /// Retain the erased text model until the receiving arena registers it.
    /// Framework plumbing: the payload is a framework-packed text model and
    /// the token is the registry's own id.
    #[doc(hidden)]
    pub fn model(
        payload: Box<dyn Any>,
        caret: impl FnOnce(TextModelToken) -> (ReadSignal<crate::CaretPlacement>, CaretView) + 'static,
    ) -> Self {
        Self(ImeDeclaration::Model {
            payload,
            caret: Box::new(caret),
        })
    }
    /// Consume the same owned factory in an explicitly detached test fixture.
    /// No receiving-node capability is installed; production uses MountCtx::editor.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn register_for_test(self, registry: &mut dyn crate::TextModelRegistry) {
        match self.0 {
            ImeDeclaration::Model { payload, caret } => {
                let token = registry.register_any(payload);
                let _ = caret(token);
            }
            ImeDeclaration::Document { .. } => {
                panic!("EditorProbe: document adapters have no registered text model")
            }
        }
    }
    /// Declare a document editor's caret and owned composition adapter together.
    ///
    /// api-plumbing-drop: `ImeDocumentAdapter` is the __runtime-internal
    /// contract the framework's document editors implement; this constructor
    /// is a `__runtime-internal` door (openapp-widgets), not app API.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__runtime-internal"))]
    pub fn document(
        position: impl Into<ReadSignal<crate::CaretPlacement>>,
        view: CaretView,
        adapter: Rc<dyn crate::ImeDocumentAdapter>,
    ) -> Self {
        Self(ImeDeclaration::Document {
            position: position.into(),
            view,
            adapter,
        })
    }
}

/// An editor's canonical caret observation and geometry, with optional native IME
/// model ownership. Geometry and selection resolvers remain supplied by the editor.
pub struct EditorMount(EditorDeclaration);
enum EditorDeclaration {
    Caret {
        position: ReadSignal<crate::CaretPlacement>,
        view: CaretView,
    },
    Ime(ImeBinding),
}
impl EditorMount {
    /// Declare the existing caret signal and its presentation operations.
    pub fn new(position: impl Into<ReadSignal<crate::CaretPlacement>>, view: CaretView) -> Self {
        Self(EditorDeclaration::Caret {
            position: position.into(),
            view,
        })
    }
    /// Declare the editor's sole IME binding, including its caret view.
    /// Framework plumbing: an [`ImeBinding`] carries a framework-packed text
    /// model or document adapter, which only the workspace's editors build.
    #[doc(hidden)]
    pub fn ime(binding: ImeBinding) -> Self {
        Self(EditorDeclaration::Ime(binding))
    }
}

/// Post-ID mount declaration. Signals and callbacks registered here belong to
/// this mounted node and retire together. The context cannot outlive the arena.
pub struct MountCtx<'a> {
    arena: &'a WidgetArena,
    id: WidgetId,
}
impl<'a> MountCtx<'a> {
    pub(crate) fn new(arena: &'a WidgetArena, id: WidgetId) -> Self {
        Self { arena, id }
    }
    /// Declare this node a signal-popup host. The receiving runtime's commit
    /// step (the end of every layout and paint pass) reconciles the host
    /// whenever its binding reads differently from its last reconcile, and
    /// once after mount. `observe` reads that binding (and any parent binding
    /// it is `within`) in a mount-scoped effect that wakes the window on a
    /// change. The reconcile is a lifecycle step of the mounted node, not of a
    /// size query, so the kind of parent (flex, grid cell, full-bleed, window
    /// root) does not matter.
    pub(crate) fn signal_popup_host(
        &self,
        host: &Rc<crate::signal_mounted_popup::PopupHost>,
        observe: impl Fn() + 'static,
    ) {
        self.publish_id(&host.id);
        host.mounted();
        let weak = Rc::downgrade(host);
        self.arena.capabilities.update(self.id, |record| {
            record.signal_popup_host = Some(weak.clone())
        });
        {
            let mut data = self.arena.capabilities.0.borrow_mut();
            if !data.popup_hosts.iter().any(|known| known.ptr_eq(&weak)) {
                data.popup_hosts.push(weak.clone());
            }
        }
        let window = self.arena.owning_window_raw();
        let effect = openapp_signals::guarded_root_effect(move || {
            observe();
            if let Some(window) = window {
                openapp_signals::SignalRuntime::mark_pending_paint_for(window);
            }
        });
        self.arena.capabilities.add_mount_unbind(
            self.id,
            Box::new(move || {
                drop(effect);
                if let Some(host) = weak.upgrade() {
                    host.retire();
                }
            }),
        );
    }
    /// This mounted node's canonical identity.
    pub fn widget_id(&self) -> WidgetId {
        self.id
    }
    /// Bind the widget's single identity publication for this mount. Severance
    /// clears it before a retained handle or deferred reader can use a stale ID.
    ///
    /// # Panics
    ///
    /// If an identity publication is already bound in this mount.
    pub fn publish_id(&self, publication: &crate::IdPublication) {
        assert!(
            publication.value.peek().is_none(),
            "identity publication bound twice in one mount"
        );
        publication.value.set(Some(self.id));
        publication.bind_target(self.repaint_handle());
        let publication = publication.clone();
        self.arena
            .capabilities
            .add_mount_unbind(self.id, Box::new(move || publication.retire()));
    }
    /// Publish an identity for a descendant focus target. The descendant's
    /// existing mount lease retires it; unrelated or missing nodes are refused.
    pub fn publish_descendant_id(
        &self,
        target: WidgetId,
        publication: &crate::IdPublication,
    ) -> bool {
        if target != self.id && !self.arena.is_descendant_of(self.id, target) {
            return false;
        }
        if self.arena.get(target).is_none() {
            return false;
        }
        Self::new(self.arena, target).publish_id(publication);
        true
    }
    /// Declare the self-repaint capability for this actual mounted identity.
    pub fn repaint_handle(&self) -> crate::RepaintHandle {
        let live = self.arena.capabilities.update(self.id, |record| {
            Rc::downgrade(record.repaint_lifetime.get_or_insert_with(|| Rc::new(())))
        });
        crate::RepaintHandle::new(self.arena.mounted_node(self.id), live)
    }

    /// **This node in the window it was mounted in** — the
    /// handle a widget keeps to reveal its own node from outside
    /// dispatch (a timer body, an async completion).
    pub fn mounted_node(&self) -> crate::MountedNode {
        self.arena.mounted_node(self.id)
    }
    /// The existing focus command door, bound to this receiving runtime's window.
    /// Detached test arenas have no window and return None. Composite widgets
    /// can therefore acquire focus capability at mount rather than requiring a
    /// window build session during value construction.
    pub fn focus_requester(&self) -> Option<crate::FocusRequester> {
        self.arena
            .owning_window_raw()
            .and_then(std::num::NonZeroU64::new)
            .map(openapp_platform::WindowId::from_raw)
            .map(crate::FocusRequester::for_window)
    }

    /// Read the arena for cross-node relationships and specialized setup.
    ///
    /// The borrow is shared: arena writers that take `&mut WidgetArena`
    /// (for example
    /// [`WidgetArena::set_accessibility_labelled_by`]) are not reachable
    /// through it.
    pub fn arena(&self) -> &'a WidgetArena {
        self.arena
    }
    /// Bind a runtime source into a widget's [`crate::MountBound`] for THIS
    /// mounted node. The only door a widget binds one through:
    /// the node's record keeps the unbind, and removal clears the handle, so
    /// a re-mount binds it afresh instead of racing a stale source.
    pub fn bind<T: Clone + 'static>(&self, handle: &crate::MountBound<T>, source: ReadSignal<T>) {
        handle.bind(source);
        let handle = handle.clone();
        self.arena
            .capabilities
            .add_mount_unbind(self.id, Box::new(move || handle.unbind()));
    }
    /// Bind a detached tooltip presenter to this runtime's selected target and
    /// its identity-entry time. The presenter's active cascade follows Node(owner)
    /// from this SAME source; None makes it inactive, never window-themed fallback.
    /// Bounds-only movement retains the entry time. Removal unbinds the reader.
    pub fn bind_tooltip_target(
        &self,
        target: &crate::MountBound<
            Option<(crate::TooltipTarget, openapp_platform::clock::Instant)>,
        >,
    ) {
        self.bind(target, self.arena.tooltip_target_source());
        self.arena.capabilities.update(self.id, |capabilities| {
            capabilities.follows_tooltip_target = true
        });
    }
    /// Schedule this mounted node's current absolute deadline in its own window.
    /// Changing the request cancels the previous arm; None disarms it. Distinct
    /// work at the same Instant must use a new request generation. Equal requests
    /// do not re-arm a fired one-shot. The callback receives the actual timer
    /// tick after the registry borrow ends, under the captured owner's timer
    /// scope. Removing this node cancels both the arm and pending delivery.
    ///
    /// # Panics
    ///
    /// Outside the receiving runtime's mount scope.
    pub fn deadline(
        &self,
        source: ReadSignal<Option<crate::DeadlineRequest>>,
        on_due: impl Fn(openapp_platform::clock::Instant) + 'static,
    ) {
        let registry = crate::timer::current_timer_registry()
            .expect("MountCtx::deadline requires the receiving runtime's mount scope");
        let deadline = crate::mounted_deadline::MountedDeadline::new(registry, source, on_due);
        self.arena
            .capabilities
            .add_mount_unbind(self.id, Box::new(move || drop(deadline)));
    }
    /// THE tooltip door: declare this node's hover tooltip. The
    /// runtime selects the innermost hovered node that declared one, and the
    /// window's `TooltipOverlay` shows it after ITS dwell (`set_delay`). The
    /// capability keeps the handle, not a copy: a signal text re-words a shown
    /// bubble. An empty text shows no bubble.
    pub fn tooltip(&self, text: impl Into<crate::MaybeSignal<String>>) {
        self.declare_tooltip(TooltipDecl::new(text));
    }
    /// Chart heat (lane C) — THE tooltip door with its options: the text, an
    /// optional anchor (node-local; the bubble hangs under it instead of under
    /// the node, and follows it) and an optional part resolved over the
    /// overlay's own bubble style. [`Self::tooltip`] is this with text only.
    pub fn declare_tooltip(&self, decl: TooltipDecl) {
        let TooltipDecl {
            text,
            anchor,
            style,
        } = decl;
        self.arena.capabilities.update(self.id, |c| {
            c.tooltip = Some(text);
            c.tooltip_anchor = anchor;
            c.tooltip_style = style;
        });
    }
    /// Publish this node's committed size through the caller's signal.
    pub fn size_reporter(&self, signal: Signal<Size>) {
        self.arena.register_size_reporter(self.id, signal);
    }
    /// Publish a declared native body's natural height (disclosures and measured rows).
    pub fn natural_body_height(&self, signal: Signal<f32>) {
        self.arena.register_natural_body_height(self.id, signal);
    }
    /// Declare the editor's caret capabilities together under this mounted ID.
    /// Uses the same arena-owned record and retirement path as other capabilities.
    pub fn editor(&self, editor: EditorMount) {
        match editor.0 {
            EditorDeclaration::Caret { position, view } => {
                self.caret_position(position);
                self.caret_view(view);
            }
            EditorDeclaration::Ime(binding) => match binding.0 {
                ImeDeclaration::Model { payload, caret } => {
                    let token = self.arena.register_mounted_text_model(payload);
                    self.arena.register_ime_text_model(self.id, token);
                    let (position, view) = caret(token);
                    self.caret_position(position);
                    self.caret_view(view);
                }
                ImeDeclaration::Document {
                    position,
                    view,
                    adapter,
                } => {
                    self.caret_position(position);
                    self.caret_view(view);
                    self.arena
                        .capabilities
                        .update(self.id, |record| record.ime_document.replace(adapter));
                }
            },
        }
    }
    /// Observe this editor's canonical caret position.
    pub fn caret_position(&self, signal: impl Into<ReadSignal<crate::CaretPlacement>>) {
        self.arena.register_caret_position(self.id, signal);
    }
    /// Supply editor-specific caret and selection geometry/resolvers.
    pub fn caret_view(&self, view: CaretView) {
        self.arena.register_caret_view(self.id, view);
    }

    /// **Declare this node a scroll viewport.** The runtime
    /// then owns its scroll (see [`crate::ScrollViewport`]):
    ///
    /// * the wheel — after the node's own `handle` leaves a `UiEvent::Scroll`
    ///   unhandled, the delta goes to the controller on the declared axes
    ///   (clamped; the horizontal delta mirrored in RTL), the gesture latch is
    ///   honoured by identity, and the [`crate::EdgePolicy`] decides at an edge;
    /// * the extents — committed once per geometry preparation, change-guarded;
    /// * a `children` viewport's child translation and focused-descendant reveal.
    ///
    /// The widget paints from the controller's offset; it handles no wheel,
    /// writes no extent and hands the runtime no scroll mapping.
    pub fn scroll_viewport(&self, viewport: crate::ScrollViewport) {
        self.arena.register_scroll_viewport(self.id, viewport);
    }
    /// **Declare this node an ITEM HOST**: a collection that
    /// paints its rows itself hands the runtime its rows as keys and their
    /// geometry, and the runtime produces the rows' pointer state
    /// ([`crate::ItemPointerState`]). One host per collection: a composite
    /// declares it on the node that paints the rows.
    pub fn item_host<K: Clone + PartialEq + 'static>(&self, host: crate::ItemHost<K>) {
        self.arena
            .register_item_host(self.id, std::rc::Rc::new(host));
    }
    /// **Declare this node a TYPOGRAPHIC ROOT.** Its text starts
    /// from the body of the theme in scope, not from the type SIZE of what
    /// declared it: every style walk's cascade step resets the inherited
    /// `font_size` to that theme's body (the cascade carries its ramp) before
    /// the node's own declarations apply. Only the size resets — the scoped
    /// theme, the reading scale, the family, the weight and the inherited ink
    /// still flow. The in-canvas menu panel declares it (a menu does not
    /// follow the size of the control that opens it); a picker's list does
    /// not (it shows the values its field shows).
    pub fn typographic_root(&self) {
        self.arena.register_typographic_root(self.id);
    }
    /// Request initial focus once after layout, using the existing focus policy.
    pub fn initial_focus(&self) {
        self.arena.register_initial_focus(self.id);
    }
    /// Install this node's sole typed drag source declaration.
    pub fn drag_source<T: 'static>(&self, declaration: DragSourceDecl<T>) {
        self.arena.install_drag_source(self.id, declaration.erase());
    }
    /// **Borrow `children`** (each a child of another
    /// node, its lender) for this node's life: they are shown, laid out, hit
    /// and published under this node and hidden from their lender, which
    /// keeps them declared. A popup's dismissal returns every loan under it
    /// before the popup drops (the dismissal's focus rule is unchanged: a loan
    /// is content moving back, not a focus event); any other route that drops
    /// this node returns its loans first (the arena's backstop, which never
    /// touches focus).
    ///
    /// An invalid loan is REFUSED, never applied: the returned list names
    /// each refused child with its [`crate::LoanRefused`] reason (also a
    /// `lifecycle::loan_refused` event). Empty when every child was lent.
    #[must_use = "a refused loan is not applied; handle or report the refusals"]
    pub fn borrow_children(
        &self,
        children: &[openapp_geo::WidgetId],
    ) -> Vec<(openapp_geo::WidgetId, crate::LoanRefused)> {
        let mut refused = Vec::new();
        for &child in children {
            match self.arena.check_loan(child, self.id) {
                Ok(_) => {
                    let _ = self.arena.lend(child, self.id);
                }
                Err(reason) => {
                    openapp_trace::event!(
                        "lifecycle::loan_refused",
                        "widget" => child.raw().get(),
                        "borrower" => self.id.raw().get(),
                        "reason" => reason.label(),
                    );
                    refused.push((child, reason));
                }
            }
        }
        refused
    }
    /// Install one typed drop declaration, shared by pointer and programmatic drags.
    pub fn drop_target<T: 'static>(&self, declaration: DropDecl<T>) {
        self.arena
            .install_drop_target(self.id, TypeId::of::<T>(), declaration.erase());
    }
}

#[cfg(test)]
mod geometry_registration_tests {
    use super::*;
    use std::cell::Cell;
    // Fixture id: isolated registry-only IDs, never published to an arena.
    fn id(n: u64) -> WidgetId {
        WidgetId::from_raw(std::num::NonZeroU64::new(n).unwrap())
    }
    #[test]
    fn fresh_subtree_binding_preserves_unrelated_pending_registration_order() {
        let r = MountedRegistry::default();
        for n in [1, 2, 3, 4] {
            r.register_geometry(id(n), crate::GeometryMount::prepare());
        }
        let selected = HashSet::from([id(2), id(4)]);
        assert_eq!(r.next_geometry_in(&selected).unwrap().0, id(2));
        r.complete_geometry(id(2), crate::GeometryUnbind::none());
        assert_eq!(r.next_geometry_in(&selected).unwrap().0, id(4));
        r.complete_geometry(id(4), crate::GeometryUnbind::none());
        assert!(r.next_geometry_in(&selected).is_none());
        assert!(
            !r.has_geometry(id(1)) && !r.has_geometry(id(3)),
            "unrelated registrations remain unbound"
        );
        assert_eq!(r.next_geometry().unwrap().0, id(1));
        r.complete_geometry(id(1), crate::GeometryUnbind::none());
        assert_eq!(r.next_geometry().unwrap().0, id(3));
        r.complete_geometry(id(3), crate::GeometryUnbind::none());
        assert!(r.next_geometry().is_none());
    }
    #[test]
    fn registration_queue_is_once_only_and_empty_is_quiet() {
        let r = MountedRegistry::default();
        assert!(r.next_geometry().is_none());
        r.register_geometry(id(1), crate::GeometryMount::prepare());
        assert!(!r.has_geometry(id(1)));
        assert_eq!(r.next_geometry().unwrap().0, id(1));
        assert!(!r.has_geometry(id(1)));
        r.complete_geometry(id(1), crate::GeometryUnbind::none());
        assert!(r.has_geometry(id(1)));
        assert!(r.next_geometry().is_none());
        let epoch = r.geometry_epoch();
        assert!(r.next_geometry().is_none());
        assert_eq!(r.geometry_epoch(), epoch);
    }
    #[test]
    fn removal_cancels_pending_binding_and_retires_index() {
        let r = MountedRegistry::default();
        r.register_geometry(id(1), crate::GeometryMount::prepare());
        let before = r.geometry_epoch();
        drop(r.remove(id(1)));
        assert!(r.next_geometry().is_none());
        assert!(r.with_geometry_ids(HashSet::is_empty));
        assert!(r.geometry_epoch() > before);
    }
    #[test]
    fn duplicate_registration_is_loud_and_preserves_first() {
        let r = MountedRegistry::default();
        r.register_geometry(id(1), crate::GeometryMount::prepare());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            r.register_geometry(id(1), crate::GeometryMount::prepare());
        }))
        .is_err());
        assert_eq!(r.next_geometry().unwrap().0, id(1));
        assert!(r.next_geometry().is_none());
    }
    #[test]
    fn binding_factory_can_access_registry_and_register_another_node() {
        let r = Rc::new(MountedRegistry::default());
        let captured = r.clone();
        let ran = Rc::new(Cell::new(false));
        let seen = ran.clone();
        r.register_geometry(
            id(1),
            crate::GeometryMount::bind_with(move |_| {
                assert!(!captured.has_geometry(id(1)));
                captured.register_geometry(id(2), crate::GeometryMount::prepare());
                seen.set(true);
                crate::GeometryUnbind::nothing()
            }),
        );
        let (_, bind) = r.next_geometry().unwrap();
        bind.bind(Signal::new(None).read_only());
        assert!(ran.get());
        assert_eq!(r.next_geometry().unwrap().0, id(2));
    }
    #[test]
    fn cancellation_keeps_unrelated_capabilities() {
        let r = MountedRegistry::default();
        r.update(id(1), |c| c.size = Some(Signal::new(Size::default())));
        r.register_geometry(id(1), crate::GeometryMount::prepare());
        let _ = r.next_geometry();
        r.cancel_geometry(id(1));
        assert!(!r.has_geometry(id(1)));
        assert!(r.read(id(1), |c| c.size.is_some()).unwrap());
    }
}

#[cfg(test)]
mod w407_teardown_tests {
    use crate::runtime::tests_support::on_main;
    use crate::{MountBound, MountCtx, PaintCtx, Renderable, Runtime, Widget, WidgetArena};

    use openapp_platform::WindowId;
    use openapp_signals::{Signal, SignalRuntime};
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };

    struct BoundRoot {
        retained: MountBound<u8>,
        source: Signal<u8>,
    }
    impl Renderable for BoundRoot {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for BoundRoot {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn mount(&self, mount: &MountCtx<'_>) {
            mount.bind(&self.retained, self.source.read_only());
        }
    }
    fn bound_root() -> (BoundRoot, MountBound<u8>, Signal<u8>) {
        let retained = MountBound::new();
        let source = Signal::new(7);
        (
            BoundRoot {
                retained: retained.clone(),
                source: source.clone(),
            },
            retained,
            source,
        )
    }

    #[test]
    fn whole_arena_drop_unbinds_a_retained_handle_from_a_real_mounted_root() {
        on_main(|| {
            let (root, retained, source) = bound_root();
            let mut arena = WidgetArena::new();
            let (id, _) = arena.insert_dyn(Box::new(root));
            assert!(arena.get(id).is_some());
            assert_eq!(retained.peek(), Some(7), "real mount connected the source");
            drop(arena);
            assert!(
                !retained.is_bound(),
                "whole arena drop must execute mount unbinds"
            );
            source.set(9);
            assert_eq!(
                retained.peek(),
                None,
                "a retained observer cannot follow a closed arena"
            );
        });
    }

    #[test]
    fn whole_runtime_drop_unbinds_its_ordinary_root_without_explicit_removal() {
        on_main(|| {
            let mut runtime = Runtime::new(WindowId::MAIN);
            let (root, retained, source) = runtime.scope_run(bound_root);
            let (id, _) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(id);
            assert_eq!(retained.peek(), Some(7));
            drop(runtime);
            assert!(
                !retained.is_bound(),
                "ordinary roots must retire alongside detached roots"
            );
            source.set(9);
            assert_eq!(retained.peek(), None);
        });
    }

    #[test]
    fn explicit_remove_unbinds_before_the_returned_widget_is_dropped_and_can_remount() {
        on_main(|| {
            let (root, retained, source) = bound_root();
            let mut arena = WidgetArena::new();
            let (id, _) = arena.insert_dyn(Box::new(root));
            assert_eq!(retained.peek(), Some(7));
            let removed = arena.remove(id).expect("mounted root");
            assert!(
                !retained.is_bound(),
                "explicit remove is the existing positive control"
            );
            source.set(9);
            assert_eq!(retained.peek(), None);
            let (new_id, _) = arena.insert_dyn(removed);
            assert_eq!(
                retained.peek(),
                Some(9),
                "a returned real widget binds afresh"
            );
            drop(arena.remove(new_id));
            assert!(!retained.is_bound());
            drop(arena);
            assert_eq!(
                retained.peek(),
                None,
                "record drop does not re-run a consumed bind"
            );
        });
    }

    struct DeadlineRoot {
        request: Signal<Option<crate::DeadlineRequest>>,
        calls: Rc<Cell<usize>>,
    }
    impl Renderable for DeadlineRoot {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for DeadlineRoot {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn mount(&self, mount: &MountCtx<'_>) {
            let calls = self.calls.clone();
            mount.deadline(self.request.read_only(), move |_| {
                calls.set(calls.get() + 1)
            });
        }
    }
    #[test]
    fn ordinary_runtime_drop_cancels_armed_and_pending_mounted_deadlines() {
        on_main(|| {
            for pending in [false, true] {
                let mut runtime = Runtime::new(WindowId::MAIN);
                let registry =
                    runtime.scope_run(|| crate::timer::current_timer_registry().unwrap());
                assert_eq!(registry.borrow().len(), 0);
                let at = Instant::now() + Duration::from_secs(1);
                let request = Signal::new(Some(crate::DeadlineRequest { generation: 1, at }));
                let calls = Rc::new(Cell::new(0));
                let (id, _) = runtime.insert_dyn_scoped(Box::new(DeadlineRoot {
                    request: request.clone(),
                    calls: calls.clone(),
                }));
                runtime.set_root(id);
                SignalRuntime::flush();
                assert_eq!(
                    registry.borrow().len(),
                    1,
                    "real mount must arm its captured registry"
                );
                if pending {
                    assert!(
                        crate::timer::tick_all(&registry, at).finish().0,
                        "positive due event without delivery flush"
                    );
                    assert_eq!(calls.get(), 0, "timer callback only queues delivery");
                }
                drop(runtime);
                assert_eq!(
                    registry.borrow().len(),
                    0,
                    "retained registry must contain no retired arm"
                );
                request.set(Some(crate::DeadlineRequest { generation: 2, at }));
                SignalRuntime::flush();
                assert_eq!(
                    registry.borrow().len(),
                    0,
                    "source changes cannot re-arm a removed mount"
                );
                assert_eq!(
                    crate::timer::tick_all(&registry, at).finish(),
                    (false, None)
                );
                SignalRuntime::flush();
                assert_eq!(
                    calls.get(),
                    0,
                    "neither armed nor already-pending delivery survives runtime drop"
                );
            }
        });
    }
}

#[cfg(test)]
mod w711b_identity_tests {
    use super::MountCtx;
    use crate::{
        DispatchEffects, EventCtx, IdPublication, InterceptionStack, PaintCtx, Renderable, Widget,
        WidgetArena, WidgetBounds,
    };
    use openapp_geo::WidgetId;
    use openapp_platform::{EventResult, Key, Modifiers};
    use openapp_signals::SignalScope;
    use std::{cell::RefCell, rc::Rc};
    type ObservedHop = (WidgetId, Option<WidgetId>);
    struct Observer {
        publication: IdPublication,
        children: Vec<WidgetId>,
        seen: Rc<RefCell<Vec<ObservedHop>>>,
    }
    impl Renderable for Observer {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Observer {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn mount(&self, mount: &MountCtx<'_>) {
            mount.publish_id(&self.publication);
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(&self.children);
        }
        fn handle(
            &self,
            ctx: &mut EventCtx<'_>,
            _: &crate::UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            self.seen.borrow_mut().push((
                ctx.widget_id().expect("real dispatch recipient"),
                ctx.target(),
            ));
            EventResult::Ignored
        }
    }
    fn observer(children: Vec<WidgetId>) -> Observer {
        Observer {
            publication: IdPublication::new(),
            children,
            seen: Rc::new(RefCell::new(Vec::new())),
        }
    }
    #[test]
    fn retained_identity_is_none_before_mount_after_sever_and_after_arena_drop() {
        openapp_test_worker::on_main(|| {
            let widget = observer(Vec::new());
            let read = widget.publication.read_only();
            assert_eq!(read.peek(), None);
            let mut arena = WidgetArena::new();
            let (first, _) = arena.insert_dyn(Box::new(widget));
            assert_eq!(read.peek(), Some(first));
            let removed = arena.remove(first).unwrap();
            assert_eq!(
                read.peek(),
                None,
                "sever clears a retained handle before dropping the widget"
            );
            let (second, _) = arena.insert_dyn(removed);
            assert_ne!(first, second);
            assert_eq!(read.peek(), Some(second));
            drop(arena);
            assert_eq!(
                read.peek(),
                None,
                "whole arena destruction severs publications too"
            );
        });
    }
    #[test]
    fn deferred_work_reads_the_current_publication_at_fire_time_across_remount() {
        openapp_test_worker::on_main(|| {
            let widget = observer(Vec::new());
            let read = widget.publication.read_only();
            let deferred = move || read.peek();
            let mut arena = WidgetArena::new();
            let (first, _) = arena.insert_dyn(Box::new(widget));
            assert_eq!(deferred(), Some(first));
            let removed = arena.remove(first).unwrap();
            assert_eq!(deferred(), None);
            let (second, _) = arena.insert_dyn(removed);
            assert_eq!(
                deferred(),
                Some(second),
                "the closure captures the reader, never the old ID"
            );
        });
    }
    #[test]
    fn each_dispatch_hop_reads_its_own_identity_while_the_target_stays_the_leaf() {
        openapp_test_worker::on_main(|| {
            let mut arena = WidgetArena::new();
            let leaf = observer(Vec::new());
            let leaf_seen = leaf.seen.clone();
            let (leaf_id, _) = arena.insert_dyn(Box::new(leaf));
            let parent = observer(vec![leaf_id]);
            let parent_seen = parent.seen.clone();
            let (parent_id, _) = arena.insert_dyn(Box::new(parent));
            let scope = SignalScope::new();
            let mut interception = InterceptionStack::new();
            let mut effects = DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
            assert_eq!(
                ctx.widget_id(),
                None,
                "direct-drive contexts claim no recipient"
            );
            let event = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("a".into()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build();
            crate::dispatch::dispatch(
                &arena,
                &WidgetBounds::new(),
                &[parent_id, leaf_id],
                &event,
                &mut ctx,
            );
            assert!(!parent_seen.borrow().is_empty());
            assert!(!leaf_seen.borrow().is_empty());
            assert!(parent_seen
                .borrow()
                .iter()
                .all(|entry| *entry == (parent_id, Some(leaf_id))));
            assert!(leaf_seen
                .borrow()
                .iter()
                .all(|entry| *entry == (leaf_id, Some(leaf_id))));
            assert_eq!(
                ctx.widget_id(),
                None,
                "recipient scope unwinds after dispatch"
            );
        });
    }
}

/// A node's tooltip declaration ([`MountCtx::declare_tooltip`]).
pub struct TooltipDecl {
    pub(crate) text: crate::MaybeSignal<String>,
    pub(crate) anchor:
        Option<ReadSignal<Option<openapp_geo::space::Rect<openapp_geo::space::Local>>>>,
    pub(crate) style: Option<crate::InkSurfaceStyle>,
}

impl TooltipDecl {
    /// A tooltip with `text` (an empty text shows no bubble).
    pub fn new(text: impl Into<crate::MaybeSignal<String>>) -> Self {
        Self {
            text: text.into(),
            anchor: None,
            style: None,
        }
    }
    /// Hang the bubble under `anchor` (node-local) while it reads `Some`;
    /// under the node otherwise. A changed anchor moves a shown bubble.
    pub fn anchor(
        mut self,
        anchor: ReadSignal<Option<openapp_geo::space::Rect<openapp_geo::space::Local>>>,
    ) -> Self {
        self.anchor = Some(anchor);
        self
    }
    /// The bubble's part (surface, text ink, size), field by field over the
    /// overlay's own `bubble_style`.
    pub fn style(mut self, style: crate::InkSurfaceStyle) -> Self {
        self.style = Some(style);
        self
    }
}
