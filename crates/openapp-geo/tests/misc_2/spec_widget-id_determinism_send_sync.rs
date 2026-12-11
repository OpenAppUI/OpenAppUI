//! W6 — `raw()` is a pure deterministic function + `WidgetId: Send + Sync`.
//!
//! accessibility_publish (openapp-widget/src/accessibility_publish.rs:507)
//! documents `accesskit::NodeId(child.raw())` as "a pure function of the
//! WidgetId" — `raw()` must return the identical value on every call and
//! across `Copy` clones. Separately, `WidgetId` crosses the `!Send` signals
//! runtime boundary and is held in widget/platform structs; it is auto
//! `Send + Sync` (a `NonZeroU64`). A future field change that lost the auto
//! traits would break those sites — the bound function below is a compile-fence
//! guarding that.
//!
//! Comparisons EXACT (integer identity); float tolerance N/A.

use core::num::NonZeroU64;
use openapp_geo::WidgetId;

fn nz(n: u64) -> NonZeroU64 {
    NonZeroU64::new(n).expect("non-zero by construction")
}

/// `raw()` is idempotent across repeated calls on the same value.
#[test]
fn raw_is_deterministic_across_calls() {
    let id = WidgetId::from_raw(nz(987654321));
    assert_eq!(
        id.raw(),
        id.raw(),
        "repeated raw() must return the identical value"
    );
}

/// `raw()` is invariant across a `Copy`: a copied id yields the same raw.
#[test]
fn raw_is_invariant_across_copy() {
    let id = WidgetId::from_raw(nz(987654321));
    let copy = id; // Copy
    assert_eq!(id.raw(), copy.raw(), "raw() must be identical after a Copy");
}

/// Compile-fence: `WidgetId` is `Send + Sync`. Losing either (e.g. a future
/// `Rc`/`Cell` field) breaks the cross-boundary usage and fails to compile.
fn req_send_sync<T: Send + Sync>() {}

#[test]
fn widget_id_is_send_sync() {
    req_send_sync::<WidgetId>();
}
