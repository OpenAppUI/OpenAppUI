//! CM-1 — `ContextMenuPolicy` enum witnesses.
//!
//! Pins the native-context-menu policy vocabulary that ships next to
//! [`openapp_platform::MenuPolicy`] in `src/error.rs`:
//!
//! 1. `ContextMenuPolicy::default()` is `PlatformNative` — native NSMenu
//!    context menus are the a11y-correct out-of-the-box behavior on
//!    macOS; `InCanvas` is the easy opt-out + the non-macOS / theming /
//!    headless fallback.
//! 2. Both variants round-trip through `Debug` + `PartialEq` (+ `Copy`),
//!    matching `MenuPolicy`'s derive surface.
//!
//! DECOUPLING NOTE (asserted structurally by the imports below):
//! `ContextMenuPolicy` is a distinct type from `MenuPolicy` — ARCH §11.3's
//! `MenuPolicy` governs the menu BAR only; right-click context menus are
//! policy-keyed independently.

#![forbid(unsafe_code)]

use openapp_platform::ContextMenuPolicy;

// SEAM-TEST-TAXONOMY: cell=CM-1 × L1; kind=default-witness; mechanism=ContextMenuPolicy::default() elects PlatformNative
#[test]
fn context_menu_policy_default_is_platform_native() {
    assert_eq!(
        ContextMenuPolicy::default(),
        ContextMenuPolicy::PlatformNative,
        "native context menus must be the out-of-the-box default; \
         InCanvas is the opt-out"
    );
}

// SEAM-TEST-TAXONOMY: cell=CM-1 × L1; kind=derive-witness; mechanism=both variants round-trip Debug + PartialEq + Copy
#[test]
fn context_menu_policy_variants_debug_and_partial_eq_roundtrip() {
    let native = ContextMenuPolicy::PlatformNative;
    let in_canvas = ContextMenuPolicy::InCanvas;

    // PartialEq: reflexive per variant, distinct across variants.
    assert_eq!(native, ContextMenuPolicy::PlatformNative);
    assert_eq!(in_canvas, ContextMenuPolicy::InCanvas);
    assert_ne!(native, in_canvas);

    // Copy: a by-value use does not move the binding.
    let copied = native;
    assert_eq!(copied, native);

    // Debug: each variant renders its own name (the `{policy:?}`
    // rendering `PlatformError` relies on for its Display arms).
    assert_eq!(format!("{native:?}"), "PlatformNative");
    assert_eq!(format!("{in_canvas:?}"), "InCanvas");
}
