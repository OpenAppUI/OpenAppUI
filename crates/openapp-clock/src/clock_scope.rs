//! The sole writer of the sticky thread clock.
use crate::{Clock, Domain, Instant, State, HARNESS_WALL_EPOCH_SECS};
use std::{
    cell::{Cell, RefCell},
    marker::PhantomData,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

type Installed = (Option<Clock>, Option<(u64, Instant)>);
thread_local! {
    static CURRENT: RefCell<Installed> = const { RefCell::new((None, None)) };
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static BEFORE: RefCell<Option<Installed>> = const { RefCell::new(None) };
    static INSTALLS: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn capture() -> Clock {
    CURRENT.with(|c| {
        c.borrow()
            .0
            .clone()
            .unwrap_or_else(|| Clock { domain: None })
    })
}

/// One synthetic domain. Owners are thread-bound; captured clocks and timer
/// registrations may cross threads. The final live owner restores the clock
/// from before the first owner, independently of drop order.
pub struct ClockOwner {
    clock: Clock,
    _thread_bound: PhantomData<*const ()>,
}

impl ClockOwner {
    /// Create and install a clock, never behind the previously installed time.
    #[must_use]
    pub fn new() -> Self {
        let start = crate::now().max(Instant::now());
        LIVE.with(|live| {
            if live.get() == 0 {
                BEFORE.with(|before| {
                    CURRENT.with(|current| *before.borrow_mut() = Some(current.borrow().clone()))
                });
            }
            live.set(live.get() + 1);
        });
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let owner = Self {
            clock: Clock {
                domain: Some(Arc::new(Domain {
                    id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                    anchor: (
                        start,
                        web_time::UNIX_EPOCH + Duration::from_secs(HARNESS_WALL_EPOCH_SECS),
                    ),
                    state: Mutex::new(State {
                        now: start,
                        next_slot: 1,
                        deadlines: Default::default(),
                    }),
                })),
            },
            _thread_bound: PhantomData,
        };
        owner.install();
        owner
    }

    /// Read this owner's synthetic time.
    #[must_use]
    pub fn now(&self) -> Instant {
        self.clock.now()
    }

    /// Install this owner and leave it installed. Count only changed identity
    /// or time, including one write for an advance followed by nested doors.
    pub fn install(&self) {
        let key = (
            self.clock.domain.as_ref().expect("owner domain").id,
            self.now(),
        );
        CURRENT.with(|current| {
            let mut current = current.borrow_mut();
            if current.1 != Some(key) {
                *current = (Some(self.clock.clone()), Some(key));
                INSTALLS.with(|n| n.set(n.get() + 1));
            }
        });
    }

    /// Set and install time, then wake all due deadlines outside the domain
    /// lock. The time is installed before any executor callback can run.
    pub fn set(&self, now: Instant) {
        let domain = self.clock.domain.as_ref().expect("owner domain");
        let due = {
            let mut state = domain.state.lock().unwrap_or_else(|e| e.into_inner());
            state.now = now;
            let slots: Vec<_> = state
                .deadlines
                .iter()
                .filter_map(|(slot, (deadline, _))| (*deadline <= now).then_some(*slot))
                .collect();
            slots
                .into_iter()
                .map(|slot| state.deadlines.remove(&slot).expect("listed deadline").1)
                .collect::<Vec<_>>()
        };
        self.install();
        for waker in due {
            waker.wake();
        }
    }

    /// Advance by delta, retaining the current instant on overflow.
    pub fn advance(&self, delta: Duration) -> Instant {
        let now = self.now();
        let next = now.checked_add(delta).unwrap_or(now);
        self.set(next);
        next
    }
}

impl Default for ClockOwner {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for ClockOwner {
    fn drop(&mut self) {
        let _ = LIVE.try_with(|live| {
            let left = live.get().saturating_sub(1);
            live.set(left);
            if left == 0 {
                if let Ok(Some(before)) = BEFORE.try_with(|b| b.borrow_mut().take()) {
                    let _ = CURRENT.try_with(|current| *current.borrow_mut() = before);
                }
            }
        });
    }
}

/// The number of changed clock installations on this thread.
#[must_use]
pub fn installs_for_test() -> u64 {
    INSTALLS.with(Cell::get)
}
