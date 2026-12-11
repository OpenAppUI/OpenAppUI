//! Span identifiers and the per-thread parent stack.
//!
//! `SpanId` is a non-zero `u64` so `Option<SpanId>` is niche-packed. Ids are
//! allocated by a process-wide monotonic counter — see [`alloc_span_id`].
//! The thread-local parent stack tracks the currently-open spans on the
//! emission thread (per the main-thread-only emission contract); the
//! emit macros consult it for parent attribution.

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

/// Identifier for a span. Ids are allocated by a process-wide monotonic
/// counter; the underlying representation is [`NonZeroU64`] so
/// `Option<SpanId>` niche-packs to a single 64-bit word.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SpanId(pub(crate) NonZeroU64);

impl SpanId {
    /// Returns the underlying numeric id. Stable for the life of the
    /// process; not stable across runs.
    #[must_use]
    pub fn as_u64(self) -> u64 {
        self.0.get()
    }

    /// Test-support: the id whose numeric value is `n`. A live id is a
    /// process allocation count; the DevTools ring's canonical-record seam
    /// re-numbers ids to dense first-seen ordinals under test, and a
    /// test builds a fixture record with the ids it names.
    #[cfg(feature = "__test-support")]
    #[doc(hidden)]
    #[must_use]
    pub fn __from_ordinal_for_test(n: NonZeroU64) -> Self {
        Self(n)
    }

    /// **Synthetic-id constructor for collector-minted bars.**
    ///
    /// `Trace::Event` records carry **no** `SpanId` (only `SpanEnter` /
    /// `SpanExit` do). The DevTools Frame Flame Graph
    /// collector ([`FrameFlameGraph::collect`]) needs to synthesize a
    /// `FlameBar` (which carries a non-optional `id: SpanId`) for the
    /// `signal::set` events it admits as inner bars (`signal::set` itself
    /// stays an event). This mints a `SpanId` in a **reserved high range**
    /// (`SYNTHETIC_BASE` = `1 << 63`) that cannot collide with a real
    /// allocated id: [`alloc_span_id`] starts at 1 and increments, so a
    /// real run would need ~2^63 span allocations to reach the synthetic
    /// range. `seq` is the caller's per-collect disambiguator (e.g. the
    /// event's ring index); the result is `SYNTHETIC_BASE | (seq &
    /// !SYNTHETIC_BASE)` so distinct `seq` values within a collect yield
    /// distinct ids (the `index_of` uniqueness the renderer's depth walk
    /// requires).
    ///
    /// The minted id is a **leaf** id — no real span ever names it as a
    /// parent — so it never participates in another bar's ancestry walk;
    /// it only needs to be unique among the bars in one `collect` call and
    /// non-colliding with real ids. It is NOT stable across process runs
    /// and is not meant to be (it is a per-query rendering convenience, not
    /// a durable identity).
    ///
    /// NB: the TOP value of the reserved range (`u64::MAX`, i.e.
    /// `synthetic(u64::MAX)`) is claimed by [`inactive_span_id`] — avoid
    /// `seq` values that saturate the low 63 bits (collector callers pass
    /// small ring indices, so this is theoretical).
    #[doc(hidden)]
    #[must_use]
    pub fn synthetic(seq: u64) -> SpanId {
        // Reserve the top bit. `1 | SYNTHETIC_BASE` is always non-zero, so
        // the NonZeroU64 invariant holds for every `seq`.
        const SYNTHETIC_BASE: u64 = 1u64 << 63;
        let raw = SYNTHETIC_BASE | (seq & !SYNTHETIC_BASE);
        // raw has the top bit set → always >= 2^63 > 0 → non-zero; the
        // fallback is never taken and keeps the constructor panic-free.
        SpanId(NonZeroU64::new(raw).unwrap_or(NonZeroU64::MAX))
    }

    /// True iff this id was minted by [`SpanId::synthetic`] (the high bit
    /// is set). Real allocated ids never reach the synthetic range. Used
    /// by DevTools consumers that want to treat collector-minted bars as
    /// non-drillable leaves.
    #[doc(hidden)]
    #[must_use]
    pub fn is_synthetic(self) -> bool {
        self.0.get() & (1u64 << 63) != 0
    }
}

