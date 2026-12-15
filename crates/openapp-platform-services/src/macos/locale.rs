//! macOS `NSCurrentLocaleDidChangeNotification` observer — production
//! [`LocaleSource`] real implementation (OS locale plumbing).
//!
//! # SAFETY
//!
//! This module bridges Rust → Foundation via `objc2 0.5` +
//! `objc2-foundation 0.2`. Every `unsafe { ... }` block carries a per-block
//! `// SAFETY:` comment naming the contract that makes it sound (Apple-documented
//! behavior, lifetime rules, thread safety), mirroring the discipline in
//! `crates/openapp-platform-services/src/macos/power.rs`.
//!
//! # Bridges used
//!
//! - `NSLocale::preferredLanguages()` — Apple-documented class accessor;
//!   returns a non-null `Retained<NSArray<NSString>>` of the user's ordered
//!   language preference list (the OS data source for the DD2 ordered list).
//! - `NSNotificationCenter::defaultCenter()` — the DEFAULT center (DD5).
//!   `NSCurrentLocaleDidChangeNotification` is posted through the **default**
//!   center, NOT the `NSWorkspace` notification center `power.rs` uses for
//!   sleep/wake. This is a deliberate divergence from the `power.rs` template —
//!   locale-change notifications are NOT delivered on the workspace center.
//! - `NSNotificationCenter::addObserver:selector:name:object:` — the classic
//!   selector-based observer pattern. Does NOT retain the observer (Apple's
//!   documented contract); the `LocaleObserver` instance is kept alive by the
//!   `Retained<LocaleObserver>` stored in the `MacosLocaleSource` struct, and
//!   `removeObserver:name:object:` is called from `Drop` to deregister before
//!   the `Retained` drops.
//! - `declare_class!` produces an `NSObject` subclass with one selector method
//!   (`localeDidChange:`); the `Ivars` carry the `Signal<Vec<Locale>>` the
//!   callback writes into.
//!
//! # Main-thread affinity
//!
//! `NSCurrentLocaleDidChangeNotification` is delivered on the thread that posts
//! it; in production AppKit posts it on the main thread (the runloop's main
//! thread). The `LocaleObserver` is declared `MainThreadOnly` per the
//! `Mutability` setting so the type system enforces the contract at the producer
//! end; the `Signal<Vec<Locale>>` it writes is `!Send` and main-thread-pinned
//! per `crates/openapp-signals/src/signal.rs`.
//!
//! # Drop discipline
//!
//! `MacosLocaleSource`'s observer is stored on the struct (not leaked) so
//! callers can drop the source explicitly (e.g. tests that construct + drop
//! multiple sources in sequence). The `Drop` impl calls
//! `removeObserver:name:object:` for `NSCurrentLocaleDidChangeNotification`
//! BEFORE the `Retained<LocaleObserver>` releases — satisfying the "no observer
//! notifications after the observer deallocates" Apple contract. The witness's
//! post-after-drop leg pins exactly this.

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{declare_class, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSCurrentLocaleDidChangeNotification, NSLocale, NSNotification,
    NSNotificationCenter, NSObjectProtocol, NSString,
};

use openapp_geo::Locale;
use openapp_signals::Signal;

use crate::locale::LocaleSource;

/// Read the live OS `NSLocale::preferredLanguages()` into the ordered
/// `Vec<Locale>` the production signal carries (DD2): one [`Locale`] per
/// parseable BCP-47 tag, in preference order, skipping any tag
/// `openapp_geo::Locale::from_str` rejects (with a `log::warn`), and falling
/// back to `vec![Locale::EN_US]` when the parsed list is empty.
///
/// Used both for the construction-time seed and inside the change callback, so
/// the seeded value and the post-notification value are parsed identically.
fn read_preferred_locales() -> Vec<Locale> {
    // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
    // SAFETY: `preferredLanguages()` is an Apple-documented class accessor
    // returning an autoreleased, non-null `NSArray<NSString>`.
    let langs: Retained<NSArray<NSString>> = unsafe { NSLocale::preferredLanguages() };
    let tags: Vec<String> = langs.iter().map(|t| t.to_string()).collect();
    crate::locale::parse_preferred_tags(tags.iter().map(String::as_str))
}

