//! Native deterministic differential witnesses; readbacks/waits are test-only.
use super::*;
use crate::__private::{
    begin_composition,
    compositor::{draw_viewport, SceneRecorder, ViewportFactory},
};
use crate::{BackdropMaterial, Paint, Painter};
use openapp_geo::space::Rect;
struct Producer(Rc<Cell<Color>>);
impl ViewportFactory for Producer {
    fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>> {
        Ok(Box::new(Producer(self.0.clone())))
    }
}
impl ViewportRenderer for Producer {
    fn render(&mut self, frame: ViewportFrame<'_>) -> Result<()> {
        clear(frame.encoder, frame.target, linear_color(self.0.get()));
        Ok(())
    }
}
fn present(s: &Session) -> wgpu::RenderPipeline {
    let shader = s.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
    });
    pipeline(
        &s.device,
        &shader,
        "fullscreen",
        "present",
        wgpu::TextureFormat::Rgba8UnormSrgb,
        None,
    )
}
fn recording(viewport: &Viewport, shown: bool) -> RecordedScene {
    recording_color(viewport, shown, Color::rgb(25, 45, 60))
}
fn recording_color(viewport: &Viewport, shown: bool, background: Color) -> RecordedScene {
    recording_scaled(viewport, shown, background, 1.)
}
fn recording_scaled(
    viewport: &Viewport,
    shown: bool,
    background: Color,
    scale: f32,
) -> RecordedScene {
    let mut r = SceneRecorder::new(((128. * scale) as u32, (96. * scale) as u32), scale).unwrap();
    r.fill_rect(Rect::new(0., 0., 128., 96.), &Paint::Solid(background));
    // Native text serialization must also retain a stable content epoch.
    let face = crate::__private::default_font_manager()
        .match_family_style(
            if cfg!(windows) {
                "Segoe UI"
            } else if cfg!(target_os = "linux") {
                "DejaVu Sans"
            } else {
                "Helvetica"
            },
            skia_safe::FontStyle::normal(),
        )
        .unwrap();
    let font = skia_safe::Font::from_typeface(face, 11.);
    let mut ink = skia_safe::Paint::default();
    ink.set_color(skia_safe::Color::WHITE);
    crate::skia::painter::SkiaTarget::canvas(&mut r)
        .unwrap()
        .draw_str("Retained UI", (3., 90.), &font, &ink);
    if shown {
        r.save();
        r.translate(8., 5.);
        r.scale(1.25, 0.75);
        r.clip_rrect(Rect::new(10., 10., 40., 40.), 3.);
        draw_viewport(&mut r, viewport, Rect::new(20., 20., 12., 10.));
        r.restore();
        begin_composition(
            &mut r,
            Rect::new(25., 10., 50., 40.),
            4.,
            BackdropMaterial::new(2.3, 0.5, Color::rgba(100, 20, 180, 25), Color::rgb(1, 2, 3)),
            None,
            false,
        );
        r.push_layer(0.6);
        draw_viewport(&mut r, viewport, Rect::new(65., 30., 10., 15.));
        begin_composition(
            &mut r,
            Rect::new(70., 20., 30., 40.),
            3.,
            BackdropMaterial::new(1., 1.2, Color::rgba(0, 100, 0, 40), Color::rgb(1, 2, 3)),
            Some(0.4),
            false,
        );
        r.fill_rect(
            Rect::new(73., 24., 4., 10.),
            &Paint::Solid(Color::rgb(255, 255, 0)),
        );
        r.pop_layer();
        r.pop_layer();
    }
    r.fill_rect(
        Rect::new(30., 25., 2., 4.),
        &Paint::Solid(Color::rgb(255, 255, 255)),
    );
    r.finish().unwrap()
}
fn encode(gpu: &SceneGpu, s: &mut Session, viewports: &mut ViewportStore) -> u64 {
    s.flush_skia();
    let mut encoder = s.device.create_command_encoder(&Default::default());
    let frames = gpu
        .encode(s, viewports, &mut encoder, Color::rgb(0, 0, 0), &mut None)
        .unwrap();
    s.submit(encoder);
    frames
}
#[test]
fn partial_full_chained_glass_frames_match_and_idle_expose_does_no_ui_work() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let color = Rc::new(Cell::new(Color::rgb(255, 0, 0)));
    let viewport = Viewport::new(Producer(color.clone()), Color::rgb(0, 0, 0));
    let scene = recording(&viewport, true);
    let mut store = ViewportStore::default();
    let partial = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    let full = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    assert_eq!(full.rasterized, 0);
    let rasters = s.raster_count;
    let mut partial_seen = false;
    let mut work_total = 0;
    for i in 0..24 {
        color.set(Color::rgb((i * 31) as u8, (i * 71) as u8, (i * 17) as u8));
        viewport.request_frame();
        viewport.request_frame();
        assert_eq!(
            encode(&partial, &mut s, &mut store),
            1,
            "requests coalesce across both occurrences"
        );
        partial_seen |= partial.work_pixels.get() < 128 * 96;
        work_total += partial.work_pixels.get();
        full.initialized.set(false);
        assert_eq!(encode(&full, &mut s, &mut store), 0);
        let a = partial.pixels(&s).unwrap();
        let b = full.pixels(&s).unwrap();
        assert!(
            a.iter().zip(&b).all(|(a, b)| a.abs_diff(*b) <= 1),
            "partial/full mismatch frame {i}"
        );
    }
    assert!(
        partial_seen,
        "witness must exercise a genuinely partial workspace"
    );
    assert_eq!(s.raster_count, rasters);
    println!("P5 differential: 24 frames, work-region pixels={work_total}, full pixels={}, viewport-only UI rasters=0, texture bytes={}, peak={}",24*128*96,s.budget.used(),s.budget.peak());
    let before = partial.pixels(&s).unwrap();
    assert_eq!(encode(&partial, &mut s, &mut store), 0);
    assert_eq!(partial.work_pixels.get(), 0);
    assert_eq!(
        before,
        partial.pixels(&s).unwrap(),
        "expose reuses the complete retained frame"
    );
    // The same immutable recording composed again (a surface re-creation, a
    // device recovery) reuses its textures; a recording is its own identity,
    // never a serialization of its output.
    let rerun = scene.clone();
    let cached = SceneGpu::new(&mut s, &rerun, &mut store, &present).unwrap();
    assert_eq!(
        cached.rasterized, 0,
        "the same immutable recording composed again must reuse textures"
    );
    assert_eq!(partial.epochs, cached.epochs);
    let removed =
        SceneGpu::new(&mut s, &recording(&viewport, false), &mut store, &present).unwrap();
    encode(&removed, &mut s, &mut store);
    let bytes = removed.pixels(&s).unwrap();
    assert_eq!(
        &bytes[(35 * 128 + 70) * 4..(35 * 128 + 70) * 4 + 4],
        &[25, 45, 60, 255],
        "removed viewport/glass must erase"
    );
}
#[test]
fn cache_eviction_reconstructs_and_retired_scratch_cannot_reuse_before_completion() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let color = Rc::new(Cell::new(Color::rgb(40, 80, 120)));
    let viewport = Viewport::new(Producer(color), Color::rgb(0, 0, 0));
    let scene = recording(&viewport, true);
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    encode(&gpu, &mut s, &mut store);
    let expected = gpu.pixels(&s).unwrap();
    let old_epochs = gpu.epochs.clone();
    let old_bytes = s.budget.used();
    let done = Arc::new(AtomicBool::new(false));
    s.retired_scenes.push((done.clone(), gpu));
    s.collect();
    assert!(s.scratch.is_empty());
    assert_eq!(s.budget.used(), old_bytes);
    s.ui_cache.clear();
    let rebuilt = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    assert!(rebuilt.rasterized > 0);
    assert_ne!(old_epochs, rebuilt.epochs);
    assert_eq!(s.scratch_hits, 0);
    encode(&rebuilt, &mut s, &mut store);
    assert_eq!(expected, rebuilt.pixels(&s).unwrap());
    done.store(true, Ordering::Release);
    s.collect();
    assert_eq!(s.scratch.len(), 1);
    let reused = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    assert_eq!(s.scratch_hits, 1);
    assert_eq!(reused.rasterized, 0);
    encode(&reused, &mut s, &mut store);
    assert_eq!(expected, reused.pixels(&s).unwrap());
    assert!(s.budget.peak() <= GPU_LIMIT);
    drop(rebuilt);
    drop(reused);
    drop(store);
    s.ui_cache.clear();
    s.scratch.clear();
    // Cache eviction can schedule a final native-image retirement submission.
    s.collect();
    s.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    s.collect();
    assert_eq!(s.budget.used(), 0);
}
#[test]
fn clipped_and_zero_opacity_producers_do_not_schedule_or_render_until_visible() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let color = Rc::new(Cell::new(Color::rgb(40, 80, 120)));
    let viewport = Viewport::new(Producer(color), Color::rgb(0, 0, 0));
    viewport.set_animated(true);
    let mut r = SceneRecorder::new((64, 64), 1.).unwrap();
    r.push_layer(0.);
    draw_viewport(&mut r, &viewport, Rect::new(0., 0., 20., 20.));
    r.pop_layer();
    r.save();
    r.clip_rect(Rect::new(50., 50., 2., 2.));
    draw_viewport(&mut r, &viewport, Rect::new(0., 0., 20., 20.));
    r.restore();
    let mut store = ViewportStore::default();
    let hidden = SceneGpu::new(&mut s, &r.finish().unwrap(), &mut store, &present).unwrap();
    assert!(store.deadline().is_none());
    assert_eq!(encode(&hidden, &mut s, &mut store), 0);
    let visible = SceneGpu::new(&mut s, &recording(&viewport, true), &mut store, &present).unwrap();
    assert!(store.deadline().unwrap() <= Instant::now());
    assert_eq!(encode(&visible, &mut s, &mut store), 1);
}
#[test]
fn budget_pressure_keeps_inflight_bytes_charged_then_recovers_without_waiting() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let viewport = Viewport::new(
        Producer(Rc::new(Cell::new(Color::rgb(40, 80, 120)))),
        Color::rgb(0, 0, 0),
    );
    let scene = recording(&viewport, true);
    let mut store = ViewportStore::default();
    // The budget follows the scene (its textures are sized by what it draws):
    // one scene in flight plus half of another must not fit.
    let probe = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    let needed = s.budget.used();
    drop(probe);
    s.ui_cache.clear();
    s.scratch.clear();
    s.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    s.collect();
    let limit = needed + needed / 2;
    s.budget = Budget::new(limit);
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    encode(&gpu, &mut s, &mut store);
    let expected = gpu.pixels(&s).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    s.retired_scenes.push((done.clone(), gpu));
    let used = s.budget.used();
    for _ in 0..5 {
        let error = SceneGpu::new(&mut s, &scene, &mut store, &present)
            .err()
            .expect("in-flight allocation must exert backpressure");
        assert_eq!(error, "compositor memory pressure; retry");
        assert_eq!(s.budget.used(), used);
        assert!(!s.lost.load(Ordering::Acquire));
    }
    done.store(true, Ordering::Release);
    s.collect();
    // On Vulkan, eviction can enqueue retirement of an orphaned shared
    // image. It stays charged until the queue reports completion. Keep
    // retrying through nonblocking collection, as the scheduler does.
    let deadline = Instant::now() + Duration::from_secs(5);
    let rebuilt = loop {
        match SceneGpu::new(&mut s, &scene, &mut store, &present) {
            Ok(scene) => break scene,
            Err(error) => {
                assert_eq!(error, "compositor memory pressure; retry");
                assert!(
                    Instant::now() < deadline,
                    "retired allocations did not recover"
                );
                std::thread::yield_now();
            }
        }
    };
    encode(&rebuilt, &mut s, &mut store);
    assert_eq!(expected, rebuilt.pixels(&s).unwrap());
    assert!(s.budget.peak() <= limit);
}
#[test]
fn automatic_ui_eviction_replays_recordings_and_device_epochs_reject_stale_bindings() {
    let mut s = Session::new().unwrap();
    s.ui_limit = 1;
    let present = present(&s);
    let viewport = Viewport::new(
        Producer(Rc::new(Cell::new(Color::rgb(40, 80, 120)))),
        Color::rgb(0, 0, 0),
    );
    let scene = recording(&viewport, true);
    let mut store = ViewportStore::default();
    let first = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    encode(&first, &mut s, &mut store);
    let expected = first.pixels(&s).unwrap();
    assert!(s.ui_cache.is_empty());
    let second = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    assert!(second.rasterized > 0);
    assert!(second.segment_damage.iter().any(|r| !r.empty()));
    encode(&second, &mut s, &mut store);
    assert_eq!(expected, second.pixels(&s).unwrap());
    let replacement = Session::new().unwrap();
    let mut encoder = replacement
        .device
        .create_command_encoder(&Default::default());
    assert_eq!(
        second
            .encode(
                &replacement,
                &mut store,
                &mut encoder,
                Color::rgb(0, 0, 0),
                &mut None
            )
            .unwrap_err(),
        "stale scene device generation"
    );
}

