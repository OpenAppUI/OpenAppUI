//! The change-notification substrate: the [`ListenerList`] registry, the
//! model-owned [`Subscription`] RAII handle, and the synchronous `notify` body with its panic-safe re-entrant guard.
//!
//! This is the load-bearing piece every `*Model` mutates against. It is
//! **pure std** — there is no signal graph here (DD2). A model owns an
//! `Rc<RefCell<ListenerList<C>>>` per change channel; `subscribe()` pushes an
//! entry and hands back a [`Subscription`] carrying that entry's **alive
//! flag** (an `Rc<Cell<bool>>`). Dropping the [`Subscription`] is a
//! **tombstone write** — `alive.set(false)` — so a view never leaks a
//! listener after dismount.
//!
//! # Tombstone unsubscribe — borrow-free by construction
//!
//! Unsubscription deliberately does **not** remove the registry entry (the
//! earlier `Weak`-back-pointer + id-keyed `remove` design did, which made
//! `Subscription::drop` take a `RefCell` borrow — a latent panic if a listener
//! dropped a `Subscription` from inside a notification pass). A `Cell` write
//! needs no borrow, so dropping a `Subscription` is **infallible and legal
//! anywhere** — including from inside a listener mid-pass, after the model is
//! gone, or during unwind. Delivery stops **immediately**: [`Notifier::notify`]
//! checks the flag right before each call, so a listener whose `Subscription`
//! dropped earlier in the same pass is never invoked again, not even later in
//! that pass.
//!
//! Dead (tombstoned) entries are **compacted lazily** — physically removed by
//! a `retain` at the start of the next `subscribe`/`notify` when no pass is in
//! flight. [`Notifier::listener_count`] reports **live** entries only, so the
//! observable cardinality is unaffected by deferred compaction.
//!
//! # Mid-pass subscribe — sees only later events
//!
//! Because `notify` iterates over a **length snapshot** taken at pass start
//! (and tombstoning never shifts entries mid-pass, so indices stay stable), a
//! listener registered from inside a listener is appended past the snapshot
//! and does **not** receive the in-flight event. It observes only events
//! emitted after its `subscribe` returned.
//!
//! `notify(&change)` fires every live listener **synchronously, in
//! registration order, inside the mutation call** (`docs/MODEL_VIEW.md:282`).
//! A [`Cell<bool>`] `notifying` flag — set through the panic-safe
//! [`NotifyGuard`] — detects a listener re-entering a mutator. The registry
//! borrow is **released before each listener runs** (only short per-entry
//! borrows are taken), which is what makes mid-pass subscribe/unsubscribe
//! borrow-safe.
//!
//! # Re-entrant notify — QUEUED and delivered after the outer pass
//!
//! Every mutator mutates FIRST and notifies SECOND, so by the time a listener
//! re-enters a mutator the model is **already changed**. Dropping that
//! re-entrant notification (with a debug panic or a release
//! silent return) would leave every proxy registered before the re-entrant
//! listener holding a stale snapshot with no `Reset` to heal it.
//!
//! So `notify` **queues** a change raised while a pass is in flight and drains
//! the queue — FIFO, in the same registration order, through the same delivery
//! loop — after the outer pass's listeners have run, while the guard still
//! holds `notifying == true` (so a change raised during the drain is itself
//! queued, never recursed). The drain is bounded by
//! [`MAX_REENTRANT_DELIVERIES`], a **hard depth cap that is part of the
//! contract**: a listener that re-mutates on every delivery — unbounded
//! recursion that would otherwise loop forever — is halted by a **panic in
//! both debug and release** once the cap is crossed, rather than silently
//! dropping the excess (a silent drop is exactly the data loss the queue
//! prevents, so the runaway case must be loud, not lossy). Legitimate
//! re-entrancy (a proxy chain forwarding one base mutation, even a bounded
//! cascade of them) sits far below the cap, so nothing real ever trips it. A
//! panicking listener — including the cap panic — unwinds through the
//! [`NotifyGuard`], which resets the flag **and clears the pending queue**, so
//! a later pass never replays a half-delivered burst.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// Hard depth cap on re-entrant change-notifications within a single outer
/// [`Notifier::notify`] pass — **part of the contract**.
///
/// A change raised while a pass is in flight is FIFO-queued and delivered after
/// the outer pass's listener loop, so every downstream proxy sees every base
/// mutation. Delivering a queued change may itself enqueue another (a listener
/// that re-mutates on every delivery); left unchecked that is unbounded
/// recursion. This cap bounds it in two places — the pending queue never holds
/// more than this many events, and a single pass never delivers more than this
/// many re-entrant events — and **crossing it panics in both debug and
/// release** (the panic message contains `"re-entrant"`). The panic is
/// deliberate: silently dropping the excess would cause exactly the data
/// loss the queue prevents, so runaway recursion must fail loudly, not
/// lossily. Legitimate re-entrancy — a proxy chain forwarding one base
/// mutation, or even a bounded cascade of re-entrant mutations — sits far
/// below this bound, so nothing real ever trips it.
const MAX_REENTRANT_DELIVERIES: usize = 1024;

/// A listener callback behind its own shareable cell, so [`Notifier::notify`]
/// can clone a cheap handle to it under a **short** registry borrow, release
/// the registry, and only then invoke the callback — the wiring that makes
/// subscribe/unsubscribe from inside a listener legal.
type SharedListener<C> = Rc<RefCell<Box<dyn FnMut(&C)>>>;

