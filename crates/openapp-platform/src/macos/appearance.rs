//! macOS NSAppearance KVO observer for `Theme::system_signal()`'s
//! dark-mode auto-follow body.
//!
//! # SAFETY
//!
//! This module bridges Rust → AppKit via `objc2 0.5` + `objc2-app-kit 0.2`.
//! Every `unsafe { ... }` block carries a per-block `// SAFETY:` comment
//! naming the contract that makes it sound (Apple-documented behavior,
//! lifetime rules, thread safety) per `crates/openapp-platform/src/macos/
//! mod.rs:1-23` discipline.
//!
//! Bridges used:
//!
//! - `objc2_app_kit::NSApp(mtm)` — returns the shared
//!   `Retained<NSApplication>` scoped to the calling main thread; the
//!   `mtm: MainThreadMarker` argument encodes main-thread affinity at
//!   the type level (Apple-documented, returns the canonical singleton).
//! - `NSApplication::effectiveAppearance()` — Apple-documented to return
//!   a non-null `Retained<NSAppearance>`; thread-safe per the
//!   NSAppearance.h header comments (`@property` is `readonly`,
//!   `nonatomic`).
//! - `NSObject::addObserver:forKeyPath:options:context:` — KVO
//!   registration; does NOT retain the observer (Apple's documented
//!   contract). We `Box::leak` the observer instance so its lifetime is
//!   the process's; `NSApp` also lives for the process lifetime, so the
//!   "remove before dealloc" KVO contract is vacuously satisfied.
//! - `declare_class!` produces an `NSObject` subclass with an
//!   `observeValueForKeyPath:ofObject:change:context:` override; the
//!   `Ivars` carry the `Signal<Theme>` that the callback writes into.
//!   The subclass is `MainThreadOnly` per the `Mutability` declaration
//!   below — the NSAppearance KVO callback always fires on the main
//!   thread (Apple-documented; AppKit's autorelease pool delivers
//!   change-notifications on the runloop's main thread), so the type
//!   system + the runtime contract converge on main-thread access.
//!
//! # Production hot-path call site
//!
//! `Theme::system_signal()` is the production caller via the
//! `openapp-style::platform_bridge` hook. The bootstrap path is:
//!
//! ```text
//!   user code   :   WidgetApp::new(body).appearance(Appearance::Auto).run();
//!   widget      :   appearance(Auto) -> private appearance theme installer
//!   style       :   Theme::system_signal -> crate::platform_bridge::install_appearance_observer(signal)
//!   bridge      :   APPEARANCE_HOOK.is_set ? hook(signal) : enqueue(signal)
//!   platform    :   run_app -> register_appearance_observer_hook -> drain queue + set hook
//!   THIS MODULE :   install_observer(signal) -> declare_class!.attach -> KVO bind
//! ```

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;
use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{declare_class, msg_send, msg_send_id, mutability, ClassType, DeclaredClass};
use objc2_app_kit::{NSAppearance, NSApplication};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSKeyValueChangeKey, NSKeyValueChangeNewKey,
    NSKeyValueObservingOptions, NSObject, NSObjectNSKeyValueObserverRegistration, NSObjectProtocol,
    NSString,
};

use openapp_signals::Signal;
use openapp_style::Theme;

/// Ivars carried by every [`AppearanceObserver`] instance — the
/// `Signal<Theme>` the KVO callback writes into.
///
/// `RefCell` is required because `declare_class!`'s
/// `observeValueForKeyPath:` method takes `&self` (Objective-C's
/// `instancemethod` semantics), and `Signal::set` requires
/// `Signal<Theme>` by value (not by reference). The `RefCell` lets the
/// callback clone the signal handle inside an immutable receiver
/// borrow.
pub(crate) struct AppearanceObserverIvars {
    signal: RefCell<Signal<Theme>>,
}

