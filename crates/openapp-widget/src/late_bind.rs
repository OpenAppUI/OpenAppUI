//! `late_bind` — the ONE encoding of the "armed before the registry exists"
//! contract.
//!
//! # The class this closes
//!
//! A build-time call against infrastructure that appears LATER. The canonical
//! member killed a consumer's autosave: `interval()` called before
//! `WidgetApp::new` armed against `None` and never fired, while 796 tests
//! passed over the hole. `animated()` / `spring()` had the same hole
//! (its twin), and `persist_signal()` had a THIRD variant against the app-id
//! registry that SILENTLY DEGRADED to a bridge-less in-memory `Signal`.
//!
//! `timer.rs`, `animation.rs` and `reactive.rs` all need the same queue. This
//! module is the single primitive all three share, so the load-bearing
//! invariants are encoded ONCE and no future adopter can re-derive them wrong.
//!
//! # The contract, stated once
//!
//! * **Queue-then-arm.** A registration made while no registry exists is
//!   QUEUED per-thread (never silently dropped, never a panic), and the first
//!   time the registry appears — the adopter calls [`drain_pending_into`] at
//!   that seam — every queued item is armed against it in order.
//! * **Weak-only ownership.** The queue never holds a strong reference to the
//!   thing being registered. The [`arm_or_queue`] closure captures a `Weak`
//!   and upgrades it at drain time; a handle dropped before the drain leaves a
//!   dead upgrade the drain SKIPS (the registration is cancelled). This is the
//!   load-bearer for "dropped-before-registry never fires", NOT the pending-slot
//!   removal below — that removal is a pure no-leak tidy.
//! * **In-place binding promotion.** Handle and queue share one
//!   [`Binding`] cell; the drain flips it `Pending -> Live` in place so the
//!   handle's own teardown (which runs later, from the handle's `Drop`) sees the
//!   promoted state and unregisters from the right place.
//! * **Idempotent drain.** Once the queue is empty every subsequent drain is a
//!   no-op, so an adopter may (and the timer adopter does) call it from more
//!   than one seam and on every frame.
//!
//! # What an adopter supplies
//!
//! One [`LateBind`] impl per registry, naming the registry type ([`LateBind::Reg`]),
//! the record a live registration produces ([`LateBind::Live`], torn down by
//! [`LateBind::teardown`]), and how to reach its own per-thread queue
//! ([`LateBind::with_queue`]). The adopter owns the `thread_local!` holding the
//! [`PendingQueue`]; this module owns every mutation of it.
//!
//! `Binding` deliberately has NO `Drop` impl: teardown is driven EXPLICITLY by
//! [`teardown_binding`] from a handle's `Drop` (the timer / animation handles do
//! this, which is what gives their pending-slot removal its EAGER, tested
//! semantics). A handle-less adopter (`persist_signal`, whose "handle" is the
//! returned `Signal<T>`) needs no explicit teardown at all: its `Live` record is
//! `()` (nothing to unregister) and cancellation rides entirely on the `Weak`
//! the arm closure holds — a dropped signal's dead upgrade is skipped by the
//! drain, and the stale queue slot is reclaimed by that same `mem::take`.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// One adopter of the late-bind discipline — implemented once per ambient
/// registry (`TimerRegistry`, `AnimationRegistry`, the app-id `Rc<str>`).
pub(crate) trait LateBind: Sized + 'static {
    /// The registry a queued item is armed against once it appears.
    type Reg;
    /// The record a successful arm produces — exactly what [`teardown`] later
    /// undoes. `(registry, id)` for a tick registry; `()` for an adopter with
    /// nothing to unregister.
    ///
    /// [`teardown`]: LateBind::teardown
    type Live: 'static;

    /// Whether a registration that was queued outlives the registry it was
    /// armed against. A window's registries end with the window, but a timer or
    /// an animation made outside every window lives as long as its handle, so
    /// [`rehome`] moves it on. `false` for a registry the app never closes.
    const REHOMES: bool = false;

    /// Whether `live` is registered with `reg`.
    fn is_in(_live: &Self::Live, _reg: &Self::Reg) -> bool {
        false
    }

    /// Run `f` with mutable access to this adopter's per-thread pending queue.
    /// The adopter declares the `thread_local! { … PendingQueue<Self> … }` and
    /// routes here; this module owns all queue MUTATION logic (push in
    /// [`arm_or_queue`], take in [`drain_pending_into`], retain in
    /// [`teardown_binding`]).
    fn with_queue<R>(f: impl FnOnce(&mut PendingQueue<Self>) -> R) -> R {
        Self::try_with_queue(f)
            .expect("late registration queue is unavailable during thread teardown")
    }

    /// Destructors may outlive the queue's thread-local storage. `None` means
    /// the queue is gone and there is no pending registration left to remove.
    fn try_with_queue<R>(f: impl FnOnce(&mut PendingQueue<Self>) -> R) -> Option<R>;

    /// Undo a live registration. Unregister the id from its registry for a tick
    /// registry; a no-op (`Live = ()`) for an adopter that registers nothing to
    /// tear down.
    fn teardown(live: Self::Live);
}

