//! macOS production [`NotificationService`] real implementation — the
//! **post + cancel** half PLUS the
//! **inbound action delegate** + the **async permission `impl Future` bridge**.
//!
//! This module bridges Rust → UserNotifications (`objc2-user-notifications 0.2`)
//! for the **outbound** notification path: a [`Notification`] is assembled into a
//! `UNMutableNotificationContent`, its (validated ≤3) action set is registered as a
//! `UNNotificationCategory`, a `UNNotificationRequest` is built, and the request
//! is handed to `addNotificationRequest:withCompletionHandler:`. [`cancel`] pulls
//! a posted notification from BOTH the pending and delivered queues.
//!
//! # The reactive + permission halves (this file's other two surfaces)
//!
//! 1. **The inbound action-response delegate.** `ResponseDelegate` is a
//!    `declare_class!` `NSObject`/`MainThreadOnly` subclass carrying the
//!    `Signal<Option<NotificationActionEvent>>` in its `Ivars`. It conforms to the
//!    `UNUserNotificationCenterDelegate` protocol, implementing
//!    `userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:`:
//!    when the user taps an action button, AppKit dispatches it on the MAIN thread;
//!    the method builds a [`NotificationActionEvent`] from the `UNNotificationResponse`,
//!    `Signal::set`s the inner signal, and **then invokes the completion block**
//!    (forgetting it hangs dismissal). It is
//!    installed via `UNUserNotificationCenter::setDelegate:` in
//!    the service's main-thread constructor (`MacosNotificationService::new`). This is the EXACT
//!    `SleepObserver` shape (`macos/power.rs:88-167`) with the heavier
//!    protocol-method signature. [`action_signal`] returns that inner signal (the
//!    same body shape as `PowerService::state_signal`).
//!
//! 2. **The permission `impl Future` bridge** — the ONE Notification surface with
//!    no in-crate precedent (power/locale are pure observer→Signal, no future).
//!    [`request_permission`] wraps `requestAuthorizationWithOptions:completionHandler:`.
//!    The OS fires the block2 completion handler ASYNCHRONOUSLY on an arbitrary
//!    thread after the user answers the system prompt; the future must resolve on
//!    the **!Send main thread**. The handler captures only the (Send) `granted:
//!    bool`, marshals it home via [`openapp_async::main_thread_post`] into a
//!    main-thread oneshot (`MainThreadOneshot`), and the returned future polls
//!    that oneshot — resolving at the next
//!    [`openapp_async::drain_main_thread_queue`] (the frame-loop drain).
//!
//! [`post`]: MacosNotificationService::post
//! [`cancel`]: MacosNotificationService::cancel
//! [`request_permission`]: MacosNotificationService::request_permission
//! [`action_signal`]: MacosNotificationService::action_signal
//!
//! # SAFETY
//!
//! Every `unsafe { ... }` block carries a per-block `// SAFETY:` comment naming
//! the contract that makes it sound (Apple-documented behavior, lifetime rules,
//! thread safety), mirroring the discipline established in [`crate::macos::power`]
//! (`macos/power.rs:5-49`) and [`crate::macos::url`] (`macos/url.rs:23-44`).
//!
//! # The `block2` edge
//!
//! `addNotificationRequest:withCompletionHandler:` is
//! `#[cfg(all(feature = "UNNotificationRequest", feature = "block2"))]`-gated and
//! its `completion_handler` arg is typed `Option<&block2::Block<dyn Fn(*mut
//! NSError)>>` (`objc2-user-notifications-0.2.2/src/generated/
//! UNUserNotificationCenter.rs:98-104`). objc2 0.5.2 does NOT re-export `block2`,
//! so naming that `block2::Block` type at the call site requires the `block2`
//! FEATURE on `objc2-user-notifications` **plus a direct `block2` dep edge** — both
//! are declared in `Cargo.toml`. The post path passes a real
//! `block2::RcBlock` that reports an OS rejection (unsafe tests T2);
//! the permission path constructs one over this same edge for `requestAuthorizationWithOptions:completionHandler:` (whose
//! completion arg `&block2::Block<dyn Fn(Bool, *mut NSError)>` is NOT optional) +
//! the delegate's `withCompletionHandler: &block2::Block<dyn Fn()>` arg.
//!
//! # Bridges used (all verified-present in objc2-user-notifications 0.2.2)
//!
//! - `UNUserNotificationCenter::currentNotificationCenter() ->
//!   Retained<UNUserNotificationCenter>` — the Apple-documented process singleton
//!   (`UNUserNotificationCenter.rs:66-67`).
//! - `UNMutableNotificationContent::new()` + `setTitle:` / `setBody:` /
//!   `setCategoryIdentifier:` / `setSound:` (`UNNotificationContent.rs:170-272`).
//! - `UNNotificationAction::actionWithIdentifier:title:options:`
//!   (`UNNotificationAction.rs:64-70`).
//! - `UNNotificationCategory::categoryWithIdentifier:actions:intentIdentifiers:options:`
//!   (`UNNotificationCategory.rs:73-82`).
//! - `UNUserNotificationCenter::setNotificationCategories(&NSSet<…>)`
//!   (`UNUserNotificationCenter.rs:80-82`).
//! - `UNNotificationRequest::requestWithIdentifier:content:trigger:`
//!   (`UNNotificationRequest.rs:39-46`; `None` trigger = immediate delivery).
//! - `UNUserNotificationCenter::addNotificationRequest:withCompletionHandler:`
//!   (`UNUserNotificationCenter.rs:98-104`; block2-gated).
//! - `removePendingNotificationRequestsWithIdentifiers:` (`:113-114`) +
//!   `removeDeliveredNotificationsWithIdentifiers:` (`:129-130`) for `cancel`.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{declare_class, msg_send_id, mutability, ClassType, DeclaredClass};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDictionary, NSError, NSObject, NSObjectProtocol, NSSet, NSString,
    NSURL,
};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationAttachment, UNNotificationCategory,
    UNNotificationCategoryOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSound, UNNotificationTrigger, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use openapp_platform::PlatformError;
use openapp_signals::Signal;

use crate::notification::{
    Notification, NotificationActionEvent, NotificationIcon, NotificationId, NotificationService,
    NotificationSound, PermissionState,
};

// The shared action policy rejects over-long sets before native dispatch.
// macOS admits at most three buttons; it never silently drops excess actions.

// ─────────────────────────────────────────────────────────────────────
// The inbound action-response delegate (card p5ps-06) — mirror SleepObserver
// ─────────────────────────────────────────────────────────────────────

/// Ivars carried by every [`ResponseDelegate`] instance — the
/// `Signal<Option<NotificationActionEvent>>` the delegate callback writes into.
///
/// `RefCell` because `declare_class!`'s selector methods take `&self` (Objective-C
/// `instancemethod` semantics) and `Signal::set` writes through an immutable
/// receiver — the identical rationale as [`crate::macos::power::SleepObserver`]'s
/// `SleepObserverIvars` (`power.rs:84-86`).
pub(crate) struct ResponseDelegateIvars {
    /// The action-event stream written on every real notification-action tap.
    /// This IS the same `Signal` [`MacosNotificationService::action_signal`]
    /// returns, so a subscribed effect observes the write inside its body.
    signal: RefCell<Signal<Option<NotificationActionEvent>>>,
}

declare_class!(
    /// `UNUserNotificationCenterDelegate` for the inbound action-response route.
    /// Subclasses `NSObject`; conforms to the
    /// `UNUserNotificationCenterDelegate` protocol, implementing
    /// `userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:`
    /// which AppKit dispatches on the MAIN thread when the user taps a
    /// notification action button.
    ///
    /// `pub(crate)` (matching `OpenAppMenuActionTarget` / `OpenAppTrayClickTarget`):
    /// [`MacosNotificationService`] holds a `Retained<Self>` in a PRIVATE field, so
    /// the type only needs crate visibility — it is not part of the public surface.
    pub(crate) struct ResponseDelegate;

    // SAFETY:
    // - Superclass `NSObject` has no subclassing requirements.
    // - `MainThreadOnly` matches UserNotifications' documented main-thread
    //   delivery contract for delegate callbacks (the same main-thread-delivery
    //   contract `SleepObserver` relies on for NSWorkspace notifications).
    // - `ResponseDelegate` does NOT implement `Drop`. The
    //   `MacosNotificationService::drop` impl calls `setDelegate:(None)` BEFORE the
    //   `Retained<ResponseDelegate>` releases, so no callback can arrive after the
    //   observer deallocates (the same destructor-ordering discipline as
    //   `MacosPowerService::drop`, `power.rs:293-329`).
    unsafe impl ClassType for ResponseDelegate {
        type Super = objc2_foundation::NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppUNResponseDelegate";
    }

    impl DeclaredClass for ResponseDelegate {
        type Ivars = ResponseDelegateIvars;
    }

    unsafe impl NSObjectProtocol for ResponseDelegate {}

    // SAFETY: `ResponseDelegate` genuinely implements the
    // `UNUserNotificationCenterDelegate` protocol's required selectors below
    // (`userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:`
    // — the only one we need; the other two protocol methods are `#[optional]`,
    // `objc2-user-notifications-0.2.2/src/generated/UNUserNotificationCenter.rs:183-213`).
    // Conforming lets us pass `ProtocolObject::from_ref(&*delegate)` to
    // `setDelegate:`.
    unsafe impl UNUserNotificationCenterDelegate for ResponseDelegate {
        /// `userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:`
        /// — UN dispatches this on the MAIN thread when the user taps a
        /// notification action button (or the default/dismiss action). Reads the
        /// response's notification-request identifier + the clicked
        /// `actionIdentifier` + the content `userInfo`, builds a
        /// [`NotificationActionEvent`], `Signal::set`s it, THEN invokes the
        /// completion block.
        ///
        /// **Invoking the completion block is MANDATORY** (Apple-documented): the
        /// system holds the response dismissal open until the block is called;
        /// forgetting it hangs the notification's dismissal.
        #[method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:)]
        fn did_receive_response(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &block2::Block<dyn Fn()>,
        ) {
            // Build the action event from the real response BEFORE touching the
            // signal, so a panic in extraction (there is none — all reads are
            // infallible accessors) could never leave the completion block
            // un-invoked.
            let event = action_event_from_response(response);

            // The band-aid-immune Signal write: a subscribed effect on
            // `action_signal()` re-fires at the next `SignalRuntime::flush()` and
            // reads `Some(event)` (the write-now / observe-next-frame contract,
            // `power.rs:135`). Reverting this line leaves a consumer's effect cell
            // `None` (the AP#18 delegate-leg revert, card §6).
            self.ivars().signal.borrow().set(Some(event));

            // MANDATORY: invoke the completion block (dismissal contract). The
            // block takes no args (`dyn Fn()`); `call(())` is block2's invoke form.
            completion.call(());
        }
    }
);

