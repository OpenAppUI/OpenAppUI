//! [`Event<T>`] — the reactive **one-shot event** primitive.
//!
//! One line runs through the reactive
//! surface: **state is [`Signal<T>`](crate::Signal); a transient occurrence is
//! `Event<T>`.** A `Signal` retains a value you can read back; an `Event`
//! carries a payload to whoever is listening *at the moment it fires* and keeps
//! nothing afterwards. The two together replace the `on_*(closure)` builder
//! zoo: bound state flows through a `Signal`, and the one legitimate
//! callback shape that remains — "something happened, here is the datum" (a
//! command dispatched, a row activated, a request to open a palette) — is an
//! `Event<T>` a view `subscribe`s to.
//!
//! # What it is, in one paragraph
//!
//! An `Event<T>` is an owning handle (V2 token model, exactly like
//! [`Signal<T>`](crate::Signal)) over a graph-resident node. [`Event::fire`]
//! hands a `T` to every subscriber that is live at fire time; delivery happens
//! **in the same frame step signals flush in** — the payload is queued and the
//! subscribers run in the flush's effect phase, never synchronously inside
//! `fire`. There is deliberately **no `get`**: an event has no retained value
//! to read. [`Event::subscribe`] registers a listener *from the current
//! [`SignalScope`](crate::SignalScope)* — dropping that scope (or the returned
//! [`EventSubscription`]) unsubscribes it, so there is no leak and no dangling
//! callback, precisely as an [`effect`](crate::effect) behaves.
//!
//! # The eight contracts (and where each is pinned)
//!
//! 1. **Same-frame, never-synchronous delivery.** `fire` queues + wakes; the
//!    handlers run on the next signal flush (the runtime's per-frame reactive
//!    pass), in its effect phase. Pinned: `event::delivery`.
//! 2. **Broadcast in registration order**, and per subscriber the payloads
//!    arrive in fire (FIFO) order. Pinned: `event::delivery`, `event::order`.
//! 3. **Drop-scope-unsubscribes / drop-handle-unsubscribes**, idempotently —
//!    a [`EventSubscription`] IS an effect-owned listener. Liveness is checked before
//!    each callback, including within an already queued batch. The callback runs
//!    in its registration scope, so nested listeners/effects share that owner.
//!    Pinned: `event::lifetime`.
//! 4. **Re-entrant fire is queued, never recursive.** A `fire` from inside a
//!    handler never re-enters a handler synchronously: each subscriber receives
//!    every payload fired while it was live **exactly once, in fire order**,
//!    when its turn in the effect phase comes, unless cancelled or discarded
//!    by the fault policy below. (Cross-subscriber *simultaneity*
//!    is deliberately not promised — a re-fire may reach a not-yet-run
//!    subscriber this round and the firer itself next round; the per-subscriber
//!    exactly-once-in-fire-order projection is the contract.) An unconditional
//!    self-fire trips the flush's iteration cap and is quarantined + reported
//!    exactly as a runaway effect is. An explicit nested `flush()` may service
//!    other events, but defers the currently delivering event until its current
//!    batch has finished. Pinned: `event::reentrancy`.
//! 5. **Graph participation + identity.** The event owns a backing
//!    [`Signal`](crate::Signal) cell, so it has a [`SignalId`](crate::SignalId)
//!    ([`Event::id`]), it is dirty-tracked, and its `fire` shows up in the
//!    DevTools Signal Graph as a `signal::set` node. Pinned: `event::identity`.
//! 6. **Scope / window isolation identical to `Signal`.** Two events are
//!    independent; a window's teardown does not disturb another window's event.
//!    Pinned: `event::isolation`.
//! 7. **Panic containment, reported like an effect panic.** A subscriber IS an
//!    effect, so a panicking handler follows the crate's established effect
//!    panic policy verbatim: the panic propagates to the flush
//!    caller AFTER healthy listeners finish; the runtime stays usable on the
//!    next flush. Undelivered payloads for the failed LISTENER are
//!    discarded; healthy listeners receive their queued payloads. Additional
//!    panics are reported, and the first payload is re-raised. Failed listeners
//!    are not retried until the next independent delivery.
//!    Quarantining a cyclic dispatcher likewise discards its backlog; exhausting
//!    the whole flush's round budget discards all Event backlogs. Event fires
//!    attempted during panic unwinding or payload abort cleanup are discarded
//!    as well, so destructors cannot refill an abandoned queue.
//!    Pinned: `event::panic`, `event_adversarial::recovery_contract`.
//! 8. **No leak.** Dropping the last event handle and all subscribers reclaims
//!    the backing cell and every subscriber effect; counts return to baseline.
//!    Pinned: `event::leak_soak`.
//!
//! # Signal-backed dispatch and scheduler coordination
//!
//! The backing node is a real `Signal<()>` and delivery rides a real
//! [`effect`](crate::effect). That is not an accident of convenience: it means
//! `Event` inherits — for free and without a second implementation to keep in
//! step — the wake path (`has_pending`), the flush ordering guarantees, the
//! window wake-attribution, the DevTools trace node, the graveyard reclaim, and
//! the effect panic policy. `fire` = "push the payload to each live listener's
//! inbox, then write the backing signal".
//!
//! ## One ordered dispatcher, not N racing effects
//!
//! Delivery is driven by **one** effect per event — the *dispatcher* — that
//! reads the backing signal (so every `fire` re-runs it) and walks the
//! subscriber list **in registration order**, draining each subscriber's inbox
//! and calling its handler. The registration-order `subs` list therefore *is*
//! the broadcast order (contract 2), by construction.
//!
//! Making *each subscriber its own effect* that drains its own
//! inbox would inherit the machinery too, but it would delegate broadcast order to
//! the runtime's **effect-slot** flush order — which is not registration order
//! once a non-last subscriber is dropped and a fresh one re-uses its freed slot.
//! Routing delivery through the ordered list
//! instead of N independent effect slots is what makes the order the documented
//! one. Each subscriber still *owns* a scope-homed effect — an inert lifecycle
//! anchor that reads no signal and takes no part in ordering — so a dropped
//! scope or a dropped [`EventSubscription`] unsubscribes it exactly as before.
//! A weak queue bridge lets the scheduler defer an in-flight dispatcher and
//! discard its payloads when graph work is abandoned; it adds no owning cycle.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::marker::PhantomData;
use std::rc::{Rc, Weak};