/// Where a handle is registered — the state its `Drop` consults to tear down,
/// and the state [`drain_pending_into`] flips `Pending -> Live` in place. Shared
/// as `Rc<RefCell<Binding<B>>>` between the handle and the queued
/// [`PendingEntry`].
///
/// No `Drop` impl by design — see the module docs. Teardown is explicit
/// ([`teardown_binding`]).
pub(crate) enum Binding<B: LateBind> {
    /// Armed against a live registry — [`teardown_binding`] runs `B::teardown`.
    Live(B::Live),
    /// Armed before any registry existed: queued at `pending_id`. The next
    /// [`drain_pending_into`] promotes it to `Live`; an earlier
    /// [`teardown_binding`] removes the queued slot instead.
    Pending { pending_id: u64 },
    /// Torn down / never bound — teardown is a no-op.
    Done,
}

/// A registration made before its registry existed, awaiting the registry the
/// next [`drain_pending_into`] will supply.
///
/// The `arm` closure is the Weak-only ownership boundary: it captures a `Weak`
/// to the thing being registered and returns `None` if that `Weak` is dead
/// (the handle was dropped before the drain — cancelled). The queue therefore
/// holds no strong reference to any registered item.
/// The boxed, `T`-erased arm closure — see [`PendingEntry`]. Factored to a
/// type alias so the queue's element type stays legible (clippy::type_complexity).
type ArmFn<B> = Box<dyn Fn(&<B as LateBind>::Reg) -> Option<<B as LateBind>::Live>>;

struct PendingEntry<B: LateBind> {
    pending_id: u64,
    arm: ArmFn<B>,
    binding: Rc<RefCell<Binding<B>>>,
}

/// A registration that was queued and is armed now. [`rehome`] arms it again
/// when the registry that took it closes. The binding is `Weak`, so a dropped
/// handle leaves a dead entry that the next drain prunes.
struct AdoptedEntry<B: LateBind> {
    arm: ArmFn<B>,
    binding: Weak<RefCell<Binding<B>>>,
}

/// The per-adopter pending queue. The adopter stores `RefCell<PendingQueue<B>>`
/// in a `thread_local!` and hands it to this module via [`LateBind::with_queue`].
pub(crate) struct PendingQueue<B: LateBind> {
    entries: Vec<PendingEntry<B>>,
    adopted: Vec<AdoptedEntry<B>>,
    next_id: u64,
}

impl<B: LateBind> PendingQueue<B> {
    /// A `const fn` so it initialises a `thread_local!` directly.
    pub(crate) const fn new() -> Self {
        Self {
            entries: Vec::new(),
            adopted: Vec::new(),
            next_id: 0,
        }
    }

    /// Queue `arm` for the next drain and point `binding` at its slot.
    fn push(&mut self, arm: ArmFn<B>, binding: Rc<RefCell<Binding<B>>>) {
        let pending_id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        *binding.borrow_mut() = Binding::Pending { pending_id };
        self.entries.push(PendingEntry {
            pending_id,
            arm,
            binding,
        });
    }