impl ResponseDelegate {
    /// Construct a new delegate bound to `signal`. Main-thread only (the class is
    /// `MainThreadOnly`).
    ///
    /// Mirrors [`crate::macos::power::SleepObserver::new`] (`power.rs:155-167`):
    /// `mtm.alloc::<Self>()` → `set_ivars(..)` → `init`.
    fn new(
        signal: Signal<Option<NotificationActionEvent>>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(ResponseDelegateIvars {
            signal: RefCell::new(signal),
        });
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_first_post_installs_the_center_and_its_delegate
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2 construction
        // pattern; the ivars are populated above via `set_ivars`, satisfying the
        // `DeclaredClass::Ivars` contract. The returned `Retained<Self>` carries a
        // +1 retain count; the caller stores it on the service struct.
        unsafe { msg_send_id![super(this), init] }
    }
}

/// Extract a [`NotificationActionEvent`] from a real `UNNotificationResponse`.
///
/// Reads the source notification-request `identifier()` (the [`NotificationId`])
/// and the clicked `actionIdentifier()` (the [`NotificationAction::id`]) — both
/// Apple-documented infallible `NSString` accessors on a live response. These are
/// the load-bearing observables the manual witness asserts (the clicked
/// `action_id` matching the posted button; the `id` matching the posted
/// notification).
///
/// The app-supplied `user_info` the notification was [`post`](MacosNotificationService::post)ed
/// with is echoed back here: [`post`] serializes [`Notification::user_info`]
/// into the `UNMutableNotificationContent.userInfo` dictionary, and this function
/// reads it back off the response's content via [`string_map_from_user_info`]. Only
/// the `NSString → NSString` entries survive the round-trip — the OS injects
/// non-string system keys into `userInfo`, which [`string_map_from_user_info`]
/// filters out (its `is_kind_of::<NSString>()` guard), so the returned map is
/// exactly the app's string metadata, never the OS's internal keys.
///
/// [`post`]: MacosNotificationService::post
/// [`Notification::user_info`]: crate::notification::Notification::user_info
/// [`NotificationAction::id`]: crate::notification::NotificationAction::id
fn action_event_from_response(response: &UNNotificationResponse) -> NotificationActionEvent {
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_delegate_routes_a_response_to_the_action_signal
    // SAFETY: `actionIdentifier()` is an Apple-documented accessor returning a
    // non-null `NSString` (the identifier of the clicked action, or one of the
    // `UNNotificationDefaultActionIdentifier` / `…DismissActionIdentifier`
    // constants); `response` is a live `&UNNotificationResponse` AppKit handed us.
    let action_id_ns: Retained<NSString> = unsafe { response.actionIdentifier() };
    let action_id = action_id_ns.to_string();

    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_delegate_routes_a_response_to_the_action_signal
    // SAFETY: `notification()` returns the live `UNNotification` this response
    // answers; `request()` returns its `UNNotificationRequest`; `identifier()` is
    // the Apple-documented request id (the same string `post` used as the
    // `NotificationId`). All three are infallible accessors on live objects kept
    // alive across each call.
    let request = unsafe { response.notification().request() };
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_delegate_routes_a_response_to_the_action_signal
    // SAFETY: `identifier` is an infallible accessor on the live `request` above, returning a
    // non-null `Retained<NSString>`.
    let id_ns: Retained<NSString> = unsafe { request.identifier() };
    let id = NotificationId::new(id_ns.to_string());

    // A5-03: echo the app-supplied `user_info` back. `content()` is the live
    // `UNNotificationContent` this request carries; `userInfo()` is its
    // Apple-documented (untyped) metadata dictionary — the same one `post` wrote
    // via `setUserInfo:`. Both are infallible accessors on live objects.
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_delegate_routes_a_response_to_the_action_signal
    // SAFETY: `request` is the live request above; `content()` / `userInfo()` are
    // infallible accessors returning non-null Retained objects kept alive for the
    // duration of the `string_map_from_user_info` read below.
    let content = unsafe { request.content() };
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_delegate_routes_a_response_to_the_action_signal
    // SAFETY: `userInfo` is an infallible accessor on the live `content` above, returning a
    // non-null `Retained` dictionary.
    let user_info_ns = unsafe { content.userInfo() };
    let user_info = string_map_from_user_info(&user_info_ns);

    NotificationActionEvent::new(id, action_id, user_info)
}

/// Serialize an app `user_info` map into a UN content `userInfo` dictionary
/// (`NSDictionary<NSString, NSString>`, returned type-erased to the untyped
/// `NSDictionary` that `setUserInfo:` takes) — the post-side half of the
/// `user_info` round-trip. Empty input yields an empty dictionary.
fn user_info_to_nsdictionary(user_info: &HashMap<String, String>) -> Retained<NSDictionary> {
    let mut keys: Vec<Retained<NSString>> = Vec::with_capacity(user_info.len());
    let mut values: Vec<Retained<NSString>> = Vec::with_capacity(user_info.len());
    // Iterate as PAIRS (`HashMap::keys()`/`values()` are not guaranteed to align).
    for (k, v) in user_info {
        keys.push(NSString::from_str(k));
        values.push(NSString::from_str(v));
    }
    let key_refs: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    // `from_id_slice` (values by `Retained`) not `from_slice` (values by `&V`):
    // `NSString`'s mutability is `ImmutableWithMutableSubclass`, which is
    // `IsIdCloneable` but NOT `IsRetainable`, so `from_slice`'s `V: IsRetainable`
    // bound rejects it.
    let typed: Retained<NSDictionary<NSString, NSString>> =
        NSDictionary::from_id_slice(&key_refs, &values);
    // TESTED-BY: openapp-platform-services::macos::notification::tests::user_info_round_trips_string_pairs_through_nsdictionary
    // SAFETY: `NSDictionary`'s generic parameters are Rust-side phantom only — the
    // runtime object is a plain `NSDictionary` regardless — so erasing
    // `<NSString, NSString>` to the default `<AnyObject, AnyObject>` is a no-op cast
    // that preserves the `Retained`'s +1 retain count. The erased type is exactly
    // what `UNMutableNotificationContent::setUserInfo:` accepts.
    unsafe { Retained::cast::<NSDictionary>(typed) }
}

/// Read a UN content `userInfo` dictionary back into an app `user_info` map — the
/// read-side half of the `user_info` round-trip. Keeps ONLY the `NSString → NSString`
/// entries: the OS injects non-string system keys/values into a delivered
/// notification's `userInfo`, and the `is_kind_of::<NSString>()` guard on each
/// key AND value filters those out so the result is exactly the app's string
/// metadata.
fn string_map_from_user_info(dict: &NSDictionary) -> HashMap<String, String> {
    // `to_vecs()` fills the key + value buffers from a SINGLE `getObjects:andKeys:`
    // call, so `keys[i]` corresponds to `values[i]`.
    let (keys, values) = dict.to_vecs();
    let mut out = HashMap::with_capacity(keys.len());
    for (key, value) in keys.iter().zip(values.iter()) {
        if let (Some(k), Some(v)) = (nsstring_value(key), nsstring_value(value)) {
            out.insert(k, v);
        }
    }
    out
}

/// Return an object's contents as a Rust `String` IFF it is an `NSString` (or a
/// subclass), else `None`. The checked-downcast idiom for objc2 0.5 (which has no
/// safe `Retained::downcast`): confirm the dynamic class with `is_kind_of`, then
/// reinterpret.
fn nsstring_value(obj: &AnyObject) -> Option<String> {
    // TESTED-BY: openapp-platform-services::macos::notification::tests::user_info_round_trips_string_pairs_through_nsdictionary
    // SAFETY: every key/value in a Foundation `userInfo` dictionary is a live,
    // NSObject-rooted Foundation object; reinterpreting the reference as `&NSObject`
    // (identical pointer, identical layout) purely to query its dynamic class via
    // the Apple-documented `isKindOfClass:` selector is sound.
    let ns_obj: &NSObject = unsafe { &*(obj as *const AnyObject as *const NSObject) };
    if ns_obj.is_kind_of::<NSString>() {
        // TESTED-BY: openapp-platform-services::macos::notification::tests::user_info_round_trips_string_pairs_through_nsdictionary
        // SAFETY: `is_kind_of::<NSString>()` above confirmed the dynamic class is
        // `NSString` (or a subclass); `NSString` is layout-compatible with
        // `NSObject`, so reinterpreting the reference to read the string is sound.
        let s: &NSString = unsafe { &*(ns_obj as *const NSObject as *const NSString) };
        Some(s.to_string())
    } else {
        None
    }
}

// ─────────────────────────────────────────────────────────────────────
// MainThreadOneshot — the permission `impl Future` bridge slot (card p5ps-06)
// ─────────────────────────────────────────────────────────────────────

/// The shared cell behind a [`MainThreadOneshot`]: the resolved value (once
/// fulfilled) + the future's `Waker` (to schedule its re-poll).
///
/// Held behind `Arc<Mutex<..>>` so the [`OneshotSender`] token is `Send` by
/// construction (no raw pointer, no `unsafe`). In production the off-thread block2
/// completion handler does not touch this directly — it `main_thread_post`s a
/// closure that runs `fulfill` ON the main thread — but the `Mutex` keeps every
/// access sound from any thread regardless.
struct OneshotShared<T> {
    /// The resolved value, written exactly once by `fulfill` on the main thread.
    value: Option<T>,
    /// The future's most-recent `Waker`, stored on `poll` and called by `fulfill`
    /// so the resolved future is re-polled at the next drain.
    waker: Option<Waker>,
}

/// A main-thread oneshot: the bridge between the off-thread block2 completion and
/// the `impl Future` [`MacosNotificationService::request_permission`] returns. NO
/// new channel/oneshot crate — a few lines over `Arc<Mutex<..>>` +
/// [`openapp_async::main_thread_post`].
///
/// The `Arc<Mutex<..>>` cell makes the [`OneshotSender`] token `Send` by
/// construction — no raw pointer, no `unsafe impl Send`, no manual refcount dance —
/// so a token dropped WITHOUT `fulfill` (the OS releasing the block un-invoked)
/// reclaims its share of the cell instead of leaking it.
///
/// - [`Self::sender`] produces the `Send` token whose `fulfill(value)` is the closure
///   body the OS-thread handler `main_thread_post`s home; it runs on the MAIN thread
///   and writes the shared cell + wakes the future.
/// - [`Self::future`] returns the future that polls the shared cell — `Pending`
///   until `fulfill`, then `Ready(value)`. It resolves at the next
///   [`openapp_async::drain_main_thread_queue`] (the frame-loop drain that
///   runs the posted `fulfill`).
struct MainThreadOneshot<T> {
    shared: Arc<Mutex<OneshotShared<T>>>,
}

impl<T> MainThreadOneshot<T> {
    /// Construct a fresh, unfulfilled oneshot.
    fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(OneshotShared {
                value: None,
                waker: None,
            })),
        }
    }

    /// Produce the `Send` marshalling token. Its `fulfill(value)` closure body is
    /// what the off-thread block2 handler `main_thread_post`s home — it runs on the
    /// MAIN thread (inside `drain_main_thread_queue`), fills the shared cell, and
    /// wakes the future.
    ///
    /// The token holds its own `Arc` clone of the shared cell, so it is `Send` (for
    /// `T: Send`) with no raw pointer and no `unsafe`. The clone keeps the cell alive
    /// across the round-trip even if the future is dropped first; dropping the token
    /// — via `fulfill` OR because the OS released the block un-invoked — decrements
    /// the atomic refcount exactly once, with no leak.
    fn sender(&self) -> OneshotSender<T> {
        OneshotSender {
            // An owned `Arc` clone keeps the cell alive across the round-trip even if
            // the future is dropped first. Dropping the token (via `fulfill`, or
            // because the OS released the completion block un-invoked) decrements the
            // atomic refcount exactly once on whatever thread the drop happens — no
            // leak, no `unsafe`.
            shared: Arc::clone(&self.shared),
        }
    }

    /// The future polling this oneshot. Resolves to the fulfilled value on the main
    /// thread at the next drain.
    fn future(self) -> PermissionFuture<T> {
        PermissionFuture {
            shared: self.shared,
        }
    }
}

