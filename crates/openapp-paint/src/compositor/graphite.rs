//! Skia Graphite on the compositor's own wgpu device. Skia's Dawn backend runs on
//! wgpu through `skia-wgpu`, so Graphite submits to the compositor's queue: a
//! texture Skia draws into is ready for every compositor pass submitted after
//! [`Engine::flush`]. One code path for every wgpu backend; no native handles.
use super::*;
use skia_safe::gpu::graphite;
use skia_safe::image::RequiredProperties;
use std::collections::HashMap;
use std::sync::mpsc;
use std::thread::JoinHandle;

/// The context's GPU resource cache, as the Ganesh context's limit.
const CONTEXT_BUDGET: usize = 64 * 1024 * 1024;
/// The recorder's own cache (atlases, uploads until the next snap). Skia's default
/// is 256 MB; the Graphite spike measured 32 MB without a frame-time cost.
const RECORDER_BUDGET: usize = 32 * 1024 * 1024;
/// Uploaded copies of raster images that the image provider keeps for reuse.
const UPLOAD_BUDGET: usize = 64 * 1024 * 1024;
/// Recorders on worker threads, at most. The calling thread records a share too.
const MAX_WORKERS: usize = 4;
/// A frame with fewer draws is drawn whole on the calling thread: banding and
/// handing bands to threads (about 0.2 ms) costs more than it saves.
const PARALLEL_MIN_OPS: usize = 64;
/// Contents are cut into bands at window rows a multiple of this apart. Each
/// band replays the draws it crosses.
const BAND_ROWS: u32 = 384;
/// Band textures kept for later frames.
const SCRATCH_BUDGET: u64 = 32 * 1024 * 1024;
/// Each worker recorder's own cache and uploads. Every recorder keeps its own
/// atlases and uploads, so these are smaller than the main recorder's.
const WORKER_RECORDER_BUDGET: usize = 16 * 1024 * 1024;
const WORKER_UPLOAD_BUDGET: usize = 16 * 1024 * 1024;

pub(super) struct Image {
    pub(super) surface: skia_safe::Surface,
    pub(super) texture: wgpu::Texture,
    _allocation: Rc<Lease>,
}

