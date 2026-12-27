//! [`DevToolsSubscriber`] — 10000-record FIFO ring buffer of
//! [`openapp_trace::TraceRecord`]s.
//!
//! # Capacity + eviction policy
//!
//! Capacity is fixed at [`DevToolsSubscriber::DEFAULT_CAPACITY`] = 10_000.
//! When the ring is full, `on_trace` evicts the OLDEST record by advancing a
//! **head index** into the `Vec<TraceRecord>` — an **O(1)** operation
//! and appends the new record at the back; the dead prefix is
//! reclaimed in one amortized-O(1) `drain`. The earlier `Vec::remove(0)`
//! memmoved every surviving record down one slot on every trace once full.
//! Drop-newest and LRU are rejected explicitly; the FIFO discipline is
//! load-bearing: after emitting 10001 events the OLDEST is gone and the
//! newest is present.
//!
//! # Cost model
//!
//! Per `docs/ARCHITECTURE.md:5586`: ~150ns/event amortized — the cost
//! is dominated by the `TraceRecord::from_borrowed` allocation of the
//! owned `String` + `Vec<(String, OwnedFieldValue)>` shape. The
//! subscriber is single-threaded (per the trace `Subscriber` contract);
//! no `Mutex` overhead.
//!
//! # No-feedback-loop rule
//!
//! The ring buffer lives in the DevTools scope — distinct from the
//! inspected widget arena. Panes (in [`super::panes`]) consume
//! [`DevToolsSubscriber::records`] and run their own paint cycle; they
//! do NOT read inspected widget state directly.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use openapp_trace::{FieldValue, OwnedFieldValue, Subscriber, Trace, TraceKind, TraceRecord};

use super::event_log_view::Activity;
use super::frame_history::FrameHistory;

/// Process-global monotonic "inspected-app activity" epoch (PART 1 — the
/// single-sourced coalesced refresh trigger).
///
/// Bumped by [`DevToolsSubscriber::on_trace`] — from ANY thread (the
/// fault tests drive `on_trace` off-main), which is why this is a lock-free
/// `AtomicU64` rather than an `openapp_signals::Signal` (Signals are
/// main-thread-pinned and MUST NOT be written from `on_trace`) — but ONLY for
/// records that represent GENUINE inspected-app activity (see
/// [`is_wake_trigger_record`]). Per-frame render-pipeline INSTRUMENTATION
/// (`signal::flush` / `frame` / `widget::paint` / `paint::*` / `layout::*` /
/// `accesskit::publish` / `effect::*` / `derived::*` / `rebuild::*`) is RECORDED
/// in the ring (the flame/dirty/repaint panes render it) but does NOT advance
/// this epoch.
///
/// # Why the gate (the self-sustaining-loop fix — fixer round 1)
///
/// The seven non-EventLog panes used to declare `wants_continuous_repaint()
/// -> true`, forcing the DevTools window to repaint every frame (~60fps) which
/// kept the process-global paint wake hot and force-repainted the INSPECTED
/// window into a trace storm. Retiring those overrides lets the DevTools window
/// IDLE-SKIP, so a wake bridge ([`current_ring_epoch`] read in the widget
/// runtime's `about_to_wait`) wakes it when this epoch advances.
///
/// The FIRST attempt advanced the epoch on EVERY record, which formed a
/// self-sustaining feedback loop: the DevTools-driven repaint manufactures
/// per-frame `signal::flush` / `frame` / `widget::paint` records, those
/// advanced the epoch, the epoch re-armed the wake, the wake re-painted — a
/// ~150fps spin that never idled. The control experiment proved the inspected
/// app does NOT self-churn: with the wake disabled, ZERO records are emitted
/// while idle. So EVERY idle-time record is a side effect of the
/// DevTools-driven repaint, and EVERY such record is per-frame render-pipeline
/// instrumentation. Gating the advance to NON-instrumentation records therefore
/// breaks the loop at the root (idle ⇒ only instrumentation ⇒ epoch frozen ⇒ no
/// wake ⇒ zero frames) while a REAL interaction (`signal::set` / a real
/// `runtime::dispatch_event` from input / `popup::*` …) still advances it and
/// wakes the DevTools window exactly once — at which point the panes read the
/// LATEST ring (including the fresh frame/layout/paint instrumentation that real
/// interaction produced), so the flame/dirty/repaint panes refresh too.
///
/// `Relaxed` ordering is sufficient: the value is a coalescing hint, not a
/// lock. A momentarily-stale read on the bridge thread only defers a single
/// repaint to the next quiescence; the next genuine-activity bump (or the next
/// wake for any other reason) re-syncs it. Wrapping is a non-issue (`u64`).
static RING_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Read the current process-global ring epoch (PART 1 bridge read).
///
/// The widget runtime's per-quiescence `about_to_wait` hook reads this through
/// the installed `crate::inner::window` callback and compares it to its
/// last-seen value to decide whether the DevTools window owes exactly one
/// coalesced repaint. Monotonically non-decreasing across the process lifetime
/// (modulo `u64` wrap, which never occurs in practice).
#[must_use]
pub fn current_ring_epoch() -> u64 {
    RING_EPOCH.load(Ordering::Relaxed)
}

/// PART 1 — the SINGLE-SOURCED per-pane "repaint only when the ring grew" gate.
///
/// Each immediate-mode DevTools pane (the seven that formerly declared
/// `wants_continuous_repaint() -> true`) embeds ONE of these instead of
/// copy-pasting the epoch comparison. It is the reactive shape that retires the
/// storm WITHOUT losing correctness:
///
/// * [`Self::wants_repaint`] (pure) — `true` IFF the process-global ring epoch
///   advanced since this pane last painted. When the ring is STEADY it returns
///   `false`, so the runtime's idle-skip engages and an idle DevTools window
///   paints ZERO frames (the storm cure). When a real inspected interaction
///   grows the ring it returns `true` for exactly the frames needed.
/// * [`Self::mark_painted`] — called from the pane's `paint()` to record the
///   epoch it just rendered, so the NEXT steady frame gates back to `false`.
///
/// This single mechanism is what each pane's `Widget::wants_continuous_repaint`
/// delegates to — so the coalesced-refresh policy lives in ONE place, never
/// duplicated across the seven panes.
#[derive(Debug)]
pub struct RingEpochGate {
    /// The ring epoch this pane last painted at. Seeded to `current_ring_epoch()`
    /// at construction so a freshly-mounted pane does not spuriously demand a
    /// repaint before its first paint records the baseline.
    last_painted: Cell<u64>,
}

impl RingEpochGate {
    /// Construct a gate seeded at the current ring epoch.
    #[must_use]
    pub fn new() -> Self {
        Self {
            last_painted: Cell::new(current_ring_epoch()),
        }
    }

    /// `true` IFF the ring grew since [`Self::mark_painted`] last ran (pure —
    /// no side-effects, safe to call from `Widget::wants_continuous_repaint`).
    #[must_use]
    pub fn wants_repaint(&self) -> bool {
        current_ring_epoch() != self.last_painted.get()
    }

    /// Record that the pane painted at the current ring epoch (call from
    /// `paint()`), so the next steady frame gates back to `false`.
    pub fn mark_painted(&self) {
        self.last_painted.set(current_ring_epoch());
    }
}

impl Default for RingEpochGate {
    fn default() -> Self {
        Self::new()
    }
}

/// 10000-record FIFO ring buffer of trace records, implements
/// [`openapp_trace::Subscriber`].
///
/// # Construction
///
/// Construct via [`DevToolsSubscriber::new`] (default capacity 10000)
/// or [`DevToolsSubscriber::with_capacity`] (custom capacity for
/// testing — production code should always use [`Self::new`]).
///
/// # Installation
///
/// The canonical entry-point is [`super::install_devtools`] which
/// constructs a `DevToolsSubscriber` and installs it via
/// [`openapp_trace::set_subscriber`] alongside the hotkey registration.
/// Direct installation via [`super::install_subscriber`] is exposed for
/// test harnesses that need a `DevToolsSubscriber` without the hotkey
/// shell.
pub struct DevToolsSubscriber {
    /// FIFO ring of the DevTools scope (the DevTools widgets read
    /// trace records from this ring).
    ///
    /// The **logical** ring is the tail sub-slice `ring[head..]` — the newest
    /// [`Self::capacity`] records in FIFO order. Eviction is an **O(1)** head
    /// advance ([`Self::head`] `+= 1`), NOT `Vec::remove(0)` (which memmoved
    /// every surviving record down one slot on every trace once the ring was
    /// full — quadratic once full). The dead prefix
    /// `ring[0..head]` is reclaimed in ONE `drain` when it reaches `capacity`,
    /// so the backing `Vec` oscillates in `capacity..=2*capacity` and eviction
    /// stays amortized O(1) (a head index, not a `VecDeque`).
    ///
    /// A plain `Vec`: the read accessors ([`Self::records`] / [`Self::query`]
    /// / [`Self::len`] / [`Self::is_empty`]) borrow it through `&self`, the
    /// sole mutators (`on_trace`, `clear`) take `&mut self` — ordinary
    /// borrowing, so the type is `Send + Sync` by derivation.
    ///
    /// Each record is shared with the [`Activity`] log and with every snapshot
    /// a pane reads: a snapshot copies up to 10,000 pointers, never a record's
    /// name or fields.
    ring: Vec<Arc<TraceRecord>>,
    /// Index of the oldest LOGICAL record within [`Self::ring`]. Advanced by
    /// `on_trace` to evict the oldest in O(1); reset to 0 by the periodic
    /// prefix-drain compaction. A plain field: read by the `&self` accessors,
    /// written only by the sole `&mut self` mutator `on_trace`.
    head: usize,
    /// Maximum number of records retained. Production builds use
    /// [`Self::DEFAULT_CAPACITY`].
    capacity: usize,
    /// Changes whenever the ring is explicitly reset, even if it is refilled
    /// to the same length before a pane next synchronizes.
    reset_generation: u64,
    next_sequence: usize,
    mutation_revision: usize,
    /// The wall time of the first record this ring ever captured: the
    /// session clock's zero, which the Event Log shows times against. Kept
    /// across [`Self::clear`] (clearing the log does not restart the session).
    session_start_ns: Option<u64>,
    /// What the Event Log and the Hit Test panes read, kept apart from
    /// the ring so render instrumentation cannot evict it (see
    /// [`Activity`]). Fed every record the ring takes.
    activity: Activity,
    /// The flame graph's window of completed frames, kept apart from
    /// the ring (a full repaint can fill the ring in five frames).
    frames: FrameHistory,
    /// The __test-support fixture ring ([`set_fixture_ring_for_test`]):
    /// `Some` = live records are dropped and pushed ones canonicalised; `None`
    /// = the live ring.
    #[cfg(any(test, feature = "__test-support"))]
    canon: Option<RecordCanon>,
}