/// The `Send` marshalling token a [`MainThreadOneshot`] hands to the off-thread
/// block2 completion handler. Its [`Self::fulfill`] runs on the MAIN thread.
struct OneshotSender<T> {
    /// An owned `Arc` clone of the shared cell (see [`MainThreadOneshot::sender`]).
    /// Dropping the token — via [`Self::fulfill`] or because the OS released the
    /// completion block un-invoked — releases this share with one atomic refcount
    /// decrement on whatever thread the drop happens; no leak, no `unsafe`.
    shared: Arc<Mutex<OneshotShared<T>>>,
}

// `OneshotSender<T>` is `Send` automatically when `T: Send`: its only field is an
// `Arc<Mutex<OneshotShared<T>>>`, which is `Send + Sync` for `T: Send`. No
// `unsafe impl Send` is needed — the cross-thread hop into the block2 handler +
// `main_thread_post` transports an atomically-refcounted handle (not a raw pointer),
// and every access goes through the `Mutex`. (`T = PermissionState` is `Send`.)

impl<T> OneshotSender<T> {
    /// Fulfil the oneshot with `value`: write the shared cell and wake the future so
    /// it re-polls to `Ready`. In production this runs on the main thread (the closure
    /// body `main_thread_post` runs at `drain_main_thread_queue`); the `Arc<Mutex<..>>`
    /// makes it sound from any thread regardless.
    ///
    /// Consumes `self`, dropping this token's `Arc` clone of the shared cell after
    /// the write.
    fn fulfill(self, value: T) {
        // Lock the shared cell, write the resolved value, and take the waker. No
        // `unsafe`: `self.shared` is an owned `Arc<Mutex<..>>`, valid on any thread.
        let mut guard = self.shared.lock().expect("oneshot mutex poisoned");
        guard.value = Some(value);
        if let Some(waker) = guard.waker.take() {
            // Drop the lock before waking so a (synchronous) re-poll triggered by the
            // wake cannot deadlock on the same mutex.
            drop(guard);
            waker.wake();
        }
        // This token's `Arc` clone drops here (atomic refcount decrement).
    }
}

/// The future a [`MainThreadOneshot`] produces. Polls the shared cell: `Pending`
/// (registering its `Waker`) until `fulfill` writes the value, then `Ready(value)`.
struct PermissionFuture<T> {
    shared: Arc<Mutex<OneshotShared<T>>>,
}

impl<T> Future for PermissionFuture<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut guard = self.shared.lock().expect("oneshot mutex poisoned");
        match guard.value.take() {
            Some(value) => Poll::Ready(value),
            None => {
                // Store the latest waker so `fulfill` can re-schedule this poll.
                guard.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// Process-lifetime union of every notification category registered so far, keyed
/// by category identifier.
///
/// `UNUserNotificationCenter::setNotificationCategories:` **REPLACES** the whole
/// registered set on every call — it is not additive. Posting a one-element set
/// per notification would make a second action-bearing notification under a
/// different category id deregister the FIRST's category and strip its action
/// buttons off the still-visible banner. This registry
/// accumulates every live category and hands `setNotificationCategories:` the full
/// UNION on every post, so earlier notifications keep their buttons.
///
/// Keyed by identifier so re-posting the same category id (e.g. an app-declared
/// `category`) REPLACES rather than duplicates it — the set stays one entry per id.
pub(crate) struct CategoryRegistry {
    /// Every live category, keyed by identifier. `RefCell` for interior mutation
    /// through the `&self` post path (the service is `!Send`, single-threaded main).
    live: RefCell<HashMap<String, Retained<UNNotificationCategory>>>,
}

impl CategoryRegistry {
    /// A new, empty registry.
    pub(crate) fn new() -> Self {
        Self {
            live: RefCell::new(HashMap::new()),
        }
    }

    /// Insert (or replace, by `id`) `category`, then return the `NSSet` of ALL live
    /// categories to hand to `setNotificationCategories:` — the union. The
    /// returned set is what `post` registers; reverting this to a one-element set
    /// re-introduces the bug.
    pub(crate) fn register(
        &self,
        id: String,
        category: Retained<UNNotificationCategory>,
    ) -> Retained<NSSet<UNNotificationCategory>> {
        let mut live = self.live.borrow_mut();
        live.insert(id, category);
        build_category_set(&live)
    }

    /// The identifiers of every live category, sorted — the band-aid-immune
    /// observable the union witness reads (a view of the union the registry holds).
    #[cfg(test)]
    pub(crate) fn live_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.live.borrow().keys().cloned().collect();
        ids.sort();
        ids
    }
}

/// Build an `NSSet<UNNotificationCategory>` from every value in the registry map.
/// `UNNotificationCategory` is `InteriorMutable` (no `MutabilityHashIsStable`),
/// so the safe `NSSet::from_id_slice` (bound `T: HasStableHash`) rejects it; we go
/// through `NSArray` + `setWithArray:` (the OS hashes by object identity), which
/// for a single category is equivalent to `setWithObject:`.
fn build_category_set(
    live: &HashMap<String, Retained<UNNotificationCategory>>,
) -> Retained<NSSet<UNNotificationCategory>> {
    let categories: Vec<Retained<UNNotificationCategory>> = live.values().cloned().collect();
    let array: Retained<NSArray<UNNotificationCategory>> = NSArray::from_id_slice(&categories);
    // TESTED-BY: openapp-platform-services::macos::notification::tests::category_registry_registers_the_union_across_posts
    // SAFETY: `setWithArray:` is the Apple-documented `+setWithArray:` factory
    // building an `NSSet` from an `NSArray`; `&array` is a live
    // `NSArray<UNNotificationCategory>` kept alive across the call. Returns a
    // non-null `NSSet`.
    unsafe { NSSet::setWithArray(&array) }
}

/// macOS production [`NotificationService`] real implementation — post + cancel
/// + the inbound action delegate + the permission `impl Future`
/// bridge.
///
/// [`NotificationService::post`] assembles a `UNMutableNotificationContent`,
/// registers the (validated ≤3) action set as a `UNNotificationCategory`, builds a
/// `UNNotificationRequest`, and submits it via
/// `addNotificationRequest:withCompletionHandler:`;
/// [`NotificationService::cancel`] removes from BOTH the pending and delivered
/// queues. The `UNUserNotificationCenterDelegate` → [`NotificationService::action_signal`]
/// bridge installs a `ResponseDelegate` via `setDelegate:`; the
/// `requestAuthorizationWithOptions:` block2 → `impl Future` permission bridge is
/// [`NotificationService::request_permission`].
///
/// The [`crate::PlatformNotificationService`] alias resolves to this type on macOS
/// and to [`crate::NoopNotificationService`] elsewhere — exactly as
/// [`crate::PlatformPowerService`] / [`crate::PlatformLocaleSource`] resolve.
///
/// # Construction
///
/// [`Self::new`] is main-thread-gated (`MainThreadMarker::new()` returns `None`
/// off-main → constructor returns `None`), mirroring
/// [`crate::macos::power::MacosPowerService::new`]. Construction allocates the
/// action `Signal` (seeded `None`) and checks the main bundle — and touches
/// UserNotifications NOT AT ALL: the `currentNotificationCenter()`
/// singleton is created, and the `ResponseDelegate` bound to that signal
/// installed via `setDelegate:`, on FIRST USE (`post` / `cancel` /
/// `request_permission`), on the main thread.
///
/// # Unbundled processes
///
/// UserNotifications throws (`bundleProxyForCurrentProcess is nil`) in a process
/// with no app bundle — every `cargo run`. Such a service never touches the
/// framework: `post` is `Err(Unsupported { backend: "unbundled" })`, `cancel` is
/// inert, `request_permission` answers [`PermissionState::Unavailable`],
/// `backend_kind` is `Noop`, and the first call emits ONE
/// `notification::unbundled` warning ([`UNBUNDLED_REASON`]).
///
/// # Drop
///
/// [`Drop`] clears the delegate (`setDelegate:(None)`) BEFORE the
/// `Retained<ResponseDelegate>` releases, so no callback can arrive after the
/// delegate deallocates — the same destructor-ordering discipline as
/// [`crate::macos::power::MacosPowerService`] (`power.rs:293-329`).
#[must_use = "Dropping this owner removes its live registration; retain it for the registration lifetime"]
pub struct MacosNotificationService {
    /// The notification center + delegate, created on FIRST USE — or
    /// the unbundled degrade. See [`Backend`].
    backend: RefCell<Backend>,
    /// The construction marker: the lazy center + delegate are main-thread work.
    mtm: MainThreadMarker,
    /// Action-event stream. Allocated (seeded `None`) at construction; the installed
    /// [`ResponseDelegate`] `Signal::set`s it from `didReceiveNotificationResponse:`.
    /// Stored by value (a `Signal<T>` is an owning handle; clones share the
    /// cell) — the SAME signal [`NotificationService::action_signal`] returns
    /// AND the delegate's `Ivars` write, so a consumer effect + the delegate
    /// operate on one signal.
    action: Signal<Option<NotificationActionEvent>>,
    /// The running union of every registered notification category. `post`
    /// re-registers the whole union on every action-bearing notification so an
    /// earlier notification's action buttons survive a later post.
    categories: CategoryRegistry,
}

/// Why an unbundled process cannot post, and the fix. One text for the
/// warning, [`PermissionState::Unavailable`] and the `post` error.
pub const UNBUNDLED_REASON: &str = "this process has no app bundle (NSBundle.mainBundle has no \
    bundleIdentifier), and UserNotifications refuses to run without one: `cargo run` launches \
    an unbundled binary by design; bundle the app (.app) to post notifications";

/// The live notification center + its installed delegate (created on first
/// use; see [`MacosNotificationService`]).
struct Live {
    /// The process-singleton notification center
    /// (`UNUserNotificationCenter::currentNotificationCenter()`).
    center: Retained<UNUserNotificationCenter>,
    /// Retained reference to the installed delegate instance. `Drop` clears the
    /// center delegate (`setDelegate:(None)`) THEN releases this Retained — the
    /// no-callback-after-dealloc contract (mirrors `MacosPowerService`'s observer).
    delegate: Retained<ResponseDelegate>,
}

impl Live {
    /// Create the process-singleton center and install a delegate bound to
    /// `action` — the first-use half of construction. Bundled
    /// processes only: UserNotifications throws without a bundle.
    fn install(mtm: MainThreadMarker, action: &Signal<Option<NotificationActionEvent>>) -> Self {
        #[cfg(any(test, feature = "__test-support"))]
        CENTER_CREATIONS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_first_post_installs_the_center_and_its_delegate
        // SAFETY: `currentNotificationCenter()` is Apple-documented to return the
        // process-singleton `UNUserNotificationCenter`; it is a class method with
        // no `mtm` parameter in objc2-user-notifications 0.2 and returns a
        // process-lifetime `Retained` (same singleton contract as
        // `NSWorkspace::sharedWorkspace()` in `macos/power.rs:237`). Reached only
        // for a bundled process (`process_is_bundled`), where it does not throw.
        let center = unsafe { UNUserNotificationCenter::currentNotificationCenter() };

        // Construct the delegate bound to the action signal + install it.
        let delegate = ResponseDelegate::new(action.clone(), mtm);
        // Upcast the concrete delegate to the protocol object `setDelegate:` takes.
        // `from_ref` is safe (a type-level upcast over a live reference); the
        // delegate conforms to `UNUserNotificationCenterDelegate` via the
        // `declare_class!` `unsafe impl` above.
        let delegate_proto: &ProtocolObject<dyn UNUserNotificationCenterDelegate> =
            ProtocolObject::from_ref(&*delegate);
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_first_post_installs_the_center_and_its_delegate
        // SAFETY: `setDelegate:` is the Apple-documented installer for the center's
        // `UNUserNotificationCenterDelegate`; `delegate_proto` is a live
        // `&ProtocolObject<dyn UNUserNotificationCenterDelegate>` kept alive across
        // the call (the underlying `Retained<ResponseDelegate>` outlives it). The
        // center is the process singleton. Per Apple's contract `setDelegate:`
        // holds the delegate weakly, so the `Retained` here is the keep-alive
        // and `Drop` clears the delegate (`setDelegate:(None)`) before releasing it.
        unsafe {
            center.setDelegate(Some(delegate_proto));
        }
        Self { center, delegate }
    }
}

/// The service's backend state.
enum Backend {
    /// Bundled, not used yet: UserNotifications has not been touched.
    Unresolved,
    /// Bundled and used: the center + delegate are live.
    Live(Live),
    /// Unbundled: UserNotifications is never touched; every call degrades to a
    /// no-op, and the first call emits the one `notification::unbundled` warning.
    Unbundled {
        /// Whether that warning has been emitted.
        warned: bool,
    },
}

#[cfg(any(test, feature = "__test-support"))]
static CENTER_CREATIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    static BUNDLED_OVERRIDE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// `__test-support` — how many times a service created the notification
/// center (the laziness witness: installing the defaults creates none).
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn center_creations_for_test() -> usize {
    CENTER_CREATIONS.load(std::sync::atomic::Ordering::SeqCst)
}

/// `__test-support` — answer the bundle check with `bundled` for services
/// constructed on this thread from now on (`None` restores the real check).
/// Lets an unbundled test binary construct the BUNDLED path and prove it lazy.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn override_bundle_check_for_test(bundled: Option<bool>) {
    BUNDLED_OVERRIDE.with(|o| o.set(bundled));
}

