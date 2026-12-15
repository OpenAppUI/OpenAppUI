//! macOS NSPasteboard backend.
//!
//! # SAFETY
//!
//! This module bridges Rust → AppKit via `objc2-app-kit 0.2`. Every
//! `unsafe { ... }` block has a per-block `// SAFETY:` comment naming the
//! contract that makes it sound. Bridges used:
//!
//! - `+[NSPasteboard generalPasteboard]` — the nullable bridge handles an
//!   unavailable pasteboard service without a Rust panic. A returned
//!   `Retained<NSPasteboard>` owns the Objective-C retain until drop.
//! - `NSPasteboard::clearContents` / `setString:forType:` /
//!   `stringForType:` — all documented thread-safe by Apple
//!   (Pasteboard Programming Topics, "Threading"). No `MainThreadMarker`
//!   required (the 0.2 binding does not gate them on it either).
//! - String bridging via `NSString::from_str` (safe) and `NSString`'s
//!   `Display` impl (`to_string`, also safe — copies bytes into a fresh
//!   Rust `String`). No aliasing concerns: each bridge call produces a
//!   fresh owned string.
//! - `NSPasteboardTypeString` / `NSPasteboardTypeHTML` — `'static`
//!   `&NSString` constants exported by `objc2-app-kit`. Safe to share
//!   across calls.
//!
//! This module is the macOS path that writes to the system clipboard; the
//! other hosts have their own modules behind the same contract.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use objc2::{msg_send_id, rc::Retained, ClassType};
use objc2_app_kit::{NSPasteboard, NSPasteboardType, NSPasteboardTypeHTML, NSPasteboardTypeString};
use objc2_foundation::{NSArray, NSString};

use crate::clipboard::ClipboardBackend;
use crate::error::PlatformError;

/// macOS `NSPasteboard`-backed clipboard. Constructed lazily by
/// `Clipboard::*` associated functions; not part of the public API.
pub(crate) struct MacosClipboardBackend;

impl MacosClipboardBackend {
    /// Construct a new backend. Stateless — every call resolves the general
    /// pasteboard fresh, so there is nothing to cache here.
    pub(crate) fn new() -> Self {
        Self
    }
}

/// Resolve the general `NSPasteboard`. Helper to keep the `unsafe` discipline
/// uniform across all four trait methods.
fn general_pasteboard() -> Result<Retained<NSPasteboard>, PlatformError> {
    // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
    // SAFETY: this AppKit class selector takes no arguments and returns an
    // NSPasteboard at +0 ownership. msg_send_id! retains that result using its
    // ordinary autoreleased-return convention. Requesting Option preserves nil
    // when the pasteboard service is unavailable instead of the generated
    // non-null binding's panic; a non-null result is released by Retained.
    let pasteboard: Option<Retained<NSPasteboard>> =
        unsafe { msg_send_id![NSPasteboard::class(), generalPasteboard] };
    pasteboard.ok_or_else(|| PlatformError::ClipboardAccess {
        message: "The macOS clipboard service is unavailable.".into(),
    })
}

/// Write a single (NSString, NSPasteboardType) entry to the general
/// pasteboard, after `clearContents`. Returns the bool that
/// `setString:forType:` produced.
fn write_string(pb: &NSPasteboard, value: &NSString, type_id: &NSString) -> bool {
    // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
    // SAFETY: `clearContents` is documented thread-safe and takes &self;
    // it has no preconditions beyond the receiver being a live
    // NSPasteboard, which is guaranteed by `&NSPasteboard`.
    let _change_count = unsafe { pb.clearContents() };

    // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
    // SAFETY: `setString:forType:` requires a non-null NSString and a
    // non-null NSPasteboardType. Both `value` and `type_id` are `&NSString`,
    // so the Rust borrow checker has already proved non-nullness. The call
    // returns a BOOL indicating whether the set succeeded.
    unsafe { pb.setString_forType(value, type_id) }
}

