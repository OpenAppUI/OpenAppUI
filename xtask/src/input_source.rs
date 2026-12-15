//! Text Input Source (TIS) wrappers for the xtask test runner.
//!
//! Programmatic input-source switching for the P1.6.3 IME smoke tests.
//! The TIS APIs live in macOS's Carbon `HIToolbox` framework — deprecated
//! by Apple but still functional through current macOS releases (the
//! recommended replacements are SwiftUI-only). System-level test runners
//! (rdev, enigo, AutomatorScript-based test rigs) use these same APIs.
//!
//! ## Safety
//!
//! SAFETY: per-module rationale.
//!
//! This module is the second `unsafe` cluster in `xtask` (the first is
//! `event_post.rs`, which posts NSEvents). Every `unsafe { ... }` block
//! has a per-block `// SAFETY:` comment naming the contract that makes
//! it sound. The load-bearing invariants enumerated:
//!
//! 1. **Main-thread residency.** TIS APIs (`TISCopyCurrentKeyboardInputSource`,
//!    `TISCreateInputSourceList`, `TISSelectInputSource`,
//!    `TISGetInputSourceProperty`) are documented to require execution on
//!    the main thread when called from an AppKit-bound process. Apple's
//!    "Text Input Source Services Reference" notes the framework was
//!    designed for the AppKit dispatch model. The trust-based contract is
//!    enforced by a debug-assertions `#[cfg(debug_assertions)]` runtime
//!    check at every entry-point — see `assert_main_thread`.
//!
//! 2. **CFType ownership semantics.** `TISCopyCurrentKeyboardInputSource`
//!    and `TISCreateInputSourceList` follow Core Foundation's "Create
//!    Rule" — the caller owns a +1 retain and MUST `CFRelease` the
//!    returned object exactly once. `TISGetInputSourceProperty` follows
//!    the "Get Rule" — the returned value is a borrow, MUST NOT be
//!    released. `PriorInputSource` and the internal `OwnedSource`
//!    capture the "Create Rule" half by RAII; the "Get Rule" callers
//!    (string extraction) hold borrows for their immediate scope only.
//!
//! 3. **Carbon framework linkage.** This module declares an
//!    `extern "C"` block linking the Carbon framework. The framework is
//!    present on every macOS install (used by AppKit internally). The
//!    deprecation warnings are silenced at the link-attribute level —
//!    Apple has not removed the symbols.
//!
//! 4. **CFStringRef / CFArrayRef / CFTypeRef as opaque pointers.** All
//!    Core Foundation types here are `*const c_void` raw pointers wrapped
//!    in newtypes for type-safety on the Rust side. We never dereference
//!    the inner data; we only pass the pointers to TIS / CF C functions
//!    and check for null returns.
//!
//! 5. **Empty-CFArray / null-property safety.** Every TIS call may
//!    return null (no input source matched / not installed / property
//!    missing). The wrappers convert null returns into
//!    `TestError::Other` with diagnostics so missing input sources
//!    surface as errors, not panics.
//!
//! ## Why raw FFI rather than a `core-foundation` crate dep
//!
//! The TIS API surface this module needs is tiny (4 functions + 2 typed
//! constants); pulling in `core-foundation = "0.10"` for a handful of
//! string-bridging helpers expands the dep tree more than it pays for.
//! Raw FFI keeps the unsafe surface visible and auditable. The pattern
//! mirrors `crates/openapp-platform/src/macos/clipboard.rs`'s objc2
//! discipline — concentrated unsafe in one well-documented module.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{c_void, CStr};
use std::os::raw::c_char;
use std::ptr;

#[cfg(debug_assertions)]
use objc2_foundation::MainThreadMarker;

use crate::error::TestError;

// ── Core Foundation / TIS opaque-pointer types ──────────────────────────

/// Opaque CF type pointer (used wherever the API takes `CFTypeRef`,
/// `CFStringRef`, `CFArrayRef`, etc. — Core Foundation is dynamically
/// typed at the C ABI; we treat them as opaque).
type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFArrayRef = *const c_void;
type CFIndex = isize;
type CFTypeID = usize;
type Boolean = u8;

/// CFStringEncoding for `kCFStringEncodingUTF8` per Apple's
/// `CFString.h`.
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

