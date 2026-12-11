//! A window opened after startup gets its own detached presenters through
//! `WidgetApp::with_per_window_detached`, the door an app still holds once
//! `run_app` owns the app.
//!
//! Each test opens windows the way the platform does after
//! `WindowHandle::open`: `App::create_window`, then `App::window_created`.
//! A tooltip presenter built by the door shows the hovered control's tooltip
//! in the window it was built for and in no other; a toast queue built by the
//! door presents a toast shown in its window.
#![forbid(unsafe_code)]

use std::{cell::RefCell, rc::Rc, time::Duration};

use openapp::{
    text, Button, Point, Size, Toast, ToastQueue, TooltipOverlay, WidgetApp, WindowConfig,
    WindowHandle, WindowId,
};
use openapp_platform::app::App;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_test_worker::on_main;

const VIEW: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn open(app: &mut WidgetApp) -> (WindowId, WindowHandle) {
    let config = WindowConfig::default();
    let id = App::create_window(app, config.clone());
    let handle = empty_window_handle_for_test_support(id);
    App::window_created(app, id, &config, &handle);
    (id, handle)
}

fn frame(app: &mut WidgetApp, window: WindowId) {
    App::draw(
        app,
        window,
        &mut openapp_paint::test_support::MockPainter::new(),
        VIEW,
    );
}

fn hover(app: &mut WidgetApp, window: WindowId) {
    App::on_event(
        app,
        window,
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(5.0, 5.0),
            modifiers: Default::default(),
        }
        .build(),
    );
    frame(app, window);
}

/// The text of every tooltip bubble `window` publishes.
fn tooltips(app: &WidgetApp, window: WindowId) -> Vec<String> {
    App::ax_hits(app, window)
        .unwrap_or_default()
        .into_iter()
        .filter(|hit| {
            hit.node.role == openapp_a11y::AxRole::Generic
                && hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
        })
        .filter_map(|hit| hit.node.name)
        .collect()
}

fn announced(app: &WidgetApp, window: WindowId, label: &str) -> usize {
    App::ax_hits(app, window)
        .unwrap_or_default()
        .iter()
        .filter(|hit| hit.announced_label.as_deref() == Some(label))
        .count()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=window_created installs each registered per-window presenter in the runtime of a window the per-window body factory serves, once, with that window's handle
#[test]
fn a_window_opened_later_shows_its_own_tooltips() {
    on_main(|| {
        let built = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&built);
        let mut app = WidgetApp::new(|| WidgetApp::root(Button::new("Main").tooltip("main tip")))
            .with_per_window_body(|_| Box::new(Button::new("Document").tooltip("document tip")))
            .with_per_window_detached(move |window| {
                seen.borrow_mut().push(window.id());
                let mut overlay = TooltipOverlay::new();
                overlay.set_delay(Duration::ZERO);
                overlay
            });
        let main = app.primary_window();
        assert!(
            built.borrow().is_empty(),
            "the app's own window is not a later window: it takes with_detached"
        );

        let (first, _) = open(&mut app);
        let (second, _) = open(&mut app);
        assert_eq!(
            *built.borrow(),
            [first, second],
            "one presenter per opened window, built with that window's handle"
        );
        for window in [main, first, second] {
            frame(&mut app, window);
        }

        hover(&mut app, first);
        assert_eq!(tooltips(&app, first), ["document tip"]);
        assert!(
            tooltips(&app, second).is_empty(),
            "the second window's presenter saw no pointer"
        );
        hover(&mut app, second);
        assert_eq!(tooltips(&app, second), ["document tip"]);

        // Control: the same hover in a window without a presenter shows nothing.
        hover(&mut app, main);
        assert!(
            tooltips(&app, main).is_empty(),
            "this door installed nothing in the app's own window"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=behavioural; mechanism=a ToastQueue::for_window built by the per-window presenter door is both registered for and mounted in the opened window, so Toast::show_in presents there
#[test]
fn a_window_opened_later_presents_its_own_toasts() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let mut app = WidgetApp::new(|| WidgetApp::root(text("Main")))
            .with_per_window_body(|_| Box::new(text("Document")))
            .with_per_window_detached(ToastQueue::for_window);
        let main = app.primary_window();
        let (document, handle) = open(&mut app);
        for window in [main, document] {
            frame(&mut app, window);
        }

        Toast::info("Saved")
            .duration(Duration::from_secs(600))
            .show_in(&handle);
        for window in [main, document] {
            frame(&mut app, window);
        }
        openapp_widget::animation::set_reduce_motion_for_test(false);

        assert_eq!(
            announced(&app, document, "Saved"),
            1,
            "the toast is presented in the window it was shown in"
        );
        assert_eq!(announced(&app, main, "Saved"), 0);
    });
}
