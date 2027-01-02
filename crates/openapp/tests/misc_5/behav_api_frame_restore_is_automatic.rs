//! api-deref-removal step 2: frame restore is automatic.
//!
//! With an app id set (`with_app_id`), a window whose saved frame exists reopens
//! at it with zero app code: the platform's pre-creation hook
//! (`App::configure_window`, which `run_app` and `WindowHandle::open` run before
//! the native window exists) seeds the saved size and origin onto the config.
//! `WindowConfig::remember_frame(false)` opts a window out of the restore and of
//! the save. Control: an app without an id restores nothing.
//!
//! RE-POINTED (api-frame-key): the secondary-window witness opened its windows
//! under the runtime's numeric-id key (`window-geometry.window-7`); a secondary
//! window persists only under an explicit `WindowConfig::frame_key` now, so it
//! opens its windows keyed (`behav_api_frame_key` owns the key rules).
//!
//! RED before the fix: the hook only stamped the desktop identity, so the base
//! size survived ("the saved size must replace the base size").
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp::{App, Point, Preferences, Size, WidgetApp, WindowConfig, WindowId};
use openapp_platform::window::{
    empty_window_handle_for_test_support, set_maximized_frame_for_test_support,
    set_window_frame_for_test_support,
};
use openapp_test_worker::on_main;

