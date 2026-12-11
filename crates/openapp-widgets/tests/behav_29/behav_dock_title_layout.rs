//! Dock title descendants respect inactive slots and constrained panel bounds.
use crate::common;
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{dock_area, dock_panel, DockArea, DockLayout};

fn mount(
    active_index: usize,
    second_title: &str,
    size: Size,
) -> (HeadlessHarness<WidgetApp>, Signal<usize>) {
    let active = Signal::new(active_index);
    let tree = DockLayout::tabbed(
        vec![
            openapp_widgets::DockPanelId::named("1"),
            openapp_widgets::DockPanelId::named("2"),
        ],
        active.clone(),
    );
    let second_title = second_title.to_owned();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            dock_area(tree)
                .panel(
                    dock_panel(
                        openapp_widgets::DockPanelId::named("1"),
                        common::test_box(20.0, 20.0),
                    )
                    .title("First title"),
                )
                .panel(
                    dock_panel(
                        openapp_widgets::DockPanelId::named("2"),
                        common::test_box(20.0, 20.0),
                    )
                    .title(second_title),
                ),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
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
    (h, active)
}

fn parts(
    h: &HeadlessHarness<WidgetApp>,
    panel: openapp_widgets::DockPanelId,
) -> (WidgetId, WidgetId, WidgetId, WidgetId) {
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
        .expect("content remains a separate child");
    let mut titles = Vec::new();
    arena.get(header).unwrap().children(&mut titles);
    assert_eq!(titles.len(), 1, "header owns one text child");
    assert_eq!(arena.get(titles[0]).unwrap().type_name(), "Text");
    (panel, header, titles[0], content)
}

fn rect(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id).expect("committed widget bounds")
}
fn center(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

#[test]
fn inactive_title_neither_paints_nor_hits_and_switching_erases_old_title() {
    common::on_main(|| {
        let size = Size {
            width: 280.0,
            height: 140.0,
        };
        let (mut h, active) = mount(0, "Second title", size);
        let (a, a_header, _, _) = parts(&h, openapp_widgets::DockPanelId::named("1"));
        let (b, b_header, b_text, _) = parts(&h, openapp_widgets::DockPanelId::named("2"));
        assert!(rect(&h, a_header).size.height > 0.0);
        assert_eq!(
            rect(&h, b).size,
            Size {
                width: 0.0,
                height: 0.0
            }
        );
        // w3-32 — the inactive panel is placed HIDDEN, and a hidden subtree is
        // not laid out: its never-shown header has no committed rect (or a
        // zero one). That it neither paints nor hits is pinned below.
        assert!(
            h.widget_bounds(b_header)
                .is_none_or(|r| r.size.width == 0.0 && r.size.height == 0.0),
            "the inactive header occupies space: {:?}",
            h.widget_bounds(b_header)
        );
        let chain = h.hit_chain(center(rect(&h, a_header)));
        assert!(
            chain.iter().any(|hit| hit.widget == a_header),
            "active header is hittable"
        );
        assert!(chain
            .iter()
            .all(|hit| hit.widget != b && hit.widget != b_header && hit.widget != b_text));
        let initial = h.framebuffer_rgba();
        // Changing only an inactive title must not alter any painted pixel.
        let (mut different_hidden, _) = mount(
            0,
            "A much longer invisible title with different glyphs",
            size,
        );
        assert!(
            initial == different_hidden.framebuffer_rgba(),
            "inactive title cannot leak ink outside its zero slot"
        );

        active.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            rect(&h, a).size,
            Size {
                width: 0.0,
                height: 0.0
            }
        );
        // w3-32 — the now-inactive panel is placed HIDDEN; its subtree is not
        // re-solved, so its header keeps the rect of its last solve, and it is
        // out of sight: a point on that rect reaches neither the header nor
        // anything under it (its paint is pinned by the fresh-mount frame below).
        if let Some(old) = h.widget_bounds(a_header) {
            assert!(
                h.hit_chain(center(old))
                    .iter()
                    .all(|hit| hit.widget != a && hit.widget != a_header),
                "the hidden panel's old header is still hit"
            );
        }
        assert!(rect(&h, b_header).size.height > 0.0);
        let switched = h.framebuffer_rgba();
        assert!(initial != switched, "active title actually changed");
        let (mut fresh_second, _) = mount(1, "Second title", size);
        assert!(
            switched == fresh_second.framebuffer_rgba(),
            "tab switch leaves no old-title paint behind"
        );
    });
}

#[test]
fn title_and_content_stay_within_a_panel_smaller_than_the_title_minimum() {
    common::on_main(|| {
        let (h, _) = mount(
            0,
            "Inactive title",
            Size {
                width: 18.0,
                height: 9.0,
            },
        );
        let (panel, header, _, content) = parts(&h, openapp_widgets::DockPanelId::named("1"));
        let panel = rect(&h, panel);
        let header_rect = rect(&h, header);
        let content_rect = rect(&h, content);
        for child in [header_rect, content_rect] {
            assert!(child.size.width >= 0.0 && child.size.height >= 0.0);
            assert!(child.origin.x >= panel.origin.x && child.origin.y >= panel.origin.y);
            assert!(child.origin.x + child.size.width <= panel.origin.x + panel.size.width);
            assert!(child.origin.y + child.size.height <= panel.origin.y + panel.size.height);
        }
        assert!(
            header_rect.size.height > 0.0,
            "tiny panel still exposes a bounded title handle"
        );
        let chain = h.hit_chain(center(header_rect));
        assert!(chain.iter().any(|hit| hit.widget == header));
        assert!(
            h.hit_chain(Point::new(
                panel.origin.x + 1.0,
                panel.origin.y + panel.size.height + 1.0
            ))
            .is_empty(),
            "clipped title descendants cannot receive pointer hits outside the panel"
        );
    });
}

#[test]
fn ordinary_panel_reserves_usable_content_below_its_title() {
    common::on_main(|| {
        let (h, _) = mount(
            0,
            "Inactive",
            Size {
                width: 280.0,
                height: 140.0,
            },
        );
        let (panel, header, _, content) = parts(&h, openapp_widgets::DockPanelId::named("1"));
        let panel = rect(&h, panel);
        let header_rect = rect(&h, header);
        let content_rect = rect(&h, content);
        assert!(header_rect.size.height > 0.0 && header_rect.size.height < panel.size.height,
            "title must not consume the whole ordinary panel: header={header_rect:?}, panel={panel:?}");
        assert!(
            content_rect.size.width > 0.0 && content_rect.size.height > 0.0,
            "content retains a usable region below the title: {content_rect:?}"
        );
        assert!(header_rect.origin.y + header_rect.size.height <= content_rect.origin.y);
        let hits = h.hit_chain(center(content_rect));
        assert!(
            hits.iter().any(|hit| hit.widget == content),
            "content remains a live hit target"
        );
        assert!(
            hits.iter().all(|hit| hit.widget != header),
            "header drag source is outside content hit path"
        );
    });
}
