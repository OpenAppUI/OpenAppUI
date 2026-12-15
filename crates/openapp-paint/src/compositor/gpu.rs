#[path = "scene_gpu.rs"]
mod scene_gpu;
use super::cache::{texture_bytes, Budget, Lease, GPU_LIMIT, SCRATCH_LIMIT, UI_LIMIT};
use scene_gpu::{SceneGpu, ScenePipelines, ViewportStore};
use std::collections::VecDeque;

// Shared compositor. Rc confines native calls and queue submission to one owner thread.
use crate::skia::{
    painter::{DrawParts, NativeLayer, SkiaTarget},
    rounded_coverage::RoundedCoverage,
};

use crate::{
    cache::PaintCache, Color, EffectCache, GradientCache, ImageCache, Painter, ShadowCache,
};
#[cfg(target_os = "macos")]
#[path = "metal.rs"]
mod native;
#[cfg(any(windows, target_os = "linux"))]
#[path = "vulkan.rs"]
mod native;
// The Skia engine that draws into the compositor's textures: Graphite on the
// wgpu device itself, on every platform.
#[path = "graphite.rs"]
mod engine;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use skia_safe::{ColorSpace, ColorType};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
type Result<T> = std::result::Result<T, String>;
const UI_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const LINEAR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Group layers, the retained frame and the backdrop snapshot: 8-bit
/// premultiplied sRGB-encoded values, blended in the encoded space the way
/// Skia and softbuffer compose (a demoted window shows the same colours).
/// Only the blur chain and viewport outputs keep 16-bit float, linear light.
const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
#[cfg(target_os = "macos")]
thread_local! {
    static INSTANCE: wgpu::Instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: native::BACKENDS,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
}
thread_local! { static MEMORY: Rc<Budget> = Budget::new(GPU_LIMIT); }
thread_local! { static SESSION: RefCell<Weak<RefCell<Session>>> = const { RefCell::new(Weak::new()) }; }

// Wrappers precede their native owners in destruction order.
struct Targets {
    _allocations: Rc<Lease>,
    _native: Rc<engine::Image>,
    skia: skia_safe::Surface,
    _ui: wgpu::Texture,
    present_binding: wgpu::BindGroup,
}
struct UiEntry {
    /// The content's recording identity (`recording::Item`), never its bytes.
    key: u64,
    /// The window region the span's texture covers.
    region: super::damage::Region,
    target: Rc<SharedUi>,
}
struct Session {
    budget: Rc<Budget>,
    ui_cache: VecDeque<UiEntry>,
    scratch: VecDeque<scene_gpu::Scratch>,
    retired_scenes: Vec<(Arc<AtomicBool>, SceneGpu)>,
    next_epoch: u64,
    raster_count: u64,
    cache_hits: u64,
    scratch_hits: u64,
    ui_limit: u64,
    scratch_limit: u64,
    /// The scene pipelines, compiled once per session (a scene rebuild is
    /// every dirty frame; a pipeline compile is milliseconds).
    pipelines: Option<ScenePipelines>,

    retired: Vec<(Arc<AtomicBool>, Box<dyn std::any::Any>)>,
    skia: engine::Engine,
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter: wgpu::Adapter,
    instance: wgpu::Instance,
    lost: Arc<AtomicBool>,
    /// An uncaptured wgpu error (validation, out of memory) was reported on
    /// this device: the session is retired and rebuilt; windows demote for a
    /// moment. Never a process abort.
    faulted: Arc<AtomicBool>,
    generation: u64,
}
#[cfg(all(test, feature = "__compositor-harness"))]
pub(super) fn test_adapter() -> (wgpu::Instance, wgpu::Adapter) {
    Session::adapter().expect("native compositor test adapter")
}

impl Session {
    fn flush_skia(&mut self) {
        if !self.skia.flush() {
            self.lost.store(true, Ordering::Release);
        }
    }
    fn submit(&self, mut encoder: wgpu::CommandEncoder) {
        self.skia.finish(&mut encoder);
        self.queue.submit([encoder.finish()]);
    }

