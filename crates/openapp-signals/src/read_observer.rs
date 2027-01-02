//! Borrowed read tracking for host-owned synchronous queries.
use crate::{
    graph::{ComputationKey, ScopeKey, SignalKey},
    runtime::{assert_main_thread, with_runtime},
};
use slotmap::Key;
use std::{
    collections::{HashMap, HashSet},
    marker::PhantomData,
    rc::Rc,
};

/// Recorded attribution for one host-owned synchronous query. This immutable
/// diagnostic snapshot neither runs the query nor acknowledges its work; use
/// its sites and owner to locate the native lifetime that must serve or retire it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadObserverSnapshot {
    /// Thread-local observer identity, stable for this observer's lifetime.
    pub id: u64,
    /// Reactive lifetime in which this observer was created.
    pub scope: crate::ScopeId,
    /// Last known native subscription owner, when attribution was available.
    pub owner: Option<u64>,
    /// Source site that created this observer.
    pub created_at: &'static std::panic::Location<'static>,
    /// Source site of the most recent tracked query, if one ran.
    pub last_query_at: Option<&'static std::panic::Location<'static>>,
    /// Current invalidation revision, including writes during a query.
    pub revision: u64,
    /// Highest revision actually acknowledged by the owning host.
    pub served: u64,
    /// Current number of recorded dependencies; values are never read here.
    pub dependency_count: usize,
    /// Invalidating source identities and their recorded mint sites.
    pub dirty_sources: Vec<(
        crate::SignalId,
        Option<&'static std::panic::Location<'static>>,
    )>,
}

// The umbrella does not export the observer snapshot: its impl stays off the
// documented surface so no public API line names a type no app can name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for ReadObserverSnapshot {}

pub(crate) struct ObserverCell {
    scope: ScopeKey,
    owner: Option<u64>,
    created_at: &'static std::panic::Location<'static>,
    last_query_at: Option<&'static std::panic::Location<'static>>,
    deps: HashSet<SignalKey>,
    revision: u64,
    served: u64,
    dirty_sources: HashSet<SignalKey>,
    epoch: u64,
}
#[derive(Default)]
pub(crate) struct Observers {
    cells: HashMap<u64, ObserverCell>,
    reverse: HashMap<SignalKey, HashSet<u64>>,
    stack: Vec<(u64, usize, u64)>,
    next: u64,
}
impl Observers {
    /// Whether the topmost observer on the stack is live-tracking reads at
    /// `depth` — the current tracking-stack frame matches `depth` AND its cell
    /// is still on its recorded epoch (a disposed/re-entered observer whose
    /// epoch advanced no longer tracks). Read by the synchronous auto-tracking
    /// query so a borrowed read only subscribes while a matching observer frame
    /// is genuinely active.
    pub(crate) fn is_tracking(&self, depth: usize) -> bool {
        self.stack.last().is_some_and(|&(id, expected, epoch)| {
            depth == expected && self.cells.get(&id).is_some_and(|cell| cell.epoch == epoch)
        })
    }

