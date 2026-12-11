//! `AnyEq` — the type-erased equality witness backing [`ColumnIdAny`] and
//! [`NodeIdAny`].
//!
//! A bare `Box<dyn Any>` has no `Eq`, so the change-notification ids in
//! [`TableChange::CellUpdated`] / [`TreeChange::SubtreeReset`] could not be
//! compared for the "repaint just that cell / subtree" path
//! (`docs/MODEL_VIEW.md:166`). `AnyEq` supplies that comparison witness: any
//! `T: Any + Eq` gets a blanket impl whose `dyn_eq` downcasts the other side
//! to `T` and compares — returning **false on a type mismatch** (cross-type
//! ids compare *unequal*; they do **not** panic).
//!
//! This trait is crate-private — it is not part of the public surface.
//!
//! [`ColumnIdAny`]: crate::ColumnIdAny
//! [`NodeIdAny`]: crate::NodeIdAny
//! [`TableChange::CellUpdated`]: crate::TableChange::CellUpdated
//! [`TreeChange::SubtreeReset`]: crate::TreeChange::SubtreeReset

use std::any::Any;

/// Equality witness for a type-erased id.
///
/// The blanket impl over every `T: Any + Eq` is what lets [`ColumnIdAny`] /
/// [`NodeIdAny`] store an opaque `Box<dyn AnyEq>` yet still answer
/// `PartialEq` by downcasting back to the concrete id type. `dyn_eq` is
/// **type-safe**: comparing two erased ids of different concrete types yields
/// `false` rather than panicking (DD4).
///
/// [`ColumnIdAny`]: crate::ColumnIdAny
/// [`NodeIdAny`]: crate::NodeIdAny
pub(crate) trait AnyEq: Any {
    /// Upcast to `&dyn Any` so callers can `downcast_ref` to the concrete id.
    fn as_any(&self) -> &dyn Any;

    /// Compare `self` against another erased id.
    ///
    /// Downcasts `other` to `Self`'s concrete type; on a type mismatch the
    /// comparison is `false` (cross-type ids are unequal, never a panic).
    fn dyn_eq(&self, other: &dyn AnyEq) -> bool;

    /// Clone `self` behind a fresh `Box<dyn AnyEq>` (the dyn-clone idiom).
    ///
    /// The load-bearing consumer is [`Notifier::notify`](crate::subscription)'s
    /// re-entrant queue: a queued [`TreeChange`](crate::TreeChange) /
    /// [`TableChange`](crate::TableChange) carries an erased id, so the change
    /// enum can only be `Clone` if its erased id is. Every id type already
    /// satisfies `Copy` at the erasure boundary (`NodeIdAny::new` /
    /// `ColumnIdAny::new`), so `Clone` is free.
    fn clone_box(&self) -> Box<dyn AnyEq>;
}

impl<T: Any + Eq + Clone> AnyEq for T {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn dyn_eq(&self, other: &dyn AnyEq) -> bool {
        // Downcast `other` to `T`; FALSE on type-mismatch (cross-type ids
        // compare UNEQUAL — they do NOT panic). Gate item 5.
        other
            .as_any()
            .downcast_ref::<T>()
            .is_some_and(|o| self == o)
    }

    fn clone_box(&self) -> Box<dyn AnyEq> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn AnyEq> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

#[cfg(test)]
// KEEP+EXCLUDE (mtcf/close, coverage): this in-source test module is
// SCAFFOLDING, not production. `#[coverage(off)]` (cfg-gated to nightly
// coverage runs only, so 1.96 still builds) keeps its test-only branches
// (never-fire subscriber closures, `_ => panic!()`/`if let Variant` capture
// arms) out of the PRODUCTION branch/region count. The production code these
// tests EXERCISE is instrumented elsewhere and still counted.
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    //! SUBSTRATE GAP WITNESSES — direct, crate-private trait-level tests for
    //! `AnyEq::dyn_eq` (three arms) and `AnyEq::as_any` (the upcast identity).
    //!
    //! `AnyEq` is crate-private and was exercised ONLY transitively through the
    //! `ColumnIdAny` / `NodeIdAny` wrappers (`table.rs` / `tree.rs` inline
    //! tests). These tests pin the trait DIRECTLY on bare `&dyn AnyEq` trait
    //! objects, so a mutant in `dyn_eq` / `as_any` is caught on the trait
    //! itself, not only on a wrapper. Every observable is an actual bool pinned
    //! to a distinct value/type pair, or the actual value recovered through the
    //! upcast — never a return the production could fake.
    use super::AnyEq;

