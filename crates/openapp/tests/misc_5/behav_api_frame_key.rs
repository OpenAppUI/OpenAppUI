//! api-frame-key: a window's saved frame is keyed by a stable name, never by
//! its id.
//!
//! Window ids are handed out in open order, so a secondary window opened second
//! in one session and third in the next would inherit whichever frame was saved
//! under that number. The rules, each witnessed below:
//!
//! - a secondary window WITH `WindowConfig::frame_key(key)` saves and restores
//!   under `window-geometry.<key>`, whatever its id is in each session (a);
//! - a secondary window WITHOUT a key is neither restored nor saved — there is
//!   no numeric-id key anywhere (b);
//! - the primary window keeps the `main` key by default; an explicit key on its
//!   config replaces it (c);
//! - `remember_frame(false)` opts a keyed window out of both halves (d);
//! - two live windows sharing one key: the last one to close is saved (e).
//!
//! RED before the fix: `WindowConfig` had no `frame_key`, and the runtime keyed
//! every secondary window as `window-geometry.window-<raw id>`.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp::{App, Point, Preferences, Size, WidgetApp, WindowConfig, WindowId};
use openapp_platform::window::{
    empty_window_handle_for_test_support, set_window_frame_for_test_support,
};
use openapp_test_worker::on_main;

struct Store {
    id: String,
}
impl Store {
    /// A fresh per-test preferences store, seeded with `records` (key, frame).
    fn seed(tag: &str, records: &[(&str, [f32; 4])]) -> Self {
        let id = format!("openapp.api-frame-key.{}.{}", std::process::id(), tag);
        let path = openapp_platform_services::app_data_dir(&id).unwrap();
        assert!(
            !path.join("preferences.kv").exists(),
            "test preference file already exists: {}",
            path.display()
        );
        let mut prefs = Preferences::load(&id).expect("a current-format preferences store");
        for (key, frame) in records {
            prefs.set_bytes(key, &encode(*frame));
        }
        Self { id }
    }
    fn file(&self) -> Vec<u8> {
        let path = openapp_platform_services::app_data_dir(&self.id).unwrap();
        std::fs::read(path.join("preferences.kv")).expect("the seeded store exists on disk")
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let dir = openapp_platform_services::app_data_dir(&self.id).unwrap();
        assert_eq!(dir.file_name().unwrap().to_str(), Some(self.id.as_str()));
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn encode(frame: [f32; 4]) -> Vec<u8> {
    frame.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn id(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}

fn base() -> WindowConfig {
    WindowConfig::default().title("Document").size(Size {
        width: 200.0,
        height: 100.0,
    })
}

const BASE: (Option<Point>, Size) = (
    None,
    Size {
        width: 200.0,
        height: 100.0,
    },
);

fn app(store: &Store) -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(openapp::text("Frame key")))
        .with_app_id(&store.id)
        .expect("a valid application id")
}

/// The platform's pre-creation hook for `window`: what the config says after
/// the automatic restore ran.
fn opened(app: &WidgetApp, window: WindowId, config: WindowConfig) -> (Option<Point>, Size) {
    let mut config = config;
    App::configure_window(app, window, &mut config);
    (config.position, config.size)
}

/// Open `window` live at `frame` with `config`, then close it: the SAVE arm.
fn open_and_close(app: &mut WidgetApp, window: WindowId, config: WindowConfig, frame: [f32; 4]) {
    set_window_frame_for_test_support(
        window,
        Point::new(frame[0], frame[1]),
        Size {
            width: frame[2],
            height: frame[3],
        },
    );
    let handle = empty_window_handle_for_test_support(window);
    app.window_created(window, &config, &handle);
    assert!(app.on_window_close(window));
}

fn reset_frames() {
    let mut resets = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut resets, openapp_platform::__test_resets())
        .expect("register reset owners");
    resets
        .reset_selected(&["openapp_platform::window::test_frames"])
        .expect("reset test frames");
}

// SEAM-TEST-TAXONOMY: cell=api-frame-key × L4; kind=mechanism-witness; mechanism=a keyed secondary window saved in one session restores in the next although its id differs (opened in another order); the old id without the key restores nothing
#[test]
fn a_keyed_secondary_window_restores_across_sessions_whatever_its_id_is() {
    on_main(|| {
        let store = Store::seed("keyed", &[]);
        // Session 1: the inspector is the second window the app opens.
        let mut first = app(&store);
        open_and_close(
            &mut first,
            id(7),
            base().frame_key("inspector"),
            [64.0, 32.0, 400.0, 250.0],
        );
        drop(first);
        assert_eq!(
            Preferences::load(&store.id)
                .expect("a current-format preferences store")
                .get_bytes("window-geometry.inspector"),
            Some(encode([64.0, 32.0, 400.0, 250.0])),
            "a keyed window saves under its key"
        );

        // Session 2: the inspector is the third window the app opens.
        let second = app(&store);
        assert_eq!(
            opened(&second, id(9), base().frame_key("inspector")),
            (
                Some(Point::new(64.0, 32.0)),
                Size {
                    width: 400.0,
                    height: 250.0
                }
            ),
            "the key, not the id, finds the saved frame"
        );
        // Discriminator: the id it had last session, without the key, is nothing.
        assert_eq!(
            opened(&second, id(7), base()),
            BASE,
            "an id never names a saved frame"
        );
        drop(second);
        reset_frames();
    });
}

