//! §17 CONFORMANCE — the `.ftl` hot-reload pipeline (ARCHITECTURE.md §17 line
//! 6680 "Internationalization & BiDi"; I18N.md §9 "Hot Reload of Translations"
//! lines 241–252; CRATES.md Crate-18 :3273 test #8; the production module
//! `crates/openapp-i18n/src/hot_reload.rs`, entry C9 / card p5i18n-14).
//!
//! This file is the SPEC-REFERENCE proof of the hot-reload CONTRACTS that the
//! three live-path seam binaries
//! (`seam_i18n_hot_reload_round_trip_under_200ms.rs`,
//! `seam_i18n_hot_reload_editor_save_patterns.rs`,
//! `seam_i18n_hot_reload_invalid_ftl_keeps_prior_bundle.rs`) do NOT assert
//! distinctly:
//!
//!   * **C9-17** — `pump_pending_reloads()` is `#[must_use]` and RETURNS the
//!     total number of successful bundle-swaps (the seam files discard the
//!     return with `let _ = …`). One logical edit → exactly 1; an empty channel
//!     → 0.
//!   * **C9-20** — `watch_bundles(locales, ftl_dir, current)` is a single-root
//!     convenience that delegates to `watch_translator(locales, &[ftl_dir],
//!     current)` — same observable reload behavior, same error surface.
//!   * **C9-8** — the debouncer callback only reloads when a debounced event
//!     touched a `.ftl` file; unrelated non-`.ftl` churn under the watched root
//!     triggers no reload (return count stays 0 / no re-fire).
//!   * **C9-7 (Recursive corollary)** — the watch is registered
//!     `RecursiveMode::Recursive`, so an edit to `<root>/<locale>/app.ftl` in a
//!     nested per-locale subdir reloads (a `NonRecursive` regression would never
//!     fire).
//!
//! Every test GREEN-asserts the documented contract THROUGH THE PUBLIC SURFACE
//! (`watch_translator` / `watch_bundles` / `pump_pending_reloads` / the
//! production `tr(key)` read / the `LocaleService.current` spy effect), reading
//! the exact returned count / exact resolved string / exact spy fire-count, per
//! the openapp-model "assert the behavioral consequence" idiom. It does NOT
//! duplicate the round-trip-200ms, editor-save, or invalid-keep-prior assertions
//! already GREEN in the three seam files.
//!
//! This module TOUCHES the openapp-signals runtime (it installs a
//! `LocaleService` + drives the pump), which is main-thread-pinned
//! (`assert_main_thread` on every signal op + `cargo test` spawns a fresh OS
//! thread per `#[test]`), so every test body funnels through the singleton
//! `on_main()` worker (the canonical pattern copied verbatim from
//! `spec_p5i18n_locale_service_signal_switch.rs:142-198`), and each test calls
//! `__reset_current_locale_signal_for_test()` first so it never reads a handle
//! whose owning `SignalScope` was already dropped.
//!
//! Run named:
//! `cargo test -p openapp-i18n --test conf_s17_hot_reload --features hot-reload`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_geo::Locale;
use openapp_i18n::{
    install_locale_service, tr, watch_bundles, watch_translator, LocaleService, TranslationArgs,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};
use serial_test::serial;
use tempfile::TempDir;

/// The translation key under test (present before AND after every edit).
const KEY: &str = "save-button";
/// The seeded value the bundle resolves before any edit.
const SEED: &str = "Save";
/// The value the edit writes; `tr(KEY)` must resolve it after the reload.
const EDITED: &str = "Store";

/// Generous wall-clock window to let a write's FSEvents + the 100ms debounce
/// settle into one channel send. The LOAD-BEARING assertions are the exact
/// returned count / exact resolved string; this only bounds the WAIT (it does
/// not relax any observable). Sized to absorb CPU contention when the full seam
/// suite runs binaries concurrently.
const SETTLE_WINDOW: Duration = Duration::from_millis(3000);
/// Short window used to confirm a NEGATIVE (no-reload) outcome — long enough
/// that a (wrongly) fired reload would have landed.
const NO_RELOAD_WINDOW: Duration = Duration::from_millis(800);
/// Polling cadence inside the pump loops.
const POLL_STEP: Duration = Duration::from_millis(10);