// ── Carbon HIToolbox + Core Foundation FFI ──────────────────────────────
//
// The `Carbon` framework is the umbrella that re-exports HIToolbox's
// TIS symbols + the CF base symbols transitively via CoreFoundation.
// Linking against `Carbon` pulls all of them.

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    // TIS — Text Input Source Services.
    fn TISCopyCurrentKeyboardInputSource() -> CFTypeRef;
    fn TISCreateInputSourceList(
        properties: CFTypeRef, // CFDictionaryRef or NULL for "all"
        include_all_installed: Boolean,
    ) -> CFArrayRef;
    fn TISSelectInputSource(input_source: CFTypeRef) -> i32; // OSStatus
    fn TISGetInputSourceProperty(input_source: CFTypeRef, property_key: CFStringRef) -> CFTypeRef;

    // TIS property-key constants, exported as `CFStringRef` globals.
    static kTISPropertyInputSourceID: CFStringRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CFTypeRef);
    fn CFArrayGetCount(the_array: CFArrayRef) -> CFIndex;
    fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: CFIndex) -> CFTypeRef;
    fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: CFIndex,
        encoding: u32,
    ) -> Boolean;
    fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
    fn CFStringGetTypeID() -> CFTypeID;
    fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
}

// ── Public surface ──────────────────────────────────────────────────────

/// Identifies a system input source for `select_input_source`.
///
/// v0.1 covers the three IMEs P1.6.3 needs (Pinyin Simplified, Japanese
/// Hiragana, Korean 2-Set); future cards extend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputSourceLang {
    /// Simplified Chinese — Pinyin (`com.apple.inputmethod.SCIM.ITABC`).
    PinyinSimplified,
    /// Japanese — Hiragana
    /// (`com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese`).
    JapaneseHiragana,
    /// Korean — 2-Set Hangul
    /// (`com.apple.inputmethod.Korean.2SetKorean`).
    Hangul2Set,
}

impl InputSourceLang {
    /// Canonical TIS input-source ID matched by `select_input_source`.
    pub fn input_source_id(self) -> &'static str {
        match self {
            Self::PinyinSimplified => "com.apple.inputmethod.SCIM.ITABC",
            Self::JapaneseHiragana => "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese",
            Self::Hangul2Set => "com.apple.inputmethod.Korean.2SetKorean",
        }
    }

    /// Human-readable name for diagnostic surfaces.
    pub fn human_name(self) -> &'static str {
        match self {
            Self::PinyinSimplified => "Simplified Chinese — Pinyin",
            Self::JapaneseHiragana => "Japanese — Hiragana (Romaji)",
            Self::Hangul2Set => "Korean — 2-Set Hangul",
        }
    }
}

/// Debug-assertions check that the current thread is the macOS main
/// thread. Trust-based contract enforcement per README §"Unsafe code
/// review" — TIS APIs are designed for AppKit's main-thread dispatch.
///
/// In release builds this compiles to nothing; in debug builds it
/// panics on contract violation.
#[cfg(debug_assertions)]
#[inline]
pub fn assert_main_thread(call_site: &'static str) {
    if MainThreadMarker::new().is_none() {
        panic!(
            "xtask::input_source::{call_site} called off the main thread; \
             TIS / Carbon HIToolbox APIs require main-thread residency"
        );
    }
}

/// Release build no-op (debug builds enforce the contract above).
#[cfg(not(debug_assertions))]
#[inline]
pub fn assert_main_thread(_call_site: &'static str) {}

/// Owned reference to a TIS input source. Wraps the `+1` retain returned
/// by `TISCopyCurrentKeyboardInputSource` (or by the internal
/// `copy_input_source_for_id` array-walk); `Drop` calls `CFRelease`
/// exactly once.
pub struct PriorInputSource {
    /// CF-owning pointer; `CFRelease` on drop. Always non-null while
    /// the value is live.
    raw: CFTypeRef,
}

// SAFETY: A `PriorInputSource` owns a single +1 CF retain that is
// released on `Drop`. Sending the value to another thread transfers
// ownership of that single retain; CF objects are documented thread-
// transferable for ownership purposes (the API restrictions are
// "main-thread-only" not "single-thread-only"). The `assert_main_thread`
// debug check at every TIS call site catches any actual cross-thread
// use violation.
unsafe impl Send for PriorInputSource {}

impl Drop for PriorInputSource {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            // `self.raw` was obtained via TIS's "Create Rule"
            // (TISCopyCurrentKeyboardInputSource or
            // TISCreateInputSourceList +
            // CFArrayGetValueAtIndex+CFRetain). The +1 retain is
            // balanced by exactly this one `CFRelease`. Setting the
            // pointer to null after the call would be redundant since
            // `Drop::drop` runs once.
            // SAFETY: per-block annotation — rationale immediately above.
            unsafe { CFRelease(self.raw) };
        }
    }
}

