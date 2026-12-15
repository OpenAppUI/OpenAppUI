//! Acceptance contracts for the coordinated specialized-geometry wave.
//! Prep-stage failures are recorded in the plan, never added to known-red.
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::HairlineStyle;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{Orientation, Splitter};
use openapp_widgets_testkit::{on_main, test_box};

fn pane_rects(
    binary: bool,
    vertical: bool,
    extent: f32,
    gutter: f32,
    mins: Vec<f32>,
    weights: Vec<f32>,
) -> Vec<Rect> {
    let mut rt = Runtime::new(WindowId::MAIN);
    let axis = if vertical {
        Orientation::Vertical
    } else {
        Orientation::Horizontal
    };
    let widget: Box<dyn Widget> = rt.scope_run(|| -> Box<dyn Widget> {
        if binary {
            Box::new(
                Splitter::new_boxed(vec![
                    (test_box(0.0, 0.0)).into_boxed_widget(),
                    (test_box(0.0, 0.0)).into_boxed_widget(),
                ])
                .orientation(axis)
                .sizes(Signal::new(vec![
                    weights[0] / (weights[0] + weights[1]),
                    1.0 - (weights[0] / (weights[0] + weights[1])),
                ]))
                .mins(vec![mins[0], mins[1]])
                .divider_style(HairlineStyle::new().thickness(gutter)),
            )
        } else {
            Box::new(
                Splitter::new((0..weights.len()).map(|_| test_box(0.0, 0.0)).collect())
                    .orientation(axis)
                    .sizes(Signal::new(weights))
                    .mins(mins)
                    .divider_style(HairlineStyle::new().thickness(gutter)),
            )
        }
    });
    let (root, _) = rt.insert_dyn_scoped(widget);
    rt.set_root(root);
    rt.layout(if vertical {
        Size {
            width: 100.0,
            height: extent,
        }
    } else {
        Size {
            width: extent,
            height: 100.0,
        }
    });
    let mut ids = vec![];
    rt.arena().get(root).unwrap().children(&mut ids);
    ids.into_iter()
        .map(|id| rt.bounds_for_test_support().get(id).unwrap())
        .collect()
}
fn check(
    binary: bool,
    vertical: bool,
    extent: f32,
    gutter: f32,
    mins: Vec<f32>,
    weights: Vec<f32>,
    expected: Vec<f32>,
) {
    on_main(move || {
        let rects = pane_rects(binary, vertical, extent, gutter, mins, weights);
        assert_eq!(rects.len(), expected.len());
        let mut cursor = 0.0;
        for (i, (r, want)) in rects.iter().zip(expected).enumerate() {
            let (start, len) = if vertical {
                (r.origin.y, r.size.height)
            } else {
                (r.origin.x, r.size.width)
            };
            assert!(
                (len - want).abs() < 1.1,
                "pane {i}: expected {want}, got {len}; {rects:?}"
            );
            assert!(
                (start - cursor).abs() < 1.1,
                "pane {i} gap/origin: {rects:?}"
            );
            assert!(len >= 0.0 && start + len <= extent + 1.1);
            cursor = start + len + gutter;
        }
    });
}
#[test]
fn specialized_wave_splitview_equal_nonbinding_mins() {
    check(
        true,
        false,
        1000.0,
        0.0,
        vec![200.0, 100.0],
        vec![1.0, 1.0],
        vec![500.0, 500.0],
    );
}
#[test]
fn specialized_wave_splitter_equal_nonbinding_mins() {
    check(
        false,
        false,
        1000.0,
        0.0,
        vec![200.0, 100.0],
        vec![1.0, 1.0],
        vec![500.0, 500.0],
    );
}
#[test]
fn specialized_wave_splitview_gutter_before_ratio() {
    check(
        true,
        false,
        1000.0,
        20.0,
        vec![0.0, 0.0],
        vec![1.0, 1.0],
        vec![490.0, 490.0],
    );
}
#[test]
fn specialized_wave_splitter_gutter_before_ratio() {
    check(
        false,
        false,
        1000.0,
        20.0,
        vec![0.0, 0.0],
        vec![1.0, 1.0],
        vec![490.0, 490.0],
    );
}
#[test]
fn specialized_wave_splitview_vertical_gutter() {
    check(
        true,
        true,
        1000.0,
        20.0,
        vec![0.0, 0.0],
        vec![1.0, 1.0],
        vec![490.0, 490.0],
    );
}
#[test]
fn specialized_wave_splitter_vertical_gutter() {
    check(
        false,
        true,
        1000.0,
        20.0,
        vec![0.0, 0.0],
        vec![1.0, 1.0],
        vec![490.0, 490.0],
    );
}
#[test]
fn specialized_wave_splitview_binding_min() {
    check(
        true,
        false,
        1000.0,
        0.0,
        vec![600.0, 100.0],
        vec![1.0, 1.0],
        vec![600.0, 400.0],
    );
}
#[test]
fn specialized_wave_splitter_binding_min() {
    check(
        false,
        false,
        1000.0,
        0.0,
        vec![600.0, 100.0],
        vec![1.0, 1.0],
        vec![600.0, 400.0],
    );
}
#[test]
fn specialized_wave_three_pane_redistribution() {
    check(
        false,
        false,
        1000.0,
        0.0,
        vec![600.0, 0.0, 0.0],
        vec![1.0, 1.0, 2.0],
        vec![600.0, 133.33333, 266.66667],
    );
}
#[test]
fn specialized_wave_nonuniform_unconstrained() {
    check(
        false,
        false,
        1000.0,
        0.0,
        vec![0.0; 3],
        vec![1.0, 2.0, 1.0],
        vec![250.0, 500.0, 250.0],
    );
}
#[test]
fn specialized_wave_oversubscribed_declaration_priority() {
    check(
        false,
        false,
        100.0,
        0.0,
        vec![60.0, 60.0, 60.0],
        vec![1.0; 3],
        vec![60.0, 40.0, 0.0],
    );
}
#[test]
fn specialized_wave_zero_weights_equal_fallback() {
    check(
        false,
        false,
        900.0,
        0.0,
        vec![0.0; 3],
        vec![0.0; 3],
        vec![300.0; 3],
    );
}
#[test]
fn specialized_wave_zero_weight_minimum_only() {
    check(
        false,
        false,
        1000.0,
        0.0,
        vec![200.0, 100.0],
        vec![0.0, 1.0],
        vec![200.0, 800.0],
    );
}
#[test]
fn specialized_wave_two_widget_parity() {
    on_main(|| {
        for vertical in [false, true] {
            let a = pane_rects(
                true,
                vertical,
                600.0,
                12.0,
                vec![50.0, 100.0],
                vec![1.0, 2.0],
            );
            let b = pane_rects(
                false,
                vertical,
                600.0,
                12.0,
                vec![50.0, 100.0],
                vec![1.0, 2.0],
            );
            for (a, b) in a.iter().zip(&b) {
                for (x, y) in [
                    (a.origin.x, b.origin.x),
                    (a.origin.y, b.origin.y),
                    (a.size.width, b.size.width),
                    (a.size.height, b.size.height),
                ] {
                    assert!(
                        (x - y).abs() < 0.001,
                        "two-pane APIs must agree within f32 ratio rounding: {a:?} vs {b:?}"
                    );
                }
            }
        }
    });
}
#[test]
fn specialized_wave_live_weight_write() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let weights = Signal::new(vec![1.0, 1.0]);
        let split = rt.scope_run(|| {
            Splitter::new(vec![test_box(0.0, 0.0), test_box(0.0, 0.0)]).sizes(weights.clone())
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(split));
        rt.set_root(root);
        let size = Size {
            width: 800.0,
            height: 100.0,
        };
        rt.layout(size);
        let mut ids = vec![];
        rt.arena().get(root).unwrap().children(&mut ids);
        assert!((rt.bounds_for_test_support().get(ids[0]).unwrap().size.width - 400.0).abs() < 1.1);
        weights.set(vec![1.0, 3.0]);
        openapp_signals::SignalRuntime::flush();
        rt.layout(size);
        assert!((rt.bounds_for_test_support().get(ids[0]).unwrap().size.width - 200.0).abs() < 1.1);
    });
}

