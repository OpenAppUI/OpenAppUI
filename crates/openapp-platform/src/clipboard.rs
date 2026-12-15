//! System clipboard.
//!
//! Public surface: a unit struct [`Clipboard`] with associated
//! functions returning `Result<_, PlatformError>` (writes) or `Option<String>`
//! (reads). The system clipboard is a singleton — there is no
//! `Clipboard::new`, no instance state, no `&self`.
//!
//! Internal layer: a `pub(crate)` `ClipboardBackend` trait routes the
//! associated-fn calls to whichever backend is installed in the
//! per-thread `BACKEND_OVERRIDE` slot, falling back to the platform default
//! (NSPasteboard on macOS, arboard on Windows/Linux, unsupported elsewhere). The override slot is the test seam: integration tests install
//! a `MockClipboardBackend` for the duration of a closure via
//! `with_mock_backend`, so the test never touches the real NSPasteboard.
//!
//! No `unsafe` lives in this file — the public API is std-types-only. Every
//! `unsafe { ... }` block in the macOS backend (`crate::macos::clipboard`)
//! carries a per-block `// SAFETY:` comment.

#![deny(unsafe_code)]

use crate::error::PlatformError;
#[cfg(any(test, feature = "__test-mock-os"))]
use std::cell::Cell;
use std::cell::RefCell;

// ─────────────────────────────────────────────────────────────────────────
// SECURITY §4.1 read caps — bounded clipboard input (A5-07)
// ─────────────────────────────────────────────────────────────────────────

/// Hard cap on the byte length of a plain-text clipboard READ (a bounded
/// input): **64 MiB** (`64 * 1024 * 1024`).
/// A `stringForType:` payload longer than this is REJECTED —
/// [`Clipboard::get_text`] returns `None`, a `log::warn!` is emitted, and a
/// [`ClipboardPasteRefused`] event is recorded (drainable via
/// [`Clipboard::take_paste_refused`]). This bounds the memory a hostile or
/// buggy pasteboard owner can drive a paste to materialize.
pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 64 * 1024 * 1024;

/// Hard cap on the byte length of an HTML clipboard READ:
/// **8 MiB** (`8 * 1024 * 1024`). An oversized
/// `NSPasteboardTypeHTML` payload is REJECTED exactly as the text cap above —
/// [`Clipboard::get_html`] returns `None` + `log::warn!` + [`ClipboardPasteRefused`].
pub const MAX_CLIPBOARD_HTML_BYTES: usize = 8 * 1024 * 1024;

/// Which clipboard format a [`ClipboardPasteRefused`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardFormat {
    /// Plain text (`NSPasteboardTypeString`), capped at
    /// [`MAX_CLIPBOARD_TEXT_BYTES`].
    Text,
    /// HTML (`NSPasteboardTypeHTML`), capped at [`MAX_CLIPBOARD_HTML_BYTES`].
    Html,
}

/// The refused-paste record: a clipboard
/// READ whose payload exceeded its size cap and was therefore refused (the
/// read returned `None`). Recorded on the reading thread and drained via
/// [`Clipboard::take_paste_refused`].
///
/// It carries the offending `format`, the oversized payload's `byte_len`, and
/// the `cap` it exceeded — enough for a host to surface "the pasted content was
/// too large" UI. On a cap breach the read rejects the paste, logs, and
/// records a `ClipboardPasteRefused`.
///
/// Named for what refused it (the crates' `*Refused`
/// convention for "why a request was declined": `MoveRefused`, `LoanRefused`,
/// `AxPressRefused`); the grid's cell-paste reason is `CellPasteRefused`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ClipboardPasteRefused {
    /// The format whose read was rejected.
    pub format: ClipboardFormat,
    /// The rejected payload's byte length (`> cap`).
    pub byte_len: usize,
    /// The read cap the payload exceeded.
    pub cap: usize,
}

impl ClipboardPasteRefused {
    /// Describe a refused paste: the `format`, the payload's `byte_len` and
    /// the `cap` it exceeded.
    pub fn new(format: ClipboardFormat, byte_len: usize, cap: usize) -> Self {
        Self {
            format,
            byte_len,
            cap,
        }
    }
}

impl std::fmt::Display for ClipboardPasteRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the {:?} clipboard payload is {} bytes, over the {} byte cap",
            self.format, self.byte_len, self.cap
        )
    }
}

impl std::error::Error for ClipboardPasteRefused {}