    // GAP 8 — any.rs:48-52 (AnyEq::dyn_eq): the THREE outcomes, on a bare
    // `&dyn AnyEq`:
    //   (1) Some + self == o  -> true
    //   (2) Some + self != o  -> false (same type, different value)
    //   (3) None (cross-type) -> false
    //
    // Kills:
    //   - is_some_and(|o| self == o) -> is_some() (arm 2 false -> true)
    //   - is_some_and(|o| self == o) -> is_some_and(|o| self != o) (inverts)
    //   - a mutant returning true on type mismatch (arm 3 false -> true →
    //     cross-type ids wrongly equal)

    /// Arm (1): same type, same value → true. The base equality outcome.
    #[test]
    fn dyn_eq_same_type_same_value_is_true() {
        let a: &dyn AnyEq = &5u64;
        let b: u64 = 5u64;
        assert!(
            a.dyn_eq(&b),
            "dyn_eq must report equal for the same concrete type and value"
        );
    }

    /// Arm (2): same type, DIFFERENT value → false. This is the arm an
    /// `is_some()` mutant collapses to `true` — it survives the wrapper tests
    /// only because they happen to compare distinct enum variants, but pinned
    /// here directly it dies.
    #[test]
    fn dyn_eq_same_type_different_value_is_false() {
        let a: &dyn AnyEq = &5u64;
        let b: u64 = 6u64;
        assert!(
            !a.dyn_eq(&b),
            "dyn_eq must report UNequal for the same type with a different value \
             (an `is_some()` mutant wrongly returns true here)"
        );
    }

    /// Arm (3): cross-type → false (and NOT a panic). `5u64` vs `5u32`: the
    /// downcast to `u64` fails, so the result is `false` — cross-type ids are
    /// unequal, never a panic (DD4).
    #[test]
    fn dyn_eq_cross_type_is_false_not_panic() {
        let a: &dyn AnyEq = &5u64;
        let b: u32 = 5u32; // SAME numeric value, DIFFERENT concrete type
        assert!(
            !a.dyn_eq(&b),
            "cross-type comparison must be false (downcast fails) — not true, not a panic"
        );
    }

    // GAP 9 — any.rs:44-46 (AnyEq::as_any upcast): the upcast must yield a
    // `&dyn Any` that downcasts back to the SAME concrete value, and `None` for
    // a wrong target type. Kills a mutant whose `as_any` returns a reference to
    // a different/temporary value, or that downcasts to the wrong type.

    /// `as_any().downcast_ref::<T>()` recovers the SAME concrete value through
    /// the upcast — and `None` for a different target type.
    #[test]
    fn as_any_upcast_roundtrips_the_concrete_value() {
        let x: u64 = 7;
        assert_eq!(
            x.as_any().downcast_ref::<u64>(),
            Some(&7u64),
            "the upcast preserves the concrete value (recovers Some(&7))"
        );
        assert!(
            x.as_any().downcast_ref::<u32>().is_none(),
            "the upcast downcasts to None for a different target type"
        );
    }

    /// Combined: the `(d)` arm of the proposed witness — the upcast feeds the
    /// downcast `Some(&5)` directly.
    #[test]
    fn as_any_downcast_some_matches_value() {
        let x: u64 = 5;
        assert_eq!(x.as_any().downcast_ref::<u64>(), Some(&5u64));
    }
}
