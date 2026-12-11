//! Watch lifecycle of the style/asset hot-reload producers.
//!
//! - A watch lives exactly as long as its signal: dropping the last
//!   `ReadSignal` stops the file watcher and frees its pump entry at the next
//!   drain, and a later call for the same file starts a fresh watch.
//! - The per-path memo keys on the file, not the spelling: `dir/sub/../x`
//!   and `dir/x` share one signal and one watch.

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::Color;
use openapp_style::{pump_registry_len_for_test, theme_from_path, watched_image};
use openapp_test_worker::on_main;
use tempfile::TempDir;

/// Far above the 100 ms debounce window: a gate runs on a loaded host.
const RELOAD_BUDGET: Duration = Duration::from_secs(10);
/// How often an unapplied file is written again (a lost FS event is re-issued).
const REWRITE_EVERY: Duration = Duration::from_secs(1);

/// Pump until `applied()` holds, rewriting `path` with `text` every
/// [`REWRITE_EVERY`]; panics with `what` after [`RELOAD_BUDGET`].
fn pump_until(path: &Path, text: &str, what: &str, applied: impl Fn() -> bool) {
    let start = Instant::now();
    let mut last_write = start;
    std::fs::write(path, text).expect("write");
    while !applied() {
        assert!(
            start.elapsed() < RELOAD_BUDGET,
            "{what}: not applied after {RELOAD_BUDGET:?}"
        );
        if last_write.elapsed() >= REWRITE_EVERY {
            std::fs::write(path, text).expect("rewrite");
            last_write = Instant::now();
        }
        let _ = pump_pending_reloads();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn theme_watch_stops_when_its_last_signal_handle_drops() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");
        std::fs::write(&path, "[colors]\nbackground = \"#000000\"\n").expect("init write");

        let len_before = pump_registry_len_for_test();
        let theme = theme_from_path(&path).expect("theme_from_path");
        assert_eq!(pump_registry_len_for_test(), len_before + 1);

        // A clone co-owns the watch: dropping the original keeps it.
        let clone = theme.clone();
        drop(theme);
        let _ = pump_pending_reloads();
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 1,
            "a live clone must keep the watch"
        );

        // The last handle gone: the next drain frees the entry (and with it
        // the watcher it owns).
        drop(clone);
        let _ = pump_pending_reloads();
        assert_eq!(
            pump_registry_len_for_test(),
            len_before,
            "dropping the last signal handle must stop the watch"
        );

        // A later call for the same file starts a fresh, working watch.
        let restarted = theme_from_path(&path).expect("theme_from_path after drop");
        assert_eq!(pump_registry_len_for_test(), len_before + 1);
        let expected = Color::rgb(0x12, 0x34, 0x56);
        pump_until(
            &path,
            "[colors]\nbackground = \"#123456\"\n",
            "restarted watch",
            || restarted.peek().background == expected,
        );
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn image_watch_stops_when_its_last_signal_handle_drops() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("asset.png");
        std::fs::write(&path, sample_png_bytes(2, 2, [255, 0, 0, 255])).expect("init write");

        let len_before = pump_registry_len_for_test();
        let image = watched_image(&path).expect("watched_image");
        assert_eq!(pump_registry_len_for_test(), len_before + 1);
        drop(image);
        let _ = pump_pending_reloads();
        assert_eq!(
            pump_registry_len_for_test(),
            len_before,
            "dropping the last image handle must stop the watch"
        );
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn differently_spelled_paths_to_one_file_share_one_watch() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        std::fs::create_dir(temp.path().join("sub")).expect("mkdir sub");
        let theme_path = temp.path().join("theme.toml");
        let image_path = temp.path().join("asset.png");
        std::fs::write(&theme_path, "[colors]\nbackground = \"#000000\"\n").expect("theme");
        std::fs::write(&image_path, sample_png_bytes(2, 2, [0, 255, 0, 255])).expect("image");

        let len_before = pump_registry_len_for_test();
        let theme_a = theme_from_path(&theme_path).expect("theme direct");
        let theme_b = theme_from_path(temp.path().join("sub/../theme.toml")).expect("theme via ..");
        assert_eq!(
            theme_a.id(),
            theme_b.id(),
            "two spellings of one theme file must share one signal"
        );
        let image_a = watched_image(&image_path).expect("image direct");
        let image_b = watched_image(temp.path().join("sub/../asset.png")).expect("image via ..");
        assert_eq!(
            image_a.id(),
            image_b.id(),
            "two spellings of one image file must share one signal"
        );
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 2,
            "one watch per FILE (theme + image), not per spelling"
        );
    });
}