/// Capture the system's current input source so it can be restored
/// after the test. Caller MUST eventually pass this to
/// `restore_input_source` (or drop it; the destructor runs and
/// CFReleases the retain — but the system input source remains as the
/// test left it). Tests use `restore_input_source` for explicit control.
pub fn current_input_source() -> Result<PriorInputSource, TestError> {
    assert_main_thread("current_input_source");

    // SAFETY: TISCopyCurrentKeyboardInputSource takes no parameters and
    // returns either NULL (no current keyboard input source — exotic; an
    // error condition) or a +1-retained CFTypeRef. The pointer is
    // owned by `PriorInputSource` whose `Drop` calls `CFRelease`.
    let raw = unsafe { TISCopyCurrentKeyboardInputSource() };
    if raw.is_null() {
        return Err(TestError::Other(
            "TISCopyCurrentKeyboardInputSource returned NULL — no current keyboard input source"
                .to_owned(),
        ));
    }
    Ok(PriorInputSource { raw })
}

/// Switch the system input source to the given `lang`. Returns the
/// prior input source for restoration after the test completes.
///
/// On not-installed (the user does not have the requested IME enabled
/// in System Settings > Keyboard > Text Input), returns
/// `TestError::Other("input source <name> not installed; install via
/// System Settings > Keyboard > Text Input")`. The error message is
/// load-bearing (AC #16 grep target).
pub fn select_input_source(lang: InputSourceLang) -> Result<PriorInputSource, TestError> {
    assert_main_thread("select_input_source");

    let prior = current_input_source()?;
    let id = lang.input_source_id();

    let source = copy_input_source_for_id(id).ok_or_else(|| {
        TestError::Other(format!(
            "input source '{id}' ({}) not installed on this host; \
             install via System Settings > Keyboard > Text Input",
            lang.human_name()
        ))
    })?;

    // SAFETY: TISSelectInputSource takes a non-null CFTypeRef pointing
    // at a valid TISInputSource (we just resolved it via the array
    // walk in `copy_input_source_for_id` which guarantees non-null on
    // the `Some` branch) and returns OSStatus. Non-zero OSStatus is an
    // error per Apple's documentation; we surface it as
    // `TestError::Other`. The reference is +1-retained inside
    // `OwnedSource`; `TISSelectInputSource` does not consume the retain.
    let status = unsafe { TISSelectInputSource(source.raw) };
    drop(source); // CFRelease the +1 retain we no longer need

    if status != 0 {
        return Err(TestError::Other(format!(
            "TISSelectInputSource('{id}') failed with OSStatus {status}"
        )));
    }
    Ok(prior)
}

/// Restore a previously-captured input source. Idempotent — calling
/// twice is harmless because `TISSelectInputSource` against an
/// already-selected source is a no-op at the AppKit level (both return
/// `noErr`).
pub fn restore_input_source(prior: &PriorInputSource) -> Result<(), TestError> {
    assert_main_thread("restore_input_source");

    if prior.raw.is_null() {
        // Defensive — `current_input_source` returns Err on null, so
        // we should never see this; but the field is technically
        // nullable per the type.
        return Err(TestError::Other(
            "restore_input_source: prior input source is null".to_owned(),
        ));
    }

    // SAFETY: `prior.raw` is a +1-retained CFTypeRef pointing at a
    // valid TISInputSource (captured by `current_input_source`); we
    // retain ownership of that retain via `prior` (no CFRelease here).
    // TISSelectInputSource takes a borrow.
    let status = unsafe { TISSelectInputSource(prior.raw) };
    if status != 0 {
        return Err(TestError::Other(format!(
            "TISSelectInputSource(prior) failed with OSStatus {status}"
        )));
    }
    Ok(())
}

// ── Internals: input-source enumeration + ID matching ───────────────────

/// Wrapper around a CF-owned (`+1`) input-source reference. Distinguished
/// from `PriorInputSource` only at the type level — they do the same
/// thing but the public/internal split documents intent.
struct OwnedSource {
    raw: CFTypeRef,
}

impl Drop for OwnedSource {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            // self.raw is +1-retained by the CF Create Rule (cloned via
            // CFRetain in `copy_input_source_for_id`).
            // SAFETY: per-block annotation — rationale immediately above.
            unsafe { CFRelease(self.raw) };
        }
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
}