declare_class!(
    /// NSAppearance KVO observer. Subclasses `NSObject`; overrides
    /// `observeValueForKeyPath:ofObject:change:context:`. Instances
    /// are OWNED by an [`AppearanceObserverGuard`] (held in a
    /// main-thread registry) whose `Drop` deregisters the observer via
    /// `removeObserver:forKeyPath:context:` BEFORE releasing it
    /// (so a teardown path exists rather than an unconditional
    /// `Retained::into_raw` leak).
    pub(crate) struct AppearanceObserver;

    // SAFETY:
    // - Superclass `NSObject` has no subclassing requirements.
    // - `MainThreadOnly` matches the KVO callback's main-thread
    //   delivery contract (Apple-documented).
    // - `AppearanceObserver` does NOT implement `Drop` on the objc2
    //   subclass itself. Teardown ordering (KVO deregistration BEFORE
    //   the underlying objc release) is handled by the owning
    //   `AppearanceObserverGuard`'s Rust `Drop`, which calls
    //   `removeObserver:forKeyPath:context:` while the `Retained`
    //   still holds the instance alive.
    unsafe impl ClassType for AppearanceObserver {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppAppearanceObserver";
    }

    impl DeclaredClass for AppearanceObserver {
        type Ivars = AppearanceObserverIvars;
    }

    unsafe impl NSObjectProtocol for AppearanceObserver {}

    unsafe impl AppearanceObserver {
        /// KVO change notification. Apple's NSObject KVO contract
        /// guarantees this fires whenever the observed key path
        /// (`effectiveAppearance`) changes. We read the new
        /// effective appearance from the `change` dictionary's
        /// `NSKeyValueChangeNewKey` slot and write the matching
        /// `Theme` into the signal.
        ///
        /// Per Pitfall 3: the callback fires on the main thread for
        /// NSAppearance changes — Apple's documented behavior.
        /// `Signal::set` asserts main-thread; if AppKit ever changes
        /// this contract, the assert surfaces the bug.
        #[method(observeValueForKeyPath:ofObject:change:context:)]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut c_void,
        ) {
            let Some(change_dict) = change else { return };
            // TESTED-BY: openapp-widget::native_window_macos::system_theme_follows_the_app_appearance_until_uninstalled
            // SAFETY: `NSKeyValueChangeNewKey` is a `'static`
            // NSString constant from objc2-foundation; `objectForKey:`
            // on `NSDictionary<NSKeyValueChangeKey, AnyObject>` takes
            // `&NSKeyValueChangeKey` (alias for `&NSString`) and
            // returns `Option<Retained<AnyObject>>`. The receiver
            // `change_dict` is a live `&NSDictionary` per the KVO
            // contract.
            let raw: Retained<AnyObject> = unsafe {
                let new_key: &NSString = NSKeyValueChangeNewKey;
                match change_dict.objectForKey(new_key) {
                    Some(v) => v,
                    None => return,
                }
            };
            // Downcast the AnyObject to NSAppearance. The documented
            // type of `effectiveAppearance` is NSAppearance, so the
            // cast succeeds in production; the defensive branch fires
            // only under platform bugs.
            //
            // TESTED-BY: openapp-widget::native_window_macos::system_theme_follows_the_app_appearance_until_uninstalled
            // SAFETY: `isKindOfClass:` is implemented by every
            // NSObject subclass (NSObjectProtocol). `AnyObject`
            // implements `Message` so `msg_send!` is sound. The
            // selector returns BOOL. `Retained::cast::<NSAppearance>`
            // is sound only after `isKindOfClass:` confirms the
            // runtime type.
            let appearance: Retained<NSAppearance> = unsafe {
                let any_ref: &AnyObject = &raw;
                let cls = <NSAppearance as ClassType>::class();
                let is_appearance: bool = msg_send![any_ref, isKindOfClass: cls];
                if !is_appearance {
                    return;
                }
                Retained::cast::<NSAppearance>(raw)
            };
            let theme = if is_dark_appearance(&appearance) {
                Theme::dark()
            } else {
                Theme::light()
            };
            self.ivars().signal.borrow().set(theme);
        }
    }
);

impl AppearanceObserver {
    /// Construct a new observer bound to `signal`. Main-thread-only.
    fn new(signal: Signal<Theme>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(AppearanceObserverIvars {
            signal: RefCell::new(signal),
        });
        // TESTED-BY: openapp-widget::native_window_macos::system_theme_follows_the_app_appearance_until_uninstalled
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2
        // construction pattern; the ivars are populated via
        // `set_ivars` immediately above, satisfying the
        // `DeclaredClass::Ivars` contract.
        unsafe { msg_send_id![super(this), init] }
    }
}

/// Determine whether `appearance` is the dark-aqua appearance.
///
/// Compares against `NSAppearanceNameDarkAqua` directly. Apple
/// recommends `bestMatchFromAppearancesWithNames:` to handle vibrant
/// and high-contrast variants, but for the binary dark-vs-light
/// classification the direct name compare is sufficient — the only
/// dark variants on macOS 10.14+ are `DarkAqua` /
/// `AccessibilityHighContrastDarkAqua` /
/// `VibrantDark` and they all map to `Theme::dark`.
pub(crate) fn is_dark_appearance(appearance: &NSAppearance) -> bool {
    // TESTED-BY: openapp-platform::macos::appearance::tests::is_dark_appearance_classifies_documented_dark_variants
    // SAFETY: `NSAppearance::name()` is Apple-documented to return a
    // non-null Retained NSString for any valid appearance instance.
    let name: Retained<NSString> = unsafe { appearance.name() };
    let name_str = name.to_string();
    // Match the documented dark-variant names. Anything else is light.
    matches!(
        name_str.as_str(),
        "NSAppearanceNameDarkAqua"
            | "NSAppearanceNameAccessibilityHighContrastDarkAqua"
            | "NSAppearanceNameVibrantDark"
    )
}