use crate::effect::{guarded_effect, owned_root_effect, EffectHandle};
use crate::runtime::with_runtime;
use crate::scope::{current_or_default_scope_key, with_scope};
use crate::signal::{Signal, SignalId};

/// Scheduler bridge, held weakly by the dispatcher computation. User payloads
/// must only be discarded after releasing the graph borrow.
pub(crate) trait EventQueue {
    /// A nested flush must leave this event to its enclosing delivery.
    fn is_dispatching(&self) -> bool;
    /// Cancel undelivered payloads after a fault, outside graph borrows.
    fn discard_pending(&self);
}

thread_local! {
    // Abort cleanup must not manufacture another queued event from a payload
    // destructor, including a different event whose queue was already cleared.
    /// Suppress destructor-produced events only while abort cleanup runs.
    static DISCARDING_PAYLOADS: Cell<bool> = const { Cell::new(false) };
}

/// Whether abort cleanup is running (read by the generic `Event<T>::fire`, so
/// the thread-local is named here, outside it).
#[cfg_attr(debug_assertions, inline(never))]
fn discarding_payloads() -> bool {
    DISCARDING_PAYLOADS.with(Cell::get)
}

struct DiscardingPayloads(bool);
impl DiscardingPayloads {
    /// Nest the abort-cleanup barrier, restoring the prior state on drop.
    #[cfg_attr(debug_assertions, inline(never))]
    fn enter() -> Self {
        Self(DISCARDING_PAYLOADS.with(|flag| flag.replace(true)))
    }
}
impl Drop for DiscardingPayloads {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // `try_with`, not bare `with()` (G79): a `Drop` that reaches a
        // thread-local must never abort if it runs after the TLS destructor —
        // and restoring a barrier flag whose thread-local is already gone is
        // correctly a no-op (nothing will read it). This guard is stack-scoped
        // today (a local in `discard_pending`), so the `Err` arm is unreachable
        // in practice, but the `try_with` keeps the destructor abort-safe
        // unconditionally.
        let _ = DISCARDING_PAYLOADS.try_with(|flag| flag.set(self.0));
    }
}

/// Monotonic per-event subscriber id — used only to remove the right row from
/// [`EventInner::subs`] when a subscription drops. Never reused (a `u64`
/// counter), so a stale guard can never evict a later subscriber that happened
/// to reuse a slot.
type SubId = u64;

