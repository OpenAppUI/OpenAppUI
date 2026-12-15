//! COVERAGE (error paths) — the `.ftl` hot-reload pipeline's fallible + keep-prior
//! branches (`crates/openapp-i18n/src/hot_reload.rs`, entry C9 / card p5i18n-14;
//! I18N.md §9 lines 241-252; the error surface `crates/openapp-i18n/src/error.rs`).
//!
//! The three live-path seam binaries cover the SUCCESS path + the parse-error
//! keep-prior arm. This file drives the remaining reachable error/keep-prior
//! branches the 77% baseline misses, with STRONG behavioral oracles (exact
//! `I18nError` variant, exact message substrings, exact resolved string, exact
//! swap count, unchanged spy `Cell` + unchanged `SignalId`) — never "it ran":
//!
//!   * **C9-4 (GAP 2)** — `watch_translator` / `watch_bundles` on a NON-EXISTENT
//!     root returns `Err(I18nError::MissingCatalogDir { path: <root> })` — the
//!     initial load reports the wrong path before any watcher starts — NOT `Ok`
//!     with a dead watcher.
//!   * **C9-1 / Pitfall 1 (GAP 3)** — an INVALID INITIAL `.ftl` makes
//!     `watch_translator` return `Err(I18nError::Parse { .. })` from the `?` on
//!     `from_roots` (hot_reload.rs:138) WITHOUT installing a translator or
//!     spawning a watcher: the prior installed translator is untouched, and a
//!     subsequent valid write to that root does NOT reload (no watcher exists).
//!   * **C9-18 (GAP 5)** — a MAIN-THREAD rebuild failure in the pump keeps the
//!     prior bundle: two `.ftl` files in one locale dir that PARSE per-file (the
//!     bg validate passes, a `ReloadReady` IS sent) but declare a DUPLICATE
//!     message id, so the pump's `FluentTranslator::from_roots` fails with
//!     `BundleBuild` (hot_reload.rs:354,369-379) → no install, no `current.set`,
//!     swap count 0, `SignalId` unchanged, prior string kept.
//!   * **C9-12 (GAP 4)** — a background `read_to_string` failure mid-batch is
//!     keep-prior (hot_reload.rs:254-270 `Err(e) => { log; trace; return; }`):
//!     an unreadable `.ftl` entry (a *directory* named `*.ftl`, which `read_dir`
//!     enumerates but `read_to_string` rejects with `IsADirectory`) sends
//!     NOTHING; the prior string is kept; then removing the bad entry recovers.
//!
//! Acknowledged UNTESTABLE-without-fault-injection (a deliberate non-witness —
//! flaking on platform behavior is worse than an honest coverage gap; see the
//! module summary at the end of this file):
//!   * **C9-3** — `new_debouncer(..)` init failure (hot_reload.rs:182-189): there
//!     is no portable way to make FSEvents/inotify *initialization* fail in a
//!     tempdir on macOS. Nor can the watch-REGISTER failure: a root that does not
//!     exist is now `MissingCatalogDir` from the initial load, and an existing
//!     directory registers.
//!   * **C9-9** — the `DebounceEventResult::Err(errors)` callback arm
//!     (hot_reload.rs:168-179): the debouncer does not emit `Err` in a normal
//!     tempdir without fault injection.
//!   * **C9-14** — the `tx.send(ReloadReady)` channel-closed arm
//!     (hot_reload.rs:293-295): the `Receiver` lives in a `PumpEntry` registered
//!     in a `thread_local!` that is never torn down in v0.1 (the debouncer is
//!     `Box::leak`'d), so the channel is never closed in normal operation.
//!
//! This module TOUCHES the openapp-signals runtime (installs a `LocaleService`,
//! drives the pump), which is main-thread-pinned, so every signal-touching body
//! funnels through the singleton `on_main()` worker (copied verbatim from
//! `spec_p5i18n_locale_service_signal_switch.rs:142-198`), and each such test
//! calls `__reset_current_locale_signal_for_test()` first so it never reads a
//! handle whose owning `SignalScope` was already dropped.
//!
//! Run named:
//! `cargo test -p openapp-i18n --test cov_hot_reload_errors --features hot-reload`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_geo::Locale;
use openapp_i18n::{
    install_locale_service, tr, watch_bundles, watch_translator, I18nError, LocaleService,
    TranslationArgs,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};