/// One registered listener: the **alive flag** shared with the entry's [`Subscription`] (the tombstone
/// the handle's `Drop` writes), and the boxed `FnMut` callback (DD1).
struct Entry<C> {
    /// `true` while the entry's [`Subscription`] lives. Written (to `false`)
    /// exactly once, by `Subscription::drop`; read by `notify` immediately
    /// before each call and by compaction's `retain`.
    alive: Rc<Cell<bool>>,
    /// The callback. `FnMut` (DD1): a real listener — especially a proxy —
    /// mutates its own state from inside the callback.
    listener: SharedListener<C>,
    observed: Rc<Cell<u64>>,
}

/// The per-channel listener registry a concrete model owns (one per change
/// type `C` — [`ListChange`] / [`TableChange`] / [`TreeChange`]).
///
/// Entries are stored in **registration order**; the surrounding [`Notifier`]
/// fires the live ones in that order. Pure std — no signal graph (DD2).
///
/// A model wraps this in a [`Notifier`] (which owns the `Rc<RefCell<…>>` plus
/// the DD5 `notifying` flag) and hands each [`Subscription`] its entry's
/// alive flag.
///
/// [`ListChange`]: crate::ListChange
/// [`TableChange`]: crate::TableChange
/// [`TreeChange`]: crate::TreeChange
pub(crate) struct ListenerList<C> {
    /// Entries in registration order. Tombstoned (dead) entries linger here
    /// until the next compaction; `retain` preserves the relative order of
    /// survivors, so registration-order delivery is unaffected.
    entries: Vec<Entry<C>>,
}

impl<C> ListenerList<C> {
    /// Create an empty registry.
    fn new() -> Self {
        ListenerList {
            entries: Vec::new(),
        }
    }

    /// Register `listener`, returning the new entry's **alive flag** (the
    /// tombstone handle the [`Subscription`] will own).
    ///
    /// Live listeners fire in the order they were registered.
    fn subscribe(&mut self, listener: Box<dyn FnMut(&C)>, revision: u64) -> Rc<Cell<bool>> {
        let alive = Rc::new(Cell::new(true));
        self.entries.push(Entry {
            alive: Rc::clone(&alive),
            listener: Rc::new(RefCell::new(listener)),
            observed: Rc::new(Cell::new(revision)),
        });
        alive
    }

    /// Physically drop every tombstoned entry (deferred compaction).
    ///
    /// Called only while **no** notification pass is in flight — mid-pass, the
    /// pass's length snapshot relies on entry positions staying stable.
    /// `Vec::retain` preserves the survivors' relative (registration) order.
    fn compact(&mut self) {
        self.entries.retain(|e| e.alive.get());
    }

    /// The number of **live** (non-tombstoned) listeners.
    ///
    /// Counts alive flags, never `entries.len()`: a dropped `Subscription`
    /// leaves the count immediately, even before compaction physically removes
    /// its entry. Read only by the test-gated `Notifier::listener_count`.
    #[cfg(any(test, feature = "__test-support"))]
    fn live_len(&self) -> usize {
        self.entries.iter().filter(|e| e.alive.get()).count()
    }
}

