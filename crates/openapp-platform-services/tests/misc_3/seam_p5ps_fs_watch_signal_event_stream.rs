//! GREEN acceptance witness (greenfield, compile-then-behave) —
//! Phase 5.0-platform-services card **p5ps-08** (FileSystem service, the
//! mock→`Signal` file-change stream).
//!
//! **Authored at execution** (the `MockFileSystemService` / `FsEvent` / `FsWatch`
//! symbols did not exist before p5ps-08), shaped to GREEN against the
//! freshly-landed real API and to re-RED if the wiring is reverted (AP#18). This
//! is the band-aid-immune (AP#15) behavioral acceptance for the file-change signal
//! path.
//!
//! # The genuine downstream observable (AP#15)
//!
//! The load-bearing observable is a spy `Rc<Cell<Option<FsEvent>>>` a PRODUCTION
//! `effect()` subscribed to `MockFileSystemService`'s `FsWatch::events_signal()` writes
//! INSIDE its body each time it observes a `Some(event)` — never a return value, a
//! getter, a trace, or a `NextWake` proxy. The production path under test:
//!
//!   `service.watch(path, false)`  → an `FsWatch` whose `events()` IS the mock's
//!                                    inner signal
//!   `mock.trigger(FsEvent::Modified(p))`
//!     → `Signal::set(Some(Modified(p)))` on the INNER signal
//!   `SignalRuntime::flush()`
//!     → the subscribed effect re-runs, reads `Some(Modified(p))`, stores it
//!
//! The cell must hold `Some(FsEvent::Modified(p))` after the set→flush.
//! **No notify/pump in this path** → greenable by the mock alone (the
//! worker-thread bridge is p5ps-09's witness, NOT this one).
//!
//! # The mutations that flip this seam RED (AP#18 revert-replay)
//!
//!   1. **Dropped `Signal::set`** — if `trigger` merely stored the event in a
//!      plain field (no `Signal::set`), the effect never re-fires → the cell stays
//!      on the seeded `None` → FAILS.
//!   2. **Decoupled signal** — if `watch(...).events()` returned a different /
//!      fresh signal than the one `trigger` writes, the effect subscribes to a
//!      signal that never receives the writes → the cell stays `None` → FAILS.
//!
//! A `trigger` that does the genuine `Signal::set(Some(ev))` and a
//! `watch(...).events()` that returns the same signal `trigger` writes are the
//! ONLY wiring that satisfies the cell assertion.
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken the assertion
//!
//! Committed AP#15 acceptance witness on `main`. See
//! `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-08) +
//! `DECISIONS.md` §FileSystem (D1/D2). Sibling shape: the shipped Url seam
//! `tests/seam_p5ps_url_deep_link_mock_to_signal.rs` + the locale seam
//! `tests/seam_p5i18n_locale_source_mock_to_signal.rs`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_platform_services::{FileSystemService, FsEvent, MockFileSystemService};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

/// A watched file change flows through the PRODUCTION signal path: a spy
/// `effect()` on `MockFileSystemService`'s `FsWatch::events_signal()` stores each
/// observed `Some(event)` into a real `Rc<Cell<Option<FsEvent>>>`; after
/// `trigger(FsEvent::Modified(p))` + flush the cell holds exactly
/// `Some(FsEvent::Modified(p))`.
///
/// Mirrors the shipped Url `MockUrlService` → effect → `Signal<Option<Url>>`
/// shape, payload `Option<FsEvent>`.
#[test]
fn mock_file_system_service_trigger_propagates_event_to_subscribed_effect() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`. The
    // default-scope thread is the test thread here (bare test, no cross-thread
    // worker), so the scope binds correctly.
    let scope = SignalScope::new();
    scope.run(|| {
        let watched: PathBuf = PathBuf::from("/tmp/openapp-p5ps08/watched.txt");

        // Production FileSystem service mock, seeded to `None` (no change
        // delivered yet) per `MockFileSystemService::new()`.
        let service = MockFileSystemService::new();

        // The watch handle's `events()` IS the mock's inner signal — the
        // band-aid-immune coupling under test (a decoupled signal re-REDs this).
        let watch = service
            .watch(&watched, false)
            .expect("MockFileSystemService::watch returns an inert FsWatch (Ok)");
        let events = watch.events_signal();

        // --- Spy effect: store each Some(event) observed INSIDE a production
        // effect into a genuine cell. Reading the signal subscribes the effect to
        // it (signals dep-tracking).
        let seen: Rc<Cell<Option<FsEvent>>> = Rc::new(Cell::new(None));
        let seen_eff = Rc::clone(&seen);
        let _eff = guarded_effect(move || {
            if let Some(event) = events.get() {
                seen_eff.set(Some(event));
            }
        });

        // The registration run already fired once on the seeded `None` — assert
        // the cell is still `None` so the post-trigger store is real (and not a
        // pre-existing seed leaking in).
        SignalRuntime::flush();
        assert!(
            seen.take().is_none(),
            "before any trigger, the subscribed effect must observe the seeded \
             `None` and store nothing (MockFileSystemService::new seeds the \
             event signal to None)"
        );
        // `take()` above cleared the cell — restore the None observation by
        // re-seeding so the post-trigger assertion reads only the trigger's value.
        seen.set(None);

        // === The production trigger under test ===
        let event = FsEvent::Modified(watched.clone());
        service.trigger(event.clone());
        SignalRuntime::flush();

        // The seam assertion — the EXACT FsEvent observed INSIDE the effect after
        // a real `Signal::set` → `flush` round-trip. A dropped `Signal::set`
        // (plain-field write) or a decoupled `events()` signal leaves the cell
        // `None` (see the file rustdoc's revert-replay section).
        assert_eq!(
            seen.take(),
            Some(event),
            "after trigger(FsEvent::Modified(p)) + flush, the subscribed effect \
             must observe the EXACT FsEvent through the production signal path \
             (trigger does one Signal::set(Some(ev)); flush re-runs the effect; \
             watch(...).events() is the same signal trigger writes). A dropped \
             Signal::set or a decoupled signal leaves the cell None — either \
             fails this assertion."
        );
    });
}
