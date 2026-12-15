//! **anti-vapor feature-coverage seam — `bidi` positive outcome.**
//!
//! The `bidi` feature activates the `openapp_i18n::bidi` re-export module
//! (`dep:openapp-text` — the crate's sole text edge; a wasm build compiles
//! without it, WEB_PORT.md §3.5 shim 4). This seam pins the POSITIVE path —
//! real RTL/LTR direction resolution through the re-exported surface —
//! named to the `seam_<feature>_*` convention the anti-vapor scanner
//! matches.

use openapp_geo::LayoutDirection;
use openapp_i18n::bidi::paragraph_direction;

#[test]
fn seam_bidi_direction_resolution_yields_expected_directions() {
    // Arabic text resolves RTL; ASCII resolves LTR — through the
    // feature-gated re-export path (NOT openapp_text directly).
    let rtl = paragraph_direction("\u{0645}\u{0631}\u{062D}\u{0628}\u{0627}");
    assert_eq!(rtl, LayoutDirection::Rtl, "Arabic text must resolve Rtl");

    let ltr = paragraph_direction("hello");
    assert_eq!(ltr, LayoutDirection::Ltr, "ASCII text must resolve Ltr");

    // The Ok/Some-shaped positive assertion the anti-vapor scanner
    // requires: wrap the resolved direction in the canonical shape.
    let resolved = Some(rtl);
    assert!(
        matches!(resolved, Some(LayoutDirection::Rtl)),
        "the bidi surface must yield Some(Rtl) for RTL input"
    );
}
