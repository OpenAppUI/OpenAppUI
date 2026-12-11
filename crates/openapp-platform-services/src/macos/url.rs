//! macOS production [`UrlService`] real implementation — the `open` half and
//! the `register_scheme` half.
//!
//! This module bridges Rust → AppKit for the **outbound** `open` route: a
//! `url::Url` is routed through `NSWorkspace::openURL`, handing the URL to
//! LaunchServices which dispatches the default handler app (a browser for
//! `http(s)`, the registered app for a custom scheme). The `open` half is the
//! LOWEST-risk macOS Url surface — every objc2 symbol is verified-present in the
//! pinned `objc2-app-kit 0.2.2` / `objc2-foundation 0.2.2` family (no
//! `declare_class!`, no observer, no `Event` producer).
//!
//! `register_scheme` is the **HIGHEST-risk** macOS Url surface:
//! it makes THIS app the default LaunchServices handler for a URL scheme via the
//! `LSSetDefaultHandlerForURLScheme` C function — the **one genuinely novel
//! macOS surface in the whole service**. There is NO objc2 binding for
//! LaunchServices anywhere in the objc2 family, so it is reached through a raw
//! `extern "C"` + `#[link(name = "CoreServices", kind = "framework")]` block —
//! the FIRST raw `#[link]` framework FFI in this crate (every other macOS
//! binding goes through objc2). See the FFI block + [`MacosUrlService::register_scheme`]
//! below. It is **manual-macOS only** (it mutates the user's system
//! LaunchServices DB; an unbundled `cargo test` binary has no registrable
//! bundle identity).
//!
//! Inbound URLs do not pass through this type: they arrive through the
//! `kAEGetURL` Apple Event handler in `openapp-platform` and reach the app as
//! `WidgetApp::deep_links`.
//!
//! # SAFETY
//!
//! Every `unsafe { ... }` block carries a per-block `// SAFETY:` comment naming
//! the contract that makes it sound (Apple-documented behavior, lifetime rules,
//! thread safety), mirroring the discipline established in
//! [`crate::macos::power`] (`macos/power.rs:5-49`).
//!
//! # Bridges used
//!
//! - `NSString::from_str(&str)` — copies a `&str` (the `url::Url`'s string form,
//!   the scheme, the bundle id) into a retained `NSString` (objc2-foundation,
//!   `NSString` feature — already enabled).
//! - `NSURL::URLWithString(&NSString) -> Option<Retained<NSURL>>` — the
//!   Apple-documented class constructor; returns `nil` (modeled as `None`) for a
//!   string that is not a well-formed URL (objc2-foundation, the `NSURL`
//!   feature + the already-enabled `NSString` feature that gates
//!   the `URLWithString:` method).
//! - `NSWorkspace::sharedWorkspace() -> Retained<NSWorkspace>` — the
//!   Apple-documented process singleton (objc2-app-kit, `NSWorkspace` feature —
//!   already enabled).
//! - `NSWorkspace::openURL(&NSURL) -> bool` — hands the URL to LaunchServices;
//!   `true` = the OS accepted the open request.
//! - `NSBundle::mainBundle().bundleIdentifier() -> Option<Retained<NSString>>`
//!   — the calling app's `CFBundleIdentifier` (or `None` for an unbundled
//!   binary). The `register_scheme` registrable identity (objc2-foundation,
//!   `NSBundle` feature — already enabled).
//! - `LSSetDefaultHandlerForURLScheme(CFStringRef, CFStringRef) -> OSStatus`
//!   — the raw CoreServices C function (`register_scheme`); see the FFI block.
//!
//! # `register_scheme` CFString source — toll-free bridging (no new dep,
//! # no manual Create-Rule)
//!
//! `LSSetDefaultHandlerForURLScheme` takes two `CFStringRef`s. Rather than a
//! SECOND raw FFI block declaring `CFStringCreateWithBytes` / `CFRelease` and
//! hand-managing the CoreFoundation "Create Rule" `+1` retain (an error-prone
//! manual lifetime the house rejects — a dropped `CFRelease` leaks, a double
//! `CFRelease` is a UAF), this module uses **toll-free bridging**: an
//! `NSString *` pointer IS a `CFStringRef` (an ABI-stable, Apple-documented
//! guarantee — `NSString` and `CFString` are the same object across the bridge).
//! So the existing `objc2-foundation::NSString` (already a dependency, used by
//! `open` above) supplies both CFStrings via
//! `Retained::as_ptr(&nsstring) as CFStringRef`, and objc2's `Retained<NSString>`
//! RAII owns the lifetime — `CFRelease` is balanced by construction, with no raw
//! pointer to leak or double-free. This is a typed-`CFString` source realized
//! through the *already-present* objc2 dep instead of a new
//! `core-foundation` edge: it keeps the genuinely-novel `#[link]` surface to
//! EXACTLY the one `LSSetDefaultHandlerForURLScheme` function, adds ZERO new
//! Cargo deps, and removes the manual Create-Rule lifetime risk entirely.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::os::raw::c_void;