    #[cfg_attr(debug_assertions, inline(never))]
    fn shared() -> Result<Rc<RefCell<Self>>> {
        SESSION.with(|slot| {
            if let Some(session) = slot.borrow().upgrade() {
                let s = session.borrow();
                if !s.lost.load(Ordering::Acquire) && !s.faulted.load(Ordering::Acquire) {
                    drop(s);
                    return Ok(session);
                }
            }
            let session = Rc::new(RefCell::new(Self::new()?));
            *slot.borrow_mut() = Rc::downgrade(&session);
            Ok(session)
        })
    }
    #[cfg_attr(debug_assertions, inline(never))]
    fn adapter() -> Result<(wgpu::Instance, wgpu::Adapter)> {
        native::prepare();
        #[cfg(target_os = "macos")]
        let instance = INSTANCE.with(Clone::clone);
        // Windows runs thread-local destructors under the loader lock. Vulkan
        // loader/layer shutdown can join worker threads, so keep the instance
        // process-wide instead of destroying it from a TLS destructor.
        #[cfg(any(windows, target_os = "linux"))]
        let instance = {
            static INSTANCE: std::sync::OnceLock<wgpu::Instance> = std::sync::OnceLock::new();
            INSTANCE
                .get_or_init(|| {
                    wgpu::Instance::new(wgpu::InstanceDescriptor {
                        backends: native::BACKENDS,
                        ..wgpu::InstanceDescriptor::new_without_display_handle()
                    })
                })
                .clone()
        };
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .map_err(|e| e.to_string())?;
        #[cfg(all(any(windows, target_os = "linux"), not(feature = "__test-support")))]
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return Err("CPU Vulkan adapters require __test-support".into());
        }
        Ok((instance, adapter))
    }
    #[cfg_attr(debug_assertions, inline(never))]
    fn new() -> Result<Self> {
        let (instance, adapter) = Self::adapter()?;
        #[cfg(feature = "__compositor-harness")]
        let required_features = adapter.features() & super::profiling::FEATURES;
        #[cfg(not(feature = "__compositor-harness"))]
        let required_features = wgpu::Features::empty();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let skia = engine::Engine::new(&device, &queue)?;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            log::warn!("wgpu compositor device lost: {reason:?}: {message}");
            flag.store(true, Ordering::Release);
        });
        // wgpu's default handler aborts the process on any validation or
        // out-of-memory error. The compositor's answer is the frame-failure
        // policy: mark the session, let the window present through software,
        // rebuild on the next compositor attempt.
        let faulted = Arc::new(AtomicBool::new(false));
        let flag = faulted.clone();
        device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            log::error!("wgpu compositor error: {error}; the session is retired and rebuilt");
            flag.store(true, Ordering::Release);
        }));
        log::info!("wgpu compositor session: {:?}", adapter.get_info());
        static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        Ok(Self {
            budget: MEMORY.with(Clone::clone),
            ui_cache: VecDeque::new(),
            scratch: VecDeque::new(),
            retired_scenes: Vec::new(),
            next_epoch: 1,
            raster_count: 0,
            cache_hits: 0,
            scratch_hits: 0,
            ui_limit: UI_LIMIT,
            scratch_limit: SCRATCH_LIMIT,
            pipelines: None,
            retired: Vec::new(),
            skia,
            device,
            queue,
            adapter,
            instance,
            lost,
            faulted,
            generation,
        })
    }
    /// The session's scene pipelines, compiled on first use.
    fn pipelines(&mut self) -> ScenePipelines {
        self.pipelines
            .get_or_insert_with(|| ScenePipelines::new(&self.device))
            .clone()
    }
    fn collect(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
        if self.lost.load(Ordering::Acquire) {
            self.skia.drain(&self.device);
            self.skia.abandon();
        }
        if self.lost.load(Ordering::Acquire) || self.faulted.load(Ordering::Acquire) {
            self.ui_cache.clear();
            self.scratch.clear();
            self.retired_scenes.clear();
            self.retired.clear();
            return;
        }
        self.skia.collect(&self.device, &self.queue);
        if self.skia.abandoned() {
            self.lost.store(true, Ordering::Release);
        }
        let mut i = 0;
        while i < self.retired_scenes.len() {
            if self.retired_scenes[i].0.load(Ordering::Acquire) {
                let (_, scene) = self.retired_scenes.swap_remove(i);
                let scratch = scene.into_scratch();
                if scratch.bytes() <= self.scratch_limit {
                    self.scratch.push_back(scratch);
                }
            } else {
                i += 1;
            }
        }
        // One completed bundle serves a surface re-creation; more is dead weight
        // (a resize drag retires one bundle per step).
        while self.scratch.len() > 1
            || self.scratch.iter().map(|v| v.bytes()).sum::<u64>() > self.scratch_limit
        {
            self.scratch.pop_front();
        }
        self.retired
            .retain(|(done, _)| !done.load(Ordering::Acquire));
        // The UI cache holds what a live or in-flight scene references; a
        // recording identity no scene holds can never hit again.
        self.ui_cache
            .retain(|entry| Rc::strong_count(&entry.target) > 1);
        self.skia.collect(&self.device, &self.queue);
    }
    fn admit(&mut self, bytes: u64) -> Result<()> {
        self.collect();
        if self.budget.fits(bytes) {
            return Ok(());
        }
        self.ui_cache.clear();
        self.scratch.clear();
        self.skia.collect(&self.device, &self.queue);
        if self.budget.fits(bytes) {
            return Ok(());
        }
        Err(
            if !self.retired.is_empty() || !self.retired_scenes.is_empty() || self.skia.pending() {
                "compositor memory pressure; retry".into()
            } else {
                "compositor shared texture budget exhausted".into()
            },
        )
    }
    fn reserve(&mut self, bytes: u64) -> Result<Lease> {
        self.admit(bytes)?;
        Ok(self
            .budget
            .reserve(bytes)
            .expect("owner-thread admission cannot race"))
    }
    /// The rasterized UI targets for a scene's recorded contents, in order,
    /// each with whether it was rasterized now. A target is keyed on the
    /// content's recording identity and its window region; its texture is the
    /// region's size and the span is drawn at the region's origin. A
    /// re-recorded scene rasterizes once per content; the same recording
    /// composed again (a surface re-creation, a device recovery) hits. Never a
    /// serialization of the picture: the identity is minted when the content is
    /// recorded. All misses rasterize together, so the engine can spread them
    /// over several threads.
    fn cached_uis(
        &mut self,
        contents: &[(u64, &skia_safe::Picture, super::damage::Region)],
    ) -> Result<Vec<(Rc<SharedUi>, bool)>> {
        let mut resolved: Vec<Option<(Rc<SharedUi>, bool)>> = Vec::with_capacity(contents.len());
        let mut misses: Vec<(usize, SharedUi)> = Vec::new();
        for (index, &(key, _, region)) in contents.iter().enumerate() {
            if let Some(hit) = self
                .ui_cache
                .iter()
                .position(|entry| entry.region == region && entry.key == key)
            {
                let entry = self.ui_cache.remove(hit).unwrap();
                let target = entry.target.clone();
                self.ui_cache.push_back(entry);
                self.cache_hits += 1;
                resolved.push(Some((target, false)));
                continue;
            }
            // The same content twice in one scene rasterizes once.
            if misses
                .iter()
                .any(|&(i, _)| contents[i].0 == key && contents[i].2 == region)
            {
                resolved.push(None);
                continue;
            }
            let mut target = shared_ui(self, (region.width, region.height))?;
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut hash);
            (region.x, region.y, region.width, region.height).hash(&mut hash);
            target.content_id = hash.finish();
            misses.push((index, target));
            resolved.push(None);
        }
        // Counted before the first external write: a failure from here on
        // leaves Skia writes the frame cannot hand off.
        self.raster_count += misses.len() as u64;
        {
            let mut jobs: Vec<RasterJob<'_>> = misses
                .iter_mut()
                .map(|(index, target)| {
                    let (_, picture, region) = contents[*index];
                    RasterJob {
                        picture,
                        origin: (region.x as i32, region.y as i32),
                        surface: &mut target.skia,
                        texture: &target.texture,
                    }
                })
                .collect();
            self.skia.raster(&mut jobs)?;
        }
        for (index, target) in misses {
            let (key, _, region) = contents[index];
            let target = Rc::new(target);
            self.ui_cache.push_back(UiEntry {
                key,
                region,
                target: target.clone(),
            });
            resolved[index] = Some((target, true));
        }
        // Repeats of a content rasterized above share its target.
        for index in 0..contents.len() {
            if resolved[index].is_none() {
                let (key, _, region) = contents[index];
                let first = (0..index)
                    .find(|&i| contents[i].0 == key && contents[i].2 == region)
                    .expect("a repeat follows its first occurrence");
                let target = resolved[first].as_ref().expect("resolved").0.clone();
                self.cache_hits += 1;
                resolved[index] = Some((target, false));
            }
        }
        while self.ui_cache.len() > 256
            || self
                .ui_cache
                .iter()
                .map(|e| e.target.allocation.bytes)
                .sum::<u64>()
                > self.ui_limit
        {
            self.ui_cache.pop_front();
        }
        Ok(resolved.into_iter().map(|r| r.expect("resolved")).collect())
    }
    fn retire_scene(&mut self, scene: SceneGpu) {
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        self.queue
            .on_submitted_work_done(move || flag.store(true, Ordering::Release));
        self.retired_scenes.push((done, scene));
        self.collect();
    }
    fn retire<T: 'static>(&mut self, targets: T) {
        // Every frame's external write is followed by a real wgpu texture read.
        // This completion marker therefore covers both libraries on the same queue.
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        self.queue
            .on_submitted_work_done(move || flag.store(true, Ordering::Release));
        self.retired.push((done, Box::new(targets)));
        self.collect();
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // Covers native Skia-only submissions, including abandoned frame construction.
        self.flush_skia();
        self.skia.drain(&self.device);
        if self.lost.load(Ordering::Acquire) {
            self.skia.abandon();
        }
        self.retired.clear();
        self.retired_scenes.clear();
        self.ui_cache.clear();
        self.scratch.clear();
    }
}
/// Result of a private platform frame callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOutcome {
    /// Commands submitted and the drawable presented by wgpu.
    Presented,
    /// Zero area or occluded; wait for a resize/visibility event.
    Suspended,
    /// Transient surface condition; schedule another frame.
    Retry,
}
/// Why a scene frame could not be composed, for the platform's recovery policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameError {
    /// What the platform may do about it.
    pub kind: FrameErrorKind,
    /// The compositor's own account of the failure.
    pub message: String,
}
/// The recovery class of a [`FrameError`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameErrorKind {
    /// A device, surface, memory or recording condition that a later frame may
    /// not see again: the platform presents through software for a while and
    /// retries the compositor.
    Transient,
    /// The GPU device is gone under a live native window where re-creating it
    /// is unsafe (Vulkan on an existing HWND): the window stays on software.
    DeviceLost,
}
/// The one message the device-lost arm raises; `FrameError::classify` keys on it.
const DEVICE_LOST_MESSAGE: &str = "Vulkan device lost; use software fallback for existing windows";
impl FrameError {
    fn classify(message: String) -> Self {
        let kind = if message == DEVICE_LOST_MESSAGE {
            FrameErrorKind::DeviceLost
        } else {
            FrameErrorKind::Transient
        };
        Self { kind, message }
    }
}
impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for FrameError {}

