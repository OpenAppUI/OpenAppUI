//! **CARD B3 — hot-reload END-TO-END on the TOKEN vocabulary.**
//!
//! Drives the PUBLIC `theme_from_path` boundary on a real `tempfile::TempDir`
//! file whose contents are the NEW token vocabulary — the `[type_scale]` ramp,
//! a `[colors]` role, and the `[theme] dark` base selector — proving the whole
//! filesystem → parser → `ThemeSpec::resolve` → `Signal<Theme>` pipeline speaks
//! tokens end to end:
//!
//! 1. The INITIAL load parses the token file (type ramp lands on the cascade
//!    root; a `primary` role re-resolves the button set — D3).
//! 2. A LIVE reload that changes a token (`type_scale.body`) propagates through
//!    the debouncer + main-thread pump to the signal.
//!
//! No `test_env` env-var mutation is needed here (the pipeline is file-driven,
//! not env-driven); the singleton `on_main` worker + `serial_test` is the same
//! signal-affinity harness the sibling `seam_hot_reload_*` tests use.

#![forbid(unsafe_code)]
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::Color;
use openapp_signals::SignalRuntime;
use openapp_style::{theme_from_path, ComputedStyle, Theme};
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton worker-thread routing (shared idiom). ──

use openapp_test_worker::on_main;

const SLACK_WINDOW: Duration = Duration::from_millis(500);
const POLL_STEP: Duration = Duration::from_millis(10);

#[test]
#[serial(theme_system_signal)]
fn hot_reload_token_vocab_initial_load_and_reload() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");

        // ── Initial token file: dark base + type ramp + a color role. ──
        std::fs::write(
            &path,
            "[theme]\ndark = true\n\n[colors]\nprimary = \"#00FF00\"\n\n[type_scale]\nbody = 18.0\n",
        )
        .expect("initial token theme write");

        let signal = theme_from_path(&path).expect("theme_from_path on a token file");
        let initial = signal.peek();

        // The dark base was selected.
        assert!(
            initial.is_dark(),
            "the [theme] dark selector must seed the dark set"
        );
        assert_eq!(
            initial.background,
            Theme::dark().background,
            "dark base → dark background token"
        );
        // The type ramp landed on the cascade root.
        assert!(
            (initial.type_scale.body - 18.0).abs() < 1e-6,
            "the parsed type_scale.body must land in the Theme"
        );
        assert!(
            (ComputedStyle::from_theme(&initial).font_size - 18.0).abs() < 1e-6,
            "the parsed type_scale.body must seed the cascade root through resolve"
        );
        // The primary role flows to the Primary button pack end-to-end (CARD B1:
        // the pack derives its accent fill from the role, resolved on read).
        assert_eq!(initial.primary, Color::rgb(0x00, 0xFF, 0x00));
        assert_ne!(
            openapp_style::defaults::button_slots(
                &initial,
                openapp_style::ButtonVariantKind::Primary
            )
            .base,
            openapp_style::defaults::button_slots(
                &Theme::dark(),
                openapp_style::ButtonVariantKind::Primary
            )
            .base,
            "a primary-role override must flow to the Primary button pack end-to-end"
        );

        // ── Live reload: change the type token, watch it propagate. ──
        std::fs::write(&path, "[theme]\ndark = true\n\n[type_scale]\nbody = 22.0\n")
            .expect("reload token theme write");

        let deadline = Instant::now() + SLACK_WINDOW;
        let mut total_sets = 0usize;
        loop {
            total_sets += pump_pending_reloads();
            SignalRuntime::flush();
            if (signal.peek().type_scale.body - 22.0).abs() < 1e-6 {
                break;
            }
            if Instant::now() >= deadline {
                panic!(
                    "token reload did not propagate within {}ms (body still {})",
                    SLACK_WINDOW.as_millis(),
                    signal.peek().type_scale.body
                );
            }
            std::thread::sleep(POLL_STEP);
        }

        assert!(
            total_sets >= 1,
            "one logical token edit must drive at least one Signal::set; got {total_sets}"
        );
    });
}
