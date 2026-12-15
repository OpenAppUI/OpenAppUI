//! The shared monotonic and wall clock. Production reads the system clock;
//! __test-support installs one sticky owner, shared by every semantic deadline.

#![forbid(unsafe_code)]

use std::task::{Poll, Waker};
pub use web_time::{Instant, SystemTime};

#[cfg(feature = "__test-support")]
pub mod clock_scope;
#[cfg(feature = "__test-support")]
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// The clock domain captured by a deadline. Moving it between threads or
/// installing another owner never changes which time that deadline reads.
#[derive(Clone, Debug)]
pub struct Clock {
    #[cfg(feature = "__test-support")]
    domain: Option<Arc<Domain>>,
}

#[cfg(feature = "__test-support")]
#[derive(Debug)]
struct Domain {
    id: u64,
    anchor: (Instant, SystemTime),
    state: Mutex<State>,
}

#[cfg(feature = "__test-support")]
#[derive(Debug)]
struct State {
    now: Instant,
    next_slot: u64,
    deadlines: HashMap<u64, (Instant, Waker)>,
}

/// A cancellation guard for one captured-clock deadline. Dropping it releases
/// the registered waker immediately. Production clocks use the real timer wheel
/// and never allocate this registration.
#[derive(Debug)]
pub struct DeadlineRegistration {
    #[cfg(feature = "__test-support")]
    domain: Arc<Domain>,
    #[cfg(feature = "__test-support")]
    slot: u64,
    #[cfg(feature = "__test-support")]
    deadline: Instant,
}

impl Clock {
    /// Capture the current clock, retaining its identity for future reads.
    #[must_use]
    pub fn capture() -> Self {
        #[cfg(feature = "__test-support")]
        {
            clock_scope::capture()
        }
        #[cfg(not(feature = "__test-support"))]
        {
            Self {}
        }
    }

    /// Read this clock, regardless of the polling thread's installed owner.
    #[must_use]
    pub fn now(&self) -> Instant {
        #[cfg(feature = "__test-support")]
        if let Some(domain) = &self.domain {
            return domain.state.lock().unwrap_or_else(|e| e.into_inner()).now;
        }
        Instant::now()
    }

    /// Read this clock's wall epoch and elapsed monotonic time.
    #[must_use]
    pub fn system_now(&self) -> SystemTime {
        #[cfg(feature = "__test-support")]
        if let Some(domain) = &self.domain {
            return domain.anchor.1 + self.now().saturating_duration_since(domain.anchor.0);
        }
        SystemTime::now()
    }

    /// Poll a synthetic deadline and retain exactly one cancellable waker.
    /// `None` means production: the caller must use its real timer wheel.
    /// Re-polls must supply the same deadline and the same registration slot.
    /// Readiness and registration happen under one lock, so an advance racing
    /// with a poll cannot lose a wake. User wakers are never invoked here while
    /// the domain lock is held.
    pub fn poll_deadline(
        &self,
        deadline: Instant,
        waker: &Waker,
        registration: &mut Option<DeadlineRegistration>,
    ) -> Option<Poll<()>> {
        #[cfg(feature = "__test-support")]
        if let Some(domain) = &self.domain {
            let mut state = domain.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.now >= deadline {
                drop(state);
                registration.take();
                return Some(Poll::Ready(()));
            }
            let slot = match registration {
                Some(existing) => {
                    assert!(
                        Arc::ptr_eq(&existing.domain, domain),
                        "deadline changed clock domain"
                    );
                    assert_eq!(existing.deadline, deadline, "registered deadline changed");
                    existing.slot
                }
                None => {
                    let slot = state.next_slot;
                    state.next_slot = slot.checked_add(1).expect("clock deadline ids exhausted");
                    *registration = Some(DeadlineRegistration {
                        domain: Arc::clone(domain),
                        slot,
                        deadline,
                    });
                    slot
                }
            };
            if state
                .deadlines
                .get(&slot)
                .is_some_and(|(_, existing)| existing.will_wake(waker))
            {
                return Some(Poll::Pending);
            }
            // A RawWaker clone/drop may run user code too. Release the lock
            // before cloning, then re-check readiness under the registration
            // lock so an advance in this gap cannot lose its wake.
            drop(state);
            let candidate = waker.clone();
            let replaced = {
                let mut state = domain.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.now >= deadline {
                    drop(state);
                    registration.take();
                    return Some(Poll::Ready(()));
                }
                state.deadlines.insert(slot, (deadline, candidate))
            };
            drop(replaced);
            return Some(Poll::Pending);
        }
        let _ = (deadline, waker, registration);
        None
    }
}

impl Drop for DeadlineRegistration {
    fn drop(&mut self) {
        #[cfg(feature = "__test-support")]
        {
            let removed = {
                let mut state = self.domain.state.lock().unwrap_or_else(|e| e.into_inner());
                state.deadlines.remove(&self.slot)
            };
            drop(removed);
        }
    }
}

/// The current semantic monotonic time.
#[inline]
#[must_use]
pub fn now() -> Instant {
    Clock::capture().now()
}

/// The current wall time, pinned to the harness epoch under __test-support.
#[must_use]
pub fn system_now() -> SystemTime {
    Clock::capture().system_now()
}

/// The harness wall epoch, 2026-01-01T00:00:00Z.
#[cfg(feature = "__test-support")]
pub const HARNESS_WALL_EPOCH_SECS: u64 = 1_767_225_600;

/// The installed synthetic instant, or `None` for production time.
#[cfg(feature = "__test-support")]
#[must_use]
pub fn override_now() -> Option<Instant> {
    let clock = Clock::capture();
    clock.domain.as_ref().map(|_| clock.now())
}
