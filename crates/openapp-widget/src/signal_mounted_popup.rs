//! One receiving Runtime owns each signal-bound popup lifecycle.
use crate::{
    Attached, MountCtx, PaintCtx, Popup, PopupAnchor, PopupDismissReason, PopupFocus, PopupId,
    Renderable, Runtime, Widget,
};
use openapp_geo::{Size, WidgetId};
use openapp_signals::{
    guarded_root_effect, EffectHandle, MaybeSignal, SignalBinding, SignalBindingId, SignalRuntime,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

type Factory = Rc<dyn Fn() -> Popup>;
type IntentQueue = Rc<RefCell<Vec<Weak<BindingSlot>>>>;

use crate::popup::PopupOptions;

/// A mount-local claim, registered before layout and retired at the actual
/// outgoing-subtree transition. Its weak binding observation survives retirement
/// so a fading Palette cannot accidentally paint an inline duplicate.
pub(crate) struct PopupHost {
    pub(crate) id: crate::IdPublication,
    retired: Cell<bool>,
    queued: Cell<bool>,
    /// The binding reads `(open, within)` at the last reconcile; `None`
    /// until the first one after mount.
    reconciled: Cell<Option<(bool, bool)>>,
    slot: RefCell<Weak<BindingSlot>>,
    /// What a reconcile submits: the binding, factory, overrides and dismissal
    /// event of the PopupWhen that owns this host.
    request: RefCell<Option<Request>>,
}
type Request = (
    SignalBinding<bool>,
    Factory,
    PopupOptions,
    Rc<crate::LazyEvent<PopupDismissReason>>,
);
impl PopupHost {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            id: crate::IdPublication::new(),
            retired: Cell::new(false),
            queued: Cell::new(false),
            reconciled: Cell::new(None),
            slot: RefCell::new(Weak::new()),
            request: RefCell::new(None),
        })
    }
    pub(crate) fn is_retired(&self) -> bool {
        self.retired.get()
    }
    /// The binding's current reads, untracked.
    fn reads(&self) -> Option<(bool, bool)> {
        let request = self.request.borrow();
        let (open, _, overrides, _) = request.as_ref()?;
        Some((
            open.peek(),
            overrides.within.as_ref().is_none_or(|parent| parent.peek()),
        ))
    }
    /// Whether the binding reads differently from the last reconcile.
    pub(crate) fn owes_reconcile(&self) -> bool {
        !self.retired.get()
            && self
                .reads()
                .is_some_and(|reads| self.reconciled.get() != Some(reads))
    }
    /// Reconcile this host with its binding: run by the
    /// receiving runtime's commit step (inside its deferred-mount owner scope).
    pub(crate) fn reconcile(self: &Rc<Self>) {
        self.reconciled.set(self.reads());
        let Some((open, factory, overrides, dismissed)) = self.request.borrow().clone() else {
            return;
        };
        SignalMountedPopup::submit(Rc::clone(self), open, factory, overrides, dismissed);
    }
    pub(crate) fn mounted(&self) {
        self.retired.set(false);
        self.queued.set(false);
        self.reconciled.set(None);
        *self.slot.borrow_mut() = Weak::new();
    }
    pub(crate) fn retire(&self) {
        self.retired.set(true);
        if let Some(slot) = self.slot.borrow().upgrade() {
            slot.enqueue();
        }
    }
    fn is_mounted(&self) -> bool {
        self.slot
            .borrow()
            .upgrade()
            .is_some_and(|slot| slot.phase.get().popup().is_some())
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Closed,
    MountPending,
    Mounted(PopupId),
    DismissPending(PopupId),
}
impl Phase {
    fn popup(self) -> Option<PopupId> {
        match self {
            Self::Mounted(id) | Self::DismissPending(id) => Some(id),
            _ => None,
        }
    }
}
struct BindingSlot {
    key: SignalBindingId,
    open: SignalBinding<bool>,
    owner: u64,
    host: RefCell<Weak<PopupHost>>,
    phase: Cell<Phase>,
    warned: Cell<bool>,
    queued: Cell<bool>,
    queue: Weak<RefCell<Vec<Weak<BindingSlot>>>>,
    close_effect: RefCell<Option<EffectHandle>>,
    anchor_source: Attached<Option<MaybeSignal<PopupAnchor>>>,
    canonical_anchor: RefCell<Option<MaybeSignal<PopupAnchor>>>,
    region_source: Attached<Option<MaybeSignal<crate::PopupRegion>>>,
    canonical_region: RefCell<Option<MaybeSignal<crate::PopupRegion>>>,
    implicit_target: Attached<Option<WidgetId>>,
    target_source: Attached<Option<MaybeSignal<Option<WidgetId>>>>,
    canonical_target: RefCell<Option<MaybeSignal<Option<WidgetId>>>>,
    within_source: Attached<Option<MaybeSignal<bool>>>,
    // Pending input metadata, consumed once by the canonical popup owner.
    dispatch_prior_focus: Cell<Option<WidgetId>>,
}
impl BindingSlot {
    fn enqueue(self: &Rc<Self>) {
        if self.queued.replace(true) {
            return;
        }
        if let Some(queue) = self.queue.upgrade() {
            queue.borrow_mut().push(Rc::downgrade(self));
            SignalRuntime::mark_pending_paint_for(self.owner);
        } else {
            self.queued.set(false);
        }
    }
    fn live_host(&self) -> Option<Rc<PopupHost>> {
        self.host
            .borrow()
            .upgrade()
            .filter(|host| !host.retired.get())
    }
    fn effective_anchor(&self, tracked: bool) -> Option<PopupAnchor> {
        let fallback = self.canonical_anchor.borrow().clone();
        fallback.map(|fallback| {
            crate::popup::read_effective_anchor(Some(&self.anchor_source), &fallback, tracked)
        })
    }
    fn effective_region(&self, tracked: bool) -> Option<crate::PopupRegion> {
        let source = if tracked {
            self.region_source.get().flatten()
        } else {
            self.region_source.peek().flatten()
        };
        source
            .or_else(|| self.canonical_region.borrow().clone())
            .map(|source| if tracked { source.get() } else { source.peek() })
    }
    fn effective_explicit_target(&self, tracked: bool) -> Option<Option<WidgetId>> {
        let source = if tracked {
            self.target_source.get().flatten()
        } else {
            self.target_source.peek().flatten()
        }
        .or_else(|| self.canonical_target.borrow().clone());
        source.map(|source| if tracked { source.get() } else { source.peek() })
    }
    fn within_open(&self, tracked: bool) -> bool {
        let source = if tracked {
            self.within_source.get().flatten()
        } else {
            self.within_source.peek().flatten()
        };
        source.is_none_or(|source| if tracked { source.get() } else { source.peek() })
    }
    fn bind_anchor(&self, anchor: Option<MaybeSignal<PopupAnchor>>) {
        // Every override uses the same read-only attached source, so the
        // actual popup and its binding observer resolve the same descriptor.
        self.anchor_source.attach(anchor);
    }
}

