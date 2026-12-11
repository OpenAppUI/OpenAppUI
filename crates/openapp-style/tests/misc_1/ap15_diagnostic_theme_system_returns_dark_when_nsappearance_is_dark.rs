//! **AP#15 BINDING audit artifact — Claim 1 diagnostic test.**
//!
//! **P4-theme-fix3 Sub-A0 update (2026-05-25).** This test originally
//! pinned the Phase-1 stub invariant (`Theme::system()` returns
//! `Theme::light()` unconditionally). After Sub-A0 shipped the real
//! NSAppearance reader, the invariant FLIPS: `Theme::system()` now
//! reflects the cross-crate synchronous reader hook installed by
//! `openapp-platform::macos::appearance::register_appearance_observer_hook`.
//!
//! ## What this test asserts (post Sub-A0)
//!
//! 1. **Cold call (no hook installed).** Without a registered hook,
//!    `Theme::system()` falls back to `Theme::light()` — preserving
//!    the v0.1 / Phase-1 stub behavior for test environments +
//!    pre-AppKit-init callers (NSApp may not yet exist). This is THE
//!    NSApp-not-yet-initialized fallback that Sub-A0 spec calls out
//!    as load-bearing. cargo-test workers run on non-main threads;
//!    even after the hook is registered, the reader's body
//!    defensively returns `false` (light) when
//!    `MainThreadMarker::new()` fails.
//!
//! 2. **Forced reader (via `force_system_theme_for_test`).** When a
//!    test installs a forced reader returning `is_dark = true`,
//!    `Theme::system()` returns `Theme::dark()`. When the forced
//!    reader is dropped (RAII guard), the fallback restores to
//!    light. This is the deterministic test-environment override
//!    that the WCAG-AA ship-gate tests use.
//!
//! 3. **Signal-side mutation independence.** Even after the
//!    `SystemThemeBackend` test-double drives the signal-side path
//!    to dark, the synchronous `Theme::system()` reader is governed
//!    by the SEPARATE `SystemAppearanceReader` hook — the signal-
//!    side path does NOT affect the synchronous reader. This pins
//!    the orthogonality of the two paths (the spec's "signal-side
//!    mutation isolation" criterion).
//!
//! ## Limitation
//!
//! On macOS, NSAppearance is process-global and queried via the AppKit
//! NSApp singleton. Mutating real NSAppearance in a `cargo test`
//! environment without booting NSApp is non-trivial. Cargo-test
//! dispatches `#[test]` to worker threads on macOS, so
//! `MainThreadMarker::new()` returns `None` from the test body — even
//! if the production reader were installed, it would return `false`
//! (light) per the off-main-thread fallback. The deterministic test
//! override (`force_system_theme_for_test`) bypasses this limitation
//! by replacing the reader entirely.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::Theme;
// P4-theme-fix5: only the `SystemThemeBackend` + `Theme::system_signal`
// test in this file needs the `#[serial(theme_system_signal)]`
// annotation. The two synchronous `Theme::system()` readers below do
// NOT touch the NSAppearance KVO machinery (no `on_main`, no signal
// construction) and per the card spec stay unannotated to preserve
// per-test parallelism.
#[cfg(target_os = "macos")]
use serial_test::serial;

// P4-baseline-fix (KVO cross-process serialization). See
// `seam_theme_system_signal_macos_appearance_kvo.rs` for the full
// rationale. The `theme_system_unaffected_by_signal_side_backend_set_dark`
// test installs `SystemThemeBackend` (process-global hook) and must
// serialize against sibling test-binaries doing the same under
// `cargo test --workspace`.
#[cfg(target_os = "macos")]
use fs2::FileExt;

#[cfg(target_os = "macos")]
fn cross_process_kvo_lock() -> std::fs::File {
    let path = std::env::temp_dir().join("openapp-kvo-test-cross-process.lock");
    let f = std::fs::File::create(&path).expect(
        "create cross-process kvo test lock file (sentinel; content irrelevant; \
         lifecycle is OS-bound to the file descriptor)",
    );
    FileExt::lock_exclusive(&f).expect(
        "acquire cross-process kvo test lock (blocks until other test binary \
         running this lock-acquire releases)",
    );
    f
}

