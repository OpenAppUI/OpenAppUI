//! INTENTIONAL RED (greenfield) — Phase 5.0-i18n C7 (OS-locale) acceptance witness.
//!
//! **EXPECTED TO FAIL until Phase5.0-i18n p5i18n-12 (os-locale, STAGE 1) lands
//! `crates/openapp-platform-services/src/locale.rs` (the `LocaleSource` trait +
//! `MockLocaleSource` + `NoopLocaleSource`) and `crates/openapp-geo/src/locale.rs`
//! (the geo `Locale` carrier homed there per DECISIONS.md Q1).**
//!
//! Today this file does NOT COMPILE: `openapp_geo::Locale`,
//! `openapp_platform_services::LocaleSource`, and
//! `openapp_platform_services::MockLocaleSource` do not exist. Geo has no
//! `locale.rs` module (`crates/openapp-geo/src/lib.rs:50-57` export block;
//! `[dependencies]` intentionally empty, hard zero-dep invariant). This crate's
//! `src/locale.rs` does not exist (`src/lib.rs:41-54` declares only
//! `menu`/`power`/`status_item`/`macos`), and the `openapp-geo` dep edge is
//! absent from `crates/openapp-platform-services/Cargo.toml` (Cargo.toml:12-33
//! lists `openapp-signals`/`log`/`openapp-trace`/`openapp-platform` only — no
//! `openapp-geo`). p5i18n-12 STAGE 1 adds the production types, the `openapp-geo
//! = { workspace = true }` dep edge (Layer-0 leaf, legal everywhere), and the
//! `objc2-foundation` `NSLocale`/`NSArray` features for the macOS real impl —
//! after which this witness COMPILES and the behavioral assertion below either
//! GREENs (correct signal wiring) or stays RED (band-aid / wrong wiring). The
//! "does not compile yet" state IS the greenfield-RED status — p5i18n-12 is the
//! card that makes it compilable AND green in the same landing.
//!
//! # is_red classification
//!
//! `is_red = false` per the Phase-0 investigation (greenfield / coverage
//! allowance — `LocaleSource` does not exist, so there is no live production
//! path to RED-against today; mirrors the C1 sibling
//! `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`).
//! This witness is a **mutation-resistant GREEN coverage seam** that p5i18n-12
//! greens by landing the real wiring, not by editing the test. It is committed
//! un-`#[ignore]`'d so the 07a maker has an executable target. It is shaped to
//! be band-aid-immune (AP#15): the observable is read INSIDE a production effect
//! after a real `Signal::set` → `SignalRuntime::flush` round-trip — never from a
//! getter, return value, trace, or `NextWake` proxy — mirroring the P4.1b
//! `MockPowerService` → effect → state shape at
//! `crates/openapp-widget/tests/seam_14/seam_p4_1b_power_notification_pause_regardless_of_occluded.rs`.
//!
//! # Gap (file:line, re-derived on `main`, 2026-06-11)
//!
//! - `crates/openapp-geo/src/locale.rs` — DOES NOT EXIST. p5i18n-12 (sharing
//!   the geo type with C1's p5i18n-02) needs `pub struct Locale(LocaleRepr)`
//!   over an owned normalized BCP-47 tag with `FromStr`, `Display`, `const
//!   EN_US`, `Clone`, `Debug`, `PartialEq` (DECISIONS.md Q1). `Vec<Locale>`
//!   satisfies the `Signal<T>` bounds: `signal.rs:121` `T: 'static`,
//!   `signal.rs:197-199` `get` needs `T: Clone`, `signal.rs:477` inherent `set`
//!   needs `T: Debug` — all met by the derived `Locale`.
//! - `crates/openapp-platform-services/src/locale.rs` — DOES NOT EXIST.
//!   p5i18n-12 adds, mirroring `src/power.rs:107-230`:
//!   `pub trait LocaleSource { fn locales_signal(&self) -> Signal<Vec<Locale>>; }`
//!   (payload = the ordered OS preference list, first = primary), plus
//!   `MockLocaleSource` (`#[cfg(any(test, feature = "__test-support"))]`, seeded
//!   `vec![EN_US]`, with `trigger(Vec<Locale>)` calling `Signal::set` —
//!   `crates/openapp-signals/src/signal.rs:492`) and `NoopLocaleSource` pinned
//!   to `vec![EN_US]` (non-macOS v0.1). The macOS real impl
//!   (`src/macos/locale.rs`, `MacosLocaleSource`) registers an `NSLocale`
//!   `NSCurrentLocaleDidChangeNotification` observer on the **default**
//!   `NSNotificationCenter` (NOT the NSWorkspace center `power.rs` uses) and
//!   `Signal::set`s the re-read `preferredLanguages` list.
//! - `crates/openapp-platform-services/src/lib.rs:41-59` — declares/re-exports
//!   `power` only; p5i18n-12 adds `pub mod locale` + the `LocaleSource` /
//!   `MockLocaleSource` / `NoopLocaleSource` re-exports + the cfg'd
//!   `PlatformLocaleSource` alias (mirroring lib.rs:84-100's
//!   `PlatformPowerService`).
//!
//! # Why the assertion is band-aid-immune (the genuine downstream observable, AP#15)
//!
//! The load-bearing observable is read INSIDE the production signal path, not
//! from a return value, trace, or `NextWake` proxy:
//!
//!   **The OS-preference list propagates through the signal graph.** An
//!   `openapp_signals::effect` subscribes to `source.locales_signal()` (it reads
//!   it) and clones the read `Vec<Locale>` into a spy `Rc<Cell<Option<Vec<Locale>>>>`
//!   every time it fires. After `source.trigger(vec![fr-FR, en-US])` +
//!   `SignalRuntime::flush()`, the cell must hold EXACTLY `[fr-FR, en-US]` in
//!   that order — the value OBSERVED INSIDE THE EFFECT after a real
//!   `Signal::set` → `flush` round-trip, never a getter on the source. This pins
//!   the full payload contract: order (primary-first), length, and element
//!   identity. The ordered list is the actual seam openapp-i18n's `LocaleService`
//!   negotiation (C1) consumes — the umbrella bridge effect (STAGE 2, 07b) reads
//!   this same signal and pushes the list into RFC-4647 negotiation, so the
//!   ordered readback is the genuine spec observable, not a proxy.
//!
//! # The mutation that flips this seam RED (documented per the coverage-allowance contract)
//!
//! This GREEN seam is falsifiable against each wiring sub-step independently —
//! reverting any of these MUST re-RED the assertion (AP#18 revert-replay):
//!
//!   1. **Delete `Signal::set` in `MockLocaleSource::trigger`** (e.g. make it a
//!      no-op or a plain non-signal field write): the subscribed effect never
//!      re-fires for the new list, so the spy cell stays on the seeded
//!      `[EN_US]` baseline → `assert_eq!` to `[fr-FR, en-US]` FAILS.
//!   2. **Sever the trait wiring** — `locales_signal()` returns a different /
//!      fresh signal than the one `trigger` writes (decoupled signals): the
//!      effect subscribes to a signal that never receives the write → cell stays
//!      on `[EN_US]` → FAILS.
//!   3. **Reorder / drop / dedup the payload** in `trigger` (e.g. sort, reverse,
//!      or push only the primary): the ordered exact-list `assert_eq!` FAILS
//!      (primary-first ordering is the negotiation-input contract).
//!
//! A `trigger` that merely stores the `Vec` in a plain field (no `Signal::set`),
//! or a `locales_signal()` whose returned `Signal` is not the one `trigger`
//! mutates, cannot satisfy this — it requires the genuine `Signal::set` →
//! `flush` → effect-refire wiring.
//!
//! # Greenability trace (Phase-4.8 lesson)
//!
//! Mechanism reaches observable end-to-end; each step is a planned p5i18n-12
//! STAGE-1 artifact, none structurally un-greenable:
//!   `MockLocaleSource::trigger(vec![fr-FR, en-US])`
//!     → `self.locales.set(vec![fr-FR, en-US])`  (signals signal.rs:492 — queues)
//!   `SignalRuntime::flush()`                     (signals runtime.rs:150)
//!     → the spy effect re-runs, reads `locales_signal()` == `[fr-FR, en-US]`
//!     → spy cell = `[fr-FR, en-US]`              [the assertion]
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! This is a committed AP#15 acceptance witness on `main`. Its
//! does-not-compile-then-GREEN-seam status is intentional and is the entire
//! mechanism (RED tests on `main` are the point — see
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md`). Do not "fix" it by editing the
//! test, adding `#[ignore]`, stubbing the absent types into the test file, or
//! relaxing the assertion. It compiles + GREENs only when p5i18n-12 lands the
//! real geo `Locale` + `LocaleSource` signal wiring.
//!
//! # Registry
//!
//! `docs/build/Phase5.0-i18n/INDEX.md` (RED-test registry; authored later in
//! this planning workflow) — card p5i18n-12 (os-locale STAGE 1). Design inputs:
//! `docs/build/Phase5.0-i18n/DECISIONS.md` Q1 (geo `Locale` home);
//! `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` entry C7 (§8 cluster table; §4 OS
//! locale plumbing seam). Sibling shape: the P4.1b
//! `MockPowerService` → effect → `Signal<PowerState>` witness at
//! `crates/openapp-widget/tests/seam_14/seam_p4_1b_power_notification_pause_regardless_of_occluded.rs`
//! and the C1 `LocaleService` greenfield witness at
//! `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Locale;
use openapp_platform_services::{LocaleSource, MockLocaleSource};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

