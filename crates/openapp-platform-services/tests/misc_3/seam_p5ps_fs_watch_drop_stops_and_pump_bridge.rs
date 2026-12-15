//! GREEN acceptance witness (greenfield, compile-then-behave) —
//! Phase 5.0-platform-services card **p5ps-09** (FileSystem service, the
//! !Send notify→main cross-thread bridge + drop-stops-watching RAII).
//!
//! **Authored at execution** (the real `FsWatch` body — `pump_fs_watches`, the
//! owned-watcher field, the `Drop` deregistration, the __test-support injection
//! seam — did not exist before p5ps-09; before this card the pump-drain
//! assertions cannot even *reference* `pump_fs_watches`). It asserts the genuine
//! worker→channel→pump→`Signal` effect + the drop-stops RAII, and re-REDs if the
//! wiring is reverted (AP#18). Mirrors the P5.0.6 / locale-seam greenfield
//! template (`seam_p5i18n_locale_source_mock_to_signal.rs`) +
//! `seam_p5ps_fs_watch_signal_event_stream.rs`.
//!
//! # The genuine downstream observable (AP#15) — band-aid-immune.
//!
//! A spy `Rc<Cell<Option<FsEvent>>>` written **inside a production `effect()`
//! subscribed to `FsWatch::events_signal()`** — genuine downstream signal-graph state,
//! NOT a return value of `__watch_for_test` / `__inject_for_test` /
//! `pump_fs_watches`, NOT a `bool` the code flips, NOT a trace event. The
//! production path under test (every hop real p5ps-09 code):
//!
//!   `FsWatch::__watch_for_test(dir, recursive)`  → the PRODUCTION `watch_notify`:
//!       owns a `notify::RecommendedWatcher`, allocates the inner
//!       `Signal<Option<FsEvent>>`, registers a main-thread `PUMP_REGISTRY` entry.
//!   `watch.__inject_for_test(FsEvent::Modified(p))`  → sends through the SAME
//!       production `mpsc::Sender` the notify worker uses (the worker-thread
//!       *trigger* made deterministic; the OS round-trip is separately proven by
//!       `seam_p5ps_fs_watch_notify_roundtrip`). The event sits UNDRAINED in the
//!       channel — `events()` still reads `None`.
//!   `pump_fs_watches()`  → `PUMP_REGISTRY.with` → `entry.rx.try_recv()` loop →
//!       `entry.signal.set(Some(ev))` (queues).
//!   `SignalRuntime::flush()`  → the subscribed effect re-runs, reads
//!       `Some(FsEvent::Modified(p))`, stores it.
//!
//! # The two assertions + their AP#18 revert-replay falsifiers.
//!
//!   (1) worker→channel→pump→`Signal`: seed-read the cell is `None` (event in the
//!       channel, undrained) → `pump_fs_watches()` + `flush` → the cell holds
//!       `Some(FsEvent::Modified(p))`.
//!       *Falsifier:* reverting the pump's `entry.signal.set(...)` leaves the cell
//!       on the seeded `None` → FAILS. A maker who copied power.rs's direct
//!       worker-side `Signal::set` cannot green this — the `!Send` closure won't
//!       compile, or fires off-thread with no `flush` re-fire on the test thread →
//!       the cell stays `None`. (Reverting `register_pump` likewise → no entry →
//!       pump drains nothing → `None` → FAILS.)
//!   (2) drop-stops-watching: with an event queued in the channel, `drop(watch)`
//!       deregisters the `PUMP_REGISTRY` entry (dropping its receiver + the queued
//!       event) and drops the owned watcher; a subsequent `pump_fs_watches()` +
//!       `flush` leaves the cell `None`.
//!       *Falsifier (AP#18):* removing `FsWatch::Drop`'s `deregister_pump(self.id)`
//!       leaves the stale entry (with its receiver + the queued event) in the
//!       registry → the post-drop pump drains it → `Signal::set` fires → the cell
//!       is `Some` after drop → assertion (2) FAILS.
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken the assertions.
//!
//! Committed AP#15 acceptance witness on `main`. See
//! `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-09) +
//! `DECISIONS.md` §FileSystem (D1/D2). The production-path FIRST leg
//! (OS→worker buffer) is separately + non-deterministically proven by the
//! committed `tests/seam_p5ps_fs_watch_notify_roundtrip.rs` floor.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_platform_services::{pump_fs_watches, FsEvent, FsWatch};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

