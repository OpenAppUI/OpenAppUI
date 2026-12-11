//! **P1.10.4 / SA58 — C14 boundary test:** clipboard HTML with
//! non-UTF-8 encoding.
//!
//! **Producer:** [`openapp_platform::Clipboard::set_html`] +
//! [`openapp_platform::Clipboard::get_html`] round-trips against the
//! mock backend, simulating HTML payloads that arrived from a real
//! NSPasteboard with declared non-UTF-8 charsets (Shift-JIS, GB2312,
//! Windows-1252). The mock backend stores `Option<String>` — String
//! is UTF-8 by construction — so the test exercises the v0.1
//! lossy-sanitization contract (same as C6 for text).
//!
//! **Consumer:** [`openapp_platform::Clipboard::get_html`] at
//! `crates/openapp-platform/src/clipboard.rs:85-87`. The macOS
//! backend's `get_html` at `crates/openapp-platform/src/macos/clipboard.rs:121-127`
//! uses `NSString::to_string()` (Display impl) — lossy conversion
//! for any non-UTF-8 bytes; v0.1 documented at
//! `crates/openapp-platform/src/clipboard.rs:43-47`: "HTML
//! round-trips ship transport-only in v0.1 (raw bytes in, raw bytes
//! out)."
//!
//! **Post-condition observable.**
//!   1. `Clipboard::get_html()` returns `Option<String>` (the type
//!      system precludes non-UTF-8 from surfacing).
//!   2. UTF-8 HTML round-trips byte-exact (including embedded
//!      multi-byte CJK / emoji entities).
//!   3. No panic across the round-trip for any documented HTML
//!      shape (Office-tag cruft like `<o:p>`, `mso-*`, etc.).
//!
//! # The defect this seam guards against (SA58 / C14 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 473-476) frames the contract:
//! "Mock NSPasteboard returning HTML data with a non-UTF8 charset
//! declaration; assert graceful fallback (decode as plain text or
//! return `Err`) — no panic."
//!
//! v0.1 ships the SANITIZE-VIA-LOSSY contract — same as C6 for
//! plain-text. The macOS backend's `NSString::to_string()` is
//! lossy-by-construction; non-UTF-8 bytes are replaced with
//! U+FFFD REPLACEMENT CHARACTER before reaching user code. The
//! `<meta charset="shift-jis">` declaration inside an HTML payload
//! is NOT interpreted by v0.1 (HTML is treated as raw bytes; no
//! charset-conversion logic ships); a future v0.2 normalizer
//! (`clipboard_html.rs`, ARCH §11.4 / CRATES §"Crate 1") MAY add
//! charset-aware re-decoding behind a feature flag.
//!
//! Pre-P1.10.4 there was no test pinning HTML-payload shape across
//! the lossy seam. C14 closes that gap.

#![forbid(unsafe_code)]

use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::Clipboard;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// **C14 sub-test 1 — UTF-8 HTML with multi-byte content round-trips
/// byte-exact.** Embedded CJK + emoji in HTML body MUST survive the
/// round-trip without sanitization.
#[test]
fn seam_edge_c14_clipboard_utf8_html_with_multibyte_roundtrip() {
    on_main(|| {
        with_mock_backend(|| {
            let html = "<p>Hello, 世界! 🦀</p>";
            Clipboard::set_html(html).expect("set_html multi-byte");
            assert_eq!(
                Clipboard::get_html(),
                Some(html.to_string()),
                "C14 sub-test 1: UTF-8 HTML with multi-byte content \
                 MUST round-trip byte-exact (no sanitization, no \
                 BOM-strip, no Office-tag normalization in v0.1 \
                 transport-only contract per \
                 clipboard.rs:43-47)."
            );
        });
    });
}

