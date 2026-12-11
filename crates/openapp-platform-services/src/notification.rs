//! Desktop-notification service: the [`NotificationService`] trait, the
//! request/result values ([`Notification`], [`NotificationAction`],
//! [`NotificationActionEvent`], [`NotificationId`]), the [`PermissionState`] /
//! [`NotificationSound`] / [`NotificationIcon`] enums, the test mock and the
//! no-op service.
//!
//! [`crate::PlatformNotificationService`] is native on every launch host:
//! `UNUserNotificationCenter` on macOS, WinRT toasts (with a tray-balloon
//! fallback) on Windows, and freedesktop notifications (or the notification
//! portal inside a sandbox) on Linux.
//!
//! - [`NotificationService::post`] returns `Result<NotificationId,
//!   PlatformError>`: posting can fail on permission-denied / OS rejection,
//!   and an infallible signature would force a silent failure.
//! - [`NotificationService::request_permission`] returns
//!   `impl Future<Output = PermissionState>`.
//! - [`NotificationService::action_signal`] returns a read-only
//!   `ReadSignal<Option<NotificationActionEvent>>` — the action-button-clicked
//!   stream as a latest-value slot (`None` = no action observed); the host
//!   keeps the write side.
//!
//! # dyn-compatibility
//!
//! [`NotificationService::request_permission`] returning `impl Future` makes
//! `NotificationService` **NOT** dyn-compatible. This is intentional:
//! consumers hold a **concrete** [`crate::PlatformNotificationService`], as
//! `PowerService` / `LocaleSource` consumers do — the trait is the
//! per-platform contract, not a `Box<dyn>` boundary.
//!
//! # Signal shape
//!
//! Every host delivers notification responses on (or forwards them to) the
//! main thread, so a main-thread `Signal` is the right shape with no
//! channel-poll seam. Every struct/enum below derives `Clone + Debug`, the
//! `Signal<T>` bounds.
//!
//! # `#[non_exhaustive]` + constructor ergonomics
//!
//! Every request/result struct is `#[non_exhaustive]` (a new field is
//! non-breaking); [`NotificationId`] is the one carve-out — an opaque
//! tuple-newtype whose internal repr stays non-breaking without the attribute.
//! The enums are exhaustive: a new variant is a compile error in
//! the app's `match`, never a silent wildcard arm.
//! `#[non_exhaustive]` bars cross-crate struct-literal construction, so each type
//! ships a constructor surface ([`Notification::new`] + `with_*` builder setters;
//! [`NotificationAction::new`]; [`NotificationActionEvent::new`];
//! [`NotificationId::new`] + [`NotificationId::as_str`]).

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::str::FromStr;

use openapp_platform::PlatformError;
use openapp_signals::{ReadSignal, Signal};

// `MockNotificationService` (card p5ps-04) uses interior-mutable spy buffers
// (`Rc<RefCell<Vec<_>>>`) for the post/cancel call log + a `Cell<u64>` monotonic
// id counter; gate the imports so the non-test build does not pull unused names.
#[cfg(any(test, feature = "__test-support"))]
use std::cell::{Cell, RefCell};

#[cfg(any(test, feature = "__test-support"))]
use std::rc::Rc;

// ─────────────────────────────────────────────────────────────────────
// NotificationService trait
// ─────────────────────────────────────────────────────────────────────

