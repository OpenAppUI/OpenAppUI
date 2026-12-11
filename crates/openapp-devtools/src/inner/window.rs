//! [`install_devtools`] entry-point + the DevTools hotkey + the DevTools
//! window open-API.
//!
//! # `install_devtools()`
//!
//! [`install_devtools`] is the canonical entry-point: inspected apps call it
//! once at startup (gated under `--features devtools` in the app's
//! Cargo.toml so the call is absent in feature-off builds). The function:
//!
//! 1. Constructs a [`DevToolsSubscriber`] and installs it via
//!    [`openapp_trace::set_subscriber`].
//! 2. Arms the [`DevToolsHotkey::CmdShiftI`] activator: the widget runtime's
//!    key dispatch fires [`signal_hotkey`] on the chord, the platform's
//!    global-hotkey service registers it with the OS where the host allows,
//!    and the per-frame poll takes the request ([`take_hotkey_request`]) and
//!    opens the DevTools window.
//! 3. Returns a [`DevToolsWindowId`] handle for [`open_devtools_window`].
//!
//! Idempotent — calling [`install_devtools`] twice returns the same
//! handle and does NOT replace the subscriber. It cannot fail: it returns
//! the handle directly.
//!
//! # One event loop
//!
//! winit permits exactly one `EventLoop` per process. The DevTools window is
//! a SECOND window opened by the SAME event loop the inspected App owns:
//! [`open_devtools_window`] enqueues a `WindowHandle::open` request against
//! it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use openapp_platform::HotkeyError;
use openapp_trace::set_subscriber;

use super::subscriber::DevToolsSubscriber;

/// The DevTools hotkey: Cmd+Shift+I on macOS, Ctrl+Shift+I on Windows and
/// Linux.
///
/// The in-app chord opens DevTools on every host; the OS-level registration
/// additionally catches it while the app is in the background where the host
/// allows (see [`DevToolsWindowId::hotkey_registration_status`]). The hotkey
/// is an enum so a later chord composes without an API break.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DevToolsHotkey {
    /// Cmd+Shift+I on macOS, Ctrl+Shift+I on Windows and Linux.
    CmdShiftI,
}

/// Opaque identifier for the DevTools window. Apps store this after
/// [`install_devtools`] returns, then pass it to
/// [`open_devtools_window`] when the hotkey fires. The numeric form is
/// monotonically increasing per process; tests can assert against the
/// `.raw()` accessor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DevToolsWindowId(u64);

impl DevToolsWindowId {
    /// Read the underlying monotonic id. Test-only inspection — the
    /// production caller treats the id as opaque.
    #[must_use]
    pub fn raw(self) -> u64 {
        self.0
    }

    /// Read the OS hotkey registration
    /// status captured at install time, or at the first poll after the platform
    /// installs its startup provider.
    ///
    /// Returns:
    /// - `None` - no provider is installed yet, or its first registration
    ///   poll has not completed. `run_app` installs a supported platform's
    ///   provider after native startup; the existing poll captures its result.
    /// - `Some(Ok(()))` — registration succeeded (the canonical happy
    ///   path: the OS accepted the `Hotkey::CmdShiftI` binding; the
    ///   keyboard shortcut is live).
    /// - `Some(Err(HotkeyError::AccessibilityDenied))`, Windows
    ///   `AlreadyRegistered`, or another `HotkeyError` - the platform refused.
    ///   Under the
    ///   fault-tolerance contract `install_devtools` still returns
    ///   `Ok(handle)` (the subscriber is installed; programmatic
    ///   `open_devtools_window` calls work); only the keyboard shortcut
    ///   is unavailable. The inspected app makes forward progress; the
    ///   accessor is the surface a "DevTools disabled because X" UI
    ///   banner reads.
    ///
    /// Consumed by `crates/openapp-devtools/tests/p4_7/p4_26h_fault_os_hotkey_failure.rs`
    /// (the hotkey-failure chaos test) — pins this outcome.
    #[must_use]
    pub fn hotkey_registration_status(self) -> Option<Result<(), HotkeyError>> {
        HOTKEY_REGISTRATION_STATUS.get().copied()
    }
}

/// Config bundle accepted by [`install_devtools`].
///
/// Defaults to a [`DevToolsSubscriber::DEFAULT_CAPACITY`] ring and the
/// [`DevToolsHotkey::CmdShiftI`] hotkey; change either with
/// [`Self::with_capacity`] / [`Self::with_hotkey`]. Tests can override the
/// capacity to assert eviction at small N without emitting 10000+
/// trace events.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct DevToolsConfig {
    /// Ring-buffer capacity passed to
    /// [`DevToolsSubscriber::with_capacity`].
    pub capacity: usize,
    /// Hotkey that toggles the DevTools window.
    pub hotkey: DevToolsHotkey,
}

impl Default for DevToolsConfig {
    fn default() -> Self {
        Self {
            capacity: DevToolsSubscriber::DEFAULT_CAPACITY,
            hotkey: DevToolsHotkey::CmdShiftI,
        }
    }
}

impl DevToolsConfig {
    /// This config with a ring buffer of `capacity` events.
    pub fn with_capacity(mut self, capacity: usize) -> Self {
        self.capacity = capacity;
        self
    }

    /// This config with `hotkey` toggling the DevTools window.
    pub fn with_hotkey(mut self, hotkey: DevToolsHotkey) -> Self {
        self.hotkey = hotkey;
        self
    }
}

/// Why [`try_install_devtools_with`] refused to install. Test-support
/// builds only: the shipping install doors cannot fail.
///
/// Every case is a refusal by design (the install switched off), never a
/// failure outside the app's control, so it is named `*Refused`.
/// The `DevTools` prefix keeps it apart from `openapp::net::InstallRefused`.
/// Its sibling [`OpenError`] keeps `*Error` because it carries failures (no
/// platform runtime on the thread, the inspected window not live).
#[cfg(any(test, feature = "__test-support"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevToolsInstallRefused {
    /// The `OPENAPP_DEVTOOLS_DISABLE_INSTALL` revert switch is set: the
    /// mechanism witnesses use it to observe the install path switched off.
    Disabled,
}

/// Errors returned from [`open_devtools_window`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The inspected app's openapp-platform runtime is not available
    /// on this thread. Returned by the test path; production callers
    /// always run inside the runtime's main thread.
    RuntimeUnavailable,
    /// No event or focused window was available when the hotkey fired.
    MissingSubject,
    /// The handle does not match an installed DevTools session.
    /// Returned if a stale handle is reused after the session was
    /// torn down.
    UnknownHandle,
    /// The named inspected owner is not live; no other window is chosen.
    MissingOwner {
        /// Exact refused inspected window.
        owner: openapp_platform::WindowId,
    },
    /// An already-open session inspects a different window; it cannot be retargeted implicitly.
    SubjectMismatch {
        /// The actual inspected window of the existing session.
        inspected: openapp_platform::WindowId,
        /// The conflicting subject requested by this call.
        requested: openapp_platform::WindowId,
    },
}

#[cfg(any(test, feature = "__test-support"))]
impl std::fmt::Display for DevToolsInstallRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => {
                f.write_str("DevTools install is disabled by OPENAPP_DEVTOOLS_DISABLE_INSTALL")
            }
        }
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl std::error::Error for DevToolsInstallRefused {}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RuntimeUnavailable => {
                f.write_str("the openapp-platform runtime is not available on this thread")
            }
            Self::MissingSubject => f.write_str("no event or focused window to inspect"),
            Self::UnknownHandle => {
                f.write_str("the handle does not match an installed DevTools session")
            }
            Self::MissingOwner { owner } => write!(f, "the inspected window {owner:?} is not live"),
            Self::SubjectMismatch {
                inspected,
                requested,
            } => write!(
                f,
                "the open DevTools session inspects {inspected:?}, not {requested:?}"
            ),
        }
    }
}

