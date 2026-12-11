//! `not(feature = "skia")` compile-parity stub for the app-wide font-collection
//! install (G117 — wasm compile-parity sweep, see `docs/WEB_PORT.md`).
//!
//! There is no Skia shaper to feed, so there is nothing to install: the call is
//! accepted and reported as a no-op.
//!
//! **Compile ≠ run:** behaviour is UNSPECIFIED beyond "total, panic-free,
//! degenerate" — do not pin tests to it.

/// Stub twin of [`install_font_collection`](super::install_font_collection):
/// no shaper to feed, so nothing is installed and the call reports `false`.
pub fn install_font_collection(_fc: &crate::FontCollection) -> bool {
    false
}

/// Stub twin of [`font_install_generation`](super::font_install_generation):
/// nothing installs under this build, so the generation is always `0`.
pub fn font_install_generation() -> u64 {
    0
}