#[test]
fn queued_scene_churn_preserves_pixels_and_completion_budgets() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let color = Rc::new(Cell::new(Color::rgb(0, 0, 0)));
    let viewport = Viewport::new(Producer(color.clone()), Color::rgb(0, 0, 0));
    let mut store = ViewportStore::default();
    let mut current = None;
    for i in 0..64 {
        if let Some(old) = current.take() {
            s.retire_scene(old);
        }
        color.set(Color::rgb((i * 13) as u8, (i * 31) as u8, (i * 7) as u8));
        viewport.request_frame();
        let scene = recording_color(&viewport, true, Color::rgb((i * 3) as u8, 45, 60));
        let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
        encode(&gpu, &mut s, &mut store);
        current = Some(gpu);
        assert!(s.budget.used() <= GPU_LIMIT);
        // No readback, wait or synthetic fence completion inside this loop.
    }
    let gpu = current.unwrap();
    let retained = gpu.pixels(&s).unwrap();
    gpu.initialized.set(false);
    encode(&gpu, &mut s, &mut store);
    assert_eq!(retained, gpu.pixels(&s).unwrap());
    s.retire_scene(gpu);
    s.collect();
    assert!(s.scratch.len() <= 8);
    assert!(s.scratch.iter().map(|v| v.bytes()).sum::<u64>() <= SCRATCH_LIMIT);
    assert!(s.ui_cache.len() <= 256);
    // Keys are recording identities, never retained picture bytes.
    assert!(s.ui_cache.iter().all(|v| v.key != 0));
    println!(
        "P5 queued churn: 64 scene replacements, peak charged bytes={}, scratch reuses={}",
        s.budget.peak(),
        s.scratch_hits
    );
}

