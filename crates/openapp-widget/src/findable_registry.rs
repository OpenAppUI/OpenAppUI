//! Framework-owned index of mounted find capabilities.
//!
//! `Widget::as_findable` is the canonical live capability. The arena indexes
//! participating widgets automatically and retires their IDs on removal. The
//! registry stores identity only; no widget-specific downcast closures or model
//! payloads are retained.
//!
//! **No process-wide factory.** The index is a plain concrete type: it
//! needs nothing from the crate that draws the find bar. The ONE thing that
//! needs that crate — building the bar — is the window's
//! ([`crate::Runtime::set_find_bar`]): find is a window capability, every
//! visible widget is searchable (findable-v2 C4).

use core::num::NonZeroU64;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use openapp_geo::WidgetId;

/// Opaque registration token returned by [`FindableRegistry::register`].
///
/// `NonZeroU64`-backed for niche-optimization in `Option<FindableId>`.
/// Cheap `Copy` + `Eq` + `Hash` for storage in `HashMap`s.
///
/// **Discipline:** the registry mints from `1u64` and monotonically
/// increments via `checked_add(1)` — this matches the discipline
/// established by [`crate::TextModelToken`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FindableId(NonZeroU64);

impl FindableId {
    /// Construct a [`FindableId`] from a raw [`NonZeroU64`].
    #[doc(hidden)]
    pub fn from_raw(raw: NonZeroU64) -> Self {
        Self(raw)
    }

    /// Return the underlying raw value.
    pub fn raw(self) -> NonZeroU64 {
        self.0
    }
}

/// The identity index of the findables mounted in one arena.
///
/// It holds a monotonic id counter, the entries by id, and the reverse lookup
/// by widget.
#[doc(hidden)]
pub struct FindableRegistry {
    /// The non-owning identity a live find target compares against the arena
    /// it is asked to resolve in (a target never resolves local ids in another
    /// arena).
    identity: Rc<()>,
    next_id: Cell<NonZeroU64>,
    entries: RefCell<HashMap<FindableId, WidgetId>>,
    /// Reverse lookup: WidgetId → FindableId (the dispatcher reads this on ⌘F).
    by_widget: RefCell<HashMap<WidgetId, FindableId>>,
}

impl Default for FindableRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl FindableRegistry {
    /// An empty index.
    pub fn new() -> Self {
        Self {
            identity: Rc::new(()),
            next_id: Cell::new(NonZeroU64::MIN),
            entries: RefCell::new(HashMap::new()),
            by_widget: RefCell::new(HashMap::new()),
        }
    }

    /// Index a mounted capability. Repeated registration preserves its token.
    ///
    /// # Panics
    ///
    /// If the findable-id counter overflows `u64::MAX`.
    pub fn register(&mut self, widget_id: WidgetId) -> FindableId {
        if let Some(id) = self.findable_id_for(widget_id) {
            return id;
        }
        let id = FindableId(self.next_id.get());
        let next = self
            .next_id
            .get()
            .checked_add(1)
            .expect("FindableId overflow: NonZeroU64 minting wrapped past u64::MAX");
        self.next_id.set(next);
        self.entries.borrow_mut().insert(id, widget_id);
        self.by_widget.borrow_mut().insert(widget_id, id);
        id
    }

    /// Retire the identity when its arena widget is removed.
    pub fn unregister(&mut self, id: FindableId) {
        if let Some(widget_id) = self.entries.borrow_mut().remove(&id) {
            self.by_widget.borrow_mut().remove(&widget_id);
        }
    }

    /// Diagnostic identity lookup; resolve participation through the live widget.
    pub fn findable_id_for(&self, widget_id: WidgetId) -> Option<FindableId> {
        self.by_widget.borrow().get(&widget_id).copied()
    }

    /// Whether `widget_id` is indexed.
    pub fn is_widget_findable(&self, widget_id: WidgetId) -> bool {
        self.findable_id_for(widget_id).is_some()
    }

    /// How many findables are indexed.
    pub fn count(&self) -> usize {
        self.entries.borrow().len()
    }

    /// The non-owning identity a live find target compares against the arena
    /// it is asked to resolve in.
    pub fn identity(&self) -> std::rc::Weak<()> {
        Rc::downgrade(&self.identity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wid(n: u64) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(n).unwrap())
    }

    #[test]
    fn findable_id_round_trips_raw() {
        let raw = NonZeroU64::new(42).unwrap();
        let id = FindableId::from_raw(raw);
        assert_eq!(id.raw(), raw);
    }

    #[test]
    fn repeated_registration_keeps_one_token_and_unregister_drops_both_maps() {
        // The §9.9.1 double-map lockstep (moved here with the type from
        // `openapp-widgets::find_bar`, w5-148): `unregister` drops the entry
        // AND the reverse lookup.
        let mut reg = FindableRegistry::new();
        assert_eq!(reg.count(), 0);
        let a = reg.register(wid(30));
        reg.register(wid(10));
        assert_eq!(
            reg.register(wid(30)),
            a,
            "a repeated registration keeps its token"
        );
        assert_eq!(reg.count(), 2);
        reg.unregister(a);
        assert_eq!(reg.count(), 1);
        assert_eq!(
            reg.findable_id_for(wid(30)),
            None,
            "the reverse lookup dropped in lockstep"
        );
        assert!(reg.is_widget_findable(wid(10)));
    }
}