/// Read the current `NSApp.effectiveAppearance` synchronously and
/// return the matching `Theme`. Used by [`install_observer`] to seed
/// the signal with the *real* current appearance before the
/// asynchronous KVO updates fire.
fn read_current_theme(mtm: MainThreadMarker) -> Theme {
    let app = objc2_app_kit::NSApp(mtm);
    let appearance = app.effectiveAppearance();
    if is_dark_appearance(&appearance) {
        Theme::dark()
    } else {
        Theme::light()
    }
}

/// Resolve a [`MainThreadMarker`] for the appearance-observer install
/// path, catching off-main-thread misuse with a **named panic** in
/// debug builds.
///
/// **Runtime panic safety in the platform layer.**
/// The panic message's fixed tag substring is the load-bearing pin
/// matched by the diagnostic
/// `tests::require_main_thread_panics_off_main_in_debug_with_d2_l7_p3_3_2a_substring`
/// `#[should_panic(expected = ...)]` below (cfg-test-only; not an
/// intra-doc link). Mutation: change the substring and the
/// diagnostic fails RED with `expected substring "..." not found in
/// panic message`.
///
/// **Why the gate is at `MainThreadMarker::new()` rather than at the
/// `NSApp(mtm)` call site itself.** `objc2_app_kit::NSApp(mtm)`
/// internally invokes `NSApplication::sharedApplication(mtm)` which
/// constructs the NSApp singleton on first call + returns the
/// existing one on subsequent calls. The `mtm: MainThreadMarker`
/// parameter is the static proof of main-thread affinity — the
/// `NSApp(mtm)` call is statically unreachable without `mtm`. The
/// actual NSApp-construction failure mode is therefore the
/// `MainThreadMarker::new() -> None` path: no `mtm` ⇒ no `NSApp`
/// construction. This helper pins THAT path with a named panic.
///
/// **Release-build discipline.** Defensive panics in the
/// runloop are forbidden — the release path falls back to a `log::warn`
/// call plus a `None` return so a production main-thread misuse cannot
/// deadlock the runloop. Mirrors the
/// [`crate::macos::dialog::require_main_thread`] discipline (the
/// existing precedent for this debug-panic / release-log split).
fn require_main_thread_for_appearance_observer() -> Option<MainThreadMarker> {
    if let Some(mtm) = MainThreadMarker::new() {
        return Some(mtm);
    }
    #[cfg(debug_assertions)]
    panic!(
        "openapp-platform::macos::appearance: install_observer called \
         off the main thread (D2×L7 P3.3.2a — NSApp construction \
         requires MainThreadMarker; ARCH §13.1 single-event-loop \
         contract). Production main-thread guarantee comes through \
         openapp_platform::run_app's startup; this panic indicates a \
         test harness or user code reached install_observer from a \
         spawned thread."
    );
    #[cfg(not(debug_assertions))]
    {
        log::warn!(
            "openapp-platform::macos::appearance::install_observer \
             called off the main thread; observer NOT installed \
             (D2×L7 P3.3.2a release-build graceful no-op)"
        );
        None
    }
}

/// The key path observed on `NSApp` (`effectiveAppearance`). A module
/// constant so the install registration and the guard's deregistration
/// name the exact same key path (a mismatch would make
/// `removeObserver:forKeyPath:context:` a no-op + leave the observer
/// attached — Apple raises an exception when removing an unregistered
/// observer/key-path pair).
const APPEARANCE_KEY_PATH: &str = "effectiveAppearance";

/// Per-observer KVO context. A stable, non-null sentinel address shared
/// by `install_observer`'s registration and the guard's
/// deregistration. Apple's contract: `removeObserver:forKeyPath:context:`
/// must pass the SAME context the matching
/// `addObserver:forKeyPath:options:context:` used, so the two sites read
/// the address of one `static` to guarantee they agree. The value is
/// never dereferenced — only its identity matters.
static APPEARANCE_OBSERVER_CONTEXT: u8 = 0;

fn appearance_observer_context() -> *mut c_void {
    (&APPEARANCE_OBSERVER_CONTEXT as *const u8 as *mut c_void).cast()
}

/// Owns one installed [`AppearanceObserver`] together with the AppKit
/// object it is registered on, and DEREGISTERS the KVO observation on
/// `Drop` — the observer's removal path. While alive, the guard keeps
/// the observer retained (the `Retained` field) so the live KVO
/// registration always points at a valid instance; on drop it calls
/// `removeObserver:forKeyPath:context:` BEFORE the `Retained` releases
/// the instance, satisfying Apple's "remove before the observer
/// deallocs" KVO contract.
///
/// This replaces the previous `Retained::into_raw` leak: the observer
/// is still process-lifetime by default (the registry below holds the
/// guard until [`uninstall_observers`] is called), but a real teardown
/// path now exists so an observer whose backing `Signal<Theme>` scope
/// has been disposed can be detached instead of firing on a dead
/// slotmap key.
#[must_use = "Dropping this owner removes its live work or registration; retain it for that lifetime"]
struct AppearanceObserverGuard {
    /// The AppKit object being observed (`NSApp`). Retained so the
    /// deregistration receiver stays valid for the guard's lifetime.
    observed: Retained<NSApplication>,
    /// The observer instance. Retained so the live KVO registration
    /// references a valid object; released only after deregistration
    /// in `Drop`.
    observer: Retained<AppearanceObserver>,
}

