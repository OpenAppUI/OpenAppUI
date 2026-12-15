//! w5-211: a reload wakes a quiet host; drains are observed before any forced paint.
#![cfg(feature = "hot-reload")]
use openapp::{App, Catalogs, WidgetApp};
use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;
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
fn directory(tag: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/style-axes-evidence/codex-batch10/w5-211")
        .join(format!("{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn mount(app: WidgetApp) -> HeadlessHarness<WidgetApp> {
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 320.0,
        height: 180.0,
    })
    .install(app);
    h.tick_until_idle();
    h
}
fn discard_startup(rx: &mpsc::Receiver<()>) {
    while rx.try_recv().is_ok() {}
}

// SEAM-TEST-TAXONOMY: cell=ASYNC×ThemeReloadWake; kind=ship-gate; mechanism=debounced native theme change fires the installed wake, real about_to_wait drains before any tick, and redraw becomes owed from a previously quiet window
#[test]
fn theme_file_reload_wakes_a_quiet_window_before_any_tick() {
    on_main(|| {
        let rx = wake_receiver();
        let dir = directory("theme");
        let path = dir.join("theme.toml");
        std::fs::write(&path, "[colors]\nbackground = \"#ffffff\"\n").unwrap();
        let theme = openapp_style::theme_from_path(&path).unwrap();
        let before = theme.peek().background;
        let mut h = mount(
            WidgetApp::new(|| WidgetApp::root(openapp::text("Quiet reload"))).theme(theme.clone()),
        );
        let window = h.window_id();
        assert!(
            !h.app().window_needs_redraw(window),
            "precondition: window is quiet"
        );
        discard_startup(&rx);
        let pixels = h.framebuffer_rgba();
        std::fs::write(&path, "[colors]\nbackground = \"#102030\"\n").unwrap();
        rx.recv_timeout(Duration::from_secs(5)).expect(
            "w5-211: theme producer must wake the idle host without unrelated input or tick",
        );
        let wake = h.app_mut().about_to_wait();
        assert_ne!(
            theme.peek().background,
            before,
            "the wake-driven drain applies before a forced tick"
        );
        assert!(
            !matches!(wake, openapp_platform::NextWake::Idle)
                || h.app().window_needs_redraw(window),
            "reload drain must schedule its frame before tick"
        );
        assert_eq!(
            h.framebuffer_rgba(),
            pixels,
            "no paint has been forced to manufacture liveness"
        );
        openapp_widgets_testkit::dump(&mut h, "w5-211/before").expect("scenario dump");
        let _ = h.tick();
        openapp_widgets_testkit::dump(&mut h, "w5-211/after").expect("scenario dump");
        assert_ne!(
            h.framebuffer_rgba(),
            pixels,
            "reload reaches the rendered frame"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ASYNC×I18nReloadWake; kind=ship-gate; mechanism=debounced Fluent reload fires the installed wake and the real umbrella about_to_wait applies the catalog before any forced tick
#[test]
fn catalog_file_reload_wakes_a_quiet_window_before_any_tick() {
    on_main(|| {
        let rx = wake_receiver();
        let dir = directory("catalog");
        let locale = dir.join("en-US");
        std::fs::create_dir_all(&locale).unwrap();
        let path = locale.join("app.ftl");
        std::fs::write(&path, "batch10-message = Old catalog\n").unwrap();
        let mut h = mount(
            WidgetApp::new(|| WidgetApp::root(openapp::text("Quiet catalog")))
                .translations(Catalogs::watched(&dir, [Locale::EN_US])),
        );
        let read = || {
            openapp_i18n::translate("batch10-message", &openapp_i18n::TranslationArgs::new())
                .into_owned()
        };
        assert_eq!(read(), "Old catalog");
        let window = h.window_id();
        assert!(
            !h.app().window_needs_redraw(window),
            "precondition: catalog window is quiet"
        );
        discard_startup(&rx);
        let pixels = h.framebuffer_rgba();
        std::fs::write(&path, "batch10-message = New catalog\n").unwrap();
        rx.recv_timeout(Duration::from_secs(5)).expect(
            "w5-211: catalog producer must wake the idle host without unrelated input or tick",
        );
        let _ = h.app_mut().about_to_wait();
        assert_eq!(
            read(),
            "New catalog",
            "the wake-driven catalog drain applies before a forced tick"
        );
        assert_eq!(
            h.framebuffer_rgba(),
            pixels,
            "no paint manufactured catalog liveness"
        );
    });
}
