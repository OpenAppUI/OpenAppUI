//! Private viewport fallback and ordinary mounted input/accessibility routing.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn viewport_fallback_keeps_mounted_hit_testing_and_accessibility() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::__private::compositor::{
            gpu as wgpu, Viewport, ViewportFactory, ViewportRenderer,
        };
        use openapp_widget::{Accessible, Sizable, Styled};
        use std::{cell::Cell, rc::Rc};
        struct NoDevice;
        impl ViewportFactory for NoDevice {
            fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
                panic!("software fallback must not initialize GPU producer");
            }
        }
        let clicks = Rc::new(Cell::new(0));
        let sink = clicks.clone();
        let viewport = Viewport::new(NoDevice, openapp_paint::Color::rgb(30, 60, 90));
        let mut harness = openapp_widgets_testkit::mount(
            openapp_geo::Size {
                width: 100.,
                height: 60.,
            },
            move || {
                let leaf = openapp_widgets::__private::GpuViewport::new(viewport)
                    .height(40.)
                    .accessibility_label("Private viewport");
                leaf.pressed().listen(move |_| sink.set(sink.get() + 1));
                openapp_widgets::column()
                    .backdrop_material(openapp_paint::BackdropMaterial::new(
                        5.,
                        0.8,
                        openapp_paint::Color::rgba(40, 60, 80, 20),
                        openapp_paint::Color::rgb(20, 30, 40),
                    ))
                    .composition_isolation(openapp_paint::CompositionIsolation::Isolate)
                    .child(leaf)
            },
        );
        harness.tick();
        assert_eq!(harness.pixel_at(20, 20), [30, 60, 90, 255]);
        let hit = harness
            .find(openapp_platform::query::Query::label("Private viewport"))
            .unique_ax()
            .unwrap();
        assert!(
            (hit.bounds.unwrap().size.height - 40.).abs() < 0.5,
            "preferred viewport height collapsed inside a column"
        );
        let mut recorder =
            openapp_paint::__private::compositor::SceneRecorder::new((100, 60), 1.).unwrap();
        openapp_platform::App::draw(
            harness.app_mut(),
            openapp_platform::WindowId::MAIN,
            &mut recorder,
            openapp_geo::Size {
                width: 100.,
                height: 60.,
            },
        );
        let trace = recorder.finish().unwrap().trace(1).unwrap();
        assert!(
            trace.iter().any(|item| matches!(
                item,
                openapp_paint::__private::compositor::TraceEvent::BeginGroup(_)
            )),
            "runtime isolation property did not produce a scene group"
        );
        assert!(
            trace.iter().any(|item| matches!(
                item,
                openapp_paint::__private::compositor::TraceEvent::Backdrop { .. }
            )),
            "mounted style material did not enter the graph"
        );
        assert_eq!(
            trace
                .iter()
                .filter(|item| matches!(
                    item,
                    openapp_paint::__private::compositor::TraceEvent::Viewport(_)
                ))
                .count(),
            1,
            "mounted viewport did not become a scene leaf"
        );
        harness.click_label("Private viewport");
        assert_eq!(
            clicks.get(),
            1,
            "ordinary native hit routing must reach the mounted viewport"
        );
    });
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[path = "style_support/findbar_fixture.rs"]
mod findbar_fixture;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn findbar_material_renders_over_real_native_backdrop() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_geo::space::Rect;
        use openapp_paint::__private::compositor::{
            render_scene_for_test, SceneRecorder, TraceEvent,
        };
        use openapp_paint::{Color, Paint, Painter};
        let bar = findbar_fixture::FindBarFixture::new(
            openapp_widgets::find_bar()
                .query("Material foreground")
                .build(),
            Rect::new(0., 0., 600., 180.),
        );
        let custom = openapp_paint::BackdropMaterial::new(
            3.,
            1.5,
            Color::rgba(20, 80, 40, 80),
            Color::rgb(10, 30, 20),
        );
        let styled = findbar_fixture::FindBarFixture::new(
            openapp_widgets::find_bar()
                .panel_style(openapp_widget::SurfaceStyle::new().backdrop_material(custom))
                .build(),
            Rect::new(0., 0., 600., 180.),
        );
        let mut mock = openapp_paint::test_support::MockPainter::new();
        styled.paint(&mut mock, &openapp_style::Theme::light());
        assert!(
            mock.calls.iter().any(|call| matches!(call,
            openapp_paint::test_support::PaintCall::Material { params, .. } if *params == custom)),
            "FindBar panel must honor its declared style material"
        );
        let mut images = Vec::new();
        for (label, color) in [
            ("red", Color::rgb(160, 30, 40)),
            ("blue", Color::rgb(30, 60, 160)),
        ] {
            let mut recorder = SceneRecorder::new((600, 180), 1.).unwrap();
            recorder.fill_rect(Rect::new(0., 0., 600., 180.), &Paint::Solid(color));
            for x in (0..600).step_by(8) {
                recorder.fill_rect(
                    Rect::new(x as f32, 0., 4., 180.),
                    &Paint::Solid(Color::rgb(220, 220, 220)),
                );
            }
            bar.paint(&mut recorder, &openapp_style::Theme::light());
            let scene = recorder.finish().unwrap();
            assert_eq!(
                scene
                    .trace(1)
                    .unwrap()
                    .iter()
                    .filter(|item| matches!(item, TraceEvent::Backdrop { .. }))
                    .count(),
                1
            );
            let bytes = render_scene_for_test(&scene, Color::rgb(255, 255, 255)).unwrap();
            let directory = openapp_env::dump_dir("p4-compositor-findbar");
            std::fs::create_dir_all(&directory).unwrap();
            openapp_paint::test_support::golden::write_png(
                &directory.join(format!("{label}.png")),
                600,
                180,
                &bytes,
            )
            .unwrap();
            images.push(bytes);
        }
        // The empty bottom band of the actual panel exposes the filtered backdrop.
        let index = (43 * 600 + 220) * 4;
        assert_ne!(
            &images[0][index..index + 3],
            &images[1][index..index + 3],
            "FindBar must sample its actual earlier backdrop"
        );
    });
}

