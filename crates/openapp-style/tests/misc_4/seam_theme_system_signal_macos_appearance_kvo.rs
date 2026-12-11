//! **P3.1 sprint item #2 + #3 — Theme::system_signal() honors macOS
//! NSAppearance KVO (synthesised via SystemThemeBackend).**
//!
//! This is the load-bearing seam test for `Theme::system_signal()`'s
//! Phase-3 body. It exercises the full cross-crate path through
//! `openapp-style::platform_bridge` → `openapp-platform::macos::appearance`
//! WITHOUT booting a real NSApp runloop, by installing a
//! `SystemThemeBackend` test-double that captures the signal and
//! drives synthetic Light/Dark toggles.
//!
//! **Producer:** the synthetic
//! [`openapp_platform::macos::appearance::test_support::SystemThemeBackend`]
//! — its `set_dark(true)` writes `Theme::dark()` into every captured
//! signal; `set_dark(false)` writes `Theme::light()`.
//!
//! **Consumer:** the [`openapp_signals::Signal<Theme>`] returned by
//! [`openapp_style::Theme::system_signal`]. The test reads the signal
//! via `.peek()` after each toggle + flush and asserts the new
//! palette reached the consumer.
//!
//! **PLAN §8.4 #8 (line 1173):** *"Stub the NSAppearance change
//! source via a `SystemThemeBackend` test double; trigger 100
//! toggles in random order; every toggle reaches subscribers within
//! one frame; no spurious notifications when Appearance hasn't
//! changed."*
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-style/src/theme.rs` (`Theme::system_signal`) —
//!   constructs the signal + calls `crate::platform_bridge::install_appearance_observer`.
//! - `crates/openapp-style/src/platform_bridge.rs` (hook registry +
//!   pending-queue drain) — the cross-crate injection point.
//! - `crates/openapp-platform/src/macos/appearance.rs`
//!   (`SystemThemeBackend::install_for_test`) — registers the
//!   test-double hook + captures the signal on every
//!   `Theme::system_signal()` call.
//!
//! **Mutation-resistance witness (AP#9 BINDING).** Reverting
//! `Theme::system_signal`'s body to `Signal::new(Theme::light())`
//! (no observer install / no hook trampoline) makes the test FAIL
//! RED because the signal never reaches the test-double hook, so
//! `SystemThemeBackend::set_dark(true)` writes to zero captured
//! signals and the consumer's `peek()` still returns `Theme::light`
//! post-toggle. Reverting `Runtime::subscribe_theme` to a no-op body
//! does NOT regress this particular test (that mutation is the
//! per-window-subscription seam test's responsibility); the present
//! test pins the Theme::system_signal → SystemThemeBackend reach
//! specifically.

#![forbid(unsafe_code)]

use openapp_signals::ReadSignal;
use openapp_style::Theme;
// P4-theme-fix5: `#[serial(theme_system_signal)]` funnels every
// `#[test]` in this file through a process-wide mutex shared with the
// AP#15 diagnostic tests + sibling `on_main`-shim tests. Closes the
// in-binary deadlock between sibling test functions that share an
// `on_main` singleton-worker pattern (the worker's mpsc channel
// becomes a single-resource bottleneck when multiple cargo-test
// threads enter `on_main` concurrently). The annotation is invisible
// at single-test invocation
// (`cargo test --test seam_theme_system_signal_macos_appearance_kvo`)
// — it only matters under workspace-wide parallel execution.
// See `docs/build/phase4/p4-theme-fix5-test-harness-flake-closure.md`.
use serial_test::serial;

// P4-baseline-fix (KVO cross-process serialization). `serial_test`
// only serializes within ONE `cargo test` binary process. Under
// `cargo test --workspace --release --no-fail-fast`, cargo runs many
// test binaries IN PARALLEL across processes; each one that touches
// the macOS-process-global `SystemThemeBackend` hook + NSAppearance
// state contends with the others. The cross-process layer is a
// `fs2::FileExt::lock_exclusive` advisory file lock at
// `$TMPDIR/openapp-kvo-test-cross-process.lock`. The lock blocks
// until any sibling test binary running the same lock-acquire
// releases. The companion sibling tests using `SystemThemeBackend`
// (in openapp-platform + openapp-style + openapp-widget) all acquire
// the same lock path — see workspace `Cargo.toml`'s `fs2` block and
// each crate's `[dev-dependencies]` entry.
use fs2::FileExt;