// `DevToolsSubscriber: Send + Sync` is derived (every field is), the
// prerequisite of the P4.26c `subscriber_is_send_and_sync` contract: a user
// may share one across threads behind their own `Arc<Mutex<_>>`.

impl DevToolsSubscriber {
    /// Canonical capacity.
    pub const DEFAULT_CAPACITY: usize = 10_000;

    /// Construct a new ring with the canonical capacity (10000).
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(Self::DEFAULT_CAPACITY)
    }

    /// Construct a new ring with a custom capacity. Panics if `capacity == 0`
    /// — a zero-capacity ring would discard every event and is never the
    /// intended shape; tests pinning the eviction boundary use small
    /// non-zero capacities (e.g., `with_capacity(3)`).
    ///
    /// # Panics
    ///
    /// Panics with a descriptive message if `capacity == 0` per the
    /// framework's "no `unwrap_or_default` on load-bearing paths"
    /// quality value.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        assert!(
            capacity > 0,
            "DevToolsSubscriber::with_capacity: capacity must be > 0 (got 0); \
             a zero-capacity ring would discard every event"
        );
        Self {
            // Reserve 2*capacity so the backing buffer, which oscillates in
            // `capacity..=2*capacity` under the head-index + periodic-drain
            // scheme, never reallocates on the steady-state hot path.
            ring: Vec::with_capacity(capacity.saturating_mul(2)),
            head: 0,
            capacity,
            reset_generation: 0,
            next_sequence: 0,
            mutation_revision: 0,
            session_start_ns: None,
            activity: Activity::with_capacity(capacity),
            frames: FrameHistory::default(),
            #[cfg(any(test, feature = "__test-support"))]
            canon: None,
        }
    }

    /// The session clock's zero: the wall time of the first record
    /// this ring captured (`0` before any). Event Log times read relative to it.
    #[must_use]
    pub(crate) fn session_start_ns(&self) -> u64 {
        self.session_start_ns.unwrap_or(0)
    }

    /// Remove every captured record while retaining the configured capacity
    /// and backing allocation. Panes can observe a reset even after an
    /// immediate refill through [`Self::reset_generation`].
    pub fn clear(&mut self) {
        self.ring.clear();
        self.head = 0;
        self.activity.clear();
        self.frames.clear();
        // A canonicalising ring numbers from 1 again after a reset, so the
        // same record list renders the same ids however often it is replayed.
        #[cfg(any(test, feature = "__test-support"))]
        if self.canon.is_some() {
            self.canon = Some(RecordCanon::default());
        }
        self.reset_generation = self.reset_generation.wrapping_add(1);
        // Atomic notification only: never emit a trace while the caller may
        // hold the canonical subscriber mutex.
        RING_EPOCH.fetch_add(1, Ordering::Relaxed);
    }

    /// Monotonic reset token for incremental consumers of this ring.
    #[must_use]
    pub fn reset_generation(&self) -> u64 {
        self.reset_generation
    }

    /// Return the configured ring capacity. Constant for the lifetime
    /// of the subscriber.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Borrow the LOGICAL ring — the `ring[head..]` tail sub-slice — as
    /// `&[TraceRecord]` for the read accessors. The dead prefix `ring[0..head]`
    /// (records already evicted by a head advance but not yet drained) is
    /// excluded, so callers see exactly the newest `<= capacity` records in
    /// FIFO order. `head <= ring.len()` is a maintained invariant, so the
    /// slice index is always in bounds.
    #[inline]
    fn ring_slice(&self) -> &[Arc<TraceRecord>] {
        &self.ring[self.head..]
    }

    /// An owned snapshot of the logical ring + capacity, taken while the caller
    /// holds the shared `Mutex` and consumed AFTER the lock is released.
    /// [`with_current_subscriber`] runs its caller closure against
    /// this snapshot rather than the live subscriber, so a trace emitted inside
    /// the closure — which re-enters `ForwardingShim::on_trace` and re-locks
    /// the SAME mutex — does not deadlock the main thread. The snapshot's `head`
    /// is 0 (the dead prefix is not copied).
    fn snapshot(&self) -> DevToolsSubscriber {
        DevToolsSubscriber {
            ring: self.ring_slice().to_vec(),
            head: 0,
            capacity: self.capacity,
            reset_generation: self.reset_generation,
            next_sequence: self.next_sequence,
            mutation_revision: self.mutation_revision,
            session_start_ns: self.session_start_ns,
            activity: self.activity.clone(),
            frames: self.frames.for_reading(),
            #[cfg(any(test, feature = "__test-support"))]
            canon: None,
        }
    }

    /// Current number of records in the ring (0..=capacity).
    #[must_use]
    pub fn len(&self) -> usize {
        self.ring_slice().len()
    }

    /// True iff [`Self::len`] is 0.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ring_slice().is_empty()
    }

    /// Borrowed iterator over the ring in FIFO order (oldest first,
    /// newest last). Under the no-feedback-loop rule, pane
    /// renderers consume this iterator + materialize their own query
    /// results; the ring's contents do not flow back through trace
    /// emission.
    pub fn records(&self) -> impl Iterator<Item = &TraceRecord> {
        self.ring_slice().iter().map(Arc::as_ref)
    }

    /// Stable append identities, independent of ring length and compaction.
    pub(crate) fn sequenced_records(&self) -> impl Iterator<Item = (usize, &TraceRecord)> {
        let first = self.next_sequence - self.len();
        self.records()
            .enumerate()
            .map(move |(i, record)| (first + i, record))
    }

    /// The records the Event Log and the Hit Test panes read.
    pub(crate) fn activity(&self) -> &Activity {
        &self.activity
    }

    /// The flame graph's completed frames, kept past the ring.
    pub(crate) fn frame_history(&self) -> &FrameHistory {
        &self.frames
    }

    /// The kept record with append identity `sequence` (the Event
    /// Log's rows resolve through it, long after the ring dropped them).
    pub(crate) fn activity_record_at(&self, sequence: usize) -> Option<&TraceRecord> {
        self.activity.record_at(sequence)
    }

    /// The append identity of the oldest kept activity record.
    pub(crate) fn activity_oldest_sequence(&self) -> usize {
        self.activity.oldest_sequence(self.next_sequence)
    }

    /// The records a dispatch is resolved from, oldest first: the kept
    /// activity the ring no longer holds, then the whole ring.
    pub(crate) fn inspection_records(&self) -> impl Iterator<Item = &TraceRecord> {
        let oldest = self.oldest_sequence();
        self.activity
            .entries()
            .take_while(move |e| e.sequence < oldest)
            .map(|e| e.record.as_ref())
            .chain(self.records())
    }

    pub(crate) fn mutation_revision(&self) -> usize {
        self.mutation_revision
    }

    pub(crate) fn next_sequence(&self) -> usize {
        self.next_sequence
    }
    pub(crate) fn oldest_sequence(&self) -> usize {
        self.next_sequence - self.len()
    }

    /// Filter the ring by [`TraceFilter`] criteria. Returns a borrowed
    /// iterator; clone records via `.cloned()` if owning is needed.
    pub fn query<'a>(
        &'a self,
        filter: TraceFilter<'a>,
    ) -> impl Iterator<Item = &'a TraceRecord> + 'a {
        self.records().filter(move |r| filter.matches(r))
    }
}

impl Default for DevToolsSubscriber {
    fn default() -> Self {
        Self::new()
    }
}