fn ftl(value: &str) -> String {
    format!("{KEY} = {value}\n")
}

fn resolved() -> String {
    tr(KEY, &TranslationArgs::new()).into_owned()
}

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime — the canonical
// singleton-worker pattern (the signals runtime is main-thread-pinned, and
// `cargo test` spawns a fresh OS thread per `#[test]`, so all bodies funnel
// through one worker thread). Copied verbatim from
// `spec_p5i18n_locale_service_signal_switch.rs:142-198`. HARNESS-thread detail
// only — it changes nothing about what the assertions observe.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// A watched-translator fixture over a tempdir: a single `<root>/<locale>/app.ftl`
/// seeded with `SEED`, installed via `watch_bundles`. Returns the target path +
/// the service so the test can edit + read the spy.
struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    target: PathBuf,
    service: LocaleService,
}

/// Install a watched fixture. `via_translator` chooses the entry point:
/// `false` → `watch_bundles(locales, root, current)`,
/// `true`  → `watch_translator(locales, &[root], current)`.
/// The two MUST be observationally identical (C9-20).
fn install_fixture(via_translator: bool) -> Fixture {
    let temp = TempDir::new().expect("tempdir");
    let root = temp.path().to_path_buf();
    let locale = Locale::EN_US;
    let locale_dir = root.join(locale.as_bcp47());
    std::fs::create_dir_all(&locale_dir).expect("mkdir locale dir");
    let target = locale_dir.join("app.ftl");
    std::fs::write(&target, ftl(SEED)).expect("write seed .ftl");

    let service: LocaleService = install_locale_service(locale.clone());
    if via_translator {
        watch_translator(
            std::slice::from_ref(&locale),
            std::slice::from_ref(&root),
            &[],
            &service,
        )
        .expect("watch_translator on a valid initial .ftl");
    } else {
        watch_bundles(std::slice::from_ref(&locale), &root, &[], &service)
            .expect("watch_bundles on a valid initial .ftl");
    }
    Fixture {
        _temp: temp,
        root,
        target,
        service,
    }
}

/// Pump+flush until `predicate(resolved())` holds or the window elapses,
/// SUMMING the per-call swap counts the pump returns. Returns
/// `(held, total_swaps)`. Always runs the full window so a spurious extra swap
/// would be counted.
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

/// Drain FS-watcher events left over from fixture setup before a NEGATIVE
/// assertion. The seed `.ftl` write + tempdir/dir-create FSEvents can linger in
/// the debouncer window and, under CPU load, coalesce with the test's own write
/// into one batch the `touched_ftl` filter passes — a spurious swap that
/// false-REDs a "no reload in this window" test. Pumping a full settle window
/// here (discarding the count) flushes that backlog so the subsequent negative
/// assertion observes ONLY the test's deliberate write. HARNESS timing only — it
/// relaxes no observable.
fn drain_settle() {
    let _ = pump_until_summing(SETTLE_WINDOW, |_| false);
}

/// DOC: I18N.md §9:241-250 + CRATES.md:3273 test #8 + hot_reload.rs:330-332,344-345
/// (`#[must_use] pub fn pump_pending_reloads() -> usize` returns "the total number
/// of successful bundle-swaps performed — exactly one per logical edit"; `total +=
/// 1` only on the Ok arm, hot_reload.rs:367). One valid `.ftl` edit → the count
/// SUMMED across the pump loop is exactly 1, and `tr(KEY)` resolves the edited
/// string.
///
/// This pins C9-17, which the three seam files DISCARD (`let _ =
/// pump_pending_reloads()`). A maker who moved `total += 1` outside the Ok arm
/// (counting drained `ReloadReady`s rather than successful swaps) would report a
/// different count and fail here.
#[test]
#[serial(i18n_hot_reload)]
fn pump_returns_swap_count_one_for_a_single_logical_edit() {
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
            let fx = install_fixture(false);
            assert_eq!(
                resolved(),
                SEED,
                "fixture: the installed watched translator resolves the seed before the edit"
            );

            // One logical edit.
            std::fs::write(&fx.target, ftl(EDITED)).expect("write edited .ftl");
            let (landed, swaps) = pump_until_summing(SETTLE_WINDOW, |r| r == EDITED);

            assert!(
                landed,
                "the edit must reload to the edited string within the settle window"
            );
            assert_eq!(
                resolved(),
                EDITED,
                "after the reload, tr(KEY) resolves the edited string from the swapped bundle"
            );
            // The headline C9-17 assertion: exactly ONE successful swap for one
            // logical edit (the debouncer coalesces the raw FSEvents into one send;
            // the pump performs one swap and returns 1).
            assert_eq!(
                swaps, 1,
                "pump_pending_reloads() must return exactly 1 successful swap for one logical \
                 edit (total += 1 only on the Ok arm). Got {swaps}: a count != 1 means the \
                 return value is not the successful-swap tally the contract specifies"
            );
        });
    });
}

