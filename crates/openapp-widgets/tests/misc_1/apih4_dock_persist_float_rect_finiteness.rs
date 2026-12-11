//! **api-harden4 mutation-kill — EVERY arm of the `Float` rect finiteness gate
//! in `LayoutSnapshot::from_bytes` must reject independently.**
//!
//! `decode_node`'s `Float` arm guards a stored blob with ONE compound condition:
//!
//! ```text
//! if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() { return None; }
//! ```
//!
//! The existing witness `dock_core_persist_carve_airtight::
//! from_bytes_rejects_nonfinite_float_rect` builds a single blob with `x = NaN`
//! **and** `w = +Inf` and its `y` / `h` finite. Because the four arms are OR'd,
//! that one blob is rejected by the `x` arm alone — so DELETING the `y` arm, the
//! `h` arm, or both leaves it (and the `apih3_dock_persist_fuzz` round-trip /
//! garbage-bytes properties, whose generators only ever emit finite rects and
//! whose garbage assertions only check "no panic") entirely GREEN. Measured: the
//! `!y.is_finite() || !h.is_finite()` deletion survived all 4751
//! `openapp-widgets` tests.
//!
//! What that lets through is a real defect, not a formality. `from_bytes` reads
//! UNTRUSTED bytes — a stale, foreign, or bit-rotted stored arrangement — and the
//! documented contract (DOCK-CORE #11) is that a non-finite numeric degrades to
//! `None` so the app falls back to the default arrangement. A NaN `y` or a `+Inf`
//! `height` that survives the decode is restored into a live `DockLayout::Float`
//! and NaN-positions / infinitely-sizes the floating panel.
//!
//! **Method (band-aid-immune, layout-agnostic).** The blob is a REAL
//! `to_bytes()` encoding of a legal `Float` tree whose four rect components are
//! four DISTINCT, exactly-binary-representable sentinels. Exactly one sentinel's
//! four little-endian bytes are then overwritten with the bad pattern, so each
//! assertion isolates exactly one arm. Nothing hardcodes the record layout or the
//! private tag bytes — the patch site is located by searching for the sentinel —
//! and `patch_f32` asserts the sentinel occurs exactly ONCE, so an encoding
//! change fails loudly instead of silently patching the wrong field. The
//! un-patched blob is asserted to decode first, so every `None` below is
//! attributable to the finiteness gate and not to an unrelated decode failure.
//!
//! `Leaf` / `Float` construction + the byte codec touch NO `Signal` (only the
//! `Tabbed` variant holds one), so this runs bare — the same discipline as
//! `apih3_dock_persist_fuzz` and the `persist.rs` in-module unit tests.
#![forbid(unsafe_code)]

use openapp_widgets::{DockLayout, LayoutSnapshot};

/// Four distinct, exactly-representable f32 sentinels (n/32 ⇒ exact in binary32)
/// — one per rect component, so a patch can target a single component.
const SENTINEL_X: f32 = 0.406_25; // 13/32
const SENTINEL_Y: f32 = 0.656_25; // 21/32
const SENTINEL_W: f32 = 1.406_25; // 45/32
const SENTINEL_H: f32 = 2.406_25; // 77/32

/// Overwrite the (unique) little-endian `f32` occurrence of `sentinel` with
/// `replacement`. Asserts the sentinel occurs EXACTLY once so the patch is
/// unambiguous.
fn patch_f32(blob: &mut [u8], sentinel: f32, replacement: f32) {
    let needle = sentinel.to_le_bytes();
    let hits: Vec<usize> = blob
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == needle)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "sentinel {sentinel} must occur exactly once in the encoded blob (found \
         {}) — the LayoutSnapshot encoding changed shape, so this patch can no \
         longer isolate one rect component",
        hits.len()
    );
    blob[hits[0]..hits[0] + 4].copy_from_slice(&replacement.to_le_bytes());
}

/// `Float { panel, rect: (X, Y, W, H) sentinels, base: Leaf }` — a legal tree
/// whose encoding carries all four sentinels exactly once each.
fn sentinel_float_blob() -> Vec<u8> {
    let tree = DockLayout::Float {
        panel: openapp_widgets::DockPanelId::named("7"),
        rect: openapp_geo::space::Rect::new(SENTINEL_X, SENTINEL_Y, SENTINEL_W, SENTINEL_H),
        base: Box::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("8"))),
    };
    tree.to_snapshot().to_bytes()
}

/// The four components, each named for the assertion message.
const COMPONENTS: &[(&str, f32)] = &[
    ("origin.x", SENTINEL_X),
    ("origin.y", SENTINEL_Y),
    ("size.width", SENTINEL_W),
    ("size.height", SENTINEL_H),
];

#[test]
fn each_float_rect_component_rejects_non_finite_independently() {
    // Pre-condition: the un-patched sentinel blob is a LEGAL snapshot, so every
    // rejection below is attributable to the patched component alone.
    assert!(
        LayoutSnapshot::from_bytes(&sentinel_float_blob()).is_ok(),
        "the un-patched sentinel Float blob must decode — otherwise the \
         per-component assertions below prove nothing"
    );

    for &(name, sentinel) in COMPONENTS {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut blob = sentinel_float_blob();
            patch_f32(&mut blob, sentinel, bad);
            assert!(
                LayoutSnapshot::from_bytes(&blob).is_err(),
                "DOCK-CORE #11: a stored blob whose Float rect {name} is {bad} must \
                 decode to None (graceful degrade to the default arrangement). It \
                 decoded instead — the `!{}.is_finite()` arm of the Float gate is \
                 gone, and the restored DockLayout::Float carries a non-finite \
                 rect straight into carve_regions.",
                name.rsplit('.').next().unwrap_or(name)
            );
        }
    }
}

/// Sibling sanity: the gate rejects ONLY non-finite reads. A `Float` whose rect
/// is entirely finite — including a zero-size rect and negative origins, both
/// legitimate stored values — still round-trips. Pins that a future
/// over-tightening of the gate (e.g. also rejecting `0.0` or negatives) is a
/// deliberate, witnessed choice.
#[test]
fn finite_float_rects_including_degenerate_ones_still_round_trip() {
    for rect in [
        openapp_geo::space::Rect::new(SENTINEL_X, SENTINEL_Y, SENTINEL_W, SENTINEL_H),
        openapp_geo::space::Rect::new(0.0, 0.0, 0.0, 0.0),
        openapp_geo::space::Rect::new(-120.5, -7.25, 640.0, 480.0),
        openapp_geo::space::Rect::new(f32::MIN, f32::MAX, f32::MAX, 1.0),
    ] {
        let tree = DockLayout::Float {
            panel: openapp_widgets::DockPanelId::named("7"),
            rect,
            base: Box::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("8"))),
        };
        let snap = tree.to_snapshot();
        let decoded = LayoutSnapshot::from_bytes(&snap.to_bytes())
            .unwrap_or_else(|e| panic!("a finite Float rect {rect:?} must decode: {e}"));
        assert_eq!(snap, decoded, "snapshot not value-stable for {rect:?}");
        assert_eq!(
            tree,
            DockLayout::restore(&decoded),
            "restore diverged for {rect:?}"
        );
    }
}