#[test]
fn p6_fractional_and_retina_scale_partial_full_materials_match() {
    let mut session = Session::new().unwrap();
    let pipeline = present(&session);
    let color = Rc::new(Cell::new(Color::rgb(255, 0, 0)));
    let viewport = Viewport::new(Producer(color.clone()), Color::rgb(0, 0, 0));
    for scale in [1., 1.25, 1.5, 2., 3.] {
        let recording = recording_scaled(&viewport, true, Color::rgb(25, 45, 60), scale);
        let mut store = ViewportStore::default();
        let partial = SceneGpu::new(&mut session, &recording, &mut store, &pipeline).unwrap();
        let full = SceneGpu::new(&mut session, &recording, &mut store, &pipeline).unwrap();
        for frame in 0..4 {
            color.set(Color::rgb(frame * 53, 255 - frame * 41, frame * 31));
            viewport.request_frame();
            encode(&partial, &mut session, &mut store);
            full.initialized.set(false);
            encode(&full, &mut session, &mut store);
            let actual = partial.pixels(&session).unwrap();
            let expected = full.pixels(&session).unwrap();
            let max = actual
                .iter()
                .zip(expected)
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap();
            assert!(
                max <= 1,
                "scale {scale}, frame {frame}, max channel difference {max}"
            );
        }
        println!("P6 synthetic scale {scale}: partial/full chained-material pixels pass");
    }
}

