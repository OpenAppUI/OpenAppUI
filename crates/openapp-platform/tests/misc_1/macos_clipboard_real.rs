//! Real-NSPasteboard integration test for the macOS clipboard backend
//! (`crates/openapp-platform/src/macos/clipboard.rs`).
//!
//! Unlike `tests/clipboard_mock.rs` (which swaps in a mock backend), this
//! binary exercises the REAL `MacosClipboardBackend` through the public
//! `Clipboard` associated-fn API: when no per-thread override is installed,
//! `clipboard::with_backend` falls through to `platform_backend()`, which
//! constructs `MacosClipboardBackend::new()` and dispatches every call to
//! the live general `NSPasteboard`. That is the production code path —
//! `set_text` / `set_html` / `get_text` / `get_html` / `has_text` all run
//! their real `objc2-app-kit` bridge bodies here.
//!
//! # Pasteboard preservation (HARD requirement)
//!
//! This test runs on a developer workstation and mutates the system
//! clipboard. [`PasteboardGuard`] snapshots the general pasteboard's string
//! and HTML representations BEFORE any mutation and writes them back on
//! `Drop` — including during panic unwind, so a failing assertion still
//! restores the user's clipboard. (Representations beyond string/HTML —
//! e.g. images — cannot be restored by this guard; the string + HTML reps
//! are the contract.)
//!
//! # Serial execution
//!
//! The general pasteboard is process-global mutable state, so all cases run
//! strictly serially inside ONE `#[test]` fn — there is nothing for the
//! libtest thread pool to interleave.
//!
//! Run via:
//!
//! ```bash
//! cargo test -p openapp-platform --test macos_clipboard_real --features __test-support
//! ```

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeString};
use objc2_foundation::NSString;
use openapp_platform::Clipboard;

/// Drop guard that snapshots the general pasteboard's string + HTML
/// representations on construction and restores them on drop (normal return
/// AND panic unwind alike — `Drop` runs in both).
struct PasteboardGuard {
    saved_text: Option<String>,
    saved_html: Option<String>,
}

impl PasteboardGuard {
    /// Snapshot the current general-pasteboard string + HTML reps.
    fn capture() -> Self {
        // SAFETY: `+[NSPasteboard generalPasteboard]` is Apple-documented to
        // always return a valid retained pasteboard for the calling process
        // (same contract as `general_pasteboard()` in
        // src/macos/clipboard.rs).
        let pb = unsafe { NSPasteboard::generalPasteboard() };
        // SAFETY: `stringForType:` is documented thread-safe; the
        // `NSPasteboardType*` arguments are 'static framework constants
        // exported by objc2-app-kit (non-null by construction). A nil
        // return maps to `None` ("no payload of that type"). The returned
        // NSString is copied out via `to_string` before the `Retained`
        // drops.
        let saved_text = unsafe { pb.stringForType(NSPasteboardTypeString) }.map(|s| s.to_string());
        // SAFETY: identical reasoning, HTML type constant instead.
        let saved_html = unsafe { pb.stringForType(NSPasteboardTypeHTML) }.map(|s| s.to_string());
        Self {
            saved_text,
            saved_html,
        }
    }
}

impl Drop for PasteboardGuard {
    fn drop(&mut self) {
        // SAFETY: same `generalPasteboard` contract as in `capture`.
        let pb = unsafe { NSPasteboard::generalPasteboard() };
        // SAFETY: `clearContents` is documented thread-safe with no
        // preconditions beyond a live receiver (guaranteed by the
        // `Retained`). Returns the new change count, which we don't need.
        let _change_count = unsafe { pb.clearContents() };
        // After ONE clearContents, both reps are re-declared onto the same
        // write generation — string and HTML coexist as distinct
        // `NSPasteboardType*` slots, exactly as snapshotted.
        //
        // NOTE: no panics in this Drop body — it may run during unwind, and
        // a panic-in-unwind aborts the process. Restore failures are
        // reported to stderr instead.
        if let Some(text) = self.saved_text.as_deref() {
            let ns = NSString::from_str(text);
            // SAFETY: `setString:forType:` requires non-null NSString +
            // NSPasteboardType; both are satisfied by `&ns` and the 'static
            // framework constant. Returns a BOOL success flag.
            let ok = unsafe { pb.setString_forType(&ns, NSPasteboardTypeString) };
            if !ok {
                eprintln!(
                    "PasteboardGuard: FAILED to restore the string \
                     representation of the user's clipboard"
                );
            }
        }
        if let Some(html) = self.saved_html.as_deref() {
            let ns = NSString::from_str(html);
            // SAFETY: identical reasoning, HTML type constant instead.
            let ok = unsafe { pb.setString_forType(&ns, NSPasteboardTypeHTML) };
            if !ok {
                eprintln!(
                    "PasteboardGuard: FAILED to restore the HTML \
                     representation of the user's clipboard"
                );
            }
        }
    }
}

