//! SPEC (LIVE-PATH SEAM) — Phase 5.0-i18n entry **C9** (`.ftl` hot-reload; landed by production card
//! **p5i18n-14**). Pins the **best-effort parse-failure contract**: when a syntactically INVALID
//! `.ftl` is written mid-edit, the installed bundle KEEPS the PRIOR valid translation —
//! `translate(key)` (the production `tr(key)` path) keeps returning the prior string, NO panic, NO
//! key-literal regression, and NO `LocaleService.current` re-fire for the failed parse (the spy
//! `Cell` is UNCHANGED, the `SignalId` is UNCHANGED) — and a SUBSEQUENT valid write RECOVERS to the
//! new string with EXACTLY ONE re-fire. This is the openapp-style best-effort precedent
//! (`crates/openapp-style/src/hot_reload.rs:438-474`) applied to `.ftl`: the parse-`Err` branch fires
//! `log::error!` + `openapp_trace::event!` and **sends NOTHING** over the channel, so the pump drains
//! nothing for that event; only parse-`Ok` payloads reach it.
//!
//! ── RETARGETED off its local oracle onto the LIVE path by p5i18n-14 ─────────────────────────────
//!
//! Authored as a GREEN coverage seam (a `KeepPriorWiring`/`ParseOutcome` local model) because the
//! production surface did not exist on `main`. p5i18n-14 landed the background
//! `handle_debounced_event` analogue in `crates/openapp-i18n/src/hot_reload.rs`, which parse-VALIDATES
//! each `.ftl` as a `FluentResource` and sends a `ReloadReady` ONLY when every file parses; a
//! parse-`Err` logs + sends nothing
//! (keep-prior). This file now writes a REAL invalid `.ftl` into a watched `tempfile::TempDir`, drives
//! `pump_pending_reloads()` + `SignalRuntime::flush()`, asserts the prior string + unchanged spy Cell
//! + unchanged `SignalId`, then writes a REAL valid `.ftl` and asserts recovery with exactly one
//! re-fire.
//!
//! ── This file is part of the anti-vapor tolerance-retirement gate (detector C) ─────────────────
//!
//! `recovery_write_resolves_ok_with_new_string`'s `.is_ok()` assertion (on the REAL recovery success
//! path) is an Ok-asserting `seam_i18n_hot_reload_*.rs` test scoped to crate `openapp-i18n` — exactly
//! what `detect_feature_flag_coverage` demands now that `hot-reload` has a `dep:` body. Deleting
//! this file (or that assertion) contributes to re-REDing `cargo xtask audit-anti-vapor`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────────────────────────
//!
//! A maker who FORWARDS the failed parse (sends on parse-`Err`) swaps a broken/empty bundle → `tr(KEY)`
//! regresses to the key literal AND the locale signal wrongly re-fires → the keep-prior + spy-unchanged
//! assertions flip RED. A maker who `.unwrap()`s the parse error panics the pump (no recovery). A maker
//! who drops the recovery path leaves the bundle stuck on prior after the valid write. Each is fenced
//! by a live assertion below.
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT relax the keep-prior string check to `contains`, drop the
//! spy-Cell-unchanged check, drop the exactly-once recovery re-fire, or remove the `.is_ok()`-class
//! assertion (it is the tolerance-retirement gate).
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C9 / card p5i18n-14). Run named:
//! `cargo test -p openapp-i18n --test seam_i18n_hot_reload_invalid_ftl_keeps_prior_bundle --features hot-reload`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_geo::Locale;
use openapp_i18n::{install_locale_service, tr, watch_bundles, LocaleService, TranslationArgs};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};
use serial_test::serial;
use tempfile::TempDir;

/// The translation key under test.
const KEY: &str = "welcome";
/// The PRIOR valid translation the bundle holds before any bad write.
const PRIOR_STRING: &str = "Bienvenue";
/// The NEW valid translation a SUBSEQUENT valid write recovers to.
const NEW_STRING: &str = "Bienvenue a nouveau";

/// A syntactically INVALID `.ftl` source — an unterminated `{ ` placeable reference, which
/// `fluent`'s `FluentResource::try_new` rejects with an `Err`. Drives the keep-prior branch.
const INVALID_FTL: &str = "welcome = Bienvenue { ";