/// The full !Send bridge + drop-stops RAII through the PRODUCTION signal path.
///
/// Band-aid-immune: the asserted `Option<FsEvent>` is observed INSIDE a
/// production `effect()` on `FsWatch::events_signal()` after a real
/// worker→channel→`pump_fs_watches`→`Signal::set`→`flush` round-trip — never a
/// return value, getter, bool, or trace.
#[test]
fn fs_watch_bridge_pumps_to_signal_and_drop_stops_watching() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`. The
    // default-scope thread is the test thread here, so the scope binds correctly.
    let scope = SignalScope::new();
    scope.run(|| {
        // A real tempdir for the production `watcher.watch(path, ..)` registration
        // (the OS watch is armed but we drive delivery deterministically through
        // the production channel via `__inject_for_test` — no OS-latency flake).
        let dir = tempfile::tempdir().expect("create tempdir for fs-watch bridge witness");
        let target: PathBuf = dir.path().join("watched.txt");

        // === Build a REAL notify-backed FsWatch through the PRODUCTION body ===
        // `__watch_for_test` calls `watch_notify`: owns a RecommendedWatcher,
        // allocates the inner Signal, registers the main-thread pump entry.
        let watch: FsWatch = FsWatch::__watch_for_test(dir.path(), false)
            .expect("watch_notify builds a real notify-backed FsWatch over the tempdir");
        let events = watch.events_signal();

        // --- Spy effect: store each observed `Some(event)` INSIDE a production
        // effect into a genuine cell. Reading the signal subscribes the effect.
        let seen: Rc<Cell<Option<FsEvent>>> = Rc::new(Cell::new(None));
        let seen_eff = Rc::clone(&seen);
        let _eff = guarded_effect(move || {
            if let Some(event) = events.get() {
                seen_eff.set(Some(event));
            }
        });

        // The registration run fired once on the seeded `None` — assert the cell
        // is `None` so the post-pump store is real (not a pre-existing seed leak).
        SignalRuntime::flush();
        assert!(
            seen.take().is_none(),
            "before any pump, the subscribed effect must observe the seeded `None` \
             (watch_notify seeds the inner signal to None)"
        );
        seen.set(None);

        // === Assertion (1): worker→channel→pump→Signal ===
        let event = FsEvent::Modified(target.clone());
        // Inject through the SAME production mpsc::Sender the notify worker uses.
        let injected = watch.__inject_for_test(event.clone());
        assert!(
            injected,
            "__inject_for_test sends through the live production channel while the \
             FsWatch is alive"
        );

        // The event is UNDRAINED — it sits in the channel. `events()` must still
        // read `None` until the pump runs (this is the deferral that catches a
        // wrong direct-`Signal::set` mechanism: a worker-side set would already
        // have written the signal).
        SignalRuntime::flush();
        assert!(
            seen.take().is_none(),
            "an injected event sits in the worker→main channel UNDRAINED — \
             `events()` reads None until `pump_fs_watches()` runs (a worker-side \
             direct `Signal::set` would have written it already)"
        );
        seen.set(None);

        // Drain the channel on the main thread + flush. The production pump
        // `try_recv`s the event and `Signal::set(Some(ev))`s the inner signal.
        let drained = pump_fs_watches();
        assert_eq!(
            drained, 1,
            "pump_fs_watches drains exactly the one injected event from the live \
             registry entry"
        );
        SignalRuntime::flush();

        assert_eq!(
            seen.take(),
            Some(event),
            "after pump_fs_watches() + flush, the subscribed effect must observe \
             the EXACT FsEvent through the production signal path \
             (worker→channel→pump→Signal::set→flush). Reverting the pump's \
             `entry.signal.set(...)` (or `watch`'s `register_pump`) leaves the cell \
             on the seeded None — fails this assertion."
        );
        seen.set(None);

        // === Assertion (2): drop-stops-watching (the RAII contract) ===
        // Queue a SECOND event in the channel BEFORE the drop, so the post-drop
        // pump has something to drain IFF the entry was NOT deregistered.
        let post = FsEvent::Modified(dir.path().join("after-drop.txt"));
        let injected2 = watch.__inject_for_test(post);
        assert!(
            injected2,
            "the second event is queued in the live channel before the drop"
        );

        // Drop the FsWatch — its `Drop` (a) deregisters the PUMP_REGISTRY entry
        // (dropping its receiver + the queued event) and (b) drops the owned
        // RecommendedWatcher (stops the OS watch).
        drop(watch);

        // A post-drop pump must drain NOTHING (the entry is gone) → no
        // `Signal::set` → the cell stays `None`.
        let drained_after_drop = pump_fs_watches();
        assert_eq!(
            drained_after_drop, 0,
            "after drop(watch) the pump registry entry is deregistered, so \
             pump_fs_watches drains nothing (removing FsWatch::Drop's \
             `deregister_pump(self.id)` leaves the stale entry + its queued event \
             → this would drain 1)"
        );
        SignalRuntime::flush();

        assert!(
            seen.take().is_none(),
            "after drop(watch) + a further pump_fs_watches() + flush, the cell must \
             be None — no stale `Signal::set` fires after the watch stops. \
             Reverting FsWatch::Drop's `deregister_pump(self.id)` re-REDs this: the \
             stale entry's receiver still holds the queued event, the pump drains \
             it, and the cell becomes Some after the watch should have stopped."
        );
    });
}