/// The map is owned by one Runtime instance; the queue contains only weak work
/// intents. Neither host widgets nor callbacks own a second lifecycle map.
#[derive(Default)]
pub(crate) struct SignalMountedPopup {
    slots: RefCell<HashMap<SignalBindingId, Rc<BindingSlot>>>,
    pending: IntentQueue,
}
impl SignalMountedPopup {
    pub(crate) fn has_pending(&self) -> bool {
        !self.pending.borrow().is_empty()
    }
    pub(crate) fn closed_for_dispatch(&self) -> Vec<SignalBindingId> {
        let slots: Vec<_> = self.slots.borrow().values().cloned().collect();
        slots
            .into_iter()
            .filter(|slot| {
                matches!(slot.phase.get(), Phase::Closed)
                    && slot.live_host().is_some()
                    && !slot.open.peek()
            })
            .map(|slot| slot.key.clone())
            .collect()
    }
    pub(crate) fn capture_dispatch_focus(
        &self,
        closed: &[SignalBindingId],
        prior: Option<WidgetId>,
    ) {
        let slots: Vec<_> = self.slots.borrow().values().cloned().collect();
        for slot in slots {
            if !matches!(slot.phase.get(), Phase::Closed) || slot.live_host().is_none() {
                continue;
            }
            if !slot.open.peek() {
                slot.dispatch_prior_focus.set(None);
            } else if closed.contains(&slot.key) {
                // Input that found nothing focused leaves no holder to go back
                // to: the trigger the press focused then takes focus again.
                slot.dispatch_prior_focus.set(prior);
            }
        }
    }
    pub(crate) fn clear(&self) {
        let slots = std::mem::take(&mut *self.slots.borrow_mut());
        self.pending.borrow_mut().clear();
        drop(slots);
    }
    fn current(&self, slot: &Rc<BindingSlot>) -> bool {
        self.slots
            .borrow()
            .get(&slot.key)
            .is_some_and(|found| Rc::ptr_eq(found, slot))
    }
    fn claim(
        &self,
        rt: &Runtime,
        host: &Rc<PopupHost>,
        open: SignalBinding<bool>,
    ) -> Option<(Rc<BindingSlot>, bool)> {
        let id = host.id.read_only().peek()?;
        if host.retired.get() || rt.arena().get(id).is_none() || rt.id_in_pending_drop_subtree(id) {
            return None;
        }
        let key = open.id();
        let existing = self.slots.borrow().get(&key).cloned();
        let slot = existing.unwrap_or_else(|| {
            let slot = rt.scope_run(|| {
                Rc::new(BindingSlot {
                    key: key.clone(),
                    open,
                    owner: rt.window_id().raw().get(),
                    host: RefCell::new(Weak::new()),
                    phase: Cell::new(Phase::Closed),
                    warned: Cell::new(false),
                    queued: Cell::new(false),
                    queue: Rc::downgrade(&self.pending),
                    close_effect: RefCell::new(None),
                    anchor_source: Attached::new(),
                    canonical_anchor: RefCell::new(None),
                    region_source: Attached::new(),
                    canonical_region: RefCell::new(None),
                    implicit_target: Attached::new(),
                    target_source: Attached::new(),
                    canonical_target: RefCell::new(None),
                    within_source: Attached::new(),
                    dispatch_prior_focus: Cell::new(None),
                })
            });
            self.slots.borrow_mut().insert(key, Rc::clone(&slot));
            slot
        });
        *host.slot.borrow_mut() = Rc::downgrade(&slot);
        if let Some(previous) = slot.live_host() {
            if Rc::ptr_eq(&previous, host) {
                return Some((slot, false));
            }
            if let Some(previous_id) = previous.id.read_only().peek() {
                if rt.arena().get(previous_id).is_some()
                    && !rt.id_in_pending_drop_subtree(previous_id)
                {
                    if !slot.warned.replace(true) {
                        openapp_trace::event!("popup::duplicate_signal_host",
                            "level" => "warn", "window_id" => rt.window_id().raw().get(),
                            "first_host" => previous_id.raw().get(), "later_host" => id.raw().get());
                    }
                    return None;
                }
            }
        }
        *slot.host.borrow_mut() = Rc::downgrade(host);
        Some((slot, true))
    }
    fn submit(
        host: Rc<PopupHost>,
        open: SignalBinding<bool>,
        factory: Factory,
        overrides: PopupOptions,
        dismissed: Rc<crate::LazyEvent<PopupDismissReason>>,
    ) {
        if host.retired.get() || host.queued.replace(true) {
            return;
        }
        let request_host = Rc::clone(&host);
        let accepted = crate::runtime::request_deferred_popup_mount(move |rt| {
            request_host.queued.set(false);
            let controller = Rc::clone(&rt.signal_popups);
            let Some((slot, changed_host)) = controller.claim(rt, &request_host, open) else {
                return;
            };
            if changed_host {
                slot.within_source.attach(overrides.within.clone());
            }
            if changed_host && slot.phase.get().popup().is_some() {
                slot.bind_anchor(overrides.anchor_override(slot.canonical_anchor.borrow().clone()));
                slot.region_source.attach(overrides.region.clone());
                slot.target_source.attach(
                    overrides
                        .anchor_target
                        .clone()
                        .or_else(|| slot.canonical_target.borrow().clone()),
                );
                if slot.implicit_target.peek().flatten().is_some() {
                    let host_id = request_host
                        .id
                        .read_only()
                        .peek()
                        .expect("claimed host has an identity");
                    let target = rt.arena().parent_of(host_id).unwrap_or(host_id);
                    slot.implicit_target.attach(Some(target));
                }
                rt.retarget_signal_popup(
                    slot.phase.get().popup().unwrap(),
                    request_host.id.read_only().peek().unwrap(),
                );
            }
            controller.transition(rt, &slot, Some((factory, overrides, dismissed)));
        });
        if !accepted {
            host.queued.set(false);
        }
    }
    pub(crate) fn drain(&self, rt: &mut Runtime) -> bool {
        let mut did_work = false;
        loop {
            let pending = std::mem::take(&mut *self.pending.borrow_mut());
            if pending.is_empty() {
                break;
            }
            did_work = true;
            for weak in pending {
                let Some(slot) = weak.upgrade() else {
                    continue;
                };
                slot.queued.set(false);
                if self.current(&slot) {
                    self.transition(rt, &slot, None);
                }
            }
        }
        did_work
    }
    /// The sole state transition owner for both host requests and binding
    /// invalidations. All user/runtime calls occur with map/slot borrows released.
    fn transition(
        &self,
        rt: &mut Runtime,
        slot: &Rc<BindingSlot>,
        mount: Option<(
            Factory,
            PopupOptions,
            Rc<crate::LazyEvent<PopupDismissReason>>,
        )>,
    ) {
        if !self.current(slot) {
            return;
        }
        if !slot.within_open(false) && slot.open.peek() {
            slot.open.set(false);
        }
        match (slot.open.peek(), slot.phase.get()) {
            (true, Phase::Closed) => {
                let Some(host) = slot.live_host() else {
                    self.prune(slot);
                    return;
                };
                let Some((factory, overrides, dismissed)) = mount else {
                    return;
                };
                let Some(host_id) = host.id.read_only().peek() else {
                    return;
                };
                slot.phase.set(Phase::MountPending);
                let mut popup = rt.scope_run(|| factory());
                overrides.apply_behavior(&mut popup);
                *slot.canonical_anchor.borrow_mut() = Some(popup.anchor.clone());
                *slot.canonical_region.borrow_mut() = popup.region.clone();
                slot.bind_anchor(overrides.anchor_override(slot.canonical_anchor.borrow().clone()));
                slot.region_source.attach(overrides.region.clone());
                popup.signal_anchor = Some(slot.anchor_source.clone());
                popup.signal_region = Some(slot.region_source.clone());
                // Retain the caller's source, including an explicit None. Host
                // replacement rebinds the source through the existing observer.
                *slot.canonical_target.borrow_mut() = popup.declared_target_source();
                slot.target_source.attach(
                    overrides
                        .anchor_target
                        .clone()
                        .or_else(|| slot.canonical_target.borrow().clone()),
                );
                popup.bind_explicit_target(slot.target_source.clone());
                let target = rt.arena().parent_of(host_id).unwrap_or(host_id);
                slot.implicit_target.attach(Some(target));
                popup.signal_anchor_target = Some(slot.implicit_target.clone());
                let open = slot.open.clone();
                // Reset the binding before the factory's declared resets and
                // consumer events, preserving the canonical dismissal order.
                popup.dismiss_resets.insert(
                    0,
                    Rc::new(move || {
                        if open.peek() {
                            open.set(false);
                        }
                    }),
                );
                let prior = Rc::clone(&popup.on_dismiss);
                let weak = Rc::downgrade(slot);
                popup.on_dismiss = Rc::new(move |reason| {
                    if let Some(slot) = weak.upgrade() {
                        slot.phase.set(Phase::Closed);
                        slot.enqueue();
                    }
                    prior(reason);
                    dismissed.fire(reason);
                });
                // Signal/programmatic opening has no EventCtx. The receiving
                // runtime takes over the live anchor owner's menu session before
                // the replacement is pushed, so teardown cannot pop the new one.
                if let Some(owner) = popup.effective_anchor_target() {
                    rt.dismiss_other_menu_bar_chains(owner);
                }
                let id = rt.push_popup(popup, crate::OverlayOrigin::Node(host_id));
                if let Some(prior) = slot.dispatch_prior_focus.take() {
                    rt.restore_signal_popup_prior_focus(id, prior);
                }
                slot.phase.set(Phase::Mounted(id));
                let weak = Rc::downgrade(slot);
                let open = slot.open.clone();
                let initial = Cell::new(true);
                let observer = guarded_root_effect(move || {
                    let wants_open = open.get();
                    if let Some(slot) = weak.upgrade() {
                        // One observer tracks both the open binding and the
                        // current anchor source (including source reattachment).
                        // Reads occur without a map/slot/arena borrow held.
                        let _ = slot.effective_anchor(true);
                        let _ = slot.effective_region(true);
                        let _ = slot.implicit_target.get();
                        let _ = slot.effective_explicit_target(true);
                        let _ = slot.within_open(true);
                        let first = initial.replace(false);
                        if !wants_open || !first {
                            slot.enqueue();
                        }
                    }
                });
                *slot.close_effect.borrow_mut() = Some(observer);
            }
            (true, Phase::Mounted(id)) => {
                if let Some(region) = slot.effective_region(false) {
                    rt.sync_signal_popup_target(id, region.owner_id());
                } else if let Some(target) = slot.effective_explicit_target(false) {
                    rt.sync_signal_popup_target(id, target);
                } else if let Some(candidate) = slot.implicit_target.peek().flatten() {
                    let target = slot
                        .effective_anchor(false)
                        .filter(|anchor| crate::popup::anchor_is_directional(*anchor))
                        .map(|_| candidate);
                    rt.sync_signal_popup_target(id, target);
                }
            }
            (false, Phase::Mounted(id)) => {
                slot.phase.set(Phase::DismissPending(id));
                if !rt.dismiss_popup(id, PopupDismissReason::Programmatic) {
                    slot.phase.set(Phase::Closed);
                }
            }
            _ => {}
        }
        self.prune(slot);
    }
    fn prune(&self, slot: &Rc<BindingSlot>) {
        if matches!(slot.phase.get(), Phase::Closed) {
            if slot.live_host().is_some() && !slot.open.peek() {
                slot.dispatch_prior_focus.set(None);
            }
            let observer = slot.close_effect.borrow_mut().take();
            drop(observer);
            let _ = slot.canonical_anchor.borrow_mut().take();
            let _ = slot.canonical_region.borrow_mut().take();
            let _ = slot.canonical_target.borrow_mut().take();
            if slot
                .target_source
                .peek()
                .is_some_and(|source| source.is_some())
            {
                slot.target_source.attach(None);
            }
            if slot
                .region_source
                .peek()
                .is_some_and(|source| source.is_some())
            {
                slot.region_source.attach(None);
            }
            if slot.implicit_target.peek().flatten().is_some() {
                slot.implicit_target.attach(None);
            }
            if slot
                .anchor_source
                .peek()
                .is_some_and(|source| source.is_some())
            {
                slot.anchor_source.attach(None);
            }
            if slot.live_host().is_none() && self.current(slot) {
                self.slots.borrow_mut().remove(&slot.key);
            }
        }
    }
}

