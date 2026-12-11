//! GAP WITNESSES for `TreeChange`'s derived `PartialEq`/`Debug` and the
//! `NodeIdAny` equality / downcast surface (`src/tree.rs:42-118`) — the holes the
//! Stage-A audit pinned that the existing inline `tree.rs` tests never exercise
//! (they `match` on variants, never `assert_eq!`/`assert_ne!` on WHOLE values,
//! and only ever use `u64`/`u32` at small values):
//!
//! - **GAP 9 — derived `PartialEq` + `Debug` on whole `TreeChange` values, plus
//!   the never-emitted `Reset`/`Updated`/`Removed` arms.**
//!   * `Reset` has ZERO references anywhere and `SubtreeReset` is constructed once
//!     but never emitted by a model — pin both through whole-value `assert_eq!` /
//!     `assert_ne!`.
//!   * The derived `PartialEq` is never exercised by comparing two WHOLE values
//!     (existing tests all `match`), so the recursive `NodeIdAny::eq` inside the
//!     derive is unpinned. Compare whole `Updated`/`Removed`/`Inserted` values,
//!     varying EACH field independently.
//!   * The derived `Debug` on `TreeChange` and `NodeIdAny`'s manual
//!     `finish_non_exhaustive` `Debug` are never asserted.
//!
//!   Kills: a `derive(PartialEq)` field-swap on `Inserted`/`Removed` (compares
//!   `start` where `len` should be), making `Reset` equal a non-`Reset`, and
//!   `NodeIdAny`'s `finish_non_exhaustive() -> finish()`.
//!
//! - **GAP 10 — `NodeIdAny` eq/downcast: boundary, non-integer, and symmetry.**
//!   Covered already: `u64==u64`, `u64!=u32`, downcast hit/miss for `u64`.
//!   Missing: boundaries (`0` / `u64::MAX` / `usize::MAX`) round-tripping
//!   `new -> downcast_ref` and comparing at the extremes; a NON-integer
//!   `Copy + Eq + Hash + 'static` `NodeId` (a tuple-bearing struct, a `char`)
//!   proving `NodeIdAny` is NOT secretly `u64`-specialized; eq SYMMETRY (`a==b`
//!   and `b==a`) plus cross-type both directions. Kills `dyn_eq`'s
//!   `is_some_and(|o| self == o) -> is_some()`, `downcast_ref::<T>() -> a fixed
//!   type`, and an asymmetric `eq`. A non-`u64` `NodeId` kills accidental `u64`
//!   specialization.
//!
//! **Band-aid-immune observables (never a bare bool/return):** real
//! `assert_eq!`/`assert_ne!` on whole derived values (so the derive's recursive
//! field-by-field comparison is the thing under test), the actual concrete value
//! recovered through `downcast_ref`, and the actual formatted `Debug` STRING
//! (`format!("{:?}")`) substring-checked — never a fabricatable bool.

use openapp_model::{NodeIdAny, TreeChange};

// ===========================================================================
// GAP 9 — whole-value derived PartialEq / Debug + Reset / Updated / Removed.
// ===========================================================================

/// (a) `Reset` whole-value equality and inequality vs another variant. `Reset`
/// has no fields, so this pins the derive's discriminant comparison: `Reset ==
/// Reset`, and `Reset != SubtreeReset{..}`. Kills a `PartialEq` mutant that makes
/// `Reset` equal a non-`Reset`.
#[test]
fn reset_whole_value_eq_and_ne_against_another_variant() {
    assert_eq!(
        TreeChange::Reset,
        TreeChange::Reset,
        "Reset must equal Reset (the never-emitted variant is still a real value)"
    );
    assert_ne!(
        TreeChange::Reset,
        TreeChange::SubtreeReset {
            node: NodeIdAny::new(1u64)
        },
        "Reset must NOT equal SubtreeReset — distinct discriminants"
    );
    // SubtreeReset whole-value equality recurses into NodeIdAny::eq.
    assert_eq!(
        TreeChange::SubtreeReset {
            node: NodeIdAny::new(7u64)
        },
        TreeChange::SubtreeReset {
            node: NodeIdAny::new(7u64)
        },
        "SubtreeReset values with equal nodes are equal"
    );
    assert_ne!(
        TreeChange::SubtreeReset {
            node: NodeIdAny::new(7u64)
        },
        TreeChange::SubtreeReset {
            node: NodeIdAny::new(8u64)
        },
        "SubtreeReset values with different nodes are unequal (recurses into NodeIdAny::eq)"
    );
}

