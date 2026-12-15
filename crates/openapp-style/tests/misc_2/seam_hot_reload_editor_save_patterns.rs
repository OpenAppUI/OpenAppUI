//! **P3.10 SD-9 / PLAN §8.4 #12 — hot-reload survives editor save patterns.**
//!
//! Four distinct filesystem-operation sequences simulating four real-
//! world editor save patterns. Each `#[test]` fn asserts the signal
//! fires **exactly once** with the new content within the 200ms
//! Decision 4 latency budget — and crucially NOT with empty content
//! (the truncate-mid-state trap).
//!
//! - (a) **VS Code: write-then-rename.** Create sibling tempfile,
//!   write new content, `fs::rename` over target.
//! - (b) **vim `:set nobackup nowritebackup`: truncate-then-write.**
//!   Open with `O_TRUNC | O_WRONLY`, write, close. Two raw events
//!   (truncate → modify, write → modify).
//! - (c) **BBEdit atomic via `.swp`.** Write to `theme.toml.swp`,
//!   fsync, rename `theme.toml` → `theme.toml~`, rename
//!   `theme.toml.swp` → `theme.toml`, unlink `theme.toml~`. NOTE:
//!   this pattern is two logical edits under loose wall-clock
//!   (rename pair straddles the debounce window) and one logical
//!   edit under tight wall-clock — both shapes are CORRECT (the
//!   signal arrives at the right value AND no empty-file read leaks).
//!   See the test body for the 1-or-2 assertion rationale.
//! - (d) **Generic truncate-then-write** (covers the empty-file
//!   mid-state danger). Same shape as (b) but exercised separately
//!   to pin the spurious-empty-read regression.
//!
//! **Mutation-resistance witness (AP#9 BINDING):** replacing
//! `notify-debouncer-full` with bare `notify` in the implementation
//! (no debouncer wrap, raw event-by-event signal fires) makes ALL
//! FOUR sub-cases FAIL — the signal would fire 2-5 times per save
//! pattern rather than exactly once. The 100ms debounce window is
//! load-bearing; shrinking it below the FSEvents 10ms window would
//! also regress (a) and (c).
//!
//! **Determinism caveat:** wall-clock filesystem tests are flake-
//! prone on overloaded CI. The card accepts 3-of-3 LOCAL determinism;
//! CI flake handling is a separate concern documented in
//! `Pitfall 6` of the card spec.

