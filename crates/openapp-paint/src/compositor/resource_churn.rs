//! Native lifecycle witness. Waits/readbacks and delayed completion observation
//! live here only; normal production frame paths remain asynchronous.
#![cfg(feature = "__test-support")]

use super::*;
use crate::__private::compositor::{
    draw_viewport, SceneRecorder, Viewport, ViewportFactory, ViewportFrame, ViewportRenderer,
};
use crate::Paint;
use openapp_geo::space::Rect;
use std::{cell::Cell, time::Instant};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};
const LIMIT: u64 = 8 * 1024 * 1024;
const ROUNDS: usize = 24;
// PALETTE-EXEMPT: diagnostic readback sentinels, equal in linear and sRGB;
// these are pixel-oracle inputs, independent of application theme colors.
const PRIMARY: [Color; 3] = [
    Color::rgb(255, 0, 0),
    Color::rgb(0, 255, 0),
    Color::rgb(0, 0, 255),
];
// PALETTE-EXEMPT: diagnostic clear and missing-viewport readback sentinels.
const CLEAR: Color = Color::rgb(0, 0, 0);
const FALLBACK: Color = Color::rgb(255, 0, 255);
struct Producer(Rc<Cell<Color>>);
impl ViewportFactory for Producer {
    fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>> {
        Ok(Box::new(Self(self.0.clone())))
    }
}
impl ViewportRenderer for Producer {
    fn render(&mut self, frame: ViewportFrame<'_>) -> Result<()> {
        // Primary colors are identical in linear and sRGB encodings.
        let c = self.0.get();
        clear(
            frame.encoder,
            frame.target,
            wgpu::Color {
                r: f64::from(c.r()) / 255.,
                g: f64::from(c.g()) / 255.,
                b: f64::from(c.b()) / 255.,
                a: 1.,
            },
        );
        Ok(())
    }
}
fn color(i: usize) -> Color {
    PRIMARY[i % PRIMARY.len()]
}
fn draw(p: &mut dyn Painter, extent: (u32, u32), viewport: Option<&Viewport>, i: usize) {
    p.fill_rect(
        Rect::new(0., 0., extent.0 as f32, extent.1 as f32),
        &Paint::Solid(color(i)),
    );
    if let Some(viewport) = viewport {
        draw_viewport(
            p,
            viewport,
            Rect::new(8., 8., (extent.0 / 2) as f32, (extent.1 / 2) as f32),
        );
    }
}
fn pixels(bytes: &[u8], extent: (u32, u32), viewport: bool, i: usize) {
    assert_eq!(bytes.len(), extent.0 as usize * extent.1 as usize * 4);
    for y in 0..extent.1 {
        for x in 0..extent.0 {
            if x == 8 || y == 8 || x == 8 + extent.0 / 2 || y == 8 + extent.1 / 2 {
                continue;
            }
            let inside = viewport && x > 8 && y > 8 && x < 8 + extent.0 / 2 && y < 8 + extent.1 / 2;
            let c = color(i + usize::from(inside));
            let offset = ((y * extent.0 + x) * 4) as usize;
            assert_eq!(
                &bytes[offset..offset + 4],
                &[c.r(), c.g(), c.b(), 255],
                "frame {i}, ({x},{y})"
            );
        }
    }
}
fn drain(s: &mut Session) {
    s.device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(10)),
        })
        .expect("bounded GPU completion");
    s.collect();
}
fn purge(s: &mut Session) {
    drain(s);
    assert!(s.retired.is_empty());
    assert!(s.retired_scenes.is_empty());
    s.ui_cache.clear();
    s.scratch.clear();
    // Cache eviction can enqueue Vulkan's final shared-image retirement.
    // Observe that real completion before asserting the exact baseline.
    s.collect();
    drain(s);
    assert!(!s.skia.pending());
}
fn bounds(s: &Session) {
    assert!(s.budget.used() <= LIMIT);
    assert!(s.budget.peak() <= LIMIT);
    assert!(s.scratch.len() <= 8);
    assert!(s.scratch.iter().map(|v| v.bytes()).sum::<u64>() <= s.scratch_limit);
    assert!(
        s.ui_cache
            .iter()
            .map(|v| v.target.allocation.bytes)
            .sum::<u64>()
            <= s.ui_limit
    );
    assert!(!s.lost.load(Ordering::Acquire));
}
// Withhold observation of completion deterministically. A real callback is
// registered on the production queue; gates are released only AFTER a bounded
// wait verifies every callback. No fabricated successful fence.
fn delayed_retirement(session: &Rc<RefCell<Session>>, healthy: &mut NativeWindow) {
    let present = healthy.compositor.present.clone();
    let mut s = session.borrow_mut();
    purge(&mut s);
    let baseline = s.budget.used();
    assert!(baseline > 0, "healthy window stays live during pressure");
    let mut completions = Vec::new();
    let mut descriptions = Vec::new();
    let mut rejected = false;
    let hits = s.scratch_hits;
    // A scene charges ~130-190 KB, so 8 MiB of pending scenes takes ~55 rounds.
    for i in 0..128 {
        let extent = [(128, 96), (160, 120), (96, 128)][i % 3];
        // Repeated extents must carry different pixels on successive rounds.
        let image = i + i / 3;
        let mut recorder = SceneRecorder::new(extent, 1.).unwrap();
        draw(&mut recorder, extent, None, image);
        let scene = recorder.finish().unwrap();
        let mut store = ViewportStore::default();
        let gpu = match SceneGpu::new(&mut s, &scene, &mut store, &present) {
            Ok(gpu) => gpu,
            Err(error) => {
                assert_eq!(error, "compositor memory pressure; retry");
                rejected = true;
                break;
            }
        };
        s.flush_skia();
        let mut encoder = s.device.create_command_encoder(&Default::default());
        gpu.encode(&s, &mut store, &mut encoder, CLEAR, &mut None)
            .unwrap();
        s.submit(encoder);
        let actual = Arc::new(AtomicBool::new(false));
        let callback = actual.clone();
        s.queue
            .on_submitted_work_done(move || callback.store(true, Ordering::Release));
        let gate = Arc::new(AtomicBool::new(false));
        s.retired_scenes.push((gate.clone(), gpu));
        completions.push((actual, gate));
        descriptions.push((extent, image));
        bounds(&s);
        assert_eq!(
            s.scratch_hits, hits,
            "pending textures cannot enter the scratch pool"
        );
    }
    assert!(
        rejected,
        "8 MiB must exert backpressure within 128 submissions"
    );
    assert!(
        descriptions.len() >= 3,
        "queue several distinct images before checking pixels"
    );
    let charged = s.budget.used();
    s.collect();
    assert_eq!(s.budget.used(), charged, "delayed resources remain charged");
    assert!(s.scratch.is_empty());
    assert!(
        s.ui_cache.is_empty(),
        "failed admission must evict cached UI"
    );
    drop(s);
    let before = healthy.compositor.scene_stats();
    assert!(healthy.frame(0, true, false));
    let after = healthy.compositor.scene_stats();
    assert_eq!(after.recordings, before.recordings);
    assert_eq!(after.viewport_frames, before.viewport_frames + 1);
    healthy.checkpoint(0, true);
    let mut s = session.borrow_mut();
    assert_eq!(s.budget.used(), charged);
    for ((_, gpu), (extent, i)) in s.retired_scenes.iter().zip(&descriptions) {
        pixels(&gpu.pixels(&s).unwrap(), *extent, false, *i);
    }
    drain(&mut s);
    for (actual, gate) in completions {
        assert!(
            actual.load(Ordering::Acquire),
            "real completion callback required"
        );
        gate.store(true, Ordering::Release);
    }
    s.collect();
    assert!(s.retired_scenes.is_empty());
    bounds(&s);
    let (extent, i) = descriptions[1];
    let mut recorder = SceneRecorder::new(extent, 1.).unwrap();
    draw(&mut recorder, extent, None, i);
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, &recorder.finish().unwrap(), &mut store, &present).unwrap();
    assert!(gpu.rasterized > 0, "evicted UI must be reconstructed");
    assert!(s.scratch_hits > hits, "completed scratch must be reusable");
    s.flush_skia();
    let mut encoder = s.device.create_command_encoder(&Default::default());
    gpu.encode(&s, &mut store, &mut encoder, CLEAR, &mut None)
        .unwrap();
    s.submit(encoder);
    pixels(&gpu.pixels(&s).unwrap(), extent, false, i);
    s.retire_scene(gpu);
    drop(store);
    purge(&mut s);
    assert_eq!(s.budget.used(), baseline);
    println!("resource_churn delayed: {} queued images, pressure/reconstruction/reuse, baseline={baseline}", descriptions.len());
}
struct NativeWindow {
    compositor: GpuCompositor,
    window: Rc<Window>,
    viewport: Viewport,
    color: Rc<Cell<Color>>,
}
impl NativeWindow {
    fn new(events: &ActiveEventLoop, title: &str) -> Self {
        let window = Rc::new(
            events
                .create_window(
                    Window::default_attributes()
                        .with_title(title)
                        .with_position(winit::dpi::LogicalPosition::new(
                            if title.ends_with("healthy") {
                                80.
                            } else {
                                320.
                            },
                            80.,
                        ))
                        .with_inner_size(winit::dpi::PhysicalSize::new(128, 96)),
                )
                .unwrap(),
        );
        let size = window.inner_size();
        let compositor = GpuCompositor::new(window.clone(), (size.width, size.height)).unwrap();
        let color = Rc::new(Cell::new(PRIMARY[0]));
        let viewport = Viewport::new(Producer(color.clone()), FALLBACK);
        Self {
            compositor,
            window,
            viewport,
            color,
        }
    }
    fn frame(&mut self, i: usize, shown: bool, dirty: bool) -> bool {
        let size = self.window.inner_size();
        let extent = (size.width, size.height);
        self.color.set(color(i + 1));
        self.viewport.request_frame();
        let before = self.compositor.scene_stats().presents;
        let outcome = self
            .compositor
            .frame_scene(extent, 1., color(i), dirty, |p| {
                draw(p, extent, shown.then_some(&self.viewport), i)
            })
            .unwrap();
        if outcome != FrameOutcome::Presented {
            return false;
        }
        assert_eq!(self.compositor.scene_stats().presents, before + 1);
        true
    }
    fn checkpoint(&self, i: usize, shown: bool) {
        let size = self.window.inner_size();
        pixels(
            &self.compositor.scene_pixels_for_test().unwrap(),
            (size.width, size.height),
            shown,
            i,
        );
    }
}
struct Probe {
    healthy: Option<NativeWindow>,
    session: Option<Rc<RefCell<Session>>>,
    round: usize,
    phase: usize,
    transient: Option<NativeWindow>,
    started: bool,
    baseline: u64,
    deadline: Instant,
}
impl ApplicationHandler for Probe {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        assert!(self.healthy.is_none());
        let healthy = NativeWindow::new(events, "OpenApp resource churn: healthy");
        let session = healthy.compositor.session.clone();
        {
            let mut s = session.borrow_mut();
            assert_eq!(s.budget.used(), 0);
            s.budget = Budget::new(LIMIT);
            s.ui_limit = 128 * 1024;
            s.scratch_limit = 2 * 1024 * 1024;
        }
        self.session = Some(session);
        self.healthy = Some(healthy);
        events.set_control_flow(ControlFlow::Poll);
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.round == ROUNDS {
            return;
        }
        assert!(
            Instant::now() < self.deadline,
            "resource churn exceeded 90 seconds"
        );
        let healthy = self.healthy.as_mut().unwrap();
        if !self.started {
            if !healthy.frame(0, true, true) {
                return;
            }
            delayed_retirement(self.session.as_ref().unwrap(), healthy);
            self.baseline = self.session.as_ref().unwrap().borrow().budget.used();
            self.started = true;
            return;
        }
        if self.transient.is_none() {
            let transient = NativeWindow::new(events, "OpenApp resource churn: transient");
            assert!(Rc::ptr_eq(
                &healthy.compositor.session,
                &transient.compositor.session
            ));
            self.transient = Some(transient);
            // Allow AppKit to deliver visibility/drawable events before presenting.
            return;
        }
        let transient = self.transient.as_mut().unwrap();
        let i = self.round * 4 + self.phase % 4;
        if self.phase < 4 {
            let requested = winit::dpi::PhysicalSize::new(
                if self.phase == 1 { 160 } else { 128 },
                if self.phase == 2 { 120 } else { 96 },
            );
            let _ = transient.window.request_inner_size(requested);
            assert_eq!(
                transient.window.inner_size(),
                requested,
                "native resize must take effect"
            );
            let shown = self.phase != 2;
            if !transient.frame(i, shown, true) {
                return;
            }
            assert!(healthy.frame(i + 1, true, true));
            bounds(&self.session.as_ref().unwrap().borrow());
            transient.checkpoint(i, shown);
            healthy.checkpoint(i + 1, true);
            self.phase += 1;
            return;
        }
        if !transient.frame(self.round * 4, true, true) {
            return;
        }
        let weak = Rc::downgrade(&transient.window);
        self.transient.take();
        assert!(
            weak.upgrade().is_none(),
            "surface must release its native window owner"
        );
        assert!(healthy.frame(self.round * 4 + 1, true, true));
        healthy.checkpoint(self.round * 4 + 1, true);
        {
            let mut s = self.session.as_ref().unwrap().borrow_mut();
            purge(&mut s);
            assert_eq!(
                s.budget.used(),
                self.baseline,
                "closed-window allocations must return to healthy-window baseline each round"
            );
        }
        self.phase = 0;
        self.round += 1;
        if self.round == ROUNDS {
            let presents = healthy.compositor.scene_stats().presents;
            assert_eq!(presents, (ROUNDS * 5 + 2) as u64);
            self.healthy.take();
            let mut s = self.session.as_ref().unwrap().borrow_mut();
            purge(&mut s);
            bounds(&s);
            assert_eq!(
                s.budget.used(),
                0,
                "all managed allocations return to pre-window baseline"
            );
            println!("PASS resource_churn: {ROUNDS} native open/close cycles, {} resize requests, {} viewport removals/reinsertions, {presents} healthy presents, peak={} / {LIMIT}, final=0", ROUNDS * 4, ROUNDS, s.budget.peak());
            events.exit();
        }
    }
}
impl GpuCompositor {
    /// Run the bounded resource-churn witness on the process main thread.
    #[cfg(feature = "__test-support")]
    pub fn resource_churn_for_test() -> Result<()> {
        EventLoop::new()
            .map_err(|error| error.to_string())?
            .run_app(&mut Probe {
                healthy: None,
                session: None,
                round: 0,
                phase: 0,
                transient: None,
                started: false,
                baseline: 0,
                deadline: Instant::now() + Duration::from_secs(90),
            })
            .map_err(|error| error.to_string())
    }
}
