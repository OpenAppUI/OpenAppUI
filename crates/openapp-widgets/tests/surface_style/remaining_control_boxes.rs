//! Specialized parts must share border reservation with their interaction geometry.
use openapp_geo::{Insets, Size};
use openapp_paint::Color;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{Border, BorderStyle, Style, Styleable};
use openapp_widget::DiscStyle;
use openapp_widget::Styled as _;
use openapp_widgets::{split_button, Menu};
use openapp_widgets_testkit::{mount, on_main};
fn border(width: f32) -> Border {
    Border::new(width, BorderStyle::Solid, Color::from_rgba_u32(0))
}

#[test]
fn menu_anchor_reserves_panel_border_and_padding() {
    on_main(|| {
        // styleable-adoption family 4 RE-POINT: the panel is the menu's base
        // slot (it retired `panel_style`).
        let menu = Menu::new(vec![MenuItem::item(
            "Open",
            None,
            "u48.fixture.crates.openapp-widgets.tests.surface_style.remaining_control_boxes.rs:24",
            openapp_signals::Event::new(),
        )])
        .border(border(6.0))
        .padding(Insets::uniform(3.0));
        let source = openapp_signals::Signal::new(Some(openapp_geo::space::Rect::new(
            20.0, 30.0, 200.0, 80.0,
        )));
        menu.bind_committed_bounds_for_test(&source);
        let row = menu.row_anchor_rect(0).unwrap();
        assert_eq!(
            row.origin.x, 0.0,
            "owner-local attachment spans the outer panel"
        );
        assert_eq!(
            row.origin.y, 9.0,
            "owner-local row reserves border plus padding"
        );
        assert_eq!(row.size.width, 200.0, "submenu opens beyond the border");
    });
}

#[test]
fn menu_mounted_rows_use_the_same_inner_band_as_anchors() {
    on_main(|| {
        let h = mount(
            Size {
                width: 200.0,
                height: 80.0,
            },
            || {
                Menu::new(vec![MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.surface_style.remaining_control_boxes.rs:45", openapp_signals::Event::new())])
                    .border(border(6.0))
                    .padding(Insets::uniform(3.0))
            },
        );
        // Card `w6-05b1` RE-POINT (not a weakening): the rows are the Menu's
        // accessibility ITEMS (the `MenuRow` arena children are retired); an
        // item's published frame is the band it paints and is hit at.
        let rows: Vec<_> = h
            .ax_hits()
            .into_iter()
            .filter(|hit| hit.node.role == openapp_a11y::AxRole::MenuItem)
            .filter_map(|hit| hit.bounds)
            .collect();
        assert!(
            rows.iter()
                .any(|b| b.origin.x == 9.0 && b.origin.y == 9.0 && b.size.width == 182.0),
            "rows: {rows:?}"
        );
    });
}

#[test]
fn split_button_children_reserve_outer_border() {
    on_main(|| {
        let h = mount(
            Size {
                width: 200.0,
                height: 40.0,
            },
            || {
                split_button(
                    Signal::new(false),
                    MenuDef::new("Actions", vec![MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.surface_style.remaining_control_boxes.rs:78", openapp_signals::Event::new())]),
                )
                .style(Style::default().with_border(border(6.0)))
            },
        );
        let bounds = h.annotations().bounds;
        assert!(
            bounds
                .iter()
                .any(|(_, b)| b.origin.x == 6.0 && b.origin.y == 6.0),
            "children: {bounds:?}"
        );
    });
}

#[test]
fn slider_thumb_border_is_inside_the_existing_drag_disk() {
    on_main(|| {
        use crate::surface_recorder::Recorder;
        use openapp_paint::{test_support::mock::PaintCall, Paint};
        use openapp_widget::{Runtime, Widget};
        let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
        let ink = Color::rgb(201, 29, 113);
        let widget = rt.scope_run(|| {
            let mut ring = border(2.0);
            ring.color = ink.into();
            openapp_widgets::slider(Signal::new(0.5)).thumb_style(DiscStyle::new().border(ring))
        });
        let widget: Box<dyn Widget> = Box::new(widget);
        let (id, _) = rt.insert_dyn_scoped(widget);
        rt.set_root(id);
        rt.layout(Size {
            width: 200.0,
            height: 40.0,
        });
        let mut painter = Recorder::default();
        rt.paint(&mut painter);
        let outer_radius = painter
            .circles
            .iter()
            .map(|(_, r)| *r)
            .chain(painter.mock.calls.iter().filter_map(|call| match call {
                PaintCall::FillRrect { rect, radius, .. }
                    if rect.size.width == rect.size.height && *radius == rect.size.width * 0.5 =>
                {
                    Some(*radius)
                }
                _ => None,
            }))
            .fold(0.0_f32, f32::max);
        assert_eq!(
            outer_radius, 8.0,
            "the painted primary disc retains the stock drag radius"
        );
        let strokes: Vec<_> = painter
            .mock
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::StrokeRrect {
                    rect,
                    paint: Paint::Solid(c),
                    ..
                } if *c == ink => Some(*rect),
                _ => None,
            })
            .collect();
        assert_eq!(strokes.len(), 1);
        assert_eq!(
            strokes[0].size.width,
            2.0 * outer_radius - 2.0,
            "border centerline must be inside the fixed disk"
        );
    });
}

#[test]
fn split_button_child_hover_updates_border_reservation_via_runtime_state() {
    on_main(|| {
        use openapp_signals::SignalRuntime;
        use openapp_widget::{pseudo, Runtime};
        let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
        let widget = rt.scope_run(|| {
            split_button(
                Signal::new(false),
                MenuDef::new("Actions", vec![MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.surface_style.remaining_control_boxes.rs:196", openapp_signals::Event::new())]),
            )
            .style(Style::default().with_border(border(2.0)))
            .hover_style(Style::default().with_border(border(6.0)))
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        rt.layout(Size {
            width: 200.0,
            height: 40.0,
        });
        let mut children = Vec::new();
        rt.arena().get(root).unwrap().children(&mut children);
        let primary = children[0];
        let before = rt.bounds_for_test_support().get(primary).unwrap();
        assert_eq!(before.origin.x, 2.0);
        // This raw Runtime subject pins geometry before paint, so dispatch
        // real input without adding a painted frame.
        let hover_bounds = rt
            .bounds_for_test_support()
            .get(primary)
            .expect("hover target bounds");
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::Point::new(
                    hover_bounds.origin.x + hover_bounds.size.width * 0.5,
                    hover_bounds.origin.y + hover_bounds.size.height * 0.5,
                ),
                modifiers: openapp_platform::Modifiers::default(),
            }
            .build(),
        );
        assert_ne!(
            rt.arena().pseudo_state_bits(primary) & pseudo::HOVER,
            0,
            "actual pointer dispatch must hover the measured owner"
        );
        SignalRuntime::flush();
        rt.apply_pending_signal_dirty();
        rt.layout(Size {
            width: 200.0,
            height: 40.0,
        });
        assert_eq!(
            rt.bounds_for_test_support().get(primary).unwrap().origin.x,
            6.0
        );
    });
}