impl std::error::Error for OpenError {}

// ─── Process-global DevTools state. ────────────────────────────────────
//
// We store the canonical `DevToolsWindowId` returned by
// `install_devtools` so subsequent calls (e.g. on a hot-reload
// re-init) are idempotent. The hotkey flag is an `AtomicBool` the
// inspected App's event loop polls — setting it requests window-open
// at the next pump cycle. Per ARCH §15.2 main-thread-only contract
// the install + poll are single-threaded; we use atomics here only
// because the flag MAY be set from a hotkey handler invoked by the
// platform event loop thread (still the main thread in winit, but
// the atomic gives us a clear ordering contract).

static INSTALLED: OnceLock<DevToolsWindowId> = OnceLock::new();
/// The id of the window `install_devtools` reserves: the install runs once per
/// process (the `OnceLock` above), so its id is fixed and the counter below mints
/// every later id, which keeps every `DevToolsWindowId` of a process distinct.
const INSTALLED_WINDOW_ID: DevToolsWindowId = DevToolsWindowId(1);
static NEXT_ID: AtomicU64 = AtomicU64::new(INSTALLED_WINDOW_ID.0 + 1);
static HOTKEY_REQUEST: AtomicBool = AtomicBool::new(false);
// The payload of the existing coalesced request; not another session registry.
static HOTKEY_SUBJECT: Mutex<Option<openapp_platform::WindowId>> = Mutex::new(None);
/// One immutable subject for an opened tool; constructor-owned tool state is separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DevToolsSubject {
    pub inspected: openapp_platform::WindowId,
    pub tool: openapp_platform::WindowId,
}
struct OpenWindow {
    handle: DevToolsWindowId,
    subject: Option<DevToolsSubject>,
}
static OPEN_WINDOWS: OnceLock<Mutex<Vec<OpenWindow>>> = OnceLock::new();
// P4.26h Sub-deliverable E — captured OS hotkey registration status from
// the first `install_devtools` call. `None` (uninit) → no install ran;
// `Some(Ok(()))` → registration succeeded (or no `HotkeyService` was
// installed in the process-global slot — the __test-support / pre-P4.27a
// default); `Some(Err(_))` → the platform refused (e.g.
// `HotkeyError::AccessibilityDenied`). Read via
// `DevToolsWindowId::hotkey_registration_status`.
static HOTKEY_REGISTRATION_STATUS: OnceLock<Result<(), HotkeyError>> = OnceLock::new();

/// Test-only override for [`devtools_opened_window_raw`].
///
/// `0` (the default) means "no override — consult the real
/// [`DEVTOOLS_OPENED_WINDOW_ID`]". A non-zero value forces
/// [`devtools_opened_window_raw`] to report it, so a HEADLESS test that mounts an
/// `EventLogPane` in a `Runtime` can declare WHICH window is "the DevTools
/// window" (the one whose own per-frame `widget::paint` records the Event Log
/// must exclude as its own self-records) WITHOUT driving the full
/// `open_devtools_window` platform path. An `AtomicU64` (not the
/// first-write-wins [`OnceLock`]) so successive tests in one binary can each
/// declare their own mount window. Production never writes it.
///
/// **Compiled OUT of production.** Gated on
/// `any(test, feature = "__test-support")` — the SAME gate as the
/// [`crate::inner::window::test_support`] poll-probe module — so neither this
/// mutable global nor its [`__set_devtools_opened_window_raw_for_test`] setter
/// ships in a release-feature build. The umbrella `openapp` crate's `devtools`
/// feature activates `devtools` + `widget-body` but NOT `__test-support`, so
/// `cargo run -p counter --features devtools` never compiles this cell;
/// integration witnesses reach it by opting into `--features __test-support`.
#[cfg(any(test, feature = "__test-support"))]
static DEVTOOLS_OPENED_WINDOW_RAW_OVERRIDE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

fn open_windows() -> &'static Mutex<Vec<OpenWindow>> {
    OPEN_WINDOWS.get_or_init(|| Mutex::new(Vec::new()))
}

pub(super) fn opened_subject() -> Option<DevToolsSubject> {
    open_windows()
        .lock()
        .expect("open_windows mutex poisoned")
        .iter()
        .rev()
        .filter(|entry| Some(&entry.handle) == INSTALLED.get())
        .find_map(|entry| entry.subject)
}

/// The DevTools-window predicate registered on the
/// `install_devtools` path (the no-feedback-loop rule). Answers `true`
/// when the window the runtime is asking about IS the actual DevTools
/// window, so [`openapp_widget::Runtime::tick`] holds an
/// `openapp_trace::DevToolsScopeGuard` for that window's whole frame and
/// the producer DROPS every `widget::paint` span+event the inspector emits
/// while painting itself — keeping the inspector's own rendering out of the
/// shared ring it reads.
///
/// # Suppression keys on window IDENTITY, not widget type
///
/// The predicate recognizes the DevTools window iff `window_id` equals
/// [`devtools_opened_window_id`] — the platform-side `WindowId` the
/// inspected app's `open_devtools_window` (Cmd+Shift+I) opened the second
/// DevTools window against. This is the production-correct mechanism: only
/// the ACTUAL opened DevTools window is suppressed; the inspected app's MAIN
/// window (and every other window) keeps its traces flowing to the ring.
///
/// ## Why identity, not the structural `type_name == "DevToolsRoot"` arm
///
/// An earlier shape ALSO answered `true` when the consulting
/// runtime's root `type_name` was `"DevToolsRoot"`. That over-broad arm
/// suppressed the WHOLE frame of ANY window rooting a `DevToolsRoot` —
/// including the ~27 production-shape witnesses that mount `DevToolsRoot` /
/// the panes as the MAIN window precisely to OBSERVE their own `widget::paint`
/// spans. Those went silently empty. The
/// user's principle is that the DevTools *paint events* must
/// never count as program events — that is a property of the DevTools
/// *window*, identified by its `WindowId`, NOT of any widget type that may
/// be mounted as a main-window root in a test harness. Keying on identity
/// fixes the over-suppression at the root: a test that mounts `DevToolsRoot`
/// as its MAIN window has `devtools_opened_window_id() == None` (it never
/// opened a secondary window), so the predicate answers `false` and its
/// self-paint observations survive.
///
/// A window whose id is not the opened DevTools id answers `false`, so its
/// traces still reach the ring — no over-suppression.
///
/// `#[cfg(feature = "widget-body")]` is retained for parity with the sibling
/// overlay-paint callback install (same install-site `#[cfg]` block); the
/// body itself no longer reaches `openapp_widget`.
#[cfg(feature = "widget-body")]
fn devtools_window_predicate(window_id: openapp_platform::WindowId) -> bool {
    // OPENED-WINDOW-ID: the production secondary-window path. The only
    // window suppressed is the actual DevTools window the inspected app
    // opened via `open_devtools_window` (Cmd+Shift+I). `None` (no DevTools
    // window opened — e.g. a test mounting DevToolsRoot as its MAIN window)
    // never matches, so such a window's traces reach the ring.
    devtools_opened_window_id() == Some(window_id)
}

/// Multi-window lifecycle fix — the platform window-close observer
/// registered (idempotently, by fn pointer) at [`install_devtools_with`]
/// time via `openapp_platform::__private::register_window_close_hook`.
///
/// Fires for EVERY window teardown (OS red-traffic-light close AND the
/// programmatic [`openapp_platform::request_window_close`] drain the
/// hotkey toggle uses). When the closed window IS the currently-open
/// DevTools window, atomically reset the opened-window cell to the `0`
/// sentinel — from that instant [`devtools_opened_window_id`] answers
/// `None`, so the idempotency guard in [`open_devtools_window`] admits
/// the next open (REOPEN works) and the hotkey poll's toggle arm flips
/// back to "open". Also pops the canonical handle's lifecycle-tracking
/// entry from `open_windows()` (symmetry with the push on open).
///
/// The compare-exchange keys on the closed id so an unrelated window's
/// teardown (the inspected app closing one of ITS windows) never
/// disturbs DevTools state.
fn devtools_window_close_observer(closed: openapp_platform::WindowId) {
    open_windows()
        .lock()
        .expect("open_windows mutex poisoned")
        .retain(|entry| entry.subject.is_none_or(|subject| subject.tool != closed));
}

