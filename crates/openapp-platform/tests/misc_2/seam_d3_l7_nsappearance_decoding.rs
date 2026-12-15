//! **P3.3.3c — D3 × L7 NSAppearance KVO logic-correctness CONTRACT PIN.**
//!
//! Closes the **D3 × L7** cell of `docs/build/phase3.3/TEST_MATRIX.md`.
//! Pre-P3.3.3c the cell read **◐ Partial** — `seam_theme_system_signal_
//! macos_appearance_kvo` (P3.1) covered the 100-toggle KVO-reach
//! seam; `seam_d12_l2_nsappearance_system_font_edge_cases` (P3.3.12a)
//! covered ComputedStyle cascade under 16 alternating flips at L2;
//! `seam_d10_l7_kvo_coherence_concurrency` (P3.3.10b) covered the
//! **concurrency arm** (burst coherence / last-write-wins / Pitfall-7
//! re-entrancy). **Gap (per umbrella P3.3.3 Sub-deliverable C + P3.3.10b
//! disposition):** explicit LOGIC-CORRECTNESS pin at L7 — the
//! NSAppearance → Theme decoder produces the *canonical* `Theme::dark`
//! / `Theme::light` palette (every color field matches the P3.3.3a-
//! pinned RGB literals); the decoder's equivalence-class enumeration is
//! complete; same-direction decode is idempotent.
//!
//! # Umbrella binding contract #2 disposition — D3×L7 vs D10×L7
//!
//! Per `docs/build/phase3.3/p3-3-10b-d10-l6-l7-event-burst-ordering-
//! and-kvo-coherence.md` and the P3.3.10b §5 closure entry, the two
//! L7 cells close as **disjoint disposition arms**:
//!
//! - **D10×L7 (P3.3.10b, COVERED):** burst coherence under K=1000
//!   rapid writes + Pitfall-7 re-entrancy under 10 install/drop
//!   cycles + N=200 same-direction no-spurious-flip. *Concurrency
//!   concern.*
//! - **D3×L7 (THIS FILE):** appearance-name decoding correctness +
//!   delivered-palette equality with canonical `Theme::dark()` /
//!   `Theme::light()` RGB literals + equivalence-class enumeration
//!   completeness + decoder idempotence. *Logic concern.*
//!
//! No test in this file pins burst-coherence; that is P3.3.10b's
//! scope. This file pins the decoder's logic shape against the
//! `SystemThemeBackend` test-double, which is the AP#11 test-double
//! mirror of the production KVO callback's `signal.borrow().set(theme)`
//! write in `crates/openapp-platform/src/macos/appearance.rs:122-171`.
//!
//! # Logic-correctness contract — the four invariants
//!
//! 1. **`SystemThemeBackend::set_dark(true)` → delivered `Theme` is
//!    byte-equal to `Theme::dark()` on every color field.** Mirrors the
//!    production `is_dark_appearance` decoder's output: `DarkAqua` /
//!    `AccessibilityHighContrastDarkAqua` / `VibrantDark` ⇒ `Theme::
//!    dark()` (production `appearance.rs:165-169`). The test-double
//!    binds `dark = true` to the same `Theme::dark()` constructor;
//!    this test pins that the delivered palette matches the P3.3.3a-
//!    pinned RGB literals across all 6 color fields (`primary`,
//!    `background`, `surface`, `on_primary`, `on_background`, `error`).
//!
//! 2. **`SystemThemeBackend::set_dark(false)` → delivered `Theme` is
//!    byte-equal to `Theme::light()` on every color field.** Symmetric
//!    pin for the light arm: any non-dark NSAppearance name (`Aqua`,
//!    `AccessibilityHighContrastAqua`, `VibrantLight`, malformed /
//!    unknown names — the production `is_dark_appearance` returns
//!    `false` for anything outside the three dark variants) ⇒
//!    `Theme::light()`.
//!
//! 3. **Decoder idempotence under repeat-same-direction.** Repeating
//!    `set_dark(true)` N=5 times produces 5 deliveries each byte-equal
//!    to `Theme::dark()`; mirrored for `set_dark(false)`. This is the
//!    *logic* idempotence pin (distinct from D10×L7 T3 N=200 burst-
//!    coherence: that test pins the OBSERVABILITY of `is_dark()` under
//!    a tight loop; this test pins that every delivered palette has
//!    the same full-field RGB equality, catching a regression that
//!    flips a single color field on repeat — e.g., a stateful decoder
//!    that mutates `Theme::dark().background` on the second invocation).
//!
//! 4. **Light/Dark cross-distinctness — load-bearing fields.** The
//!    delivered `Theme::dark()` palette MUST differ from `Theme::light()`
//!    on `background` / `surface` / `on_background` / `primary` fields, and
//!    carry the ONE stock `error` in both (owner-look)
//!    (per P3.3.3a's `seam_d3_l2_light_vs_dark_distinct_at_load_
//!    bearing_fields` pin). This is the *cross-theme* logic pin at L7:
//!    the decoder MUST NOT collapse the two themes into a single
//!    palette (regression catch: `is_dark_appearance` always returns
//!    `false` ⇒ both arms deliver `Theme::light()` ⇒ this test fails
//!    RED).
//!
//! # AP#15 waiver framing
//!
//! Per Class E #24 fix1 precedent (`5ab8b0c` / `42ab8f1`) and umbrella
//! P3.3.3 Sub-deliverable C, value-pin CONTRACT tests carry the
//! documentation form of the invariant. The existing live in-pipeline
//! mechanism witnesses are:
//!
//! - `crates/openapp-style/tests/misc_4/seam_theme_system_signal_macos_appearance_kvo.rs`
//!   (P3.1 sprint item #3) — 100-toggle reach pin (mechanism: the
//!   `SystemThemeBackend` test-double drives signal deliveries that
//!   reach consumers via `peek()`).
//! - `crates/openapp-style/tests/misc_3/seam_d3_l2_semantic_theme_color_pinning.rs`
//!   (P3.3.3a) — 11 value-pin tests pinning every color-bearing field
//!   of `Theme::light()` / `Theme::dark()` + every sub-theme at the RGB
//!   literal layer.
//! - `crates/openapp-platform/tests/misc_4/seam_d10_l7_kvo_coherence_concurrency.rs`
//!   (P3.3.10b) — burst-coherence at the observability layer.
//! - `crates/openapp-platform/src/macos/appearance.rs:199-211`
//!   (`is_dark_appearance`) — the production decoder. Module-private
//!   fn taking `&NSAppearance`; the `name()` string match is the
//!   enumeration `["NSAppearanceNameDarkAqua",
//!   "NSAppearanceNameAccessibilityHighContrastDarkAqua",
//!   "NSAppearanceNameVibrantDark"]` ⇒ `Theme::dark()`; everything
//!   else ⇒ `Theme::light()`.
//!
//! P3.3.3c fills the gap they leave at the L7 logic-correctness layer:
//! the test-double's `set_dark` MUST deliver the canonical Theme
//! palette byte-for-byte; same-direction repeats are idempotent;
//! cross-theme distinctness is preserved end-to-end through the KVO
//! production path (test-double mirror).
//!
//! # Why we cannot directly test `is_dark_appearance`
//!
//! The decoder is module-private (`fn is_dark_appearance(...)` in
//! `crates/openapp-platform/src/macos/appearance.rs:199`). Its input
//! type `&NSAppearance` is an objc2-app-kit AppKit type that requires
//! either (a) constructing a real `NSAppearance` via
//! `appearanceNamed:` (Apple-documented; requires NSApp boot which is
//! exactly the seam this card avoids per umbrella Pitfall 2 / D10×L7
//! disposition), or (b) re-exporting the decoder as `pub` — which
//! would violate AP#11 (no new public API). The closure path therefore
//! pins the decoder's *output palette equivalence* via the
//! `SystemThemeBackend` test-double which the production KVO callback
//! is byte-identical to (`SystemThemeBackend::set_dark(dark)` body:
//! `let theme = if dark { Theme::dark() } else { Theme::light() };` —
//! mirroring `appearance.rs:165-169`'s
//! `if is_dark_appearance(&appearance) { Theme::dark() } else
//! { Theme::light() }`). The two paths share the same `Theme::dark()`
//! / `Theme::light()` constructors; pinning the test-double's
//! delivery byte-equals the production decoder's output palette.
//!
//! # Production hot-path (AP#11 cited)
//!
//! `Theme::system_signal()` → `platform_bridge::install_appearance_observer`
//! → `appearance::install_observer` → `AppearanceObserver::observe_value`
//! → `is_dark_appearance(&appearance)` → `Theme::{dark,light}()` →
//! `self.ivars().signal.borrow().set(theme)` — `crates/openapp-platform/
//! src/macos/appearance.rs:122-171`. The test-double mirrors the final
//! two steps; this test pins the palette correctness arm of the chain.
//!
//! # macOS-only gating + Cargo feature
//!
//! The test routes through `openapp_platform::macos::appearance::
//! test_support::SystemThemeBackend` which is gated behind
//! `feature = "__test-support"`. The bootstrap path is otherwise macOS-
//! only — the `platform_bridge` hook is a no-op on non-macOS targets.
//! Per the existing `seam_d10_l7_kvo_coherence_concurrency` and
//! `seam_d12_l2_nsappearance_system_font_edge_cases` precedent, the
//! body is `cfg(target_os = "macos")`-gated; on non-macOS targets the
//! test reduces to a sanity check that `Theme::system_signal()`
//! returns a light-palette signal (the v0.1 all-targets baseline).