/// (b) `Updated` whole-value equality recurses through the derive into
/// `NodeIdAny::eq`: equal nodes → equal, different nodes → unequal. This is the
/// recursive-`eq` path the existing match-only tests never exercise.
#[test]
fn updated_whole_value_eq_recurses_into_nodeidany_eq() {
    assert_eq!(
        TreeChange::Updated {
            node: NodeIdAny::new(5u64)
        },
        TreeChange::Updated {
            node: NodeIdAny::new(5u64)
        },
        "Updated values with equal nodes compare equal"
    );
    assert_ne!(
        TreeChange::Updated {
            node: NodeIdAny::new(5u64)
        },
        TreeChange::Updated {
            node: NodeIdAny::new(6u64)
        },
        "Updated values with different nodes compare unequal (derive recurses into NodeIdAny::eq)"
    );
}

/// (c) `Removed` whole-value equality varies EACH of `parent` / `start` / `len`
/// INDEPENDENTLY. A `derive(PartialEq)` field-swap (compare `start` where `len`
/// should be) or any ignored field is caught here because exactly one field
/// differs per `assert_ne!`.
#[test]
fn removed_whole_value_eq_varies_each_field_independently() {
    let base = || TreeChange::Removed {
        parent: NodeIdAny::new(2u64),
        start: 3,
        len: 4,
    };

    // Identical → equal.
    assert_eq!(base(), base(), "identical Removed values are equal");

    // Vary ONLY parent.
    assert_ne!(
        base(),
        TreeChange::Removed {
            parent: NodeIdAny::new(9u64),
            start: 3,
            len: 4
        },
        "Removed differing only in parent must be unequal (parent not ignored)"
    );
    // Vary ONLY start.
    assert_ne!(
        base(),
        TreeChange::Removed {
            parent: NodeIdAny::new(2u64),
            start: 99,
            len: 4
        },
        "Removed differing only in start must be unequal (start not ignored)"
    );
    // Vary ONLY len.
    assert_ne!(
        base(),
        TreeChange::Removed {
            parent: NodeIdAny::new(2u64),
            start: 3,
            len: 99
        },
        "Removed differing only in len must be unequal (len not ignored)"
    );
}

/// `Inserted` whole-value equality also varies each field independently — the
/// `Inserted` analogue of the `Removed` field-swap guard (a `start`<->`len`
/// field-swap mutant in the derive dies when start and len are SWAPPED across two
/// otherwise-equal values).
#[test]
fn inserted_whole_value_eq_varies_each_field_and_detects_start_len_swap() {
    let base = || TreeChange::Inserted {
        parent: NodeIdAny::new(1u64),
        start: 2,
        len: 5,
    };
    assert_eq!(base(), base());
    assert_ne!(
        base(),
        TreeChange::Inserted {
            parent: NodeIdAny::new(8u64),
            start: 2,
            len: 5
        },
        "Inserted differing only in parent is unequal"
    );
    assert_ne!(
        base(),
        TreeChange::Inserted {
            parent: NodeIdAny::new(1u64),
            start: 5,
            len: 2
        },
        "swapping start<->len yields an unequal value (a field-swap derive mutant fails this)"
    );
    // Cross-variant: an Inserted is never equal to a Removed with the same fields.
    assert_ne!(
        TreeChange::Inserted {
            parent: NodeIdAny::new(1u64),
            start: 2,
            len: 5
        },
        TreeChange::Removed {
            parent: NodeIdAny::new(1u64),
            start: 2,
            len: 5
        },
        "Inserted and Removed with identical fields are still different variants"
    );
}

