//! [`AccessibilityPreferences`] — the OS-level accessibility preferences,
//! exposed to widgets as a process-global signal.
//!
//! - [`AccessibilityPreferences::signal`] returns a process-global
//!   [`ReadSignal<AccessibilityPreferences>`][ReadSignal] that updates within
//!   one frame of a user toggle in the OS accessibility settings.
//! - [`AccessibilityPreferences::reduce_motion`] is what
//!   `Animated<T>::animate_to` honours (snap to the target, never animating).
//! - [`AccessibilityPreferences::text_scale`] is what
//!   [`crate::cascade::cascade_with_accessibility`] applies (it multiplies
//!   `ComputedStyle::font_size` by `text_scale`).
//!
//! # Backend split
//!
//! The signal-construction and caching machinery is in this crate. The
//! platform backends (macOS, Windows and Linux) live in `openapp-platform`
//! and expose plain-typed snapshots. Every `openapp_widget::WidgetApp`
//! constructor installs the bridge: it reads the OS snapshot, installs the
//! platform change observer and forwards snapshots into this crate's
//! [`__install_backend`] entry point.
//!
//! The default backend (no platform observer installed) returns
//! [`AccessibilityPreferences::default`] and never fires: what a process
//! without a `WidgetApp`, or an app that called
//! `WidgetApp::ignore_system_accessibility()`, reads.
//!
//! # Thread affinity
//!
//! [`Signal<T>`][openapp_signals::Signal] is `!Send` and main-thread-only.
//! The cached signal handle is therefore stored in a `thread_local!`
//! (not in a `OnceLock<Signal<...>>` — `Signal` is not `Send`, so the
//! latter would not compile). The cell is initialized lazily on the first
//! call to [`AccessibilityPreferences::signal`].

use openapp_signals::ReadSignal;

/// Accessibility preferences exposed by the OS. Distinct from
/// [`crate::Theme`] — apps adjust styles, animations, and rendering
/// choices in response to these flags independent of light/dark mode.
///
/// `#[non_exhaustive]` so later preferences (e.g. `prefers_cross_fade`,
/// `prefers_reduced_data`) can be added without breaking apps; it has five
/// fields today.
///
/// # Fields
///
/// - [`Self::increase_contrast`] — consumed by
///   [`crate::Theme::adapted_for_accessibility`] at the widget runtime's
///   theme-ingestion edge: every incoming app theme is adapted (high-contrast
///   role strengthening) before the cascade, so a live toggle re-renders
///   within a frame.
/// - [`Self::reduce_motion`] — `Animated<T>::animate_to(target)` reads this
///   at call time; when `true`, it snaps `current = target` on the same frame
///   and reports `is_animating() == false` immediately.
/// - [`Self::reduce_transparency`] — consumed by
///   [`crate::Theme::adapted_for_accessibility`] (same ingestion edge):
///   partially-transparent RESTING surfaces in the effective theme are
///   forced fully opaque (state-overlay washes and alpha-0 no-fill paints are
///   deliberately exempt).
/// - [`Self::text_scale`] — content-size multiplier, consumed by
///   [`crate::cascade::cascade_with_accessibility`].
/// - [`Self::chosen_system_colors`] — the colors the user chose for high
///   contrast, when the OS supplies them.
///
/// # Platform sources
///
/// - **macOS:** `NSWorkspace` accessibility display options (contrast, motion,
///   transparency) and `AppleAccessibilityFontSizeScale` (macOS 14+) for the
///   text scale.
/// - **Windows:** `SPI_GETHIGHCONTRAST` (with the chosen system colors),
///   `SPI_GETCLIENTAREAANIMATION`, and the `UISettings` text scale factor and
///   advanced-effects (transparency) setting.
/// - **Linux:** the desktop portal's contrast and reduced-motion settings,
///   the GNOME/KDE animation and high-contrast settings, and the desktop text
///   scale (not on X11, where the toolkit already applies it). Transparency
///   is not reported and stays `false`.
///
/// Every source changes the signal live; a host without a reader yields
/// [`Self::default`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccessibilityPreferences {
    /// Whether the OS has requested increased contrast (see "Platform
    /// sources" above for each host's setting).
    ///
    /// **Binding contract:** consumed by
    /// [`crate::Theme::adapted_for_accessibility`] at the widget
    /// runtime's theme-ingestion edge — when `true`, the effective
    /// theme honors `chosen_system_colors` when supplied by the OS.
    /// Otherwise default text and on-accent labels reach WCAG AAA (>= 7.0).
    pub increase_contrast: bool,
    /// Whether the OS has requested reduced motion.
    ///
    /// **Binding contract:** when this field is `true` and an `Animated<T>::animate_to(target)`
    /// is called, the animation MUST snap `current = target` on the
    /// same frame AND `is_animating()` MUST return `false` thereafter.
    /// The runtime's `advance_animations` tick MUST NOT subsequently
    /// observe a delta on this animation.
    pub reduce_motion: bool,
    /// Whether the OS has requested reduced translucency / vibrancy. Linux
    /// does not report it, so it stays `false` there.
    ///
    /// **Binding contract:** consumed by
    /// [`crate::Theme::adapted_for_accessibility`] at the same
    /// ingestion edge — when `true`, partially-transparent RESTING
    /// surfaces (role colors + sub-theme base styles) are forced fully
    /// opaque; pseudo-state overlay washes and alpha-0 no-fill paints
    /// are deliberately exempt.
    pub reduce_transparency: bool,
    /// Content-size multiplier applied to the font-size cascade. `1.0` where
    /// the host reports none (macOS before 14, X11 sessions).
    ///
    /// **Binding contract:**
    /// [`crate::cascade::cascade_with_accessibility`] multiplies the
    /// resolved `ComputedStyle::font_size` by this value at cascade
    /// time (NOT paint time) so layout and paint both see the scaled
    /// size.
    pub text_scale: f32,
    /// Chosen system colors when high contrast is active, as opaque RGB bytes.
    /// Order: window, window text, button face, button text, highlight,
    /// highlight text. `None` retains the theme's portable contrast adaptation.
    pub chosen_system_colors: Option<[[u8; 3]; 6]>,
}