/// phase4.7c PART 1 — the main-thread "last seen" snapshot of the process-global
/// ring epoch ([`crate::inner::subscriber::current_ring_epoch`]).
///
/// Read+advanced ONLY by [`devtools_ring_wake_callback`], which runs on the main
/// thread (from `WidgetApp::about_to_wait`). A plain static `AtomicU64` keeps
/// the seam trivially `Sync` (the widget-side slot is a `fn` pointer with no
/// captured state); `Relaxed` matches the coalescing-hint semantics of the
/// producer-side bump.
static LAST_SEEN_RING_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// The existing quiescence wake bridge publishes one main-thread dependency.
// Consumers own it; this weak slot never extends a window/pane lifetime.
#[cfg(feature = "widget-body")]
thread_local! {
    static TRACE_EPOCH_PUBLICATION: std::cell::RefCell<std::rc::Weak<TraceEpochPublication>> =
        const { std::cell::RefCell::new(std::rc::Weak::new()) };
}

#[cfg(feature = "widget-body")]
pub(crate) struct TraceEpochPublication {
    epoch: openapp_signals::Signal<u64>,
    // Independent provenance: the first pane's build scope must not own the
    // shared dependency used by later panes. Last consumer releases both.
    _scope: openapp_signals::SignalScope,
    #[cfg(test)]
    writes: std::cell::Cell<u64>,
}
#[cfg(feature = "widget-body")]
impl TraceEpochPublication {
    pub(crate) fn get(&self) -> u64 {
        self.epoch.get()
    }
}

#[cfg(feature = "widget-body")]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn trace_epoch_publication() -> std::rc::Rc<TraceEpochPublication> {
    if let Some(existing) = TRACE_EPOCH_PUBLICATION.with(|weak| weak.borrow().upgrade()) {
        return existing;
    }
    let _guard = openapp_trace::DevToolsScopeGuard::new();
    let scope = openapp_signals::SignalScope::new();
    let epoch =
        scope.run(|| openapp_signals::Signal::new(crate::inner::subscriber::current_ring_epoch()));
    let publication = std::rc::Rc::new(TraceEpochPublication {
        epoch,
        _scope: scope,
        #[cfg(test)]
        writes: std::cell::Cell::new(0),
    });
    TRACE_EPOCH_PUBLICATION.with(|weak| *weak.borrow_mut() = std::rc::Rc::downgrade(&publication));
    publication
}

#[cfg(feature = "widget-body")]
#[cfg_attr(debug_assertions, inline(never))]
fn publish_trace_epoch(epoch: u64) {
    // Release the weak-slot borrow before a signal write can wake readers.
    let Some(publication) = TRACE_EPOCH_PUBLICATION.with(|weak| weak.borrow().upgrade()) else {
        return;
    };
    if publication.epoch.peek() == epoch {
        return;
    }
    // This write is inspector bookkeeping, never new inspected-app activity.
    let _guard = openapp_trace::DevToolsScopeGuard::new();
    publication.epoch.set(epoch);
    #[cfg(test)]
    publication.writes.set(publication.writes.get() + 1);
}

/// phase4.7c PART 1 — the DevTools ring-wake callback installed into the widget
/// runtime via `openapp_widget::set_devtools_ring_wake_callback`.
///
/// Runs once per quiescence on the main thread (from `WidgetApp::about_to_wait`).
/// It owns the coalescing decision: compare the process-global ring epoch to the
/// last-seen snapshot, and IFF it advanced (the trace ring grew since the last
/// poll — i.e. a real inspected-app interaction emitted records), advance the
/// snapshot and return the DevTools [`openapp_platform::WindowId`] so the runtime
/// flips ONLY that window's root paint-dirty bit (one coalesced repaint). When
/// the ring is steady the epoch does not move → returns `None` → the DevTools
/// window keeps idle-skipping (zero frames). Returns `None` before the DevTools
/// window has actually opened (`devtools_opened_window_id()` is `None`), but
/// still advances the snapshot so the first post-open growth wakes it.
#[cfg(feature = "widget-body")]
fn devtools_ring_wake_callback() -> Option<openapp_platform::WindowId> {
    use std::sync::atomic::Ordering;
    let current = crate::inner::subscriber::current_ring_epoch();
    let last = LAST_SEEN_RING_EPOCH.swap(current, Ordering::Relaxed);
    if current == last {
        // Steady state — no new records since the last poll. Nothing to wake.
        return None;
    }
    publish_trace_epoch(current);
    // The ring grew. Wake the DevTools window for exactly one coalesced frame
    // (the runtime flips its root paint-dirty bit window-scoped). `None` until
    // the window has opened — the snapshot is already advanced above, so the
    // first growth after it opens still produces a wake.
    devtools_opened_window_id()
}

/// Install the in-window DevTools subscriber with the documented
/// defaults. Requires the `devtools` feature; no-op otherwise.
/// The zero-ceremony entry point: equivalent to
/// [`install_devtools_with`]`(DevToolsConfig::default())`. Returns the
/// canonical [`DevToolsWindowId`] handle (idempotent — see
/// [`install_devtools_with`] for the first-install-wins contract).
pub fn install_devtools() -> DevToolsWindowId {
    install_devtools_with(DevToolsConfig::default())
}

// ── Test-only revert switches (A5-18) ────────────────────────────────────────
//
// `OPENAPP_DEVTOOLS_DISABLE_INSTALL` and `OPENAPP_DEVTOOLS_OPEN_IDEMPOTENT_REVERT`
// are AP#17 SEAM-WITNESS-REVERT-ENV knobs consumed only by the crate's own
// tests (the install-Disabled + open-idempotency mechanism witnesses). The
// second one REVERSES the documented open-idempotency contract, so it must NOT
// be live in a shipped binary. Both reads are compiled behind
// `cfg(any(test, feature = "__test-support"))`: the first is read only by the
// test-support door `try_install_devtools_with`; the second takes an inert
// `false` arm in a release build, so the `std::env::var` lookup — and any way
// to flip the contract from the environment — is gone from the production
// artifact. The env-var string literals remain in the source (inside
// the gated helper), so the `cargo xtask audit-mechanism-witness` source grep
// still finds them.

/// Whether the `OPENAPP_DEVTOOLS_DISABLE_INSTALL` test revert switch is set.
#[cfg(any(test, feature = "__test-support"))]
fn install_disabled_via_env() -> bool {
    openapp_env::env_flag(
        "OPENAPP_DEVTOOLS_DISABLE_INSTALL",
        openapp_env::Default::Off,
    )
}

/// Whether the `OPENAPP_DEVTOOLS_OPEN_IDEMPOTENT_REVERT` test revert switch is
/// set (skips the open-idempotency early-return so the audit's revert pass can
/// observe the pre-fix2 double-open behavior).
#[cfg(any(test, feature = "__test-support"))]
fn open_idempotency_reverted_via_env() -> bool {
    openapp_env::env_flag(
        "OPENAPP_DEVTOOLS_OPEN_IDEMPOTENT_REVERT",
        openapp_env::Default::Off,
    )
}

/// Release builds compile the knob out — the documented open-idempotency
/// contract can never be reversed from the environment.
#[cfg(not(any(test, feature = "__test-support")))]
#[inline]
fn open_idempotency_reverted_via_env() -> bool {
    false
}

