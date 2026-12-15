//! macOS production `NSEvent` global + local keydown monitor backend for the
//! [`crate::hotkey_service::SystemHotkeyService`].
//!
//! [`NsEventMonitorBackend`] implements the platform-neutral
//! [`HotkeyMonitorBackend`] seam by installing two `NSEvent` monitors:
//!
//! - `+[NSEvent addGlobalMonitorForEventsMatchingMask:handler:]` — the
//!   **out-of-app** path: it observes key-down events delivered to OTHER
//!   applications, so a registered hotkey (Cmd+Shift+I) fires even while the
//!   inspected app is in the background. Apple only delivers to this monitor
//!   when the process is **Accessibility-trusted** (see below).
//! - `+[NSEvent addLocalMonitorForEventsMatchingMask:handler:]` — the
//!   **in-app** path: a global monitor never sees events delivered to your
//!   OWN app, so the local monitor is required for the focused case. Its
//!   handler forwards the event unchanged (returns it) so normal key routing
//!   — and the widget-runtime KeyDown fallback — are unaffected.
//!
//! # SAFETY
//!
//! This module bridges Rust → AppKit via `objc2 0.5` + `objc2-app-kit 0.2` +
//! `block2 0.5`. Every `unsafe { ... }` block carries a per-block `// SAFETY:`
//! comment naming the contract that makes it sound, per the
//! `crate::macos` module discipline (`src/macos/mod.rs:1-23`).
//!
//! # Main-thread requirement
//!
//! `NSEvent`'s `add*MonitorForEventsMatchingMask:handler:` and `removeMonitor:`
//! are documented main-thread AppKit calls, and the monitor handler blocks are
//! delivered on the main run loop. [`Self::install_keydown_monitor`] resolves a
//! `MainThreadMarker` as defense-in-depth (debug-panics off-main, mirroring
//! [`crate::macos::dialog`]'s `require_main_thread`); production install runs
//! from [`crate::run_app`] on the main thread.
//!
//! # Accessibility permission (what the app must request)
//!
//! `AXIsProcessTrusted()` reports whether the host process may observe global
//! keyboard input. When it is `false`, the GLOBAL monitor installs but never
//! fires — the OS withholds out-of-app key events — so
//! [`crate::HotkeyService::register_global_hotkey`] returns
//! [`crate::HotkeyError::AccessibilityDenied`]. The LOCAL monitor needs no
//! grant and keeps working. To light up the out-of-app path the app must ask
//! the user to grant Accessibility: either call
//! `AXIsProcessTrustedWithOptions({kAXTrustedCheckOptionPrompt: true})` at
//! startup (opens the System Settings pane), or document the manual grant at
//! **System Settings → Privacy & Security → Accessibility**.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};
use objc2_foundation::MainThreadMarker;

use crate::hotkey_service::monitor::{
    HotkeyMonitorBackend, KeyDownEvent, MonitorHandle, MonitorScope,
};

// `AXIsProcessTrusted` lives in the ApplicationServices umbrella framework
// (HIServices). It is NOT surfaced by objc2-app-kit, so we name it via a
// minimal, ABI-exact `extern "C"` block + an explicit framework link — the
// same pattern `crate::macos::url`'s `LSSetDefaultHandlerForURLScheme` uses
// (`openapp-platform-services/src/macos/url.rs:132`).
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// Returns whether the current process is trusted for Accessibility (may
    /// observe/synthesize global input). Exact C signature (macOS SDK
    /// `ApplicationServices/HIServices/AXUIElement.h`):
    /// ```c
    /// extern Boolean AXIsProcessTrusted(void);
    /// ```
    /// `Boolean` is `unsigned char` (0 = NO, 1 = YES) — declared here as `u8`
    /// and compared against 0 for an ABI-faithful bridge.
    fn AXIsProcessTrusted() -> u8;
}

/// Production [`HotkeyMonitorBackend`] backed by real `NSEvent` monitors.
///
/// Zero-sized: it holds no state; each call resolves the main-thread marker /
/// trust status fresh from the OS.
pub(crate) struct NsEventMonitorBackend;

impl NsEventMonitorBackend {
    /// Construct the backend. No OS calls here — the monitors install lazily
    /// on the first
    /// [`crate::HotkeyService::register_global_hotkey`], which is where the
    /// main-thread requirement is enforced.
    pub(crate) fn new() -> Self {
        Self
    }
}

/// Resolve a `MainThreadMarker`, enforcing the AppKit main-thread contract.
///
/// Debug builds panic off-main (catches misuse in tests / dev); release builds
/// log + return `None` so the caller skips the install rather than risking UB.
fn require_main_thread() -> Option<MainThreadMarker> {
    if let Some(mtm) = MainThreadMarker::new() {
        return Some(mtm);
    }
    #[cfg(debug_assertions)]
    panic!(
        "openapp-platform::macos::hotkey_monitor: NSEvent monitors must be \
         installed/removed on the main thread (ARCH §13.1)"
    );
    #[cfg(not(debug_assertions))]
    {
        log::warn!(
            "NsEventMonitorBackend: invoked off the main thread; skipping \
             NSEvent monitor install"
        );
        None
    }
}

