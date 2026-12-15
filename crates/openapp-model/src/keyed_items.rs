//! Editable addresses sharing the source model's key index and publisher.
use crate::{
    selection::KeyIndex, ListChange, ModelChannels, ModelReactivity, ModelRow, RowsModel,
    Subscription, TableChange, VecModel,
};
use openapp_signals::{SignalBinding, SignalEdit};
use std::{
    cell::{OnceCell, RefCell},
    hash::Hash,
    rc::Rc,
};

/// A shared identity index over an existing [`VecModel`] or [`RowsModel`].
/// Create once with [`VecModel::keyed`] or [`RowsModel::keyed`]; clones and all [`Self::item`] bindings
/// share its index and one RAII model subscription. No item values are cached.
///
/// Initial lookup and structural/identity changes cost O(N). Unchanged reads and
/// ordinary field edits use expected O(1) key lookup and clone only their item.
/// A revision mismatch (including reads before this listener runs) rebuilds from
/// live data. The key function and key equality/hash must be pure.
///
/// Missing or duplicate identities reject writes and new gestures. Undo may
/// restore the same logical entity; keys must not be recycled for other entities.
/// A binding owns its address, not a widget scope: use normal scoped callbacks
/// and editing leases. Expired gesture writers cannot be revived by restoration.
/// Drop the last handle/binding to release the index and its subscription.
pub struct KeyedItems<T, K: Clone>(Rc<Inner<T, K>>);
struct Inner<T, K: Clone> {
    source: Rc<dyn ItemSource<T>>,
    key_of: Box<dyn Fn(&T) -> K>,
    cache: RefCell<Option<(u64, KeyIndex<K>)>>,
    subscription: OnceCell<Subscription>,
}
impl<T, K: Clone> Clone for KeyedItems<T, K> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T: Clone + PartialEq + 'static, K: Clone + Eq + Hash + 'static> KeyedItems<T, K> {
    pub(crate) fn new(source: Rc<dyn ItemSource<T>>, key_of: impl Fn(&T) -> K + 'static) -> Self {
        let inner = Rc::new(Inner {
            source: source.clone(),
            key_of: Box::new(key_of),
            cache: RefCell::new(None),
            subscription: OnceCell::new(),
        });
        let weak = Rc::downgrade(&inner);
        let sub = source.watch(Box::new(move |change| {
            if let Some(inner) = weak.upgrade() {
                inner.changed(change);
            }
        }));
        // The listener captures Weak, so there is no source/subscription cycle.
        let _ = inner.subscription.set(sub);
        Self(inner)
    }

