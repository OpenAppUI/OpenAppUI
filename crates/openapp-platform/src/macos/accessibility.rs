//! macOS NSWorkspace accessibility-preferences backend.
//!
//! # `AccessibilityPreferences` macOS production path
//!
//! Reads the four NSWorkspace accessibility predicates that map to the
//! [`AccessibilityPreferencesSnapshot`] fields:
//!
//! | Snapshot field | NSWorkspace selector |
//! |---|---|
//! | `increase_contrast` | `accessibilityDisplayShouldIncreaseContrast` |
//! | `reduce_motion` | `accessibilityDisplayShouldReduceMotion` |
//! | `reduce_transparency` | `accessibilityDisplayShouldReduceTransparency` |
//! | `text_scale` | NSUserDefaults `AppleAccessibilityFontSizeScale` (sanitized; see [`sanitize_text_scale`]) |
//!
//! The three predicates are documented Apple-public API on
//! `NSWorkspace`. Calling them is a synchronous main-thread read via
//! `objc2-app-kit`; per the headers they are documented thread-safe but
//! we call from the main thread (the only one that holds the
//! orchestrator-side bridge). `text_scale` is a thread-safe
//! `NSUserDefaults` read of the macOS 14+
//! `AppleAccessibilityFontSizeScale` key (present in the standard
//! search list via the global domain when the user has configured a
//! host-level text size), sanitized through [`sanitize_text_scale`] so
//! a corrupt or hostile stored value never reaches consumers raw.
//!
//! # Foreign-type discipline
//!
//! No `objc2_app_kit::*` types appear in this module's public surface.
//! [`AccessibilityPreferencesSnapshot`] is a plain `Copy` struct of
//! `bool` + `f32` so the orchestrator-side bridge can carry the
//! snapshot across to `openapp-style` without taking an objc2 dep.
//!
//! # Live-update observer
//!
//! [`install_change_observer`] installs one observer object listening
//! on BOTH live-change sources:
//!
//! - `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`
//!   (delivered through `NSWorkspace.notificationCenter` via the
//!   selector-based `addObserver:selector:name:object:` registration —
//!   no `block2` dependency needed) for the three boolean predicates;
//! - KVO on `NSUserDefaults.standardUserDefaults` key path
//!   `AppleAccessibilityFontSizeScale` for the text-scale multiplier
//!   (NSUserDefaults is documented KVO-compliant for keys in the
//!   search list since macOS 10.12; external cfprefsd writes fire it
//!   too).
//!
//! On either trigger the observer re-reads the FULL current snapshot
//! (never forwards a possibly-stale cached value) and invokes the
//! installed Rust callback. Delivery is main-thread-guaranteed: a
//! trigger arriving off the main thread re-posts the observer to the
//! main runloop via `performSelectorOnMainThread:withObject:
//! waitUntilDone:NO` (AppKit-native marshal — guaranteed delivery once
//! the production runloop spins, with zero dependence on whether the
//! app installed an `openapp-async` spawner). An accessibility update
//! is therefore never silently dropped.
//!
//! # SAFETY discipline
//!
//! Every `unsafe { ... }` block carries a per-block `// SAFETY:`
//! comment naming the contract that makes it sound. Bridges used:
//!
//! - `NSWorkspace::sharedWorkspace()` — Apple-documented; never
//!   returns null. Returns a `Retained<NSWorkspace>` released on drop.
//! - `accessibilityDisplayShouldIncreaseContrast` / `ReduceMotion` /
//!   `ReduceTransparency` — synchronous main-thread reads on the
//!   shared workspace; documented thread-safe by Apple but we keep
//!   them on the main thread (the orchestrator-side bridge's caller
//!   is on the main thread by construction).

#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