    /// Number of queued (not-yet-drained) registrations — the no-leak witness
    /// the timer / animation / late_bind inline unit tests read.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Arm `arm` against `reg` if a registry exists NOW, else QUEUE it for the next
/// [`drain_pending_into`]. Returns the shared [`Binding`] the handle stores; the
/// handle's `Drop` passes it to [`teardown_binding`].
///
/// `arm` captures the `Weak` to the item being registered and, given the
/// registry, performs the actual registration — returning `Some(live)` on
/// success or `None` if its `Weak` is already dead. At build time the caller
/// still holds the strong handle, so the immediate path's `arm` returns `Some`;
/// the `None` there is defended (-> `Binding::Done`) rather than unwrapped, so a
/// caller that armed against an already-dead handle degrades cleanly instead of
/// panicking.
pub(crate) fn arm_or_queue<B: LateBind>(
    reg: Option<B::Reg>,
    arm: impl Fn(&B::Reg) -> Option<B::Live> + 'static,
) -> Rc<RefCell<Binding<B>>> {
    match reg {
        Some(reg) => {
            let binding = match arm(&reg) {
                Some(live) => Binding::Live(live),
                None => Binding::Done,
            };
            Rc::new(RefCell::new(binding))
        }
        None => {
            let binding = Rc::new(RefCell::new(Binding::Done));
            B::with_queue(|q| q.push(Box::new(arm), Rc::clone(&binding)));
            binding
        }
    }
}

/// Drain every queued pre-registry registration into `reg`, arming it and
/// promoting its [`Binding`] to `Live`. A handle dropped before this runs
/// leaves a dead `Weak`, whose `arm` returns `None` and is SKIPPED (the
/// registration is cancelled). Idempotent once the queue is empty.
///
/// The whole queue is `take`n up front so an `arm` that itself queues a NEW
/// registration (e.g. `persist_signal`'s arm arms a `timeout`, which is a
/// *different* adopter's queue, but the discipline holds for same-queue re-arms
/// too) lands cleanly in the emptied queue rather than being drained in the same
/// pass, and so the queue borrow is not held across the `arm` calls.
pub(crate) fn drain_pending_into<B: LateBind>(reg: &B::Reg) {
    let drained = B::with_queue(|q| std::mem::take(&mut q.entries));
    for entry in drained {
        // Dropped before arming -> dead `Weak` -> `arm` returns `None` -> skip
        // (cancelled). The stale slot is already gone (we took the queue); the
        // `entry` — and with it its `binding` clone — drops at the end of this
        // iteration.
        if let Some(live) = (entry.arm)(reg) {
            *entry.binding.borrow_mut() = Binding::Live(live);
            if B::REHOMES {
                B::with_queue(|q| {
                    q.adopted.retain(|kept| kept.binding.strong_count() > 0);
                    q.adopted.push(AdoptedEntry {
                        arm: entry.arm,
                        binding: Rc::downgrade(&entry.binding),
                    });
                });
            }
        }
    }
}

/// Arm `arm` as a registration made outside every registry, whatever registry
/// the call is made in: `reg` runs it now, and [`rehome`] moves it on.
pub(crate) fn arm_outside<B: LateBind>(
    reg: Option<B::Reg>,
    arm: impl Fn(&B::Reg) -> Option<B::Live> + 'static,
) -> Rc<RefCell<Binding<B>>> {
    let binding = arm_or_queue(None, arm);
    if let Some(reg) = reg {
        drain_pending_into::<B>(&reg);
    }
    binding
}

/// Move every registration that [`drain_pending_into`] armed against `closing`
/// to `next`, or back into the queue when no registry is left. Its handle was
/// made outside every registry, so it must not stop with the one that happened
/// to take it. A registration made inside `closing` ends with it.
pub(crate) fn rehome<B: LateBind>(closing: &B::Reg, next: Option<&B::Reg>) {
    let adopted = B::with_queue(|q| std::mem::take(&mut q.adopted));
    let mut kept = Vec::with_capacity(adopted.len());
    for entry in adopted {
        let Some(binding) = entry.binding.upgrade() else {
            continue;
        };
        let here = matches!(&*binding.borrow(), Binding::Live(live) if B::is_in(live, closing));
        if here {
            let prior = std::mem::replace(&mut *binding.borrow_mut(), Binding::Done);
            if let Binding::Live(live) = prior {
                B::teardown(live);
            }
            let Some(next) = next else {
                B::with_queue(|q| q.push(entry.arm, binding));
                continue;
            };
            let Some(live) = (entry.arm)(next) else {
                continue;
            };
            *binding.borrow_mut() = Binding::Live(live);
        }
        kept.push(entry);
    }
    B::with_queue(|q| q.adopted.append(&mut kept));
}

/// Teardown for a handle's `Drop`: `Live` -> `B::teardown`; `Pending` -> remove
/// the queued slot (no leak, no later arm); `Done` -> no-op. Flips the shared
/// [`Binding`] to `Done` first so a subsequent call (or a stray final `Rc` drop)
/// is inert.
///
/// `Binding` has no `Drop`, so `mem::replace` can move the `Live` payload out to
/// hand to `B::teardown`. Holding the `binding` borrow across `with_queue` is
/// borrow-safe: `retain` only drops removed [`PendingEntry`]s, and dropping one
/// merely releases a `Weak` and decrements an `Rc` on a `Binding` cell — neither
/// borrows a `Binding`.
pub(crate) fn teardown_binding<B: LateBind>(binding: &Rc<RefCell<Binding<B>>>) {
    let mut b = binding.borrow_mut();
    match std::mem::replace(&mut *b, Binding::Done) {
        Binding::Live(live) => B::teardown(live),
        Binding::Pending { pending_id } => {
            let _ = B::try_with_queue(|q| q.entries.retain(|e| e.pending_id != pending_id));
        }
        Binding::Done => {}
    }
}

#[cfg(test)]
mod tests {
    //! Behavioural matrix on the primitive itself: a mock adopter
    //! with an in-memory registry exercises the four contract corners —
    //!   1. arm BEFORE the registry -> queued -> drained ONCE on the first prime;
    //!   2. arm AFTER the registry -> live immediately, never queued;
    //!   3. handle dropped WHILE pending -> cancelled (dead `Weak`, no arm);
    //!   4. DOUBLE prime -> idempotent (the second drain is a no-op).