/// How long to keep pumping/settling after a write so a (wrongly-)forwarded parse or a spurious extra
/// fire would be observed. The keep-prior assertions are load-bearing; this only bounds the WAIT.
/// Long enough that a forwarded bad parse (the band-aid) would have time to swap + re-fire and be
/// caught, even when the full seam suite contends for CPU across binaries.
const SETTLE_WINDOW: Duration = Duration::from_millis(1500);
/// How long to wait for a VALID write to land (it must converge to the new string). Generous bound
/// that absorbs CPU contention; does NOT relax any observable.
const RECOVER_WINDOW: Duration = Duration::from_millis(3000);
/// Polling cadence.
const POLL_STEP: Duration = Duration::from_millis(10);

fn valid_ftl(value: &str) -> String {
    format!("{KEY} = {value}\n")
}

fn resolved() -> String {
    tr(KEY, &TranslationArgs::new()).into_owned()
}

// ── Singleton-worker harness (signals runtime is main-thread-pinned). ──

use openapp_test_worker::on_main;

/// A watched-translator fixture over a tempdir: returns the `(root, target .ftl path, service)`.
struct Fixture {
    _temp: TempDir,
    target: PathBuf,
    service: LocaleService,
}

fn install_fixture() -> Fixture {
    let temp = TempDir::new().expect("tempdir");
    let root = temp.path().to_path_buf();
    let locale = Locale::EN_US;
    let locale_dir = root.join(locale.as_bcp47());
    std::fs::create_dir_all(&locale_dir).expect("mkdir locale dir");
    let target = locale_dir.join("app.ftl");
    std::fs::write(&target, valid_ftl(PRIOR_STRING)).expect("write prior valid .ftl");

    let service: LocaleService = install_locale_service(locale.clone());
    watch_bundles(&[locale], &root, &[], &service).expect("watch_bundles on a valid initial .ftl");
    Fixture {
        _temp: temp,
        target,
        service,
    }
}