use objc2::rc::Retained;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString, NSURL};
use url::Url;

use openapp_platform::PlatformError;

use crate::url::UrlService;

// ─────────────────────────────────────────────────────────────────────
// LaunchServices C-FFI — the ONE novel raw `#[link]` surface in this crate
// ─────────────────────────────────────────────────────────────────────
//
// `LSSetDefaultHandlerForURLScheme` has no objc2 binding anywhere in the objc2
// family (LaunchServices is not wrapped), and there is no other `extern "C"` /
// `#[link]` precedent in `openapp-platform-services` — every existing macOS
// binding goes through objc2 (`macos/power.rs`, `macos/locale.rs`,
// `status_item/macos.rs`). This is the FIRST raw
// framework FFI block in the crate (card p5ps-13 §2 gap + INDEX §3 Url row).

/// Opaque CoreFoundation `CFStringRef` (`const struct __CFString *`). An
/// `NSString *` is toll-free-bridged to this type (Apple-documented), so the
/// call site supplies it as `Retained::<NSString>::as_ptr(&s) as CFStringRef`.
type CFStringRef = *const c_void;

/// `OSStatus` (`SInt32`); `noErr == 0`. CoreServices `MacTypes.h`.
type OSStatus = i32;

/// `noErr` — the `OSStatus` success value (`MacTypes.h`).
const NO_ERR: OSStatus = 0;

// LaunchServices lives in the CoreServices umbrella framework. This is the
// first `#[link]` in the crate (INDEX §3 Url "no in-tree precedent").
//
// Note: `objc2-app-kit` (the `open` path's dep) ALREADY transitively links
// AppKit→CoreServices, so the symbol happens to resolve even without this
// attribute today (card §10 anticipated this: "the explicit `#[link]` is
// additive, not conflicting"). The attribute is kept as the EXPLICIT,
// self-documenting framework edge `register_scheme` genuinely depends on — it
// makes the binding robust against a future refactor that drops the AppKit dep
// (e.g. a `--no-default-features` path, or relocating `open`) rather than
// silently relying on a transitive link. The genuinely load-bearing pieces are
// the ABI-exact `extern "C"` signature + the actual call below.
#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    /// Sets the user's default LaunchServices handler app (by bundle id) for a
    /// URL scheme. Returns `noErr` (0) on success, a non-zero `OSStatus`
    /// otherwise.
    ///
    /// Exact C signature (verified against the macOS SDK
    /// `LaunchServices.framework/Headers/LSInfo.h`):
    /// ```c
    /// extern OSStatus LSSetDefaultHandlerForURLScheme(
    ///     CFStringRef inURLScheme,
    ///     CFStringRef inHandlerBundleID);
    /// ```
    fn LSSetDefaultHandlerForURLScheme(
        in_url_scheme: CFStringRef,
        in_handler_bundle_id: CFStringRef,
    ) -> OSStatus;
}

