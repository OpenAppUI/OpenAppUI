//! Bounded, scope-owned pane models, independent of mounted widgets.
use openapp_signals::SignalScope;
use std::{cell::RefCell, collections::VecDeque, ops::Deref, rc::Rc};

struct Pane<S> {
    value: S,
    scope: SignalScope,
}
/// A pinned pane model and its resource/effect owner. Clones pin the same state;
/// dropping the final handle retires its scope. Retain drafts, scroll controllers
/// and selection here, never the widget subtree itself.
pub struct RetainedPane<S>(Rc<Pane<S>>);
impl<S> Clone for RetainedPane<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<S> Deref for RetainedPane<S> {
    type Target = S;
    fn deref(&self) -> &S {
        &self.0.value
    }
}
impl<S> RetainedPane<S> {
    /// Construct a standalone pane model under its own scope. Dropping its final
    /// handle retires resources, just like eviction from a RetainedPanes cache.
    pub fn new(factory: impl FnOnce() -> S) -> Self {
        let scope = SignalScope::new();
        let value = scope.run(factory);
        Self(Rc::new(Pane { value, scope }))
    }

    /// Owner for pane-lifetime resources and mutations, surviving view rebuilds.
    pub fn scope(&self) -> &SignalScope {
        &self.0.scope
    }
}
/// Why a cache admission/eviction was refused.
///
/// `Full` or `InUse`, returned by [`RetainedPanes::get_or_insert`] and [`RetainedPanes::evict`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetentionError {
    /// Every entry is pinned by a mounted view, pending guard or caller.
    Full,
    /// The requested entry is still pinned. Release it before explicitly closing it.
    InUse,
}
impl std::fmt::Display for RetentionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Full => "Every retained pane is in use",
            Self::InUse => "The pane is still in use",
        })
    }
}
impl std::error::Error for RetentionError {}
/// Shared LRU storage of retained panes, most recently used last.
type PaneEntries<K, S> = Rc<RefCell<VecDeque<(K, RetainedPane<S>)>>>;

/// A bounded LRU cache of explicitly owned pane models. Keys are route identities,
/// not positions in history. Automatic eviction only removes unpinned entries;
/// pending guards/saves should retain a handle. Capacity zero admits no state.
/// Factories run outside cache borrows under a new SignalScope; reentrant insertion
/// is supported, with the first inserted identity winning. A failed admission drops
/// the unused factory result and retires its scope.
pub struct RetainedPanes<K, S> {
    entries: PaneEntries<K, S>,
    capacity: usize,
}
impl<K, S> Clone for RetainedPanes<K, S> {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            capacity: self.capacity,
        }
    }
}
impl<K: Eq + Clone, S> RetainedPanes<K, S> {
    /// Create a cache with an explicit bound.
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: Rc::new(RefCell::new(VecDeque::new())),
            capacity,
        }
    }
    /// Lookup and pin an entry, making it the most recently used.
    pub fn get(&self, key: &K) -> Option<RetainedPane<S>> {
        let mut entries = self.entries.borrow_mut();
        let index = entries.iter().position(|(k, _)| k == key)?;
        let item = entries.remove(index)?;
        let result = item.1.clone();
        entries.push_back(item);
        Some(result)
    }
    /// Reuse an identity or create its state once, under its pane scope.
    pub fn get_or_insert(
        &self,
        key: K,
        factory: impl FnOnce() -> S,
    ) -> Result<RetainedPane<S>, RetentionError> {
        if let Some(pane) = self.get(&key) {
            return Ok(pane);
        }
        if self.capacity == 0 {
            return Err(RetentionError::Full);
        }
        let pane = RetainedPane::new(factory);
        if let Some(existing) = self.get(&key) {
            return Ok(existing);
        }
        let retired = {
            let mut entries = self.entries.borrow_mut();
            let retired = if entries.len() >= self.capacity {
                let Some(index) = entries
                    .iter()
                    .position(|(_, pane)| Rc::strong_count(&pane.0) == 1)
                else {
                    return Err(RetentionError::Full);
                };
                entries.remove(index)
            } else {
                None
            };
            entries.push_back((key, pane.clone()));
            retired
        };
        drop(retired);
        Ok(pane)
    }
    /// Explicitly close an unpinned pane. Its scope/resources retire on removal.
    pub fn evict(&self, key: &K) -> Result<bool, RetentionError> {
        let retired = {
            let mut entries = self.entries.borrow_mut();
            let Some(index) = entries.iter().position(|(k, _)| k == key) else {
                return Ok(false);
            };
            if Rc::strong_count(&entries[index].1 .0) > 1 {
                return Err(RetentionError::InUse);
            }
            entries.remove(index)
        };
        drop(retired);
        Ok(true)
    }
    /// Number of cached identities (including pinned ones).
    pub fn len(&self) -> usize {
        self.entries.borrow().len()
    }
    /// Whether no pane identities are cached.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