use serial_test::serial;
use tempfile::TempDir;

/// The translation key under test.
const KEY: &str = "welcome";
/// The PRIOR valid translation the bundle holds before any bad write.
const PRIOR: &str = "Bienvenue";
/// A recovery value a subsequent valid write resolves to.
const RECOVERED: &str = "Bienvenue a nouveau";

/// Window over which a keep-prior outcome must HOLD (a wrongly-forwarded swap
/// would land within it). Load-bearing assertions are the kept string + zero
/// swaps; this only bounds the WAIT.
const SETTLE_WINDOW: Duration = Duration::from_millis(1500);
/// Window for a recovery write to converge (generous, absorbs CPU contention).
const RECOVER_WINDOW: Duration = Duration::from_millis(3000);
/// Polling cadence.
const POLL_STEP: Duration = Duration::from_millis(10);

fn valid_ftl(value: &str) -> String {
    format!("{KEY} = {value}\n")
}

fn resolved() -> String {
    tr(KEY, &TranslationArgs::new()).into_owned()
}

// ── Singleton-worker harness (signals runtime is main-thread-pinned). Copied
//    verbatim from spec_p5i18n_locale_service_signal_switch.rs:142-198. ──

use openapp_test_worker::on_main;

/// Pump+flush, SUMMING the swap count, until `predicate(resolved())` holds or the
/// window elapses; always runs the full window so a spurious swap is counted.
fn pump_until_summing(window: Duration, predicate: impl Fn(&str) -> bool) -> (bool, usize) {
    let started = Instant::now();
    let deadline = started + window;
    let mut held = false;
    let mut total: usize = 0;
    loop {
        total += pump_pending_reloads();
        SignalRuntime::flush();
        if predicate(&resolved()) {
            held = true;
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(POLL_STEP);
    }
    (held, total)
}

/// Drain FS-watcher events left over from setup before a NEGATIVE assertion. The
/// good root's seed `.ftl` write + tempdir/dir-create FSEvents can linger in the
/// debouncer window and, under CPU load, fire a swap inside the later
/// recovery-pump window — incrementing the swap tally a "no reload" assertion
/// pins to 0. Pumping a full settle window here (discarding the count) flushes
/// that backlog. HARNESS timing only — it relaxes no observable.
fn drain_settle() {
    let _ = pump_until_summing(SETTLE_WINDOW, |_| false);
}

// ─────────────────────────────────────────────────────────────────────────
// C9-4 / GAP 2 — a NON-EXISTENT root fails before any watcher starts.
// ─────────────────────────────────────────────────────────────────────────

/// A NON-EXISTENT root makes `watch_translator` fail with
/// `I18nError::MissingCatalogDir` naming that root — the same error the
/// non-watching loaders return — and NOT `Ok` with a dead watcher. The initial
/// load runs before the watch is registered, so a wrong path is reported as a
/// wrong path rather than as a watcher failure.
#[test]
#[serial(i18n_hot_reload)]
fn watch_translator_on_nonexistent_root_errs_missing_catalog_dir() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    on_main(|| {
        SignalScope::new().run(|| {
            let locale = Locale::EN_US;
            let service: LocaleService = install_locale_service(locale.clone());
            let bogus =
                PathBuf::from("/openapp-i18n-cov/this/root/does/not/exist/zzz-watch-register");

            let outcome = watch_translator(
                std::slice::from_ref(&locale),
                std::slice::from_ref(&bogus),
                &[],
                // the freshly installed service (w7-18a: the pump writes the
                // strings cell through it)
                &service,
            );
            match outcome {
                Err(I18nError::MissingCatalogDir { path }) => assert_eq!(path, bogus),
                other => panic!(
                    "watch_translator on a non-existent root must return \
                     Err(MissingCatalogDir), not {other:?} (an Ok here would be a dead watcher)"
                ),
            }
        });
    });
}

