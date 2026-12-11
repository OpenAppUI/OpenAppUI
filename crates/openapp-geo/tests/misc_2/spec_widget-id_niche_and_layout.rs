//! W5 — Niche + ABI layout pinned to absolute bytes.
//!
//! `NonZeroU64` backing makes `Option<WidgetId>` niche-filled and the same
//! size as `WidgetId` (src/widget_id.rs:23-25). This is load-bearing for the
//! focus manager's `Option<WidgetHandle>` and for accessibility_publish's
//! raw-u64 ABI assumption. The inline test only checks
//! `size_of::<Option<WidgetId>>() == size_of::<WidgetId>()`; this witness pins
//! the ABSOLUTE 8 bytes, the alignment match, and the limit of niche-filling
//! (only ONE niche — `Option<Option<WidgetId>>` does NOT collapse to 8).
//!
//! Comparisons EXACT (integer sizes); float tolerance N/A.

use core::mem::{align_of, size_of};
use core::num::NonZeroU64;
use openapp_geo::WidgetId;

/// `WidgetId` is exactly 8 bytes — identical to its `NonZeroU64` backing.
#[test]
fn widget_id_is_eight_bytes() {
    assert_eq!(size_of::<WidgetId>(), 8);
    assert_eq!(size_of::<NonZeroU64>(), 8);
    assert_eq!(size_of::<WidgetId>(), size_of::<NonZeroU64>());
}

/// `Option<WidgetId>` is niche-filled: still exactly 8 bytes (no discriminant
/// word). This is the absolute-bytes form of the inline test.
#[test]
fn option_widget_id_is_niche_filled_to_eight() {
    assert_eq!(
        size_of::<Option<WidgetId>>(),
        8,
        "Option<WidgetId> must reuse the NonZero niche"
    );
}

/// Alignment matches the backing integer.
#[test]
fn alignment_matches_nonzero_backing() {
    assert_eq!(align_of::<WidgetId>(), align_of::<NonZeroU64>());
}

/// Only ONE niche exists: a second `Option` layer cannot be niche-filled, so
/// `Option<Option<WidgetId>>` grows past 8 bytes. Documents the limit so a
/// future reader does not over-assume nested niche-fill.
#[test]
fn second_option_layer_does_not_niche_fill() {
    assert!(
        size_of::<Option<Option<WidgetId>>>() > 8,
        "only one niche; nesting Option must add a discriminant (got {})",
        size_of::<Option<Option<WidgetId>>>()
    );
}
