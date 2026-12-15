//! INTENTIONAL RED — Phase 5.0-i18n C1 (locale-core) acceptance witness.
//!
//! **EXPECTED TO FAIL until Phase5.0-i18n p5i18n-03 (locale-core) lands
//! `crates/openapp-i18n/src/locale_service.rs` + `crates/openapp-geo/src/locale.rs`.**
//!
//! Today this file does NOT COMPILE: `openapp_i18n::LocaleService`,
//! `openapp_i18n::install_locale_service`, `openapp_geo::Locale`, and
//! `openapp_geo::LayoutDirection` do not exist (the i18n crate is the 8-line
//! Phase-0 placeholder, `crates/openapp-i18n/src/lib.rs:1-8`; geo has no
//! `locale.rs` module, `crates/openapp-geo/src/lib.rs:50-57` export block).
//! The two dev-dep edges this witness needs (`openapp-signals`,
//! `openapp-geo`) are also absent from
//! `crates/openapp-i18n/Cargo.toml` `[dev-dependencies]` (empty Phase-0
//! placeholder). C1 adds the production types, re-exports `Locale` from geo
//! through `openapp-i18n` (`pub use openapp_geo::Locale;`), and adds the
//! `openapp-signals`/`openapp-geo` dev-dep edges — after which this witness
//! COMPILES and the three behavioral assertions below either GREEN (correct
//! wiring) or stay RED (band-aid / wrong wiring). The "does not compile yet"
//! state IS the greenfield-RED status — C1 is the card that makes it
//! compilable AND green in the same landing.
//!
//! # is_red classification
//!
//! `is_red = false` per the Phase-0 investigation (greenfield / coverage
//! allowance — `LocaleService` does not exist, so there is no live
//! production path to RED-against today). This witness is therefore a
//! **greenfield acceptance gate**, not a behavioral-RED-against-live-code
//! gate: it is structurally RED only because its production subject is
//! absent. It is committed un-`#[ignore]`'d so the C1 maker has an
//! executable target; the maker greens it by landing the real wiring, not by
//! editing the test.
//!
//! # Gap (file:line, re-derived on `main`, 2026-06-10)
//!
//! - `crates/openapp-geo/src/locale.rs` — DOES NOT EXIST. C1 adds
//!   `pub struct Locale(LocaleRepr)` over an owned normalized BCP-47 tag,
//!   `const EN_US`/`AR`, `language()/script()/region()/as_bcp47()`,
//!   `Display`, `Default = en-US`, and `LayoutDirection { Ltr, Rtl }`;
//!   registered beside the existing geo export block
//!   (`crates/openapp-geo/src/lib.rs:50-57`). Geo's `[dependencies]` stays
//!   empty (hard zero-dep invariant, `crates/openapp-geo/Cargo.toml`).
//! - `crates/openapp-i18n/src/locale_service.rs` — DOES NOT EXIST. C1 adds
//!   the concrete `LocaleService` (`current: Signal<Locale>`,
//!   `available: Vec<Locale>`, injectable os_preferred source for C7) +
//!   free `install_locale_service(...)`. `set_locale(loc)` validates via
//!   `unic-langid` then calls `self.current.set(loc)` →
//!   `openapp_signals::Signal::set` queues invalidation
//!   (`crates/openapp-signals/src/signal.rs:492`) → subscriber effects re-run
//!   on `SignalRuntime::flush()` (`crates/openapp-signals/src/runtime.rs:150`).
//!   A derived `layout_direction() -> ReadSignal<LayoutDirection>` flips on RTL
//!   locales (derivation via `unic-langid` character_direction — data-free,
//!   NOT `icu_locale` `LocaleDirectionality`, which would need blob data and
//!   invert the C1→C5 dependency).
//! - `crates/openapp-i18n/src/lib.rs:1-8` — 8-line placeholder; C1 replaces
//!   it with `pub use openapp_geo::Locale;` + module decls (`locale_service`,
//!   `negotiation`, `bridge`).
//!
//! # Why it's RED (the genuine downstream observable, band-aid-immune AP#15)
//!
//! The load-bearing observable is read INSIDE the production signal path, not
//! from a return value, trace, or `NextWake` proxy:
//!
//!   1. **Locale switch propagates through the signal graph.** An
//!      `openapp_signals::effect` subscribes to `service.current` (it reads
//!      it) and copies the read `Locale` into a spy `Rc<Cell<Option<Locale>>>`
//!      every time it fires. After `service.set_locale(AR)` +
//!      `SignalRuntime::flush()`, the cell must hold `AR` — the value
//!      OBSERVED INSIDE THE EFFECT after a real `Signal::set`→`flush`
//!      round-trip, never a getter on the service. A `set_locale` that
//!      mutated a plain field (no `Signal::set`) would leave the cell on the
//!      initial `EN_US` and this fails.
//!   2. **Derived layout-direction flips Ltr→Rtl on the SAME flush.** A
//!      second spy effect subscribes to the derived `layout_direction()`
//!      signal and records each observed `LayoutDirection`. Before the switch
//!      the cell holds `Ltr` (en-US); after the AR switch + flush it holds
//!      `Rtl`. This pins that the direction is a DERIVED signal off
//!      `current` (re-runs on the same flush), not a constant — a hardcoded
//!      `Ltr` (or a direction that never recomputes) fails here.
//!   3. **Equality-gated set does not spuriously re-fire.** Setting the
//!      locale to the SAME value it already holds produces NO additional
//!      effect fire after flush (the effect fire-count is unchanged across a
//!      same-locale `set_locale` + flush). A `set_locale` that blindly
//!      `Signal::set`s on every call (no equality gate) fails here, because
//!      `Signal::set` does NOT memoize on equality (only `derived` does —
//!      `crates/openapp-signals/src/derived.rs:43`); the equality gate must
//!      live in `set_locale` itself.
//!
//! All three observables are spy-`Cell` readbacks of values seen INSIDE
//! production effects driven by the real `Signal::set` (signal.rs:492) →
//! `SignalRuntime::flush` (runtime.rs:150) path — they cannot be satisfied by
//! any band-aid short of the genuine signal wiring.
//!
//! # AP#18 revert-replay
//!
//! Once C1 greens this: reverting `set_locale`'s `self.current.set(loc)` to a
//! plain field write (or removing the derived `layout_direction()` recompute,
//! or dropping the equality gate) must re-RED the corresponding assertion.
//! The witness is falsifiable against each wiring sub-step independently.
//!
//! # Greenability trace (Phase-4.8 lesson)
//!
//! Mechanism reaches observable end-to-end:
//!   `LocaleService::set_locale(AR)`
//!     → equality gate (skip if `AR == current.peek()`)             [assert 3]
//!     → `self.current.set(AR)`  (signals signal.rs:492 — queues)
//!   `SignalRuntime::flush()`     (signals runtime.rs:150)
//!     → effect#1 re-runs, reads `current` == AR → spy cell = AR    [assert 1]
//!     → derived `layout_direction()` recomputes (reads `current`,
//!        maps AR→Rtl via unic-langid char direction)
//!     → effect#2 re-runs, reads direction == Rtl → spy cell = Rtl  [assert 2]
//! Each step is a planned C1 artifact; none is structurally un-greenable.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! This is a committed AP#15 acceptance witness on `main`. Its
//! does-not-compile-then-RED status is intentional and is the entire
//! mechanism (RED tests on `main` are the point — see
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md`). Do not "fix" it by editing the
//! test, adding `#[ignore]`, stubbing the absent types into the test file, or
//! relaxing an assertion. It flips GREEN only when C1 lands the real geo
//! `Locale` + `LocaleService` signal wiring.
//!
//! # Registry
//!
//! `docs/build/Phase5.0-i18n/INDEX.md` (RED-test registry) — card p5i18n-03
//! (locale-core). Design inputs: `docs/build/Phase5.0-i18n/DECISIONS.md` Q1
//! (geo `Locale` home), Q4 (unic-langid/icu bridge in i18n);
//! `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` entry C1.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Locale};
use openapp_i18n::{install_locale_service, LocaleService};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime.
//
// The signals runtime is main-thread-pinned: its `OnceLock<ThreadId>` affinity
// sentinel (`runtime.rs`) tolerates exactly ONE thread per test binary, but
// `cargo test` spawns a fresh OS thread per `#[test]`. Both tests here touch the
// runtime, so the SECOND test would otherwise trip the affinity assertion. We
// route every test body through a singleton worker thread — the canonical
// pattern reproduced verbatim from `openapp-signals/tests/auto_scope.rs` (which
// the in-source `runtime.rs` tests also use). This is a HARNESS-thread detail
// only; it changes nothing about what the assertions observe.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so `#[should_panic]`/assert failures surface
/// normally.
use openapp_test_worker::on_main;