/// A zero-size, paint-free, signal-driven popup host. Its mount observes the
/// binding; the receiving Runtime owns the popup.
pub struct PopupWhen {
    open: SignalBinding<bool>,
    build: Factory,
    overrides: PopupOptions,
    dismissed: Rc<crate::LazyEvent<PopupDismissReason>>,
    host: Rc<PopupHost>,
}
/// A signal-driven, focus-scoped [`Popup`] host — the command-openable modal.
///
/// Construct via [`popup_when`]; do not name `PopupWhen` in app code beyond the
/// return type.
///
/// # Signal-owned lifecycle
///
/// A mounted host binds one open Signal to a fresh body factory. Widget input,
/// accessibility actions, commands and model updates all write that Signal.
/// The receiving runtime owns the popup stack entry, focus scope, prior-focus
/// restoration and every ending; Escape and outside click reset the same Signal.
/// CommandPalette and the catalog's owner popups use this same controller.
///
/// # Contract
///
/// - **Two-way binding.** Any dismissal path — the signal, `Escape`, or an
///   outside click — leaves `open` reading `false`, so the signal always
///   reflects whether the modal is showing.
/// - **Rebuilt per open.** `build` is called afresh on every `false → true`
///   transition, so each open starts from clean per-open state (the same
///   `Popup::new(fresh_widget)` shape a trigger's `handle` uses). Content is
///   torn down on dismiss.
/// - **Window-centered by default.** With no trigger rect, the default anchor is
///   [`PopupAnchor::window_center`]; override with [`PopupWhen::anchor`] (e.g.
///   [`PopupAnchor::at_point`] for a caret-anchored surface).
/// - **Placement.** The host paints nothing and lays out at zero size. It
///   MUST be mounted in a window's tree (any position: a flex child, a grid
///   cell, a full-bleed child, the window root); its mount observes the
///   signal. A host that is never mounted never opens. It is SAFE inside an enclosing reactive rebuild scope
///   (`dynamic` / `for_each` / `crossfade`): mount state is keyed on the bound
///   `open` endpoint's identity, not on the transient host instance, so a host
///   re-minted while `open == true` observes the EXISTING mount and does not
///   open a second copy — the already-open modal simply persists across the
///   rebuild. (The mount belongs to the BINDING: while `open` reads `true` the
///   modal shows regardless of which host instance is currently resident, and
///   if the sole host is removed the modal stays up until `open` is set `false`
///   — set the signal, not the tree shape, to dismiss.)
///
/// A whole signal retains its identity when converted to a binding. For a
/// projected field, retain the binding outside the rebuilding view and clone it
/// into hosts; independently constructed projections have distinct identities.
///
/// # Example — open a drag-to-size grid from a menu command
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
/// # use openapp::{MenuDef, MenuItem, PopupAnchor};
/// # #[derive(Clone, PartialEq)] struct Grid;
/// # impl Grid { fn new(_: Signal<bool>) -> Self { Grid } }
/// # impl Renderable for Grid {
/// #   fn paint(&self, _: &mut PaintCtx<'_>, _: openapp::space::Rect<openapp::space::Committed>) {}
/// # }
/// # impl Widget for Grid {
/// #     fn style_properties(&self) -> Option<&openapp_widget::StyleProps> { None }}
/// let open = Signal::new(false);
///
/// // A MENU COMMAND opens it by writing the same Signal.
/// // (`Signal<T>` is an owning handle, not `Copy` — clone per capture.)
/// let activated = openapp_signals::Event::new();
/// let _subscription = activated.subscribe({
///     let open = open.clone();
///     move |_id: &openapp_platform_services::ActionId| open.set(true)
/// });
/// let _item = MenuItem::item("Insert Table…", None, "app.insert-table", activated);
///
/// // The host lives once in the root tree; `open.set(true)` mounts the modal.
/// let _root = column()
///     .child(popup_when(open.clone(), move || Grid::new(open.clone())));
/// ```
pub fn popup_when<W: Widget + 'static>(
    open: impl Into<SignalBinding<bool>>,
    build: impl Fn() -> W + 'static,
) -> PopupWhen {
    PopupWhen::from_popup(open, move || {
        Popup::new(build()).anchor(PopupAnchor::window_center())
    })
}
impl PopupWhen {
    /// Compose a fully configured Popup factory. Its policies, reset declarations
    /// and dismiss listeners survive; explicit host builders override only their field.
    pub fn from_popup(
        open: impl Into<SignalBinding<bool>>,
        build: impl Fn() -> Popup + 'static,
    ) -> Self {
        Self {
            open: open.into(),
            build: Rc::new(build),
            overrides: PopupOptions::default(),
            dismissed: Rc::new(crate::LazyEvent::new()),
            host: PopupHost::new(),
        }
    }
    /// Whether this binding actually has a mounted popup in its receiving Runtime.
    /// False before receiver discovery, including standalone paint fixtures.
    pub fn is_mounted(&self) -> bool {
        self.host.is_mounted()
    }
    /// Override the anchor with a constant or reactive source. A replacement host
    /// rebinds the source without remounting the popup or copying anchor values.
    pub fn anchor(mut self, anchor: impl Into<MaybeSignal<PopupAnchor>>) -> Self {
        self.overrides.anchor = Some(anchor.into());
        self
    }
    /// Attach to live local geometry owned by a mounted node. Replacement hosts
    /// rebind the descriptor source through the existing single popup observer.
    pub fn anchor_region(mut self, region: impl Into<MaybeSignal<crate::PopupRegion>>) -> Self {
        self.overrides.region = Some(region.into());
        self
    }
    /// Focus the first focusable popup descendant when it mounts.
    pub fn autofocus(mut self) -> Self {
        self.overrides.autofocus = true;
        self
    }
    /// Override the popup's focus scope role.
    pub fn focus_role(mut self, role: PopupFocus) -> Self {
        self.overrides.focus_role = Some(role);
        self
    }
    /// Deliver a dismissing outside click to an underlying text input.
    pub fn deliver_outside_click_to_inputs(mut self) -> Self {
        self.overrides.delivery = Some(crate::OutsideClickDelivery::ToInputs);
        self
    }
    /// Bind a constant or reactive target; the host writes deferred ids at mount.
    /// A replacement host rebinds this source without rebuilding the popup body.
    pub fn anchor_target(mut self, target: impl Into<MaybeSignal<Option<WidgetId>>>) -> Self {
        self.overrides.anchor_target = Some(target.into());
        self
    }
    /// Keep this binding open only while the parent binding is open. Closing
    /// the parent resets this open flag and tears down the child popup.
    /// Holds only the parent's read signal, never its host or mounted body.
    pub fn within(self, parent: &PopupWhen) -> Self {
        self.within_source(parent.open.read_only().into())
    }
    fn within_source(mut self, parent: MaybeSignal<bool>) -> Self {
        self.overrides.within = Some(parent);
        self
    }
    /// Framework composition bridge for menu bodies and live overflow triggers.
    /// Uses the same parent-read condition and transition owner as `within`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__runtime-internal"))]
    pub fn within_read(self, parent: impl Into<MaybeSignal<bool>>) -> Self {
        self.within_source(parent.into())
    }
    /// Override outside-click dismissal.
    pub fn dismiss_on_outside_click(mut self, dismiss: bool) -> Self {
        self.overrides.outside = Some(dismiss);
        self
    }
    /// Override Escape dismissal.
    pub fn dismiss_on_escape(mut self, dismiss: bool) -> Self {
        self.overrides.escape = Some(dismiss);
        self
    }
    /// Apply the shared options vocabulary. Replaces previous host options.
    pub fn options(mut self, options: PopupOptions) -> Self {
        self.overrides = options;
        self
    }
    /// Offset the effective factory or host anchor.
    pub fn offset(mut self, offset: openapp_geo::Point) -> Self {
        self.overrides.offset = Some(offset);
        self
    }
    /// Set the delivery policy, including Anywhere.
    pub fn outside_click_delivery(mut self, delivery: crate::OutsideClickDelivery) -> Self {
        self.overrides.delivery = Some(delivery);
        self
    }
    /// Restore focus to a live mounted widget when this popup dismisses.
    pub fn restore_focus_to<W: ?Sized>(mut self, target: crate::WidgetHandle<W>) -> Self {
        self.overrides.restore_focus_target = Some(target.id());
        self
    }
    /// Declare a reset performed by the canonical dismiss relay.
    pub fn reset_on_dismiss<T: Clone + std::fmt::Debug + 'static>(
        mut self,
        signal: impl Into<SignalBinding<T>>,
        value: T,
    ) -> Self {
        self.overrides = self.overrides.reset_on_dismiss(signal, value);
        self
    }
    /// Observe dismissal after the binding and configured reset declarations settle.
    pub fn dismissed(&self) -> openapp_signals::Event<PopupDismissReason> {
        self.dismissed.get()
    }
}
impl Renderable for PopupWhen {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupWhen {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    /// The host occupies no space wherever it sits.
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(Size::default().into())
    }

    fn mount(&self, mount: &MountCtx<'_>) {
        *self.host.request.borrow_mut() = Some((
            self.open.clone(),
            Rc::clone(&self.build),
            self.overrides.clone(),
            Rc::clone(&self.dismissed),
        ));
        let (open, within) = (self.open.clone(), self.overrides.within.clone());
        mount.signal_popup_host(&self.host, move || {
            let _ = open.get();
            if let Some(parent) = &within {
                let _ = parent.get();
            }
        });
    }
    fn type_name(&self) -> &'static str {
        "PopupWhen"
    }
}

#[cfg(test)]
#[path = "signal_mounted_popup_tests.rs"]
mod tests;