/// Cross-platform desktop-notification service.
///
/// Implementations follow the platform service boundary:
///
/// - `MockNotificationService` (`#[cfg(any(test, feature = "__test-support"))]`)
///   — test-driven post/cancel `Vec` spies + a `trigger_action`
///   that drives [`Self::action_signal`].
/// - `MacosNotificationService` (macOS production impl) — the
///   `UNUserNotificationCenter` post/cancel + the
///   `UNUserNotificationCenterDelegate` → `Signal::set` action bridge + the
///   `requestAuthorizationWithOptions:` block2 → `impl Future` permission bridge.
/// - Windows selects foreground WinRT toasts with an owner dispatcher and
///   installer-provisioned identity, plus a representable owned tray-balloon
///   fallback. Permission resolves immediately for the effective route:
///   an existing owned tray is `Granted`; otherwise rich delivery reports
///   its native setting, or `Unavailable` when its prerequisites are absent.
///   Only rich toast callbacks deliver identifiable action events.
/// - Linux posts freedesktop notifications, through the notification portal
///   inside a sandbox.
/// - [`NoopNotificationService`] remains the explicit unsupported fallback.
///
/// [`crate::PlatformNotificationService`] selects the native backend on each supported host.
///
/// # dyn-compatibility
///
/// [`Self::request_permission`]'s RPITIT `impl Future` return makes this trait
/// **NOT** dyn-compatible (intentionally). Consumers hold the
/// concrete [`crate::PlatformNotificationService`], not `Box<dyn NotificationService>`.
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait NotificationService: crate::service_sealed::Sealed + 'static {
    /// Post a notification. Returns its [`NotificationId`] on success.
    ///
    /// Fallible: posting can fail on permission-denied / OS rejection, and an
    /// infallible signature would force a silent failure.
    /// Action ids must be non-empty and unique, and action titles non-empty.
    /// Unsupported actions and backend capacity overflows return an error; actions are never silently dropped.
    fn post(&self, notification: Notification) -> Result<NotificationId, PlatformError>;

    /// Cancel a previously-posted notification (pending or delivered).
    fn cancel(&self, id: NotificationId);

    /// Request the OS notification-authorization permission.
    ///
    /// Returns an `impl Future` (which is why the trait is not
    /// dyn-compatible). The macOS impl bridges `UNUserNotificationCenter
    /// requestAuthorizationWithOptions:` (callback-based) into the returned
    /// future via the runtime's async seam.
    fn request_permission(&self) -> impl Future<Output = PermissionState>;

    /// The action-button-clicked stream, read-only: the host writes it when
    /// the user clicks a notification action, an app observes it. A
    /// latest-value slot, `None` = no action observed yet; a subscriber reads
    /// the `Some(_)` inside its `effect()`.
    fn action_signal(&self) -> ReadSignal<Option<NotificationActionEvent>>;

    /// The backend-identity discriminant: which backend this service is (e.g.
    /// `ServiceBackendKind::MacosNotification`).
    fn backend_kind(&self) -> crate::ServiceBackendKind;
}

// ─────────────────────────────────────────────────────────────────────
// Rich `#[non_exhaustive]` structs (D3 :247-257, PS.md :68-76)
// ─────────────────────────────────────────────────────────────────────

/// A desktop notification to post.
///
/// `#[non_exhaustive]`: construct via [`Notification::new`] + the `with_*`
/// builder setters, not a struct literal (cross-crate literal construction is
/// barred by the attribute).
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct Notification {
    /// The notification title (the bold first line in the OS banner).
    pub title: String,
    /// Optional body text (the secondary line). `None` = title-only.
    pub body: Option<String>,
    /// Optional icon source. `None` = the OS / app default icon.
    pub icon: Option<NotificationIcon>,
    /// Action buttons. The surface stores the full list; shared admission
    /// rejects invalid ids/titles and counts unsupported by the active backend.
    pub actions: Vec<NotificationAction>,
    /// The sound played when the notification is delivered.
    pub sound: NotificationSound,
    /// Optional category identifier (groups notifications + registers the
    /// action set with the OS on macOS).
    pub category: Option<String>,
    /// Arbitrary string key/value metadata echoed back in
    /// [`NotificationActionEvent::user_info`] when an action is clicked.
    pub user_info: HashMap<String, String>,
}

