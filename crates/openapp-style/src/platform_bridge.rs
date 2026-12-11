//! The cross-crate hooks through which `openapp-platform` feeds the OS
//! appearance into `Theme::system()` / `Theme::system_signal()`.
//!
//! `openapp-style` does not depend on `openapp-platform`, so each platform
//! backend registers function hooks here when the app starts: a synchronous
//! appearance reader, optionally a full-palette reader, and an observer
//! installer. The macOS backend observes `NSApp.effectiveAppearance`, the
//! Windows backend reads the personalization setting and follows
//! `ThemeChanged`, and the Linux backend reads the desktop portal (with a GTK
//! fallback) and supplies a palette. Every hook and the
//! [`ThemeFanout`](crate::platform_bridge::ThemeFanout) helper are
//! target-independent.
//!
//! # Dataflow
//!
//! ```text
//!  User calls:  Theme::system_signal()
//!      │
//!      ▼
//!  openapp-style::platform_bridge::install_appearance_observer(signal)
//!      │
//!      ▼
//!  Hook function pointer (RefCell<Option<...>>) — if set, fire it with
//!  the freshly-constructed Signal<Theme>. If unset, push the signal onto
//!  a "pending" Vec so the next `register_appearance_observer_hook` call
//!  drains it.
//!      │
//!      ▼
//!  the platform backend's observer installer (one per host)
//! ```
//!
//! # Re-entrancy
//!
//! The hook is stored in a `RefCell<Option<Box<dyn Fn(Signal<Theme>)>>>`
//! (not a `OnceCell<...>`) so a test backend can install, run assertions,
//! drop, and re-install in the same test process. Production code installs
//! once via [`crate::platform_bridge::register_appearance_observer_hook`];
//! later re-installs are permitted (last write wins).
//!
//! # Visibility
//!
//! This module is compiled on every target (`pub` only under
//! `__runtime-internal` / `__test-support`, private otherwise). With no hook
//! registered, `Theme::system*` falls back to Light.

use std::cell::RefCell;

use openapp_signals::{ReadSignal, Signal};

use crate::theme::Theme;

thread_local! {
    // One OS-owned writer per application thread, independent of window intent.
    static SYSTEM_THEME_SOURCE: RefCell<Option<Signal<Theme>>> = const { RefCell::new(None) };
}

pub(crate) fn system_theme_source() -> ReadSignal<Theme> {
    if let Some(source) = SYSTEM_THEME_SOURCE.with(|slot| slot.borrow().clone()) {
        return source.read_only();
    }
    let source = Signal::new(Theme::system());
    // Publish before calling the platform hook, which may re-enter a getter.
    SYSTEM_THEME_SOURCE.with(|slot| *slot.borrow_mut() = Some(source.clone()));
    install_appearance_observer(source.clone());
    source.read_only()
}

thread_local! {
    static SYSTEM_PALETTE_READER: RefCell<Option<Box<dyn Fn() -> Theme>>> = RefCell::new(None);
}

/// Install a full desktop palette reader (used when a preference changes colours).
pub fn register_system_palette_reader(reader: Box<dyn Fn() -> Theme>) {
    SYSTEM_PALETTE_READER.with(|slot| *slot.borrow_mut() = Some(reader));
}
pub(crate) fn system_palette() -> Option<Theme> {
    SYSTEM_PALETTE_READER.with(|slot| slot.borrow().as_ref().map(|reader| reader()))
}

/// Type alias for the cross-crate appearance-observer hook signature.
///
/// The hook is a `Box<dyn Fn(Signal<Theme>)>` — a closure that takes
/// ownership of a freshly-constructed theme signal and (in production)
/// installs an NSAppearance KVO observer on it. Aliased to keep the
/// thread-local declaration below readable + below clippy's
/// `type_complexity` lint threshold.
pub type AppearanceObserverHook = Box<dyn Fn(Signal<Theme>)>;

