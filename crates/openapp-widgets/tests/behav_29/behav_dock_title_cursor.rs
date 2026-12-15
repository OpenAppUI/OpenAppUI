//! Wave 5 V2 made the `DockPanel` title handle a real cursor producer: the
//! header subtree answers `CursorIcon::Move` because it is the composed drag
//! source for rearranging and floating a panel. The cursor-producer inventory
//! (`pointer_presentation_producers::cursor_producer_inventory_requires_explicit_accounting_for_new_sources`)
//! demands that every producer has a MOUNTED stationary-pointer acceptance and
//! a row in `docs/pointer-producer-coverage.md`; this module is that
//! acceptance. Both arms drive the real headless pointer through the public
//! `dock_area` / `dock_panel` builders and read the runtime's resolved cursor —
//! no derived geometry, no private hooks.
//!
//! SEAM-TEST-TAXONOMY: cell=D8 x L8; kind=behavioural; mechanism=stationary
//! pointer over the mounted title handle resolves Move and moving off it
//! resolves Default again.

use crate::common;
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{CursorIcon, WindowId};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{dock_area, dock_panel, DockArea, DockLayout};

fn mount() -> HeadlessHarness<WidgetApp> {
    let active = Signal::new(0usize);
    let tree = DockLayout::tabbed(
        vec![
            openapp_widgets::DockPanelId::named("1"),
            openapp_widgets::DockPanelId::named("2"),
        ],
        active,
    );
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            dock_area(tree)
                .panel(
                    dock_panel(
                        openapp_widgets::DockPanelId::named("1"),
                        common::test_box(120.0, 80.0),
                    )
                    .title("Outline"),
                )
                .panel(
                    dock_panel(
                        openapp_widgets::DockPanelId::named("2"),
                        common::test_box(120.0, 80.0),
                    )
                    .title("Inspector"),
                ),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 300.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// `(title text, content)` of the active panel, both real arena children the
/// header owns — the same lookup `behav_dock_title_layout` uses.
fn title_and_content(
    h: &HeadlessHarness<WidgetApp>,
    panel: openapp_widgets::DockPanelId,
) -> (WidgetId, WidgetId) {
    let runtime = h.app().runtime(WindowId::MAIN).expect("mounted runtime");
    let panel = DockArea::panel_node_id_for_test_support(runtime, runtime.root().unwrap(), panel)
        .expect("panel registered");
    let arena = runtime.arena();
    let mut children = Vec::new();
    arena.get(panel).unwrap().children(&mut children);
    let header = *children
        .iter()
        .find(|id| arena.get(**id).unwrap().type_name() == "DockPanelHeader")
        .expect("header is a real arena child");
    let content = *children
        .iter()
        .find(|id| **id != header)
        .expect("content is a separate child");
    let mut titles = Vec::new();
    arena.get(header).unwrap().children(&mut titles);
    assert_eq!(titles.len(), 1, "header owns exactly one title child");
    (titles[0], content)
}

fn centre(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

#[test]
fn stationary_pointer_over_dock_title_handle_resolves_move() {
    let mut h = mount();
    let (title, _) = title_and_content(&h, openapp_widgets::DockPanelId::named("1"));
    let title_rect = h.widget_bounds(title).expect("title handle is laid out");
    assert!(
        title_rect.size.width > 0.0 && title_rect.size.height > 0.0,
        "anti-vacuity: the title handle must have a real rect, got {title_rect:?}"
    );
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::Default,
        "before any pointer movement the window cursor is Default"
    );
    h.mouse_move(centre(title_rect));
    h.tick();
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::Move,
        "a stationary pointer over the title handle resolves the drag-source cursor"
    );
}

#[test]
fn moving_off_the_title_handle_resets_the_cursor() {
    let mut h = mount();
    let (title, content) = title_and_content(&h, openapp_widgets::DockPanelId::named("1"));
    let title_rect = h.widget_bounds(title).expect("title handle is laid out");
    let content_rect = h.widget_bounds(content).expect("panel content is laid out");
    assert!(
        !content_rect.contains(centre(title_rect)),
        "anti-vacuity: the two probe points must lie in different nodes"
    );
    h.mouse_move(centre(title_rect));
    h.tick();
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::Move,
        "over the handle"
    );
    h.mouse_move(centre(content_rect));
    h.tick();
    assert_eq!(
        h.last_resolved_cursor(),
        CursorIcon::Default,
        "the panel body declares no cursor, so leaving the handle resolves Default again"
    );
}