impl Default for AccessibilityPreferences {
    /// Returns the "all-off" baseline: no contrast bump, no
    /// motion-reduction, no transparency-reduction, `1.0` text scale.
    ///
    /// Used as the fall-back when no platform observer is installed
    /// (the no-op default backend, an app that opted out) and on a host
    /// with no accessibility source (macOS, Windows and Linux have one).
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

impl AccessibilityPreferences {
    /// The app's effective accessibility preferences: the OS's, the app's
    /// override (`WidgetApp::accessibility_preferences`), or the defaults
    /// when the app ignores the system settings. Returns a process-global
    /// [`ReadSignal<AccessibilityPreferences>`][ReadSignal]; while it follows
    /// the OS it fires within one frame of any toggle in the system
    /// accessibility settings.
    ///
    /// # Initial value
    ///
    /// On first call, the signal is seeded with the **current** OS
    /// preferences (read synchronously via the installed
    /// [`AccessibilityBackend`]). Subsequent calls return the same
    /// signal handle without re-seeding.
    ///
    /// # Backend wiring
    ///
    /// If no backend has been installed via
    /// [`__install_backend`] when this method first runs, a no-op
    /// default backend is used: the signal is seeded with
    /// [`AccessibilityPreferences::default`] and never fires. A
    /// `WidgetApp` constructor installs the OS-tracking backend (the
    /// orchestrator-side bridge over the platform observer), so an app
    /// follows the OS preferences by default.
    ///
    /// # Thread affinity
    ///
    /// Like all signal handles, the returned signal is `!Send`. Must be
    /// called from the main thread.
    ///
    /// # Read-only
    ///
    /// The installed backend's change callback (and the app's override, when
    /// one is set) are the writers; the caller gets a read-only view of the one
    /// process-global cell. A test simulates an OS toggle through
    /// `Self::set_system_for_test`.
    pub fn signal() -> ReadSignal<AccessibilityPreferences> {
        backend::current_signal().read_only()
    }