/// **P4-theme-fix3 Sub-A0** — Type alias for the cross-crate
/// synchronous NSAppearance reader hook.
///
/// `Theme::system()` consults this hook to determine the current
/// macOS NSApp.effectiveAppearance synchronously. Returns `true`
/// when the host is in Dark mode, `false` otherwise (Light, or
/// NSApp not yet initialized, or hook unregistered — all collapse
/// to Light per the P4-theme-fix3 fallback contract).
///
/// The hook is registered by `openapp-platform`'s
/// `register_appearance_observer_hook` (the same registration site
/// that wires up the KVO observer). Pre-registration the hook is
/// `None`; `Theme::system()` then falls back to `Theme::light()`
/// unconditionally — the answer for test processes and for callers that
/// run before the app starts.
pub type SystemAppearanceReader = Box<dyn Fn() -> bool>;

thread_local! {
    /// Cross-crate hook — populated by
    /// [`register_appearance_observer_hook`] (called from
    /// `openapp-platform::macos::appearance::register_appearance_observer_hook`).
    ///
    /// Wrapped in `RefCell` for re-entrancy (Pitfall 7): tests may
    /// install a mock backend, drop it, and re-install. The hook is
    /// thread-local because `openapp-signals` enforces main-thread
    /// affinity on every `Signal` operation — the hook can only fire
    /// on the main thread.
    static APPEARANCE_HOOK: RefCell<Option<AppearanceObserverHook>> =
        const { RefCell::new(None) };

    /// Signals constructed via [`Theme::system_signal`] BEFORE the
    /// hook was registered. When the hook arrives, the queue drains
    /// and every queued signal gets the real observer installed.
    ///
    /// This shape exists because the canonical user idiom
    /// `WidgetApp::new(body).appearance(Appearance::Auto)` constructs the
    /// `Theme::system_signal()` BEFORE `run_app` boots — at which
    /// point the hook is not yet registered. Draining inside
    /// `register_appearance_observer_hook` closes the gap atomically.
    static PENDING_SIGNALS: RefCell<Vec<Signal<Theme>>> =
        const { RefCell::new(Vec::new()) };

    /// **P4-theme-fix3 Sub-A0** — Synchronous NSAppearance reader hook.
    ///
    /// Populated by
    /// [`register_system_appearance_reader_hook`] (called from
    /// `openapp-platform::macos::appearance::register_appearance_observer_hook`
    /// alongside the KVO observer registration). When `None`,
    /// `Theme::system()` falls back to `Theme::light()` — the answer for
    /// test processes and for callers that run before the app starts.
    ///
    /// Wrapped in `RefCell` for re-entrancy (Pitfall 7) — tests may
    /// install a stub reader, drop it, and re-install. The hook is
    /// thread-local because NSApp is itself a main-thread singleton
    /// and the reader's body queries `NSApp.effectiveAppearance` —
    /// off-main-thread reads are unsound.
    static SYSTEM_APPEARANCE_READER: RefCell<Option<SystemAppearanceReader>> =
        const { RefCell::new(None) };
}

/// Install the macOS NSAppearance KVO observer on `signal`. Called
/// from [`Theme::system_signal`] on macOS targets after the signal is
/// constructed.
///
/// If the hook is not yet registered (e.g., the user called
/// `Theme::system_signal()` before `openapp_platform::run_app`
/// installed the bridge), the signal is queued. The next call to
/// [`register_appearance_observer_hook`] drains the queue and
/// installs observers for every queued signal.
pub fn install_appearance_observer(signal: Signal<Theme>) {
    let hook_present = APPEARANCE_HOOK.with(|hook| hook.borrow().is_some());
    if hook_present {
        APPEARANCE_HOOK.with(|hook| {
            if let Some(f) = hook.borrow().as_ref() {
                f(signal);
            }
        });
    } else {
        PENDING_SIGNALS.with(|q| q.borrow_mut().push(signal));
    }
}

