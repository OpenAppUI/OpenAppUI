//! Shared child minting, node-owned rebuild triggers and the ONE keyed mounted
//! cache ([`KeyedMounts`]: ForEach's rows and an item host's
//! band rows) for reactive containers. Parent stamping and fade policy stay
//! at callers (their [`MountSink`]).

use crate::{Widget, WidgetArena};
use openapp_geo::WidgetId;
use openapp_signals::{guarded_root_effect, EffectHandle, SignalScope};
use std::{cell::RefCell, rc::Rc};

/// Build first, then insert outside the child scope, matching the existing
/// funnel contract. A builder panic drops this fresh scope and its effects.
fn mint(
    build: impl FnOnce() -> Box<dyn Widget>,
    insert: impl FnOnce(Box<dyn Widget>) -> WidgetId,
) -> (SignalScope, WidgetId) {
    let scope = SignalScope::new();
    let child = scope.run(build);
    let id = insert(child);
    (scope, id)
}

/// Rebuild path: user construction may itself borrow the ambient arena, so
/// neither lookup nor mutable borrow is held across the builder invocation.
pub(crate) fn mint_in_ambient_arena(
    build: impl FnOnce() -> Box<dyn Widget>,
) -> (SignalScope, WidgetId) {
    mint(build, |child| {
        let arena = crate::build_arena::current_build_arena().expect(
            "reactive child mint: no ambient build-arena scope; rebuild must run inside dispatch_rebuild",
        );
        let (id, _handle) = arena.borrow_mut().insert_dyn(child);
        id
    })
}

/// Initial registration already holds the funnel's arena borrow. Use that
/// exact arena; reborrowing the ambient RefCell here would panic.
pub(crate) fn mint_in_funnel(
    arena: &mut WidgetArena,
    build: impl FnOnce() -> Box<dyn Widget>,
) -> (SignalScope, WidgetId) {
    mint(build, |child| arena.insert_dyn(child).0)
}

/// Replace the old effect before the new registration run. The tracked
/// predicate retains each container's key policy; the effect records intent
/// only and survives any transient enclosing build scope.
pub(crate) fn install_key_change_trigger(
    trigger: &RefCell<Option<EffectHandle>>,
    track_changed: impl Fn() -> bool + 'static,
    self_id: openapp_signals::ReadSignal<Option<WidgetId>>,
    queue: Rc<RefCell<Vec<WidgetId>>>,
) {
    *trigger.borrow_mut() = None;
    let handle = guarded_root_effect(move || {
        if track_changed() {
            if let Some(id) = self_id.peek() {
                queue.borrow_mut().push(id);
            }
        }
    });
    *trigger.borrow_mut() = Some(handle);
}

/// One mounted keyed subtree: the row's id and its per-build reactive
/// disposal unit (shared by ForEach and the item hosts, so the keyed mounted
/// cache exists once).
///
/// PRESERVE-by-key keeps an entry UNTOUCHED while its key survives — its
/// `WidgetId`, its `SignalScope` (every EFFECT the build created) and its
/// transient widget state survive. Dropping the entry drops the scope, which
/// sweeps the row's effects; the row's handle-owned signals
/// and deriveds retire with the row widget the deferred removal drops.
pub(crate) struct SubtreeEntry {
    /// The row's canonical arena id (monotonic, never reused).
    pub(crate) id: WidgetId,
    // Held for its RAII `Drop` only: dropping the entry sweeps the row's
    // effects. Never field-read, so `dead_code` would warn.
    #[allow(dead_code)]
    pub(crate) scope: SignalScope,
}

/// Where a [`KeyedMounts::reconcile`] mints and retires its rows: the Step-5
/// rebuild (ForEach), the realize funnel (ForEach's initial rows) or the
/// row commit (an item host's band).
pub(crate) trait MountSink<B> {
    /// Mint one added key's row; `None` refuses it (the key is not mounted).
    fn mint(&mut self, builder: B) -> Option<SubtreeEntry>;
    /// Retire the leaving rows (settle focus, queue their removal) BEFORE their
    /// entries — and so their effect scopes — are dropped.
    fn retire(&mut self, ids: &[WidgetId]);
}

/// **The ONE keyed, bounded cache of mounted subtrees**:
/// ForEach's rows and an item host's band rows. A surviving key keeps its
/// subtree untouched, an added key is minted once, a leaving key is retired,
/// and a pure reorder rewrites only the ordered id list.
pub(crate) struct KeyedMounts<K> {
    cache: RefCell<indexmap::IndexMap<K, SubtreeEntry>>,
    /// The ordered ids `children()` returns, in `live_keys` order.
    child_ids: RefCell<Vec<WidgetId>>,
    /// The mounted key sequence — the diff baseline. `Rc` so a node-owned
    /// trigger effect can compare a fresh projection against it.
    live_keys: Rc<RefCell<Vec<K>>>,
}

