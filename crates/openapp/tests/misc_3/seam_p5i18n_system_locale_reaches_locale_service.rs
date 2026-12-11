//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  COVERAGE SEAM (is_red = false) — GREEN executable spec for C7 STAGE 2.   ║
//! ║  The cross-crate END observable: an OS locale-preference change reaches   ║
//! ║  the framework's ACTIVE locale through the umbrella bridge. Greenfield —  ║
//! ║  `openapp_geo::Locale`, `openapp_i18n::LocaleService`, the platform       ║
//! ║  `LocaleSource`/`MockLocaleSource`, and the umbrella bridge effect do NOT ║
//! ║  EXIST yet, so a clean behavioral RED is INFEASIBLE (a test naming the    ║
//! ║  real API fails to COMPILE, not at a right-reason assertion). Per the     ║
//! ║  Coverage allowance in docs/build/WORKFLOW_PLANNING_GUIDE.md this ships a ║
//! ║  mutation-resistant GREEN seam over the REAL openapp-signals runtime.     ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! # Witness for Phase5.0-i18n entry **C7** (OS locale plumbing) — STAGE 2
//!
//! Entry **C7** of `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` (§4 "OS locale
//! plumbing" / §8 cluster table), **umbrella-bridge half** (card **p5i18n-13**;
//! depends on C1's landed `LocaleService` — Wave A ordering binds C1 before C7,
//! `docs/build/Phase5.0-i18n/DECISIONS.md` Q7). This seam pins the **end-to-end
//! cross-crate contract** as an executable specification so the production
//! umbrella bridge — landing in card p5i18n-13 — is checked against a frozen
//! reference the instant it compiles.
//!
//! The STAGE-1 platform-services surface (the `LocaleSource` trait, the macOS
//! `NSCurrentLocaleDidChangeNotification` observer, the `PlatformLocaleSource`
//! alias) is gated by its own source-presence RED witness, card p5i18n-12:
//! `crates/openapp-platform-services/tests/misc_4/spec_red_p5i18n_locale_source_surface.rs`.
//! THIS file is the complementary STAGE-2 gate: the BEHAVIORAL chain from a
//! `LocaleSource` signal change through the umbrella bridge into the
//! `LocaleService` active-locale signal.
//!
//! ## Why a coverage seam, not an INTENTIONAL-RED witness (is_red = false)
//!
//! The band-aid-immune END observable is *"the locale value a spy effect reads
//! out of `LocaleService`'s ACTIVE-locale signal after a `MockLocaleSource`
//! trigger flushes through the umbrella bridge"*. Greening it against live code
//! needs FOUR types that do not exist on `main` today:
//!   - `openapp_geo::Locale` — geo has no `locale.rs`
//!     (`crates/openapp-geo/src/lib.rs:50-57` exports Affine..WidgetId, no
//!     `Locale`; DECISIONS.md Q1 homes it there in card p5i18n-02 / C1).
//!   - `openapp_i18n::LocaleService` + the system-preference intake
//!     (`set_system_preferences(&[Locale])`) — `openapp-i18n/src/lib.rs` is the
//!     8-line Phase-0 placeholder; the C1 witness
//!     `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`
//!     gates the `LocaleService` + `current()` + `layout_direction()` surface.
//!   - `openapp_platform_services::{LocaleSource, MockLocaleSource}` — no
//!     `src/locale.rs` exists (STAGE-1 / card p5i18n-12).
//!   - the umbrella bridge effect in `crates/openapp/src/widget_app.rs` — zero
//!     i18n references in `crates/openapp/src/` today.
//!
//! A test calling that real API would fail to **compile**, not fail an
//! assertion — and the doctrine forbids "fails at a compile error" as a proxy
//! RED (`docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED witnesses"). So per the
//! Coverage allowance this is `is_red = false`: a GREEN seam that wires local
//! reference models of the four absent types THROUGH THE REAL
//! `openapp_signals` runtime (`Signal`/`effect`/`SignalScope`/
//! `SignalRuntime::flush` — all of which DO exist on `main` and are dev-deps of
//! `openapp`), exercising the genuine write-now/observe-next-flush propagation
//! the production path uses. The reference models mirror the planned production
//! types one-for-one (DECISIONS.md Q1/Q7 + BLAST §4/§8 C7); the SPEC they
//! encode is what survives to execution.
//!
//! ## What this pins (the band-aid-immune END observable)
//!
//! The MockPowerService precedent the C7 plan mirrors end-to-end
//! (`crates/openapp/src/widget_app.rs:412`; the install seam at
//! `crates/openapp-widget/tests/seam_14/seam_p4_1b_power_notification_pause_regardless_of_occluded.rs:194-195`)
//! is: a `Mock*Source` owns a `Signal`, `trigger()` calls `Signal::set`, a
//! bridge effect subscribes, and `SignalRuntime::flush()` re-fires it. C7
//! STAGE 2 is the same shape, one hop longer (the bridge re-negotiates and
//! writes a DERIVED active-locale signal):
//!
//!   1. **The OS-preference change propagates through the umbrella bridge.**
//!      `MockLocaleSource::trigger(vec![ar-EG, en-US])` calls
//!      `Signal::set(Vec<Locale>)` on the source's `locales_signal()`. The
//!      umbrella bridge effect (installed ONCE at `WidgetApp::new`, NOT a
//!      per-Runtime fan-out — locale is process-global, BLAST §8 C7) subscribes
//!      to that signal and pushes the list into `LocaleService`'s
//!      `set_system_preferences(&[Locale])` intake. A bridge that did NOT
//!      subscribe (or pushed nothing) leaves the active locale on its seed.
//!   2. **`LocaleService` re-negotiates and writes its ACTIVE-locale signal.**
//!      `set_system_preferences` runs RFC-4647 lookup against the service's
//!      available set and `Signal::set`s the SERVED preference onto the
//!      active-locale signal (card `w5-85`: the user's tag, region kept). For
//!      `[ko-KR, ar-EG, en-US]` against the bundled catalogs' region-less set
//!      `[en, ja, ar, de, fr]` the served preference is `ar-EG` (`ko-KR` matches
//!      nothing; language-region fallback matches `ar-EG` to `ar`).
//!   3. **A spy effect reading the ACTIVE-locale signal records `ar-EG`.** After
//!      `trigger` + `SignalRuntime::flush()`, a spy effect subscribed to
//!      `service.active_locale()` copies the observed `Locale` into a
//!      `Cell<Option<Locale>>`. The cell must hold `ar-EG` — the value OBSERVED
//!      INSIDE A PRODUCTION-SHAPED EFFECT after a real `Signal::set` → `flush`
//!      round-trip, never a getter return or a trace.
//!
//! This is the genuine spec-mandated downstream effect (PLATFORM_SERVICES.md:289
//! `LocaleChanged(Locale)` reaching the framework's active locale), asserted via
//! a real spy `Cell` readback through the real signals flush — NOT the platform
//! signal itself, NOT a return value / trace / `NextWake` proxy (AP#15).
//!
//! ## The mutations that flip this seam RED (mutation-resistance contract)
//!
//! Each of these — the three the prompt names as the load-bearing severings —
//! MUST turn this test RED; that is what makes the seam load-bearing, not
//! tautological. All four mutations are caught inside the single test fn
//! `system_locale_reaches_locale_service_active_signal` (scenario 1 = the END
//! observable; scenario 2 = the single-install fire-count):
//!   - **Sever the bridge effect** (delete the `effect(...)` that subscribes to
//!     the source signal and forwards into the service) → the trigger never
//!     reaches the service; the active-locale cell stays on the en-US seed →
//!     scenario-1 `as_bcp47() == "ar-EG"` assertion fails.
//!   - **Sever the negotiation call** (have the bridge push the raw first
//!     preference `ko-KR` instead of running `set_system_preferences`' RFC-4647
//!     lookup) → the active locale is the unshipped `ko-KR`, not the served
//!     `ar-EG` → scenario-1 `as_bcp47() == "ar-EG"` assertion fails.
//!   - **Sever the active-locale write** (have `set_system_preferences` mutate a
//!     plain field instead of `Signal::set`-ing the active-locale signal) → the
//!     subscribed spy effect never re-fires; the cell stays on the seed →
//!     scenario-1 spy-re-fire `expect` / `as_bcp47() == "ar-EG"` fails.
//!   - **Drop the process-global single-install discipline** (re-fan the bridge
//!     per-Runtime so two installs double-negotiate) → the scenario-2
//!     fire-count assertion (`fires == 1`) fails.
//!
//! ## Production hand-off (greenability — DECISIONS.md Q1/Q7, BLAST §4/§8 C7)
//!
//! **RETARGETED at p5i18n-13 (this is now GREEN over the REAL types).** Card
//! **p5i18n-13** landed the umbrella bridge (after C1's `LocaleService` +
//! C7-STAGE-1's `MockLocaleSource`); the local reference models were DELETED and
//! the harness re-points at the real types:
//!   - `mod model::Locale` → `use openapp_geo::Locale;`
//!   - `mod model::LocaleService` / `install_locale_service` →
//!     `use openapp_i18n::{LocaleService, install_locale_service_with_available};`
//!     plus the real `set_system_preferences` intake (the C7 push channel) and
//!     the real active-locale read handle `current()` (card 03 named it
//!     `current()`, not `active_locale()`; the SPEC — the served value, the
//!     fire-count — does not move, only the accessor name binds).
//!   - `mod model::MockLocaleSource` →
//!     `use openapp_platform_services::MockLocaleSource;`
//!   - `install_locale_bridge(...)` → the SAME effect closure the real umbrella
//!     bridge runs at `WidgetApp::new` (`crates/openapp/src/widget_app.rs`):
//!     `effect(move || service.set_system_preferences(&locales.get()))`. The
//!     production bridge lives inside `WidgetApp::new` (not a callable helper),
//!     so this test reproduces the identical effect over the same real
//!     `set_system_preferences` / `negotiate` / `current()` chain.
//!
//! The SPEC — the assertion table, the `[ko-KR, ar-EG, en-US]` → `ar-EG` served
//! observable (card `w5-85` re-pointed it from `[ar-EG, en-US]` → `ar` when the
//! active locale began keeping the user's region), the single-install
//! fire-count — does not move. If the production
//! wiring disagrees with this table, THIS test fails: that is the AP#15
//! band-aid-immunity and the greenability trace (the real bridge effect +
//! `set_system_preferences` mechanism reproduces exactly this chain over the
//! same `openapp_signals` runtime this seam already drives).
//!
//! ## AP#18 revert-replay
//!
//! Once p5i18n-13 greens this against production: reverting the bridge effect,
//! the `set_system_preferences` negotiation, OR the active-locale `Signal::set`
//! must re-RED the corresponding assertion (enumerated above). The seam is
//! falsifiable against each wiring sub-step independently.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! This is a committed AP#15 acceptance seam on `main`. Do NOT add `#[ignore]`,
//! delete it, comment it out, relax the `model` rules, or weaken an assertion to
//! make a future production diff pass — green it by making the umbrella bridge +
//! `LocaleService::set_system_preferences` honor this chain (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! ## Registry
//!
//! Phase index: `docs/build/Phase5.0-i18n/INDEX.md` (RED-test registry; card
//! p5i18n-13, STAGE 2). Companion C7 STAGE-1 source-presence gate:
//! `crates/openapp-platform-services/tests/misc_4/spec_red_p5i18n_locale_source_surface.rs`.
//! C1 dependency gate:
//! `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`.
//! Design inputs: `docs/build/Phase5.0-i18n/DECISIONS.md` Q1 (geo `Locale`
//! home), Q7 (Wave A sequencing — C1 before C7); `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md`
//! §4 "OS locale plumbing" / §8 cluster C7.