thread_local! {
    /// The most recent [`ClipboardPasteRefused`] recorded on THIS thread by a capped
    /// [`Clipboard::get_text`] / [`Clipboard::get_html`]. Drained (taken) by
    /// [`Clipboard::take_paste_refused`]. Per-thread to match the per-thread
    /// mock-backend seam and the single-threaded UI read pattern; the newest
    /// rejection overwrites an undrained older one.
    static LAST_PASTE_REFUSED: RefCell<Option<ClipboardPasteRefused>> = const { RefCell::new(None) };
}

/// Enforce a read cap on a decoded clipboard payload. Returns `Some(payload)`
/// when within the cap; on breach REJECTS the paste (`None`), logs a warning, and
/// records a [`ClipboardPasteRefused`] on this thread. This is the single enforcement
/// point (SSOT) for EVERY backend — real NSPasteboard and the test mock alike —
/// so the cap is honored regardless of which backend served the bytes, and the
/// cap is the DECODED-string byte length (`String::len`), which is exactly the
/// "64 MB text / 8 MB HTML" cap metric.
#[cfg_attr(debug_assertions, inline(never))]
fn enforce_read_cap(payload: String, format: ClipboardFormat, cap: usize) -> Option<String> {
    if payload.len() > cap {
        let rejected = ClipboardPasteRefused {
            format,
            byte_len: payload.len(),
            cap,
        };
        log::warn!(
            "clipboard: rejected oversized {format:?} paste ({} bytes > {cap} byte cap, \
             SECURITY §4.1); the paste is dropped and a ClipboardPasteRefused is recorded",
            payload.len()
        );
        LAST_PASTE_REFUSED.with(|slot| *slot.borrow_mut() = Some(rejected));
        None
    } else {
        Some(payload)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Public API — ARCH §11.4 + Q10
// ─────────────────────────────────────────────────────────────────────────

/// System clipboard. Unit type — every operation is an associated function.
///
/// Reads return `Option<String>` (absence is non-erroneous and means "the
/// system clipboard does not currently hold this format"). Writes return
/// `Result<(), PlatformError>` so backend-level failures surface as
/// `PlatformError::ClipboardAccess { message }`.
///
/// On macOS, every operation is dispatched through `NSPasteboard` via
/// `objc2-app-kit` (~150 LOC in `src/macos/clipboard.rs`). On platforms
/// without an implementation, writes return
/// `PlatformError::Unsupported { capability: "clipboard", backend: "none" }`
/// and reads return `None`. Windows and Linux delegate text/HTML transport to
/// audited arboard. Windows CF_HTML headers are peeled by clipboard-win before
/// the fragment reaches the shared rich-text normalizer.
///
/// This crate stays **pure transport** — HTML round-trips ship raw bytes in /
/// raw bytes out, with no styling recovery. The Office / browser cruft
/// normalizer (`<!--StartFragment-->`, `<o:p>`, `mso-*` → styled runs) is
/// `openapp_text::normalize_html` (in `openapp-text`, NOT here, so the
/// dependency graph stays acyclic). The
/// rich-text paste branch in `openapp-widgets` calls it on the bytes
/// [`Clipboard::get_html`] yields.
pub struct Clipboard;

impl Clipboard {
    /// Report the selected production backend without decoding clipboard data.
    #[cfg(feature = "__test-support")]
    #[doc(hidden)]
    pub fn platform_backend_kind_for_test() -> &'static str {
        platform_backend().kind()
    }

    /// Publish the select-to-copy PRIMARY selection, independently of
    /// copy/paste.
    ///
    /// Linux (X11 and Wayland) has a primary selection; macOS and Windows have
    /// none and return `Err(PlatformError::Unsupported { capability:
    /// "primary-selection", .. })`.
    pub fn set_primary_text(text: &str) -> Result<(), PlatformError> {
        with_backend(|backend| backend.set_primary_text(text))
    }

    /// Read the PRIMARY selection with the ordinary decoded-text size cap.
    ///
    /// `None` when the selection is empty, and always on a host without a
    /// primary selection (macOS, Windows).
    pub fn get_primary_text() -> Option<String> {
        with_backend(|backend| backend.get_primary_text()).and_then(|text| {
            enforce_read_cap(text, ClipboardFormat::Text, MAX_CLIPBOARD_TEXT_BYTES)
        })
    }
    /// Replace the clipboard contents with the supplied plain-text string.
    ///
    /// On macOS this maps to NSPasteboard's `clearContents` followed by
    /// `setString:forType:` against `NSPasteboardTypeString`. Any previously
    /// held formats (HTML, RTF, etc.) are wiped.
    pub fn set_text(text: &str) -> Result<(), PlatformError> {
        with_backend(|b| b.set_text(text))
    }

    /// Replace the clipboard contents with the supplied HTML string.
    ///
    /// Stored under `NSPasteboardTypeHTML` on macOS. This crate is pure
    /// transport — the bytes are written verbatim, with no Office-tag
    /// stripping. Browsers and Word inject `<!--StartFragment-->` / `<o:p>` /
    /// `mso-*` cruft on the READ side; the normalizer that strips it and
    /// recovers styled runs is `openapp_text::normalize_html` (in
    /// `openapp-text`, called by the widget paste branch on the bytes
    /// [`Clipboard::get_html`] yields), NOT in this crate.
    pub fn set_html(html: &str) -> Result<(), PlatformError> {
        with_backend(|b| b.set_html(html))
    }

    /// Read the clipboard's plain-text contents.
    ///
    /// Returns `None` if the clipboard does not currently hold a
    /// string-typed payload. An empty string is distinct from `None`: it
    /// means "the clipboard holds an empty string."
    ///
    /// A payload longer than [`MAX_CLIPBOARD_TEXT_BYTES`] (64 MiB)
    /// is REJECTED: this returns `None`, a `log::warn!` is emitted, and a
    /// [`ClipboardPasteRefused`] event is recorded (drain it with
    /// [`Clipboard::take_paste_refused`]). So a `None` return can mean EITHER
    /// "no text payload" OR "the text payload was rejected as oversized" — the
    /// drained event disambiguates.
    pub fn get_text() -> Option<String> {
        let raw = with_backend(|b| b.get_text())?;
        enforce_read_cap(raw, ClipboardFormat::Text, MAX_CLIPBOARD_TEXT_BYTES)
    }

    /// Read the clipboard's HTML contents.
    ///
    /// Returns `None` if the clipboard does not currently hold an HTML-typed
    /// payload. Raw bytes — see [`Clipboard::set_html`] for the no-
    /// normalization caveat (the styled-run normalizer is
    /// `openapp_text::normalize_html`, called by the widget paste branch).
    ///
    /// A payload longer than [`MAX_CLIPBOARD_HTML_BYTES`] (8 MiB)
    /// is REJECTED exactly as [`Clipboard::get_text`] caps text: `None` +
    /// `log::warn!` + a drainable [`ClipboardPasteRefused`].
    ///
    /// Windows reads the CF_HTML fragment through arboard/clipboard-win, without
    /// exposing the native offset header to the caller.
    pub fn get_html() -> Option<String> {
        let raw = with_backend(|b| b.get_html())?;
        enforce_read_cap(raw, ClipboardFormat::Html, MAX_CLIPBOARD_HTML_BYTES)
    }

    /// Drain the most recent [`ClipboardPasteRefused`] event recorded on THIS thread by
    /// a capped [`Clipboard::get_text`] / [`Clipboard::get_html`], clearing it.
    ///
    /// Returns `None` if no paste has been rejected since the last drain. This
    /// is the pull-based observable of the refused-paste record:
    /// a host reads it after a paste read returns `None` to
    /// tell "no payload" from "payload rejected as oversized" and surface the
    /// appropriate UI. Reactive-by-design: no callback; the host drains at its
    /// own cadence (mirrors the IME `ImeCompositionTruncated` drain pattern).
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn take_paste_refused() -> Option<ClipboardPasteRefused> {
        LAST_PASTE_REFUSED.with(|slot| slot.borrow_mut().take())
    }

    /// Probe: does the system clipboard currently hold a plain-text payload?
    ///
    /// Returns `true` iff the clipboard advertises a text-typed payload
    /// (on macOS, `NSPasteboardTypeString`). Critically, this does NOT
    /// decode the payload — the macOS backend uses
    /// `NSPasteboard::availableTypeFromArray:`, a constant-time
    /// type-availability check that does NOT trigger the cross-process
    /// "owner please decode and serve up your contents" round-trip that
    /// `stringForType:` does.
    ///
    /// Used by `openapp_widgets::DefaultTextContextMenu` to decide
    /// whether to show the "Paste" entry on right-click; production hosts
    /// call this once per menu-open and the cost is bounded. On Linux it reads
    /// a background-refreshed format snapshot; an unknown snapshot enables
    /// Paste provisionally, without waiting for the selection owner.
    pub fn has_text() -> bool {
        with_backend(|b| b.has_text())
    }

    /// Whether an HTML format is advertised, without decoding its payload.
    /// Rich editors can offer Paste for HTML-only contents while plain editors
    /// continue using `has_text`. Empty advertised HTML still counts as present.
    pub fn has_html() -> bool {
        with_backend(|b| b.has_html())
    }

    /// Whether plain text or HTML may be available for Paste, without decoding.
    /// Linux refreshes one advertised-format snapshot in the background; an
    /// unknown snapshot enables Paste provisionally so opening a menu never
    /// waits for an unresponsive selection owner. The actual paste may be empty.
    pub fn has_text_or_html() -> bool {
        with_backend(|backend| backend.has_text_or_html())
    }

    /// Write a `plain` text payload AND (when `html` is `Some`) a matching
    /// `text/html` payload to the clipboard in ONE write generation — the
    /// single atomic dual-format write behind the rich text editors' clipboard
    /// export.
    ///
    /// Unlike calling [`Clipboard::set_text`] then [`Clipboard::set_html`] —
    /// where each write clears the clipboard first, wiping the format the
    /// other just wrote and leaving only the LAST — this places the plain and
    /// the HTML format on the clipboard together on every host, so a subsequent
    /// [`Clipboard::get_text`] returns the plain half and
    /// [`Clipboard::get_html`] returns the html half. `html: None` writes plain
    /// only (identical to [`Clipboard::set_text`]).
    ///
    /// This is why the engine's `TextTransfer` (plain always + optional html)
    /// round-trips through ONE clipboard operation: the rich text tiers copy a
    /// styled selection and BOTH the plain and the styled-run-recoverable html
    /// land on the clipboard byte-identically, while a plain-tier copy
    /// (`html: None`) is exactly the plain-text write.
    pub fn write_transfer(plain: &str, html: Option<&str>) -> Result<(), PlatformError> {
        with_backend(|b| b.write_transfer(plain, html))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Internal trait + backend dispatch
// ─────────────────────────────────────────────────────────────────────────

/// Backend trait for clipboard operations. Crate-private so tests can swap
/// in a [`MockClipboardBackend`] without touching the real NSPasteboard.
/// Public [`Clipboard`] associated functions delegate to whichever backend
/// is active.
pub(crate) trait ClipboardBackend {
    #[cfg(feature = "__test-support")]
    fn kind(&self) -> &'static str {
        "none"
    }
    fn set_primary_text(&self, _text: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "primary-selection",
            backend: "none",
        })
    }
    fn get_primary_text(&self) -> Option<String> {
        None
    }
    fn set_text(&self, text: &str) -> Result<(), PlatformError>;
    fn set_html(&self, html: &str) -> Result<(), PlatformError>;
    fn get_text(&self) -> Option<String>;
    fn get_html(&self) -> Option<String>;
    /// Type-availability probe: does the clipboard hold a plain-text
    /// payload? Must NOT decode the payload (per `Clipboard::has_text`'s
    /// public-rustdoc no-decode-probe contract).
    fn has_text(&self) -> bool;
    /// HTML type availability, with the same no-decoding contract as text.
    fn has_html(&self) -> bool;

    fn has_text_or_html(&self) -> bool {
        self.has_text() || self.has_html()
    }

    /// Atomic dual-format write: place `plain` (and, when `Some`,
    /// `html`) on the clipboard in ONE write generation so both formats
    /// survive. The DEFAULT drops the html half and writes plain only — the
    /// correct behavior for a backend with no HTML transport (Unsupported);
    /// backends that hold both formats (macOS, the test mock) OVERRIDE this to
    /// keep them side by side rather than clearing one with the other.
    fn write_transfer(&self, plain: &str, _html: Option<&str>) -> Result<(), PlatformError> {
        self.set_text(plain)
    }

    /// Test-only witness: number of decode-path calls (`get_text` /
    /// `get_html`) this backend has served. Only the mock backend tracks
    /// this; real backends default to `0` (they don't instrument the
    /// no-decode contract). Used to prove `has_text` never decodes.
    #[cfg(any(test, feature = "__test-mock-os"))]
    fn decode_calls(&self) -> u32 {
        0
    }

    /// Test-only witness: reset the decode-path call counter. No-op on
    /// backends that don't track it.
    #[cfg(any(test, feature = "__test-mock-os"))]
    fn reset_decode_calls(&self) {}
}

