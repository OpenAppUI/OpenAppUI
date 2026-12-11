//! **AP#15 BINDING audit artifact — Claim 2 diagnostic test
//! (Hypothesis A — KVO observer collision within a single
//! `cargo test` invocation).**
//!
//! This is a NON-PRODUCTION diagnostic test for the audit
//! `audit-ap15-theme-cascade-disputed-claims.md`. It exists to
//! discriminate between two competing explanations for the documented
//! `seam_theme_system_signal_macos_appearance_kvo` flake:
//!
//! - **Hypothesis A:** parallel `Theme::system_signal()` construction
//!   within ONE `cargo test` process collides at the NSAppearance KVO
//!   observer registration site (e.g., "observer already registered"
//!   panic or some similar runtime error).
//!
//! - **Hypothesis B:** parallel `cargo test` INVOCATIONS (multiple
//!   processes running `cargo test ...` against the same
//!   `target/.cargo-lock`) contend on the file-lock, producing
//!   intermittent failures — the test bodies themselves are correct.
//!   This is what `docs/build/STAFF_GUIDE.md` §947-960 +
//!   `docs/build/phase3.3/TEST_MATRIX.md` line 195 + line 60 D10
//!   entry explicitly claim.
//!
//! ## Why this test is appropriate even though the seam suite already
//! routes through a singleton worker
//!
//! The existing `seam_theme_system_signal_macos_appearance_kvo.rs`
//! suite uses an `on_main` singleton-worker pattern to serialize
//! its two `#[test]` bodies onto one worker thread. That worker
//! pattern PRE-EMPTS Hypothesis A by construction inside that file.
//!
//! But the broader "what would happen if N threads inside one cargo
//! test invocation all touched `Theme::system_signal()`?" question is
//! still open. This file answers it empirically:
//!
//! - **`Theme::system_signal()` is NOT called from production from
//!   multiple threads** — `Signal<T>` is `!Send` and `openapp-signals`
//!   enforces main-thread affinity (`assert_main_thread`).
//! - **But the test-double SystemThemeBackend bypasses real NSApp
//!   KVO**, so multiple in-process constructions only register hook
//!   trampolines, NOT real KVO observers.
//!
//! This test exercises N=8 parallel constructions inside ONE cargo
//! test process using the SystemThemeBackend test-double, asserting
//! they all succeed without panic. If they all succeed → Hypothesis A
//! is REFUTED for the test-double path (which is what the flake's
//! suite uses). The cross-process file-lock contention path
//! (Hypothesis B) is exercised by the companion shell script.

#![forbid(unsafe_code)]

use openapp_signals::ReadSignal;
use openapp_style::Theme;
// P4-theme-fix5: `#[serial(theme_system_signal)]` joins this file's
// two diagnostic `#[test]` functions to the same process-wide mutex
// as the load-bearing `seam_theme_system_signal_macos_appearance_kvo`
// suite. Without this, cargo-test's default 12-thread scheduler runs
// `n8_sequential` and `n8_parallel` simultaneously inside the same
// test binary; both contend for this file's singleton `on_main`
// worker (see `worker_sender()` below), and the
// `n8_parallel_threads_each_invoking_theme_system_signal_via_on_main`
// test compounds the contention by spawning 8 OS threads that each
// re-enter `on_main`. Empirical pre-fix observation: BOTH tests
// deadlock waiting on the worker's mpsc semaphore (sampled via
// `sample` on parent SHA 89d11ce). The serial group breaks this by
// ensuring only ONE test in the group runs at a time per binary.
use serial_test::serial;

// P4-baseline-fix (KVO cross-process serialization). See companion
// file `seam_theme_system_signal_macos_appearance_kvo.rs` for the full
// rationale: `serial_test` serializes within ONE test binary; under
// `cargo test --workspace --release --no-fail-fast` cargo runs many
// test binaries in PARALLEL processes that all contend on the macOS-
// process-global `SystemThemeBackend` + `AppearanceObserverHook`
// state. The shared `$TMPDIR/openapp-kvo-test-cross-process.lock`
// file-lock blocks until any sibling test-binary releases.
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

// ── Singleton main-thread worker (Q27 / Staff Adj 5). ────────────
//
// `openapp-signals` enforces process-global single-threaded affinity.
// Every `Theme::system_signal()` call + every `Signal::peek/set` must
// happen on the same thread. This worker hosts the construction loop.

use openapp_test_worker::on_main;

/// **Hypothesis A diagnostic — N=8 sequential constructions on the
/// main thread.**
///
/// Calls `Theme::system_signal()` 8 times in sequence on the main
/// worker thread, with a fresh `SystemThemeBackend` mock backend
/// installed. Asserts:
/// - every call returns a `Signal<Theme>` (no panic).
/// - the backend retains one OS source across repeated getter calls.
///
/// If Hypothesis A (KVO observer collision) were correct, the 2nd or
/// later call would panic or fail. This test PASSES → the
/// test-double install path is robust to N sequential constructions.
#[test]
#[serial(theme_system_signal)]
fn n8_sequential_theme_system_signal_construction_in_one_process() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let mut signals: Vec<ReadSignal<Theme>> = Vec::with_capacity(8);
            for i in 0..8 {
                let s = Theme::system_signal();
                signals.push(s);
                assert_eq!(
                    backend.signal_count(),
                    1,
                    "iter {i}: repeated getters must share one OS observation"
                );
            }
            // Drive a dark/light flip on all 8 — every captured signal
            // should reflect the new state.
            backend.set_dark(true);
            for (i, s) in signals.iter().enumerate() {
                assert!(
                    s.peek().is_dark(),
                    "iter {i}: signal #{i} did not receive set_dark(true). \
                     Either the install path failed silently or the fanout \
                     in SystemThemeBackend::set_dark is broken."
                );
            }
            drop(backend);
        }
        #[cfg(not(target_os = "macos"))]
        {
            // Non-macOS: there is no KVO observer at all; the test
            // body is vacuous but should still pass.
            for _ in 0..8 {
                let _s: ReadSignal<Theme> = Theme::system_signal();
            }
        }
    });
}