#[test]
fn specialized_wave_tiny_dial_does_not_paint_oversized_chrome() {
    on_main(|| {
        let dial = openapp_widgets::Dial::new(Signal::new(0.5));
        for size in [0.0, 1.0, 2.0, 4.0] {
            let mock = openapp_widgets_testkit::paint_into_mock(
                &dial,
                openapp_geo::space::Rect::new(17.0, 23.0, size, size),
            );
            assert!(!openapp_widgets_testkit::painted_any_visible_primitive(
                &mock
            ));
        }
    });
}

fn avatar_square_case(bounds: Rect, expected: Rect) {
    on_main(move || {
        let avatar = openapp_widgets::Avatar::new("AB").size(32.0);
        let paint = openapp_widgets_testkit::paint_into_mock(&avatar, bounds);
        let background = paint
            .calls
            .iter()
            .find_map(|c| match c {
                openapp_paint::test_support::mock::PaintCall::FillRrect { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("avatar background");
        assert_eq!(
            background, expected,
            "avatar must fit a centered square rather than stretch its image box"
        );
        // w3-06 RE-POINT (not a weakening): the initials are centred by their
        // INK — the box the avatar places — so the witness reads the same box.
        let record = paint.paragraph_records.first().expect("initials");
        let (origin, ink) = (record.origin, record.ink_bounds);
        let centre_x = origin.x + ink.origin.x + ink.size.width * 0.5;
        let centre_y = origin.y + ink.origin.y + ink.size.height * 0.5;
        // Within half a text-grid step: `origin_in` snaps the origin.
        let tolerance = openapp_paint::TEXT_GRID_STEP * 0.5 + 1e-4;
        assert!((centre_x - (expected.origin.x + expected.size.width * 0.5)).abs() < tolerance);
        assert!((centre_y - (expected.origin.y + expected.size.height * 0.5)).abs() < tolerance);
    });
}
#[test]
fn specialized_wave_avatar_centers_preferred_square() {
    avatar_square_case(
        openapp_geo::space::Rect::new(17.0, 23.0, 100.0, 80.0),
        openapp_geo::space::Rect::new(51.0, 47.0, 32.0, 32.0),
    );
}
#[test]
fn specialized_wave_avatar_shrinks_to_tiny_square() {
    avatar_square_case(
        openapp_geo::space::Rect::new(17.0, 23.0, 4.0, 6.0),
        openapp_geo::space::Rect::new(17.0, 24.0, 4.0, 4.0),
    );
}

fn progress_fill(bounds: Rect, rtl: bool) -> Rect {
    let color = openapp_paint::Color::rgb(19, 71, 131);
    let mut arena = openapp_widget::WidgetArena::new();
    let (id, _) = arena.insert(Box::new(
        openapp_widgets::ProgressBar::new(Signal::new(0.25)).fill_style(
            openapp_widget::SurfaceStyle::new().background(openapp_paint::Paint::Solid(color)),
        ),
    ));
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter,
        &openapp_style::Theme::light(),
        1.0,
        id,
        &arena,
    );
    ctx.direction = if rtl {
        openapp_geo::LayoutDirection::Rtl
    } else {
        openapp_geo::LayoutDirection::Ltr
    };
    arena.get(id).unwrap().paint(&mut ctx, bounds);
    painter
        .calls
        .iter()
        .find_map(|call| match call {
            openapp_paint::test_support::mock::PaintCall::FillRrect {
                rect,
                paint: openapp_paint::Paint::Solid(c),
                ..
            } if *c == color => Some(*rect),
            _ => None,
        })
        .expect("nonzero progress fill")
}
#[test]
fn specialized_wave_progress_fill_respects_rtl() {
    on_main(|| {
        let a = progress_fill(openapp_geo::space::Rect::new(17.0, 23.0, 100.0, 6.0), false);
        let b = progress_fill(openapp_geo::space::Rect::new(17.0, 23.0, 100.0, 6.0), true);
        assert_eq!(a.size, b.size);
        assert_eq!(a.origin.x, 17.0);
        assert_eq!(b.origin.x, 92.0);
    });
}
#[test]
fn specialized_wave_progress_tiny_track_is_bounded() {
    on_main(|| {
        let b = openapp_geo::space::Rect::new(17.0, 23.0, 100.0, 0.25);
        let fill = progress_fill(b, false);
        assert!(
            fill.origin.y >= b.origin.y
                && fill.size.height <= b.size.height
                && fill.origin.y + fill.size.height <= b.origin.y + b.size.height
        );
    });
}

fn control_rect(switch: bool, bounds: Rect, rtl: bool) -> Option<Rect> {
    let mut arena = openapp_widget::WidgetArena::new();
    let widget: Box<dyn Widget> = if switch {
        Box::new(openapp_widgets::Switch::new(Signal::new(false)).label("Label"))
    } else {
        Box::new(openapp_widgets::Checkbox::new("Label", Signal::new(false)))
    };
    let (id, _) = arena.insert_dyn(widget);
    let mut painter = openapp_paint::test_support::mock::MockPainter::new();
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter,
        &openapp_style::Theme::light(),
        1.0,
        id,
        &arena,
    );
    ctx.direction = if rtl {
        openapp_geo::LayoutDirection::Rtl
    } else {
        openapp_geo::LayoutDirection::Ltr
    };
    arena.get(id).unwrap().paint(&mut ctx, bounds);
    painter.calls.iter().find_map(|c| match c {
        openapp_paint::test_support::mock::PaintCall::FillRrect { rect, .. } => Some(*rect),
        _ => None,
    })
}
fn control_rtl_case(switch: bool) {
    on_main(move || {
        let bounds = openapp_geo::space::Rect::new(17.0, 23.0, 200.0, 32.0);
        let a = control_rect(switch, bounds, false).unwrap();
        let b = control_rect(switch, bounds, true).unwrap();
        assert_eq!(a.size, b.size);
        assert!(
            (b.origin.x - (2.0 * bounds.origin.x + bounds.size.width - a.origin.x - a.size.width))
                .abs()
                < 0.001
        );
    });
}
fn control_tiny_case(switch: bool) {
    on_main(move || {
        let bounds = openapp_geo::space::Rect::new(17.0, 23.0, 1.0, 1.0);
        if let Some(r) = control_rect(switch, bounds, false) {
            assert!(
                r.origin.x >= bounds.origin.x
                    && r.origin.y >= bounds.origin.y
                    && r.origin.x + r.size.width <= bounds.origin.x + bounds.size.width
                    && r.origin.y + r.size.height <= bounds.origin.y + bounds.size.height
            );
        }
    });
}
#[test]
fn specialized_wave_checkbox_logical_leading() {
    control_rtl_case(false);
}
#[test]
fn specialized_wave_switch_logical_leading() {
    control_rtl_case(true);
}
#[test]
fn specialized_wave_checkbox_tiny_chrome() {
    control_tiny_case(false);
}
#[test]
fn specialized_wave_switch_tiny_chrome() {
    control_tiny_case(true);
}

fn linear_control_tiny(range: bool) {
    on_main(move || {
        let w: Box<dyn Widget> = if range {
            Box::new(openapp_widgets::RangeSlider::new(Signal::new((0.25, 0.75))))
        } else {
            Box::new(openapp_widgets::Slider::new(Signal::new(0.5)))
        };
        let b = openapp_geo::space::Rect::new(17.0, 23.0, 10.0, 10.0);
        let mut arena = openapp_widget::WidgetArena::new();
        let (id, _) = arena.insert_dyn(w);
        let mut p = crate::surface_recorder::Recorder::default();
        {
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut p,
                &openapp_style::Theme::light(),
                1.0,
                id,
                &arena,
            );
            let w = arena.get(id).unwrap();
            openapp_widgets_testkit::refresh_widget_geometry(w, b);
            openapp_widgets_testkit::paint_node(&mut ctx, w, b);
        }
        let discs: Vec<_> = p
            .circles
            .iter()
            .copied()
            .chain(p.mock.calls.iter().filter_map(|call| match call {
                openapp_paint::test_support::mock::PaintCall::FillRrect {
                    rect, radius, ..
                } if rect.size.width == rect.size.height
                    && *radius == rect.size.width * 0.5
                    && *radius > 0.0 =>
                {
                    Some((
                        openapp_geo::space::Point::new(
                            rect.origin.x + radius,
                            rect.origin.y + radius,
                        ),
                        *radius,
                    ))
                }
                _ => None,
            }))
            .collect();
        assert_eq!(
            discs.len(),
            if range { 2 } else { 1 },
            "capture every actual thumb silhouette, not rail rectangles"
        );
        for (center, radius) in discs {
            assert!(
                radius > 0.0
                    && center.x - radius >= b.origin.x
                    && center.y - radius >= b.origin.y
                    && center.x + radius <= b.origin.x + b.size.width + 0.001
                    && center.y + radius <= b.origin.y + b.size.height + 0.001,
                "thumb circle outside allocation: center={center:?}, radius={radius}"
            );
        }
    });
}

