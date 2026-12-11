use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Paragraph};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Styled};
use openapp_widgets::{column, container, disclosure_group, text};
use openapp_widgets_testkit::on_main;
const VIEW: Size = Size {
    width: 500.0,
    height: 300.0,
};

fn probe(explicit: bool) {
    on_main(move || {
        let font = Signal::new(18.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            let group = disclosure_group("Section", Signal::new(true))
                .animate(false)
                .body(openapp_widgets_testkit::test_box(120.0, 60.0));
            let group = if explicit {
                group.font_size(font.clone())
            } else {
                group
            };
            column().child(group)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        let mut children = Vec::new();
        rt.arena().get(root).unwrap().children(&mut children);
        let id = children[0];
        let mut children = Vec::new();
        rt.arena().get(id).unwrap().children(&mut children);
        let body = children[0];
        // A mounted mapping is declared once; it must read updated metrics.
        let mapping = rt.arena().get(body).unwrap().mapping();
        for value in [18.0, 28.0, 14.0] {
            font.set(value);
            let mut t = Theme::light();
            t.type_scale.body = if explicit { 25.0 } else { value };
            theme.set(t);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            for _ in 0..3 {
                rt.tick(&[], VIEW, &mut painter);
            }
            let label = painter.paragraph_records.last().expect("header label");
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                "Section",
                value,
                Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            );
            assert_eq!(label.intrinsic_size, expected.intrinsic_size());
            let group_rect = rt.bounds_for_test_support().get(id).unwrap();
            let body_rect = rt.bounds_for_test_support().get(body).unwrap();
            let header_height = (crate::line(value) + 18.0).max(32.0);
            assert_eq!(body_rect.origin.y - group_rect.origin.y, header_height);
            assert_eq!(
                group_rect.size.height,
                header_height + body_rect.size.height
            );
            // w3-06 RE-POINT (not a weakening): the header label centres its
            // CAP BAND in the header band.
            let (trim_top, trim_bottom) = label.trim_insets;
            let cap_centre = label.origin.y
                + trim_top
                + (label.intrinsic_size.height - trim_top - trim_bottom) * 0.5;
            assert!((cap_centre - group_rect.origin.y - header_height * 0.5).abs() < 0.01);
            let clip = mapping
                .resolve(openapp_geo::LayoutDirection::Ltr, body_rect)
                .clip
                .unwrap();
            assert_eq!(clip.band.origin.y, body_rect.origin.y);
        }
    });
}
#[test]
fn disclosure_header_tracks_explicit_size() {
    probe(true);
}
#[test]
fn disclosure_header_tracks_theme() {
    probe(false);
}

#[test]
fn disclosure_large_header_is_clickable_before_first_paint() {
    on_main(|| {
        let expanded = Signal::new(false);
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            column().child(
                disclosure_group("Section", expanded.clone())
                    .font_size(28.0)
                    .animate(false)
                    .body(container().height(60.0)),
            )
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        rt.layout(VIEW);
        let mut ids = Vec::new();
        rt.arena().get(root).unwrap().children(&mut ids);
        let bounds = rt.bounds_for_test_support().get(ids[0]).unwrap();
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(bounds.origin.x + 10.0, bounds.origin.y + 44.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            expanded.peek(),
            "new header area must work before any paint"
        );
    });
}

#[test]
fn disclosure_custom_header_keeps_its_own_typography() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            column().child(
                disclosure_group("Unused label", Signal::new(false))
                    .font_size(40.0)
                    .header_widget(text("Custom").font_size(20.0))
                    .animate(false)
                    .body(container().height(60.0)),
            )
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        let mut painter = MockPainter::default();
        rt.tick(&[], VIEW, &mut painter);
        let para = painter.paragraph_records.last().expect("custom header");
        let expected = openapp_text::LaidOutParagraph::from_simple_string(
            "Custom",
            20.0,
            Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        );
        assert_eq!(para.intrinsic_size, expected.intrinsic_size());
        let mut ids = Vec::new();
        rt.arena().get(root).unwrap().children(&mut ids);
        assert_eq!(
            rt.bounds_for_test_support()
                .get(ids[0])
                .unwrap()
                .size
                .height,
            32.0
        );
    });
}