/// **The one publisher a model owns** — for every model contract
/// ([`crate::ListModel`], [`crate::TableModel`], the sparse grid,
/// [`crate::TreeModel`]; the tree instantiation is [`crate::TreeNotifier`]).
///
/// A model has two channels: the tracked reads widgets observe
/// ([`Self::reactivity`]) and the structured deltas model-side clients receive
/// ([`Self::subscribe`]). A model contract requires only
/// [`ModelPublisher::notifier`](crate::ModelPublisher::notifier) and PROVIDES
/// both channels from it ([`ModelChannels`](crate::ModelChannels)), so they
/// cannot diverge; publish every committed change through [`Self::notify`],
/// which invalidates the reads the change affects AND delivers the delta in one
/// call.
///
/// `Notifier` is a cheap handle: a clone is the SAME publisher (one registry,
/// one re-entrancy guard, one reactivity), which is what `notifier()` returns.
///
/// ```
/// use openapp_model::{
///     ModelChannels, ModelPublisher, NodeIdAny, Notifier, TreeChange, TreeChildren, TreeModel,
///     TreeNavigation, TreeNotifier,
/// };
///
/// /// A flat list of labels under one root (id 0); ids 1.. are the rows.
/// struct Labels {
///     rows: Vec<String>,
///     notifier: TreeNotifier,
/// }
///
/// impl Labels {
///     fn push(&mut self, label: &str) {
///         self.rows.push(label.into());
///         // One call feeds both channels.
///         self.notifier.notify(&TreeChange::Inserted {
///             parent: NodeIdAny::new(0u32),
///             start: self.rows.len() - 1,
///             len: 1,
///         });
///     }
/// }
///
/// impl ModelPublisher for Labels {
///     type Change = TreeChange;
///     fn notifier(&self) -> Notifier<TreeChange> {
///         self.notifier.clone()
///     }
/// }
///
/// impl TreeNavigation for Labels {
///     type NodeId = u32;
///     fn root_untracked(&self) -> u32 {
///         0
///     }
///     fn child_slots_untracked(&self, node: u32) -> TreeChildren<u32> {
///         let rows = if node == 0 { (1..=self.rows.len() as u32).collect() } else { Vec::new() };
///         TreeChildren::dense(rows)
///     }
/// }
///
/// impl TreeModel for Labels {
///     type Item = String;
///     fn parent_untracked(&self, node: u32) -> Option<u32> {
///         (node != 0 && node as usize <= self.rows.len()).then_some(0)
///     }
///     fn item_untracked(&self, node: u32) -> Option<String> {
///         node.checked_sub(1).and_then(|i| self.rows.get(i as usize).cloned())
///     }
/// }
///
/// let mut labels = Labels { rows: Vec::new(), notifier: TreeNotifier::new() };
/// let seen = std::rc::Rc::new(std::cell::Cell::new(0));
/// let sink = std::rc::Rc::clone(&seen);
/// let _sub = labels.subscribe(move |_| sink.set(sink.get() + 1));
/// let before = labels.reactivity().revision();
/// labels.push("a");
/// assert_eq!(seen.get(), 1, "the delta reached the listener");
/// assert!(labels.reactivity().revision() > before, "the tracked reads were invalidated");
/// assert_eq!(labels.child_count(0), 1);
/// ```
///
/// Internally: the listener registry, the re-entrant-mutation flag, **plus**
/// the bounded FIFO queue of re-entrant change-notifications awaiting delivery.
///
/// The flag lives here, **outside** the `RefCell<ListenerList>`, on purpose:
/// [`Notifier::notify`] checks it **before** borrowing the registry, so a
/// re-entrant mutator (a listener that called back into a model mutator)
/// observes the flag and **queues** its change — **before** it can trip a
/// `RefCell` double-borrow with the wrong message. This is the load-bearing
/// wiring each model puts inside itself.
pub struct Notifier<C> {
    /// Shared by every clone of this handle (`ModelReactivity` is itself a
    /// shared handle).
    reactivity: crate::ModelReactivity,
    /// The shared registry. `Rc<RefCell<…>>`; `notify` takes only **short**
    /// borrows (never across a listener call), so subscribe/unsubscribe from
    /// inside a listener cannot double-borrow it.
    list: Rc<RefCell<ListenerList<C>>>,
    /// Re-entrant-mutation guard. `true` while a `notify` pass fires listeners
    /// (including the post-pass drain). Held outside the `RefCell` so it is
    /// checkable without a registry borrow. `Rc`-shared by every clone of the
    /// handle (a clone is the same publisher, so a pass in flight on one
    /// handle queues a re-entrant notify raised through another).
    notifying: Rc<Cell<bool>>,
    /// Re-entrant change-notifications queued while a pass is in flight,
    /// delivered FIFO after the outer pass's listeners run. Empty whenever no
    /// pass is live; a panicking listener's [`NotifyGuard`] drop clears it so a
    /// later pass never replays a half-delivered burst. Bounded by
    /// [`MAX_REENTRANT_DELIVERIES`]. `Rc`-shared like the flag.
    pending: Rc<RefCell<VecDeque<(u64, u64, C)>>>,
    /// Mutation sequence independent of the content/geometry publication counts.
    revision: Rc<Cell<u64>>,
    /// Deferred publishers read the backing data revision through this hook.
    data_revision: Option<Rc<dyn Fn() -> u64>>,
}

impl Notifier<crate::ListChange> {
    /// Publish an atomic set of sequential row edits after all data is committed.
    /// Ordinary listeners receive Reset for multiple edits, so no intermediate
    /// coordinates are misrepresented. Revision-checked key projections can
    /// consume the bounded edit history without a second subscription.
    pub fn notify_batch(&self, changes: &[crate::ListChange]) {
        match changes {
            [] => {}
            [change] => self.notify(change),
            changes if changes.len() <= 128 => {
                self.notify_rows(&crate::ListChange::Reset, Some(changes.to_vec()))
            }
            _ => self.notify(&crate::ListChange::Reset),
        }
    }
}

/// A clone is the SAME publisher: one registry, one guard, one queue, one
/// reactivity. No `C: Clone` bound — only the handles are cloned.
impl<C> Clone for Notifier<C> {
    fn clone(&self) -> Self {
        Notifier {
            reactivity: self.reactivity.clone(),
            list: Rc::clone(&self.list),
            notifying: Rc::clone(&self.notifying),
            pending: Rc::clone(&self.pending),
            revision: Rc::clone(&self.revision),
            data_revision: self.data_revision.clone(),
        }
    }
}

impl<C> Default for Notifier<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> Notifier<C> {
    /// Construct an empty notifier (no listeners, a fresh publication boundary).
    pub fn new() -> Self {
        Notifier {
            reactivity: crate::ModelReactivity::new(),
            list: Rc::new(RefCell::new(ListenerList::new())),
            notifying: Rc::new(Cell::new(false)),
            pending: Rc::new(RefCell::new(VecDeque::new())),
            revision: Rc::new(Cell::new(0)),
            data_revision: None,
        }
    }

    /// A deferred publisher whose data can change before its notifications.
    /// The callback must observe the backing data's revision without tracking.
    pub(crate) fn with_data_revision(revision: impl Fn() -> u64 + 'static) -> Self {
        let notifier = Self::new();
        notifier.revision.set(revision());
        Self {
            data_revision: Some(Rc::new(revision)),
            ..notifier
        }
    }

    /// Revision of live backing data, including unpublished deferred writes.
    pub(crate) fn current_revision(&self) -> u64 {
        self.data_revision
            .as_ref()
            .map_or_else(|| self.revision.get(), |revision| revision())
    }