impl Subscriber for DevToolsSubscriber {
    /// Record the trace into the FIFO ring. When the ring is full,
    /// evict the oldest record first.
    ///
    /// # Mouse-move dispatch coalescing
    ///
    /// A continuous mouse sweep emits one `runtime::dispatch_event` Event
    /// per `MouseMove` (emitted on EVERY
    /// dispatch entry and correlated 1:1 by the cross-window M5 seam, which
    /// reads its OWN [`openapp_trace::TestSubscriber`], never this ring). To
    /// keep a hover gesture from flooding the Event Log AND evicting useful
    /// records (`signal::set`, `widget::paint`) out of the FIFO ring, a
    /// `runtime::dispatch_event` mouse_move whose immediately-preceding ring
    /// record is ALSO a same-`window_id` `runtime::dispatch_event` mouse_move
    /// FOLDS into that tail — bumping a synthesized `("coalesced", U64(n))`
    /// field — instead of appending a new record. The fold key is
    /// `(name, event_kind == "mouse_move", window_id)`: a different
    /// `event_kind`, a different window, or any non-dispatch record between
    /// two moves breaks the run. Only `mouse_move` folds (scroll / discrete
    /// kinds keep their own records). The fold mutates the tail in place at
    /// its existing ring position; allocation + eviction are skipped on the
    /// fold path, so the flood case is near-free.
    fn on_trace(&mut self, trace: Trace<'_>) {
        // §15.5 origin-drop: a record ORIGINATING in the DevTools window must
        // never enter the inspected ring. Every record's origin is stamped at
        // emission (w5-78: the one door `openapp_platform::
        // enter_window_trace_scope`, entered by both drivers at their
        // per-window entry points and by the app's per-window work), so the
        // inspector's own work — its frames, its dispatch, its render
        // bookkeeping, its wake records — carries the DevTools window's id and
        // is dropped here by that identity, BEFORE the wake-epoch bump: it
        // neither fills the ring (FIFO pressure) nor re-arms the inspected
        // window's repaint. Inspected-window records carry their window's
        // origin and pass through; origin 0 is left only for records emitted
        // while no window runtime's work is on the stack.
        {
            let devtools_window = crate::inner::window::devtools_opened_window_raw();
            if devtools_window != 0
                && openapp_trace::current_trace_origin().raw() == devtools_window
            {
                return;
            }
        }
        // w5-68 — a fixture ring renders ONLY the records a test pushes: live
        // records never enter it, and never wake it (determinism: a golden
        // renders its fixture, whatever the harness did around it).
        #[cfg(any(test, feature = "__test-support"))]
        if self.canon.is_some() {
            return;
        }
        // PART 1 (fixer round 1) — advance the process-global "inspected-app
        // activity" epoch ONLY for records that represent GENUINE inspected-app
        // activity, NOT per-frame render-pipeline instrumentation. This is the
        // SOLE bump site, covering both the direct install path and the
        // `ForwardingShim`-delegated path (the shim forwards here). Lock-free +
        // thread-agnostic so the off-main P4.26c fault tests are safe; the
        // main-thread bridge in the widget runtime's `about_to_wait` reads it
        // via `current_ring_epoch` to wake the DevTools window for one coalesced
        // repaint when it advances.
        //
        // The gate ([`is_wake_trigger_record`]) is what breaks the
        // self-sustaining feedback loop the first attempt had: the
        // DevTools-driven repaint manufactures only per-frame instrumentation
        // (`signal::flush` / `frame` / `widget::paint` / …), so gating the
        // advance to NON-instrumentation records leaves the epoch frozen while
        // idle (zero wake, zero frames) and advances it only on real activity.
        // The record is still pushed into the ring below regardless — the
        // flame/dirty/repaint panes render that instrumentation; only the WAKE
        // trigger is gated.
        if is_wake_trigger_record(&trace) {
            RING_EPOCH.fetch_add(1, Ordering::Relaxed);
        }
        // Fold path FIRST: a coalescable mouse_move whose ring tail matches
        // bumps that tail's count with NO owned-record allocation, so the
        // flood case is near-free.
        if let Some(window_id) = coalescable_mouse_move_window(&trace) {
            if let Some(tail) = self
                .ring
                .last_mut()
                .filter(|tail| record_is_mouse_move_for_window(tail, window_id))
            {
                // A snapshot or the activity log may hold the unfolded record:
                // the copy leaves theirs as they read it.
                bump_coalesced(Arc::make_mut(tail));
                let folded = Arc::clone(tail);
                self.activity.refold(self.next_sequence - 1, &folded);
                self.mutation_revision = self.mutation_revision.wrapping_add(1);
                return;
            }
            // Not a fold (first move of a run) → the normal append below.
        }
        // Normal append. Allocate the owned record BEFORE touching the ring
        // so that a panic inside `trace_to_owned_record` (e.g. a field whose
        // `Debug` impl panics) unwinds with the ring intact — the
        // panic-atomicity contract pinned by p4_26n_b
        // `subscriber_panic_drops_in_flight_event_atomically_no_partial_state`.
        let owned = trace_to_owned_record(&trace);
        self.append_owned(owned);
    }
}

impl DevToolsSubscriber {
    /// Append one owned record to the ring (FIFO-evicting when full) — the
    /// one entry every record takes, live ([`Subscriber::on_trace`]) or
    /// fixture ([`push_record_for_test`]).
    fn append_owned(&mut self, owned: TraceRecord) {
        #[cfg(any(test, feature = "__test-support"))]
        let owned = match self.canon.as_mut() {
            Some(canon) => canon.canonicalize(owned),
            None => owned,
        };
        let owned = Arc::new(owned);
        self.session_start_ns.get_or_insert(owned.wall_time_ns);
        self.activity.note(self.next_sequence, &owned);
        self.frames.note(self.next_sequence, &owned);
        let mut head = self.head;
        if self.ring.len() - head >= self.capacity {
            // FIFO eviction: oldest goes first. Advance the head index — an
            // **O(1)** operation that leaves every surviving record in place
            // (A5-14: the earlier `Vec::remove(0)` memmoved the whole ring down
            // one slot on every trace once full). Per `docs/ARCHITECTURE.md:5458`
            // LRU and drop-newest are explicitly rejected.
            head += 1;
        }
        self.ring.push(owned);
        self.mutation_revision = self.mutation_revision.wrapping_add(1);
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .expect("trace sequence exhausted");
        // Reclaim the dead prefix `ring[0..head]` in ONE shot once it reaches
        // `capacity` — a single O(capacity) `drain` per `capacity` evictions,
        // so eviction stays amortized O(1). The backing `Vec` thus oscillates
        // in `capacity..=2*capacity` (reserved up front, so no reallocation on
        // the hot path), and `head` returns to 0.
        if head >= self.capacity {
            self.ring.drain(0..head);
            head = 0;
        }
        self.head = head;
    }
}

/// The `runtime::dispatch_event` event name.
const DISPATCH_EVENT_NAME: &str = "runtime::dispatch_event";
/// The single `event_kind` value this lever coalesces. Continuous mouse-move
/// gestures fold; discrete (`mouse_down`, `key_down`, …) and `scroll`
/// dispatch deliberately keep their own records.
const COALESCED_EVENT_KIND: &str = "mouse_move";
/// Synthesized field key carrying the fold count on a coalesced record. A
/// value of `n` means the record represents `n` folded dispatch occurrences;
/// an unfolded singleton carries NO such field.
const COALESCED_FIELD: &str = "coalesced";

/// If `trace` is a `runtime::dispatch_event` mouse_move Event carrying a
/// `window_id`, return that window id (the fold key); otherwise `None`.
/// Tolerant of extra fields (`file` / `line` injected by the `event!` macro).
fn coalescable_mouse_move_window(trace: &Trace<'_>) -> Option<u64> {
    let Trace::Event { name, fields, .. } = trace else {
        return None;
    };
    if *name != DISPATCH_EVENT_NAME {
        return None;
    }
    let mut is_mouse_move = false;
    let mut window_id = None;
    for (k, value) in *fields {
        match (*k, value) {
            ("event_kind", FieldValue::Str(s)) if *s == COALESCED_EVENT_KIND => {
                is_mouse_move = true;
            }
            ("window_id", FieldValue::U64(w)) => window_id = Some(*w),
            _ => {}
        }
    }
    // Fold requires BOTH the mouse_move kind AND a window_id key.
    if is_mouse_move {
        window_id
    } else {
        None
    }
}

/// True iff `rec` is a `runtime::dispatch_event` mouse_move Event for
/// `window_id` — the predicate the incoming mouse_move folds against.
fn record_is_mouse_move_for_window(rec: &TraceRecord, window_id: u64) -> bool {
    if rec.kind != TraceKind::Event || rec.name != DISPATCH_EVENT_NAME {
        return false;
    }
    let mut kind_ok = false;
    let mut window_ok = false;
    for (k, value) in &rec.fields {
        match (k.as_str(), value) {
            ("event_kind", OwnedFieldValue::Str(s)) if s == COALESCED_EVENT_KIND => kind_ok = true,
            ("window_id", OwnedFieldValue::U64(w)) if *w == window_id => window_ok = true,
            _ => {}
        }
    }
    kind_ok && window_ok
}

/// Fold one more occurrence into `rec`: increment its `coalesced` count, or
/// initialize it to 2 on the first fold (the record already represented the
/// first occurrence).
fn bump_coalesced(rec: &mut TraceRecord) {
    if let Some((_, OwnedFieldValue::U64(n))) =
        rec.fields.iter_mut().find(|(k, _)| k == COALESCED_FIELD)
    {
        {
            // `saturating_add` keeps the fold's take/set window provably
            // panic-free (a debug-mode overflow panic here would drop the
            // taken ring); a real mouse burst never approaches `u64::MAX`.
            *n = n.saturating_add(1);
            return;
        }
    }
    rec.fields
        .push((COALESCED_FIELD.to_string(), OwnedFieldValue::U64(2)));
}