    /// Record a read only for the current observer depth and live tracking epoch.
    pub(crate) fn record(&mut self, signal: SignalKey, depth: usize) {
        let Some(&(id, expected, epoch)) = self.stack.last() else {
            return;
        };
        if depth != expected {
            return;
        }
        if let Some(cell) = self.cells.get_mut(&id) {
            if cell.epoch != epoch {
                return;
            }
            cell.deps.insert(signal);
            self.reverse.entry(signal).or_default().insert(id);
        }
    }
    /// Advance revisions for all observers subscribed to this source.
    pub(crate) fn invalidate(&mut self, signal: SignalKey) {
        if let Some(ids) = self.reverse.get(&signal) {
            for id in ids {
                if let Some(cell) = self.cells.get_mut(id) {
                    cell.dirty_sources.insert(signal);
                    cell.revision = cell
                        .revision
                        .checked_add(1)
                        .expect("observer revision exhausted");
                }
            }
        }
    }
    /// Invalidate dependents and detach a source that has been reclaimed.
    pub(crate) fn remove_source(&mut self, signal: SignalKey) {
        self.invalidate(signal);
        if let Some(ids) = self.reverse.remove(&signal) {
            for id in ids {
                if let Some(cell) = self.cells.get_mut(&id) {
                    cell.deps.remove(&signal);
                }
            }
        }
    }
    /// Replace one observer dependency set and reconcile both reverse indexes.
    fn replace(&mut self, id: u64, deps: HashSet<SignalKey>) {
        let Some(cell) = self.cells.get_mut(&id) else {
            return;
        };
        let old = std::mem::replace(&mut cell.deps, deps);
        for signal in old {
            if let Some(ids) = self.reverse.get_mut(&signal) {
                ids.remove(&id);
                if ids.is_empty() {
                    self.reverse.remove(&signal);
                }
            }
        }
        for signal in &cell.deps {
            self.reverse.entry(*signal).or_default().insert(id);
        }
    }
    /// Remove an observer and every reverse edge that names it.
    fn remove(&mut self, id: u64) {
        self.replace(id, HashSet::new());
        self.cells.remove(&id);
        self.reverse.retain(|_, ids| {
            ids.remove(&id);
            !ids.is_empty()
        });
    }
    /// Dispose a scope’s observers and return their formerly dirty sources.
    pub(crate) fn remove_scope(&mut self, scope: ScopeKey) -> HashSet<SignalKey> {
        let ids: Vec<_> = self
            .cells
            .iter()
            .filter(|(_, c)| c.scope == scope)
            .map(|(id, _)| *id)
            .collect();
        let sources = ids
            .iter()
            .flat_map(|id| self.cells[id].dirty_sources.iter().copied())
            .collect();
        for id in ids {
            self.remove(id);
        }
        sources
    }
    /// Copy stable observer attribution without querying or serving any dependency.
    pub(crate) fn snapshots(&self, graph: &crate::graph::Graph) -> Vec<ReadObserverSnapshot> {
        let mut result: Vec<_> = self
            .cells
            .iter()
            .map(|(&id, cell)| {
                let mut dirty_sources: Vec<_> = cell
                    .dirty_sources
                    .iter()
                    .map(|key| {
                        (
                            crate::SignalId(*key),
                            graph.signals.get(*key).map(|source| source.site),
                        )
                    })
                    .collect();
                dirty_sources.sort_by_key(|(id, _)| id.as_u64());
                ReadObserverSnapshot {
                    id,
                    scope: crate::ScopeId(cell.scope),
                    owner: cell.owner,
                    created_at: cell.created_at,
                    last_query_at: cell.last_query_at,
                    revision: cell.revision,
                    served: cell.served,
                    dependency_count: cell.deps.len(),
                    dirty_sources,
                }
            })
            .collect();
        result.sort_by_key(|snapshot| snapshot.id);
        result
    }
    /// Whether any observer has an unacknowledged revision.
    pub(crate) fn has_pending(&self) -> bool {
        self.cells.values().any(|c| c.revision != c.served)
    }
    /// Whether this source has an observer with unacknowledged work.
    pub(crate) fn signal_pending(&self, signal: SignalKey) -> bool {
        self.reverse.get(&signal).is_some_and(|ids| {
            ids.iter()
                .any(|id| self.cells.get(id).is_some_and(|c| c.revision != c.served))
        })
    }
}