/// A scene rasterizes in bands, shared out between threads that
/// each record on a Graphite recorder of their own, and the frame is
/// byte-identical however many threads draw it: text, a group layer, backdrop
/// materials and a viewport, at 1x and at a fractional scale.
#[cfg(feature = "graphite")]
#[test]
fn worker_rasters_match_rasterizing_on_one_thread() {
    let color = Rc::new(Cell::new(Color::rgb(255, 0, 0)));
    let viewport = Viewport::new(Producer(color), Color::rgb(0, 0, 0));
    for scale in [1., 1.5] {
        let scene = recording_scaled(&viewport, true, Color::rgb(25, 45, 60), scale);
        let render = |workers: usize| {
            let mut s = Session::new().unwrap();
            s.skia.set_worker_limit_for_test(workers);
            let present = present(&s);
            let mut store = ViewportStore::default();
            let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
            encode(&gpu, &mut s, &mut store);
            (
                gpu.pixels(&s).unwrap(),
                s.skia.worker_rasters_for_test(),
                s.skia.split_rasters_for_test(),
            )
        };
        let (alone, on_workers, split) = render(0);
        assert_eq!(on_workers, 0, "no workers, no worker rasters");
        assert!(split > 0, "scale {scale}: no content was cut into bands");
        for workers in [1, 3] {
            let (shared, on_workers, _) = render(workers);
            assert!(
                on_workers > 0,
                "scale {scale}, {workers} workers: no band went to a worker"
            );
            assert!(
                shared == alone,
                "scale {scale}, {workers} workers: the frame differs from drawing every band on this thread"
            );
        }
    }
}

