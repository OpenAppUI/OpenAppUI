//! OS-level global-hotkey registration: the [`HotkeyService`] trait, the
//! production service behind it and the DevTools hotkey seams.
//!
//! The only hotkey is [`Hotkey::CmdShiftI`], the DevTools activator:
//! Cmd+Shift+I on macOS, Ctrl+Shift+I on Windows and Linux. When
//! `openapp_devtools::install_devtools` arms it, [`crate::run_app`] installs
//! the host's service through [`install_system_hotkey_service`]:
//!
//! - **macOS** — `NSEvent` monitors: a local monitor for the app's own
//!   keystrokes, and a global monitor (out-of-app keystrokes, which needs
//!   Accessibility permission).
//! - **Windows** — `RegisterHotKey` on the session message window; DevTools
//!   registers on its first poll after startup.
//! - **Linux** — an X11 key grab where the display offers one.
//!
//! The in-app chord also reaches DevTools through the widget runtime's key
//! dispatch ([`fire_devtools_hotkey`]), so it works on every host even when
//! the global registration is refused. A refused registration is reported
//! as a [`HotkeyError`] and never fails the DevTools install.
//!
//! `MockHotkeyService` (test support) records registrations so tests can
//! assert on what the install path requested.

#![allow(missing_docs)] // gated module; rustdoc on pub items below.

/// A canonical hotkey identity the platform layer recognises.
///
/// `#[non_exhaustive]` so a later chord is not an API break on consumers'
/// exhaustive `match`es.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Hotkey {
    /// The DevTools hotkey: Cmd+Shift+I on macOS, Ctrl+Shift+I on Windows
    /// and Linux.
    CmdShiftI,
}

/// Errors returned by [`HotkeyService::register_global_hotkey`].
///
/// `#[non_exhaustive]` so a host can surface a new failure shape
/// without an API break on consumers' exhaustive `match`es.
///
/// # Fault tolerance
///
/// DevTools' install path surfaces a registration failure via
/// `crate::DevToolsWindowId::hotkey_registration_status` (re-exported
/// from `openapp-devtools`) WITHOUT failing the overall `install_devtools`
/// call. The subscriber remains installed; only the keyboard shortcut is
/// unavailable. Programmatic `open_devtools_window` calls still work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HotkeyError {
    /// Another application owns this global shortcut.
    AlreadyRegistered,
    /// The display/backend offers no global shortcut registration.
    BackendUnavailable,
    /// macOS-specific: the user has not granted Accessibility permission
    /// (System Settings → Privacy & Security → Accessibility) to the
    /// host process, so the `NSEvent` global keyboard monitor cannot
    /// install.
    AccessibilityDenied,
}

impl std::fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AlreadyRegistered => "another application owns this global shortcut",
            Self::BackendUnavailable => {
                "the display backend offers no global shortcut registration"
            }
            Self::AccessibilityDenied => {
                "Accessibility permission is not granted, so the global shortcut cannot install"
            }
        })
    }
}

impl std::error::Error for HotkeyError {}

/// OS-level global-hotkey registration service.
///
/// Consumed by the DevTools install path: it registers the DevTools hotkey
/// with the platform so a real keystroke fires the `signal_hotkey()` flag.
/// The production impl is installed by [`install_system_hotkey_service`]
/// (see the module docs for each host's mechanism).
pub trait HotkeyService {
    /// Register `hotkey` as a global activator. The platform's event
    /// loop fires the configured handler (in production: the DevTools
    /// `signal_hotkey()` call) when the user presses the bound keys.
    ///
    /// # Errors
    ///
    /// Returns [`HotkeyError`] when the platform refuses the
    /// registration (e.g., macOS Accessibility permission denied,
    /// Windows `RegisterHotKey` "already in use", etc.). The DevTools
    /// install path is required to surface the error via
    /// `openapp_devtools::DevToolsWindowId::hotkey_registration_status`
    /// without failing
    /// `install_devtools` itself — the subscriber remains installed;
    /// only the keyboard shortcut is unavailable.
    fn register_global_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError>;
}

