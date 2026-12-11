//! Phase5.0-i18n · C9 (`.ftl` hot-reload) — editor-save-pattern EXACTLY-ONCE seam (LIVE PATH).
//!
//! Pins CRATES.md Crate-18 test #8's "Same VS Code/vim/BBEdit save patterns": for each editor save
//! pattern, a single logical edit fires the `LocaleService.current` subscriber EXACTLY ONCE and the
//! final resolved translation matches the LAST write — no double-fire, no mid-rename partial-file
//! corruption. The `notify-debouncer-full` 0.7 debouncer (DD2) coalesces the 2-5 raw FSEvents each
//! save pattern produces (within one 100ms window, via inode-tracked file-id machinery) into ONE
//! channel send, which `pump_pending_reloads()` drains into ONE bundle swap + ONE `current.set`.
//!
//! ── RETARGETED off its local oracle onto the LIVE path by p5i18n-14 ─────────────────────────────
//!
//! Authored as a GREEN coverage seam (a `DebounceOracle`/`bare_notify` local model) because the
//! production surface did not exist on `main`. p5i18n-14 landed `crates/openapp-i18n/src/hot_reload.rs`
//! (the `notify-debouncer-full` watch hook + main-thread pump). This file now performs each REAL
//! editor save sequence with `std::fs` ops on a watched `tempfile::TempDir`, drives
//! `pump_pending_reloads()` + `SignalRuntime::flush()`, and reads the spy-`Cell` fire count + the
//! resolved `tr(key)` content back. The OBSERVABLE is identical to the oracle version — a spy-`Cell`
//! fire count of exactly 1 per logical edit and the last-write resolved string.
//!
//! ── Mutation resistance / AP#18 replay (ledger-151 M6 precedent) ───────────────────────────────
//!
//! Reverting C9's debouncer wrap to bare `notify` (M6) makes write-then-rename + truncate-then-write
//! double-fire and exposes the empty O_TRUNC mid-state to the bundle; shrinking the debounce window
//! below the FSEvents coalescing floor (M7) splits the rename pair. Either re-REDs the exactly-once
//! count or the last-write content assertions below. The patterns genuinely emit >1 raw FSEvent (a
//! sibling-create + rename pair, or a truncate empty mid-state + write), so a coalescer that did
//! nothing would be caught by the exactly-once count.
//!
//! ── DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the exactly-once / last-write assertions. ──
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (entry C9 / card p5i18n-14). Run named:
//! `cargo test -p openapp-i18n --test seam_i18n_hot_reload_editor_save_patterns --features hot-reload`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::path::Path;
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
/// The prior (seed) value the bundle holds before the save.
const SEED: &str = "Welcome";
/// The value the LAST write of a save sequence must leave resolved.
const LAST_WRITE: &str = "Bienvenue";

/// How long to keep pumping after a save sequence to let the debouncer's 100ms window + FSEvents
/// delivery settle into exactly one channel send. The exactly-once assertion is what's load-bearing;
/// this window only bounds the WAIT (a generous wall-clock bound that absorbs CPU contention when the
/// full seam suite runs binaries concurrently — it does NOT relax any observable).
const SETTLE_WINDOW: Duration = Duration::from_millis(3000);
/// Polling cadence.
const POLL_STEP: Duration = Duration::from_millis(10);

fn ftl(value: &str) -> String {
    format!("{KEY} = {value}\n")
}

fn resolved() -> String {
    tr(KEY, &TranslationArgs::new()).into_owned()
}

// ── Singleton-worker harness (signals runtime is main-thread-pinned). ──

use openapp_test_worker::on_main;

/// One save pattern, performed with REAL filesystem ops against `target` (the watched
/// `<root>/<locale>/app.ftl`). Each writes `LAST_WRITE`'s `.ftl` content as the final state but via a
/// distinct raw-event SHAPE the debouncer must survive.
fn write_then_rename(target: &Path, content: &str) {
    // VS Code: write a sibling tempfile, then rename it over the target (two events on the watched
    // path: sibling-create attributed via file-id + rename-over).
    let sibling = target.with_extension("ftl.tmp");
    std::fs::write(&sibling, content).expect("write sibling");
    std::fs::rename(&sibling, target).expect("rename over target");
}

fn truncate_then_write(target: &Path, content: &str) {
    // vim `:set nobackup nowritebackup`: O_TRUNC empties the file (an empty mid-state), then writes
    // the new content. `File::create` truncates; the subsequent write provides the final content.
    use std::io::Write as _;
    let mut f = std::fs::File::create(target).expect("truncate-create");
    f.write_all(content.as_bytes())
        .expect("write after truncate");
    f.sync_all().ok();
}

fn atomic_write(target: &Path, content: &str) {
    // BBEdit atomic-via-.swp: write .swp, rename target→backup (path momentarily missing), rename
    // .swp→target (final content), unlink backup.
    let swp = target.with_extension("ftl.swp");
    let backup = target.with_extension("ftl.bak");
    std::fs::write(&swp, content).expect("write swp");
    std::fs::rename(target, &backup).expect("target → backup");
    std::fs::rename(&swp, target).expect("swp → target");
    std::fs::remove_file(&backup).ok();
}

