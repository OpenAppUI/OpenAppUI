//! In-memory `TestSubscriber` for downstream test suites.
//!
//! Gated behind the `testing` feature. Records every trace event into an
//! owned `Vec<TraceRecord>` with query helpers.
//!
//! Architecture: `TestSubscriber` holds an `Arc<Mutex<Vec<TraceRecord>>>`
//! buffer. The Subscriber implementation lives on a thin
//! `TestSubscriberInner` wrapper that holds the same `Arc` so the
//! `InstalledTestSubscriber` RAII guard can borrow the records back out
//! after the inner subscriber has been moved into the global slot.
//!
//! The `Mutex` is not contended under normal test usage (emission is
//! single-threaded). The reason it's a `Mutex` rather than
//! a `RefCell` is the `Subscriber: Send` bound — the global slot stores
//! `Box<dyn Subscriber + Send>`, so the inner state must be `Send`, and
//! `RefCell` is `!Send`.

use std::sync::{Arc, Mutex};

use crate::owned::{OwnedFieldValue, TraceKind, TraceRecord};
use crate::span::SpanId;
use crate::subscriber::{set_subscriber, Subscriber};
use crate::trace::Trace;

/// In-memory subscriber that records every trace event into a
/// `Vec<TraceRecord>` for test inspection. Drop-in for the global
/// subscriber slot.
///
/// Construct one via [`TestSubscriber::install`]; that method returns an
/// [`InstalledTestSubscriber`] RAII guard which restores the prior
/// subscriber on drop.
pub struct TestSubscriber {
    records: Arc<Mutex<Vec<TraceRecord>>>,
}

/// The actual `Subscriber` impl. Holds an `Arc` to the same buffer the
/// outer `TestSubscriber` guards.
struct TestSubscriberInner {
    records: Arc<Mutex<Vec<TraceRecord>>>,
}

impl Subscriber for TestSubscriberInner {
    fn on_trace(&mut self, trace: Trace<'_>) {
        let owned = TraceRecord::from_borrowed(&trace);
        // Mutex poison is treated as a hard failure — the test process is
        // already in a bad state if a previous `on_trace` panicked.
        if let Ok(mut buf) = self.records.lock() {
            buf.push(owned);
        }
    }
}

impl TestSubscriber {
    /// Install as the global subscriber. Returns the previous subscriber
    /// (typically `None` at test start), wrapped in an
    /// [`InstalledTestSubscriber`] guard that restores it on drop.
    pub fn install() -> InstalledTestSubscriber {
        let records = Arc::new(Mutex::new(Vec::new()));
        let inner = TestSubscriberInner {
            records: Arc::clone(&records),
        };
        let prev = set_subscriber(Box::new(inner));
        InstalledTestSubscriber {
            subscriber: TestSubscriber { records },
            prev: Some(prev),
        }
    }

    /// Drain all records captured so far, leaving the buffer empty. Useful
    /// for "set up state, drain to ignore setup events, exercise behavior,
    /// inspect new events" patterns.
    pub fn drain(&mut self) -> Vec<TraceRecord> {
        let mut buf = self.records.lock().expect("records mutex poisoned");
        std::mem::take(&mut *buf)
    }

    /// Snapshot all records without draining. The returned `Vec` is a
    /// clone — to avoid holding the mutex across the borrow, this returns
    /// owned data instead of `&[TraceRecord]`.
    ///
    /// (A `&[TraceRecord]` return would be the natural shape, but storing the buffer
    /// behind a mutex requires returning a clone. Subscribers ARE
    /// `&mut self` per the trait, but the inner `Mutex` exists to
    /// satisfy `Send`, not for cross-thread access. The clone is cheap
    /// for typical test sizes.)
    #[must_use]
    pub fn records(&self) -> Vec<TraceRecord> {
        let buf = self.records.lock().expect("records mutex poisoned");
        buf.clone()
    }

    /// Number of records (spans-enter + spans-exit + events) with the
    /// given name.
    #[must_use]
    pub fn count_named(&self, name: &str) -> usize {
        let buf = self.records.lock().expect("records mutex poisoned");
        buf.iter().filter(|r| r.name == name).count()
    }