// ─────────────────────────────────────────────────────────────────────
// MockHotkeyService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-support mock for [`HotkeyService`]. Records every
/// [`HotkeyService::register_global_hotkey`] call in interior-mutable
/// storage so tests can assert on the recorded set.
///
/// Test support only (`__test-support`); not part of the public surface.
///
/// [`MockHotkeyService::install`] constructs the mock AND places it in the
/// process-global slot; the `install_devtools` path reads the slot via
/// [`current_hotkey_service`] and forwards the registration request.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockHotkeyService {
    /// Records every `register_global_hotkey` call. Wrapped in
    /// `RefCell` for interior mutability; the mock is `!Sync` (mirrors
    /// the rest of the platform layer's main-thread-only test fixtures).
    registrations: std::cell::RefCell<Vec<Hotkey>>,
    /// Configured registration result. `Ok(())` (the default) or `Err(_)`
    /// for a test that pins fault tolerance on a refused registration.
    /// Stored as a value (not a closure) so the mock stays `!Sync`
    /// compatible.
    configured_result: std::cell::Cell<Result<(), HotkeyError>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockHotkeyService {
    /// Construct a fresh mock with no recorded registrations. Does
    /// NOT install it in the process-global slot; use [`Self::install`]
    /// for the canonical test pattern.
    pub fn new() -> Self {
        Self {
            registrations: std::cell::RefCell::new(Vec::new()),
            configured_result: std::cell::Cell::new(Ok(())),
        }
    }

    /// Construct a mock + install it in the process-global slot.
    /// Returns the [`MockHandle`] the test holds to read back recorded
    /// registrations + clear the slot on drop.
    ///
    /// Idempotent across tests in a single process when paired with
    /// `MockHandle`'s `Drop` impl (which clears the slot). Tests using
    /// this in `singleton-worker` patterns should keep the
    /// `MockHandle` in scope for the duration of the relevant
    /// `install_devtools` call.
    pub fn install() -> MockHandle {
        let mock = std::rc::Rc::new(Self::new());
        INSTALLED_HOTKEY_SERVICE.with(|cell| {
            *cell.borrow_mut() = Some(mock.clone() as std::rc::Rc<dyn HotkeyService>);
        });
        MockHandle { inner: mock }
    }

    /// Construct a mock pre-configured to fail registration with
    /// `err` + install it in the process-global slot.
    ///
    /// Lets a test pin that DevTools' `install_devtools` survives a
    /// `HotkeyError::AccessibilityDenied` registration failure (subscriber
    /// still installed; hotkey shortcut unavailable). Mirrors
    /// [`Self::install`] but the returned mock's `register_global_hotkey`
    /// short-circuits to `Err(err.clone())` on every call.
    pub fn install_with_error(err: HotkeyError) -> MockHandle {
        let mock = std::rc::Rc::new(Self {
            registrations: std::cell::RefCell::new(Vec::new()),
            configured_result: std::cell::Cell::new(Err(err)),
        });
        INSTALLED_HOTKEY_SERVICE.with(|cell| {
            *cell.borrow_mut() = Some(mock.clone() as std::rc::Rc<dyn HotkeyService>);
        });
        MockHandle { inner: mock }
    }

    /// Snapshot the recorded registrations. Returns a fresh `Vec` clone
    /// so the test body can drive subsequent registrations without
    /// holding a borrow on the inner `RefCell`.
    pub fn registrations(&self) -> Vec<Hotkey> {
        self.registrations.borrow().clone()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockHotkeyService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl HotkeyService for MockHotkeyService {
    fn register_global_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
        // Record the call BEFORE checking the configured result so the
        // P4.26h chaos test can assert the call was attempted even when
        // the result is `Err(_)`. This mirrors how a real platform impl
        // would surface failures — the OS-level registration attempt
        // observably happened; the OS just declined.
        self.registrations.borrow_mut().push(hotkey);
        self.configured_result.get()
    }
}

/// Handle returned by [`MockHotkeyService::install`].
///
/// Carries a clone of the inner mock so the test can read recorded
/// registrations via [`Self::registrations`] without coordinating
/// against the process-global slot directly. Clears the slot on drop
/// so subsequent tests on the same thread start fresh.
#[cfg(any(test, feature = "__test-support"))]
#[must_use = "Dropping this installation handle clears its hotkey service; retain it for the installation lifetime"]
pub struct MockHandle {
    inner: std::rc::Rc<MockHotkeyService>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockHandle {
    /// Snapshot the recorded registrations the production install path
    /// requested through the process-global slot since this handle was
    /// installed.
    pub fn registrations(&self) -> Vec<Hotkey> {
        self.inner.registrations()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Drop for MockHandle {
    fn drop(&mut self) {
        INSTALLED_HOTKEY_SERVICE.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}

type DevToolsHotkeyCallback = fn(Option<crate::WindowId>);

thread_local! {
    /// Per-thread service slot. The production `install_devtools` path
    /// reads this via [`current_hotkey_service`] and calls
    /// `register_global_hotkey` on the returned impl.
    /// [`install_system_hotkey_service`] puts the host's service here; tests
    /// install the [`MockHotkeyService`].
    ///
    /// The thread-local + `current_hotkey_service` fn are NOT gated on
    /// `__test-support` because the `install_devtools` path reads the slot
    /// unconditionally. When no service is installed (the production
    /// default), it returns `None` and the install path proceeds with
    /// no hotkey wiring. The [`MockHotkeyService`] + install entry
    /// points stay gated; only the read side is public.
    static INSTALLED_HOTKEY_SERVICE: std::cell::RefCell<Option<std::rc::Rc<dyn HotkeyService>>> =
        const { std::cell::RefCell::new(None) };

    /// Per-thread DevTools hotkey-fired callback slot. The
    /// `openapp-devtools::install_devtools` path (when wired through this
    /// crate's [`current_hotkey_service`] flow) installs the
    /// `openapp_devtools::signal_hotkey` fn-pointer here via
    /// [`set_devtools_hotkey_callback`]. The widget runtime's
    /// per-event dispatcher (`openapp_widget::Runtime::dispatch_event`)
    /// calls [`fire_devtools_hotkey`] on any Cmd+Shift+I keystroke; the
    /// stored fn-pointer (if any) runs, setting the DevTools hotkey
    /// flag.
    ///
    /// Why a separate slot: the `HotkeyService` trait only declares
    /// `register_global_hotkey` (registration), with no fire-side hook.
    /// Test mocks (`MockHotkeyService`) record registrations but cannot
    /// "fire" the hotkey in response to synthetic keystrokes. The
    /// callback registry bridges the runtime's key-event stream with the
    /// devtools `signal_hotkey()` entry point without forcing a
    /// production dep from `openapp-widget` onto `openapp-devtools` —
    /// the platform owns the seam.
    ///
    /// A subject-carrying fn-pointer keeps the slot `Copy` and avoids any
    /// `Rc` allocation; `openapp_devtools::signal_hotkey` is a bare
    /// fn-pointer.
    static DEVTOOLS_HOTKEY_CALLBACK: std::cell::Cell<Option<DevToolsHotkeyCallback>> =
        const { std::cell::Cell::new(None) };

    /// Per-thread DevTools per-frame poll callback slot. The
    /// `openapp-devtools::install_devtools` path installs a fn-pointer
    /// here whose body runs:
    /// polls the request carrying its captured subject and opens that window.
    /// The widget runtime's `WidgetApp::about_to_wait` calls
    /// [`poll_devtools_hotkey`] once per frame; the stored fn-pointer
    /// runs (if set) and any pending hotkey request opens the DevTools
    /// window.
    ///
    /// Same separation rationale as [`DEVTOOLS_HOTKEY_CALLBACK`]: the
    /// `HotkeyService` trait has no poll-side hook, and
    /// `openapp-widget` does not (and cannot) depend on
    /// `openapp-devtools` as a production dep — so the platform owns the
    /// per-frame poll seam. When no DevTools is installed the slot is
    /// `None` and `poll_devtools_hotkey` is a cheap no-op.
    static DEVTOOLS_POLL_CALLBACK: std::cell::Cell<Option<fn()>> =
        const { std::cell::Cell::new(None) };
}

/// Install the DevTools hotkey-fired callback on the current
/// thread. Stores `cb` in the per-thread slot; the widget runtime's
/// `dispatch_event` calls [`fire_devtools_hotkey`] on Cmd+Shift+I, which
/// runs `cb` if set.
///
/// Returns the previous callback (if any) so callers can stack and
/// restore — mirrors `install_window_open_dispatcher_for_test_support`'s
/// shape.
///
/// # Public unconditionally
///
/// Public so `openapp-devtools::install_devtools` (the inspected app's
/// install path, gated on `--features devtools`) can route the
/// `signal_hotkey` fn-pointer through this seam without a
/// `__test-support`-feature dance. When `devtools` is OFF in the
/// inspected binary, no caller in the workspace touches this fn — the
/// slot stays `None` and `fire_devtools_hotkey` is a cheap no-op.
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_devtools_hotkey_callback(
    cb: fn(Option<crate::WindowId>),
) -> Option<fn(Option<crate::WindowId>)> {
    DEVTOOLS_HOTKEY_CALLBACK.with(|slot| slot.replace(Some(cb)))
}

/// Clear the DevTools hotkey-fired callback slot on the current
/// thread. Used by tests that need to sandbox the per-thread state.
///
/// Test-sandbox teardown helper (the install path itself never clears).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn clear_devtools_hotkey_callback() {
    DEVTOOLS_HOTKEY_CALLBACK.with(|slot| {
        let _ = slot.replace(None);
    });
}

/// Fire the registered DevTools hotkey-fired callback (if any)
/// on the current thread. Called by `openapp_widget::Runtime::dispatch_event`
/// when it observes a Cmd+Shift+I `UiEvent::KeyDown`.
///
/// Returns `true` if a callback was registered + invoked, `false` if the
/// slot was empty (the production-default state when DevTools is not
/// installed). The boolean lets the runtime trace-record fire-vs-no-fire
/// without exposing the callback identity.
#[cfg_attr(debug_assertions, inline(never))]
pub fn fire_devtools_hotkey(inspected: Option<crate::WindowId>) -> bool {
    DEVTOOLS_HOTKEY_CALLBACK.with(|slot| match slot.get() {
        Some(cb) => {
            cb(inspected);
            true
        }
        None => false,
    })
}

/// Install the DevTools per-frame poll callback on the current
/// thread. The callback's body is the canonical
/// `if take_hotkey_request() { let _ = open_devtools_window(installed_handle()); }`
/// shape; `openapp_widget::WidgetApp::about_to_wait` invokes it once per
/// frame via [`poll_devtools_hotkey`].
///
/// Returns the previous callback (if any).
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_devtools_poll_callback(cb: fn()) -> Option<fn()> {
    DEVTOOLS_POLL_CALLBACK.with(|slot| slot.replace(Some(cb)))
}

/// Clear the DevTools per-frame poll callback slot on the
/// current thread.
///
/// Test-sandbox teardown helper (the install path itself never clears).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn clear_devtools_poll_callback() {
    DEVTOOLS_POLL_CALLBACK.with(|slot| {
        let _ = slot.replace(None);
    });
}

/// Run the registered DevTools per-frame poll callback (if any)
/// on the current thread. Called by `openapp_widget::WidgetApp::about_to_wait`
/// once per frame (before the next-wake decision is computed).
///
/// Returns `true` if a callback was registered + invoked, `false` if the
/// slot was empty. The boolean is a diagnostic affordance; callers
/// typically ignore it.
#[cfg_attr(debug_assertions, inline(never))]
pub fn poll_devtools_hotkey() -> bool {
    DEVTOOLS_POLL_CALLBACK.with(|slot| match slot.get() {
        Some(cb) => {
            cb();
            true
        }
        None => false,
    })
}

/// Read the currently-installed [`HotkeyService`] on the current thread.
///
/// Returns `None` when no service is installed: before
/// [`install_system_hotkey_service`] ran, or in an app that never armed the
/// DevTools hotkey. Tests install `MockHotkeyService` here.
///
/// Public on every feature set because the DevTools install path reads the
/// slot; the mock's install entry point stays test-support-gated.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn current_hotkey_service() -> Option<std::rc::Rc<dyn HotkeyService>> {
    INSTALLED_HOTKEY_SERVICE.with(|cell| cell.borrow().clone())
}

// ═════════════════════════════════════════════════════════════════════════
// macOS — production NSEvent global+local hotkey monitor.
// ═════════════════════════════════════════════════════════════════════════
//
// The production [`HotkeyService`] impl on macOS ([`SystemHotkeyService`]),
// backed by two `NSEvent` monitors:
//
//   - a GLOBAL monitor (`addGlobalMonitorForEventsMatchingMask:handler:`) —
//     observes keystrokes delivered to OTHER apps (the out-of-app path), so
//     Cmd+Shift+I opens DevTools even when the inspected app is in the
//     background. Requires macOS **Accessibility** permission (see below).
//   - a LOCAL monitor (`addLocalMonitorForEventsMatchingMask:handler:`) —
//     observes keystrokes delivered to THIS app (the in-app path). A global
//     monitor alone never sees your own app's events, so the local monitor
//     is required for the focused case.
//
// # The dispatch seam ([`HotkeyMonitorBackend`])
//
// The objc2 `NSEvent` boundary is abstracted behind [`HotkeyMonitorBackend`]
// so the dispatch CORE (chord matching → action fire) is testable headless,
// off the main thread, on every platform. The production backend
// (`crate::macos::hotkey_monitor::NsEventMonitorBackend`) is a thin objc2
// shell; the test backend ([`FakeMonitorBackend`]) records the installed
// monitors + lets a test synthesize a keystroke. The RED-witness-first
// suite in this file's `tests` module drives the fake.
//
// # Main-thread requirement
//
// `NSEvent`'s monitor-install / `removeMonitor:` calls MUST run on the main
// thread (Apple-documented). That contract is enforced inside the
// production `NsEventMonitorBackend` (debug-panics off-main, mirroring
// `crate::macos::dialog::require_main_thread`), NOT in this platform-neutral
// core — so the fake-backed witnesses run on libtest's worker threads
// without tripping it. Production install always happens from
// [`crate::run_app`] on the main thread.
//
// # Accessibility permission
//
// A GLOBAL keyboard monitor only receives out-of-app keystrokes when the
// host process is **Accessibility-trusted** (System Settings → Privacy &
// Security → Accessibility). The app must ask the user to grant it — e.g.
// via `AXIsProcessTrustedWithOptions({kAXTrustedCheckOptionPrompt: true})`
// at startup, or by documenting the manual grant. Until then,
// [`HotkeyService::register_global_hotkey`] returns
// [`HotkeyError::AccessibilityDenied`]: the global path is inert, but the
// LOCAL (in-app) monitor — which needs no grant — still fires, and the
// widget-runtime KeyDown path remains as a further in-app fallback.

/// Install the production system [`HotkeyService`] into the process-global
/// slot (the one [`current_hotkey_service`] reads) and register the
/// hotkeys whose action is armed.
///
/// Called once by [`crate::run_app`] at startup, on the main thread, after
/// the event loop is built. Idempotent + non-clobbering:
///
/// - No-op if a service is already installed (e.g. a test's
///   `MockHotkeyService::install`, or a prior call).
/// - No-op unless a hotkey ACTION is actually armed. The only hotkey is
///   `CmdShiftI` (DevTools), armed via [`set_devtools_hotkey_callback`] from
///   `openapp_devtools::install_devtools`. Gating on "armed" means a plain
///   app that never opts into DevTools never installs a global monitor and
///   so never triggers an Accessibility-permission prompt.
///
/// Windows retains the message-window provider; DevTools registers it on its
/// first poll after native startup. macOS and Linux register here.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_system_hotkey_service() {
    #[cfg(windows)]
    {
        if !devtools_hotkey_armed() || current_hotkey_service().is_some() {
            return;
        }
        let service = std::rc::Rc::new(crate::windows::hotkey::WindowsHotkeyService::new());
        INSTALLED_HOTKEY_SERVICE.with(|slot| *slot.borrow_mut() = Some(service));
        // DevTools registers after run_app installs this retained provider.
    }
    #[cfg(target_os = "linux")]
    {
        if !devtools_hotkey_armed() || current_hotkey_service().is_some() {
            return;
        }
        let service = std::rc::Rc::new(crate::linux::hotkey::LinuxHotkeyService::new());
        if let Err(error) = service.register_global_hotkey(Hotkey::CmdShiftI) {
            log::debug!("Linux global DevTools shortcut unavailable: {error:?}");
        }
        INSTALLED_HOTKEY_SERVICE.with(|slot| *slot.borrow_mut() = Some(service));
    }
    #[cfg(target_os = "macos")]
    {
        // Only arm the OS-level monitor when a hotkey action is actually
        // wired — otherwise we would request Accessibility permission for
        // an app that has no global hotkeys.
        if !devtools_hotkey_armed() {
            return;
        }
        // Respect an already-installed service (a test mock, or a prior
        // call): first-install-wins.
        if current_hotkey_service().is_some() {
            return;
        }
        let svc = std::rc::Rc::new(monitor::SystemHotkeyService::new());
        INSTALLED_HOTKEY_SERVICE.with(|cell| {
            *cell.borrow_mut() = Some(svc.clone() as std::rc::Rc<dyn HotkeyService>);
        });
        // Best-effort: an `Err(AccessibilityDenied)` still installs the
        // local monitor (the in-app path); the out-of-app path lights up
        // once the user grants Accessibility permission. A failure never
        // aborts startup.
        if let Err(e) = svc.register_global_hotkey(Hotkey::CmdShiftI) {
            log::warn!(
                "openapp-platform: global DevTools hotkey unavailable ({e:?}); \
                 grant Accessibility permission to enable the out-of-app \
                 Cmd+Shift+I shortcut. The in-app shortcut still works."
            );
        }
    }
}

/// Peek (WITHOUT firing) whether a DevTools hotkey action is armed on this
/// thread — i.e. whether `openapp_devtools::install_devtools` ran and called
/// [`set_devtools_hotkey_callback`]. Used by [`install_system_hotkey_service`]
/// to gate the Accessibility-requiring global monitor.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[cfg_attr(debug_assertions, inline(never))]
fn devtools_hotkey_armed() -> bool {
    DEVTOOLS_HOTKEY_CALLBACK.with(|slot| slot.get().is_some())
}

/// Dispatch the canonical action bound to `hotkey` for `inspected`, the window
/// that had keyboard focus when the chord was pressed. For
/// `CmdShiftI` this is the DevTools fire seam ([`fire_devtools_hotkey`]) —
/// the SAME action the widget-runtime KeyDown path drives, so an out-of-app
/// global-monitor hit and an in-app keystroke converge on one idempotent
/// request (`HOTKEY_REQUEST` is an atomic the per-frame poll takes once).
///
/// Kept as a free fn (not a method) so the monitor dispatch closure can name
/// it without capturing the service.
#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
pub(crate) fn dispatch_hotkey_action(hotkey: Hotkey, inspected: Option<crate::WindowId>) {
    match hotkey {
        Hotkey::CmdShiftI => {
            // Ignore the bool: `false` merely means DevTools isn't armed on
            // this thread (a no-op fire), which is a valid state.
            let _ = fire_devtools_hotkey(inspected);
        }
    }
}

/// macOS hardware-independent virtual key code for the `I` key
/// (`kVK_ANSI_I`, Carbon `Events.h`).
#[cfg(any(target_os = "macos", test))]
const KEY_CODE_I: u16 = 0x22;

impl Hotkey {
    /// Does the decoded keydown `e` match this hotkey's chord?
    ///
    /// Strict: the required modifiers must be present AND the other
    /// (Ctrl/Option) absent, so `Cmd+Shift+Ctrl+I` does NOT trigger the
    /// `Cmd+Shift+I` hotkey. CapsLock / Fn / numeric-pad flags are outside
    /// the decoded set and thus ignored.
    #[cfg(any(target_os = "macos", test))]
    fn matches_keydown(self, e: &monitor::KeyDownEvent) -> bool {
        match self {
            Hotkey::CmdShiftI => {
                e.key_code == KEY_CODE_I && e.command && e.shift && !e.control && !e.option
            }
        }
    }
}

// The dispatch core + injectable NSEvent boundary. Compiled on macOS (the
// production install) and on any test build (the fake-backed witnesses) —
// NOT on a non-macOS production build, where there is no backend and the
// whole surface would be dead.
#[cfg(any(target_os = "macos", test))]
pub(crate) mod monitor {
    use super::{dispatch_hotkey_action, Hotkey, HotkeyError, HotkeyService};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A keydown decoded down to the identity a hotkey chord matches on: the
    /// raw `NSEvent` `keyCode` plus the four device-independent modifier
    /// flags. Plain-typed (no objc2) so it crosses the [`HotkeyMonitorBackend`]
    /// seam and is constructible in headless tests.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct KeyDownEvent {
        /// `NSEvent.keyCode` — the hardware-independent virtual key code.
        pub key_code: u16,
        /// `NSEventModifierFlagCommand` is set.
        pub command: bool,
        /// `NSEventModifierFlagShift` is set.
        pub shift: bool,
        /// `NSEventModifierFlagControl` is set.
        pub control: bool,
        /// `NSEventModifierFlagOption` is set.
        pub option: bool,
    }

    /// Which `NSEvent` monitor a keydown arrived through.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum MonitorScope {
        /// `addGlobalMonitorForEventsMatchingMask:handler:` — out-of-app
        /// keystrokes (needs Accessibility permission to fire).
        Global,
        /// `addLocalMonitorForEventsMatchingMask:handler:` — in-app
        /// keystrokes (this process has focus).
        Local,
    }

    /// RAII lifetime handle for one installed OS monitor. Dropping runs the
    /// teardown thunk — on macOS `NSEvent removeMonitor:`; a no-op for the
    /// test fake. The owning [`SystemHotkeyService`] holds these for its
    /// lifetime, so the monitors live as long as the service (in production:
    /// the process, since the service sits in the thread-local slot).
    #[must_use = "Dropping this owner removes its live work or registration; retain it for that lifetime"]
    pub(crate) struct MonitorHandle {
        teardown: Option<Box<dyn FnOnce()>>,
    }

    impl MonitorHandle {
        /// A handle whose `Drop` runs `teardown` (production: `removeMonitor:`).
        ///
        /// Constructed only by the macOS monitor; the module is also compiled on
        /// non-macOS TEST builds (fake-backed witnesses) where nothing calls it.
        #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
        pub(crate) fn new(teardown: impl FnOnce() + 'static) -> Self {
            Self {
                teardown: Some(Box::new(teardown)),
            }
        }

        /// A handle with no teardown (the test fake needs no OS removal).
        #[cfg(test)]
        pub(crate) fn noop() -> Self {
            Self { teardown: None }
        }
    }

    impl Drop for MonitorHandle {
        fn drop(&mut self) {
            if let Some(teardown) = self.teardown.take() {
                teardown();
            }
        }
    }

    /// The injectable `NSEvent`-monitor boundary. The production impl
    /// (`crate::macos::hotkey_monitor::NsEventMonitorBackend`) bridges to
    /// objc2; the test impl ([`FakeMonitorBackend`]) records + replays.
    pub(crate) trait HotkeyMonitorBackend {
        /// Whether the host process is Accessibility-trusted — the gate a
        /// GLOBAL keyboard monitor needs to observe out-of-app keystrokes.
        fn accessibility_trusted(&self) -> bool;

        /// Install a keydown monitor of `scope`. `dispatch` is invoked for
        /// every observed keydown (the core decides whether it matches a
        /// registered hotkey). Returns a [`MonitorHandle`] that keeps the
        /// monitor alive; `None` if the OS declined the install.
        fn install_keydown_monitor(
            &self,
            scope: MonitorScope,
            dispatch: Rc<dyn Fn(KeyDownEvent)>,
        ) -> Option<MonitorHandle>;
    }

    /// Production [`HotkeyService`]: registered hotkeys fire their action via
    /// real `NSEvent` global + local monitors (on macOS) or an injected
    /// backend (tests). The dispatch logic here is platform-neutral; only
    /// the [`HotkeyMonitorBackend`] touches the OS.
    pub(crate) struct SystemHotkeyService {
        backend: Rc<dyn HotkeyMonitorBackend>,
        /// The hotkeys registered so far, shared (via `Rc`) with the monitor
        /// dispatch closures so a later registration is seen by the already-
        /// installed monitors without reinstalling them.
        registered: Rc<RefCell<Vec<Hotkey>>>,
        /// Live monitor handles (one global + one local); dropped with the
        /// service.
        handles: RefCell<Vec<MonitorHandle>>,
        /// Whether the two monitors have been installed yet (lazily, on the
        /// first `register_global_hotkey`).
        installed: Cell<bool>,
    }

    impl SystemHotkeyService {
        /// Construct the production service backed by the real macOS
        /// `NSEvent` monitor backend. Must be called on the main thread (the
        /// backend enforces it on first install).
        #[cfg(target_os = "macos")]
        pub(crate) fn new() -> Self {
            Self::with_backend(Rc::new(
                crate::macos::hotkey_monitor::NsEventMonitorBackend::new(),
            ))
        }

        /// Construct the service over an arbitrary [`HotkeyMonitorBackend`].
        /// The production path passes the objc2 backend; tests pass
        /// [`FakeMonitorBackend`].
        pub(crate) fn with_backend(backend: Rc<dyn HotkeyMonitorBackend>) -> Self {
            Self {
                backend,
                registered: Rc::new(RefCell::new(Vec::new())),
                handles: RefCell::new(Vec::new()),
                installed: Cell::new(false),
            }
        }

        /// Install the global + local keydown monitors once. Their shared
        /// dispatch closure matches each keydown against the current
        /// `registered` set and fires every hit's action.
        fn ensure_monitors_installed(&self) {
            if self.installed.get() {
                return;
            }
            let registered = self.registered.clone();
            let dispatch: Rc<dyn Fn(KeyDownEvent)> = Rc::new(move |event| {
                // Collect hits, THEN release the borrow before dispatching —
                // an action must never observe `registered` mid-borrow.
                let hits: Vec<Hotkey> = registered
                    .borrow()
                    .iter()
                    .copied()
                    .filter(|hotkey| hotkey.matches_keydown(&event))
                    .collect();
                for hotkey in hits {
                    dispatch_hotkey_action(hotkey, crate::focused_window());
                }
            });
            if let Some(handle) = self
                .backend
                .install_keydown_monitor(MonitorScope::Global, dispatch.clone())
            {
                self.handles.borrow_mut().push(handle);
            }
            if let Some(handle) = self
                .backend
                .install_keydown_monitor(MonitorScope::Local, dispatch)
            {
                self.handles.borrow_mut().push(handle);
            }
            self.installed.set(true);
        }
    }

    impl HotkeyService for SystemHotkeyService {
        fn register_global_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
            if !self.registered.borrow().contains(&hotkey) {
                self.registered.borrow_mut().push(hotkey);
            }
            self.ensure_monitors_installed();
            // The monitors are installed either way; the return value
            // reports whether the OUT-OF-APP (global) path can actually
            // fire. Without Accessibility trust the local (in-app) path
            // still works — see the module-level "Accessibility permission"
            // note + the P4.26h fault-tolerance contract on [`HotkeyError`].
            if self.backend.accessibility_trusted() {
                Ok(())
            } else {
                Err(HotkeyError::AccessibilityDenied)
            }
        }
    }

    // ── Test-support fake backend ────────────────────────────────────────

    /// Test [`HotkeyMonitorBackend`]: records the installed monitors and lets
    /// a test synthesize a keystroke into either scope's dispatch closure —
    /// standing in for the real `NSEvent` global/local monitors so the
    /// production dispatch core is exercised headless.
    /// One installed monitor's dispatch closure (a scope's slot in the fake).
    #[cfg(test)]
    type InstalledMonitor = RefCell<Option<Rc<dyn Fn(KeyDownEvent)>>>;

    #[cfg(test)]
    pub(crate) struct FakeMonitorBackend {
        trusted: Cell<bool>,
        global: InstalledMonitor,
        local: InstalledMonitor,
        installed_scopes: RefCell<Vec<MonitorScope>>,
    }

    #[cfg(test)]
    impl FakeMonitorBackend {
        /// A fake that reports Accessibility-trusted (the happy path).
        pub(crate) fn new() -> Self {
            Self::with_trust(true)
        }

        /// A fake with an explicit trust verdict (pass `false` to exercise
        /// the `AccessibilityDenied` arm).
        pub(crate) fn with_trust(trusted: bool) -> Self {
            Self {
                trusted: Cell::new(trusted),
                global: RefCell::new(None),
                local: RefCell::new(None),
                installed_scopes: RefCell::new(Vec::new()),
            }
        }

        /// The scopes installed so far, in install order — the witness
        /// asserts `[Global, Local]`.
        pub(crate) fn installed_scopes(&self) -> Vec<MonitorScope> {
            self.installed_scopes.borrow().clone()
        }

        /// Deliver a synthetic keydown to the GLOBAL monitor (out-of-app).
        pub(crate) fn deliver_global(&self, event: KeyDownEvent) {
            let cb = self.global.borrow().clone();
            if let Some(dispatch) = cb {
                dispatch(event);
            }
        }

        /// Deliver a synthetic keydown to the LOCAL monitor (in-app).
        pub(crate) fn deliver_local(&self, event: KeyDownEvent) {
            let cb = self.local.borrow().clone();
            if let Some(dispatch) = cb {
                dispatch(event);
            }
        }
    }

    #[cfg(test)]
    impl HotkeyMonitorBackend for FakeMonitorBackend {
        fn accessibility_trusted(&self) -> bool {
            self.trusted.get()
        }

        fn install_keydown_monitor(
            &self,
            scope: MonitorScope,
            dispatch: Rc<dyn Fn(KeyDownEvent)>,
        ) -> Option<MonitorHandle> {
            match scope {
                MonitorScope::Global => *self.global.borrow_mut() = Some(dispatch),
                MonitorScope::Local => *self.local.borrow_mut() = Some(dispatch),
            }
            self.installed_scopes.borrow_mut().push(scope);
            Some(MonitorHandle::noop())
        }
    }
}