    use super::*;
    use std::cell::Cell;

    /// The mock registry: it simply records the ids armed into it, in order.
    #[derive(Default)]
    struct MockReg {
        armed: RefCell<Vec<u64>>,
        next: Cell<u64>,
    }
    type MockRegRc = Rc<MockReg>;

    thread_local! {
        static MOCK_QUEUE: RefCell<PendingQueue<MockBind>> =
            const { RefCell::new(PendingQueue::new()) };
        /// Ids whose `teardown` ran — the "unregistered" witness.
        static TORN_DOWN: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
    }

    struct MockBind;
    impl LateBind for MockBind {
        type Reg = MockRegRc;
        type Live = (MockRegRc, u64);
        fn try_with_queue<R>(f: impl FnOnce(&mut PendingQueue<Self>) -> R) -> Option<R> {
            MOCK_QUEUE.try_with(|q| f(&mut q.borrow_mut())).ok()
        }
        fn teardown(live: Self::Live) {
            let (reg, id) = live;
            reg.armed.borrow_mut().retain(|i| *i != id);
            TORN_DOWN.with(|t| t.borrow_mut().push(id));
        }
    }

    #[test]
    fn pending_handle_teardown_tolerates_a_destroyed_queue_and_is_idempotent() {
        struct Gone;
        impl LateBind for Gone {
            type Reg = ();
            type Live = ();
            fn try_with_queue<R>(_: impl FnOnce(&mut PendingQueue<Self>) -> R) -> Option<R> {
                None
            }
            fn teardown(_: ()) {
                panic!("pending binding must not call live teardown");
            }
        }
        let binding = Rc::new(RefCell::new(Binding::<Gone>::Pending { pending_id: 7 }));
        teardown_binding(&binding);
        assert!(matches!(*binding.borrow(), Binding::Done));
        teardown_binding(&binding);
    }

    /// A live "handle": holds the strong `Rc<Inner>` the queue only Weak-refs,
    /// plus the shared binding. `Drop` runs `teardown_binding` exactly like the
    /// real timer / animation handles.
    struct MockHandle {
        _inner: Rc<Cell<u64>>,
        binding: Rc<RefCell<Binding<MockBind>>>,
    }
    impl Drop for MockHandle {
        fn drop(&mut self) {
            teardown_binding(&self.binding);
        }
    }

    /// The adopter's builder: mint an inner, arm-or-queue with a Weak-capturing
    /// arm that registers into the mock registry.
    fn make_handle(reg: Option<MockRegRc>) -> MockHandle {
        let inner = Rc::new(Cell::new(0u64));
        let weak = Rc::downgrade(&inner);
        let binding = arm_or_queue::<MockBind>(reg, move |reg: &MockRegRc| {
            // Weak-only ownership: a dropped handle cancels here.
            weak.upgrade()?;
            let id = reg.next.get();
            reg.next.set(id + 1);
            reg.armed.borrow_mut().push(id);
            Some((Rc::clone(reg), id))
        });
        MockHandle {
            _inner: inner,
            binding,
        }
    }