// ─── P4.27b — shared-access subscriber + `current_subscriber()` ────────
//
// The P4.27a card's Sub-D placeholder uses literal text rather than the
// card-spec'd derived `format!("DevTools — {} events captured",
// subscriber.len())` form because the `current_subscriber()` accessor was
// NOT added in P4.27a — see the P4.27a impl doc § "Card-spec drift" item 1.
//
// P4.27b ships the accessor. Implementation approach: ownership
// relocation. Rather than downcast trickery on `openapp_trace::SUBSCRIBER`'s
// `AtomicPtr<Box<dyn Subscriber + Send>>`, we keep a parallel
// `&'static Mutex<DevToolsSubscriber>` and install a thin forwarding
// **shim** subscriber into the trace slot. The shim's `on_trace` body
// acquires the mutex and delegates to the real subscriber's `on_trace`;
// the P4.27b panes call [`with_current_subscriber`] to acquire the same
// mutex briefly during paint and materialize a snapshot of their view.
//
// Why a `Mutex` (vs `RefCell`):
//
// - `Subscriber: 'static + Send` is required by the `set_subscriber`
//   slot's `AtomicPtr<Box<dyn Subscriber + Send>>` shape. `RefCell` is
//   `!Sync` and not safely sharable through a `&'static` reference when
//   the type bound demands `Send`.
// - `Mutex` is `Send + Sync` even though the trace contract pins
//   single-thread access (ARCH §15.2). The lock is uncontended in the
//   single-threaded case — one atomic CAS + a few instructions per
//   `on_trace` — well under the ~150ns/event amortized budget.
// - The mutex is held ONLY for the duration of the (a) `on_trace` body
//   or (b) the user's closure passed to [`with_current_subscriber`]. By
//   construction, no other code path holds the lock; deadlock would
//   require a pane to call back into trace-emit while holding the
//   lock — the panes are read-only and do not emit traces during paint.
//
// The shim's lifetime is `'static`: the underlying
// `Box<Mutex<DevToolsSubscriber>>` is leaked at install time via
// [`Box::leak`]. This is sound because:
//
// 1. The subscriber's lifetime is co-terminus with the process; no
//    teardown path exists for DevTools v0.1 (the process ends with
//    the inspected window).
// 2. `Box::leak` is exactly the "intentional leak for process-global
//    state" idiom — it does not violate the type system; the box is
//    not freed but the process exit reclaims the OS pages.

use std::sync::{Mutex, OnceLock};

/// Process-global shared handle to the [`DevToolsSubscriber`] installed
/// by [`super::install_devtools`]. `None` pre-install; `Some(&'static
/// Mutex<DevToolsSubscriber>)` post-install.
///
/// The `OnceLock` semantics match `super::INSTALLED`'s first-write-wins
/// shape — repeated `install_devtools` calls are idempotent.
static SHARED_SUBSCRIBER: OnceLock<&'static Mutex<DevToolsSubscriber>> = OnceLock::new();

/// Install the canonical shared [`DevToolsSubscriber`] + return the
/// forwarding shim ready for [`openapp_trace::set_subscriber`].
///
/// Called by [`super::install_devtools`]. The
/// shim's `on_trace` body locks the shared mutex and delegates; the
/// shared handle stays reachable via [`current_subscriber_handle`] so
/// the panes can read the ring during paint.
///
/// First call wins (matches `INSTALLED`'s `OnceLock` idempotency). The
/// `capacity` argument is consulted only on the first call; subsequent
/// calls return a shim pointing to the existing shared subscriber.
pub(crate) fn install_shared_subscriber(
    capacity: usize,
) -> Box<dyn openapp_trace::Subscriber + Send> {
    let shared = SHARED_SUBSCRIBER.get_or_init(|| {
        let boxed = Box::new(Mutex::new(DevToolsSubscriber::with_capacity(capacity)));
        // SAFETY-equivalent reasoning: `Box::leak` is safe Rust. The
        // returned `&'static mut` is then re-borrowed as `&'static`
        // because the shared accessor never needs `&mut` (the mutex
        // provides interior mutability). See module-level rustdoc for
        // the lifetime discussion.
        Box::leak(boxed) as &'static Mutex<DevToolsSubscriber>
    });
    Box::new(ForwardingShim { shared })
}

/// Thin forwarding subscriber installed in the trace slot. Holds a
/// `&'static Mutex<DevToolsSubscriber>` so its `on_trace` body can
/// delegate to the canonical subscriber under the mutex.
///
/// The shim is intentionally NOT publicly exported — the trace
/// `set_subscriber` slot is the only consumer. Tests that need the
/// canonical DevToolsSubscriber directly (`install_subscriber` shape)
/// continue to install via the existing public `install_subscriber`
/// path which bypasses the shim.
struct ForwardingShim {
    shared: &'static Mutex<DevToolsSubscriber>,
}

impl Subscriber for ForwardingShim {
    fn on_trace(&mut self, trace: Trace<'_>) {
        // Single-threaded contract per ARCH §15.2: this lock is
        // uncontended in production. `expect` panics on poison; a
        // panicking subscriber is a fatal-class condition (the trace
        // pipeline cannot continue), so propagating the poison via
        // panic preserves the existing fail-loud semantics.
        let mut guard = self
            .shared
            .lock()
            .expect("DevTools shared subscriber mutex poisoned");
        guard.on_trace(trace);
    }
}

/// Return the `&'static Mutex<DevToolsSubscriber>` handle installed by
/// [`super::install_devtools`], or `None` if no install has run.
///
/// Lower-level than [`with_current_subscriber`] — the closure-based
/// accessor is the canonical safe entry point. This accessor exists
/// for tests that need to assert the install path stored the handle.
#[must_use]
pub fn current_subscriber_handle() -> Option<&'static Mutex<DevToolsSubscriber>> {
    SHARED_SUBSCRIBER.get().copied()
}

/// **The fixture ring (__test-support).** A DevTools golden renders a
/// known record list, never the live ring, and never pins ids, lines or
/// timestamps. With this on, live records are dropped at ring INGEST (the one
/// point every pane reads from) and every record [`push_record_for_test`]
/// feeds is canonicalised there, so the panes format canonical values without
/// a seam of their own: span ids (`id`, `parent`, a `handled_by` companion)
/// and signal / widget / effect ids become dense first-seen ordinals, `file` becomes
/// `<src>` and `line` 0, and `wall_time_ns` the record's ordinal × a fixed
/// step; `duration_ns` is kept (the fixture gives it). Turning it on empties
/// the ring; a `clear` restarts the numbering. `false` returns to the live
/// ring.
///
/// # Panics
///
/// Panics if no DevTools subscriber is installed (`install_devtools_with`).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn set_fixture_ring_for_test(on: bool) {
    let mut ring = current_subscriber_handle()
        .expect("set_fixture_ring_for_test: no DevTools subscriber installed")
        .lock()
        .expect("DevTools shared subscriber mutex poisoned");
    if on {
        // A fixture ring starts empty: whatever the live ring held is not the
        // fixture.
        ring.clear();
    }
    ring.canon = on.then(RecordCanon::default);
}

/// **A fixture record into the process ring (__test-support).** Takes
/// the same ingest path as a live record (canonicalised under
/// [`set_fixture_ring_for_test`], FIFO-evicting) and advances the
/// ring epoch so the DevTools window wakes to render it — the known event list
/// a data-bearing golden renders instead of the live ring.
///
/// # Panics
///
/// Panics if no DevTools subscriber is installed (`install_devtools_with`).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn push_record_for_test(record: TraceRecord) {
    current_subscriber_handle()
        .expect("push_record_for_test: no DevTools subscriber installed")
        .lock()
        .expect("DevTools shared subscriber mutex poisoned")
        .append_owned(record);
    RING_EPOCH.fetch_add(1, Ordering::Relaxed);
}

/// The canonicaliser [`set_fixture_ring_for_test`] installs: one first-seen
/// ordinal table per id space, and the count of records it has numbered.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Debug, Default)]
struct RecordCanon {
    spans: std::collections::HashMap<u64, u64>,
    signals: std::collections::HashMap<u64, u64>,
    widgets: std::collections::HashMap<u64, u64>,
    effects: std::collections::HashMap<u64, u64>,
    records: u64,
}

/// A canonical record's wall time is its ordinal × this step.
#[cfg(any(test, feature = "__test-support"))]
const CANONICAL_STEP_NS: u64 = 1_000;

#[cfg(any(test, feature = "__test-support"))]
impl RecordCanon {
    /// `raw`'s dense first-seen ordinal in `table` (from 1).
    fn ordinal(table: &mut std::collections::HashMap<u64, u64>, raw: u64) -> u64 {
        let next = table.len() as u64 + 1;
        *table.entry(raw).or_insert(next)
    }

    fn span(&mut self, id: openapp_trace::SpanId) -> openapp_trace::SpanId {
        let n = Self::ordinal(&mut self.spans, id.as_u64());
        openapp_trace::SpanId::__from_ordinal_for_test(
            std::num::NonZeroU64::new(n).expect("ordinals start at 1"),
        )
    }