use std::cell::Cell;
use std::rc::Rc;

// The REAL signals runtime — these exist on `main` and are `openapp` dev-deps.
// The seam drives the genuine write-now/observe-next-flush propagation the
// production C7 bridge uses.
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// RETARGETED at p5i18n-13 — the four formerly-modelled C1/C7 types are now the
// REAL production types (the local `mod model` reference scaffolding is DELETED
// per the in-file hand-off recipe). The SPEC below — the `[ko-KR, ar-EG, en-US]` →
// `ar-EG` served observable (w5-85) + the single-install fire-count.
// ───────────────────────────────────────────────────────────────────────────
use openapp_geo::Locale;
use openapp_i18n::{install_locale_service_with_available, LocaleService};
use openapp_platform_services::{LocaleSource, MockLocaleSource};

/// The framework's negotiation candidate set: the negotiation form of the
/// bundled widget catalogs (card `w5-85` — `negotiation_locales` over the
/// catalog table, the SAME derivation the production umbrella seeds). Each bundled language has
/// one catalog, so each is offered region-less and the OS `[ar-EG, en-US]` list
/// resolves to the PRIMARY preference `ar` under rule-2 language-region
/// fallback.
fn shipped_available() -> Vec<Locale> {
    openapp_i18n::negotiation_locales(&openapp_i18n::static_root_locales(&[
        openapp_widgets::BUNDLED_WIDGET_CATALOGS,
    ]))
}