thread_local! {
    /// Per-thread override slot. Tests install a [`MockClipboardBackend`]
    /// here via [`with_mock_backend`]; production callers leave it `None`
    /// and the platform default is selected by [`platform_backend`].
    static BACKEND_OVERRIDE: RefCell<Option<Box<dyn ClipboardBackend>>> =
        const { RefCell::new(None) };
}

/// Dispatches a closure to the active backend (override if installed,
/// otherwise the platform default).
fn with_backend<R>(f: impl FnOnce(&dyn ClipboardBackend) -> R) -> R {
    // The thread-local is named only in the non-generic fn below (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut f = Some(f);
    let mut out = None;
    with_backend_dyn(&mut |backend| {
        out = Some((Option::take(&mut f)
            .expect("with_backend_dyn runs its closure once"))(
            backend
        ))
    });
    out.expect("with_backend_dyn ran its closure")
}

#[cfg_attr(debug_assertions, inline(never))]
fn with_backend_dyn(f: &mut dyn FnMut(&dyn ClipboardBackend)) {
    BACKEND_OVERRIDE.with(|slot| {
        if let Some(backend) = slot.borrow().as_deref() {
            return f(backend);
        }
        let default = platform_backend();
        f(&*default)
    })
}

/// Returns the platform-default backend. Resolved at compile time per
/// `cfg(target_os = ...)` — no runtime cost.
fn platform_backend() -> Box<dyn ClipboardBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(crate::macos::clipboard::MacosClipboardBackend::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(crate::linux::clipboard::LinuxClipboardBackend)
    }
    #[cfg(windows)]
    {
        Box::new(crate::windows::clipboard::WindowsClipboardBackend)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        Box::new(UnsupportedClipboardBackend)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Fallback backend for hosts without a native clipboard transport
// ─────────────────────────────────────────────────────────────────────────

/// Backend used on platforms without a real clipboard implementation.
/// Writes return `PlatformError::Unsupported`; reads return `None`.
/// Windows, Linux and macOS select their native transports instead.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(crate) struct UnsupportedClipboardBackend;

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
impl ClipboardBackend for UnsupportedClipboardBackend {
    fn set_text(&self, _text: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "clipboard",
            backend: "none",
        })
    }
    fn set_html(&self, _html: &str) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "clipboard",
            backend: "none",
        })
    }
    fn get_text(&self) -> Option<String> {
        None
    }
    fn get_html(&self) -> Option<String> {
        None
    }
    fn has_text(&self) -> bool {
        false
    }
    fn has_html(&self) -> bool {
        false
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ─────────────────────────────────────────────────────────────────────────
// Mock backend + test seam (gated `cfg(any(test, feature = "__test-mock-os"))`)
// ─────────────────────────────────────────────────────────────────────────

/// In-process mock clipboard. Stores last-written text and HTML in
/// independent slots, mirroring the real NSPasteboard's per-`NSPasteboardType*`
/// model. Used only from tests.
#[cfg(any(test, feature = "__test-mock-os"))]
pub(crate) struct MockClipboardBackend {
    #[cfg(target_os = "linux")]
    primary: RefCell<Option<String>>,
    text: RefCell<Option<String>>,
    html: RefCell<Option<String>>,
    /// Count of calls that entered the *decode* path (`get_text` /
    /// `get_html`). `has_text` is a type-availability probe and must NOT
    /// touch this counter — it is the witness that the no-decode contract
    /// (`Clipboard::has_text` rustdoc) is honored.
    decode_calls: Cell<u32>,
}

#[cfg(any(test, feature = "__test-mock-os"))]
impl MockClipboardBackend {
    /// Construct an empty mock backend.
    pub(crate) fn new() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            primary: RefCell::new(None),
            text: RefCell::new(None),
            html: RefCell::new(None),
            decode_calls: Cell::new(0),
        }
    }
}

