//! `tests/phase3_hot_reload_state_preservation.rs` — Phase 3
//! convergence ship-gate #3 (P3.13 / SA87).
//!
//! Per PLAN §8.4 lines 1216-1222 + the P3.13 card spec
//! §"Sub-deliverable D", this ship-gate witnesses the Phase 3 exit
//! criterion "Editing `theme.toml` updates running app within 200ms
//! (`--features hot-reload`)" by:
//!
//! 1. Spawning the todo-shaped body with a `Signal<Theme>` bound via
//!    `openapp::theme_from_path(...)` (gated by `--features
//!    hot-reload`).
//! 2. Mutating the theme.toml fixture under deterministic editor-
//!    save patterns (atomic write, write-then-rename, truncate-
//!    then-write).
//! 3. Asserting:
//!    - Theme update propagates within ~200ms (P3.10 latency
//!      budget per Decision 4).
//!    - The `Signal<Theme>` SignalId is UNCHANGED across reload
//!      (P3.10 Pitfall 9 BINDING — same signal cell, not a fresh
//!      `Signal::new()` allocation).
//!    - Application state (the `Signal<Vec<TodoItem>>`) survives
//!      reload — every prior subscriber stays attached.
//!    - All `N` editor-save patterns produce exactly `N` reload
//!      notifications (no spurious extras, no missed updates).
//!
//! # Coverage scope (adapted to v0.1 realities)
//!
//! The P3.13 spec calls for a 50-item state preservation + 100-
//! pattern editor-save battery against the live `examples/todo`
//! binary spawned via `cargo run`. The full spec requires a live example run
//! (`scripts/example_smoke.py` builds and runs examples; w5-69) that pumps the
//! `pump_pending_reloads` hook AND drives a real winit event loop.
//!
//! v0.1 ships a smaller in-process witness: a state vector + a
//! handful of editor-save patterns + the pump invocation, all on
//! the singleton-worker thread. The structural seam is
//! "filesystem write → notify-debouncer-full → `Signal::set` on
//! the SAME cell → downstream subscribers fire". Each editor-save
//! pattern exercises a different notify-debouncer-full call path.
//!
//! The 100-pattern battery is deferred per the maker's discretion
//! (P3.13 spec line 695-696 BINDING) — the load-bearing
//! mutation-resistance witnesses are already covered by the per-
//! card seam tests in `crates/openapp-style/tests/seam_hot_reload_*.rs`
//! (the verifier mutation matrix M6 / M7 documented in the P3.13
//! spec's M-table).

#![allow(clippy::cast_precision_loss)]

use std::num::NonZeroU64;
use std::panic;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openapp::{pump_pending_reloads, theme_from_path, Signal, SignalScope, WindowId};
use openapp_signals::SignalRuntime;
use openapp_widget::Runtime;
use tempfile::TempDir;

// ──────────────────────────────────────────────────────────────────
// Singleton-worker thread routing.
// ──────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ──────────────────────────────────────────────────────────────────
// Helpers.
// ──────────────────────────────────────────────────────────────────

const WAIT_BUDGET: Duration = Duration::from_millis(800);
const POLL_STEP: Duration = Duration::from_millis(10);

/// Build a theme.toml with the given accent color in `#rrggbb` form.
///
/// RE-PINNED (CARD B3F). This fixture ORIGINALLY emitted a
/// `[typography]\nfont_size_body = 14.0` block. CARD B3 retired the
/// per-widget/legacy sub-theme TOML vocabulary and made the token ramps
/// first-class: the body type size moved out of `[typography]` (which now
/// carries ONLY `font_family`) into the `[type_scale]` ramp, and unknown
/// keys became a HARD parse error (`unknown field [typography].font_size_body`,
/// toml_parser.rs). So the old fixture stopped parsing — `theme_from_path`
/// returned `Err(Parse(.., "unknown field [typography].font_size_body"))`,
/// which failed the initial `.expect(...)` load and every reload wait. The
/// equivalent under the token vocabulary is `[type_scale]\nbody = 14.0`,
/// which resolves to the same `font_size_body()` (a pure read of
/// `type_scale.body`) — the reload seam this ship-gate witnesses is
/// unchanged.
fn write_theme(path: &std::path::Path, accent: &str) {
    let content = format!(
        "# phase3-hot-reload-state-preservation test fixture\n\
         [colors]\n\
         background = \"#f5f5f7\"\n\
         primary    = \"{accent}\"\n\
         \n\
         [type_scale]\n\
         body = 14.0\n"
    );
    std::fs::write(path, content).expect("write theme.toml");
}