struct Store {
    id: String,
}
impl Store {
    fn seed(tag: &str, key: &str, frame: [f32; 4]) -> Self {
        let id = format!("openapp.api-deref.restore.{}.{}", std::process::id(), tag);
        let path = openapp_platform_services::app_data_dir(&id).unwrap();
        assert!(
            !path.join("preferences.kv").exists(),
            "test preference file already exists: {}",
            path.display()
        );
        let bytes: Vec<u8> = frame.into_iter().flat_map(f32::to_le_bytes).collect();
        Preferences::load(&id)
            .expect("a current-format preferences store")
            .set_bytes(key, &bytes);
        Self { id }
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let dir = openapp_platform_services::app_data_dir(&self.id).unwrap();
        assert_eq!(dir.file_name().unwrap().to_str(), Some(self.id.as_str()));
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn base() -> WindowConfig {
    WindowConfig::default().title("Document").size(Size {
        width: 200.0,
        height: 100.0,
    })
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 2 × L4; kind=mechanism-witness; mechanism=configure_window (the pre-creation hook) seeds the saved frame for an app with an id, no app call
#[test]
fn a_saved_frame_is_applied_before_creation_with_no_app_call() {
    on_main(|| {
        let store = Store::seed("main", "window-geometry.main", [31.0, 47.0, 512.0, 384.0]);
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Restore")))
            .with_app_id(&store.id)
            .expect("a valid application id");
        let mut config = base();
        App::configure_window(&app, WindowId::MAIN, &mut config);
        assert_eq!(
            config.size,
            Size {
                width: 512.0,
                height: 384.0
            },
            "the saved size must replace the base size"
        );
        assert_eq!(
            config.position,
            Some(Point::new(31.0, 47.0)),
            "the saved origin must be seeded"
        );
        assert_eq!(config.title, "Document", "restore changes the frame only");
        assert_eq!(
            config.app_id.as_deref(),
            Some(store.id.as_str()),
            "the desktop identity is still stamped"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 2 × L4; kind=discriminator; mechanism=remember_frame(false) leaves the base frame although a saved frame exists
#[test]
fn an_opted_out_window_keeps_its_base_frame() {
    on_main(|| {
        let store = Store::seed(
            "opt-out",
            "window-geometry.main",
            [31.0, 47.0, 512.0, 384.0],
        );
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Splash")))
            .with_app_id(&store.id)
            .expect("a valid application id");
        let mut config = base().remember_frame(false);
        App::configure_window(&app, WindowId::MAIN, &mut config);
        assert_eq!(
            config.size,
            Size {
                width: 200.0,
                height: 100.0
            },
            "an opted-out window opens at its own size"
        );
        assert_eq!(
            config.position, None,
            "an opted-out window gets no saved origin"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 2 × L4; kind=control; mechanism=no app id, no restore, though a record exists under the key
#[test]
fn an_app_without_an_id_restores_nothing() {
    on_main(|| {
        let _store = Store::seed("no-id", "window-geometry.main", [31.0, 47.0, 512.0, 384.0]);
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("No id")));
        let mut config = base();
        App::configure_window(&app, WindowId::MAIN, &mut config);
        assert_eq!(
            config.size,
            Size {
                width: 200.0,
                height: 100.0
            }
        );
        assert_eq!(config.position, None);
    });
}

// SEAM-TEST-TAXONOMY: cell=api-deref-removal step 2 × L4; kind=mechanism-witness; mechanism=a keyed secondary window restores under its key, and an opted-out window saves nothing on close while a remembered one saves
#[test]
fn a_secondary_window_restores_its_own_frame_and_an_opted_out_one_saves_nothing() {
    on_main(|| {
        let secondary = WindowId::from_raw(NonZeroU64::new(7).unwrap());
        let store = Store::seed(
            "secondary",
            "window-geometry.inspector",
            [5.0, 9.0, 300.0, 220.0],
        );
        let mut app = WidgetApp::new(|| WidgetApp::root(openapp::text("Two")))
            .with_app_id(&store.id)
            .expect("a valid application id");
        let mut config = base().frame_key("inspector");
        App::configure_window(&app, secondary, &mut config);
        assert_eq!(
            (config.position, config.size),
            (
                Some(Point::new(5.0, 9.0)),
                Size {
                    width: 300.0,
                    height: 220.0
                }
            )
        );

        let transient = WindowId::from_raw(NonZeroU64::new(8).unwrap());
        for (id, key, remember) in [
            (transient, "scratch", false),
            (secondary, "inspector", true),
        ] {
            set_window_frame_for_test_support(
                id,
                Point::new(64.0, 32.0),
                Size {
                    width: 400.0,
                    height: 250.0,
                },
            );
            let handle = empty_window_handle_for_test_support(id);
            app.window_created(id, &base().frame_key(key).remember_frame(remember), &handle);
            assert!(app.on_window_close(id));
        }
        let prefs = Preferences::load(&store.id).expect("a current-format preferences store");
        assert_eq!(
            prefs.get_bytes("window-geometry.scratch"),
            None,
            "a remember_frame(false) window must save no frame"
        );
        let saved: Vec<u8> = [64.0f32, 32.0, 400.0, 250.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        assert_eq!(
            prefs.get_bytes("window-geometry.inspector"),
            Some(saved),
            "a remembered keyed window saves its live frame under its key"
        );
        drop(app);
        let mut resets = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut resets,
            openapp_platform::__test_resets(),
        )
        .expect("register reset owners");
        resets
            .reset_selected(&["openapp_platform::window::test_frames"])
            .expect("reset test frames");
    });
}

/// A maximized, full-screen or minimized window does not show the frame it
/// goes back to, so its close keeps the frame saved before.
#[test]
fn a_window_closed_while_maximized_keeps_its_last_normal_frame() {
    on_main(|| {
        let store = Store::seed(
            "maximized",
            "window-geometry.main",
            [31.0, 47.0, 512.0, 384.0],
        );
        let mut app = WidgetApp::new(|| WidgetApp::root(openapp::text("Editor")))
            .with_app_id(&store.id)
            .expect("a valid application id");
        let screen = Size {
            width: 1920.0,
            height: 1080.0,
        };
        set_maximized_frame_for_test_support(WindowId::MAIN, Point::new(0.0, 0.0), screen);
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(WindowId::MAIN, &base(), &handle);
        assert!(app.on_window_close(WindowId::MAIN));
        let mut config = base();
        App::configure_window(&app, WindowId::MAIN, &mut config);
        assert_eq!(
            (config.position, config.size),
            (
                Some(Point::new(31.0, 47.0)),
                Size {
                    width: 512.0,
                    height: 384.0
                }
            )
        );
        drop(app);
        let mut resets = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut resets,
            openapp_platform::__test_resets(),
        )
        .expect("register reset owners");
        resets
            .reset_selected(&["openapp_platform::window::test_frames"])
            .expect("reset test frames");
    });
}

/// The user cannot resize the window, so a size saved by an older version of
/// the app would stay for good. The place it was left in still comes back.
#[test]
fn a_window_of_fixed_size_takes_back_its_place_and_not_its_size() {
    on_main(|| {
        let store = Store::seed("fixed", "window-geometry.main", [31.0, 47.0, 120.0, 90.0]);
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Settings")))
            .with_app_id(&store.id)
            .expect("a valid application id");
        let mut config = base().resizable(false);
        App::configure_window(&app, WindowId::MAIN, &mut config);
        assert_eq!(config.size, base().size, "the app's size wins");
        assert_eq!(config.position, Some(Point::new(31.0, 47.0)));
    });
}
