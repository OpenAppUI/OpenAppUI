//! One app ID governs geometry restore and persisted values through the umbrella.
#![forbid(unsafe_code)]
use openapp::{App, Point, Preferences, Size, WidgetApp, WindowConfig, WindowId};
use openapp_widgets_testkit::on_main;
struct Store {
    id: String,
}
impl Store {
    fn seed(tag: &str, frame: [f32; 4], value: &str) -> Self {
        let id = format!("openapp.w712b.identity.{}.{}", std::process::id(), tag);
        let path = openapp_platform_services::app_data_dir(&id).unwrap();
        assert!(
            !path.join("preferences.kv").exists(),
            "test preference file already exists: {}",
            path.display()
        );
        let store = Self { id };
        let bytes: Vec<u8> = frame.into_iter().flat_map(f32::to_le_bytes).collect();
        let mut prefs = Preferences::load(&store.id).expect("a current-format preferences store");
        prefs.set_bytes("window-geometry.main", &bytes);
        prefs.set_str("identity-value", value);
        store
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let dir = openapp_platform_services::app_data_dir(&self.id).unwrap();
        assert_eq!(dir.file_name().unwrap().to_str(), Some(self.id.as_str()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
/// The platform's pre-creation hook for `window` (api-deref-removal: restore is automatic).
fn opened(app: &WidgetApp, window: WindowId) -> WindowConfig {
    let mut config = WindowConfig::default();
    App::configure_window(app, window, &mut config);
    config
}
fn app(id: &str) -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(openapp::text("Identity fixture")))
        .with_app_id(id)
        .expect("a valid application id")
}
#[test]
fn one_umbrella_app_id_restores_geometry_and_loads_values() {
    on_main(|| {
        let store = Store::seed("one", [17.0, 23.0, 420.0, 280.0], "stored value");
        let app = app(&store.id);
        let restored = opened(&app, WindowId::MAIN);
        assert_eq!(
            restored.position,
            Some(Point::new(17.0, 23.0)),
            "with_app_id must enable geometry restore through the facade"
        );
        assert_eq!(
            restored.size,
            Size {
                width: 420.0,
                height: 280.0
            }
        );
        let value = {
            let value = openapp::Signal::new("default".to_owned());
            openapp::persist_signal("identity-value", &value);
            value
        };
        assert_eq!(value.get(), "stored value");
    });
}
#[test]
fn an_apps_geometry_keeps_its_identity_when_another_app_primes_the_context() {
    on_main(|| {
        let a = Store::seed("a", [17.0, 23.0, 420.0, 280.0], "A");
        let b = Store::seed("b", [57.0, 61.0, 640.0, 360.0], "B");
        let app_a = app(&a.id);
        let app_b = app(&b.id);
        let first = opened(&app_a, WindowId::MAIN);
        let second = opened(&app_b, WindowId::MAIN);
        assert_eq!(first.position, Some(Point::new(17.0, 23.0)));
        assert_eq!(second.position, Some(Point::new(57.0, 61.0)));
        let value = {
            let value = openapp::Signal::new("default".to_owned());
            openapp::persist_signal("identity-value", &value);
            value
        };
        assert_eq!(value.get(), "B");
    });
}