/// Coverage-shaped GREEN seam — the ordered OS-preference list flows through the
/// PRODUCTION signal path: a spy effect on `MockLocaleSource::locales_signal()`
/// observes the seeded `[en-US]` baseline, then the exact ordered
/// `[fr-FR, en-US]` after `trigger(..)` + `SignalRuntime::flush()`.
///
/// Mirrors the P4.1b `MockPowerService` → effect → `Signal<PowerState>` shape:
/// the value is read INSIDE the effect after a real `Signal::set` → `flush`
/// round-trip, never from a getter on the source.
#[test]
fn mock_locale_source_trigger_propagates_ordered_list_to_subscribed_effect() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`, matching the
    // C1 sibling witness harness. The default-scope thread is the test thread
    // here (bare test, no cross-thread worker), so the scope binds correctly.
    let scope = SignalScope::new();
    scope.run(|| {
        // Two shipped v0.1 locales; `fr-FR` is the primary (first in the list).
        let fr_fr: Locale = "fr-FR".parse().expect("fr-FR is a valid BCP-47 tag");
        let en_us: Locale = Locale::EN_US;

        // Production locale source, seeded to its `[en-US]` default per the
        // planned `MockLocaleSource::new()` (mirrors `NoopLocaleSource`).
        let source = MockLocaleSource::new();

        // --- Spy effect: the ordered list seen INSIDE a production effect.
        let seen: Rc<Cell<Option<Vec<Locale>>>> = Rc::new(Cell::new(None));
        let seen_eff = Rc::clone(&seen);
        let locales = source.locales_signal();
        let _eff = guarded_effect(move || {
            // Reading the signal subscribes this effect to it (signals
            // dep-tracking). The full ordered Vec is cloned into the spy cell.
            let list: Vec<Locale> = locales.get();
            seen_eff.set(Some(list));
        });

        // The registration run already fired once — assert the seeded baseline
        // so the post-trigger delta is real (and not pre-existing).
        SignalRuntime::flush();
        assert_eq!(
            seen.take(),
            Some(vec![en_us.clone()]),
            "the spy effect should observe the seeded [en-US] default before the \
             OS-preference trigger (MockLocaleSource::new seeds vec![EN_US])"
        );

        // === The production trigger under test ===
        // The ordered OS preference list, primary-first: French preferred,
        // English fallback. This is exactly the shape NSLocale's
        // preferredLanguages delivers and that the macOS real impl (07a STAGE 1)
        // + the umbrella bridge (07b STAGE 2) push into RFC-4647 negotiation.
        source.trigger(vec![fr_fr.clone(), en_us.clone()]);
        SignalRuntime::flush();

        // The seam assertion — the EXACT ordered list is the value OBSERVED
        // INSIDE the effect after the real `Signal::set` → `flush` round-trip.
        // Order, length, and element identity are all pinned: a band-aid that
        // drops `Signal::set`, decouples `locales_signal()` from `trigger`, or
        // reorders/dedups the payload fails here (see the file rustdoc's "The
        // mutation that flips this seam RED" section).
        assert_eq!(
            seen.take(),
            Some(vec![fr_fr, en_us]),
            "after trigger([fr-FR, en-US]) + flush, the subscribed effect must \
             observe the EXACT ordered list [fr-FR, en-US] through the production \
             signal path (Signal::set queues, flush re-runs the effect, \
             locales_signal() is the same signal trigger writes). A no-op / \
             plain-field trigger leaves this on the seeded [en-US]; a reorder or \
             dedup changes the list — either fails this assertion."
        );
    });
}
