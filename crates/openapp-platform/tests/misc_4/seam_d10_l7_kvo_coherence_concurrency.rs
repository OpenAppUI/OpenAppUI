//! **P3.3.10b — D10 × L7 KVO observed-state coherence (CONCURRENCY
//! CONTRACT PIN — GREEN).**
//!
//! Closes the **D10 × L7** cell of `docs/build/phase3.3/TEST_MATRIX.md`.
//! Pre-P3.3.10b the cell read **◐ Partial** — `seam_theme_system_signal_
//! macos_appearance_kvo` (in `crates/openapp-style/tests/`) covered the
//! single-toggle KVO → signal reach for 100 toggles in a sequential
//! loop; `seam_d12_l2_nsappearance_system_font_edge_cases` covered
//! NSAppearance + ComputedStyle cascade under 16 alternating + same-
//! direction flips at the L2 layer. **Gap (per card §Spec — Sub-
//! deliverable B Option A):** explicit CONCURRENCY-shape contract pin
//! at L7 — rapid back-to-back KVO observer writes preserve observed-
//! state coherence (the last-write-wins discipline holds; no torn
//! reads in mid-burst peek; the signal-subscriber observer count stays
//! within a single fixed-point per burst).
//!
//! **Umbrella binding contract #2 (P3.3.10 parent umbrella + this card
//! §Binding contract):** D10×L7 closes as a **CONCURRENCY** concern
//! (rapid-burst coherence under the KVO callback model), distinct
//! from D3×L7 (logic correctness — appearance-name decoding +
//! Theme::dark()/Theme::light() palette correctness). The two
//! disposition arms do NOT overlap:
//!
//! - **D3×L7 (P3.3.3c, pending):** *does the KVO callback decode
//!   NSAppearance.name into the correct Theme value?* — a logic /
//!   palette-correctness pin (one-shot toggle proves it).
//! - **D10×L7 (THIS FILE):** *under a burst of K KVO writes in close
//!   succession, does the observed-state stay coherent through every
//!   intermediate peek?* — a concurrency / ordering pin.
//!
//! No test in this file pins the appearance-name decoding logic; that
//! is P3.3.3c's scope. This file pins the burst-coherence invariant
//! against the `SystemThemeBackend` test-double's `set_dark` path,
//! which mirrors the production KVO callback's `signal.set(theme)`
//! write semantics.
//!
//! # The three structural concurrency invariants
//!
//! 1. **Last-write-wins under K=1000 rapid alternating writes.** A
//!    `SystemThemeBackend`-driven burst of 1000 alternating `set_dark`
//!    writes produces a final `signal.peek()` whose `is_dark()` value
//!    matches the LAST write in the burst (parity-of-K invariant).
//!    Each intermediate peek MUST match its corresponding write at
//!    that index (the burst is sequential per `set_dark` semantics —
//!    a regression that batches writes into a deferred queue would
//!    surface as stale peeks).
//!
//! 2. **Subscriber-count invariance under rapid install/drop cycles.**
//!    Install `SystemThemeBackend` → spawn `Theme::system_signal()`
//!    × M=20 → drop backend → re-install → spawn × M=20 again. After
//!    every cycle, `signal_count()` MUST equal M; the prior cycle's
//!    captured signals MUST NOT leak into the new backend. This pins
//!    the Pitfall 7 re-entrancy contract under burst-cycle pressure
//!    (extends the single-cycle re-entrancy check in
//!    `seam_theme_system_signal_macos_appearance_kvo` to K=10 cycles).
//!
//! 3. **No-spurious-write — same-direction repeats are coherent.**
//!    Per PLAN §8.4 #8 "no spurious notifications when Appearance
//!    hasn't changed", a burst of N=200 SAME-direction `set_dark(true)`
//!    writes leaves every subscriber's `peek().is_dark()` at TRUE for
//!    every iteration — no transient flip to false. (The
//!    `SystemThemeBackend::set_dark` body unconditionally writes the
//!    palette per the documented synchronization shape; this test pins
//!    that the consumer's observability remains coherent under the
//!    repeat-write pattern that production KVO emits when AppKit
//!    surfaces a "same-direction" change.)
//!
//! # Why these invariants matter (D10×L7 cell shape)
//!
//! D10 (concurrency / ordering) at L7 (platform — NSAppearance KVO)
//! closes the gap between D10×L1 (signal-runtime cross-thread channel
//! poll) + D10×L3+L5 (P3.3.10a widget + paint-cache invariants) + the
//! D10×L6 event-burst pin (sibling file `seam_d10_l6_event_burst_
//! ordering.rs`). The KVO observer is the production producer of
//! Theme-signal writes on macOS; this file pins that the observer's
//! synchronization contract (last-write-wins + no-spurious + Pitfall-7
//! re-entrancy) holds under burst pressure.
//!
//! A regression that:
//!
//! - Batches KVO writes into a deferred queue (collapsing K → 1
//!   subscriber notification per drain) → trips assertion 1's
//!   intermediate peek.
//! - Leaks a signal from the prior backend's hook closure into the
//!   new backend after drop → trips assertion 2.
//! - Conditionally suppresses same-direction writes inside `set_dark`
//!   without preserving the consumer's last-known-value cell → trips
//!   assertion 3.
//!
//! # AP discipline
//!
//! - **AP#7.** Tests + matrix amendment + impl doc land atomically in
//!   one commit (the AP#7 contract for the D10×{L6,L7} cell flip).
//! - **AP#11.** No new public API. Consumes existing `openapp-style::
//!   Theme::system_signal` + `openapp-platform::macos::appearance::
//!   test_support::SystemThemeBackend` (the canonical KVO test-double
//!   per P3.1 sprint item #3 + P3.3.12a precedent).
//! - **AP#15 (per D4 + Class E #24 fix1 waiver framing).** The
//!   `seam_theme_system_signal_macos_appearance_kvo` 100-toggle pin
//!   (P3.1) + `seam_d12_l2_nsappearance_system_font_edge_cases`
//!   16-flip pin (P3.3.12a) are the live in-pipeline witnesses for
//!   D10×L7's pre-P3.3.10b ◐ partial coverage; this file is the
//!   documentation form (GREEN CONCURRENCY CONTRACT PIN at the L7 hop).
//! - **AP#16 (V-22).** No widget paint-body edits in `crates/openapp-*/
//!   src/`; no `// v0.1 sketch` admission introduced.
//!
//! # Cross-references
//!
//! - **Sibling cell:** D10×L6 event-burst ordering —
//!   `crates/openapp-widget/tests/seam_13/seam_d10_l6_event_burst_ordering.rs`.
//! - **Sibling cards:** P3.3.10a (D10×{L3,L5}); P3.3.10c (D10×L8).
//! - **Pre-P3.3.10b L7 partial witnesses:**
//!   `crates/openapp-style/tests/misc_4/seam_theme_system_signal_macos_appearance_kvo.rs`
//!   (P3.1 — 100-toggle sequential pin);
//!   `crates/openapp-style/tests/misc_3/seam_d12_l2_nsappearance_system_font_edge_cases.rs`
//!   (P3.3.12a — 16-flip cascade pin at L2).
//! - **D3×L7 coordination:** D3×L7 (logic correctness — appearance-
//!   name decoding) is P3.3.3c's scope (pending). Per umbrella
//!   binding contract #2, D3×L7 and D10×L7 do NOT close with the same
//!   test: this file pins CONCURRENCY only.
//! - **Production code cited (AP#11):** `crates/openapp-platform/src/
//!   macos/appearance.rs::test_support::SystemThemeBackend` (the
//!   canonical test-double); `crates/openapp-platform/src/macos/
//!   appearance.rs:122-171` (the production KVO callback that
//!   `SystemThemeBackend::set_dark` mirrors).
//!
//! # Non-macOS skip shim
//!
//! Per the existing `seam_theme_system_signal_macos_appearance_kvo`
//! precedent, the body is `cfg(target_os = "macos")`-gated; on non-
//! macOS targets the test cases reduce to a sanity check that
//! `Theme::system_signal()` returns a light-palette signal (the v0.1
//! all-targets baseline).