    fn pending_len() -> usize {
        MockBind::with_queue(|q| q.len())
    }

    #[test]
    fn arm_before_registry_is_queued_then_drained_once() {
        let reg: MockRegRc = Rc::new(MockReg::default());
        let before = pending_len();

        let _h = make_handle(None);
        assert_eq!(
            pending_len(),
            before + 1,
            "arm with no registry must QUEUE, not silently drop"
        );
        assert!(reg.armed.borrow().is_empty(), "nothing armed yet");

        drain_pending_into::<MockBind>(&reg);
        assert_eq!(pending_len(), before, "the drain empties the pending slot");
        assert_eq!(
            reg.armed.borrow().len(),
            1,
            "the queued registration is now armed"
        );
    }

    #[test]
    fn arm_after_registry_is_live_immediately() {
        let reg: MockRegRc = Rc::new(MockReg::default());
        let before = pending_len();

        let _h = make_handle(Some(Rc::clone(&reg)));
        assert_eq!(
            pending_len(),
            before,
            "the live path never touches the pending queue"
        );
        assert_eq!(reg.armed.borrow().len(), 1, "armed directly");
    }

    #[test]
    fn handle_dropped_while_pending_is_cancelled() {
        let reg: MockRegRc = Rc::new(MockReg::default());
        let before = pending_len();

        let h = make_handle(None);
        assert_eq!(pending_len(), before + 1, "queued");
        drop(h);
        assert_eq!(
            pending_len(),
            before,
            "dropping a pending handle removes the queued slot — no leak"
        );

        drain_pending_into::<MockBind>(&reg);
        assert!(
            reg.armed.borrow().is_empty(),
            "a handle dropped while pending arms NOTHING (dead Weak)"
        );
    }

    #[test]
    fn dead_weak_slot_left_queued_is_skipped_by_drain() {
        // The corner where the slot is still queued (not eagerly removed) but the
        // inner is already gone: build via `arm_or_queue` with a Weak whose strong
        // ref we drop WITHOUT going through a handle Drop, so the slot lingers and
        // the drain must skip it on the dead upgrade — the LOAD-BEARING cancel
        // path (Weak, not slot removal).
        let reg: MockRegRc = Rc::new(MockReg::default());
        let before = pending_len();

        let inner = Rc::new(Cell::new(0u64));
        let weak = Rc::downgrade(&inner);
        let _binding = arm_or_queue::<MockBind>(None, move |reg: &MockRegRc| {
            weak.upgrade()?;
            let id = reg.next.get();
            reg.next.set(id + 1);
            reg.armed.borrow_mut().push(id);
            Some((Rc::clone(reg), id))
        });
        assert_eq!(pending_len(), before + 1, "queued");
        drop(inner); // kill the Weak WITHOUT removing the slot

        drain_pending_into::<MockBind>(&reg);
        assert_eq!(pending_len(), before, "the drain took the (dead) slot");
        assert!(
            reg.armed.borrow().is_empty(),
            "the drain SKIPS a dead-Weak slot — the load-bearing cancel path"
        );
    }

    #[test]
    fn double_prime_is_idempotent() {
        let reg: MockRegRc = Rc::new(MockReg::default());
        let _h = make_handle(None);
        drain_pending_into::<MockBind>(&reg);
        let after_first = reg.armed.borrow().len();
        assert_eq!(after_first, 1, "first prime arms the queued item");

        // A SECOND prime (double `set_current_app_id`, or the timer's
        // per-frame drain) must arm nothing new.
        drain_pending_into::<MockBind>(&reg);
        assert_eq!(
            reg.armed.borrow().len(),
            after_first,
            "the second drain is a no-op — idempotent"
        );
    }

    #[test]
    fn live_handle_drop_tears_down() {
        let reg: MockRegRc = Rc::new(MockReg::default());
        TORN_DOWN.with(|t| t.borrow_mut().clear());

        let h = make_handle(Some(Rc::clone(&reg)));
        assert_eq!(reg.armed.borrow().len(), 1, "armed live");
        drop(h);
        assert!(
            reg.armed.borrow().is_empty(),
            "dropping a live handle unregisters it from the registry"
        );
        assert_eq!(
            TORN_DOWN.with(|t| t.borrow().len()),
            1,
            "teardown ran exactly once"
        );
    }
}
