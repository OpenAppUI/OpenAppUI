//! SPEC (LIVE-PATH SEAM) — Phase 5.0-i18n entry **C9** (`.ftl` hot-reload; landed by production
//! card **p5i18n-14**). Pins the I18N.md:250 / CRATES.md Crate-18 test #8 contract: after a changed
//! `.ftl` is written under the watched i18n root, within a **200ms** wall-clock budget (a) the
//! production `tr()` path returns the NEW translated string (not the stale one), (b) a pre-registered
//! effect on `LocaleService.current` re-fires (subscriber re-fire), and (c) `LocaleService.current`'s
//! `SignalId` is UNCHANGED across the reload (same-cell `.set`, never a fresh `Signal::new`).
//!
//! ── This file was RETARGETED off its local oracle onto the LIVE path by p5i18n-14 ───────────────
//!
//! It was authored as a GREEN coverage seam (`is_red = false`) because, at the time it was written,
//! the witnessed production surface did not exist on `main`. p5i18n-14 landed
//! `crates/openapp-i18n/src/hot_reload.rs` (the crate-local replica of the proven openapp-style
//! channel-poll pattern, `hot-reload`-gated): `openapp_i18n::watch_bundles` /
//! `watch_translator` (the watch hook: initial parse → `install_translator` → spawn the
//! `notify-debouncer-full` 0.7 debouncer at 100ms `RecursiveMode::Recursive` → bg parse-validate →
//! `mpsc`) and `openapp_async::pump_pending_reloads` (the main-thread drain that rebuilds the
//! `FluentTranslator` from the watched roots, re-installs it through the C2 `install_translator`
//! slot, then re-fires `LocaleService.current` via a same-cell `Signal::set`). This file now drives
//! that real FSEvents → debouncer → mpsc → pump → bundle-swap → `current.set` path end-to-end and
//! reads the three observables back.
//!
//! ── This file is ALSO the anti-vapor tolerance-retirement gate (SELF-ENFORCING) ────────────────
//!
//! p5i18n-14 flipped `crates/openapp-i18n/Cargo.toml`'s `i18n-hot-reload = []` (now `hot-reload`) to
//! `["dep:notify", "dep:notify-debouncer-full"]`, so the anti-vapor audit's
//! `detect_feature_flag_coverage` (`xtask/src/audit_anti_vapor.rs:962`) STOPS skipping the feature
//! (the `arr.is_empty()` continue no longer fires; the `dep:` activator check passes) and DEMANDS an
//! `Ok(_)`/`Some(_)`-asserting integration test matching `seam_i18n_hot_reload_*.rs` scoped to crate
//! `openapp-i18n`. This file's NAME plus the `.is_ok()` assertion in
//! `round_trip_seam_drives_an_ok_outcome` below SATISFY that detector. Deleting or gutting this file
//! (or that assertion) re-REDs `cargo xtask audit-anti-vapor`.
//!
//! ── AP#18 revert-replay (the live assertions are falsifiable) ───────────────────────────────────
//!
//! Reverting any of the production wiring re-REDs a distinct live assertion here:
//!   * comment out the bg `tx.send` (or its parse-validate) → the 200ms-bounded drain TIMES OUT → the
//!     new string never lands → the convergence + new-string assertions flip RED;
//!   * skip the `install_translator(rebuilt)` bundle swap in `pump_pending_reloads` → `tr(KEY)` stays
//!     STALE → the new-string assertion flips RED;
//!   * skip the `current.set(locale)` re-fire → the spy `Cell` stays at its pre-reload count → the
//!     subscriber-re-fire assertion flips RED;
//!   * replace the same-cell `current.set` with a fresh `Signal::new` per reload → the round-tripped
//!     `SignalId` changes AND the pre-registered subscriber detaches → the id-stability + re-fire
//!     assertions flip RED.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the assertions to `>= 0`/`contains`,
//! widen the 200ms deadline, drop the SignalId-stability check, or remove the `.is_ok()`-class
//! assertion (it is the anti-vapor tolerance-retirement gate).
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C9 / card p5i18n-14). Run named:
//! `cargo test -p openapp-i18n --test seam_i18n_hot_reload_round_trip_under_200ms --features hot-reload`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_geo::Locale;
use openapp_i18n::{install_locale_service, tr, watch_bundles, LocaleService, TranslationArgs};
use openapp_signals::{guarded_effect, SignalId, SignalRuntime, SignalScope};
use serial_test::serial;
use tempfile::TempDir;

/// The 200ms wall-clock budget the round-trip must complete inside (CRATES.md Crate-18 test #8 /
/// I18N.md:250). The poll loop is bounded by a slightly larger slack window so a non-delivering pump
/// is observed as a TIMEOUT (not a hang); the load-bearing assertion is `elapsed <= 200ms`.
const ROUND_TRIP_DEADLINE: Duration = Duration::from_millis(200);
/// Generous slack on the poll loop to absorb OS scheduling jitter; the `<= 200ms` assertion is the
/// real budget. The FSEvents + 100ms debounce + parse + set chain converges well inside this.
const SLACK_WINDOW: Duration = Duration::from_millis(1500);
/// Polling cadence inside the wait loop.
const POLL_STEP: Duration = Duration::from_millis(10);

