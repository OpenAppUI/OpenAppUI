//! Native retained-frame regression: no fresh offscreen render is used as oracle.
//! Run on an unlocked macOS or Windows desktop with native GPU validation.
//! The analytic samples use solid primaries, linear-light source-over, and the
//! documented luminance coefficients; they deliberately avoid text/rounded edges.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
mod native {
    use openapp_geo::{Point, Size};
    use openapp_paint::{
        __private::compositor::*, BackdropMaterial, Color, CompositionIsolation, Paint,
    };
    use openapp_platform::{App, WindowId};
    use openapp_signals::Signal;
    use openapp_style::AccessibilityPreferences;
    use openapp_widget::{
        OverlayOrigin, Popup, PopupAnchor, PopupDismissReason, Sizable, Styled, SurfaceStyle,
        Widget, WidgetApp,
    };
    use openapp_widgets::{__private::GpuViewport, container, dialog, menu};
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::Window,
    };

    const SIZE: Size = Size {
        width: 480.,
        height: 320.,
    };
    const EXTENT: (u32, u32) = (480, 320);
    const RED: Color = Color::rgb(255, 0, 0);
    const BLUE: Color = Color::rgb(0, 0, 255);
    const GREEN: Color = Color::rgb(0, 255, 0);

    // Deterministic animation clock: requests change GPU output without touching
    // a Signal or any WidgetApp paint subscription.
    struct Producer(Rc<Cell<bool>>);
    impl ViewportFactory for Producer {
        fn init(&self, _: &gpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
            Ok(Box::new(Producer(self.0.clone())))
        }
    }
    impl ViewportRenderer for Producer {
        fn render(&mut self, frame: ViewportFrame<'_>) -> Result<(), String> {
            let attachments = [Some(gpu::RenderPassColorAttachment {
                view: frame.target,
                depth_slice: None,
                resolve_target: None,
                ops: gpu::Operations {
                    load: gpu::LoadOp::Clear(if self.0.get() {
                        gpu::Color::BLUE
                    } else {
                        gpu::Color::RED
                    }),
                    store: gpu::StoreOp::Store,
                },
            })];
            let _pass = frame.encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                color_attachments: &attachments,
                ..Default::default()
            });
            Ok(())
        }
    }
    // A mounted production GpuViewport with the ordinary tooltip capability.
    // Only the declaration is fixture code; target selection and presentation
    // remain the runtime and TooltipOverlay implementations.
    struct TooltipViewport {
        inner: GpuViewport,
        text: Signal<String>,
        anchor: Signal<Option<openapp_geo::space::Rect<openapp_geo::space::Local>>>,
    }
    impl openapp_widget::Renderable for TooltipViewport {
        fn paint(
            &self,
            ctx: &mut openapp_widget::PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            self.inner.paint(ctx, bounds);
        }
    }
    impl Widget for TooltipViewport {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn layout_style(&self) -> openapp_widget::LayoutStyle {
            self.inner.layout_style()
        }
        fn intrinsic_size(
            &self,
            ctx: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            self.inner.intrinsic_size(ctx)
        }
        fn mount(&self, ctx: &openapp_widget::MountCtx<'_>) {
            ctx.declare_tooltip(
                openapp_widget::TooltipDecl::new(self.text.clone()).anchor(self.anchor.read_only()),
            );
        }
    }
    struct Fixture {
        app: WidgetApp,
        compositor: GpuCompositor,
        pump: Box<dyn FnMut()>,
        viewport: Viewport,
        blue: Rc<Cell<bool>>,
        tooltip: Signal<String>,
        tooltip_anchor: Signal<Option<openapp_geo::space::Rect<openapp_geo::space::Local>>>,
    }
    impl Fixture {
        fn new(window: Rc<Window>, pump: Box<dyn FnMut()>) -> Self {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let blue = Rc::new(Cell::new(false));
            let viewport = Viewport::new(Producer(blue.clone()), Color::rgb(255, 0, 255));
            let view = viewport.clone();
            let tooltip = Signal::new(String::new());
            let tooltip_anchor =
                Signal::new(Some(openapp_geo::space::Rect::new(60., 30., 20., 10.)));
            let (text, anchor) = (tooltip.clone(), tooltip_anchor.clone());
            let mut app = WidgetApp::new(move || {
                WidgetApp::root(TooltipViewport {
                    inner: GpuViewport::new(view.clone())
                        .width(SIZE.width)
                        .height(SIZE.height),
                    text: text.clone(),
                    anchor: anchor.clone(),
                })
            });
            app.window_created(
                WindowId::MAIN,
                &openapp_platform::WindowConfig::default(),
                &openapp_platform::window::empty_window_handle_for_test_support(WindowId::MAIN),
            );
            let compositor = GpuCompositor::new(window, EXTENT)
                .expect("native GPU compositor required; do not skip missing adapters");
            Self {
                app,
                compositor,
                pump,
                viewport,
                blue,
                tooltip,
                tooltip_anchor,
            }
        }
        fn frame(&mut self, expected_dirty: bool, label: &str) -> Vec<u8> {
            let _ = self.app.about_to_wait();
            let dirty = self.app.window_needs_redraw(WindowId::MAIN);
            assert_eq!(
                dirty, expected_dirty,
                "{label}: runtime recording invalidation"
            );
            let before = self.compositor.scene_stats();
            let mut draws = 0;
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                (self.pump)();
                // A retry may already have consumed the dirty recording. Obtain
                // the live app gate again instead of forcing another recording.
                let ui_dirty = self.app.window_needs_redraw(WindowId::MAIN);
                let outcome = self
                    .compositor
                    .frame_scene(EXTENT, 1., Color::rgb(0, 0, 0), ui_dirty, |p| {
                        draws += 1;
                        self.app.draw(WindowId::MAIN, p, SIZE);
                    })
                    .expect(label);
                if matches!(outcome, FrameOutcome::Presented) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "{label}: drawable retry deadline; last outcome {outcome:?}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            let after = self.compositor.scene_stats();
            println!(
                "checkpoint {label}: recordings={}, viewport_frames={}",
                after.recordings, after.viewport_frames
            );
            assert_eq!(
                draws,
                usize::from(expected_dirty),
                "{label}: retained draw callback count"
            );
            assert_eq!(
                after.recordings - before.recordings,
                u64::from(expected_dirty),
                "{label}: recording count"
            );
            if !expected_dirty {
                assert_eq!(
                    after.rasters, before.rasters,
                    "{label}: viewport-only frame rasterized UI"
                );
                assert_eq!(
                    after.ui_flushes, before.ui_flushes,
                    "{label}: viewport-only frame flushed Skia"
                );
            }
            self.compositor
                .scene_pixels_for_test()
                .expect("read retained final output")
        }
        fn animate(&mut self, blue: bool, label: &str) -> Vec<u8> {
            self.blue.set(blue);
            self.viewport.request_frame();
            let before = self.compositor.scene_stats();
            let pixels = self.frame(false, label);
            assert_eq!(
                self.compositor.scene_stats().viewport_frames,
                before.viewport_frames + 1,
                "{label}: producer did not advance exactly once"
            );
            pixels
        }
        fn popup<W: Widget>(
            &mut self,
            content: impl FnOnce() -> W,
            anchor: impl Into<openapp_widget::MaybeSignal<PopupAnchor>>,
        ) -> openapp_widget::PopupId {
            let runtime = self.app.runtime_mut(WindowId::MAIN).unwrap();
            let popup = runtime.scope_run(|| {
                Popup::new(content())
                    .anchor(anchor)
                    .dismiss_on_outside_click(false)
            });
            runtime.push_popup(popup, OverlayOrigin::Window)
        }

        fn close(&mut self, id: openapp_widget::PopupId) {
            assert!(self
                .app
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .dismiss_popup(id, PopupDismissReason::Programmatic));
        }
    }
    fn sample(bytes: &[u8], x: usize, y: usize, expected: [u8; 4], label: &str) {
        let i = (y * EXTENT.0 as usize + x) * 4;
        let actual = &bytes[i..i + 4];
        assert!(
            actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2),
            "{label} at ({x},{y}): {actual:?}, expected {expected:?}"
        );
    }
    fn uniform(bytes: &[u8], expected: [u8; 4], label: &str) {
        assert!(
            bytes
                .chunks_exact(4)
                .all(|p| p.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2)),
            "{label}: stale pixels remain outside the overlays"
        );
    }
    fn at(x: f32, y: f32) -> PopupAnchor {
        PopupAnchor::at_point(Point::new(x, y))
    }
    fn run(mut f: Fixture) {
        struct Restore(AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(AccessibilityPreferences::system_snapshot());
        AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
        uniform(
            &f.frame(true, "initial"),
            [255, 0, 0, 255],
            "initial viewport",
        );
        uniform(
            &f.animate(true, "bare animation"),
            [0, 0, 255, 255],
            "bare animation",
        );

        // Actual Menu in the runtime popup stack. Empty labels keep sample
        // locations independent of font rasterization, while rows remain real.
        let anchor = Signal::new(at(40., 40.));
        let menu_id = f.popup(
            || {
                menu(vec![
                    openapp_platform_services::MenuItem::disabled(""),
                    openapp_platform_services::MenuItem::disabled(""),
                ])
                .background(Paint::Solid(GREEN))
                .corner_radius(0.)
                .shadow(openapp_style::ShadowStyle::NONE)
            },
            anchor.clone(),
        );
        let p = f.frame(true, "menu opens");
        sample(&p, 180, 55, [0, 255, 0, 255], "menu occludes viewport");
        let p = f.animate(false, "animation behind menu");
        sample(&p, 180, 55, [0, 255, 0, 255], "menu stays opaque");
        sample(&p, 10, 10, [255, 0, 0, 255], "exposed viewport advances");

        let second_menu = f.popup(
            || {
                menu(vec![openapp_platform_services::MenuItem::disabled("")])
                    .background(Paint::Solid(BLUE))
                    .corner_radius(0.)
                    .shadow(openapp_style::ShadowStyle::NONE)
            },
            at(110., 45.),
        );
        sample(
            &f.frame(true, "second menu overlaps"),
            180,
            55,
            [0, 0, 255, 255],
            "later menu occludes earlier menu",
        );
        f.close(second_menu);
        sample(
            &f.frame(true, "second menu closes"),
            180,
            55,
            [0, 255, 0, 255],
            "earlier menu restored",
        );
        let dialog_anchor = Signal::new(at(100., 45.));
        let dialog_id = f.popup(
            || {
                dialog(container().width(120.).height(70.)).card_style(
                    SurfaceStyle::new()
                        .background(Paint::Solid(BLUE))
                        .corner_radius(0.)
                        .shadow(openapp_style::ShadowStyle::NONE),
                )
            },
            dialog_anchor.clone(),
        );
        let p = f.frame(true, "dialog opens over menu");
        sample(&p, 150, 65, [0, 0, 255, 255], "later dialog wins overlap");
        dialog_anchor.set(at(280., 180.));
        let p = f.frame(true, "dialog moves");
        sample(
            &p,
            150,
            65,
            [0, 255, 0, 255],
            "old dialog position exposes menu",
        );
        sample(&p, 330, 200, [0, 0, 255, 255], "new dialog position");
        f.close(dialog_id);
        let p = f.frame(true, "dialog closes");
        sample(&p, 150, 65, [0, 255, 0, 255], "dialog removal exposes menu");
        anchor.set(at(250., 160.));
        let p = f.frame(true, "menu moves");
        sample(&p, 180, 55, [255, 0, 0, 255], "old menu position cleared");
        sample(&p, 390, 175, [0, 255, 0, 255], "new menu position");
        f.close(menu_id);
        uniform(
            &f.frame(true, "menu closes"),
            [255, 0, 0, 255],
            "all menu pixels removed",
        );

        // The frame blends encoded sRGB values like Skia. Retaining the UI
        // must preserve source-over opacity over either viewport color.
        let opacity = Signal::new(0.5);
        let id = f.popup(
            || {
                container()
                    .width(100.)
                    .height(80.)
                    .background(Paint::Solid(GREEN))
                    .opacity(opacity.clone())
            },
            at(40., 40.),
        );
        sample(
            &f.frame(true, "translucent panel"),
            60,
            60,
            [127, 128, 0, 255],
            "half green over red",
        );
        sample(
            &f.animate(true, "animation behind opacity"),
            60,
            60,
            [0, 128, 127, 255],
            "half green over blue",
        );
        opacity.set(1.);
        sample(
            &f.frame(true, "opacity changes"),
            60,
            60,
            [0, 255, 0, 255],
            "opaque transition",
        );
        f.close(id);
        uniform(
            &f.frame(true, "opacity panel removed"),
            [0, 0, 255, 255],
            "opacity removal",
        );

        let material = Signal::new(BackdropMaterial::NONE);
        let isolation = Signal::new(CompositionIsolation::Auto);
        let glass = BackdropMaterial::new(4., 0., Color::rgba(0, 0, 0, 0), GREEN);
        let glass_anchor = Signal::new(at(40., 40.));
        let glass_id = f.popup(
            || {
                container()
                    .width(100.)
                    .height(80.)
                    .composition_isolation(isolation.clone())
                    .body(
                        container()
                            .width(100.)
                            .height(80.)
                            .backdrop_material(material.clone()),
                    )
            },
            glass_anchor.clone(),
        );
        sample(
            &f.frame(true, "glass host"),
            60,
            60,
            [0, 0, 255, 255],
            "no material",
        );
        material.set(glass);
        // sRGB encode of linear luminance .0722 and .2126 respectively.
        sample(
            &f.frame(true, "material enabled"),
            60,
            60,
            [76, 76, 76, 255],
            "blue desaturation",
        );
        sample(
            &f.animate(false, "backdrop damage"),
            60,
            60,
            [127, 127, 127, 255],
            "retained glass samples new red",
        );
        glass_anchor.set(at(260., 180.));
        let p = f.frame(true, "glass moves");
        sample(&p, 60, 60, [255, 0, 0, 255], "old glass position clears");
        sample(
            &p,
            280,
            200,
            [127, 127, 127, 255],
            "new glass position filters backdrop",
        );
        glass_anchor.set(at(40., 40.));
        sample(
            &f.frame(true, "glass moves back"),
            60,
            60,
            [127, 127, 127, 255],
            "glass restored",
        );
        isolation.set(CompositionIsolation::Isolate);
        sample(
            &f.frame(true, "isolation enabled"),
            60,
            60,
            [255, 0, 0, 255],
            "isolated glass cannot sample ancestor viewport",
        );
        isolation.set(CompositionIsolation::Auto);
        sample(
            &f.frame(true, "isolation removed"),
            60,
            60,
            [127, 127, 127, 255],
            "backdrop restored",
        );
        let mut preferences = AccessibilityPreferences::default();
        preferences.reduce_transparency = true;
        AccessibilityPreferences::set_system_for_test(preferences);
        sample(
            &f.frame(true, "reduce transparency"),
            60,
            60,
            [0, 255, 0, 255],
            "opaque accessibility fallback",
        );
        sample(
            &f.animate(true, "opaque fallback animation"),
            60,
            60,
            [0, 255, 0, 255],
            "fallback occludes animated content",
        );
        AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
        sample(
            &f.frame(true, "restore transparency"),
            60,
            60,
            [76, 76, 76, 255],
            "live blue backdrop restored",
        );
        material.set(BackdropMaterial::NONE);
        sample(
            &f.frame(true, "material removed"),
            60,
            60,
            [0, 0, 255, 255],
            "no stale glass",
        );
        f.close(glass_id);
        uniform(
            &f.frame(true, "glass host closes"),
            [0, 0, 255, 255],
            "all overlays removed",
        );
        // Real hover target + real detached TooltipOverlay. The pre-hover
        // retained image is a justified removal reference: identical viewport,
        // popup and style state, with no tooltip and no hover-dependent chrome.
        f.app
            .install_detached(WindowId::MAIN, OverlayOrigin::Window, || {
                let mut tip = openapp_widgets::TooltipOverlay::new().bubble_style(
                    openapp_widget::InkSurfaceStyle::new()
                        .background(Paint::Solid(GREEN))
                        .padding(12.)
                        .corner_radius(0.)
                        .shadow(openapp_style::ShadowStyle::NONE),
                );
                tip.set_delay(Duration::ZERO);
                tip
            });
        let menu_id = f.popup(
            || {
                menu(vec![
                    openapp_platform_services::MenuItem::disabled(""),
                    openapp_platform_services::MenuItem::disabled(""),
                ])
                .background(Paint::Solid(RED))
                .corner_radius(0.)
                .shadow(openapp_style::ShadowStyle::NONE)
            },
            at(40., 40.),
        );
        let baseline = f.frame(true, "tooltip presenter and overlapping menu installed");
        f.tooltip.set("Retained tooltip".into());
        f.app.runtime_mut(WindowId::MAIN).unwrap().dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(20., 20.),
                modifiers: Default::default(),
            }
            .build(),
        );
        let shown = f.frame(true, "tooltip opens on hover");
        let tip_bounds = |f: &Fixture| {
            f.app
                .runtime(WindowId::MAIN)
                .unwrap()
                .ax_hits()
                .into_iter()
                .find(|h| h.node.name.as_deref() == Some("Retained tooltip"))
                .expect("real tooltip accessibility node")
                .bounds
                .expect("tooltip bounds")
        };
        let bounds = tip_bounds(&f);
        let old = (
            (bounds.origin.x + bounds.size.width / 2.) as usize,
            (bounds.origin.y + bounds.size.height - 4.) as usize,
        );
        sample(
            &shown,
            old.0,
            old.1,
            [0, 255, 0, 255],
            "tooltip stacks above menu",
        );
        sample(
            &f.animate(false, "animation behind tooltip"),
            old.0,
            old.1,
            [0, 255, 0, 255],
            "tooltip remains opaque",
        );
        f.tooltip_anchor
            .set(Some(openapp_geo::space::Rect::new(280., 160., 20., 10.)));
        let moved = f.frame(true, "tooltip anchor moves");
        let bounds = tip_bounds(&f);
        let new = (
            (bounds.origin.x + bounds.size.width / 2.) as usize,
            (bounds.origin.y + bounds.size.height - 4.) as usize,
        );
        assert!(
            new.0 > old.0 + 100,
            "tooltip did not follow its reactive anchor"
        );
        sample(&moved, new.0, new.1, [0, 255, 0, 255], "moved tooltip");
        sample(
            &moved,
            old.0,
            old.1,
            [255, 0, 0, 255],
            "old tooltip pixels removed",
        );
        f.tooltip.set(String::new());
        let hidden = f.frame(true, "tooltip closes");
        sample(
            &hidden,
            new.0,
            new.1,
            [255, 0, 0, 255],
            "closed tooltip pixels removed",
        );
        let restored = f.animate(true, "restore baseline viewport");
        assert_eq!(
            restored, baseline,
            "tooltip lifecycle must restore every pixel of the retained baseline"
        );
        f.close(menu_id);
        uniform(
            &f.frame(true, "tooltip menu closes"),
            [0, 0, 255, 255],
            "final stale-pixel sweep",
        );
        let before = f.compositor.scene_stats();
        f.frame(false, "idle retained expose");
        assert_eq!(
            f.compositor.scene_stats().composition_pixels,
            before.composition_pixels,
            "idle expose recomposed pixels"
        );
        println!(
            "PASS retained_overlays: menu/dialog lifecycle, movement, stacking, source-over opacity, animated backdrop damage, material/isolation/accessibility transitions; {:?}",
            f.compositor.scene_stats()
        );
    }
    #[derive(Default)]
    struct Driver {
        window: Option<Rc<Window>>,
    }
    impl ApplicationHandler for Driver {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.window = Some(Rc::new(
                event_loop
                    .create_window(
                        Window::default_attributes()
                            .with_title("OpenApp retained overlays test")
                            .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
                            .with_inner_size(winit::dpi::PhysicalSize::new(480, 320)),
                    )
                    .unwrap(),
            ));
        }
        fn window_event(
            &mut self,
            _: &ActiveEventLoop,
            _: winit::window::WindowId,
            _: WindowEvent,
        ) {
        }
    }
    pub fn main() {
        use winit::platform::pump_events::EventLoopExtPumpEvents;
        let mut events = EventLoop::new().unwrap();
        let mut driver = Driver::default();
        // AppKit must return from launch and map the view before acquiring a
        // drawable. Assertions run outside Objective-C callbacks so a failure
        // unwinds normally instead of aborting across an FFI boundary.
        for _ in 0..30 {
            events.pump_app_events(Some(Duration::from_millis(10)), &mut driver);
            std::thread::sleep(Duration::from_millis(10));
        }
        let window = driver
            .window
            .as_ref()
            .expect("native window created")
            .clone();
        let fixture = Fixture::new(
            window,
            Box::new(move || {
                events.pump_app_events(Some(Duration::ZERO), &mut driver);
            }),
        );
        run(fixture);
    }
}
pub fn main() {
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    native::main();
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    panic!("retained_overlays requires native macOS, Windows or Linux");
}