pub(super) struct Engine {
    // Declaration order is drop order: the workers, which drop their recorders
    // on their own threads, and the recorder, which abandons the surfaces it
    // still tracks, go before the context.
    workers: Option<Workers>,
    recorder: graphite::Recorder,
    context: graphite::Context,
    abandoned: bool,
    /// Worker threads to start on the first raster of several contents.
    worker_limit: usize,
    /// Frames with fewer draws are drawn whole on this thread.
    parallel_min_ops: usize,
    /// Bands end on window rows a multiple of this apart.
    band_rows: u32,
    /// Bands drawn into a texture of their own, for tests.
    split_rasters: u64,
    /// Bands rasterized on worker threads, for tests.
    worker_rasters: u64,
    /// Band textures kept for reuse, oldest first, and their bytes.
    scratch: Vec<wgpu::Texture>,
    scratch_bytes: u64,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Engine {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Self> {
        let mut options = graphite::ContextOptions::new();
        options.set_gpu_budget_in_bytes(CONTEXT_BUDGET);
        // Recordings reach the context in snap order. Recorders on several threads
        // then share the glyph atlases instead of regenerating them on every snap.
        options.set_require_ordered_recordings(true);
        // No internal multisampling: paths rasterize on the CPU into an atlas,
        // with the raster painter's coverage. With MSAA, one path turns its whole
        // render pass multisampled, which moves the edge pixels of every
        // analytically anti-aliased shape in it, so a button would draw
        // differently next to a chart than alone, or in one band than whole.
        options.set_internal_multisample_count(graphite::SampleCount::k1);
        let mut context = graphite::wgpu::context_factory::make_wgpu(device, queue, &options)
            .ok_or("Skia Graphite context creation failed")?;
        let mut recorder_options = graphite::RecorderOptions::new();
        recorder_options.set_gpu_budget_in_bytes(RECORDER_BUDGET);
        recorder_options.set_image_provider(Uploads::new(UPLOAD_BUDGET));
        let recorder = context
            .make_recorder(Some(&recorder_options))
            .ok_or("Skia Graphite recorder creation failed")?;
        let worker_limit = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .saturating_sub(1)
            .min(MAX_WORKERS);
        Ok(Self {
            workers: None,
            recorder,
            context,
            abandoned: false,
            worker_limit,
            parallel_min_ops: PARALLEL_MIN_OPS,
            band_rows: BAND_ROWS,
            split_rasters: 0,
            worker_rasters: 0,
            scratch: Vec::new(),
            scratch_bytes: 0,
            device: device.clone(),
            queue: queue.clone(),
        })
    }
    /// Draws each content into its target. A frame with enough draws to be
    /// worth sharing is cut into bands at fixed window rows: a content in one
    /// band draws into its target, and each band of a taller content draws
    /// into a texture of its own, the band's size, copied into the target
    /// afterwards. The bands are shared out between this thread and worker
    /// threads, each recording on a recorder of its own: largest band first,
    /// to the least loaded thread. Threads only decide who draws a band, never
    /// where bands end, so a frame's pixels are the same on every machine and
    /// with any number of threads.
    pub(super) fn raster(&mut self, jobs: &mut [RasterJob<'_>]) -> Result<()> {
        let ops: usize = jobs
            .iter()
            .map(|job| job.picture.approximate_op_count_nested(true))
            .sum();
        // Only the frame decides whether it is banded, never the machine.
        if ops < self.parallel_min_ops {
            for job in jobs {
                raster_picture(job.surface.canvas(), job.picture, job.origin);
            }
            return Ok(());
        }
        let bands = self.bands(jobs);
        let shares = if bands.len() > 1 {
            self.start_workers()? + 1
        } else {
            1
        };
        let mut load = vec![0u64; shares];
        let mut assigned: Vec<Vec<usize>> = vec![Vec::new(); shares];
        let mut order: Vec<usize> = (0..bands.len()).collect();
        order.sort_by_key(|&band| std::cmp::Reverse(bands[band].pixels));
        for band in order {
            let share = (0..shares)
                .min_by_key(|&s| load[s])
                .expect("at least this thread");
            load[share] += bands[band].pixels;
            assigned[share].push(band);
        }
        // Where each band draws: its own texture, or the whole target.
        let scratch: Vec<Option<wgpu::Texture>> = bands
            .iter()
            .map(|band| {
                band.split
                    .then(|| self.scratch((jobs[band.job].texture.width(), band.rows)))
            })
            .collect();
        let target = |band: usize| -> (wgpu::Texture, (i32, i32)) {
            let (job, top) = (&jobs[bands[band].job], bands[band].top);
            let texture = scratch[band].clone().unwrap_or_else(|| job.texture.clone());
            (texture, (job.origin.0, job.origin.1 + top as i32))
        };
        let mut sent = Vec::new();
        let mut stopped = false;
        let workers = self.workers.as_ref().map_or(&[][..], |w| &w.0[..]);
        for (worker, share) in workers.iter().zip(&assigned[1..]) {
            if share.is_empty() {
                continue;
            }
            let batch: Vec<Job> = share
                .iter()
                .map(|&band| {
                    let (texture, origin) = target(band);
                    Job {
                        picture: jobs[bands[band].job].picture.clone(),
                        origin,
                        texture,
                    }
                })
                .collect();
            self.worker_rasters += batch.len() as u64;
            let sender = worker.jobs.as_ref().expect("live until drop");
            if sender.send(batch).is_err() {
                stopped = true;
                continue;
            }
            sent.push(worker);
        }
        // This thread's share, while the workers record theirs.
        for &band in &assigned[0] {
            let job = &mut jobs[bands[band].job];
            match &scratch[band] {
                None => raster_picture(job.surface.canvas(), job.picture, job.origin),
                Some(texture) => {
                    let mut surface = graphite::wgpu::surfaces::wrap_texture(
                        &mut self.recorder,
                        texture,
                        ColorType::RGBA8888,
                        ColorSpace::new_srgb(),
                        None,
                    )
                    .ok_or("Skia band surface failed")?;
                    let origin = (job.origin.0, job.origin.1 + bands[band].top as i32);
                    raster_picture(surface.canvas(), job.picture, origin);
                }
            }
        }
        // Every worker that took a batch answers, so none is left mid-batch.
        let replies: Vec<Result<graphite::Recording>> = sent
            .iter()
            .map(|worker| {
                worker
                    .done
                    .recv()
                    .unwrap_or_else(|_| Err("Skia raster worker stopped".into()))
            })
            .collect();
        if stopped {
            return Err("Skia raster worker stopped".into());
        }
        for reply in replies {
            self.insert(reply?)?;
        }
        if scratch.iter().all(Option::is_none) {
            return Ok(());
        }
        // The bands drawn into textures of their own reach the GPU, then their
        // copies into the targets.
        let recording = self
            .recorder
            .snap()
            .ok_or("Skia Graphite recording failed")?;
        self.insert(recording)?;
        if !self.context.submit(None) {
            return Err("Skia Graphite submission failed".into());
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for (band, texture) in bands.iter().zip(&scratch) {
            let Some(texture) = texture else { continue };
            let mut to = jobs[band.job].texture.as_image_copy();
            to.origin.y = band.top;
            encoder.copy_texture_to_texture(
                texture.as_image_copy(),
                to,
                wgpu::Extent3d {
                    width: texture.width(),
                    height: band.rows,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.queue.submit([encoder.finish()]);
        for texture in scratch.into_iter().flatten() {
            self.split_rasters += 1;
            self.recycle(texture);
        }
        Ok(())
    }
    /// Each content in bands that end on window rows a multiple of
    /// `band_rows` apart.
    fn bands(&self, jobs: &[RasterJob<'_>]) -> Vec<Band> {
        let step = i64::from(self.band_rows);
        let mut bands = Vec::new();
        for (index, job) in jobs.iter().enumerate() {
            let (width, height) = (job.texture.width(), job.texture.height());
            let start = i64::from(job.origin.1);
            let mut cuts = vec![0];
            let mut next = (start.div_euclid(step) + 1) * step;
            while next < start + i64::from(height) {
                cuts.push((next - start) as u32);
                next += step;
            }
            cuts.push(height);
            let split = cuts.len() > 2;
            for pair in cuts.windows(2) {
                let rows = pair[1] - pair[0];
                bands.push(Band {
                    job: index,
                    top: pair[0],
                    rows,
                    split,
                    pixels: u64::from(width) * u64::from(rows),
                });
            }
        }
        bands
    }
    fn insert(&mut self, mut recording: graphite::Recording) -> Result<()> {
        let status = self
            .context
            .insert_recording(&graphite::InsertRecordingInfo::new(&mut recording));
        if status == graphite::InsertStatus::Success {
            Ok(())
        } else {
            Err(format!("Skia recording rejected: {status:?}"))
        }
    }
    /// A band texture of `extent`, reused from earlier frames when one fits.
    fn scratch(&mut self, extent: (u32, u32)) -> wgpu::Texture {
        if let Some(index) = self
            .scratch
            .iter()
            .position(|t| (t.width(), t.height()) == extent)
        {
            let texture = self.scratch.remove(index);
            self.scratch_bytes -= texture_bytes(extent, 4);
            return texture;
        }
        texture(
            &self.device,
            wgpu::Extent3d {
                width: extent.0,
                height: extent.1,
                depth_or_array_layers: 1,
            },
            UI_FORMAT,
            "Skia band",
            wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        )
    }
    /// Keeps a band texture for later frames, oldest first out of the budget.
    fn recycle(&mut self, texture: wgpu::Texture) {
        self.scratch_bytes += texture_bytes((texture.width(), texture.height()), 4);
        self.scratch.push(texture);
        while self.scratch_bytes > SCRATCH_BUDGET {
            let oldest = self.scratch.remove(0);
            self.scratch_bytes -= texture_bytes((oldest.width(), oldest.height()), 4);
        }
    }
    /// Starts the worker threads once; returns how many there are.
    fn start_workers(&mut self) -> Result<usize> {
        if self.workers.is_none() {
            let mut workers = Vec::with_capacity(self.worker_limit);
            for index in 0..self.worker_limit {
                let mut options = graphite::RecorderOptions::new();
                options.set_gpu_budget_in_bytes(WORKER_RECORDER_BUDGET);
                options.set_image_provider(Uploads::new(WORKER_UPLOAD_BUDGET));
                let recorder = self
                    .context
                    .make_recorder(Some(&options))
                    .ok_or("Skia Graphite worker recorder creation failed")?;
                workers.push(Worker::spawn(index, OwnedRecorder(recorder))?);
            }
            self.workers = Some(Workers(workers));
        }
        Ok(self.workers.as_ref().map_or(0, |w| w.0.len()))
    }
    /// Rasterizes on `limit` worker threads from now on (0: on this thread
    /// only), banding even a frame of few draws, 24 rows a band.
    #[cfg(all(
        test,
        any(
            target_os = "macos",
            windows,
            feature = "__vulkan-test-support",
            feature = "__graphite-test-support"
        )
    ))]
    pub(super) fn set_worker_limit_for_test(&mut self, limit: usize) {
        self.workers = None;
        self.worker_limit = limit;
        self.parallel_min_ops = 0;
        self.band_rows = 24;
    }
    /// Cuts bands `rows` apart from now on.
    #[cfg(all(
        test,
        any(
            target_os = "macos",
            windows,
            feature = "__vulkan-test-support",
            feature = "__graphite-test-support"
        )
    ))]
    pub(super) fn set_band_rows_for_test(&mut self, rows: u32) {
        self.band_rows = rows;
    }
    /// Bands drawn into a texture of their own so far.
    #[cfg(all(
        test,
        any(
            target_os = "macos",
            windows,
            feature = "__vulkan-test-support",
            feature = "__graphite-test-support"
        )
    ))]
    pub(super) fn split_rasters_for_test(&self) -> u64 {
        self.split_rasters
    }
    /// Bands rasterized on worker threads so far.
    #[cfg(all(
        test,
        any(
            target_os = "macos",
            windows,
            feature = "__vulkan-test-support",
            feature = "__graphite-test-support"
        )
    ))]
    pub(super) fn worker_rasters_for_test(&self) -> u64 {
        self.worker_rasters
    }
    /// A Skia surface drawing into `ui`, which the compositor then samples.
    pub(super) fn wrap(
        &mut self,
        ui: wgpu::Texture,
        extent: (u32, u32),
        allocation: Rc<Lease>,
    ) -> Result<Rc<Image>> {
        debug_assert_eq!((ui.width(), ui.height()), extent);
        let surface = graphite::wgpu::surfaces::wrap_texture(
            &mut self.recorder,
            &ui,
            ColorType::RGBA8888,
            ColorSpace::new_srgb(),
            None,
        )
        .ok_or("Skia shared surface failed")?;
        Ok(Rc::new(Image {
            surface,
            texture: ui,
            _allocation: allocation,
        }))
    }
    /// Snaps everything drawn so far and submits it to the compositor's queue.
    /// False once the engine is unusable.
    pub(super) fn flush(&mut self) -> bool {
        if self.abandoned {
            return false;
        }
        let Some(mut recording) = self.recorder.snap() else {
            return false;
        };
        let status = self
            .context
            .insert_recording(&graphite::InsertRecordingInfo::new(&mut recording));
        status == graphite::InsertStatus::Success && self.context.submit(None)
    }
    /// Graphite encodes into its own command buffers.
    pub(super) fn finish(&self, _encoder: &mut wgpu::CommandEncoder) {}
    /// Releases resources of finished submissions.
    pub(super) fn collect(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue) {
        if !self.abandoned {
            self.context.check_async_work_completion();
        }
    }
    pub(super) fn drain(&mut self, device: &wgpu::Device) {
        if device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(5)),
            })
            .is_err()
        {
            self.abandoned = true;
        }
    }
    /// Stops all further submission. Graphite has no abandon of its own: on a lost
    /// device the session is rebuilt, and this engine only drops its objects.
    pub(super) fn abandon(&mut self) {
        self.abandoned = true;
    }
    pub(super) fn abandoned(&mut self) -> bool {
        self.abandoned
    }
    /// Graphite holds no native work outside the queue.
    pub(super) fn pending(&self) -> bool {
        false
    }
    /// Reads `surface` back after submitting everything drawn so far.
    #[cfg(all(feature = "__test-support", feature = "__compositor-harness"))]
    pub(super) fn read_pixels(
        &mut self,
        surface: &mut skia_safe::Surface,
        info: &skia_safe::ImageInfo,
        pixels: &mut [u8],
        row_bytes: usize,
    ) -> bool {
        self.flush()
            && self
                .context
                .read_pixels(surface, info, pixels, row_bytes, (0, 0))
    }
    /// The env-gated frame dump (`OPENAPP_DUMP_FRAME`): a Graphite surface is read
    /// back through the context before it is encoded.
    pub(super) fn dump_frame_if_env(&mut self, surface: &mut skia_safe::Surface) {
        if openapp_env::frame_dump_policy().is_none() {
            return;
        }
        let info = skia_safe::ImageInfo::new(
            (surface.width(), surface.height()),
            ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            ColorSpace::new_srgb(),
        );
        let row_bytes = info.min_row_bytes();
        let mut pixels = vec![0; row_bytes * info.height() as usize];
        if !(self.flush()
            && self
                .context
                .read_pixels(surface, &info, &mut pixels, row_bytes, (0, 0)))
        {
            return;
        }
        let png = skia_safe::images::raster_from_data(
            &info,
            skia_safe::Data::new_copy(&pixels),
            row_bytes,
        )
        .and_then(|image| image.encode(None, skia_safe::EncodedImageFormat::PNG, None));
        if let Some(png) = png {
            crate::skia::painter::write_frame_dump(png.as_bytes());
        }
    }
}