/// The translated string BEFORE the `.ftl` edit (the "stale" value `tr(key)` must stop returning).
const STALE_STRING: &str = "Save";
/// The translated string AFTER the `.ftl` edit (the "new" value `tr(key)` must return post-reload).
const NEW_STRING: &str = "Store";
/// The translation key under test — present in both the stale and the edited catalog.
const KEY: &str = "save-button";

fn stale_ftl() -> String {
    format!("{KEY} = {STALE_STRING}\n")
}
fn new_ftl() -> String {
    format!("{KEY} = {NEW_STRING}\n")
}

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime (the canonical
// singleton-worker pattern — the signals runtime is main-thread-pinned, and
// `cargo test` spawns a fresh OS thread per `#[test]`, so all bodies funnel
// through one worker thread). HARNESS-thread detail only.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// The string the installed translator currently resolves `KEY` to (the production `tr` read).
fn resolved() -> String {
    tr(KEY, &TranslationArgs::new()).into_owned()
}

/// Outcome of driving one `.ftl`-edit → reload round-trip to convergence (or the slack deadline).
struct RoundTrip {
    /// Did the new string land (pump drained + bundle swapped) within the slack window?
    converged: bool,
    /// Wall-clock from the `fs::write` to the observed convergence.
    elapsed: Duration,
    /// `tr(KEY)` after the round-trip settled.
    resolved_after: String,
    /// The spy effect's fire count after the round-trip (pre-reload baseline was 1).
    fire_count_after: u32,
    /// `LocaleService.current`'s SignalId after the round-trip.
    id_after: SignalId,
    /// The SignalId snapshot taken BEFORE the reload.
    id_before: SignalId,
}

/// Build a watched translator over a tempdir, install the locale service, register a spy effect,
/// then edit the `.ftl` and drive `pump_pending_reloads()` + `flush()` to convergence. Returns the
/// three observables (new string / subscriber re-fire / SignalId stability) + the convergence/elapsed.
fn drive_round_trip(scope: &SignalScope) -> RoundTrip {
    scope.run(|| {
        // ── Producer setup: write the initial (stale) `.ftl` into a watched tempdir. ──
        let temp = TempDir::new().expect("tempdir");
        let root = temp.path().to_path_buf();
        let locale = Locale::EN_US;
        let locale_dir = root.join(locale.as_bcp47());
        std::fs::create_dir_all(&locale_dir).expect("mkdir locale dir");
        std::fs::write(locale_dir.join("app.ftl"), stale_ftl()).expect("write initial .ftl");

        // ── Install the locale service FIRST, then the file-watched translator over its signal. ──
        // `install_locale_service` owns the `current: Signal<Locale>` cell the pump re-fires; passing
        // that handle into `watch_bundles` is what wires reloads to re-run the spy effect below.
        let service: LocaleService = install_locale_service(locale.clone());
        watch_bundles(std::slice::from_ref(&locale), &root, &[], &service)
            .expect("watch_bundles on a valid initial .ftl");

        // Sanity: the initial parse resolved the stale string through the installed translator.
        assert_eq!(
            resolved(),
            STALE_STRING,
            "initial parse must resolve KEY to the STALE string before the edit"
        );

        // ── Spy effect on the production `LocaleService.current` signal. ──
        let fires: Rc<Cell<u32>> = Rc::new(Cell::new(0));
        let fires_eff = Rc::clone(&fires);
        let current = service.strings_locale_signal();
        let seen: Rc<RefCell<Option<Locale>>> = Rc::new(RefCell::new(None));
        let seen_eff = Rc::clone(&seen);
        let _eff = guarded_effect(move || {
            let loc = current.get();
            *seen_eff.borrow_mut() = Some(loc);
            fires_eff.set(fires_eff.get() + 1);
        });
        SignalRuntime::flush();
        // Pre-reload baseline: the effect fired exactly once (the seeded registration run).
        assert_eq!(
            fires.get(),
            1,
            "fixture: the spy effect on LocaleService.current fired once at registration"
        );
        let id_before = service.strings_locale_signal().id();
        let fires_before = fires.get();

        // ── The production edit under test: write the NEW `.ftl`, then pump to convergence. ──
        let started = Instant::now();
        std::fs::write(locale_dir.join("app.ftl"), new_ftl()).expect("write edited .ftl");

        let deadline = started + SLACK_WINDOW;
        let mut converged = false;
        let elapsed;
        loop {
            let _ = pump_pending_reloads();
            SignalRuntime::flush();
            if resolved() == NEW_STRING {
                converged = true;
                elapsed = started.elapsed();
                break;
            }
            if Instant::now() >= deadline {
                elapsed = started.elapsed();
                break;
            }
            thread::sleep(POLL_STEP);
        }

        // `fires_before` is the seeded baseline (1); the assertion checks the exact +1 delta (→ 2).
        let _ = fires_before;
        RoundTrip {
            converged,
            elapsed,
            resolved_after: resolved(),
            fire_count_after: fires.get(),
            id_after: service.strings_locale_signal().id(),
            id_before,
        }
    })
}

/// The headline round-trip: under the fully-wired production chain, an `.ftl` edit reloads within
/// 200ms such that (a) `tr(KEY)` returns the NEW string, (b) the pre-registered effect re-fires
/// (spy `Cell` increments), and (c) `LocaleService.current`'s `SignalId` is UNCHANGED.
#[test]
#[serial(i18n_hot_reload)]
fn ftl_edit_round_trips_new_string_and_refire_within_200ms_same_signal_id() {
    on_main(|| {
        let scope = SignalScope::new();
        let rt = drive_round_trip(&scope);

        // The new string landed (pump drained + bundle swapped).
        assert!(
            rt.converged,
            "the .ftl-edit round-trip must converge (bg parse + tx.send + pump drain + bundle swap + \
             current.set all complete); it never produced the new string within the slack window"
        );
        // …and inside the 200ms wall-clock budget (CRATES.md Crate-18 test #8).
        assert!(
            rt.elapsed <= ROUND_TRIP_DEADLINE,
            "round-trip wall-clock {:?} must be within the {:?} budget",
            rt.elapsed,
            ROUND_TRIP_DEADLINE,
        );

        // (a) NEW STRING — `tr(KEY)` resolves the SWAPPED bundle, not the stale one. Skipping the
        //     `install_translator(rebuilt)` swap leaves this on STALE_STRING.
        assert_eq!(
            rt.resolved_after, NEW_STRING,
            "after the reload, tr(KEY) must return the NEW string from the swapped FluentBundle, not \
             the stale one (skipping the bundle swap leaves this stale)"
        );

        // (b) SUBSCRIBER RE-FIRE — the pre-registered effect re-ran exactly once more (1 → 2).
        //     Skipping `current.set` leaves this at 1. `Signal::set` does not memoize on equality, so
        //     the same-Locale re-fire genuinely re-runs the subscriber.
        assert_eq!(
            rt.fire_count_after, 2,
            "the pre-registered effect on LocaleService.current must re-fire exactly once on reload \
             (count 1 → 2); staying at 1 means the locale-signal re-fire was skipped or the \
             subscriber detached"
        );

        // (c) SIGNALID STABILITY — LocaleService.current is the SAME signal cell across the reload
        //     (same-cell `.set`, never a fresh Signal::new). A fresh signal per reload changes the id
        //     AND detaches the subscriber (also caught by (b)).
        assert_eq!(
            rt.id_after, rt.id_before,
            "LocaleService.current's SignalId must be UNCHANGED across the reload (same-cell .set, \
             not a fresh Signal::new). A changed id means the pump reallocated the signal and \
             detached every pre-reload subscriber"
        );
    });
}

/// Anti-vapor tolerance-retirement gate (detector C). The `hot-reload` feature body now carries
/// `dep:` activators, so `detect_feature_flag_coverage` DEMANDS an `Ok(_)`/`Some(_)`-asserting
/// integration test matching `seam_i18n_hot_reload_*.rs` scoped to crate `openapp-i18n`. The
/// `.is_ok()` assertion below — on the REAL `watch_bundles(..).is_ok()` success path — is that
/// load-bearing GREEN signal. Deleting this file (or this assertion) re-REDs
/// `cargo xtask audit-anti-vapor`.
#[test]
#[serial(i18n_hot_reload)]
fn round_trip_seam_drives_an_ok_outcome() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let temp = TempDir::new().expect("tempdir");
            let root = temp.path().to_path_buf();
            let locale = Locale::EN_US;
            let locale_dir = root.join(locale.as_bcp47());
            std::fs::create_dir_all(&locale_dir).expect("mkdir locale dir");
            std::fs::write(locale_dir.join("app.ftl"), stale_ftl()).expect("write initial .ftl");

            let service: LocaleService = install_locale_service(locale.clone());

            // The REAL watch-hook success path: a valid initial `.ftl` set resolves Ok.
            let outcome = watch_bundles(std::slice::from_ref(&locale), &root, &[], &service);

            // Anti-vapor detector C reads `.is_ok()` on the SAME line as `assert!` (it scans
            // line-by-line), so the load-bearing tolerance-retirement assertion is kept single-line:
            assert!(outcome.is_ok(), "the hot-reload watch-hook's success path must resolve Ok(_) (anti-vapor detector C: this seam_i18n_hot_reload_*.rs file's .is_ok() assertion is the tolerance-retirement gate for the hot-reload feature now that it has a dep: body)");
            // And the installed translator resolves the seeded string (the swap target pre-edit).
            assert_eq!(
                resolved(),
                STALE_STRING,
                "the installed watched translator must resolve KEY to the seeded string"
            );
        });
    });
}