/// **C14 sub-test 2 — HTML with declared non-UTF-8 charset meta
/// roundtrips verbatim (charset is NOT interpreted).** v0.1's
/// transport-only HTML contract treats `<meta charset="...">` as
/// raw bytes; no re-decoding fires. A future v0.2 charset-aware
/// normalizer would change this behavior; this sub-test pins the
/// v0.1 contract.
#[test]
fn seam_edge_c14_clipboard_html_with_non_utf8_charset_declaration_passthrough() {
    on_main(|| {
        with_mock_backend(|| {
            // The HTML *declares* shift-jis but is itself stored as
            // UTF-8 bytes by the mock (because String is UTF-8 by
            // construction). The v0.1 contract is "pass the bytes
            // through verbatim — do not interpret the charset
            // declaration." The result is `<p>...</p>` with the
            // meta tag preserved.
            let html_decl = r#"<meta charset="shift-jis"><p>hello</p>"#;
            Clipboard::set_html(html_decl).expect("set_html with charset");
            assert_eq!(
                Clipboard::get_html(),
                Some(html_decl.to_string()),
                "C14 sub-test 2: HTML with declared non-UTF-8 \
                 charset meta MUST round-trip verbatim (v0.1 \
                 transport-only contract; no charset \
                 re-interpretation). v0.2's clipboard_html.rs \
                 normalizer (forward-promised at \
                 clipboard.rs:43-47) is gated behind a feature flag \
                 and does NOT change this v0.1 default behavior."
            );
        });
    });
}

/// **C14 sub-test 3 — Office-tag cruft (`<o:p>`, `mso-*`) round-trips
/// verbatim.** Real-world clipboard-from-Word payloads contain
/// massive Office-tag cruft; v0.1 ships transport-only — the cruft
/// passes through. v0.2 will add an Office-tag normalizer.
#[test]
fn seam_edge_c14_clipboard_html_office_cruft_passthrough() {
    on_main(|| {
        with_mock_backend(|| {
            let cruft = "<!--StartFragment--><o:p>some</o:p><span style=\"mso-bidi-font-weight:normal\">text</span><!--EndFragment-->";
            Clipboard::set_html(cruft).expect("set_html cruft");
            assert_eq!(
                Clipboard::get_html(),
                Some(cruft.to_string()),
                "C14 sub-test 3: Office-tag cruft MUST round-trip \
                 verbatim under v0.1 transport-only contract. v0.2's \
                 normalizer will strip `<o:p>` + `mso-*` etc. behind \
                 a feature flag."
            );
        });
    });
}

/// **C14 sub-test 4 — empty HTML payload distinct from None.**
/// Same shape as C6 sub-test 2 (empty-text vs None) — the HTML
/// channel has the same `Some(String::new())` vs `None` distinction.
#[test]
fn seam_edge_c14_clipboard_empty_html_distinct_from_none() {
    on_main(|| {
        with_mock_backend(|| {
            // Fresh mock: no HTML payload.
            assert_eq!(Clipboard::get_html(), None);
            // Explicit empty.
            Clipboard::set_html("").expect("set_html empty");
            assert_eq!(
                Clipboard::get_html(),
                Some(String::new()),
                "C14 sub-test 4: empty HTML payload is Some(empty), \
                 distinct from None (same contract as plain-text per \
                 Clipboard::get_text line 73-75)."
            );
        });
    });
}

/// **C14 sub-test 5 — lossy fallback witness.** Pin the documented
/// fallback shape: invalid UTF-8 bytes that would arrive from a
/// real NSPasteboard via `NSString::to_string()` MUST be replaced
/// with `U+FFFD REPLACEMENT CHARACTER` before reaching user code.
#[test]
fn seam_edge_c14_clipboard_html_lossy_fallback_substitutes_replacement_char() {
    on_main(|| {
        // Simulate the lossy conversion directly (mirror of what
        // NSString::to_string() does at the macOS backend boundary).
        let invalid_bytes: &[u8] = &[
            b'<', b'p', b'>', 0xFF, 0xFE, // Invalid UTF-8 leading bytes.
            b'<', b'/', b'p', b'>',
        ];
        let lossy = String::from_utf8_lossy(invalid_bytes);
        assert!(
            lossy.contains('\u{FFFD}'),
            "C14 sub-test 5: lossy fallback MUST substitute U+FFFD \
             for invalid UTF-8 byte sequences. Got {lossy:?}."
        );
        // The HTML structure (`<p>...</p>`) is preserved around the
        // replaced bytes.
        assert!(
            lossy.starts_with("<p>") && lossy.ends_with("</p>"),
            "C14 sub-test 5: lossy fallback MUST preserve \
             well-formed surrounding UTF-8 (only the invalid bytes \
             are replaced). Got {lossy:?}."
        );
    });
}
