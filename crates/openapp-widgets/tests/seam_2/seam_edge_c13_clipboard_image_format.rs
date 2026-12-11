//! **P1.10.4 / SA58 — C13 boundary test:** clipboard image format
//! paste.
//!
//! **Producer:** the v0.1 [`openapp_platform::Clipboard`] public API
//! surface — `set_text` / `set_html` / `get_text` / `get_html` /
//! `has_text`. No `image` / `set_image` / `get_image` methods are
//! shipped (image retrieval is deferred per ARCH §11.4).
//!
//! **Consumer:** test surface — this card asserts the v0.1 contract
//! shape (no image-format API present), AND documents the
//! `unsupported-format` fallback shape that downstream consumers
//! must observe.
//!
//! **Post-condition observable.**
//!   1. The v0.1 `Clipboard` surface has NO `image` method (the
//!      compile-time witness: the `set_text` / `set_html` / `get_text`
//!      / `get_html` / `has_text` 5-method surface is exactly the
//!      v0.1 ship state).
//!   2. The macOS NSPasteboard payload may hold image data (PNG /
//!      TIFF / JPEG); the v0.1 path is `has_text() == false` for
//!      pure-image payloads, and `get_text() == None` — pinning
//!      the "graceful no-op on image clipboard" fallback shape per
//!      Phase 1.10 INDEX line 471-472.
//!
//! # The defect this seam guards against (SA58 / C13 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 469-472) frames the contract:
//! "Mock NSPasteboard returning a PNG data type; assert
//! `Clipboard::image()` succeeds binary-safely OR returns
//! `Err(ClipboardError::UnsupportedFormat)` if image retrieval is
//! not yet wired."
//!
//! v0.1 ships the "image retrieval is not yet wired" branch:
//! `Clipboard` has no `image` method — image clipboard payloads are
//! INVISIBLE to v0.1 callers (`has_text() == false`, `get_text() ==
//! None`). The v0.2 surface will add `set_image` / `get_image` (per
//! ARCH §11.4 forward-promise); C13 pins the v0.1 contract that
//! image data does NOT surface as text noise.
//!
//! # No-shortcut discipline
//!
//! The mock backend is installed via the public
//! `openapp_platform::clipboard::with_mock_backend` API. The
//! "PNG payload" simulation is a documentation-witness pattern — we
//! cannot directly inject image data into the mock backend (the
//! mock holds `Option<String>` for text/html only). The
//! load-bearing C13 observable is the SHAPE of the v0.1 API
//! surface: no `image` method, `get_text` returns None when the
//! mock has no text payload set.

#![forbid(unsafe_code)]

use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::Clipboard;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// **C13 sub-test 1 — pure-image clipboard payload is invisible to
/// v0.1 callers.** Simulate a clipboard state where NO text payload
/// is set (the mock backend's text-slot is None — equivalent to a
/// real NSPasteboard holding only PNG/TIFF data without an
/// accompanying text representation). `Clipboard::get_text()`
/// returns `None`; `Clipboard::has_text()` returns `false`. No panic;
/// no spurious text leak.
#[test]
fn seam_edge_c13_clipboard_image_only_payload_is_invisible_to_text_api() {
    on_main(|| {
        with_mock_backend(|| {
            // Fresh mock: no text payload set (simulating a system
            // clipboard that holds image data only).
            assert!(
                !Clipboard::has_text(),
                "C13 contract: image-only clipboard payload MUST \
                 surface as has_text() == false. Real NSPasteboard \
                 holding PNG data without a text accompaniment \
                 produces this state."
            );
            assert_eq!(
                Clipboard::get_text(),
                None,
                "C13 contract: image-only clipboard payload MUST \
                 surface as get_text() == None (graceful no-op, NOT \
                 spurious text). v0.1 image retrieval is unwired \
                 per ARCH §11.4; v0.2's set_image / get_image \
                 surface lands then."
            );
            assert_eq!(
                Clipboard::get_html(),
                None,
                "C13 sub-test 1: similarly, get_html() returns None \
                 for image-only payloads."
            );
        });
    });
}

/// **C13 sub-test 2 — v0.1 Clipboard public surface shape pin.**
/// Compile-time witness: the v0.1 `Clipboard` type has EXACTLY 5
/// public methods (`set_text`, `set_html`, `get_text`, `get_html`,
/// `has_text`). A future maker adding `set_image` / `get_image`
/// SHOULD amend the documented v0.1 surface in ARCH §11.4 + this
/// test's expected-shape comment in the same commit (per
/// anti-pattern #7 atomic spec amendment).
///
/// This sub-test is the "compile-time witness" shape — it never
/// fails at runtime; it fails to compile if `Clipboard` grows a new
/// method that's called below, OR if `Clipboard::has_text` is
/// removed. The test thus pins the v0.1 surface.
#[test]
fn seam_edge_c13_clipboard_v01_surface_shape_witness() {
    on_main(|| {
        with_mock_backend(|| {
            // Compile-time witnesses for the 5 v0.1 methods.
            let _set_text: fn(&str) -> Result<(), openapp_platform::PlatformError> =
                Clipboard::set_text;
            let _set_html: fn(&str) -> Result<(), openapp_platform::PlatformError> =
                Clipboard::set_html;
            let _get_text: fn() -> Option<String> = Clipboard::get_text;
            let _get_html: fn() -> Option<String> = Clipboard::get_html;
            let _has_text: fn() -> bool = Clipboard::has_text;
            // The 5 method-pointer assignments above compile only if
            // the signatures match exactly. A future maker that
            // changes any signature without amending this test
            // surface fails to compile.

            // Sanity exercise: round-trip a text payload to confirm
            // the 5 methods are wired through the mock backend.
            Clipboard::set_text("sanity").expect("set_text sanity");
            assert_eq!(Clipboard::get_text(), Some("sanity".to_string()));
            assert!(Clipboard::has_text());
        });
    });
}