/// Rows `top..top + rows` of a content's target.
struct Band {
    job: usize,
    top: u32,
    rows: u32,
    /// Whether the content has other bands: then this one draws into a
    /// texture of its own.
    split: bool,
    pixels: u64,
}

/// What a worker draws: `picture`, shifted so the window point `origin` lands
/// on `texture`'s top-left.
struct Job {
    picture: skia_safe::Picture,
    origin: (i32, i32),
    texture: wgpu::Texture,
}

/// A worker recorder, moved to the one thread that uses it.
///
/// skia-safe marks `Recorder` neither `Send` nor `Sync`, because a recorder may
/// hold a Rust image provider and its C++ methods take no lock. Skia makes
/// recorders from the context so that each can record on a thread of its own,
/// one thread at a time (`Recorder.h`, its `SingleOwner` guard). Each of these
/// recorders gets its own [`Uploads`] provider, shared with nothing; the worker
/// thread is the only one that touches the recorder after the move, and the
/// engine joins every worker before its context drops.
struct OwnedRecorder(graphite::Recorder);
// SAFETY: see the type's documentation.
unsafe impl Send for OwnedRecorder {}

impl OwnedRecorder {
    /// A method call moves the whole wrapper into the thread's closure;
    /// destructuring there would capture only the field.
    fn into_inner(self) -> graphite::Recorder {
        self.0
    }
}

