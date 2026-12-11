//! Native P3 composition and lifecycle witness, including final-composite pixels.
#[cfg(target_os = "macos")]
mod native {
    use openapp_paint::{__private::compositor::*, Color, Paint, Painter};
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::{Window, WindowId},
    };
    #[derive(Default)]
    struct Counts {
        init: Cell<u32>,
        resize: Cell<u32>,
        render: Cell<u32>,
        lost: Cell<u32>,
        drop: Cell<u32>,
        fail: Cell<bool>,
    }
    struct Factory(Rc<Counts>);
    struct Renderer(Rc<Counts>);
    impl ViewportFactory for Factory {
        fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
            self.0.init.set(self.0.init.get() + 1);
            Ok(Box::new(Renderer(self.0.clone())))
        }
    }
    impl ViewportRenderer for Renderer {
        fn resize(&mut self, _: &wgpu::Device, _: (u32, u32)) -> Result<(), String> {
            self.0.resize.set(self.0.resize.get() + 1);
            Ok(())
        }
        fn render(&mut self, frame: ViewportFrame<'_>) -> Result<(), String> {
            self.0.render.set(self.0.render.get() + 1);
            if self.0.fail.get() {
                return Err("injected producer failure".into());
            }
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: frame.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::RED),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let _pass = frame
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &attachments,
                    ..Default::default()
                });
            Ok(())
        }
        fn device_lost(&mut self) {
            self.0.lost.set(self.0.lost.get() + 1);
        }
    }
    impl Drop for Renderer {
        fn drop(&mut self) {
            self.0.drop.set(self.0.drop.get() + 1);
        }
    }
    fn draw(p: &mut dyn Painter, viewport: &Viewport, include: bool, enlarge: bool) {
        use openapp_geo::space::Rect;
        p.save();
        p.translate(8., 8.);
        p.clip_rrect(Rect::new(0., 0., 100., 100.), 12.);
        p.push_layer(0.5);
        p.fill_rect(
            Rect::new(0., 0., 100., 100.),
            &Paint::Solid(Color::rgb(255, 255, 255)),
        );
        if include {
            draw_viewport(
                p,
                viewport,
                Rect::new(10., 10., if enlarge { 80. } else { 60. }, 60.),
            );
        }
        p.fill_rect(
            Rect::new(40., 40., 20., 20.),
            &Paint::Solid(Color::rgb(0, 255, 0)),
        );
        p.pop_layer();
        p.restore();
        if include {
            p.save();
            p.translate(120., 20.);
            p.clip_rect(Rect::new(0., 0., 80., 80.));
            p.push_layer(0.5);
            p.push_layer(0.5);
            draw_viewport(p, viewport, Rect::new(0., 0., 60., 60.));
            p.pop_layer();
            p.pop_layer();
            p.restore();
        }
        // A detached popup is simply later paint in the same ordered recording.
        p.fill_rect(
            Rect::new(65., 65., 20., 20.),
            &Paint::Solid(Color::rgb(255, 255, 0)),
        );
    }
    struct Probe {
        window: Option<Rc<Window>>,
        state: Option<MetalCompositor>,
        viewport: Viewport,
        counts: Rc<Counts>,
        frame: u32,
        draws: u64,
        rasters: u64,
        deadline: Instant,
        restore_at: Option<Instant>,
        hidden_verified: bool,
    }
    impl ApplicationHandler for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let window = Rc::new(
                event_loop
                    .create_window(
                        Window::default_attributes()
                            .with_title("P3 ordered scene witness")
                            .with_inner_size(winit::dpi::PhysicalSize::new(240, 180)),
                    )
                    .unwrap(),
            );
            self.state = Some(MetalCompositor::new(window.clone(), (240, 180)).unwrap());
            window.request_redraw();
            self.window = Some(window);
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            if matches!(event, WindowEvent::Occluded(true)) && self.restore_at.is_some() {
                let state = self.state.as_mut().unwrap();
                let size = self.window.as_ref().unwrap().inner_size();
                let before = state.scene_stats();
                for _ in 0..200 {
                    assert_eq!(
                        state
                            .frame_scene(
                                (size.width, size.height),
                                1.,
                                Color::rgb(0, 0, 255),
                                true,
                                |_| panic!("hidden window ran UI paint"),
                            )
                            .unwrap(),
                        FrameOutcome::Suspended
                    );
                }
                assert_eq!(state.scene_stats().presents, before.presents);
                assert_eq!(state.scene_stats().rasters, before.rasters);
                self.hidden_verified = true;
                return;
            }
            if matches!(event, WindowEvent::Occluded(false)) {
                self.window.as_ref().unwrap().request_redraw();
            }
            if !matches!(event, WindowEvent::RedrawRequested) || self.restore_at.is_some() {
                return;
            }
            assert!(Instant::now() < self.deadline, "scene witness timed out");
            let window = self.window.as_ref().unwrap();
            let physical = window.inner_size();
            let extent = (physical.width, physical.height);
            let state = self.state.as_mut().unwrap();
            if self.frame == 60 {
                state.invalidate_device_for_test();
            }
            if self.frame == 70 {
                state.invalidate_surface_for_test();
            }
            if self.frame == 75 {
                let _ = window
                    .request_inner_size(winit::dpi::PhysicalSize::new(extent.0 + 16, extent.1));
            }
            if self.frame == 80 {
                self.counts.fail.set(true);
            }
            self.viewport.request_frame();
            let dirty = self.frame == 90;
            let result = state
                .frame_scene(extent, 1., Color::rgb(0, 0, 255), dirty, |p| {
                    self.draws += 1;
                    draw(p, &self.viewport, self.frame < 90, self.frame >= 75);
                })
                .unwrap();
            if result != FrameOutcome::Presented {
                if result == FrameOutcome::Retry {
                    window.request_redraw();
                }
                return;
            }
            if self.frame == 0 {
                self.rasters = state.scene_stats().rasters;
                assert_eq!(self.counts.init.get(), 1);
            }
            if (1..60).contains(&self.frame) {
                assert_eq!(self.draws, 1, "cached viewport reran UI callbacks");
                assert_eq!(
                    state.scene_stats().rasters,
                    self.rasters,
                    "cached viewport rerasterized UI"
                );
            }
            if self.frame == 61 {
                assert_eq!(self.counts.init.get(), 2);
                assert_eq!(self.counts.lost.get(), 1);
                assert_eq!(self.draws, 1, "loss should replay immutable UI");
            }
            if self.frame.is_multiple_of(10) && self.frame < 90 {
                let pixels = state.scene_pixels_for_test().unwrap();
                let check = |x: usize, y: usize, expected: [u8; 4]| {
                    let i = (y * extent.0 as usize + x) * 4;
                    let actual = &pixels[i..i + 4];
                    assert!(
                        actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2),
                        "pixel {x},{y}: {actual:?} expected {expected:?}"
                    );
                };
                check(
                    30,
                    30,
                    if self.frame < 80 {
                        [188, 0, 188, 255]
                    } else {
                        [188, 0, 255, 255]
                    },
                );
                check(
                    150,
                    40,
                    if self.frame < 80 {
                        [137, 0, 225, 255]
                    } else {
                        [137, 0, 255, 255]
                    },
                );
                check(52, 52, [0, 188, 188, 255]);
                check(70, 70, [255, 255, 0, 255]);
                check(8, 8, [0, 0, 255, 255]);
            }
            self.frame += 1;
            if self.frame == 20 {
                self.restore_at = Some(Instant::now() + Duration::from_millis(1000));
                window.set_minimized(true);
                return;
            }
            if self.frame == 110 {
                assert!(self.hidden_verified, "native occlusion was not exercised");
                assert_eq!(self.draws, 3);
                assert_eq!(state.scene_stats().recordings, 3);
                assert!(self.counts.resize.get() >= 3);
                self.state.take();
                self.window.take();
                assert_eq!(self.counts.drop.get(), 2);
                println!("PASS 110 ordered frames: final pixels, state cuts, one group opacity, cached callbacks/rasters, producer init/loss/drop/fallback, surface recreation/removal, 200 occluded acquisitions and minimize/restore");
                event_loop.exit();
            } else {
                window.request_redraw();
            }
        }
        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            assert!(Instant::now() < self.deadline, "scene witness timed out");
            if let Some(restore_at) = self.restore_at {
                if Instant::now() >= restore_at {
                    self.restore_at = None;
                    let window = self.window.as_ref().unwrap();
                    window.set_minimized(false);
                    window.request_redraw();
                } else {
                    event_loop
                        .set_control_flow(winit::event_loop::ControlFlow::WaitUntil(restore_at));
                    return;
                }
            }
            event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(self.deadline));
        }
    }
    pub fn run() {
        let counts = Rc::new(Counts::default());
        let viewport = Viewport::new(Factory(counts.clone()), Color::rgb(255, 0, 255));
        EventLoop::new()
            .unwrap()
            .run_app(&mut Probe {
                window: None,
                state: None,
                viewport,
                counts,
                frame: 0,
                draws: 0,
                rasters: 0,
                deadline: Instant::now() + Duration::from_secs(60),
                restore_at: None,
                hidden_verified: false,
            })
            .unwrap();
    }
}
#[cfg(target_os = "macos")]
fn main() {
    native::run();
}
#[cfg(not(target_os = "macos"))]
fn main() {
    panic!("Metal witness requires macOS");
}
