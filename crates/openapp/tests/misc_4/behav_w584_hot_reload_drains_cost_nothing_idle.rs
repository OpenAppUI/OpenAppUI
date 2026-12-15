//! **The hot-reload drains cost nothing when idle** (card `w5-84`, condition C1).
//!
//! `WidgetApp::about_to_wait` drains two pumps every event-loop turn: the style
//! pump (theme / font / image, `hot-reload`, in openapp-widget) and the `.ftl`
//! pump (`hot-reload`, in the umbrella). With no pending reload, a turn must
//! arm no wake: the live redraw gate stays closed and the loop reaches `Idle` —
//! with no watcher registered, and with both watchers registered but nothing
//! changed on disk.
//!
//! The umbrella's test world enables both features (its self dev-dependency,
//! aligned with `--workspace`); the functions below exist only when they are on,
//! so a world without them fails to COMPILE rather than passing vacuously.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::thread;

use openapp::{App, NextWake, WidgetApp};
use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;

use openapp_test_worker::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Settle the construction frames, then pin the idle turns: the live redraw
/// gate is read BEFORE each tick (headless paints every tick, so only the gate
/// shows a stale wake), and every turn's wake is `Idle`.
fn assert_idle_turns(h: &mut HeadlessHarness<WidgetApp>, what: &str) -> Vec<String> {
    // Every measured idle turn below keeps the shared four-frame
    // reactive-settling premise.
    h.tick_until_idle();
    let mut failures = Vec::new();
    for turn in 0..20 {
        if h.app().window_needs_redraw(WindowId::MAIN) {
            failures.push(format!(
                "{what}: idle turn {turn} left the redraw gate OPEN"
            ));
        }
        let wake = h.tick();
        if !matches!(wake, NextWake::Idle) {
            failures.push(format!(
                "{what}: idle turn {turn} armed a wake ({wake:?}), want Idle"
            ));
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=the style and .ftl drains in about_to_wait arm no wake without a pending reload
#[test]
fn the_hot_reload_drains_arm_no_wake_when_idle() {
    on_main(|| {
        let mut failures = Vec::new();

        // No watcher registered.
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("idle")));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        failures.extend(assert_idle_turns(&mut h, "no watcher"));
        drop(h);

        // Both watchers registered, nothing changed on disk.
        let dir = std::env::temp_dir().join(format!("w584-idle-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("en-US")).expect("mkdir");
        std::fs::write(
            dir.join("theme.toml"),
            "[colors]\nbackground = \"#000000\"\n",
        )
        .expect("theme");
        std::fs::write(dir.join("en-US").join("app.ftl"), "greeting = Hello\n").expect("ftl");
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("idle")));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let theme = openapp::theme_from_path(dir.join("theme.toml")).expect("theme_from_path");
        // w7-18a: the pump re-fires a service's strings cell through the
        // service itself, so the test installs the one it watches with.
        let service = openapp_i18n::LocaleService::new(Locale::EN_US);
        openapp::install_locale_service(service.clone());
        openapp::watch_bundles(&[Locale::EN_US], &dir, &[], &service).expect("watch_bundles");
        // Let the watchers start (their start-up events are not reloads).
        thread::sleep(std::time::Duration::from_millis(300));
        failures.extend(assert_idle_turns(&mut h, "both watchers registered"));
        let _ = theme.peek();
        let _ = std::fs::remove_dir_all(&dir);

        assert!(failures.is_empty(), "[w5-84 C1]\n{}", failures.join("\n"));
    });
}