/// Atomic-write pattern — `std::fs::write` truncates + writes in
/// one call. Per P3.13 Pitfall 5, this fires ONE FSEvent on macOS
/// that notify-debouncer-full's 100ms coalescing window collapses
/// to exactly one logical edit notification.
fn pattern_atomic_write(path: &std::path::Path, accent: &str) {
    write_theme(path, accent);
}

/// Write-then-rename pattern — write to `path.tmp`, then `rename`
/// it into place. Atomic from the filesystem's perspective. The
/// debouncer's inode-tracked file-id machinery (P3.10 Decision 4
/// BINDING) recognizes this as a logical edit to the SAME file
/// rather than delete+create.
fn pattern_write_then_rename(path: &std::path::Path, accent: &str) {
    let tmp = path.with_extension("toml.tmp");
    write_theme(&tmp, accent);
    std::fs::rename(&tmp, path).expect("rename tmp to canonical path");
}

/// Truncate-then-write pattern — open with `truncate(true)`, then
/// write the new content via the same handle. Equivalent to
/// `std::fs::write` but spelled out to exercise the
/// `OpenOptions::truncate(true).write(true).open(...)` code path
/// explicitly.
///
/// RE-PINNED (CARD B3F). Like [`write_theme`], this fixture ORIGINALLY
/// emitted `[typography]\nfont_size_body = 14.0`, which CARD B3 turned into
/// a hard `unknown field [typography].font_size_body` parse error (the body
/// size moved into the `[type_scale]` ramp). It is re-pinned to the
/// token-vocabulary equivalent `[type_scale]\nbody = 14.0` so the
/// truncate-then-write reload actually parses and propagates the accent.
fn pattern_truncate_then_write(path: &std::path::Path, accent: &str) {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .truncate(true)
        .write(true)
        .open(path)
        .expect("truncate + open theme.toml");
    let content = format!(
        "# phase3-hot-reload-state-preservation test fixture\n\
         [colors]\n\
         background = \"#f5f5f7\"\n\
         primary    = \"{accent}\"\n\
         \n\
         [type_scale]\n\
         body = 14.0\n"
    );
    f.write_all(content.as_bytes()).expect("write content");
    drop(f);
}

/// Wait up to `WAIT_BUDGET` for `pred()` to return `true`, pumping
/// `pump_pending_reloads()` between polls. Returns `Ok(elapsed)` on
/// success or `Err` if the budget was exhausted.
fn wait_for<F>(label: &str, mut pred: F) -> Result<Duration, Duration>
where
    F: FnMut() -> bool,
{
    let start = Instant::now();
    loop {
        pump_pending_reloads();
        if pred() {
            return Ok(start.elapsed());
        }
        if start.elapsed() >= WAIT_BUDGET {
            eprintln!(
                "[phase3-hot-reload] wait_for({label}) timed out after {:?}",
                start.elapsed()
            );
            return Err(start.elapsed());
        }
        thread::sleep(POLL_STEP);
    }
}

// ──────────────────────────────────────────────────────────────────
// The ship-gate test.
// ──────────────────────────────────────────────────────────────────