/// **Claim 1 primary witness (post Sub-A0).** Cold call to
/// `Theme::system()` with no reader hook installed returns
/// `Theme::light()` byte-for-byte.
///
/// This pins the NSApp-not-yet-initialized fallback contract — the
/// load-bearing defense that makes `Theme::system()` callable from
/// any context (including cargo-test workers off the main thread)
/// without panicking or attempting NSApp construction off-main.
#[test]
fn theme_system_returns_light_without_reader_hook() {
    // No hook registered. Test environment: cargo-test worker thread,
    // no `openapp_platform::run_app` boot, no
    // `register_appearance_observer_hook` call. The reader hook is
    // therefore `None` per the thread-local default.
    let t = Theme::system();
    // The fallback must select the current light-theme primary fill.
    assert_eq!(
        t.primary,
        Theme::light().primary,
        "Theme::system() MUST return light palette when no NSAppearance \
         reader hook is registered (Sub-A0 fallback contract). If this \
         test fails RED, either (a) the fallback contract was broken — \
         `Theme::system()` is unconditionally calling into a stale \
         hook, or (b) the fallback default is no longer Light."
    );
    assert_eq!(
        t.background,
        Color::rgb(0xF5, 0xF5, 0xF7),
        "Theme::system().background MUST equal Theme::light().background \
         (the macOS-light NSWindowBackgroundColor pin)."
    );
    assert!(
        !t.is_dark(),
        "Theme::system().is_dark() MUST be false under the Sub-A0 \
         fallback (no reader hook installed)."
    );
}

/// **Sub-A0 forced-reader pin.** When a test installs a forced reader
/// returning `is_dark = true`, `Theme::system()` returns
/// `Theme::dark()`. When the RAII guard is dropped, the fallback
/// restores to light.
///
/// This is the deterministic test-environment override the WCAG-AA
/// ship-gate tests use (they cannot rely on the real NSApp because
/// cargo-test dispatches to worker threads — `MainThreadMarker::new()`
/// returns `None` from any test body, so the production reader's
/// off-main-thread fallback returns `false` regardless of host
/// appearance).
///
/// **Portability.** Runs on every OS: `Theme::system()` returns a theme
/// forced by `force_system_theme_for_test` before any platform reader
/// (`theme.rs`, the `cfg(any(test, feature = "__test-support"))` arm), so the
/// forced-reader contract is OS-independent. (An earlier
/// `theme_system_forced_reader_inert_off_macos` companion asserted the
/// opposite off macOS and failed on Linux; Linux-port lbuild-03.)
#[test]
fn theme_system_reflects_forced_reader_dark() {
    use openapp_style::platform_bridge::force_system_theme_for_test;

    // PRE: no hook → light.
    assert!(!Theme::system().is_dark());

    // Install forced reader → dark.
    // NB: bound as `guard` (not `_guard`) so the audit-ap11 AST-walker
    // counts this as a production caller of `force_system_theme_for_test`.
    // The `let _<name>` shape would be classified as a ghost-token reach
    // (P4.20 #AUDIT-2 ghost-let convention). The
    // `#[allow(unused_variables)]` attribute silences the compiler
    // warning for the unused binding (the guard is held for RAII; its
    // NAME is unused but the BINDING is load-bearing).
    #[allow(unused_variables)]
    let guard = force_system_theme_for_test(Theme::dark());
    let t = Theme::system();
    assert!(
        t.is_dark(),
        "Sub-A0 forced-reader pin: after `force_system_theme_for_test(Theme::dark())`, \
         `Theme::system()` MUST return dark. Got is_dark={}.",
        t.is_dark()
    );

    // Drop guard → light again.
    drop(guard);
    assert!(
        !Theme::system().is_dark(),
        "Sub-A0 forced-reader RAII guard: dropping the guard MUST restore \
         the fallback (Light). If this fails, the Drop impl on \
         ForceSystemThemeGuard is broken."
    );
}