    /// **Test-support writer** — stand in for the OS reporting `prefs`: the
    /// process-global system cell is set to `prefs` (constructed first if no
    /// one has read it yet). The named door that replaces writing through
    /// [`Self::signal`]'s handle.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn set_system_for_test(prefs: AccessibilityPreferences) {
        backend::current_signal().set(prefs);
    }

    /// Read current preferences without creating a signal or subscribing.
    /// Geometry preparation uses this snapshot; the runtime owns invalidation.
    pub fn system_snapshot() -> AccessibilityPreferences {
        backend::current_snapshot()
    }
}

/// The trait implemented by accessibility-preference backends.
///
/// The production backend is wired by the orchestrator-side bridge in
/// `openapp-widget` (installed by the `WidgetApp` constructors) over the
/// platform observer, which reads and observes the preferences on macOS,
/// Windows and Linux; without it the no-op default backend below
/// ([`DefaultBackend`]) answers. Test code installs a mock backend via
/// `__test_support_install_backend` (__test-support feature gated)
/// to drive deterministic toggle sequences.
///
/// # Thread affinity
///
/// `AccessibilityBackend` is intentionally NOT `Send + Sync`. The
/// process-global [`Signal<AccessibilityPreferences>`][openapp_signals::Signal] it
/// feeds is itself `!Send` (main-thread affinity) and the install slot is
/// `thread_local!`. Backends therefore run on the main thread and never
/// fire from another thread. The platform reads are synchronous main-thread
/// calls; the mock backends are constructed and fired synchronously from
/// the test body (also on the main thread).
///
/// # Foreign-type discipline (anti-pattern #2)
///
/// The trait surface uses only primitive types + this crate's own
/// [`AccessibilityPreferences`]. No `objc2_app_kit::*` types leak
/// across the trait boundary so the __test-support API stays
/// forward-compatible across objc2 / objc2-app-kit version bumps.
pub trait AccessibilityBackend {
    /// Read the current OS accessibility preferences. Called once at
    /// signal-construction time to seed the initial value.
    fn current(&self) -> AccessibilityPreferences;

    /// Install a change callback. The backend fires the callback
    /// whenever the OS reports a change in any of the fields — the
    /// platform backends wire their OS change notifications here. Backends
    /// with no live change
    /// source (the default no-op backend; the app-injected-signal
    /// backend, whose signal IS the source) implement this as a no-op.
    fn install_change_callback(&self, callback: Box<dyn Fn(AccessibilityPreferences)>);
}

/// The default no-op backend used when no platform observer has been
/// installed. Returns [`AccessibilityPreferences::default`] and never
/// fires its change callback.
///
/// What a process without a `WidgetApp` reads, and what
/// `WidgetApp::ignore_system_accessibility` installs. Every `WidgetApp`
/// constructor installs the OS-tracking backend instead.
pub struct DefaultBackend;

impl AccessibilityBackend for DefaultBackend {
    fn current(&self) -> AccessibilityPreferences {
        AccessibilityPreferences::default()
    }

    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {
        // No-op: the default backend never fires.
    }
}

/// Install a custom [`AccessibilityBackend`]. Called by the
/// orchestrator-side bridge: the `WidgetApp` constructors (OS-tracked
/// preferences, the default) and its opt-out / app-supplied builders.
///
/// # Semantics
///
/// - If the signal has not yet been constructed (no prior
///   [`AccessibilityPreferences::signal`] call), the backend is
///   simply stashed; the signal-construction path on first call to
///   `signal` will seed from the new backend and install the
///   change callback.
/// - If the signal has already been constructed (a default backend or
///   a prior custom backend was already in use), the new backend's
///   `current()` value is pushed into the signal AND its change
///   callback is installed. Pre-installed callbacks are not removed
///   (the default backend never installs one; a prior custom
///   backend's callback continues to fire harmlessly until the
///   `OnceLock`-equivalent slot drops).
///
/// # Production caller
///
/// The `openapp_widget::WidgetApp` constructors are the production
/// caller. The bridge installs a backend over the platform observer
/// (`openapp_platform::accessibility::install_change_observer`).
///
/// # Hidden from rustdoc
///
/// `#[doc(hidden)]` because this is a framework-internal seam, not
/// part of the app-facing API. Apps install backends via
/// the `WidgetApp` constructors, not by reaching for
/// `__install_backend` directly.
#[doc(hidden)]
pub fn __install_backend(backend: Box<dyn AccessibilityBackend>) {
    backend::install(backend);
}