/// Unsafe tests T2 __test-support — the request `post` builds for
/// `notification` under `id`, read back field by field. Runs [`build_request`]
/// (the same function `post` calls) and touches no center, so nothing is
/// registered or submitted.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn built_request_for_test(notification: &Notification, id: &str) -> BuiltRequestReadback {
    crate::notification::validate_actions(
        notification,
        crate::notification::MACOS_ACTION_LIMIT,
        "macos",
    )
    .expect("test request must pass production admission");
    let built = build_request(notification, &NotificationId::new(id));
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
    // SAFETY: every call below is an Apple-documented property read on the live
    // request / content / category / attachment / action objects `build_request`
    // just returned (all retained for the whole block). The content's string and
    // dictionary properties are read through `msg_send_id!` as `Option`: an unset
    // one answers nil, which objc2's non-null `body()` / `userInfo()` / … bindings
    // turn into a panic.
    unsafe {
        let content = built.request.content();
        let attachments = content.attachments();
        let string = |value: Option<Retained<NSString>>| value.map(|s| s.to_string());
        let body: Option<Retained<NSString>> = msg_send_id![&content, body];
        let category_identifier: Option<Retained<NSString>> =
            msg_send_id![&content, categoryIdentifier];
        let user_info: Option<Retained<NSDictionary>> = msg_send_id![&content, userInfo];
        let category = built.category.as_ref().map(|(registered_id, category)| {
            let actions = category.actions();
            let actions = (0..actions.count())
                .map(|i| {
                    let action = actions.objectAtIndex(i);
                    (action.identifier().to_string(), action.title().to_string())
                })
                .collect();
            BuiltCategoryReadback {
                registered_id: registered_id.clone(),
                identifier: category.identifier().to_string(),
                actions,
            }
        });
        BuiltRequestReadback {
            identifier: built.request.identifier().to_string(),
            title: content.title().to_string(),
            body: string(body),
            has_sound: content.sound().is_some(),
            attachment_identifiers: (0..attachments.count())
                .map(|i| attachments.objectAtIndex(i).identifier().to_string())
                .collect(),
            user_info: user_info.map(|d| string_map_from_user_info(&d)),
            category_identifier: string(category_identifier),
            category,
        }
    }
}

/// Unsafe tests T2 __test-support — a built request, as plain Rust values
/// (see [`built_request_for_test`]).
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltRequestReadback {
    /// The request identifier (the posted `NotificationId`).
    pub identifier: String,
    /// The content title.
    pub title: String,
    /// The content body (`None`: the property is nil).
    pub body: Option<String>,
    /// Whether the content carries a sound object.
    pub has_sound: bool,
    /// The identifiers of the content's attachments, in order.
    pub attachment_identifiers: Vec<String>,
    /// The content's `userInfo`, as strings (`None`: the property is nil).
    pub user_info: Option<HashMap<String, String>>,
    /// The content's category identifier (`None`: the property is nil).
    pub category_identifier: Option<String>,
    /// The category to register, when the notification has actions.
    pub category: Option<BuiltCategoryReadback>,
}

/// Unsafe tests T2 __test-support — the category a built request registers.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltCategoryReadback {
    /// The id `post` registers it under.
    pub registered_id: String,
    /// The category's own identifier.
    pub identifier: String,
    /// Its actions as `(id, title)`, in order.
    pub actions: Vec<(String, String)>,
}

/// Whether this process has an app bundle UserNotifications can run in. Read
/// through Foundation BEFORE any UserNotifications call — never by catching
/// the exception the framework throws without one.
fn process_is_bundled() -> bool {
    #[cfg(any(test, feature = "__test-support"))]
    if let Some(forced) = BUNDLED_OVERRIDE.with(|o| o.get()) {
        return forced;
    }
    // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
    // SAFETY: `NSBundle::mainBundle()` is an Apple-documented class accessor for
    // the process's main bundle (always non-nil, possibly a bare directory) and
    // `bundleIdentifier` a plain property read — neither touches UserNotifications.
    unsafe { objc2_foundation::NSBundle::mainBundle().bundleIdentifier() }.is_some()
}

impl MacosNotificationService {
    /// Construct a new `MacosNotificationService`, caching the process-singleton
    /// `UNUserNotificationCenter`. Returns `None` when called off the main thread
    /// (graceful no-op, matching [`crate::macos::power::MacosPowerService::new`]).
    pub fn new() -> Option<Self> {
        let mtm = crate::MainThread::current()?;
        Some(Self::new_on_main_thread(mtm))
    }

    /// Construct a new `MacosNotificationService` given an explicit
    /// `MainThreadMarker`. Callers holding an `mtm` (e.g. the
    /// `openapp-platform::run_app` startup path that has already constructed
    /// `NSApp`) prefer this entry point.
    ///
    /// The `mtm` is required because the action `Signal` is main-thread-pinned
    /// (`Signal::new` → `assert_main_thread`), the `ResponseDelegate` is
    /// `MainThreadOnly`, and `setDelegate:` installs it — all main-thread work
    /// (every service is constructed from one main-thread proof).
    pub(crate) fn new_on_main_thread(mtm: crate::MainThread) -> Self {
        let mtm = mtm.marker();
        // The action stream: one signal cell co-owned via clones between the
        // struct field, the delegate Ivars (once live), and `action_signal()`.
        // Allocated on the main thread (the `mtm` witnesses the affinity
        // `Signal::new`'s `assert_main_thread` requires).
        let action: Signal<Option<NotificationActionEvent>> = Signal::new(None);
        // w5-71 — no UserNotifications call here: the center + delegate are
        // created on first use, and an unbundled process never creates them.
        let backend = if process_is_bundled() {
            Backend::Unresolved
        } else {
            Backend::Unbundled { warned: false }
        };
        Self {
            backend: RefCell::new(backend),
            mtm,
            action,
            categories: CategoryRegistry::new(),
        }
    }

    /// Resolve the backend on first use: create the center + delegate when
    /// bundled; emit the one unbundled warning when not.
    fn resolve(&self) {
        let mut backend = self.backend.borrow_mut();
        match &mut *backend {
            Backend::Unresolved => *backend = Backend::Live(Live::install(self.mtm, &self.action)),
            Backend::Unbundled { warned } if !*warned => {
                *warned = true;
                log::warn!(target: "openapp::platform_services::notification", "{UNBUNDLED_REASON}");
                openapp_trace::event!(
                    "notification::unbundled",
                    "reason" => UNBUNDLED_REASON,
                );
            }
            Backend::Live(_) | Backend::Unbundled { .. } => {}
        }
    }

    /// Map a [`NotificationSound`] onto a `UNNotificationSound`. `None` =
    /// silent (no sound object set on the content).
    ///
    /// # Safety
    ///
    /// Calls Apple-documented `UNNotificationSound` factory class methods. Returns
    /// `None` for [`NotificationSound::None`] (silent) so the caller skips
    /// `setSound:` entirely.
    fn map_sound(sound: &NotificationSound) -> Option<Retained<UNNotificationSound>> {
        match sound {
            // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
            // SAFETY: `defaultSound()` is the Apple-documented class accessor for
            // the system default notification sound; returns a non-null Retained.
            NotificationSound::Default => Some(unsafe { UNNotificationSound::defaultSound() }),
            // Silent — no sound object; the caller does NOT call `setSound:`.
            NotificationSound::None => None,
            NotificationSound::Named(name) => {
                let ns_name = NSString::from_str(name);
                // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
                // SAFETY: `soundNamed:` is Apple-documented to wrap a sound-file
                // name into a `UNNotificationSound`; `&ns_name` is a live
                // `NSString` (the `UNNotificationSoundName` arg aliases `NSString`)
                // kept alive across the call. A name with no matching file falls
                // back to the default sound at delivery time (Apple-documented),
                // never a crash.
                Some(unsafe { UNNotificationSound::soundNamed(&ns_name) })
            }
        }
    }
}