#[test]
fn long_header_text_does_not_paint_over_trailing_chevron() {
    on_main(|| {
        let label = Signal::new("X".to_string());
        let mut h = openapp_widgets_testkit::mount(
            Size {
                width: 400.0,
                height: 240.0,
            },
            || {
                container()
                    .background(Paint::Solid(Color::rgb(255, 255, 255)))
                    .padding(openapp_geo::Insets::uniform(32.0))
                    .body(
                        column().child(
                            disclosure_group(label.clone(), Signal::new(false))
                                .font_size(48.0)
                                .chevron_position(openapp_widgets::ChevronPosition::Trailing)
                                .animate(false)
                                .body(openapp_widgets_testkit::test_box(220.0, 30.0)),
                        ),
                    )
            },
        );
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let bounds = rt
            .bounds_snapshot_for_test()
            .into_iter()
            .find_map(|(id, rect)| {
                (rt.arena().get(id).unwrap().type_name() == "DisclosureGroup").then_some(rect)
            })
            .unwrap();
        let pixels = h.framebuffer_rgba();
        let region = |pixels: &[u8]| -> Vec<u8> {
            let mut out = Vec::new();
            for y in bounds.origin.y as usize..(bounds.origin.y + bounds.size.height) as usize {
                for x in (bounds.origin.x + bounds.size.width - 22.0) as usize
                    ..(bounds.origin.x + bounds.size.width) as usize
                {
                    out.extend_from_slice(&pixels[(y * 400 + x) * 4..(y * 400 + x) * 4 + 3]);
                }
            }
            out
        };
        let before = region(&pixels);
        assert!(
            before.iter().any(|value| *value < 200),
            "chevron region must contain real ink"
        );
        label.set("MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM".to_string());
        h.tick_until_idle();
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let after_bounds = rt
            .bounds_snapshot_for_test()
            .into_iter()
            .find_map(|(id, rect)| {
                (rt.arena().get(id).unwrap().type_name() == "DisclosureGroup").then_some(rect)
            })
            .unwrap();
        assert!(
            after_bounds.size.width <= 336.0,
            "label must shrink within its parent: {after_bounds:?}"
        );
        assert_eq!(
            after_bounds, bounds,
            "the unchanged parent keeps the trailing edge fixed"
        );
        assert_eq!(
            before,
            region(&h.framebuffer_rgba()),
            "label must not overlap the chevron"
        );
    });
}

#[test]
fn disclosure_preferred_header_keeps_body_and_warm_cold_resize_geometry() {
    on_main(|| {
        type H = openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>;
        fn mount_group(
            size: Size,
            label: &'static str,
            body_width: f32,
            expanded: bool,
            hugging: bool,
            fixed: bool,
        ) -> H {
            openapp_widgets_testkit::mount(size, move || {
                let group = disclosure_group(label, Signal::new(expanded))
                    .animate(false)
                    .body(openapp_widgets_testkit::test_box(body_width, 60.0));
                let group = if fixed {
                    group.width(180.0).min_width(160.0).max_width(200.0)
                } else {
                    group
                };
                let stack = column().child(group);
                let stack = if hugging {
                    stack.align(openapp_layout::AlignItems::Start)
                } else {
                    stack
                };
                container()
                    .padding(openapp_geo::Insets::uniform(32.0))
                    .body(stack)
            })
        }
        fn geometry(
            h: &H,
        ) -> Vec<(
            String,
            openapp_geo::space::Rect<openapp_geo::space::Committed>,
        )> {
            let rt = h.app().runtime(h.app().primary_window()).unwrap();
            let mut result: Vec<_> = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .map(|(id, rect)| (rt.arena().get(id).unwrap().type_name().to_owned(), rect))
                .collect();
            result.sort_by(|a, b| a.0.cmp(&b.0));
            result
        }
        fn group_width(h: &H) -> f32 {
            geometry(h)
                .into_iter()
                .find(|(kind, _)| kind == "DisclosureGroup")
                .unwrap()
                .1
                .size
                .width
        }
        let wide = Size {
            width: 480.0,
            height: 240.0,
        };
        let narrow = Size {
            width: 320.0,
            height: 240.0,
        };
        let long = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";
        for expanded in [false, true] {
            let mut warm = mount_group(wide, long, 220.0, expanded, false, false);
            warm.tick_until_idle();
            let wide_geometry = geometry(&warm);
            assert_eq!(group_width(&warm), 416.0);
            warm.resize(narrow);
            warm.tick_until_idle();
            let mut cold = mount_group(narrow, long, 220.0, expanded, false, false);
            cold.tick_until_idle();
            assert_eq!(
                geometry(&warm),
                geometry(&cold),
                "warm/cold narrow, expanded={expanded}"
            );
            assert_eq!(group_width(&warm), 256.0);
            warm.resize(wide);
            warm.tick_until_idle();
            assert_eq!(
                geometry(&warm),
                wide_geometry,
                "width must restore without a floor ratchet"
            );
            let count = |h: &H| {
                h.app()
                    .runtime(h.app().primary_window())
                    .unwrap()
                    .root_solve_work_for_test()
                    .into_iter()
                    .map(|(_, _, _, n)| n)
                    .sum::<u64>()
            };
            let solved = count(&warm);
            {
                let __w606_frame_count: u64 = 3;
                let _ = warm.now();
                for _ in 0..__w606_frame_count {
                    let _ = warm.tick();
                }
            };
            assert_eq!(
                count(&warm),
                solved,
                "settled header/animation inputs cause zero idle solves"
            );
            assert_eq!(geometry(&warm), wide_geometry);
        }
        let short = mount_group(wide, "More", 0.0, false, true, false);
        let longer = mount_group(wide, "More disclosure choices", 0.0, false, true, false);
        assert!(
            group_width(&short) > 0.0,
            "empty body still has its own header content"
        );
        assert!(
            group_width(&longer) > group_width(&short),
            "unconstrained own content determines natural width"
        );
        let body = mount_group(wide, "More", 220.0, false, true, false);
        assert_eq!(
            group_width(&body),
            220.0,
            "the actual body's width floor remains authoritative"
        );
        let fixed = mount_group(wide, long, 80.0, false, false, true);
        assert_eq!(
            group_width(&fixed),
            180.0,
            "explicit width and min/max still compose"
        );
    });
}