/// One subscriber's graph-resident record: its identity, its private inbox (the
/// payloads `fire` has queued for it but the dispatcher has not yet drained),
/// its handler, and a liveness flag. Payloads are `Rc<T>` so a single `fire`
/// distributes one allocation to N inboxes without a `T: Clone` bound, and a
/// subscriber sees `&T` by deref.
///
/// A `SubEntry` is held **strongly** only by its own subscriber's lifecycle
/// effect (through the [`SubGuard`] that effect captures). [`EventInner::subs`]
/// keeps only a [`Weak`] to it. That asymmetry is deliberate: a handler that
/// captures a clone of its own [`Event`] (a self-capturing subscriber) would,
/// if `EventInner` strong-owned the handler, close a reference cycle
/// `EventInner -> handler -> Event -> EventInner`; the `Weak` in `subs` breaks
/// it, so such a subscriber reclaims cleanly once its scope drops.
struct SubEntry<T: 'static> {
    /// Monotonic id, so a dropping [`SubGuard`] evicts exactly its own row.
    id: SubId,
    /// Registration owner, captured without keeping a disposed scope alive.
    scope: crate::graph::ScopeKey,
    /// Payloads queued for this subscriber, in fire (FIFO) order.
    inbox: RefCell<VecDeque<Rc<T>>>,
    /// The listener. Invoked by the single dispatcher in registration order.
    handler: Box<dyn Fn(&T)>,
    /// Cleared the instant the subscriber unsubscribes. A dispatch already in
    /// flight has upgraded this entry's `Weak` to a strong `Rc` (pinning it for
    /// the whole delivery loop, so a sibling dropped from inside another
    /// handler is never freed mid-iteration) — it consults `alive` to SKIP a
    /// subscriber that unsubscribed after the snapshot.
    alive: Cell<bool>,
}

/// The shared, reference-counted heart of an [`Event<T>`].
///
/// Held by every `Event<T>` handle **and** by every live subscriber (through
/// the [`SubGuard`] its lifecycle effect captures). The backing `Signal<()>`
/// therefore rides the union of those lifetimes: it is reclaimed (graveyard,
/// next flush) only once the last event handle AND the last subscriber are gone
/// — which is what makes a subscriber that outlives its event handle still safe
/// to run, and what makes the leak soak return to baseline once BOTH sides are
/// dropped.
struct EventInner<T: 'static> {
    /// Identity + graph participation + the wake channel. A source signal;
    /// writes are never memoized, so every `fire` re-notifies even though
    /// `() == ()`.
    backing: Signal<()>,
    /// The live subscribers, in registration order — **the broadcast order**.
    /// A `Weak` per row (the strong `SubEntry` lives in the subscriber's
    /// lifecycle effect); the dispatcher walks this list in order, so delivery
    /// order is this list's order, not the runtime's effect-slot order.
    subs: RefCell<Vec<Weak<SubEntry<T>>>>,
    /// Next subscriber id to hand out.
    next_id: Cell<SubId>,
    /// Blocks nested scheduler entry while a batch is on the stack.
    dispatching: Cell<bool>,
    /// Makes recursive abort cleanup idempotent.
    discarding: Cell<bool>,
    /// Invalidates a detached batch when a nested flush abandons its work.
    generation: Cell<u64>,
    /// The single ordered-delivery effect (see the module docs). It reads
    /// `backing` so every `fire` re-runs it, and it walks `subs` in order. Owned
    /// here — homed in the root scope so a dropped *creation* scope does not
    /// sweep it (an event may outlive the scope it was made in, exactly as its
    /// backing `Signal` does), and disposed when this `EventInner` drops, i.e.
    /// when the last handle + subscriber are gone. The dispatcher's closure
    /// holds only a `Weak<EventInner>`, so it forms no ownership cycle with this
    /// field.
    _dispatcher: EffectHandle,
}

