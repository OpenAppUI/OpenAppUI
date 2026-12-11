//! W1 — Exhaustive round-trip of `WidgetId::from_raw` / `WidgetId::raw`.
//!
//! Contract (src/widget_id.rs:33-41): `from_raw(n).raw() == n` for every
//! `NonZeroU64 n`, exact and lossless. The inline test in the crate covers
//! only `n == 42`; a `raw()` that masked/shifted bits would still pass at 42
//! but fail at the extremes of the domain. This witness pins the extremes
//! (`MIN`, `MAX`, the accesskit top-bit boundary `1<<63`, and `(1<<63)-1`)
//! plus a proptest sweep over the whole non-zero `u64` domain.
//!
//! Comparisons are EXACT integer identity — `WidgetId` is backed by
//! `NonZeroU64`, so float tolerance is N/A throughout (hard rule 4: the
//! contract is exact).

use core::num::NonZeroU64;
use openapp_geo::WidgetId;
use proptest::prelude::*;

/// EXACT round-trip at the extreme / boundary values of the `NonZeroU64`
/// domain that downstream crates hard-code (sentinels + accesskit overlay
/// base). A bit-masking `raw()` survives `n == 42` but dies here.
#[test]
fn round_trip_exact_at_domain_extremes() {
    let cases: [u64; 4] = [
        1,                // NonZeroU64::MIN — the production sentinel id.
        u64::MAX,         // NonZeroU64::MAX — top of the domain.
        1u64 << 63,       // accesskit OVERLAY_NODE_ID_BASE collision boundary.
        (1u64 << 63) - 1, // largest value with the top bit clear.
    ];
    for raw in cases {
        let n = NonZeroU64::new(raw).expect("case is non-zero by construction");
        let id = WidgetId::from_raw(n);
        // EXACT: the NonZeroU64 comes back identical.
        assert_eq!(id.raw(), n, "from_raw({raw}).raw() must equal the input");
        // EXACT at the u64 layer too — no truncation / sign games.
        assert_eq!(id.raw().get(), raw, "round-trip must be bit-exact at {raw}");
    }
}

/// `NonZeroU64::MIN` and `NonZeroU64::MAX` constants round-trip identically.
#[test]
fn round_trip_named_min_max_constants() {
    assert_eq!(WidgetId::from_raw(NonZeroU64::MIN).raw(), NonZeroU64::MIN);
    assert_eq!(WidgetId::from_raw(NonZeroU64::MAX).raw(), NonZeroU64::MAX);
}

proptest! {
    /// EXACT round-trip over the ENTIRE non-zero `u64` domain. Filtering 0
    /// out keeps the input constructible (0 cannot make a `NonZeroU64`).
    #[test]
    fn round_trip_exact_over_full_domain(raw in any::<u64>().prop_filter("non-zero", |&n| n != 0)) {
        let n = NonZeroU64::new(raw).expect("filtered to non-zero");
        let id = WidgetId::from_raw(n);
        prop_assert_eq!(id.raw(), n);
        prop_assert_eq!(id.raw().get(), raw);
    }
}