    /// The tracked-read channel: return this from the model's `reactivity()`.
    /// The same publisher for every call.
    pub fn reactivity(&self) -> crate::ModelReactivity {
        self.reactivity.clone()
    }

    /// Register `listener`, returning the RAII [`Subscription`].
    ///
    /// The exact wiring a model's `subscribe` performs: push the entry,
    /// hand back a [`Subscription`] owning the entry's **alive flag** (the
    /// tombstone its `Drop` writes). Legal from inside a listener mid-pass:
    /// the new entry is appended past the in-flight pass's length snapshot,
    /// so it observes only events emitted after this call returns.
    ///
    /// Compaction of previously-tombstoned entries piggybacks here when no
    /// pass is in flight.
    ///
    /// Delivery is SYNCHRONOUS on purpose (mutate-then-notify): a filtered or
    /// sorted proxy must see each change before the next mutation, or its
    /// indices drift. That is why this is a listener door and not an `Event`.
    // A caller forwarding an object-safe `Box` passes it as is.
    pub fn subscribe(&self, listener: impl FnMut(&C) + 'static) -> Subscription {
        let listener: Box<dyn FnMut(&C)> = Box::new(listener);
        // Deferred compaction (never mid-pass: a live pass's index snapshot
        // relies on entry positions staying stable).
        if !self.notifying.get() {
            self.list.borrow_mut().compact();
        }
        let revision = self.current_revision();
        let alive = self.list.borrow_mut().subscribe(listener, revision);
        Subscription::new(alive)
    }