#[cfg(any(test, feature = "__test-mock-os"))]
impl ClipboardBackend for MockClipboardBackend {
    #[cfg(target_os = "linux")]
    fn set_primary_text(&self, text: &str) -> Result<(), PlatformError> {
        *self.primary.borrow_mut() = Some(text.into());
        Ok(())
    }
    #[cfg(target_os = "linux")]
    fn get_primary_text(&self) -> Option<String> {
        self.primary.borrow().clone()
    }
    fn set_text(&self, text: &str) -> Result<(), PlatformError> {
        // Faithful to the real NSPasteboard `clearContents`-before-write
        // (macos/clipboard.rs `write_string`): a write wipes the other
        // formats. Plain text and HTML each occupy a distinct type slot
        // *within one write generation*, but a later write clears the prior.
        *self.text.borrow_mut() = Some(text.to_owned());
        *self.html.borrow_mut() = None;
        Ok(())
    }
    fn set_html(&self, html: &str) -> Result<(), PlatformError> {
        *self.html.borrow_mut() = Some(html.to_owned());
        *self.text.borrow_mut() = None;
        Ok(())
    }
    fn get_text(&self) -> Option<String> {
        // Decode path: model the cross-process `stringForType:` round-trip.
        self.decode_calls.set(self.decode_calls.get() + 1);
        self.text.borrow().clone()
    }
    fn get_html(&self) -> Option<String> {
        // Decode path: model the cross-process `stringForType:` round-trip.
        self.decode_calls.set(self.decode_calls.get() + 1);
        self.html.borrow().clone()
    }
    fn has_text(&self) -> bool {
        // Type-availability probe ONLY — must NOT enter the decode path
        // (no `decode_calls` bump). Mirrors the real backend's
        // `availableTypeFromArray:`, not `stringForType:`.
        self.text.borrow().is_some()
    }
    fn has_html(&self) -> bool {
        self.html.borrow().is_some()
    }
    fn write_transfer(&self, plain: &str, html: Option<&str>) -> Result<(), PlatformError> {
        // Card V5 atomic dual-format write: ONE write generation holds BOTH
        // the text and (when present) the html slot side by side — faithful to
        // the real NSPasteboard's single `clearContents` + two `setString:`.
        // A subsequent `get_text` sees the plain half and `get_html` the html
        // half; `html: None` writes plain only (and clears any stale html).
        *self.text.borrow_mut() = Some(plain.to_owned());
        *self.html.borrow_mut() = html.map(|h| h.to_owned());
        Ok(())
    }
    fn decode_calls(&self) -> u32 {
        self.decode_calls.get()
    }
    fn reset_decode_calls(&self) {
        self.decode_calls.set(0);
    }
}