/// Scope-owned dependency observer for synchronous borrowed queries.
///
/// Writes only invalidate this observer; they never execute its query. Capture
/// [`Self::revision`] before querying, then acknowledge that revision after the
/// host has successfully applied the result. Newer writes remain dirty.
/// Dropping its scope or handle disposes all edges. This handle is main-thread-only.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct ReadObserver {
    id: u64,
    _local: PhantomData<Rc<()>>,
}
impl Default for ReadObserver {
    #[track_caller]
    fn default() -> Self {
        Self::new()
    }
}
impl ReadObserver {
    /// Create an initially dirty observer in the active signal scope.
    #[track_caller]
    pub fn new() -> Self {
        assert_main_thread();
        let created_at = std::panic::Location::caller();
        let owner = crate::runtime::current_subscription_owner();
        let scope = crate::scope::current_or_default_scope_key();
        let id = with_runtime(|rt| {
            let mut g = rt.graph().borrow_mut();
            g.observers.next = g
                .observers
                .next
                .checked_add(1)
                .expect("observer ids exhausted");
            let id = g.observers.next;
            if g.scopes.contains_key(scope) {
                g.observers.cells.insert(
                    id,
                    ObserverCell {
                        scope,
                        owner,
                        created_at,
                        last_query_at: None,
                        deps: HashSet::new(),
                        revision: 1,
                        served: 0,
                        dirty_sources: HashSet::new(),
                        epoch: 0,
                    },
                );
            }
            id
        });
        Self {
            id,
            _local: PhantomData,
        }
    }
    /// Current invalidation revision; zero after scope disposal.
    pub fn revision(&self) -> u64 {
        with_runtime(|rt| {
            rt.graph()
                .borrow()
                .observers
                .cells
                .get(&self.id)
                .map_or(0, |c| c.revision)
        })
    }
    /// Whether this observer owes a query/application acknowledgement.
    pub fn is_dirty(&self) -> bool {
        with_runtime(|rt| {
            rt.graph()
                .borrow()
                .observers
                .cells
                .get(&self.id)
                .is_some_and(|c| c.revision != c.served)
        })
    }
    /// Track a borrowed query, replacing dependencies only on success.
    ///
    /// Panics restore the previous dependencies and unwind normally. Nested
    /// observers are isolated; recursive tracking of this same observer panics.
    /// Tracking does not acknowledge pending work.
    #[track_caller]
    pub fn track<T>(&self, query: impl FnOnce() -> T) -> T {
        let query_at = std::panic::Location::caller();
        let owner = crate::runtime::current_subscription_owner();
        let (old, epoch) = with_runtime(|rt| {
            let mut g = rt.graph().borrow_mut();
            assert!(
                !g.observers.stack.iter().any(|(id, _, _)| *id == self.id),
                "recursive ReadObserver::track"
            );
            let old = g
                .observers
                .cells
                .get(&self.id)
                .map(|c| c.deps.clone())
                .unwrap_or_default();
            // Keep old reverse edges live until commit so writes during the
            // query cannot disappear before their replacement reads occur.
            if let Some(cell) = g.observers.cells.get_mut(&self.id) {
                cell.deps.clear();
                cell.last_query_at = Some(query_at);
                if owner.is_some() {
                    cell.owner = owner;
                }
            }
            g.tracking_stack.push(ComputationKey::null());
            let depth = g.tracking_stack.len();
            let epoch = g.observers.cells.get(&self.id).map_or(0, |cell| cell.epoch);
            g.observers.stack.push((self.id, depth, epoch));
            (old, epoch)
        });
        struct Frame {
            id: u64,
            epoch: u64,
            old: HashSet<SignalKey>,
            success: bool,
        }
        impl Drop for Frame {
            fn drop(&mut self) {
                with_runtime(|rt| {
                    let mut g = rt.graph().borrow_mut();
                    g.observers.stack.pop();
                    g.tracking_stack.pop();
                    if g.observers
                        .cells
                        .get(&self.id)
                        .is_none_or(|cell| cell.epoch != self.epoch)
                    {
                        return;
                    }
                    let new = g
                        .observers
                        .cells
                        .get(&self.id)
                        .map(|c| c.deps.clone())
                        .unwrap_or_default();
                    // Remove both old and new edges before installing the
                    // committed set; disposed sources must not be resurrected.
                    let union = self.old.union(&new).copied().collect();
                    if let Some(c) = g.observers.cells.get_mut(&self.id) {
                        c.deps = union;
                    }
                    let desired = if self.success { new } else { self.old.clone() };
                    let desired = desired
                        .into_iter()
                        .filter(|s| g.signals.contains_key(*s))
                        .collect();
                    g.observers.replace(self.id, desired);
                    if !self.success {
                        if let Some(cell) = g.observers.cells.get_mut(&self.id) {
                            cell.revision = cell
                                .revision
                                .checked_add(1)
                                .expect("observer revision exhausted");
                        }
                    }
                });
            }
        }
        let mut frame = Frame {
            id: self.id,
            epoch,
            old,
            success: false,
        };
        let result = query();
        frame.success = true;
        result
    }
    /// Acknowledge only a revision captured before the served query.
    /// Removes completed observer-only signal queue entries without flushing
    /// effects, events, or widget paint debt.
    pub fn acknowledge(&self, served_revision: u64) {
        with_runtime(|rt| {
            let mut g = rt.graph().borrow_mut();
            let deps = if let Some(cell) = g.observers.cells.get_mut(&self.id) {
                cell.served = cell.served.max(served_revision.min(cell.revision));
                if cell.served == cell.revision {
                    std::mem::take(&mut cell.dirty_sources)
                } else {
                    HashSet::new()
                }
            } else {
                return;
            };
            crate::graph::retire_observer_sources(&mut g, deps);
        });
    }
    /// Detach dependencies and discard this observer's pending work.
    /// A subsequent track can subscribe again; unrelated work is untouched.
    pub fn suspend(&self) {
        self.acknowledge(self.revision());
        with_runtime(|rt| {
            let mut g = rt.graph().borrow_mut();
            g.observers.replace(self.id, HashSet::new());
            // Old dependencies remain indexed until a running query commits.
            // Suspension retires that in-flight frame as well as current reads.
            g.observers.reverse.retain(|_, ids| {
                ids.remove(&self.id);
                !ids.is_empty()
            });
            if let Some(cell) = g.observers.cells.get_mut(&self.id) {
                cell.epoch = cell
                    .epoch
                    .checked_add(1)
                    .expect("observer tracking epoch exhausted");
            }
        });
    }

