//! `not(feature = "skia")` compile-parity stub for host font-family
//! enumeration (wasm compile-parity sweep — see `docs/WEB_PORT.md`).

extern crate alloc;

/// Stub twin of the real `available_font_families` — there is no platform
/// font manager to enumerate, so the list is empty.
pub fn available_font_families() -> alloc::vec::Vec<alloc::string::String> {
    alloc::vec::Vec::new()
}
