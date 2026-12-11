//! Native background samples follow the actual assembled Todo geometry.
use openapp_platform::headless::HeadlessHarness;

pub(super) fn right_column_background(harness: &HeadlessHarness<openapp::WidgetApp>) -> (u32, u32) {
    let app = harness.app();
    let runtime = app
        .inner()
        .runtime(app.primary_window())
        .expect("actual receiving window");
    let named = |name: &str| {
        // The PUBLISHED name (the runtime's one fold: a declared name, w5-160,
        // wins over the widget's own).
        let ids: Vec<_> = runtime
            .ax_hits()
            .into_iter()
            .filter_map(|hit| match hit.target {
                openapp_platform::AxTarget::Widget(id)
                    if hit.node.name.as_deref() == Some(name) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            ids.len(),
            1,
            "the assembled Todo fixture must contain one {name}"
        );
        ids[0]
    };
    let toolbar = runtime
        .native_bounds_for_test(named("Main toolbar"))
        .expect("live toolbar geometry");
    let clear = runtime
        .native_bounds_for_test(named("Clear Completed"))
        .expect("live action row geometry");
    let toolbar_bottom = toolbar.origin.y + toolbar.size.height;
    assert!(
        clear.origin.y - toolbar_bottom >= 4.0,
        "the actual column gap must contain a background sample"
    );
    let point = openapp_geo::Point::new(
        (toolbar.origin.x + toolbar.size.width * 0.5).floor(),
        ((toolbar_bottom + clear.origin.y) * 0.5).floor(),
    );
    assert!(point.x >= 0.0 && point.y > toolbar_bottom && point.y < clear.origin.y);
    assert!(
        !toolbar.contains(point) && !clear.contains(point),
        "background sample must exclude both painted controls"
    );
    (point.x as u32, point.y as u32)
}

// Sample the actual sidebar ground.
pub(super) fn sidebar_background(harness: &HeadlessHarness<openapp::WidgetApp>) -> (u32, u32) {
    let runtime = harness
        .app()
        .inner()
        .runtime(harness.app().primary_window())
        .expect("receiving runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name("Sidebar"));
    assert_eq!(ids.len(), 1, "the assembled fixture has one actual sidebar");
    let bounds = runtime
        .native_bounds_for_test(ids[0])
        .expect("sidebar is laid out");
    assert!(bounds.size.width > 24.0 && bounds.size.height > 24.0);
    let point = openapp_geo::Point::new(
        (bounds.origin.x + bounds.size.width * 0.25).floor(),
        (bounds.origin.y + bounds.size.height - 12.0).floor(),
    );
    assert!(
        bounds.contains(point),
        "sample belongs to the sidebar ground"
    );
    (point.x as u32, point.y as u32)
}