/// Drive one editor-save sequence through the LIVE debouncer → pump → swap → re-fire path, returning
/// `(fire_delta, resolved_after)`: how many times the spy effect fired across the save (must be 1)
/// and the resolved translation after settling (must be the last write).
fn run_save_pattern<F>(label: &str, save: F) -> (u32, String)
where
    F: Fn(&Path, &str),
{
    let temp = TempDir::new().expect("tempdir");
    let root = temp.path().to_path_buf();
    let locale = Locale::EN_US;
    let locale_dir = root.join(locale.as_bcp47());
    std::fs::create_dir_all(&locale_dir).expect("mkdir locale dir");
    let target = locale_dir.join("app.ftl");
    std::fs::write(&target, ftl(SEED)).expect("write seed .ftl");

    let service: LocaleService = install_locale_service(locale.clone());
    watch_bundles(std::slice::from_ref(&locale), &root, &[], &service)
        .unwrap_or_else(|e| panic!("{label}: watch_bundles: {e}"));

    // Spy effect on the production `LocaleService.current` signal.
    let fires: Rc<Cell<u32>> = Rc::new(Cell::new(0));
    let fires_eff = Rc::clone(&fires);
    let current = service.strings_locale_signal();
    let _eff = guarded_effect(move || {
        let _ = current.get();
        fires_eff.set(fires_eff.get() + 1);
    });
    SignalRuntime::flush();
    assert_eq!(
        fires.get(),
        1,
        "{label}: fixture — the spy effect fires once at registration"
    );
    assert_eq!(
        resolved(),
        SEED,
        "{label}: fixture — the installed translator resolves the seed before the edit"
    );
    let fires_before = fires.get();

    // Perform the editor save with real fs ops, then pump+flush until the new string lands, then keep
    // settling so any spurious extra fire (a non-coalesced second event) would be observed.
    save(&target, &ftl(LAST_WRITE));

    let started = Instant::now();
    let deadline = started + SETTLE_WINDOW;
    let mut landed = false;
    loop {
        let _ = pump_pending_reloads();
        SignalRuntime::flush();
        if !landed && resolved() == LAST_WRITE {
            landed = true;
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(POLL_STEP);
    }
    assert!(
        landed,
        "{label}: the save must reload to the last write within the settle window"
    );

    (fires.get() - fires_before, resolved())
}

#[test]
#[serial(i18n_hot_reload)]
fn write_then_rename_fires_exactly_once_with_last_write() {
    on_main(|| {
        SignalScope::new().run(|| {
            let (delta, resolved_after) = run_save_pattern("write-then-rename", write_then_rename);
            assert_eq!(
                delta, 1,
                "VS Code write-then-rename must re-fire the subscriber EXACTLY once (the 100ms \
                 debouncer coalesces the sibling-create + rename events into one logical edit); \
                 got {delta}"
            );
            assert_eq!(
                resolved_after, LAST_WRITE,
                "after the save the resolved translation must equal the LAST write; got \
                 {resolved_after:?}"
            );
        });
    });
}

#[test]
#[serial(i18n_hot_reload)]
fn truncate_then_write_fires_exactly_once_never_on_empty_mid_state() {
    on_main(|| {
        SignalScope::new().run(|| {
            let (delta, resolved_after) =
                run_save_pattern("truncate-then-write", truncate_then_write);
            assert_eq!(
                delta, 1,
                "vim truncate-then-write must re-fire the subscriber exactly once (no spurious \
                 empty-file mid-state fire); got {delta}"
            );
            assert_eq!(
                resolved_after, LAST_WRITE,
                "the resolved translation must be the post-write content, NOT an empty/partial \
                 mid-state read; got {resolved_after:?}"
            );
            assert_ne!(
                resolved_after, "",
                "the debouncer + keep-prior path must never let the O_TRUNC empty mid-state reach \
                 the bundle (corruption trap)"
            );
        });
    });
}

#[test]
#[serial(i18n_hot_reload)]
fn atomic_write_fires_exactly_once_with_final_content_not_partial() {
    on_main(|| {
        SignalScope::new().run(|| {
            let (delta, resolved_after) = run_save_pattern("atomic-write", atomic_write);
            assert_eq!(
                delta, 1,
                "BBEdit atomic-via-.swp must re-fire the subscriber exactly once (the debouncer's \
                 file-id tracking coalesces the rename pair + unlink into one logical edit); \
                 got {delta}"
            );
            assert_eq!(
                resolved_after, LAST_WRITE,
                "the resolved translation must equal the LAST write (the swp→target content), never \
                 the transient missing/partial mid-state; got {resolved_after:?}"
            );
        });
    });
}

/// Cross-pattern guard — every pattern lands on the SAME last write, distinct from the seed, with
/// exactly one re-fire.
#[test]
#[serial(i18n_hot_reload)]
fn all_three_patterns_converge_on_the_last_write_distinct_from_seed() {
    on_main(|| {
        SignalScope::new().run(|| {
            assert_ne!(
                SEED, LAST_WRITE,
                "fixture: the seed and the last write must differ, or 'resolved == LAST_WRITE' is \
                 vacuous"
            );
            for (label, save) in [
                ("write-then-rename", write_then_rename as fn(&Path, &str)),
                (
                    "truncate-then-write",
                    truncate_then_write as fn(&Path, &str),
                ),
                ("atomic-write", atomic_write as fn(&Path, &str)),
            ] {
                let (delta, resolved_after) = run_save_pattern(label, save);
                assert_eq!(delta, 1, "{label}: must re-fire exactly once; got {delta}");
                assert_eq!(
                    resolved_after, LAST_WRITE,
                    "{label}: must resolve to the last write; got {resolved_after:?}"
                );
                assert_ne!(
                    resolved_after, SEED,
                    "{label}: must NOT remain on the seed (the reload must take effect)"
                );
            }
        });
    });
}