impl crate::service_sealed::Sealed for MacosNotificationService {}
impl NotificationService for MacosNotificationService {
    fn post(&self, notification: Notification) -> Result<NotificationId, PlatformError> {
        crate::notification::validate_actions(
            &notification,
            crate::notification::MACOS_ACTION_LIMIT,
            "macos",
        )?;
        self.resolve();
        let backend = self.backend.borrow();
        let Backend::Live(live) = &*backend else {
            return Err(PlatformError::Unsupported {
                capability: "notification",
                backend: "unbundled",
            });
        };
        let center = &live.center;
        // A fresh deterministic id (uuid-free: a monotonic process id would need
        // shared mutable state; the request identifier just needs to be unique per
        // post so cancel can target it — a counter is sufficient, but to stay
        // dependency-free + collision-free across process lifetime we derive it
        // from the title hash + a high-resolution timestamp). The id is the
        // `UNNotificationRequest` identifier AND the returned `NotificationId`.
        let id = NotificationId::new(new_request_identifier(&notification));

        // 1–3. Content, actions + category, request — `build_request`, the pure
        //      half the T2 smoke reads back field by field.
        let built = build_request(&notification, &id);
        if let Some((cat_id, category)) = built.category {
            // A5-02: register the UNION of every live category, not just this one.
            // `setNotificationCategories:` REPLACES the whole registered set, so
            // handing it a one-element set (the pre-A5-02 behavior) would deregister
            // every earlier notification's category and strip its action buttons off
            // the still-visible banner. The registry accumulates categories by id and
            // returns the full union set to register.
            let categories = self.categories.register(cat_id, category);
            // UNTESTABLE-ON-MACOS: the registered set is observable (getNotificationCategories) only for a bundle the user has authorized in System Settings; an unauthorized test bundle's registration is dropped, and authorizing needs the user's answer to the system prompt
            // SAFETY: `setNotificationCategories:` registers the category set on
            // the center (Apple-documented; replaces the registered set — which is
            // exactly why we pass the accumulated union). `&categories` is a live
            // `NSSet<UNNotificationCategory>` kept alive across the call. The center
            // is the process singleton cached at construction.
            unsafe { center.setNotificationCategories(&categories) };
        }
        let request = built.request;

        // 4. Submit, with a completion handler that reports a rejection.
        //    The handler runs on an ARBITRARY OS thread; it captures only the
        //    Send request id, copies the error's domain + code out there, and hops
        //    to the main thread via `main_thread_post`, where `report_post_rejected`
        //    warns + emits the `notification::post_rejected` event.
        let rejected_id = id.as_str().to_owned();
        let handler = RcBlock::new(move |err: *mut NSError| {
            // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::a_rejected_post_names_its_request
            // SAFETY: the OS passes either null (accepted) or a live `NSError`
            // valid for the duration of the block call; `as_ref` maps null to
            // `None`. `domain` / `code` are immutable reads of that error.
            let Some(err) = (unsafe { err.as_ref() }) else {
                return;
            };
            let domain = err.domain().to_string();
            let code = err.code();
            let id = rejected_id.clone();
            openapp_async::main_thread_post(move || report_post_rejected(&id, &domain, code));
        });
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::a_rejected_post_names_its_request
        // SAFETY: `addNotificationRequest:withCompletionHandler:` is the
        // Apple-documented submit method; `&request` is a live
        // `UNNotificationRequest` kept alive across the call; `&handler` is a
        // live `RcBlock` whose closure captures ONLY Send data (the id string) —
        // the OS may retain it past this call, which `RcBlock` supports. The
        // center is the process singleton. The OS schedules + delivers the
        // notification asynchronously.
        unsafe { center.addNotificationRequest_withCompletionHandler(&request, Some(&handler)) };

        Ok(id)
    }

    fn cancel(&self, id: NotificationId) {
        self.resolve();
        let backend = self.backend.borrow();
        // Unbundled: nothing was ever posted, so there is nothing to cancel.
        let Backend::Live(live) = &*backend else {
            return;
        };
        let center = &live.center;
        let id_ns = NSString::from_str(id.as_str());
        let ids: Retained<NSArray<NSString>> = NSArray::from_id_slice(&[id_ns]);
        // UNTESTABLE-ON-MACOS: the effect needs a pending or delivered notification to remove, and the center delivers or queues one only for a bundle the user has authorized (the system prompt's answer); unauthorized, every request is refused, so both removals act on nothing
        // SAFETY: both methods take `&NSArray<NSString>` and are Apple-documented
        // to no-op on unknown identifiers; `&ids` is a live one-element array kept
        // alive across both calls. Cancel BOTH queues so a delivered-but-not-
        // dismissed notification is also pulled, not just a still-pending one
        // (card §3.3). The center is the process singleton.
        unsafe {
            center.removePendingNotificationRequestsWithIdentifiers(&ids);
            center.removeDeliveredNotificationsWithIdentifiers(&ids);
        }
    }

    fn request_permission(&self) -> impl std::future::Future<Output = PermissionState> {
        self.resolve();
        let backend = self.backend.borrow();
        // Unbundled: authorization cannot be asked at all — `Unavailable`, never
        // a fabricated `Denied` (an app would send the user to a setting that
        // does not exist).
        let Backend::Live(live) = &*backend else {
            return PermissionRequest::Ready(Some(PermissionState::Unavailable {
                reason: UNBUNDLED_REASON,
            }));
        };
        let center = &live.center;
        // The permission `impl Future` bridge (card p5ps-06 §3.3). The OS fires the
        // block2 completion handler ASYNCHRONOUSLY on an arbitrary thread after the
        // user answers the system prompt; the returned future must resolve on the
        // !Send main thread → the handler captures only the (Send) `granted: bool`,
        // marshals it home via `openapp_async::main_thread_post`, and the future
        // polls a main-thread oneshot resolved at the next
        // `drain_main_thread_queue()`.
        let slot = MainThreadOneshot::<PermissionState>::new();
        // Wrap the Send sender token in a `RefCell<Option<_>>` so the `Fn` block can
        // MOVE it out on first invocation (`fulfill` consumes the token). The
        // `RefCell<Option<OneshotSender>>` is itself `Send` (its only contents are
        // the Send token), so it is legal to capture into the block whose closure
        // must be `Send` for the OS-thread invocation + the `main_thread_post` hop.
        let sender_slot: RefCell<Option<OneshotSender<PermissionState>>> =
            RefCell::new(Some(slot.sender()));

        // Request Alert + Sound + Badge (the standard banner authorization set).
        let options = UNAuthorizationOptions::UNAuthorizationOptionAlert
            | UNAuthorizationOptions::UNAuthorizationOptionSound
            | UNAuthorizationOptions::UNAuthorizationOptionBadge;

        // The completion handler runs on an ARBITRARY OS thread. It captures only
        // `sender_slot` (a Send wrapper over the Send `Arc`-based token) — never
        // `self`, never the !Send action signal — and hops to the main thread via
        // `main_thread_post`, where `fulfill` writes the oneshot + wakes the future.
        // `_err` is the
        // authorization error (ignored — a denied/error result resolves `Denied`,
        // never a fabricated `Granted`).
        let handler = RcBlock::new(move |granted: Bool, _err: *mut NSError| {
            let state = if granted.as_bool() {
                PermissionState::Granted
            } else {
                PermissionState::Denied
            };
            // First invocation moves the token out + fulfils; any spurious later
            // invocation finds `None` and is a no-op (resolved exactly once).
            post_fulfill(&sender_slot, state);
        });

        // UNTESTABLE-ON-MACOS: requestAuthorizationWithOptions raises the system permission prompt and its completion waits for the user's answer (a user gesture in a system dialog)
        // SAFETY: `requestAuthorizationWithOptions:completionHandler:` is the
        // Apple-documented authorization request (block2-gated, the `block2`
        // feature on `objc2-user-notifications` + the direct `block2` dep, D8).
        // `&handler` is a live `RcBlock` whose closure captures ONLY Send data (the
        // sender token + the `state` computed inside); the OS may retain the block
        // past this call, which `RcBlock` supports (it owns a +1 block retain). The
        // center is the process singleton. The block hops every result home via
        // `main_thread_post`, so nothing !Send is touched off-main.
        unsafe {
            center.requestAuthorizationWithOptions_completionHandler(options, &handler);
        }

        // The future resolves on the main thread at the next drain (the §13.3
        // frame-loop drain that runs the posted `fulfill`).
        PermissionRequest::Pending(slot.future())
    }

    fn action_signal(&self) -> openapp_signals::ReadSignal<Option<NotificationActionEvent>> {
        // The D2 accessor: returns a co-owning clone of the inner action
        // signal — the SAME cell the installed `ResponseDelegate`
        // `Signal::set`s from `didReceiveNotificationResponse:`, so a
        // consumer's `effect()` and the delegate's `set` operate on one
        // signal id (the `PowerService::state_signal` body shape).
        self.action.read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        match &*self.backend.borrow() {
            // w5-71 — unbundled, the service is a no-op (UNBUNDLED_REASON).
            Backend::Unbundled { .. } => crate::ServiceBackendKind::Noop,
            Backend::Unresolved | Backend::Live(_) => crate::ServiceBackendKind::MacosNotification,
        }
    }
}

/// The `request_permission` future: the OS answer, or — unbundled — an answer
/// known at once.
enum PermissionRequest<F> {
    Ready(Option<PermissionState>),
    Pending(F),
}

impl<F: std::future::Future<Output = PermissionState> + Unpin> std::future::Future
    for PermissionRequest<F>
{
    type Output = PermissionState;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<PermissionState> {
        match &mut *self {
            PermissionRequest::Ready(state) => Poll::Ready(
                state
                    .take()
                    .expect("PermissionRequest polled after completion"),
            ),
            PermissionRequest::Pending(future) => Pin::new(future).poll(cx),
        }
    }
}

impl Drop for MacosNotificationService {
    fn drop(&mut self) {
        // Clear the center delegate BEFORE the `Retained<ResponseDelegate>`
        // releases, so no `didReceiveNotificationResponse:` callback can arrive
        // after the delegate deallocates (the no-callback-after-dealloc contract;
        // same discipline as `MacosPowerService::drop`, `power.rs:293-329`). Only
        // clear if WE are still the installed delegate — if a later service replaced
        // us we must not clobber its delegate.
        //
        // w5-71 — only a LIVE backend installed a delegate; an unresolved or
        // unbundled one never touched the center.
        let Backend::Live(live) = &*self.backend.borrow() else {
            return;
        };
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::dropping_the_service_clears_its_delegate
        // SAFETY: `delegate()` returns the currently-installed delegate (or `None`);
        // `setDelegate:(None)` clears it. Both are Apple-documented; the center is
        // the process singleton. The pointer-identity check uses
        // `Retained::as_ptr` (a stable object address) so we only clear when the
        // installed delegate IS our `live.delegate`.
        unsafe {
            let installed = live.center.delegate();
            let ours: *const ResponseDelegate = Retained::as_ptr(&live.delegate);
            let is_ours = installed
                .as_ref()
                .map(|d| {
                    let installed_ptr: *const ProtocolObject<dyn UNUserNotificationCenterDelegate> =
                        Retained::as_ptr(d);
                    installed_ptr.cast::<ResponseDelegate>() == ours
                })
                .unwrap_or(false);
            if is_ours {
                live.center.setDelegate(None);
            }
        }
    }
}

