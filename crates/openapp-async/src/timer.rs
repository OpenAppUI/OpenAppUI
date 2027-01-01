//! Monotonic timer futures (pinned by
//! `tests/seam_wall_clock_async_timer_pin.rs`).
//!
//! [`Timer`] is a `Send` future that resolves once a **monotonic**
//! ([`Instant`]-based) deadline has passed. Deadlines are armed as
//! `Clock::capture().now() + duration` (the `WakeIn` shape) — never wall-clock
//! `SystemTime` — so an NTP correction can neither fire a timer early
//! (backward step) nor stall it (forward step).
//!
//! # Wake mechanism (cross-thread wake → drive seam)
//!
//! Synthetic domains wake on their owner's advance; the deadline retains its
//! originating domain across thread hops and owner switches.
//! In production, a single lazily-spawned `openapp-async-timer` thread owns a min-heap
//! of `(deadline, Waker)` entries. It parks until the earliest deadline
//! (condvar with timeout), then wakes every due entry **from that
//! thread**. Cross-thread wakes are exactly the composition the
//! main-thread drive seam supports under every reference spawner (see
//! `drive.rs`: "cross-thread wakes … do [fire]") — so awaiting a
//! [`Timer`] inside a [`spawn_local`](crate::spawn_local) future
//! resumes at the next [`drain_main_thread_queue`](crate::drain_main_thread_queue)
//! after the deadline passes. In particular this surface is NOT subject
//! to the "tokio timers never fire" bound (see `tokio_spawner.rs`):
//! that bound exists because tokio's timer wheel
//! needs a parked driver thread the tick-at-drain model never parks,
//! whereas this wheel drives itself.
//!
//! # No catch-up storm
//!
//! Each armed entry wakes **at most once** (it is removed from the heap
//! as it fires), and a completed [`Timer`] is `Ready` forever after —
//! so timers whose deadlines passed during a long idle (executor
//! parked, nothing draining) each deliver exactly one wake on resume,
//! never a "missed ticks replayed" storm. The synchronous
//! `timer::interval` facility (`openapp-widget`) is a separate
//! main-thread surface with its own catch-up discipline.