use std::cell::RefCell;
use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{declare_class, msg_send_id, mutability, sel, ClassType, DeclaredClass};
use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
use objc2_foundation::{
    NSDictionary, NSKeyValueChangeKey, NSKeyValueObservingOptions, NSNotification,
    NSNotificationCenter, NSObject, NSObjectNSKeyValueObserverRegistration,
    NSObjectNSThreadPerformAdditions, NSObjectProtocol, NSString, NSThread, NSUserDefaults,
};

use crate::accessibility::AccessibilityPreferencesSnapshot;

/// Read the four NSWorkspace accessibility predicates synchronously
/// and return the shared [`AccessibilityPreferencesSnapshot`].
///
/// # Initial-snapshot seeding
///
/// NSWorkspace's predicate accessors are documented to return the
/// CURRENT user preference at call time. This function is the
/// initial-snapshot read called once at signal construction in
/// `openapp-style::AccessibilityPreferences::signal()`, and re-invoked
/// by the [`install_change_observer`] observer on every live
/// change trigger (the observer always forwards a
/// FRESH re-read, never a cached snapshot).
///
/// # `text_scale` source
///
/// macOS does not expose a canonical "text scale" multiplier on
/// NSWorkspace; the source is the macOS 14+
/// `AppleAccessibilityFontSizeScale` NSUserDefaults key (SD3),
/// visible through the standard search list when the user has
/// configured a host-level text size, read via [`read_text_scale`]
/// and sanitized via [`sanitize_text_scale`]. Hosts without the
/// key (older macOS, or text size never configured) read the OS
/// default `1.0`.
pub(crate) fn read_current() -> AccessibilityPreferencesSnapshot {
    // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
    // SAFETY: `+[NSWorkspace sharedWorkspace]` is Apple-documented
    // to always return a valid retained workspace for the calling
    // process. The returned `Retained<NSWorkspace>` releases on
    // drop. No null check required.
    let workspace = unsafe { NSWorkspace::sharedWorkspace() };
    // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
    // SAFETY: The three accessibility-display predicates are
    // Apple-public read-only methods on the shared NSWorkspace.
    // They return BOOL synchronously and have no side effects.
    // Calling them on the main thread (where our orchestrator
    // bridge invokes us) is the documented usage pattern.
    let increase_contrast = unsafe { workspace.accessibilityDisplayShouldIncreaseContrast() };
    // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
    // SAFETY: identical reasoning.
    let reduce_motion = unsafe { workspace.accessibilityDisplayShouldReduceMotion() };
    // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
    // SAFETY: identical reasoning.
    let reduce_transparency = unsafe { workspace.accessibilityDisplayShouldReduceTransparency() };
    AccessibilityPreferencesSnapshot {
        increase_contrast,
        reduce_motion,
        reduce_transparency,
        text_scale: read_text_scale(),
        chosen_system_colors: None,
    }
}

/// The macOS 14+ NSUserDefaults key carrying the accessibility
/// content-size multiplier ("Text size" in System Settings →
/// Accessibility → Display). One constant shared by the production
/// read ([`read_text_scale`]) and the live observer's KVO key path so
/// the two can never drift.
pub const TEXT_SCALE_KEY: &str = "AppleAccessibilityFontSizeScale";

// plat-06: sanitizer moved to the platform-neutral facade; the former
// macOS-only implementation is retired. Keep these imports private.
use crate::accessibility::sanitize_text_scale;
#[cfg(test)]
use crate::accessibility::{TEXT_SCALE_MAX, TEXT_SCALE_MIN};