    /// Number of live read observers on this thread, for teardown witnesses.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn live_count_for_test() -> usize {
        with_runtime(|rt| rt.graph().borrow().observers.cells.len())
    }

    /// Number of observer edges reading this source, for teardown witnesses.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn source_subscriber_count_for_test<T: 'static>(signal: &crate::Signal<T>) -> usize {
        with_runtime(|rt| {
            rt.graph()
                .borrow()
                .observers
                .reverse
                .get(&signal.key())
                .map_or(0, HashSet::len)
        })
    }
}
impl Drop for ReadObserver {
    fn drop(&mut self) {
        // A widget or a handle held by an effect can be released by the
        // runtime's own destructor at exit; there is no graph to clean then.
        if !crate::runtime::runtime_is_alive() {
            return;
        }
        self.suspend();
        with_runtime(|rt| rt.graph().borrow_mut().observers.remove(self.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{guarded_effect, Event, Signal, SignalRuntime, SignalScope};
    use std::{
        cell::Cell,
        panic::{catch_unwind, AssertUnwindSafe},
    };

    /// Run and acknowledge one synchronous query at its captured revision.
    fn serve<T>(observer: &ReadObserver, query: impl FnOnce() -> T) -> T {
        let revision = observer.revision();
        let value = observer.track(query);
        observer.acknowledge(revision);
        value
    }

    #[test]
    /// Conditional queries replace dependencies and clear only their own work.
    fn conditional_reads_replace_edges_and_acknowledge_observer_only_work() {
        let scope = SignalScope::new();
        scope.run(|| {
            let choose = Signal::new(true);
            let a = Signal::new(1);
            let b = Signal::new(2);
            let observer = ReadObserver::new();
            assert_eq!(
                serve(&observer, || if choose.get() { a.get() } else { b.get() }),
                1
            );
            choose.set(false);
            assert!(observer.is_dirty());
            assert_eq!(
                serve(&observer, || if choose.get() { a.get() } else { b.get() }),
                2
            );
            assert!(!observer.is_dirty());
            assert!(!SignalRuntime::has_pending());
            a.set(3);
            assert!(!observer.is_dirty(), "old branch detached");
            b.set(4);
            assert!(observer.is_dirty());
            serve(&observer, || b.get());
            SignalRuntime::drain_orphan_signals();
            assert!(!SignalRuntime::has_pending());
        });
    }

    #[test]
    /// A write during a query remains pending after the captured revision is served.
    fn writes_during_query_survive_served_revision() {
        let scope = SignalScope::new();
        scope.run(|| {
            let signal = Signal::new(1);
            let observer = ReadObserver::new();
            let revision = observer.revision();
            assert_eq!(
                observer.track(|| {
                    let value = signal.get();
                    signal.set(2);
                    value
                }),
                1
            );
            observer.acknowledge(revision);
            assert!(observer.is_dirty());
            assert!(SignalRuntime::has_pending());
            assert_eq!(serve(&observer, || signal.get()), 2);
            assert!(!SignalRuntime::has_pending());
        });
    }

    #[test]
    /// Panics and nested queries preserve tracking stacks and prior dependencies.
    fn panic_and_nested_queries_restore_tracking_and_dependencies() {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(1);
            let b = Signal::new(2);
            let c = Signal::new(3);
            let outer = ReadObserver::new();
            let inner = ReadObserver::new();
            serve(&outer, || {
                a.get();
                serve(&inner, || b.get());
            });
            b.set(4);
            assert!(!outer.is_dirty());
            assert!(inner.is_dirty());
            assert!(catch_unwind(AssertUnwindSafe(|| outer.track(|| {
                c.get();
                panic!("query");
            })))
            .is_err());
            serve(&outer, || a.get());
            c.set(5);
            assert!(
                !outer.is_dirty(),
                "failed query did not replace dependencies"
            );
            a.set(6);
            assert!(outer.is_dirty());
            assert!(catch_unwind(AssertUnwindSafe(|| outer.track(|| outer.track(|| ())))).is_err());
            serve(&outer, || a.get());
            assert!(!outer.is_dirty(), "recursive panic restored both stacks");
        });
    }

    #[test]
    /// All observer disposal paths detach their dependency edges.
    fn suspension_drop_and_scope_disposal_remove_edges() {
        let source = Signal::new(1);
        let scope = SignalScope::new();
        let observer = scope.run(ReadObserver::new);
        serve(&observer, || source.get());
        source.set(2);
        observer.suspend();
        assert!(!observer.is_dirty());
        assert!(!SignalRuntime::has_pending());
        source.set(3);
        assert!(!observer.is_dirty());
        serve(&observer, || source.get());
        source.set(4);
        assert!(observer.is_dirty(), "tracking resumes after suspension");
        drop(scope);
        assert!(!observer.is_dirty());
        assert_eq!(observer.revision(), 0);
        with_runtime(|rt| assert!(rt.graph().borrow().observers.reverse.is_empty()));
        drop(observer);
        SignalRuntime::drain_orphan_signals();
    }

    #[test]
    /// Acknowledging an observer preserves unrelated reactive work.
    fn observer_ack_preserves_other_observers_effects_events_and_paint() {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(0);
            let a = ReadObserver::new();
            let b = ReadObserver::new();
            serve(&a, || source.get());
            serve(&b, || source.get());
            let seen = Rc::new(Cell::new(0));
            let output = seen.clone();
            let read = source.clone();
            let _effect = guarded_effect(move || output.set(read.get()));
            let event = Event::<u32>::new();
            let delivered = Rc::new(Cell::new(0));
            let output = delivered.clone();
            let _subscription = event.subscribe(move |value| output.set(*value));
            source.set(8);
            event.fire(9);
            serve(&a, || source.get());
            assert!(b.is_dirty());
            assert!(SignalRuntime::has_pending());
            assert_eq!(seen.get(), 0);
            assert_eq!(delivered.get(), 0);
            SignalRuntime::flush();
            assert_eq!(seen.get(), 8);
            assert_eq!(delivered.get(), 9);
            assert!(
                b.is_dirty(),
                "flushing effects cannot acknowledge host work"
            );
            serve(&b, || source.get());
            SignalRuntime::mark_pending_paint_internal();
            a.acknowledge(a.revision());
            assert!(
                SignalRuntime::has_pending(),
                "paint debt survives observer acknowledgement"
            );
        });
    }

    #[test]
    /// Reclaimed sources invalidate observers without leaving dangling dependencies.
    fn source_disposal_invalidates_and_detaches_without_dangling_keys() {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(7);
            let key = source.key();
            let observer = ReadObserver::new();
            serve(&observer, || source.get());
            with_runtime(|rt| crate::graph::dispose_signal_cell(rt.graph(), key, source.scope));
            assert!(observer.is_dirty());
            with_runtime(|rt| assert!(!rt.graph().borrow().observers.reverse.contains_key(&key)));
            serve(&observer, || 0);
            assert!(!observer.is_dirty());
        });
    }

    #[test]
    /// Suspending a query prevents unwind from restoring its retired edges.
    fn suspension_inside_query_retires_old_and_new_edges_even_after_panic() {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(1);
            let b = Signal::new(2);
            let observer = ReadObserver::new();
            serve(&observer, || a.get());
            observer.track(|| {
                b.get();
                observer.suspend();
                a.get();
            });
            assert_eq!(ReadObserver::source_subscriber_count_for_test(&a), 0);
            assert_eq!(ReadObserver::source_subscriber_count_for_test(&b), 0);
            a.set(3);
            b.set(4);
            assert!(!observer.is_dirty());
            serve(&observer, || a.get());
            assert!(catch_unwind(AssertUnwindSafe(|| observer.track(|| {
                b.get();
                observer.suspend();
                panic!("cancelled query");
            })))
            .is_err());
            assert!(
                !observer.is_dirty(),
                "unwind cannot revive a suspended query"
            );
            assert_eq!(ReadObserver::source_subscriber_count_for_test(&a), 0);
            assert_eq!(ReadObserver::source_subscriber_count_for_test(&b), 0);
            serve(&observer, || b.get());
            assert_eq!(ReadObserver::source_subscriber_count_for_test(&b), 1);
        });
    }

    #[test]
    /// Owner disposal during a query cannot revive dependencies or clear other owners.
    fn scope_disposal_inside_query_does_not_resurrect_edges_or_other_owner_work() {
        let a = Signal::new(1);
        let b = Signal::new(2);
        let scope = SignalScope::new();
        let observer = scope.run(ReadObserver::new);
        let other_scope = SignalScope::new();
        let other = other_scope.run(ReadObserver::new);
        serve(&observer, || a.get());
        serve(&other, || a.get());
        a.set(3);
        observer.track(|| {
            b.get();
            drop(scope);
            a.get();
        });
        assert_eq!(observer.revision(), 0);
        assert!(!observer.is_dirty());
        assert!(
            other.is_dirty(),
            "disposing one owner preserves the other owner's owed query"
        );
        assert_eq!(ReadObserver::source_subscriber_count_for_test(&a), 1);
        assert_eq!(ReadObserver::source_subscriber_count_for_test(&b), 0);
        serve(&other, || a.get());
    }
}

