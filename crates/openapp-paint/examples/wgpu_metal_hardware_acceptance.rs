//! Physical hardware acceptance. See scripts/hardware-acceptance/README.md.
#[cfg(all(target_os = "macos", feature = "__compositor-test-support"))]
mod native {
    use openapp_geo::space::Rect;
    use openapp_paint::{
        __private::{begin_composition, compositor::*},
        BackdropMaterial, Color, Paint, Painter,
    };
    use std::{
        collections::BTreeMap,
        fs,
        io::Write,
        path::PathBuf,
        rc::Rc,
        time::{Duration, Instant},
    };
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
        platform::macos::MonitorHandleExtMacOS,
        window::{Window, WindowId},
    };
    const WARMUP: usize = 10;
    const SAMPLES: usize = 20;
    const MODES: [&str; 6] = [
        "idle-expose",
        "viewport-only",
        "dirty-ui",
        "glass-viewport",
        "surface-recovery",
        "device-recovery",
    ];
    struct Producer;
    impl ViewportFactory for Producer {
        fn init(&self, _: &gpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>, String> {
            Ok(Box::new(Producer))
        }
    }
    impl ViewportRenderer for Producer {
        fn render(&mut self, frame: ViewportFrame<'_>) -> Result<(), String> {
            let attachments = [Some(gpu::RenderPassColorAttachment {
                view: frame.target,
                depth_slice: None,
                resolve_target: None,
                ops: gpu::Operations {
                    load: gpu::LoadOp::Clear(gpu::Color::RED),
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
    fn draw(p: &mut dyn Painter, viewport: &Viewport, mode: usize, tick: usize) {
        p.fill_rect(
            Rect::new(0., 0., 640., 420.),
            &Paint::Solid(Color::rgb(0, 0, 255)),
        );
        p.save();
        p.translate(20., 20.);
        p.clip_rrect(Rect::new(0., 0., 260., 220.), 16.);
        p.push_layer(0.5);
        draw_viewport(p, viewport, Rect::new(20., 20., 160., 120.));
        p.pop_layer();
        p.restore();
        if mode == 3 {
            begin_composition(
                p,
                Rect::new(120., 60., 200., 180.),
                16.,
                BackdropMaterial::new(
                    8.,
                    0.8,
                    Color::rgba(200, 220, 240, 30),
                    Color::rgb(40, 50, 60),
                ),
                None,
                false,
            );
        }
        let offset = if mode == 2 { (tick % 30) as f32 } else { 0. };
        p.fill_rect(
            Rect::new(340. + offset, 40., 60., 60.),
            &Paint::Solid(Color::rgb(0, 255, 0)),
        );
    }
    fn assert_pixels(bytes: &[u8], width: u32, scale: f64) {
        for (x, y, expected) in [
            (5., 5., [0, 0, 255, 255]),
            (60., 60., [188, 0, 188, 255]),
            (390., 60., [0, 255, 0, 255]),
        ] {
            let i = (((y * scale) as usize * width as usize) + (x * scale) as usize) * 4;
            assert!(
                bytes[i..i + 4]
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 2),
                "Retina pixel {x},{y}: {:?}",
                &bytes[i..i + 4]
            );
        }
    }

    #[cfg(all(test, feature = "__test-support"))]
    #[test]
    fn offscreen_scene_pixels_at_logical_scales_not_physical_moves() {
        let viewport = Viewport::new(Producer, Color::rgb(255, 0, 0));
        for scale in [1., 2.] {
            let extent = ((640. * scale) as u32, (420. * scale) as u32);
            for mode in 0..MODES.len() {
                let mut recorder = SceneRecorder::new(extent, scale).unwrap();
                draw(&mut recorder, &viewport, mode, 359);
                let pixels =
                    render_scene_for_test(&recorder.finish().unwrap(), Color::rgb(0, 0, 255))
                        .unwrap();
                assert_pixels(&pixels, extent.0, f64::from(scale));
            }
        }
    }

    fn quantile(values: &[f64], percentile: usize) -> f64 {
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        sorted[(sorted.len() * percentile).div_ceil(100).saturating_sub(1)]
    }
    struct Matrix {
        window: Option<Rc<Window>>,
        state: Option<MetalCompositor>,
        viewport: Viewport,
        out: PathBuf,
        mode: usize,
        frame: usize,
        deadline: Instant,
        started: Instant,
        deferred: u64,
        retry: Option<Instant>,
        cpu: Vec<f64>,
        sampled: BTreeMap<u64, usize>,
        gpu_samples: BTreeMap<usize, Vec<f64>>,
        warm: SceneStats,
        rows: Vec<String>,
        raw_cpu: Vec<String>,
        raw_gpu: Vec<String>,
        enable_timestamps: bool,
        timestamp_supported: bool,
        move_requested: bool,
        moved: bool,
        move_target: Option<winit::monitor::MonitorHandle>,
        initial_monitor: Option<winit::monitor::MonitorHandle>,
        recovery_generation: u64,
        recovery_recordings: u64,
        recovery_pixels: Option<(u32, u32, f64, Vec<u8>)>,
    }
    impl Matrix {
        fn diagnostic(&self, message: &str) {
            let mut log = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.out.join("events.txt"))
                .unwrap();
            writeln!(
                log,
                "elapsed={:.3}s mode={} frame={} deferred={} {message}",
                self.started.elapsed().as_secs_f64(),
                self.mode,
                self.frame,
                self.deferred
            )
            .unwrap();
        }
        fn save_raw_samples(&self) {
            fs::write(
                self.out.join("cpu-samples.csv"),
                format!(
                    "mode,frame,microseconds,acquisition_us,outside_acquisition_us\n{}\n",
                    self.raw_cpu.join("\n")
                ),
            )
            .unwrap();
            fs::write(
                self.out.join("gpu-samples.csv"),
                format!("mode,frame,microseconds\n{}\n", self.raw_gpu.join("\n")),
            )
            .unwrap();
        }
        fn drain(&mut self) {
            for timing in self.state.as_mut().unwrap().take_gpu_timings_for_test() {
                if let Some(mode) = self.sampled.remove(&timing.frame) {
                    self.raw_gpu.push(format!(
                        "{},{},{:.6}",
                        MODES[mode], timing.frame, timing.microseconds
                    ));
                    self.gpu_samples
                        .entry(mode)
                        .or_default()
                        .push(timing.microseconds);
                }
            }
        }
        fn checkpoint(&mut self) {
            self.save_raw_samples();
            self.diagnostic("checkpoint");
            let window = self.window.as_ref().unwrap();
            let size = window.inner_size();
            let scale = window.scale_factor();
            if self.mode > 0 {
                if let Some(target) = &self.move_target {
                    assert_eq!(
                        window.current_monitor().as_ref(),
                        Some(target),
                        "requested monitor move did not complete"
                    );
                    assert_eq!(
                        scale,
                        target.scale_factor(),
                        "OS scale transition incomplete"
                    );
                    if self.mode == 1 {
                        assert_ne!(
                            scale,
                            self.initial_monitor.as_ref().unwrap().scale_factor(),
                            "move did not change scale"
                        );
                    }
                    self.moved = true;
                }
            }
            let mut host = fs::OpenOptions::new()
                .append(true)
                .open(self.out.join("host.txt"))
                .unwrap();
            writeln!(
                host,
                "checkpoint={}, monitor={:?}, scale={scale}, extent={size:?}",
                MODES[self.mode],
                window.current_monitor().map(|m| (m.native_id(), m.name()))
            )
            .unwrap();
            if self.mode == 5 || (self.mode == 4 && self.move_target.is_none()) {
                assert_eq!(
                    self.state.as_ref().unwrap().scene_stats().recordings,
                    self.recovery_recordings,
                    "recovery rerecorded retained UI"
                );
            }
            if self.mode == 5 {
                assert!(
                    self.state.as_ref().unwrap().device_generation() > self.recovery_generation,
                    "device recovery did not advance epoch"
                );
            }
            let bytes = self
                .state
                .as_ref()
                .unwrap()
                .scene_pixels_for_test()
                .unwrap();
            assert_pixels(&bytes, size.width, scale);
            if self.mode >= 4 {
                if let Some((width, height, previous_scale, previous)) = &self.recovery_pixels {
                    if (*width, *height, *previous_scale) == (size.width, size.height, scale) {
                        assert_eq!(&bytes, previous, "recovery changed retained scene pixels");
                    }
                }
            }
            if self.mode >= 3 {
                self.recovery_pixels = Some((size.width, size.height, scale, bytes.clone()));
            }
            let file =
                fs::File::create(self.out.join(format!("{}.png", MODES[self.mode]))).unwrap();
            let mut png = png::Encoder::new(file, size.width, size.height);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()
                .unwrap()
                .write_image_data(&bytes)
                .unwrap();
            self.diagnostic(&format!(
                "checkpoint passed generation={} stats={:?}",
                self.state.as_ref().unwrap().device_generation(),
                self.state.as_ref().unwrap().scene_stats()
            ));
            self.drain();
        }
        fn finish(&mut self, el: &ActiveEventLoop) {
            self.drain();
            if self.enable_timestamps && self.timestamp_supported {
                assert_eq!(
                    self.state.as_ref().unwrap().dropped_gpu_timings_for_test(),
                    0,
                    "GPU timing samples were lost: {}",
                    self.state
                        .as_ref()
                        .unwrap()
                        .gpu_timing_diagnostics_for_test()
                );
                if self.gpu_samples.values().map(Vec::len).sum::<usize>() < SAMPLES * MODES.len() {
                    self.retry = Some(Instant::now() + Duration::from_millis(16));
                    return;
                }
            }
            self.save_raw_samples();
            let mut report = fs::File::create(self.out.join("timings.csv")).unwrap();
            writeln!(report, "mode,cpu_n,cpu_p50_us,cpu_p95_us,cpu_p99_us,recordings,rasters,ui_flushes,composition_submissions,presents,compositions,composition_pixels,managed_bytes,peak_bytes").unwrap();
            for row in &self.rows {
                writeln!(report, "{row}").unwrap();
            }
            let mut gpu = fs::File::create(self.out.join("gpu-timings.csv")).unwrap();
            writeln!(gpu, "mode,gpu_n,gpu_p50_us,gpu_p95_us,gpu_p99_us").unwrap();
            for (mode, values) in &self.gpu_samples {
                if !values.is_empty() {
                    writeln!(
                        gpu,
                        "{},{},{:.3},{:.3},{:.3}",
                        MODES[*mode],
                        values.len(),
                        quantile(values, 50),
                        quantile(values, 95),
                        quantile(values, 99)
                    )
                    .unwrap();
                }
            }
            let dropped = self.state.as_ref().unwrap().dropped_gpu_timings_for_test();
            let gpu_count: usize = self.gpu_samples.values().map(Vec::len).sum();
            if self.enable_timestamps && self.timestamp_supported {
                assert_eq!(dropped, 0, "GPU profiling lost samples");
                assert_eq!(
                    gpu_count,
                    SAMPLES * MODES.len(),
                    "GPU sample set incomplete"
                );
            }
            fs::write(self.out.join("status.txt"), format!("local_metal=PASS\ninjected_surface_and_device_recovery=PASS\nother_gpu_hardware=NOT_RUN (only adapter in host.txt covered)\ntimestamp_supported={}\ngpu_samples={gpu_count}\ndropped_timestamps={dropped}\ndisplay_move={}\n", self.timestamp_supported,
                if self.moved { "executed; see host.txt for target" } else { "BLOCKED (no attached different-scale monitor)" })).unwrap();
            fs::write(
                self.out.join("timing-diagnostics.txt"),
                self.state
                    .as_ref()
                    .unwrap()
                    .gpu_timing_diagnostics_for_test(),
            )
            .unwrap();
            println!(
                "Local Metal checkpoints passed: {} measured frames; see hardware coverage status in {}",
                SAMPLES * MODES.len(),
                self.out.display()
            );
            // Prove the compositor's retained native owner outlives the caller's Rc.
            self.window.take();
            self.state.take();
            el.exit();
        }
    }
    impl ApplicationHandler for Matrix {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            let window = Rc::new(
                el.create_window(
                    Window::default_attributes()
                        .with_title("OpenApp physical hardware acceptance")
                        .with_resizable(false)
                        .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
                        .with_inner_size(winit::dpi::LogicalSize::new(640., 420.)),
                )
                .unwrap(),
            );
            let size = window.inner_size();
            let mut state =
                MetalCompositor::new(window.clone(), (size.width, size.height)).unwrap();
            self.timestamp_supported = self.enable_timestamps && state.enable_gpu_timing_for_test();
            let mut host = state.capabilities_for_test();
            host += &format!(
                "profile={}\nmetal_api_validation={}\nmetal_shader_validation={}\n",
                if cfg!(debug_assertions) {
                    "dev"
                } else {
                    "release"
                },
                std::env::var("MTL_DEBUG_LAYER").unwrap_or_else(|_| "unset".into()),
                std::env::var("MTL_SHADER_VALIDATION").unwrap_or_else(|_| "unset".into())
            );
            host += &format!(
                "initial_scale={}\ninitial_extent={size:?}\ntiming_enabled={}\n",
                window.scale_factor(),
                self.enable_timestamps
            );
            let monitors: Vec<_> = window.available_monitors().collect();
            for monitor in &monitors {
                host += &format!(
                    "monitor={:?}, size={:?}, scale={}, position={:?}, refresh_millihertz={:?}\n",
                    (monitor.native_id(), monitor.name()),
                    monitor.size(),
                    monitor.scale_factor(),
                    monitor.position(),
                    monitor.refresh_rate_millihertz()
                );
            }
            self.initial_monitor = window.current_monitor();
            if self.move_requested {
                self.move_target = monitors.into_iter().find(|m| {
                    Some(m) != window.current_monitor().as_ref()
                        && m.scale_factor() != window.scale_factor()
                });
            }
            fs::write(self.out.join("host.txt"), host).unwrap();
            // Establish the native visibility precondition after GPU initialization.
            // A command-line probe may otherwise remain behind another app.
            window.focus_window();
            window.request_redraw();
            self.window = Some(window);
            self.state = Some(state);
        }
        fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            if matches!(
                &event,
                WindowEvent::Occluded(_)
                    | WindowEvent::Focused(_)
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
            ) {
                self.diagnostic(&format!("event={event:?}"));
            }
            match event {
                WindowEvent::CloseRequested => panic!("matrix closed before completion"),
                WindowEvent::Occluded(false)
                | WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. } => {
                    self.window.as_ref().unwrap().request_redraw();
                }
                WindowEvent::RedrawRequested => {
                    if self.mode == MODES.len() {
                        self.finish(el);
                        return;
                    }
                    let window = self.window.as_ref().unwrap().clone();
                    let size = window.inner_size();
                    let scale = window.scale_factor();
                    if self.mode > 0 {
                        if let Some(target) = &self.move_target {
                            let expected =
                                winit::dpi::LogicalSize::new(640., 420.).to_physical::<u32>(scale);
                            if window.current_monitor().as_ref() != Some(target)
                                || scale != target.scale_factor()
                                || size != expected
                            {
                                self.retry = Some(Instant::now() + Duration::from_millis(16));
                                return;
                            }
                        }
                    }
                    let state = self.state.as_mut().unwrap();
                    if self.mode == 1 || self.mode == 3 {
                        self.viewport.request_frame();
                    }
                    window.pre_present_notify();
                    let started = Instant::now();
                    let result = state
                        .frame_scene(
                            (size.width, size.height),
                            scale as f32,
                            Color::rgb(0, 0, 255),
                            (self.frame == 0 && (self.mode == 0 || self.mode == 3))
                                || self.mode == 2,
                            |p| draw(p, &self.viewport, self.mode, self.frame),
                        )
                        .unwrap();
                    let elapsed = started.elapsed().as_secs_f64() * 1e6;
                    if result != FrameOutcome::Presented {
                        self.deferred += 1;
                        self.diagnostic(&format!("outcome={result:?} extent={size:?}"));
                        if matches!(result, FrameOutcome::Retry | FrameOutcome::Suspended) {
                            self.retry = Some(Instant::now() + Duration::from_millis(16));
                        }
                        return;
                    }
                    if self.frame == WARMUP - 1 {
                        self.warm = state.scene_stats();
                    }
                    if self.frame >= WARMUP {
                        self.cpu.push(elapsed);
                        let acquisition = state.acquisition_microseconds_for_test();
                        self.raw_cpu.push(format!(
                            "{},{},{elapsed:.6},{acquisition:.6},{:.6}",
                            MODES[self.mode],
                            state.scene_stats().presents,
                            (elapsed - acquisition).max(0.)
                        ));
                        self.sampled.insert(state.scene_stats().presents, self.mode);
                    }
                    self.frame += 1;
                    self.drain();
                    if self.frame == WARMUP + SAMPLES {
                        let end = self.state.as_ref().unwrap().scene_stats();
                        let begin = self.warm;
                        assert_eq!(end.presents - begin.presents, SAMPLES as u64);
                        assert_eq!(
                            end.composition_submissions - begin.composition_submissions,
                            SAMPLES as u64
                        );
                        if self.mode != 2 {
                            assert_eq!(end.recordings, begin.recordings);
                            assert_eq!(end.rasters, begin.rasters);
                            assert_eq!(end.ui_flushes, begin.ui_flushes);
                        }
                        if self.mode == 0 {
                            assert_eq!(end.compositions, begin.compositions);
                            assert_eq!(end.viewport_frames, begin.viewport_frames);
                        }
                        if self.mode == 1 || self.mode == 3 {
                            assert_eq!(end.viewport_frames - begin.viewport_frames, SAMPLES as u64);
                        }
                        if self.mode == 2 {
                            assert_eq!(end.recordings - begin.recordings, SAMPLES as u64);
                        }
                        fs::write(
                            self.out.join(format!("{}-counters.txt", MODES[self.mode])),
                            format!("begin={begin:?}\nend={end:?}\n"),
                        )
                        .unwrap();
                        self.rows.push(format!(
                            "{},{},{:.3},{:.3},{:.3},{},{},{},{},{},{},{},{},{}",
                            MODES[self.mode],
                            self.cpu.len(),
                            quantile(&self.cpu, 50),
                            quantile(&self.cpu, 95),
                            quantile(&self.cpu, 99),
                            end.recordings - begin.recordings,
                            end.rasters - begin.rasters,
                            end.ui_flushes - begin.ui_flushes,
                            end.composition_submissions - begin.composition_submissions,
                            end.presents - begin.presents,
                            end.compositions - begin.compositions,
                            end.composition_pixels - begin.composition_pixels,
                            end.texture_bytes,
                            end.peak_texture_bytes
                        ));
                        self.checkpoint();
                        if self.mode == 0 {
                            if let Some(target) = &self.move_target {
                                let pos = target.position();
                                window.set_outer_position(winit::dpi::PhysicalPosition::new(
                                    pos.x + 40,
                                    pos.y + 40,
                                ));
                            }
                        }
                        if self.mode == 3 {
                            // Return to the original physical monitor before recovery checkpoints.
                            if self.move_target.is_some() {
                                self.move_target = self.initial_monitor.clone();
                                let pos = self.move_target.as_ref().unwrap().position();
                                window.set_outer_position(winit::dpi::PhysicalPosition::new(
                                    pos.x + 40,
                                    pos.y + 40,
                                ));
                            }
                            self.recovery_recordings =
                                self.state.as_ref().unwrap().scene_stats().recordings;
                            self.state.as_mut().unwrap().invalidate_surface_for_test();
                        }
                        if self.mode == 4 {
                            self.recovery_recordings =
                                self.state.as_ref().unwrap().scene_stats().recordings;
                            self.recovery_generation =
                                self.state.as_ref().unwrap().device_generation();
                            self.state.as_mut().unwrap().invalidate_device_for_test();
                        }
                        self.mode += 1;
                        self.frame = 0;
                        self.cpu.clear();
                        if self.mode == MODES.len() {
                            self.finish(el);
                            return;
                        }
                    }
                    window.request_redraw();
                }
                _ => {}
            }
        }
        fn about_to_wait(&mut self, el: &ActiveEventLoop) {
            if Instant::now() >= self.deadline {
                self.save_raw_samples();
                self.diagnostic("deadline reached");
                if self.mode == 0 && self.frame == 0 && self.deferred > 0 {
                    fs::write(self.out.join("status.txt"), "local_metal=BLOCKED (no drawable presented before deadline; inspect desktop visibility)\nretained_pixels=NOT_RUN\ninjected_surface_and_device_recovery=NOT_RUN\ndisplay_move=NOT_RUN\nother_gpu_hardware=NOT_RUN\n").unwrap();
                }
            }
            assert!(
                Instant::now() < self.deadline,
                "Hardware acceptance timed out; keep desktop unlocked and window visible"
            );
            if let Some(next) = self.retry {
                if next <= Instant::now() {
                    self.retry = None;
                    self.window.as_ref().unwrap().request_redraw();
                } else {
                    el.set_control_flow(ControlFlow::WaitUntil(next));
                    return;
                }
            }
            el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        }
    }
    pub fn run() {
        let mut args = std::env::args().skip(1);
        let out = PathBuf::from(
            args.next()
                .expect("usage: wgpu_metal_hardware_acceptance OUTPUT_DIR"),
        );
        assert!(args.next().is_none(), "unexpected argument");
        fs::create_dir(&out).expect("use a fresh output directory");
        assert!(
            !out.join("status.txt").exists(),
            "use a fresh output directory for each run"
        );
        fs::write(out.join("status.txt"), "local_metal=NOT_RUN (incomplete until successful exit)\nphysical_display_move=NOT_RUN\nother_gpu_hardware=NOT_RUN\n").unwrap();
        EventLoop::new()
            .unwrap()
            .run_app(&mut Matrix {
                window: None,
                state: None,
                viewport: Viewport::new(Producer, Color::rgb(255, 0, 0)),
                out,
                mode: 0,
                frame: 0,
                deadline: Instant::now() + Duration::from_secs(60),
                started: Instant::now(),
                deferred: 0,
                retry: None,
                cpu: Vec::new(),
                sampled: BTreeMap::new(),
                gpu_samples: BTreeMap::new(),
                warm: SceneStats::default(),
                rows: Vec::new(),
                raw_cpu: Vec::new(),
                raw_gpu: Vec::new(),
                enable_timestamps: false,
                timestamp_supported: false,
                move_requested: true,
                moved: false,
                move_target: None,
                initial_monitor: None,
                recovery_generation: 0,
                recovery_recordings: 0,
                recovery_pixels: None,
            })
            .unwrap();
    }
}
#[cfg(all(target_os = "macos", feature = "__compositor-test-support"))]
fn main() {
    native::run();
}
#[cfg(not(all(target_os = "macos", feature = "__compositor-test-support")))]
fn main() {
    panic!("native Metal matrix requires macOS");
}