/// All real-pasteboard cases, strictly serial in one test body. The guard
/// at the top restores the user's clipboard on exit (incl. panic).
#[test]
fn real_nspasteboard_serial_suite() {
    let _restore = PasteboardGuard::capture();

    // ── Case 1: set_text / get_text roundtrip — ASCII ────────────────────
    Clipboard::set_text("openapp K3 ascii roundtrip").expect("set_text (ascii) on real pasteboard");
    assert_eq!(
        Clipboard::get_text().as_deref(),
        Some("openapp K3 ascii roundtrip"),
        "ASCII text must roundtrip byte-identically through NSPasteboard"
    );

    // ── Case 2: set_text / get_text roundtrip — non-ASCII + emoji ────────
    // Multi-byte UTF-8 (Latin-1 supplement, em dash, CJK) plus emoji
    // exercises the NSString UTF-8 -> UTF-16 -> UTF-8 bridge both ways.
    let fancy = "héllo wörld — 日本語 🦀🎉";
    Clipboard::set_text(fancy).expect("set_text (non-ascii) on real pasteboard");
    assert_eq!(
        Clipboard::get_text().as_deref(),
        Some(fancy),
        "non-ASCII/emoji text must roundtrip losslessly through the \
         NSString bridge"
    );

    // ── Case 3: set_html / get_html roundtrip ─────────────────────────────
    // v0.1 HTML transport is raw-bytes-in / raw-bytes-out (no Office-tag
    // normalization), so the roundtrip must be exact.
    let html = "<p>K3 <b>html</b> – ünïcode 🧪</p>";
    Clipboard::set_html(html).expect("set_html on real pasteboard");
    assert_eq!(
        Clipboard::get_html().as_deref(),
        Some(html),
        "HTML must roundtrip verbatim (transport-only contract)"
    );

    // ── Case 4: has_text is true after set_text ───────────────────────────
    Clipboard::set_text("K3 has_text probe").expect("set_text before has_text probe");
    assert!(
        Clipboard::has_text(),
        "has_text must report true right after set_text \
         (availableTypeFromArray: sees NSPasteboardTypeString)"
    );

    // ── Case 5: cleared pasteboard -> has_text false, reads None ─────────
    // Clear via NSPasteboard clearContents DIRECTLY through objc2 (not via
    // any crate API) so the empty-pasteboard branches of `has_text`,
    // `get_text`, and `get_html` are reached from an externally-produced
    // state.
    {
        // SAFETY: same `generalPasteboard` + `clearContents` contracts as
        // in `PasteboardGuard` (Apple-documented, thread-safe, no
        // preconditions beyond a live receiver).
        let pb = unsafe { NSPasteboard::generalPasteboard() };
        let _change_count = unsafe { pb.clearContents() };
    }
    assert!(
        !Clipboard::has_text(),
        "has_text must report false after clearContents wiped all types"
    );
    assert_eq!(
        Clipboard::get_text(),
        None,
        "get_text must be None after clearContents (no string-typed payload)"
    );
    assert_eq!(
        Clipboard::get_html(),
        None,
        "get_html must be None after clearContents (no HTML-typed payload)"
    );

    // ── Case 6: write_transfer(plain, Some(html)) — both halves, ONE write ──
    // The atomic dual-format write (unsafe tests T3): one clearContents, the
    // plain string, then the html ADDED to the same generation — both read
    // back, and has_html sees the advertised HTML type.
    Clipboard::write_transfer("T3 transfer plain", Some("<b>T3 transfer</b>"))
        .expect("write_transfer (plain + html) on real pasteboard");
    assert_eq!(
        Clipboard::get_text().as_deref(),
        Some("T3 transfer plain"),
        "write_transfer's plain half must survive its html half (one write generation)"
    );
    assert_eq!(
        Clipboard::get_html().as_deref(),
        Some("<b>T3 transfer</b>"),
        "write_transfer's html half must read back verbatim"
    );
    assert!(
        Clipboard::has_html(),
        "has_html must report true after a transfer with html"
    );

    // ── Case 7: write_transfer(plain, None) — the html of case 6 is gone ───
    Clipboard::write_transfer("T3 plain only", None)
        .expect("write_transfer (plain only) on real pasteboard");
    assert_eq!(Clipboard::get_text().as_deref(), Some("T3 plain only"));
    assert!(
        !Clipboard::has_html(),
        "has_html must report false once a plain-only transfer cleared the previous html"
    );

    // `_restore` drops here: clearContents + write-back of the snapshotted
    // string/HTML reps, returning the user's clipboard.
}
