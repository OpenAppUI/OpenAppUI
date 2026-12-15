//! Actual distinct app windows own their detached Tooltip target and timer state.
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_widget::{OverlayOrigin, WidgetApp};
use openapp_widgets::{Button, TooltipOverlay};
use openapp_widgets_testkit::on_main;
use std::{
    cell::RefCell,
    num::NonZeroU64,
    rc::Rc,
    time::{Duration, Instant},
};

const VIEW: Size = Size {
    width: 160.0,
    height: 80.0,
};
fn window(seed: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(seed).unwrap())
}
fn app() -> WidgetApp {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    WidgetApp::new_once(|| WidgetApp::root(Button::new("primary")))
}
fn body(app: &mut WidgetApp, window: WindowId, text: &str) -> WidgetId {
    let text = text.to_owned();
    app.set_body(window, move || {
        WidgetApp::root(Button::new("Button").tooltip(text))
    });
    app.window_created(
        window,
        &WindowConfig::default(),
        &openapp_platform::window::empty_window_handle_for_test_support(window),
    );
    frame(app, window);
    app.runtime(window)
        .unwrap()
        .root()
        .expect("real receiving-window body")
}
fn mounted(
    app: &mut WidgetApp,
    window: WindowId,
    text: &str,
    delay: Duration,
) -> (TooltipOverlay, WidgetId) {
    let id = body(app, window, text);
    let retained = Rc::new(RefCell::new(None));
    let output = retained.clone();
    app.install_detached(window, OverlayOrigin::Window, move || {
        let mut overlay = TooltipOverlay::new();
        overlay.set_delay(delay);
        *output.borrow_mut() = Some(overlay.clone());
        overlay
    });
    frame(app, window);
    let overlay = retained
        .borrow_mut()
        .take()
        .expect("factory ran in receiving runtime");
    (overlay, id)
}
fn frame(app: &mut WidgetApp, window: WindowId) {
    app.draw(
        window,
        &mut openapp_paint::test_support::MockPainter::new(),
        VIEW,
    );
}
fn hover(app: &mut WidgetApp, window: WindowId) {
    app.runtime_mut(window).unwrap().dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(5.0, 5.0),
            modifiers: Default::default(),
        }
        .build(),
    );
    frame(app, window);
}
fn labels(app: &WidgetApp, window: WindowId) -> Vec<String> {
    app.runtime(window)
        .unwrap()
        .ax_hits()
        .into_iter()
        .filter(|hit| {
            hit.node.role == openapp_a11y::AxRole::Generic
                && hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
        })
        .map(|hit| hit.node.name.expect("visible Tooltip carries target text"))
        .collect()
}

#[test]
fn tooltip_registration_routes_per_window_and_evicts_on_close() {
    on_main(|| {
        let mut app = app();
        let a = window(41);
        let b = window(42);
        let (first, id_a) = mounted(&mut app, a, "first", Duration::ZERO);
        let (second, id_b) = mounted(&mut app, b, "second", Duration::ZERO);
        assert_ne!(
            id_a, id_b,
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );
        assert_ne!(a, b, "the presenters belong to distinct real windows");
        hover(&mut app, a);
        assert_eq!(labels(&app, a), ["first"]);
        assert!(labels(&app, b).is_empty());
        hover(&mut app, b);
        assert_eq!(labels(&app, b), ["second"]);
        assert_eq!(labels(&app, a), ["first"]);
        assert!(app.on_window_close(a));
        assert!(
            !app.has_runtime(a),
            "closing the actual owner retires its arena and mount bindings"
        );
        assert_eq!(labels(&app, b), ["second"]);
        // A retained handle must not carry the closed window's target into a
        // fresh real mount. No pointer has entered this replacement window.
        let replacement_a = window(43);
        body(&mut app, replacement_a, "replacement first");
        app.install_detached(replacement_a, OverlayOrigin::Window, move || first);
        frame(&mut app, replacement_a);
        assert!(labels(&app, replacement_a).is_empty());
        assert!(app.on_window_close(b));
        assert!(!app.has_runtime(b));
        let replacement_b = window(46);
        body(&mut app, replacement_b, "replacement second");
        app.install_detached(replacement_b, OverlayOrigin::Window, move || second);
        frame(&mut app, replacement_b);
        assert!(labels(&app, replacement_b).is_empty());
    });
}

#[test]
fn tooltip_deadline_requests_paint_only_for_its_owning_window() {
    on_main(|| {
        let now = Instant::now();

        let _clock = openapp_platform::clock_scope::ClockOwner::new();
        _clock.set(now);
        let mut app = app();
        let a = window(44);
        let b = window(45);
        let (_, id_a) = mounted(&mut app, a, "first", Duration::from_millis(500));
        let (_, id_b) = mounted(&mut app, b, "second", Duration::ZERO);
        assert_ne!(
            id_a, id_b,
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );
        hover(&mut app, a);
        frame(&mut app, b);
        // Settle at the same frozen instant; persistent pre-deadline repaint still fails this bounded control.
        for _ in 0..3 {
            if !app.window_needs_redraw(a) {
                break;
            }
            frame(&mut app, a);
        }
        assert!(!app.window_needs_redraw(a));
        assert!(!app.window_needs_redraw(b));
        let deadline = now + Duration::from_millis(500);
        _clock.set(deadline);
        assert!(
            !app.runtime(b).unwrap().advance_intervals_at(deadline).0,
            "a sibling runtime cannot fire the first window's timer"
        );
        assert!(
            app.runtime(a).unwrap().advance_intervals_at(deadline).0,
            "the receiving runtime owns the exact dwell deadline"
        );
        assert!(app.window_needs_redraw(a));
        assert!(
            !app.window_needs_redraw(b),
            "tooltip expiry must not wake the sibling window"
        );
        frame(&mut app, a);
        assert_eq!(labels(&app, a), ["first"]);
        assert!(labels(&app, b).is_empty());
    });
}
