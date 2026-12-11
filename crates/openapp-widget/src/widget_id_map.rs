//! Fast lookup for framework-allocated integer identities, never user keys.
//!
//! Widget IDs are minted by the arena and retain their uniqueness across slot
//! recycling. These private sidecars do not need string-key collision defense.
//! Keep public maps and user-keyed collections on their existing hashers.

pub(crate) type WidgetIdMap<V> = rustc_hash::FxHashMap<openapp_geo::WidgetId, V>;

pub(crate) type WidgetIdSet = rustc_hash::FxHashSet<openapp_geo::WidgetId>;