impl Drop for AppearanceObserverGuard {
    fn drop(&mut self) {
        let key_path = NSString::from_str(APPEARANCE_KEY_PATH);
        // TESTED-BY: openapp-widget::native_window_macos::system_theme_follows_the_app_appearance_until_uninstalled
        // SAFETY:
        // - `self.observed: Retained<NSApplication>` is the same live
        //   receiver the matching `addObserver:...` registration used
        //   (captured at install time); it is retained for the guard's
        //   whole lifetime, so it is valid here.
        // - `self.observer` is the exact instance that was registered;
        //   it is still retained (this `Drop` runs before the
        //   `Retained` field releases it).
        // - `key_path` reproduces the registration key path verbatim
        //   (`APPEARANCE_KEY_PATH`), and the context matches the
        //   registration's `appearance_observer_context()` — Apple
        //   requires the same (observer, keyPath, context) triple to
        //   remove an observation. Mismatched arguments would raise an
        //   NSException; equal arguments are the documented no-throw
        //   path.
        unsafe {
            self.observed.removeObserver_forKeyPath_context(
                self.observer.as_ref().as_super(),
                &key_path,
                appearance_observer_context(),
            );
        }
    }
}

thread_local! {
    /// Main-thread registry of installed observers. KVO + AppKit are
    /// main-thread-only (the install path is gated by
    /// `require_main_thread_for_appearance_observer`), so a
    /// `thread_local` on the main thread is the correct owner: it keeps
    /// every guard (hence every observer) alive for the process by
    /// default, while [`uninstall_observers`] drains it to run the
    /// deregistration `Drop`s on demand.
    static INSTALLED_OBSERVERS: RefCell<Vec<AppearanceObserverGuard>> =
        const { RefCell::new(Vec::new()) };
}

/// Deregister and release every installed NSAppearance KVO observer.
///
/// Drains the main-thread registry, running each
/// `AppearanceObserverGuard`'s `Drop` — which calls
/// `removeObserver:forKeyPath:context:` on `NSApp` before releasing the
/// observer. This is the observer teardown path: an observer whose
/// `Theme::system_signal()` scope has been disposed (or the whole app
/// shutting down) can be detached so a later OS appearance flip cannot
/// fire `Signal::set` on a dead slotmap key and abort the process.
///
/// Must be called on the main thread (KVO deregistration is
/// main-thread-only, matching the install path). A no-op when nothing
/// is installed.
#[cfg_attr(debug_assertions, inline(never))]
pub fn uninstall_observers() {
    INSTALLED_OBSERVERS.with(|registry| {
        let guards = std::mem::take(&mut *registry.borrow_mut());
        let count = guards.len();
        // Dropping `guards` here deregisters each observer via the
        // guard's `Drop`.
        drop(guards);
        if count > 0 {
            log::info!(
                "openapp-platform::macos::appearance: deregistered {count} \
                 NSAppearance KVO observer(s) (ledger #10 teardown)"
            );
        }
    });
}

