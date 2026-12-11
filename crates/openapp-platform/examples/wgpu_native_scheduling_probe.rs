//! Native scheduling and composed-pixel probe. Requires an unlocked desktop.
//! macOS: --features 'wgpu-compositor,__test-support,openapp-paint/__compositor-test-support'
//! with MTL_DEBUG_LAYER=1 MTL_SHADER_VALIDATION=1.
//! Windows: --features 'gpu-vulkan,__test-support' with
//! VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1.
//! Missing GPU composition is a failure; software fallback cannot pass.

#[cfg(not(all(
    feature = "__test-support",
    any(
        all(target_os = "macos", feature = "wgpu-compositor"),
        all(windows, feature = "gpu-vulkan")
    )
)))]
fn main() {
    panic!("requires a native compositor backend and __test-support");
}

#[cfg(all(
    feature = "__test-support",
    any(
        all(target_os = "macos", feature = "wgpu-compositor"),
        all(windows, feature = "gpu-vulkan")
    )
))]
mod native {
    use openapp_geo::{
        space::{Committed, Rect},
        Point, Size,
    };
    use openapp_paint::{__private::compositor::*, Color, Paint, Painter};
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::{Duration, Instant},
    };

    #[derive(Default)]
    struct Producer {
        viewport: RefCell<Option<Viewport>>,
        chain: Cell<u32>,
        renders: Cell<u64>,
        devices: RefCell<Vec<usize>>,
    }
    struct Factory(Rc<Producer>);
    impl ViewportFactory for Factory {
        fn init(&self, device: &gpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
            self.0
                .devices
                .borrow_mut()
                .push(device as *const _ as usize);
            Ok(Box::new(Factory(self.0.clone())))
        }
    }
    impl ViewportRenderer for Factory {
        fn render(&mut self, frame: ViewportFrame<'_>) -> Result<(), String> {
            self.0.renders.set(self.0.renders.get() + 1);
            let _pass = frame.encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("native scheduling witness"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: frame.target,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::GREEN),
                        store: gpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            if self.0.chain.get() > 0 {
                self.0.chain.set(self.0.chain.get() - 1);
                self.0.viewport.borrow().as_ref().unwrap().request_frame();
            }
            Ok(())
        }
    }
    struct Window {
        handle: WindowHandle,
        viewport: Viewport,
        producer: Rc<Producer>,
        dirty: bool,
        revision: u8,
        drawn: u8,
        stats: SceneStats,
    }
    struct Probe {
        windows: Vec<Window>,
        phase: usize,
        deadline: Instant,
        baseline: Vec<(u64, u64, u64)>,
        waits: u64,
        baseline_waits: u64,
        done: bool,
        recover: bool,
        suspend_expose: bool,
        injected_expose: bool,
    }
    // Only visibility/minimization use AppKit. The final fault case posts exposure
    // redraws without changing UI or producer state; recovery must schedule itself.
    #[cfg(target_os = "macos")]
    #[allow(unsafe_code)]
    fn visibility(handle: &WindowHandle, action: usize) {
        use objc2::{class, msg_send, runtime::AnyObject};
        // SAFETY: main-thread probe retains the live native window through handle.
        unsafe {
            let view = handle.ns_view_ptr().expect("live NSView") as *mut AnyObject;
            let window: *mut AnyObject = msg_send![view, window];
            let nil = std::ptr::null::<AnyObject>();
            match action {
                0 => {
                    let _: () = msg_send![window, orderOut: nil];
                }
                1 => {
                    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                    let _: () = msg_send![app, activateIgnoringOtherApps: true];
                    let _: () = msg_send![window, orderFrontRegardless];
                }
                2 => {
                    let _: () = msg_send![window, miniaturize: nil];
                }
                3 => {
                    let _: () = msg_send![window, deminiaturize: nil];
                    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                    let _: () = msg_send![app, activateIgnoringOtherApps: true];
                    let _: () = msg_send![window, orderFrontRegardless];
                }
                4 | 5 => {
                    let minimized: bool = msg_send![window, isMiniaturized];
                    assert_eq!(minimized, action == 4, "native minimize/restore transition");
                }
                _ => unreachable!(),
            }
        }
    }
    #[cfg(windows)]
    #[allow(unsafe_code)]
    fn visibility(handle: &WindowHandle, action: usize) {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn ShowWindow(hwnd: isize, command: i32) -> i32;
            fn IsIconic(hwnd: isize) -> i32;
        }
        let hwnd = handle.hwnd().expect("live HWND");
        // SAFETY: the production event loop retains this HWND on its owner thread.
        unsafe {
            match action {
                0 => {
                    ShowWindow(hwnd, 0);
                }
                1 => {
                    ShowWindow(hwnd, 5);
                }
                2 => {
                    ShowWindow(hwnd, 6);
                }
                3 => {
                    ShowWindow(hwnd, 9);
                }
                4 | 5 => assert_eq!(IsIconic(hwnd) != 0, action == 4),
                _ => unreachable!(),
            }
        }
    }
    impl Probe {
        fn snapshot(&mut self) {
            self.baseline = self
                .windows
                .iter()
                .map(|w| {
                    (
                        w.stats.presents,
                        w.stats.recordings,
                        w.producer.renders.get(),
                    )
                })
                .collect();
            self.baseline_waits = self.waits;
        }
        fn quiet(&self, index: usize) {
            let w = &self.windows[index];
            assert_eq!(
                (
                    w.stats.presents,
                    w.stats.recordings,
                    w.producer.renders.get()
                ),
                self.baseline[index],
                "phase {} window {index} must be idle",
                self.phase
            );
        }
        fn progress(&self, index: usize) {
            let w = &self.windows[index];
            assert!(
                w.stats.presents > self.baseline[index].0,
                "phase {} window {index}: missed present",
                self.phase
            );
            assert!(
                w.producer.renders.get() > self.baseline[index].2,
                "phase {} window {index}: missed viewport frame",
                self.phase
            );
        }
        fn mutate(&mut self, index: usize) {
            self.windows[index].revision += 1;
            self.windows[index].dirty = true;
        }
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            visibility(handle, 1);
            let producer = Rc::new(Producer::default());
            let viewport = Viewport::new(Factory(producer.clone()), Color::rgb(255, 0, 0));
            *producer.viewport.borrow_mut() = Some(viewport.clone());
            viewport.set_animated(true);
            self.windows.push(Window {
                handle: handle.clone(),
                viewport,
                producer,
                dirty: true,
                revision: 0,
                drawn: 0,
                stats: SceneStats::default(),
            });
            // Start the observation interval after native/GPU initialization.
            self.deadline = Instant::now() + Duration::from_secs(2);
            if self.windows.len() == 1 {
                WindowHandle::open(
                    WindowConfig::default()
                        .title("Scheduling B")
                        .size(Size {
                            width: 240.,
                            height: 180.,
                        })
                        .position(Point::new(550., 150.)),
                )
                .unwrap();
            }
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn window_needs_redraw(&self, id: WindowId) -> bool {
            self.windows.iter().any(|w| w.handle.id() == id && w.dirty)
        }
        fn draw(&mut self, id: WindowId, painter: &mut dyn Painter, _: Size) {
            let w = self
                .windows
                .iter_mut()
                .find(|w| w.handle.id() == id)
                .unwrap();
            painter.fill_rect(
                Rect::<Committed>::new(0., 0., 240., 180.),
                &Paint::Solid(Color::rgb(w.revision * 30, 30, 100)),
            );
            draw_viewport(
                painter,
                &w.viewport,
                Rect::<Committed>::new(20., 20., 120., 100.),
            );
            w.drawn = w.revision;
            w.dirty = false;
        }
        fn compositor_presented_for_test(&mut self, id: WindowId, compositor: &mut GpuCompositor) {
            let w = self
                .windows
                .iter_mut()
                .find(|w| w.handle.id() == id)
                .unwrap();
            let previous_recordings = w.stats.recordings;
            w.stats = compositor.scene_stats();
            if w.stats.recordings != previous_recordings {
                let scale = w.handle.scale_factor();
                let width = (w.handle.size().width * scale).round() as usize;
                let pixels = compositor
                    .scene_pixels_for_test()
                    .expect("native scene readback");
                let at = |x: f32, y: f32| {
                    let offset = ((y * scale) as usize * width + (x * scale) as usize) * 4;
                    &pixels[offset..offset + 4]
                };
                assert_eq!(at(30., 30.), &[0, 255, 0, 255], "viewport pixel");
                let expected = [w.revision * 30, 30, 100, 255];
                assert!(
                    at(5., 5.)
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.abs_diff(b) <= 1),
                    "UI pixel"
                );
            }
            if self.suspend_expose && id == self.windows[0].handle.id() {
                compositor.suspend_next_acquisition_for_test();
                self.suspend_expose = false;
                self.injected_expose = true;
                self.windows[0].handle.request_redraw();
            }
            if self.recover && id == self.windows[0].handle.id() {
                compositor.invalidate_surface_for_test();
                self.recover = false;
            }
        }
        fn about_to_wait(&mut self) -> NextWake {
            self.waits += 1;
            if Instant::now() < self.deadline {
                return if self.windows.iter().any(|w| w.dirty) {
                    NextWake::Soon
                } else {
                    NextWake::At(self.deadline)
                };
            }
            assert_eq!(self.windows.len(), 2, "two native windows must materialize");
            if self.phase > 0 {
                for (w, b) in self.windows.iter().zip(&self.baseline) {
                    assert!(w.stats.presents - b.0 < 50, "unbounded presents in 500ms");
                }
                assert!(
                    self.waits - self.baseline_waits < 1000,
                    "busy native scheduler"
                );
            }
            eprintln!(
                "phase={} waits={} frames={:?}",
                self.phase,
                self.waits - self.baseline_waits,
                self.windows
                    .iter()
                    .map(|w| (
                        w.stats.presents,
                        w.stats.recordings,
                        w.producer.renders.get()
                    ))
                    .collect::<Vec<_>>()
            );
            match self.phase {
                0 => {
                    for w in &self.windows {
                        assert!(
                            w.stats.presents >= 2,
                            "wgpu must present; software fallback is not acceptance"
                        );
                    }
                    assert_eq!(
                        self.windows[0].producer.devices.borrow()[0],
                        self.windows[1].producer.devices.borrow()[0],
                        "windows must share the GPU device/session"
                    );
                    self.mutate(0);
                    self.mutate(1);
                }
                1 => {
                    for i in 0..2 {
                        self.progress(i);
                        assert!(self.windows[i].stats.recordings > self.baseline[i].1);
                        assert_eq!(self.windows[i].drawn, 1);
                        self.windows[i].viewport.set_paused(true);
                    }
                    eprintln!("PASS UI mutations during animation; shared session; bounded frames");
                }
                2 => {} // drain pause transition before measuring idle
                3 => {
                    self.quiet(0);
                    self.quiet(1);
                    self.mutate(0);
                }
                4 => {
                    assert!(self.windows[0].stats.presents > self.baseline[0].0);
                    assert_eq!(self.windows[0].drawn, 2);
                    assert_eq!(
                        self.windows[0].producer.renders.get(),
                        self.baseline[0].2,
                        "ordinary UI must not render paused viewport"
                    );
                    self.quiet(1);
                    self.windows[0].viewport.request_frame();
                    eprintln!("PASS quiet pause; paused UI mutation; sibling isolation");
                }
                5 => {
                    self.progress(0);
                    self.quiet(1);
                    assert_eq!(
                        self.windows[0].producer.renders.get() - self.baseline[0].2,
                        1
                    );
                    assert_eq!(self.windows[0].stats.presents - self.baseline[0].0, 1);
                    self.windows[0].producer.chain.set(2);
                    self.windows[0].viewport.request_frame();
                }
                6 => {
                    self.progress(0);
                    self.quiet(1);
                    assert_eq!(
                        self.windows[0].producer.renders.get() - self.baseline[0].2,
                        3,
                        "render-time requests must survive commit"
                    );
                    assert_eq!(self.windows[0].stats.recordings, self.baseline[0].1);
                    eprintln!(
                        "PASS explicit and chained render-time requests without UI recording"
                    );
                }
                7 => {
                    self.quiet(0);
                    self.quiet(1);
                    visibility(&self.windows[0].handle, 0);
                    self.windows[0].viewport.set_paused(false);
                    self.windows[1].viewport.set_paused(false);
                }
                8 => {} // settle native occlusion
                9 => {
                    self.quiet(0);
                    self.progress(1);
                    visibility(&self.windows[0].handle, 1);
                }
                10 => {
                    self.progress(0);
                    self.progress(1);
                    visibility(&self.windows[0].handle, 2);
                    eprintln!("PASS hide/show resumes pending animation; sibling progresses");
                }
                11 => {} // settle minimize animation
                12 => {
                    visibility(&self.windows[0].handle, 4);
                    self.quiet(0);
                    self.progress(1);
                    visibility(&self.windows[0].handle, 3);
                }
                13 => {
                    visibility(&self.windows[0].handle, 5);
                    self.progress(0);
                    self.progress(1);
                    self.recover = true;
                    eprintln!("PASS minimize/restore resumes presents");
                }
                14 => {
                    self.progress(0);
                    self.progress(1);
                    assert!(!self.recover);
                    assert!(
                        self.windows[0].stats.presents - self.baseline[0].0 >= 2,
                        "must present after the injected surface recreation"
                    );
                    for w in &self.windows {
                        w.viewport.set_paused(true);
                    }
                }
                15 => {} // drain after real surface recreation
                16 => {
                    self.quiet(0);
                    self.quiet(1);
                    self.suspend_expose = true;
                    self.windows[0].handle.request_redraw();
                }
                17 => {
                    assert!(self.injected_expose && !self.suspend_expose);
                    self.quiet(1);
                    assert_eq!(self.windows[0].stats.presents - self.baseline[0].0, 2,
                        "transiently suspended clean exposure must retry without another native event");
                    assert_eq!(self.windows[0].stats.recordings, self.baseline[0].1);
                    assert_eq!(self.windows[0].producer.renders.get(), self.baseline[0].2);
                    eprintln!(
                        "PASS suspended clean exposure resumed without UI/viewport invalidation"
                    );
                }
                18 => {
                    self.quiet(0);
                    self.quiet(1);
                    eprintln!("PASS native surface recreation and final quiet idle");
                    self.done = true;
                    for w in &self.windows {
                        w.producer.viewport.borrow_mut().take();
                        w.handle.clone().close();
                    }
                    return NextWake::Idle;
                }
                _ => return NextWake::Idle,
            }
            self.snapshot();
            self.phase += 1;
            self.deadline = Instant::now() + Duration::from_millis(500);
            if self.windows.iter().any(|w| w.dirty) {
                NextWake::Soon
            } else {
                NextWake::At(self.deadline)
            }
        }
    }
    static ERRORS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    struct Logger;
    impl log::Log for Logger {
        fn enabled(&self, m: &log::Metadata<'_>) -> bool {
            m.level() <= log::Level::Info
        }
        fn log(&self, r: &log::Record<'_>) {
            if r.level() == log::Level::Error {
                ERRORS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            if self.enabled(r.metadata()) {
                eprintln!("{} {}", r.level(), r.args());
            }
        }
        fn flush(&self) {}
    }
    pub fn run() {
        #[cfg(windows)]
        {
            assert_eq!(
                std::env::var("VK_INSTANCE_LAYERS").as_deref(),
                Ok("VK_LAYER_KHRONOS_validation")
            );
            assert_eq!(std::env::var("VK_LAYER_VALIDATE_SYNC").as_deref(), Ok("1"));
        }
        static LOGGER: Logger = Logger;
        log::set_logger(&LOGGER).unwrap();
        log::set_max_level(log::LevelFilter::Info);
        let app = openapp_platform::run_app_pumped(
            WindowConfig::default()
                .title("Scheduling A")
                .size(Size {
                    width: 240.,
                    height: 180.,
                })
                .position(Point::new(150., 150.)),
            Probe {
                windows: vec![],
                phase: 0,
                deadline: Instant::now() + Duration::from_secs(2),
                baseline: vec![],
                waits: 0,
                baseline_waits: 0,
                done: false,
                recover: false,
                suspend_expose: false,
                injected_expose: false,
            },
            20_000,
            Duration::from_millis(20),
        )
        .expect("native event loop");
        assert!(
            app.done,
            "probe exhausted pump budget before all assertions"
        );
        assert_eq!(
            ERRORS.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "GPU validation errors"
        );
    }
}
#[cfg(all(
    feature = "__test-support",
    any(
        all(target_os = "macos", feature = "wgpu-compositor"),
        all(windows, feature = "gpu-vulkan")
    )
))]
fn main() {
    native::run();
}