/// The real mounted subscriptions must schedule a frame before any explicit draw.
/// Pixel checks then execute the resulting recording on Metal, including removal.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn mounted_composition_changes_schedule_repaint_and_replace_previous_pixels() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::__private::compositor::{
            render_scene_for_test, SceneRecorder, TraceEvent,
        };
        use openapp_paint::{BackdropMaterial, Color, CompositionIsolation, Paint};
        use openapp_platform::{App, WindowId};
        use openapp_signals::Signal;
        use openapp_style::AccessibilityPreferences;
        use openapp_widget::{Sizable, Styled, WidgetApp};
        // Restore the process-global preference even if an assertion panics.
        struct Restore(AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(AccessibilityPreferences::system_snapshot());
        AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
        let glass = BackdropMaterial::new(0., 0., Color::rgba(0, 0, 0, 0), Color::rgb(0, 255, 0));
        let material = Signal::new(BackdropMaterial::NONE);
        let isolation = Signal::new(CompositionIsolation::Auto);
        let (m, i) = (material.clone(), isolation.clone());
        let size = openapp_geo::Size {
            width: 96.,
            height: 96.,
        };
        let mut harness = openapp_widgets_testkit::mount(size, move || {
            openapp_widgets::container()
                .background(Paint::Solid(Color::rgb(0, 0, 255)))
                .body(
                    openapp_widgets::container().composition_isolation(i).body(
                        openapp_widgets::container()
                            .width(64.)
                            .height(64.)
                            .backdrop_material(m),
                    ),
                )
        });
        harness.tick(); // Establish geometry once; later changes must wake themselves.
        let capture = |harness: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let mut recorder = SceneRecorder::new((96, 96), 1.).unwrap();
            harness.app_mut().draw(WindowId::MAIN, &mut recorder, size);
            let scene = recorder.finish().unwrap();
            let trace = scene.trace(1).unwrap();
            let pixels = render_scene_for_test(&scene, Color::rgb(0, 0, 255)).unwrap();
            (pixels, trace)
        };
        let dirty = |harness: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>| {
            let _ = harness.app_mut().about_to_wait();
            harness.app_mut().window_needs_redraw(WindowId::MAIN)
        };
        let pixel = |bytes: &[u8]| -> [u8; 4] {
            bytes[(20 * 96 + 20) * 4..(20 * 96 + 20) * 4 + 4]
                .try_into()
                .unwrap()
        };
        let (initial, _) = capture(&mut harness);
        assert_eq!(pixel(&initial), [0, 0, 255, 255]);
        assert!(!dirty(&mut harness), "initial frame must reach idle");

        material.set(glass);
        assert!(
            dirty(&mut harness),
            "material change must schedule repaint without a forced tick"
        );
        let (desaturated, trace) = capture(&mut harness);
        assert!(trace
            .iter()
            .any(|e| matches!(e, TraceEvent::Backdrop { .. })));
        let gray = pixel(&desaturated);
        assert!(
            gray[0] > 50
                && gray[0] < 100
                && gray[0].abs_diff(gray[1]) <= 2
                && gray[1].abs_diff(gray[2]) <= 2,
            "linear blue luminance should become gray: {gray:?}"
        );
        assert!(!dirty(&mut harness));

        isolation.set(CompositionIsolation::Isolate);
        assert!(
            dirty(&mut harness),
            "isolation change must schedule repaint"
        );
        let (isolated, trace) = capture(&mut harness);
        assert!(trace.iter().any(|e| matches!(e, TraceEvent::BeginGroup(_))));
        assert_eq!(
            pixel(&isolated),
            [0, 0, 255, 255],
            "isolated descendant cannot sample parent's blue backdrop"
        );
        isolation.set(CompositionIsolation::Auto);
        assert!(dirty(&mut harness));
        assert_eq!(
            capture(&mut harness).0,
            desaturated,
            "removing isolation restores backdrop sampling"
        );

        let mut preferences = AccessibilityPreferences::default();
        preferences.reduce_transparency = true;
        AccessibilityPreferences::set_system_for_test(preferences);
        assert!(
            dirty(&mut harness),
            "OS reduced-transparency change must schedule repaint"
        );
        let (opaque, trace) = capture(&mut harness);
        assert_eq!(pixel(&opaque), [0, 255, 0, 255]);
        assert!(
            !trace
                .iter()
                .any(|e| matches!(e, TraceEvent::Backdrop { .. })),
            "reduced transparency must remove the glass pass"
        );
        AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
        assert!(dirty(&mut harness));
        assert_eq!(capture(&mut harness).0, desaturated);

        material.set(BackdropMaterial::NONE);
        assert!(
            dirty(&mut harness),
            "removing material must invalidate retained content"
        );
        let (removed, trace) = capture(&mut harness);
        assert_eq!(removed, initial, "removed glass must leave no stale pixels");
        assert!(!trace
            .iter()
            .any(|e| matches!(e, TraceEvent::Backdrop { .. })));
        assert!(
            !dirty(&mut harness),
            "completed changes must return to idle"
        );
    });
}