/// Assertion 1 + 2 — a locale switch propagates through the PRODUCTION signal
/// path: a spy effect on `LocaleService::current` observes `EN_US → AR`, and a
/// second spy effect on the derived `layout_direction()` signal observes
/// `Ltr → Rtl` on the SAME `SignalRuntime::flush()`.
#[test]
fn set_locale_propagates_to_subscribed_effect_and_derived_direction() {
    // The signals runtime is main-thread-pinned (`assert_main_thread`); a
    // `SignalScope` owns the signals/effects created inside `run`, matching
    // the sibling-test harness (`tests/effect_dependency_change.rs`). Both tests
    // funnel through `on_main` so they share the runtime's pinned thread.
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Two shipped v0.1 locales with opposite base direction.
            let en = Locale::EN_US; // LTR
            let ar = Locale::AR; // RTL

            // Production locale service, seeded LTR. `install_locale_service`
            // returns the concrete `LocaleService` over a `Signal<Locale>`.
            let service: LocaleService = install_locale_service(en.clone());

            // --- Spy effect #1: the locale value seen INSIDE a production effect.
            // `Locale` owns a `Cow<'static, str>` (non-`Copy`, per p5i18n-02), so the
            // spy holds it in a `RefCell` (borrow-readback) rather than a `Cell`
            // (which would require `Locale: Copy`). This is a spy-MECHANISM detail
            // only — the EN_US→AR behavioral assertion below is unchanged: it still
            // reads the value OBSERVED INSIDE the production effect after the real
            // `Signal::set`→`flush` round-trip.
            let seen_locale: Rc<RefCell<Option<Locale>>> = Rc::new(RefCell::new(None));
            let seen_locale_eff = Rc::clone(&seen_locale);
            let current = service.strings_locale_signal();
            let _eff_locale = guarded_effect(move || {
                // Reading `current` subscribes this effect to it (signals
                // dep-tracking). The value is stored into the spy cell.
                let loc = current.get();
                *seen_locale_eff.borrow_mut() = Some(loc);
            });

            // --- Spy effect #2: the direction seen INSIDE a production effect,
            // off the DERIVED `layout_direction()` signal.
            let seen_dir: Rc<Cell<Option<LayoutDirection>>> = Rc::new(Cell::new(None));
            let seen_dir_eff = Rc::clone(&seen_dir);
            let direction = service.layout_direction_signal();
            let _eff_dir = guarded_effect(move || {
                let dir = direction.get();
                seen_dir_eff.set(Some(dir));
            });

            // The registration runs already fired once each — assert the seeded
            // (LTR / en-US) baseline so the post-switch deltas are real.
            SignalRuntime::flush();
            assert_eq!(
                *seen_locale.borrow(),
                Some(en.clone()),
                "spy effect should observe the seeded en-US locale before the switch"
            );
            assert_eq!(
                seen_dir.get(),
                Some(LayoutDirection::Ltr),
                "derived layout_direction() should be Ltr for the seeded en-US locale"
            );

            // === The production switch under test ===
            service.set_locale(ar.clone());
            SignalRuntime::flush();

            // Assertion 1 — the AR locale is the value OBSERVED INSIDE effect #1
            // after the real `Signal::set` → `flush` round-trip.
            assert_eq!(
                *seen_locale.borrow(),
                Some(ar.clone()),
                "after set_locale(AR) + flush, the subscribed effect must observe \
             AR through the production signal path (Signal::set queues, flush \
             re-runs the effect). A plain-field set_locale leaves this on en-US."
            );

            // Assertion 2 — the derived direction flipped Ltr→Rtl on the SAME
            // flush. Pins that direction is a DERIVED signal off `current`, not a
            // constant.
            assert_eq!(
                seen_dir.get(),
                Some(LayoutDirection::Rtl),
                "after set_locale(AR) + flush, the derived layout_direction() must \
             recompute to Rtl. A hardcoded Ltr (or a non-recomputing \
             direction) fails here."
            );
        });
    });
}

