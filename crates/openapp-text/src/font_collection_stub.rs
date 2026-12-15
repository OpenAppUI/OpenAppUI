//! `not(feature = "skia")` compile-parity stub for [`FontCollection`]
//! (wasm compile-parity sweep — see
//! `docs/WEB_PORT.md`).
//!
//! There is no font manager to enumerate and no shaper to feed, so the
//! stub accepts and drops every registration/configuration call and
//! resolves every codepoint to the empty family list.
//!
//! **Compile ≠ run:** behavior is UNSPECIFIED beyond "total, panic-free,
//! degenerate" — do not pin tests to it.

extern crate alloc;

use core::ops::RangeInclusive;
use openapp_geo::Locale;

/// Compile-parity stub of the multi-script font-fallback collection (see
/// the module docs). Holds no font state.
pub struct FontCollection {}

impl FontCollection {
    /// Stub twin of the empty-collection constructor.
    pub fn new() -> Self {
        Self {}
    }

    /// Stub twin of the macOS default-chain constructor — there is no
    /// platform font manager, so this equals [`Self::new`].
    pub fn with_default_chain() -> Self {
        Self::new()
    }

    /// Compile-parity registration of a validated Font.
    /// The no-Skia decoder reports unsupported rendering and cannot produce a
    /// Font; registration retains the real backend's infallible signature.
    pub fn register_font(&mut self, _font: &crate::Font, _family: &str) {}

    /// Stub chain registration: accepted and dropped.
    pub fn set_fallback_chain(&mut self, _range: RangeInclusive<u32>, _families: &[&str]) {}

    /// Stub default-fallback registration: accepted and dropped.
    pub fn set_default_fallback(&mut self, _families: &[&str]) {}

    /// Stub family alias (G117): accepted and dropped (no shaper to feed).
    // AP#11-DEFERRED: G117 alias-builder parity stub; example caller lands post-wave-4 (live consumer: CoWriterOA via WidgetApp::with_font_collection)
    pub fn set_family_alias(&mut self, _from: &str, _to: &str) {}

    /// Stub locale hook: accepted and dropped.
    pub fn set_locale(&mut self, _locale: &Locale) {}

    /// Stub resolution: every codepoint resolves to the empty family list.
    pub fn resolve_for_locale(
        &self,
        _codepoint: u32,
        _locale: &Locale,
    ) -> alloc::vec::Vec<alloc::string::String> {
        alloc::vec::Vec::new()
    }
}

impl Default for FontCollection {
    fn default() -> Self {
        Self::new()
    }
}