/// Read the current text-scale multiplier from
/// `NSUserDefaults.standardUserDefaults` (key [`TEXT_SCALE_KEY`]),
/// sanitized via [`sanitize_text_scale`]. Thread-safe (NSUserDefaults
/// is documented thread-safe); callable from any thread.
pub fn read_text_scale() -> f32 {
    // TESTED-BY: openapp-platform::accessibility::tests::read_current_snapshot_does_not_panic
    // SAFETY: `+[NSUserDefaults standardUserDefaults]` is
    // Apple-documented to always return the valid shared defaults
    // object for the process; the returned `Retained` releases on
    // drop.
    let defaults = unsafe { objc2_foundation::NSUserDefaults::standardUserDefaults() };
    let key = objc2_foundation::NSString::from_str(TEXT_SCALE_KEY);
    // TESTED-BY: openapp-platform::accessibility::tests::read_current_snapshot_does_not_panic
    // SAFETY: `doubleForKey:` is a documented thread-safe read
    // returning the stored value coerced to double, or 0.0 when the
    // key is absent / non-numeric — both collapsed to the OS default
    // by `sanitize_text_scale`.
    let raw = unsafe { defaults.doubleForKey(&key) };
    sanitize_text_scale(raw)
}

// ─────────────────────────────────────────────────────────────────────
// Live-update observer (SA72 closure)
// ─────────────────────────────────────────────────────────────────────

/// The Rust callback type invoked (always on the main thread) with a
/// FRESH full snapshot on every live accessibility-preference change.
///
/// `Send + Sync` is required because the OS may fire the underlying
/// KVO / notification trigger on an arbitrary thread; the observer
/// object (and therefore the box it owns) crosses threads even though
/// the callback body itself only ever RUNS on the main thread (the
/// off-main triggers re-post to the main runloop before delivering).
pub type ChangeCallback = Box<dyn Fn(AccessibilityPreferencesSnapshot) + Send + Sync>;

/// Ivars carried by every [`A11yChangeObserver`] — the Rust callback
/// the main-thread delivery invokes, plus the detach flag its owning
/// guard flips at teardown.
pub(crate) struct A11yChangeObserverIvars {
    callback: ChangeCallback,
    /// Set (release-ordered) by [`A11yObserverGuard::drop`] BEFORE the
    /// KVO / notification deregistrations. Deregistration stops NEW
    /// triggers, but a `performSelectorOnMainThread:` marshal QUEUED
    /// before teardown retains the observer through the perform queue
    /// and would still fire [`A11yChangeObserver::deliver_now`] on the
    /// next runloop turn — this flag is the load-bearing suppression
    /// for that pending-marshal window (witnessed by Arm F of
    /// `tests/seam_a11y_change_observer_live.rs`, RED before the flag
    /// existed). `AtomicBool` because the flag is written on the
    /// install thread and read on the main thread.
    detached: std::sync::atomic::AtomicBool,
}