use openapp_clock::{Clock, DeadlineRegistration, Instant};
use std::collections::{BinaryHeap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// A future that resolves once a monotonic deadline has passed.
///
/// The deadline is monotonic (never wall-clock), so a clock correction can
/// neither fire a timer early nor stall it. A dedicated timer thread wakes
/// due entries, so awaiting a `Timer` inside a
/// [`spawn_local`](crate::spawn_local) future resumes at the next main-thread
/// drain after the deadline, under every reference spawner. Each timer wakes
/// at most once: a long idle never replays missed ticks.
///
/// # Examples
///
/// ```no_run
/// # async fn demo() {
/// // Resolve ~50ms from now (at or after — never before).
/// openapp_async::Timer::after(std::time::Duration::from_millis(50)).await;
/// # }
/// ```
// AP#11-DEFERRED: public async-timer surface for app code; pinned by the
// seam_wall_clock_async_timer_pin witnesses, no in-tree production consumer.
#[derive(Debug)]
#[must_use = "Dropping this future cancels its deadline; await it or retain it until completion"]
pub struct Timer {
    /// The monotonic deadline this future resolves at (or after).
    deadline: Instant,
    clock: Clock,
    registration: Option<DeadlineRegistration>,
    completed: bool,
    /// This timer's wheel slot id, allocated lazily on the FIRST `Pending`
    /// poll and reused on every subsequent poll. `None` until the timer first
    /// arms (a timer that resolves `Ready` on its first poll never arms and
    /// keeps `None`). The slot lets a re-poll update the armed waker in place
    /// (register-once + `will_wake` dedupe, not a fresh heap entry per poll)
    /// and lets `Drop` deregister the entry so a cancelled timer never pins a
    /// stale waker until its deadline.
    slot: Option<u64>,
}

impl Timer {
    /// A timer resolving `duration` from now (`WakeIn` shape — the
    /// deadline is computed on the monotonic clock at construction).
    // AP#11-DEFERRED: public async-timer surface for app code; pinned by the
    // seam_wall_clock_async_timer_pin witnesses, no in-tree production consumer.
    pub fn after(duration: Duration) -> Timer {
        let clock = Clock::capture();
        Timer {
            // Past the clock's range is never: thirty years stand for it.
            deadline: clock
                .now()
                .checked_add(duration)
                .unwrap_or_else(|| clock.now() + Duration::from_secs(30 * 365 * 24 * 60 * 60)),
            clock,
            registration: None,
            completed: false,
            slot: None,
        }
    }

    /// A timer resolving at the given monotonic `deadline`.
    // AP#11-DEFERRED: public async-timer surface for app code; pinned by the
    // seam_wall_clock_async_timer_pin witnesses, no in-tree production consumer.
    pub fn at(deadline: Instant) -> Timer {
        Timer {
            deadline,
            clock: Clock::capture(),
            registration: None,
            completed: false,
            slot: None,
        }
    }

    /// The monotonic deadline this timer resolves at (or after).
    // AP#11-DEFERRED: public async-timer surface for app code; pinned by the
    // seam_wall_clock_async_timer_pin witnesses, no in-tree production consumer.
    pub fn deadline(&self) -> Instant {
        self.deadline
    }
}

impl Future for Timer {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        if this.completed {
            return Poll::Ready(());
        }
        if let Some(result) =
            this.clock
                .poll_deadline(this.deadline, cx.waker(), &mut this.registration)
        {
            this.completed = result.is_ready();
            return result;
        }
        // Production uses the existing real wheel. Read through the captured
        // real clock even if this future moves to a synthetic polling thread.
        if this.clock.now() >= this.deadline {
            this.completed = true;
            if let Some(slot) = this.slot.take() {
                wheel().deregister(slot);
            }
            return Poll::Ready(());
        }
        let deadline = this.deadline;
        // Allocate this timer's slot on the FIRST arming poll; reuse it after.
        // `register` then either INSERTS the entry (first arm) or UPDATES the
        // armed waker in place under `will_wake` dedupe (re-poll) — one heap
        // entry + at most one live `Waker` clone per timer, no matter how many
        // times it is polled.
        let slot = *this.slot.get_or_insert_with(next_slot_id);
        wheel().register(slot, deadline, cx.waker());
        Poll::Pending
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // Deregister the armed entry so a cancelled/completed timer never pins
        // a stale waker in the wheel until its (possibly hours-away) deadline.
        // `slot` is `Some` only once the timer armed, which is the only path
        // that initialized the wheel — so this never spawns the wheel thread
        // for a never-polled timer.
        if let Some(slot) = self.slot {
            wheel().deregister(slot);
        }
    }
}

/// Allocate a process-unique wheel slot id. Monotonic and never reused, so a
/// stale heap entry (left behind by `deregister`'s lazy deletion) can never be
/// confused with a live slot (no ABA).
fn next_slot_id() -> u64 {
    static NEXT_SLOT: AtomicU64 = AtomicU64::new(1);
    NEXT_SLOT.fetch_add(1, Ordering::Relaxed)
}

/// A pure ordering token in the deadline heap: `(deadline, slot)` with NO
/// waker. Ordered by deadline (then slot) REVERSED so the std max-heap pops
/// the EARLIEST deadline first. A heap entry whose slot is no longer in
/// `slots` is stale (the timer was deregistered / already fired) and is
/// discarded when it surfaces — lazy deletion, so a cancelled timer's waker is
/// freed at `Drop`, not at its deadline.
struct HeapEntry {
    deadline: Instant,
    slot: u64,
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.deadline == other.deadline && self.slot == other.slot
    }
}
impl Eq for HeapEntry {}
impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Reversed: earliest deadline = greatest heap entry. Tie-break on slot
        // (also reversed) purely for a total order consistent with `Eq`.
        other
            .deadline
            .cmp(&self.deadline)
            .then_with(|| other.slot.cmp(&self.slot))
    }
}