/// Structural counters distinguish UI work from cached viewport presentation.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneStats {
    /// Full widget recording callbacks served.
    pub recordings: u64,
    /// UI spans and viewport masks rasterized.
    pub rasters: u64,
    /// Physical pixels cleared/replayed in dirty UI segments (conservative bounds).
    pub raster_pixels: u64,
    /// Producer render calls (including declared fallback frames).
    pub viewport_frames: u64,
    /// Complete frames presented.
    pub presents: u64,
    /// Final composition/presentation submissions only. Excludes cold UI/mask
    /// texture initialization, Skia submissions, and diagnostic readbacks.
    pub composition_submissions: u64,
    /// Skia flushes for freshly rasterized scene spans.
    pub ui_flushes: u64,
    /// UI/mask texture reuse across new scene recordings.
    pub cache_hits: u64,
    /// Frames requiring composition (expose-only presents need none).
    pub compositions: u64,
    /// Conservative workspace pixels composed, including material input halos.
    pub composition_pixels: u64,
    /// Shared framework texture bytes including in-flight retired resources.
    pub texture_bytes: u64,
    /// Peak shared framework texture ownership; bounded by the admission limit.
    pub peak_texture_bytes: u64,
    /// Completed scratch bundles reused by the shared session.
    pub scratch_reuses: u64,
}
/// Per-window state. The retained window outlives its native wgpu surface.
pub struct GpuCompositor {
    targets: Option<Targets>,
    scene_gpu: Option<SceneGpu>,
    viewports: ViewportStore,
    recorded: Option<super::RecordedScene>,
    scene_scale: f32,
    scene_clear: Option<Color>,
    stats: SceneStats,
    wake: super::scheduler::Wake,
    caches: Caches,
    surface: Option<wgpu::Surface<'static>>,
    session: Rc<RefCell<Session>>,
    _window: Rc<dyn std::any::Any>,
    window_handle: raw_window_handle::RawWindowHandle,
    display_handle: raw_window_handle::RawDisplayHandle,
    recreate_surface: bool,
    #[cfg(feature = "__test-support")]
    suspend_once: bool,
    config: wgpu::SurfaceConfiguration,
    present: wgpu::RenderPipeline,
    extent: (u32, u32),
    configured: bool,
    retries: u32,
    memory_retries: u32,
    #[cfg(feature = "__compositor-harness")]
    profiler: super::profiling::Profiler,
    #[cfg(feature = "__compositor-harness")]
    acquisition_time: Duration,
}
impl GpuCompositor {
    /// Check adapter availability without constructing a disposable device/Skia
    /// session. Per-window creation still validates device/context/surface support
    /// and the platform falls back to software on failure.
    pub fn probe() -> Option<()> {
        Session::adapter().ok().map(|_| ())
    }