    /// The live listener count — the band-aid-immune cardinality the W-01.1 /
    /// W-02.1 witnesses read (gate item 10). Counts **alive** entries, so a
    /// dropped `Subscription` leaves the count immediately, independent of
    /// deferred compaction.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn listener_count(&self) -> usize {
        self.list.borrow().live_len()
    }

    /// Fire every live listener with `change`, synchronously, in registration
    /// order — then deliver any change a listener raised re-entrantly.
    ///
    /// Nested mutations commit immediately and queue their notifications. Each
    /// delivery records its mutation revision. A listener receives a precise
    /// delta only when its last observed revision is that delta's predecessor
    /// and the live model is still at the delta's revision. Otherwise it receives
    /// the change type's `Reset` and rebuilds from live data. This rule also
    /// prevents queued deltas from being applied twice after an earlier rebuild.
    /// Delivery counts and FIFO order remain unchanged; coordinates are never
    /// interpreted against a different source revision.
    ///
    /// Otherwise the flag is set through the panic-safe `NotifyGuard` (resets
    /// the flag **and clears the pending queue** on drop, so a **panicking
    /// listener never leaves the flag stuck** nor a burst half-delivered), the
    /// `change` is delivered to a **length snapshot** of the registry, and then
    /// the pending queue is drained FIFO through the same delivery path while
    /// the guard still holds `notifying == true` — so a change raised during
    /// the drain is itself queued, never recursed. Each delivered change
    /// iterates the registry with only **short** borrows:
    ///
    /// - each entry's alive flag is checked **immediately before its call**, so
    ///   a `Subscription` dropped earlier in this very pass silences its
    ///   listener for the remainder of the pass;
    /// - the registry borrow is released before the listener runs, so a
    ///   listener may legally `subscribe` (appended past the snapshot — sees
    ///   only later events) or drop a `Subscription` (a borrow-free tombstone
    ///   write) from inside its callback;
    /// - tombstoning never shifts entries and subscribing only appends, so the
    ///   snapshot's indices stay valid for the whole delivery.
    ///
    /// The drain is bounded by `MAX_REENTRANT_DELIVERIES`, a hard contract
    /// cap: a listener that re-mutates on every delivery is unbounded
    /// recursion, and crossing the cap — either the pending queue reaching it
    /// or the pass delivering that many re-entrant events — **panics in both
    /// debug and release** (message contains `"re-entrant"`), rather than
    /// silently dropping the excess (which would lose the queued
    /// changes). `C: Clone` so a queued change can be owned across the pass.
    ///
    /// **Contain, complete, then re-raise**: each
    /// listener runs inside `catch_unwind`, so a panicking listener never
    /// abandons the listeners registered after it — on the outer delivery and on
    /// every drained one. Every panic is reported (`openapp_model::listener_panic`);
    /// after the whole pass — and after the guard restored the flag and cleared
    /// the queue — the FIRST payload is re-raised, so the mutator's caller still
    /// sees the panic, only every listener was notified first. Later payloads of
    /// the same pass are reported and dropped.
    ///
    /// # Panics
    ///
    /// Panics (debug and release) if re-entrant mutations from within one outer
    /// pass exceed `MAX_REENTRANT_DELIVERIES` — i.e. a listener that mutates
    /// the model on every delivery, which is unbounded recursion. Re-raises the
    /// first panic a listener raised during the pass, after complete delivery.
    pub fn notify(&self, change: &C)
    where
        C: Clone + crate::reactivity::ModelChange,
    {
        self.notify_rows(change, None);
    }

    fn notify_rows(&self, change: &C, rows: Option<Vec<crate::ListChange>>)
    where
        C: Clone + crate::reactivity::ModelChange,
    {
        let revision = self.data_revision.as_ref().map_or_else(
            || self.revision.get().wrapping_add(1),
            |revision| revision(),
        );
        let previous = self.revision.replace(revision);
        // Mutators have committed their data before this boundary. Publish
        // immediately, including reentrant mutations queued for precise delivery.
        let before = self.reactivity.revision();
        crate::reactivity::sealed::Sealed::publish(change, &self.reactivity);
        self.reactivity.record_rows(before, || {
            if self.data_revision.is_some() && revision != previous.wrapping_add(1) {
                vec![crate::ListChange::Reset]
            } else {
                rows.unwrap_or_else(|| crate::reactivity::sealed::Sealed::rows(change))
            }
        });
        if self.notifying.get() {
            // A pass is in flight: this is a re-entrant mutation. The model
            // already changed (mutate-then-notify), so drop-would-desync every
            // proxy that fired before the re-entrant listener. QUEUE the change;
            // the outermost pass drains it after its listeners run (A5-04).
            let mut pending = self.pending.borrow_mut();
            if pending.len() >= MAX_REENTRANT_DELIVERIES {
                // The pending queue is at its hard cap — a listener is
                // re-mutating faster than the bounded drain delivers, i.e.
                // unbounded recursion. PANIC (debug and release) rather than
                // drop the excess: a silent drop is the A5-04 data loss this
                // remediation removes, so the runaway case must be loud, not
                // lossy. The panic unwinds through the outer pass's
                // `NotifyGuard`, which clears the flag and the queue.
                panic!(
                    "re-entrant model mutation from inside a listener: the pending \
                     change-notification queue reached its hard cap of \
                     {MAX_REENTRANT_DELIVERIES} events. A listener is re-mutating \
                     the model on every delivery (unbounded recursion) — mutate \
                     models only outside listener callbacks."
                );
            }
            pending.push_back((previous, revision, change.clone()));
            return;
        }
        // The FIRST listener panic of the whole pass (outer delivery + drain).
        // Every listener still runs — delivery is complete — and the payload is
        // re-raised only AFTER `_guard` restored the flag and cleared the queue
        // (w7-19, the model break pass #9 + #19).
        let first_panic: Option<Box<dyn std::any::Any + Send>>;
        {
            let _guard = NotifyGuard::set(&self.notifying, &self.pending);

            // The outer pass: deliver the caller's change to the current registry.
            let mut first = self.deliver_once(change, previous, revision);

            // Drain re-entrant changes queued during the outer pass (and during the
            // drain itself), FIFO, in the same registration order, while the guard
            // still holds `notifying == true`. Bounded so a listener that re-enters
            // on every delivery terminates instead of looping unboundedly.
            let mut delivered = 0usize;
            loop {
                let next = self.pending.borrow_mut().pop_front();
                let Some((previous, revision, queued)) = next else {
                    break;
                };
                if delivered >= MAX_REENTRANT_DELIVERIES {
                    // The pass has delivered its hard cap of re-entrant events and
                    // the queue is still non-empty — a listener is re-mutating on
                    // every delivery (unbounded recursion). PANIC (debug and
                    // release) rather than drop the remainder: a silent drop is the
                    // A5-04 data loss this remediation removes. The panic unwinds
                    // through `_guard`, which clears the flag and the queue.
                    panic!(
                        "re-entrant model mutation from inside a listener: delivered the \
                         hard cap of {MAX_REENTRANT_DELIVERIES} re-entrant \
                         change-notifications in one pass and the queue is still \
                         non-empty. A listener is re-mutating the model on every \
                         delivery (unbounded recursion) — mutate models only outside \
                         listener callbacks."
                    );
                }
                let panicked = self.deliver_once(&queued, previous, revision);
                first = first.or(panicked);
                delivered += 1;
            }
            // `_guard` drops here → `notifying = false` and the pending queue is
            // cleared (both even on a listener panic).
            first_panic = first;
        }
        // Delivery is complete and the flag restored: re-raise the FIRST
        // contained listener panic, so the mutator's caller sees it exactly as
        // before containment — only every listener was notified first. Later
        // panics of the same pass were reported (`openapp_model::listener_panic`)
        // and dropped: one payload can be resumed. In a cross-model cycle each
        // enclosing notifier re-raises in turn, so it reaches the outermost caller.
        if let Some(payload) = first_panic {
            std::panic::resume_unwind(payload);
        }
    }

    /// Deliver `change` to a length snapshot of the registry, in registration
    /// order, with only short per-entry borrows. Shared by the outer pass and
    /// each drained re-entrant change; assumes the caller holds the
    /// [`NotifyGuard`] (`notifying == true`).
    ///
    /// Each listener runs inside `catch_unwind` (**per-listener panic
    /// containment**, mirroring openapp-async's main-thread drain): a panicking
    /// listener does NOT abandon the listeners registered after it — the
    /// mutation has already landed, so unwinding mid-delivery would leave every
    /// later observer permanently out of sync. Every panic is reported
    /// (`openapp_model::listener_panic`, with its listener index); the FIRST is
    /// returned for [`Self::notify`] to re-raise after the pass.
    fn deliver_once(
        &self,
        change: &C,
        previous: u64,
        revision: u64,
    ) -> Option<Box<dyn std::any::Any + Send>>
    where
        C: crate::reactivity::ModelChange,
    {
        let mut first_panic = None;
        // Deferred compaction of entries tombstoned since the last delivery.
        // Safe here (the flag is set but no listener is running yet) and it
        // keeps the snapshot below free of long-dead entries.
        self.list.borrow_mut().compact();

        // Length snapshot: listeners registered DURING this delivery are
        // appended past `n` and are not visited (they see only later events).
        let n = self.list.borrow().entries.len();
        for i in 0..n {
            // Short borrow: clone cheap handles to the entry's alive flag and
            // listener, then RELEASE the registry before calling. Indices stay
            // valid across the delivery: unsubscribe only tombstones (no shift)
            // and subscribe only appends.
            let (alive, listener, observed) = {
                let list = self.list.borrow();
                let entry = &list.entries[i];
                (
                    Rc::clone(&entry.alive),
                    Rc::clone(&entry.listener),
                    Rc::clone(&entry.observed),
                )
            };
            // The alive check sits immediately before the call: an entry
            // tombstoned earlier in THIS delivery is skipped.
            if alive.get() {
                // The registry borrow is released above, so `catch_unwind`
                // cannot strand it; the listener's own `RefCell` borrow is
                // released on unwind, so it is not poisoned for later passes.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    // A nested mutation has already changed the live data. A
                    // listener may also have rebuilt to that newer state on an
                    // earlier delivery. Only apply a delta across its exact
                    // predecessor revision; otherwise rebuild from current data.
                    let current = self.current_revision();
                    let precise = revision == current && observed.get() == previous;
                    observed.set(current);
                    if precise {
                        (listener.borrow_mut())(change);
                    } else {
                        (listener.borrow_mut())(&C::reset());
                    }
                }));
                if let Err(payload) = result {
                    openapp_trace::event!(
                        "openapp_model::listener_panic",
                        "listener_index" => i,
                    );
                    if first_panic.is_none() {
                        first_panic = Some(payload);
                    }
                }
            }
        }
        first_panic
    }
}