/// Process-wide monotonic counter. Starts at 1 so the first allocation is
/// `NonZeroU64::new(1)`.
static NEXT_SPAN_ID: AtomicU64 = AtomicU64::new(1);

/// Allocate a fresh `SpanId`. Used by the `span_enter!` macro.
#[doc(hidden)]
#[must_use]
pub fn alloc_span_id() -> SpanId {
    let n = NEXT_SPAN_ID.fetch_add(1, Ordering::Relaxed);
    // SAFETY-equivalent: NEXT_SPAN_ID starts at 1 and only ever increments;
    // overflow back to 0 would require 2^64 allocations and is not a
    // condition any real run reaches. We still `expect` here so a hostile
    // ABI attempt to wrap the counter panics rather than silently produces
    // a zero id.
    SpanId(NonZeroU64::new(n).expect("span id counter must be non-zero"))
}

/// A returnable placeholder used when [`crate::is_active`] is false at the
/// `span_enter!` site. Minted from the TOP of the reserved high-bit range
/// (`u64::MAX`) so it can never collide with a real allocated id
/// ([`alloc_span_id`] starts at 1 and increments — reaching the reserved
/// range would take ~2^63 allocations) and so `span_exit!` can RECOGNIZE
/// it via [`is_inactive_placeholder`] and skip the exit outright.
///
/// The recognition step (audit-fix 2026-06-10) closes the
/// install-mid-span hole: `is_active()` can flip false→true between a
/// span's enter and its exit (e.g. the DevTools `Cmd-Shift-I` install on
/// an app that had no subscriber). Previously the placeholder was id `1`
/// — colliding with the FIRST real allocated span — and the exit-side
/// `is_active()` re-check then dispatched an orphan
/// `SpanExit { id: 1, duration ≈ process uptime }` to the fresh
/// subscriber. Now the exit macro drops placeholder ids before popping
/// or dispatching, so a placeholder is never observed by a subscriber
/// regardless of when the subscriber was installed.
#[doc(hidden)]
#[must_use]
pub fn inactive_span_id() -> SpanId {
    SpanId(NonZeroU64::new(INACTIVE_PLACEHOLDER_RAW).expect("u64::MAX is non-zero"))
}

/// Raw value of the inactive placeholder id. Top of the reserved
/// high-bit range (see [`SpanId::synthetic`]); never produced by
/// [`alloc_span_id`].
const INACTIVE_PLACEHOLDER_RAW: u64 = u64::MAX;

/// True iff `id` is the [`inactive_span_id`] placeholder. Consulted by
/// `span_exit!` so an exit whose matching enter ran while no subscriber
/// was installed is skipped (no pop, no dispatch) even if a subscriber
/// has been installed since.
#[doc(hidden)]
#[must_use]
pub fn is_inactive_placeholder(id: SpanId) -> bool {
    id.0.get() == INACTIVE_PLACEHOLDER_RAW
}

/// Per-span entry on the parent stack. Tracks the start time so `span_exit!`
/// can compute a duration without allocating.
#[derive(Clone, Copy)]
struct StackEntry {
    id: SpanId,
    started_at_ns: u64,
}

thread_local! {
    static PARENT_STACK: RefCell<Vec<StackEntry>> = const { RefCell::new(Vec::new()) };
}

/// Returns the id of the innermost open span on the current thread, or
/// `None` if no span is open. Used by `span_enter!` (parent attribution)
/// and `event!` (event-parent attribution).
#[doc(hidden)]
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn current_parent() -> Option<SpanId> {
    PARENT_STACK.with(|stack| stack.borrow().last().map(|e| e.id))
}

/// Push a span onto the current thread's parent stack. The `started_at_ns`
/// is captured so `pop_parent_with_start` can compute duration cheaply.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn push_parent(id: SpanId, started_at_ns: u64) {
    PARENT_STACK.with(|stack| {
        stack.borrow_mut().push(StackEntry { id, started_at_ns });
    });
}