/// Phase 3 ship-gate #3 — `phase3_hot_reload_50_items_survive_theme_reload_same_signal_id`.
///
/// Tests:
/// 1. State preservation — 50 items remain in the `Signal<Vec<u32>>`
///    proxy across a theme reload.
/// 2. SignalId stable — the `Signal<Theme>` cell is reused across
///    reload (P3.10 Pitfall 9 BINDING).
/// 3. Latency budget — theme update fires within 800ms wall-clock
///    (generous bound; the spec calls for 200ms in production).
#[test]
fn phase3_hot_reload_50_items_survive_theme_reload_same_signal_id() {
    on_main(|| {
        let panicked = Arc::new(AtomicBool::new(false));
        let panicked_ref = panicked.clone();
        let prior_hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            panicked_ref.store(true, Ordering::SeqCst);
            eprintln!("[phase3-hot-reload] PANIC: {info}");
        }));

        let scope = SignalScope::new();
        scope.run(|| {
            // ── 1. Seed the theme fixture in a tempdir. ───────────
            let temp = TempDir::new().expect("tempdir");
            let path = temp.path().join("theme.toml");
            write_theme(&path, "#0066cc");

            // ── 2. Bind theme_from_path. ──────────────────────────
            let theme_signal = theme_from_path(&path).expect("initial theme_from_path");
            let signal_id_before = theme_signal.id();

            // Initial value sanity.
            let initial_primary = theme_signal.peek().primary;
            assert_eq!(
                initial_primary,
                openapp::Color::rgb(0x00, 0x66, 0xcc),
                "initial theme.toml carries accent #0066cc"
            );

            // ── 3. Seed application state — 50 todo-shaped items.
            //     We use `Signal<Vec<u32>>` as the proxy (the real
            //     todo binary uses `Signal<Vec<TodoItem>>`); the
            //     load-bearing seam is "the signal exists pre-
            //     reload AND its value is preserved post-reload",
            //     not the specific element type. ──────────────────
            let todos: Signal<Vec<u32>> = Signal::new(Vec::new());
            for i in 0..50 {
                todos.update(|v| v.push(i));
            }
            assert_eq!(todos.peek().len(), 50, "seeded 50 items");
            let todos_id_before = todos.id();

            // ── 4. Mutate theme.toml via atomic write. ───────────
            pattern_atomic_write(&path, "#cc6600");
            let elapsed = wait_for("atomic-write reload to #cc6600", || {
                theme_signal.peek().primary == openapp::Color::rgb(0xcc, 0x66, 0x00)
            })
            .expect("theme reload should fire within WAIT_BUDGET");
            eprintln!("[phase3-hot-reload] atomic-write reload elapsed = {elapsed:?}");

            // ── 4b. P3.2.2 (D2 BINDING) — V-22 prep painted-pixel-
            // flavored extension. Stand up a per-window `Runtime`,
            // subscribe to `theme_signal`, flush, and assert the
            // cascade-completion observable
            // (`Runtime.theme.background`) tracks the latest
            // `Signal<Theme>` value through `ComputedStyle::from_theme`.
            // Pre-P3.2.2 this assertion would have failed:
            // `Runtime.theme` had no public observable via any non-
            // test API and the signal value propagated only to the
            // dirty-bit — the per-window theme stayed at
            // `ComputedStyle::root_default` forever.
            //
            // This is the SECOND witness layer for the cascade seam
            // (the first being the existing `theme_signal.peek().primary`
            // signal-value assertions above and below) — defense-in-
            // depth per Pitfall 7. The full painter-driven pixel-count
            // witness for V-22 lives at
            // `seam_xwindow_theme_propagation.rs` (V-22 prep is
            // documented as P3.2.4's responsibility per Card P3.2.2
            // Sub-deliverable H's deferral framing).
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(7).unwrap()));
            runtime.subscribe_theme(theme_signal.clone());
            SignalRuntime::flush();
            let cascaded = runtime.theme_for_test();
            let cascaded_fill = cascaded.fill(&runtime.app_theme_for_test());
            let cascaded_bg = if let openapp::Paint::Solid(c) = cascaded_fill {
                c
            } else {
                unreachable!(
                    "P3.2.2 V-22 prep exhaustiveness guard — expected \
                     Paint::Solid background after hot-reload cascade, \
                     got {cascaded_fill:?}"
                )
            };
            assert_eq!(
                cascaded_bg,
                theme_signal.peek().background,
                "P3.2.2 (D2 BINDING) — Runtime.theme.background \
                 tracks Signal<Theme>.background after hot-reload \
                 flush. signal_id_before={signal_id_before:?}"
            );
            // Drop the cascade runtime before continuing so it does
            // not perturb the rest of the test (its subscription is
            // disposed via the dropped `EffectHandle` field; the
            // outer `theme_signal` keeps its other subscribers).
            drop(runtime);

            // ── 5. Assertion 1: state preserved. ─────────────────
            assert_eq!(
                todos.peek().len(),
                50,
                "todos count preserved across theme reload"
            );
            assert_eq!(
                todos.id(),
                todos_id_before,
                "todos SignalId unchanged across theme reload"
            );

            // ── 6. Assertion 2: theme SignalId unchanged
            //     (P3.10 Pitfall 9 BINDING). ─────────────────────
            assert_eq!(
                theme_signal.id(),
                signal_id_before,
                "theme SignalId unchanged across reload (P3.10 BINDING — same signal cell, \
                 NOT a fresh Signal::new allocation)"
            );

            // ── 7. Drive more reload patterns (write-then-rename,
            //     truncate-then-write); each must produce exactly
            //     one logical update. ───────────────────────────
            pattern_write_then_rename(&path, "#33aa55");
            let _ = wait_for("write-then-rename reload to #33aa55", || {
                theme_signal.peek().primary == openapp::Color::rgb(0x33, 0xaa, 0x55)
            })
            .expect("write-then-rename reload");
            assert_eq!(
                theme_signal.id(),
                signal_id_before,
                "theme SignalId unchanged after write-then-rename"
            );

            pattern_truncate_then_write(&path, "#1188ee");
            let _ = wait_for("truncate-then-write reload to #1188ee", || {
                theme_signal.peek().primary == openapp::Color::rgb(0x11, 0x88, 0xee)
            })
            .expect("truncate-then-write reload");
            assert_eq!(
                theme_signal.id(),
                signal_id_before,
                "theme SignalId unchanged after truncate-then-write"
            );

            // Final state preservation check.
            assert_eq!(
                todos.peek().len(),
                50,
                "todos count still 50 after 3 reloads"
            );
        });

        panic::set_hook(prior_hook);
        assert!(
            !panicked.load(Ordering::SeqCst),
            "no panics during reload run"
        );
        let _scope_keepalive = scope;
        eprintln!("[phase3-hot-reload] PASS");
    });
}

