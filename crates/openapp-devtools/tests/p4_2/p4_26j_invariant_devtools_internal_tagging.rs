//! dr-02 follow-up: origin attribution and production suppression replace the
//! retired devtools_internal boolean. Real DevTools-window frames must paint
//! pixels but never enter the inspected trace ring; inspected paint stays
//! attributed to MAIN. Uses the existing p4_8 production-dispatcher topology.

use openapp_devtools::{
    devtools_opened_window_id, install_devtools_with, open_devtools_window,
    with_current_subscriber, DevToolsConfig,
};
use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::window::{
    empty_window_handle_for_test_support, install_production_dispatcher_for_test_support,
};
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_trace::{TraceKind, TraceRecord};
use openapp_widget::WidgetApp;

pub(super) const SIZE: Size = Size {
    width: 1000.0,
    height: 650.0,
};

pub(super) fn two_windows() -> (WidgetApp, WindowId) {
    openapp_platform::window::take_open_window_request_count_for_test_support();
    let _dispatcher = install_production_dispatcher_for_test_support();
    let mut app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::text("inspected body")))
        .with_per_window_body(|_| {
            openapp_widget::build_arena::paint_build(openapp_devtools::build_devtools_root_widget)
        });
    let handle = install_devtools_with(DevToolsConfig::default());
    open_devtools_window(handle, openapp_platform::WindowId::MAIN)
        .expect("production dispatcher opens inspector");
    let window = devtools_opened_window_id().expect("opened inspector id");
    assert_ne!(window, WindowId::MAIN);
    app.window_created(
        window,
        &WindowConfig::default(),
        &empty_window_handle_for_test_support(window),
    );
    // The factory mounts the shell inside its instrument palette: the root is
    // the palette scope, the shell its child.
    assert_eq!(
        app.runtime(window).and_then(|r| r.root().and_then(|id| {
            let arena = r.arena();
            let mut children = Vec::new();
            arena.get(id)?.children(&mut children);
            children
                .first()
                .and_then(|shell| arena.get(*shell))
                .map(|w| w.type_name())
        })),
        Some("DevToolsRoot")
    );
    (app, window)
}

pub(super) fn records() -> Vec<TraceRecord> {
    with_current_subscriber(|sub| sub.records().cloned().collect()).expect("live inspected ring")
}

pub(super) fn paint_count(window: WindowId) -> usize {
    records()
        .iter()
        .filter(|r| {
            r.kind == TraceKind::SpanEnter
                && r.name == "widget::paint"
                && r.origin_window.raw() == window.raw().get()
        })
        .count()
}

pub(super) fn paint(app: &mut WidgetApp, window: WindowId) -> usize {
    let mut painter = MockPainter::new();
    app.draw(window, &mut painter, SIZE);
    painter.rect_fill_calls().count()
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=the production-opened DevTools runtime paints real chrome but the runtime's DevToolsScopeGuard suppresses its trace records before the inspected ring
#[test]
fn devtools_window_paint_is_suppressed_from_inspected_ring() {
    crate::common::on_main(|| {
        let (mut app, inspector) = two_windows();
        assert!(
            paint(&mut app, inspector) > 0,
            "the actual inspector must paint chrome, not pass by doing nothing"
        );
        assert!(
            !records()
                .iter()
                .any(|r| r.origin_window.raw() == inspector.raw().get()),
            "production inspector frames must not enter the inspected trace ring"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=the inspected runtime continues publishing real widget paint under its own origin when a separate production inspector is open
#[test]
fn inspected_window_paint_keeps_its_origin_with_devtools_open() {
    crate::common::on_main(|| {
        let (mut app, inspector) = two_windows();
        paint(&mut app, inspector);
        let before = paint_count(WindowId::MAIN);
        paint(&mut app, WindowId::MAIN);
        assert!(
            paint_count(WindowId::MAIN) > before,
            "inspected widget paint must remain observable with MAIN origin"
        );
        assert_eq!(
            paint_count(inspector),
            0,
            "inspected paint must not be attributed to the inspector"
        );
    });
}