/// Assertion 3 — `set_locale` to the SAME locale is equality-gated: it does
/// NOT spuriously re-fire the subscribed effect.
///
/// `Signal::set` does NOT memoize on equality (only `derived` does —
/// `crates/openapp-signals/src/derived.rs:43`; cf. the sibling
/// `harden_reactivity-core_source_set_equal_value_still_refires.rs`), so the
/// equality gate MUST live in `LocaleService::set_locale` itself: it must
/// compare against the current value and skip `self.current.set(..)` when they
/// are equal. A `set_locale` that blindly `Signal::set`s on every call would
/// re-fire the effect here and fail this assertion.
#[test]
fn set_locale_to_same_value_does_not_refire_subscribed_effect() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ar = Locale::AR;
            let service: LocaleService = install_locale_service(ar.clone());

            // Spy effect counts every fire.
            let fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let current = service.strings_locale_signal();
            let _eff = guarded_effect(move || {
                let _ = current.get();
                fires_eff.set(fires_eff.get() + 1);
            });

            // Drain the registration run, then zero the counter so only
            // switch-driven fires are counted.
            SignalRuntime::flush();
            fires.set(0);

            // Re-assert the locale it already holds. The equality gate must
            // suppress the `Signal::set`, so flush re-runs nothing.
            service.set_locale(ar.clone());
            SignalRuntime::flush();

            assert_eq!(
                fires.get(),
                0,
                "set_locale to the SAME locale must be equality-gated and not \
             re-fire the subscribed effect (Signal::set does not memoize on \
             equality — the gate lives in set_locale)."
            );
        });
    });
}