impl<T: 'static> EventInner<T> {
    /// Register a fresh subscriber row and hand back its (strong) entry. The id
    /// is monotonic (never reused), so the row's [`SubGuard`] evicts exactly it.
    fn alloc_sub(self: &Rc<Self>, handler: Box<dyn Fn(&T)>) -> Rc<SubEntry<T>> {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let entry = Rc::new(SubEntry {
            id,
            scope: current_or_default_scope_key(),
            inbox: RefCell::new(VecDeque::new()),
            handler,
            alive: Cell::new(true),
        });
        self.subs.borrow_mut().push(Rc::downgrade(&entry));
        entry
    }

    /// Drop the subscriber row with `id` (its lifecycle effect's closure was
    /// dropped). Idempotent — a `retain` over a never-reused id is a clean
    /// no-op if the row is already gone; it also prunes any now-dead `Weak`.
    fn remove_sub(&self, id: SubId) {
        self.subs.borrow_mut().retain(|w| match w.upgrade() {
            Some(entry) => entry.id != id,
            None => false,
        });
    }

    /// Deliver every queued payload to every live subscriber, walking `subs` in
    /// **registration order** (contract 2). This ordered walk — not the
    /// runtime's effect-slot order over N independent effects — is what makes
    /// delivery follow registration order even after subscriber churn frees and
    /// re-uses effect slots.
    fn dispatch(&self) {
        let was_dispatching = self.dispatching.replace(true);
        debug_assert!(!was_dispatching);
        struct DispatchGuard<'a, T: 'static>(&'a EventInner<T>);
        impl<T> Drop for DispatchGuard<'_, T> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    // Keep the original callback panic as the host's diagnostic.
                    // Discard runs outside graph/inbox borrows, including when a
                    // payload destructor calls back into the runtime.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        self.0.discard_pending();
                    }));
                }
                self.0.dispatching.set(false);
            }
        }
        let _delivery = DispatchGuard(self);
        let generation = self.generation.get();
        // Covers dispatch/payload failures outside an individually contained
        // listener body. Caught listener failures file their origin explicitly.
        let _origin = crate::graph::EventDispatchPanicGuard::new(self.backing.id().as_u64());
        // Snapshot the ordered live entries under the shortest borrow, then
        // RELEASE `subs` before running any handler: a handler may subscribe
        // (append to `subs`) or drop a sibling (mutate `subs`), and it must not
        // find `subs` already borrowed. Upgrading each `Weak` to a strong `Rc`
        // pins the entry for the whole loop, so a sibling dropped from inside a
        // handler is not freed mid-iteration — its `alive` flag (cleared by the
        // drop) makes us skip it.
        let entries: Vec<Rc<SubEntry<T>>> = {
            let subs = self.subs.borrow();
            subs.iter().filter_map(Weak::upgrade).collect()
        };
        for entry in entries {
            if !entry.alive.get() {
                // Unsubscribed after the snapshot (a sibling handler dropped
                // it): it must not deliver.
                continue;
            }
            // Drain a SNAPSHOT of this subscriber's inbox: a re-entrant `fire`
            // from inside `handler` lands in the freshly-emptied inbox and is
            // delivered on a LATER round (queued, never recursive), governed by
            // the flush's iteration cap like any other effect cascade.
            let batch: VecDeque<Rc<T>> = std::mem::take(&mut *entry.inbox.borrow_mut());
            let key = crate::graph::CallbackKey::Listener(self.backing.id().as_u64(), entry.id);
            let mut batch = batch;
            while let Some(payload) = batch.pop_front() {
                if !entry.alive.get() || generation != self.generation.get() {
                    break;
                }
                if crate::graph::callback_failed(key) {
                    // Release failed-listener data outside inbox/graph borrows;
                    // a payload destructor must not refill an abandoned inbox.
                    let _discarding = DiscardingPayloads::enter();
                    drop(payload);
                    drop(batch);
                    break;
                }
                let parent_depth = openapp_trace::__parent_depth();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    with_scope(entry.scope, || (entry.handler)(&payload));
                }));
                if let Err(panic) = result {
                    openapp_trace::__truncate_parent_stack(parent_depth);
                    with_runtime(|rt| {
                        crate::graph::note_listener_panic(&rt.graph, self.backing.id().as_u64())
                    });
                    crate::graph::record_callback_panic(key, panic);
                    let _discarding = DiscardingPayloads::enter();
                    drop(payload);
                    drop(batch);
                    let queued = std::mem::take(&mut *entry.inbox.borrow_mut());
                    drop(queued);
                    break;
                }
            }
        }
    }
}

impl<T> EventQueue for EventInner<T> {
    fn is_dispatching(&self) -> bool {
        self.dispatching.get()
    }