/// The user's REGION setting: System Settings → Region, read from
/// `NSLocale.autoupdatingCurrentLocale.countryCode` — independent of the
/// preferred-languages list. `countryCode`, not `regionCode`: the project's
/// deployment floor is macOS 11 and `regionCode` exists from macOS 13 (a
/// selector macOS 11/12 does not answer); `countryCode` exists from 10.12 and is
/// only deprecated.
#[allow(deprecated)]
fn read_region() -> Option<String> {
    // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
    // SAFETY: `autoupdatingCurrentLocale()` is an Apple-documented class
    // accessor returning a non-null locale; `countryCode` returns a nullable
    // NSString.
    let code = unsafe { NSLocale::autoupdatingCurrentLocale().countryCode() }?;
    let code = code.to_string();
    (!code.is_empty()).then_some(code)
}

/// Ivars carried by every [`LocaleObserver`] instance — the
/// `Signal<Vec<Locale>>` the notification callback writes into.
///
/// `RefCell` is required because `declare_class!`'s selector methods take
/// `&self` (Objective-C's `instancemethod` semantics), and `Signal::set` writes
/// through an immutable receiver. The `RefCell` lets the callback clone the
/// signal handle inside an immutable receiver borrow — mirrors
/// `crates/openapp-platform-services/src/macos/power.rs`'s `SleepObserverIvars`
/// shape.
pub(crate) struct LocaleObserverIvars {
    signal: RefCell<Signal<Vec<Locale>>>,
    /// The user's region setting, re-read on the same notification.
    region: RefCell<Signal<Option<String>>>,
}

declare_class!(
    /// `NSNotificationCenter` observer for `NSCurrentLocaleDidChangeNotification`.
    /// Subclasses `NSObject`; declares one selector method (`localeDidChange:`)
    /// that Foundation's notification dispatch calls when the user's locale or
    /// input language changes.
    pub(crate) struct LocaleObserver;

    // SAFETY:
    // - Superclass `NSObject` has no subclassing requirements.
    // - `MainThreadOnly` matches Foundation's documented main-thread delivery
    //   contract for the AppKit-posted locale-change notification.
    // - `LocaleObserver` does NOT implement `Drop`. The
    //   `MacosLocaleSource::drop` impl calls `removeObserver:name:object:`
    //   BEFORE the `Retained<LocaleObserver>` releases, so the destructor-
    //   ordering contract is satisfied at the source-struct boundary rather
    //   than inside the observer subclass itself.
    unsafe impl ClassType for LocaleObserver {
        type Super = objc2_foundation::NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppLocaleObserver";
    }

    impl DeclaredClass for LocaleObserver {
        type Ivars = LocaleObserverIvars;
    }

    unsafe impl NSObjectProtocol for LocaleObserver {}

    unsafe impl LocaleObserver {
        /// `NSCurrentLocaleDidChangeNotification` callback. Foundation
        /// dispatches this on the main thread when the user's locale / input
        /// language changes.
        ///
        /// Re-reads `NSLocale::preferredLanguages()`, parses each tag via
        /// `openapp_geo::Locale::from_str` (skip-unparsable + en-US fallback per
        /// DD2), and `Signal::set`s the resulting ordered `Vec<Locale>`. The
        /// umbrella bridge effect re-fires on the next
        /// `SignalRuntime::flush()` and pushes the list into RFC-4647
        /// negotiation.
        ///
        /// The `_notif` argument is the standard `NSNotification` payload; we
        /// don't inspect it because the notification name is the only
        /// discriminator we need (the selector binding pre-filters by name via
        /// `addObserver:selector:name:object:`).
        #[method(localeDidChange:)]
        fn locale_did_change(&self, _notif: &NSNotification) {
            let locales = read_preferred_locales();
            self.ivars().signal.borrow().set(locales);
            let region = read_region();
            if self.ivars().region.borrow().peek() != region {
                self.ivars().region.borrow().set(region);
            }
        }
    }
);

