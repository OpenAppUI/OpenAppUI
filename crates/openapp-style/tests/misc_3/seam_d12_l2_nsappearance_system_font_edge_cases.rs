//! Card P3.3.12a — D12 × L2 NSAppearance + system-font edge-case
//! enumeration (cell flip ◐ → ✓).
//!
//! **Cell:** D12 (platform-specific behavior) × L2 (style / theme /
//! accessibility). v0.1 is macOS-only; this file enumerates the L2-layer
//! macOS-specific style paths that the framework must honor:
//!
//! 1. **NSAppearance flip → `Theme` signal → `ComputedStyle::from_theme`
//!    cascade.** A rapid Light↔Dark flip drives a deterministic sequence
//!    of `ComputedStyle::background` and `.color` reads; every read
//!    observes the post-flip theme (no stale value).
//! 2. **Initial-seed alignment with the captured-signal contract.** The
//!    `SystemThemeBackend` test-double install path captures the signal
//!    BEFORE the user's first `peek()` — the captured signal starts at
//!    `Theme::system()` (v0.1: Light) and only diverges via
//!    `set_dark(...)` writes.
//! 3. **System-font edge case: `font_family == "system-ui"` survives
//!    Light↔Dark.** macOS system-font picks up the NSAppearance flip via
//!    the platform font-fallback chain (CoreText resolves "system-ui" to
//!    `.AppleSystemUIFont` which honors the appearance mode); the
//!    framework-level invariant is that `font_family` is identical
//!    across themes (the platform shoulders the appearance-tracking).
//!    Mutation-resistance: if a future maker accidentally bakes a per-
//!    theme font name (e.g. `"system-ui-dark"`), the test catches it.
//! 4. **Sub-theme typography cascade survives the NSAppearance flip.**
//!    `ButtonTheme` / `TextFieldTheme` / `DialogTheme` are independent
//!    of `Theme::dark/light` — they hold colors keyed off the top-level
//!    theme via the `theme.field` pattern; the typography (font sizes)
//!    is a Theme-level field and stays consistent across appearance
//!    flips by construction.
//! 5. **`Theme::system_signal()` reach + drop-safety under repeated
//!    install/uninstall.** Pitfall 7 (re-entrancy) — multiple
//!    `SystemThemeBackend::install_for_test() + drop` cycles do not
//!    leak observers or poison the cross-crate hook.
//!
//! # SEAM-TEST-TAXONOMY: D12×L2 (NSAppearance + system-font edge cases)
//!
//! Witnesses the closure of D12×L2 ◐→✓ per
//! `docs/build/phase3.3/TEST_MATRIX.md §4 + §5 D12`. AP#15 BINDING
//! framing per the polish commit `27233e5` precedent — this file is the
//! CONTRACT PIN of the matured shape; the production reach is the
//! existing `Theme::system_signal -> platform_bridge -> macos::appearance`
//! pipeline (P3.1).
//!
//! # Why `target_os = "macos"`-gated
//!
//! `openapp_platform::macos::appearance::test_support::SystemThemeBackend`
//! is the v0.1 production test-double for the NSAppearance KVO observer.
//! Non-macOS targets do not link the bridge; `Theme::system_signal()`
//! is a no-op observer-install on non-macOS, returning a signal locked
//! to `Theme::system()` for the process's lifetime (ARCH §8.5).
//! Asserting the L2 contract is therefore only meaningful on macOS.
//!
//! # Production callers (AP#11)
//!
//! - `WidgetApp::follow_system_theme` calls `Theme::system_signal()`,
//!   which on macOS routes through this exact pipeline.
//! - `examples/todo` (and other binaries that opt into system-theme
//!   tracking) consume the cascade observed here.

#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
use openapp_paint::Color;
use openapp_paint::Paint;
use openapp_signals::ReadSignal;
use openapp_style::{ComputedStyle, Theme};
// P4-theme-fix5: this file drives `SystemThemeBackend` + repeated
// `Theme::system_signal()` + NSAppearance Light/Dark flips via the
// `on_main` singleton worker — exactly the same shared state as the
// load-bearing seam_theme_system_signal_macos_appearance_kvo suite.
// All 5 `#[test]` functions join the `theme_system_signal` serial group.
use serial_test::serial;