/// (d) derived `Debug` on `TreeChange` and the manual `finish_non_exhaustive`
/// `Debug` on `NodeIdAny` produce the expected strings. `NodeIdAny`'s Debug must
/// name the struct and render the non-exhaustive marker (`..`); a
/// `finish_non_exhaustive() -> finish()` mutant drops the `..`.
#[test]
fn debug_strings_name_the_variant_and_the_non_exhaustive_node() {
    // TreeChange::Reset Debug contains the variant name.
    let reset_dbg = format!("{:?}", TreeChange::Reset);
    assert!(
        reset_dbg.contains("Reset"),
        "Debug of TreeChange::Reset must contain `Reset`, got {reset_dbg:?}"
    );

    // NodeIdAny Debug names the struct AND carries the non-exhaustive `..`.
    let node_dbg = format!("{:?}", NodeIdAny::new(1u64));
    assert!(
        node_dbg.contains("NodeIdAny"),
        "Debug of NodeIdAny must contain `NodeIdAny`, got {node_dbg:?}"
    );
    assert!(
        node_dbg.contains(".."),
        "NodeIdAny's finish_non_exhaustive Debug must render `..` (a `finish()` mutant drops it), \
         got {node_dbg:?}"
    );

    // A whole TreeChange carrying a NodeIdAny Debugs through to the field.
    let updated_dbg = format!(
        "{:?}",
        TreeChange::Updated {
            node: NodeIdAny::new(3u64)
        }
    );
    assert!(
        updated_dbg.contains("Updated"),
        "Debug of an Updated must contain `Updated`, got {updated_dbg:?}"
    );
    assert!(
        updated_dbg.contains("NodeIdAny"),
        "the Updated's node field Debugs as a NodeIdAny, got {updated_dbg:?}"
    );
}

// ===========================================================================
// GAP 10 — NodeIdAny eq/downcast: boundary, non-integer, symmetry.
// ===========================================================================

/// Boundary values round-trip through `new -> downcast_ref` and compare correctly
/// at the extremes: `0u64`, `u64::MAX`, `usize::MAX`.
#[test]
fn nodeidany_boundary_values_roundtrip_and_compare() {
    // u64::MAX round-trips through the erasure.
    assert_eq!(
        NodeIdAny::new(u64::MAX).downcast_ref::<u64>(),
        Some(&u64::MAX),
        "u64::MAX survives erase -> downcast_ref"
    );
    // 0 round-trips.
    assert_eq!(NodeIdAny::new(0u64).downcast_ref::<u64>(), Some(&0u64));

    // Equality at the extremes.
    assert_eq!(NodeIdAny::new(0u64), NodeIdAny::new(0u64), "0 == 0");
    assert_eq!(
        NodeIdAny::new(u64::MAX),
        NodeIdAny::new(u64::MAX),
        "MAX == MAX"
    );
    assert_ne!(
        NodeIdAny::new(u64::MAX),
        NodeIdAny::new(0u64),
        "u64::MAX must NOT equal 0 (an is_some() mutant wrongly equates same-type ids)"
    );

    // usize::MAX as a distinct integer type also round-trips and is u64-distinct.
    assert_eq!(
        NodeIdAny::new(usize::MAX).downcast_ref::<usize>(),
        Some(&usize::MAX),
        "usize::MAX survives erase -> downcast_ref::<usize>"
    );
    assert_eq!(
        NodeIdAny::new(usize::MAX).downcast_ref::<u64>(),
        None,
        "a usize-typed id does not downcast to u64 (cross-type)"
    );
}

