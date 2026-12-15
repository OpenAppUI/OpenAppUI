//! Box behavior updated from the original characterizations after approval.
use crate::surface_recorder::Recorder;
use openapp_geo::{Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Shadow};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Border, BorderStyle};
use openapp_widget::{Runtime, Styled};
use openapp_widgets::{container, number_field};
use openapp_widgets_testkit::on_main;

fn border(width: f32) -> Border {
    Border::new(width, BorderStyle::Dashed, Color::rgb(191, 17, 53))
}

#[test]
fn container_border_is_inside_and_reserves_content_space() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let width = Signal::new(border(2.0));
        let widget = runtime.scope_run(|| {
            container()
                .padding(Insets::uniform(3.0))
                .border(width.clone())
                .body(container())
        });
        let (root, _) = runtime.arena_mut().insert(Box::new(widget));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 40.0,
            height: 20.0,
        });
        let before = runtime.bounds_snapshot_for_test();
        let mut recorder = Recorder::default();
        runtime.paint(&mut recorder);
        assert_eq!(recorder.strokes[0].0, Rect::new(1.0, 1.0, 38.0, 18.0));
        assert_eq!(recorder.strokes[0].3.width, 2.0);
        // Only AA reach remains outside the allocation.
        assert_eq!(
            runtime.arena().get(root).unwrap().paint_overflow(),
            Insets::uniform(1.0)
        );
        assert!(before
            .iter()
            .any(|(_, r)| *r == Rect::new(5.0, 5.0, 30.0, 10.0)));
        width.set(border(4.0));
        SignalRuntime::flush();
        runtime.layout(Size {
            width: 40.0,
            height: 20.0,
        });
        assert!(runtime
            .bounds_snapshot_for_test()
            .iter()
            .any(|(_, r)| *r == Rect::new(7.0, 7.0, 26.0, 6.0)));
        let mut next = Recorder::default();
        runtime.paint(&mut next);
        assert_eq!(next.strokes[0].0, Rect::new(2.0, 2.0, 36.0, 16.0));
        assert_eq!(next.strokes[0].3.width, 4.0);
    });
}

#[test]
fn inside_border_growth_and_removal_need_no_external_width_reservation() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let value = Signal::new(border(2.0));
        let widget = runtime.scope_run(|| {
            // Family 3: the field frame is the NumberField's primary surface,
            // styled through `Styled` (its `frame_style` part is retired).
            openapp_widget::Styled::background(
                openapp_widget::Styled::shadow(
                    openapp_widget::Styled::border(
                        number_field(Signal::new(Some(1.0_f64))),
                        value.clone(),
                    ),
                    Shadow::NONE,
                ),
                Paint::TRANSPARENT,
            )
        });
        let (root, _) = runtime.arena_mut().insert(Box::new(widget));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 120.0,
            height: 30.0,
        });
        runtime.paint(&mut Recorder::default());
        let bounds = runtime.bounds_snapshot_for_test();
        value.set(border(20.0));
        SignalRuntime::flush();
        runtime.apply_pending_signal_dirty();
        let grown = runtime.arena().get(root).unwrap().paint_overflow();
        // An INSIDE border never widens the paint overflow: it stays the
        // chrome's constant AA margin ∪ the armed focus-ring reach (focus-
        // outline: the field's ring may appear on any frame), whatever the
        // border width.
        let expected = openapp_widget::union_overflow(
            Insets::uniform(2.0),
            openapp_style::defaults::focus_outline(&openapp_style::Theme::light())
                .resolve(&openapp_style::Theme::light())
                .reach(),
        );
        assert_eq!(grown, expected);
        runtime.paint(&mut Recorder::default());
        value.set(Border::NONE);
        SignalRuntime::flush();
        runtime.apply_pending_signal_dirty();
        let clearing = runtime.arena().get(root).unwrap().paint_overflow();
        assert_eq!(clearing, grown);
        runtime.paint(&mut Recorder::default());
        let cleared = runtime.arena().get(root).unwrap().paint_overflow();
        assert_eq!(cleared, clearing);
        assert_eq!(runtime.bounds_snapshot_for_test(), bounds);
    });
}