/// Acquire a process-wide advisory file lock that blocks until ALL
/// other test binaries holding the same lock release. The returned
/// `File` MUST be bound to a `_lock` (underscore prefix) in the test
/// body — its Drop handler releases the lock on test completion or
/// panic.
fn cross_process_kvo_lock() -> std::fs::File {
    let path = std::env::temp_dir().join("openapp-kvo-test-cross-process.lock");
    let f = std::fs::File::create(&path).expect(
        "create cross-process kvo test lock file (sentinel; content irrelevant; \
         lifecycle is OS-bound to the file descriptor)",
    );
    FileExt::lock_exclusive(&f).expect(
        "acquire cross-process kvo test lock (blocks until other test binary \
         running this lock-acquire releases) — closes the workspace-wide flake \
         documented in /tmp/phase4-test-failures-baseline.md test #1",
    );
    f
}

// ── Singleton worker thread routing (Q27 / Staff Adj 5). ────────────
//
// `openapp-signals` enforces process-global single-threaded affinity
// (the P0.3-pattern thread sentinel). `cargo test` spawns a fresh OS
// thread per `#[test]`, so without serialization the second test's
// thread would fail the debug-assert. This file routes every test
// body through a singleton worker thread, mirroring P1.1 / P1.12 /
// P1.6.

use openapp_test_worker::on_main;