// Surface the production service + its seam types at the module level so the
// `tests` module (`use super::*`) can name them. Production code names them
// through the `monitor::` path directly, so this re-export is test-only.
#[cfg(test)]
pub(crate) use monitor::{FakeMonitorBackend, KeyDownEvent, MonitorScope, SystemHotkeyService};

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform::hotkey_service::hotkey_callback",
        Affinity::OwnerThread,
        &["openapp_platform::hotkey_service::DEVTOOLS_HOTKEY_CALLBACK"],
        clear_devtools_hotkey_callback,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::hotkey_service::poll_callback",
        Affinity::OwnerThread,
        &["openapp_platform::hotkey_service::DEVTOOLS_POLL_CALLBACK"],
        clear_devtools_poll_callback,
    ))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_installer_is_armed_and_first_install_wins_without_registering_at_startup() {
        openapp_test_worker::on_main(|| {
            struct Restore {
                service: Option<std::rc::Rc<dyn HotkeyService>>,
                callback: Option<fn(Option<crate::WindowId>)>,
            }
            impl Drop for Restore {
                fn drop(&mut self) {
                    let installed = INSTALLED_HOTKEY_SERVICE.with(|slot| slot.borrow_mut().take());
                    drop(installed);
                    INSTALLED_HOTKEY_SERVICE.with(|slot| *slot.borrow_mut() = self.service.take());
                    DEVTOOLS_HOTKEY_CALLBACK.with(|slot| slot.set(self.callback));
                }
            }
            let _restore = Restore {
                service: INSTALLED_HOTKEY_SERVICE.with(|slot| slot.borrow_mut().take()),
                callback: DEVTOOLS_HOTKEY_CALLBACK.with(|slot| slot.replace(None)),
            };
            install_system_hotkey_service();
            assert!(current_hotkey_service().is_none());
            let _ = set_devtools_hotkey_callback(|_| {});
            install_system_hotkey_service();
            let first = current_hotkey_service().expect("armed Windows provider installs");
            install_system_hotkey_service();
            assert!(std::rc::Rc::ptr_eq(
                &first,
                &current_hotkey_service().unwrap()
            ));
            // Neither this test nor the installer requests registration: that is
            // the existing DevTools consumer's first-frame job, not a native test.
            let mock = MockHotkeyService::install();
            let installed_mock = current_hotkey_service().unwrap();
            install_system_hotkey_service();
            assert!(std::rc::Rc::ptr_eq(
                &installed_mock,
                &current_hotkey_service().unwrap()
            ));
            assert!(mock.registrations().is_empty());
        });
    }

    #[test]
    fn mock_records_registrations_in_order() {
        let mock = MockHotkeyService::new();
        assert!(
            mock.registrations().is_empty(),
            "fresh mock has zero registrations"
        );
        assert_eq!(mock.register_global_hotkey(Hotkey::CmdShiftI), Ok(()));
        assert_eq!(mock.registrations(), vec![Hotkey::CmdShiftI]);
        assert_eq!(mock.register_global_hotkey(Hotkey::CmdShiftI), Ok(()));
        assert_eq!(
            mock.registrations(),
            vec![Hotkey::CmdShiftI, Hotkey::CmdShiftI]
        );
    }

    #[test]
    fn install_returns_handle_visible_via_current_hotkey_service() {
        let handle = MockHotkeyService::install();
        let svc = current_hotkey_service().expect("installed service must be visible");
        assert_eq!(svc.register_global_hotkey(Hotkey::CmdShiftI), Ok(()));
        assert_eq!(handle.registrations(), vec![Hotkey::CmdShiftI]);
        drop(handle);
        assert!(
            current_hotkey_service().is_none(),
            "handle Drop clears the slot"
        );
    }

    // P4.26h Sub-deliverable E — pin that `install_with_error` returns
    // the configured error on every `register_global_hotkey` call AND
    // still records the attempted registration. The DevTools chaos test
    // `p4_26h_fault_os_hotkey_failure.rs` consumes this surface.
    #[test]
    fn install_with_error_returns_configured_err_and_records_attempt() {
        let handle = MockHotkeyService::install_with_error(HotkeyError::AccessibilityDenied);
        let svc = current_hotkey_service().expect("installed mock visible");
        let r1 = svc.register_global_hotkey(Hotkey::CmdShiftI);
        assert_eq!(r1, Err(HotkeyError::AccessibilityDenied));
        let r2 = svc.register_global_hotkey(Hotkey::CmdShiftI);
        assert_eq!(
            r2,
            Err(HotkeyError::AccessibilityDenied),
            "every call returns the configured Err — not just the first"
        );
        assert_eq!(
            handle.registrations(),
            vec![Hotkey::CmdShiftI, Hotkey::CmdShiftI],
            "the registration ATTEMPT is recorded even though the OS \
             refused; mirrors how a real platform impl would surface \
             a failed registration"
        );
    }

    // ── Rank 12b: DevTools fire/poll callback-slot coverage ──────────────
    //
    // The slots store a bare `fn()` (Copy, no env capture), so the
    // observed-fire counters must themselves be thread-local: a free `fn`
    // closes over a module-level `thread_local!` Cell and bumps it. Each
    // `#[test]` runs on its own thread, so every slot + counter starts at
    // the production-default (`None` / 0) without cross-test bleed.

    thread_local! {
        /// Counts invocations of [`bump_fire`] on the current test thread.
        static FIRE_COUNT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Counts invocations of [`bump_poll`] on the current test thread.
        static POLL_COUNT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn bump_fire(_inspected: Option<crate::WindowId>) {
        FIRE_COUNT.with(|c| c.set(c.get() + 1));
    }

    fn fire_count() -> u32 {
        FIRE_COUNT.with(std::cell::Cell::get)
    }

    fn bump_poll() {
        POLL_COUNT.with(|c| c.set(c.get() + 1));
    }

    fn poll_count() -> u32 {
        POLL_COUNT.with(std::cell::Cell::get)
    }

    /// Rank 12b — pins the empty-slot contract (hotkey_service.rs:344–374):
    /// with no `set_devtools_hotkey_callback` install, `fire_devtools_hotkey`
    /// is a no-op returning `false` and never runs any callback body. This
    /// is the production-default state (DevTools not installed).
    #[test]
    fn fire_empty_slot_is_noop_returns_false() {
        // Sandbox: ensure no prior install lingers on this thread.
        clear_devtools_hotkey_callback();
        assert!(
            !fire_devtools_hotkey(crate::focused_window()),
            "empty fire slot returns false (no callback installed)"
        );
        assert_eq!(fire_count(), 0, "no callback body ran");
    }

    /// Rank 12b — pins the fire-callback install/fire/replace/clear lifecycle
    /// (hotkey_service.rs:344–374): first install returns `None` (no prev);
    /// `fire_devtools_hotkey` returns `true` and increments the observed
    /// counter each call; a second `set` returns `Some(prev)`; after `clear`,
    /// `fire` is again a no-op returning `false`.
    #[test]
    fn fire_callback_install_fire_replace_clear_lifecycle() {
        clear_devtools_hotkey_callback();

        // First install: no previous callback. (fn-pointer equality is
        // "unpredictable" per the rustc lint, so assert the slot semantics
        // behaviorally via is_none/is_some rather than comparing fn pointers.)
        assert!(
            set_devtools_hotkey_callback(bump_fire).is_none(),
            "first install reports no previous callback"
        );

        // Fire increments the observed counter and reports it ran.
        assert!(
            fire_devtools_hotkey(crate::focused_window()),
            "installed callback fires"
        );
        assert_eq!(fire_count(), 1);
        assert!(fire_devtools_hotkey(crate::focused_window()), "fires again");
        assert_eq!(fire_count(), 2, "each fire runs the callback body once");

        // Second install returns the previously-installed callback.
        let prev = set_devtools_hotkey_callback(bump_fire);
        assert!(prev.is_some(), "second set returns Some(prev)");

        // Clear, then fire is a no-op again.
        clear_devtools_hotkey_callback();
        assert!(
            !fire_devtools_hotkey(crate::focused_window()),
            "cleared slot returns false"
        );
        assert_eq!(
            fire_count(),
            2,
            "no further callback bodies ran after clear"
        );
    }

    /// Rank 12b — pins the poll-callback slot (hotkey_service.rs:376–412),
    /// the per-frame counterpart to the fire slot: empty slot no-ops
    /// returning `false`; install returns `None`; `poll_devtools_hotkey`
    /// returns `true` + runs the body; a second `set` returns `Some(prev)`;
    /// `clear` then `poll` is again a no-op.
    #[test]
    fn poll_callback_install_poll_replace_clear_lifecycle() {
        clear_devtools_poll_callback();

        // Empty slot: no-op false.
        assert!(!poll_devtools_hotkey(), "empty poll slot returns false");
        assert_eq!(poll_count(), 0);

        // First install: no previous callback (is_none, not fn-pointer ==).
        assert!(
            set_devtools_poll_callback(bump_poll).is_none(),
            "first install reports no previous callback"
        );

        // Poll increments the observed counter and reports it ran.
        assert!(poll_devtools_hotkey(), "installed poll callback runs");
        assert_eq!(poll_count(), 1);

        // Second install returns the previously-installed callback.
        let prev = set_devtools_poll_callback(bump_poll);
        assert!(prev.is_some(), "second set returns Some(prev)");

        // Clear, then poll is a no-op again.
        clear_devtools_poll_callback();
        assert!(!poll_devtools_hotkey(), "cleared poll slot returns false");
        assert_eq!(poll_count(), 1, "no further poll bodies ran after clear");
    }

    // ── P4.27a-macos: production NSEvent-monitor dispatch witnesses ──────
    //
    // These pin the deliverable that flips the "v0.2 / Phase 4 deferred"
    // audit finding GREEN: a hotkey registered on the PRODUCTION
    // [`SystemHotkeyService`] (NOT the mock) must actually DISPATCH its
    // action when the OS delivers a matching keystroke. The real
    // `NSEvent addGlobalMonitorForEventsMatchingMask:handler:` /
    // `addLocalMonitorForEventsMatchingMask:handler:` boundary is mocked by
    // [`FakeMonitorBackend`] so the dispatch core is exercised headless,
    // off the main thread, on every platform — the production
    // `NsEventMonitorBackend` (macOS, `crate::macos::hotkey_monitor`) is the
    // thin objc2 shell over this same seam.
    //
    // RED while only `MockHotkeyService` exists: `SystemHotkeyService`,
    // `FakeMonitorBackend`, and `KeyDownEvent` do not exist yet, so the
    // module fails to compile; the mock (which only RECORDS registrations
    // and can never "fire") can never satisfy the dispatch assertion.

    /// kVK_ANSI_I — the macOS hardware-independent virtual key code for
    /// the `I` key (Carbon `Events.h`). Spelled as a literal HERE, in the
    /// witness, independently of the production matcher's own constant, so
    /// a wrong production key code is caught rather than tautologically
    /// agreed with.
    const WITNESS_KEY_CODE_I: u16 = 0x22;
    /// kVK_ANSI_A — a DIFFERENT key, for the non-matching-keystroke arm.
    const WITNESS_KEY_CODE_A: u16 = 0x00;

    fn cmd_shift(key_code: u16) -> KeyDownEvent {
        KeyDownEvent {
            key_code,
            command: true,
            shift: true,
            control: false,
            option: false,
        }
    }

    /// The core witness: a hotkey registered on the PRODUCTION service
    /// dispatches its action when the (mocked) GLOBAL monitor delivers a
    /// matching Cmd+Shift+I keydown — the out-of-app path. Observed via the
    /// DevTools fire callback (the `CmdShiftI` action).
    #[test]
    fn production_service_dispatches_action_on_matching_global_keydown() {
        clear_devtools_hotkey_callback();
        assert!(
            set_devtools_hotkey_callback(bump_fire).is_none(),
            "sandbox: fresh devtools fire slot"
        );

        let backend = std::rc::Rc::new(FakeMonitorBackend::new());
        let svc = SystemHotkeyService::with_backend(backend.clone());

        assert_eq!(
            svc.register_global_hotkey(Hotkey::CmdShiftI),
            Ok(()),
            "trusted backend → registration succeeds"
        );
        assert_eq!(
            backend.installed_scopes(),
            vec![MonitorScope::Global, MonitorScope::Local],
            "registration installs BOTH a global (out-of-app) and a local \
             (in-app) keydown monitor"
        );

        // No keystroke yet → the action has not fired.
        assert_eq!(fire_count(), 0, "no dispatch before any keystroke");

        // The OS delivers a matching Cmd+Shift+I keydown to the GLOBAL
        // monitor (app not focused).
        backend.deliver_global(cmd_shift(WITNESS_KEY_CODE_I));
        assert_eq!(
            fire_count(),
            1,
            "matching global keydown dispatches the CmdShiftI action \
             through the PRODUCTION service"
        );

        clear_devtools_hotkey_callback();
    }

    /// The in-app path: the LOCAL monitor also dispatches (a global monitor
    /// alone does not see events delivered to your own app).
    #[test]
    fn production_service_local_monitor_also_dispatches() {
        clear_devtools_hotkey_callback();
        set_devtools_hotkey_callback(bump_fire);

        let backend = std::rc::Rc::new(FakeMonitorBackend::new());
        let svc = SystemHotkeyService::with_backend(backend.clone());
        assert_eq!(svc.register_global_hotkey(Hotkey::CmdShiftI), Ok(()));

        backend.deliver_local(cmd_shift(WITNESS_KEY_CODE_I));
        assert_eq!(
            fire_count(),
            1,
            "matching local (in-app) keydown dispatches the action too"
        );

        clear_devtools_hotkey_callback();
    }

    /// Non-matching keystrokes are ignored: a different key, or the same
    /// key with the wrong modifier set, does NOT dispatch.
    #[test]
    fn production_service_ignores_non_matching_keydown() {
        clear_devtools_hotkey_callback();
        set_devtools_hotkey_callback(bump_fire);

        let backend = std::rc::Rc::new(FakeMonitorBackend::new());
        let svc = SystemHotkeyService::with_backend(backend.clone());
        assert_eq!(svc.register_global_hotkey(Hotkey::CmdShiftI), Ok(()));

        // Wrong key (A, not I).
        backend.deliver_global(cmd_shift(WITNESS_KEY_CODE_A));
        // Right key, wrong modifiers (Cmd only, no Shift).
        backend.deliver_global(KeyDownEvent {
            key_code: WITNESS_KEY_CODE_I,
            command: true,
            shift: false,
            control: false,
            option: false,
        });
        // Right key + Cmd+Shift but an EXTRA modifier (Ctrl) → strict chord
        // rejects it.
        backend.deliver_global(KeyDownEvent {
            key_code: WITNESS_KEY_CODE_I,
            command: true,
            shift: true,
            control: true,
            option: false,
        });

        assert_eq!(
            fire_count(),
            0,
            "no non-matching keystroke dispatches the action"
        );

        clear_devtools_hotkey_callback();
    }

    /// Accessibility-permission contract: when the process is NOT
    /// Accessibility-trusted, `register_global_hotkey` reports
    /// `AccessibilityDenied` (the global/out-of-app monitor is inert until
    /// the user grants permission) — but the monitors are still installed,
    /// so the in-app LOCAL path keeps working.
    #[test]
    fn production_service_accessibility_denied_still_installs_local_monitor() {
        clear_devtools_hotkey_callback();
        set_devtools_hotkey_callback(bump_fire);

        let backend = std::rc::Rc::new(FakeMonitorBackend::with_trust(false));
        let svc = SystemHotkeyService::with_backend(backend.clone());

        assert_eq!(
            svc.register_global_hotkey(Hotkey::CmdShiftI),
            Err(HotkeyError::AccessibilityDenied),
            "untrusted process → register surfaces AccessibilityDenied"
        );
        assert_eq!(
            backend.installed_scopes(),
            vec![MonitorScope::Global, MonitorScope::Local],
            "monitors still installed despite the denied status"
        );

        // The in-app local path still fires (it needs no Accessibility
        // grant); only the OUT-OF-APP global path is gated by the OS.
        backend.deliver_local(cmd_shift(WITNESS_KEY_CODE_I));
        assert_eq!(
            fire_count(),
            1,
            "local (in-app) dispatch works even without Accessibility trust"
        );

        clear_devtools_hotkey_callback();
    }
}