/// Enumerate all installed keyboard input sources, return the one
/// whose `kTISPropertyInputSourceID` matches `id`, or `None` if not
/// installed.
fn copy_input_source_for_id(id: &str) -> Option<OwnedSource> {
    assert_main_thread("copy_input_source_for_id");

    // SAFETY: TISCreateInputSourceList(NULL, true) returns a +1-
    // retained CFArrayRef of all installed input sources (NULL filter
    // means "no filtering"; `true` means include sources not currently
    // enabled too, so we can find an IME the user has installed but
    // isn't actively using). Returns NULL on failure, which we surface
    // as None.
    let array = unsafe { TISCreateInputSourceList(ptr::null(), 1) };
    if array.is_null() {
        return None;
    }

    // RAII wrapper for the array — release on early-return / panic.
    let array_guard = ArrayGuard(array);

    // SAFETY: CFArrayGetCount on a non-null CFArrayRef returns the
    // number of elements (CFIndex; non-negative).
    let count = unsafe { CFArrayGetCount(array_guard.0) };

    let key = unsafe {
        // SAFETY: kTISPropertyInputSourceID is a CFStringRef static
        // exported by HIToolbox (always live; framework-managed). We
        // read its value (a pointer) — no retain/release.
        kTISPropertyInputSourceID
    };

    for i in 0..count {
        // SAFETY: i is in `[0, count)`; CFArrayGetValueAtIndex returns
        // a borrow (Get Rule) — we do NOT release it.
        let source = unsafe { CFArrayGetValueAtIndex(array_guard.0, i) };
        if source.is_null() {
            continue;
        }

        // SAFETY: TISGetInputSourceProperty follows the Get Rule;
        // returned ref is borrowed (don't release). May be NULL when
        // the property is absent.
        let id_value = unsafe { TISGetInputSourceProperty(source, key) };
        if id_value.is_null() {
            continue;
        }

        // The returned property is a CFStringRef per Apple docs.
        // Confirm by type ID before reading.
        // SAFETY: CFGetTypeID is safe for any non-null CFTypeRef;
        // CFStringGetTypeID is a constant.
        let is_string = unsafe { CFGetTypeID(id_value) == CFStringGetTypeID() };
        if !is_string {
            continue;
        }

        if let Some(this_id) = cfstring_to_owned(id_value) {
            if this_id == id {
                // Found it — bump the retain on the source so the
                // `OwnedSource` we return owns its own +1, then return.
                // SAFETY: CFRetain on a non-null CFTypeRef returns the
                // same pointer with a +1 retain. The borrow `source`
                // came from CFArrayGetValueAtIndex (Get Rule); we
                // promote it to a +1 owned ref before the array is
                // released by `array_guard`'s drop.
                let retained = unsafe { CFRetain(source) };
                return Some(OwnedSource { raw: retained });
            }
        }
    }
    None
}

/// RAII for an owned CFArrayRef.
struct ArrayGuard(CFArrayRef);

impl Drop for ArrayGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // `self.0` is +1-retained by TISCreateInputSourceList's
            // Create Rule. CFRelease balances it.
            // SAFETY: per-block annotation — rationale immediately above.
            unsafe { CFRelease(self.0) };
        }
    }
}

/// Read a CFStringRef into an owned Rust `String`, or `None` if the
/// conversion fails.
fn cfstring_to_owned(s: CFStringRef) -> Option<String> {
    if s.is_null() {
        return None;
    }
    // SAFETY: CFStringGetLength on a non-null CFStringRef returns the
    // length in UTF-16 code units. The UTF-8 byte length is at most
    // 4× this (CFString's UTF-8 encoding is bounded). Add 1 for the
    // NUL terminator.
    let len = unsafe { CFStringGetLength(s) };
    if len < 0 {
        return None;
    }
    let cap = (len as usize).saturating_mul(4) + 1;
    let mut buf: Vec<u8> = vec![0; cap];

    // SAFETY: CFStringGetCString writes a NUL-terminated UTF-8 string
    // into `buf` if the string fits in `cap` bytes (it does — see the
    // 4× multiplier above). Returns `false` on overflow; we treat that
    // as conversion failure. `buf` is `&mut [u8]` so the pointer +
    // length pair is valid for the duration of the call.
    let ok = unsafe {
        CFStringGetCString(
            s,
            buf.as_mut_ptr() as *mut c_char,
            cap as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
        )
    };
    if ok == 0 {
        return None;
    }

    // SAFETY: CFStringGetCString writes a NUL-terminated string into
    // `buf` on success; CStr::from_ptr finds the NUL. The buf-length
    // bound is documented (cap; we never read past it).
    let cstr = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) };
    cstr.to_str().ok().map(|s| s.to_owned())
}