/// Panic-safe RAII guard for the `notifying` flag and the pending queue.
///
/// `set` flips the flag to `true`; `Drop` resets it to `false` **and clears the
/// pending re-entrant-change queue**. Because both run in `Drop`, a **panicking
/// listener** unwinding through the `notify`/drain loop still clears the flag
/// (mirroring signals' scope-stack RAII-pop-on-unwind,
/// `crates/openapp-signals/src/scope.rs:70-78`) — and discards any queued
/// re-entrant change so a later pass never replays a half-delivered burst.
/// Without the flag reset, a panicking listener would leave `notifying == true`
/// and silently mute every later notification.
struct NotifyGuard<'a, C> {
    flag: &'a Cell<bool>,
    pending: &'a RefCell<VecDeque<C>>,
}

impl<'a, C> NotifyGuard<'a, C> {
    /// Set `flag` to `true`, returning a guard that resets it — and empties the
    /// pending queue — on drop.
    fn set(flag: &'a Cell<bool>, pending: &'a RefCell<VecDeque<C>>) -> Self {
        flag.set(true);
        NotifyGuard { flag, pending }
    }
}

impl<C> Drop for NotifyGuard<'_, C> {
    fn drop(&mut self) {
        self.flag.set(false);
        // On a normal exit the drain already emptied the queue; on a
        // panicking-listener unwind this discards any not-yet-delivered
        // re-entrant change so it is never replayed by a later pass.
        self.pending.borrow_mut().clear();
    }
}

/// A model-owned RAII handle to a change-notification subscription.
///
/// Returned by every `subscribe` (`fn subscribe(&self, listener: impl
/// FnMut(&Change) + 'static) -> Subscription`). Owns the registry entry's **alive
/// flag**; **`Drop` tombstones it** (`alive.set(false)`), after which the
/// listener is never invoked again — the very next alive check in an in-flight
/// pass already observes the tombstone.
///
/// # Drop is borrow-free and infallible
///
/// Unsubscribing is a `Cell` write — it takes no `RefCell` borrow and touches
/// no registry structure — so dropping a `Subscription` is legal **anywhere**:
/// from inside a listener mid-pass (the one-shot-listener / teardown-on-`Reset`
/// patterns), after the model itself has been dropped (the flag is jointly
/// owned, so the write is a harmless no-op observed by nobody), or during
/// unwind. The dead entry is physically removed by the registry's next
/// deferred compaction; `Notifier::listener_count` already excludes it the
/// instant the flag flips.
///
/// `Subscription` is **not** a signals primitive (`openapp-signals` exports no
/// such type; the MODEL_VIEW.md:463 reference is to the RAII *semantics*, not a
/// shared type — DD2). An `Rc<Cell<bool>>` has no channel-type parameter, so
/// the handle is non-generic without any erasure machinery.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct Subscription {
    /// The shared tombstone. `true` while this handle lives; `Drop` writes
    /// `false` exactly once.
    alive: Rc<Cell<bool>>,
}

impl Subscription {
    /// Construct a [`Subscription`] owning an entry's alive flag.
    ///
    /// Called by [`Notifier::subscribe`] after the registry pushes the entry.
    /// Crate-private — user code obtains a `Subscription` only by calling a
    /// model's `subscribe`.
    pub(crate) fn new(alive: Rc<Cell<bool>>) -> Self {
        Subscription { alive }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // Tombstone the entry: borrow-free, infallible, effective immediately
        // (the next alive check — even later in an in-flight pass — skips the
        // listener). Physical removal is deferred to the registry's next
        // compaction.
        self.alive.set(false);
    }
}