/// The mutable wheel state, guarded by one mutex.
struct Inner {
    /// The authoritative per-slot CURRENT waker (updated in place on re-poll
    /// under `will_wake` dedupe). At most one entry — one `Waker` clone — per
    /// live timer.
    slots: HashMap<u64, Waker>,
    /// The deadline-ordered token heap. May transiently hold stale entries for
    /// deregistered slots (discarded lazily as they surface).
    heap: BinaryHeap<HeapEntry>,
}

/// The process-global timer wheel: the mutable state plus the condvar the
/// wheel thread parks on.
struct Wheel {
    inner: Mutex<Inner>,
    /// Signaled when a NEW slot arms an earlier deadline than the one the
    /// wheel thread is parked until (or when the heap was empty).
    rearm: Condvar,
}

impl Wheel {
    /// Arm (or re-arm) `slot` to wake `waker` once `deadline` passes. Callable
    /// from any thread. On the FIRST arm for a slot this inserts the entry and
    /// pushes one heap token; on a RE-arm it updates the waker in place under
    /// `will_wake` dedupe (the deadline is fixed per timer, so the heap token
    /// never moves — no re-push, no re-notify, no growth).
    fn register(&self, slot: u64, deadline: Instant, waker: &Waker) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = inner.slots.get_mut(&slot) {
            // Re-poll: keep exactly one clone. Replace it only when the new
            // waker would wake a DIFFERENT task (the executor moved the future).
            if !existing.will_wake(waker) {
                *existing = waker.clone();
            }
            return;
        }
        let earliest_before = inner.heap.peek().map(|e| e.deadline);
        inner.slots.insert(slot, waker.clone());
        inner.heap.push(HeapEntry { deadline, slot });
        // Re-park the wheel thread only when the new entry moves the earliest
        // deadline (or the heap was empty — the thread parks indefinitely on an
        // empty heap).
        if earliest_before.is_none_or(|e| deadline < e) {
            self.rearm.notify_one();
        }
    }

    /// Deregister `slot`, dropping its armed `Waker` clone immediately. The
    /// stale `(deadline, slot)` heap token is left for the wheel thread to
    /// discard when it surfaces (lazy deletion — removing from a `BinaryHeap`
    /// by key is O(n), and the token carries no waker to leak).
    fn deregister(&self, slot: u64) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.slots.remove(&slot);
    }

    /// The wheel thread body: pop + wake every due slot, then park until the
    /// next deadline (or indefinitely while the heap is empty).
    fn run(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let now = openapp_clock::now();
            // Collect due wakers, then wake OUTSIDE the lock (a wake routes
            // into the drive seam / executor internals — never hold the wheel
            // lock across foreign code).
            let mut due = Vec::new();
            while inner.heap.peek().is_some_and(|e| e.deadline <= now) {
                let entry = inner.heap.pop().expect("peeked entry pops");
                // Remove the authoritative slot (at-most-once per timer, J3).
                // A token whose slot is already gone (deregistered / a prior
                // re-arm superseded it) is simply discarded here.
                if let Some(waker) = inner.slots.remove(&entry.slot) {
                    due.push(waker);
                }
            }
            if !due.is_empty() {
                drop(inner);
                for waker in due {
                    // At-most-once per timer (J3): the slot was removed — it
                    // can never fire again.
                    waker.wake();
                }
                inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            inner = match inner.heap.peek().map(|e| e.deadline) {
                Some(next) => {
                    let timeout = next.saturating_duration_since(now);
                    self.rearm
                        .wait_timeout(inner, timeout)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => self.rearm.wait(inner).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }
}

/// The lazily-initialized process-global wheel + its thread.
fn wheel() -> &'static Wheel {
    static WHEEL: OnceLock<&'static Wheel> = OnceLock::new();
    WHEEL.get_or_init(|| {
        let wheel: &'static Wheel = Box::leak(Box::new(Wheel {
            inner: Mutex::new(Inner {
                slots: HashMap::new(),
                heap: BinaryHeap::new(),
            }),
            rearm: Condvar::new(),
        }));
        std::thread::Builder::new()
            .name("openapp-async-timer".into())
            .spawn(move || wheel.run())
            .expect("spawn openapp-async timer wheel thread");
        wheel
    })
}