impl<K: Eq + std::hash::Hash + Clone + 'static> KeyedMounts<K> {
    pub(crate) fn new() -> Self {
        Self {
            cache: RefCell::new(indexmap::IndexMap::new()),
            child_ids: RefCell::new(Vec::new()),
            live_keys: Rc::new(RefCell::new(Vec::new())),
        }
    }

    /// The mounted key sequence (shared with a trigger effect).
    pub(crate) fn live_keys(&self) -> Rc<RefCell<Vec<K>>> {
        Rc::clone(&self.live_keys)
    }

    /// The mounted rows' ids, in key order.
    pub(crate) fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }

    /// The mounted `(key, id)` pairs, in key order.
    pub(crate) fn mounted(&self) -> Vec<(K, WidgetId)> {
        let cache = self.cache.borrow();
        self.live_keys
            .borrow()
            .iter()
            .filter_map(|k| cache.get(k).map(|entry| (k.clone(), entry.id)))
            .collect()
    }

    /// The arena dropped `id`'s slot: keep the ordered list in lockstep.
    pub(crate) fn forget(&self, id: WidgetId) {
        self.child_ids.borrow_mut().retain(|x| *x != id);
    }

    /// **The ONE keyed diff.** `rows` is the wanted `(key, builder)` sequence
    /// (keys unique). An unchanged key sequence returns `false` and touches
    /// nothing. Otherwise: every ADDED key is minted (in order) through
    /// `sink`, a surviving key's builder is dropped unused, the leaving rows
    /// are retired through `sink` and THEN their entries dropped, and the id
    /// list and key baseline become the new sequence (a key whose mint was
    /// refused is left out). Returns `true`.
    pub(crate) fn reconcile<B>(&self, rows: Vec<(K, B)>, sink: &mut impl MountSink<B>) -> bool {
        let new_keys: Vec<K> = rows.iter().map(|(k, _)| k.clone()).collect();
        if *self.live_keys.borrow() == new_keys {
            return false;
        }
        let wanted: std::collections::HashSet<&K> = new_keys.iter().collect();
        let to_remove: Vec<K> = self
            .cache
            .borrow()
            .keys()
            .filter(|k| !wanted.contains(*k))
            .cloned()
            .collect();
        // ADD first (G1): every mint releases its own borrows before any
        // removal re-borrows the runtime.
        for (k, builder) in rows {
            if self.cache.borrow().contains_key(&k) {
                continue;
            }
            if let Some(entry) = sink.mint(builder) {
                self.cache.borrow_mut().insert(k, entry);
            }
        }
        let removed: Vec<WidgetId> = {
            let cache = self.cache.borrow();
            to_remove
                .iter()
                .filter_map(|k| cache.get(k).map(|entry| entry.id))
                .collect()
        };
        if !removed.is_empty() {
            sink.retire(&removed);
        }
        for k in &to_remove {
            // Dropping the entry sweeps the row's effects (its scope).
            drop(self.cache.borrow_mut().shift_remove(k));
        }
        let cache = self.cache.borrow();
        let keys: Vec<K> = new_keys
            .into_iter()
            .filter(|k| cache.contains_key(k))
            .collect();
        *self.child_ids.borrow_mut() = keys.iter().map(|k| cache[k].id).collect();
        drop(cache);
        *self.live_keys.borrow_mut() = keys;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests_support::on_main;
    use openapp_signals::{guarded_effect, Signal, SignalRuntime};
    use std::cell::Cell;

    #[test]
    fn builder_panic_retires_its_effect_even_if_the_handle_escaped() {
        on_main(|| {
            let source = Signal::new(0u32);
            let calls = Rc::new(Cell::new(0));
            let escaped = RefCell::new(None);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                mint(
                    || {
                        let source = source.clone();
                        let calls = calls.clone();
                        *escaped.borrow_mut() = Some(guarded_effect(move || {
                            let _ = source.get();
                            calls.set(calls.get() + 1);
                        }));
                        panic!("builder failed after creating a scoped effect");
                    },
                    |_| panic!("failed build must never reach insertion"),
                )
            }));
            assert!(result.is_err());
            assert_eq!(
                calls.get(),
                1,
                "the effect actually ran before the builder failed"
            );
            source.set(1);
            SignalRuntime::flush();
            assert_eq!(
                calls.get(),
                1,
                "scope unwind must retire the escaped effect"
            );
            drop(escaped);
        });
    }

    #[test]
    fn trigger_survives_build_scope_and_reinstall_keeps_one_delivery() {
        on_main(|| {
            let source = Signal::new(0u32);
            let trigger = RefCell::new(None);
            let queue = Rc::new(RefCell::new(Vec::new()));
            // Fixture id: queue-only inert sentinel; never inserted into or looked up in a WidgetArena.
            let id = WidgetId::from_raw(std::num::NonZeroU64::new(40101).unwrap());
            let self_id = Signal::new(Some(id)).read_only();
            let install = || {
                let source = source.clone();
                install_key_change_trigger(
                    &trigger,
                    move || source.get() != 0,
                    self_id.clone(),
                    queue.clone(),
                );
            };
            let scope = SignalScope::new();
            scope.run(install);
            drop(scope);
            assert!(
                queue.borrow().is_empty(),
                "equal key registers dependencies without enqueueing"
            );
            source.set(1);
            SignalRuntime::flush();
            assert_eq!(
                *queue.borrow(),
                vec![id],
                "node trigger outlives its build scope"
            );
            queue.borrow_mut().clear();
            install();
            assert_eq!(
                *queue.borrow(),
                vec![id],
                "replacement registration runs exactly once"
            );
            queue.borrow_mut().clear();
            source.set(2);
            SignalRuntime::flush();
            assert_eq!(
                *queue.borrow(),
                vec![id],
                "the old trigger must not deliver again"
            );
            queue.borrow_mut().clear();
            source.set(0);
            SignalRuntime::flush();
            assert!(
                queue.borrow().is_empty(),
                "unchanged-key policy stays in the tracked predicate"
            );
            drop(trigger);
            source.set(3);
            SignalRuntime::flush();
            assert!(
                queue.borrow().is_empty(),
                "dropping the node handle retires its trigger"
            );
        });
    }
}