#[cfg(test)]
// KEEP+EXCLUDE (mtcf/close, coverage): this in-source test module is
// SCAFFOLDING, not production. `#[coverage(off)]` (cfg-gated to nightly
// coverage runs only, so 1.96 still builds) keeps its test-only branches
// (never-fire subscriber closures, `_ => panic!()`/`if let Variant` capture
// arms) out of the PRODUCTION branch/region count. The production code these
// tests EXERCISE is instrumented elsewhere and still counted.
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use crate::list::ListChange;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[test]
    fn panicking_listener_does_not_leave_the_notifying_flag_stuck() {
        // DD5 panic-safety: the `NotifyGuard` resets `notifying` on drop even
        // when a listener panics — otherwise the flag would stay `true` and
        // silently mute every later notification. Band-aid-immune observable:
        // a SECOND notify after a panicking one still delivers (a real
        // post-panic fire-count), not a bool.
        let notifier: Notifier<ListChange> = Notifier::new();

        let boom = notifier.subscribe(|_| panic!("listener boom"));

        // First pass: the listener panics. `catch_unwind` swallows it so the
        // test continues; the guard must have reset the flag on the unwind.
        let result = catch_unwind(AssertUnwindSafe(|| {
            notifier.notify(&ListChange::Inserted { start: 0, len: 1 });
        }));
        assert!(
            result.is_err(),
            "the panicking listener must propagate a panic"
        );

        // Unsubscribe the panicking listener so the second pass exercises only
        // the flag-reset, not the panic again.
        drop(boom);

        // If the flag were left stuck `true`, this second notify would see
        // `notifying == true` and (in debug) panic with "re-entrant" — even
        // though we are NOT re-entrant. A clean delivery proves the reset.
        let fired = std::rc::Rc::new(std::cell::Cell::new(false));
        let fired_in = fired.clone();
        let _ok = notifier.subscribe(move |_| fired_in.set(true));
        notifier.notify(&ListChange::Reset);
        assert!(
            fired.get(),
            "after a panicking pass, the flag must be reset so later notifications still deliver"
        );
    }

    #[test]
    fn listeners_fire_in_registration_order() {
        // DD5 ordering note: live listeners fire in registration (Vec) order.
        let notifier: Notifier<ListChange> = Notifier::new();
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::<u8>::new()));

        // Bind every Subscription into a vec held to end-of-scope so all three
        // stay registered for the whole `notify` pass, then drop normally (each
        // tombstones on drop) — no leaked allocations under Miri. A live
        // `Subscription` holds only the shared alive flag, so retaining them
        // does not keep anything spuriously alive; it just defers the
        // tombstone past `notify`.
        let _subs: Vec<Subscription> = [1u8, 2, 3]
            .into_iter()
            .map(|tag| {
                let log_in = log.clone();
                notifier.subscribe(move |_| log_in.borrow_mut().push(tag))
            })
            .collect();

        notifier.notify(&ListChange::Reset);
        assert_eq!(*log.borrow(), vec![1, 2, 3], "registration order");
    }

    /// Tombstone immediacy — a `Subscription` dropped from inside a listener
    /// silences its entry **within the same pass**: the alive check sits
    /// immediately before each call, so a later-registered listener whose
    /// handle was dropped by an earlier listener never fires at all.
    ///
    /// This exact shape PANICKED under the previous design (`Subscription::
    /// drop` took a registry `borrow_mut` while `notify` held the borrow
    /// across the whole pass). Band-aid-immune observable: the victim's real
    /// fire-count (0), plus the dropper's own fire-count (2 — it stays live).
    #[test]
    fn subscription_dropped_mid_pass_by_an_earlier_listener_never_fires() {
        let notifier: Notifier<ListChange> = Notifier::new();

        // Slot the victim's Subscription where the first listener can drop it.
        let victim_slot: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));
        let victim_fires = Rc::new(Cell::new(0usize));
        let dropper_fires = Rc::new(Cell::new(0usize));

        // Listener 1 (registered first → runs first): drops the victim's
        // Subscription from INSIDE the pass.
        let slot_in = Rc::clone(&victim_slot);
        let dropper_fires_in = Rc::clone(&dropper_fires);
        let _dropper = notifier.subscribe(move |_| {
            dropper_fires_in.set(dropper_fires_in.get() + 1);
            // Borrow-free tombstone: must not panic mid-pass.
            *slot_in.borrow_mut() = None;
        });

        // Listener 2 (the victim): must never fire — its tombstone is written
        // before the pass reaches it.
        let victim_fires_in = Rc::clone(&victim_fires);
        let victim_sub = notifier.subscribe(move |_| {
            victim_fires_in.set(victim_fires_in.get() + 1);
        });
        *victim_slot.borrow_mut() = Some(victim_sub);
        assert_eq!(notifier.listener_count(), 2);

        notifier.notify(&ListChange::Reset);
        assert_eq!(
            victim_fires.get(),
            0,
            "a listener tombstoned earlier in the SAME pass is skipped"
        );
        assert_eq!(notifier.listener_count(), 1, "the count drops immediately");

        // A second pass: still only the dropper fires.
        notifier.notify(&ListChange::Reset);
        assert_eq!(victim_fires.get(), 0);
        assert_eq!(dropper_fires.get(), 2);
    }

    /// One-shot listener — a listener that drops its OWN `Subscription` from
    /// inside its callback fires exactly once and is silent thereafter. The
    /// in-flight call completes normally (the tombstone gates *future* alive
    /// checks; it does not abort the running callback).
    #[test]
    fn listener_dropping_its_own_subscription_is_a_one_shot() {
        let notifier: Notifier<ListChange> = Notifier::new();

        let self_slot: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));
        let fires = Rc::new(Cell::new(0usize));

        let slot_in = Rc::clone(&self_slot);
        let fires_in = Rc::clone(&fires);
        let sub = notifier.subscribe(move |_| {
            fires_in.set(fires_in.get() + 1);
            // Drop my own handle: borrow-free, must not panic.
            *slot_in.borrow_mut() = None;
        });
        *self_slot.borrow_mut() = Some(sub);

        notifier.notify(&ListChange::Reset);
        assert_eq!(fires.get(), 1, "the one-shot fires once");
        assert_eq!(
            notifier.listener_count(),
            0,
            "and is unsubscribed immediately"
        );

        notifier.notify(&ListChange::Reset);
        notifier.notify(&ListChange::Reset);
        assert_eq!(fires.get(), 1, "no further fires after the self-drop");
    }

    /// Mid-pass subscribe — a listener registered from inside a listener does
    /// NOT receive the in-flight event (length snapshot), and DOES receive the
    /// next one (it was appended to the same registry). Pins the documented
    /// "sees only later events" semantics.
    #[test]
    fn listener_subscribed_mid_pass_sees_only_later_events() {
        let notifier: Rc<Notifier<ListChange>> = Rc::new(Notifier::new());

        let newcomer_fires = Rc::new(Cell::new(0usize));
        // Hold the mid-pass Subscription so it outlives the pass.
        let newcomer_sub: Rc<RefCell<Option<Subscription>>> = Rc::new(RefCell::new(None));

        // `Weak`, not `Rc`: the closure is stored in the notifier's own
        // registry, so a strong capture would be an Rc cycle (registry →
        // closure → notifier) and a Miri-visible leak.
        let notifier_weak = Rc::downgrade(&notifier);
        let newcomer_fires_in = Rc::clone(&newcomer_fires);
        let newcomer_sub_in = Rc::clone(&newcomer_sub);
        let _subscriber = notifier.subscribe(move |_| {
            // Subscribe a new listener from INSIDE the pass — must not panic,
            // and the newcomer must not see the in-flight event. Guard against
            // re-subscribing on the second pass.
            if newcomer_sub_in.borrow().is_none() {
                let notifier_in = notifier_weak
                    .upgrade()
                    .expect("the notifier is alive for the whole test");
                let fires = Rc::clone(&newcomer_fires_in);
                let sub = notifier_in.subscribe(move |_| fires.set(fires.get() + 1));
                *newcomer_sub_in.borrow_mut() = Some(sub);
            }
        });

        notifier.notify(&ListChange::Reset);
        assert_eq!(
            newcomer_fires.get(),
            0,
            "a mid-pass subscriber does NOT receive the in-flight event"
        );
        assert_eq!(notifier.listener_count(), 2);

        notifier.notify(&ListChange::Reset);
        assert_eq!(
            newcomer_fires.get(),
            1,
            "the mid-pass subscriber receives the NEXT event"
        );
    }

    /// Deferred compaction — tombstoned entries linger physically until the
    /// next `subscribe`/`notify`, but `listener_count` (live cardinality)
    /// excludes them the instant the `Subscription` drops. Observables: the
    /// real physical `entries.len()` (in-module access) before/after each
    /// compaction trigger, against the live count.
    #[test]
    fn compaction_physically_removes_tombstoned_entries_lazily() {
        let notifier: Notifier<ListChange> = Notifier::new();

        let s1 = notifier.subscribe(|_| {});
        let s2 = notifier.subscribe(|_| {});
        let _s3 = notifier.subscribe(|_| {});
        assert_eq!(notifier.list.borrow().entries.len(), 3);
        assert_eq!(notifier.listener_count(), 3);

        // Tombstone two: live count drops immediately; entries linger.
        drop(s1);
        drop(s2);
        assert_eq!(
            notifier.listener_count(),
            1,
            "live count excludes tombstones"
        );
        assert_eq!(
            notifier.list.borrow().entries.len(),
            3,
            "physical entries linger until the next compaction"
        );

        // A notify pass compacts at its start.
        notifier.notify(&ListChange::Reset);
        assert_eq!(
            notifier.list.borrow().entries.len(),
            1,
            "notify's start-of-pass compaction drops the dead entries"
        );

        // A subscribe also compacts (when no pass is in flight).
        let s4 = notifier.subscribe(|_| {});
        drop(s4);
        assert_eq!(notifier.list.borrow().entries.len(), 2);
        let _s5 = notifier.subscribe(|_| {});
        assert_eq!(
            notifier.list.borrow().entries.len(),
            2,
            "subscribe compacts the dead entry before pushing the new one"
        );
        assert_eq!(notifier.listener_count(), 2);
    }

    /// Dropping a `Subscription` AFTER the model (registry) is gone is a clean
    /// no-op: the handle owns only the jointly-owned alive flag, so the
    /// tombstone write has nothing left to observe it — no panic, no dangling
    /// access. (The previous design's `Weak`-upgrade no-op, preserved.)
    #[test]
    fn subscription_outliving_the_model_drops_cleanly() {
        let notifier: Notifier<ListChange> = Notifier::new();
        let sub = notifier.subscribe(|_| {});
        drop(notifier);
        drop(sub); // must not panic
    }
}