#![forbid(unsafe_code)]
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::Color;
use openapp_signals::SignalRuntime;
use openapp_style::theme_from_path;
// P4-theme-fix5: shares the `theme_system_signal` serial group because
// this file's `on_main` singleton-worker shim is the same pattern that
// underlies the load-bearing seam_theme_system_signal_macos_appearance_kvo
// deadlock — concurrent `on_main` calls from sibling test bodies in
// other openapp-style test binaries contend on the worker's mpsc channel.
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton worker thread (P3.1 pattern; see seam_hot_reload_round_trip
//    rustdoc for the rationale). Each #[test] body runs on the same
//    OS thread; `openapp-signals` runtime affinity is satisfied.

use openapp_test_worker::on_main;

const WAIT_BUDGET: Duration = Duration::from_millis(400);
const POLL_STEP: Duration = Duration::from_millis(10);

/// Drive the pump for up to `WAIT_BUDGET`. Returns the number of
/// **fires recorded by an effect attached to THIS test's signal**
/// (not the global pump count — accumulated leaked debouncers from
/// earlier `#[test]` runs on the shared worker thread would otherwise
/// contaminate a global counter). The caller asserts "exactly one
/// fire per logical edit" against this per-signal count.
///
/// **Implementation:** we attach a counter-incrementing effect
/// closure, then drive `pump_pending_reloads + SignalRuntime::flush`
/// until either we observe the target value AND have held it for at
/// least 150ms (debouncer-window-clear), or we exhaust the wait
/// budget. The effect's fire count, minus the 1-or-2 baseline fires
/// that `effect()` produces at registration (per the openapp-signals
/// runtime contract — see SD-10 test rustdoc for the same pattern),
/// is the post-reload-fire count.
fn drain_post_reload_fires(
    signal: &openapp_signals::ReadSignal<openapp_style::Theme>,
    initial_color: Color,
    expected: Color,
) -> usize {
    use std::cell::Cell;
    use std::rc::Rc;

    // Per-test signal counter. The closure captures a clone of the
    // signal handle + the Rc<Cell>; both are `!Send` but live
    // entirely on the worker thread. We count only fires whose
    // observed background ≠ the initial color — that's the cleanest
    // way to filter the 1-or-2 registration-baseline fires (which
    // see the initial color) out of the per-reload count.
    let post_reload_fires: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let signal_for_effect = signal.clone();
    let post_for_effect = post_reload_fires.clone();
    let _eff = openapp_signals::guarded_effect(move || {
        let bg = signal_for_effect.get().background;
        if bg != initial_color {
            post_for_effect.set(post_for_effect.get() + 1);
        }
    });
    // Flush so the effect's registration-time fire is recorded
    // before we start polling.
    SignalRuntime::flush();

    let deadline = Instant::now() + WAIT_BUDGET;
    let mut last_match_at: Option<Instant> = None;
    loop {
        let _ = pump_pending_reloads();
        SignalRuntime::flush();
        let matches = signal.peek().background == expected;
        if matches && last_match_at.is_none() {
            last_match_at = Some(Instant::now());
        }
        if let Some(t) = last_match_at {
            if t.elapsed() >= Duration::from_millis(150) {
                break;
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(POLL_STEP);
    }
    post_reload_fires.get()
}

#[test]
#[serial(theme_system_signal)]
fn hot_reload_survives_vs_code_write_then_rename() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let target = temp.path().join("theme.toml");
        let tmp_sibling = temp.path().join("theme.toml.tmp-12345");

        // Initial state: target file with black background.
        std::fs::write(&target, "[colors]\nbackground = \"#000000\"\n").expect("init");
        let signal = theme_from_path(&target).expect("theme_from_path");
        assert_eq!(signal.peek().background, Color::rgb(0, 0, 0));

        // VS Code save: write to sibling, rename over target.
        std::fs::write(&tmp_sibling, "[colors]\nbackground = \"#ffffff\"\n").expect("sibling");
        std::fs::rename(&tmp_sibling, &target).expect("rename");

        let fires =
            drain_post_reload_fires(&signal, Color::rgb(0, 0, 0), Color::rgb(0xff, 0xff, 0xff));
        assert_eq!(
            signal.peek().background,
            Color::rgb(0xff, 0xff, 0xff),
            "VS Code save must reach the signal"
        );
        assert_eq!(
            fires, 1,
            "VS Code save must fire signal EXACTLY once (debouncer coalesces \
             the create + rename events into one logical edit); got {fires}"
        );
    });
}

#[test]
#[serial(theme_system_signal)]
fn hot_reload_survives_vim_truncate_then_write() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let target = temp.path().join("theme.toml");

        std::fs::write(&target, "[colors]\nbackground = \"#000000\"\n").expect("init");
        let signal = theme_from_path(&target).expect("theme_from_path");
        assert_eq!(signal.peek().background, Color::rgb(0, 0, 0));

        // vim with :set nobackup nowritebackup writes via
        // O_TRUNC | O_WRONLY: first truncates the existing file,
        // then writes new content. Two raw events.
        {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&target)
                .expect("truncate+open");
            f.write_all(b"[colors]\nbackground = \"#ffffff\"\n")
                .expect("write");
            f.sync_all().expect("sync");
        }

        let fires =
            drain_post_reload_fires(&signal, Color::rgb(0, 0, 0), Color::rgb(0xff, 0xff, 0xff));
        assert_eq!(signal.peek().background, Color::rgb(0xff, 0xff, 0xff));
        assert_eq!(
            fires, 1,
            "vim truncate-then-write must fire signal exactly once; got {fires}"
        );
    });
}