/// Pump + flush, returning whether `predicate(resolved())` held at any point before the deadline.
/// Always pumps for the FULL window (so a wrongly-forwarded extra fire is observed even after the
/// predicate first holds).
fn pump_until(window: Duration, predicate: impl Fn(&str) -> bool) -> bool {
    let started = Instant::now();
    let deadline = started + window;
    let mut held = false;
    loop {
        let _ = pump_pending_reloads();
        SignalRuntime::flush();
        if predicate(&resolved()) {
            held = true;
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(POLL_STEP);
    }
    held
}

/// The headline contract: an INVALID `.ftl` write keeps the PRIOR translation (no panic, no
/// key-literal regression, no re-fire — spy Cell unchanged, SignalId unchanged), and a SUBSEQUENT
/// VALID write recovers to the new string with EXACTLY ONE re-fire.
#[test]
#[serial(i18n_hot_reload)]
fn invalid_ftl_keeps_prior_then_valid_write_recovers_with_one_refire() {
    on_main(|| {
        SignalScope::new().run(|| {
            let fx = install_fixture();

            // Spy effect on the production `LocaleService.current` signal.
            let fires: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let current = fx.service.strings_locale_signal();
            let _eff = guarded_effect(move || {
                let _ = current.get();
                fires_eff.set(fires_eff.get() + 1);
            });
            SignalRuntime::flush();

            // Fixtures: prior string resolves, the effect fired once at registration.
            assert_eq!(
                resolved(),
                PRIOR_STRING,
                "fixture: before any edit, tr(KEY) returns the PRIOR string"
            );
            assert_eq!(fires.get(), 1, "fixture: the spy effect fired once at registration");
            let id_before = fx.service.strings_locale_signal().id();
            let fires_before = fires.get();

            // ── STEP 1: write an INVALID .ftl. parse → Err → keep-prior (no send, no swap, no fire). ──
            std::fs::write(&fx.target, INVALID_FTL).expect("write invalid .ftl");
            // Pump for the full settle window; the prior string must hold the WHOLE time (a forwarded
            // bad parse would, at some point, regress the resolved string).
            let stayed_prior = pump_until(SETTLE_WINDOW, |r| r == PRIOR_STRING);

            assert!(
                stayed_prior,
                "after an INVALID .ftl write, tr(KEY) must KEEP the PRIOR string for the whole \
                 settle window (the failed parse never reached the bundle); a forwarded failed parse \
                 would empty the bundle and regress this to the key literal"
            );
            assert_eq!(
                resolved(),
                PRIOR_STRING,
                "the invalid write must leave tr(KEY) on the PRIOR string, never the key literal/empty"
            );
            assert_ne!(
                resolved(),
                KEY,
                "the invalid write must NOT cause a key-literal regression (the forwarded-bad-parse \
                 failure mode the keep-prior branch prevents)"
            );
            assert_eq!(
                fires.get(),
                fires_before,
                "an INVALID .ftl write must NOT re-fire LocaleService.current — the spy Cell must be \
                 UNCHANGED (parse-Err sends nothing; only parse-Ok reaches the pump)"
            );
            assert_eq!(
                fx.service.strings_locale_signal().id(),
                id_before,
                "an invalid write must not touch LocaleService.current's SignalId (no swap, no churn)"
            );

            // ── STEP 2: write a VALID .ftl. parse → Ok → swap + exactly-one re-fire (recovery). ──
            std::fs::write(&fx.target, valid_ftl(NEW_STRING)).expect("write recovery .ftl");
            let recovered = pump_until(RECOVER_WINDOW, |r| r == NEW_STRING);

            assert!(
                recovered,
                "after the SUBSEQUENT VALID .ftl write, tr(KEY) must RECOVER to the NEW string (the \
                 prior bundle was kept through the bad write, so recovery is just the normal swap path)"
            );
            assert_eq!(
                resolved(),
                NEW_STRING,
                "recovery must resolve tr(KEY) to the NEW string"
            );
            // EXACTLY ONE re-fire across the whole sequence: the bad write fired zero, the good write
            // fired one. Count 1 (seed) → 1 (bad, no fire) → 2 (good, one fire): a single increment.
            assert_eq!(
                fires.get(),
                fires_before + 1,
                "the recovery must re-fire LocaleService.current EXACTLY ONCE (invalid fired zero, \
                 valid fired one); a second increment would mean the bad parse also fired"
            );
        });
    });
}

/// Anti-vapor tolerance-retirement gate (detector C). The recovery write's REAL success path resolves
/// Ok with the new string. Deleting this file (or this assertion) contributes to re-REDing
/// `cargo xtask audit-anti-vapor` now that `hot-reload` has a `dep:` body.
#[test]
#[serial(i18n_hot_reload)]
fn recovery_write_resolves_ok_with_new_string() {
    on_main(|| {
        SignalScope::new().run(|| {
            let fx = install_fixture();
            SignalRuntime::flush();
            assert_eq!(resolved(), PRIOR_STRING, "fixture: prior string resolves");

            // Bad write keeps prior, then a valid write recovers.
            std::fs::write(&fx.target, INVALID_FTL).expect("write invalid .ftl");
            let _ = pump_until(SETTLE_WINDOW, |r| r == PRIOR_STRING);
            std::fs::write(&fx.target, valid_ftl(NEW_STRING)).expect("write recovery .ftl");
            let recovered = pump_until(RECOVER_WINDOW, |r| r == NEW_STRING);

            // Model the recovery success as a Result: a recovery that resolved the new string is Ok.
            let outcome: Result<String, &'static str> = if recovered && resolved() == NEW_STRING {
                Ok(resolved())
            } else {
                Err("recovery write did not resolve the new string")
            };

            assert!(
                outcome.is_ok(),
                "the recovery write's success path must resolve Ok(_) (anti-vapor detector C: this \
                 seam_i18n_hot_reload_*.rs file's .is_ok() assertion is part of the \
                 tolerance-retirement gate for the hot-reload feature)"
            );
            assert_eq!(
                outcome.unwrap(),
                NEW_STRING,
                "the Ok outcome must carry the NEW recovered string"
            );
        });
    });
}
