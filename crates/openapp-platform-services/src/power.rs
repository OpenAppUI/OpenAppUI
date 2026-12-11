//! Power-notification service: the [`PowerService`] trait, the [`PowerState`]
//! value, the test mock and the no-op service.
//!
//! [`crate::PlatformPowerService`] is a native service on every launch host:
//!
//! - **macOS** — `NSWorkspace` will-sleep / did-wake notifications.
//! - **Windows** — `WM_POWERBROADCAST` (suspend / resume) on the session
//!   message window.
//! - **Linux** — logind's `PrepareForSleep` signal on the system bus (the
//!   service is `None` without logind).
//!
//! The widget runtime subscribes to [`PowerService::state_signal`] when the
//! service is installed on a window: `WillSleep` pauses every active
//! animation REGARDLESS of the window's occlusion state, and `DidWake`
//! resumes them unless the window is occluded (the two pause sources are
//! independent).
//!
//! [`NoopPowerService`] publishes [`PowerState::Active`] forever; it backs a
//! target without a native backend.

use openapp_signals::{ReadSignal, Signal};

use crate::ServiceBackendKind;

/// Coarse-grained system power state observed by the runtime's
/// animation tick.
///
/// - [`PowerState::Active`] — initial state; emitted at process startup
///   before any sleep/wake transition has been observed. The runtime
///   treats this as the non-paused steady state.
/// - [`PowerState::WillSleep`] — the system is about to sleep. The runtime
///   pauses every active `Animated<T>` REGARDLESS of the window's
///   occlusion state.
/// - [`PowerState::DidWake`] — the system woke. The runtime resumes paused
///   animations IFF the owning window is not currently occluded (the two
///   pause sources are independent; resume requires both to be cleared).
///
/// Exhaustive: a `LowPower` / `ThermalThrottle` / similar variant a later
/// release adds is a compile error in every downstream `match`, never a
/// silent wildcard arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerState {
    /// Initial / steady-state. Animations tick normally.
    Active,
    /// `NSWorkspaceWillSleepNotification` (macOS) /
    /// `WM_POWERBROADCAST` `PBT_APMSUSPEND` (Windows) / logind
    /// `PrepareForSleep(true)` (Linux). The runtime pauses every
    /// `Animated<T>` regardless of `Occluded` state.
    WillSleep,
    /// `NSWorkspaceDidWakeNotification` (macOS) /
    /// `WM_POWERBROADCAST` `PBT_APMRESUMESUSPEND` (Windows) / logind
    /// `PrepareForSleep(false)` (Linux). The
    /// runtime resumes paused animations IFF their owning window is not
    /// currently occluded.
    DidWake,
}

/// Abstract power-notification source consumed by the widget runtime's
/// animation tick.
///
/// The single method returns a read-only [`ReadSignal<PowerState>`] the
/// widget runtime subscribes to when the service is installed on a window.
/// The host services ([`crate::PlatformPowerService`]; see the module docs)
/// write it on the main thread; `MockPowerService` (test support) drives it
/// from a test, and [`NoopPowerService`] publishes [`PowerState::Active`]
/// forever.
///
/// A `Signal<PowerState>` is main-thread-only, which matches every host: the
/// notifications are delivered to (or forwarded onto) the main thread.
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait PowerService: crate::service_sealed::Sealed {
    /// The power state this service publishes, read-only: the host writes
    /// it, an app and the runtime observe it. The runtime subscribes once at
    /// construction and re-evaluates the animation tick on every transition.
    fn state_signal(&self) -> ReadSignal<PowerState>;

    /// The backend-identity discriminant: which backend this service is (e.g.
    /// `ServiceBackendKind::MacosPower`).
    fn backend_kind(&self) -> ServiceBackendKind;
}

// ─────────────────────────────────────────────────────────────────────
// MockPowerService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`PowerService`] trait.
///
/// Backed by an inner `Signal<PowerState>` initialized to
/// [`PowerState::Active`]. [`Self::trigger`] writes a new state, firing
/// all subscribers on the next `SignalRuntime::flush()` (the canonical
/// write-now / observe-next-frame contract — see
/// `crates/openapp-signals/src/signal.rs:257`).
///
/// # Test-support visibility gate
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]`. The mock is not
/// part of the public surface.
///
/// # Scope binding
///
/// `Self::new` allocates the inner `Signal<PowerState>` via
/// `Signal::new(PowerState::Active)`, which auto-resolves to the
/// currently-active `SignalScope` (or the per-thread default scope when
/// none is active). Callers running inside a `Runtime::scope_run`
/// closure get a per-runtime-scope mock; callers in bare tests get the
/// per-thread default scope.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockPowerService {
    /// Backing signal. A `Signal<T>` is an owning handle (the value lives in
    /// the signal graph), so storing it by value is the right shape — no
    /// `RefCell` indirection.
    state: Signal<PowerState>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockPowerService {
    /// Constructs a new mock initialized to [`PowerState::Active`].
    ///
    /// The inner `Signal<PowerState>` is allocated via `Signal::new`,
    /// which auto-resolves to the currently-active `SignalScope` (or
    /// the per-thread default scope when none is active) — see
    /// `crates/openapp-signals/src/signal.rs:128` for the auto-scope
    /// rule.
    pub fn new() -> Self {
        Self {
            state: Signal::new(PowerState::Active),
        }
    }

    /// Drives a power-state transition. Calls `Signal::set(state)` on
    /// the inner signal — subscribers re-fire on the next
    /// `SignalRuntime::flush()` per the write-now / observe-next-frame
    /// contract.
    pub fn trigger(&self, state: PowerState) {
        self.state.set(state);
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockPowerService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockPowerService {}
#[cfg(any(test, feature = "__test-support"))]
impl PowerService for MockPowerService {
    fn state_signal(&self) -> ReadSignal<PowerState> {
        self.state.read_only()
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::Noop
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopPowerService (fallback for a target without a native backend)
// ─────────────────────────────────────────────────────────────────────

/// No-op [`PowerService`]: the fallback for a target without a native
/// power backend.
///
/// Publishes [`PowerState::Active`] forever, so the runtime's
/// power-notification pause path never engages. macOS, Windows and Linux
/// each have a native service behind [`crate::PlatformPowerService`].
pub struct NoopPowerService {
    /// Pinned-to-Active state signal. Initialized once at
    /// construction; never written.
    state: Signal<PowerState>,
}

impl NoopPowerService {
    /// Construct a new no-op service. Initializes the inner signal to
    /// [`PowerState::Active`] under the currently-active
    /// `SignalScope`.
    pub fn new() -> Self {
        Self {
            state: Signal::new(PowerState::Active),
        }
    }
}

impl Default for NoopPowerService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopPowerService {}
impl PowerService for NoopPowerService {
    fn state_signal(&self) -> ReadSignal<PowerState> {
        self.state.read_only()
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::Noop
    }
}