#[test]
fn disclosure_hugging_header_reconstructs_preferred_measure_on_label_change() {
    on_main(|| {
        type H = openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>;
        fn mount_label(label: Signal<String>) -> H {
            openapp_widgets_testkit::mount(
                Size {
                    width: 480.0,
                    height: 200.0,
                },
                move || {
                    container()
                        .padding(openapp_geo::Insets::uniform(32.0))
                        .body(
                            column().align(openapp_layout::AlignItems::Start).child(
                                disclosure_group(label, Signal::new(false))
                                    .animate(false)
                                    .body(openapp_widgets_testkit::test_box(0.0, 20.0)),
                            ),
                        )
                },
            )
        }
        fn bounds(h: &H) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
            let rt = h.app().runtime(h.app().primary_window()).unwrap();
            rt.bounds_snapshot_for_test()
                .into_iter()
                .find_map(|(id, rect)| {
                    (rt.arena().get(id).unwrap().type_name() == "DisclosureGroup").then_some(rect)
                })
                .unwrap()
        }
        let label = Signal::new("More".to_string());
        let mut warm = mount_label(label.clone());
        let short = bounds(&warm);
        assert!(short.size.width > 0.0);
        label.set("More disclosure choices".to_string());
        warm.tick_until_idle();
        let long = bounds(&warm);
        assert!(
            long.size.width > short.size.width,
            "captured preferred width must be reconstructed"
        );
        let cold = mount_label(Signal::new("More disclosure choices".to_string()));
        assert_eq!(
            long,
            bounds(&cold),
            "warm label publication matches a fresh measured owner"
        );
        label.set("More".to_string());
        warm.tick_until_idle();
        assert_eq!(
            bounds(&warm),
            short,
            "shrinking label must retire the old preferred extent"
        );
    });
}

#[test]
fn disclosure_hugging_preferred_width_tracks_scoped_type_and_spacing() {
    on_main(|| {
        use openapp_style::ThemeSpec;
        type H = openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>;
        fn mount_scope(scope: Signal<ThemeSpec>) -> H {
            openapp_widgets_testkit::mount(
                Size {
                    width: 640.0,
                    height: 240.0,
                },
                move || {
                    container()
                        .padding(openapp_geo::Insets::uniform(32.0))
                        .body(openapp_widgets::with_theme(
                            scope,
                            column().align(openapp_layout::AlignItems::Start).child(
                                disclosure_group("More", Signal::new(false))
                                    .animate(false)
                                    .font_size(openapp_style::TypeStep::Body)
                                    .body(openapp_widgets_testkit::test_box(0.0, 20.0)),
                            ),
                        ))
                },
            )
        }
        fn bounds(h: &H) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
            let rt = h.app().runtime(h.app().primary_window()).unwrap();
            let matches: Vec<_> = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .filter_map(|(id, rect)| {
                    (rt.arena().get(id).unwrap().type_name() == "DisclosureGroup").then_some(rect)
                })
                .collect();
            assert_eq!(matches.len(), 1);
            matches[0]
        }
        let baseline = Theme::light();
        let mut larger_type = baseline.clone();
        larger_type.type_scale.body *= 2.0;
        let mut larger_spacing = baseline.clone();
        larger_spacing.spacing.md *= 2.0;
        let mut larger_both = larger_type.clone();
        larger_both.spacing = larger_spacing.spacing.clone();
        let scope = Signal::new(ThemeSpec::from(baseline.clone()));
        let mut warm = mount_scope(scope.clone());
        warm.tick_until_idle();
        let original = bounds(&warm);
        assert!(
            original.size.width > 0.0,
            "fixed label, not the zero-width body, supplies preferred width"
        );
        // Every mount creates a MAIN runtime. Finish the warm run before
        // any cold MAIN is dropped: its owner retirement must not tear down
        // the warm app's subscriptions while later mutations are still due.
        let mut warm_results = Vec::new();
        for (name, theme) in [
            ("type ramp", larger_type),
            ("spacing ramp", larger_spacing),
            ("both ramps", larger_both),
        ] {
            scope.set(ThemeSpec::from(theme.clone()));
            warm.tick_until_idle();
            let grown = bounds(&warm);
            assert!(
                grown.size.width > original.size.width,
                "{name} must change actual hugging width; original={original:?}, warm={grown:?}"
            );
            warm_results.push((name, theme, grown));
            scope.set(ThemeSpec::from(baseline.clone()));
            warm.tick_until_idle();
            assert_eq!(
                bounds(&warm),
                original,
                "{name}: shrinking must retire captured preferred width"
            );
        }
        drop(warm);
        for (name, theme, grown) in warm_results {
            let mut cold = mount_scope(Signal::new(ThemeSpec::from(theme)));
            cold.tick_until_idle();
            assert_eq!(
                grown,
                bounds(&cold),
                "{name}: live cascade measure matches fresh owner"
            );
        }
    });
}