/// Install the NSAppearance KVO observer on `NSApp`. The observer
/// writes `Theme::dark()` / `Theme::light()` into `signal` on every
/// system Appearance change.
///
/// **Ownership + teardown:** the observer is OWNED by
/// an `AppearanceObserverGuard` stashed in the main-thread
/// `INSTALLED_OBSERVERS` registry — NOT leaked via `Retained::into_raw`.
/// It is still process-lifetime by default (the registry holds it), but
/// a real removal path now exists: [`uninstall_observers`] drains the
/// registry, and each guard's `Drop` calls
/// `removeObserver:forKeyPath:context:` on `NSApp` BEFORE releasing the
/// observer. This lets an observer whose `Signal<Theme>` scope has been
/// disposed be detached, instead of left to fire `Signal::set` on a
/// dead slotmap key and abort the process on the next appearance flip.
///
/// **Main-thread requirement:** must be called on the main thread —
/// `NSApp.sharedApplication` requires a `MainThreadMarker`. The
/// `openapp-style::platform_bridge::register_appearance_observer_hook`
/// drain path is called from `run_app` which is itself main-thread
/// only.
///
/// **Panic-name pin.** The `MainThreadMarker::new()`
/// gate is routed through the module-private
/// `require_main_thread_for_appearance_observer` helper which
/// carries a fixed named-panic substring in debug builds; release
/// builds log a warning and return `None` instead.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_observer(signal: Signal<Theme>) {
    let Some(mtm) = require_main_thread_for_appearance_observer() else {
        return;
    };

    // Seed the signal with the real current appearance BEFORE
    // registering the KVO observer. This way `Theme::system_signal()`
    // returns a signal whose initial value reflects the actual system
    // state (not the placeholder `Theme::system()` light default).
    let current = read_current_theme(mtm);
    signal.set(current);

    // Construct the observer subclass instance bound to `signal`.
    let observer = AppearanceObserver::new(signal, mtm);

    // Register as a KVO observer on `NSApp.effectiveAppearance`.
    let app = objc2_app_kit::NSApp(mtm);
    let key_path = NSString::from_str(APPEARANCE_KEY_PATH);
    // TESTED-BY: openapp-widget::native_window_macos::system_theme_follows_the_app_appearance_until_uninstalled
    // SAFETY:
    // - `app: Retained<NSApplication>` is a live receiver per
    //   `NSApp(mtm)`'s contract.
    // - `observer: &AppearanceObserver` is a live NSObject subclass
    //   instance (just constructed).
    // - `key_path: &NSString` is a live NSString carrying
    //   `APPEARANCE_KEY_PATH` — the exact key path the guard's `Drop`
    //   reproduces for `removeObserver:forKeyPath:context:`.
    // - `NSKeyValueObservingOptions::New` is the documented option
    //   that delivers the new value via the `change` dict's
    //   `NSKeyValueChangeNewKey` slot — what our `observe_value:`
    //   override reads.
    // - `context: appearance_observer_context()` is a stable non-null
    //   sentinel (the address of `APPEARANCE_OBSERVER_CONTEXT`); the
    //   guard's deregistration passes the SAME value so the
    //   (observer, keyPath, context) triple matches exactly.
    // - Apple's KVO contract: `addObserver:forKeyPath:options:context:`
    //   does NOT retain the observer — the `AppearanceObserverGuard`
    //   below keeps it retained for as long as the registration is
    //   live, and deregisters it before releasing it on teardown.
    unsafe {
        app.addObserver_forKeyPath_options_context(
            observer.as_ref().as_super(),
            &key_path,
            NSKeyValueObservingOptions::NSKeyValueObservingOptionNew,
            appearance_observer_context(),
        );
    }

    // Own the observer via a guard in the main-thread registry instead
    // of leaking it with `Retained::into_raw`. The guard keeps both the
    // observed `NSApp` and the observer retained for the live
    // registration, and its `Drop` (run by `uninstall_observers`)
    // deregisters via `removeObserver:forKeyPath:context:` BEFORE
    // releasing the observer — the ledger #10 removal path.
    let guard = AppearanceObserverGuard {
        observed: app,
        observer,
    };
    INSTALLED_OBSERVERS.with(|registry| registry.borrow_mut().push(guard));

    log::info!(
        "openapp-platform::macos::appearance: NSAppearance KVO \
         observer installed (owned by AppearanceObserverGuard; \
         removable via uninstall_observers — ledger #10)"
    );
}

/// Register [`install_observer`] as the cross-crate hook in
/// `openapp-style::platform_bridge`. Called from
/// `openapp_platform::run_app`'s startup so user code that calls
/// `Theme::system_signal()` BEFORE `run_app` boots has its signal
/// auto-attached when the queue drains.
///
/// **P4-theme-fix3 Sub-A0** — also registers the synchronous
/// `NSAppearance` reader hook. The reader is consulted by
/// `Theme::system()` (the synchronous reader) to return a real
/// Dark/Light result on the main thread. Pre-registration (no
/// `run_app` boot yet) `Theme::system()` falls back to
/// `Theme::light()` per the documented Sub-A0 fallback contract.
///
/// Idempotent — last-write wins. Production code installs exactly
/// once via `run_app`; tests install/uninstall via
/// `test_support::SystemThemeBackend`.
pub fn register_appearance_observer_hook() {
    openapp_style::platform_bridge::register_appearance_observer_hook(Box::new(install_observer));
    // P4-theme-fix3 Sub-A0 — register the synchronous reader hook so
    // `Theme::system()` (the synchronous reader) can read NSAppearance
    // on the main thread. The reader defensively returns `false`
    // (light) when `MainThreadMarker::new()` fails — covering the
    // off-main-thread case + pre-AppKit-init case.
    openapp_style::platform_bridge::register_system_appearance_reader_hook(Box::new(
        read_system_appearance_is_dark,
    ));
}

