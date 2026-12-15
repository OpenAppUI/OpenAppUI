//! Native P2 lifecycle witness. Must run on the process main thread.
#[cfg(any(target_os = "macos", windows))]
pub fn main() {
    use openapp_paint::{
        __private::compositor::{FrameOutcome, GpuCompositor},
        Color, Paint,
    };
    use std::{
        rc::Rc,
        time::{Duration, Instant},
    };
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::{Window, WindowId},
    };
    struct Probe {
        windows: Vec<(Rc<Window>, GpuCompositor)>,
        frames: usize,
        deadline: Instant,
        generation: u64,
    }
    impl Probe {
        fn add(&mut self, event_loop: &ActiveEventLoop) {
            let window = Rc::new(
                event_loop
                    .create_window(
                        Window::default_attributes()
                            .with_title("P2 GPU session witness")
                            .with_inner_size(winit::dpi::PhysicalSize::new(320, 240)),
                    )
                    .unwrap(),
            );
            let size = window.inner_size();
            let state = GpuCompositor::new(window.clone(), (size.width, size.height)).unwrap();
            if let Some((_, other)) = self.windows.first() {
                assert_eq!(other.device_generation(), state.device_generation());
            }
            window.request_redraw();
            self.windows.push((window, state));
        }
    }
    impl ApplicationHandler for Probe {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.add(event_loop);
            self.add(event_loop);
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            assert!(Instant::now() < self.deadline, "native witness timeout");
            if matches!(event, WindowEvent::Occluded(false)) {
                if let Some((window, _)) = self.windows.iter().find(|(w, _)| w.id() == id) {
                    window.request_redraw();
                }
            }
            if !matches!(event, WindowEvent::RedrawRequested) {
                return;
            }
            let Some(index) = self.windows.iter().position(|(w, _)| w.id() == id) else {
                return;
            };
            let (window, state) = &mut self.windows[index];
            let size = window.inner_size();
            let extent = (size.width, size.height);
            if self.frames == 25 {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _ = state.frame(extent, 1., Color::rgb(0, 0, 0), |p| {
                        p.fill_rect(
                            openapp_geo::space::Rect::new(0., 0., 100., 100.),
                            &Paint::Solid(Color::rgb(255, 0, 0)),
                        );
                        panic!("intentional abandoned frame");
                    });
                }));
                assert!(result.is_err());
            }
            if self.frames == 40 {
                assert_eq!(
                    state
                        .frame((0, 0), 1., Color::rgb(0, 0, 0), |_| panic!(
                            "zero-size drew"
                        ))
                        .unwrap(),
                    FrameOutcome::Suspended
                );
            }
            if self.frames == 45 {
                state.invalidate_surface_for_test();
            }
            if self.frames == 60 {
                self.generation = state.device_generation();
                state.invalidate_device_for_test();
            }
            #[cfg(windows)]
            if self.frames == 60 {
                assert!(state
                    .frame(extent, 1., Color::rgb(0, 0, 0), |_| {})
                    .unwrap_err()
                    .contains("software fallback"));
                self.windows.clear();
                self.add(event_loop);
                self.add(event_loop);
                assert!(self.windows[0].1.device_generation() > self.generation);
                self.frames += 1;
                println!("PASS lost Windows device rejected for existing HWNDs; new windows recover GPU session");
                return;
            }

            let red = self.frames.is_multiple_of(2);
            let result = state
                .frame(extent, 1., Color::rgb(0, 0, 255), |p| {
                    assert!(!p.target_retains_content());
                    p.fill_rect(
                        openapp_geo::space::Rect::new(0., 0., 100., 100.),
                        &Paint::Solid(if red {
                            Color::rgb(255, 0, 0)
                        } else {
                            Color::rgb(0, 255, 0)
                        }),
                    );
                    p.push_layer(0.5);
                    p.fill_rrect(
                        openapp_geo::space::Rect::new(120., 20., 60., 60.),
                        8.,
                        &Paint::Solid(Color::rgb(255, 255, 255)),
                    );
                    p.pop_layer();
                })
                .unwrap();
            if result != FrameOutcome::Presented {
                if result == FrameOutcome::Retry {
                    window.request_redraw();
                }
                return;
            }
            if self.frames == 60 {
                assert!(state.device_generation() > self.generation);
            }
            if self.frames.is_multiple_of(17) {
                let pixels = state.pixels_for_test().unwrap();
                let at = |x: usize, y: usize| {
                    &pixels[(y * extent.0 as usize + x) * 4..(y * extent.0 as usize + x) * 4 + 4]
                };
                assert_eq!(
                    at(8, 8),
                    if red {
                        &[255, 0, 0, 255]
                    } else {
                        &[0, 255, 0, 255]
                    }
                );
                assert_eq!(at(110, 8), &[0, 0, 255, 255]);
                let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(
                    if extent.0 == 320 { 352 } else { 320 },
                    240,
                ));
            }
            self.frames += 1;
            if self.frames == 100 {
                self.windows.remove(1);
            }
            if self.frames == 140 {
                self.add(event_loop);
            }
            if self.frames == 240 {
                self.windows.clear();
                event_loop.exit();
                println!("PASS 240 frames, shared session, resize, zero-size, panic handoff, surface recreation, device epoch replacement, close/reopen, GPU pixel checkpoints");
            } else {
                for (w, _) in &self.windows {
                    w.request_redraw();
                }
            }
        }
    }
    EventLoop::new()
        .unwrap()
        .run_app(&mut Probe {
            windows: Vec::new(),
            frames: 0,
            deadline: Instant::now() + Duration::from_secs(90),
            generation: 0,
        })
        .unwrap();
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn main() {
    panic!("GPU witness requires macOS or Windows");
}