/// DOC: hot_reload.rs:344-385 (`pump_pending_reloads` drains every receiver; the
/// `while entry.rx.try_recv().is_ok()` loop performs no swap on an empty channel,
/// `total` stays 0). With NOTHING written since the install, the pump returns 0.
///
/// Pins the "empty/no-pending channel → 0" half of C9-17 that no seam asserts.
#[test]
#[serial(i18n_hot_reload)]
fn pump_returns_zero_when_no_reload_is_pending() {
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
            let _fx = install_fixture(false);
            // No `.ftl` was written after the install — the channel is empty.
            // (The initial install does NOT enqueue a ReloadReady; it installs the
            // seed translator synchronously, hot_reload.rs:141.)
            let swaps = pump_pending_reloads();
            assert_eq!(
                swaps, 0,
                "with no pending reload (nothing written since install) the pump must drain \
                 nothing and return 0; got {swaps}"
            );
            // The seed is still the resolved string (no spurious swap occurred).
            assert_eq!(
                resolved(),
                SEED,
                "an empty-channel pump must not change the resolved translation"
            );
        });
    });
}

/// DOC: hot_reload.rs:217-230 (`watch_bundles(locales, ftl_dir, current)` ->
/// `watch_translator(locales, &[ftl_dir.as_ref().to_path_buf()], current)`) +
/// CRATES.md:3170 (`from_bundles` mirrors `from_roots`). Driving the SAME edit
/// through `watch_bundles(.., root, ..)` and through
/// `watch_translator(.., &[root], ..)` yields the IDENTICAL observable reload:
/// both resolve `SEED` initially, reload to `EDITED`, and report exactly 1 swap.
///
/// Pins C9-20 (the single-root delegation contract), which no seam asserts as a
/// distinct contract (the seams use only `watch_bundles`).
#[test]
#[serial(i18n_hot_reload)]
fn watch_bundles_single_root_is_equivalent_to_watch_translator() {
    // ── via watch_bundles ──
    let bundles_result = {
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
                let fx = install_fixture(false);
                assert_eq!(resolved(), SEED, "watch_bundles: seed resolves pre-edit");
                std::fs::write(&fx.target, ftl(EDITED)).expect("write edited .ftl");
                let (landed, swaps) = pump_until_summing(SETTLE_WINDOW, |r| r == EDITED);
                (landed, swaps, resolved())
            })
        })
    };

    // ── via watch_translator(&[root]) ──
    let translator_result = {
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
                let fx = install_fixture(true);
                assert_eq!(resolved(), SEED, "watch_translator: seed resolves pre-edit");
                std::fs::write(&fx.target, ftl(EDITED)).expect("write edited .ftl");
                let (landed, swaps) = pump_until_summing(SETTLE_WINDOW, |r| r == EDITED);
                (landed, swaps, resolved())
            })
        })
    };

    // Both entry points must converge identically: landed, exactly one swap,
    // resolved == EDITED.
    assert_eq!(
        bundles_result, translator_result,
        "watch_bundles(locales, root, current) must be observationally identical to \
         watch_translator(locales, &[root], current): same converged flag, same swap count, \
         same resolved string. watch_bundles={bundles_result:?} watch_translator={translator_result:?}"
    );
    let (landed, swaps, resolved_after) = bundles_result;
    assert!(
        landed,
        "single-root delegation must reload to the edited string"
    );
    assert_eq!(
        swaps, 1,
        "single-root delegation must perform exactly one swap"
    );
    assert_eq!(
        resolved_after, EDITED,
        "single-root delegation must resolve the edited string"
    );
}

