//! Integration test for the public `Clipboard` associated-fn API.
//!
//! Uses the `__test-mock-os` feature to swap in a per-thread mock backend;
//! the test never touches the real NSPasteboard, so it is platform-
//! independent and safe to run in CI on any host.
//!
//! Activated by the `__test-mock-os` feature flag. Without the flag the
//! integration test compiles to a no-op (the body is gated). Run via:
//!
//! ```bash
//! cargo test -p openapp-platform --features __test-mock-os --test clipboard_mock
//! ```

use openapp_platform::Clipboard;

#[test]
fn clipboard_text_roundtrip_via_public_api() {
    openapp_platform::clipboard::with_mock_backend(|| {
        // ASCII round-trip.
        Clipboard::set_text("hello").expect("set_text ascii");
        assert_eq!(Clipboard::get_text(), Some("hello".to_string()));

        // Non-ASCII (UTF-8 multi-byte + emoji) — exercises the NSString
        // bridge's UTF-8 encoding path in real builds; trivially passes
        // for the mock.
        Clipboard::set_text("héllo 🦀").expect("set_text non-ascii");
        assert_eq!(Clipboard::get_text(), Some("héllo 🦀".to_string()));

        // Empty string is distinct from absence.
        Clipboard::set_text("").expect("set_text empty");
        assert_eq!(Clipboard::get_text(), Some(String::new()));

        // HTML round-trip on the same backend instance. Within one write
        // generation, HTML occupies its own NSPasteboardType slot.
        Clipboard::set_html("<p>hi</p>").expect("set_html");
        assert_eq!(Clipboard::get_html(), Some("<p>hi</p>".to_string()));

        // A later write WIPES the previously-held formats: the real
        // NSPasteboard calls clearContents() before every setString:forType:
        // (clipboard.rs:53-55; macos/clipboard.rs write_string). So writing
        // text after HTML leaves HTML absent — there is a single surviving
        // write generation, NOT independent persistent slots.
        Clipboard::set_text("plain").expect("set_text after html");
        assert_eq!(Clipboard::get_text(), Some("plain".to_string()));
        assert_eq!(
            Clipboard::get_html(),
            None,
            "a later write wipes other formats, per NSPasteboard \
             clearContents (clipboard.rs:53-55)"
        );

        // Reverse direction: writing HTML after text wipes the text slot.
        Clipboard::set_html("<b>again</b>").expect("set_html after text");
        assert_eq!(Clipboard::get_html(), Some("<b>again</b>".to_string()));
        assert_eq!(Clipboard::get_text(), None);
    });
}