    fn canonicalize(&mut self, mut record: TraceRecord) -> TraceRecord {
        record.id = record.id.map(|id| self.span(id));
        record.parent = record.parent.map(|id| self.span(id));
        self.records += 1;
        record.wall_time_ns = self.records * CANONICAL_STEP_NS;
        for (key, value) in &mut record.fields {
            match (key.as_str(), value) {
                ("file", value) => *value = OwnedFieldValue::Str("<src>".to_owned()),
                ("line", value) => *value = OwnedFieldValue::U64(0),
                // The `event::dispatch.handled_by` companion names the winning
                // `widget::handle` SPAN — the span table, so it still resolves.
                ("handled_by", OwnedFieldValue::U64(n)) => {
                    *n = Self::ordinal(&mut self.spans, *n);
                }
                ("signal", OwnedFieldValue::U64(n)) => {
                    *n = Self::ordinal(&mut self.signals, *n);
                }
                ("widget" | "widget_id", OwnedFieldValue::U64(n)) => {
                    *n = Self::ordinal(&mut self.widgets, *n);
                }
                ("effect_id", OwnedFieldValue::U64(n)) => {
                    *n = Self::ordinal(&mut self.effects, *n);
                }
                _ => {}
            }
        }
        record
    }
}

/// Clear the installed ring without recursively entering trace dispatch.
/// Returns false before DevTools has been installed.
pub(crate) fn clear_current_subscriber() -> bool {
    let Some(shared) = current_subscriber_handle() else {
        return false;
    };
    shared
        .lock()
        .expect("DevTools shared subscriber mutex poisoned")
        .clear();
    true
}

/// Run a closure with a borrow of the canonical [`DevToolsSubscriber`]
/// installed by [`super::install_devtools`].
///
/// Returns `Some(f(sub))` when the subscriber has been installed and
/// the mutex is acquirable; `None` when no install has run. Panics if
/// the mutex is poisoned (a panic inside an earlier `on_trace` or
/// inside an earlier `with_current_subscriber` closure is a
/// fatal-class condition).
///
/// # The DevTools panes' canonical read path
///
/// Production pane Widgets (EventLog,
/// FrameFlameGraph, SignalBacktrace) call this accessor inside their
/// `build()` / `paint()` bodies to materialize a snapshot of the
/// records they render. Each pane reads ONLY through this accessor —
/// preserving the no-feedback-loop rule (panes do not
/// subscribe to inspected widget state directly).
///
/// # The closure runs on a released lock
///
/// The caller closure runs against an **owned snapshot** of the subscriber,
/// taken while the shared `Mutex` is held and consumed only AFTER the lock is
/// released. So a trace emitted inside the closure — which re-enters
/// `ForwardingShim::on_trace` and re-locks this SAME mutex — no longer
/// deadlocks the main thread (the historical footgun: this accessor is reached
/// from the inspected window's overlay paint, where a future `span!`/`event!`
/// inside a pane closure would hang the app). The snapshot also keeps the live
/// ring's `Cell` un-aliased while such an emit mutates it. The snapshot
/// reflects the ring as of the call; a trace the closure emits lands in the
/// live ring but is not visible in that closure's own snapshot (read-your-own-
/// writes is neither needed nor promised for a read-only pane).
///
/// # Example
///
/// ```ignore
/// use openapp_devtools::{with_current_subscriber, panes::EventLog};
///
/// let snapshot = with_current_subscriber(|sub| {
///     EventLog
///         .entries(sub)
///         .iter()
///         .rev()
///         .take(200)
///         .map(|r| r.name.clone())
///         .collect::<Vec<_>>()
/// })
/// .unwrap_or_default();
/// ```
pub fn with_current_subscriber<R>(f: impl FnOnce(&DevToolsSubscriber) -> R) -> Option<R> {
    let handle = SHARED_SUBSCRIBER.get().copied()?;
    #[cfg(any(test, feature = "__test-support"))]
    RING_QUERIES.fetch_add(1, Ordering::Relaxed);
    // A5-16: snapshot UNDER the lock, then RELEASE the lock before running the
    // caller closure. Running `f` under the lock would deadlock the main thread
    // if the closure emits a trace (the `ForwardingShim` re-locks this same
    // mutex). The `guard` borrow ends at the end of this block; `f` never runs
    // while it is held.
    //
    // D-02: the copy is taken once per ring REVISION and shared by every read
    // until the ring changes — a resize frame reads the ring from dozens of
    // panes and measure calls, and copying up to `DEFAULT_CAPACITY` records
    // for each one was most of a frame. The cache borrow is released before
    // `f` runs, so a nested read inside `f` is fine.
    let snapshot = {
        let guard = handle
            .lock()
            .expect("DevTools shared subscriber mutex poisoned");
        let revision = guard.revision();
        cached_ring_snapshot(revision, &mut || guard.snapshot())
    };
    Some(f(&snapshot))
}

/// The ring copy cached for `revision`, or a fresh one from `take` — outside
/// [`with_current_subscriber`]'s generic body (tests/misc_12/conf_tls_outside_hot_patches.rs).
#[cfg_attr(debug_assertions, inline(never))]
fn cached_ring_snapshot(
    revision: RingRevision,
    take: &mut dyn FnMut() -> DevToolsSubscriber,
) -> Rc<DevToolsSubscriber> {
    RING_SNAPSHOT.with(|slot| {
        let mut slot = slot.borrow_mut();
        match slot.as_ref() {
            Some((cached, snapshot)) if *cached == revision => Rc::clone(snapshot),
            _ => {
                let snapshot = Rc::new(take());
                *slot = Some((revision, Rc::clone(&snapshot)));
                snapshot
            }
        }
    })
}

/// The identity of the ring's CONTENT: it changes on every append, fold
/// and reset, so two reads at the same revision see the same records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RingRevision {
    reset_generation: u64,
    mutation_revision: usize,
}

impl DevToolsSubscriber {
    fn revision(&self) -> RingRevision {
        RingRevision {
            reset_generation: self.reset_generation,
            mutation_revision: self.mutation_revision,
        }
    }
}

thread_local! {
    /// The last owned ring snapshot [`with_current_subscriber`] took,
    /// keyed by the revision it copies. Self-validating: a changed ring has a
    /// different revision and is copied afresh.
    static RING_SNAPSHOT: RefCell<Option<(RingRevision, Rc<DevToolsSubscriber>)>> =
        const { RefCell::new(None) };
}

/// The installed ring's current [`RingRevision`] (one lock, no copy),
/// or `None` before DevTools is installed.
fn current_ring_revision() -> Option<RingRevision> {
    let handle = SHARED_SUBSCRIBER.get().copied()?;
    let revision = handle
        .lock()
        .expect("DevTools shared subscriber mutex poisoned")
        .revision();
    Some(revision)
}

/// A value a pane derives from the ring, derived once per ring
/// revision and shared by the pane's measure closure and its paint.
///
/// A pane's size door (`fill_width_measure`) is called several times per node
/// per layout pass; deriving its rows there from the whole ring each call
/// (`HashMap`s over every record) made layout ~90% of a resize frame. With
/// this, a measure over an unchanged ring is one lock and a compare. Cloning
/// shares the cache (the measure closure keeps a clone).
pub(crate) struct RingDerived<T> {
    cell: Rc<RefCell<Option<Derived<T>>>>,
}

/// A derived value and the ring revision it was derived at.
type Derived<T> = (Option<RingRevision>, T);

impl<T> Clone for RingDerived<T> {
    fn clone(&self) -> Self {
        Self {
            cell: Rc::clone(&self.cell),
        }
    }
}

impl<T: Clone> RingDerived<T> {
    /// An empty cache (derives on first read).
    pub(crate) fn new() -> Self {
        Self {
            cell: Rc::new(RefCell::new(None)),
        }
    }

    /// The value for the ring as it is now: the cached one when the ring has
    /// not changed since it was derived, else `derive()`'s (then cached).
    /// The revision is read BEFORE deriving, so a ring that changes meanwhile
    /// only makes the next read derive again — never serves a stale value.
    pub(crate) fn get(&self, derive: impl FnOnce() -> T) -> T {
        let revision = current_ring_revision();
        if let Some((cached, value)) = self.cell.borrow().as_ref() {
            if *cached == revision {
                return value.clone();
            }
        }
        let value = derive();
        *self.cell.borrow_mut() = Some((revision, value.clone()));
        value
    }
}

impl<K: PartialEq + Clone, V: Clone> RingDerived<(K, V)> {
    /// [`Self::get`] for a value that also depends on a pane input `key` (a
    /// pin, the inspected window's signal owners): derived again when either
    /// the ring or `key` changed.
    pub(crate) fn get_keyed(&self, key: K, derive: impl FnOnce(&K) -> V) -> V {
        let revision = current_ring_revision();
        if let Some((cached, (cached_key, value))) = self.cell.borrow().as_ref() {
            if *cached == revision && *cached_key == key {
                return value.clone();
            }
        }
        let value = derive(&key);
        *self.cell.borrow_mut() = Some((revision, (key, value.clone())));
        value
    }
}

/// How many times [`with_current_subscriber`] has run a closure over
/// the ring (process-wide, monotonic). A witness reads it around layout passes
/// to pin that an unchanged ring is not re-queried per measure call.
#[cfg(any(test, feature = "__test-support"))]
static RING_QUERIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The ring-query count (see [`RING_QUERIES`]). Test-support only.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
#[must_use]
pub fn ring_query_count_for_test() -> usize {
    RING_QUERIES.load(Ordering::Relaxed)
}