impl Notification {
    /// Construct a notification with the given `title` and everything else at its
    /// default (`body: None`, `icon: None`, `actions: vec![]`, `sound:
    /// NotificationSound::Default`, `category: None`, `user_info: {}`).
    ///
    /// This is the constructor surface that makes the `#[non_exhaustive]`
    /// [`Notification`] cross-crate-constructable; chain the `with_*` setters
    /// to fill the optional fields (mirrors the `StatusItemSpec` builder shape).
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: None,
            icon: None,
            actions: Vec::new(),
            sound: NotificationSound::Default,
            category: None,
            user_info: HashMap::new(),
        }
    }

    /// Set the body text (the secondary line). Builder setter.
    pub fn with_body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Set the icon source. Builder setter.
    pub fn with_icon(mut self, icon: NotificationIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Append an action button. Builder setter — call repeatedly to add several
    /// (on macOS, posting more than 3 actions is refused with
    /// `PlatformError::Unsupported { capability: "notification-action-count", .. }`).
    pub fn with_action(mut self, action: NotificationAction) -> Self {
        self.actions.push(action);
        self
    }

    /// Set the delivery sound. Builder setter.
    pub fn with_sound(mut self, sound: NotificationSound) -> Self {
        self.sound = sound;
        self
    }

    /// Set the category identifier. Builder setter.
    pub fn with_category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }

    /// Insert a single `user_info` key/value entry. Builder setter — call
    /// repeatedly to add several. The map is echoed back in
    /// [`NotificationActionEvent::user_info`].
    pub fn with_user_info(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.user_info.insert(key.into(), value.into());
        self
    }
}

/// An action button on a notification.
///
/// `#[non_exhaustive]`: construct via [`NotificationAction::new`].
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct NotificationAction {
    /// Stable identifier reported as [`NotificationActionEvent::action_id`] when
    /// this button is clicked.
    pub id: String,
    /// User-visible button label.
    pub title: String,
}

impl NotificationAction {
    /// Construct an action button from its stable `id` + user-visible `title`.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
        }
    }
}

/// The payload of [`NotificationService::action_signal`]: which action the
/// user clicked on which notification, with the notification's `user_info`
/// echoed back.
///
/// `#[non_exhaustive]`: construct via [`NotificationActionEvent::new`].
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct NotificationActionEvent {
    /// The id of the notification whose action was clicked.
    pub id: NotificationId,
    /// The [`NotificationAction::id`] of the clicked button.
    pub action_id: String,
    /// The clicked notification's [`Notification::user_info`], echoed back.
    pub user_info: HashMap<String, String>,
}

impl NotificationActionEvent {
    /// Construct an action event from the source notification `id`, the clicked
    /// `action_id`, and the echoed-back `user_info` map.
    pub fn new(
        id: NotificationId,
        action_id: impl Into<String>,
        user_info: HashMap<String, String>,
    ) -> Self {
        Self {
            id,
            action_id: action_id.into(),
            user_info,
        }
    }

    /// Read the [`user_info`](Self::user_info) value under `key` as a `T`.
    ///
    /// The map is untrusted input: the user can click a notification an older
    /// version of the app posted, carrying keys or values the current code
    /// does not expect. A missing key is [`NotificationParseError::Missing`];
    /// a value `T::from_str` refuses is [`NotificationParseError::Invalid`],
    /// whose `reason` is the `T::Err` message. Nothing here panics.
    ///
    /// ```
    /// # use std::collections::HashMap;
    /// # use openapp_platform_services::{NotificationActionEvent, NotificationId, NotificationParseError};
    /// let event = NotificationActionEvent::new(
    ///     NotificationId::new("reminder"),
    ///     "open",
    ///     HashMap::from([("ticket".to_owned(), "42".to_owned())]),
    /// );
    /// assert_eq!(event.user_info_get::<u32>("ticket"), Ok(42));
    /// assert!(matches!(
    ///     event.user_info_get::<u32>("customer"),
    ///     Err(NotificationParseError::Missing { .. })
    /// ));
    /// ```
    pub fn user_info_get<T>(&self, key: &str) -> Result<T, NotificationParseError>
    where
        T: FromStr,
        T::Err: fmt::Display,
    {
        let value = self
            .user_info
            .get(key)
            .ok_or_else(|| NotificationParseError::Missing {
                key: key.to_owned(),
            })?;
        value
            .parse::<T>()
            .map_err(|error| NotificationParseError::Invalid {
                key: key.to_owned(),
                value: value.clone(),
                reason: error.to_string(),
            })
    }
}

