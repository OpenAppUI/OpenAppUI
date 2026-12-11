//! Architecture-conformance guard for the single canonical `CursorIcon`
//! (ARCHITECTURE.md §5.4).
//!
//! The cursor-shape vocabulary is hosted ONCE in the zero-dependency
//! `openapp-geo` leaf. `openapp-style` (a public vocabulary re-export) and
//! `openapp-platform` (the OS cursor sink) both RE-EXPORT that
//! one type rather than mirroring it. This replaces the prior hand-mirror
//! anti-drift guard, which parsed two enum bodies and asserted variant parity —
//! that failure mode no longer exists, because there is only one enum.
//!
//! The invariant that matters now is that the consolidation can't silently
//! re-fork: if anyone re-introduces a separate `CursorIcon` enum in
//! `openapp-style` or `openapp-platform`, one of these `TypeId`s diverges from
//! the canonical geo type and this guard goes RED.
//!
//! No `unsafe`; type-identity only.

use std::any::TypeId;

// SPEC: ARCH §5.4 — ONE canonical `CursorIcon`, hosted in `openapp-geo`,
// re-exported by both `openapp-style` and `openapp-platform`. All three paths
// MUST resolve to the identical type.
#[test]
fn cursor_icon_is_one_canonical_geo_type_per_arch_5_4() {
    let geo = TypeId::of::<openapp_geo::CursorIcon>();
    assert_eq!(
        TypeId::of::<openapp_style::CursorIcon>(),
        geo,
        "ARCH §5.4: openapp_style::CursorIcon must be a re-export of \
         openapp_geo::CursorIcon, not a separate mirror enum."
    );
    assert_eq!(
        TypeId::of::<openapp_platform::CursorIcon>(),
        geo,
        "ARCH §5.4: openapp_platform::CursorIcon must be a re-export of \
         openapp_geo::CursorIcon, not a separate mirror enum."
    );
}
