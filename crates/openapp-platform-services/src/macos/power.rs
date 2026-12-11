//! macOS `NSWorkspaceWillSleepNotification` / `NSWorkspaceDidWakeNotification`
//! observer — production [`PowerService`] real implementation.
//!
//! # SAFETY
//!
//! This module bridges Rust → AppKit via `objc2 0.5` + `objc2-app-kit
//! 0.2` + `objc2-foundation 0.2`. Every `unsafe { ... }` block carries a
//! per-block `// SAFETY:` comment naming the contract that makes it
//! sound (Apple-documented behavior, lifetime rules, thread safety) per
//! the discipline established in `crates/openapp-platform/src/macos/
//! appearance.rs:5-49`.
//!
//! # Bridges used
//!
//! - `NSWorkspace::sharedWorkspace()` — Apple-documented singleton;
//!   returns a non-null `Retained<NSWorkspace>` whose lifetime is the
//!   process's.
//! - `NSWorkspace::notificationCenter()` — Apple-documented to return
//!   the workspace-specific `NSNotificationCenter` (distinct from
//!   `NSNotificationCenter::defaultCenter()`); sleep / wake / power
//!   notifications are delivered ONLY through the workspace center per
//!   `NSWorkspace.h`.
//! - `NSNotificationCenter::addObserver:selector:name:object:` — the
//!   classic selector-based observer pattern. Does NOT retain the
//!   observer (Apple's documented contract); the `SleepObserver`
//!   instance is kept alive by the `Retained<SleepObserver>` stored in
//!   the `MacosPowerService` struct, and `removeObserver:` is called
//!   from `Drop` to deregister before the Retained drops.
//! - `declare_class!` produces an `NSObject` subclass with two selector
//!   methods (`willSleep:` + `didWake:`); the `Ivars` carry the
//!   `Signal<PowerState>` that the callbacks write into.
//!
//! # Main-thread affinity
//!
//! `NSWorkspace` notifications are documented to fire on the main
//! thread (AppKit's autorelease pool delivers them on the runloop's
//! main thread). The `SleepObserver` is declared `MainThreadOnly` per
//! the `Mutability` setting so the type system enforces the contract
//! at the producer end; the `Signal<PowerState>` it writes is `!Send`
//! and main-thread-pinned per `crates/openapp-signals/src/signal.rs`.
//!
//! # Drop discipline (vs the `appearance.rs` leak pattern)
//!
//! `appearance.rs` leaks its observer because `NSApp` lives for the
//! process and KVO observers must not be removed before the observed
//! object deallocs. `MacosPowerService` is different: the underlying
//! object is the workspace `NSNotificationCenter` which IS
//! process-lifetime, BUT the observer is stored on the
//! `MacosPowerService` struct (not leaked) so callers can drop the
//! service explicitly (e.g., in tests that construct + drop multiple
//! services in sequence). The `Drop` impl calls
//! `removeObserver:name:object:` for each registered notification
//! BEFORE the `Retained<SleepObserver>` releases — satisfying the "no
//! observer notifications after the observer deallocates" Apple
//! contract.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{declare_class, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{MainThreadMarker, NSNotification, NSNotificationCenter, NSObjectProtocol};

use openapp_signals::Signal;

use crate::power::{PowerService, PowerState};

/// Ivars carried by every [`SleepObserver`] instance — the
/// `Signal<PowerState>` the notification callback writes into.
///
/// `RefCell` is required because `declare_class!`'s selector methods
/// take `&self` (Objective-C's `instancemethod` semantics), and
/// `Signal::set` writes through an immutable receiver. The `RefCell`
/// lets the callback clone the signal handle inside an immutable
/// receiver borrow — mirrors `crates/openapp-platform/src/macos/
/// appearance.rs:74-82`'s `AppearanceObserverIvars` shape.
pub(crate) struct SleepObserverIvars {
    signal: RefCell<Signal<PowerState>>,
}