impl ClipboardBackend for MacosClipboardBackend {
    #[cfg(feature = "__test-support")]
    fn kind(&self) -> &'static str {
        "nspasteboard"
    }
    fn set_text(&self, text: &str) -> Result<(), PlatformError> {
        let pb = general_pasteboard()?;
        let ns_text: Retained<NSString> = NSString::from_str(text);
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: `NSPasteboardTypeString` is a static `&NSString` exported
        // by `objc2-app-kit`. `&*ns_text` derefs through `Retained<NSString>`
        // to `&NSString`, which is the type `setString:forType:` expects.
        let ok = write_string(&pb, &ns_text, unsafe { NSPasteboardTypeString });
        if !ok {
            return Err(PlatformError::ClipboardAccess {
                message: "NSPasteboard setString:forType:NSPasteboardTypeString returned false"
                    .to_owned(),
            });
        }
        Ok(())
    }

    fn set_html(&self, html: &str) -> Result<(), PlatformError> {
        let pb = general_pasteboard()?;
        let ns_html: Retained<NSString> = NSString::from_str(html);
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: identical reasoning to `set_text`. `NSPasteboardTypeHTML`
        // is a `'static &NSString` exported by `objc2-app-kit`; `ns_html`
        // is a freshly-Retained NSString owned by this stack frame.
        let ok = write_string(&pb, &ns_html, unsafe { NSPasteboardTypeHTML });
        if !ok {
            return Err(PlatformError::ClipboardAccess {
                message: "NSPasteboard setString:forType:NSPasteboardTypeHTML returned false"
                    .to_owned(),
            });
        }
        Ok(())
    }

    // NOTE (A5-07): this backend is PURE TRANSPORT — it decodes and returns the
    // full pasteboard string. The SECURITY §4.1 read caps (64 MiB text / 8 MiB
    // HTML) + the `ClipboardPasteRefused` record are enforced ONE layer up, in
    // `crate::clipboard::{get_text, get_html}` via `enforce_read_cap`, on the
    // decoded `String::len` (the exact §4.1 "64 MB text" metric). The cap lives
    // there rather than here so it applies uniformly to EVERY backend (this
    // NSPasteboard one and the test mock) and is witnessable through the mock
    // seam without a live pasteboard.
    fn get_text(&self) -> Option<String> {
        let pb = general_pasteboard().ok()?;
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: `stringForType:` requires a non-null NSPasteboardType and
        // returns `Option<Retained<NSString>>`; null means "no payload of
        // that type." The returned NSString is owned by this stack frame
        // until the `Retained` drops; we copy out via `to_string` (Display)
        // before drop, so no dangling pointer is exposed.
        let ns_text = unsafe { pb.stringForType(NSPasteboardTypeString) };
        ns_text.map(|s| s.to_string())
    }

    fn get_html(&self) -> Option<String> {
        let pb = general_pasteboard().ok()?;
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: identical reasoning to `get_text`, with
        // `NSPasteboardTypeHTML` instead.
        let ns_html = unsafe { pb.stringForType(NSPasteboardTypeHTML) };
        ns_html.map(|s| s.to_string())
    }

    fn write_transfer(&self, plain: &str, html: Option<&str>) -> Result<(), PlatformError> {
        // Card V5 atomic dual-format write: a SINGLE `clearContents`, then a
        // `setString:forType:` for the plain half and (when present) the html
        // half, so BOTH `NSPasteboardTypeString` and `NSPasteboardTypeHTML`
        // occupy the same pasteboard write generation. Calling `set_text` then
        // `set_html` would instead wipe the text with the html's own
        // `clearContents` (see `write_string`), leaving html only.
        let pb = general_pasteboard()?;
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: `clearContents` is documented thread-safe, takes &self, and
        // has no preconditions beyond a live NSPasteboard (guaranteed by the
        // `Retained<NSPasteboard>`). It begins a fresh write generation.
        let _change_count = unsafe { pb.clearContents() };

        let ns_text: Retained<NSString> = NSString::from_str(plain);
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: `setString:forType:` needs a non-null NSString + non-null
        // NSPasteboardType; both hold here (`NSPasteboardTypeString` is a
        // `'static` framework constant, `ns_text` a freshly-Retained NSString).
        // Returns a BOOL success flag.
        let ok_text = unsafe { pb.setString_forType(&ns_text, NSPasteboardTypeString) };
        if !ok_text {
            return Err(PlatformError::ClipboardAccess {
                message: "NSPasteboard setString:forType:NSPasteboardTypeString returned false \
                          (write_transfer plain)"
                    .to_owned(),
            });
        }
        if let Some(html) = html {
            let ns_html: Retained<NSString> = NSString::from_str(html);
            // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
            // SAFETY: identical reasoning; `NSPasteboardTypeHTML` is the
            // `'static` framework HTML type constant. No intervening
            // `clearContents`, so this ADDS the html type to the SAME write
            // generation the plain string opened.
            let ok_html = unsafe { pb.setString_forType(&ns_html, NSPasteboardTypeHTML) };
            if !ok_html {
                return Err(PlatformError::ClipboardAccess {
                    message: "NSPasteboard setString:forType:NSPasteboardTypeHTML returned false \
                              (write_transfer html)"
                        .to_owned(),
                });
            }
        }
        Ok(())
    }

    fn has_text(&self) -> bool {
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: exported framework constants are non-null static NSStrings.
        advertised_type(unsafe { NSPasteboardTypeString })
    }

    fn has_html(&self) -> bool {
        // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
        // SAFETY: exported framework constants are non-null static NSStrings.
        advertised_type(unsafe { NSPasteboardTypeHTML })
    }
}

/// Probe declared pasteboard types without requesting or decoding their payload.
fn advertised_type(type_id: &NSPasteboardType) -> bool {
    let Ok(pb) = general_pasteboard() else {
        return false;
    };
    // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
    // SAFETY: the borrowed NSString is non-null and live. Retain it while the
    // NSArray owns its entry; the matching Retained releases it on drop.
    let owned = unsafe {
        Retained::retain(type_id as *const NSPasteboardType as *mut NSPasteboardType)
            .expect("borrowed pasteboard type is non-null")
    };
    let types = NSArray::from_vec(vec![owned]);
    // TESTED-BY: openapp-platform::misc_1::macos_clipboard_real::real_nspasteboard_serial_suite
    // SAFETY: the receiver and type array are valid. This AppKit operation
    // checks advertised identifiers and never requests stringForType decoding.
    unsafe { pb.availableTypeFromArray(&types) }.is_some()
}