/// DOC: hot_reload.rs:159-165 (`touched_ftl = events … any(ext == "ftl"); if
/// !touched_ftl { return; }`). Writing a NON-`.ftl` file under the watched root
/// triggers NO reload: the pump returns 0, the resolved string stays on the seed,
/// and the `LocaleService.current` spy effect does not re-fire.
///
/// Pins C9-8 (the touched-`.ftl` filter), an uncovered branch. The assertion is
/// the AGGREGATE swap count over a settle window (a `.ftl`-extension regression
/// that reloaded on any churn would increment it).
#[test]
#[serial(i18n_hot_reload)]
fn non_ftl_churn_under_root_triggers_no_reload() {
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
            let fx = install_fixture(false);

            // Settle the watcher BEFORE registering the spy: flush any setup
            // churn (the seed .ftl write + tempdir/dir-create FSEvents) that could
            // otherwise coalesce with the non-.ftl write below into a spurious
            // swap under load. Draining pre-spy keeps the fires baseline clean.
            drain_settle();

            // Spy effect: a reload would re-fire LocaleService.current.
            let fires: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let fires_eff = Rc::clone(&fires);
            let current = fx.service.strings_locale_signal();
            let _eff = guarded_effect(move || {
                let _ = current.get();
                fires_eff.set(fires_eff.get() + 1);
            });
            SignalRuntime::flush();
            assert_eq!(fires.get(), 1, "fixture: spy fired once at registration");
            let fires_before = fires.get();

            // Churn a NON-.ftl file under the watched locale dir.
            let non_ftl = fx.root.join(Locale::EN_US.as_bcp47()).join("notes.txt");
            std::fs::write(&non_ftl, "this is not a fluent file\n").expect("write non-.ftl");

            // Pump for a window long enough that a (wrongly) reload would have landed.
            let (_unused, swaps) = pump_until_summing(NO_RELOAD_WINDOW, |_| false);

            assert_eq!(
                swaps, 0,
                "a non-.ftl write under the watched root must trigger NO reload (the touched_ftl \
                 filter returns early); the pump performed {swaps} swaps"
            );
            assert_eq!(
                resolved(),
                SEED,
                "a non-.ftl write must leave tr(KEY) on the seed (no bundle swap)"
            );
            assert_eq!(
                fires.get(),
                fires_before,
                "a non-.ftl write must NOT re-fire LocaleService.current — the spy Cell is unchanged"
            );
        });
    });
}

/// DOC: hot_reload.rs:193-199 (the watch is registered with
/// `notify::RecursiveMode::Recursive`; Step 5 comment lines 191-192: "the i18n
/// root is a directory tree of per-locale subdirs, UNLIKE style's single-file
/// watch"). An edit to `<root>/<locale>/app.ftl` — a file in a per-locale SUBDIR
/// of the watched root, NOT the root itself — reloads. A `NonRecursive`
/// regression would never deliver this nested event.
///
/// Pins the Recursive corollary of C9-7 explicitly (the seam fixtures place the
/// `.ftl` under `<root>/<locale>/` too, so they would catch a NonRecursive
/// regression only incidentally; this asserts it directly via the swap count).
#[test]
#[serial(i18n_hot_reload)]
fn recursive_watch_reloads_an_edit_in_a_nested_locale_subdir() {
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
            // The target lives at <root>/en-US/app.ftl — one directory level BELOW
            // the watched root, so only a Recursive watch delivers its events.
            let fx = install_fixture(false);
            assert_eq!(
                fx.target
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str()),
                Some("en-US"),
                "fixture: the .ftl lives in a per-locale subdir of the watched root (nested)"
            );

            std::fs::write(&fx.target, ftl(EDITED)).expect("write edited nested .ftl");
            let (landed, swaps) = pump_until_summing(SETTLE_WINDOW, |r| r == EDITED);

            assert!(
                landed,
                "a Recursive watch must deliver the nested-subdir edit; it never reloaded \
                 (a NonRecursive watch on the root would miss <root>/<locale>/app.ftl)"
            );
            assert_eq!(
                swaps, 1,
                "the nested-subdir edit reloads exactly once under the Recursive watch; got {swaps}"
            );
            assert_eq!(
                resolved(),
                EDITED,
                "the nested edit resolves the edited string"
            );
        });
    });
}