#[test]
fn live_radius_and_resize_update_prepaint_hits_and_retained_pixels() {
    on_main(|| {
        use openapp_geo::Point;
        use openapp_widget::test_support::hit_test;
        use openapp_widgets_testkit::mount;

        let blue = Color::rgb(25, 85, 195);
        let large = Size {
            width: 60.0,
            height: 40.0,
        };
        let small = Size {
            width: 12.0,
            height: 8.0,
        };
        // Fixed expected radii are independent of the production normalizer.
        // The same point enters the rounded clip on shrink and leaves on growth.
        let stages = [
            (0.0, large, 0.0, true),
            (100.0, large, 20.0, false),
            (100.0, small, 4.0, true),
            (100.0, large, 20.0, false),
            (f32::INFINITY, large, 0.0, true),
            (f32::NAN, large, 0.0, true),
            (100.0, small, 4.0, true),
            (0.0, large, 0.0, true),
        ];
        let mut frames = Vec::new();
        {
            let radius = Signal::new(0.0);
            let mut h = mount(large, || {
                container()
                    .corner_radius(radius.clone())
                    .clip_content()
                    .body(container().background(Paint::Solid(blue)))
            });
            let initial_bounds = h.annotations().bounds;
            assert_eq!(initial_bounds.len(), 2);
            let initial_ids: Vec<_> = initial_bounds.iter().map(|(id, _)| *id).collect();
            let mut previous_size = large;
            for (requested, size, _, corner_visible) in stages {
                radius.set(requested);
                SignalRuntime::flush();
                let resized = size != previous_size;
                if resized {
                    h.resize(size);
                }
                // Exercise the existing preparation boundary BEFORE any new paint.
                let runtime = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                runtime.apply_pending_signal_dirty();
                if resized {
                    runtime.layout(size);
                } else {
                    runtime.prepare_geometry();
                }
                let root = runtime.root().unwrap();
                let mut children = Vec::new();
                runtime.arena().get(root).unwrap().children(&mut children);
                assert_eq!(children.len(), 1);
                let child = children[0];
                let corner = hit_test(
                    &runtime.arena(),
                    runtime.bounds_for_test_support(),
                    root,
                    openapp_geo::space::Point::new(2.5, 2.5),
                );
                assert!(
                    corner.contains(&root),
                    "own target must survive rounded child clipping"
                );
                assert_eq!(
                    corner.contains(&child),
                    corner_visible,
                    "prepaint radius {requested}, size {size:?}"
                );
                assert!(hit_test(
                    &runtime.arena(),
                    runtime.bounds_for_test_support(),
                    root,
                    Point::new(size.width, size.height * 0.5)
                )
                .is_empty());
                h.tick_until_idle();
                let frame = h.snapshot();
                assert_eq!(frame.pixel(2, 2) == [25, 85, 195, 255], corner_visible);
                assert_eq!(
                    frame.pixel((size.width / 2.0) as u32, (size.height / 2.0) as u32),
                    [25, 85, 195, 255]
                );
                let bounds = h.annotations().bounds;
                assert_eq!(bounds.len(), initial_ids.len());
                assert!(
                    bounds.iter().all(|(id, rect)| initial_ids.contains(id)
                        && *rect == openapp_geo::Rect::new(0.0, 0.0, size.width, size.height)),
                    "radius must not reserve space or remount the tree"
                );
                frames.push(frame);
                previous_size = size;
            }
        }
        // Drop the live app before reference mounts: no cross-app global state.
        for ((_, size, canonical, _), actual) in stages.into_iter().zip(frames) {
            let mut reference = mount(size, || {
                container()
                    .corner_radius(canonical)
                    .clip_content()
                    .body(container().background(Paint::Solid(blue)))
            });
            assert!(
                actual == reference.snapshot(),
                "retained frame differs from fresh radius {canonical}, size {size:?}"
            );
        }
    });
}
