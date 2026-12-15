//! Umbrella delegation must preserve B#17's symmetric door guards.
use openapp::{Appearance, Theme, WidgetApp};
use openapp_signals::{Signal, SignalRuntime};
fn make_app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(openapp::text("Branded appearance")))
}
fn must_conflict(build: impl FnOnce()) {
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)).is_err(),
        "umbrella theme/appearance/brand chain must reject contradictory choices"
    );
}
#[test]
fn umbrella_rejects_all_conflicting_orders() {
    openapp_test_worker::on_main(|| {
        must_conflict(|| {
            let _ = make_app().brand(|_| {}).theme(Signal::new(Theme::light()));
        });
        must_conflict(|| {
            let _ = make_app().theme(Signal::new(Theme::light())).brand(|_| {});
        });
        must_conflict(|| {
            let _ = make_app()
                .appearance(Appearance::Auto)
                .theme(Signal::new(Theme::light()));
        });
        must_conflict(|| {
            let _ = make_app()
                .theme(Signal::new(Theme::light()))
                .appearance(Appearance::Auto);
        });
    });
}
#[test]
fn branded_appearance_renders_both_reactive_choices() {
    openapp_test_worker::on_main(|| {
        let choice = Signal::new(Appearance::Light);
        let size = Signal::new(24.0);
        let brand_size = size.clone();
        let app = make_app()
            .brand(move |theme| theme.type_scale.body = brand_size.get())
            .appearance(choice.clone());
        let mut h = openapp_platform::headless::HeadlessHarness::new(
            app,
            openapp::Size {
                width: 360.0,
                height: 120.0,
            },
        );
        for _ in 0..3 {
            h.tick();
        }
        let directory = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/u4-b17");
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &directory.join("light"), None)
            .unwrap();
        choice.set(Appearance::Dark);
        size.set(28.0);
        SignalRuntime::flush();
        for _ in 0..3 {
            h.tick();
        }
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &directory.join("dark"), None)
            .unwrap();
    });
}