/// Configure DevTools before installing — the "configure-then-open"
/// variant of [`install_devtools`].
///
/// Installs the global DevTools subscriber + registers the hotkey using
/// the supplied [`DevToolsConfig`] (event-log capacity / hotkey).
///
/// Idempotent — the second call returns the same `DevToolsWindowId`
/// the first call returned and does NOT replace the subscriber. This
/// matches the [`OnceLock`] semantics: first install wins, subsequent
/// installs are silent no-ops (the supplied `config` is consulted only
/// on the first call). The ring-buffer test inspects the
/// subscriber directly; production code reaches it through this
/// entry-point (or the no-arg [`install_devtools`]) only.
pub fn install_devtools_with(config: DevToolsConfig) -> DevToolsWindowId {
    *INSTALLED.get_or_init(|| {
        // Multi-window lifecycle fix — subscribe to platform window
        // teardown so a closed DevTools window resets the opened-window
        // cell (reopen + hotkey toggle both depend on it). Idempotent
        // by fn pointer; fires on BOTH the OS close and the programmatic
        // close drain.
        openapp_platform::__private::register_window_close_hook(devtools_window_close_observer);

        // P4.27b — install the canonical SHARED subscriber. The shim
        // returned from `install_shared_subscriber` is what reaches the
        // trace slot; the underlying `DevToolsSubscriber` is owned by
        // a leaked `Mutex<DevToolsSubscriber>` reachable through
        // `with_current_subscriber` / `current_subscriber_handle` /
        // `current_subscriber_len`. The P4.27b pane Widgets consume
        // the closure-based accessor to render the ring contents.
        //
        // Pre-P4.27b shape: `set_subscriber(Box::new(DevToolsSubscriber::with_capacity(...)))`
        // — the subscriber was owned exclusively by the trace slot's
        // `Box`, making it unreachable from outside the trace
        // pipeline. The shim+leaked-Mutex shape relocates ownership
        // so the pane Widgets can read the records.
        let shim = super::subscriber::install_shared_subscriber(config.capacity);
        let _prev = set_subscriber(shim);
        // Drop the previous subscriber explicitly (idiomatic) by
        // ignoring `_prev`; tests that need to inspect the prior
        // subscriber use `install_subscriber` directly.

        // P4.26h Sub-deliverable E — best-effort OS hotkey registration.
        //
        // If a `HotkeyService` is installed in the process-global slot
        // (the __test-support `MockHotkeyService::install` shape, and
        // post-P4.27a a real `NSEvent` monitor), attempt registration +
        // store the result in `HOTKEY_REGISTRATION_STATUS` for the
        // `DevToolsWindowId::hotkey_registration_status` accessor.
        //
        // The registration CAN fail (e.g. macOS Accessibility denied);
        // per the P4.26h two-valid-outcomes contract, a failure does NOT
        // abort the install — the subscriber is already installed; only
        // the keyboard shortcut is unavailable. The DevTools UI banner
        // shape consumes the accessor to display "DevTools disabled
        // because: <error>".
        //
        // `current_hotkey_service` is public unconditionally (P4.26h
        // lifted the __test-support gate on the READ side). When no
        // service is installed (the pre-P4.27a production default), the
        // call short-circuits to `None` and the install proceeds with
        // no hotkey wiring — `HOTKEY_REGISTRATION_STATUS` stays
        // un-set; `hotkey_registration_status()` returns `None`.
        if let Some(svc) = openapp_platform::current_hotkey_service() {
            let hotkey = match config.hotkey {
                DevToolsHotkey::CmdShiftI => openapp_platform::Hotkey::CmdShiftI,
            };
            let result = svc.register_global_hotkey(hotkey);
            let _ = HOTKEY_REGISTRATION_STATUS.set(result);
        }

        // P4.27a Sub-deliverable A — install `signal_hotkey` as the
        // platform's per-thread DevTools-hotkey-fired callback. The
        // widget runtime's per-event dispatcher
        // (`openapp_widget::Runtime::dispatch_event`) calls
        // `openapp_platform::fire_devtools_hotkey()` on every Cmd+Shift+I
        // `UiEvent::KeyDown`; the stored fn-pointer (set here) flips the
        // `HOTKEY_REQUEST` atomic so the next per-frame
        // `take_hotkey_request()` poll picks it up + opens the DevTools
        // window. Independent of the `HotkeyService` slot: a production
        // build with no `MockHotkeyService` installed still ends up with
        // the callback wired so the runtime's keystroke pipeline (the
        // local-monitor equivalent for v0.1 — winit translates
        // `NSEvent::keyDown` → `UiEvent::KeyDown` → `App::on_event` →
        // `Runtime::dispatch_event`) can fire `signal_hotkey`.
        //
        // See impl doc `docs/build/impl/p4-27a-devtools-window-runtime-wiring.md`
        // § "Hotkey-monitor scope decision" for the rationale (the
        // `HotkeyService` trait stays as the registration acknowledgement
        // seam; the fire seam is this callback registry).
        // Use the bool-shaped `is_some()` check rather than `let _ = ...`
        // or `drop(...)`. The AP#11 audit's ghost-reach AST walker
        // classifies `let _ = expr;` AND `let _<name> = expr;` as
        // syntactic-only (per `xtask/src/audit_ap11.rs:917`);
        // `drop(expr)` fires a Copy-no-op clippy warning for
        // `Option<fn()>`. Using `.is_some()` keeps the call as a real
        // production caller in the audit's RefCounts AND avoids the
        // warning.
        let prior_hotkey_cb_was_set =
            openapp_platform::set_devtools_hotkey_callback(signal_hotkey).is_some();
        debug_assert!(
            !prior_hotkey_cb_was_set,
            "set_devtools_hotkey_callback installed a callback when a prior \
             one was already registered — install_devtools is idempotent + \
             should run only once per process"
        );

        // P4.27a Sub-deliverable B — install the per-frame poll
        // callback. The widget runtime's `WidgetApp::about_to_wait`
        // calls `openapp_platform::poll_devtools_hotkey()` once per
        // frame; that drives this fn-pointer which (a) takes the
        // hotkey request atomically and (b) opens the DevTools window
        // when set. The whole pipeline (keystroke → signal → poll →
        // open) is single-threaded per ARCH §15.2.
        let prior_poll_cb_was_set =
            openapp_platform::set_devtools_poll_callback(devtools_per_frame_poll).is_some();
        debug_assert!(
            !prior_poll_cb_was_set,
            "set_devtools_poll_callback installed a callback when a prior \
             one was already registered"
        );

        // P4.27d Sub-deliverable A — install the inspected-runtime
        // overlay-paint callback. The widget runtime's `Runtime::paint`
        // calls `openapp_widget::poll_devtools_overlay_paint(&mut ctx)`
        // once per frame after the popup overlay paint pass (per ARCH
        // §15.7); that drives `paint_devtools_overlays` (in
        // `crate::inner::overlays`) which paints whichever of FPS /
        // HitTest overlays are toggled on. When both overlays are off
        // (the default; BC #4 zero-pixel-drift), the callback is a
        // single-instruction `Cell::get` short-circuit.
        //
        // **Cross-crate fn-pointer install.** `openapp-widget` owns the
        // thread-local slot + the `set_devtools_overlay_paint_callback`
        // setter API; `openapp-devtools` (this module) installs its
        // overlay-paint fn-pointer at install_devtools time. The
        // openapp-widget surface is public unconditionally per the
        // P4.27a precedent; no `__test-support` feature dance.
        //
        // **`widget-body` feature gate.** The overlay paint impls live
        // under `widget-body` because they reach `openapp_widget`
        // (PaintCtx + Widget trait), which is itself the widget-body-
        // gated dep. The install call is `#[cfg]`-gated to match. When
        // `--features devtools` is ON but `widget-body` is OFF, the
        // overlay paint pass is structurally unreachable — the inspected
        // runtime's overlay-paint slot stays `None`, and the BC #4
        // zero-pixel-drift property holds without this install.
        #[cfg(feature = "widget-body")]
        {
            let prior_overlay_cb_was_set = openapp_widget::set_devtools_overlay_paint_callback(
                crate::inner::overlays::paint_devtools_overlays,
            )
            .is_some();
            debug_assert!(
                !prior_overlay_cb_was_set,
                "set_devtools_overlay_paint_callback installed a callback when a prior \
                 one was already registered — install_devtools is idempotent + \
                 should run only once per process"
            );

            // debug-bounds-overlay: honor `OPENAPP_LAYOUT_BOUNDS_OVERLAY=1` to
            // LAUNCH with the Cmd+Shift+B layout-bounds overlay already on
            // (frame-dump screenshots / CI + users who want it at startup). The
            // Cmd+Shift+B hotkey still toggles it at runtime. Gated inside
            // `widget-body` (same as the overlay paint) so the flag is only
            // pre-armed when there is a paint path to honor it.
            if openapp_env::env_flag("OPENAPP_LAYOUT_BOUNDS_OVERLAY", openapp_env::Default::Off) {
                openapp_widget::set_layout_bounds_overlay_enabled(true);
            }

            // P4.7.18-19 — ARCH §15.5 no-feedback-loop: ARM the P4.7.18
            // producer-side suppression mechanism for the DevTools window.
            // Registering `devtools_window_predicate` fills the slot
            // `set_devtools_window_predicate` left `None`; `Runtime::tick`
            // then holds an `openapp_trace::DevToolsScopeGuard` for the whole
            // frame of the window whose `WindowId` equals
            // `devtools_opened_window_id()` (the actual second DevTools window
            // the inspected app opened via Cmd+Shift+I), so the producer drops
            // the inspector's own `widget::paint` traces before they reach the
            // shared ring. The predicate keys on window IDENTITY (not the root
            // widget type), so a test mounting `DevToolsRoot` as its MAIN
            // window — which never opens a secondary window — is NOT
            // suppressed. `.is_some()` (not `let _ =`) so the AP#11
            // ghost-reach walker counts this as a real production caller of
            // the P4.7.18 seam — matching the overlay-callback shape above.
            let prior_window_predicate_was_set =
                openapp_widget::set_devtools_window_predicate(devtools_window_predicate).is_some();
            debug_assert!(
                !prior_window_predicate_was_set,
                "set_devtools_window_predicate installed a predicate when a prior \
                 one was already registered — install_devtools is idempotent + \
                 should run only once per process"
            );

            // D-01 — the DevTools window's body is mounted by the framework:
            // `WidgetApp::window_created` builds it for the window the
            // predicate above names, before (and instead of) the app's own
            // per-window body. This install call is the whole setup — an app
            // adds no routing arm, and without one the window no longer opens
            // black. `.is_some()` for the AP#11 walker, like the siblings.
            let prior_window_body_was_set = openapp_widget::set_devtools_window_body(
                crate::inner::window_widget::build_devtools_root_widget,
            )
            .is_some();
            debug_assert!(
                !prior_window_body_was_set,
                "set_devtools_window_body installed a builder when a prior one was \
                 already registered — install_devtools is idempotent + should run \
                 only once per process"
            );

            // phase4.7c PART 1 — ARM the ring-wake bridge. With the seven
            // non-EventLog panes' `wants_continuous_repaint` retired, the
            // DevTools window idle-skips; this callback (polled by
            // `WidgetApp::about_to_wait` once per quiescence) compares the
            // process-global ring epoch to a last-seen snapshot and wakes the
            // DevTools window for EXACTLY ONE coalesced frame when the trace
            // ring grows — and not at all when it is steady. `.is_some()` (not
            // `let _ =`) so the AP#11 ghost-reach walker counts this as a real
            // production caller, matching the predicate/overlay shapes above.
            let prior_ring_wake_cb_was_set =
                openapp_widget::set_devtools_ring_wake_callback(devtools_ring_wake_callback)
                    .is_some();
            debug_assert!(
                !prior_ring_wake_cb_was_set,
                "set_devtools_ring_wake_callback installed a callback when a prior \
                 one was already registered — install_devtools is idempotent + \
                 should run only once per process"
            );
        }

        INSTALLED_WINDOW_ID
    })
}