    fn discard_pending(&self) {
        if self.discarding.replace(true) {
            return;
        }
        struct Reset<'a>(&'a Cell<bool>);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        let _reset = Reset(&self.discarding);
        let _discarding_payloads = DiscardingPayloads::enter();
        self.generation.set(self.generation.get().wrapping_add(1));
        let entries: Vec<_> = self
            .subs
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        let batches: Vec<_> = entries
            .iter()
            .map(|entry| std::mem::take(&mut *entry.inbox.borrow_mut()))
            .collect();
        // No graph, subscriber-list, or inbox borrow may cross a payload Drop.
        drop(batches);
    }
}

/// Reactive **one-shot event** — an owning handle (V2 token model).
///
/// `Event<T>` is `!Send` / `!Sync` (it owns `Rc`s and carries a
/// `PhantomData<*const T>`), pinning it to the main thread exactly as
/// [`Signal<T>`](crate::Signal) is. Clone co-owns the same event; the backing
/// node dies when the last handle *and* the last subscriber are gone.
///
/// # Example
///
/// This example is marked `no_run`: the reactive runtime belongs to the first
/// thread that touches it, and rustdoc runs each doctest on a worker thread of
/// one shared binary, so the example is compiled here but not run.
///
/// ```no_run
/// use std::cell::Cell;
/// use std::rc::Rc;
/// use openapp_signals::{Event, SignalScope};
///
/// let scope = SignalScope::new();
/// scope.run(|| {
///     let clicked = Event::<i32>::new();
///     let seen = Rc::new(Cell::new(0));
///
///     let sub = {
///         let seen = Rc::clone(&seen);
///         clicked.subscribe(move |n: &i32| seen.set(seen.get() + n))
///     };
///
///     // `fire` does NOT deliver synchronously — nothing has run yet.
///     clicked.fire(2);
///     clicked.fire(3);
///     assert_eq!(seen.get(), 0);
///
///     // The app's next frame delivers both occurrences, in fire order:
///     // `seen` then reads 5.
///
///     drop(sub); // unsubscribes; a later fire reaches no one.
/// });
/// ```
pub struct Event<T: 'static> {
    inner: Rc<EventInner<T>>,
    _marker: PhantomData<*const T>,
}