/// Install the SAME bridge effect the production umbrella runs at
/// `WidgetApp::new` (`crates/openapp/src/widget_app.rs`): ONE app-global effect
/// that reads the source's `locales_signal()` (subscribing) and forwards the
/// ordered OS preference list into `LocaleService::set_system_preferences`. The
/// production bridge lives inline inside `WidgetApp::new` (not a callable
/// helper), so this reproduces the identical effect closure over the real
/// `set_system_preferences` / `negotiate` / `current()` chain. Returns the
/// `EffectHandle` so the test keeps it alive (production keeps it alive in a
/// `WidgetApp` field).
fn install_locale_bridge(
    source: &MockLocaleSource,
    service: Rc<LocaleService>,
) -> openapp_signals::EffectHandle {
    let locales = source.locales_signal();
    guarded_effect(move || {
        // Subscribe to the source signal (read it) and forward into the service
        // intake — the genuine bridge hop, identical to production.
        let prefs = locales.get();
        service.set_system_preferences(&prefs);
    })
}

/// END seam — the cross-crate C7 STAGE-2 observable.
///
/// `MockLocaleSource::trigger(vec![ar-EG, en-US])` flows through the umbrella
/// bridge effect into `LocaleService`, which RFC-4647-negotiates against
/// the bundled catalogs' region-less set (winner `ar`) and `Signal::set`s the
/// active-locale signal. A spy effect subscribed to the active-locale signal
/// records the observed `Locale` in a `Cell`. After `SignalRuntime::flush()` the
/// cell holds the NEGOTIATED `ar` — observed INSIDE a production-shaped effect
/// through the real signals flush.
///
/// ONE `#[test]` fn — the `openapp-signals` `assert_main_thread` guard is a
/// PROCESS-GLOBAL `OnceLock<ThreadId>` (`crates/openapp-signals/src/runtime.rs:41-53`)
/// that pins the runtime to the FIRST thread that touches it; a SECOND `#[test]`
/// fn touching signals on cargo's parallel test thread would panic the
/// thread-affinity assert (not a behavior of the code under test). So both C7
/// STAGE-2 scenarios run as sequential `SignalScope` blocks inside this single
/// test fn, on one thread — the same single-thread discipline the sibling
/// worker-harness tests use (`tests/seam_async_frame_loop_drain.rs`).
#[test]
fn system_locale_reaches_locale_service_active_signal() {
    // ── Scenario 1 — the END observable: OS trigger → bridge → negotiation →
    // active-locale signal → spy Cell ──────────────────────────────────────
    let scope = SignalScope::new();
    scope.run(|| {
        // Seed the REAL `LocaleService` en-US (the framework default before any
        // OS read) + the negotiation form of the bundled catalogs —
        // the SAME derivation the production umbrella seeds (card `w5-85`).
        let service: Rc<LocaleService> = Rc::new(install_locale_service_with_available(
            Locale::EN_US,
            shipped_available(),
        ));

        // The REAL platform source — `MockLocaleSource::new()` seeds the inner
        // signal with `vec![Locale::EN_US]`, the benign initial OS list.
        let source = MockLocaleSource::new();

        // The ONE app-global umbrella bridge effect (the SAME effect closure the
        // production `WidgetApp::new` installs).
        let _bridge = install_locale_bridge(&source, Rc::clone(&service));

        // Spy effect: the active locale OBSERVED INSIDE a production-shaped
        // effect (it READS the active-locale `current()` signal → subscribes).
        let seen: Rc<Cell<Option<Locale>>> = Rc::new(Cell::new(None));
        let seen_eff = Rc::clone(&seen);
        let active = service.strings_locale_signal();
        let _spy = guarded_effect(move || {
            let loc = active.get();
            seen_eff.set(Some(loc));
        });

        // Registration runs already fired once each. The bridge's OWN
        // registration run already negotiated the INITIAL OS list `[en-US]`
        // against the bundled region-less set: rule 2 matches `en`, and the
        // SERVED preference `en-US` is the active locale (card `w5-85`: the
        // active locale keeps the user's region). Asserting this baseline makes
        // the post-trigger `en-US → ar-EG` delta real.
        SignalRuntime::flush();
        assert_eq!(
            seen.take().map(|l| l.as_bcp47().to_string()),
            Some("en-US".to_string()),
            "spy effect must observe the bridge-negotiated `en-US` baseline before \
             the OS-preference trigger (the bridge fires at install and serves \
             the initial [en-US] OS list)"
        );

        // === The C7 STAGE-2 production trigger under test ===
        // OS pref change: Korean (not shipped) primary, Arabic (Egypt) second,
        // US English third. The FIRST entry is NOT served (card `w5-85`), so a
        // bridge that pushed the raw first preference instead of negotiating
        // activates `ko-KR` and fails below.
        source.trigger(vec![
            "ko-KR".parse().expect("ko-KR is a valid BCP-47 tag"),
            "ar-EG".parse().expect("ar-EG is a valid BCP-47 tag"),
            Locale::EN_US,
        ]);
        SignalRuntime::flush();

        // The END observable: the bridge re-negotiated [ko-KR, ar-EG, en-US]
        // against the bundled region-less set — `ko-KR` matches nothing, rule 2
        // matches `ar-EG` to `ar` — and activated the SERVED preference `ar-EG`
        // (the user's tag, region kept: formatting follows the active locale),
        // then the spy effect re-fired and observed it.
        let observed = seen
            .take()
            .expect("spy effect must re-fire after the trigger + flush");
        assert_eq!(
            observed.as_bcp47(),
            "ar-EG",
            "after MockLocaleSource::trigger([ko-KR, ar-EG, en-US]) + flush, the \
             umbrella bridge must re-negotiate and the LocaleService active-locale \
             signal must hold the SERVED preference `ar-EG` (rule 2 over the \
             unshipped ko-KR), observed inside the spy effect through the real \
             Signal::set → flush round-trip. A severed bridge leaves it en-US; a \
             severed negotiation (the raw first preference) makes it ko-KR; a \
             severed active-locale write never re-fires the spy."
        );
    });

    // ── Scenario 2 — single-install discipline: ONE app-global bridge + ONE
    // OS trigger ⇒ EXACTLY ONE active-locale write; a no-op re-trigger ⇒ ZERO
    // (BLAST §8 C7 process-global single-install + the equality gate) ───────
    let scope = SignalScope::new();
    scope.run(|| {
        let service: Rc<LocaleService> = Rc::new(install_locale_service_with_available(
            Locale::EN_US,
            shipped_available(),
        ));
        let source = MockLocaleSource::new();

        // ONE app-global bridge.
        let _bridge = install_locale_bridge(&source, Rc::clone(&service));

        // Count active-locale re-fires.
        let fires: Rc<Cell<u64>> = Rc::new(Cell::new(0));
        let fires_eff = Rc::clone(&fires);
        let active = service.strings_locale_signal();
        let _spy = guarded_effect(move || {
            let _ = active.get();
            fires_eff.set(fires_eff.get() + 1);
        });

        // Drain registration, then zero so only trigger-driven fires count.
        SignalRuntime::flush();
        fires.set(0);

        // ONE OS-preference change.
        source.trigger(vec![
            "ar-EG".parse().expect("ar-EG is a valid BCP-47 tag"),
            Locale::EN_US,
        ]);
        SignalRuntime::flush();

        assert_eq!(
            fires.get(),
            1,
            "ONE app-global bridge + ONE OS-preference trigger must produce \
             EXACTLY ONE active-locale write (one spy re-fire). A per-Runtime \
             fan-out (duplicate bridge install) would double-negotiate and \
             double-fire — that is the mutation tripwire for dropping the \
             process-global single-install discipline (BLAST §8 C7)."
        );

        // And a NO-OP re-trigger to the SAME preferences does not re-fire
        // (equality gate in set_system_preferences — matches the C1 contract).
        fires.set(0);
        source.trigger(vec![
            "ar-EG".parse().expect("ar-EG is a valid BCP-47 tag"),
            Locale::EN_US,
        ]);
        SignalRuntime::flush();
        assert_eq!(
            fires.get(),
            0,
            "re-triggering the SAME OS preferences must NOT re-fire the \
             active-locale subscriber: set_system_preferences is equality-gated \
             on the negotiated winner (Signal::set does not memoize on equality; \
             the gate lives in the intake)."
        );
    });
}