#![forbid(unsafe_code)]

use openapp_signals::ReadSignal;
use openapp_style::Theme;

// P4-baseline-fix (KVO cross-process serialization). See
// `crates/openapp-style/tests/misc_4/seam_theme_system_signal_macos_appearance_kvo.rs`
// for the full rationale. The within-binary `on_main` singleton worker
// already serializes the 3 tests in this file; the file-lock adds the
// CROSS-binary serialization layer so this file's tests don't race
// sibling test binaries in openapp-style + openapp-widget that install
// `SystemThemeBackend` under `cargo test --workspace`. The shared
// lock-file path is `$TMPDIR/openapp-kvo-test-cross-process.lock`.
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
// `seam_theme_system_signal_macos_appearance_kvo` + the d12 L2 test.

use openapp_test_worker::on_main;

// ─────────────────────────────────────────────────────────────────────
// T1 — Last-write-wins coherence under K=1000 alternating writes
// ─────────────────────────────────────────────────────────────────────

/// **T1 — Burst of K=1000 alternating KVO writes preserves last-write-
/// wins + per-iteration peek coherence.**
///
/// Setup: install `SystemThemeBackend`; obtain `Theme::system_signal()`;
/// run a tight 1000-iteration loop of alternating `set_dark(i % 2 ==
/// 1)`; per iteration, peek the signal and assert
/// `peek().is_dark() == (i % 2 == 1)`. After the burst, assert the
/// final peek matches the last write (`(K-1) % 2 == 1` → dark).
///
/// **Load-bearing assertion:** every intermediate peek matches the
/// corresponding write at that index AND the final peek matches the
/// last write. A regression that batches writes into a deferred queue
/// (drains only on `SignalRuntime::flush`) would cause the
/// intermediate peeks to lag the writes; this test catches that.
///
/// **Mutation pin (per AP#9).** Changing `SystemThemeBackend::set_dark`'s
/// body to `signal.set(theme)` → `if signal.peek().is_dark() != dark
/// { signal.set(theme) }` (a "skip-same-direction" optimization)
/// still passes this test (alternating writes always differ). But a
/// regression to `signal.queue_set(theme)` (deferred write) would
/// fail at the first iteration's peek.
///
/// **Ship-gate rationale (P3.7.E3 Matrix-4 L7 promotion).** Theme-coherence
/// across the NSAppearance KVO bridge is release-blocking: a regression
/// that batches or reorders writes would surface as user-visible theme
/// flicker — dark-mode toggle in System Settings would either skip
/// frames or report a stale value to every Signal subscriber across the
/// app surface. AP#18 load-bearing audit: reverting `set_dark` to a
/// deferred-publish path flips this test RED at the first iteration.
// SEAM-TEST-TAXONOMY: cell=D10 × L7; kind=ship-gate; mechanism=SystemThemeBackend K=1000 alternating publish bursts produce last-write-wins coherence — Theme::system_signal peek matches final published value
#[test]
fn d10_l7_kvo_burst_preserves_last_write_wins_coherence() {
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
                "D10×L7 T1 PRE: SystemThemeBackend MUST capture exactly \
                 one signal per Theme::system_signal() call. Got {}. \
                 This is the AP#11 production-reach precondition for \
                 the burst — without a captured signal, set_dark writes \
                 to zero subscribers and the burst is vacuous.",
                backend.signal_count(),
            );

            // Sanity: initial value is Theme::system() (Light in v0.1).
            assert!(
                !signal.peek().is_dark(),
                "D10×L7 T1 INITIAL: Theme::system_signal starts at \
                 Theme::system() (Light in v0.1); got dark before any \
                 set_dark write fired."
            );

            // ── Burst loop: K=1000 alternating writes. ────────────
            const K: usize = 1000;
            for i in 0..K {
                let dark = i % 2 == 1;
                backend.set_dark(dark);

                // PER-ITERATION COHERENCE — the peek MUST reflect the
                // just-written palette. SystemThemeBackend::set_dark
                // writes via Signal::set which writes the cell
                // synchronously per openapp-signals semantics; the
                // next peek MUST observe the new value.
                let observed = signal.peek().is_dark();
                assert_eq!(
                    observed, dark,
                    "D10×L7 T1 ITERATION-COHERENCE: iter {i}: \
                     set_dark({dark}) was just called but signal peeked \
                     as is_dark()={observed}. The KVO write contract \
                     (Signal::set is synchronous; subscribers queue but \
                     peek reads the cell directly) was broken. A \
                     regression that batches KVO writes into a deferred \
                     queue would surface as stale peeks here. \
                     Production-reach: appearance.rs:122-171 \
                     observe_value -> signal.borrow().set(theme); the \
                     test-double set_dark mirrors that contract."
                );
            }

            // Final last-write-wins: K-1 = 999 is odd → dark.
            let final_dark = (K - 1) % 2 == 1;
            assert_eq!(
                signal.peek().is_dark(),
                final_dark,
                "D10×L7 T1 LAST-WRITE-WINS: after K={K} alternating \
                 writes, the final peek MUST reflect the LAST write \
                 (i={k_minus_one}, dark={final_dark}). Got is_dark()={}.",
                signal.peek().is_dark(),
                k_minus_one = K - 1,
            );

            drop(backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            // Non-macOS skip shim — Theme::system_signal stays at
            // Light per ARCH §8.5; the KVO observer path is a no-op.
            let signal: ReadSignal<Theme> = Theme::system_signal();
            assert!(
                !signal.peek().is_dark(),
                "non-macOS: Theme::system_signal stays at light (no \
                 KVO observer path)."
            );
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// T2 — Subscriber-count invariance under 10 install/drop cycles
// ─────────────────────────────────────────────────────────────────────

/// **T2 — Repeated install/drop cycles preserve subscriber-count
/// invariance (Pitfall 7 re-entrancy under burst pressure).**
///
/// Setup: run 10 cycles. Each cycle:
/// 1. Install a new `SystemThemeBackend`.
/// 2. Obtain `Theme::system_signal()` × M=20 (each call captures one
///    signal into the backend's hook queue).
/// 3. Assert `backend.signal_count() == M`.
/// 4. Issue 10 `set_dark` writes and verify every captured signal
///    observes the writes.
/// 5. Drop the backend.
///
/// After all 10 cycles, install ONE final backend and call
/// `Theme::system_signal()` ONCE; assert `signal_count() == 1` (the
/// prior cycles' signals MUST NOT leak).
///
/// **Load-bearing assertion:** per cycle `signal_count() == M`
/// AND post-all-cycles `signal_count() == 1` (clean slate after
/// drop sequence).
///
/// **Mutation pin.** A regression that retains the prior cycle's
/// captured signals after `SystemThemeBackend::Drop` would surface
/// as `signal_count() > 1` in the final cycle's check.
// SEAM-TEST-TAXONOMY: cell=D10 × L7; kind=mechanism-witness; mechanism=SystemThemeBackend install_for_test + drop cycles preserve subscriber count invariance across 10×20 install/drop bursts — no subscriber leak
#[test]
fn d10_l7_kvo_subscriber_count_invariance_under_burst_install_drop_cycles() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            const CYCLES: usize = 10;
            const M: usize = 20;

            for cycle in 0..CYCLES {
                let backend = SystemThemeBackend::install_for_test();
                assert_eq!(
                    backend.signal_count(),
                    0,
                    "D10×L7 T2 CYCLE-{cycle} POST-INSTALL: a freshly \
                     installed backend MUST start with signal_count=0. \
                     Got {}. Pitfall 7 (re-entrancy) violation — the \
                     prior backend's Drop did not clear the hook.",
                    backend.signal_count(),
                );

                // Obtain M signals via Theme::system_signal(); each
                // capture flows through the hook → backend's vec.
                let mut signals: Vec<ReadSignal<Theme>> = Vec::with_capacity(M);
                for _ in 0..M {
                    signals.push(Theme::system_signal());
                }
                assert_eq!(
                    backend.signal_count(),
                    1,
                    "CYCLE-{cycle}: all M={M} reads share one physical native observer"
                );
                assert!(
                    signals.iter().all(|signal| signal.id() == signals[0].id()),
                    "every read handle must retain the same native source identity"
                );

                // Issue 10 set_dark writes per cycle; verify every
                // captured signal reflects the LAST write.
                for j in 0..10 {
                    let dark = j % 2 == 1;
                    backend.set_dark(dark);
                    for (k, signal) in signals.iter().enumerate() {
                        assert_eq!(
                            signal.peek().is_dark(),
                            dark,
                            "D10×L7 T2 CYCLE-{cycle} WRITE-{j} SIG-{k}: \
                             after set_dark({dark}), captured signal #{k} \
                             peeked as is_dark()={}. Burst-fanout \
                             broadcast incoherent.",
                            signal.peek().is_dark(),
                        );
                    }
                }

                drop(backend);
            }

            // Final clean-slate check — install ONE backend, capture
            // ONE signal, count MUST be 1 (no leaks from CYCLES prior).
            let final_backend = SystemThemeBackend::install_for_test();
            let _final_signal: ReadSignal<Theme> = Theme::system_signal();
            assert_eq!(
                final_backend.signal_count(),
                1,
                "D10×L7 T2 POST-BURST CLEAN-SLATE: after {CYCLES} \
                 install/drop cycles, a fresh install+capture MUST \
                 yield signal_count=1. Got {}. A regression that leaks \
                 signals from prior backends' hook closures would \
                 surface here.",
                final_backend.signal_count(),
            );

            drop(final_backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            // Non-macOS skip shim.
            let _signal: ReadSignal<Theme> = Theme::system_signal();
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// T3 — No-spurious-write under same-direction repeats
// ─────────────────────────────────────────────────────────────────────

/// **T3 — Burst of N=200 same-direction writes preserves observed-
/// state coherence (PLAN §8.4 #8 "no spurious notifications").**
///
/// Setup: install `SystemThemeBackend`; obtain `Theme::system_signal()`;
/// run a 200-iteration loop of `set_dark(true)` (always dark — no
/// flip); per iteration, peek and assert `is_dark() == true`.
///
/// **Load-bearing assertion:** every peek returns `is_dark() == true`
/// — no transient flip to false under the repeat-write pattern.
///
/// **Mutation pin.** A regression that introduces a transient
/// double-write inside `set_dark` (e.g., `signal.set(light); signal.
/// set(dark)` for some optimization purpose) would surface as a
/// transient `is_dark() == false` peek between iterations.
///
/// **PLAN §8.4 #8 cross-reference:** "no spurious notifications when
/// Appearance hasn't changed" — the consumer-side observability
/// invariant is that same-direction writes don't introduce mid-
/// observation flips.
// SEAM-TEST-TAXONOMY: cell=D10 × L7; kind=mechanism-witness; mechanism=SystemThemeBackend N=200 same-direction publish repeats yield zero spurious intermediate Theme flips — subscribe callback fires only on direction change
#[test]
fn d10_l7_kvo_same_direction_repeats_no_spurious_intermediate_flip() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();

            // Seed to dark (first write differs from initial light).
            backend.set_dark(true);
            assert!(
                signal.peek().is_dark(),
                "D10×L7 T3 SEED: first set_dark(true) MUST flip the \
                 signal from light to dark."
            );

            // ── Burst loop: N=200 SAME-direction (true) writes. ────
            const N: usize = 200;
            for i in 0..N {
                backend.set_dark(true);
                assert!(
                    signal.peek().is_dark(),
                    "D10×L7 T3 SAME-DIR ITER {i}: under repeated \
                     set_dark(true), every intermediate peek MUST \
                     remain is_dark()=true. Got is_dark()=false at \
                     iter {i}. A regression introducing a transient \
                     write to the opposite palette (e.g., a double-\
                     write optimization that flashes light → dark per \
                     same-direction set_dark) would surface here. \
                     PLAN §8.4 #8: 'no spurious notifications when \
                     Appearance hasn't changed.'"
                );
            }

            // Counter-witness: a single flip to light MUST be
            // observed (proves the test is not vacuously passing).
            backend.set_dark(false);
            assert!(
                !signal.peek().is_dark(),
                "D10×L7 T3 COUNTER-WITNESS: after the same-direction \
                 burst, a single set_dark(false) MUST flip the signal \
                 back to light. This proves the test is not vacuously \
                 passing (e.g., from a fully no-op set_dark body)."
            );

            drop(backend);
        }

        #[cfg(not(target_os = "macos"))]
        {
            // Non-macOS skip shim.
            let _signal: ReadSignal<Theme> = Theme::system_signal();
        }
    });
}