declare_class!(
    /// Accessibility-preferences change observer. Subclasses
    /// `NSObject`; registered on TWO live-change sources:
    ///
    /// - KVO on `NSUserDefaults.standardUserDefaults` key path
    ///   [`TEXT_SCALE_KEY`] (the text-scale multiplier — fires for
    ///   in-process writes AND external cfprefsd writes);
    /// - `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`
    ///   through `NSWorkspace.notificationCenter` (the three boolean
    ///   predicates).
    ///
    /// Either trigger funnels into [`Self::schedule_delivery`]: deliver
    /// inline when already on the main thread, otherwise re-post to the
    /// main runloop via `performSelectorOnMainThread:` (guaranteed
    /// delivery — an accessibility update is never silently dropped).
    /// Delivery always re-reads the FULL current snapshot (never
    /// forwards a possibly-stale cached value).
    ///
    /// Instances are OWNED by an [`A11yObserverGuard`] (held in the
    /// install-thread registry) whose `Drop` deregisters BOTH sources
    /// BEFORE releasing the instance — mirroring the observer
    /// teardown discipline of `macos::appearance`.
    pub(crate) struct A11yChangeObserver;

    // SAFETY:
    // - Superclass `NSObject` has no subclassing requirements.
    // - `InteriorMutable` (NOT `MainThreadOnly`): the KVO trigger fires
    //   on whatever thread performed the defaults write (arbitrary for
    //   external cfprefsd changes), so the observer must be legally
    //   messageable off-main. The ivars are only TOUCHED inside
    //   `deliver_now` (main-thread-only by construction of
    //   `schedule_delivery`), and the boxed callback is `Send + Sync`.
    // - No `Drop` on the objc2 subclass; teardown ordering (source
    //   deregistration BEFORE release) is the owning guard's job.
    unsafe impl ClassType for A11yChangeObserver {
        type Super = NSObject;
        type Mutability = mutability::InteriorMutable;
        const NAME: &'static str = "OpenAppAccessibilityChangeObserver";
    }

    impl DeclaredClass for A11yChangeObserver {
        type Ivars = A11yChangeObserverIvars;
    }

    unsafe impl NSObjectProtocol for A11yChangeObserver {}

    unsafe impl A11yChangeObserver {
        /// KVO change notification for the [`TEXT_SCALE_KEY`] defaults
        /// key. The change dictionary is deliberately IGNORED — the
        /// delivery path re-reads the full live snapshot, so a stale
        /// or malformed change payload can never be forwarded.
        #[method(observeValueForKeyPath:ofObject:change:context:)]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            context: *mut c_void,
        ) {
            // Only handle OUR registration (defensive: a future
            // superclass/subclass observation with a different context
            // must not be swallowed here).
            if context != a11y_observer_context() {
                return;
            }
            self.schedule_delivery();
        }

        /// `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`
        /// handler (selector-based registration — no block2 needed).
        #[method(oaAccessibilityDisplayOptionsDidChange:)]
        fn display_options_did_change(&self, _notification: Option<&NSNotification>) {
            self.schedule_delivery();
        }

        /// Main-thread delivery trampoline — the selector target of the
        /// `performSelectorOnMainThread:` marshal in
        /// [`Self::schedule_delivery`]. Runs on the main runloop.
        #[method(oaDeliverCurrentSnapshot)]
        fn deliver_current_snapshot_selector(&self) {
            self.deliver_now();
        }
    }
);

impl A11yChangeObserver {
    /// Construct a new observer owning `callback`. Thread-agnostic
    /// (the class is `InteriorMutable`).
    fn new(callback: ChangeCallback) -> Retained<Self> {
        let this = Self::alloc();
        let this = this.set_ivars(A11yChangeObserverIvars {
            callback,
            detached: std::sync::atomic::AtomicBool::new(false),
        });
        // TESTED-BY: openapp-platform::misc_4::seam_a11y_prefs_sanitize_is_facade_level::callback_replacement_and_uninstall_use_the_real_delivery_door
        // SAFETY: `init` on `Allocated<Self>` is the canonical objc2
        // construction pattern; the ivars are populated via `set_ivars`
        // immediately above, satisfying the `DeclaredClass::Ivars`
        // contract.
        unsafe { msg_send_id![super(this), init] }
    }

    /// Route a change trigger to the main thread and deliver.
    ///
    /// - Already on the main thread → deliver inline (the common
    ///   production case: AppKit delivers the workspace notification on
    ///   the main thread, and System-Settings-driven defaults changes
    ///   typically surface there too).
    /// - Off the main thread → re-post `self` to the main runloop via
    ///   `performSelectorOnMainThread:withObject:waitUntilDone:NO`.
    ///   AppKit-native marshal: guaranteed delivery once the production
    ///   runloop spins, with ZERO dependence on whether the app
    ///   installed an `openapp-async` spawner. An accessibility update
    ///   is therefore never silently dropped (the "accessibility
    ///   actually works" marketing bar), and the `Signal` writes the
    ///   downstream callback performs stay on their required thread.
    fn schedule_delivery(&self) {
        if NSThread::isMainThread_class() {
            self.deliver_now();
            return;
        }
        log::debug!(
            "openapp-platform::macos::accessibility: change trigger \
             arrived off-main; re-posting delivery to the main runloop"
        );
        // TESTED-BY: openapp-platform::seam_a11y_change_observer_live::a11y_change_observer_band
        // SAFETY: `performSelectorOnMainThread:withObject:waitUntilDone:`
        // is a documented NSObject thread-perform addition; `self` is a
        // live retained receiver (KVO/notification senders hold no
        // reference, but the owning guard keeps the instance retained
        // for the registration's whole lifetime, and the main-thread
        // perform queue retains its receiver until performed). The
        // selector names `oaDeliverCurrentSnapshot`, declared above
        // with no arguments — matching `withObject: None`.
        unsafe {
            self.as_super()
                .performSelectorOnMainThread_withObject_waitUntilDone(
                    sel!(oaDeliverCurrentSnapshot),
                    None,
                    false,
                );
        }
    }