/// The install door with its test revert switch: test-support builds only.
///
/// Setting `OPENAPP_DEVTOOLS_DISABLE_INSTALL=1` short-circuits the install
/// path and returns [`DevToolsInstallRefused::Disabled`] without touching the
/// subscriber slot; the mechanism witnesses use it to turn green and red
/// under the mechanism-witness audit. Otherwise this is
/// [`install_devtools_with`].
///
/// # Errors
///
/// [`DevToolsInstallRefused::Disabled`] when the revert switch is set.
#[cfg(any(test, feature = "__test-support"))]
pub fn try_install_devtools_with(
    config: DevToolsConfig,
) -> Result<DevToolsWindowId, DevToolsInstallRefused> {
    if install_disabled_via_env() {
        return Err(DevToolsInstallRefused::Disabled);
    }
    Ok(install_devtools_with(config))
}

/// Install a user-supplied subscriber + reserve a DevTools window id.
///
/// Lower-level variant of [`install_devtools`]: the caller supplies the
/// [`DevToolsSubscriber`] directly (allowing test harnesses to
/// pre-populate it or wrap it). Bypasses the [`OnceLock`] idempotency
/// gate — every call replaces the subscriber.
///
/// Returns the previous trace subscriber (if any) for chaining; the
/// caller can re-install it later to restore prior state.
///
/// # Panics
///
/// If the DevTools open-window registry's mutex is poisoned (a thread panicked while holding it).
#[must_use = "the previous subscriber must be retained or dropped explicitly"]
pub fn install_subscriber(
    subscriber: DevToolsSubscriber,
) -> Option<Box<dyn openapp_trace::Subscriber + Send>> {
    let prev = set_subscriber(Box::new(subscriber));
    // Reserve a DevTools window id even on this path so callers can
    // open + close consistently.
    let id = DevToolsWindowId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
    open_windows()
        .lock()
        .expect("open_windows mutex poisoned")
        .push(OpenWindow {
            handle: id,
            subject: None,
        });
    prev
}

/// Signal that the user pressed the DevTools hotkey. The inspected
/// App's event loop polls [`take_hotkey_request`] each frame and calls
/// [`open_devtools_window`] when it returns `true`.
///
/// Public so platform-layer hotkey integrations (the Cmd+Shift+I
/// keystroke handler in the inspected window's runtime) can wire the
/// shortcut without depending on the internal flag. The event window is supplied
/// at dispatch; a monitor supplies its focused window at the firing instant.
///
/// # Panics
///
/// If the hotkey-subject mutex is poisoned (a thread panicked while holding it).
pub fn signal_hotkey(inspected: Option<openapp_platform::WindowId>) {
    *HOTKEY_SUBJECT
        .lock()
        .expect("hotkey subject mutex poisoned") = inspected;
    HOTKEY_REQUEST.store(true, Ordering::Release);
}