/// **Sprint item #3 (PLAN §8.4 #8) — 100 synthetic toggles.**
///
/// Install a `SystemThemeBackend`; construct `Theme::system_signal()`;
/// trigger 100 toggles (alternating + random order); for each toggle
/// the consumer's `.peek()` returns the expected palette within the
/// same frame (no flush required — `Signal::set` writes the cell
/// synchronously per `openapp-signals`'s set contract).
///
/// **Test discipline.** The test uses a singleton main-thread guard
/// (`MainThreadMarker::new` returns `Some` because cargo-test on
/// macOS runs the main test thread as thread 0 = the OS-level main
/// thread). The seam therefore does NOT need the off-thread
/// `on_main` worker shape that the multi-window xwindow tests use —
/// `Theme::system_signal()` + `Signal::set` are main-thread by
/// `assert_main_thread()` discipline.
#[test]
#[serial(theme_system_signal)]
fn seam_theme_system_signal_macos_appearance_kvo() {
    // P4-baseline-fix: cross-process advisory lock — see file header
    // for mechanism. Held for the duration of the test body via Drop
    // (the OS releases on file-descriptor close even if the test
    // panics).
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        // Skip when not on macOS (the cross-crate hook is a no-op on
        // non-macOS; the SystemThemeBackend test-double's
        // `install_for_test` is also macOS-gated via the cfg in
        // `appearance.rs`).
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;
            use openapp_style::platform_bridge::{
                appearance_pending_queue_len, clear_appearance_observer_hook,
                register_system_appearance_reader_hook,
            };

            // ── DRAIN WITNESS (strengthen-oracle, R2 drain arm). ─────
            // The existing 100-toggle body installs the hook BEFORE
            // calling `Theme::system_signal()`, so the signal routes
            // straight to the hook and the PENDING_SIGNALS drain loop
            // (platform_bridge.rs:166-173) is NEVER exercised — dropping
            // the drain loop would leave that body GREEN. This arm
            // inverts the ordering: construct the signal with NO hook
            // installed so it enqueues into PENDING_SIGNALS, then
            // install the backend and assert the drain re-delivered the
            // pre-existing signal (ARCHITECTURE.md §8.5 L2774-2789 —
            // signals queued before the hook are drained + observer-
            // installed when register_appearance_observer_hook fires).
            //
            // Guarantee a clean slate first (no hook, empty queue, no
            // reader) so the count assertions are exact regardless of
            // libtest ordering.
            clear_appearance_observer_hook();
            let _pending_signal: ReadSignal<Theme> = Theme::system_signal();
            assert_eq!(
                appearance_pending_queue_len(),
                1,
                "Theme::system_signal() with NO hook installed MUST enqueue \
                 the signal into PENDING_SIGNALS (the queue-replay half of \
                 the bridge contract, ARCH §8.5)."
            );
            let drain_backend = SystemThemeBackend::install_for_test();
            assert_eq!(
                drain_backend.signal_count(),
                1,
                "install_for_test()/register_appearance_observer_hook MUST \
                 drain the pre-enqueued PENDING_SIGNALS into the freshly \
                 installed hook (platform_bridge.rs:166-173). Dropping the drain \
                 loop leaves signal_count() == 0 → FAILS RED. This closes the \
                 queue-drain half the install-first ordering of the 100-toggle \
                 body masks."
            );
            assert_eq!(
                appearance_pending_queue_len(),
                0,
                "the drain MUST empty PENDING_SIGNALS once re-delivered."
            );
            drop(drain_backend);

            // ── READER-CLEAR REVERT WITNESS (add-revert-witness, R1). ─
            // clear_appearance_observer_hook() clears the OBSERVER hook,
            // the PENDING_SIGNALS queue, AND the synchronous
            // SYSTEM_APPEARANCE_READER hook together (platform_bridge.rs:
            // 198-200) so a subsequent install re-installs cleanly with
            // no stale forced reader leaking through Theme::system().
            // The Pitfall-7 arm below (signal_count()==0) observes only
            // the OBSERVER-hook capture queue and never installs a
            // reader, so deleting the reader-clear block is invisible
            // to it. This arm makes the reader-clear load-bearing:
            // install a forced reader, witness Theme::system() goes
            // dark, clear, then witness it falls back to light.
            register_system_appearance_reader_hook(Box::new(|| true));
            assert!(
                Theme::system().is_dark(),
                "reader installed → Theme::system() must be dark \
                 (pre-clear witness; Theme::system consults \
                 system_appearance_is_dark per theme.rs:142-150)."
            );
            clear_appearance_observer_hook();
            assert!(
                !Theme::system().is_dark(),
                "clear_appearance_observer_hook MUST also clear \
                 SYSTEM_APPEARANCE_READER (platform_bridge.rs:198-200) — a stale \
                 forced reader leaking past clear is the Sub-A0 contract \
                 violation. Deleting the reader-clear block leaves the reader \
                 installed → Theme::system() stays dark → FAILS RED."
            );

            // Install the mock backend. Replaces the cross-crate
            // appearance hook with one that captures every signal that
            // passes through `Theme::system_signal()`'s install path.
            let backend = SystemThemeBackend::install_for_test();

            // Build the signal. The install path captures the signal
            // into the backend.
            let signal: ReadSignal<Theme> = Theme::system_signal();
            assert_eq!(
                backend.signal_count(),
                1,
                "SystemThemeBackend MUST capture exactly one signal per \
             Theme::system_signal() call — sprint-item-3 production-reach \
             through `Theme::system_signal -> platform_bridge -> hook` is \
             load-bearing. Mutation target: revert `Theme::system_signal`'s \
             body to `Signal::new(Theme::light())` (no hook trampoline) — \
             this assertion FAILS RED because `signal_count()` returns 0."
            );

            // Initial value: `Theme::system()` which returns
            // `Theme::light` in v0.1 on all targets.
            assert!(
                !signal.peek().is_dark(),
                "PRE: Theme::system_signal starts at light (Theme::system) — \
             the dark palette only arrives via the observer path"
            );

            // PLAN §8.4 #8 — 100 toggles in alternating + random order.
            // First 50 alternate Light/Dark; last 50 are a deterministic
            // pseudo-random sequence so the test catches "the backend
            // only honors monotonic-direction toggles" regressions.
            for i in 0..100usize {
                // First 50: strict alternation.
                // Last 50: deterministic pseudo-random via a simple LCG.
                let dark = if i < 50 {
                    i % 2 == 1
                } else {
                    // LCG seeded by i; produces a deterministic but
                    // non-trivial sequence.
                    let n = i.wrapping_mul(2654435761usize).wrapping_add(i);
                    (n >> 16) & 1 == 1
                };

                backend.set_dark(dark);

                // Within ONE frame (synchronous write): the consumer
                // sees the new palette. Signal::set writes the cell
                // value synchronously; subscribers are queued for the
                // next `SignalRuntime::flush()`, but `peek()` reads the
                // current cell directly.
                let received = signal.peek();
                assert_eq!(
                    received.is_dark(),
                    dark,
                    "iter {i}: SystemThemeBackend::set_dark({dark}) → signal \
                 should peek as {} but peeked as {}. This is the sprint-item-3 \
                 'every toggle reaches subscribers within one frame' contract \
                 (PLAN §8.4 #8 line 1173). Mutation target: stub \
                 Theme::system_signal's body / break the platform_bridge hook \
                 trampoline → this assertion FAILS RED.",
                    if dark { "DARK" } else { "LIGHT" },
                    if received.is_dark() { "DARK" } else { "LIGHT" }
                );
            }

            // Pitfall 7 (re-entrancy): drop + re-install yields a fresh
            // capture queue. Verify the Drop clears the hook so the
            // next `install_for_test` sees a clean slate.
            drop(backend);
            let backend2 = SystemThemeBackend::install_for_test();
            // The prior signal stays subscribed in the prior (dropped)
            // hook closure — once the closure drops, the only reference
            // to the captured signal is the prior backend's
            // `Rc<RefCell<Vec<...>>>` which also dropped. The new
            // backend sees an empty queue.
            assert_eq!(
                backend2.signal_count(),
                0,
                "Pitfall 7: SystemThemeBackend::Drop must clear the hook so \
             re-installation sees a fresh capture queue."
            );

            // A new `Theme::system_signal()` after re-install gets
            // captured by the NEW backend.
            let signal_b: ReadSignal<Theme> = Theme::system_signal();
            assert_eq!(backend2.signal_count(), 1);
            backend2.set_dark(true);
            assert!(signal_b.peek().is_dark());

            drop(backend2);
        }

        #[cfg(not(target_os = "macos"))]
        {
            // On non-macOS targets, the macOS bridge is a no-op (the
            // `cfg(target_os = "macos")` arm in `Theme::system_signal`
            // never fires). The signal stays at `Theme::system()` for
            // the process's lifetime per ARCH §8.5:2477 (Windows lands
            // in v0.2; Linux is beyond v0.2 scope).
            let signal: ReadSignal<Theme> = Theme::system_signal();
            assert!(
                !signal.peek().is_dark(),
                "non-macOS: Theme::system_signal stays at Theme::light \
             (no observer path)"
            );
        }
    });
}