/// Decode an `NSEvent` key-down into the plain-typed [`KeyDownEvent`] the
/// dispatch core matches on.
fn decode_keydown(event: &NSEvent) -> KeyDownEvent {
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_hotkey_monitors_fire_and_remove
    // SAFETY: `keyCode` / `modifierFlags` are Apple-documented readonly
    // property getters on any `NSEvent`; the monitor handler is delivered a
    // live, non-null event on the main thread.
    let key_code = unsafe { event.keyCode() };
    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_hotkey_monitors_fire_and_remove
    // SAFETY: as `keyCode` above — `modifierFlags` is a readonly property getter on the live,
    // non-null `NSEvent` the monitor delivers on the main thread.
    let flags = unsafe { event.modifierFlags() };
    KeyDownEvent {
        key_code,
        command: flags.contains(NSEventModifierFlags::NSEventModifierFlagCommand),
        shift: flags.contains(NSEventModifierFlags::NSEventModifierFlagShift),
        control: flags.contains(NSEventModifierFlags::NSEventModifierFlagControl),
        option: flags.contains(NSEventModifierFlags::NSEventModifierFlagOption),
    }
}

/// Wrap an `NSEvent` monitor token in a [`MonitorHandle`] whose `Drop` calls
/// `+[NSEvent removeMonitor:]` (guarded to the main thread).
fn into_handle(token: Retained<AnyObject>) -> MonitorHandle {
    MonitorHandle::new(move || {
        // `removeMonitor:` is a main-thread AppKit call. The production
        // service lives in the main-thread thread-local slot, so its Drop
        // (and thus this teardown) runs on the main thread. If we are somehow
        // off-main, skip removal (leaking a process-lifetime monitor) rather
        // than risk UB.
        if MainThreadMarker::new().is_none() {
            log::warn!(
                "NsEventMonitorBackend: monitor teardown off the main thread; \
                 leaking the NSEvent monitor rather than removing it off-main"
            );
            return;
        }
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_hotkey_monitors_fire_and_remove
        // SAFETY: `+[NSEvent removeMonitor:]` on the main thread with the exact
        // opaque token `add*Monitor` returned; called at most once (FnOnce).
        unsafe { NSEvent::removeMonitor(&token) };
    })
}

impl HotkeyMonitorBackend for NsEventMonitorBackend {
    fn accessibility_trusted(&self) -> bool {
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_hotkey_monitors_fire_and_remove
        // SAFETY: `AXIsProcessTrusted()` is a thread-safe, argument-free
        // ApplicationServices C function returning `Boolean` (0/1).
        unsafe { AXIsProcessTrusted() != 0 }
    }

    fn install_keydown_monitor(
        &self,
        scope: MonitorScope,
        dispatch: Rc<dyn Fn(KeyDownEvent)>,
    ) -> Option<MonitorHandle> {
        // Enforce the AppKit main-thread contract before touching NSEvent.
        require_main_thread()?;

        let mask = NSEventMask::KeyDown;
        match scope {
            MonitorScope::Global => {
                // The global handler observes out-of-app key-downs; it has no
                // return value (it cannot consume other apps' events).
                let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
                    // UNTESTABLE-ON-MACOS: AppKit calls the global monitor only for key-downs sent to OTHER applications, and only once the user has granted this process Accessibility in System Settings (a user gesture plus an OS permission grant)
                    // SAFETY: AppKit passes a live, non-null `NSEvent` valid
                    // for the duration of the call; we only read it.
                    let decoded = decode_keydown(unsafe { event.as_ref() });
                    dispatch(decoded);
                });
                // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_hotkey_monitors_fire_and_remove
                // SAFETY: `+[NSEvent addGlobalMonitorForEventsMatchingMask:
                // handler:]` is an Apple-documented main-thread class method
                // (proved on-main above). AppKit COPIES the handler block, so
                // passing a borrowed `RcBlock` is sound — the copy outlives our
                // local `handler`. The returned token is retained in the
                // `MonitorHandle` and removed on Drop.
                let token = unsafe {
                    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &handler)
                };
                token.map(into_handle)
            }
            MonitorScope::Local => {
                // The local handler observes in-app key-downs and MUST return
                // the event (forward it) so normal key routing + the
                // widget-runtime KeyDown fallback still see the keystroke. The
                // hotkey action request is idempotent (an atomic taken once
                // per frame), so double-delivery with the widget path is safe.
                let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
                    // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_hotkey_monitors_fire_and_remove
                    // SAFETY: as above — a live, non-null `NSEvent` for the
                    // call's duration.
                    let decoded = decode_keydown(unsafe { event.as_ref() });
                    dispatch(decoded);
                    event.as_ptr()
                });
                // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_hotkey_monitors_fire_and_remove
                // SAFETY: `+[NSEvent addLocalMonitorForEventsMatchingMask:
                // handler:]` — same main-thread + block-copy contract as the
                // global arm above.
                let token = unsafe {
                    NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler)
                };
                token.map(into_handle)
            }
        }
    }
}