/// Why [`NotificationActionEvent::user_info_get`] could not read a value from
/// a clicked notification's `user_info`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationParseError {
    /// The `user_info` has no entry under `key`.
    Missing {
        /// The key that was asked for.
        key: String,
    },
    /// The entry under `key` does not parse as the requested type.
    Invalid {
        /// The key that was asked for.
        key: String,
        /// The value found under `key`.
        value: String,
        /// Why the value does not parse (the requested type's parse error).
        reason: String,
    },
}

impl fmt::Display for NotificationParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { key } => write!(f, "notification user_info has no {key:?} entry"),
            Self::Invalid { key, value, reason } => write!(
                f,
                "notification user_info {key:?} holds {value:?}, which does not parse: {reason}"
            ),
        }
    }
}

impl std::error::Error for NotificationParseError {}

/// Opaque id for a posted notification (an OS id / uuid string newtype).
///
/// Stays an opaque tuple-newtype (no `#[non_exhaustive]` needed) so its
/// internal repr is non-breaking; construct via [`NotificationId::new`] and
/// read the inner string via [`NotificationId::as_str`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NotificationId(String);

impl NotificationId {
    /// Wrap an OS id / uuid string into a [`NotificationId`].
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the inner id string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// ─────────────────────────────────────────────────────────────────────
// Enums (exhaustive, API policy 1)
// ─────────────────────────────────────────────────────────────────────

/// OS notification-authorization state.
///
/// Exhaustive (API policy 1): the framework hands this state to the app to
/// match, so a later variant is a compile error in that `match`, never a
/// silent wildcard arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionState {
    /// The user has granted notification authorization.
    Granted,
    /// The user has denied notification authorization.
    Denied,
    /// The user has not yet been asked (the initial macOS state).
    NotDetermined,
    /// Authorization cannot be asked in this process at all — e.g. an
    /// UNBUNDLED macOS process, where UserNotifications refuses to run. Not
    /// `Denied`: nothing was ever asked, so there is no setting to change;
    /// `reason` names the cause and the fix.
    Unavailable {
        /// Why, and what makes it available.
        reason: &'static str,
    },
}

/// The sound a notification plays when the OS presents it.
///
/// Exhaustive: an app matches it directly. `Named` carries the name of a
/// system or app sound file: macOS resolves it at delivery and plays the
/// default sound for a name with no file; Windows toasts have no named
/// sounds, so a `Named` notification is refused there with an unsupported
/// error. An app that wants silence passes `None`, never an empty name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationSound {
    /// The OS default notification sound.
    Default,
    /// Silent — no sound on delivery.
    None,
    /// A named system / app sound file.
    Named(String),
}

/// Where a notification's icon comes from.
///
/// Exhaustive: an app matches it directly. The host's notification service
/// reads the icon when the notification is posted: macOS attaches it to the
/// request (a system template by name, bytes as an image attachment);
/// Windows toasts carry no custom icon, so a notification with one is
/// refused there with an unsupported error. Without an icon the OS shows
/// the app's own.
#[derive(Clone, Debug)]
pub enum NotificationIcon {
    /// A named system / template image (e.g. an SF Symbol name on macOS).
    SystemTemplate(String),
    /// Raw image bytes (PNG / etc.).
    Bytes(Vec<u8>),
}