/// Convenience accessor for the canonical "N events captured" surface
/// — returns the ring's current length, or `0` when no install has
/// run.
///
/// The DevTools window's status line derives the displayed count from
/// this accessor and re-derives it per paint.
#[must_use]
pub fn current_subscriber_len() -> usize {
    with_current_subscriber(|sub| sub.len()).unwrap_or(0)
}

/// Count of INSPECTED-APP events currently in the ring — the SAME
/// `UserEventsOnly` origin-complement projection the Event Log shows (an
/// attributed, inspected-origin, non-instrumentation `Event`).
///
/// This is what the chrome status line means by "events captured": the user's
/// app activity, NOT the inspector's own per-frame render bookkeeping
/// (`present` / `signal::flush` / `frame` / `paint::` / … — recorded in the
/// ring for the flame / dirty / repaint panes, but neither shown in the Event
/// Log nor counted here). [`current_subscriber_len`] remains the RAW ring size
/// (FIFO-capacity diagnostic); this is the human-facing "your app's events" tally
/// so the status number does not climb on DevTools-only interaction.
///
/// This is EXACTLY the number of rows the Event Log shows (before its
/// search filter): the one Event Log projection
/// (`event_log_view::visible_records`) with the same
/// pointer-motion and framework-signal choices. Reading it inside
/// a widget's paint tracks the setting, so the reader repaints when a toggle
/// flips.
#[must_use]
pub fn current_subscriber_inspected_event_count() -> usize {
    let devtools_window = crate::inner::window::devtools_opened_window_raw();
    let shown = crate::inner::event_log_view::event_log_shown();
    with_current_subscriber(|sub| {
        crate::inner::event_log_view::visible_records(sub, devtools_window, shown).count()
    })
    .unwrap_or(0)
}

/// Convert a borrowed [`Trace`] into the owned [`TraceRecord`] shape
/// the ring buffer stores.
///
/// `openapp_trace::TraceRecord` has no public `from_borrowed`
/// constructor (the `testing` feature exposes the type but the
/// conversion lives inside `test_subscriber.rs`). We re-implement the
/// conversion here so `DevToolsSubscriber` doesn't depend on the
/// `TestSubscriber` install machinery.
fn trace_to_owned_record(trace: &Trace<'_>) -> TraceRecord {
    use openapp_trace::{current_trace_origin, TraceKind};
    // P4.7c (Option B): stamp the EMITTING window onto every record at capture
    // time, read once from the ambient [`openapp_trace::TraceOriginScope`] the
    // widget runtime enters at the top of `tick` / `dispatch_event`. `0` when no
    // scope is active ("unattributed"). This is what lets the Event Log project
    // by ORIGIN window (the complement of the DevTools window) instead of the
    // retired framework-namespace denylist.
    let origin_window = current_trace_origin();
    match trace {
        Trace::SpanEnter {
            id,
            parent,
            name,
            fields,
            wall_time_ns,
        } => TraceRecord::new(TraceKind::SpanEnter, (*name).to_string())
            .with_id(Some(*id))
            .with_parent(*parent)
            .with_fields(fields.iter().map(|(k, v)| owned_field(k, v)).collect())
            .with_wall_time_ns(*wall_time_ns)
            .with_origin_window(origin_window),
        Trace::SpanExit { id, duration_ns } => TraceRecord::new(TraceKind::SpanExit, String::new())
            .with_id(Some(*id))
            .with_duration_ns(Some(*duration_ns))
            .with_origin_window(origin_window),
        Trace::Event {
            name,
            parent,
            fields,
            wall_time_ns,
        } => TraceRecord::new(TraceKind::Event, (*name).to_string())
            .with_parent(*parent)
            .with_fields(fields.iter().map(|(k, v)| owned_field(k, v)).collect())
            .with_wall_time_ns(*wall_time_ns)
            .with_origin_window(origin_window),
    }
}

/// Build one `(String, OwnedFieldValue)` field entry from a borrowed
/// `(key, FieldValue<'_>)` pair, applying secret
/// redaction inline. The redaction is the SINGLE point of enforcement
/// per binding contract #2 — every downstream consumer (the pane
/// Widgets included) sees the redacted form because
/// the redaction lands BEFORE the record reaches the ring.
///
/// Ordering matters: the owned value is materialized FIRST (so a
/// panicking `Debug` impl unwinds
/// before we touch the redaction layer), THEN the key-name allowlist
/// is applied. This preserves the build-then-push panic-atomicity
/// invariant — no half-redacted records reach the ring.
#[inline]
fn owned_field(
    k: &&'static str,
    v: &openapp_trace::FieldValue<'_>,
) -> (String, openapp_trace::OwnedFieldValue) {
    let key = (*k).to_string();
    let redacted = crate::inner::redact::RedactedFieldValue::from_borrowed(&key, v);
    (key, redacted.into_owned())
}

/// Composable filter for [`DevToolsSubscriber::query`]. Each variant
/// targets one of the canonical pane needs.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum TraceFilter<'a> {
    /// Match records whose `name == name`. Trace names are
    /// `&'static str`; the filter accepts a borrowed
    /// `&str` so callers can pass either a literal or an owned `String`.
    /// Used by every pane (frame flame → `frame`, dirty diff →
    /// `widget::paint` / `layout::commit` / `signal::set`, etc.; the ring
    /// captures spans BY NAME, so the `layout::solve` /
    /// `layout::commit` span names flow in unchanged — no filter edit here).
    ByName(&'a str),
    /// Match records whose parent chain (transitively walked) contains
    /// `ancestor`. The walk uses the SAME ring's `SpanEnter` records
    /// to resolve parent links; events whose parent is None never
    /// match.
    ByParentChain(openapp_trace::SpanId),
    /// Match `signal::set` events whose `signal_id` field equals
    /// `signal_id`. Used by the Signal Backtrace pane.
    BySignalId(u64),
    /// Match records of the requested kind. Used internally by pane
    /// helpers; exposed here so consumers can compose filters in
    /// custom audit tools.
    OfKind(openapp_trace::TraceKind),
    /// Match `Event` records only (no spans). Equivalent to
    /// `OfKind(TraceKind::Event)` but named separately because the
    /// Event Log pane is the canonical consumer.
    EventKindsOnly,
    /// Match user-meaningful APP `Event` records only — every `TraceKind::Event`
    /// whose [`origin_window`](openapp_trace::TraceRecord::origin_window) is the
    /// COMPLEMENT of the DevTools window: an attributed (`origin_window != 0`)
    /// record emitted by ANY window OTHER than the DevTools window itself.
    ///
    /// # Origin attribution, not a name denylist
    ///
    /// The Event Log surfaces the events the INSPECTED app(s) produced and
    /// excludes the DevTools window's own self-records. Records carry their
    /// emitting window id ([`TraceRecord::origin_window`](openapp_trace::TraceRecord::origin_window),
    /// stamped at capture time via the widget runtime's [`TraceOriginScope`](openapp_trace::TraceOriginScope)),
    /// so the projection keys on ORIGIN — admit every `Event` whose origin is a
    /// real, non-DevTools window — rather than the retired framework-namespace
    /// denylist. This is N-window-general: it admits the events of EVERY
    /// inspected window, not one hard-coded MAIN.
    ///
    /// The match is `record.kind == Event && record.origin_window !=
    /// devtools_window && record.origin_window != 0`. An `origin_window` of `0`
    /// ("unattributed" — emitted outside any [`TraceOriginScope`](openapp_trace::TraceOriginScope))
    /// is EXCLUDED so a stray background-marshalled emit cannot leak in; an
    /// inspected app's events always fire inside the runtime's per-frame /
    /// per-dispatch origin scope, so they carry a real (non-zero) origin.
    #[non_exhaustive]
    UserEventsOnly {
        /// Raw id of the DevTools window (`window.raw().get()`) whose own
        /// self-records are excluded. The complement (every OTHER attributed
        /// window) is admitted. `0` is never a real window (winit `WindowId`
        /// raw is `NonZeroU64`), so a caller with no DevTools window open yet
        /// passes `0` and the filter then admits every attributed Event.
        devtools_window: u64,
    },
}

