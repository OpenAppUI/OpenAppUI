//! The reactive window title travels with the window's config: a window opened
//! with `WindowConfig::title_signal(sig)` follows `sig` (the primary window the
//! same, through the config it is created with), so a window whose id the app
//! cannot know before it opens still gets a reactive title. The id-keyed
//! `WidgetApp::bind_window_title` builder is gone.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

struct Blank;
impl Renderable for Blank {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Blank {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn harness() -> HeadlessHarness<WidgetApp> {
    openapp_widget::test_support::MountSpec::new(Size {
        width: 320.0,
        height: 240.0,
    })
    .unpainted()
    .install(WidgetApp::new(|| WidgetApp::root(Blank)))
}

fn title_of(h: &HeadlessHarness<WidgetApp>, window: WindowId) -> Option<String> {
    h.app()
        .runtime(window)
        .and_then(|rt| rt.window_title_for_test_support())
}

fn follows_its_config_title(window: WindowId) {
    let mut h = harness();
    let name = Signal::new("Untitled".to_string());
    let config = WindowConfig::default().title_signal(name.clone());
    let handle = empty_window_handle_for_test_support(window);
    h.app_mut().window_created(window, &config, &handle);
    assert_eq!(
        title_of(&h, window).as_deref(),
        Some("Untitled"),
        "{window:?}: the window takes its config's reactive title when it is created"
    );
    name.set("report.md".to_string());
    let _ = h.tick();
    SignalRuntime::flush();
    assert_eq!(
        title_of(&h, window).as_deref(),
        Some("report.md"),
        "{window:?}: the window follows its config's title signal"
    );
}

#[test]
fn a_later_window_follows_its_config_title_signal() {
    on_main(|| follows_its_config_title(WindowId::from_raw(NonZeroU64::new(7).unwrap())));
}

#[test]
fn the_primary_window_follows_its_config_title_signal() {
    on_main(|| follows_its_config_title(WindowId::MAIN));
}

#[test]
fn the_id_keyed_title_builder_is_gone() {
    let src = include_str!("../../src/app.rs");
    assert!(
        !src.contains("pub fn bind_window_title(") && !src.contains("window_title_intents"),
        "the WindowId-keyed bind_window_title builder and its stash must be removed"
    );
}
