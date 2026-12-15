//! Real WidgetApp consumer of the workspace-private viewport prototype.
#[cfg(target_os = "macos")]
mod native {
    use openapp_paint::__private::compositor::{
        gpu as wgpu, Viewport, ViewportFactory, ViewportFrame, ViewportRenderer,
    };
    use openapp_paint::Color;
    use openapp_widget::{Accessible, Sizable, WidgetApp};
    use openapp_widgets::{__private::GpuViewport, column, text, text_field_bound};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    struct TriangleFactory(Rc<Cell<u64>>, Rc<RefCell<Option<Viewport>>>);
    struct Triangle(
        wgpu::RenderPipeline,
        Rc<Cell<u64>>,
        Rc<RefCell<Option<Viewport>>>,
    );
    struct CountedViewport {
        inner: GpuViewport,
        paints: Rc<Cell<u64>>,
        repaint: openapp_signals::Signal<u64>,
    }
    impl openapp_widget::Renderable for CountedViewport {
        fn paint(
            &self,
            ctx: &mut openapp_widget::PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            let _ = self.repaint.get();
            self.paints.set(self.paints.get() + 1);
            self.inner.paint(ctx, bounds);
        }
    }
    impl openapp_widget::Widget for CountedViewport {
        fn handle(
            &self,
            ctx: &mut openapp_widget::EventCtx<'_>,
            event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        ) -> openapp_widget::EventResult {
            openapp_widget::Widget::handle(&self.inner, ctx, event)
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn layout_style(&self) -> openapp_widget::LayoutStyle {
            openapp_widget::Widget::layout_style(&self.inner)
        }
        fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
            openapp_widget::Widget::accessibility(&self.inner)
        }
        fn ax_decl(&self) -> openapp_widget::AxDecl {
            openapp_widget::Widget::ax_decl(&self.inner)
        }
        fn intrinsic_size(
            &self,
            ctx: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            openapp_widget::Widget::intrinsic_size(&self.inner, ctx)
        }
    }
    impl ViewportFactory for TriangleFactory {
        fn init(&self, device: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
            let shader=device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("private animated triangle"),source:wgpu::ShaderSource::Wgsl(r#"
                @vertex fn vertex(@builtin(vertex_index) i:u32,@builtin(instance_index) tick:u32)->@builtin(position) vec4f {
                    let points=array(vec2f(-0.6,-0.5),vec2f(0.6,-0.5),vec2f(0,0.6));let p=points[i];let a=f32(tick)*0.015;
                    return vec4f(cos(a)*p.x-sin(a)*p.y,sin(a)*p.x+cos(a)*p.y,0,1);
                }
                @fragment fn fragment()->@location(0) vec4f{return vec4f(0.02,0.6,0.85,1);}
            "#.into())});
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("private viewport triangle"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });
            Ok(Box::new(Triangle(pipeline, self.0.clone(), self.1.clone())))
        }
    }
    impl ViewportRenderer for Triangle {
        fn render(&mut self, frame: ViewportFrame<'_>) -> Result<(), String> {
            self.1.set(self.1.get() + 1);
            if let Some(viewport) = self.2.borrow_mut().take() {
                viewport.request_frame();
            }
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: frame.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.012,
                        g: 0.02,
                        b: 0.04,
                        a: 1.,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = frame
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &attachments,
                    ..Default::default()
                });
            pass.set_pipeline(&self.0);
            let tick = (frame.elapsed.as_millis() / 16) as u32;
            pass.draw(0..3, tick..tick + 1);
            Ok(())
        }
    }
    pub fn run() -> Result<(), openapp_platform::PlatformError> {
        // Direct lower-level WidgetApp consumers must install the async runtime
        // before interactive widgets can post work (the umbrella does this for apps).
        openapp_widget::install_async_spawner(openapp_async::tokio_spawner());
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_widgets::install_menu_word_source();
        let paints = Rc::new(Cell::new(0));
        let renders = Rc::new(Cell::new(0));
        let (paint_counter, render_counter) = (paints.clone(), renders.clone());
        let value = openapp_signals::Signal::new(String::from(
            "Edit here: caret, selection, and IME use the normal runtime",
        ));
        let editor_value = value.clone();
        let repaint = openapp_signals::Signal::new(0u64);
        let widget_repaint = repaint.clone();
        let request_next = Rc::new(RefCell::new(None));
        let viewport = Viewport::new(
            TriangleFactory(render_counter, request_next.clone()),
            Color::rgb(40, 50, 65),
        );
        let control = viewport.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .gap(12.)
                    .child(text("P3: Skia text + animated wgpu viewport"))
                    .child(CountedViewport {
                        inner: GpuViewport::new(viewport)
                            .animated(true)
                            .height(240.)
                            .accessibility_label("Animated triangle viewport"),
                        paints: paint_counter,
                        repaint: widget_repaint,
                    })
                    .child(text(
                        "This text remains a cached foreground span while the triangle animates.",
                    ))
                    .child(text_field_bound(editor_value).build()),
            )
        });
        let config = openapp_platform::WindowConfig::default()
            .title("P3 — private compositor viewport")
            .size(openapp_geo::Size {
                width: 720.,
                height: 420.,
            });
        #[cfg(feature = "__test-support")]
        if std::env::args().any(|a| a == "--smoke") {
            // Pump timeout is a maximum wait, not a tick duration: startup
            // events can consume many iterations before AppKit shows a window.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            let mut stage = 0;
            let mut baseline = 0;
            let mut baseline_frames = 0;
            let mut paused_frames = 0;
            let mut stable_since = std::time::Instant::now();
            let app = openapp_platform::app::run_app_pumped_with_hook(
                config,
                app,
                4000,
                std::time::Duration::from_millis(10),
                || {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    let now = std::time::Instant::now();
                    assert!(now < deadline, "native smoke timed out at stage {stage}; keep the window visible and input idle");
                    match stage {
                        0 => {
                            if paints.get() == 0 {
                                return;
                            }
                            baseline = paints.get();
                            baseline_frames = renders.get();
                            stable_since = now;
                            stage = 1;
                        }
                        1 => {
                            // Focus/hover/startup are legitimate UI invalidations.
                            // Require a genuinely quiet interval rather than assuming
                            // an arbitrary pump iteration is already settled. A bug
                            // repainting on every viewport frame can never pass this.
                            if paints.get() != baseline {
                                baseline = paints.get();
                                baseline_frames = renders.get();
                                stable_since = now;
                            }
                            if now.duration_since(stable_since)
                                >= std::time::Duration::from_millis(750)
                                && renders.get() >= baseline_frames + 10
                            {
                                control.set_paused(true);
                                repaint.set(1);
                                stage = 2;
                            }
                        }
                        2 => {
                            if paints.get() > baseline {
                                baseline = paints.get();
                                paused_frames = renders.get();
                                stable_since = now;
                                stage = 3;
                            }
                        }
                        3 => {
                            // Allow the single pause-transition frame to finish;
                            // automatic frames must then stop despite the repaint.
                            if renders.get() != paused_frames {
                                paused_frames = renders.get();
                                stable_since = now;
                            }
                            if now.duration_since(stable_since)
                                >= std::time::Duration::from_millis(250)
                            {
                                baseline = paints.get();
                                *request_next.borrow_mut() = Some(control.clone());
                                control.request_frame();
                                stage = 4;
                            }
                        }
                        4 => {
                            assert!(
                                renders.get() <= paused_frames + 2,
                                "paused producer rendered extra frames"
                            );
                            if renders.get() == paused_frames + 2 {
                                assert_eq!(
                                    paints.get(),
                                    baseline,
                                    "explicit viewport request repainted UI"
                                );
                                stable_since = now;
                                stage = 5;
                            }
                        }
                        5 => {
                            assert_eq!(
                                renders.get(),
                                paused_frames + 2,
                                "pause did not survive UI repaint"
                            );
                            if now.duration_since(stable_since)
                                >= std::time::Duration::from_millis(250)
                            {
                                value.set(String::from(
                                    "Reactive editor update while viewport is paused",
                                ));
                                repaint.set(2);
                                baseline = paints.get();
                                stage = 6;
                            }
                        }
                        6 if paints.get() > baseline => {
                            stage = 7;
                            openapp_platform::app::request_quit();
                        }
                        _ => {}
                    }
                },
            )?;
            assert_eq!(stage, 7, "smoke ended before all checkpoints ran");
            assert_eq!(app.runtime_count(), 0);
            println!("PASS real WidgetApp: paints={}, viewport_frames={}, cached interval stable, pause survives UI repaint, paused and render-time requests, reactive editor update, clean quit",paints.get(),renders.get());
            return Ok(());
        }
        openapp_platform::run_app(config, app)
    }
}
#[cfg(target_os = "macos")]
fn main() -> Result<(), openapp_platform::PlatformError> {
    native::run()
}
#[cfg(not(target_os = "macos"))]
fn main() {
    panic!("Metal viewport example requires macOS");
}