/// The PER-FRAME render-pipeline namespace prefixes — the records the framework
/// emits on EVERY frame regardless of whether the inspected app did anything.
///
/// This is the WAKE-TRIGGER exclusion set, a DISTINCT concern from the EventLog
/// readability projection [`TraceFilter::UserEventsOnly`] (which is about what a
/// developer wants to READ in the Event Log — now an ORIGIN-window complement
/// test, no longer a name denylist). The two are unrelated and
/// kept separate ON PURPOSE: this set gates the per-quiescence DevTools-window
/// WAKE, by trace NAME, so an idle inspected app does not re-arm the repaint;
/// the Event Log projection gates VISIBILITY, by emitting WINDOW, so a record's
/// origin (not its name) decides whether it is the inspected app's or the
/// DevTools window's own. A real `runtime::dispatch_event` is genuine
/// inspected-app input activity, so it must remain a WAKE TRIGGER (absent from
/// this set) to refresh the HitTest / HitTestReplay panes; a real dispatch never
/// fires during an input-less idle frame, so keeping it a trigger does not
/// reopen the loop. The wake set adds the per-frame reactive-recompute companions
/// (`effect::` / `derived::` / `rebuild::`) that run every frame as part of the
/// render pipeline — they would re-arm the loop just like `signal::flush`.
///
/// Membership rationale (the loop-forming records, confirmed against the
/// producer sites the idle spurious frame emits — AND verified LIVE by sampling
/// every `on_trace` name while the DevTools window was open + idle):
/// `signal::flush` (`openapp-signals/src/runtime.rs:179`, per window per frame),
/// `frame` (`openapp-widget/src/runtime.rs:9510`) / `frame::complete` (`:8383`),
/// `accesskit::publish` (`:9830`), the `widget::` / `paint::` / `layout::`
/// paint/layout spans, the `present::pass` softbuffer-present span
/// (`openapp-platform/src/app.rs:1081` — emitted once per drawn frame OUTSIDE
/// the per-window scope, so it is unattributed; it MUST be excluded or it
/// re-arms the wake every present and pins the DevTools-open window in a
/// `ControlFlow::Poll` busy-loop), the `scroll_area::` scroll-bookkeeping span,
/// and the
/// per-frame reactive-recompute companions `effect::` / `derived::` /
/// `rebuild::` (the `rebuild::pass` span entered every frame in `Runtime::tick`
/// at `openapp-widget/src/runtime.rs:9720` — the live measurement caught
/// `rebuild::pass` as the SOLE remaining trigger leaking through an earlier
/// draft of this list and re-arming the ~185fps wake; it is now excluded). NONE
/// of these carries inspected-app SEMANTICS; they are pure render bookkeeping, so
/// they are recorded into the ring (the flame/dirty/repaint panes render them)
/// but do NOT advance the wake epoch.
///
/// Deliberately ABSENT (so they DO advance the wake epoch — genuine activity):
/// `signal::set` (user state change), `runtime::*` (real input dispatch /
/// `mark_paint_dirty` from a real hover/press), `event::*` (real event
/// dispatch), and every app subsystem (`popup` / `dialog` / `drag` / `caret` /
/// `ime` / `blink` / `hot_reload` / custom).
const PER_FRAME_RENDER_PIPELINE_NAMESPACES: [&str; 16] = [
    "signal::flush",
    "frame",
    "accesskit::",
    "widget::",
    "paint::",
    "layout::",
    // D-04 — the per-frame `present` EVENT (openapp-platform `app.rs` /
    // `run_synthetic.rs`, one per drawn frame) and the `present::pass` span.
    "present",
    "scroll_area::",
    "effect::",
    "derived::",
    "rebuild::",
    // Emitted by about_to_wait after reading the ring epoch. Treating the
    // decision diagnostic as new activity would re-arm every idle poll.
    "wake::next",
    // D-04 audit — the remaining records the framework emits per frame or per
    // timer tick while the app does nothing: one `animation::tick` per running
    // animation per frame (its `signal::set` stays), the FPS overlay's
    // per-frame reading, the caret blink, and the scroll viewport's
    // content-size commit (layout bookkeeping, like `layout::`).
    "animation::tick",
    "fps_overlay::",
    "blink::",
    "scroll_viewport::",
];

/// `true` iff this trace record represents GENUINE inspected-app activity that
/// should WAKE the idle DevTools window (advance the activity epoch), as opposed
/// to per-frame render-pipeline instrumentation that the DevTools-driven repaint
/// itself manufactures.
///
/// The wake epoch advances IFF this returns `true`. Only `Event`-kind records
/// and `SpanEnter`-kind records carry a meaningful name to classify;
/// `SpanExit` carries no name (its `name` is empty per
/// [`trace_to_owned_record`]) and is never a standalone trigger — it always
/// pairs with a `SpanEnter` whose name was already classified, so a bare
/// `SpanExit` does not advance the epoch.
///
/// See [`PER_FRAME_RENDER_PIPELINE_NAMESPACES`] for the exclusion set + the
/// loop-breaking rationale, and the [`RING_EPOCH`] rustdoc for the control
/// experiment that proves the inspected app does not self-churn (so gating to
/// non-instrumentation records is sufficient to reach a fully idle window).
fn is_wake_trigger_record(trace: &Trace<'_>) -> bool {
    let name = match trace {
        Trace::Event { name, .. } => *name,
        Trace::SpanEnter { name, .. } => *name,
        // A `SpanExit` carries no name; the matching `SpanEnter` already
        // classified the span, so an exit never independently triggers a wake.
        Trace::SpanExit { .. } => return false,
    };
    !is_render_pipeline_instrumentation_name(name)
}

/// `true` iff `name` is a per-frame render-pipeline instrumentation span/event
/// (see [`PER_FRAME_RENDER_PIPELINE_NAMESPACES`]) — pure render bookkeeping with
/// no inspected-app semantics.
///
/// The SINGLE classifier shared by two consumers, so "instrumentation" means the
/// same thing in both: [`is_wake_trigger_record`] (instrumentation does NOT
/// advance the wake epoch — it would re-arm the idle loop) and the
/// [`TraceFilter::UserEventsOnly`] Event Log projection (instrumentation is
/// recorded in the ring for the flame / dirty / repaint panes but is NOT shown
/// in the human-facing Event Log). One list, one meaning — a record that does
/// not wake the inspector also does not clutter its Event Log.
///
/// An entry ending in `::` is a namespace prefix; any other entry names one
/// record and its own sub-records (`present` matches `present` and
/// `present::pass`, `signal::flush` matches `signal::flush.counts`, `frame`
/// matches `frame::complete`) — never a mere text prefix (`frame` does not
/// match `frameworks::x`).
pub(crate) fn is_render_pipeline_instrumentation_name(name: &str) -> bool {
    PER_FRAME_RENDER_PIPELINE_NAMESPACES.iter().any(|ns| {
        if ns.ends_with("::") {
            return name.starts_with(ns);
        }
        name.strip_prefix(ns)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("::") || rest.starts_with('.'))
    })
}