    /// Attach a retained native window to the thread's shared GPU session.
    pub fn new<W: HasWindowHandle + HasDisplayHandle + 'static>(
        window: Rc<W>,
        extent: (u32, u32),
    ) -> Result<Self> {
        let window_handle = window.window_handle().map_err(|e| e.to_string())?.as_raw();
        let display_handle = window.display_handle().map_err(|e| e.to_string())?.as_raw();
        let session = Session::shared()?;
        let s = session.borrow();
        // SAFETY: the Rc owner is retained in this object after `surface`, and
        // all calls/destruction occur on its original thread (Rc makes !Send).
        // UNTESTABLE-ON-MACOS: requires a main-thread NSWindow; exercised by the resource_churn example.
        let target = unsafe {
            wgpu::SurfaceTargetUnsafe::from_display_and_window(window.as_ref(), window.as_ref())
        }
        .map_err(|e| e.to_string())?;
        // SAFETY: target borrows the retained window on its sole owner thread.
        // UNTESTABLE-ON-MACOS: requires a main-thread NSWindow; exercised by the resource_churn example.
        let surface =
            unsafe { s.instance.create_surface_unsafe(target) }.map_err(|e| e.to_string())?;
        let (config, present) = Self::configuration(&s, &surface, extent)?;
        drop(s);
        Ok(Self {
            targets: None,
            scene_gpu: None,
            viewports: ViewportStore::default(),
            recorded: None,
            scene_scale: 0.,
            scene_clear: None,
            stats: SceneStats::default(),
            wake: super::scheduler::Wake::default(),
            surface: Some(surface),
            session,
            _window: window,
            window_handle,
            display_handle,
            recreate_surface: false,
            #[cfg(feature = "__test-support")]
            suspend_once: false,
            config,
            present,
            extent,
            configured: false,
            retries: 0,
            memory_retries: 0,
            #[cfg(feature = "__compositor-harness")]
            profiler: Default::default(),
            #[cfg(feature = "__compositor-harness")]
            acquisition_time: Duration::ZERO,
            caches: Caches::new(),
        })
    }
    fn configuration(
        s: &Session,
        surface: &wgpu::Surface<'_>,
        extent: (u32, u32),
    ) -> Result<(wgpu::SurfaceConfiguration, wgpu::RenderPipeline)> {
        let mut config = surface
            .get_default_config(&s.adapter, extent.0.max(1), extent.1.max(1))
            .ok_or("GPU surface incompatible with shared device")?;
        // The frame holds encoded values: an 8-bit non-sRGB surface takes them
        // as they are; an sRGB-only surface gets them decoded (it re-encodes).
        let formats = surface.get_capabilities(&s.adapter).formats;
        config.format = formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .or_else(|| formats.iter().copied().find(|f| f.is_srgb()))
            .ok_or("8-bit surface unavailable")?;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        let shader = s.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("OpenApp presentation"),
            source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
        });
        let present = pipeline(
            &s.device,
            &shader,
            "fullscreen",
            if config.format.is_srgb() {
                "composite"
            } else {
                "present"
            },
            config.format,
            None,
        );
        Ok((config, present))
    }
    /// Current shared device epoch; resources from other epochs are invalid.
    pub fn device_generation(&self) -> u64 {
        self.session.borrow().generation
    }
    /// Inject device invalidation for the native lifecycle witness.
    #[cfg(feature = "__test-support")]
    pub fn invalidate_device_for_test(&mut self) {
        let session = self.session.borrow();
        session.lost.store(true, Ordering::Release);
        session.device.destroy();
    }
    /// Inject one transient acquisition suspension without a native occlusion event.
    #[cfg(feature = "__test-support")]
    pub fn suspend_next_acquisition_for_test(&mut self) {
        self.suspend_once = true;
    }
    /// Inject the surface recreation path used after a lost surface.
    #[cfg(feature = "__test-support")]
    pub fn invalidate_surface_for_test(&mut self) {
        self.recreate_surface = true;
    }
    /// Enable asynchronous GPU diagnostics; absent from production feature sets.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub fn enable_gpu_timing_for_test(&mut self) -> bool {
        self.profiler.enabled = true;
        self.session
            .borrow()
            .device
            .features()
            .contains(super::profiling::FEATURES)
    }
    /// Drain completed timestamps without waiting for the GPU.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub fn take_gpu_timings_for_test(&mut self) -> Vec<super::GpuTiming> {
        let s = self.session.borrow();
        let _ = s.device.poll(wgpu::PollType::Poll);
        self.profiler.take(&s.device, &s.queue)
    }
    /// Dropped diagnostics are explicit, never silently counted as zero GPU time.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub fn dropped_gpu_timings_for_test(&self) -> u64 {
        self.profiler.dropped
    }
    /// Wall time spent acquiring the last scene drawable, including display pacing.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub fn acquisition_microseconds_for_test(&self) -> f64 {
        self.acquisition_time.as_secs_f64() * 1e6
    }
    /// Reasons diagnostic timestamps could not be recorded or read.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub fn gpu_timing_diagnostics_for_test(&self) -> String {
        self.profiler.diagnostics()
    }
    /// Exact adapter, surface and feature inventory for native matrix evidence.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub fn capabilities_for_test(&self) -> String {
        let s = self.session.borrow();
        format!("adapter={:?}\nadapter_features={:?}\ndevice_features={:?}\nlimits={:?}\nsurface={:?}\nconfiguration={:?}\nUI={UI_FORMAT:?}\nintermediate={LINEAR_FORMAT:?}\n",
            s.adapter.get_info(), s.adapter.features(), s.device.features(),
            s.device.limits(), self.surface.as_ref().expect("surface created").get_capabilities(&s.adapter), self.config)
    }
    /// Checkpoint-only RGBA readback for the native witness; never called by rendering.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub fn pixels_for_test(&mut self) -> Result<Vec<u8>> {
        let mut s = self.session.borrow_mut();
        let targets = self.targets.as_mut().ok_or("no frame")?;
        let info = skia_safe::ImageInfo::new(
            (self.extent.0 as i32, self.extent.1 as i32),
            ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            ColorSpace::new_srgb(),
        );
        let mut bytes = vec![0; self.extent.0 as usize * self.extent.1 as usize * 4];
        if !s.skia.read_pixels(
            &mut targets.skia,
            &info,
            &mut bytes,
            self.extent.0 as usize * 4,
        ) {
            return Err("checkpoint readback failed".into());
        }
        Ok(bytes)
    }
    /// Suspend at zero extent; otherwise lazily recreate on the next frame.
    pub fn resize(&mut self, extent: (u32, u32)) {
        if self.extent != extent {
            self.extent = extent;
            self.configured = false;
            self.recorded = None;
            if let Some(scene) = self.scene_gpu.take() {
                self.session.borrow_mut().retire_scene(scene);
            }
            if let Some(targets) = self.targets.take() {
                self.session.borrow_mut().retire(targets);
            }
        }
    }
    /// Final sRGB output checkpoint; never used by normal frame presentation.
    #[cfg(feature = "__test-support")]
    pub fn scene_pixels_for_test(&self) -> Result<Vec<u8>> {
        self.scene_gpu
            .as_ref()
            .ok_or("no scene")?
            .pixels(&self.session.borrow())
    }
    /// Counters for recording/raster/presentation acceptance tests.
    pub fn scene_stats(&self) -> SceneStats {
        let s = self.session.borrow();
        SceneStats {
            texture_bytes: s.budget.used(),
            peak_texture_bytes: s.budget.peak(),
            scratch_reuses: s.scratch_hits,
            ..self.stats
        }
    }
    /// Coalesce native redraw requests, suspend hidden windows and pace retries.
    /// Returns (request redraw now, future wake deadline).
    pub fn poll_frame(
        &mut self,
        now: std::time::Instant,
        visible: bool,
        ui_due: bool,
    ) -> (bool, Option<std::time::Instant>) {
        self.wake.poll(
            now,
            if ui_due {
                Some(now)
            } else {
                self.next_viewport_frame()
            },
            visible && self.extent.0 != 0 && self.extent.1 != 0,
        )
    }
    /// Earliest viewport-only frame; platform combines it with application wakeups.
    pub fn next_viewport_frame(&self) -> Option<std::time::Instant> {
        if self.extent.0 == 0 || self.extent.1 == 0 {
            None
        } else {
            self.viewports.deadline()
        }
    }
    /// Render an ordered scene, serving UI callbacks only when invalidated.
    pub fn frame_scene(
        &mut self,
        extent: (u32, u32),
        scale: f32,
        clear_color: Color,
        ui_dirty: bool,
        draw: impl FnOnce(&mut dyn Painter),
    ) -> std::result::Result<FrameOutcome, FrameError> {
        self.wake.started();
        let result = native::scope(|| self.scene_inner(extent, scale, clear_color, ui_dirty, draw));
        // A drawable may transiently report occlusion while the platform still
        // considers this window visible. Keep an exposed clean frame pending:
        // it has no UI/producer deadline to wake it otherwise. Wake::poll suppresses
        // this retry while the native window is hidden; zero extents need resize.
        if extent.0 != 0
            && extent.1 != 0
            && matches!(result, Ok(FrameOutcome::Retry | FrameOutcome::Suspended))
        {
            self.wake.retry(std::time::Instant::now());
        }
        result.map_err(FrameError::classify)
    }
    fn scene_inner(
        &mut self,
        extent: (u32, u32),
        scale: f32,
        clear_color: Color,
        ui_dirty: bool,
        draw: impl FnOnce(&mut dyn Painter),
    ) -> Result<FrameOutcome> {
        self.resize(extent);
        if extent.0 == 0 || extent.1 == 0 {
            return Ok(FrameOutcome::Suspended);
        }
        if !scale.is_finite() || scale <= 0. {
            return Err("invalid scene scale".into());
        }
        self.session.borrow_mut().collect();
        if self.session.borrow().lost.load(Ordering::Acquire) {
            // Replacing a Vulkan device on existing HWNDs can abort inside the
            // NVIDIA Optimus driver. The platform handles this error by switching
            // each affected window to softbuffer. A newly created window can
            // establish a fresh GPU session after the lost session is released.
            if cfg!(any(windows, target_os = "linux")) {
                return Err(DEVICE_LOST_MESSAGE.into());
            }
            #[cfg(feature = "__compositor-harness")]
            self.profiler.device_lost();
            self.viewports.lost();
            if let Some(scene) = self.scene_gpu.take() {
                self.session.borrow_mut().retire_scene(scene);
            }
            self.session
                .borrow_mut()
                .retire(std::mem::take(&mut self.viewports));
            if let Some(targets) = self.targets.take() {
                self.session.borrow_mut().retire(targets);
            }
            self.caches = Caches::new();
            // Release the old HWND surface before creating one for the new device.
            self.surface.take();
            self.session = Session::shared()?;
            // Swapchain synchronization objects belong to the old device.
            // Rebuild the surface before configuring it with a replacement device.
            self.recreate_surface = true;
        }
        if self.session.borrow().faulted.load(Ordering::Acquire) {
            // The device reported a validation or out-of-memory error. This
            // window presents through software for a moment; its next
            // compositor attempt attaches to a fresh session.
            if let Some(scene) = self.scene_gpu.take() {
                self.session.borrow_mut().retire_scene(scene);
            }
            self.session
                .borrow_mut()
                .retire(std::mem::take(&mut self.viewports));
            if let Some(targets) = self.targets.take() {
                self.session.borrow_mut().retire(targets);
            }
            self.surface.take();
            self.recreate_surface = true;
            return Err("wgpu compositor error; the session is retired and rebuilt".into());
        }
        let mut s = self.session.borrow_mut();
        if self.recreate_surface {
            self.surface.take();
            // SAFETY: retained owner keeps both native handles valid on this thread.
            // UNTESTABLE-ON-MACOS: live surface recovery needs a main-thread NSWindow; exercised by the resource_churn example.
            self.surface = Some(
                unsafe {
                    s.instance
                        .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                            raw_display_handle: Some(self.display_handle),
                            raw_window_handle: self.window_handle,
                        })
                }
                .map_err(|e| e.to_string())?,
            );
            let (config, present) =
                Self::configuration(&s, self.surface.as_ref().expect("surface created"), extent)?;
            self.config = config;
            self.present = present;
            self.configured = false;
            self.recreate_surface = false;
            if let Some(scene) = self.scene_gpu.take() {
                s.retire_scene(scene);
            }
        }
        if !self.configured {
            if extent.0 > s.device.limits().max_texture_dimension_2d
                || extent.1 > s.device.limits().max_texture_dimension_2d
            {
                return Err("scene exceeds device extent".into());
            }
            self.config.width = extent.0;
            self.config.height = extent.1;
            self.surface
                .as_ref()
                .expect("surface created")
                .configure(&s.device, &self.config);
            self.configured = true;
        }
        #[cfg(feature = "__compositor-harness")]
        let acquisition_started = std::time::Instant::now();
        #[cfg(feature = "__test-support")]
        let acquired = if std::mem::take(&mut self.suspend_once) {
            wgpu::CurrentSurfaceTexture::Occluded
        } else {
            self.surface
                .as_ref()
                .expect("surface created")
                .get_current_texture()
        };
        #[cfg(not(feature = "__test-support"))]
        let acquired = self
            .surface
            .as_ref()
            .expect("surface created")
            .get_current_texture();
        #[cfg(feature = "__compositor-harness")]
        {
            self.acquisition_time = acquisition_started.elapsed();
        }
        let output = match super::surface::acquired(
            acquired,
            &mut self.retries,
            &mut self.configured,
            &mut self.recreate_surface,
        )? {
            super::surface::Acquisition::Ready(output) => output,
            super::surface::Acquisition::Deferred(outcome) => return Ok(outcome),
        };
        // An acquired Vulkan image abandoned by an error or unwind can leave
        // acquire synchronization pending. Only successful presentation clears
        // this guard; every other exit rebuilds the swapchain before reuse.
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.recreate_surface = true;
        }
        if ui_dirty
            || self.recorded.is_none()
            || self.scene_scale != scale
            || self.scene_clear != Some(clear_color)
        {
            let caches = std::mem::replace(&mut self.caches, Caches::new());
            let mut recorder = super::SceneRecorder::with_caches(extent, scale, caches)?;
            draw(&mut recorder);
            let (recorded, caches) = recorder.finish_with_caches()?;
            self.caches = caches;
            if let Some(scene) = self.scene_gpu.take() {
                s.retire_scene(scene);
            }
            self.recorded = Some(recorded);
            self.scene_scale = scale;
            self.scene_clear = Some(clear_color);
            self.stats.recordings += 1;
        }
        let mut raster_pending = false;
        if self.scene_gpu.is_none() {
            let recorded = self.recorded.as_ref().ok_or("missing recorded scene")?;
            let before_rasters = s.raster_count;
            match SceneGpu::new(&mut s, recorded, &mut self.viewports, &self.present) {
                Ok(scene) => {
                    self.memory_retries = 0;
                    raster_pending = scene.rasterized > 0;
                    self.stats.rasters += scene.rasterized;
                    self.stats.raster_pixels +=
                        scene.segment_damage.iter().map(|r| r.area()).sum::<u64>();
                    self.stats.cache_hits += scene.cache_hits;
                    self.scene_gpu = Some(scene);
                }
                Err(error) if error == "compositor memory pressure; retry" => {
                    // Admission precedes all external raster writes. Keep the
                    // already-served immutable recording for the paced retry.
                    debug_assert_eq!(s.raster_count, before_rasters);
                    self.memory_retries += 1;
                    if self.memory_retries > 120 {
                        return Err(
                            "compositor memory admission unavailable after 120 attempts".into()
                        );
                    }
                    return Ok(FrameOutcome::Retry);
                }
                Err(error) if error == "compositor shared texture budget exhausted" => {
                    return Err(error)
                }
                Err(error) => {
                    // Validation/admission rejection is local to this window.
                    // Abandon only if failed compilation emitted external writes
                    // that cannot be followed by the normal sampling handoff.
                    if s.raster_count != before_rasters {
                        s.skia.abandon();
                        s.lost.store(true, Ordering::Release);
                    }
                    return Err(error);
                }
            }
        }
        // A real sampling submission follows every external raster operation.
        if raster_pending {
            s.flush_skia();
            self.stats.ui_flushes += 1;
        }
        let mut encoder = s.device.create_command_encoder(&Default::default());
        #[cfg(feature = "__compositor-harness")]
        let stamp = self
            .profiler
            .begin(&s.device, &s.queue, self.stats.presents + 1);
        #[cfg(feature = "__compositor-harness")]
        let mut timestamp_start = stamp.as_ref().map(|s| s.query());
        #[cfg(not(feature = "__compositor-harness"))]
        let mut timestamp_start = None;
        let scene = self.scene_gpu.as_ref().unwrap();
        self.stats.viewport_frames += scene.encode(
            &s,
            &mut self.viewports,
            &mut encoder,
            clear_color,
            &mut timestamp_start,
        )?;
        #[cfg(feature = "__compositor-harness")]
        let timestamp_writes = stamp
            .as_ref()
            .map(|s| s.present_writes(timestamp_start.is_some()));
        #[cfg(not(feature = "__compositor-harness"))]
        let timestamp_writes = None;
        let present_span = openapp_trace::span_enter!("present::pass");
        scene.present(
            &mut encoder,
            &output.texture.create_view(&Default::default()),
            &self.present,
            timestamp_writes,
        );
        s.submit(encoder);
        self.stats.composition_submissions += 1;
        #[cfg(feature = "__compositor-harness")]
        if let Some(stamp) = stamp {
            self.profiler.submitted(stamp, &s.queue);
        }
        // A diagnostic dump is a side channel: its failure is reported, never
        // charged to the frame (the frame still presents).
        if let Err(error) = scene.dump_if_requested(&s) {
            log::error!("compositor frame dump skipped: {error}");
        }
        s.queue.present(output);
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.recreate_surface = false;
        }
        openapp_trace::span_exit!(present_span);
        self.stats.presents += 1;
        self.stats.compositions += u64::from(scene.work_pixels.get() > 0);
        self.stats.composition_pixels += scene.work_pixels.get();
        self.stats.texture_bytes = s.budget.used();
        self.stats.peak_texture_bytes = s.budget.peak();
        Ok(FrameOutcome::Presented)
    }
    /// Render ordinary framework UI into one full-frame GPU segment.
    pub fn frame(
        &mut self,
        extent: (u32, u32),
        scale: f32,
        clear_color: Color,
        draw: impl FnOnce(&mut dyn Painter),
    ) -> Result<FrameOutcome> {
        native::scope(|| self.frame_inner(extent, scale, clear_color, draw))
    }
    fn frame_inner(
        &mut self,
        extent: (u32, u32),
        scale: f32,
        clear_color: Color,
        draw: impl FnOnce(&mut dyn Painter),
    ) -> Result<FrameOutcome> {
        self.resize(extent);
        if extent.0 == 0 || extent.1 == 0 {
            return Ok(FrameOutcome::Suspended);
        }
        if !scale.is_finite() || scale <= 0. {
            return Err("invalid window scale".into());
        }
        self.session.borrow_mut().collect();
        if self.session.borrow().lost.load(Ordering::Acquire) {
            // Replacing a Vulkan device on existing HWNDs can abort inside the
            // NVIDIA Optimus driver. The platform handles this error by switching
            // each affected window to softbuffer. A newly created window can
            // establish a fresh GPU session after the lost session is released.
            if cfg!(any(windows, target_os = "linux")) {
                return Err(DEVICE_LOST_MESSAGE.into());
            }
            if let Some(t) = self.targets.take() {
                self.session.borrow_mut().retire(t);
            }
            self.caches = Caches::new();
            // Release the old HWND surface before creating one for the new device.
            self.surface.take();
            self.session = Session::shared()?;
            // Swapchain synchronization objects belong to the old device.
            // Rebuild the surface before configuring it with a replacement device.
            self.recreate_surface = true;
        }
        let mut s = self.session.borrow_mut();
        if self.recreate_surface {
            self.surface.take();
            // SAFETY: both raw handles still name the retained `_window`; the
            // replacement surface is owned by this same owner-thread object.
            // UNTESTABLE-ON-MACOS: live surface recovery needs a main-thread NSWindow; exercised by the resource_churn example.
            self.surface = Some(
                unsafe {
                    s.instance
                        .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                            raw_display_handle: Some(self.display_handle),
                            raw_window_handle: self.window_handle,
                        })
                }
                .map_err(|e| e.to_string())?,
            );
            let (config, present) =
                Self::configuration(&s, self.surface.as_ref().expect("surface created"), extent)?;
            if let Some(targets) = self.targets.take() {
                s.retire(targets);
            }
            self.config = config;
            self.present = present;
            self.configured = false;
            self.recreate_surface = false;
        }
        if !self.configured {
            if extent.0 > s.device.limits().max_texture_dimension_2d
                || extent.1 > s.device.limits().max_texture_dimension_2d
            {
                return Err("window exceeds device texture limit".into());
            }
            self.config.width = extent.0;
            self.config.height = extent.1;
            self.surface
                .as_ref()
                .expect("surface created")
                .configure(&s.device, &self.config);
            self.configured = true;
        }
        let output = match super::surface::acquired(
            self.surface
                .as_ref()
                .expect("surface created")
                .get_current_texture(),
            &mut self.retries,
            &mut self.configured,
            &mut self.recreate_surface,
        )? {
            super::surface::Acquisition::Ready(output) => output,
            super::surface::Acquisition::Deferred(outcome) => return Ok(outcome),
        };
        // An acquired Vulkan image abandoned by an error or unwind can leave
        // acquire synchronization pending. Only successful presentation clears
        // this guard; every other exit rebuilds the swapchain before reuse.
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.recreate_surface = true;
        }
        self.caches.glyphs = 0;
        self.caches.pixels = 0;
        if self.targets.is_none() {
            self.targets = Some(allocate(&mut s, extent, &self.present)?);
        }
        let targets = self.targets.as_mut().expect("allocated above");
        let canvas = targets.skia.canvas();
        canvas.restore_to_count(1);
        canvas.reset_matrix();
        canvas.clear(crate::skia::paint_convert::to_color4f(clear_color));
        canvas.save();
        canvas.scale((scale, scale));
        let entry = canvas.save_count();
        let mut painter = SegmentPainter {
            surface: &mut targets.skia,
            caches: &mut self.caches,
            layers: Vec::new(),
            entry,
        };
        // Always submit the shared-texture handoff, even if application drawing
        // unwinds after Ganesh has emitted work. Resume only after ownership is safe.
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(&mut painter)));
        drop(painter);
        self.caches.coverage.finish_clips();
        targets.skia.canvas().restore_to_count(1);
        s.skia.dump_frame_if_env(&mut targets.skia);
        s.flush_skia();
        let mut encoder = s.device.create_command_encoder(&Default::default());
        {
            let view = output.texture.create_view(&Default::default());
            let attachments = [Some(attachment(
                &view,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            ))];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &attachments,
                ..Default::default()
            });
            pass.set_pipeline(&self.present);
            pass.set_bind_group(0, &targets.present_binding, &[]);
            pass.draw(0..3, 0..1);
        }
        s.submit(encoder);
        if let Err(payload) = drawn {
            drop(output);
            std::panic::resume_unwind(payload);
        }
        s.queue.present(output);
        #[cfg(any(windows, target_os = "linux"))]
        {
            self.recreate_surface = false;
        }
        Ok(FrameOutcome::Presented)
    }
}
impl Drop for GpuCompositor {
    fn drop(&mut self) {
        if let Some(scene) = self.scene_gpu.take() {
            self.session.borrow_mut().retire_scene(scene);
        }
        self.session
            .borrow_mut()
            .retire(std::mem::take(&mut self.viewports));
        if let Some(targets) = self.targets.take() {
            self.session.borrow_mut().retire(targets);
        }
    }
}
fn allocate(
    s: &mut Session,
    extent: (u32, u32),
    present: &wgpu::RenderPipeline,
) -> Result<Targets> {
    let SharedUi {
        allocation,
        skia,
        texture: ui,
        _native,
        ..
    } = shared_ui(s, extent)?;
    let present_binding = binding(&s.device, present, &ui);
    Ok(Targets {
        _allocations: allocation,
        _native,
        skia,
        _ui: ui,
        present_binding,
    })
}
/// One content to rasterize into a UI target. `surface` draws into `texture`
/// on the engine's own (main-thread) recorder or context.
struct RasterJob<'a> {
    picture: &'a skia_safe::Picture,
    /// The target's top-left in window pixels.
    origin: (i32, i32),
    surface: &'a mut skia_safe::Surface,
    texture: &'a wgpu::Texture,
}
/// Clears a UI target and draws the window-space `picture` into it, shifted so
/// the target's top-left `origin` lands on the target's origin.
fn raster_picture(canvas: &skia_safe::Canvas, picture: &skia_safe::Picture, origin: (i32, i32)) {
    canvas.clear(skia_safe::Color::TRANSPARENT);
    canvas.save();
    canvas.translate((-(origin.0 as f32), -(origin.1 as f32)));
    canvas.draw_picture(picture, None, None);
    canvas.restore();
}
struct SharedUi {
    allocation: Rc<Lease>,
    _native: Rc<engine::Image>,
    content_id: u64,
    epoch: u64,
    skia: skia_safe::Surface,
    texture: wgpu::Texture,
}
fn shared_ui(s: &mut Session, extent: (u32, u32)) -> Result<SharedUi> {
    let allocation = Rc::new(s.reserve(texture_bytes(extent, 4))?);
    let epoch = s.next_epoch;
    s.next_epoch += 1;
    let size = wgpu::Extent3d {
        width: extent.0,
        height: extent.1,
        depth_or_array_layers: 1,
    };
    let ui = texture(
        &s.device,
        size,
        UI_FORMAT,
        "shared Skia UI",
        wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
    );
    {
        // Initialize through wgpu before external Skia writes. Otherwise its
        // first sampled read may insert a zero-clear over the authored pixels.
        // This also establishes the Vulkan layout before Skia borrows the image.
        let mut encoder = s.device.create_command_encoder(&Default::default());
        clear(
            &mut encoder,
            &ui.create_view(&Default::default()),
            wgpu::Color::TRANSPARENT,
        );
        s.submit(encoder);
    }
    let native = s.skia.wrap(ui, extent, allocation.clone())?;
    let skia = native.surface.clone();
    let ui = native.texture.clone();
    Ok(SharedUi {
        allocation,
        _native: native,
        content_id: 0,
        epoch,
        skia,
        texture: ui,
    })
}