    /// Number of unique span ids whose name equals `name` (each span
    /// counted once — the `SpanEnter` record carries the name).
    #[must_use]
    pub fn count_spans_named(&self, name: &str) -> usize {
        let buf = self.records.lock().expect("records mutex poisoned");
        buf.iter()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == name)
            .count()
    }

    /// Number of `Event` records with the given name.
    #[must_use]
    pub fn count_events_named(&self, name: &str) -> usize {
        let buf = self.records.lock().expect("records mutex poisoned");
        buf.iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == name)
            .count()
    }

    /// All records matching `name` AND containing all the given field
    /// constraints. Returns owned clones to avoid holding the mutex
    /// across the borrow.
    #[must_use]
    pub fn find(
        &self,
        name: &str,
        field_constraints: &[(&str, OwnedFieldValue)],
    ) -> Vec<TraceRecord> {
        let buf = self.records.lock().expect("records mutex poisoned");
        buf.iter()
            .filter(|r| r.name == name)
            .filter(|r| {
                field_constraints.iter().all(|(k, want)| {
                    r.fields
                        .iter()
                        .any(|(have_k, have_v)| have_k == k && have_v == want)
                })
            })
            .cloned()
            .collect()
    }

    /// Walk the parent chain from a given `SpanId` up to its root.
    /// Returns the chain in inner-to-outer order (the given span first,
    /// then its parent, then its grandparent, etc.). Returns owned
    /// clones.
    #[must_use]
    pub fn parent_chain(&self, id: SpanId) -> Vec<TraceRecord> {
        let buf = self.records.lock().expect("records mutex poisoned");
        let mut chain = Vec::new();
        let mut current = Some(id);
        while let Some(want) = current {
            // Find the SpanEnter for `want`. If absent, stop.
            let entry = buf
                .iter()
                .find(|r| r.kind == TraceKind::SpanEnter && r.id == Some(want));
            match entry {
                Some(e) => {
                    chain.push(e.clone());
                    current = e.parent;
                }
                None => break,
            }
        }
        chain
    }

    /// All `SpanEnter` records whose `parent` is the given `SpanId`.
    #[must_use]
    pub fn children_of(&self, parent: SpanId) -> Vec<TraceRecord> {
        let buf = self.records.lock().expect("records mutex poisoned");
        buf.iter()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.parent == Some(parent))
            .cloned()
            .collect()
    }

    /// True if span `ancestor` is on `descendant`'s parent chain.
    #[must_use]
    pub fn is_ancestor(&self, ancestor: SpanId, descendant: SpanId) -> bool {
        let chain = self.parent_chain(descendant);
        chain.iter().any(|r| r.id == Some(ancestor))
    }

    /// Total record count.
    #[must_use]
    pub fn len(&self) -> usize {
        let buf = self.records.lock().expect("records mutex poisoned");
        buf.len()
    }

    /// True iff [`Self::len`] is 0.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// RAII guard returned by [`TestSubscriber::install`]. On drop, restores
/// the previous subscriber. Test authors hold one of these for the
/// duration of the test.
#[must_use = "Dropping this tracing owner removes or restores its subscriber; retain it for the tracing session"]
pub struct InstalledTestSubscriber {
    subscriber: TestSubscriber,
    /// Previous global slot contents. Wrapped in `Option` so `Drop` can
    /// `take()` it (the `Box<dyn Subscriber + Send>` itself is not
    /// `Clone`).
    prev: Option<Option<Box<dyn Subscriber + Send>>>,
}

impl InstalledTestSubscriber {
    /// Borrow the underlying [`TestSubscriber`] for query.
    #[must_use]
    pub fn subscriber(&self) -> &TestSubscriber {
        &self.subscriber
    }

    /// Mutably borrow the underlying [`TestSubscriber`] (used for
    /// [`TestSubscriber::drain`]).
    #[must_use]
    pub fn subscriber_mut(&mut self) -> &mut TestSubscriber {
        &mut self.subscriber
    }
}

/// # Thread-affinity contract
///
/// This `Drop` restores the prior slot state (via `set_subscriber` or
/// `clear_subscriber`). Per the openapp-trace thread-affinity contract (see
/// `subscriber.rs` module-top), both must be called on the same thread
/// as `dispatch`. **The drop must therefore run on the install
/// thread.** Tests that hold an `InstalledTestSubscriber` across thread
/// boundaries (via `std::thread::spawn` or thread-local `lazy_static`)
/// will trigger the owner-thread panic (unconditional — debug
/// AND release). If you need cross-thread test setup, install the
/// subscriber from inside the test thread.
impl Drop for InstalledTestSubscriber {
    fn drop(&mut self) {
        // Restore the previous slot state exactly (ARCH §15.2.1: "On
        // drop, restores the previous subscriber"). Audit-fix
        // 2026-06-10: when there was NO prior subscriber, restore the
        // genuinely-EMPTY slot via `clear_subscriber` — `is_active()`
        // returns to false and later emits in this process take the
        // ~3ns no-subscriber branch again. (Before `clear_subscriber`
        // existed this arm leaked an inert no-op subscriber, leaving
        // `is_active()` true for the rest of the process and shifting
        // every later emit onto the full dispatch path.)
        let prev = self.prev.take().unwrap_or(None);
        if let Some(prev_sub) = prev {
            // Re-install the prior subscriber. The currently-installed
            // (our TestSubscriberInner) is returned and dropped here.
            let _ = set_subscriber(prev_sub);
        } else {
            // No prior subscriber: return the slot to empty. Our
            // TestSubscriberInner is returned and dropped here.
            let _ = crate::subscriber::clear_subscriber();
        }
    }
}