declare_class!(
    /// `NSNotificationCenter` observer for `NSWorkspaceWillSleepNotification`
    /// + `NSWorkspaceDidWakeNotification`. Subclasses `NSObject`;
    /// declares two selector methods (`willSleep:` and `didWake:`) that
    /// AppKit's notification dispatch calls when the system enters /
    /// exits sleep.
    pub(crate) struct SleepObserver;

    // SAFETY:
    // - Superclass `NSObject` has no subclassing requirements.
    // - `MainThreadOnly` matches AppKit's documented main-thread
    //   delivery contract for `NSWorkspace` sleep/wake notifications.
    // - `SleepObserver` does NOT implement `Drop`. The
    //   `MacosPowerService::drop` impl calls `removeObserver:` BEFORE
    //   the `Retained<SleepObserver>` releases, so the destructor-
    //   ordering contract is satisfied at the service-struct boundary
    //   rather than inside the observer subclass itself.
    unsafe impl ClassType for SleepObserver {
        type Super = objc2_foundation::NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppSleepObserver";
    }

    impl DeclaredClass for SleepObserver {
        type Ivars = SleepObserverIvars;
    }

    unsafe impl NSObjectProtocol for SleepObserver {}

    unsafe impl SleepObserver {
        /// `NSWorkspaceWillSleepNotification` callback. AppKit dispatches
        /// this on the main thread when the system is about to sleep
        /// (lid close / sleep menu item / IOPM low-battery sleep).
        ///
        /// Writes `PowerState::WillSleep` to the inner signal; the
        /// runtime's `install_power_service` effect re-fires on the
        /// next `SignalRuntime::flush()` and pauses every active
        /// `Animated<T>`.
        ///
        /// The `_notif` argument is the standard
        /// `NSNotification` payload; we don't inspect it because the
        /// notification name is the only discriminator we need (the
        /// selector binding pre-filters by name via
        /// `addObserver:selector:name:object:`).
        #[method(willSleep:)]
        fn will_sleep(&self, _notif: &NSNotification) {
            self.ivars().signal.borrow().set(PowerState::WillSleep);
        }

        /// `NSWorkspaceDidWakeNotification` callback. AppKit dispatches
        /// this on the main thread when the system wakes (lid open /
        /// power button / scheduled wake).
        ///
        /// Writes `PowerState::DidWake`; the runtime's effect re-fires
        /// and either resumes paused animations (if the window is not
        /// currently occluded) or leaves them paused for the
        /// `set_occluded(false)` edge to resume (the two pause sources
        /// are independent axes).
        #[method(didWake:)]
        fn did_wake(&self, _notif: &NSNotification) {
            self.ivars().signal.borrow().set(PowerState::DidWake);
        }
    }
);

impl SleepObserver {
    /// Construct a new observer bound to `signal`. Main-thread-only.
    fn new(signal: Signal<PowerState>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(SleepObserverIvars {
            signal: RefCell::new(signal),
        });
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2
        // construction pattern; the ivars are populated via
        // `set_ivars` immediately above, satisfying the
        // `DeclaredClass::Ivars` contract.
        unsafe { msg_send_id![super(this), init] }
    }
}

/// macOS production [`PowerService`] real implementation.
///
/// Registers two `NSNotificationCenter` observers (sleep + wake) on
/// the `NSWorkspace`'s notification center; the callbacks write
/// `PowerState::WillSleep` / `PowerState::DidWake` to an inner
/// `Signal<PowerState>` that the runtime subscribes to via
/// `Runtime::install_power_service`.
///
/// # Construction
///
/// `MacosPowerService::new()` must be called on the main thread;
/// `MainThreadMarker::new()` returns `None` off-main and the
/// constructor returns `None` (graceful no-op, matching
/// `crates/openapp-platform/src/macos/appearance.rs`'s release-build
/// `require_main_thread_for_appearance_observer` discipline). The
/// signal is allocated under the currently-active `SignalScope`.
///
/// # Drop
///
/// `Drop` calls `removeObserver:name:object:` for each registered
/// notification name BEFORE the `Retained<SleepObserver>` releases —
/// satisfying Apple's "no observer notifications after dealloc"
/// contract.
#[must_use = "Dropping this owner removes its live registration; retain it for the registration lifetime"]
pub struct MacosPowerService {
    /// Backing signal: an owning handle, stored by value, no `RefCell`
    /// indirection.
    state: Signal<PowerState>,
    /// Retained reference to the observer instance. Dropping the
    /// `MacosPowerService` deregisters via `removeObserver:name:object:`
    /// THEN releases this Retained — preventing late callbacks.
    observer: Retained<SleepObserver>,
    /// Retained reference to the workspace notification center used
    /// for both registration and deregistration. Cached so `Drop`
    /// doesn't have to re-fetch via `NSWorkspace::sharedWorkspace`
    /// (which requires a `MainThreadMarker` we wouldn't have on a
    /// non-main-thread drop — though `Drop` should run on the main
    /// thread per the framework's main-thread runtime contract).
    notification_center: Retained<NSNotificationCenter>,
}

impl MacosPowerService {
    /// Construct a new `MacosPowerService`, registering observers for
    /// `NSWorkspaceWillSleepNotification` and
    /// `NSWorkspaceDidWakeNotification` on the workspace notification
    /// center. Returns `None` when called off the main thread.
    ///
    /// The initial value of `state_signal()` is
    /// [`PowerState::Active`] — no synchronous "is the system currently
    /// asleep" query is performed (macOS does not expose a public API
    /// for that; the assumption is that any code calling `new()` is
    /// running, which implies the system is active).
    pub fn new() -> Option<Self> {
        let mtm = crate::MainThread::current()?;
        Some(Self::new_on_main_thread(mtm))
    }