#[cfg(test)]
mod attribution_tests {
    use super::*;
    use crate::{Signal, SignalRuntime, SignalScope};
    /// Attribution remains observational, reports dirty sources, and follows owner disposal.
    #[test]
    fn observer_snapshot_names_its_owner_and_sources_without_serving_work() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let source = Signal::new(1_u32);
                let observer = ReadObserver::new();
                let _owner = SignalRuntime::push_subscription_owner(279);
                let revision = observer.revision();
                assert_eq!(observer.track(|| source.get()), 1);
                observer.acknowledge(revision);
                source.set(2);
                let before = SignalRuntime::has_pending();
                let first = SignalRuntime::read_observers();
                assert_eq!(first, SignalRuntime::read_observers());
                let record = first.iter().find(|entry| entry.id == observer.id).unwrap();
                assert_eq!(record.owner, Some(279));
                assert_eq!(record.scope, crate::ScopeId(scope.key));
                assert_eq!(record.dependency_count, 1);
                assert!(record.revision > record.served);
                assert_eq!(record.dirty_sources.len(), 1);
                assert!(record.dirty_sources[0].1.is_some());
                assert!(record.created_at.file().ends_with("read_observer.rs"));
                assert!(record.last_query_at.is_some());
                assert_eq!(SignalRuntime::has_pending(), before);
                assert!(observer.is_dirty());
                let revision = observer.revision();
                assert_eq!(observer.track(|| source.get()), 2);
                observer.acknowledge(revision);
                assert!(!observer.is_dirty());
                drop(observer);
                assert!(!SignalRuntime::read_observers()
                    .iter()
                    .any(|entry| entry.id == record.id));
            });
        });
    }
}