/// **Sprint item #2 — dark-mode proof case alias.**
///
/// AC #3 in the P3.1 card: `cargo test --release -p openapp-style
/// theme_system_signal_honors_macos_appearance_kvo` returns `ok`.
/// Same shape as the test above — both pin the same contract.
#[test]
#[serial(theme_system_signal)]
fn theme_system_signal_honors_macos_appearance_kvo() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;

            let backend = SystemThemeBackend::install_for_test();
            let signal: ReadSignal<Theme> = Theme::system_signal();

            // Dark toggle.
            backend.set_dark(true);
            assert!(
                signal.peek().is_dark(),
                "Sprint item #2 — dark-mode proof case: after \
                 SystemThemeBackend::set_dark(true), the signal peeks dark."
            );

            // Light toggle.
            backend.set_dark(false);
            assert!(
                !signal.peek().is_dark(),
                "Sprint item #2 — light follows the same path."
            );

            drop(backend);
        }
    });
}

/// **AP#11 production-caller cite witness.**
///
/// `Theme::system_signal()` does NOT panic post-P3.1. The body
/// returns a real `Signal<Theme>` whose initial value is
/// `Theme::system()` (Light in v0.1). The
/// `Theme::system_signal_returns_a_signal` inline test in
/// `theme.rs::tests` is the unit-level pin; THIS test asserts the
/// cross-crate seam.
#[test]
#[serial(theme_system_signal)]
fn system_signal_no_longer_panics_post_phase3() {
    // P4-baseline-fix: cross-process advisory lock — see file header.
    let _kvo_cross_process_lock = cross_process_kvo_lock();
    on_main(|| {
        // P4-baseline-fix (PENDING_SIGNALS leak closure): without an
        // installed `AppearanceObserverHook`, `Theme::system_signal()`
        // enqueues the signal into `platform_bridge::PENDING_SIGNALS` (the
        // "queue replay on hook arrival" half of the bridge contract).
        // The singleton worker thread is reused across `#[test]` fns
        // in this binary, so a leaked queue entry persists across
        // tests. The load-bearing
        // `seam_theme_system_signal_macos_appearance_kvo` test asserts
        // `backend.signal_count() == 1` after `install_for_test() +
        // Theme::system_signal()`; if THIS test left a pending signal
        // behind, the install drains the leaked signal into the new
        // backend → signal_count becomes 2 → load-bearing test FAILS
        // RED. The non-deterministic libtest ordering is the source
        // of the documented workspace-wide flake. Closing: install a
        // SystemThemeBackend BEFORE constructing the signal so the
        // signal lands in the backend's `Rc<RefCell<Vec<Signal>>>`
        // (not PENDING_SIGNALS); backend's Drop at function-end clears
        // the hook + drops the captured signals.
        #[cfg(target_os = "macos")]
        {
            use openapp_platform::macos::appearance::test_support::SystemThemeBackend;
            let _backend = SystemThemeBackend::install_for_test();
            let _signal: ReadSignal<Theme> = Theme::system_signal();
            // If the body still panicked with `unimplemented!`, we'd
            // never reach this line. `_backend` drops at scope end →
            // hook cleared, captured signals dropped, PENDING_SIGNALS
            // already empty (drained-on-install was a no-op here since
            // this test does not pre-enqueue).
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _signal: ReadSignal<Theme> = Theme::system_signal();
        }
    });
}