struct Worker {
    /// `None` once the engine drops: the thread's loop then ends.
    jobs: Option<mpsc::Sender<Vec<Job>>>,
    done: mpsc::Receiver<Result<graphite::Recording>>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn spawn(index: usize, recorder: OwnedRecorder) -> Result<Self> {
        let (jobs, batches) = mpsc::channel::<Vec<Job>>();
        let (results, done) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name(format!("openapp-raster-{index}"))
            .spawn(move || {
                let mut recorder = recorder.into_inner();
                while let Ok(batch) = batches.recv() {
                    let recording = native::scope(|| record(&mut recorder, batch));
                    if results.send(recording).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| format!("Skia raster worker failed to start: {e}"))?;
        Ok(Self {
            jobs: Some(jobs),
            done,
            thread: Some(thread),
        })
    }
}

/// Draws a worker's batch and snaps it into one recording.
fn record(recorder: &mut graphite::Recorder, batch: Vec<Job>) -> Result<graphite::Recording> {
    for job in batch {
        let mut surface = graphite::wgpu::surfaces::wrap_texture(
            recorder,
            &job.texture,
            ColorType::RGBA8888,
            ColorSpace::new_srgb(),
            None,
        )
        .ok_or("Skia worker surface failed")?;
        raster_picture(surface.canvas(), &job.picture, job.origin);
    }
    recorder
        .snap()
        .ok_or_else(|| "Skia worker recording failed".into())
}

struct Workers(Vec<Worker>);

impl Drop for Workers {
    fn drop(&mut self) {
        for worker in &mut self.0 {
            worker.jobs = None;
        }
        for worker in &mut self.0 {
            if let Some(thread) = worker.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

/// Graphite draws only Graphite-backed images; its default image provider drops
/// raster images. This provider uploads each one once and keeps the upload for
/// reuse, least recently used first out above [`UPLOAD_BUDGET`].
struct Uploads {
    limit: usize,
    cache: RefCell<UploadCache>,
}

#[derive(Default)]
struct UploadCache {
    entries: HashMap<(u32, bool), Upload>,
    bytes: usize,
    clock: u64,
}

struct Upload {
    image: skia_safe::Image,
    bytes: usize,
    used: u64,
}

impl Uploads {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            cache: RefCell::default(),
        }
    }
}

impl graphite::ImageProvider for Uploads {
    fn find_or_create(
        &self,
        recorder: &graphite::BorrowedRecorder,
        image: &skia_safe::Image,
        required: RequiredProperties,
    ) -> Option<skia_safe::Image> {
        let key = (image.unique_id(), required.mipmapped);
        {
            let mut cache = self.cache.borrow_mut();
            cache.clock += 1;
            let clock = cache.clock;
            if let Some(upload) = cache.entries.get_mut(&key) {
                upload.used = clock;
                return Some(upload.image.clone());
            }
        }
        // Uploading a picture-backed image replays the picture, which asks this
        // provider again: the cache must not stay borrowed across the upload.
        let uploaded = recorder.texture_from_image(image, required)?;
        let pixels = image.width().max(0) as usize * image.height().max(0) as usize * 4;
        let bytes = if key.1 { pixels / 3 * 4 } else { pixels };
        let mut cache = self.cache.borrow_mut();
        let used = cache.clock;
        cache.bytes += bytes;
        if let Some(replaced) = cache.entries.insert(
            key,
            Upload {
                image: uploaded.clone(),
                bytes,
                used,
            },
        ) {
            cache.bytes -= replaced.bytes;
        }
        while cache.bytes > self.limit && cache.entries.len() > 1 {
            let oldest = cache
                .entries
                .iter()
                .filter(|(k, _)| **k != key)
                .min_by_key(|(_, u)| u.used)
                .map(|(k, _)| *k)
                .expect("more than one entry");
            let evicted = cache.entries.remove(&oldest).expect("present");
            cache.bytes -= evicted.bytes;
        }
        Some(uploaded)
    }
}