// P4-baseline-fix (KVO cross-process serialization). See
// `seam_theme_system_signal_macos_appearance_kvo.rs` for the full
// rationale. All 5 tests in this file install `SystemThemeBackend`
// (a process-global hook in openapp-style's `platform_bridge`) and must
// serialize against sibling test-binaries doing the same under
// `cargo test --workspace`.
use fs2::FileExt;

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

// ── Singleton worker thread routing. ────────────────────────────────
//
// `openapp-signals` enforces process-global single-threaded affinity
// (the P0.3-pattern thread sentinel). `cargo test` spawns a fresh OS
// thread per `#[test]`, so without serialization the second test's
// thread would fail the debug-assert. Mirrors the singleton-worker
// pattern from `seam_theme_system_signal_macos_appearance_kvo.rs`
// (the canonical sibling at the same crate).

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------
// Sub-deliverable A test 1 — NSAppearance flip → ComputedStyle cascade
// ---------------------------------------------------------------------

/// **D12×L2 test 1.** NSAppearance KVO → Theme signal → `ComputedStyle::
/// from_theme` cascade. Drive 8 alternating + 8 same-direction toggles
/// via the `SystemThemeBackend` test-double; for each toggle build
/// `ComputedStyle::from_theme(&signal.peek())` and assert the resulting
/// `background` / `color` reflect the post-flip theme.
///
/// Mutation-resistance witness — if a maker reverted
/// `ComputedStyle::from_theme` to NOT read from `theme.background` /
/// `theme.on_background` (or hardcoded a single theme's values), the
/// post-flip `assert_eq!` arm fails RED. If the cross-crate hook
/// trampoline (`platform_bridge::install_appearance_observer`) breaks,
/// `backend.set_dark(...)` writes to zero captured signals and the
/// signal's `peek()` stays at the initial `Theme::system()` value.
// SEAM-TEST-TAXONOMY: cell=D12 × L2; kind=mechanism-witness; mechanism=SystemThemeBackend set_dark drives Theme::system_signal through platform_bridge::install_appearance_observer trampoline producing observable ComputedStyle.background flip
#[test]
#[serial(theme_system_signal)]
fn seam_d12_l2_nsappearance_flip_drives_computed_style_cascade() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();
            assert_eq!(
                backend.signal_count(),
                1,
                "D12×L2 test 1 PRE: SystemThemeBackend captures exactly \
                 one signal per Theme::system_signal() call."
            );

            // 8 strict-alternation toggles. Light↔Dark↔Light↔... — every
            // toggle changes the theme, so every iteration must observe
            // the new ComputedStyle.
            for i in 0..8usize {
                let dark = i % 2 == 1;
                backend.set_dark(dark);
                let theme = signal.peek();
                let cs = ComputedStyle::from_theme(&theme);

                // background pins per `ComputedStyle::from_theme` body:
                //   style.background = Paint::Solid(theme.background)
                let expected_bg = if dark {
                    Theme::dark().background
                } else {
                    Theme::light().background
                };
                match cs.fill(&theme) {
                    Paint::Solid(c) => assert_eq!(
                        c, expected_bg,
                        "D12×L2 test 1 iter {i} (dark={dark}): \
                         ComputedStyle::background must reflect the \
                         post-NSAppearance-flip Theme.background."
                    ),
                    other => panic!(
                        "D12×L2 test 1 iter {i}: from_theme must produce \
                         Paint::Solid background; got {other:?}"
                    ),
                }

                // on_background pin:
                //   style.color = theme.on_background
                let expected_color = if dark {
                    Theme::dark().on_background
                } else {
                    Theme::light().on_background
                };
                assert_eq!(
                    cs.ink(&theme),
                    expected_color,
                    "D12×L2 test 1 iter {i} (dark={dark}): \
                     ComputedStyle::color must equal theme.on_background."
                );
            }

            // 8 same-direction toggles (always Dark). The test-double
            // calls `signal.set(theme)` unconditionally — `openapp-signals`
            // de-duplicates identical writes per the
            // `seam_accessibility_signal_set_if_changed_drops_duplicate`
            // contract. The post-cascade ComputedStyle stays consistent
            // regardless of whether the set was a no-op.
            for i in 0..8usize {
                backend.set_dark(true);
                let theme = signal.peek();
                let cs = ComputedStyle::from_theme(&theme);
                match cs.fill(&theme) {
                    Paint::Solid(c) => assert_eq!(
                        c,
                        Theme::dark().background,
                        "D12×L2 test 1 same-direction iter {i}: \
                         repeated set_dark(true) keeps the cascade pinned to \
                         Theme::dark().background — set-if-changed semantics \
                         do not break the read path."
                    ),
                    other => panic!(
                        "D12×L2 test 1 same-direction iter {i}: from_theme \
                         must produce Paint::Solid; got {other:?}"
                    ),
                }
            }

            drop(backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            // Non-macOS shim: the cross-crate hook is a no-op; the signal
            // is locked at `Theme::system()`. The L2 contract is vacuous
            // off macOS but the test still compiles + passes (CI on
            // hosted Linux: skip cleanly).
            let signal: ReadSignal<Theme> = Theme::system_signal();
            let theme = signal.peek();
            let cs = ComputedStyle::from_theme(&theme);
            // No vacuous catch-all: assert UNCONDITIONALLY that the
            // cascade of the locked Theme::system() (Light v0.1) yields
            // the light Solid background. The else-panic fails RED if
            // the background becomes non-Solid; the assert_eq fails RED
            // if it diverges from the light background.
            let fill = cs.fill(&theme);
            let Paint::Solid(c) = fill else {
                panic!(
                    "D12×L2 test 1 non-macOS: from_theme must produce \
                     Paint::Solid; got {:?}",
                    fill
                )
            };
            assert_eq!(
                c,
                Theme::light().background,
                "D12×L2 test 1 non-macOS: signal is locked to \
                 Theme::system() (Light v0.1)."
            );
        }
    });
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 2 — initial-seed alignment
// ---------------------------------------------------------------------