/// **An override over the system's preferences, never a replacement of
/// its backend.** `Some(prefs)` makes `prefs` the process-global
/// value until it is cleared; the installed (system) backend stays installed
/// and its changes are held back while the override stands. `None` clears the
/// override: the system's CURRENT value is back at once, and the backend's
/// changes flow again. "No override" is its own value, not a constant snapshot.
///
/// The caller is the DevTools inspection bridge
/// (`InspectRequest::AccessibilityPrefs`): an inspector overrides what the
/// inspected app reads without losing what the user's system says.
#[doc(hidden)]
pub fn __set_preferences_override(prefs: Option<AccessibilityPreferences>) {
    backend::set_override(prefs);
}

/// Test-support entry point: install a mock backend for the duration
/// of a single test. The signal value is reset to the backend's
/// `current()` on call.
///
/// # Test-support feature gating
///
/// `#[cfg(any(test, feature = "__test-support"))]` per the workspace's
/// __test-support discipline. The mock backend trait surface uses only
/// primitives + this crate's [`AccessibilityPreferences`] so no
/// foreign types leak.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn __test_support_install_backend(backend: Box<dyn AccessibilityBackend>) {
    backend::install(backend);
}

/// Test-support: reset the signal cache. Used between tests in this
/// crate to ensure a clean baseline (the signal is process-global so
/// state leaks across tests).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub(crate) fn __test_support_reset() {
    backend::reset();
}

/// The `backend` sub-module: owns the thread-local signal cache and
/// the currently-installed [`AccessibilityBackend`]. Hidden from the
/// public crate surface; reached only through the inherent methods on
/// [`AccessibilityPreferences`] and the `__install_backend` /
/// `__test_support_install_backend` entry points above.
///
/// # Thread affinity
///
/// Both the cached signal AND the installed backend live in
/// `thread_local!` storage. The signal is `!Send`; the backend trait is
/// intentionally not `Send + Sync` (see [`AccessibilityBackend`] rustdoc).
/// Both are main-thread only.
pub(crate) mod backend {
    use super::{AccessibilityBackend, AccessibilityPreferences, DefaultBackend};
    use openapp_signals::Signal;
    use std::cell::RefCell;

    // The cached process-global signal handle (thread-local because
    // `Signal` is `!Send`). Wrapped in `RefCell` so the
    // signal-construction path can take a mutable borrow without
    // requiring `unsafe`.
    thread_local! {
        static SIGNAL_CELL: RefCell<Option<Signal<AccessibilityPreferences>>> =
            const { RefCell::new(None) };

        // The currently-installed backend (thread-local — the trait
        // itself is not `Send + Sync` per its rustdoc rationale).
        // `None` means "use `DefaultBackend`"; checked at first signal
        // construction + at each `install()` call site.
        //
        // Stored as `RefCell<Option<Box<dyn ...>>>` so the install path
        // can swap the box atomically and the read path can take a
        // shared borrow during seed + change-callback-install.
        static INSTALLED_BACKEND: RefCell<Option<Box<dyn AccessibilityBackend>>> =
            const { RefCell::new(None) };

        // w5-128 — the override over the system's value (`None` = no override).
        static OVERRIDE: std::cell::Cell<Option<AccessibilityPreferences>> =
            const { std::cell::Cell::new(None) };
    }