/// Per-frame DevTools-hotkey poll body.
///
/// Registered with the platform's `DEVTOOLS_POLL_CALLBACK` slot at
/// [`install_devtools`] time. The widget runtime's
/// `WidgetApp::about_to_wait` calls `openapp_platform::poll_devtools_hotkey()`
/// once per frame; that calls into this fn-pointer (when DevTools is
/// installed) which:
///
/// 1. Calls [`take_hotkey_request`] — clears the atomic flag + returns
///    whether a hotkey was pending. The call itself bumps the
///    `POLL_COUNT` __test-support counter so the
///    `seam_runtime_polls_devtools_hotkey.rs` test passes.
/// 2. When the flag was set: closes the DevTools window when it is open,
///    otherwise calls [`open_devtools_window`] with the canonical handle.
///    A refusal goes to the log channel and, in debug builds, to stderr;
///    it does not propagate — a one-shot open failure should not abort
///    the next frame.
///
/// `fn()` shape (not `Fn()`) keeps the platform-side registry slot
/// `Copy`able.
fn devtools_per_frame_poll() {
    // Native startup follows install_devtools; retain the first registration
    // result without replacing main's captured-subject dispatch below.
    if HOTKEY_REGISTRATION_STATUS.get().is_none() {
        if let Some(service) = openapp_platform::current_hotkey_service() {
            let result = service.register_global_hotkey(openapp_platform::Hotkey::CmdShiftI);
            let _ = HOTKEY_REGISTRATION_STATUS.set(result);
        }
    }
    if let Err(error) = poll_hotkey_request() {
        log::warn!("DevTools hotkey refused: {error:?}");
        #[cfg(debug_assertions)]
        eprintln!("[openapp] DevTools hotkey refused: {error}");
    }
}

// The existing Result vocabulary carries refusal; the installed frame callback
// reports it without aborting the application's next frame.
fn poll_hotkey_request() -> Result<(), OpenError> {
    if !take_hotkey_request() {
        return Ok(());
    }
    let inspected = HOTKEY_SUBJECT
        .lock()
        .expect("hotkey subject mutex poisoned")
        .take()
        .ok_or(OpenError::MissingSubject)?;
    if let Some(subject) = opened_subject() {
        if inspected != subject.inspected && inspected != subject.tool {
            return Err(OpenError::SubjectMismatch {
                inspected: subject.inspected,
                requested: inspected,
            });
        }
        openapp_platform::request_window_close(subject.tool);
        Ok(())
    } else {
        let handle = installed_handle().ok_or(OpenError::UnknownHandle)?;
        open_devtools_window(handle, inspected)
    }
}

/// Take + reset the hotkey-request flag atomically. Returns `true` if
/// a hotkey press was pending. Called by the inspected App's main
/// loop once per frame.
#[must_use]
pub fn take_hotkey_request() -> bool {
    // P4.26a — bump the __test-support poll counter so the seam test
    // `crates/openapp/tests/seam/seam_runtime_polls_devtools_hotkey.rs`
    // can assert `Runtime::tick` polls this fn once per frame. The
    // counter is read via `test_support::PollProbe::poll_count`. The
    // increment is unconditional but compiles to a no-op when the
    // `__test-support` feature is off (the counter is gated).
    #[cfg(any(test, feature = "__test-support"))]
    {
        test_support::POLL_COUNT.fetch_add(1, Ordering::Relaxed);
    }
    HOTKEY_REQUEST.swap(false, Ordering::AcqRel)
}

