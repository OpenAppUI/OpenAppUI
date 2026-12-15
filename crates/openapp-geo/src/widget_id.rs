//! Stable opaque widget identifier — canonical home per Q41.
//!
//! `WidgetId` lives in `openapp-geo` (the bottom-of-tree zero-dep crate) so
//! both `openapp-signals` and `openapp-widget` can reference it without
//! creating a dependency cycle. `openapp-platform` re-exports the type for
//! the `UiEvent::InternalDrag*` variants; `openapp-widget` uses it as the
//! key into the slotmap-backed widget arena.
//!
//! User code never constructs a `WidgetId` directly — the framework hands
//! them out from the widget arena. The arena mints through the runtime door
//! [`crate::__runtime`] (`#[doc(hidden)]`, off the umbrella); `raw` reads the
//! value back. `from_raw` is the test-fixture door, compiled only under
//! `cfg(test)` or the `__test-support` feature (api-h3 lane P, audit A35).

use core::num::NonZeroU64;

/// Opaque stable identifier for a widget owned by the runtime slotmap.
///
/// `WidgetId` values are minted by the widget arena in `openapp-widget` and
/// flow through the platform-event vocabulary (`UiEvent::InternalDrag*`),
/// the signal-runtime widget-subscription index (Q40), and the dispatch /
/// hit-test paths. The inner field is private so
/// user code cannot fabricate ids.
///
/// `NonZeroU64` makes `Option<WidgetId>` the same size as `WidgetId`
/// (niche-filled), which matters for the focus manager
/// (`Option<WidgetHandle>`) and any other "maybe a widget" location.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WidgetId(NonZeroU64);

impl WidgetId {
    /// Construct a FIXTURE widget id from a non-zero raw value — the test
    /// door, compiled only under `cfg(test)` or the `__test-support`
    /// feature, so no app build can call it.
    ///
    /// A fixture id names no arena slot: it is for descriptor-only and
    /// detached-paint tests that never resolve it against a live arena. A
    /// forged value that collides with a live slot misdirects focus,
    /// accessibility publication and popup anchoring at the wrong widget,
    /// which is why production code has no such door: the arena mints
    /// through [`crate::__runtime`] (registered in
    /// `tests/misc_13/widget_id_mint_sites.txt`, gated by
    /// `tests/misc_13/conf_api_panic_contracts.rs`).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn from_raw(n: NonZeroU64) -> Self {
        Self(n)
    }

    /// The runtime minting path behind [`crate::__runtime::widget_id`].
    pub(crate) fn mint(n: NonZeroU64) -> Self {
        Self(n)
    }

    /// Return the raw non-zero value underlying this id (the runtime's
    /// slotmap key conversion, trace fields, accessibility node ids).
    pub fn raw(self) -> NonZeroU64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `WidgetId::from_raw` round-trips through `WidgetId::raw`.
    #[test]
    fn from_raw_round_trips_raw() {
        let n = NonZeroU64::new(42).expect("42 is non-zero");
        let id = WidgetId::from_raw(n);
        assert_eq!(id.raw(), n);
    }

    /// `WidgetId` is `Copy + Eq + Hash` so it can flow through the
    /// platform event enum and the signals-runtime subscription index
    /// without `clone()` clutter.
    #[test]
    fn widget_id_is_copy_eq_hash() {
        use std::collections::HashSet;
        let n1 = NonZeroU64::new(1).unwrap();
        let n2 = NonZeroU64::new(2).unwrap();
        let a = WidgetId::from_raw(n1);
        let b = WidgetId::from_raw(n1);
        let c = WidgetId::from_raw(n2);
        // Copy: shadowing without `clone()` compiles.
        let d = a;
        assert_eq!(a, b);
        assert_eq!(a, d);
        assert_ne!(a, c);
        let mut set: HashSet<WidgetId> = HashSet::new();
        set.insert(a);
        set.insert(b);
        set.insert(c);
        assert_eq!(set.len(), 2, "a==b dedupes; c is distinct");
    }

    /// `Option<WidgetId>` is the same size as `WidgetId` thanks to
    /// `NonZeroU64`'s niche.
    #[test]
    fn option_widget_id_is_niche_filled() {
        assert_eq!(
            core::mem::size_of::<Option<WidgetId>>(),
            core::mem::size_of::<WidgetId>(),
        );
    }
}