    /// Set or clear the override (see `super::__set_preferences_override`)
    /// and push the resulting value into the signal if it exists.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(crate) fn set_override(prefs: Option<AccessibilityPreferences>) {
        OVERRIDE.with(|o| o.set(prefs.map(sanitize)));
        let signal_opt = SIGNAL_CELL.with(|cell| cell.borrow().as_ref().cloned());
        if let Some(signal) = signal_opt {
            let value = seed_value();
            if signal.peek() != value {
                signal.set(value);
            }
        }
    }

    /// Public-from-this-module entry: return the cached signal handle,
    /// constructing it on first call. Seeds from the currently-
    /// installed backend; installs the backend's change callback so
    /// subsequent toggles forward into the signal.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(crate) fn current_snapshot() -> AccessibilityPreferences {
        SIGNAL_CELL
            .with(|cell| cell.borrow().as_ref().map(Signal::peek))
            .unwrap_or_else(seed_value)
    }

    #[cfg_attr(debug_assertions, inline(never))]
    pub(crate) fn current_signal() -> Signal<AccessibilityPreferences> {
        SIGNAL_CELL.with(|cell| {
            // Fast path: already constructed.
            if let Some(existing) = cell.borrow().as_ref() {
                return existing.clone();
            }
            // Slow path: construct + seed + install callback.
            //
            // This signal is a PROCESS-GLOBAL singleton: lazily built once
            // on its first read, cached in `SIGNAL_CELL` for the thread's
            // lifetime, and fed by the OS accessibility observer. Under the
            // v2 token model the cached handle in `SIGNAL_CELL` is the
            // OWNER: the cell stays alive as long as the cache holds it,
            // regardless of which transient `SignalScope::run` frame first
            // constructed it (scopes own computations, not cells). Every
            // accessor hands out a co-owning `.clone()` of the cached
            // handle.
            let initial = seed_value();
            let signal = Signal::new(initial);
            install_change_callback_for(signal.clone());
            *cell.borrow_mut() = Some(signal.clone());
            signal
        })
    }

    /// Install a custom backend. Idempotent across the lifetime of the
    /// process; the most recent backend wins. If the signal has already
    /// been constructed, push the new backend's current value into the
    /// signal AND install its change callback.
    #[cfg_attr(debug_assertions, inline(never))]
    pub(crate) fn install(backend: Box<dyn AccessibilityBackend>) {
        // Stash the backend first.
        INSTALLED_BACKEND.with(|cell| {
            *cell.borrow_mut() = Some(backend);
        });
        // If the signal already exists, push the new value + install
        // the new backend's change callback.
        let signal_opt = SIGNAL_CELL.with(|cell| cell.borrow().as_ref().cloned());
        if let Some(signal) = signal_opt {
            let new_value = seed_value();
            // set_if_changed semantics: only emit when value differs
            // so subscribers don't see a spurious "change" notification
            // for a value that didn't change.
            if signal.peek() != new_value {
                signal.set(new_value);
            }
            install_change_callback_for(signal);
        }
    }

    /// Sanitize a preference snapshot before it enters the
    /// process-global signal (fix[4]).
    ///
    /// `text_scale` is a bare, unvalidated public `f32` sourced from
    /// NSUserDefaults `AppleAccessibilityFontSizeScale` (or a mock
    /// backend). A `NaN` / `±Inf` / non-positive value is meaningless as
    /// a font-size multiplier and, worse, defeats the `set_if_changed`
    /// dedup: `AccessibilityPreferences` derives `PartialEq`, so a stored
    /// `NaN` text_scale makes `peek() != new_value` ALWAYS true (`NaN !=
    /// NaN`) — every duplicate fire spuriously re-runs subscribers.
    ///
    /// Clamping a hostile `text_scale` to `1.0` here keeps `NaN` out of
    /// the stored value AND makes a duplicate hostile fire dedup against
    /// the sanitized `1.0`. Applied at BOTH boundaries where an external
    /// snapshot enters the signal: the seed path ([`seed_value`]) and the
    /// change-callback path ([`install_change_callback_for`]).
    fn sanitize(mut prefs: AccessibilityPreferences) -> AccessibilityPreferences {
        if !prefs.text_scale.is_finite() || prefs.text_scale <= 0.0 {
            prefs.text_scale = 1.0;
        }
        prefs
    }

    /// Read the seed value from the currently-installed backend, or
    /// the default backend if none is installed. The snapshot is
    /// [`sanitize`]d so a hostile `text_scale` never enters the
    /// process-global signal value (fix[4]).
    #[cfg_attr(debug_assertions, inline(never))]
    fn seed_value() -> AccessibilityPreferences {
        if let Some(overridden) = OVERRIDE.with(std::cell::Cell::get) {
            return overridden;
        }
        let raw = INSTALLED_BACKEND.with(|cell| match cell.borrow().as_ref() {
            Some(backend) => backend.current(),
            None => DefaultBackend.current(),
        });
        sanitize(raw)
    }

    /// Install the change callback on the currently-installed backend
    /// (or no-op if no backend is installed). The callback writes the
    /// new value into the signal using `set_if_changed` semantics: a
    /// `peek + set` pair gated on inequality so duplicate-value
    /// emissions do not propagate spurious invalidations.
    #[cfg_attr(debug_assertions, inline(never))]
    fn install_change_callback_for(_signal: Signal<AccessibilityPreferences>) {
        INSTALLED_BACKEND.with(|cell| {
            let guard = cell.borrow();
            let Some(backend) = guard.as_ref() else {
                return;
            };
            backend.install_change_callback(Box::new(move |new_value| {
                // fix[4] — sanitize the incoming snapshot before it
                // reaches the signal. A backend may report a `NaN` /
                // `±Inf` / non-positive `text_scale`; sanitizing here (a)
                // keeps `NaN` out of the stored value and (b) makes a
                // duplicate hostile fire dedup against the sanitized
                // stored `1.0` (a raw `NaN != NaN` would always set,
                // spuriously re-running subscribers).
                let new_value = sanitize(new_value);
                // w5-128 — while an override stands, the system's change is
                // held back; clearing the override reads the backend afresh.
                if OVERRIDE.with(std::cell::Cell::get).is_some() {
                    return;
                }
                // Re-read the signal cache. The callback may fire
                // mid-Drop or post-reset (test scenarios) and finding
                // the cell empty must not panic.
                SIGNAL_CELL.with(|cell| {
                    if let Some(signal) = cell.borrow().as_ref().cloned() {
                        // set_if_changed: only emit when value differs.
                        // Honors the signal's change-detection
                        // semantics (ARCH §12.3 dirty-bit independence).
                        if signal.peek() != new_value {
                            signal.set(new_value);
                        }
                    }
                });
            }));
        });
    }

    /// Test-support: reset the cached signal + the installed backend.
    /// Called from test setup to ensure each test starts from a clean
    /// baseline.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn reset() {
        SIGNAL_CELL.with(|cell| {
            *cell.borrow_mut() = None;
        });
        INSTALLED_BACKEND.with(|cell| {
            *cell.borrow_mut() = None;
        });
        OVERRIDE.with(|o| o.set(None));
    }

    #[cfg(test)]
    #[test]
    fn snapshots_follow_overrides_and_live_signal_without_allocating_or_subscribing() {
        openapp_test_worker::on_main(|| {
            reset();
            let before = openapp_signals::SignalRuntime::signal_count();
            assert_eq!(
                AccessibilityPreferences::system_snapshot(),
                AccessibilityPreferences::default()
            );
            assert_eq!(openapp_signals::SignalRuntime::signal_count(), before);
            let prefs = AccessibilityPreferences {
                text_scale: 1.5,
                ..AccessibilityPreferences::default()
            };
            set_override(Some(prefs));
            assert_eq!(AccessibilityPreferences::system_snapshot(), prefs);
            assert_eq!(openapp_signals::SignalRuntime::signal_count(), before);
            let signal = AccessibilityPreferences::signal();
            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences {
                text_scale: 2.0,
                ..prefs
            });
            assert_eq!(signal.peek().text_scale, 2.0);
            let warm = openapp_signals::SignalRuntime::signal_count();
            assert_eq!(AccessibilityPreferences::system_snapshot().text_scale, 2.0);
            assert_eq!(openapp_signals::SignalRuntime::signal_count(), warm);
            set_override(None);
            assert_eq!(
                AccessibilityPreferences::system_snapshot(),
                AccessibilityPreferences::default()
            );
            reset();
        });
    }

    #[cfg(test)]
    #[test]
    fn w606_registered_accessibility_slots_restore_actual_values() {
        openapp_test_worker::on_main(|| {
            let mut registry = openapp_test_worker::reset_registry::Registry::new();

            let prefs = AccessibilityPreferences::default();
            SIGNAL_CELL.with(|c| *c.borrow_mut() = Some(Signal::new(prefs)));
            INSTALLED_BACKEND.with(|c| *c.borrow_mut() = Some(Box::new(super::DefaultBackend)));
            OVERRIDE.with(|c| c.set(Some(prefs)));
            openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
                .unwrap();
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .unwrap();
            assert!(SIGNAL_CELL.with(|c| c.borrow().is_none()));
            assert!(INSTALLED_BACKEND.with(|c| c.borrow().is_none()));
            assert_eq!(OVERRIDE.with(|c| c.get()), None);
        });
    }
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_style::accessibility",
        Affinity::OwnerThread,
        &[
            "openapp_style::accessibility::backend::SIGNAL_CELL",
            "openapp_style::accessibility::backend::INSTALLED_BACKEND",
            "openapp_style::accessibility::backend::OVERRIDE",
        ],
        __test_support_reset,
    ))
}

