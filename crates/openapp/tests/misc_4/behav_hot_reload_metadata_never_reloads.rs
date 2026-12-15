//! One hot-reload engine, one content rule: a touch or a chmod changes no
//! bytes, so it reloads NOTHING — not a theme, not a catalog. Observed through
//! the installed main-thread wake (every reload wakes the host), so the
//! witness needs no crate's reload call. RED while either engine treats a
//! metadata-only change as a content change.
#![cfg(feature = "hot-reload")]
use openapp::{Catalogs, WidgetApp};
use openapp_geo::{Locale, Size};
use openapp_widgets_testkit::on_main;
use std::sync::{mpsc, Arc};
use std::time::Duration;

struct Quiet;
impl openapp_async::Spawner for Quiet {
    fn spawn_local(&self, _: openapp_async::LocalBoxFuture<'static, ()>) {}
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send + 'static>) {}
}

fn wake_receiver() -> mpsc::Receiver<()> {
    let (tx, rx) = mpsc::channel();
    openapp_async::install_spawner_with_waker(Arc::new(Quiet), move || {
        let _ = tx.send(());
    });
    rx
}

/// Swallow every wake the setup produced (the initial writes may still be in
/// the debouncer when the watch starts).
fn settle(rx: &mpsc::Receiver<()>) {
    while rx.recv_timeout(Duration::from_millis(600)).is_ok() {}
}

/// Touch `path` (a new mtime) and chmod it (read-only, then back).
fn touch_and_chmod(path: &std::path::Path) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open for touch")
        .set_modified(std::time::SystemTime::now())
        .expect("touch");
    let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions.clone()).expect("chmod read-only");
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(path, permissions).expect("chmod writable");
}

fn assert_no_reload(rx: &mpsc::Receiver<()>, what: &str) {
    assert!(
        rx.recv_timeout(Duration::from_millis(1500)).is_err(),
        "{what}: a touch / chmod changed no bytes, yet a reload woke the host"
    );
}

#[test]
fn a_touch_or_chmod_never_reloads_a_theme() {
    on_main(|| {
        let rx = wake_receiver();
        let dir = tempfile::TempDir::new().expect("tempdir");
        let path = dir.path().join("theme.toml");
        std::fs::write(&path, "[colors]\nbackground = \"#ffffff\"\n").expect("theme");
        let theme = openapp_style::theme_from_path(&path).expect("theme_from_path");
        settle(&rx);
        touch_and_chmod(&path);
        assert_no_reload(&rx, "theme");
        drop(theme);
    });
}

#[test]
fn a_touch_or_chmod_never_reloads_a_catalog() {
    on_main(|| {
        let rx = wake_receiver();
        let dir = tempfile::TempDir::new().expect("tempdir");
        let locale = dir.path().join("en-US");
        std::fs::create_dir_all(&locale).expect("locale dir");
        let path = locale.join("app.ftl");
        std::fs::write(&path, "metadata-witness = Catalog\n").expect("ftl");
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 320.0,
            height: 180.0,
        })
        .install(
            WidgetApp::new(|| WidgetApp::root(openapp::text("Quiet catalog")))
                .translations(Catalogs::watched(dir.path(), [Locale::EN_US])),
        );
        h.tick_until_idle();
        settle(&rx);
        touch_and_chmod(&path);
        assert_no_reload(&rx, "catalog");
    });
}