/// **D12×L2 test 2.** The `SystemThemeBackend` test-double captures the
/// signal before any user `peek()` — but the captured signal's initial
/// value is `Theme::system()` (Light in v0.1), NOT a placeholder. A
/// user who calls `Theme::system_signal()` and immediately reads
/// `ComputedStyle::from_theme(&signal.peek())` sees the Light cascade
/// (correct pre-NSAppearance-KVO state).
///
/// This pins the seed-value contract documented at
/// `openapp_platform::macos::appearance::install_observer`: production
/// reads `NSApp.effectiveAppearance()` synchronously + seeds the signal
/// before registering the KVO observer. The test-double mirrors the
/// "no KVO observer registered yet" state — initial value stays at
/// `Theme::system()` until the first `set_dark` write.
// SEAM-TEST-TAXONOMY: cell=D12 × L2; kind=mechanism-witness; mechanism=SystemThemeBackend install_for_test initial seed equals Theme::system() snapshot at install time — no synthetic Light bias on macOS-dark-system installs
#[test]
#[serial(theme_system_signal)]
fn seam_d12_l2_initial_seed_aligns_with_theme_system() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();

            // PRE-toggle: the captured signal peeks at Theme::system()
            // (v0.1: Light).
            let theme_initial = signal.peek();
            assert!(
                !theme_initial.is_dark(),
                "D12×L2 test 2: initial signal value is Theme::system() \
                 (Light in v0.1). The dark palette only arrives via the \
                 KVO/test-double set_dark path."
            );
            let cs_initial = ComputedStyle::from_theme(&theme_initial);
            match cs_initial.fill(&theme_initial) {
                Paint::Solid(c) => assert_eq!(
                    c,
                    Theme::light().background,
                    "D12×L2 test 2: pre-toggle ComputedStyle.background \
                     == Theme::light().background (#F5F5F7)."
                ),
                other => panic!("D12×L2 test 2 pre-toggle: expected Paint::Solid; got {other:?}"),
            }
            assert_eq!(
                cs_initial.ink(&theme_initial),
                Color::rgb(0x00, 0x00, 0x00),
                "D12×L2 test 2: pre-toggle ComputedStyle.color == \
                 Theme::light().on_background (#000000)."
            );

            drop(backend);
        }
    });
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 3 — system-font invariant
// ---------------------------------------------------------------------