#[cfg(test)]
mod tests {
    //! Inline unit tests that don't touch [`Signal<T>`] (which is
    //! main-thread-only). Signal-touching tests live
    //! in this crate's `tests/` directory, one test per file so each
    //! gets its own process (and therefore its own main thread).

    use super::*;

    #[test]
    fn default_is_all_off_text_scale_one() {
        let p = AccessibilityPreferences::default();
        assert!(!p.increase_contrast);
        assert!(!p.reduce_motion);
        assert!(!p.reduce_transparency);
        assert_eq!(p.text_scale, 1.0);
    }

    #[test]
    fn struct_is_copy_and_partial_eq() {
        let a = AccessibilityPreferences::default();
        let b = a; // Copy
        assert_eq!(a, b); // PartialEq
        let c = AccessibilityPreferences {
            reduce_motion: true,
            ..AccessibilityPreferences::default()
        };
        assert_ne!(a, c);
    }

    /// Cross-crate drift guard. `AccessibilityPreferences` is mirrored by
    /// `openapp_platform::accessibility::AccessibilityPreferencesSnapshot`
    /// and bridged by a hand copy in `openapp-widget`
    /// (`SnapshotAccessibilityBackend::current`). The structs carry no
    /// compiler relationship, so this test exhaustively destructures
    /// `AccessibilityPreferences` to pin its field set: adding, removing, or
    /// renaming a field here fails THIS test to compile until the platform
    /// snapshot and the widget bridge are updated to match. (This must be an
    /// in-crate unit test — `AccessibilityPreferences` is `#[non_exhaustive]`,
    /// so an exhaustive destructure only compiles inside `openapp-style`. The
    /// platform→style direction is guarded at the bridge itself, which
    /// exhaustively destructures the snapshot.)
    #[test]
    fn accessibility_preferences_fields_pinned_for_cross_crate_parity() {
        let AccessibilityPreferences {
            increase_contrast,
            reduce_motion,
            reduce_transparency,
            text_scale,
            chosen_system_colors,
        } = AccessibilityPreferences::default();
        let _pinned: (bool, bool, bool, f32, Option<[[u8; 3]; 6]>) = (
            increase_contrast,
            reduce_motion,
            reduce_transparency,
            text_scale,
            chosen_system_colors,
        );
    }
}
