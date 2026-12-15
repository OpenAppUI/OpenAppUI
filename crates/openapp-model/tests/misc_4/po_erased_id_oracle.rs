//! PROPERTY-ORACLE — type-erased id equality totality (`NodeIdAny` /
//! `ColumnIdAny`, backed by the crate-private `AnyEq`).
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers property-oracle
//! gap entry **#13 — TYPE-ERASED ID equality totality:** `ColumnIdAny` /
//! `NodeIdAny` compare equal iff same concrete type AND value; cross-type
//! compares are ALWAYS unequal and NEVER panic; `downcast_ref` round-trips only
//! for the right type.
//!
//! Proptest STRATEGY: generate erased ids from a small zoo of `Copy + Eq + Hash`
//! types (`u8`/`u16`/`u32`/`u64`/`usize` + a `#[derive]` enum + a newtype) with
//! random values. INVARIANTS:
//!   * reflexive / symmetric / transitive on same-type ids;
//!   * `eq(a, b)` iff `(typeof a == typeof b && val a == val b)`;
//!   * cross-type `eq` is ALWAYS `false` and NEVER panics (wrapped in
//!     `catch_unwind` to prove no panic across all type pairs);
//!   * `downcast_ref::<T>()` is `Some` iff `T` is the stored type.
//!
//! Band-aid-immune: the cross-type non-panic is proven by `catch_unwind`
//! returning `Ok`; the equality semantics are pinned against an independently
//! computed `(type_tag, value)` oracle, never the production `==` alone.

#[allow(unused_imports)]
use crate::common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_model::{ColumnIdAny, NodeIdAny};
use proptest::prelude::*;

/// A small `#[derive]` enum in the zoo (Copy + Eq + Hash + 'static).
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Zoo {
    A,
    B,
    C(u8),
}

/// A newtype in the zoo.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
struct NewId(u32);

/// A type-tagged generated id: the `tag` is the oracle's notion of "concrete
/// type", the builders erase the SAME underlying value into each Any wrapper.
#[derive(Clone, Debug, PartialEq)]
enum GenId {
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    Usize(usize),
    Enum(Zoo),
    New(NewId),
}

impl GenId {
    /// A stable tag for the concrete type (the oracle's type identity).
    fn tag(&self) -> u8 {
        match self {
            GenId::U8(_) => 0,
            GenId::U16(_) => 1,
            GenId::U32(_) => 2,
            GenId::U64(_) => 3,
            GenId::Usize(_) => 4,
            GenId::Enum(_) => 5,
            GenId::New(_) => 6,
        }
    }

    /// Erase into a `NodeIdAny`.
    fn node(&self) -> NodeIdAny {
        match self {
            GenId::U8(v) => NodeIdAny::new(*v),
            GenId::U16(v) => NodeIdAny::new(*v),
            GenId::U32(v) => NodeIdAny::new(*v),
            GenId::U64(v) => NodeIdAny::new(*v),
            GenId::Usize(v) => NodeIdAny::new(*v),
            GenId::Enum(v) => NodeIdAny::new(*v),
            GenId::New(v) => NodeIdAny::new(*v),
        }
    }

    /// Erase into a `ColumnIdAny`.
    fn column(&self) -> ColumnIdAny {
        match self {
            GenId::U8(v) => ColumnIdAny::new(*v),
            GenId::U16(v) => ColumnIdAny::new(*v),
            GenId::U32(v) => ColumnIdAny::new(*v),
            GenId::U64(v) => ColumnIdAny::new(*v),
            GenId::Usize(v) => ColumnIdAny::new(*v),
            GenId::Enum(v) => ColumnIdAny::new(*v),
            GenId::New(v) => ColumnIdAny::new(*v),
        }
    }

    /// The ORACLE: `a` equals `b` iff same tag AND same underlying value.
    fn oracle_eq(&self, other: &GenId) -> bool {
        self == other
    }
}

fn gen_id() -> impl Strategy<Value = GenId> {
    prop_oneof![
        any::<u8>().prop_map(GenId::U8),
        any::<u16>().prop_map(GenId::U16),
        any::<u32>().prop_map(GenId::U32),
        any::<u64>().prop_map(GenId::U64),
        any::<usize>().prop_map(GenId::Usize),
        prop_oneof![Just(Zoo::A), Just(Zoo::B), any::<u8>().prop_map(Zoo::C)].prop_map(GenId::Enum),
        any::<u32>().prop_map(|n| GenId::New(NewId(n))),
    ]
}