// ─────────────────────────────────────────────────────────────────────
// MockNotificationService (__test-support gated, card p5ps-04)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`NotificationService`] trait.
///
/// The CI-testable member of the Notification trio (with [`NoopNotificationService`]
/// and `MacosNotificationService`). It is the ONLY
/// notification surface that runs in CI — the macOS `UNUserNotificationCenter` impl
/// is manual-only. Its shape mirrors `MockPowerService`
/// (`crate::power`) / `MockLocaleSource` (`crate::locale`) with two additions the
/// discrete-event + spy semantics need:
///
/// 1. **Post/cancel spies.** Every
///    [`NotificationService::post`] / [`NotificationService::cancel`] call is
///    recorded **in call order** so an ordered-sequence
///    assertion reads PRODUCTION state, not a return value: the `posts` spy pushes
///    the full [`Notification`] struct; the `cancelled` spy pushes the
///    [`NotificationId`]. Read them back via [`Self::posted`] / [`Self::cancelled_ids`]
///    (read-only snapshots of the spy buffers the trait methods mutate).
/// 2. **The action `Signal` + [`Self::trigger_action`] driver.** The discrete
///    action-button-clicked stream is `Signal<Option<NotificationActionEvent>>` (a
///    latest-value slot, seeded `None` = no action yet); `trigger_action` calls
///    `Signal::set(Some(event))` (mirroring `MockPowerService::trigger` /
///    `MockLocaleSource::trigger`) and writes the event **verbatim** so a subscribed
///    effect observes the EXACT event.
///
/// # Why `Rc<RefCell<Vec<_>>>` for the spies (not `Cell`)
///
/// The recorded payloads are non-`Copy` owned structs ([`Notification`] /
/// [`NotificationId`]), so a `Cell` cannot hold them; the witness clones the buffer
/// out for assertion. `RefCell` gives interior mutation through the `&self` trait
/// methods, and `Rc` lets a test hold a second handle to the same spy — together the
/// right shape. The band-aid-immune observable is that mutated buffer, read
/// through the public [`Self::posted`] / [`Self::cancelled_ids`] views — never a
/// `post` / `cancel` return value.
///
/// # Test-support visibility gate
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]` (the canonical
/// `__test-support` exemption). The mock is not part of the stable user-facing
/// surface.
///
/// # Scope binding
///
/// [`Self::new`] allocates the inner `Signal<Option<NotificationActionEvent>>` via
/// `Signal::new(None)`, which auto-resolves to the currently-active `SignalScope`
/// (or the per-thread default scope when none is active) — see
/// `crates/openapp-signals/src/signal.rs` for the auto-scope rule. The seed is
/// `None` (not a value) because no action has fired at construction.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockNotificationService {
    /// Post spy: every [`NotificationService::post`] pushes the full
    /// [`Notification`] here **in call order**. `Rc<RefCell<…>>` because the
    /// payload is a non-`Copy` owned struct and the witness clones the buffer out
    /// for assertion (read via [`Self::posted`]).
    posts: Rc<RefCell<Vec<Notification>>>,
    /// Cancel spy: every [`NotificationService::cancel`] pushes the
    /// [`NotificationId`] here **in call order** (read via [`Self::cancelled_ids`]).
    cancelled: Rc<RefCell<Vec<NotificationId>>>,
    /// Backing action signal. `trigger_action` writes THIS signal and
    /// [`NotificationService::action_signal`] returns THIS signal, so the
    /// mock→signal seam observes the write inside a subscribed effect. `Signal<T>`
    /// is `Copy`, so storing by value is the right shape — no `RefCell` indirection.
    action: Signal<Option<NotificationActionEvent>>,
    /// Monotonic id counter so each [`NotificationService::post`] returns a
    /// deterministic, distinct [`NotificationId`] (`"mock-0"`, `"mock-1"`, …). The
    /// witness captures the id `post(B)` returned to feed `cancel`.
    next_id: Cell<u64>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockNotificationService {
    /// Constructs a new mock with empty post/cancel spies and the action signal
    /// seeded to `None` (no action observed yet).
    ///
    /// The inner `Signal<Option<NotificationActionEvent>>` is allocated via
    /// `Signal::new`, which auto-resolves to the currently-active `SignalScope` (or
    /// the per-thread default scope when none is active).
    pub fn new() -> Self {
        Self {
            posts: Rc::new(RefCell::new(Vec::new())),
            cancelled: Rc::new(RefCell::new(Vec::new())),
            action: Signal::new(None),
            next_id: Cell::new(0),
        }
    }

    /// Drives an action-button-clicked event (the test-driver). Calls
    /// `Signal::set(Some(event))` on the inner action signal — subscribers re-fire
    /// on the next `SignalRuntime::flush()` per the write-now / observe-next-frame
    /// contract.
    ///
    /// The event is written **verbatim** (no mutation) so a subscribed effect
    /// observes the EXACT event — mirrors `MockPowerService::trigger` /
    /// `MockLocaleSource::trigger`.
    pub fn trigger_action(&self, event: NotificationActionEvent) {
        self.action.set(Some(event));
    }

    /// Read-only snapshot of the recorded [`NotificationService::post`] calls, in
    /// call order. The band-aid-immune observable for the CRATES.md Test #1
    /// ordered-sequence assertion — a view of the PRODUCTION spy buffer `post`
    /// mutates, NOT a return value.
    pub fn posted(&self) -> Vec<Notification> {
        self.posts.borrow().clone()
    }

    /// Read-only snapshot of the recorded [`NotificationService::cancel`] calls, in
    /// call order. A view of the PRODUCTION spy buffer `cancel` mutates.
    pub fn cancelled_ids(&self) -> Vec<NotificationId> {
        self.cancelled.borrow().clone()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockNotificationService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockNotificationService {}
#[cfg(any(test, feature = "__test-support"))]
impl NotificationService for MockNotificationService {
    fn post(&self, notification: Notification) -> Result<NotificationId, PlatformError> {
        crate::notification::validate_actions(&notification, usize::MAX, "mock")?;
        // Deterministic monotonic test id (`"mock-0"`, `"mock-1"`, …).
        let n = self.next_id.get();
        self.next_id.set(n + 1);
        let id = NotificationId::new(format!("mock-{n}"));
        // Spy push, in call order — the band-aid-immune AP#15 observable.
        self.posts.borrow_mut().push(notification);
        // The mock post always succeeds (no OS to reject it).
        Ok(id)
    }

    fn cancel(&self, id: NotificationId) {
        // Spy push, in call order.
        self.cancelled.borrow_mut().push(id);
    }

    fn request_permission(&self) -> impl Future<Output = PermissionState> {
        // The mock resolves IMMEDIATELY — no OS prompt, no block2 bridge (that is
        // the macOS p5ps-06 concern). A ready future returning `Granted` (the mock
        // is always-authorized so post-path tests are not gated on permission).
        std::future::ready(PermissionState::Granted)
    }

    fn action_signal(&self) -> ReadSignal<Option<NotificationActionEvent>> {
        // THE signal `trigger_action` writes, handed out read-only.
        self.action.read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopNotificationService (explicit unsupported fallback, D5)
// ─────────────────────────────────────────────────────────────────────

/// No-op [`NotificationService`] — the explicit unsupported fallback.
///
/// Always exported (like [`crate::NoopPowerService`] / [`crate::NoopLocaleSource`]).
/// [`Self::post`] returns `Err(PlatformError::Unsupported { capability:
/// "notification", backend: "noop" })` rather than silently failing;
/// [`Self::cancel`] is inert; [`Self::request_permission`] resolves to
/// [`PermissionState::NotDetermined`] (no platform to ask); [`Self::action_signal`]
/// is pinned to `None` forever (no OS observer to write it).
///
/// [`crate::PlatformNotificationService`] selects the native macOS, Windows or
/// Linux implementation, and this fallback on other hosts.
pub struct NoopNotificationService {
    /// Pinned-to-`None` action slot; constructed once, never written. `Signal<T>`
    /// is `Clone`, so [`Self::action_signal`] returns a co-owning clone.
    action: Signal<Option<NotificationActionEvent>>,
}

impl NoopNotificationService {
    /// Construct a new no-op service. Initializes the inner action signal to
    /// `None` under the currently-active `SignalScope`.
    pub fn new() -> Self {
        Self {
            action: Signal::new(None),
        }
    }
}

impl Default for NoopNotificationService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopNotificationService {}
impl NotificationService for NoopNotificationService {
    fn post(&self, _notification: Notification) -> Result<NotificationId, PlatformError> {
        // D5 + D4: a capability with no non-macOS impl returns `Unsupported`
        // rather than silently failing (reuses the existing `PlatformError`
        // variant — no one-crate-up variant is required by this card, §3.4).
        Err(PlatformError::Unsupported {
            capability: "notification",
            backend: "noop",
        })
    }

    fn cancel(&self, _id: NotificationId) {
        // Inert — there is nothing posted to cancel on the noop backend.
    }

    fn request_permission(&self) -> impl Future<Output = PermissionState> {
        // No platform → `NotDetermined`. A ready future (no await point).
        std::future::ready(PermissionState::NotDetermined)
    }

    fn action_signal(&self) -> ReadSignal<Option<NotificationActionEvent>> {
        // Pinned to `None` forever — the noop backend has no OS observer to
        // write it.
        self.action.read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

/// Pure bounded payload for the Windows balloon floor.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct WindowsBalloonPayload {
    pub(crate) title: [u16; 64],
    pub(crate) body: [u16; 256],
    pub(crate) silent: bool,
}
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn windows_balloon_payload(
    notification: &Notification,
) -> Result<WindowsBalloonPayload, PlatformError> {
    let unsupported = |capability| PlatformError::Unsupported {
        capability,
        backend: "windows-balloon-floor",
    };
    validate_actions(notification, NO_ACTIONS, "windows-balloon-floor")?;
    if notification.icon.is_some() {
        return Err(unsupported("notification-icon"));
    }
    if notification.category.is_some() {
        return Err(unsupported("notification-category"));
    }
    if !notification.user_info.is_empty() {
        return Err(unsupported("notification-metadata"));
    }
    let silent = match notification.sound {
        NotificationSound::None => true,
        NotificationSound::Default => false,
        _ => return Err(unsupported("notification-named-sound")),
    };
    let title = crate::tray_decode::fill_wide(&notification.title);
    let mut body = crate::tray_decode::fill_wide(notification.body.as_deref().unwrap_or(""));
    // Shell NIF_INFO with empty body removes a balloon. A title-only request
    // must remain a notification, so use its title for the body instead.
    if body[0] == 0 {
        body = crate::tray_decode::fill_wide(&notification.title);
    }
    if body[0] == 0 {
        return Err(unsupported("notification-empty"));
    }
    Ok(WindowsBalloonPayload {
        title,
        body,
        silent,
    })
}
/// Observe the exact native notification text/flags without showing a banner.
#[cfg(any(test, feature = "__test-support"))]
pub fn windows_balloon_payload_for_test(
    notification: &Notification,
) -> Result<(Vec<u16>, Vec<u16>, bool), PlatformError> {
    let payload = windows_balloon_payload(notification)?;
    Ok((payload.title.into(), payload.body.into(), payload.silent))
}

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use crate::windows_toast_policy::{
    toast_activation_for_test, toast_callback_boundary_for_test, toast_dispatch_for_test,
    toast_xml_for_test, ToastActionLedgerForTest,
};

/// One policy before native dispatch: unsupported actions fail, never disappear.
pub(crate) fn validate_actions(
    notification: &Notification,
    limit: usize,
    backend: &'static str,
) -> Result<(), PlatformError> {
    let fail = |capability| PlatformError::Unsupported {
        capability,
        backend,
    };
    if notification.actions.len() > limit {
        return Err(fail("notification-action-count"));
    }
    let mut ids = std::collections::HashSet::new();
    for action in &notification.actions {
        if action.id.is_empty() || action.title.is_empty() || !ids.insert(&action.id) {
            return Err(fail("notification-action-id"));
        }
    }
    Ok(())
}
/// Native action capacities are data, independent of the validation rule.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const MACOS_ACTION_LIMIT: usize = 3;
#[cfg(any(windows, test, feature = "__test-support"))]
pub(crate) const WINDOWS_ACTION_LIMIT: usize = 5;
pub(crate) const NO_ACTIONS: usize = 0;
