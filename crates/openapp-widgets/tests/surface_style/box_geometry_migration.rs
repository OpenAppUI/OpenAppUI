//! Approved box semantics through real layout, mapping and retained raster.
use openapp_geo::{Insets, Point, Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;
use openapp_style::Border;
use openapp_widget::{Sizable, Styled};
use openapp_widgets::{container, group_box};
use openapp_widgets_testkit::{mount, on_main};

fn border(width: f32, color: Color) -> Border {
    Border::solid(width, color)
}

#[test]
fn transparent_border_reserves_space_and_live_width_moves_content() {
    on_main(|| {
        let edge = Signal::new(border(4.0, Color::rgba(0, 0, 0, 0)));
        let mut h = mount(
            Size {
                width: 100.0,
                height: 60.0,
            },
            || {
                container()
                    .border(edge.clone())
                    .padding(Insets::uniform(8.0))
                    .body(container().background(Paint::Solid(Color::rgb(20, 80, 190))))
            },
        );
        assert!(h
            .annotations()
            .bounds
            .iter()
            .any(|(_, r)| *r == Rect::new(12.0, 12.0, 76.0, 36.0)));
        edge.set(border(6.0, Color::rgb(200, 0, 0)));
        h.tick_until_idle();
        assert!(h
            .annotations()
            .bounds
            .iter()
            .any(|(_, r)| *r == Rect::new(14.0, 14.0, 72.0, 32.0)));
        assert_eq!(h.pixel_at_logical(2.0, 25.0), [200, 0, 0, 255]);
        edge.set(Border::NONE);
        h.tick_until_idle();
        assert!(h
            .annotations()
            .bounds
            .iter()
            .any(|(_, r)| *r == Rect::new(8.0, 8.0, 84.0, 44.0)));
    });
}

#[test]
fn group_box_explicit_width_includes_border_and_padding() {
    on_main(|| {
        let h = mount(
            Size {
                width: 140.0,
                height: 100.0,
            },
            || {
                container().body(
                    group_box("")
                        .width(100.0)
                        .height(60.0)
                        .border(border(4.0, Color::rgb(0, 0, 0)))
                        .padding(Insets::uniform(6.0))
                        .body(container()),
                )
            },
        );
        let bounds = h.annotations().bounds;
        assert!(bounds.iter().any(|(_, r)| r.size
            == Size {
                width: 100.0,
                height: 60.0
            }));
        assert!(bounds.iter().any(|(_, r)| r.size
            == Size {
                width: 80.0,
                height: 40.0
            }));
    });
}

#[test]
fn content_clip_cannot_overpaint_or_hit_the_border_band() {
    on_main(|| {
        let mut h = mount(
            Size {
                width: 60.0,
                height: 40.0,
            },
            || {
                container()
                    .border(border(6.0, Color::rgb(200, 0, 0)))
                    .corner_radius(12.0)
                    .clip_content()
                    .body(container().background(Paint::Solid(Color::rgb(0, 0, 200))))
            },
        );
        assert_eq!(h.pixel_at_logical(2.0, 20.0), [200, 0, 0, 255]);
        assert_eq!(h.pixel_at_logical(10.0, 20.0), [0, 0, 200, 255]);
        assert_eq!(h.hit_chain(Point::new(2.0, 20.0)).len(), 1);
    });
}

#[test]
fn natural_measurement_includes_border_once_and_logical_padding_stays_directional() {
    on_main(|| {
        use openapp_geo::{BoxConstraints, LayoutDirection};
        use openapp_widgets_testkit::{solved_size, test_box};
        let natural = || {
            openapp_widget::build_arena::paint_build(|| {
                container()
                    .border(border(2.0, Color::rgb(0, 0, 0)))
                    .padding(Insets::uniform(10.0))
                    .body(test_box(100.0, 30.0))
            })
        };
        assert_eq!(
            solved_size(
                BoxConstraints::loose(Size {
                    width: 500.0,
                    height: 500.0
                }),
                natural
            ),
            Size {
                width: 124.0,
                height: 54.0
            }
        );
        for (direction, left, right) in [
            (LayoutDirection::Ltr, 12.0, 6.0),
            (LayoutDirection::Rtl, 6.0, 12.0),
        ] {
            let mut h = mount(
                Size {
                    width: 100.0,
                    height: 60.0,
                },
                || {
                    container()
                        .border(border(2.0, Color::rgb(0, 0, 0)))
                        .padding(Insets::uniform(3.0))
                        .padding_start(7.0)
                        .padding_end(1.0)
                        .body(container())
                },
            );
            h.app_mut()
                .set_layout_direction(openapp_platform::WindowId::MAIN, direction);
            h.tick_until_idle();
            h.app_mut()
                .set_layout_direction(openapp_platform::WindowId::MAIN, direction);
            assert!(
                !h.app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .needs_redraw(),
                "same direction must remain quiet"
            );
            assert!(
                h.annotations()
                    .bounds
                    .iter()
                    .any(|(_, r)| *r == Rect::new(left, 5.0, 100.0 - left - right, 50.0)),
                "{direction:?}: {:?}",
                h.annotations().bounds
            );
        }
    });
}

#[test]
fn image_intrinsic_measurement_and_explicit_outer_size_keep_box_bands_separate() {
    on_main(|| {
        use openapp_paint::ImageSource;
        use openapp_widget::Widget;
        use openapp_widgets::ImageWidget;
        use openapp_widgets_testkit::solved_size;
        let image_build = || {
            ImageWidget::new(ImageSource::Bytes(
                openapp_paint::test_support::fixtures::sample_png_bytes(100, 30, [255, 0, 0, 255])
                    .into(),
            ))
            .padding(Insets::uniform(10.0))
            .border(border(2.0, Color::rgb(0, 0, 0)))
        };
        let image = image_build();
        let expected = Size {
            width: 124.0,
            height: 54.0,
        };
        assert_eq!(
            solved_size(
                openapp_geo::BoxConstraints::loose(Size {
                    width: 500.0,
                    height: 500.0
                }),
                image_build
            ),
            expected
        );
        assert_eq!(
            image
                .measure_context(&openapp_widget::MeasureCtx::new(
                    &openapp_style::ComputedStyle::root_default(),
                    openapp_geo::LayoutDirection::Ltr,
                    1.0
                ))
                .unwrap()(openapp_widget::MeasureInput::new(None, None))
            .size,
            expected
        );
    });
}

#[cfg(debug_assertions)]
#[test]
fn committed_box_warning_tracks_padding_changes_and_recovery_without_paint() {
    on_main(|| {
        use openapp_platform::WindowId;
        use openapp_signals::SignalRuntime;
        use openapp_trace::TestSubscriber;
        use openapp_widget::{
            GeometryCtx, PaintCtx, Renderable, Runtime, SurfaceChrome, SurfaceStyle, Widget,
        };
        struct Probe {
            chrome: SurfaceChrome,
        }
        impl Renderable for Probe {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Probe {
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
                Some(openapp_widget::GeometryMount::prepare())
            }
            fn prepare_geometry(
                &self,
                ctx: &GeometryCtx<'_>,
                bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
                let insets =
                    self.chrome
                        .box_insets(Insets::uniform(10.0), Border::NONE, &ctx.theme.spacing);
                self.chrome
                    .prepare_box(ctx, bounds, insets, openapp_paint::Shadow::NONE);
            }
        }
        let mut trace = TestSubscriber::install();
        trace.subscriber_mut().drain();
        let edge = Signal::new(border(2.0, Color::rgba(0, 0, 0, 0)));
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (root, _) = runtime.arena_mut().insert(Box::new(Probe {
            chrome: SurfaceChrome::new(SurfaceStyle::new().border(edge.clone())),
        }));
        runtime.set_root(root);
        let count = |trace: &openapp_trace::InstalledTestSubscriber| {
            trace
                .subscriber()
                .find("layout::insufficient_box_space", &[])
                .len()
        };
        runtime.layout(Size {
            width: 18.0,
            height: 40.0,
        });
        assert_eq!(count(&trace), 1);
        runtime.prepare_geometry();
        assert_eq!(count(&trace), 1);
        edge.set(Border::NONE);
        SignalRuntime::flush();
        runtime.prepare_geometry();
        assert_eq!(
            count(&trace),
            2,
            "changed required geometry must be diagnosed without painting"
        );
        runtime.layout(Size {
            width: 40.0,
            height: 40.0,
        });
        assert_eq!(count(&trace), 2);
        runtime.layout(Size {
            width: 18.0,
            height: 40.0,
        });
        assert_eq!(count(&trace), 3, "recovery rearms the warning");
        runtime.layout(Size::default());
        assert_eq!(count(&trace), 3, "collapsed allocation is quiet");
    });
}

#[test]
#[cfg(debug_assertions)]
fn allocation_warning_is_quiet_when_mapping_visibility_is_unavailable() {
    on_main(|| {
        use openapp_widget::{
            GeometryCtx, PaintCtx, Renderable, SurfaceChrome, SurfaceStyle, Widget,
        };
        struct Hidden(SurfaceChrome);
        impl Renderable for Hidden {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Hidden {
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
                Some(openapp_widget::GeometryMount::prepare())
            }
            fn mapping(&self) -> openapp_widget::Mapping {
                openapp_widget::Mapping::new().visible(false)
            }
            fn prepare_geometry(
                &self,
                ctx: &GeometryCtx<'_>,
                bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
                self.0.prepare_box(
                    ctx,
                    bounds,
                    self.0
                        .box_insets(Insets::uniform(20.0), Border::NONE, &ctx.theme.spacing),
                    openapp_paint::Shadow::NONE,
                );
            }
        }
        let mut trace = openapp_trace::TestSubscriber::install();
        trace.subscriber_mut().drain();
        let _h = mount(
            Size {
                width: 18.0,
                height: 18.0,
            },
            || Hidden(SurfaceChrome::new(SurfaceStyle::new())),
        );
        assert!(
            trace
                .subscriber()
                .find("layout::insufficient_box_space", &[])
                .is_empty(),
            "a retained hidden allocation must not warn"
        );
    });
}

fn assert_impossible_card_clips(
    make: impl FnOnce() -> Box<dyn openapp_widget::Widget>,
    width: f32,
) {
    use openapp_paint::test_support::mock::MockPainter;
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use openapp_platform::WindowId;
    use openapp_widget::Runtime;
    let mut runtime = Runtime::new(WindowId::MAIN);
    let widget = runtime.scope_run(make);
    let (root, _) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(root);
    runtime.layout(Size {
        width: 80.0,
        height: 40.0,
    });
    runtime.paint(&mut MockPainter::new());
    // Taffy floors normal layout at border+padding. Exercise the exact committed
    // allocation boundary separately, as a structural parent can constrain it.
    let allocated = openapp_geo::space::Rect::new(0.0, 0.0, width, 40.0);
    runtime.seed_committed_bounds_for_test_support(root, allocated);
    // The earlier mock frame served paint debt; this fresh raster needs a real repaint.
    runtime.mark_root_paint_dirty_window_scoped();
    let info = skia_safe::ImageInfo::new(
        (80, 40),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    runtime.paint(&mut painter);
    assert_eq!(
        runtime.bounds_for_test_support().get(root),
        Some(allocated),
        "fixture must retain an actually insufficient committed allocation"
    );
    let mut surface = drain_test_painter(painter).unwrap();
    let mut pixels = vec![0_u8; 80 * 40 * 4];
    assert!(surface.read_pixels(&info, &mut pixels, 80 * 4, (0, 0)));
    let offset = (20 * 80 + width as usize - 1) * 4;
    assert_eq!(
        &pixels[offset..offset + 4],
        &[200, 0, 0, 255],
        "an explicit child must not overwrite the reserved border"
    );
}

#[test]
fn impossible_group_box_clips_an_explicitly_sized_child() {
    on_main(|| {
        assert_impossible_card_clips(
            || {
                Box::new(
                    group_box("")
                        .padding(Insets::uniform(10.0))
                        .border(border(2.0, Color::rgb(200, 0, 0)))
                        .corner_radius(0.0)
                        .body(
                            container()
                                .width(100.0)
                                .height(40.0)
                                .background(Paint::Solid(Color::rgb(0, 0, 200))),
                        ),
                )
            },
            18.0,
        )
    });
}

#[test]
fn impossible_dialog_clips_an_explicitly_sized_child() {
    on_main(|| {
        assert_impossible_card_clips(
            || {
                Box::new(
                    openapp_widgets::dialog(
                        container()
                            .width(100.0)
                            .height(40.0)
                            .background(Paint::Solid(Color::rgb(0, 0, 200))),
                    )
                    .card_style(
                        openapp_widget::SurfaceStyle::new()
                            .border(border(2.0, Color::rgb(200, 0, 0)))
                            .corner_radius(0.0),
                    ),
                )
            },
            30.0,
        )
    });
}

#[test]
fn taffy_minimum_floor_is_distinct_from_undersized_geometry_safety() {
    on_main(|| {
        // Current layout-policy limitation, deliberately separate from seeded
        // allocation safety: Taffy retains at least the border+padding extent.
        let group = mount(
            Size {
                width: 80.0,
                height: 40.0,
            },
            || {
                group_box("")
                    .width(18.0)
                    .max_width(18.0)
                    .padding(Insets::uniform(10.0))
                    .border(border(2.0, Color::rgb(200, 0, 0)))
                    .body(container())
            },
        );
        assert!(group
            .annotations()
            .bounds
            .iter()
            .any(|(_, r)| r.origin.x == 0.0 && r.size.width == 24.0));
        let card = mount(
            Size {
                width: 80.0,
                height: 40.0,
            },
            || {
                openapp_widgets::dialog(container())
                    .width(30.0)
                    .max_width(30.0)
                    .card_style(
                        openapp_widget::SurfaceStyle::new()
                            .border(border(2.0, Color::rgb(200, 0, 0))),
                    )
            },
        );
        assert!(card
            .annotations()
            .bounds
            .iter()
            .any(|(_, r)| r.origin.x == 0.0 && r.size.width == 36.0));
    });
}