#[test]
fn specialized_wave_slider_tiny_thumb_is_bounded() {
    linear_control_tiny(false);
}
#[test]
fn specialized_wave_range_slider_tiny_thumb_is_bounded() {
    linear_control_tiny(true);
}

#[test]
fn specialized_wave_binary_keyboard_and_ax_use_constrained_pane_space() {
    on_main(|| {
        use openapp_platform::{Key, Modifiers};
        for vertical in [false, true] {
            for binary in [false, true] {
                let mut rt = Runtime::new(WindowId::MAIN);
                let widget: Box<dyn Widget> = rt.scope_run(|| {
                    let orientation = if vertical {
                        Orientation::Vertical
                    } else {
                        Orientation::Horizontal
                    };
                    let divider = HairlineStyle::new().thickness(100.0);
                    if binary {
                        Box::new(
                            Splitter::new_boxed(vec![
                                (test_box(0.0, 0.0)).into_boxed_widget(),
                                (test_box(0.0, 0.0)).into_boxed_widget(),
                            ])
                            .orientation(orientation)
                            .sizes(Signal::new(vec![0.2, 1.0 - (0.2)]))
                            .mins(vec![600.0, 0.0])
                            .divider_style(divider.clone()),
                        ) as Box<dyn Widget>
                    } else {
                        Box::new(
                            Splitter::new(vec![test_box(0.0, 0.0), test_box(0.0, 0.0)])
                                .orientation(orientation)
                                .sizes(Signal::new(vec![1.0, 4.0]))
                                .mins(vec![600.0, 0.0])
                                .divider_style(divider.clone()),
                        )
                    }
                });
                let (root, _) = rt.insert_dyn_scoped(widget);
                rt.set_root(root);
                let size = if vertical {
                    Size {
                        width: 100.0,
                        height: 1000.0,
                    }
                } else {
                    Size {
                        width: 1000.0,
                        height: 100.0,
                    }
                };
                rt.layout(size);
                rt.rebuild_focus_tab_ring_for_test_support();
                let node = rt
                    .arena()
                    .get(root)
                    .unwrap()
                    .accessibility()
                    .expect("interactive split publishes its position");
                let frac = node.state.numeric.unwrap().value.unwrap();
                assert!(
                    (frac - 600.0 / 900.0).abs() < 0.001,
                    "AX must report constrained pane-space position, got {frac}"
                );
                for key in [
                    Key::Tab,
                    if vertical {
                        Key::ArrowDown
                    } else {
                        Key::ArrowRight
                    },
                ] {
                    rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }
                rt.layout(size);
                let mut children = vec![];
                rt.arena().get(root).unwrap().children(&mut children);
                let r = rt.bounds_for_test_support().get(children[0]).unwrap();
                let extent = if vertical {
                    r.size.height
                } else {
                    r.size.width
                };
                assert!(
                    (extent - 618.0).abs() < 1.0,
                    "keyboard uses pane space after gutter: {r:?}"
                );
            }
        }
    });
}