/// **P4-theme-fix3 Sub-A0** — Synchronous NSAppearance reader.
///
/// Reads `NSApp.effectiveAppearance` on the main thread and returns
/// `true` when the host is in Dark mode. Returns `false` (Light)
/// for the off-main-thread case (`MainThreadMarker::new()` returns
/// `None`) — preserving the spec's "NSApp-not-yet-initialized
/// fallback returns false (light)" contract.
///
/// This function is the body of the cross-crate hook registered via
/// `openapp_style::platform_bridge::register_system_appearance_reader_hook`.
/// `Theme::system()` consults that hook synchronously.
fn read_system_appearance_is_dark() -> bool {
    // SAFETY: `MainThreadMarker::new()` is the objc2-documented
    // main-thread probe — returns `Some(mtm)` when the calling
    // thread is the OS-level main thread, `None` otherwise. Off-main-
    // thread callers (e.g., cargo-test workers) get the light
    // fallback per the Sub-A0 contract. NSApp construction requires
    // the main thread, so no `MainThreadMarker` ⇒ no `NSApp` read.
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let app = objc2_app_kit::NSApp(mtm);
    let appearance = app.effectiveAppearance();
    is_dark_appearance(&appearance)
}

/// Test-double for the seam test
/// `seam_theme_system_signal_macos_appearance_kvo`. Production swaps
/// in the real NSAppearance observer; tests swap in this mock to
/// drive synthetic Appearance changes without booting a real AppKit
/// runloop.
///
/// Intended use: stub the NSAppearance change source with this double,
/// trigger toggles in random order, and check that every toggle reaches
/// subscribers within one frame, with no spurious notifications when
/// Appearance hasn't changed.
#[cfg(any(test, feature = "__test-support"))]
#[allow(dead_code)] // consumers are in dev-deps / downstream test crates
pub mod test_support {
    use openapp_signals::Signal;
    use openapp_style::Theme;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Mock backend for the seam test. On `install_for_test`, replaces
    /// the cross-crate hook with one that captures the signal handle
    /// for the test's `set_dark` / `set_light` toggles.
    ///
    /// **Re-entrancy (Pitfall 7):** multiple `install_for_test`
    /// invocations are permitted; each replaces the prior hook. On
    /// `Drop`, clears the hook so the next test run sees a clean
    /// slate.
    #[must_use = "Dropping this owner removes its live work or registration; retain it for that lifetime"]
    pub struct SystemThemeBackend {
        /// Captured signals, in install order. The first signal is
        /// always the "current" one driven by `set_dark`.
        ///
        /// Wrapped in `Rc<RefCell<...>>` because the hook closure
        /// (which goes into the static `platform_bridge` hook slot) must
        /// be `'static` — it cannot borrow non-`'static` state from
        /// the `SystemThemeBackend` instance's stack frame. The `Rc`
        /// gives the closure a shared owner; the `RefCell` permits
        /// interior mutability across the test's `install_for_test`
        /// (where the closure-side appends) and `set_dark` (where the
        /// test-side reads).
        signals: Rc<RefCell<Vec<Signal<Theme>>>>,
    }

    impl SystemThemeBackend {
        /// Install the mock backend. Replaces the cross-crate
        /// appearance hook with one that captures every signal that
        /// passes through `Theme::system_signal()`'s install path.
        pub fn install_for_test() -> Self {
            let signals: Rc<RefCell<Vec<Signal<Theme>>>> = Rc::new(RefCell::new(Vec::new()));
            let signals_for_hook = signals.clone();
            openapp_style::platform_bridge::register_appearance_observer_hook(Box::new(
                move |signal: Signal<Theme>| {
                    signals_for_hook.borrow_mut().push(signal);
                },
            ));
            Self { signals }
        }

        /// Synchronously dispatch a synthetic Appearance change to
        /// every captured signal. `dark = true` writes
        /// `Theme::dark()`; `dark = false` writes `Theme::light()`.
        ///
        /// Mirrors the production KVO callback's
        /// `signal.set(theme)` write — same observable, same flush
        /// semantics. Tests assert that subscribers receive the new
        /// theme within one frame (`SignalRuntime::flush()` +
        /// `runtime.paint()`).
        pub fn set_dark(&self, dark: bool) {
            let theme = if dark { Theme::dark() } else { Theme::light() };
            for signal in self.signals.borrow().iter() {
                signal.set(theme.clone());
            }
        }

        /// Read the number of captured signals.
        ///
        /// Test diagnostic — the seam test asserts that exactly one
        /// signal is captured per `Theme::system_signal()` call.
        pub fn signal_count(&self) -> usize {
            self.signals.borrow().len()
        }
    }