/// Register the cross-crate hook that installs the real NSAppearance
/// observer. Called from `openapp-platform`'s startup (or from the
/// `SystemThemeBackend` test-double's `install_for_test`).
///
/// **Drains the pending queue.** If [`Theme::system_signal`] has been
/// called one or more times before this function arrives, every
/// pending signal receives an observer install BEFORE this function
/// returns — closing the "signal created before hook registered" gap
/// atomically.
///
/// Re-installs are permitted (last-write wins). Production code
/// installs exactly once via `openapp-platform`'s startup; tests
/// install/uninstall via `SystemThemeBackend::install_for_test`.
pub fn register_appearance_observer_hook(hook: AppearanceObserverHook) {
    // Replace any prior hook (Pitfall 7 — re-entrancy for tests).
    APPEARANCE_HOOK.with(|cell| {
        *cell.borrow_mut() = Some(hook);
    });
    // Drain any pending signals into the freshly-installed hook.
    let mut drained: Vec<Signal<Theme>> =
        PENDING_SIGNALS.with(|q| std::mem::take(&mut *q.borrow_mut()));
    // A replacement hook must observe the existing shared source too. Do not
    // install it twice when its initial registration was still pending.
    if let Some(source) = SYSTEM_THEME_SOURCE.with(|slot| slot.borrow().clone()) {
        if !drained.iter().any(|signal| signal.id() == source.id()) {
            drained.push(source);
        }
    }
    for signal in drained {
        APPEARANCE_HOOK.with(|cell| {
            if let Some(f) = cell.borrow().as_ref() {
                f(signal);
            }
        });
    }
}