/// The request half of [`MacosNotificationService::post`]: the
/// `UNNotificationRequest` (`id` as its identifier) carrying the title, body,
/// sound, icon attachment, `user_info` and action category of `notification`,
/// plus the category to register when it has actions. Touches no center — the
/// registration and the submit stay in `post`.
fn build_request(notification: &Notification, id: &NotificationId) -> BuiltRequest {
    let mut built_category = None;
    // 1. Content: title (+ optional body) (+ optional sound).
    //
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
    // SAFETY: `UNMutableNotificationContent::new()` is the Apple-documented
    // `+new` allocator for a fresh mutable content object; returns a non-null
    // Retained whose lifetime we own for the duration of this call.
    let content = unsafe { UNMutableNotificationContent::new() };
    let title = NSString::from_str(&notification.title);
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
    // SAFETY: `setTitle:` copies the `&NSString` into the content (Apple
    // copy-semantics for the title property); `&title` is a live `NSString`
    // kept alive across the call.
    unsafe { content.setTitle(&title) };
    if let Some(body) = &notification.body {
        let ns_body = NSString::from_str(body);
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
        // SAFETY: `setBody:` copies the `&NSString` (Apple copy-semantics);
        // `&ns_body` is a live `NSString` kept alive across the call.
        unsafe { content.setBody(&ns_body) };
    }
    if let Some(sound) = MacosNotificationService::map_sound(&notification.sound) {
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
        // SAFETY: `setSound:` takes `Option<&UNNotificationSound>`; `&sound` is
        // a live Retained kept alive across the call. `NotificationSound::None`
        // mapped to `None` above → this branch is skipped (silent delivery).
        unsafe { content.setSound(Some(&sound)) };
    }

    // 1b. Custom icon (card C5): map `notification.icon` through the pure
    //     `icon_to_attachment_spec` seam, then — when the spec carries a file
    //     URL — build a `UNNotificationAttachment` and `setAttachments:` it.
    //     A `SystemTemplate` spec resolves an identifier but no file URL (an
    //     SF-Symbol name is not a synthesizable file path in v0.1), so it is
    //     skipped here without an attachment; `None`/an unwritable temp file
    //     also leaves the content attachment-less. Before this, `with_icon`
    //     silently did nothing (the OS showed the default app icon).
    if let Some(spec) = icon_to_attachment_spec(notification.icon.as_ref()) {
        if let Some(file_path) = &spec.file_path {
            let ns_id = NSString::from_str(&spec.identifier);
            let ns_path = NSString::from_str(&file_path.to_string_lossy());
            // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
            // SAFETY: `fileURLWithPath:` is the Apple-documented constructor
            // wrapping a file-system path `NSString` into a file `NSURL`;
            // `&ns_path` is a live `NSString` kept alive across the call.
            let url: Retained<NSURL> = unsafe { NSURL::fileURLWithPath(&ns_path) };
            // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
            // SAFETY: `attachmentWithIdentifier:URL:options:error:` is the
            // Apple-documented attachment factory; `&ns_id` / `&url` are live
            // objects kept alive across the call; `None` is the documented
            // "no options" value. It returns `Err` when the URL is not a
            // readable, attachable image (we drop the error and post without
            // the icon rather than fail the whole notification — same
            // graceful-degradation discipline as a missing sound file).
            let attachment = unsafe {
                UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(
                    &ns_id, &url, None,
                )
            };
            if let Ok(attachment) = attachment {
                let attachments = NSArray::from_id_slice(&[attachment]);
                // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
                // SAFETY: `setAttachments:` copies the `&NSArray` reference set
                // onto the mutable content (Apple copy-semantics); `&attachments`
                // is a live one-element `NSArray<UNNotificationAttachment>` kept
                // alive across the call.
                unsafe { content.setAttachments(&attachments) };
            }
        }
    }

    // 1c. user_info (A5-03): carry the app-supplied string metadata into the UN
    //     content's `userInfo` so it round-trips to the action delegate
    //     (`action_event_from_response` reads it back). Before this,
    //     `Notification::with_user_info` was decorative — the map was dropped and
    //     the action event always echoed an empty map. Skip the call for an empty
    //     map so no empty dictionary is written.
    if !notification.user_info.is_empty() {
        let user_info = user_info_to_nsdictionary(&notification.user_info);
        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
        // SAFETY: `setUserInfo:` copies the `&NSDictionary` onto the mutable
        // content (Apple copy-semantics); `&user_info` is a live `NSDictionary`
        // kept alive across the call.
        unsafe { content.setUserInfo(&user_info) };
    }

    // 2. Actions: app-side clamp to ≤3 BEFORE building the category, so an
    //    over-long set never hits the OS reject / silent-drop path
    //    (CRATES/PS.md:72 "up to 3 buttons; OS-clamped").
    if !notification.actions.is_empty() {
        let clamped = &notification.actions;
        let actions: Vec<Retained<UNNotificationAction>> = clamped
            .iter()
            .map(|a| {
                let action_id = NSString::from_str(&a.id);
                let action_title = NSString::from_str(&a.title);
                // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
                // SAFETY: `actionWithIdentifier:title:options:` is the
                // Apple-documented action factory; `&action_id` / `&action_title`
                // are live `NSString`s kept alive across the call;
                // `UNNotificationActionOptions::empty()` is the documented
                // no-options value. Returns a non-null Retained.
                unsafe {
                    UNNotificationAction::actionWithIdentifier_title_options(
                        &action_id,
                        &action_title,
                        UNNotificationActionOptions::empty(),
                    )
                }
            })
            .collect();

        // The category id: the notification's explicit category, else the
        // request id (so each posted notification with actions gets a unique
        // category the OS associates with it).
        let cat_id = notification
            .category
            .clone()
            .unwrap_or_else(|| id.as_str().to_owned());
        let cat_id_ns = NSString::from_str(&cat_id);

        let actions_array = NSArray::from_id_slice(&actions);
        // Empty intent-identifiers array (`NSArray<NSString>`). The empty slice
        // is typed `&[Retained<NSString>]` so `from_id_slice` infers `T = NSString`.
        let empty_slice: &[Retained<NSString>] = &[];
        let empty_intents: Retained<NSArray<NSString>> = NSArray::from_id_slice(empty_slice);

        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
        // SAFETY: `categoryWithIdentifier:actions:intentIdentifiers:options:`
        // is the Apple-documented category factory; `&cat_id_ns` /
        // `&actions_array` / `&empty_intents` are live objects kept alive
        // across the call; `UNNotificationCategoryOptions::empty()` is the
        // documented no-options value. Returns a non-null Retained.
        let category = unsafe {
            UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
                &cat_id_ns,
                &actions_array,
                &empty_intents,
                UNNotificationCategoryOptions::empty(),
            )
        };

        // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
        // SAFETY: `setCategoryIdentifier:` copies the `&NSString` (Apple
        // copy-semantics); `&cat_id_ns` is live. Links the content to the
        // category we register next so the OS shows its action buttons.
        unsafe { content.setCategoryIdentifier(&cat_id_ns) };

        built_category = Some((cat_id, category));
    }

    // 3. Request: identifier + content + nil trigger (immediate delivery).
    let request_id = NSString::from_str(id.as_str());
    // TESTED-BY: openapp-platform-services::macos_bundled_services_smoke::the_built_request_carries_every_field
    // SAFETY: `requestWithIdentifier:content:trigger:` is the Apple-documented
    // request factory; `&request_id` is live; `&*content` upcasts the mutable
    // content to `&UNNotificationContent` (the factory's arg type); `None`
    // trigger = immediate delivery (Apple-documented). Returns a non-null
    // Retained.
    let request: Retained<UNNotificationRequest> = unsafe {
        UNNotificationRequest::requestWithIdentifier_content_trigger(
            &request_id,
            &content,
            None::<&UNNotificationTrigger>,
        )
    };

    BuiltRequest {
        request,
        category: built_category,
    }
}

/// What [`build_request`] hands `post`: the request, and the `(id, category)`
/// to register when the notification has actions.
struct BuiltRequest {
    request: Retained<UNNotificationRequest>,
    category: Option<(String, Retained<UNNotificationCategory>)>,
}

/// Report a post the OS rejected (main thread, hopped from the
/// `addNotificationRequest:withCompletionHandler:` block): a warning plus the
/// `notification::post_rejected` trace event naming the request id and the
/// `NSError` domain + code.
fn report_post_rejected(id: &str, domain: &str, code: isize) {
    log::warn!(
        target: "openapp::platform_services::notification",
        "notification {id} was rejected by the OS ({domain} {code})"
    );
    openapp_trace::event!(
        "notification::post_rejected",
        "id" => id,
        "domain" => domain,
        "code" => code as i64,
    );
}

/// Move-`fulfill` a oneshot from inside an `Fn` block.
///
/// `RcBlock::new` wants an `Fn` closure (the OS may invoke the completion handler),
/// but `OneshotSender::fulfill` consumes the token (it reclaims the leaked `Rc`
/// exactly once). The block captures the sender behind a `RefCell<Option<_>>` so the
/// FIRST invocation moves the token out and fulfils; any (spurious) later invocation
/// finds `None` and is a no-op — the oneshot is resolved exactly once.
fn post_fulfill(slot: &RefCell<Option<OneshotSender<PermissionState>>>, state: PermissionState) {
    if let Some(sender) = slot.borrow_mut().take() {
        // Hop the (Send) sender + the (Copy) state to the MAIN thread; `fulfill`
        // runs there at `drain_main_thread_queue()`.
        openapp_async::main_thread_post(move || sender.fulfill(state));
    }
}

// ─────────────────────────────────────────────────────────────────────
// Custom-icon → attachment mapping (card C5) — the pure, objc2-FREE seam
// ─────────────────────────────────────────────────────────────────────

/// The resolved, OS-binding-free description of the attachment a
/// [`NotificationIcon`] maps to: the `UNNotificationAttachment` identifier plus
/// (for a byte-backed icon) the on-disk file the attachment points at.
///
/// This is the testable seam between the pure Rust mapping and the objc2
/// `attachmentWithIdentifier:URL:options:error:` call in [`MacosNotificationService::post`]:
/// the mapping is asserted directly (no live `UNUserNotificationCenter`), and
/// `post` builds the real attachment from `file_path` via `NSURL::fileURLWithPath:`.
///
/// `file_path` is `None` for a [`NotificationIcon::SystemTemplate`]: a named
/// SF-Symbol / template image is not a synthesizable file URL, so the
/// identifier is resolved but no attachment is built. It is `Some` for a [`NotificationIcon::Bytes`] icon written to the
/// OS temp dir.
struct AttachmentSpec {
    /// The `UNNotificationAttachment` identifier — stable per call.
    identifier: String,
    /// The on-disk file the attachment points at, or `None` when the icon
    /// resolves no file URL (a `SystemTemplate` name).
    file_path: Option<PathBuf>,
}