/// Observe and clear the active mock backend's owned decode-call counter. Panics if no
/// mock backend is installed in the current thread's override slot. Test-only
/// witness accessor for the `has_text` no-decode-probe contract.
#[cfg(any(test, feature = "__test-mock-os"))]
fn take_mock_decode_calls_inner() -> u32 {
    let observed = mock_decode_calls_inner();
    BACKEND_OVERRIDE.with(|slot| {
        let borrow = slot.borrow();
        let backend = borrow
            .as_deref()
            .expect("take_mock_decode_calls: no mock backend installed");
        backend.reset_decode_calls();
    });
    observed
}

/// Read the active mock backend's decode-call counter. Panics if no mock
/// backend is installed in the current thread's override slot.
#[cfg(any(test, feature = "__test-mock-os"))]
fn mock_decode_calls_inner() -> u32 {
    BACKEND_OVERRIDE.with(|slot| {
        let borrow = slot.borrow();
        let backend = borrow
            .as_deref()
            .expect("mock_decode_calls: no mock backend installed");
        backend.decode_calls()
    })
}

/// Crate-private witness accessor (inline `cfg(test)` build).
#[cfg(test)]
pub(crate) fn take_mock_decode_calls() -> u32 {
    take_mock_decode_calls_inner()
}

/// Crate-private witness accessor (inline `cfg(test)` build).
#[cfg(test)]
pub(crate) fn mock_decode_calls() -> u32 {
    mock_decode_calls_inner()
}

