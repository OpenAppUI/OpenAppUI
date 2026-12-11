//! [`WidgetHandle<W>`] — typed runtime reference distinct from
//! [`WidgetId`] (the opaque, erased identifier).
//!
//! Per CRATES.md line 1004, `WidgetHandle<W>` is a typed runtime reference
//! that carries the widget's concrete type at the type level so callers can
//! downcast safely. Distinct from [`WidgetId`], which is opaque and lives
//! in `openapp-geo` (Q41 canonical home).

use std::marker::PhantomData;

use openapp_geo::WidgetId;

/// A typed runtime reference to a widget.
///
/// Carries the widget's concrete type at the type level (via a phantom
/// marker) so callers can perform typed lookups against
/// [`crate::WidgetArena`]. Distinct from [`WidgetId`], which is opaque and
/// erased.
///
/// `WidgetHandle` is `Copy` — internally a small `WidgetId` plus a
/// zero-sized phantom. Cheap to pass around and store.
///
/// `PhantomData<fn() -> W>` is intentional: the `fn` indirection makes
/// `WidgetHandle<W>` covariant in `W` and (importantly) doesn't inherit
/// `W`'s drop semantics or its auto-traits like `Send`/`Sync` from the
/// holder side. The widget itself is owned by the arena; the handle is a
/// pure reference.
///
/// # `WidgetId` is opaque
///
/// User code cannot construct a [`WidgetId`] via tuple-struct literal —
/// the inner `NonZeroU64` field is private. The only path an app has to a
/// `WidgetId` is the [`crate::WidgetArena::insert`] return value (and the
/// ids the framework hands back from it). The arena mints through the
/// runtime door `openapp_geo::__runtime`; `WidgetId::from_raw` is a test
/// fixture door behind the `__test-support` feature (api-h3 lane P, A35).
/// The doctest below proves the literal path does NOT compile.
///
/// ```compile_fail
/// use openapp_widget::WidgetId;
/// use std::num::NonZeroU64;
/// // The inner field is private — this tuple-struct literal does NOT
/// // compile. (cargo test --doc runs this and expects the compile to
/// // fail.)
/// let _bad = WidgetId(NonZeroU64::new(1).unwrap());
/// ```
#[derive(Debug)]
pub struct WidgetHandle<W: ?Sized> {
    id: WidgetId,
    _marker: PhantomData<fn() -> W>,
}

impl<W: ?Sized> Clone for WidgetHandle<W> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<W: ?Sized> Copy for WidgetHandle<W> {}

impl<W: ?Sized> PartialEq for WidgetHandle<W> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<W: ?Sized> Eq for WidgetHandle<W> {}

impl<W: ?Sized> std::hash::Hash for WidgetHandle<W> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl<W: ?Sized> WidgetHandle<W> {
    /// Return the underlying opaque [`WidgetId`].
    ///
    /// Used by the runtime when dispatching erased operations (event
    /// routing, paint) where the typed handle is decomposed back into the
    /// raw arena key.
    pub fn id(self) -> WidgetId {
        self.id
    }

    /// Internal constructor used by [`crate::WidgetArena::insert`].
    ///
    /// Hidden from rustdoc and not part of the user-facing surface — user
    /// code obtains `WidgetHandle` values through arena insertion, never
    /// by direct construction.
    #[doc(hidden)]
    pub fn from_id(id: WidgetId) -> Self {
        Self {
            id,
            _marker: PhantomData,
        }
    }
}