    /// Construct a new `MacosPowerService` given an explicit
    /// `MainThreadMarker`. Callers holding an `mtm` (e.g., the
    /// `openapp-platform::run_app` startup path that has already
    /// constructed `NSApp`) prefer this entry point.
    pub(crate) fn new_on_main_thread(mtm: crate::MainThread) -> Self {
        let mtm = mtm.marker();
        let signal = Signal::<PowerState>::new(PowerState::Active);
        let observer = SleepObserver::new(signal.clone(), mtm);
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY: `NSWorkspace::sharedWorkspace()` is Apple-documented
        // to return the process-singleton `NSWorkspace` instance; it
        // requires no main-thread marker (it's a class method without
        // an mtm parameter in objc2-app-kit 0.2). The Retained
        // ownership is process-lifetime.
        let workspace: Retained<NSWorkspace> = unsafe { NSWorkspace::sharedWorkspace() };
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY: `notificationCenter()` is Apple-documented to return
        // a non-null Retained NSNotificationCenter scoped to the
        // workspace. Required for sleep/wake observation per
        // NSWorkspace.h.
        let center: Retained<NSNotificationCenter> = unsafe { workspace.notificationCenter() };

        // Register the WillSleep observer. The `selector` is `willSleep:`
        // (one NSNotification argument), declared on `SleepObserver`
        // via `#[method(willSleep:)]` above. The `name` arg restricts
        // delivery to `NSWorkspaceWillSleepNotification` only; passing
        // `None` for `object` means "any sender" (we want every
        // sleep notification, which there's only one source for
        // anyway).
        //
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY:
        // - `observer.as_ref()` is a live `&SleepObserver` (just
        //   constructed; `Retained` keeps it alive across the call).
        //   Upcast to `&AnyObject` via the `as_ref` + the standard
        //   `AnyObject` Deref chain.
        // - `sel!(willSleep:)` is the static selector for the
        //   `#[method(willSleep:)]` declaration above; the selector
        //   string matches what AppKit will use when posting the
        //   notification.
        // - `NSWorkspaceWillSleepNotification` is the static
        //   `NSNotificationName` constant from objc2-app-kit;
        //   non-null + `'static`.
        // - Apple's contract: `addObserver:selector:name:object:` does
        //   NOT retain the observer. The `MacosPowerService` struct
        //   keeps the `Retained<SleepObserver>` alive; `Drop` calls
        //   `removeObserver:` BEFORE releasing.
        unsafe {
            let obs_ref: &AnyObject = observer.as_ref().as_ref();
            center.addObserver_selector_name_object(
                obs_ref,
                sel!(willSleep:),
                Some(NSWorkspaceWillSleepNotification),
                None,
            );
            // Register the DidWake observer (symmetric).
            center.addObserver_selector_name_object(
                obs_ref,
                sel!(didWake:),
                Some(NSWorkspaceDidWakeNotification),
                None,
            );
        }

        Self {
            state: signal,
            observer,
            notification_center: center,
        }
    }
}

impl Drop for MacosPowerService {
    fn drop(&mut self) {
        // Deregister BOTH observers before the `Retained<SleepObserver>`
        // releases. Apple's contract: "If your app targets iOS 9.0 and
        // later or macOS 10.11 and later, you don't need to unregister
        // an observer in its dealloc method" — but our observer
        // outlives `MacosPowerService` only by the duration of this
        // drop, and the runtime contract is that `MacosPowerService`
        // drops cleanly without leaking the observer. Explicit
        // deregistration is the safe choice.
        //
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY:
        // - `self.notification_center` is a live `Retained<NSNotificationCenter>`
        //   captured at construction (workspace singleton; process-
        //   lifetime).
        // - `self.observer.as_ref()` is the same observer instance
        //   passed to `addObserver:`; uniquely identifies the
        //   observer-name pair for removal.
        // - `removeObserver:name:object:` is Apple-documented to be
        //   safe to call from any thread on the workspace
        //   notification center; calling it from the main thread is
        //   preferred and is the framework's runtime contract.
        unsafe {
            let obs_ref: &AnyObject = self.observer.as_ref().as_ref();
            self.notification_center.removeObserver_name_object(
                obs_ref,
                Some(NSWorkspaceWillSleepNotification),
                None,
            );
            self.notification_center.removeObserver_name_object(
                obs_ref,
                Some(NSWorkspaceDidWakeNotification),
                None,
            );
        }
    }
}

impl crate::service_sealed::Sealed for MacosPowerService {}
impl PowerService for MacosPowerService {
    fn state_signal(&self) -> openapp_signals::ReadSignal<PowerState> {
        self.state.read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::MacosPower
    }
}

// Suppress unused import warning when `NSObjectProtocol` is only used
// inside the `declare_class!` macro expansion. The protocol marker is
// load-bearing for the class declaration.
#[allow(dead_code)]
type _NSObjectProtocolUsed = dyn NSObjectProtocol;

// Suppress unused import warning when `ProtocolObject` is only used
// inside the `declare_class!` macro expansion. Kept as an explicit
// type alias for documentation clarity.
#[allow(dead_code)]
type _ProtocolObjectUsed = ProtocolObject<dyn NSObjectProtocol>;