/// Public witness accessor for downstream integration tests (enabled by
/// `__test-mock-os`). Observes and clears the active mock backend's decode-call counter.
#[cfg(all(not(test), feature = "__test-mock-os"))]
pub fn take_mock_decode_calls() -> u32 {
    take_mock_decode_calls_inner()
}

/// Public witness accessor for downstream integration tests (enabled by
/// `__test-mock-os`). Reads the active mock backend's decode-call counter.
#[cfg(all(not(test), feature = "__test-mock-os"))]
pub fn mock_decode_calls() -> u32 {
    mock_decode_calls_inner()
}

/// Run `f` with a fresh `MockClipboardBackend` installed in the
/// per-thread override slot. The previous override is restored when `f`
/// returns, including when it unwinds. Tests use this to round-trip the public
/// `Clipboard::*` API without touching the system pasteboard.
///
/// Returns whatever `f` returns. The mock backend is dropped at the end of
/// the closure. Nested calls resume their enclosing mock; an outermost call
/// restores the platform default.
///
/// Visibility is `pub(crate)` for the inline `cfg(test)` build and `pub`
/// for downstream test crates (integration tests, downstream test
/// harnesses) when the `__test-mock-os` feature is enabled.
#[cfg(test)]
pub(crate) fn with_mock_backend<R>(f: impl FnOnce() -> R) -> R {
    with_mock_backend_inner(f)
}