    impl Drop for SystemThemeBackend {
        fn drop(&mut self) {
            // Re-entrancy (Pitfall 7): clear the hook so the next
            // test run installs cleanly.
            openapp_style::platform_bridge::clear_appearance_observer_hook();
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// P3.3.2a D2×L7 — named-panic diagnostic test
// ─────────────────────────────────────────────────────────────────────

/// Diagnostic — pins the named-panic substring for the
/// off-main-thread misuse path of
/// [`require_main_thread_for_appearance_observer`].
///
/// The property pinned is **runtime panic safety in the platform
/// layer**. The test asserts that the panic message contains the
/// helper's tag substring (the `should_panic` `expected` value), which is the
/// load-bearing pin: any future maker who edits the substring (or
/// removes the panic entirely) gets a RED test with
/// `expected substring "..." not found in panic message`.
///
/// **Why a spawned thread is the correct test fixture.** On macOS,
/// cargo-test dispatches each `#[test]` to a worker thread — NOT
/// the OS-level main thread. `MainThreadMarker::new()` therefore
/// returns `None` from inside the test body itself in this codebase
/// (verified empirically; the
/// `seam_theme_system_signal_macos_appearance_kvo` test routes
/// through a singleton worker thread for the same reason). We use
/// `std::thread::spawn` explicitly so the test does not accidentally
/// depend on the cargo-test thread's main-thread affinity — the
/// spawned worker is guaranteed off-main-thread regardless of how
/// cargo-test schedules the test body.
///
/// **Panic propagation.** `thread::spawn(...).join()` returns
/// `Result<T, Box<dyn Any + Send>>` — the `Err` arm carries the
/// panic payload. The test uses `std::panic::resume_unwind` (NOT
/// `.unwrap()` on the join result) to re-raise the original payload
/// into the test thread so `#[should_panic(expected = ...)]` can
/// substring-match against the message. A naive `.unwrap()` would
/// produce a SECOND panic whose message comes from `unwrap`'s
/// formatter — burying the helper's named substring and
/// false-failing the substring match.
#[cfg(test)]
mod tests {
    use super::*;

    /// **Panic-name pin.**
    ///
    /// Off-main-thread call to
    /// [`require_main_thread_for_appearance_observer`] panics in
    /// debug builds with a message containing the tag substring the
    /// `should_panic` attribute names.
    ///
    /// Release builds skip this test — the release path returns
    /// `None` silently (the panic-free production graceful no-op);
    /// a `#[should_panic]` test in release would
    /// false-fail.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "D2×L7 P3.3.2a")]
    fn require_main_thread_panics_off_main_in_debug_with_d2_l7_p3_3_2a_substring() {
        // `std::thread` import is scoped here (not at the module level) so
        // `cargo clippy --release` doesn't flag it as unused — the test fn
        // is `#[cfg(debug_assertions)]`-gated, so under release-mode clippy
        // the spawn-using body is gated out (P3.3.2a-fix1 / verifier finding
        // from P3.3.4b-fix2 cold audit).
        use std::thread;
        // Spawn a worker thread; `MainThreadMarker::new()` returns
        // None from any non-main thread (objc2 documented contract),
        // which trips the debug-build panic.
        let handle = thread::spawn(|| {
            // The call below panics in debug builds. The return value
            // (an `Option<MainThreadMarker>`) is unused because the
            // panic happens on the `None` arm before we reach this
            // line in the off-main-thread case.
            let _mtm = require_main_thread_for_appearance_observer();
        });
        // Join the worker; the `Err` arm of `Result` carries the panic
        // payload. `unwrap()` re-raises it into the test thread, where
        // `#[should_panic(expected = ...)]` catches it.
        //
        // Note: `JoinHandle::join` returns `Err(Box<dyn Any + Send>)`
        // on a panicked worker. We use `std::panic::resume_unwind`
        // to re-raise the original payload — this preserves the
        // panic message so `#[should_panic(expected = ...)]` can
        // substring-match against it.
        match handle.join() {
            Ok(()) => panic!(
                "P3.3.2a diagnostic invariant violated: the worker thread \
                 did NOT panic on off-main-thread call to \
                 require_main_thread_for_appearance_observer. This means \
                 either (a) MainThreadMarker::new() returned Some from a \
                 spawned thread (objc2 contract violation), or (b) the \
                 debug-build panic was removed from the helper. Either \
                 way, the D2×L7 pin is broken."
            ),
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    /// **Producer-edge classification oracle.**
    ///
    /// The KVO callback decodes `NSKeyValueChangeNewKey -> NSAppearance`
    /// and classifies dark-vs-light via [`is_dark_appearance`] (the
    /// match arm at appearance.rs:205-210), writing the matching `Theme`
    /// into the signal (`observe_value`: `if is_dark_appearance(&app)
    /// { Theme::dark() }`). The off-main-thread named-panic test above
    /// pins ONLY the main-thread gate — it never reaches this
    /// classification. This test pins the decode arm directly.
    ///
    /// Each documented dark variant must classify as dark; the canonical
    /// light variant must classify as light. Under the perturbation that
    /// inverts the match (DarkAqua -> Theme::light), the DarkAqua
    /// assertion fails RED.
    #[test]
    fn is_dark_appearance_classifies_documented_dark_variants() {
        use objc2_app_kit::{
            NSAppearanceNameAccessibilityHighContrastDarkAqua, NSAppearanceNameAqua,
            NSAppearanceNameDarkAqua, NSAppearanceNameVibrantDark,
        };

        // TESTED-BY: openapp-platform::macos::appearance::tests::is_dark_appearance_classifies_documented_dark_variants
        // SAFETY: these are Apple-documented extern `NSAppearanceName`
        // statics; reading them yields valid `&NSString` handles.
        // `appearanceNamed:` is a class method (no main-thread marker
        // required) returning the named appearance, or `None` if the
        // system does not vend it.
        let dark_aqua = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua })
            .expect("NSAppearanceNameDarkAqua must resolve on macOS 10.14+");
        assert!(
            is_dark_appearance(&dark_aqua),
            "NSAppearanceNameDarkAqua MUST classify as dark (the producer \
             edge writes Theme::dark for it — ARCH §8.5)"
        );

        // TESTED-BY: openapp-platform::macos::appearance::tests::is_dark_appearance_classifies_documented_dark_variants
        // SAFETY: `NSAppearanceNameVibrantDark` is an AppKit-exported constant `NSString`,
        // initialised when AppKit loads; reading the extern static is a plain load.
        let vibrant_dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameVibrantDark })
            .expect("NSAppearanceNameVibrantDark must resolve on macOS 10.14+");
        assert!(
            is_dark_appearance(&vibrant_dark),
            "NSAppearanceNameVibrantDark MUST classify as dark"
        );

        // TESTED-BY: openapp-platform::macos::appearance::tests::is_dark_appearance_classifies_documented_dark_variants
        // SAFETY: `NSAppearanceNameAccessibilityHighContrastDarkAqua` is an AppKit-exported
        // constant `NSString`, initialised when AppKit loads; reading the extern static is a plain
        // load.
        let hc_dark = NSAppearance::appearanceNamed(unsafe {
            NSAppearanceNameAccessibilityHighContrastDarkAqua
        })
        .expect("NSAppearanceNameAccessibilityHighContrastDarkAqua must resolve");
        assert!(
            is_dark_appearance(&hc_dark),
            "NSAppearanceNameAccessibilityHighContrastDarkAqua MUST classify as dark"
        );

        // TESTED-BY: openapp-platform::macos::appearance::tests::is_dark_appearance_classifies_documented_dark_variants
        // SAFETY: `NSAppearanceNameAqua` is an AppKit-exported constant `NSString`, initialised
        // when AppKit loads; reading the extern static is a plain load.
        let aqua = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua })
            .expect("NSAppearanceNameAqua must resolve");
        assert!(
            !is_dark_appearance(&aqua),
            "NSAppearanceNameAqua (the canonical light appearance) MUST \
             classify as light — the producer edge writes Theme::light"
        );
    }

    /// **Type-witness sibling** — `require_main_thread_for_appearance_observer`
    /// is reachable from the test module + returns the expected
    /// `Option<MainThreadMarker>` type. Static / type-only assertion;
    /// does NOT depend on the cargo-test thread's main-thread
    /// affinity (cargo-test on macOS dispatches to worker threads,
    /// so the helper returns `None` from inside this test body — but
    /// the test never INVOKES the helper; it only proves the
    /// signature via a `fn`-pointer coercion).
    ///
    /// Pins the helper's name + signature so a maker who renames or
    /// re-types it (e.g., changes the return to `MainThreadMarker`
    /// non-`Option`) gets a compile error here BEFORE the
    /// `should_panic` test above can be reached. The two tests
    /// together form the minimum pin shape: signature pin +
    /// substring pin.
    #[test]
    fn require_main_thread_helper_has_expected_signature() {
        // fn-pointer coercion — fails to compile if the helper's
        // signature drifts. Holding the binding behind a let avoids
        // the dead-code lint and makes the type-witness intent
        // visible.
        let helper: fn() -> Option<MainThreadMarker> = require_main_thread_for_appearance_observer;
        // Use the binding so clippy's `let_underscore_must_use` (and
        // any future read-after-write lint) cannot fire.
        let _ = helper;
    }

    // The pre-hook queue-then-drain mechanism witness
    // (`pending_signals_are_drained_into_hook_on_registration`, ARCH §8.5
    // pre-hook-queue contract) was relocated to its own integration binary
    // `tests/seam_appearance_pending_signal_drain.rs` by the openapp-platform
    // airtightness audit. It routes signal ops through a dedicated worker
    // thread, which collided with `openapp-signals`' global first-touch
    // main-thread pin (`runtime.rs:44`) in the shared `--lib` test binary —
    // a sibling test (`window.rs` / `find_bar.rs` / `ime_registry.rs` calling
    // `Signal::new` on a pool thread) won the pin first, so the worker tripped
    // `assert_main_thread`. As the sole runtime-toucher in its own binary the
    // worker wins the pin deterministically (the drain logic is unchanged and
    // was always green in isolation).
}