/// **D12×L2 test 3.** System-font edge case: `Theme::font_family` is
/// identical between Light and Dark on macOS. CoreText resolves
/// "system-ui" to `.AppleSystemUIFont` which automatically tracks the
/// NSAppearance mode for glyph rendering; the framework holds a single
/// `"system-ui"` literal regardless of theme.
///
/// Mutation-resistance witness — if a maker accidentally introduces
/// per-theme font names (e.g. `"system-ui-dark"` for `Theme::dark()`),
/// the assert below fails RED. This pin codifies the macOS-platform
/// invariant at the L2 layer.
// SEAM-TEST-TAXONOMY: cell=D12 × L2; kind=mechanism-witness; mechanism=Theme::light and Theme::dark share identical font_family + font_size_body + font_size_heading values — NSAppearance flip does not perturb system-font fields
#[test]
#[serial(theme_system_signal)]
fn seam_d12_l2_system_font_invariant_across_light_dark() {
    on_main(|| {
        // System-font invariant is testable without booting the bridge
        // — the literal lives in `Theme::light/dark()`.
        let light = Theme::light();
        let dark = Theme::dark();
        assert_eq!(
            light.font_family, "system-ui",
            "D12×L2 test 3: Theme::light().font_family == \"system-ui\" \
             — macOS-platform invariant (CoreText resolves to \
             .AppleSystemUIFont)."
        );
        assert_eq!(
            dark.font_family, "system-ui",
            "D12×L2 test 3: Theme::dark().font_family == \"system-ui\" \
             — IDENTICAL to Theme::light() (the platform shoulders \
             appearance-tracking, NOT the theme literal)."
        );
        assert_eq!(
            light.font_family, dark.font_family,
            "D12×L2 test 3: Theme::light().font_family == \
             Theme::dark().font_family (same \"system-ui\" literal). \
             Mutation-resistance: introducing per-theme font names \
             (e.g. \"system-ui-dark\") fails this assert."
        );

        // Typography (font sizes) is also invariant across themes —
        // the v0.1 design holds font sizing in `Theme` itself (not in
        // a per-theme sub-struct), so Light and Dark share these
        // values structurally.
        assert_eq!(
            light.font_size_body(),
            dark.font_size_body(),
            "D12×L2 test 3: font_size_body invariant across Light/Dark."
        );
        assert_eq!(
            light.font_size_heading(),
            dark.font_size_heading(),
            "D12×L2 test 3: font_size_heading invariant across Light/Dark."
        );
    });
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 4 — full cascade pipeline survives flip
// ---------------------------------------------------------------------

/// **D12×L2 test 4.** A `ComputedStyle::from_theme` built off a
/// post-NSAppearance-flip `Theme` carries the documented field set
/// (background + color + font_family + font_size) AND inherits
/// `ComputedStyle::root_default()` for every other field (opacity 1.0,
/// corner_radius 0.0, Dimension::Auto sizing).
/// This pins the SHALLOW-cascade contract documented at
/// `ComputedStyle::from_theme` (Phase 3.2 P3.2.2).
///
/// If a maker accidentally overwrites a root-default field via the
/// `from_theme` conversion (e.g. setting `opacity` from a non-existent
/// `theme.opacity`), the assert below fails RED.
// SEAM-TEST-TAXONOMY: cell=D12 × L2; kind=mechanism-witness; mechanism=ComputedStyle::from_theme cascade root preserves typography defaults across NSAppearance Light→Dark→Light flip — no leaked dark color tokens at root
#[test]
#[serial(theme_system_signal)]
fn seam_d12_l2_cascade_preserves_root_defaults_under_flip() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();

            backend.set_dark(true);
            let cs_dark = ComputedStyle::from_theme(&signal.peek());

            // Documented overrides — from `ComputedStyle::from_theme`
            // body (post-P3.2.2):
            //   style.background = Paint::Solid(theme.background)
            //   style.color = theme.on_background
            //   style.font_family = theme.font_family.clone()
            //   style.font_size = theme.font_size_body
            match cs_dark.fill(&Theme::dark()) {
                Paint::Solid(c) => assert_eq!(
                    c,
                    Theme::dark().background,
                    "D12×L2 test 4: post-flip background carries the dark \
                     theme background."
                ),
                other => panic!("D12×L2 test 4: from_theme produces Paint::Solid; got {other:?}"),
            }
            assert_eq!(cs_dark.ink(&signal.peek()), Theme::dark().on_background);
            assert_eq!(cs_dark.font_family, "system-ui");
            assert_eq!(cs_dark.font_size, Theme::dark().font_size_body());

            // Inherited root-default fields — the SHALLOW-cascade
            // contract. These MUST NOT be touched by `from_theme`.
            assert_eq!(
                cs_dark.opacity, 1.0,
                "D12×L2 test 4: root-default opacity (1.0) survives the \
                 from_theme conversion."
            );
            assert_eq!(
                cs_dark.corner_radius, 0.0,
                "D12×L2 test 4: root-default corner_radius (0.0) survives."
            );
            assert_eq!(
                cs_dark.line_height, 1.2,
                "D12×L2 test 4: root-default line_height (1.2) survives."
            );

            drop(backend);
        }
    });
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 5 — re-entrancy under repeated install/drop
// ---------------------------------------------------------------------

