//! Card `w6-05b2-i` — a pane whose list rows are MOUNTED nodes paints them
//! only through its runtime's paint walk: a bare `Renderable::paint` (a
//! detached [`crate::prepared_pane::PreparedPane`]) draws the pane's own
//! chrome, never its list child. Mount the pane as a window root, settle, and
//! paint the whole tree.
use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{Widget, WidgetApp};

/// Mount what `build` builds as the root of a `size` window (in the
/// instrument palette, under the inspector scope) and settle it.
pub fn mount<W: Widget + 'static>(
    build: impl FnOnce() -> W + 'static,
    size: Size,
) -> HeadlessHarness<WidgetApp> {
    let _inspector_scope = openapp_trace::DevToolsScopeGuard::new();
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(move || {
        WidgetApp::root(build())
    }));
    let mut harness = openapp_widgets_testkit::MountSpec::new(size)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = harness.tick();
    }
    harness
}

/// Paint the mounted tree's full frame into `painter`.
pub fn paint(harness: &mut HeadlessHarness<WidgetApp>, painter: &mut dyn Painter) {
    let _inspector_scope = openapp_trace::DevToolsScopeGuard::new();
    let window = harness.window_id();
    let runtime = harness.app_mut().runtime_mut(window).expect("pane runtime");
    runtime.mark_root_paint_dirty_window_scoped();
    runtime.paint(painter);
}