proptest! {
    // =======================================================================
    // #13(a) — NodeIdAny: eq(a,b) iff (same type && same value), for BOTH the
    // same-type and cross-type cases, and NEVER panics on a cross-type compare.
    // =======================================================================
    #[test]
    fn nodeidany_eq_matches_type_and_value_oracle(a in gen_id(), b in gen_id()) {
        let na = a.node();
        let nb = b.node();
        // The cross-type compare must not panic — wrap it.
        let got = catch_unwind(AssertUnwindSafe(|| na == nb));
        prop_assert!(got.is_ok(), "NodeIdAny == must never panic, even cross-type");
        let got = got.unwrap();
        prop_assert_eq!(got, a.oracle_eq(&b),
            "NodeIdAny eq must hold iff same concrete type AND value (a={:?}, b={:?})", a, b);
    }

    // =======================================================================
    // #13(b) — ColumnIdAny: identical contract.
    // =======================================================================
    #[test]
    fn columnidany_eq_matches_type_and_value_oracle(a in gen_id(), b in gen_id()) {
        let ca = a.column();
        let cb = b.column();
        let got = catch_unwind(AssertUnwindSafe(|| ca == cb));
        prop_assert!(got.is_ok(), "ColumnIdAny == must never panic, even cross-type");
        prop_assert_eq!(got.unwrap(), a.oracle_eq(&b),
            "ColumnIdAny eq must hold iff same concrete type AND value");
    }

    // =======================================================================
    // #13(c) — reflexive / symmetric on same-type ids (an erased id always
    // equals a fresh erasure of the SAME value, and equality is symmetric).
    // =======================================================================
    #[test]
    fn erased_eq_reflexive_and_symmetric(a in gen_id(), b in gen_id()) {
        // Reflexive: a fresh erasure of the same GenId equals itself.
        prop_assert!(a.node() == a.node(), "reflexive on NodeIdAny");
        prop_assert!(a.column() == a.column(), "reflexive on ColumnIdAny");
        // Symmetric: (a == b) iff (b == a).
        prop_assert_eq!(a.node() == b.node(), b.node() == a.node(), "symmetric on NodeIdAny");
        prop_assert_eq!(a.column() == b.column(), b.column() == a.column(), "symmetric on ColumnIdAny");
    }

    // =======================================================================
    // #13(d) — transitive on same-type ids: if a==b and b==c then a==c.
    // =======================================================================
    #[test]
    fn erased_eq_transitive(a in gen_id(), b in gen_id(), c in gen_id()) {
        let (na, nb, nc) = (a.node(), b.node(), c.node());
        if na == nb && nb == nc {
            prop_assert!(na == nc, "transitive: a==b && b==c => a==c");
        }
    }

    // =======================================================================
    // #13(e) — downcast_ref::<T>() is Some iff T is the stored type, recovering
    // the exact stored value; a wrong-type downcast is None (never a panic).
    // =======================================================================
    #[test]
    fn downcast_ref_some_iff_right_type(a in gen_id()) {
        let n = a.node();
        // The correct downcast recovers the stored value; all OTHER zoo types
        // downcast to None. We enumerate the zoo and check exactly one Some.
        let recovered: [(u8, bool); 7] = [
            (0, n.downcast_ref::<u8>().is_some()),
            (1, n.downcast_ref::<u16>().is_some()),
            (2, n.downcast_ref::<u32>().is_some()),
            (3, n.downcast_ref::<u64>().is_some()),
            (4, n.downcast_ref::<usize>().is_some()),
            (5, n.downcast_ref::<Zoo>().is_some()),
            (6, n.downcast_ref::<NewId>().is_some()),
        ];
        for (tag, is_some) in recovered {
            prop_assert_eq!(is_some, tag == a.tag(),
                "downcast to tag {} is Some iff it is the stored type (stored tag {})", tag, a.tag());
        }
        // And the right-type downcast recovers the EXACT value.
        match &a {
            GenId::U8(v) => prop_assert_eq!(n.downcast_ref::<u8>(), Some(v)),
            GenId::U16(v) => prop_assert_eq!(n.downcast_ref::<u16>(), Some(v)),
            GenId::U32(v) => prop_assert_eq!(n.downcast_ref::<u32>(), Some(v)),
            GenId::U64(v) => prop_assert_eq!(n.downcast_ref::<u64>(), Some(v)),
            GenId::Usize(v) => prop_assert_eq!(n.downcast_ref::<usize>(), Some(v)),
            GenId::Enum(v) => prop_assert_eq!(n.downcast_ref::<Zoo>(), Some(v)),
            GenId::New(v) => prop_assert_eq!(n.downcast_ref::<NewId>(), Some(v)),
        }
    }
}
