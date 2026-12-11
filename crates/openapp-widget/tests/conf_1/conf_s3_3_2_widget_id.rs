//! §3.2 CONFORMANCE — `WidgetId` shape, privacy, and home crate.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:357–368`) is the NORMATIVE
//! SPEC:
//!
//! ```text
//! /// Opaque stable identifier ... The inner field is genuinely private;
//! /// no public construction.
//! /// Lives in `openapp-geo` (the bottom-of-tree zero-dep crate).
//! pub struct WidgetId { inner: std::num::NonZeroU64 }
//! ```
//!
//! GREEN conformance tests — the code at
//! `crates/openapp-geo/src/widget_id.rs:27` is `pub struct
//! WidgetId(NonZeroU64)` with a private inner field. Each test asserts a
//! doc-claimed property:
//!
//! 1. `WidgetId` is re-exported by `openapp-widget` (so widget code names it)
//!    AND is the SAME type as `openapp_geo::WidgetId` (the canonical home).
//! 2. The inner field is private: no `WidgetId { inner: .. }` struct-literal
//!    and no positional `WidgetId(..)` construction is available to user
//!    code. (The struct-literal form is documented as a prose compile-fail
//!    below — it cannot appear in compiling code; the round-trip via the
//!    runtime-reserved `from_raw`/`raw` accessors is exercised instead.)
//! 3. `WidgetId` is `Copy + Eq + Hash` so it keys the slotmap arena.

use std::collections::HashSet;
use std::num::NonZeroU64;

/// §3.2:360 — `WidgetId` lives in `openapp-geo` and `openapp-widget`
/// re-exports the SAME type. A function that round-trips a value between
/// the two import paths only type-checks if they are identical.
#[test]
fn widget_id_canonical_home_is_openapp_geo() {
    // The arena (in openapp-widget) mints a WidgetId; we name it through
    // BOTH paths and assert they unify.
    let n = NonZeroU64::new(7).unwrap();
    let from_geo: openapp_geo::WidgetId = openapp_geo::WidgetId::from_raw(n);
    let via_widget_reexport: openapp_widget::WidgetId = from_geo; // same type
    assert_eq!(
        via_widget_reexport.raw(),
        n,
        "ARCH §3.2:360 — openapp_widget::WidgetId IS openapp_geo::WidgetId \
         (re-export, single canonical home)"
    );
}

/// §3.2:358/367 — the inner field is private; the only construction path is
/// the runtime-reserved `from_raw(NonZeroU64)`. There is NO public
/// `WidgetId::new(u64)` and NO struct-literal / positional construction
/// available to user code.
///
/// EXACT COMPILE-FAIL FORM (documented in prose because it cannot appear in
/// compiling code):
///
/// ```compile_fail
/// // E0451 / E0423 — private field `inner` / cannot construct tuple struct:
/// let _ = openapp_widget::WidgetId { inner: std::num::NonZeroU64::new(1).unwrap() };
/// // E0423 — `WidgetId` is a struct with a private field, not a fn:
/// let _ = openapp_widget::WidgetId(std::num::NonZeroU64::new(1).unwrap());
/// ```
///
/// Behavioral consequence we CAN assert: the sole sanctioned mint path
/// (`from_raw`, reserved for the runtime) round-trips through `raw`,
/// preserving the niche-filled `NonZeroU64` value.
#[test]
fn widget_id_inner_is_private_round_trips_via_reserved_accessors() {
    let n = NonZeroU64::new(0xDEAD_BEEF).unwrap();
    let id = openapp_widget::WidgetId::from_raw(n);
    assert_eq!(
        id.raw(),
        n,
        "ARCH §3.2:367 — the private NonZeroU64 inner field is reachable \
         only through the runtime-reserved from_raw/raw accessors"
    );
}

/// §3.2:357 — `WidgetId` is `Copy + Eq + Hash` so it can serve as the
/// slotmap arena key and flow through the platform event enum without
/// `clone()` clutter.
#[test]
fn widget_id_is_copy_eq_hash_for_arena_keying() {
    let a = openapp_widget::WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let b = openapp_widget::WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let c = openapp_widget::WidgetId::from_raw(NonZeroU64::new(2).unwrap());

    // Copy: `a` is still usable after being copied into the set.
    let mut set: HashSet<openapp_widget::WidgetId> = HashSet::new();
    set.insert(a);
    set.insert(b);
    set.insert(c);

    assert_eq!(a, b, "ARCH §3.2:357 — equal raw values compare Eq");
    assert_ne!(a, c, "ARCH §3.2:357 — distinct raw values compare not-Eq");
    assert_eq!(
        set.len(),
        2,
        "ARCH §3.2:357 — Hash + Eq dedup: {{1,1,2}} → 2 distinct arena keys"
    );
    // Copy proof: original still readable.
    let _ = a.raw();
}

/// §3.2:357 — `Option<WidgetId>` is niche-filled to the SAME size as
/// `WidgetId` (the NonZeroU64 niche), which the doc calls out as mattering
/// for the focus manager's `Option<WidgetHandle>` and "maybe a widget"
/// locations.
#[test]
fn widget_id_option_is_niche_filled() {
    assert_eq!(
        std::mem::size_of::<Option<openapp_widget::WidgetId>>(),
        std::mem::size_of::<openapp_widget::WidgetId>(),
        "ARCH §3.2:357 — NonZeroU64 inner makes Option<WidgetId> the same \
         size as WidgetId (niche-filled)"
    );
}