/// Clear the shared source and platform hooks at application teardown, after
/// native observers have been removed. Test backends use the same reset path.
#[doc(hidden)]
pub fn clear_appearance_observer_hook() {
    SYSTEM_THEME_SOURCE.with(|slot| *slot.borrow_mut() = None);
    SYSTEM_PALETTE_READER.with(|slot| *slot.borrow_mut() = None);
    APPEARANCE_HOOK.with(|cell| {
        *cell.borrow_mut() = None;
    });
    PENDING_SIGNALS.with(|q| q.borrow_mut().clear());
    // P4-theme-fix3 Sub-A0 — also clear the synchronous reader hook
    // so a subsequent `SystemThemeBackend::install_for_test()` re-
    // installs cleanly (the reader is installed alongside the
    // observer hook by `openapp-platform`'s startup, so it must clear
    // alongside as well).
    SYSTEM_APPEARANCE_READER.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

/// **P4-theme-fix3 Sub-A0** — Register the cross-crate synchronous
/// NSAppearance reader hook.
///
/// Called from `openapp-platform`'s startup (alongside
/// [`register_appearance_observer_hook`]) to install the reader that
/// `Theme::system()` consults synchronously. The reader queries
/// `NSApp.effectiveAppearance` on the main thread and returns `true`
/// when the host is in Dark mode.
///
/// **Pre-registration fallback (load-bearing).** Until this hook is
/// installed (e.g., before `openapp_platform::run_app` boots, or in
/// pure test environments that never call `register_appearance_observer_hook`),
/// `Theme::system()` returns `Theme::light()`: the defensive answer before
/// the platform layer has started.
///
/// Re-installs are permitted (last-write wins). Production code
/// installs exactly once via `openapp-platform`'s startup; tests
/// install/uninstall via __test-support helpers.
pub fn register_system_appearance_reader_hook(reader: SystemAppearanceReader) {
    SYSTEM_APPEARANCE_READER.with(|cell| {
        *cell.borrow_mut() = Some(reader);
    });
    let source = SYSTEM_THEME_SOURCE.with(|slot| slot.borrow().clone());
    if let Some(source) = source {
        source.set(Theme::system());
    }
}

/// A dedup-ing fan-out of the OS appearance into every retained
/// `Signal<Theme>`. The Windows platform
/// backend keeps one per thread: the installer hook `retain`s each
/// `Theme::system_signal()`, winit's `ThemeChanged` calls [`Self::notify`],
/// and a value equal to the last one applied is dropped so a repeated OS
/// broadcast never re-runs every theme effect. Target-independent so the
/// contract is witnessed on every host; macOS keeps its per-signal KVO
/// observers.
#[derive(Default)]
pub struct ThemeFanout {
    signals: RefCell<Vec<Signal<Theme>>>,
    last_dark: std::cell::Cell<Option<bool>>,
}

impl ThemeFanout {
    /// Publish a full desktop palette, including a contrast-only preference change.
    pub fn notify_palette(&self, theme: Theme) {
        self.last_dark.set(Some(theme.is_dark()));
        for signal in self.signals.borrow().iter() {
            if signal.peek() != theme {
                signal.set(theme.clone());
            }
        }
    }
    /// An empty fan-out (no signals, no last value).
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep `signal` up to date with every later [`Self::notify`].
    pub fn retain(&self, signal: Signal<Theme>) {
        self.signals.borrow_mut().push(signal);
    }

    /// Apply an OS appearance change: `Signal::set`s every retained signal
    /// to `Theme::dark()` / `Theme::light()`. Returns `false` (and touches
    /// nothing) when `is_dark` equals the last value applied.
    pub fn notify(&self, is_dark: bool) -> bool {
        if self.last_dark.get() == Some(is_dark) {
            return false;
        }
        self.last_dark.set(Some(is_dark));
        let theme = if is_dark {
            Theme::dark()
        } else {
            Theme::light()
        };
        for signal in self.signals.borrow().iter() {
            signal.set(theme.clone());
        }
        true
    }

    /// Drop every retained signal and forget the last value (loop exit).
    pub fn clear(&self) {
        self.signals.borrow_mut().clear();
        self.last_dark.set(None);
    }

    /// Number of retained signals.
    pub fn retained_count(&self) -> usize {
        self.signals.borrow().len()
    }
}

/// **P4-theme-fix3 Sub-A0** — Consult the cross-crate synchronous
/// NSAppearance reader hook.
///
/// Returns `true` when the host is in Dark mode AND the reader hook
/// is installed AND the reader returned `true`. Returns `false`
/// otherwise — including (a) the hook is not yet registered
/// (NSApp-not-yet-initialized fallback per the Sub-A0 contract),
/// (b) the hook returned `false` (Light mode), or (c) we're on a
/// non-macOS target.
///
/// **Why this lives in `openapp-style` (not `openapp-platform`).**
/// `Theme::system()` lives in `openapp-style` and must reach the
/// reader synchronously; the cross-crate hook pattern (the same
/// shape that `Theme::system_signal()` uses for the KVO observer)
/// is the canonical idiom for crossing the
/// `style → platform` boundary in the legal `platform → style`
/// dependency direction.
pub fn system_appearance_is_dark() -> bool {
    SYSTEM_APPEARANCE_READER.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|reader| reader())
            .unwrap_or(false)
    })
}

/// **P4-theme-fix3 Sub-B** — Test-support helper: force `Theme::system()`
/// to return a deterministic Theme value.
///
/// Used by the WCAG-AA ship-gate seam tests
/// (`seam_p4_theme_fix3_widget_app_default_meets_wcag_aa_*`) to
/// bypass the NSAppearance dependency in headless test environments
/// where `cargo test` cannot reliably manipulate the host's
/// appearance preference.
///
/// Returns a guard whose `Drop` impl clears the forced reader,
/// restoring the default fallback (returns light). Callers MUST keep
/// the guard alive for the duration of the test body — letting it
/// drop early reverts to the default fallback mid-test.
///
/// **Cfg-gated (test support only).** This `pub fn` is gated
/// behind `#[cfg(any(test, feature = "__test-support"))]` so production
/// builds cannot trivially force a theme override. The audit-ap11
/// detector treats cfg-gated `pub fn`s as legitimate __test-support
/// introspection, not LETTER-not-SPIRIT crate-local-tests-as-
/// production-caller surfaces.
#[cfg(any(test, feature = "__test-support"))]
pub fn force_system_theme_for_test(theme: Theme) -> ForceSystemThemeGuard {
    let is_dark = theme.is_dark();
    // theme-roles: install the FULL theme, not just its mode bit — a branded
    // theme passed here used to be silently replaced by the stock light /
    // dark one (`Theme::system()` consults this first).
    FORCED_SYSTEM_THEME.with(|cell| *cell.borrow_mut() = Some(theme));
    // Reader registration seeds an existing shared source synchronously.
    register_system_appearance_reader_hook(Box::new(move || is_dark));
    ForceSystemThemeGuard { _private: () }
}