pub(super) struct Caches {
    pub(super) gradient: GradientCache,
    pub(super) effect: EffectCache,
    pub(super) image: ImageCache,
    pub(super) shadow: ShadowCache,
    pub(super) paint: PaintCache,
    pub(super) coverage: RoundedCoverage,
    pub(super) glyphs: u32,
    pub(super) pixels: u64,
}
impl Caches {
    pub(super) fn new() -> Self {
        Self {
            gradient: GradientCache::new(GradientCache::DEFAULT_CAPACITY),
            effect: EffectCache::new(EffectCache::DEFAULT_CAPACITY),
            image: ImageCache::default(),
            shadow: ShadowCache::new(ShadowCache::DEFAULT_BUDGET_BYTES),
            paint: PaintCache::new(Default::default()),
            coverage: RoundedCoverage::new(),
            glyphs: 0,
            pixels: 0,
        }
    }
}
struct SegmentPainter<'a> {
    surface: &'a mut skia_safe::Surface,
    caches: &'a mut Caches,
    layers: Vec<NativeLayer>,
    entry: usize,
}
impl SkiaTarget for SegmentPainter<'_> {
    fn layers(&mut self) -> &mut Vec<NativeLayer> {
        &mut self.layers
    }

    fn canvas(&mut self) -> Option<&skia_safe::Canvas> {
        if let Some(layer) = self.layers.last_mut() {
            layer.accessed();
            Some(layer.surface.canvas())
        } else {
            Some(self.surface.canvas())
        }
    }
    fn draw_parts(&mut self) -> DrawParts<'_> {
        let canvas = if let Some(layer) = self.layers.last_mut() {
            layer.accessed();
            layer.surface.canvas()
        } else {
            self.surface.canvas()
        };
        DrawParts {
            canvas: Some(canvas),
            gradient_cache: &mut self.caches.gradient,
            rounded_coverage: &mut self.caches.coverage,
            effect_cache: &mut self.caches.effect,
            glyph_count: &mut self.caches.glyphs,
            fill_pixel_count: &mut self.caches.pixels,
        }
    }
    fn image_cache(&mut self) -> &mut ImageCache {
        &mut self.caches.image
    }
    fn shadow_cache(&mut self) -> &mut ShadowCache {
        &mut self.caches.shadow
    }
    fn paint_cache(&mut self) -> &mut PaintCache {
        &mut self.caches.paint
    }
    fn glyph_count(&self) -> u32 {
        self.caches.glyphs
    }
    fn fill_pixel_count(&self) -> u64 {
        self.caches.pixels
    }
    fn entry_save_count(&self) -> usize {
        self.entry
    }
    fn needs_full_clear(&self) -> bool {
        false
    }
    fn take_needs_full_clear(&mut self) -> bool {
        false
    }
    fn target_retains_content(&self) -> bool {
        false
    }
    #[cfg(test)]
    fn rounded_coverage_for_test(&self) -> &RoundedCoverage {
        &self.caches.coverage
    }
}
fn texture(
    device: &wgpu::Device,
    size: wgpu::Extent3d,
    format: wgpu::TextureFormat,
    label: &str,
    extra: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | extra,
        view_formats: &[],
    })
}
fn binding(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    texture: &wgpu::Texture,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
        }],
    })
}
fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    vertex: &str,
    fragment: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