/// Pop a span from the current thread's parent stack and return the
/// `started_at_ns` recorded on push. If the stack top doesn't match `id`
/// (the user violated LIFO discipline), this still pops blindly to
/// recover — and returns `u64::MAX` so `span_exit!`'s
/// `now.saturating_sub(started_at)` yields a **0 duration** for the
/// malformed exit. (Audit-fix 2026-06-10: the previous mismatch arm
/// returned `0`, whose comment claimed "0 duration" — but
/// `now - 0 = now`, i.e. a duration equal to the full process uptime.
/// Returning `u64::MAX` is what actually saturates to 0.) The LIFO test
/// asserts the well-formed case.
#[doc(hidden)]
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn pop_parent_with_start(id: SpanId) -> u64 {
    PARENT_STACK.with(|stack| {
        let mut s = stack.borrow_mut();
        match s.last() {
            Some(top) if top.id == id => {
                let entry = s.pop().expect("just inspected via last()");
                entry.started_at_ns
            }
            _ => {
                // Out-of-order or empty: pop blindly to recover from misuse.
                // u64::MAX saturates the exit-side duration to 0.
                let _ = s.pop();
                u64::MAX
            }
        }
    })
}

/// Clear the current thread's parent stack. Called by
/// [`crate::subscriber::clear_subscriber`] (audit-fix 2026-06-10): spans
/// entered while the outgoing subscriber was active have stack entries
/// that their exits will never pop (the exits will run with
/// `is_active() == false` and short-circuit), so the entries would
/// otherwise leak and corrupt parent attribution for every span that
/// follows. Straddling spans get degraded records by design — their
/// `SpanExit` is dropped along with the subscriber that saw their enter.
/// Current depth of the thread-local parent stack (0 = no open span).
/// Pair with [`__truncate_parent_stack`]: a host that `catch_unwind`s a region
/// which may have entered spans it never exited (a panicking effect body
/// inside `signal::flush`) records the depth before and restores it after, so
/// every later span / event parents under the real caller instead of under a
/// dead span. `#[doc(hidden)]`: a repair hook for unwind boundaries, not an
/// instrumentation API.
#[doc(hidden)]
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn __parent_depth() -> usize {
    PARENT_STACK.with(|stack| stack.borrow().len())
}

/// Drop every parent-stack entry above `depth` (see [`__parent_depth`]). No
/// `SpanExit` is emitted for the abandoned spans: they never completed, and
/// a synthetic exit would fake a duration. A `depth` at or above the current
/// length is a no-op.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn __truncate_parent_stack(depth: usize) {
    PARENT_STACK.with(|stack| {
        let mut s = stack.borrow_mut();
        if s.len() > depth {
            s.truncate(depth);
        }
    });
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn clear_parent_stack() {
    PARENT_STACK.with(|stack| stack.borrow_mut().clear());
}

#[cfg(test)]
mod span_tests {
    use super::*;

    #[test]
    fn alloc_returns_unique_ids() {
        let a = alloc_span_id();
        let b = alloc_span_id();
        assert_ne!(a, b);
        assert!(b.as_u64() > a.as_u64());
    }

    #[test]
    fn synthetic_ids_never_collide_with_real_ids_and_are_unique() {
        // Real ids start at 1 and increment — they live in the low range.
        let real_a = alloc_span_id();
        let real_b = alloc_span_id();
        assert!(!real_a.is_synthetic());
        assert!(!real_b.is_synthetic());

        // Synthetic ids set the top bit → always >= 2^63, far above any
        // real allocation a run could reach.
        let syn0 = SpanId::synthetic(0);
        let syn1 = SpanId::synthetic(1);
        let syn_big = SpanId::synthetic(123_456);
        assert!(syn0.is_synthetic());
        assert!(syn1.is_synthetic());
        assert!(syn_big.is_synthetic());

        // Distinct seqs → distinct ids (the index_of uniqueness the
        // renderer depth walk needs).
        assert_ne!(syn0, syn1);
        assert_ne!(syn1, syn_big);

        // No synthetic id equals any real id.
        assert_ne!(syn0.as_u64(), real_a.as_u64());
        assert_ne!(syn1.as_u64(), real_b.as_u64());
        assert!(syn0.as_u64() >= (1u64 << 63));
    }

    #[test]
    fn parent_stack_round_trips() {
        assert!(current_parent().is_none());
        let id = alloc_span_id();
        push_parent(id, 100);
        assert_eq!(current_parent(), Some(id));
        let started = pop_parent_with_start(id);
        assert_eq!(started, 100);
        assert!(current_parent().is_none());
    }
}