// SEAM-TEST-TAXONOMY: cell=api-frame-key × L4; kind=mechanism-witness; mechanism=an unkeyed secondary window is neither restored (a record under the retired numeric key is dead) nor saved (the store is byte-identical after its close)
#[test]
fn an_unkeyed_secondary_window_saves_nothing_and_restores_nothing() {
    on_main(|| {
        let store = Store::seed(
            "unkeyed",
            &[("window-geometry.window-7", [5.0, 9.0, 300.0, 220.0])],
        );
        let mut app = app(&store);
        assert_eq!(
            opened(&app, id(7), base()),
            BASE,
            "an unkeyed secondary window opens at its config's frame"
        );
        let before = store.file();
        open_and_close(&mut app, id(7), base(), [64.0, 32.0, 400.0, 250.0]);
        open_and_close(&mut app, id(8), base(), [64.0, 32.0, 400.0, 250.0]);
        let prefs = Preferences::load(&store.id).expect("a current-format preferences store");
        assert_eq!(
            prefs.get_bytes("window-geometry.window-8"),
            None,
            "no numeric-id key is written"
        );
        assert_eq!(
            prefs.get_bytes("window-geometry.main"),
            None,
            "a secondary window never writes the primary's key"
        );
        assert_eq!(
            store.file(),
            before,
            "closing an unkeyed secondary window writes nothing"
        );
        drop(app);
        reset_frames();
    });
}

// SEAM-TEST-TAXONOMY: cell=api-frame-key × L4; kind=mechanism-witness; mechanism=the primary window restores and saves under `main` with no key; an explicit key on its config replaces `main`
#[test]
fn the_primary_window_keeps_the_main_key_unless_its_config_names_one() {
    on_main(|| {
        let store = Store::seed(
            "primary",
            &[
                ("window-geometry.main", [31.0, 47.0, 512.0, 384.0]),
                ("window-geometry.editor", [5.0, 9.0, 300.0, 220.0]),
            ],
        );
        let mut app = app(&store);
        let primary = app.primary_window();
        assert_eq!(
            opened(&app, primary, base()),
            (
                Some(Point::new(31.0, 47.0)),
                Size {
                    width: 512.0,
                    height: 384.0
                }
            ),
            "the primary window restores under `main` by default"
        );
        assert_eq!(
            opened(&app, primary, base().frame_key("editor")),
            (
                Some(Point::new(5.0, 9.0)),
                Size {
                    width: 300.0,
                    height: 220.0
                }
            ),
            "an explicit key on the primary's config replaces `main`"
        );
        open_and_close(&mut app, primary, base(), [64.0, 32.0, 400.0, 250.0]);
        let prefs = Preferences::load(&store.id).expect("a current-format preferences store");
        assert_eq!(
            prefs.get_bytes("window-geometry.main"),
            Some(encode([64.0, 32.0, 400.0, 250.0])),
            "the primary window saves under `main`"
        );
        assert_eq!(
            prefs.get_bytes("window-geometry.editor"),
            Some(encode([5.0, 9.0, 300.0, 220.0])),
            "a key the primary did not open with is untouched"
        );
        drop(app);
        reset_frames();
    });
}

// SEAM-TEST-TAXONOMY: cell=api-frame-key × L4; kind=discriminator; mechanism=remember_frame(false) on a keyed window: the saved record is neither applied nor overwritten
#[test]
fn remember_frame_false_opts_a_keyed_window_out_of_both_halves() {
    on_main(|| {
        let store = Store::seed(
            "opt-out",
            &[("window-geometry.tool", [5.0, 9.0, 300.0, 220.0])],
        );
        let mut app = app(&store);
        let config = || base().frame_key("tool").remember_frame(false);
        assert_eq!(
            opened(&app, id(7), config()),
            BASE,
            "no restore for an opted-out keyed window"
        );
        open_and_close(&mut app, id(7), config(), [64.0, 32.0, 400.0, 250.0]);
        assert_eq!(
            Preferences::load(&store.id)
                .expect("a current-format preferences store")
                .get_bytes("window-geometry.tool"),
            Some(encode([5.0, 9.0, 300.0, 220.0])),
            "no save for an opted-out keyed window: the record is untouched"
        );
        // Control: the same key, remembered, saves.
        open_and_close(
            &mut app,
            id(8),
            base().frame_key("tool"),
            [64.0, 32.0, 400.0, 250.0],
        );
        assert_eq!(
            Preferences::load(&store.id)
                .expect("a current-format preferences store")
                .get_bytes("window-geometry.tool"),
            Some(encode([64.0, 32.0, 400.0, 250.0]))
        );
        drop(app);
        reset_frames();
    });
}

// SEAM-TEST-TAXONOMY: cell=api-frame-key × L4; kind=mechanism-witness; mechanism=two live windows sharing one key: the last close is the saved frame
#[test]
fn two_live_windows_sharing_a_key_save_the_last_one_closed() {
    on_main(|| {
        let store = Store::seed("shared", &[]);
        let mut app = app(&store);
        let palette = || base().frame_key("palette");
        for (window, frame) in [
            (id(7), [1.0, 2.0, 300.0, 200.0]),
            (id(8), [64.0, 32.0, 400.0, 250.0]),
        ] {
            set_window_frame_for_test_support(
                window,
                Point::new(frame[0], frame[1]),
                Size {
                    width: frame[2],
                    height: frame[3],
                },
            );
            let handle = empty_window_handle_for_test_support(window);
            app.window_created(window, &palette(), &handle);
        }
        assert!(app.on_window_close(id(7)));
        assert!(app.on_window_close(id(8)));
        assert_eq!(
            Preferences::load(&store.id)
                .expect("a current-format preferences store")
                .get_bytes("window-geometry.palette"),
            Some(encode([64.0, 32.0, 400.0, 250.0])),
            "the last window closed under a shared key is the saved frame"
        );
        drop(app);
        reset_frames();
    });
}