impl LocaleObserver {
    /// Construct a new observer bound to `signal`. Main-thread-only.
    fn new(
        signal: Signal<Vec<Locale>>,
        region: Signal<Option<String>>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(LocaleObserverIvars {
            signal: RefCell::new(signal),
            region: RefCell::new(region),
        });
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2
        // construction pattern; the ivars are populated via `set_ivars`
        // immediately above, satisfying the `DeclaredClass::Ivars` contract.
        unsafe { msg_send_id![super(this), init] }
    }
}

/// macOS production [`LocaleSource`] real implementation.
///
/// Registers one `NSNotificationCenter` observer for
/// `NSCurrentLocaleDidChangeNotification` on the **default** notification center
/// (DD5 — distinct from the `NSWorkspace` center `MacosPowerService` uses); the
/// callback re-reads `NSLocale::preferredLanguages()` and `Signal::set`s the
/// parsed ordered `Vec<Locale>` that the umbrella bridge
/// subscribes to.
///
/// # Construction
///
/// `MacosLocaleSource::new()` must be called on the main thread;
/// `MainThreadMarker::new()` returns `None` off-main and the constructor returns
/// `None` (graceful no-op, matching `MacosPowerService::new`). The signal is
/// allocated under the currently-active `SignalScope` and **seeded** with an
/// initial `preferredLanguages` read, so a subscriber sees a non-empty list
/// before any notification fires.
///
/// # Drop
///
/// `Drop` calls `removeObserver:name:object:` for
/// `NSCurrentLocaleDidChangeNotification` BEFORE the `Retained<LocaleObserver>`
/// releases — satisfying Apple's "no observer notifications after dealloc"
/// contract.
#[must_use = "Dropping this owner removes its live registration; retain it for the registration lifetime"]
pub struct MacosLocaleSource {
    /// Backing signal: an owning handle, stored by value, no `RefCell`
    /// indirection.
    signal: Signal<Vec<Locale>>,
    /// The user's region setting, seeded and re-read on change.
    region: Signal<Option<String>>,
    /// Retained reference to the observer instance. Dropping the
    /// `MacosLocaleSource` deregisters via `removeObserver:name:object:` THEN
    /// releases this Retained — preventing late callbacks.
    observer: Retained<LocaleObserver>,
    /// Retained reference to the DEFAULT notification center used for both
    /// registration and deregistration. Cached so `Drop` doesn't have to
    /// re-fetch the singleton.
    notification_center: Retained<NSNotificationCenter>,
}

impl MacosLocaleSource {
    /// Construct a new `MacosLocaleSource`, seeding the signal with an initial
    /// `preferredLanguages` read and registering an observer for
    /// `NSCurrentLocaleDidChangeNotification` on the DEFAULT notification
    /// center. Returns `None` when called off the main thread.
    pub fn new() -> Option<Self> {
        let mtm = crate::MainThread::current()?;
        Some(Self::new_on_main_thread(mtm))
    }

