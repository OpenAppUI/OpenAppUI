//! W4 — Derived-trait set pinned exactly to `Clone, Copy, Debug, PartialEq,
//! Eq, Hash` (src/widget_id.rs:26; CRATES.md "Copy/Clone/Eq/Hash/Debug").
//!
//! `Debug` is required by CRATES.md but is never asserted by the inline tests.
//! The PRESENCE of the full derive set is pinned as a compile-fence via a
//! bound function — if any of the six derives is dropped, this file fails to
//! compile (band-aid-immune to derive regressions). `Ord`/`PartialOrd`/
//! `Default`/`Display` are deliberately ABSENT; their absence is documented in
//! the compile-fence comment (a runtime negative assert is impossible in
//! stable Rust without `trybuild`, which is forbidden here).
//!
//! Comparisons EXACT (integer identity / substring); float tolerance N/A.

use core::num::NonZeroU64;
use openapp_geo::WidgetId;

fn nz(n: u64) -> NonZeroU64 {
    NonZeroU64::new(n).expect("non-zero by construction")
}

/// Compile-fence: pins the PRESENCE of the full required derive set. Dropping
/// any of `Copy`, `Eq`, `Hash`, `Debug` (or `Clone`/`PartialEq`, which `Copy`/
/// `Eq` require) makes this fail to compile.
fn req_copy_clone_eq_hash_debug<T: Copy + Clone + Eq + std::hash::Hash + std::fmt::Debug>() {}

/// The derive set is present (compile-time) and `Debug` renders the raw value.
#[test]
fn full_derive_set_present_and_debug_shows_value() {
    req_copy_clone_eq_hash_debug::<WidgetId>();
    let id = WidgetId::from_raw(nz(4242));
    let dbg = format!("{id:?}");
    assert!(!dbg.is_empty(), "Debug output must be non-empty");
    assert!(
        dbg.contains("4242"),
        "Debug must surface the raw value; got {dbg:?}"
    );
}

/// Copy: pass an id by value into a consuming fn, then keep using the original.
#[test]
fn copy_leaves_original_usable() {
    fn consume(_: WidgetId) {}
    let id = WidgetId::from_raw(nz(9));
    consume(id); // moves a *copy*
                 // Original still usable because `WidgetId: Copy`.
    assert_eq!(id.raw().get(), 9);
}

/// Clone yields an equal value.
#[test]
fn clone_equals_original() {
    let id = WidgetId::from_raw(nz(55));
    #[allow(clippy::clone_on_copy)]
    let cloned = id.clone();
    assert_eq!(id, cloned);
}

/// `Eq` is reflexive and symmetric.
#[test]
fn eq_reflexive_and_symmetric() {
    let a = WidgetId::from_raw(nz(8));
    let b = WidgetId::from_raw(nz(8));
    assert_eq!(a, a, "reflexive");
    assert_eq!(a, b);
    assert_eq!(b, a, "symmetric");
}

// ----------------------------------------------------------------------------
// COMPILE-FENCE (traits that MUST stay ABSENT). Uncommenting any must fail to
// compile against the current derive set. A future accidental `derive(Default)`
// would silently fabricate `WidgetId(1)` and break the opacity contract (W3).
//
//   fn req_ord<T: Ord>() {}            req_ord::<WidgetId>();      // no Ord
//   fn req_default<T: Default>() {}    req_default::<WidgetId>();  // no Default
//   fn req_display<T: std::fmt::Display>() {} req_display::<WidgetId>(); // no Display
// ----------------------------------------------------------------------------