#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    /// The FULL theme [`force_system_theme_for_test`] installed, returned
    /// verbatim by `Theme::system()` while its guard lives.
    static FORCED_SYSTEM_THEME: std::cell::RefCell<Option<Theme>> =
        const { std::cell::RefCell::new(None) };
}

/// The theme [`force_system_theme_for_test`] currently forces, if any.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn forced_system_theme() -> Option<Theme> {
    FORCED_SYSTEM_THEME.with(|cell| cell.borrow().clone())
}

/// **P4-theme-fix3 Sub-B** — RAII guard returned by
/// [`force_system_theme_for_test`]. Clears the forced reader and the forced
/// theme on drop.
///
/// Public surface is intentionally minimal — the guard is opaque;
/// callers cannot construct it directly (the private `_private: ()`
/// field). Drop is the only meaningful operation.
#[cfg(any(test, feature = "__test-support"))]
#[must_use = "ForceSystemThemeGuard must be held for the test body; \
              dropping it early reverts to the default fallback"]
pub struct ForceSystemThemeGuard {
    _private: (),
}

#[cfg(any(test, feature = "__test-support"))]
impl Drop for ForceSystemThemeGuard {
    fn drop(&mut self) {
        // G79 / Class D: EVERY thread-local touched from `Drop` uses
        // `try_with` — the guard may drop during thread teardown (a test body
        // that panics), where a bare `with` on an already-destroyed sibling
        // slot (TLS destructors run LIFO) is a fatal abort.
        let _ = SYSTEM_APPEARANCE_READER.try_with(|cell| {
            *cell.borrow_mut() = None;
        });
        let _ = FORCED_SYSTEM_THEME.try_with(|cell| *cell.borrow_mut() = None);
    }
}

/// Test-only diagnostic: peek at whether the hook is currently
/// installed. Gated behind the `__test-support` feature so production
/// builds can't trivially introspect.
#[cfg(any(test, feature = "__test-support"))]
#[allow(dead_code)] // for downstream test crates; no in-crate consumer required
pub fn appearance_observer_hook_is_installed() -> bool {
    APPEARANCE_HOOK.with(|cell| cell.borrow().is_some())
}

/// Test-only diagnostic: peek at the pending-queue length.
#[cfg(any(test, feature = "__test-support"))]
#[allow(dead_code)] // for downstream test crates; no in-crate consumer required
pub fn appearance_pending_queue_len() -> usize {
    PENDING_SIGNALS.with(|q| q.borrow().len())
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_style::platform_bridge::appearance_hooks",
        Affinity::OwnerThread,
        &[
            "openapp_style::platform_bridge::SYSTEM_THEME_SOURCE",
            "openapp_style::platform_bridge::SYSTEM_PALETTE_READER",
            "openapp_style::platform_bridge::APPEARANCE_HOOK",
            "openapp_style::platform_bridge::PENDING_SIGNALS",
            "openapp_style::platform_bridge::SYSTEM_APPEARANCE_READER",
        ],
        clear_appearance_observer_hook,
    ))?;
    Ok(())
}