impl<T: 'static> Clone for Event<T> {
    fn clone(&self) -> Self {
        Event {
            inner: Rc::clone(&self.inner),
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> Event<T> {
    /// Create a fresh event. No initial value — an event has no retained
    /// state (that is the whole distinction from [`Signal::new`]).
    ///
    /// The `T: Send` bound is the same cycle-proof payload rule
    /// [`Signal::new`](crate::Signal::new) carries: every handle in this crate
    /// is `!Send`, so a `Send` payload provably cannot own one, and
    /// `Event<Event<..>>` (a payload-carried reference cycle) is rejected at
    /// compile time. Payloads are DATA.
    ///
    /// ```compile_fail
    /// use openapp_signals::Event;
    /// // Event<T> is !Send, so an event payload cannot carry an event handle:
    /// let inner = Event::<i32>::new();
    /// let outer = Event::<Event<i32>>::new(); // T: Send unsatisfied -> no compile
    /// let _ = (inner, outer);
    /// ```
    #[track_caller]
    pub fn new() -> Self
    where
        T: Send,
    {
        // Build the inner cyclically: the dispatcher effect must capture a
        // `Weak` back to the very `EventInner` that stores its handle. The
        // dispatcher is created *inside* the constructor and homed in the root
        // scope so a dropped creation scope never sweeps it; storing its handle
        // here disposes it when the last event handle + subscriber drop.
        // A `Signal<()>`: the value is meaningless, its *identity* and its
        // *write* are the point. Resolves the current scope for provenance
        // exactly as any signal does. Minted HERE, in this `#[track_caller]`
        // body and not inside the closure below, so the leak sentinel files
        // the cell under the caller's `Event::new` line (a closure does not
        // forward the caller) rather than every event under one `event.rs`
        // line (D-09).
        let backing = Signal::new(());
        let inner = Rc::new_cyclic(move |weak: &Weak<EventInner<T>>| {
            let dispatcher = {
                let weak = weak.clone();
                let backing = backing.clone();
                // Owned by this event (its handle is stored below and disposed
                // with the event), so not a leak-sentinel mint (D-09).
                owned_root_effect(move || {
                    // Re-read the backing signal EVERY run so the effect
                    // re-subscribes to it (an effect's dep set is rebuilt per
                    // run). This is the edge that makes `fire`'s `backing.set`
                    // re-run us. Do it FIRST and unconditionally: on the very
                    // first run — during `Rc::new_cyclic`, before the `Rc` is
                    // live — `weak.upgrade()` is `None`, and we must still
                    // subscribe here or `fire` could never wake the dispatcher.
                    backing.get();
                    if let Some(inner) = weak.upgrade() {
                        inner.dispatch();
                    }
                })
            };
            with_runtime(|rt| {
                let graph = rt.graph();
                let queue: Weak<dyn EventQueue> = weak.clone();
                graph.borrow_mut().computations[dispatcher.key.expect("live dispatcher")]
                    .event_queue = Some(queue);
            });
            EventInner {
                backing,
                subs: RefCell::new(Vec::new()),
                next_id: Cell::new(0),
                dispatching: Cell::new(false),
                discarding: Cell::new(false),
                generation: Cell::new(0),
                _dispatcher: dispatcher,
            }
        });
        Event {
            inner,
            _marker: PhantomData,
        }
    }

    /// Deliver `value` to every subscriber that is live **right now**, on the
    /// next flush.
    ///
    /// `fire` queues the payload into each current subscriber's inbox and
    /// writes the backing signal (which dirties the dispatcher effect and arms
    /// the host wake). It never calls a handler synchronously: the handlers run
    /// in the effect phase of the next signal flush (the runtime's per-frame
    /// reactive pass), in registration order, and per subscriber the payloads arrive in fire order.
    ///
    /// A subscriber added *after* this `fire` does not receive this payload; a
    /// subscriber dropped before the delivering flush does not either. Firing
    /// with no subscribers is a no-op (no wake is armed).
    #[track_caller]
    pub fn fire(&self, value: T) {
        // A discarded payload's destructor must not refill an aborted queue.
        if std::thread::panicking() || discarding_payloads() {
            return;
        }
        // Snapshot the live subscriber entries under the shortest possible
        // borrow, then release it BEFORE touching any inbox or writing the
        // signal — so a re-entrant `fire` (from inside a handler, which runs
        // during the flush this write schedules) never contends `subs`.
        // Upgrading pins each entry for the push; every `Weak` in `subs` is live
        // (removal prunes the row), so this reaches exactly the current
        // subscribers.
        let entries: Vec<Rc<SubEntry<T>>> = {
            let subs = self.inner.subs.borrow();
            subs.iter().filter_map(Weak::upgrade).collect()
        };
        if entries.is_empty() {
            // No live listener: nothing to deliver, and arming the wake here
            // would only schedule a frame that drains a subscriberless signal.
            return;
        }
        let shared = Rc::new(value);
        for entry in &entries {
            entry.inbox.borrow_mut().push_back(Rc::clone(&shared));
        }
        // Wake + dirty the dispatcher effect. A source write is never memoized,
        // so this always notifies even though the payload is `()`.
        self.inner.backing.set(());
    }

    /// **Listen for the life of the current scope** — the common case in one
    /// call: the listener is owned by the [`SignalScope`](crate::SignalScope)
    /// it is made in (a widget build's, a window's) and ends when that scope
    /// drops, with nothing to keep. For a listener that must stop earlier,
    /// [`Self::subscribe`] returns a guard.
    ///
    /// The handler runs once per fired payload, in fire order, during the
    /// effect phase of the flush that delivers it. This is the one sanctioned
    /// callback shape in the framework (OWNER RULING #1): "something happened,
    /// here is the datum". Bound *state* still flows through a
    /// [`Signal`](crate::Signal), never a handler.
    ///
    /// # What the handler registers
    ///
    /// The handler runs with this listener's scope as the current scope: the
    /// scope `listen` was called in, not the one the event was fired from. An
    /// [`effect`](crate::effect) or another `listen` made inside the handler
    /// therefore belongs to that scope. It lives until the scope drops (not
    /// until the handler returns, and not until the next payload), and every
    /// payload makes one more. Make what should exist once beside the
    /// listener, outside the handler; for something each payload replaces,
    /// use [`guarded_effect`](crate::guarded_effect) or [`Self::subscribe`]
    /// in the handler and keep only the newest guard.
    #[track_caller]
    pub fn listen(&self, handler: impl Fn(&T) + 'static) {
        self.subscribe(handler).anchor.into_scope();
    }

    /// Subscribe a listener with a guard — the guarded form of
    /// [`Self::listen`], for a listener that must stop before its scope does.
    ///
    /// Like `listen`, the listener is registered into the active
    /// [`SignalScope`](crate::SignalScope), so **dropping that scope
    /// unsubscribes it**; the returned [`EventSubscription`] additionally lets you
    /// unsubscribe *early* by dropping it. The two compose idempotently —
    /// whichever happens first unsubscribes; the other is a clean no-op.
    /// The handler runs with that registration scope as the current scope,
    /// as [`Self::listen`]'s does ("What the handler registers").
    #[track_caller]
    pub fn subscribe(&self, handler: impl Fn(&T) + 'static) -> EventSubscription {
        let entry = self.inner.alloc_sub(Box::new(handler));
        // The guard owns this subscriber's strong `SubEntry` (so the handler
        // lives exactly as long as the subscription) and removes the row when
        // the lifecycle effect's closure is dropped — on scope sweep OR handle
        // drop. Holding `inner` also keeps the backing cell alive for as long
        // as this listener lives, so a subscriber may safely outlive the event
        // handle it was made from.
        let guard = SubGuard {
            inner: Rc::clone(&self.inner),
            entry,
        };
        // A per-subscriber lifecycle anchor: a scope-owned effect whose ONLY
        // job is to own `guard` for its lifetime (so disposal — scope sweep or
        // `EventSubscription` drop — unsubscribes). It is deliberately INERT: it
        // reads no signal, so it never re-runs and takes NO part in delivery
        // ordering. Delivery is the single dispatcher's job, walking `subs` in
        // registration order — so this effect's flush slot cannot perturb the
        // broadcast order (the A6-15 / Z0-ADV break).
        let anchor = guarded_effect(move || {
            // Force the `move` closure to capture `guard`, so disposal drops it
            // -> unsubscribe. No signal is read here.
            let _keep = &guard;
        });
        EventSubscription { anchor }
    }

    /// How many subscribers are live on this event right now.
    pub fn subscriber_count(&self) -> usize {
        self.inner.subs.borrow().len()
    }

    /// The [`SignalId`](crate::SignalId) of this event's backing node — its
    /// stable graph identity, the same value the DevTools Signal Graph joins on
    /// when it renders a `fire`. Mirrors [`Signal::id`](crate::Signal::id).
    pub fn id(&self) -> SignalId {
        self.inner.backing.id()
    }
}

impl<T: Send + 'static> Default for Event<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Owns a subscriber's strong [`SubEntry`] and removes its row from the
/// [`EventInner`] when the owning lifecycle effect's closure is dropped (scope
/// sweep or [`EventSubscription`] drop). Captured by that effect, so its `Drop` is
/// the unsubscribe. Idempotent: the id is never reused, so a second removal is a
/// no-op `retain`.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
struct SubGuard<T: 'static> {
    inner: Rc<EventInner<T>>,
    entry: Rc<SubEntry<T>>,
}

impl<T: 'static> Drop for SubGuard<T> {
    fn drop(&mut self) {
        // Mark dead FIRST so a dispatch already in flight (which upgraded this
        // entry's `Weak` before we ran) skips it, then remove the row so
        // `subscriber_count` is exact and `subs` accrues no tombstone.
        self.entry.alive.set(false);
        self.inner.remove_sub(self.entry.id);
    }
}

/// A live subscription to an [`Event<T>`], returned by
/// [`Event::subscribe`]. Dropping it unsubscribes the listener **early**
/// (before its owning scope drops), mirroring [`EffectHandle`] exactly — the
/// subscriber is an effect, and this is its handle.
///
/// This is the guarded form, for the rare listener that must stop before its
/// scope does; a listener that lives as long as its scope is
/// [`Event::listen`], one call with nothing to keep.
///
/// `#[must_use]`: a `subscribe(..)` whose `EventSubscription` is dropped on the spot
/// unsubscribes on the spot (an instantly-cancelled listener), which is almost
/// never intended. Bind it for the listener's lifetime, or use
/// [`Event::listen`] when the scope is the lifetime.
#[must_use = "dropping the EventSubscription immediately unsubscribes the listener; bind it, or use `Event::listen` for a listener that lives as long as its scope"]
pub struct EventSubscription {
    anchor: EffectHandle,
}