impl<'a> TraceFilter<'a> {
    pub(crate) fn matches(&self, record: &TraceRecord) -> bool {
        use openapp_trace::{OwnedFieldValue, TraceKind};
        match self {
            TraceFilter::ByName(name) => record.name == *name,
            TraceFilter::ByParentChain(_) => {
                // Walked externally; this filter variant is a no-op at
                // the per-record level — the pane that uses it walks
                // the ring twice (once for SpanEnter records, once for
                // attribution). Documented limitation: `query` with
                // `ByParentChain` returns the trivial "parent IS set"
                // filter; callers wanting full ancestry resolution
                // should compose via `parent_chain_for` helpers in
                // `super::panes`. Kept for API symmetry with the
                // canonical filter set.
                record.parent.is_some()
            }
            TraceFilter::BySignalId(target) => {
                if record.name != "signal::set" {
                    return false;
                }
                // P4.4.5 / F9: match the §15.3:5921 contract key `signal`
                // (reconciled from the drifted `signal_id`).
                record.fields.iter().any(|(k, v)| {
                    k == "signal" && matches!(v, OwnedFieldValue::U64(n) if *n == *target)
                })
            }
            TraceFilter::OfKind(want) => record.kind == *want,
            TraceFilter::EventKindsOnly => record.kind == TraceKind::Event,
            TraceFilter::UserEventsOnly { devtools_window } => {
                // P4.7c (Option B): the ORIGIN-window complement. Admit an
                // `Event` iff it was emitted by some window OTHER than the
                // DevTools window AND it carries a real (attributed) origin.
                // `origin_window == 0` is "unattributed" (emitted outside any
                // `TraceOriginScope`) and is excluded so a stray emit cannot
                // leak in.
                //
                // ALSO exclude per-frame render-pipeline instrumentation
                // (`frame` / `paint::` / `layout::` / `present` /
                // `accesskit::publish` / `signal::flush` …): it is genuine
                // inspected-window activity by origin, but it is render
                // bookkeeping, not app-meaningful events. The Event Log shows
                // ACTIVITY (input dispatch, `signal::set`, popup / dialog / drag
                // …); the flame / dirty / repaint panes render the instrumentation
                // from the ring. Same classifier as the wake-trigger gate.
                record.kind == TraceKind::Event
                    && record.origin_window.raw() != *devtools_window
                    && record.origin_window.raw() != 0
                    && !is_render_pipeline_instrumentation_name(&record.name)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_trace::{set_subscriber, Subscriber};

    /// A ring-derived value is derived once per ring revision: reads
    /// over an unchanged ring reuse it, and any append, fold or reset (even a
    /// reset refilled to the same length) derives it again, so caching never
    /// serves a pane stale rows.
    #[test]
    fn ring_derived_rederives_exactly_when_the_ring_changes() {
        let _shim = install_shared_subscriber(DevToolsSubscriber::DEFAULT_CAPACITY);
        let shared = current_subscriber_handle().expect("shared subscriber installed");
        let emit = |name: &'static str| {
            shared.lock().expect("ring").on_trace(Trace::Event {
                name,
                parent: None,
                fields: &[],
                wall_time_ns: 1,
            });
        };
        let derived = RingDerived::<usize>::new();
        let derivations = Cell::new(0);
        let read = || {
            derived.get(|| {
                derivations.set(derivations.get() + 1);
                with_current_subscriber(DevToolsSubscriber::len).expect("installed")
            })
        };
        let base = read();
        assert_eq!(
            (read(), read(), derivations.get()),
            (base, base, 1),
            "unchanged ring: one derivation"
        );
        emit("d02.append");
        assert_eq!(
            (read(), derivations.get()),
            (base + 1, 2),
            "an append re-derives"
        );
        assert_eq!((read(), derivations.get()), (base + 1, 2));
        shared.lock().expect("ring").clear();
        for _ in 0..=base {
            emit("d02.refill");
        }
        assert_eq!(
            (read(), derivations.get()),
            (base + 1, 3),
            "a reset refilled to the same length still re-derives"
        );
    }

    #[test]
    fn clear_preserves_capacity_and_notifies_same_length_refill() {
        let mut sub = DevToolsSubscriber::with_capacity(3);
        let emit = |sub: &mut DevToolsSubscriber, i| {
            sub.on_trace(Trace::Event {
                name: "test.clear",
                parent: None,
                fields: &[],
                wall_time_ns: i,
            })
        };
        for i in 0..5 {
            emit(&mut sub, i);
        }
        assert_eq!(sub.len(), 3);
        let before = sub.reset_generation();
        sub.clear();
        assert_eq!(sub.capacity(), 3);
        assert_eq!(sub.len(), 0);
        assert_ne!(sub.reset_generation(), before);
        for i in 10..14 {
            emit(&mut sub, i);
        }
        assert_eq!(
            sub.records().map(|r| r.wall_time_ns).collect::<Vec<_>>(),
            vec![11, 12, 13]
        );
        assert_ne!(
            sub.reset_generation(),
            before,
            "same-length refill retains reset identity"
        );
    }

    /// The ring, its snapshots and the activity log hold one copy of a record,
    /// so taking a snapshot copies no record; and folding another pointer move
    /// into the newest record leaves a snapshot taken before it as it was.
    #[test]
    fn a_snapshot_shares_its_records_and_never_sees_a_later_fold() {
        let mut sub = DevToolsSubscriber::with_capacity(4);
        let push = |sub: &mut DevToolsSubscriber| {
            sub.on_trace(Trace::Event {
                name: DISPATCH_EVENT_NAME,
                parent: None,
                fields: &[
                    ("event_kind", FieldValue::Str(COALESCED_EVENT_KIND)),
                    ("window_id", FieldValue::U64(1)),
                ],
                wall_time_ns: 1,
            });
        };
        let moves = |sub: &DevToolsSubscriber| {
            let count = |record: &TraceRecord| {
                let folded = record.fields.iter().find(|(k, _)| k == COALESCED_FIELD);
                folded.map(|(_, moves)| moves.clone())
            };
            (
                count(&sub.ring_slice()[0]),
                count(sub.activity_record_at(0).expect("the log keeps it")),
            )
        };
        push(&mut sub);
        let before = sub.snapshot();
        assert!(Arc::ptr_eq(&before.ring_slice()[0], &sub.ring_slice()[0]));
        assert!(std::ptr::eq(
            before.activity_record_at(0).expect("the log keeps it"),
            before.ring_slice()[0].as_ref()
        ));

        push(&mut sub);
        push(&mut sub);
        assert_eq!((sub.len(), before.len()), (1, 1), "both moves folded");
        assert_eq!(moves(&before), (None, None));
        let three = Some(OwnedFieldValue::U64(3));
        assert_eq!(moves(&sub), (three.clone(), three));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber FIFO eviction at capacity drops oldest record
    #[test]
    fn fifo_evicts_oldest_at_capacity() {
        let mut sub = DevToolsSubscriber::with_capacity(3);
        // Use the public Subscriber::on_trace path so we exercise the
        // production eviction codepath.
        for i in 0_u64..5 {
            let fields: [openapp_trace::Field<'_>; 1] = [("i", openapp_trace::FieldValue::U64(i))];
            sub.on_trace(Trace::Event {
                name: "test",
                parent: None,
                fields: &fields,
                wall_time_ns: i,
            });
        }
        assert_eq!(sub.len(), 3, "ring must clamp at capacity 3");
        // After 5 pushes the oldest (i=0,1) are evicted; remaining are i=2,3,4.
        let walls: Vec<u64> = sub.records().map(|r| r.wall_time_ns).collect();
        assert_eq!(walls, vec![2, 3, 4], "FIFO order — oldest evicted first");
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsSubscriber::with_capacity(0) panics with descriptive message per framework-quality-value-4
    #[test]
    #[should_panic(expected = "capacity must be > 0")]
    fn with_capacity_zero_panics_descriptively() {
        let _ = DevToolsSubscriber::with_capacity(0);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=TraceFilter::BySignalId matches signal::set events with matching signal_id field
    #[test]
    fn filter_by_signal_id_matches_only_signal_set() {
        let mut sub = DevToolsSubscriber::with_capacity(10);
        // P4.4.5 / F9: §15.3:5921 contract key `signal`.
        let fields_match: [openapp_trace::Field<'_>; 1] =
            [("signal", openapp_trace::FieldValue::U64(42))];
        let fields_other: [openapp_trace::Field<'_>; 1] =
            [("signal", openapp_trace::FieldValue::U64(43))];
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &fields_match,
            wall_time_ns: 1,
        });
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &fields_other,
            wall_time_ns: 2,
        });
        sub.on_trace(Trace::Event {
            name: "frame",
            parent: None,
            fields: &fields_match,
            wall_time_ns: 3,
        });
        let hits: Vec<_> = sub.query(TraceFilter::BySignalId(42)).collect();
        assert_eq!(hits.len(), 1, "exactly one signal::set with id=42");
        assert_eq!(hits[0].wall_time_ns, 1);
    }

    // Defends the install path — used by `install_subscriber` in window.rs.
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=DevToolsSubscriber is Subscriber + Send so it installs into the AtomicPtr-backed slot
    #[test]
    fn devtools_subscriber_is_object_safe() {
        let _b: Box<dyn Subscriber + Send> = Box::new(DevToolsSubscriber::new());
        // Also defend against accidental Drop semantics shifts:
        let _ = set_subscriber as fn(Box<dyn Subscriber + Send>) -> _;
    }

    // P4.7c (Option B) + live-debug fix #3 — TraceFilter::UserEventsOnly is the
    // ORIGIN-window complement (not a framework-namespace denylist) AND-NOT the
    // per-frame render-pipeline instrumentation (the unified classifier shared
    // with the wake-trigger gate). It admits an `Event` iff the EMITTING window
    // is some window OTHER than the DevTools window, the record carries a real
    // (non-zero) origin, AND the name is not render-pipeline instrumentation; it
    // rejects spans, the DevTools window's own records, unattributed (origin == 0)
    // records, and instrumentation (e.g. an inspected-origin `widget::paint`).
    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=TraceFilter::UserEventsOnly admits attributed non-DevTools-window ACTIVITY Events by origin and rejects spans, DevTools-window self-records, unattributed records, and render-pipeline instrumentation (inspected-origin widget::paint)
    #[test]
    fn user_events_only_is_origin_window_complement() {
        use openapp_trace::TraceOriginScope;

        const DEVTOOLS_WINDOW: u64 = 7;
        const INSPECTED_A: u64 = 2;
        const INSPECTED_B: u64 = 3;

        let mut sub = DevToolsSubscriber::with_capacity(20);

        // An inspected window's event (genuine app activity → admitted).
        {
            let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(INSPECTED_A));
            sub.on_trace(Trace::Event {
                name: "signal::set",
                parent: None,
                fields: &[],
                wall_time_ns: 1,
            });
            // An inspected `widget::paint` Event — its ORIGIN is admissible, but
            // it is per-frame render-pipeline INSTRUMENTATION, so the combined
            // contract (origin-complement AND-NOT instrumentation, sharing the
            // unified `is_render_pipeline_instrumentation_name` classifier with
            // the wake-trigger gate) EXCLUDES it. Proves the readability cut is
            // applied even for an inspected origin (not just by-origin).
            sub.on_trace(Trace::Event {
                name: "widget::paint",
                parent: None,
                fields: &[],
                wall_time_ns: 2,
            });
        }
        // A SECOND inspected window — proves the complement (N-window general),
        // not a hard-coded single inspected id.
        {
            let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(INSPECTED_B));
            sub.on_trace(Trace::Event {
                name: "popup::open",
                parent: None,
                fields: &[],
                wall_time_ns: 3,
            });
        }
        // The DevTools window's OWN event — must be excluded.
        {
            let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(DEVTOOLS_WINDOW));
            sub.on_trace(Trace::Event {
                name: "signal::set",
                parent: None,
                fields: &[],
                wall_time_ns: 4,
            });
        }
        // An unattributed event (no scope, origin == 0) — must be excluded.
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[],
            wall_time_ns: 5,
        });
        // A span from an inspected window — must be excluded (events only).
        {
            let _o = TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(INSPECTED_A));
            let span_id = openapp_trace::__alloc_span_id();
            sub.on_trace(Trace::SpanEnter {
                id: span_id,
                parent: None,
                name: "popup::open",
                fields: &[],
                wall_time_ns: 6,
            });
            sub.on_trace(Trace::SpanExit {
                id: span_id,
                duration_ns: 100,
            });
        }

        let admitted: Vec<u64> = sub
            .query(TraceFilter::UserEventsOnly {
                devtools_window: DEVTOOLS_WINDOW,
            })
            .map(|r| r.wall_time_ns)
            .collect();
        assert_eq!(
            admitted,
            vec![1, 3],
            "UserEventsOnly admits both inspected windows' ACTIVITY Events \
             (signal::set @1, popup::open @3) by origin, and excludes: the \
             inspected `widget::paint` @2 (render-pipeline instrumentation, by \
             the unified classifier), the DevTools window's own record @4, the \
             unattributed record @5, and the span @6"
        );
    }
}