/// A custom, NON-integer `NodeId` (a tuple-bearing struct) proves `NodeIdAny` is
/// NOT secretly `u64`-specialized: equal structs compare equal, differing structs
/// compare unequal, the struct round-trips through `downcast_ref`, and a u32
/// downcast misses. This is the case a `downcast_ref::<T> -> a fixed type` mutant
/// or an accidental u64 specialization fails.
#[test]
fn nodeidany_supports_a_non_integer_custom_node_id() {
    #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
    struct Nid(u32, u8);

    // Equal structs compare equal; the downcast recovers the concrete value.
    assert_eq!(
        NodeIdAny::new(Nid(1, 2)),
        NodeIdAny::new(Nid(1, 2)),
        "equal custom NodeIds compare equal"
    );
    // Differing in only the SECOND field → unequal (an `is_some()` mutant that
    // equates all same-type ids fails here).
    assert_ne!(
        NodeIdAny::new(Nid(1, 2)),
        NodeIdAny::new(Nid(1, 3)),
        "custom NodeIds differing in one field are unequal"
    );
    assert_eq!(
        NodeIdAny::new(Nid(1, 2)).downcast_ref::<Nid>(),
        Some(&Nid(1, 2)),
        "the custom NodeId round-trips through downcast_ref"
    );
    assert_eq!(
        NodeIdAny::new(Nid(1, 2)).downcast_ref::<u32>(),
        None,
        "the custom NodeId does not downcast to its first field's type (no fixed-type leak)"
    );

    // A `char` NodeId — another non-integer, Copy+Eq+Hash+'static type.
    assert_eq!(
        NodeIdAny::new('q'),
        NodeIdAny::new('q'),
        "char NodeIds compare equal"
    );
    assert_ne!(
        NodeIdAny::new('q'),
        NodeIdAny::new('z'),
        "different chars are unequal"
    );
    assert_eq!(NodeIdAny::new('q').downcast_ref::<char>(), Some(&'q'));
    assert_eq!(
        NodeIdAny::new('q').downcast_ref::<u32>(),
        None,
        "a char is not a u32"
    );
}

/// Equality is SYMMETRIC: for same-type equal/unequal ids and cross-type ids,
/// `a == b` iff `b == a`. An asymmetric `eq` (e.g. one side downcasting the other
/// but not vice versa) dies here.
///
/// Each direction is asserted SEPARATELY (not collapsed to a single comparison):
/// the whole point is to exercise BOTH `a OP b` AND `b OP a`, so an asymmetric
/// `eq` mutant that only handles one ordering is caught. (Clippy's
/// `nonminimal_bool` would collapse `a == b && b == a` to `a == b`, which would
/// destroy the symmetry coverage — hence two distinct assertions.)
#[test]
fn nodeidany_equality_is_symmetric_same_and_cross_type() {
    let a = NodeIdAny::new(7u64);
    let b = NodeIdAny::new(7u64);
    // Same type, equal: symmetric — both orderings asserted independently.
    assert!(a == b, "equal same-type ids: a == b");
    assert!(b == a, "equal same-type ids: b == a (symmetry)");

    let d = NodeIdAny::new(8u64);
    // Same type, unequal: symmetric inequality, both orderings.
    assert!(a != d, "unequal same-type ids: a != d");
    assert!(d != a, "unequal same-type ids: d != a (symmetry)");

    // Cross-type both directions: a tuple-typed id vs a u64 id.
    #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
    struct Nid(u64);
    let c = NodeIdAny::new(Nid(7));
    assert!(a != c, "u64 id != tuple id");
    assert!(c != a, "tuple id != u64 id (symmetry across types)");

    // Cross-type with the SAME inner numeric value still unequal both ways
    // (the value matches but the concrete type does not).
    let e = NodeIdAny::new(7u32);
    assert!(a != e, "u64(7) != u32(7)");
    assert!(e != a, "u32(7) != u64(7) (symmetry across types)");
}
