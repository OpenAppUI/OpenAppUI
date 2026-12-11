//! Root-owned solve history. This is not the mounted reactive bounds store.
use openapp_geo::{
    space::{Popup, Rect},
    WidgetId,
};
use std::collections::HashMap;

/// A root's previous Popup-frame solve, used only for pruning/diagnostics.
/// It has no mounted signals, window identity, z-order or publication epoch.
#[derive(Clone, Debug, Default)]
pub(crate) struct PopupBounds {
    map: HashMap<WidgetId, Rect<Popup>>,
}
impl PopupBounds {
    pub(crate) fn new() -> Self {
        Self::default()
    }
    pub(crate) fn get(&self, id: WidgetId) -> Option<Rect<Popup>> {
        self.map.get(&id).copied()
    }
    pub(crate) fn insert(&mut self, id: WidgetId, rect: Rect<Popup>) -> Option<Rect<Popup>> {
        self.map.insert(id, rect)
    }
    pub(crate) fn remove(&mut self, id: WidgetId) -> Option<Rect<Popup>> {
        self.map.remove(&id)
    }
    #[cfg(any(test, debug_assertions, feature = "__test-support"))]
    pub(crate) fn snapshot(&self) -> Self {
        self.clone()
    }
    pub(crate) fn iter_pairs(&self) -> impl Iterator<Item = (WidgetId, Rect<Popup>)> + '_ {
        self.map.iter().map(|(&id, &rect)| (id, rect))
    }
}