/// Map a notification's optional [`NotificationIcon`] to an [`AttachmentSpec`].
///
/// - `None` → `None` (no icon → the OS default app icon, no attachment).
/// - [`NotificationIcon::Bytes`] → write the bytes to a unique temp file and
///   return its `Some(path)` + a process-unique identifier. A write failure
///   returns `None` (Option-clean — the notification still posts without the
///   icon, never panics — mirroring [`super::mime`]'s temp-file `?` discipline).
/// - [`NotificationIcon::SystemTemplate`] → a deterministic
///   `openapp.notification.icon.system.<name>` identifier with `file_path: None`
///   (no file URL is synthesizable from an SF-Symbol name).
///
/// The temp file is left in the OS temp dir after [`MacosNotificationService::post`]
/// builds the attachment: the OS copies the image into its own attachment store
/// synchronously at `attachmentWithIdentifier:URL:options:error:` time
/// (Apple-documented), so a leftover temp PNG is harmless — the same
/// "leftover-is-harmless" doctrine as [`super::mime`]'s representative probe file.
fn icon_to_attachment_spec(icon: Option<&NotificationIcon>) -> Option<AttachmentSpec> {
    match icon? {
        NotificationIcon::Bytes(bytes) => {
            // A create or write failure → no icon (the notification still posts);
            // never a panic. `super::mime::ScopedTempFile::create` uses the same `.ok()?`.
            let path = write_icon_temp_file(bytes)?;
            Some(AttachmentSpec {
                identifier: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "openapp.notification.icon".to_owned()),
                file_path: Some(path),
            })
        }
        NotificationIcon::SystemTemplate(name) => Some(AttachmentSpec {
            identifier: format!("openapp.notification.icon.system.{name}"),
            file_path: None,
        }),
    }
}