/// `watch_bundles` delegates to `watch_translator`: the single-root
/// convenience surfaces the SAME `MissingCatalogDir` on a non-existent dir.
#[test]
#[serial(i18n_hot_reload)]
fn watch_bundles_on_nonexistent_dir_errs_missing_catalog_dir() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    on_main(|| {
        SignalScope::new().run(|| {
            let locale = Locale::EN_US;
            let service: LocaleService = install_locale_service(locale.clone());
            let bogus = PathBuf::from("/openapp-i18n-cov/bundles/missing/yyy-watch-register");

            let outcome = watch_bundles(std::slice::from_ref(&locale), &bogus, &[], &service);
            assert!(
                matches!(&outcome, Err(I18nError::MissingCatalogDir { path }) if *path == bogus),
                "watch_bundles on a non-existent dir must surface Err(MissingCatalogDir) naming it \
                 (same error surface as watch_translator); got {outcome:?}"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// C9-1 / Pitfall 1 / GAP 3 — invalid INITIAL .ftl: Err(Parse), no install, no
// watcher.
// ─────────────────────────────────────────────────────────────────────────

/// DOC: hot_reload.rs:136-138 (`let translator = FluentTranslator::from_roots(..)?;`
/// the `?` returns BEFORE Step 2's `install_translator` and Step 4's debouncer
/// spawn) + doc lines 56-59 (Pitfall 1: "reads + parses the roots BEFORE spawning
/// the debouncer; if the initial parse fails, the watcher is never created — no
/// resource leak"). An INVALID initial `.ftl` makes `watch_bundles` return
/// `Err(I18nError::Parse { .. })`, and (a) the previously-installed translator is
/// UNTOUCHED (no `install_translator` ran), and (b) a subsequent VALID write to
/// that root does NOT reload (no watcher was spawned).
///
/// Pins C9-1 + Pitfall 1: the early-return-before-spawn branch, uncovered by the
/// seams (which all seed a valid initial `.ftl`).
#[test]
#[serial(i18n_hot_reload)]
fn invalid_initial_ftl_errs_parse_without_installing_or_watching() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    on_main(|| {
        SignalScope::new().run(|| {
            let locale = Locale::EN_US;

            // ── Establish a KNOWN-good installed translator first (so we can prove
            //    the failed init does NOT replace it). ──
            let good_temp = TempDir::new().expect("good tempdir");
            let good_root = good_temp.path().to_path_buf();
            let good_dir = good_root.join(locale.as_bcp47());
            std::fs::create_dir_all(&good_dir).expect("mkdir good locale dir");
            std::fs::write(good_dir.join("app.ftl"), valid_ftl(PRIOR)).expect("write good .ftl");
            let service: LocaleService = install_locale_service(locale.clone());
            watch_bundles(std::slice::from_ref(&locale), &good_root, &[], &service)
                .expect("watch_bundles on the good root");
            assert_eq!(
                resolved(),
                PRIOR,
                "fixture: the good translator resolves the PRIOR string"
            );

            // Settle the good-root watcher: flush its seed-write FSEvents so they
            // cannot fire a swap inside the recovery-pump window below (which
            // pins ZERO swaps — the bad root is unwatched, so a swap there would be
            // a lingering good-root event under load, not a real reload).
            drain_settle();

            // ── Now attempt a watch over a root whose INITIAL .ftl is INVALID. ──
            let bad_temp = TempDir::new().expect("bad tempdir");
            let bad_root = bad_temp.path().to_path_buf();
            let bad_dir = bad_root.join(locale.as_bcp47());
            std::fs::create_dir_all(&bad_dir).expect("mkdir bad locale dir");
            let bad_target = bad_dir.join("app.ftl");
            // Unterminated `{ ` placeable — FluentResource::try_new rejects it →
            // from_roots returns I18nError::Parse (verified ground truth).
            std::fs::write(&bad_target, "welcome = Bienvenue { ").expect("write invalid .ftl");

            let outcome = watch_bundles(std::slice::from_ref(&locale), &bad_root, &[], &service);

            // (1) The initial parse failure is an I18nError::Parse, path-tagged.
            match &outcome {
                Err(I18nError::Parse { path, message }) => {
                    assert!(
                        path.ends_with("app.ftl"),
                        "Parse error must name the offending .ftl; got {path:?}"
                    );
                    assert!(
                        !message.is_empty(),
                        "Parse error must carry the underlying diagnostic"
                    );
                }
                other => panic!(
                    "an invalid INITIAL .ftl must return Err(Parse), not {other:?} \
                     (Pitfall 1: fail fast before any watcher spawn)"
                ),
            }

            // (2) No install happened: tr(KEY) STILL resolves the prior good
            //     translator's string (the failed `from_roots` returned before
            //     install_translator, so the slot is untouched).
            assert_eq!(
                resolved(),
                PRIOR,
                "the failed initial parse must NOT have installed a translator — the previously \
                 installed good translator is untouched (the `?` returns before install_translator)"
            );

            // (3) No watcher was spawned for the bad root: write a VALID .ftl there
            //     and confirm it NEVER reloads (no watch on bad_root means no events
            //     reach the pump). Recovery here would prove a leaked watcher.
            std::fs::write(&bad_target, valid_ftl(RECOVERED)).expect("write recovery to bad root");
            let (reloaded_to_bad_root, swaps) =
                pump_until_summing(SETTLE_WINDOW, |r| r == RECOVERED);
            assert!(
                !reloaded_to_bad_root,
                "a subsequent valid write to the bad root must NOT reload — Pitfall 1 means no \
                 watcher was spawned for it"
            );
            assert_eq!(
                swaps, 0,
                "no watcher on the bad root means the pump performs zero swaps from its writes; \
                 got {swaps}"
            );
            assert_eq!(
                resolved(),
                PRIOR,
                "tr(KEY) must remain on the good translator's PRIOR string (the bad root is unwatched)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// C9-18 / GAP 5 — main-thread pump rebuild error (BundleBuild) keeps prior.
// ─────────────────────────────────────────────────────────────────────────

/// DOC: hot_reload.rs:354,369-379 (the pump rebuilds via
/// `FluentTranslator::from_roots(&entry.locales, &entry.roots)`; on `Err(e)` it
/// logs + `openapp_trace::event!("i18n_hot_reload::rebuild_error")` and does NOT
/// install, does NOT `current.set`, and does NOT increment `total`) + doc lines
/// 351-353 ("A rare TOCTOU re-parse failure here keeps the prior bundle
/// (best-effort)"). Two `.ftl` files in one locale dir that each PARSE standalone
/// (so the bg `FluentResource::try_new` validate at hot_reload.rs:273 passes and a
/// `ReloadReady` IS sent) but declare a DUPLICATE message id make the pump's
/// `from_roots` fail with `BundleBuild` (load_bundle_for_locale combines both into
/// one bundle → `add_resource` Err — verified ground truth). Result: prior string
/// kept, swap count 0, no re-fire, `SignalId` unchanged.
///
/// Pins C9-18 (the pump-side keep-prior), the load-bearing fence the hypothesis
/// names: if it were ever weakened, a duplicate-id edit would empty the bundle
/// with NO existing test catching it (the parse-error seam fences only the
/// per-file parse arm, not the bundle-build arm).
#[test]
#[serial(i18n_hot_reload)]
fn pump_rebuild_bundlebuild_error_keeps_prior_bundle() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    on_main(|| {
        SignalScope::new().run(|| {
            let locale = Locale::EN_US;
            let temp = TempDir::new().expect("tempdir");
            let root = temp.path().to_path_buf();
            let dir = root.join(locale.as_bcp47());
            std::fs::create_dir_all(&dir).expect("mkdir locale dir");
            // Seed: a single valid file (resolves PRIOR via `welcome`).
            let app = dir.join("app.ftl");
            std::fs::write(&app, valid_ftl(PRIOR)).expect("write seed .ftl");

            let service: LocaleService = install_locale_service(locale.clone());
            watch_bundles(std::slice::from_ref(&locale), &root, &[], &service)
                .expect("watch_bundles on the valid seed");

            // Spy effect on LocaleService.current.
            let fires: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let current = service.strings_locale_signal();
            let _eff = guarded_effect(move || {
                let _ = current.get();
                fires_eff.set(fires_eff.get() + 1);
            });
            SignalRuntime::flush();
            assert_eq!(resolved(), PRIOR, "fixture: seed resolves PRIOR");
            assert_eq!(fires.get(), 1, "fixture: spy fired once at registration");
            let id_before = service.strings_locale_signal().id();
            let fires_before = fires.get();

            // ── The edit under test: add a SECOND .ftl that re-declares `welcome`.
            //    Each file parses standalone (bg validate passes → ReloadReady is
            //    sent), but the two together make from_roots fail with BundleBuild
            //    (Overriding message id) on the MAIN-THREAD rebuild. ──
            let dup = dir.join("dup.ftl");
            std::fs::write(&dup, "welcome = Conflicting\n").expect("write dup-id .ftl");

            // Pump for the full settle window. A ReloadReady WILL be drained
            // (both files parse), but the rebuild fails → keep prior.
            let (regressed, swaps) = pump_until_summing(SETTLE_WINDOW, |r| r != PRIOR);

            assert!(
                !regressed,
                "a duplicate-message-id edit must KEEP the prior string for the whole settle \
                 window — the main-thread rebuild fails with BundleBuild, so no swap occurs"
            );
            assert_eq!(
                resolved(),
                PRIOR,
                "after the BundleBuild-failing edit, tr(KEY) must stay on the PRIOR string \
                 (the pump's keep-prior arm: no install_translator)"
            );
            assert_ne!(
                resolved(),
                KEY,
                "the BundleBuild keep-prior must NOT regress to the key literal (no broken/empty \
                 bundle was swapped in)"
            );
            // The headline C9-18 assertion: zero swaps (a delivered-but-rebuild-
            // failed ReloadReady does NOT increment the count, hot_reload.rs:367
            // is inside the Ok arm only).
            assert_eq!(
                swaps, 0,
                "a delivered ReloadReady whose main-thread rebuild fails must NOT count as a swap \
                 — pump_pending_reloads() returns 0; got {swaps}"
            );
            assert_eq!(
                fires.get(),
                fires_before,
                "the failed rebuild must NOT re-fire LocaleService.current — the spy Cell is \
                 unchanged (no current.set on the Err arm)"
            );
            assert_eq!(
                service.strings_locale_signal().id(),
                id_before,
                "the failed rebuild must not touch LocaleService.current's SignalId (no swap)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// C9-12 / GAP 4 — background read_to_string error keeps prior, then recovers.
// ─────────────────────────────────────────────────────────────────────────

/// DOC: hot_reload.rs:254-270 (the `Err(e)` arm of `std::fs::read_to_string`:
/// `log::error!` + `openapp_trace::event!("i18n_hot_reload::reread_error")` then
/// `return` — sends NOTHING, keep prior) + doc lines 46-54 (the best-effort
/// keep-prior family). An unreadable `.ftl` entry — a *directory* named `*.ftl`,
/// which `read_dir` enumerates with a `.ftl` extension (so `touched_ftl` is true
/// and the handler runs) but `read_to_string` rejects with `IsADirectory`
/// (verified ground truth) — makes the bg re-read fail: the prior string is kept,
/// no swap. Removing the bad entry recovers via the normal Ok path (proving the
/// watcher is alive and the keep-prior was specific to the unreadable entry).
///
/// Pins C9-12 (the READ-error arm, distinct from the PARSE-error arm the
/// invalid-ftl seam covers). NOTE: this drives the read-error arm via a
/// portable `IsADirectory` failure rather than a permissions trick, so it is
/// deterministic on macOS/Linux without `chmod` flakiness.
#[test]
#[serial(i18n_hot_reload)]
fn background_reread_error_keeps_prior_then_recovers() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    on_main(|| {
        SignalScope::new().run(|| {
            let locale = Locale::EN_US;
            let temp = TempDir::new().expect("tempdir");
            let root = temp.path().to_path_buf();
            let dir = root.join(locale.as_bcp47());
            std::fs::create_dir_all(&dir).expect("mkdir locale dir");
            let app = dir.join("app.ftl");
            std::fs::write(&app, valid_ftl(PRIOR)).expect("write seed .ftl");

            let service: LocaleService = install_locale_service(locale.clone());
            watch_bundles(std::slice::from_ref(&locale), &root, &[], &service)
                .expect("watch_bundles on the valid seed");
            assert_eq!(resolved(), PRIOR, "fixture: seed resolves PRIOR");

            // ── Create an unreadable `.ftl` ENTRY: a directory named `bad.ftl`.
            //    read_dir lists it (touched_ftl true → handler runs), read_to_string
            //    Errs with IsADirectory → the bg re-read returns → keep prior. ──
            let bad = dir.join("bad.ftl");
            std::fs::create_dir_all(&bad).expect("create a directory named *.ftl");

            let (regressed, swaps) = pump_until_summing(SETTLE_WINDOW, |r| r != PRIOR);
            assert!(
                !regressed,
                "an unreadable .ftl entry must KEEP the prior string for the whole settle window \
                 (the bg read_to_string Err arm returns, sending nothing)"
            );
            assert_eq!(
                resolved(),
                PRIOR,
                "the re-read error must leave tr(KEY) on the PRIOR string (keep-prior)"
            );
            assert_eq!(
                swaps, 0,
                "the re-read error sends nothing, so the pump performs zero swaps; got {swaps}"
            );

            // ── Recovery: remove the bad entry and edit the real file. The watcher
            //    is alive (the bad event did not tear it down), so a valid edit
            //    reloads normally — proving the keep-prior was specific, not a dead
            //    watcher. ──
            std::fs::remove_dir(&bad).expect("remove the bad .ftl directory");
            std::fs::write(&app, valid_ftl(RECOVERED)).expect("write recovery .ftl");
            let (recovered, recover_swaps) = pump_until_summing(RECOVER_WINDOW, |r| r == RECOVERED);
            assert!(
                recovered,
                "after removing the unreadable entry, a valid edit must RECOVER to the new string \
                 (the watcher survived the read-error keep-prior)"
            );
            assert_eq!(
                resolved(),
                RECOVERED,
                "recovery must resolve tr(KEY) to the new string"
            );
            assert_eq!(
                recover_swaps, 1,
                "recovery is one normal swap; got {recover_swaps}"
            );
        });
    });
}

/// Module summary — UNTESTABLE-without-fault-injection coverage acknowledgment
/// (an honest non-witness, not a flaky probe). The following `hot_reload.rs`
/// branches are NOT exercised by this file because no portable, deterministic
/// way to reach them exists in an integration test on this platform:
///   * `new_debouncer(..)` init failure → `I18nError::WatcherInit`
///     (hot_reload.rs:182-189): FSEvents/inotify *initialization* cannot be
///     forced to fail in a tempdir; the watch-REGISTER failure arm likewise has
///     no portable trigger (a missing root fails earlier, with
///     `MissingCatalogDir`, which `watch_translator_on_nonexistent_root_*`
///     covers above).
///   * `DebounceEventResult::Err(errors)` callback arm (hot_reload.rs:168-179):
///     the debouncer does not emit `Err` for normal tempdir activity.
///   * `tx.send(ReloadReady)` channel-closed arm (hot_reload.rs:293-295): the
///     `Receiver` lives in a never-torn-down `thread_local!` `PumpEntry` (the
///     debouncer is `Box::leak`'d), so the channel is never dropped in v0.1.
///
/// This is a documentation-only no-op test so the acknowledgment lives in the
/// runnable suite (it always passes).
#[test]
fn untestable_branches_acknowledged() {
    // Intentionally empty — see the doc comment for the C9-3 / C9-9 / C9-14
    // coverage-state acknowledgment.
}