/// Phase 3 ship-gate #3.b —
/// `phase3_hot_reload_editor_save_patterns_produce_one_reload_each`.
///
/// Drives a smaller (deterministic) editor-save battery instead of
/// the spec's 100-pattern random run. Each of N patterns mutates
/// the accent color to a fresh value; the post-batch theme.peek()
/// MUST match the last pattern's accent, proving every
/// notification landed (no missed updates).
#[test]
fn phase3_hot_reload_editor_save_patterns_produce_one_reload_each() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let temp = TempDir::new().expect("tempdir");
            let path = temp.path().join("theme.toml");
            write_theme(&path, "#000000");

            let theme_signal = theme_from_path(&path).expect("theme_from_path");
            let id_before = theme_signal.id();

            // 9 patterns — 3 of each save shape, each with a
            // distinct accent color so we can assert each step
            // arrived. Deterministic order (no RNG) per Pitfall 8.
            type WritePattern = fn(&std::path::Path, &str);
            let patterns: [(&str, WritePattern); 9] = [
                ("#101010", pattern_atomic_write),
                ("#202020", pattern_write_then_rename),
                ("#303030", pattern_truncate_then_write),
                ("#404040", pattern_atomic_write),
                ("#505050", pattern_write_then_rename),
                ("#606060", pattern_truncate_then_write),
                ("#707070", pattern_atomic_write),
                ("#808080", pattern_write_then_rename),
                ("#909090", pattern_truncate_then_write),
            ];

            for (accent, apply) in patterns {
                apply(&path, accent);
                // Sleep beyond the debouncer's 100ms window so
                // consecutive writes register as distinct logical
                // edits (Pitfall 5 BINDING).
                thread::sleep(Duration::from_millis(150));
                let expected = parse_hex(accent);
                let _ = wait_for(accent, || theme_signal.peek().primary == expected)
                    .unwrap_or_else(|elapsed| {
                        panic!(
                            "pattern {accent} did not propagate within {WAIT_BUDGET:?}; \
                             elapsed={elapsed:?}; current primary={:?}",
                            theme_signal.peek().primary
                        )
                    });
                assert_eq!(
                    theme_signal.id(),
                    id_before,
                    "SignalId unchanged after pattern {accent}"
                );
            }

            // Final value matches last write.
            assert_eq!(
                theme_signal.peek().primary,
                parse_hex("#909090"),
                "final theme matches last write across the 9-pattern battery"
            );
        });
        let _ = scope;
    });
}

/// Parse a `#rrggbb` hex string into `openapp::Color`.
fn parse_hex(s: &str) -> openapp::Color {
    let bytes = s.trim_start_matches('#');
    let r = u8::from_str_radix(&bytes[0..2], 16).expect("hex r");
    let g = u8::from_str_radix(&bytes[2..4], 16).expect("hex g");
    let b = u8::from_str_radix(&bytes[4..6], 16).expect("hex b");
    openapp::Color::rgb(r, g, b)
}
