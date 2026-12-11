//! MTB/table SUITE — `ColumnIdAny` equality SYMMETRY + reflexivity, the
//! value-comparison branch hardened past the 2-variant case, and the custom
//! `Debug` impl's exact rendering.
//!
//! Gap-map entries covered (Stage-A audit, subsystem "table"):
//!   * table.rs:60-64 `ColumnIdAny::eq` / any.rs:48-52 `AnyEq::dyn_eq` —
//!     equality SYMMETRY across types (the reverse direction + reflexivity of a
//!     built instance, neither of which the single-direction inline test pins).
//!   * any.rs:51 `AnyEq::dyn_eq` — the `self == o` value comparison after a
//!     successful downcast, hardened with a 3+-variant enum so an
//!     `is_some_and -> is_some` mutant (and a self/other-swap) dies beyond the
//!     2-variant case.
//!   * table.rs:66-72 `impl Debug for ColumnIdAny` — the `debug_struct(
//!     "ColumnIdAny").finish_non_exhaustive()` body is never invoked; an exact
//!     string oracle distinguishes `finish_non_exhaustive()` (`{ .. }`) from
//!     `finish()` (no braces) and pins the struct-name literal.
//!
//! NOTE: the documented dead/defensive surfaces are NOT touched here. These
//! witnesses exercise ONLY the live equality/Debug paths through the public
//! `ColumnIdAny` wrapper.

use openapp_model::ColumnIdAny;

/// The headline gap fixture: a column-id enum with THREE variants, so the
/// post-downcast value comparison (`self == o`) is exercised on more than the
/// single A-vs-B pair the inline test uses.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
    B,
    C,
}

/// A second, distinct concrete column-id type, for the cross-type symmetry pin.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Other {
    X,
}

// ===========================================================================
// 1. EQUALITY SYMMETRY (both directions) + REFLEXIVITY
// ===========================================================================
//
// The inline test asserts cross-type inequality in ONE direction only
// (`Col::A != Other::X`). `dyn_eq` downcasts `other` to `Self`'s type, so if a
// mutant swapped which operand is downcast — or made the impl asymmetric — the
// single-direction test could still pass. Pin BOTH directions, plus reflexivity
// of a built instance.

#[test]
fn cross_type_inequality_is_symmetric() {
    let a = ColumnIdAny::new(Col::A);
    let x = ColumnIdAny::new(Other::X);

    // Forward (the only direction the inline test covers).
    assert_ne!(a, x, "Col::A != Other::X (forward)");
    // Reverse — the gap. A downcast-which-operand-swap mutant survives the
    // forward assertion but is caught here.
    assert_ne!(x, a, "Other::X != Col::A (reverse — symmetry)");
}

#[test]
fn same_type_equality_is_symmetric() {
    let a1 = ColumnIdAny::new(Col::A);
    let a2 = ColumnIdAny::new(Col::A);

    assert_eq!(a1, a2, "same type + value equal (forward)");
    assert_eq!(a2, a1, "same type + value equal (reverse — symmetry)");
}

#[test]
fn built_instance_is_reflexive() {
    // x == x for a built instance: dyn_eq downcasts the same concrete type and
    // compares the stored value to itself. Reflexivity is otherwise unasserted
    // (the inline test only compares distinct instances).
    let a = ColumnIdAny::new(Col::A);
    assert_eq!(a, a, "a built ColumnIdAny equals itself");

    let c = ColumnIdAny::new(Col::C);
    assert_eq!(c, c, "reflexive for a non-first variant too");
}

// ===========================================================================
// 2. POST-DOWNCAST VALUE COMPARISON — hardened with a 3-variant enum
// ===========================================================================
//
// With THREE variants, all pairwise inequalities + all reflexive equalities
// pass through the `self == o` value comparison. An `is_some_and(|o| self == o)
// -> is_some()` mutant (drop the value check) would make ALL same-type
// comparisons equal — caught by ANY same-type-different-value pair below. A
// self/other-swap in the compare is also caught (the values differ in a
// non-adjacent way for A-vs-C).

#[test]
fn three_variant_pairwise_inequalities_hold() {
    let a = ColumnIdAny::new(Col::A);
    let b = ColumnIdAny::new(Col::B);
    let c = ColumnIdAny::new(Col::C);

    assert_ne!(a, b, "A != B");
    assert_ne!(b, c, "B != C");
    assert_ne!(
        a, c,
        "A != C — a NON-adjacent variant pair, hardening the value compare"
    );
    // ...and symmetric for the non-adjacent pair.
    assert_ne!(c, a, "C != A (reverse)");
}

#[test]
fn three_variant_reflexive_equalities_hold() {
    // Each variant equals a fresh erasure of itself — proving the value compare
    // returns true on equal values for every variant, not just the first.
    assert_eq!(ColumnIdAny::new(Col::A), ColumnIdAny::new(Col::A));
    assert_eq!(ColumnIdAny::new(Col::B), ColumnIdAny::new(Col::B));
    assert_eq!(ColumnIdAny::new(Col::C), ColumnIdAny::new(Col::C));
}

// ===========================================================================
// 3. THE CUSTOM `Debug` impl — exact-string oracle
// ===========================================================================
//
// `impl Debug for ColumnIdAny` is `debug_struct("ColumnIdAny").
// finish_non_exhaustive()`. It is NEVER invoked by any existing test. The exact
// string distinguishes:
//   * `finish_non_exhaustive()` -> "ColumnIdAny { .. }"
//   * `finish()`                -> "ColumnIdAny"
//   * a struct-name-literal swap -> a different leading token
// so the oracle below kills both a `finish_non_exhaustive()->finish()` mutant
// and a struct-name-literal mutant.

#[test]
fn debug_renders_erased_shape_with_non_exhaustive_braces() {
    let erased = ColumnIdAny::new(Col::A);
    assert_eq!(
        format!("{erased:?}"),
        "ColumnIdAny { .. }",
        "Debug reports the erased shape: the struct name + `{{ .. }}` from \
         finish_non_exhaustive() (finish() would drop the braces)"
    );
}

#[test]
fn debug_is_independent_of_the_erased_concrete_type() {
    // The Debug rendering reports the erased SHAPE, not the concrete id, so it is
    // identical regardless of the underlying type — pinning that the body does
    // not (and cannot) leak the concrete `T`.
    let from_col = ColumnIdAny::new(Col::C);
    let from_other = ColumnIdAny::new(Other::X);
    assert_eq!(format!("{from_col:?}"), "ColumnIdAny { .. }");
    assert_eq!(format!("{from_other:?}"), "ColumnIdAny { .. }");
    assert_eq!(
        format!("{from_col:?}"),
        format!("{from_other:?}"),
        "the erased Debug is identical across concrete id types"
    );
}