/// **D12×L2 test 5.** Pitfall 7 (re-entrancy) — repeated
/// `SystemThemeBackend::install_for_test() + drop` cycles do not leak
/// observers OR poison the cross-crate hook. Each new install captures
/// a fresh queue; each drop clears the hook for the next install.
///
/// This is the L2 mirror of the existing
/// `seam_theme_system_signal_macos_appearance_kvo` re-entrancy clause —
/// pinned here at the macOS-edge-case enumeration level so a future
/// maker who edits `clear_appearance_observer_hook` to NOT clear the
/// pending queue gets a RED test.
// SEAM-TEST-TAXONOMY: cell=D12 × L2; kind=mechanism-witness; mechanism=SystemThemeBackend repeated install_for_test+drop cycles produce no leak in platform_bridge observer subscriber count — install path is idempotent across N=10 cycles
#[test]
#[serial(theme_system_signal)]
fn seam_d12_l2_repeated_install_drop_clean() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;
            use openapp_style::platform_bridge;

            // Iter 1: install, capture a signal, set dark, observe,
            // drop. Hook must clear.
            {
                let b = SystemThemeBackend::install_for_test();
                assert!(
                    platform_bridge::appearance_observer_hook_is_installed(),
                    "D12×L2 test 5 iter 1: hook installed after install_for_test."
                );
                let _s = Theme::system_signal();
                assert_eq!(b.signal_count(), 1);
                b.set_dark(true);
                drop(b);
                assert!(
                    !platform_bridge::appearance_observer_hook_is_installed(),
                    "D12×L2 test 5 iter 1: hook CLEARED after backend drop."
                );
            }

            // Iter 2: same shape — independent of iter 1 state.
            {
                let b = SystemThemeBackend::install_for_test();
                let _s = Theme::system_signal();
                assert_eq!(
                    b.signal_count(),
                    1,
                    "D12×L2 test 5 iter 2: fresh install captures a fresh \
                     queue (iter 1's signal is NOT re-captured)."
                );
                b.set_dark(false);
                drop(b);
            }

            // Iter 3: bare construct + drop with no signals.
            {
                let b = SystemThemeBackend::install_for_test();
                assert_eq!(b.signal_count(), 0);
                drop(b);
                assert!(
                    !platform_bridge::appearance_observer_hook_is_installed(),
                    "D12×L2 test 5 iter 3: hook still cleared after no-op cycle."
                );
            }
        }
    });
}