    /// Bind an existing item by immutable identity. Reads/writes resolve the
    /// latest position, even before a reactive flush. None never deletes; Some
    /// never inserts or changes identity. Use the source's structural mutators.
    /// Publications, tracking, and gesture revocation use the existing systems.
    pub fn item(&self, key: K) -> SignalBinding<Option<T>> {
        let read = self.0.clone();
        let peek = self.0.clone();
        let write = self.0.clone();
        let read_key = key.clone();
        let peek_key = key.clone();
        let binding = SignalBinding::with_accessors(
            move || {
                read.source.reactivity().track_content();
                read.read(&read_key)
            },
            move || peek.read(&peek_key),
            move |value| {
                let revision = write.source.reactivity().revision();
                let Some(value) = value else {
                    return false;
                };
                if (write.key_of)(&value) != key {
                    return false;
                }
                let Some(index) = write.position(&key) else {
                    return false;
                };
                let current = write.source.read_at(index);
                if current.as_ref() == Some(&value) {
                    return false;
                }
                // Equality/key callbacks hold no source borrow. Never apply an
                // index computed before a reentrant mutation.
                if write.source.reactivity().revision() != revision {
                    return false;
                }
                write.source.write_at(index, value)
            },
        );
        let source = binding.clone();
        binding.with_edit(move || {
            source.peek()?;
            Some(SignalEdit::new(source.clone(), |_| {}))
        })
    }
}
impl<T: Clone + 'static, K: Clone + Eq + Hash> Inner<T, K> {
    fn position(&self, key: &K) -> Option<usize> {
        let revision = self.source.reactivity().revision();
        if self
            .cache
            .borrow()
            .as_ref()
            .is_none_or(|(r, _)| *r != revision)
        {
            // Key callbacks run after releasing the source borrow. A callback
            // that mutates the model cannot publish an index of an old snapshot.
            let items = self.source.snapshot();
            let keys = items.iter().map(|item| Some((self.key_of)(item))).collect();
            let index = KeyIndex::new(keys);
            if self.source.reactivity().revision() != revision {
                return None;
            }
            *self.cache.borrow_mut() = Some((revision, index));
        }
        self.cache.borrow().as_ref()?.1.unique_position(key)
    }
    fn read(&self, key: &K) -> Option<T> {
        let index = self.position(key)?;
        self.source.read_at(index)
    }
    fn changed(&self, change: Option<usize>) {
        let revision = self.source.reactivity().revision();
        let cached = self.cache.borrow().as_ref().map(|(r, _)| *r);
        // An earlier listener may already have refreshed this exact revision.
        if cached == Some(revision) {
            return;
        }
        // Common case: payload changed, immutable key and positions did not.
        // Reuse the index, without rehashing/cloning the whole collection.
        if cached == Some(revision.wrapping_sub(1)) {
            if let Some(start) = change {
                let item = self.source.read_at(start);
                if let Some(item) = item {
                    let key = (self.key_of)(&item);
                    if self.source.reactivity().revision() != revision {
                        return;
                    }
                    let mut cache = self.cache.borrow_mut();
                    if let Some((r, index)) = cache.as_mut() {
                        if *r == revision {
                            return;
                        }
                        if *r == revision.wrapping_sub(1) && index.matches(start, &key) {
                            *r = revision;
                            return;
                        }
                    }
                }
            }
        }
        // Structural changes are already O(N) for Vec. Rebuild lazily once,
        // shared by all addresses; unused handles do no indexing work.
        *self.cache.borrow_mut() = None;
    }
}

// Only the owner access/publication differs. Indexing, guards, leases and cleanup
// stay in one implementation; this is not another public model trait.
pub(crate) trait ItemSource<T> {
    fn snapshot(&self) -> Vec<T>;
    fn read_at(&self, index: usize) -> Option<T>;
    fn write_at(&self, index: usize, value: T) -> bool;
    fn reactivity(&self) -> ModelReactivity;
    fn watch(&self, changed: Box<dyn FnMut(Option<usize>)>) -> Subscription;
}
impl<T: Clone + 'static> ItemSource<T> for VecModel<T> {
    fn snapshot(&self) -> Vec<T> {
        self.items.borrow().clone()
    }
    fn read_at(&self, index: usize) -> Option<T> {
        self.items.borrow().get(index).cloned()
    }
    fn write_at(&self, index: usize, value: T) -> bool {
        self.update(index, value);
        true
    }
    fn reactivity(&self) -> ModelReactivity {
        ModelChannels::reactivity(self)
    }
    fn watch(&self, mut changed: Box<dyn FnMut(Option<usize>)>) -> Subscription {
        self.subscribe(move |change| {
            changed(match change {
                ListChange::Updated { start, len: 1 } => Some(*start),
                _ => None,
            })
        })
    }
}
impl<R: ModelRow + Clone> ItemSource<R> for RowsModel<R> {
    fn snapshot(&self) -> Vec<R> {
        self.rows.borrow().clone()
    }
    fn read_at(&self, index: usize) -> Option<R> {
        self.row_untracked(index)
    }
    fn write_at(&self, index: usize, value: R) -> bool {
        self.update(index, value).is_ok()
    }
    fn reactivity(&self) -> ModelReactivity {
        ModelChannels::reactivity(self)
    }
    fn watch(&self, mut changed: Box<dyn FnMut(Option<usize>)>) -> Subscription {
        self.subscribe(move |change| {
            changed(match change {
                TableChange::RowsUpdated { start, len: 1 } => Some(*start),
                _ => None,
            })
        })
    }
}
