//! Cross-platform [`AccessibilityPreferencesSnapshot`] facade.
//!
//! Shipped surface:
//! - macOS: synchronous NSWorkspace read of the three accessibility-
//!   display predicates (`accessibilityDisplayShouldIncreaseContrast` /
//!   `accessibilityDisplayShouldReduceMotion` /
//!   `accessibilityDisplayShouldReduceTransparency`) plus the
//!   sanitized NSUserDefaults `AppleAccessibilityFontSizeScale`
//!   text-scale read. [`install_change_observer`] adds
//!   the live-update half: one observer over the NSWorkspace
//!   display-options notification + KVO on the text-scale defaults
//!   key, re-reading the full snapshot and invoking the callback on
//!   the main thread on every change.
//! - Windows: SPI contrast/motion reads and UISettings effects/text scale.
//!   WinRT activation waits for the app owner's STA. Native subscriptions
//!   refresh on setting changes; worker notifications queue plain snapshots
//!   for owner-thread delivery, and replacement invalidates queued old work.
//! - Linux: portal/GSettings reads and live settings observation.
//! - Other hosts: default values with no native notification source.
//!
//! # Foreign-type discipline
//!
//! The struct + the read function exposed here carry only primitive
//! types — no `objc2_app_kit::*`, no `windows::*`. This keeps the
//! orchestrator-side bridge in `openapp-widget` decoupled from the
//! per-platform backends.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// Smallest supported finite-positive content multiplier.
pub const TEXT_SCALE_MIN: f32 = 0.25;
/// Largest supported content multiplier; bounds corrupt host values.
pub const TEXT_SCALE_MAX: f32 = 8.0;
/// Sanitize a host multiplier while preserving legitimate accessibility intent.
pub fn sanitize_text_scale(raw: f64) -> f32 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    (raw as f32).clamp(TEXT_SCALE_MIN, TEXT_SCALE_MAX)
}

type Callback = dyn Fn(AccessibilityPreferencesSnapshot) + Send + Sync;
struct Registration {
    callback: Box<Callback>,
    active: AtomicBool,
}
impl Registration {
    fn deliver(&self, snapshot: AccessibilityPreferencesSnapshot) {
        if self.active.load(Ordering::Acquire) {
            (self.callback)(snapshot);
        }
    }
}
thread_local! {
    static CALLBACK: std::cell::RefCell<Option<Arc<Registration>>> = const { std::cell::RefCell::new(None) };
}

/// Deliver a snapshot through the installed production callback on its owner thread.
/// The callback is cloned out of its registry before invocation, allowing replacement.
#[cfg(feature = "__test-support")]
#[doc(hidden)]
pub fn deliver_snapshot_for_test(snapshot: AccessibilityPreferencesSnapshot) {
    let registration = CALLBACK.with(|slot| slot.borrow().clone());
    if let Some(registration) = registration {
        registration.deliver(snapshot);
    }
}

/// Plain-typed OS accessibility preferences and optional chosen system colors.
///
/// Mirrors `openapp_style::AccessibilityPreferences` 1:1; the
/// orchestrator-side bridge in `openapp-widget` converts between the
/// two at the crate boundary.
///
/// # Why a separate type
///
/// `openapp-platform` does not (and per the workspace's leaf-style
/// crate discipline should not) depend on `openapp-style`. The
/// snapshot is the no-deps mirror of `AccessibilityPreferences` so
/// the bridge can be `openapp-widget`'s job — and the conversion is a
/// trivial field-by-field copy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccessibilityPreferencesSnapshot {
    /// `accessibilityDisplayShouldIncreaseContrast` on macOS;
    /// SPI/portal contrast preference on Windows/Linux; false on unsupported hosts.
    pub increase_contrast: bool,
    /// `accessibilityDisplayShouldReduceMotion` on macOS;
    /// disabled client-area animation on Windows; host motion preference elsewhere.
    pub reduce_motion: bool,
    /// `accessibilityDisplayShouldReduceTransparency` on macOS;
    /// disabled UISettings advanced effects on Windows; false when unsupported.
    pub reduce_transparency: bool,
    /// Content-size multiplier. macOS sources it live from the
    /// `AppleAccessibilityFontSizeScale` NSUserDefaults key (sanitized
    /// — see [`sanitize_text_scale`]); Windows uses UISettings and Linux uses
    /// host settings. Unsupported or invalid values fall back to `1.0`.
    pub text_scale: f32,
    /// Chosen system colors when high contrast is active, as opaque RGB bytes.
    /// Order: window, window text, button face, button text, highlight,
    /// highlight text. `None` retains the theme's portable contrast adaptation.
    pub chosen_system_colors: Option<[[u8; 3]; 6]>,
}

impl Default for AccessibilityPreferencesSnapshot {
    fn default() -> Self {
        Self {
            increase_contrast: false,
            reduce_motion: false,
            reduce_transparency: false,
            text_scale: 1.0,
            chosen_system_colors: None,
        }
    }
}