/// `Clipboard::has_text` is a constant-time TYPE-AVAILABILITY probe: it must
/// answer "is a text type advertised?" WITHOUT decoding the payload
/// (ARCHITECTURE.md §11.4 L4512-4518; the real backend uses
/// `availableTypeFromArray:`, never `stringForType:`). This public-surface
/// guard witnesses the no-decode mechanism via the mock's decode counter
/// (bumped at the top of get_text/get_html). Routing has_text through
/// `stringForType:` decode turns this RED.
#[test]
fn clipboard_has_text_is_nondecoding_probe() {
    openapp_platform::clipboard::with_mock_backend(|| {
        Clipboard::set_text("probe").expect("set_text");
        let _ = openapp_platform::clipboard::take_mock_decode_calls();
        assert!(Clipboard::has_text());
        assert_eq!(
            openapp_platform::clipboard::mock_decode_calls(),
            0,
            "has_text must be a type-availability probe — it must NOT call \
             the decode path (get_text/stringForType:)"
        );

        // An HTML-only slot does NOT advertise text.
        Clipboard::set_html("<p/>").expect("set_html");
        assert!(!Clipboard::has_text());
    });
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ SECURITY §4.1 CLIPBOARD READ CAP — NOW ENFORCED (audit-2026-09 A5-07)  │
// │                                                                        │
// │ §4.1 mandates a 64 MB text / 8 MB HTML READ cap + a                    │
// │ ClipboardPasteRefused record (reject + log oversized payloads on the │
// │ read path). Previously v0.1-DEFERRED — get_text/get_html copied        │
// │ UNBOUNDED bytes and this file's tripwire pinned that gap. A5-07        │
// │ implements the cap in the contract layer                              │
// │ (clipboard::{get_text,get_html} → enforce_read_cap), so an oversized   │
// │ read now returns None + records a ClipboardPasteRefused. The tripwire below    │
// │ is FLIPPED to its documented post-cap form: it asserts the rejection.  │
// └──────────────────────────────────────────────────────────────────────┘
/// A5-07 WITNESS — an over-cap HTML read is REJECTED (SECURITY §4.1, 8 MiB).
///
/// A payload one byte over [`MAX_CLIPBOARD_HTML_BYTES`] set on the mock
/// pasteboard reads back as `None` (paste rejected, NOT the verbatim bytes),
/// and `Clipboard::take_paste_refused()` yields the `ClipboardPasteRefused` event with
/// the offending format/len/cap. This is the flipped former tripwire — it used
/// to assert the UNBOUNDED passthrough its own docstring said must change when
/// the cap landed.
// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=mechanism-witness; mechanism=clipboard-read-capped
#[test]
fn clipboard_html_read_over_cap_is_rejected() {
    use openapp_platform::{ClipboardFormat, ClipboardPasteRefused, MAX_CLIPBOARD_HTML_BYTES};
    openapp_platform::clipboard::with_mock_backend(|| {
        let oversized_len = MAX_CLIPBOARD_HTML_BYTES + 1;
        // Single-byte ASCII fill: byte-length == char-length, unambiguous.
        let payload = "a".repeat(oversized_len);
        assert!(
            payload.len() > MAX_CLIPBOARD_HTML_BYTES,
            "payload must exceed the §4.1 8 MiB HTML cap to be meaningful"
        );

        Clipboard::set_html(&payload).expect("set_html oversized");

        // The oversized read is REJECTED — None, not the verbatim payload.
        assert_eq!(
            Clipboard::get_html(),
            None,
            "A5-07: a >8 MiB HTML read must be REJECTED (None), not round-tripped \
             verbatim (SECURITY §4.1)"
        );
        // The ClipboardPasteRefused event is recorded and drainable, describing the breach.
        assert_eq!(
            Clipboard::take_paste_refused(),
            Some(ClipboardPasteRefused::new(
                ClipboardFormat::Html,
                oversized_len,
                MAX_CLIPBOARD_HTML_BYTES
            )),
            "the rejection must fire a ClipboardPasteRefused event with the format/len/cap"
        );
        // Drained: a second take yields None (the event is consumed).
        assert_eq!(
            Clipboard::take_paste_refused(),
            None,
            "take_paste_refused drains — a second take is empty"
        );
    });
}

/// A5-07 WITNESS — an over-cap TEXT read is REJECTED (SECURITY §4.1, 64 MiB).
///
/// The text cap is 8× the HTML cap; this is the second axis of the §4.1
/// divergence. A payload one byte over [`MAX_CLIPBOARD_TEXT_BYTES`] reads back
/// as `None` + a `Text` `ClipboardPasteRefused`.
#[test]
fn clipboard_text_read_over_cap_is_rejected() {
    use openapp_platform::{ClipboardFormat, ClipboardPasteRefused, MAX_CLIPBOARD_TEXT_BYTES};
    openapp_platform::clipboard::with_mock_backend(|| {
        let oversized_len = MAX_CLIPBOARD_TEXT_BYTES + 1;
        let payload = "a".repeat(oversized_len);

        Clipboard::set_text(&payload).expect("set_text oversized");

        assert_eq!(
            Clipboard::get_text(),
            None,
            "A5-07: a >64 MiB text read must be REJECTED (None) (SECURITY §4.1)"
        );
        assert_eq!(
            Clipboard::take_paste_refused(),
            Some(ClipboardPasteRefused::new(
                ClipboardFormat::Text,
                oversized_len,
                MAX_CLIPBOARD_TEXT_BYTES
            )),
            "the rejected text read must fire a Text ClipboardPasteRefused event"
        );
    });
}

/// A5-07 WITNESS — boundary: a payload of EXACTLY the cap is ACCEPTED, and a
/// normal small payload is untouched (no spurious rejection, no stray event).
///
/// The cap is `len > cap` → reject, so `len == cap` must pass verbatim. This
/// pins the off-by-one boundary and proves the cap never rejects a legal paste.
#[test]
fn clipboard_read_at_and_under_cap_passes_untouched() {
    use openapp_platform::{MAX_CLIPBOARD_HTML_BYTES, MAX_CLIPBOARD_TEXT_BYTES};
    openapp_platform::clipboard::with_mock_backend(|| {
        // HTML exactly AT the cap → accepted verbatim (len == cap is not > cap).
        let at_cap_html = "b".repeat(MAX_CLIPBOARD_HTML_BYTES);
        Clipboard::set_html(&at_cap_html).expect("set_html at cap");
        assert_eq!(
            Clipboard::get_html().map(|s| s.len()),
            Some(MAX_CLIPBOARD_HTML_BYTES),
            "a payload of EXACTLY the HTML cap must be accepted verbatim (len == \
             cap is within bound)"
        );
        assert_eq!(
            Clipboard::take_paste_refused(),
            None,
            "an at-cap read must NOT fire a ClipboardPasteRefused event"
        );

        // A small text payload round-trips untouched, no event.
        Clipboard::set_text("small").expect("set_text small");
        assert_eq!(Clipboard::get_text(), Some("small".to_string()));
        assert_eq!(
            Clipboard::take_paste_refused(),
            None,
            "an under-cap read must NOT fire a ClipboardPasteRefused event"
        );

        // Sanity that the text cap arithmetic is the 64 MiB axis, distinct from
        // HTML's 8 MiB (both are exercised above; this pins their relationship).
        assert_eq!(MAX_CLIPBOARD_TEXT_BYTES, 8 * MAX_CLIPBOARD_HTML_BYTES);
    });
}

/// Rank 13 (TEST-ONLY). Contract pinned: v0.1 HTML is RAW TRANSPORT, not
/// sanitized. The §8.3 Office-tag / script-stripping normalizer is a v0.2
/// deliverable (clipboard.rs:62-71 rustdoc; SECURITY §8.3). A round-trip of
/// `<div><script>alert(1)</script></div>` must read back BYTE-IDENTICAL —
/// proving v0.1 performs no sanitization. Locks the v0.1 → v0.2 handoff: when
/// the normalizer lands, this exact string will be rewritten and this test
/// will (intentionally) need updating.
// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=mechanism-witness; mechanism=clipboard-html-raw-transport
#[test]
fn clipboard_html_is_raw_transport_not_sanitized_v0_1() {
    openapp_platform::clipboard::with_mock_backend(|| {
        // A script-bearing payload the §8.3 normalizer would strip in v0.2.
        let dirty = "<div><script>alert(1)</script></div>";

        Clipboard::set_html(dirty).expect("set_html dirty");

        // v0.1 ships transport-only: the bytes survive verbatim. The <script>
        // is NOT stripped, escaped, or rewritten — proving no normalizer runs.
        // The §8.3 sanitizing normalizer lands in v0.2 (clipboard.rs:62-71).
        assert_eq!(
            Clipboard::get_html().as_deref(),
            Some(dirty),
            "v0.1 HTML is RAW transport — the <script> tag round-trips \
             byte-identical; §8.3 normalizer is a v0.2 deliverable"
        );
    });
}
