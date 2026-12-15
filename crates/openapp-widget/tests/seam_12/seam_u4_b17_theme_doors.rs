//! Appendix B #17 RED-first: custom theme conflicts with appearance/brand in both orders.
use openapp_geo::Size;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Appearance, PaintCtx, Renderable, Widget, WidgetApp};

struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, _out: &mut Vec<openapp_geo::WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "ThemeDoorLeaf"
    }
}
fn make_app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(Leaf))
}
fn must_conflict(build: impl FnOnce()) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build));
    assert!(
        result.is_err(),
        "custom theme and appearance/brand must reject the contradictory chain"
    );
}
#[test]
fn brand_then_custom_theme_is_rejected() {
    openapp_test_worker::on_main(|| {
        must_conflict(|| {
            let _app = make_app().brand(|_| {}).theme(Signal::new(Theme::light()));
        });
    });
}
#[test]
fn custom_theme_then_brand_is_rejected() {
    openapp_test_worker::on_main(|| {
        must_conflict(|| {
            let _app = make_app().theme(Signal::new(Theme::light())).brand(|_| {});
        });
    });
}
#[test]
fn appearance_then_custom_theme_is_rejected() {
    openapp_test_worker::on_main(|| {
        must_conflict(|| {
            let _app = make_app()
                .appearance(Appearance::Dark)
                .theme(Signal::new(Theme::light()));
        });
    });
}
#[test]
fn custom_theme_then_appearance_is_rejected() {
    openapp_test_worker::on_main(|| {
        must_conflict(|| {
            let _app = make_app()
                .theme(Signal::new(Theme::light()))
                .appearance(Appearance::Dark);
        });
    });
}
#[test]
fn appearance_and_brand_compose_and_the_choice_stays_reactive() {
    openapp_test_worker::on_main(|| {
        let choice = Signal::new(Appearance::Light);
        let app = make_app()
            .appearance(choice.clone())
            .brand(|theme| theme.type_scale.body = 24.0);
        SignalRuntime::flush();
        let main = openapp_platform::WindowId::MAIN;
        assert!(!app.runtime(main).unwrap().app_theme_for_test().is_dark());
        assert_eq!(
            app.runtime(main)
                .unwrap()
                .app_theme_for_test()
                .type_scale
                .body,
            24.0
        );
        choice.set(Appearance::Dark);
        SignalRuntime::flush();
        assert!(app.runtime(main).unwrap().app_theme_for_test().is_dark());
        assert_eq!(
            app.runtime(main)
                .unwrap()
                .app_theme_for_test()
                .type_scale
                .body,
            24.0
        );
        let reverse = make_app().brand(|_| {}).appearance(Appearance::Dark);
        assert!(reverse.has_theme());
    });
}

#[test]
fn custom_replacement_default_auto_and_no_theme_guards_are_preserved() {
    openapp_test_worker::on_main(|| {
        let light = Signal::new(Theme::light());
        let dark = Signal::new(Theme::dark());
        let app = make_app().theme(light.clone()).theme(dark.clone());
        SignalRuntime::flush();
        assert!(app
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .app_theme_for_test()
            .is_dark());
        light.set(Theme::dark());
        dark.set(Theme::light());
        SignalRuntime::flush();
        assert!(!app
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .app_theme_for_test()
            .is_dark());
        assert!(!make_app().theme_explicitly_disabled());
        must_conflict(|| {
            let _ = make_app().no_theme().appearance(Appearance::Auto);
        });
        must_conflict(|| {
            let _ = make_app().brand(|_| {}).no_theme();
        });
    });
}