    /// Re-read the FULL current snapshot and invoke the callback.
    /// Main-thread-only by construction ([`Self::schedule_delivery`]).
    ///
    /// Suppressed after detach: a marshal queued before the owning
    /// guard's teardown must not fire the callback into a world that
    /// already tore it down (see the `detached` ivar rustdoc).
    fn deliver_now(&self) {
        if self
            .ivars()
            .detached
            .load(std::sync::atomic::Ordering::Acquire)
        {
            log::debug!(
                "openapp-platform::macos::accessibility: suppressed a                  post-detach pending-marshal delivery (observer was                  uninstalled while the perform was queued)"
            );
            return;
        }
        let snapshot = read_current();
        (self.ivars().callback)(snapshot);
    }
}

/// Per-observer KVO context — a stable non-null sentinel address shared
/// by the registration and the guard's deregistration (Apple requires
/// the same (observer, keyPath, context) triple; reading one `static`'s
/// address at both sites guarantees they agree). Never dereferenced.
static A11Y_OBSERVER_CONTEXT: u8 = 0;

fn a11y_observer_context() -> *mut c_void {
    (&A11Y_OBSERVER_CONTEXT as *const u8 as *mut c_void).cast()
}

/// Owns one installed [`A11yChangeObserver`] together with BOTH AppKit
/// objects it is registered on, and deregisters BOTH sources on `Drop`
/// BEFORE the `Retained` releases the observer — the observer
/// teardown discipline (mirrors `macos::appearance`'s
/// `AppearanceObserverGuard`).
#[must_use = "Dropping this owner removes its live work or registration; retain it for that lifetime"]
struct A11yObserverGuard {
    /// The observed defaults object (`standardUserDefaults`). Retained
    /// so the KVO deregistration receiver stays valid for the guard's
    /// lifetime.
    defaults: Retained<NSUserDefaults>,
    /// The workspace notification center the notification registration
    /// went through. Retained for the same deregistration reason.
    workspace_center: Retained<NSNotificationCenter>,
    /// The observer instance; released only after both
    /// deregistrations run in `Drop`.
    observer: Retained<A11yChangeObserver>,
}

impl Drop for A11yObserverGuard {
    fn drop(&mut self) {
        // Detach FIRST (release-ordered): deregistration below stops
        // NEW triggers, but a marshal already queued on the main
        // runloop retains the observer through the perform queue and
        // outlives this guard — the flag makes its `deliver_now`
        // a suppressed no-op instead of a zombie callback fire.
        self.observer
            .ivars()
            .detached
            .store(true, std::sync::atomic::Ordering::Release);
        let key_path = NSString::from_str(TEXT_SCALE_KEY);
        // TESTED-BY: openapp-platform::seam_a11y_change_observer_live::a11y_change_observer_band
        // SAFETY:
        // - `self.defaults` is the same live receiver the matching
        //   `addObserver:...` registration used; retained for the
        //   guard's whole lifetime.
        // - `self.observer` is the exact registered instance, still
        //   retained (this `Drop` body runs before the field releases).
        // - `key_path` + context reproduce the registration triple
        //   verbatim (`TEXT_SCALE_KEY` / `a11y_observer_context()`) —
        //   the documented no-throw removal path.
        unsafe {
            self.defaults.removeObserver_forKeyPath_context(
                self.observer.as_ref().as_super(),
                &key_path,
                a11y_observer_context(),
            );
        }
        // TESTED-BY: openapp-platform::seam_a11y_change_observer_live::a11y_change_observer_band
        // SAFETY: `removeObserver:name:object:` on the SAME center the
        // registration used, with the same (observer, name, nil-object)
        // triple; documented as a no-op when nothing matches (so a
        // partially-failed install cannot make teardown throw).
        unsafe {
            self.workspace_center.removeObserver_name_object(
                self.observer.as_ref().as_super(),
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
            );
        }
    }
}