/// Public test-mock entry point. Enabled by the `__test-mock-os` cargo
/// feature; downstream integration tests opt in to swap the backend
/// without touching the real system pasteboard. Same semantics as the
/// crate-private form.
#[cfg(all(not(test), feature = "__test-mock-os"))]
pub fn with_mock_backend<R>(f: impl FnOnce() -> R) -> R {
    with_mock_backend_inner(f)
}

#[cfg(any(test, feature = "__test-mock-os"))]
fn with_mock_backend_inner<R>(f: impl FnOnce() -> R) -> R {
    struct Guard {
        previous: Option<Box<dyn ClipboardBackend>>,
        _reset_lifetime: openapp_trace::__test_reset::Lifetime,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            BACKEND_OVERRIDE.with(|slot| *slot.borrow_mut() = self.previous.take());
        }
    }
    let previous =
        BACKEND_OVERRIDE.with(|slot| slot.replace(Some(Box::new(MockClipboardBackend::new()))));
    let _g = Guard {
        previous,
        _reset_lifetime: openapp_trace::__test_reset::Lifetime::enter(
            "openapp_platform::clipboard::mock_backend",
            "a clipboard mock restore guard is still live",
        ),
    };
    f()
}

// ─────────────────────────────────────────────────────────────────────────
// Tests (use the mock backend; never touches the real NSPasteboard)
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_text_roundtrip() {
        with_mock_backend(|| {
            // 1. ASCII round-trip.
            Clipboard::set_text("hello").expect("set_text ascii");
            assert_eq!(Clipboard::get_text(), Some("hello".to_string()));

            // 2. Non-ASCII (UTF-8 multi-byte + emoji) round-trip.
            Clipboard::set_text("héllo 🦀").expect("set_text non-ascii");
            assert_eq!(Clipboard::get_text(), Some("héllo 🦀".to_string()));

            // 3. Empty string is distinct from absence.
            Clipboard::set_text("").expect("set_text empty");
            assert_eq!(Clipboard::get_text(), Some(String::new()));

            // 4. HTML round-trip on the same backend instance.
            Clipboard::set_html("<p>hi</p>").expect("set_html");
            assert_eq!(Clipboard::get_html(), Some("<p>hi</p>".to_string()));

            // 5. A later write WIPES the previously-held formats:
            // NSPasteboard `clearContents` precedes every `setString:forType:`
            // (clipboard.rs:53-55; macos/clipboard.rs `write_string`). So
            // writing text after HTML leaves HTML absent.
            Clipboard::set_text("plain").expect("set_text after html");
            assert_eq!(Clipboard::get_text(), Some("plain".to_string()));
            assert_eq!(
                Clipboard::get_html(),
                None,
                "writing text wipes the previously-held HTML, per \
                 clearContents-before-write (clipboard.rs:53-55)"
            );
        });

        // 6. Within a SINGLE write generation, text and HTML occupy distinct
        // type slots: a fresh backend that holds only text advertises no HTML.
        with_mock_backend(|| {
            Clipboard::set_text("only-text").expect("set_text only");
            assert_eq!(Clipboard::get_text(), Some("only-text".to_string()));
            assert_eq!(Clipboard::get_html(), None);
        });
    }

    #[test]
    fn clipboard_nested_mock_restores_outer_contents_and_decode_state() {
        with_mock_backend(|| {
            Clipboard::set_text("outer").unwrap();
            assert_eq!(Clipboard::get_text().as_deref(), Some("outer"));
            assert_eq!(mock_decode_calls(), 1);
            with_mock_backend(|| {
                assert_eq!(Clipboard::get_text(), None);
                Clipboard::set_text("inner").unwrap();
                assert_eq!(Clipboard::get_text().as_deref(), Some("inner"));
            });
            // Assert the override before any read: the failed-before version
            // stops here without ever falling through to the OS pasteboard.
            assert!(BACKEND_OVERRIDE.with(|slot| slot.borrow().is_some()));
            assert_eq!(mock_decode_calls(), 1);
            assert_eq!(Clipboard::get_text().as_deref(), Some("outer"));
            assert_eq!(mock_decode_calls(), 2);
        });
        assert!(BACKEND_OVERRIDE.with(|slot| slot.borrow().is_none()));
    }

    #[test]
    fn clipboard_nested_mock_restores_outer_after_unwinding() {
        with_mock_backend(|| {
            Clipboard::set_text("retained").unwrap();
            let result = std::panic::catch_unwind(|| {
                with_mock_backend(|| {
                    Clipboard::set_text("discarded").unwrap();
                    panic!("synthetic nested clipboard failure");
                });
            });
            assert!(result.is_err());
            assert!(BACKEND_OVERRIDE.with(|slot| slot.borrow().is_some()));
            assert_eq!(Clipboard::get_text().as_deref(), Some("retained"));
        });
        assert!(BACKEND_OVERRIDE.with(|slot| slot.borrow().is_none()));
    }

    #[test]
    fn clipboard_mock_isolated_per_invocation() {
        // First closure populates a value; when it ends the mock is
        // dropped and the override slot is cleared.
        with_mock_backend(|| {
            Clipboard::set_text("first").unwrap();
            assert_eq!(Clipboard::get_text(), Some("first".to_string()));
        });
        // Second closure starts with a fresh empty mock — no leak between.
        with_mock_backend(|| {
            assert_eq!(Clipboard::get_text(), None);
            assert_eq!(Clipboard::get_html(), None);
        });
    }

    #[test]
    fn clipboard_has_text_returns_true_after_set_text() {
        with_mock_backend(|| {
            // Empty mock: no text present.
            assert!(!Clipboard::has_text());

            // After set_text: probe returns true.
            Clipboard::set_text("hello").expect("set_text");
            assert!(Clipboard::has_text());

            // Even an empty string is "present" — distinct from absence.
            Clipboard::set_text("").expect("set_text empty");
            assert!(Clipboard::has_text());

            // Setting only HTML does NOT set text — the slots are independent
            // (mirroring the real NSPasteboard's per-`NSPasteboardType*`
            // model). A fresh mock confirms.
        });
        with_mock_backend(|| {
            Clipboard::set_html("<p>hi</p>").expect("set_html");
            assert!(!Clipboard::has_text());
            assert_eq!(Clipboard::get_html(), Some("<p>hi</p>".to_string()));
        });
    }

    /// `has_text` is a constant-time TYPE-AVAILABILITY probe — it must answer
    /// "is a text type advertised?" WITHOUT decoding the payload
    /// (`Clipboard::has_text` rustdoc). The real backend uses
    /// `availableTypeFromArray:`, never `stringForType:`. Witness: the decode
    /// counter (bumped at the top of `get_text`/`get_html`) must stay 0 across
    /// a `has_text` call. Reimplementing `has_text` via
    /// `stringForType:().is_some()` routes through the decode path and turns
    /// this RED.
    #[test]
    fn clipboard_has_text_is_nondecoding_probe() {
        with_mock_backend(|| {
            Clipboard::set_text("x").expect("set_text");
            let _ = take_mock_decode_calls();
            assert!(Clipboard::has_text());
            assert_eq!(
                mock_decode_calls(),
                0,
                "has_text must be a type-availability probe — it must NOT \
                 call the decode path (get_text/stringForType:)"
            );

            // Sanity: the counter DOES move when we actually decode, so the
            // zero above is meaningful (not a dead counter).
            let _ = Clipboard::get_text();
            assert_eq!(mock_decode_calls(), 1, "get_text is the decode path");
        });
    }
    #[test]
    fn clipboard_html_availability_tracks_formats_without_decoding() {
        with_mock_backend(|| {
            assert!(!Clipboard::has_html());
            Clipboard::set_html("<b>HTML only</b>").unwrap();
            let _ = take_mock_decode_calls();
            assert!(Clipboard::has_html());
            assert!(!Clipboard::has_text());
            assert_eq!(mock_decode_calls(), 0);
            Clipboard::write_transfer("plain", Some("<i>both</i>")).unwrap();
            assert!(Clipboard::has_html());
            assert!(Clipboard::has_text());
            assert_eq!(mock_decode_calls(), 0);
            Clipboard::set_text("plain only").unwrap();
            assert!(!Clipboard::has_html());
            assert!(Clipboard::has_text());
            assert_eq!(mock_decode_calls(), 0);
            Clipboard::set_html("").unwrap();
            assert!(
                Clipboard::has_html(),
                "advertised empty format is still present"
            );
            assert_eq!(mock_decode_calls(), 0);
            assert_eq!(Clipboard::get_html().as_deref(), Some(""));
            assert_eq!(mock_decode_calls(), 1, "the decode counter is live");
        });
    }
}