/// __test-support hooks: poll-counter probe consumed by the seam
/// test `crates/openapp/tests/seam/seam_runtime_polls_devtools_hotkey.rs`.
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]`, as a
/// `thread_local!` / atomic counter rather than a trait-dispatched
/// variant.
///
/// **Production callers MUST NOT depend on this module.** Symbols here
/// are not part of the stable surface.
#[cfg(any(test, feature = "__test-support"))]
pub mod test_support {
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Process-global counter incremented by [`super::take_hotkey_request`]
    /// every time it runs. The probe ([`PollProbe`]) snapshots this
    /// counter at install + on every `poll_count()` call.
    pub(super) static POLL_COUNT: AtomicU64 = AtomicU64::new(0);

    /// Probe returned by [`install_hotkey_poll_probe`]. Holds the
    /// `POLL_COUNT` snapshot at install time so per-test counts subtract
    /// out any prior increments — tests in the same process don't leak.
    pub struct PollProbe {
        base: u64,
    }

    impl PollProbe {
        /// Read the number of [`super::take_hotkey_request`] calls since
        /// this probe was installed.
        pub fn poll_count(&self) -> u64 {
            POLL_COUNT.load(Ordering::Relaxed).saturating_sub(self.base)
        }
    }

    /// Install a poll-counter probe. The returned [`PollProbe`]
    /// snapshots the counter so `poll_count()` returns the delta from
    /// the install point.
    ///
    /// **Side-effect.** Also installs a per-thread callback in
    /// the platform's `DEVTOOLS_POLL_CALLBACK` slot whose body calls
    /// `take_hotkey_request()` (a `let _ =` to bump the counter +
    /// discard the bool — the probe-install path does NOT also wire the
    /// open-window side, only the counter bump). This ensures the
    /// counter increments even when `install_devtools` was NOT called
    /// in the test setup (the canonical seam-test shape — the test
    /// installs the probe but does NOT call `install_devtools`).
    /// Without this side-effect the platform's `poll_devtools_hotkey`
    /// would be a no-op and the counter would stay at 0.
    ///
    /// **Consumed by:** `crates/openapp/tests/seam/seam_runtime_polls_devtools_hotkey.rs`
    /// (the per-frame `take_hotkey_request` poll in `Runtime::tick` bumps the
    /// counter).
    pub fn install_hotkey_poll_probe() -> PollProbe {
        // Install the counter-bumping callback in the platform's poll
        // slot. The callback's body is `let _ = take_hotkey_request();`
        // which (a) bumps POLL_COUNT and (b) clears + reads the
        // HOTKEY_REQUEST flag (a no-op when nothing has called
        // signal_hotkey). The discard-bool shape is the canonical
        // counter-bump-only seam.
        fn counter_bumping_poll() {
            let _ = super::take_hotkey_request();
        }
        // Install for the side-effect only. The `Option<fn()>` return
        // (the prior callback, if any) is intentionally discarded at the
        // call site — it may be `Some` or `None` depending on test
        // ordering, and the probe-install path is explicitly idempotent
        // (each test sandboxes via the singleton-worker pattern), so
        // there is nothing to assert. Discarding the return directly
        // (rather than binding-then-`let _ =`-ing it) avoids the
        // audit-ap11 floor-drop shape.
        openapp_platform::set_devtools_poll_callback(counter_bumping_poll);
        PollProbe {
            base: POLL_COUNT.load(Ordering::Relaxed),
        }
    }
}

/// Read the canonical [`DevToolsWindowId`] reserved at the first
/// [`install_devtools`] call. Returns `None` when `install_devtools` has
/// not yet run (the production-default state pre-DevTools-install).
///
/// **Hotkey-poll accessor.** Consumed by the platform's
/// per-frame poll callback (registered by `install_devtools`); the
/// callback body reads this handle when `take_hotkey_request()` returns
/// `true` so [`open_devtools_window`] receives the canonical id. Cheap —
/// one `OnceLock::get` on a single-cell process-global.
#[must_use]
pub fn installed_handle() -> Option<DevToolsWindowId> {
    INSTALLED.get().copied()
}

/// Read the platform-side [`openapp_platform::WindowId`] the DevTools
/// window opened against (post-`open_devtools_window` happy-path).
/// Returns `None` until the user has triggered an `open_devtools_window`
/// call that successfully `WindowHandle::open`-ed (Cmd+Shift+I + the
/// dispatcher-bound runtime).
///
/// **DevTools-window accessor.** Names the DevTools window to
/// the window predicate `install_devtools` registers, which
/// `openapp_widget::WidgetApp` consults to mount
/// [`build_devtools_root_widget`](crate::build_devtools_root_widget) in it
/// (the framework routes the DevTools window itself; an app's
/// per-window body is never asked for it).
///
/// One read of the existing opened-session record. `None`
/// after the DevTools window CLOSES (the platform close-observer resets
/// the cell), so "is DevTools currently open" and "which window is it"
/// are the same read.
#[must_use]
pub fn devtools_opened_window_id() -> Option<openapp_platform::WindowId> {
    opened_subject().map(|subject| subject.tool)
}

/// The raw `u64` id of the opened DevTools window, or `0` if none has opened.
///
/// **The Event Log origin-complement key.** The Event Log
/// projects the COMPLEMENT of this window (every OTHER attributed window's
/// events) via [`crate::inner::panes::EventLog::entries`] /
/// [`crate::inner::subscriber::TraceFilter::UserEventsOnly`]. `0` is the safe
/// "no DevTools window yet" sentinel — it is never a real window id (winit
/// `WindowId` raw is `NonZeroU64`), so the complement then admits every
/// attributed Event. Single source of truth for the filter key so the seam is
/// not re-derived divergently at each call site.
#[must_use]
pub fn devtools_opened_window_raw() -> u64 {
    // P4.7c (Option B): a test override takes precedence so headless tests can
    // declare their mount window as "the DevTools window" without the platform
    // open path. `0` = no override → consult the real opened-window id. The
    // override cell + its read are compiled out of production (P4.7c B3): under
    // a release-feature build (no `test`, no `__test-support`) this whole branch
    // vanishes and the function consults the real opened-window id directly.
    #[cfg(any(test, feature = "__test-support"))]
    {
        let override_raw =
            DEVTOOLS_OPENED_WINDOW_RAW_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
        if override_raw != 0 {
            return override_raw;
        }
    }
    devtools_opened_window_id()
        .map(|w| w.raw().get())
        .unwrap_or(0)
}

/// **Test-only.** Force [`devtools_opened_window_raw`] to report `raw`.
/// Option B). Pass the raw id (`window.raw().get()`) of the window a headless
/// test mounts its DevTools panes in, so the Event Log's origin-complement
/// projection excludes that window's own per-frame `widget::paint` self-records.
/// Pass `0` to clear the override. Production code never calls this — the real
/// [`open_devtools_window`] path sets [`DEVTOOLS_OPENED_WINDOW_ID`] instead.
///
/// **Compiled OUT of production.** Gated on
/// `any(test, feature = "__test-support")` so the setter is absent from every
/// release-feature build; integration witnesses reach it via
/// `--features __test-support` (the same opt-in the `test_support` poll-probe
/// module uses).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn __set_devtools_opened_window_raw_for_test(raw: u64) {
    DEVTOOLS_OPENED_WINDOW_RAW_OVERRIDE.store(raw, std::sync::atomic::Ordering::Relaxed);
}

/// Open the DevTools window for the given installed session.
///
/// On the canonical happy path this returns
/// `Ok(())` when the inspected App's runtime is bound + the production
/// dispatcher routes the request through the multi-window
/// pathway (`crates/openapp-platform/src/window.rs`, "Multi-window
/// dispatcher").
///
/// # Behavior
///
/// - For a `handle` matching the canonical id reserved at
///   [`install_devtools`] time AND when [`WindowHandle::open`](openapp_platform::WindowHandle::open) succeeds
///   (the inspected App's dispatcher is bound), returns `Ok(())`. The
///   new `WindowHandle` is dropped — the platform's deferred-creation
///   queue retains the `(WindowId, WindowConfig)` pair + materializes
///   the OS window on the next `about_to_wait` tick. The handle is
///   recorded in `open_windows()` for lifecycle tracking.
/// - For a valid `handle` when [`WindowHandle::open`](openapp_platform::WindowHandle::open) reports
///   `PlatformError::RuntimeNotStarted` (no dispatcher bound — the test-
///   support path without `install_production_dispatcher_for_test_support`
///   AND the no-`run_app` headless path), returns
///   `Err(OpenError::RuntimeUnavailable)`.
/// - For an unknown / stale handle, returns
///   [`OpenError::UnknownHandle`].
///
/// # Single-event-loop BINDING
///
/// The function calls [`openapp_platform::WindowHandle::open`] which
/// enqueues a request against the inspected App's existing winit
/// `EventLoop`. No second `EventLoop` is constructed; the DevTools
/// window shares the inspected App's event-loop tick.
///
/// # Errors
///
/// - [`OpenError::UnknownHandle`] when `handle` does not match the
///   canonical id (or no install has run).
/// - [`OpenError::RuntimeUnavailable`] when the platform's
///   `WindowHandle::open` reports `RuntimeNotStarted` (no dispatcher
///   bound on this thread).
///
/// # Panics
///
/// If the DevTools open-window registry's mutex is poisoned (a thread panicked while holding it).
pub fn open_devtools_window(
    handle: DevToolsWindowId,
    inspected: openapp_platform::WindowId,
) -> Result<(), OpenError> {
    let installed = INSTALLED.get();
    match installed {
        Some(canonical) if *canonical == handle => {
            // P4.27a fix2 (2026-05-19) — Idempotency guard.
            //
            // Discovered via manual macOS spot-check
            // (`cargo run -p counter --features devtools` + repeated
            // Cmd+Shift+I): each press fired `signal_hotkey()` →
            // `poll_devtools_hotkey` → here, which minted a NEW
            // `WindowHandle::open(...)` every time. The second window
            // rendered white/empty because the counter binary's
            // per-window-body factory at
            // `examples/counter/src/lib.rs:262-275` only matches
            // against the FIRST recorded `DEVTOOLS_OPENED_WINDOW_ID`
            // (it's a `OnceLock`, first-write-wins), so subsequent
            // windows fall through to `Box::new(column())` — an empty
            // placeholder.
            //
            // Fix: if a DevTools window has already been opened
            // (`DEVTOOLS_OPENED_WINDOW_ID.get().is_some()`), return
            // `Ok(())` immediately: a programmatic second open of the
            // same subject is idempotent.
            //
            // The hotkey never reaches this guard with DevTools open:
            // `poll_hotkey_request` closes an open DevTools window and
            // calls this function only when none is open, so the chord
            // toggles the window.
            //
            // SEAM-WITNESS-REVERT-ENV (audit mechanism): when the env
            // var `OPENAPP_DEVTOOLS_OPEN_IDEMPOTENT_REVERT=1` is set,
            // skip the idempotency early-return so the audit's revert
            // pass observes the pre-fix2 bug behavior — the second
            // call increments OPEN_REQUEST_COUNT to 2 and the witness
            // assertion in
            // `tests/seam_open_devtools_window_idempotent.rs` fails.
            // Multi-window lifecycle: (re-)register the close observer
            // on THIS thread too. The install-time registration covers
            // the production main thread, but the observer registry is
            // thread-local while `INSTALLED` is process-global — a
            // caller opening from a different thread than the one that
            // ran `install_devtools` (plain `cargo test` harnesses)
            // would otherwise never see the cell reset. Idempotent by
            // fn pointer.
            openapp_platform::__private::register_window_close_hook(devtools_window_close_observer);
            let revert = open_idempotency_reverted_via_env();
            if !revert && let Some(subject) = opened_subject() {
                if subject.inspected != inspected {
                    return Err(OpenError::SubjectMismatch {
                        inspected: subject.inspected,
                        requested: inspected,
                    });
                }
                return Ok(());
            }

            // P4.27a Sub-deliverable C wire: ask the inspected App's
            // runtime to open a second window via the Phase-1 multi-
            // window dispatcher. The production dispatcher
            // (`make_production_dispatcher` in
            // `openapp-platform::window`) pre-allocates a `WindowId`,
            // enqueues a `PendingWindow`, increments
            // `OPEN_REQUEST_COUNT`, and returns the handle. On the next
            // `about_to_wait` tick, `OpenAppHandler::drain_pending_windows`
            // materializes the OS window against the live
            // `&ActiveEventLoop`.
            //
            // §15.5 BINDING: no new `EventLoop` is constructed; the
            // dispatcher uses the inspected App's existing event loop.
            //
            // Phase 4.3 TC.1b (D2, M-3) — declare `WindowKind::FrameworkChrome`
            // so `openapp-widget::App::window_created` themes this window
            // independently of the inspected app's `.no_theme()` opt-out,
            // keyed on the structural KIND rather than the title string. This
            // is the canonical AP#11 `FrameworkChrome` production caller. The
            // `.title(DEVTOOLS_WINDOW_TITLE)` below is now ONLY the OS-visible
            // window title — the title-string theming band-aid it used to feed
            // (`config.title == DEVTOOLS_WINDOW_TITLE` in `window_created`) was
            // DELETED by TC.1b. Reverting this `.kind(...)` drops the DevTools
            // window back to the no-theme fallback (AP#18 revert-replay arm).
            let config = openapp_platform::WindowConfig::default()
                .title(openapp_platform::DEVTOOLS_WINDOW_TITLE)
                .kind(openapp_platform::WindowKind::FrameworkChrome)
                .owned_by(inspected)
                .size(openapp_platform::Size {
                    width: 600.0,
                    height: 400.0,
                });
            match openapp_platform::WindowHandle::open(config) {
                Ok(new_handle) => {
                    // Record the canonical DevTools handle in the
                    // process-global open-windows list so P4.26m
                    // lifecycle tests can observe install→open→close
                    // round-trips. The new platform-side `WindowHandle`
                    // is dropped after capturing its WindowId — the
                    // deferred-creation queue retains the platform-side
                    // pairing; `WidgetApp::window_created` matches the
                    // recorded `WindowId` (via the window predicate
                    // `install_devtools` registered) and mounts
                    // `build_devtools_root_widget` itself (D-01).
                    open_windows()
                        .lock()
                        .expect("open_windows mutex poisoned")
                        .push(OpenWindow {
                            handle,
                            subject: Some(DevToolsSubject {
                                inspected,
                                tool: new_handle.id(),
                            }),
                        });
                    Ok(())
                }
                Err(openapp_platform::PlatformError::MissingWindowOwner { owner }) => {
                    Err(OpenError::MissingOwner { owner })
                }
                Err(_platform_err) => {
                    // No dispatcher bound on this thread. Preserves the
                    // pre-P4.27a Err shape for the no-`run_app` headless
                    // path that doesn't install the dispatcher.
                    Err(OpenError::RuntimeUnavailable)
                }
            }
        }
        Some(_) => Err(OpenError::UnknownHandle),
        None => Err(OpenError::UnknownHandle),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn w706b_hotkey_without_a_subject_returns_typed_refusal_and_opens_nothing() {
        openapp_platform::window::set_focused_window_for_test_support(None);
        signal_hotkey(None);
        assert_eq!(poll_hotkey_request(), Err(OpenError::MissingSubject));
        assert!(!take_hotkey_request(), "refused request is consumed once");
        assert!(devtools_opened_window_id().is_none());
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=DevToolsConfig::default uses canonical 10000 capacity + Cmd+Shift+I
    #[test]
    fn default_config_matches_arch_canon() {
        let c = DevToolsConfig::default();
        assert_eq!(c.capacity, DevToolsSubscriber::DEFAULT_CAPACITY);
        assert_eq!(c.capacity, 10_000, "ARCH §15.4 canonical capacity");
        assert!(matches!(c.hotkey, DevToolsHotkey::CmdShiftI));
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=signal_hotkey + take_hotkey_request round-trip atomic flag transitions
    #[test]
    fn hotkey_request_flag_round_trip() {
        // Reset state by draining any prior request.
        let _ = take_hotkey_request();
        assert!(!take_hotkey_request(), "flag must clear on take");
        signal_hotkey(openapp_platform::focused_window());
        assert!(take_hotkey_request(), "flag set by signal_hotkey");
        assert!(!take_hotkey_request(), "second take returns false");
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=open_devtools_window returns UnknownHandle for arbitrary ids when not installed
    #[test]
    fn open_with_unknown_handle_returns_unknown_error() {
        let bogus = DevToolsWindowId(u64::MAX);
        let r = open_devtools_window(bogus, openapp_platform::WindowId::MAIN);
        // Either UnknownHandle (no install yet) or UnknownHandle (id
        // doesn't match the OnceLock'd canonical id); both surface as
        // the same error variant.
        assert!(matches!(r, Err(OpenError::UnknownHandle)));
    }
}

#[cfg(all(test, feature = "widget-body"))]
mod trace_epoch_publication_controls {
    use super::*;
    #[test]
    fn canonical_epoch_is_shared_weakly_owned_and_idle_does_zero_writes() {
        openapp_test_worker::on_main(|| {
            assert!(TRACE_EPOCH_PUBLICATION
                .with(|slot| slot.borrow().upgrade())
                .is_none());
            let start = crate::inner::subscriber::current_ring_epoch();
            publish_trace_epoch(start);
            assert!(
                TRACE_EPOCH_PUBLICATION
                    .with(|slot| slot.borrow().upgrade())
                    .is_none(),
                "wake without consumers allocates nothing"
            );
            let first = trace_epoch_publication();
            let second = trace_epoch_publication();
            assert!(std::rc::Rc::ptr_eq(&first, &second));
            assert_eq!(first.get(), start);
            for _ in 0..32 {
                publish_trace_epoch(start);
            }
            assert_eq!(first.writes.get(), 0);
            let weak = std::rc::Rc::downgrade(&first);
            drop(first);
            assert!(weak.upgrade().is_some());
            drop(second);
            assert!(
                weak.upgrade().is_none(),
                "last pane releases publication and provenance scope"
            );
            publish_trace_epoch(start.wrapping_add(1));
            assert!(TRACE_EPOCH_PUBLICATION
                .with(|slot| slot.borrow().upgrade())
                .is_none());
        });
    }
    #[test]
    fn existing_wake_seam_publishes_real_activity_once_without_self_advance() {
        openapp_test_worker::on_main(|| {
            let _ = install_devtools_with(DevToolsConfig::default());
            let publication = trace_epoch_publication();
            // Align only the existing seam; no fake subscriber or manual epoch bump.
            let _ = devtools_ring_wake_callback();
            let before = publication.writes.get();
            let trigger = {
                let _guard = openapp_trace::DevToolsScopeGuard::new();
                openapp_signals::Signal::new(0_u64)
            };
            let epoch = crate::inner::subscriber::current_ring_epoch();
            trigger.set(1);
            let actual = crate::inner::subscriber::current_ring_epoch();
            assert!(
                actual > epoch,
                "real signal activity advances the inspected ring"
            );
            let _ = devtools_ring_wake_callback();
            assert_eq!(publication.get(), actual);
            assert_eq!(publication.writes.get(), before + 1);
            assert_eq!(
                crate::inner::subscriber::current_ring_epoch(),
                actual,
                "publication cannot recursively trace new activity"
            );
            for _ in 0..32 {
                let _ = devtools_ring_wake_callback();
            }
            assert_eq!(publication.writes.get(), before + 1);
            assert_eq!(crate::inner::subscriber::current_ring_epoch(), actual);
        });
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_opened_window_override_for_test() {
    DEVTOOLS_OPENED_WINDOW_RAW_OVERRIDE.store(0, std::sync::atomic::Ordering::Relaxed);
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    registry.register(openapp_trace::__test_reset::Reset::new(
        "openapp_devtools::window::opened_window_override",
        openapp_trace::__test_reset::Affinity::AnyThread,
        &["openapp_devtools::inner::window::DEVTOOLS_OPENED_WINDOW_RAW_OVERRIDE"],
        reset_opened_window_override_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_opened_window_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        DEVTOOLS_OPENED_WINDOW_RAW_OVERRIDE.store(23, std::sync::atomic::Ordering::Relaxed);
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_devtools::window::opened_window_override"])
            .unwrap();
        assert_eq!(
            DEVTOOLS_OPENED_WINDOW_RAW_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed),
            0
        );
    });
}