fn attachment(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load,
            store: wgpu::StoreOp::Store,
        },
    }
}
fn clear(encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, color: wgpu::Color) {
    let attachments = [Some(attachment(view, wgpu::LoadOp::Clear(color)))];
    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &attachments,
        ..Default::default()
    });
}

/// Offscreen native execution for workspace consumer pixel tests. Readback is
/// diagnostic-only; production frames never call this helper.
#[cfg(feature = "__test-support")]
pub fn render_scene_for_test(scene: &super::RecordedScene, clear_color: Color) -> Result<Vec<u8>> {
    let mut session = Session::new()?;
    let shader = session
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("offscreen test presentation"),
            source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
        });
    let present = pipeline(
        &session.device,
        &shader,
        "fullscreen",
        "present",
        wgpu::TextureFormat::Rgba8Unorm,
        None,
    );
    let mut viewports = scene_gpu::ViewportStore::default();
    let gpu = scene_gpu::SceneGpu::new(&mut session, scene, &mut viewports, &present)?;
    session.flush_skia();
    let mut encoder = session.device.create_command_encoder(&Default::default());
    gpu.encode(
        &session,
        &mut viewports,
        &mut encoder,
        clear_color,
        &mut None,
    )?;
    session.submit(encoder);
    gpu.pixels(&session)
}

#[cfg(feature = "__compositor-harness")]
#[path = "resource_churn.rs"]
mod resource_churn;