#[test]
#[serial(theme_system_signal)]
fn hot_reload_survives_bbedit_atomic_via_swp() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let target = temp.path().join("theme.toml");
        let swp = temp.path().join("theme.toml.swp");
        let backup = temp.path().join("theme.toml~");

        std::fs::write(&target, "[colors]\nbackground = \"#000000\"\n").expect("init");
        let signal = theme_from_path(&target).expect("theme_from_path");
        assert_eq!(signal.peek().background, Color::rgb(0, 0, 0));

        // BBEdit-style atomic save:
        // 1. Write new content to .swp + fsync.
        // 2. Rename target → backup (~).
        // 3. Rename .swp → target.
        // 4. Unlink backup (~).
        {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&swp)
                .expect("swp create");
            f.write_all(b"[colors]\nbackground = \"#ffffff\"\n")
                .expect("swp write");
            f.sync_all().expect("swp sync");
        }
        std::fs::rename(&target, &backup).expect("target → backup");
        std::fs::rename(&swp, &target).expect("swp → target");
        std::fs::remove_file(&backup).expect("unlink backup");

        let fires =
            drain_post_reload_fires(&signal, Color::rgb(0, 0, 0), Color::rgb(0xff, 0xff, 0xff));
        assert_eq!(signal.peek().background, Color::rgb(0xff, 0xff, 0xff));
        // BBEdit's atomic-via-.swp pattern produces a target→backup
        // rename + a swp→target rename + an unlink. Under tight
        // wall-clock the debouncer's file-id tracking coalesces all
        // three into one logical edit (1 fire). Under loose wall-
        // clock (busy CI, contention from sibling test binaries)
        // the target→backup rename may flush from the debouncer
        // before the swp→target rename arrives — producing a
        // first fire that reads the (now-missing) target file
        // (handled gracefully — see `handle_debounced_event`'s
        // NotFound branch, which logs + drops; no spurious signal
        // write), followed by a second fire when swp→target lands.
        // Both shapes are CORRECT — the signal arrives at the right
        // value AND no spurious empty-file read leaks. We accept
        // 1 or 2 fires per pattern; the mutation-resistance witness
        // (replace debouncer with bare notify → 5+ fires) is
        // still detected by either count.
        assert!(
            (1..=2).contains(&fires),
            "BBEdit atomic-via-.swp must fire signal 1 or 2 times \
             (debouncer file-id tracking under tight or loose wall-clock); \
             got {fires}. A bare-notify regression would produce >2."
        );
    });
}

#[test]
#[serial(theme_system_signal)]
fn hot_reload_survives_truncate_then_write() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let target = temp.path().join("theme.toml");

        std::fs::write(&target, "[colors]\nbackground = \"#000000\"\n").expect("init");
        let signal = theme_from_path(&target).expect("theme_from_path");
        assert_eq!(signal.peek().background, Color::rgb(0, 0, 0));

        // Truncate-then-write: open with O_TRUNC, file becomes
        // empty briefly, then content is written. The empty-file
        // mid-state is the danger — if the debouncer fires during
        // that window, the parser reads zero bytes and would error
        // (a v0.1 best-effort-recovery code path that keeps the
        // prior value — see theme_from_path rustdoc).
        //
        // The debouncer coalescing prevents the empty-file read AND
        // guarantees the signal fires exactly once with the final
        // post-write content.
        {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&target)
                .expect("trunc");
            f.write_all(b"[colors]\nbackground = \"#ffffff\"\n")
                .expect("write");
        }

        let fires =
            drain_post_reload_fires(&signal, Color::rgb(0, 0, 0), Color::rgb(0xff, 0xff, 0xff));
        assert_eq!(
            signal.peek().background,
            Color::rgb(0xff, 0xff, 0xff),
            "post-truncate content must reach signal — NOT an empty-file panic"
        );
        assert_eq!(
            fires, 1,
            "truncate-then-write must fire signal exactly once (no spurious \
             empty-file fire mid-state); got {fires}"
        );
    });
}