/// Write a byte-backed notification icon to a fresh file in the OS temp dir.
/// The file is created with `create_new`, so the filesystem guarantees that
/// concurrent / repeated posts never share a path (a name taken by another post
/// or a stale file moves on to the next attempt).
fn write_icon_temp_file(bytes: &[u8]) -> Option<PathBuf> {
    use std::io::Write as _;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for attempt in 0u32..64 {
        let name = format!(
            "openapp_notification_icon_{}_{nanos}_{attempt}.png",
            std::process::id()
        );
        let path = std::env::temp_dir().join(name);
        match std::fs::File::create_new(&path) {
            Ok(mut file) => return file.write_all(bytes).ok().map(|()| path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Derive a unique-per-post request identifier from the notification + a
/// high-resolution monotonic clock reading.
///
/// The `UNNotificationRequest` identifier (and the returned [`NotificationId`])
/// must be distinct per post so [`MacosNotificationService::cancel`] can target a
/// single notification. We avoid a `uuid` dependency (none in this crate) by
/// combining the title with the wall-clock nanos at post time — collision-free for
/// any realistic post rate. Dependency-free + deterministic-given-the-clock.
fn new_request_identifier(notification: &Notification) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // A short, stable, human-debuggable prefix + the disambiguating nanos.
    format!("openapp.notification.{}.{nanos}", notification.title.len())
}

// ─────────────────────────────────────────────────────────────────────
// De-risk unit tests for the `MainThreadOneshot` permission bridge (the ONE
// Notification surface with no in-crate precedent). These are objc2-FREE — they
// exercise the future/oneshot logic directly with a synthetic fulfill (the card
// §4 "de-risk against a synthetic block2 callback FIRST" mandate). CI-runnable +
// miri-runnable (no objc_msgSend / no main-thread runtime).
// ─────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{RawWaker, RawWakerVTable, Waker};

    /// A no-op waker for synchronous poll-driving in the unit tests.
    fn noop_waker() -> Waker {
        fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        fn noop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        // TESTED-BY: openapp-platform-services::macos::notification::tests::oneshot_pending_until_fulfill_then_ready_with_value
        // SAFETY: the vtable is all no-ops over a null data pointer (never
        // dereferenced) — the canonical std no-op waker.
        unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
    }

    /// The oneshot is `Pending` before fulfil and `Ready(value)` after — the core
    /// of the permission bridge. A bridge that resolves WITHOUT a fulfil (a
    /// short-circuited drain) would never reach `Ready` (the await hangs); a bridge
    /// that mutates the value would fail the equality.
    #[test]
    fn oneshot_pending_until_fulfill_then_ready_with_value() {
        let slot = MainThreadOneshot::<PermissionState>::new();
        let sender = slot.sender();
        let mut fut = slot.future();

        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);

        // Before fulfil: Pending (registers the waker).
        // TESTED-BY: openapp-platform-services::macos::notification::tests::oneshot_pending_until_fulfill_then_ready_with_value
        // SAFETY: `fut` is a local pinned for this single in-place poll.
        let pinned = unsafe { Pin::new_unchecked(&mut fut) };
        assert!(
            matches!(pinned.poll(&mut cx), Poll::Pending),
            "the oneshot future must be Pending before fulfill"
        );

        // Fulfil with the real value (the synthetic stand-in for the block2 home-hop).
        sender.fulfill(PermissionState::Granted);

        // After fulfil: Ready with the EXACT value.
        // TESTED-BY: openapp-platform-services::macos::notification::tests::oneshot_pending_until_fulfill_then_ready_with_value
        // SAFETY: as the first poll — `fut` stays in this local and is never moved after being
        // pinned.
        let pinned = unsafe { Pin::new_unchecked(&mut fut) };
        match pinned.poll(&mut cx) {
            Poll::Ready(state) => assert_eq!(
                state,
                PermissionState::Granted,
                "the resolved future must carry the EXACT fulfilled value"
            ),
            Poll::Pending => panic!("the oneshot future must be Ready after fulfill"),
        }
    }

    /// `Denied` round-trips just as `Granted` (the bridge does not fabricate a
    /// constant — it carries whatever value `fulfill` was handed). Pins that the
    /// resolved value is the OS-derived one, never a hardcoded `Granted`.
    #[test]
    fn oneshot_carries_denied_verbatim() {
        let slot = MainThreadOneshot::<PermissionState>::new();
        let sender = slot.sender();
        let mut fut = slot.future();
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);

        sender.fulfill(PermissionState::Denied);
        // TESTED-BY: openapp-platform-services::macos::notification::tests::oneshot_carries_denied_verbatim
        // SAFETY: local pinned for this single in-place poll.
        let pinned = unsafe { Pin::new_unchecked(&mut fut) };
        match pinned.poll(&mut cx) {
            Poll::Ready(state) => assert_eq!(state, PermissionState::Denied),
            Poll::Pending => panic!("the oneshot future must be Ready after fulfill(Denied)"),
        }
    }

    /// The `Send` sender token genuinely crosses a thread boundary and fulfils the
    /// oneshot home — the `Arc<Mutex<..>>` design makes this sound by construction
    /// (the cross-thread fulfil locks the `Mutex`; the atomic refcount keeps the cell
    /// alive across the hop), with no `unsafe`. The future is dropped only after the
    /// thread joins.
    #[test]
    fn oneshot_sender_is_send_and_fulfills_across_threads() {
        let slot = MainThreadOneshot::<PermissionState>::new();
        let sender = slot.sender();
        let mut fut = slot.future();

        // Move the Send token to another thread + fulfil there (the worker-thread
        // half of the real block2 home-hop, minus `main_thread_post`'s queue).
        let handle = std::thread::spawn(move || {
            sender.fulfill(PermissionState::Granted);
        });
        handle.join().expect("worker thread fulfils the oneshot");

        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        // TESTED-BY: openapp-platform-services::macos::notification::tests::oneshot_sender_is_send_and_fulfills_across_threads
        // SAFETY: local pinned for this single in-place poll.
        let pinned = unsafe { Pin::new_unchecked(&mut fut) };
        match pinned.poll(&mut cx) {
            Poll::Ready(state) => assert_eq!(state, PermissionState::Granted),
            Poll::Pending => {
                panic!("the future must be Ready after the worker thread fulfilled it")
            }
        }
    }

    /// Dropping the future BEFORE a fulfil lands does not leak the cell or crash on
    /// the fulfil — the sender's `Arc` clone keeps the cell alive across the hop, and
    /// `fulfill` then drops it (atomic refcount decrement) even with no live future
    /// clone. Pins the future-dropped-before-fulfil ordering (a real OS callback that
    /// fires after the awaiting task was cancelled).
    #[test]
    fn fulfill_after_future_dropped_is_sound() {
        let slot = MainThreadOneshot::<PermissionState>::new();
        let sender = slot.sender();
        let fut = slot.future();
        // Drop the future first — only the sender's `Arc` clone keeps the cell alive.
        drop(fut);
        // Fulfil writes the (now future-less) cell + drops the token's `Arc` clone;
        // no leak, no double-free, no panic.
        sender.fulfill(PermissionState::Granted);
        // (No assertion beyond "did not crash / leak" — miri/ASan catch UB here.)
    }

    /// Dropping the sender token WITHOUT fulfilling it — the OS releasing the
    /// completion block un-invoked — must NOT leak the shared cell. The token's
    /// `Arc` clone is reclaimed on drop, so the strong count returns to exactly the
    /// originating `MainThreadOneshot`'s single reference.
    ///
    /// The previous `Rc::into_raw` design leaked the `+1` here: there was no `Drop`
    /// to reclaim the leaked raw pointer, so the cell + its contents lived forever.
    /// Reverting to that design re-REDs this assertion. This is the
    /// regression witness for the latent permission-bridge leak.
    #[test]
    fn dropping_sender_without_fulfill_does_not_leak() {
        let slot = MainThreadOneshot::<PermissionState>::new();
        // Baseline: only `slot.shared` references the cell.
        assert_eq!(Arc::strong_count(&slot.shared), 1);

        let sender = slot.sender();
        // The token holds its own `+1` `Arc` clone.
        assert_eq!(Arc::strong_count(&slot.shared), 2);

        // Drop the token WITHOUT calling fulfill — the un-invoked-block case.
        drop(sender);

        // The `+1` is reclaimed by the atomic refcount decrement; no leak.
        assert_eq!(
            Arc::strong_count(&slot.shared),
            1,
            "dropping the sender without fulfill must reclaim its Arc share (no leak)"
        );
    }

    // ── card C5: custom-icon → attachment mapping (the objc2-free seam) ──

    /// `icon=None` → no attachment spec. The control case: a notification with no
    /// icon must NOT synthesize a temp file or an attachment.
    #[test]
    fn icon_to_attachment_spec_none_is_none() {
        assert!(
            icon_to_attachment_spec(None).is_none(),
            "a notification with no icon must map to no attachment spec"
        );
    }

    /// `icon=Bytes(png)` → a spec whose temp file EXISTS and contains the EXACT
    /// bytes. This is the band-aid-immune behavioral observable for the C5 fix:
    /// the bytes the caller supplied land on disk at the path the attachment will
    /// point at. Reverting `post`'s wiring or the helper's `Bytes` arm
    /// makes the icon never become an attachment.
    #[test]
    fn icon_to_attachment_spec_bytes_writes_temp_file() {
        // A tiny but real PNG signature + payload — the helper writes whatever
        // bytes it is handed verbatim, so the exact content is the assertion.
        let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
        let icon = NotificationIcon::Bytes(png.clone());

        let spec = icon_to_attachment_spec(Some(&icon))
            .expect("a byte-backed icon must map to Some(spec)");
        let path = spec
            .file_path
            .as_ref()
            .expect("a byte-backed icon spec must carry a file path");

        assert!(path.exists(), "the icon temp file must exist on disk");
        let written = std::fs::read(path).expect("the icon temp file must be readable");
        assert_eq!(
            written, png,
            "the temp file must contain the EXACT bytes the icon supplied"
        );
        assert!(
            !spec.identifier.is_empty(),
            "the attachment identifier must be non-empty"
        );

        // Best-effort cleanup of the test artifact (production leaves it for the
        // OS to copy; the test removes its own).
        let _ = std::fs::remove_file(path);
    }

    /// Two byte-backed icons map to DISTINCT temp paths + identifiers — the
    /// process-id + atomic-counter scheme must not collide across calls (so two
    /// concurrent posts do not clobber each other's icon file).
    #[test]
    fn icon_to_attachment_spec_bytes_paths_are_unique() {
        let a = icon_to_attachment_spec(Some(&NotificationIcon::Bytes(vec![1]))).expect("spec a");
        let b = icon_to_attachment_spec(Some(&NotificationIcon::Bytes(vec![2]))).expect("spec b");
        assert_ne!(
            a.file_path, b.file_path,
            "distinct icon writes must use distinct temp paths"
        );
        assert_ne!(
            a.identifier, b.identifier,
            "distinct icon writes must use distinct attachment identifiers"
        );
        if let Some(p) = a.file_path {
            let _ = std::fs::remove_file(p);
        }
        if let Some(p) = b.file_path {
            let _ = std::fs::remove_file(p);
        }
    }

    /// `icon=SystemTemplate(name)` → a spec with the resolved
    /// `openapp.notification.icon.system.<name>` identifier and NO file URL (an
    /// SF-Symbol name is not a synthesizable file path).
    #[test]
    fn icon_to_attachment_spec_system_template_resolves_identifier() {
        let icon = NotificationIcon::SystemTemplate("bell.fill".to_owned());
        let spec = icon_to_attachment_spec(Some(&icon))
            .expect("a system-template icon must map to Some(spec)");
        assert_eq!(
            spec.identifier, "openapp.notification.icon.system.bell.fill",
            "the system-template identifier must be the resolved, name-derived id"
        );
        assert!(
            spec.file_path.is_none(),
            "a system-template icon resolves no file URL in v0.1"
        );
    }

    /// `icon=Bytes(vec![])` (a degenerate empty payload) still maps to
    /// `Some(spec)` with a real zero-length file on disk — the mapping hands an
    /// empty/degenerate icon to the OS to accept-or-reject rather than
    /// short-circuiting it in Rust (the `std::fs::write` of `&[]` succeeds).
    #[test]
    fn icon_to_attachment_spec_empty_bytes_writes_zero_length_file() {
        let spec = icon_to_attachment_spec(Some(&NotificationIcon::Bytes(Vec::new())))
            .expect("an empty byte payload still maps to Some(spec)");
        let path = spec
            .file_path
            .as_ref()
            .expect("a byte-backed icon spec must carry a file path");
        assert!(path.exists(), "the (zero-length) icon temp file must exist");
        let written = std::fs::read(path).expect("the icon temp file must be readable");
        assert!(
            written.is_empty(),
            "an empty-bytes icon must write a zero-length file, got {} bytes",
            written.len()
        );
        let _ = std::fs::remove_file(path);
    }

    // ── A5-02: category-registration union (the CategoryRegistry seam `post` uses) ──

    /// Build a `UNNotificationCategory` with one action — the object shape `post`
    /// hands the registry.
    fn make_category(id: &str, action_id: &str) -> Retained<UNNotificationCategory> {
        // TESTED-BY: openapp-platform-services::macos::notification::tests::category_registry_registers_the_union_across_posts
        // SAFETY: `actionWithIdentifier:title:options:` is the Apple-documented
        // action factory; the `&NSString`s are live locals; `empty()` is the
        // documented no-options value.
        let action = unsafe {
            UNNotificationAction::actionWithIdentifier_title_options(
                &NSString::from_str(action_id),
                &NSString::from_str("Label"),
                UNNotificationActionOptions::empty(),
            )
        };
        let actions = NSArray::from_id_slice(&[action]);
        let empty: &[Retained<NSString>] = &[];
        let intents: Retained<NSArray<NSString>> = NSArray::from_id_slice(empty);
        // TESTED-BY: openapp-platform-services::macos::notification::tests::category_registry_registers_the_union_across_posts
        // SAFETY: `categoryWithIdentifier:actions:intentIdentifiers:options:` is the
        // Apple-documented category factory; all args are live objects; `empty()` is
        // the documented no-options value.
        unsafe {
            UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
                &NSString::from_str(id),
                &actions,
                &intents,
                UNNotificationCategoryOptions::empty(),
            )
        }
    }

    /// The identifiers of every category in a set, sorted.
    fn category_set_ids(set: &NSSet<UNNotificationCategory>) -> Vec<String> {
        let mut ids: Vec<String> = set
            .to_vec()
            .iter()
            // TESTED-BY: openapp-platform-services::macos::notification::tests::category_registry_registers_the_union_across_posts
            // SAFETY: `identifier()` is an infallible Apple-documented accessor on a
            // live `UNNotificationCategory` kept alive by the set.
            .map(|c| unsafe { c.identifier() }.to_string())
            .collect();
        ids.sort();
        ids
    }

    /// The category-union invariant: a second action-bearing post must register the
    /// UNION of every live category, not replace the set with a one-element set. A
    /// one-element set from the second `register` would deregister `cat-a` and strip
    /// its banner's buttons. Reverting
    /// `CategoryRegistry::register` to `NSSet::setWithObject(&category)` re-REDs the
    /// `count() == 2` assertion.
    #[test]
    fn category_registry_registers_the_union_across_posts() {
        let reg = CategoryRegistry::new();

        let set_a = reg.register("cat-a".to_string(), make_category("cat-a", "reply"));
        assert_eq!(
            set_a.count(),
            1,
            "the first post registers exactly its category"
        );
        assert_eq!(reg.live_ids(), vec!["cat-a".to_string()]);

        let set_b = reg.register("cat-b".to_string(), make_category("cat-b", "snooze"));
        assert_eq!(
            set_b.count(),
            2,
            "the second post must register the UNION of both categories, not replace"
        );
        assert_eq!(
            category_set_ids(&set_b),
            vec!["cat-a".to_string(), "cat-b".to_string()],
            "both categories must be present in the registered set so cat-a keeps its buttons"
        );
        assert_eq!(
            reg.live_ids(),
            vec!["cat-a".to_string(), "cat-b".to_string()]
        );
    }

    /// Re-registering the SAME category id REPLACES rather than duplicates — the
    /// union stays one entry per id (an app that re-posts a declared `category`
    /// must not grow the set unboundedly).
    #[test]
    fn category_registry_replaces_same_id_without_duplicating() {
        let reg = CategoryRegistry::new();
        reg.register("cat".to_string(), make_category("cat", "v1"));
        let set = reg.register("cat".to_string(), make_category("cat", "v2"));
        assert_eq!(
            set.count(),
            1,
            "re-registering the same id must not duplicate"
        );
        assert_eq!(reg.live_ids(), vec!["cat".to_string()]);
    }

    // ── A5-03: user_info round-trip through the UN content userInfo dictionary ──

    /// The `user_info` round-trip invariant: an app `user_info` map serialized into
    /// the UN content's `userInfo` (post side) and read back off the response
    /// (delegate side) survives verbatim, so `with_user_info` is not decorative.
    /// Reverting `string_map_from_user_info` to
    /// `HashMap::new()` (or `user_info_to_nsdictionary` to an empty dict) re-REDs
    /// this equality.
    #[test]
    fn user_info_round_trips_string_pairs_through_nsdictionary() {
        let mut src = HashMap::new();
        src.insert("orderId".to_string(), "A-42".to_string());
        src.insert("kind".to_string(), "reply".to_string());

        let dict = user_info_to_nsdictionary(&src);
        let back = string_map_from_user_info(&dict);

        assert_eq!(
            back, src,
            "the app user_info must survive the NSDictionary round-trip verbatim"
        );
    }

    /// An empty `user_info` yields an empty dictionary (and an empty read-back) —
    /// the `!is_empty()` guard in `post` skips `setUserInfo:` in this case, so no
    /// empty dictionary clobbers the content.
    #[test]
    fn user_info_empty_maps_to_empty_dictionary() {
        let dict = user_info_to_nsdictionary(&HashMap::new());
        assert_eq!(dict.len(), 0);
        assert!(string_map_from_user_info(&dict).is_empty());
    }

    /// The read side keeps ONLY `NSString → NSString` entries: the OS injects
    /// non-string system keys/values into a delivered notification's `userInfo`,
    /// and the `is_kind_of::<NSString>()` guard must drop them (and never panic on a
    /// non-string value). Pins the filter — a naive convert-everything would fail
    /// here (or crash on the cast).
    #[test]
    fn string_map_from_user_info_filters_non_string_values() {
        let k_kept = NSString::from_str("kept");
        let k_dropped = NSString::from_str("dropped");
        let v_str = NSString::from_str("value");
        // TESTED-BY: openapp-platform-services::macos::notification::tests::string_map_from_user_info_filters_non_string_values
        // SAFETY: `NSString`'s superclass IS `NSObject` (Super = NSObject), so
        // upcasting the `Retained` to its superclass is sound.
        let v_str_obj: Retained<NSObject> = unsafe { Retained::cast::<NSObject>(v_str) };
        // A non-string value (a bare NSObject stands in for an OS-injected system
        // value that is not an NSString).
        let v_non_str: Retained<NSObject> = NSObject::new();

        let keys: [&NSString; 2] = [&k_kept, &k_dropped];
        let vals: [Retained<NSObject>; 2] = [v_str_obj, v_non_str];
        let dict: Retained<NSDictionary<NSString, NSObject>> =
            NSDictionary::from_id_slice(&keys, &vals);

        // TESTED-BY: openapp-platform-services::macos::notification::tests::string_map_from_user_info_filters_non_string_values
        // SAFETY: `NSDictionary`'s generic parameters are Rust-side phantom — the
        // runtime object is a plain `NSDictionary` — so reinterpreting the typed
        // reference as the untyped `&NSDictionary` the delegate read path receives
        // from `userInfo()` is sound.
        let untyped: &NSDictionary =
            unsafe { &*(&*dict as *const NSDictionary<NSString, NSObject> as *const NSDictionary) };
        let map = string_map_from_user_info(untyped);

        assert_eq!(map.len(), 1, "only the string→string pair must survive");
        assert_eq!(map.get("kept").map(String::as_str), Some("value"));
        assert!(
            !map.contains_key("dropped"),
            "a non-string value must be filtered out"
        );
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_bundle_check_for_test() {
    BUNDLED_OVERRIDE.with(|value| value.set(None));
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform_services::macos::notification::bundle_override",
        Affinity::OwnerThread,
        &["openapp_platform_services::macos::notification::BUNDLED_OVERRIDE"],
        reset_bundle_check_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_bundle_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        BUNDLED_OVERRIDE.with(|c| c.set(Some(true)));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::macos::notification::bundle_override"])
            .unwrap();
        assert_eq!(BUNDLED_OVERRIDE.with(|c| c.get()), None);
    });
}