thread_local! {
    /// Install-thread registry of live observers (the production
    /// install path runs on the main thread via
    /// the `WidgetApp` constructors). Keeps every guard —
    /// hence every observer — alive until [`uninstall_change_observers`]
    /// drains it (or [`install_change_observer`] replaces it).
    static INSTALLED_A11Y_OBSERVERS: RefCell<Vec<A11yObserverGuard>> =
        const { RefCell::new(Vec::new()) };
}

/// Install the live accessibility-preferences change observer.
///
/// Registers ONE observer object on both live-change sources (see
/// `A11yChangeObserver`); on either trigger the observer re-reads the
/// full current snapshot and invokes `callback` on the main thread.
///
/// # Replace semantics
///
/// Last-write-wins: any previously installed observer is deregistered
/// first (via its guard's `Drop`), so a backend re-install can never
/// accumulate duplicate observers double-firing the same change.
///
/// # Threading
///
/// Callable from any thread (NSUserDefaults + NSNotificationCenter
/// registration are thread-safe); the guard is stored in the CALLING
/// thread's registry, so [`uninstall_change_observers`] must run on
/// the same thread that installed. Production installs from the main
/// thread (the `WidgetApp` constructors).
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_change_observer(callback: ChangeCallback) {
    // Replace semantics: drop any prior guard (deregistering its
    // observer) BEFORE registering the new one.
    uninstall_change_observers();

    let observer = A11yChangeObserver::new(callback);

    // TESTED-BY: openapp-platform::misc_4::seam_a11y_prefs_sanitize_is_facade_level::callback_replacement_and_uninstall_use_the_real_delivery_door
    // SAFETY: `standardUserDefaults` is Apple-documented to always
    // return the valid shared defaults object.
    let defaults = unsafe { NSUserDefaults::standardUserDefaults() };
    let key_path = NSString::from_str(TEXT_SCALE_KEY);
    // TESTED-BY: openapp-platform::misc_4::seam_a11y_prefs_sanitize_is_facade_level::callback_replacement_and_uninstall_use_the_real_delivery_door
    // SAFETY:
    // - `defaults` is a live receiver; `observer.as_super()` is a live
    //   NSObject subclass instance (just constructed).
    // - `key_path` carries `TEXT_SCALE_KEY` — the exact key path the
    //   guard's `Drop` reproduces for removal. NSUserDefaults is
    //   documented KVO-compliant for keys in its search list.
    // - Empty options: the handler ignores the change dictionary (it
    //   re-reads the live snapshot), so no New/Old payload is needed.
    // - `context` is the stable sentinel the removal reproduces.
    // - Apple's KVO contract: registration does NOT retain the
    //   observer — the guard below keeps it retained for as long as
    //   the registration is live.
    unsafe {
        defaults.addObserver_forKeyPath_options_context(
            observer.as_ref().as_super(),
            &key_path,
            NSKeyValueObservingOptions::empty(),
            a11y_observer_context(),
        );
    }

    // TESTED-BY: openapp-platform::misc_4::seam_a11y_prefs_sanitize_is_facade_level::callback_replacement_and_uninstall_use_the_real_delivery_door
    // SAFETY: `sharedWorkspace` never returns null (Apple-documented);
    // `notificationCenter` returns the workspace's own center — the
    // ONLY center that delivers NSWorkspace notifications (the default
    // center does not carry them).
    let workspace_center = unsafe { NSWorkspace::sharedWorkspace().notificationCenter() };
    // TESTED-BY: openapp-platform::misc_4::seam_a11y_prefs_sanitize_is_facade_level::callback_replacement_and_uninstall_use_the_real_delivery_door
    // SAFETY:
    // - `workspace_center` + `observer` are live receivers as above.
    // - The selector names `oaAccessibilityDisplayOptionsDidChange:`,
    //   declared on the observer class with the matching
    //   one-notification-argument shape.
    // - The name is the Apple-exported
    //   `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`
    //   static (reading an extern static is the unsafe op here);
    //   `object: None` observes regardless of poster.
    // - Selector-based registration does NOT retain the observer; the
    //   guard keeps it retained and removes before release.
    unsafe {
        workspace_center.addObserver_selector_name_object(
            observer.as_ref().as_super(),
            sel!(oaAccessibilityDisplayOptionsDidChange:),
            Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
            None,
        );
    }

    INSTALLED_A11Y_OBSERVERS.with(|registry| {
        registry.borrow_mut().push(A11yObserverGuard {
            defaults,
            workspace_center,
            observer,
        });
    });

    log::info!(
        "openapp-platform::macos::accessibility: live a11y change \
         observer installed (NSUserDefaults {TEXT_SCALE_KEY} KVO + \
         NSWorkspace display-options notification; owned by \
         A11yObserverGuard, removable via uninstall_change_observers)"
    );
}

