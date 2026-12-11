//! W7 — Production sentinel + accesskit boundary values round-trip and stay
//! mutually distinct.
//!
//! Downstream crates hard-code specific `NonZeroU64` values:
//!   - `NonZeroU64::MIN` (==1) is the sentinel id in openapp-widgets
//!     (text.rs:627, text_area.rs:1877, text_field.rs:2225);
//!   - `1u64 << 63` is the accesskit `OVERLAY_NODE_ID_BASE` collision boundary
//!     (openapp-widget/src/accessibility_publish.rs:244 — widget `raw()` values
//!     "in practice never set the top bit", overlays reserve [1<<63, MAX]);
//!   - `NonZeroU64::MAX` is the top of the reserved overlay range.
//!
//! This witness pins that these exact values are representable, round-trip
//! bit-exact, and are mutually `!=` — so the downstream reservation arithmetic
//! stays sound.
//!
//! Comparisons EXACT (integer identity); float tolerance N/A.

use core::num::NonZeroU64;
use openapp_geo::WidgetId;

/// The `NonZeroU64::MIN` (==1) sentinel round-trips to exactly 1.
#[test]
fn min_sentinel_round_trips_to_one() {
    let id = WidgetId::from_raw(NonZeroU64::MIN);
    assert_eq!(id.raw(), NonZeroU64::MIN);
    assert_eq!(id.raw().get(), 1, "the widgets sentinel id is exactly 1");
}

/// The accesskit overlay base `1 << 63` is representable and round-trips.
#[test]
fn overlay_base_top_bit_round_trips() {
    let base = NonZeroU64::new(1u64 << 63).expect("1<<63 is non-zero");
    let id = WidgetId::from_raw(base);
    assert_eq!(id.raw(), base);
    assert_eq!(
        id.raw().get(),
        1u64 << 63,
        "the top-bit boundary is bit-exact"
    );
}

/// `NonZeroU64::MAX` (top of the reserved overlay range) round-trips.
#[test]
fn max_round_trips() {
    let id = WidgetId::from_raw(NonZeroU64::MAX);
    assert_eq!(id.raw(), NonZeroU64::MAX);
    assert_eq!(id.raw().get(), u64::MAX);
}

/// The three downstream-hard-coded values are mutually distinct ids.
#[test]
fn the_three_boundary_ids_are_mutually_distinct() {
    let min = WidgetId::from_raw(NonZeroU64::MIN);
    let base = WidgetId::from_raw(NonZeroU64::new(1u64 << 63).unwrap());
    let max = WidgetId::from_raw(NonZeroU64::MAX);
    assert_ne!(min, base);
    assert_ne!(min, max);
    assert_ne!(base, max);
}