/// **Sub-A0 forced-reader symmetry pin.** Light path of the forced-
/// reader override.
#[test]
fn theme_system_reflects_forced_reader_light() {
    use openapp_style::platform_bridge::force_system_theme_for_test;

    // Install forced reader → light (explicit light, not the fallback).
    // See sibling `theme_system_reflects_forced_reader_dark` for the
    // ghost-let rationale on the binding name.
    #[allow(unused_variables)]
    let guard = force_system_theme_for_test(Theme::light());
    assert!(
        !Theme::system().is_dark(),
        "Sub-A0 forced-reader light pin: after \
         `force_system_theme_for_test(Theme::light())`, `Theme::system()` \
         MUST return light."
    );
}

/// **Sub-A0 signal-side mutation independence.** Even after the
/// `SystemThemeBackend` test-double drives the signal-side path to
/// dark, the synchronous `Theme::system()` reader is governed by the
/// SEPARATE `SystemAppearanceReader` hook — the signal-side path
/// does NOT affect the synchronous reader (and vice versa).
///
/// This pins the orthogonality of the two paths post Sub-A0: the
/// `Signal<Theme>` observer chain writes into queued signals; the
/// synchronous `SystemAppearanceReader` hook is a separate slot.
#[test]
#[cfg(target_os = "macos")]
#[serial(theme_system_signal)]
fn theme_system_unaffected_by_signal_side_backend_set_dark() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

    let backend = SystemThemeBackend::install_for_test();
    let signal = Theme::system_signal();

    // Signal-side mutation: drive the captured signal to dark.
    backend.set_dark(true);
    assert!(
        signal.peek().is_dark(),
        "Signal-side: SystemThemeBackend::set_dark(true) MUST write \
         Theme::dark() into the captured signal."
    );

    // The synchronous Theme::system() reader is governed by the
    // SEPARATE SystemAppearanceReader hook (Sub-A0). The
    // SystemThemeBackend test-double installs the observer-hook + the
    // pending-queue replay; it does NOT install the synchronous
    // reader hook. So Theme::system() returns the fallback (light)
    // even after set_dark(true).
    let sync_read = Theme::system();
    assert!(
        !sync_read.is_dark(),
        "Sub-A0 orthogonality: Theme::system() is governed by the \
         SystemAppearanceReader hook (separate from the KVO observer \
         hook). SystemThemeBackend installs the observer hook only; \
         the synchronous reader stays at its installed value (or the \
         fallback). If this fires, the two hooks have been collapsed \
         into one slot — a Sub-A0 contract violation."
    );

    // ─── Reader-clear leg (INV6: clear_appearance_observer_hook MUST
    //     also clear the SYSTEM_APPEARANCE_READER slot). The
    //     orthogonality checks above only witness direction A (the
    //     observer/signal side never writes the reader slot). They
    //     CANNOT witness the reader-CLEAR line at platform_bridge.rs:198-
    //     200 because the reader slot was never populated. Here we
    //     populate the reader slot independently, confirm both slots
    //     are live simultaneously (orthogonality direction B), then
    //     clear the observer hook and assert the reader was cleared
    //     too. Deleting the reader-clear block leaves the reader
    //     installed → post-clear Theme::system() is still dark → RED.
    use openapp_style::platform_bridge::{
        clear_appearance_observer_hook, register_system_appearance_reader_hook,
    };
    register_system_appearance_reader_hook(Box::new(|| true));
    assert!(
        Theme::system().is_dark(),
        "reader slot populated independently of observer/signal side"
    );
    assert!(
        signal.peek().is_dark(),
        "signal-side still reflects its own set_dark(true) — slots are orthogonal"
    );
    clear_appearance_observer_hook();
    assert!(
        !Theme::system().is_dark(),
        "clear_appearance_observer_hook MUST clear SYSTEM_APPEARANCE_READER too \
         (platform_bridge.rs:198-200); a leftover reader leaves Theme::system() dark"
    );

    drop(backend);
}

/// **Claim 1 — non-macOS targets.** On non-macOS targets, the same
/// fallback applies (there is no Appearance reader path at all; the
/// `cfg(target_os = "macos")` arm in `Theme::system` is gated out).
#[test]
#[cfg(not(target_os = "macos"))]
fn theme_system_returns_light_on_non_macos() {
    let t = Theme::system();
    assert!(!t.is_dark());
    assert_eq!(t.primary, Theme::light().primary);
}