/// Read the current OS accessibility preferences synchronously.
///
/// # Platform-specific semantics
///
/// - **macOS:** synchronously reads NSWorkspace's three
///   accessibility-display predicates via `objc2-app-kit`. Returns
///   the current OS state. Documented thread-safe; we call from the
///   main thread (where the orchestrator bridge runs).
/// - **Windows:** reads SPI and, after STA initialization, UISettings. Early
///   seed reads avoid WinRT activation; startup refreshes the installed observer.
/// - **Linux:** reads portal/GSettings preferences.
/// - **Other hosts:** returns [`AccessibilityPreferencesSnapshot::default`].
///
/// # Production caller
///
/// The orchestrator-side bridge at
/// every `openapp_widget::WidgetApp` constructor calls
/// this function once at app startup to seed the
/// `Signal<AccessibilityPreferences>` exposed by
/// `openapp_style::AccessibilityPreferences::signal()`; the
/// live-update half rides [`install_change_observer`],
/// whose observer re-invokes this read on every change trigger.
pub fn read_current_snapshot() -> AccessibilityPreferencesSnapshot {
    #[cfg(target_os = "macos")]
    {
        crate::macos::accessibility::read_current()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::appearance::read_accessibility()
    }
    #[cfg(windows)]
    {
        crate::windows::accessibility::read_current()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        AccessibilityPreferencesSnapshot::default()
    }
}

/// Install the live accessibility-preferences change observer.
///
/// # Platform-specific semantics
///
/// - **macOS:** forwards to
///   `crate::macos::accessibility::install_change_observer` — one
///   observer over the NSWorkspace display-options notification (the
///   three boolean predicates) + NSUserDefaults
///   `AppleAccessibilityFontSizeScale` KVO (the text scale). On every
///   change `callback` is invoked ON THE MAIN THREAD with a freshly
///   re-read snapshot (off-main triggers are re-posted to the main
///   runloop — an update is never silently dropped). Last-write-wins:
///   a re-install replaces (deregisters) the prior observer.
/// - **Windows:** install on the app's event-loop owner. STA setup binds the
///   two UISettings events; the message-window settings Event refreshes SPI
///   through the normal reactive flush. Worker updates deliver on the owner.
/// - **Linux:** delegates to the existing settings observer.
/// - **Other hosts:** retains the callback but has no native notification source.
/// Replacement and uninstall detach previously queued deliveries on every host.
///
/// # Production caller
///
/// the `openapp_widget::WidgetApp` constructors'
/// `SnapshotAccessibilityBackend::install_change_callback` — the
/// orchestrator-side bridge that forwards delivered snapshots into
/// `openapp_style::AccessibilityPreferences::signal()`.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_change_observer(
    callback: Box<dyn Fn(AccessibilityPreferencesSnapshot) + Send + Sync>,
) {
    uninstall_change_observers();
    let registration = Arc::new(Registration {
        callback,
        active: AtomicBool::new(true),
    });
    CALLBACK.with(|slot| *slot.borrow_mut() = Some(registration.clone()));
    let callback: Box<Callback> = Box::new(move |snapshot| registration.deliver(snapshot));
    #[cfg(target_os = "macos")]
    {
        crate::macos::accessibility::install_change_observer(callback);
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::appearance::install_accessibility_observer(callback);
    }
    #[cfg(windows)]
    {
        crate::windows::accessibility::install_change_observer(callback);
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        // The common registration remains testable; this host has no native
        // source, so the forwarding closure has no producer.
        drop(callback);
    }
}

/// Deregister any live change observer installed from this thread.
/// macOS: forwards to
/// `crate::macos::accessibility::uninstall_change_observers`. Windows revokes
/// WinRT tokens and the settings subscription; Linux detaches its observer.
/// All hosts invalidate the common registration before native teardown.
#[cfg_attr(debug_assertions, inline(never))]
pub fn uninstall_change_observers() {
    let registration = CALLBACK.with(|slot| slot.borrow_mut().take());
    if let Some(registration) = registration {
        registration.active.store(false, Ordering::Release);
    }
    #[cfg(windows)]
    crate::windows::accessibility::uninstall_change_observers();
    #[cfg(target_os = "linux")]
    crate::linux::appearance::uninstall_accessibility_observers();
    #[cfg(target_os = "macos")]
    {
        crate::macos::accessibility::uninstall_change_observers();
    }
}

/// Whether the Windows preference observer has both native WinRT event tokens.
#[cfg(all(windows, feature = "__test-support"))]
#[doc(hidden)]
pub fn windows_observer_live_for_test() -> bool {
    crate::windows::accessibility::observer_live_for_test()
}
/// Submit on a worker through the actual Windows owner-thread delivery queue.
#[cfg(all(windows, feature = "__test-support"))]
#[doc(hidden)]
pub fn queue_windows_snapshot_for_test(snapshot: AccessibilityPreferencesSnapshot) {
    crate::windows::accessibility::queue_snapshot_for_test(snapshot);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_all_off_text_scale_one() {
        let s = AccessibilityPreferencesSnapshot::default();
        assert!(!s.increase_contrast);
        assert!(!s.reduce_motion);
        assert!(!s.reduce_transparency);
        assert_eq!(s.text_scale, 1.0);
    }

    #[test]
    fn read_current_snapshot_does_not_panic() {
        // The actual returned value depends on the OS state at test
        // runtime. The structural assertion is that the function
        // returns without panicking and text_scale carries the LIVE
        // sanitized macOS read (SA72 closed — the former pin of the
        // hardcoded 1.0 constant is retired with the constant).
        let s = read_current_snapshot();
        #[cfg(target_os = "macos")]
        {
            assert_eq!(
                s.text_scale,
                crate::macos::accessibility::read_text_scale(),
                "facade text_scale must equal the live sanitized \
                 macOS NSUserDefaults read"
            );
            assert!(
                s.text_scale.is_finite() && s.text_scale > 0.0,
                "sanitized text_scale must be finite-positive; got {}",
                s.text_scale
            );
        }
        // Unsupported hosts retain the default-value contract:
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        assert_eq!(s, AccessibilityPreferencesSnapshot::default());
        assert!(s.text_scale.is_finite() && s.text_scale > 0.0);
        let _ = (s.increase_contrast, s.reduce_motion, s.reduce_transparency);
    }
}