/// macOS production [`UrlService`] real implementation.
///
/// `open` routes through `NSWorkspace::openURL`;
/// `register_scheme` makes this app the default LaunchServices handler for a URL
/// scheme via the `LSSetDefaultHandlerForURLScheme` CoreServices C-FFI. The
/// [`crate::PlatformUrlService`] alias resolves to this type on macOS and to
/// [`crate::NoopUrlService`] elsewhere — exactly as
/// [`crate::PlatformPowerService`] / [`crate::PlatformLocaleSource`] resolve.
///
/// # Construction
///
/// [`Self::new`] needs no `MainThreadMarker`: `open`'s only AppKit call,
/// `NSWorkspace::sharedWorkspace()`, is a class method with no `mtm` parameter
/// in objc2-app-kit 0.2 (same contract as `macos/power.rs:237`), and it does
/// not touch the signal runtime. Inbound links are not this handle's:
/// `WidgetApp::deep_links` is the one inbound door.
pub struct MacosUrlService {
    _private: (),
}

impl MacosUrlService {
    /// Construct a new `MacosUrlService` — signal-free; no main-thread proof
    /// is required (`open`'s `NSWorkspace::sharedWorkspace()` is a class
    /// method that takes no `mtm`).
    pub fn new() -> Self {
        Self { _private: () }
    }

    /// The calling app's main-bundle identifier (`CFBundleIdentifier`), or
    /// `None` for an unbundled executable (e.g. an unbundled `cargo test`
    /// binary).
    ///
    /// `register_scheme` needs this as the registrable identity it hands to
    /// LaunchServices — an unbundled binary has no identity to register, which
    /// is exactly WHY `register_scheme` is manual-macOS only (it needs a real
    /// bundled app).
    fn bundle_identifier(&self) -> Option<Retained<NSString>> {
        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::url_register_scheme_in_an_unbundled_binary_reports_no_bundle_identifier
        // SAFETY: `NSBundle::mainBundle()` is an Apple-documented class accessor
        // returning the process's non-null main bundle; `bundleIdentifier()` is
        // a documented instance accessor returning the bundle's
        // `CFBundleIdentifier` (or `nil` → `None` for an unbundled executable).
        // Neither requires a main-thread marker.
        unsafe { NSBundle::mainBundle().bundleIdentifier() }
    }
}

impl Default for MacosUrlService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for MacosUrlService {}
impl UrlService for MacosUrlService {
    fn open(&self, url: &Url) -> Result<(), PlatformError> {
        // 1. url::Url -> &str -> NSString (the bridge source; D1 url::Url type).
        let s = NSString::from_str(url.as_str());

        // 2. NSString -> NSURL via URLWithString (Option: a non-URL string -> nil).
        //
        // TESTED-BY: openapp-platform-services::misc_2::macos_unsafe_t3_services::url_open_surfaces_an_nsurl_rejection_as_unsupported
        // SAFETY: `URLWithString:` is Apple-documented to return `nil` for a
        // string that is not a well-formed URL; objc2 models that as
        // `Option<Retained<NSURL>>`. `&s` is a live `NSString` just constructed
        // above (kept alive across the call), satisfying the `&NSString`
        // argument contract.
        let nsurl: Retained<NSURL> = match unsafe { NSURL::URLWithString(&s) } {
            Some(u) => u,
            // `url::Url` already guarantees a parseable URL, so `nil` here is an
            // AppKit-side rejection — surface it as an error, never silently
            // drop the request (DECISIONS.md D4 — no silent failure).
            None => {
                return Err(PlatformError::Unsupported {
                    capability: "url_open_invalid_nsurl",
                    backend: "macos",
                });
            }
        };

        // 3. NSWorkspace singleton (process-lifetime; no `mtm` param in 0.2).
        //
        // UNTESTABLE-ON-MACOS: `openURL:` hands every URL to LaunchServices, which launches the scheme's handler app or, for a scheme with no handler, presents its "no application set to open the URL" alert (`sharedWorkspace` is reached only on that path)
        // SAFETY: `sharedWorkspace()` is the Apple-documented process singleton;
        // it requires no main-thread marker (a class method without an `mtm`
        // parameter in objc2-app-kit 0.2) and returns a process-lifetime
        // `Retained<NSWorkspace>` — the same contract as `macos/power.rs:237`.
        let workspace: Retained<NSWorkspace> = unsafe { NSWorkspace::sharedWorkspace() };

        // 4. openURL -> bool. `true` = the OS accepted the open request.
        //
        // UNTESTABLE-ON-MACOS: `openURL:` hands every URL to LaunchServices, which launches the scheme's handler app or, for a scheme with no handler, presents its "no application set to open the URL" alert
        // SAFETY: `openURL:` takes a live `&NSURL` (kept alive by `nsurl`); the
        // call hands the URL to LaunchServices, which dispatches the default
        // handler app on the main runloop. The receiver `workspace` is the live
        // process singleton from the call above.
        let ok: bool = unsafe { workspace.openURL(&nsurl) };

        // 5. bool -> Result (D4 NO SILENT FAILURE — a `false` is a real error,
        //    e.g. an unhandled scheme with no registered app).
        if ok {
            Ok(())
        } else {
            Err(PlatformError::Unsupported {
                capability: "url_open_workspace_rejected",
                backend: "macos",
            })
        }
    }

    fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError> {
        crate::url::validate_scheme(scheme)?;
        // 1. The registrable identity: THIS app's main-bundle id. An unbundled
        //    binary has no identity → `Unsupported` (never a spurious `Ok`,
        //    DECISIONS.md D4). This is the manual-only gate: register_scheme
        //    needs a real bundled app to register against.
        let bundle_id: Retained<NSString> =
            self.bundle_identifier().ok_or(PlatformError::Unsupported {
                capability: "url_register_scheme_no_bundle_identifier",
                backend: "macos",
            })?;

        // 2. The scheme string as an NSString (toll-free-bridged to CFStringRef
        //    at the call below). `from_str` retains it; the `Retained` owns the
        //    lifetime across the FFI call (no manual Create-Rule release).
        let scheme_ns: Retained<NSString> = NSString::from_str(scheme);

        // 3. Call the LaunchServices C function. Both args are CFStringRefs via
        //    toll-free bridging from the live NSStrings.
        //
        // UNTESTABLE-ON-MACOS: needs a bundled app with a CFBundleIdentifier (a test binary has none: misc_2::macos_unsafe_t3_services::url_register_scheme_in_an_unbundled_binary_reports_no_bundle_identifier), and it rewrites the user's LaunchServices default handler for the scheme
        // SAFETY: `LSSetDefaultHandlerForURLScheme` is the Apple-documented
        // CoreServices C function declared above with the exact SDK signature
        // (`LSInfo.h`: `OSStatus LSSetDefaultHandlerForURLScheme(CFStringRef,
        // CFStringRef)`). Both arguments are non-null `CFStringRef`s obtained by
        // toll-free bridging from the live `Retained<NSString>`s (`scheme_ns`,
        // `bundle_id`) — an `NSString *` IS a `CFStringRef` (ABI-stable Apple
        // guarantee). `Retained::as_ptr` is documented valid for at least as
        // long as the `Retained` is held; both `scheme_ns` and `bundle_id`
        // outlive this call, so the pointers stay valid for the call's
        // duration. The function does NOT take ownership of (retain past the
        // call / release) its arguments (it copies what it needs into the
        // LaunchServices DB), so objc2's RAII release of the two NSStrings after
        // this scope is correct and balanced (no leak, no double-free).
        let status: OSStatus = unsafe {
            LSSetDefaultHandlerForURLScheme(
                Retained::as_ptr(&scheme_ns) as CFStringRef,
                Retained::as_ptr(&bundle_id) as CFStringRef,
            )
        };

        // 4. OSStatus -> Result. `noErr` (0) = the LaunchServices DB now records
        //    this app as the default handler for `scheme`; a non-zero status is
        //    a real failure surfaced as an error, NEVER swallowed (DECISIONS.md
        //    D4 — an app that thinks it registered a scheme LaunchServices
        //    rejected is exactly the silent-failure the house rejects).
        if status == NO_ERR {
            Ok(())
        } else {
            Err(PlatformError::Unsupported {
                capability: "url_register_scheme_launchservices_rejected",
                backend: "macos",
            })
        }
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::MacosUrl
    }
}
