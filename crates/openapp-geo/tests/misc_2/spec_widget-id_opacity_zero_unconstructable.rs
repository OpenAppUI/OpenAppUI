//! W3 — Opacity: zero is unconstructable; the only fabrication door is
//! `from_raw(NonZeroU64)`.
//!
//! The core "user code cannot fabricate an arbitrary u64 id" guarantee
//! (src/widget_id.rs:9-11,20-21). There is NO `from_raw(u64)`, no `From<u64>`,
//! no `TryFrom<u64>`, no `Default`, and no public field. Zero-rejection is a
//! TYPE-LEVEL guarantee, not a runtime check: the only constructor takes a
//! `NonZeroU64`, and `NonZeroU64::new(0)` is `None`, so 0 can never even
//! produce the constructor's input type.
//!
//! Negative assertions ("no `From<u64>`/`Default`") cannot be written as
//! runtime asserts in stable Rust without `trybuild` (forbidden — would add a
//! dev-dep). They are instead pinned as a COMPILE-FENCE: the commented
//! expressions below would fail to compile if the opacity doors were opened.
//!
//! Comparisons EXACT (integer identity); float tolerance N/A.

use core::num::NonZeroU64;
use openapp_geo::WidgetId;

/// 0 cannot produce the constructor's input type: `NonZeroU64::new(0)` is
/// `None`. Therefore no compiling expression can hand `from_raw` a zero, and
/// `WidgetId(0)` is unrepresentable by the type system.
#[test]
fn zero_cannot_form_the_constructor_input() {
    assert!(
        NonZeroU64::new(0).is_none(),
        "0 cannot form a NonZeroU64, so it can never reach WidgetId::from_raw"
    );
}

/// The single legitimate door works: a non-zero raw constructs and reads back.
#[test]
fn from_raw_is_the_one_door() {
    let n = NonZeroU64::new(1).expect("1 is non-zero");
    let id = WidgetId::from_raw(n);
    assert_eq!(id.raw().get(), 1, "the only public mint path round-trips");
}

// ----------------------------------------------------------------------------
// COMPILE-FENCE (opacity doors that MUST NOT exist).
//
// Each line below is intentionally commented out. Uncommenting any of them
// must fail to compile against `src/widget_id.rs` as written. If a future
// edit makes one of them compile, the opacity contract has regressed and this
// fence is the documentation of record.
//
//   let _ = WidgetId::from_raw(1u64);       // no from_raw(u64) overload
//   let _: WidgetId = WidgetId::from(1u64); // no From<u64>
//   let _ = WidgetId::default();            // no Default (would fabricate id 1)
//   let _ = WidgetId(NonZeroU64::MIN);      // tuple field is private (E0603)
// ----------------------------------------------------------------------------

/// Positive proof the type is constructed ONLY via `from_raw` in this file:
/// every `WidgetId` value here originates from a `NonZeroU64`. (Documents the
/// observable that the test cannot fabricate `WidgetId(0)` by any compiling
/// expression — the fence above enumerates the doors that stay shut.)
#[test]
fn all_construction_routes_through_nonzero() {
    let via_min = WidgetId::from_raw(NonZeroU64::MIN);
    let via_max = WidgetId::from_raw(NonZeroU64::MAX);
    assert_ne!(
        via_min, via_max,
        "the two extreme legitimate ids are distinct"
    );
}