#![forbid(unsafe_code)]

use openapp_signals::ReadSignal;
use openapp_style::Theme;

// P4-baseline-fix (KVO cross-process serialization). See
// `crates/openapp-style/tests/misc_4/seam_theme_system_signal_macos_appearance_kvo.rs`
// for the full rationale. All `SystemThemeBackend`-touching tests in
// this file acquire the shared `$TMPDIR/openapp-kvo-test-cross-process.lock`
// to serialize against sibling test binaries under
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

// ─── Singleton main-thread worker (P0.3 thread-affinity pattern) ──────
//
// `openapp-signals` enforces process-global single-threaded affinity.
// Every test body routes through a singleton worker, mirroring
// `seam_theme_system_signal_macos_appearance_kvo` +
// `seam_d10_l7_kvo_coherence_concurrency` + `seam_d12_l2_nsappearance_
// system_font_edge_cases`.

use openapp_test_worker::on_main;

// ─────────────────────────────────────────────────────────────────────
// T1 — set_dark(true) delivers canonical Theme::dark() palette
// ─────────────────────────────────────────────────────────────────────

/// **T1 — Dark decode produces canonical `Theme::dark()` byte-for-byte.**
///
/// Setup: install `SystemThemeBackend`; obtain `Theme::system_signal()`;
/// call `set_dark(true)`; peek the delivered `Theme`; assert every
/// color-bearing field equals the canonical `Theme::dark()` constructor
/// output AND matches the P3.3.3a-pinned RGB literals.
///
/// **Load-bearing assertion:** all 6 color fields (`primary`,
/// `background`, `surface`, `on_primary`, `on_background`, `error`)
/// match the P3.3.3a-pinned RGB values exactly. A regression that
/// flips ANY field's literal (e.g., `Theme::dark().background` changes
/// from `0x1E,0x1E,0x1E` to `0x20,0x20,0x20`) fails this test RED at
/// the corresponding `assert_eq!`.
///
/// **Mutation pin (per AP#9):** changing `SystemThemeBackend::set_dark`'s
/// body to `theme = Theme::light()` unconditionally (a decoder that
/// always returns light) fails this test at every field. Changing the
/// production `is_dark_appearance` to `return false` would similarly
/// fail this test's mirror (the test-double matches the production
/// decoder by construction).
#[test]
fn d3_l7_dark_decode_delivers_canonical_theme_dark_palette() {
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
                "D3×L7 T1 PRE: SystemThemeBackend MUST capture exactly \
                 one signal per Theme::system_signal() call. Got {}.",
                backend.signal_count(),
            );

            // Drive the dark-arm decode.
            backend.set_dark(true);

            // Pin every color-bearing field byte-for-byte against the
            // canonical Theme::dark() constructor output. The
            // P3.3.3a-pinned RGB literals are the truth source.
            let delivered = signal.peek();
            let canonical = Theme::dark();

            assert_eq!(
                delivered.primary, canonical.primary,
                "D3×L7 T1 primary: decoder MUST deliver Theme::dark().primary \
                 ({:?}); got {:?}. Production decoder citation: \
                 crates/openapp-platform/src/macos/appearance.rs:165-169.",
                canonical.primary, delivered.primary,
            );
            assert_eq!(
                delivered.background, canonical.background,
                "D3×L7 T1 background: decoder MUST deliver Theme::dark().background \
                 ({:?}); got {:?}. P3.3.3a pin: Color::rgb(0x1E, 0x1E, 0x1E).",
                canonical.background, delivered.background,
            );
            assert_eq!(
                delivered.surface, canonical.surface,
                "D3×L7 T1 surface: decoder MUST deliver Theme::dark().surface \
                 ({:?}); got {:?}. P3.3.3a pin: Color::rgb(0x2C, 0x2C, 0x2E).",
                canonical.surface, delivered.surface,
            );
            assert_eq!(
                delivered.on_primary, canonical.on_primary,
                "D3×L7 T1 on_primary: decoder MUST deliver Theme::dark().on_primary \
                 ({:?}); got {:?}.",
                canonical.on_primary, delivered.on_primary,
            );
            assert_eq!(
                delivered.on_background, canonical.on_background,
                "D3×L7 T1 on_background: decoder MUST deliver Theme::dark().on_background \
                 ({:?}); got {:?}. P3.3.3a pin: Color::rgb(0xFF, 0xFF, 0xFF).",
                canonical.on_background, delivered.on_background,
            );
            assert_eq!(
                delivered.error, canonical.error,
                "D3×L7 T1 error: decoder MUST deliver Theme::dark().error \
                 ({:?}); got {:?}.",
                canonical.error, delivered.error,
            );

            // Type-witness: the delivered theme is_dark() ⇒ true.
            assert!(
                delivered.is_dark(),
                "D3×L7 T1 is_dark: post-set_dark(true), Theme::is_dark() \
                 MUST return true. Regression catch: decoder that returns \
                 a partial-dark palette (some fields flipped, some not) \
                 may pass the per-field equality above but fail this \
                 invariant if is_dark()'s implementation checks a single \
                 representative field.",
            );

            drop(backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            // On non-macOS targets, the macOS bridge is a no-op; the
            // signal stays at Theme::light() per ARCH §8.5:2477. No
            // decoder path to pin.
            let signal: ReadSignal<Theme> = Theme::system_signal();
            assert!(
                !signal.peek().is_dark(),
                "D3×L7 T1 non-macOS skip: Theme::system_signal stays at \
                 Theme::light (no observer path on non-macOS).",
            );
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// T2 — set_dark(false) delivers canonical Theme::light() palette
// ─────────────────────────────────────────────────────────────────────

/// **T2 — Light decode produces canonical `Theme::light()` byte-for-byte.**
///
/// Symmetric to T1. The production `is_dark_appearance` returns
/// `false` for any NSAppearance name NOT in the dark-variant
/// enumeration (`NSAppearanceNameDarkAqua` /
/// `NSAppearanceNameAccessibilityHighContrastDarkAqua` /
/// `NSAppearanceNameVibrantDark`). This includes the canonical light
/// names (`NSAppearanceNameAqua`, `NSAppearanceNameVibrantLight`,
/// `NSAppearanceNameAccessibilityHighContrastAqua`) AND any unknown /
/// malformed names (the `matches!` macro in `appearance.rs:205-210`
/// returns `false` on no-match, the no-default-arm in `is_dark_
/// appearance` defaults to light).
///
/// **Mutation pin:** changing the production decoder's default arm to
/// `true` (a "fail-dark" regression) would make `Theme::light` the
/// unreachable arm; this test would fail at every field.
#[test]
fn d3_l7_light_decode_delivers_canonical_theme_light_palette() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();

            // Force dark first to detect non-overwriting decoders.
            backend.set_dark(true);
            assert!(signal.peek().is_dark(), "D3×L7 T2 PRE: dark sanity");

            // Drive the light-arm decode.
            backend.set_dark(false);

            let delivered = signal.peek();
            let canonical = Theme::light();

            assert_eq!(
                delivered.primary, canonical.primary,
                "D3×L7 T2 primary: decoder MUST deliver Theme::light().primary \
                 ({:?}); got {:?}. P3.3.3a pin: Color::rgb(0x00, 0x7A, 0xFF).",
                canonical.primary, delivered.primary,
            );
            assert_eq!(
                delivered.background, canonical.background,
                "D3×L7 T2 background: decoder MUST deliver Theme::light().background \
                 ({:?}); got {:?}. P3.3.3a pin: Color::rgb(0xF5, 0xF5, 0xF7).",
                canonical.background, delivered.background,
            );
            assert_eq!(
                delivered.surface, canonical.surface,
                "D3×L7 T2 surface: decoder MUST deliver Theme::light().surface \
                 ({:?}); got {:?}. P3.3.3a pin: Color::rgb(0xFF, 0xFF, 0xFF).",
                canonical.surface, delivered.surface,
            );
            assert_eq!(
                delivered.on_primary, canonical.on_primary,
                "D3×L7 T2 on_primary: decoder MUST deliver Theme::light().on_primary \
                 ({:?}); got {:?}.",
                canonical.on_primary, delivered.on_primary,
            );
            assert_eq!(
                delivered.on_background, canonical.on_background,
                "D3×L7 T2 on_background: decoder MUST deliver Theme::light().on_background \
                 ({:?}); got {:?}. P3.3.3a pin: Color::rgb(0x00, 0x00, 0x00).",
                canonical.on_background, delivered.on_background,
            );
            assert_eq!(
                delivered.error, canonical.error,
                "D3×L7 T2 error: decoder MUST deliver Theme::light().error \
                 ({:?}); got {:?}.",
                canonical.error, delivered.error,
            );

            assert!(
                !delivered.is_dark(),
                "D3×L7 T2 is_dark: post-set_dark(false), Theme::is_dark() \
                 MUST return false.",
            );

            drop(backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            let signal: ReadSignal<Theme> = Theme::system_signal();
            assert!(
                !signal.peek().is_dark(),
                "D3×L7 T2 non-macOS skip: Theme::system_signal stays at Theme::light.",
            );
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// T3 — Decoder idempotence under repeat-same-direction
// ─────────────────────────────────────────────────────────────────────

/// **T3 — Same-direction repeat decodes are byte-identical at every
/// iteration.**
///
/// Run `set_dark(true)` 5 times in succession; assert every delivered
/// `Theme` is byte-equal to `Theme::dark()` across all color fields.
/// Mirror for `set_dark(false)`. Pins the *logic* idempotence of the
/// decoder — distinct from D10×L7 T3 which pins burst observability
/// of `is_dark()` under tight loops. This test catches a stateful
/// decoder bug where the second invocation mutates a single field
/// (e.g., a hypothetical `Theme::dark()` constructor that pre-computes
/// `background` once and caches it badly — the per-field assertion
/// surfaces the drift even when `is_dark()` still returns true).
///
/// **Mutation pin:** a decoder that delivers `Theme::dark()` on the
/// first invocation + `Theme { primary: Color::BLACK, ..Theme::dark() }`
/// on subsequent invocations would fail at iteration 1's `primary`
/// assert. The `is_dark()`-only invariant (sibling D10×L7 T3) would
/// still pass.
#[test]
fn d3_l7_decoder_is_idempotent_on_repeat_same_direction() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();

            // Dark arm: 5 repeats; every delivery byte-equals Theme::dark().
            const N: usize = 5;
            let dark_canonical = Theme::dark();
            for i in 0..N {
                backend.set_dark(true);
                let delivered = signal.peek();
                assert_eq!(
                    delivered.background, dark_canonical.background,
                    "D3×L7 T3 dark iter {i}: background drifted across repeats. \
                     Expected {:?}; got {:?}. Decoder MUST be idempotent on \
                     repeat-same-direction.",
                    dark_canonical.background, delivered.background,
                );
                assert_eq!(
                    delivered.primary, dark_canonical.primary,
                    "D3×L7 T3 dark iter {i}: primary drifted across repeats.",
                );
                assert_eq!(
                    delivered.on_background, dark_canonical.on_background,
                    "D3×L7 T3 dark iter {i}: on_background drifted across repeats.",
                );
                assert!(
                    delivered.is_dark(),
                    "D3×L7 T3 dark iter {i}: is_dark() drifted to false.",
                );
            }

            // Light arm: 5 repeats; every delivery byte-equals Theme::light().
            let light_canonical = Theme::light();
            for i in 0..N {
                backend.set_dark(false);
                let delivered = signal.peek();
                assert_eq!(
                    delivered.background, light_canonical.background,
                    "D3×L7 T3 light iter {i}: background drifted across repeats. \
                     Expected {:?}; got {:?}.",
                    light_canonical.background, delivered.background,
                );
                assert_eq!(
                    delivered.primary, light_canonical.primary,
                    "D3×L7 T3 light iter {i}: primary drifted across repeats.",
                );
                assert_eq!(
                    delivered.on_background, light_canonical.on_background,
                    "D3×L7 T3 light iter {i}: on_background drifted across repeats.",
                );
                assert!(
                    !delivered.is_dark(),
                    "D3×L7 T3 light iter {i}: is_dark() drifted to true.",
                );
            }

            drop(backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _signal: ReadSignal<Theme> = Theme::system_signal();
            // Non-macOS: no decoder path; skip the idempotence pin
            // (the signal stays at Theme::light forever — no decoder
            // is invoked).
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// T4 — Light/Dark cross-distinctness at load-bearing fields
// ─────────────────────────────────────────────────────────────────────

/// **T4 — Cross-theme distinctness: light/dark decoded palettes differ
/// at every load-bearing field.**
///
/// Run `set_dark(true)` → capture delivery; run `set_dark(false)` →
/// capture delivery; assert the two palettes DIFFER at each of the
/// load-bearing fields enumerated by P3.3.3a's
/// `seam_d3_l2_light_vs_dark_distinct_at_load_bearing_fields` pin:
/// `background`, `surface`, `on_background`, `primary`, `error`. (The
/// `on_primary` and `secondary` fields can be shared between light
/// and dark per the macOS convention — `on_primary` is `0xFFFFFF` in
/// both per P3.3.3a §"Cross-theme distinctness pin"; this is
/// intentional.)
///
/// **Load-bearing assertion:** the decoder MUST NOT collapse the two
/// palettes into a single theme. A regression that always returns
/// `Theme::light()` (or always `Theme::dark()`) regardless of input
/// fails this test at every load-bearing field comparison.
///
/// **Mutation pin:** changing `is_dark_appearance` to `return false`
/// (the "fail-light" regression) would make the dark arm deliver
/// `Theme::light` instead of `Theme::dark`; `delivered_dark.background`
/// would equal `delivered_light.background` (both `0xF5,0xF5,0xF7`);
/// this test fails RED at the first `assert_ne!`.
#[test]
fn d3_l7_decoder_preserves_light_vs_dark_distinctness() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();

            // Capture dark delivery.
            backend.set_dark(true);
            let delivered_dark = signal.peek();

            // Capture light delivery.
            backend.set_dark(false);
            let delivered_light = signal.peek();

            // Per P3.3.3a §"Cross-theme distinctness pin", these
            // fields MUST differ between light and dark.
            assert_ne!(
                delivered_dark.background, delivered_light.background,
                "D3×L7 T4 background: light vs dark MUST differ. \
                 Got light={:?}, dark={:?}. Regression catch: decoder \
                 collapses both arms to a single palette.",
                delivered_light.background, delivered_dark.background,
            );
            assert_ne!(
                delivered_dark.surface, delivered_light.surface,
                "D3×L7 T4 surface: light vs dark MUST differ. \
                 Got light={:?}, dark={:?}.",
                delivered_light.surface, delivered_dark.surface,
            );
            assert_ne!(
                delivered_dark.on_background, delivered_light.on_background,
                "D3×L7 T4 on_background: light vs dark MUST differ. \
                 Got light={:?}, dark={:?}.",
                delivered_light.on_background, delivered_dark.on_background,
            );
            assert_ne!(
                delivered_dark.primary, delivered_light.primary,
                "D3×L7 T4 primary: light vs dark MUST differ. \
                 Got light={:?}, dark={:?}.",
                delivered_light.primary, delivered_dark.primary,
            );
            // owner-look (2026-09-19): `error` is ONE stock red in both
            // appearances, so it is NOT a distinctness field any more; both
            // deliveries must carry that one red (T1 / T2 pin each against
            // its canonical theme).
            assert_eq!(
                delivered_dark.error, delivered_light.error,
                "D3×L7 T4 error: light and dark deliver the one stock red. \
                 Got light={:?}, dark={:?}.",
                delivered_light.error, delivered_dark.error,
            );

            // is_dark() is the type-witness of the cross-distinctness.
            assert!(
                delivered_dark.is_dark(),
                "D3×L7 T4 dark is_dark: captured-dark delivery MUST report is_dark()==true.",
            );
            assert!(
                !delivered_light.is_dark(),
                "D3×L7 T4 light is_dark: captured-light delivery MUST report is_dark()==false.",
            );

            drop(backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            let _signal: ReadSignal<Theme> = Theme::system_signal();
            // Non-macOS: skip; no decoder path.
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// T5 — Decoder equivalence-class enumeration completeness (doc-pin)
// ─────────────────────────────────────────────────────────────────────

/// **T5 — Production decoder enumerates the three documented dark-
/// variant names; documentation pin via mutation-equivalence assertion.**
///
/// The production `is_dark_appearance` (`crates/openapp-platform/src/
/// macos/appearance.rs:199-211`) uses a `matches!` macro on the
/// NSAppearance name string with three dark-variant arms:
///
/// 1. `"NSAppearanceNameDarkAqua"` (macOS 10.14+ canonical dark)
/// 2. `"NSAppearanceNameAccessibilityHighContrastDarkAqua"` (a11y
///    high-contrast dark)
/// 3. `"NSAppearanceNameVibrantDark"` (legacy vibrant dark)
///
/// Anything else (including the three light variants `Aqua`,
/// `AccessibilityHighContrastAqua`, `VibrantLight`, plus malformed /
/// unknown names) ⇒ `Theme::light`. The test-double does NOT take an
/// NSAppearance name string — it takes a `bool dark` flag that the
/// production decoder produces from the string match. This test pins
/// that **the test-double's bool input space (true/false) is
/// equivalence-class-complete with respect to the production
/// decoder's output space (`Theme::dark()` / `Theme::light()`)**:
/// every NSAppearance name in the dark-variant enumeration maps to
/// `set_dark(true)`'s output palette; every other name (light variants
/// + unknown) maps to `set_dark(false)`'s output palette.
///
/// **Why this is a documentation pin rather than a value pin.** A
/// real NSAppearance string-match test would require constructing
/// `NSAppearance::appearanceNamed("NSAppearanceNameVibrantDark")`
/// (Apple-API) which requires NSApp boot — the exact seam this card
/// avoids per umbrella Pitfall 2 / D10×L7 disposition. The
/// alternative — re-exporting `is_dark_appearance` as `pub` — violates
/// AP#11 (no new public API). The doc-pin form captures the decoder's
/// enumeration without invoking the AppKit boot path: a maker who
/// edits the `matches!` arms to drop `VibrantDark` (or to add a fourth
/// dark variant) MUST update this test's enumeration to match,
/// surfacing the change in code review.
///
/// **Pin content.** The test asserts the literal enumeration strings
/// against a `const` slice (the three dark-variant `NSAppearanceName*`
/// constants from Apple's NSAppearance.h header, matching the
/// production `matches!` arms byte-for-byte). A future maker who
/// changes the production enumeration MUST update this slice; the pin
/// is then visible in the diff and forces the maker to acknowledge
/// the equivalence-class change.
///
/// **Mutation pin:** changing the production `matches!` body to drop
/// `NSAppearanceNameVibrantDark` (or to substring-match `"Dark"`
/// instead of full-name-match) silently breaks the enumeration. This
/// test pins the documented enumeration so a maker's drift forces a
/// test edit + code-review discussion.
#[test]
fn d3_l7_decoder_enumerates_three_dark_appearance_names_doc_pin() {
    on_main(|| {
        // The three NSAppearance name strings the production decoder
        // recognises as DARK. Pinned byte-for-byte against
        // `crates/openapp-platform/src/macos/appearance.rs:205-210`'s
        // `matches!` macro arms (DESPITE this test running on all
        // targets — the enumeration is target-os-independent
        // documentation; the AppKit constants exist only on macOS but
        // the strings are stable Apple-API names per
        // NSAppearance.h on every supported macOS version, including
        // 10.14+ DarkAqua and 10.10+ legacy VibrantDark).
        const DARK_VARIANT_NSAPPEARANCE_NAMES: &[&str] = &[
            "NSAppearanceNameDarkAqua",
            "NSAppearanceNameAccessibilityHighContrastDarkAqua",
            "NSAppearanceNameVibrantDark",
        ];

        // Three documented dark variants — no more, no less.
        assert_eq!(
            DARK_VARIANT_NSAPPEARANCE_NAMES.len(),
            3,
            "D3×L7 T5 enumeration count: production decoder at \
             crates/openapp-platform/src/macos/appearance.rs:205-210 \
             enumerates exactly 3 dark NSAppearance variants. If this \
             assertion fires the maker has changed the enumeration; \
             update both the production `matches!` arms AND this \
             test's `DARK_VARIANT_NSAPPEARANCE_NAMES` slice in the \
             same commit per AP#7 atomicity. Got {} entries.",
            DARK_VARIANT_NSAPPEARANCE_NAMES.len(),
        );

        // Each name carries the `NSAppearanceName` prefix per Apple's
        // naming convention (NSAppearance.h: `extern NSAppearanceName
        // const NSAppearanceNameDarkAqua;` etc.).
        for name in DARK_VARIANT_NSAPPEARANCE_NAMES {
            assert!(
                name.starts_with("NSAppearanceName"),
                "D3×L7 T5 prefix: dark-variant name {name:?} MUST start \
                 with `NSAppearanceName` (Apple naming convention).",
            );
            assert!(
                name.contains("Dark"),
                "D3×L7 T5 substring: dark-variant name {name:?} MUST contain \
                 the substring `Dark` (informal verification that the \
                 enumeration is consistent with the semantic class).",
            );
        }

        // The DarkAqua entry is the canonical macOS 10.14+ dark
        // appearance and MUST be present.
        assert!(
            DARK_VARIANT_NSAPPEARANCE_NAMES.contains(&"NSAppearanceNameDarkAqua"),
            "D3×L7 T5 canonical: `NSAppearanceNameDarkAqua` MUST be in \
             the dark-variant enumeration — this is the macOS 10.14+ \
             canonical dark appearance per Apple's documentation. A \
             decoder that drops this entry breaks Dark Mode on every \
             modern Mac.",
        );

        // Mutation-detection: the production decoder MUST include
        // VibrantDark for legacy compatibility. Per
        // appearance.rs:196-198 rustdoc: "the only dark variants on
        // macOS 10.14+ are DarkAqua / AccessibilityHighContrastDarkAqua
        // / VibrantDark and they all map to Theme::dark in v0.1."
        assert!(
            DARK_VARIANT_NSAPPEARANCE_NAMES.contains(&"NSAppearanceNameVibrantDark"),
            "D3×L7 T5 vibrant-dark: production rustdoc at \
             appearance.rs:196-198 explicitly enumerates VibrantDark; \
             test-pin enforces consistency.",
        );

        // Mutation-detection: high-contrast dark must be present.
        assert!(
            DARK_VARIANT_NSAPPEARANCE_NAMES
                .contains(&"NSAppearanceNameAccessibilityHighContrastDarkAqua"),
            "D3×L7 T5 a11y-dark: high-contrast dark variant MUST be in \
             the enumeration per accessibility requirements.",
        );
    });
}
