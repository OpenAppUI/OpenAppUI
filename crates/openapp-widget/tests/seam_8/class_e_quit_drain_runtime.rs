//! Commands and native attempts use one run-owned policy while the app is alive.
use openapp_platform::{EventResult, QuitDecision, QuitDriver, QuitPolicy, QuitReason, UiEvent};
use openapp_test_worker::on_main;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) struct Blank;
impl Renderable for Blank {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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
    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        _: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
}
pub(super) fn reset() {
    let mut registry = openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(&mut registry, openapp_platform::__test_resets())
        .unwrap();
    registry
        .reset_selected(&[
            "openapp_platform::app::quit",
            "openapp_platform::app::os_quit",
        ])
        .unwrap();
}
#[test]
fn direct_quit_request_obeys_the_same_live_window_policy() {
    on_main(|| {
        reset();
        let mut driver = QuitDriver::new(
            WidgetApp::new(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Decide(Rc::new(|_| QuitDecision::Cancel))),
        );
        openapp_platform::request_quit();
        assert_eq!(driver.update(), QuitDecision::Cancel);
        assert!(
            !openapp_platform::quit_requested(),
            "cancel consumes this attempt without committing"
        );
        driver.with_app(|_| ());
        drop(driver);
        reset();
    });
}
#[test]
fn menu_command_uses_one_policy_query_then_final_cleanup() {
    on_main(|| {
        reset();
        let events = Rc::new(RefCell::new(Vec::new()));
        let (q, f) = (events.clone(), events.clone());
        let mut driver = QuitDriver::new(
            WidgetApp::new(|| WidgetApp::root(Blank))
                .quit_policy(QuitPolicy::Decide(Rc::new(move |reason| {
                    q.borrow_mut().push(format!("query:{reason:?}"));
                    QuitDecision::Allow
                })))
                .on_final_teardown(move || f.borrow_mut().push("final".into())),
        );
        openapp_platform_services::dispatch_menu_role(openapp_platform_services::MenuRole::Quit);
        assert_eq!(driver.update(), QuitDecision::Allow);
        assert_eq!(*events.borrow(), ["query:Command", "final"]);
        assert!(driver.native_quit(QuitReason::Command));
        assert_eq!(
            events.borrow().len(),
            2,
            "a committed attempt cannot query or finalize twice"
        );
        drop(driver);
        reset();
    });
}
#[test]
fn cancelled_confirmation_can_save_and_request_a_fresh_attempt() {
    on_main(|| {
        reset();
        let saved = Rc::new(Cell::new(false));
        let count = Rc::new(Cell::new(0));
        let (s, c) = (saved.clone(), count.clone());
        let mut driver = QuitDriver::new(WidgetApp::new(|| WidgetApp::root(Blank)).quit_policy(
            QuitPolicy::Decide(Rc::new(move |reason| {
                assert_eq!(reason, QuitReason::Command);
                c.set(c.get() + 1);
                if s.get() {
                    QuitDecision::Allow
                } else {
                    QuitDecision::Cancel
                }
            })),
        ));
        openapp_platform::request_quit();
        assert_eq!(driver.update(), QuitDecision::Cancel);
        driver.with_app(|_| saved.set(true));
        openapp_platform::request_quit();
        assert_eq!(driver.update(), QuitDecision::Allow);
        assert_eq!(count.get(), 2);
        drop(driver);
        reset();
    });
}
#[test]
fn burst_commands_coalesce_and_default_policy_allows() {
    on_main(|| {
        reset();
        let mut driver = QuitDriver::new(WidgetApp::new(|| WidgetApp::root(Blank)));
        openapp_platform::request_quit();
        openapp_platform::request_quit();
        assert_eq!(driver.update(), QuitDecision::Allow);
        assert_eq!(driver.update(), QuitDecision::Cancel);
        drop(driver);
        reset();
    });
}
