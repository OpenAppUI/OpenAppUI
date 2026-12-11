//! GREENFIELD acceptance witness — Phase 5.0-platform-services card p5ps-20 (Tray).
//!
//! ## is_red classification: `is_red = false` — greenfield / "compile-then-behave".
//!
//! The `TrayService` / `TrayClick` / `MockTrayService` types did not exist before
//! p5ps-20 (`src/tray.rs` is NEW; the crate had no Tray symbol — `src/lib.rs`
//! declared only `locale`/`menu`/`notification`/`power`/`single_instance`/`url`).
//! This file therefore did not COMPILE before the card landed; the
//! does-not-compile-then-GREEN-seam status IS the greenfield-RED mechanism (per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` Coverage allowance). p5ps-20 greens it
//! by landing the real wiring, NOT by editing the test. It is a direct clone of
//! the shipped greenfield template
//! `tests/seam_p5i18n_locale_source_mock_to_signal.rs`.
//!
//! ## What it asserts (band-aid-immune AP#15 observable).
//!
//! The genuine downstream observable is the value read INSIDE a production
//! `openapp_signals::effect` subscribed to
//! `MockTrayService::install(config).click_signal()` — never a return value, a
//! getter, or a trace proxy. After `mock.trigger(TrayClick { button:
//! TrayButton::Left, kind: TrayClickKind::Single })` + `SignalRuntime::flush()`,
//! the spy `Rc<Cell<Option<TrayClick>>>` set inside the effect holds EXACTLY that
//! `TrayClick` — button AND kind both pinned. This pins the full D2 click-stream
//! contract: the handle's `click_signal()` IS the signal `trigger` writes, and the
//! payload round-trips through the real `Signal::set` → `flush` → effect-refire
//! path.
//!
//! ## The mutation that flips this seam RED (AP#18 revert-replay).
//!
//!   1. **Delete `Signal::set` in `MockTrayService::trigger`** (a no-op / plain
//!      field write): the subscribed effect never re-fires → the spy cell stays
//!      `None` → the post-trigger `assert_eq!` to `Some(TrayClick{Left,Single})`
//!      FAILS.
//!   2. **Decouple the signals** — `TrayHandle::click_signal()` returns a
//!      DIFFERENT / fresh signal than the one `trigger` writes: the effect
//!      subscribes to a signal that never receives the write → cell stays `None` →
//!      FAILS.
//!   3. **Mutate the payload** in `trigger` (e.g. drop the kind, swap the button):
//!      the exact `assert_eq!` on both `button` and `kind` FAILS.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! Registry: `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-20).
//! Sibling shape: `tests/seam_p5i18n_locale_source_mock_to_signal.rs` and the
//! P4.1b `MockPowerService` → effect → `Signal<PowerState>` witness.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform_services::{
    MockTrayService, TrayButton, TrayClick, TrayClickKind, TrayConfig, TrayService,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

/// The exact `TrayClick` (button AND kind) flows through the PRODUCTION signal
/// path: a spy effect on the handle returned by `MockTrayService::install`
/// observes the seeded `None` baseline, then the exact
/// `TrayClick { Left, Single }` after `trigger(..)` + `SignalRuntime::flush()`.
///
/// The value is read INSIDE the effect after a real `Signal::set` → `flush`
/// round-trip, never from a getter on the mock — mirrors the P4.1b
/// `MockPowerService` → effect → `Signal<PowerState>` shape.
#[test]
fn mock_tray_trigger_propagates_exact_click_to_subscribed_effect() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`, matching the
    // locale-template harness. The default-scope thread is the test thread here
    // (bare test, no cross-thread worker), so the scope binds correctly.
    let scope = SignalScope::new();
    scope.run(|| {
        // The production mock, click signal seeded to `None` per `MockTrayService::new()`.
        let mock = MockTrayService::new();

        // Install a tray entry → the returned handle's `click_signal()` IS the
        // mock's inner click signal (the decoupled-signal trap breaks exactly
        // this).
        let handle = mock
            .install(TrayConfig::default())
            .expect("MockTrayService::install is infallible");

        // --- Spy effect: the click seen INSIDE a production effect.
        let seen: Rc<Cell<Option<TrayClick>>> = Rc::new(Cell::new(None));
        let seen_eff = Rc::clone(&seen);
        let click = handle.click_signal();
        let _eff = guarded_effect(move || {
            // Reading the signal subscribes this effect to it. The full
            // `Option<TrayClick>` is cloned into the spy cell.
            let value: Option<TrayClick> = click.get();
            seen_eff.set(value);
        });

        // The registration run already fired once — assert the seeded `None`
        // baseline so the post-trigger delta is real (and not pre-existing).
        SignalRuntime::flush();
        assert_eq!(
            seen.take(),
            None,
            "the spy effect should observe the seeded `None` click baseline before \
             the trigger (MockTrayService::new seeds the click signal to None)"
        );

        // === The production trigger under test ===
        let click_event = TrayClick::new(TrayButton::Left, TrayClickKind::Single);
        mock.trigger(click_event.clone());
        SignalRuntime::flush();

        // The seam assertion — the EXACT `TrayClick` is the value OBSERVED INSIDE
        // the effect after the real `Signal::set` → `flush` round-trip. Both
        // `button` and `kind` are pinned (TrayClick derives PartialEq): a band-aid
        // that drops `Signal::set`, decouples `click_signal()` from `trigger`, or
        // mutates the payload fails here (see the file rustdoc's RED-mutation
        // section).
        assert_eq!(
            seen.take(),
            Some(click_event),
            "after trigger(TrayClick{{Left, Single}}) + flush, the subscribed \
             effect must observe the EXACT click through the production signal path \
             (Signal::set queues, flush re-runs the effect, click_signal() is the \
             same signal trigger writes). A no-op / plain-field trigger leaves this \
             on `None`; a decoupled signal never receives the write — either fails \
             this assertion."
        );
    });
}