    /// Construct a new `MacosLocaleSource` given an explicit `MainThreadMarker`.
    /// Callers holding an `mtm` (e.g. the `openapp-platform::run_app` startup
    /// path that has already constructed `NSApp`) prefer this entry point.
    ///
    /// Seeds the signal with the initial `preferredLanguages` read (en-US
    /// fallback on an empty OS read), then registers the change observer.
    pub(crate) fn new_on_main_thread(mtm: crate::MainThread) -> Self {
        let mtm = mtm.marker();
        // Seed with the current OS preference list so a subscriber sees a
        // non-empty ordered list before any notification (DD2 fallback covers
        // the empty-OS-read edge).
        let signal = Signal::<Vec<Locale>>::new(read_preferred_locales());
        let region = Signal::<Option<String>>::new(read_region());
        let observer = LocaleObserver::new(signal.clone(), region.clone(), mtm);

        // DD5: register on the DEFAULT center — `NSCurrentLocaleDidChangeNotification`
        // is posted through `NSNotificationCenter::defaultCenter()`, NOT the
        // `NSWorkspace` center `power.rs` uses. Blind-copying power.rs's center
        // here would make the observer never fire.
        //
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY: `NSNotificationCenter::defaultCenter()` is the Apple-documented
        // process-singleton default center; returns a non-null Retained whose
        // lifetime is the process's.
        let center: Retained<NSNotificationCenter> =
            unsafe { NSNotificationCenter::defaultCenter() };

        // Register the locale-change observer. The `selector` is
        // `localeDidChange:` (one NSNotification argument), declared on
        // `LocaleObserver` via `#[method(localeDidChange:)]` above. The `name`
        // arg restricts delivery to `NSCurrentLocaleDidChangeNotification` only;
        // passing `None` for `object` means "any sender".
        //
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY:
        // - `observer.as_ref()` is a live `&LocaleObserver` (just constructed;
        //   `Retained` keeps it alive across the call). Upcast to `&AnyObject`
        //   via the `as_ref` + the standard `AnyObject` Deref chain.
        // - `sel!(localeDidChange:)` is the static selector for the
        //   `#[method(localeDidChange:)]` declaration above; the selector
        //   string matches what Foundation uses when posting the notification.
        // - `NSCurrentLocaleDidChangeNotification` is the static
        //   `NSNotificationName` constant from objc2-foundation; non-null +
        //   `'static`.
        // - Apple's contract: `addObserver:selector:name:object:` does NOT
        //   retain the observer. The `MacosLocaleSource` struct keeps the
        //   `Retained<LocaleObserver>` alive; `Drop` calls `removeObserver:`
        //   BEFORE releasing.
        unsafe {
            let obs_ref: &AnyObject = observer.as_ref().as_ref();
            center.addObserver_selector_name_object(
                obs_ref,
                sel!(localeDidChange:),
                Some(NSCurrentLocaleDidChangeNotification),
                None,
            );
        }

        Self {
            signal,
            region,
            observer,
            notification_center: center,
        }
    }
}

impl Drop for MacosLocaleSource {
    fn drop(&mut self) {
        // Deregister the observer before the `Retained<LocaleObserver>`
        // releases, so a notification posted after the source drops drives no
        // further write into the (now-released) signal graph. The witness's
        // post-after-drop leg pins exactly this.
        //
        // TESTED-BY: openapp-platform-services::notification_unbundled_smoke::notification_unbundled_smoke
        // SAFETY:
        // - `self.notification_center` is a live `Retained<NSNotificationCenter>`
        //   captured at construction (default-center singleton; process-lifetime).
        // - `self.observer.as_ref()` is the same observer instance passed to
        //   `addObserver:`; uniquely identifies the observer-name pair for
        //   removal.
        // - `removeObserver:name:object:` is Apple-documented safe to call from
        //   the main thread (the framework's runtime contract); it deregisters
        //   the observer for the named notification on the default center.
        unsafe {
            let obs_ref: &AnyObject = self.observer.as_ref().as_ref();
            self.notification_center.removeObserver_name_object(
                obs_ref,
                Some(NSCurrentLocaleDidChangeNotification),
                None,
            );
        }
    }
}

impl LocaleSource for MacosLocaleSource {
    fn region_signal(&self) -> Signal<Option<String>> {
        self.region.clone()
    }

    fn locales_signal(&self) -> Signal<Vec<Locale>> {
        self.signal.clone()
    }
}

// Suppress unused import warning when `NSObjectProtocol` is only used inside
// the `declare_class!` macro expansion. The protocol marker is load-bearing for
// the class declaration.
#[allow(dead_code)]
type _NSObjectProtocolUsed = dyn NSObjectProtocol;

// Suppress unused import warning when `ProtocolObject` is only used inside the
// `declare_class!` macro expansion. Kept as an explicit type alias for
// documentation clarity.
#[allow(dead_code)]
type _ProtocolObjectUsed = ProtocolObject<dyn NSObjectProtocol>;