/// Deregister and release every installed accessibility change
/// observer installed from THIS thread. Drains the registry, running
/// each guard's `Drop` (KVO + notification deregistration BEFORE
/// release). A no-op when nothing is installed.
#[cfg_attr(debug_assertions, inline(never))]
pub fn uninstall_change_observers() {
    INSTALLED_A11Y_OBSERVERS.with(|registry| {
        let guards = std::mem::take(&mut *registry.borrow_mut());
        let count = guards.len();
        drop(guards);
        if count > 0 {
            log::info!(
                "openapp-platform::macos::accessibility: deregistered \
                 {count} live a11y change observer(s)"
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_default_is_all_off_text_scale_one() {
        let s = AccessibilityPreferencesSnapshot::default();
        assert!(!s.increase_contrast);
        assert!(!s.reduce_motion);
        assert!(!s.reduce_transparency);
        assert_eq!(s.text_scale, 1.0);
    }

    /// Boundary sweep over the pure sanitizer — the arms a real plist
    /// cannot easily deliver (NaN / ±Inf) plus the documented clamp
    /// edges. The integration seam
    /// (`tests/seam_a11y_text_scale_userdefaults_live.rs`) drives the
    /// plist-reachable arms end-to-end through NSUserDefaults.
    #[test]
    fn sanitize_text_scale_boundary_sweep() {
        // Nonsense → the OS default.
        assert_eq!(sanitize_text_scale(f64::NAN), 1.0);
        assert_eq!(sanitize_text_scale(f64::INFINITY), 1.0);
        assert_eq!(sanitize_text_scale(f64::NEG_INFINITY), 1.0);
        assert_eq!(
            sanitize_text_scale(0.0),
            1.0,
            "doubleForKey absent-key sentinel"
        );
        assert_eq!(sanitize_text_scale(-0.0), 1.0);
        assert_eq!(sanitize_text_scale(-2.5), 1.0);
        // Legitimate values pass through verbatim.
        assert_eq!(sanitize_text_scale(1.0), 1.0);
        assert_eq!(sanitize_text_scale(1.5), 1.5);
        assert_eq!(sanitize_text_scale(3.0), 3.0);
        // Finite-positive extremes clamp (intent-direction preserved).
        assert_eq!(sanitize_text_scale(1.0e-12), TEXT_SCALE_MIN);
        assert_eq!(sanitize_text_scale(1.0e12), TEXT_SCALE_MAX);
        // Larger-than-f32 doubles narrow to +Inf — the clamp must
        // catch the narrowing, never surface it.
        assert_eq!(sanitize_text_scale(f64::MAX), TEXT_SCALE_MAX);
        // Exact clamp edges are fixpoints.
        assert_eq!(sanitize_text_scale(TEXT_SCALE_MIN as f64), TEXT_SCALE_MIN);
        assert_eq!(sanitize_text_scale(TEXT_SCALE_MAX as f64), TEXT_SCALE_MAX);
    }

    #[test]
    fn read_current_returns_a_valid_snapshot() {
        // We can't predict the test runner's current accessibility
        // settings, but every field must be a live OS read: the three
        // booleans re-read from NSWorkspace, text_scale re-read from
        // NSUserDefaults through the same sanitizer.
        let s = read_current();
        // Mechanism witness on the NSUserDefaults-sourced text_scale
        // (SA72 closed — this replaced the former deferral pin that
        // asserted the hardcoded constant 1.0): read_current's value
        // must equal a direct re-read of the same defaults key through
        // the same sanitizer. Fails RED if read_current ever stops
        // actually querying the defaults (e.g. regresses to a
        // constant) OR if it bypasses `sanitize_text_scale`.
        assert_eq!(
            s.text_scale,
            read_text_scale(),
            "read_current().text_scale must equal a direct sanitized \
             NSUserDefaults re-read of AppleAccessibilityFontSizeScale \
             (it must actually query the live defaults)"
        );
        // Whatever the host state, the sanitized invariant holds:
        // finite, positive, inside the documented defensive bounds.
        assert!(
            s.text_scale.is_finite()
                && s.text_scale >= TEXT_SCALE_MIN
                && s.text_scale <= TEXT_SCALE_MAX,
            "text_scale must be finite and inside \
             [TEXT_SCALE_MIN, TEXT_SCALE_MAX]; got {}",
            s.text_scale
        );
        // Mechanism-witness on the OS-sourced booleans: read_current's
        // booleans must equal a direct re-read of the same NSWorkspace
        // predicates. This fails RED if read_current ever stops actually
        // querying the OS (e.g. hardcoding the booleans), closing the
        // 'booleans never asserted' gap. (On a default-state runner all
        // values are false; the witness still pins read_current to the
        // live OS source rather than to a constant.)
        // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
        // SAFETY: `+[NSWorkspace sharedWorkspace]` is Apple-documented
        // to always return a valid retained workspace; no null check.
        let w = unsafe { NSWorkspace::sharedWorkspace() };
        // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
        // SAFETY: the three accessibility-display predicates are
        // Apple-public read-only synchronous BOOL reads on the shared
        // workspace, called on the test (main) thread.
        assert_eq!(
            s.increase_contrast,
            unsafe { w.accessibilityDisplayShouldIncreaseContrast() },
            "read_current().increase_contrast must equal a direct \
             NSWorkspace re-read (it must actually query the OS)"
        );
        // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
        // SAFETY: identical reasoning.
        assert_eq!(
            s.reduce_motion,
            unsafe { w.accessibilityDisplayShouldReduceMotion() },
            "read_current().reduce_motion must equal a direct \
             NSWorkspace re-read (it must actually query the OS)"
        );
        // TESTED-BY: openapp-platform::macos::accessibility::tests::read_current_returns_a_valid_snapshot
        // SAFETY: identical reasoning.
        assert_eq!(
            s.reduce_transparency,
            unsafe { w.accessibilityDisplayShouldReduceTransparency() },
            "read_current().reduce_transparency must equal a direct \
             NSWorkspace re-read (it must actually query the OS)"
        );
    }
}
