use crate::composed_editor_runtime as fixture;
use openapp_geo::space::{Local, Point, Rect};
use openapp_geo::Size;
use openapp_scene::{scene_view, ScenePixelUnit, SceneViewMode, Viewport, Zoom, ZoomBounds};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::Sizable;
use openapp_widgets::*;
fn size(w: f32, h: f32) -> Size {
    Size {
        width: w,
        height: h,
    }
}
fn tick(rt: &mut openapp_widget::Runtime, w: f32, h: f32) {
    let mut p = openapp_paint::test_support::MockPainter::default();
    for _ in 0..3 {
        rt.tick(&[], size(w, h), &mut p);
    }
}
fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.005, "{a} != {b}");
}
#[test]
fn fit_math_handles_rotation_origin_padding_clamp_and_invalid_geometry() {
    let b = Rect::<Local>::new(-40., 70., 400., 200.);
    for angle in [0., 0.3, std::f32::consts::FRAC_PI_2, -2.] {
        let v = Viewport::new()
            .with_rotation(angle)
            .fitted_to(b, size(800., 600.), 20., ZoomBounds::new(0.001, 100.))
            .unwrap();
        let mapped = openapp_widget::map_rect_aabb(v.to_affine(), b);
        close(mapped.origin.x + mapped.size.width / 2., 400.);
        close(mapped.origin.y + mapped.size.height / 2., 300.);
        assert!(mapped.size.width <= 760.01 && mapped.size.height <= 560.01);
        assert!(mapped.size.width >= 759.99 || mapped.size.height >= 559.99);
        assert!(v.to_affine().invert().is_some());
    }
    let v = Viewport::new()
        .fitted_to(b, size(800., 600.), 20., ZoomBounds::new(0.1, 1.))
        .unwrap();
    assert_eq!(v.zoom().get(), 1.);
    for bad in [
        Rect::new(0., 0., 0., 2.),
        Rect::new(f32::NAN, 0., 1., 1.),
        Rect::new(0., 0., f32::INFINITY, 1.),
    ] {
        assert!(Viewport::new()
            .fitted_to(bad, size(800., 600.), 20., ZoomBounds::default())
            .is_none());
    }
    for bad in [size(0., 10.), size(f32::NAN, 1.), size(20., 20.)] {
        assert!(Viewport::new()
            .fitted_to(b, bad, 20., ZoomBounds::default())
            .is_none());
    }
    assert!(Viewport::new()
        .fitted_to(b, size(800., 600.), -1., ZoomBounds::default())
        .is_none());
    let changed = Viewport::new().with_axis_zoom(Zoom::new(1.), Zoom::new(3.));
    assert!(!openapp_geo::MemoEq::memo_eq(&Viewport::new(), &changed));
}
#[test]
fn retained_handle_fits_then_preserves_manual_navigation_and_refits_explicitly() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Signal::new(Rect::<Local>::new(10., 20., 400., 200.));
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let view = scene_view(text("ordinary native widget"), bounds.clone());
                h = Some(view.view_handle());
                view
            });
            let h = h.unwrap();
            tick(&mut rt, 900., 500.);
            assert_eq!(h.view_mode_signal().peek(), SceneViewMode::FitContent);
            let v = h.viewport_peek();
            let mapped = openapp_widget::map_rect_aabb(v.to_affine(), bounds.peek());
            close(mapped.origin.x + mapped.size.width / 2., 450.);
            close(mapped.origin.y + mapped.size.height / 2., 250.);
            tick(&mut rt, 600., 400.);
            assert_ne!(h.viewport_peek(), v);
            h.pan_by(10., 20.);
            let manual = h.viewport_peek();
            assert_eq!(h.view_mode_signal().peek(), SceneViewMode::Manual);
            bounds.set(Rect::new(-100., 10., 700., 400.));
            tick(&mut rt, 700., 500.);
            assert_eq!(h.viewport_peek(), manual);
            h.fit_content(24.);
            tick(&mut rt, 700., 500.);
            assert_eq!(h.view_mode_signal().peek(), SceneViewMode::FitContent);
            assert_ne!(h.viewport_peek(), manual);
            let fitted = h.viewport_peek();
            assert!(!h.fit_rect(Rect::new(0., 0., 0., 1.), 4.));
            assert_eq!(h.viewport_peek(), fitted);
            assert_eq!(h.view_mode_signal().peek(), SceneViewMode::FitContent);
        });
    });
}
#[test]
fn actual_units_follow_dpi_and_handle_is_inert_after_scope_teardown() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = scene_view(text("content"), Rect::<Local>::new(0., 0., 400., 200.));
                h = Some(v.view_handle());
                v
            });
            let h = h.unwrap();
            rt.set_headless_scale_factor(Some(2.));
            tick(&mut rt, 900., 500.);
            h.actual_size(ScenePixelUnit::Logical);
            tick(&mut rt, 900., 500.);
            close(h.viewport_peek().zoom().get(), 1.);
            h.actual_size(ScenePixelUnit::Device);
            tick(&mut rt, 900., 500.);
            close(h.viewport_peek().zoom().get(), 0.5);
            rt.set_headless_scale_factor(Some(1.5));
            tick(&mut rt, 900., 500.);
            close(h.viewport_peek().zoom().get(), 1. / 1.5);
            h.set_zoom(h.viewport_center(), Zoom::new(2.));
            let manual = h.viewport_peek();
            rt.set_headless_scale_factor(Some(3.));
            tick(&mut rt, 900., 500.);
            assert_eq!(h.viewport_peek(), manual);
            drop(rt);
            let last = h.viewport_peek();
            assert!(!h.is_live());
            h.pan_by(100., 100.);
            h.fit_content(12.);
            assert!(!h.set_zoom(Point::new(0., 0.), Zoom::new(3.)));
            assert_eq!(h.viewport_peek(), last);
        });
    });
}
#[test]
fn generic_adapter_keeps_native_child_identity_and_focused_viewing_keys_work() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = scene_view(text("content"), Rect::<Local>::new(0., 0., 400., 200.));
                h = Some(v.view_handle());
                v
            });
            let h = h.unwrap();
            tick(&mut rt, 900., 500.);
            let before = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>();
            let owner = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| {
                    rt.arena()
                        .get(*id)
                        .is_some_and(|w| w.type_name() == "SceneView")
                })
                .unwrap()
                .0;
            assert!(rt.ax_enqueue_action(
                openapp_platform::AxTarget::Widget(owner),
                openapp_platform::AxGesture::Focus
            ));
            tick(&mut rt, 900., 500.);
            let fitted = h.viewport_peek();
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::ArrowRight)
                    .build(),
            );
            assert_ne!(h.viewport_peek(), fitted);
            assert_eq!(h.view_mode_signal().peek(), SceneViewMode::Manual);
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::Home).build(),
            );
            tick(&mut rt, 900., 500.);
            assert_eq!(h.view_mode_signal().peek(), SceneViewMode::FitContent);
            for _ in 0..4 {
                h.zoom_at(Point::new(100., 100.), 1.2);
                h.rotate_at(Point::new(100., 100.), 0.1);
                h.pan_by(4., 3.);
                tick(&mut rt, 900., 500.);
            }
            let after = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>();
            assert_eq!(before, after);
        });
    });
}
#[cfg(feature = "skia")]
mod native {
    use super::*;
    fn png(w: u32, h: u32, rgba: [u8; 4]) -> openapp_paint::ImageSource {
        let mut bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut bytes, w, h);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut writer = e.write_header().unwrap();
            writer
                .write_image_data(&rgba.repeat((w * h) as usize))
                .unwrap();
        }
        openapp_paint::ImageSource::Bytes(std::sync::Arc::from(bytes))
    }
    #[test]
    fn metadata_is_coherent_and_scene_follows_ready_sources_without_rebuilding_image() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let source = Signal::new(png(400, 200, [220, 30, 70, 255]));
                let mut metadata = None;
                let mut h = None;
                let mut rt = fixture::mounted(|| {
                    let i = image(source.clone()).accessibility_label("Sample image");
                    metadata = Some(i.metadata_signal());
                    let v = i.into_scene();
                    h = Some(v.view_handle());
                    column()
                        .fill()
                        .child(scene_toolbar(v.view_handle()))
                        .child(v)
                });
                let metadata = metadata.unwrap();
                let h = h.unwrap();
                tick(&mut rt, 900., 500.);
                assert_eq!(metadata.peek().natural_size, Some(size(400., 200.)));
                assert_eq!(metadata.peek().state, ImageLoadState::Ready);
                let first_key = metadata.peek().source_key;
                let first_view = h.viewport_peek();
                let image_id = rt
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .find(|(id, _)| {
                        rt.arena()
                            .get(*id)
                            .is_some_and(|w| w.type_name() == "Image")
                    })
                    .unwrap()
                    .0;
                source.set(png(100, 300, [30, 160, 220, 255]));
                tick(&mut rt, 900., 500.);
                assert_ne!(metadata.peek().source_key, first_key);
                assert_eq!(metadata.peek().natural_size, Some(size(100., 300.)));
                assert_ne!(h.viewport_peek(), first_view);
                assert!(rt.arena().get(image_id).is_some());
                h.pan_by(10., 10.);
                let manual = h.viewport_peek();
                source.set(png(300, 100, [10, 180, 30, 255]));
                tick(&mut rt, 900., 500.);
                assert_eq!(h.viewport_peek(), manual);
                source.set(openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
                    &b"broken"[..],
                )));
                tick(&mut rt, 900., 500.);
                assert!(matches!(metadata.peek().state, ImageLoadState::Failed(_)));
                assert_eq!(metadata.peek().natural_size, None);
                assert_eq!(h.viewport_peek(), manual);
            });
        });
    }
    #[test]
    fn async_image_arrival_fits_and_stale_completion_cannot_replace_new_source() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                openapp_async::install_spawner(openapp_async::noop_spawner());
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("sample.png");
                let openapp_paint::ImageSource::Bytes(bytes) = png(120, 60, [230, 40, 60, 255])
                else {
                    unreachable!()
                };
                std::fs::write(&path, bytes.as_ref()).unwrap();
                let source = Signal::new(openapp_paint::ImageSource::file_url(&path).unwrap());
                let mut metadata = None;
                let mut h = None;
                let mut rt = fixture::mounted(|| {
                    let i = image(source.clone()).accessibility_label("Async sample");
                    metadata = Some(i.metadata_signal());
                    let v = i.into_scene();
                    h = Some(v.view_handle());
                    v
                });
                let h = h.unwrap();
                let metadata = metadata.unwrap();
                assert_eq!(metadata.peek().state, ImageLoadState::Loading);
                openapp_async::drain_main_thread_queue();
                tick(&mut rt, 900., 500.);
                assert_eq!(metadata.peek().natural_size, Some(size(120., 60.)));
                assert_eq!(h.view_mode_signal().peek(), SceneViewMode::FitContent);
                assert!(h.viewport_peek().zoom().get() > 1.);
                h.pan_by(5., 7.);
                let manual = h.viewport_peek();
                let second = dir.path().join("second.png");
                std::fs::write(&second, bytes.as_ref()).unwrap();
                source.set(openapp_paint::ImageSource::file_url(&second).unwrap());
                tick(&mut rt, 900., 500.);
                source.set(png(80, 40, [10, 20, 220, 255]));
                SignalRuntime::flush();
                openapp_async::drain_main_thread_queue();
                tick(&mut rt, 900., 500.);
                assert_eq!(metadata.peek().natural_size, Some(size(80., 40.)));
                assert_eq!(h.viewport_peek(), manual);
                source.set(
                    openapp_paint::ImageSource::file_url(&dir.path().join("missing.png")).unwrap(),
                );
                tick(&mut rt, 900., 500.);
                openapp_async::drain_main_thread_queue();
                tick(&mut rt, 900., 500.);
                assert!(matches!(metadata.peek().state, ImageLoadState::Failed(_)));
                assert_eq!(metadata.peek().natural_size, None);
                assert_eq!(h.viewport_peek(), manual);
            });
        });
    }
    #[test]
    fn native_image_view_renders_fit_rotation_and_toolbar_at_large_rtl_text() {
        openapp_test_worker::on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut h = None;
                let mut rt = fixture::mounted(|| {
                    let v = image(png(400, 200, [220, 40, 70, 255]))
                        .accessibility_label("Red sample")
                        .into_scene();
                    h = Some(v.view_handle());
                    column()
                        .fill()
                        .child(scene_toolbar(v.view_handle()))
                        .child(v)
                });
                let h = h.unwrap();
                let a = fixture::capture(&mut rt, "image-fit");
                assert!(
                    a.chunks_exact(4)
                        .filter(|p| p[0] > 180 && p[1] < 80 && p[2] < 110)
                        .count()
                        > 50_000
                );
                h.rotate_at(h.viewport_center(), std::f32::consts::FRAC_PI_2);
                h.fit_content(16.);
                let b = fixture::capture(&mut rt, "image-rotated");
                assert_ne!(a, b);
                let _reset = fixture::PreferencesReset::large_text();
                rt.subscribe_theme(Signal::new(openapp_style::Theme::dark()));
                rt.set_direction_for_test(openapp_geo::LayoutDirection::Rtl);
                fixture::capture(&mut rt, "image-large-dark-rtl");
            });
        });
    }
}
#[cfg(feature = "skia")]
#[test]
fn native_editor_keeps_focus_composition_and_editing_keys_during_view_changes() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bounds = Signal::new(Rect::<Local>::new(0., 0., 400., 70.));
            let mut h = None;
            let mut edit = None;
            let mut rt = fixture::mounted(|| {
                let field = text_field_bound(Signal::new("seed".to_string()));
                edit = Some(field.handle());
                let v = scene_view(field.build(), bounds.clone());
                h = Some(v.view_handle());
                v
            });
            let h = h.unwrap();
            let edit = edit.unwrap();
            tick(&mut rt, 900., 500.);
            let field = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| {
                    rt.arena()
                        .get(*id)
                        .is_some_and(|w| w.type_name() == "TextField")
                })
                .unwrap()
                .0;
            rt.ax_enqueue_action(
                openapp_platform::AxTarget::Widget(field),
                openapp_platform::AxGesture::Focus,
            );
            tick(&mut rt, 900., 500.);
            assert_eq!(rt.focus().focused().unwrap().id(), field);
            rt.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                preedit: "かな".into(),
                cursor: Some((6, 6)),
            });
            assert!(edit.composition_range().is_some());
            let composition = edit.composition_range();
            h.zoom_at(Point::new(200., 100.), 1.2);
            h.pan_by(3., 4.);
            h.rotate_at(Point::new(200., 100.), 0.2);
            bounds.set(Rect::new(0., 0., 500., 90.));
            tick(&mut rt, 900., 500.);
            assert_eq!(rt.focus().focused().unwrap().id(), field);
            assert_eq!(edit.composition_range(), composition);
            let view = h.viewport_peek();
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::Character(
                    "0".into(),
                ))
                .build(),
            );
            assert_eq!(h.viewport_peek(), view);
            rt.dispatch_event(&openapp_platform::UiEvent::ImeCommit {
                text: "かな".into(),
            });
            assert!(edit.composition_range().is_none());
            assert!(edit.text().with(|s| s.contains("かな")));
        });
    });
}
#[test]
fn retained_commands_repaint_only_their_receiving_window() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut a = None;
            let mut b = None;
            let mut first = fixture::mounted_in(301, || {
                let v = scene_view(text("First"), Rect::<Local>::new(0., 0., 300., 100.));
                a = Some(v.view_handle());
                v
            });
            let mut second = fixture::mounted_in(302, || {
                let v = scene_view(text("Second"), Rect::<Local>::new(0., 0., 300., 100.));
                b = Some(v.view_handle());
                v
            });
            let a = a.unwrap();
            let b = b.unwrap();
            tick(&mut first, 900., 500.);
            tick(&mut second, 900., 500.);
            let unchanged = b.viewport_peek();
            openapp_widget::Runtime::clear_pending_signal_dirty();
            a.pan_by(15., 20.);
            SignalRuntime::flush();
            assert_eq!(b.viewport_peek(), unchanged);
            first.apply_pending_signal_dirty();
            second.apply_pending_signal_dirty();
            let dirty = |rt: &openapp_widget::Runtime| {
                rt.bounds_snapshot_for_test()
                    .into_iter()
                    .filter(|(id, _)| {
                        rt.arena()
                            .get(*id)
                            .is_some_and(|w| w.type_name() == "SceneView")
                    })
                    .any(|(id, _)| {
                        rt.arena()
                            .dirty_bits_for(id)
                            .is_some_and(|b| b.paint_dirty() || b.layout_dirty())
                    })
            };
            assert!(dirty(&first));
            assert!(!dirty(&second));
        });
    });
}
#[cfg(feature = "skia")]
#[test]
fn metadata_observation_does_not_retain_pixel_source_after_image_drops() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(
                include_bytes!("../style_support/image_witness_48x24.png").as_slice(),
            );
            let weak = std::sync::Arc::downgrade(&bytes);
            let mut rt = fixture::mounted(|| text("host"));
            let metadata = rt.scope_run(|| {
                let image = image(openapp_paint::ImageSource::Bytes(bytes.clone()));
                let metadata = image.metadata_signal();
                assert_eq!(metadata.peek().state, ImageLoadState::Ready);
                drop(image);
                metadata
            });
            drop(bytes);
            rt.flush_signals();
            assert!(weak.upgrade().is_none());
            assert_eq!(metadata.peek().natural_size, Some(size(48., 24.)));
        });
    });
}
#[cfg(feature = "skia")]
#[test]
fn toolbar_zoom_accepts_number_field_submission_without_overwriting_pending_spelling() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = scene_view(text("Content"), Rect::<Local>::new(0., 0., 400., 200.));
                h = Some(v.view_handle());
                column()
                    .fill()
                    .child(scene_toolbar(v.view_handle()))
                    .child(v)
            });
            let h = h.unwrap();
            tick(&mut rt, 900., 500.);
            let (number, field) = {
                let arena = rt.arena();
                let number = rt
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .find(|(id, _)| {
                        arena
                            .get(*id)
                            .is_some_and(|w| w.type_name().contains("NumberField"))
                    })
                    .unwrap()
                    .0;
                let field = rt
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .find(|(id, _)| arena.get(*id).is_some_and(|w| w.type_name() == "TextField"))
                    .unwrap()
                    .0;
                (number, field)
            };
            let focus = rt.scope_run(openapp_widget::focus_requester);
            focus.request(field);
            tick(&mut rt, 900., 500.);
            assert_eq!(rt.focus().focused().unwrap().id(), field);
            let text = {
                let arena = rt.arena();
                let n = (arena.get(number).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<NumberField<f32>>()
                    .unwrap();
                n.set_text_for_test("40".into());
                n.text_signal_for_test()
            };
            h.zoom_at(h.viewport_center(), 1.1);
            tick(&mut rt, 900., 500.);
            assert_eq!(text.peek(), "40");
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::Enter).build(),
            );
            tick(&mut rt, 900., 500.);
            close(h.viewport_peek().zoom().get(), 0.4);
            assert_eq!(text.peek(), "");
            let previous = h.viewport_peek();
            {
                let arena = rt.arena();
                let n = (arena.get(number).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<NumberField<f32>>()
                    .unwrap();
                n.set_text_for_test("invalid".into());
            }
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown::new(openapp_platform::Key::Enter).build(),
            );
            tick(&mut rt, 900., 500.);
            assert_eq!(h.viewport_peek(), previous);
        });
    });
}
#[test]
fn actual_size_refuses_incompatible_limits_and_dpi_without_misreporting_scale() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = None;
            let mut rt = fixture::mounted(|| {
                let v = scene_view(text("content"), Rect::<Local>::new(0., 0., 400., 200.))
                    .gestures(
                        openapp_scene::ViewportGestures::default()
                            .zoom_bounds(ZoomBounds::new(0.5, 4.)),
                    );
                h = Some(v.view_handle());
                v
            });
            let h = h.unwrap();
            rt.set_headless_scale_factor(Some(2.));
            tick(&mut rt, 900., 500.);
            assert!(h.actual_size(ScenePixelUnit::Device));
            tick(&mut rt, 900., 500.);
            close(h.viewport_peek().zoom().get(), 0.5);
            let actual = h.viewport_peek();
            rt.set_headless_scale_factor(Some(3.));
            tick(&mut rt, 900., 500.);
            assert_eq!(h.view_mode_signal().peek(), SceneViewMode::Manual);
            assert_eq!(h.viewport_peek(), actual);
            assert!(!h.actual_size(ScenePixelUnit::Device));
            assert_eq!(h.viewport_peek(), actual);
            h.set_viewport(
                Viewport::new()
                    .with_axis_zoom(Zoom::new(0.5), Zoom::new(0.5))
                    .with_pan(Point::new(f32::MAX, 0.)),
            );
            assert!(h.actual_size(ScenePixelUnit::Logical));
            close(h.viewport_peek().zoom().get(), 1.);
        });
    });
}