/// Graphite skips a rounded clip that a stroke's outer edge matches, as
/// `paint_box_border` draws a border, but only while no surface edge cuts the
/// stroke. The compositor's rounded clips are shrunk so Graphite always
/// applies them: a bordered box cut by a band edge draws as it does whole.
#[cfg(feature = "graphite")]
#[test]
fn bordered_box_draws_the_same_across_a_band_edge() {
    let mut r = SceneRecorder::new((128, 64), 1.).unwrap();
    r.fill_rect(
        Rect::new(0., 0., 128., 64.),
        &Paint::Solid(Color::rgb(30, 34, 44)),
    );
    // Both boxes straddle the band edge at row 24 (and one at row 48 too).
    for (x, y, side) in [(20.4, 15.6, 16.4), (60.2, 10.3, 44.5)] {
        let bounds = Rect::new(x, y, side, side);
        r.fill_rrect(bounds, 4., &Paint::Solid(Color::rgb(36, 40, 50)));
        crate::paint_box_border(
            &mut r,
            bounds,
            4.,
            &Paint::Solid(Color::rgb(110, 116, 128)),
            &crate::Stroke {
                width: 1.,
                ..Default::default()
            },
        );
    }
    let scene = r.finish().unwrap();
    let render = |band_rows: u32| {
        let mut s = Session::new().unwrap();
        s.skia.set_worker_limit_for_test(0);
        s.skia.set_band_rows_for_test(band_rows);
        let present = present(&s);
        let mut store = ViewportStore::default();
        let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
        encode(&gpu, &mut s, &mut store);
        (gpu.pixels(&s).unwrap(), s.skia.split_rasters_for_test())
    };
    let (whole, none) = render(1 << 20);
    let (banded, split) = render(24);
    assert_eq!(none, 0, "the whole frame is one band");
    assert!(split > 1, "the banded frame has bands of its own");
    let worst = whole
        .iter()
        .zip(&banded)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(
        worst <= 1,
        "a band edge through a bordered box moves its pixels by {worst} levels"
    );
}