#[test]
fn specialized_wave_sidebar_placement_and_ink_share_bounded_region() {
    on_main(|| {
        use openapp_widgets::{Sidebar, SidebarPosition};
        for position in [SidebarPosition::Leading, SidebarPosition::Trailing] {
            let mut runtime = Runtime::new(WindowId::MAIN);
            let sidebar = runtime.scope_run(|| {
                Sidebar::new(test_box(0.0, 0.0))
                    .resizable_width(Signal::new(300.0))
                    .resizable_width_range(0.0..=f32::INFINITY)
                    .position(position)
            });
            let (id, _) = runtime.insert_dyn_scoped(Box::new(sidebar));
            let bounds = openapp_geo::space::Rect::new(17.0, 23.0, 80.0, 40.0);
            let arena = runtime.arena();
            let w = arena.get(id).unwrap();
            let placement = w
                .structural_placement(
                    openapp_geo::LayoutDirection::Ltr,
                    &openapp_style::ComputedStyle::root_default(),
                    bounds.size,
                    &[],
                )
                .unwrap();
            assert_eq!(
                placement.children[0].rect,
                openapp_geo::space::Rect::new(0.0, 0.0, 80.0, 40.0)
            );
            let p = openapp_widgets_testkit::paint_into_mock(w, bounds);
            let mut count = 0;
            for call in p.calls {
                // styleable-adoption family 4: the pane paints its resolved
                // box through the one surface sequence (a radius-0 rounded
                // rect); either rect op is the pane's ink.
                use openapp_paint::test_support::mock::PaintCall;
                if let PaintCall::FillRect { rect, .. } | PaintCall::FillRrect { rect, .. } = call {
                    count += 1;
                    assert!(
                        rect.origin.x >= bounds.origin.x
                            && rect.origin.x + rect.size.width
                                <= bounds.origin.x + bounds.size.width,
                        "{rect:?}"
                    );
                }
            }
            assert!(count > 0, "sidebar ink must be observed");
        }
    });
}
