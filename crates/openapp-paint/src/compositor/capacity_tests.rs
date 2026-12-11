//! Release-candidate review (2026-10-29) — compositor capacity witnesses.
//!
//! What this pins: the GPU memory a composed scene charges is a property of
//! what the scene CONTAINS, not of the window area times the number of
//! recorded cuts. A flat scene (no material, no viewport) needs one UI raster
//! and one composed frame; opacity groups that hold only pictures are Skia's
//! job and never split the recording; once every retired frame has completed,
//! the shared session retains nothing beyond the live scene.
//!
//! RED at HEAD (2026-10-29): every content gets a full-window texture, the
//! scratch stack always carries depth + 5 full-window 16-bit layers (four of
//! them for materials the scene may not have), `push_layer` cuts the picture,
//! and the UI / scratch caches keep up to 256 MiB of entries no recording can
//! hit again. DO NOT delete / `#[ignore]` / weaken.
use super::*;
use crate::__private::compositor::{draw_viewport, SceneRecorder, ViewportFactory};
use crate::{Paint, Painter};
use openapp_geo::space::Rect;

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

fn encode(gpu: &SceneGpu, s: &mut Session, store: &mut ViewportStore) {
    s.flush_skia();
    let mut encoder = s.device.create_command_encoder(&Default::default());
    gpu.encode(s, store, &mut encoder, Color::rgb(0, 0, 0), &mut None)
        .unwrap();
    s.submit(encoder);
}

/// A 4K window at 2x: the size every fullscreen laptop and desktop window has.
const FOUR_K: (u32, u32) = (3840, 2160);

#[test]
fn a_flat_scene_charges_at_most_eight_bytes_per_pixel() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let mut r = SceneRecorder::new(FOUR_K, 2.).unwrap();
    r.fill_rect(
        Rect::new(0., 0., 1920., 1080.),
        &Paint::Solid(Color::rgb(25, 45, 60)),
    );
    r.fill_rect(
        Rect::new(100., 100., 300., 200.),
        &Paint::Solid(Color::rgb(200, 30, 30)),
    );
    let scene = r.finish().unwrap();
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    encode(&gpu, &mut s, &mut store);
    let area = u64::from(FOUR_K.0) * u64::from(FOUR_K.1);
    let used = s.budget.used();
    println!(
        "capacity: a flat 4K scene charges {used} bytes = {:.2} B/px ({:.0} MiB)",
        used as f64 / area as f64,
        used as f64 / (1024. * 1024.)
    );
    assert!(
        used <= 8 * area + 2 * 1024 * 1024,
        "a flat scene needs one UI raster and one composed frame, {used} bytes = {:.2} B/px exceeds 8 B/px (RED at HEAD: {:.0} MiB)",
        used as f64 / area as f64,
        used as f64 / (1024. * 1024.)
    );
}

#[test]
fn opacity_groups_fold_into_one_content_and_compose_like_skia() {
    let red = Color::rgb(255, 0, 0);
    let blue = Color::rgb(0, 0, 255);
    let green = Color::rgb(0, 255, 0);
    let white = Color::rgb(255, 255, 255);
    let yellow = Color::rgb(255, 255, 0);
    let mut r = SceneRecorder::new((48, 32), 1.).unwrap();
    r.fill_rect(Rect::new(0., 0., 24., 32.), &Paint::Solid(red));
    r.fill_rect(Rect::new(24., 0., 24., 32.), &Paint::Solid(blue));
    r.push_layer(0.5);
    r.fill_rect(Rect::new(8., 8., 16., 16.), &Paint::Solid(green));
    r.push_layer(0.5);
    r.fill_rect(Rect::new(28., 8., 12., 12.), &Paint::Solid(white));
    r.pop_layer();
    r.pop_layer();
    r.fill_rect(Rect::new(40., 24., 4., 4.), &Paint::Solid(yellow));
    let scene = r.finish().unwrap();
    assert_eq!(
        scene.contents().count(),
        1,
        "opacity groups holding only pictures are composed by Skia inside the one picture (RED at HEAD)"
    );

    // The one picture, drawn by Skia itself, is what softbuffer shows.
    let picture = scene.contents().next().unwrap().picture().clone();
    let mut raster = skia_safe::surfaces::raster_n32_premul((48, 32)).unwrap();
    raster.canvas().clear(skia_safe::Color::TRANSPARENT);
    raster.canvas().draw_picture(&picture, None, None);
    let info = skia_safe::ImageInfo::new(
        (48, 32),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut expected = vec![0u8; 48 * 32 * 4];
    assert!(raster.read_pixels(&info, &mut expected, 48 * 4, (0, 0)));
    let at = |x: usize, y: usize| &expected[(y * 48 + x) * 4..(y * 48 + x) * 4 + 4];
    // Group opacity composes the way Skia composes it: 50 % green over red,
    // and 50 % of (50 % white) over blue, in the encoded space softbuffer uses.
    assert!(
        at(16, 16)
            .iter()
            .zip([128u8, 128, 0, 255])
            .all(|(a, e)| a.abs_diff(e) <= 2),
        "{:?}",
        at(16, 16)
    );
    assert!(
        at(30, 10)
            .iter()
            .zip([64u8, 64, 255, 255])
            .all(|(a, e)| a.abs_diff(e) <= 3),
        "{:?}",
        at(30, 10)
    );

    let mut s = Session::new().unwrap();
    let present = present(&s);
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    encode(&gpu, &mut s, &mut store);
    let actual = gpu.pixels(&s).unwrap();
    for (i, (a, e)) in actual.iter().zip(&expected).enumerate() {
        assert!(
            a.abs_diff(*e) <= 2,
            "the composed frame must equal Skia's raster of the folded picture at ({}, {}) channel {}: {a} != {e}",
            i / 4 % 48,
            i / 4 / 48,
            i % 4
        );
    }
}

#[test]
fn completed_retirement_leaves_only_the_live_scene_charged() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let mut store = ViewportStore::default();
    let mut live: Option<SceneGpu> = None;
    // A resize drag: every step records the window at a new extent.
    for i in 0..12u32 {
        let extent = (640 + 16 * i, 400 + 8 * i);
        let mut r = SceneRecorder::new(extent, 1.).unwrap();
        r.fill_rect(
            Rect::new(0., 0., extent.0 as f32, extent.1 as f32),
            &Paint::Solid(Color::rgb(25, 45, 60)),
        );
        r.fill_rect(
            Rect::new(10., 10., 50., 30.),
            &Paint::Solid(Color::rgb(200, 200, 20)),
        );
        let scene = r.finish().unwrap();
        if let Some(old) = live.take() {
            s.retire_scene(old);
        }
        let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
        encode(&gpu, &mut s, &mut store);
        live = Some(gpu);
    }
    let gpu = live.unwrap();
    // Collecting completed scenes can queue retirement of their Vulkan UI images.
    // Wait for the frame submissions first, then for that retirement submission.
    for _ in 0..2 {
        s.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .unwrap();
        s.collect();
    }
    let live_bytes: u64 = gpu.scratch.bytes()
        + gpu
            ._ui
            .iter()
            .map(|target| target.allocation.bytes)
            .sum::<u64>();
    let used = s.budget.used();
    println!("capacity: after 12 completed resize steps the session charges {used} bytes for a {live_bytes}-byte live scene");
    // One completed scratch bundle may stay for a surface re-creation.
    let allowed = live_bytes + gpu.scratch.bytes() + 256 * 1024;
    assert!(
        used <= allowed,
        "once every retired frame completed, nothing beyond the live scene (plus one scratch bundle) stays charged: {used} > {allowed} (RED at HEAD: dead UI-cache entries and up to eight scratch bundles)"
    );
}

#[test]
fn a_blurred_sidebar_scene_charges_by_its_regions_not_the_window() {
    use crate::__private::begin_composition;
    use crate::BackdropMaterial;
    let mut s = Session::new().unwrap();
    let present = present(&s);
    // A 4K window at 2x with a 200-pt (400 px) blurred sidebar.
    let mut r = SceneRecorder::new(FOUR_K, 2.).unwrap();
    r.fill_rect(
        Rect::new(0., 0., 1920., 1080.),
        &Paint::Solid(Color::rgb(25, 45, 60)),
    );
    r.fill_rect(
        Rect::new(300., 100., 600., 400.),
        &Paint::Solid(Color::rgb(200, 30, 30)),
    );
    begin_composition(
        &mut r,
        Rect::new(0., 0., 200., 1080.),
        0.,
        BackdropMaterial::new(8., 0.5, Color::rgba(255, 255, 255, 80), Color::rgb(1, 2, 3)),
        None,
        false,
    );
    r.fill_rect(
        Rect::new(20., 20., 160., 40.),
        &Paint::Solid(Color::rgb(240, 240, 240)),
    );
    let scene = r.finish().unwrap();
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    encode(&gpu, &mut s, &mut store);
    let area = u64::from(FOUR_K.0) * u64::from(FOUR_K.1);
    let used = s.budget.used();
    println!(
        "capacity: a 4K scene with a blurred sidebar charges {used} bytes = {:.2} B/px ({:.0} MiB)",
        used as f64 / area as f64,
        used as f64 / (1024. * 1024.)
    );
    // The background span, the base layer and the retained frame are
    // window-sized (12 B/px); the sidebar's span, mask, snapshot and blur
    // chain are sidebar-sized (about 3 B/px of the window here).
    assert!(
        used <= 16 * area,
        "a material charges its own region, not the window: {used} bytes = {:.2} B/px exceeds 16 B/px (RED at HEAD: 52 B/px)",
        used as f64 / area as f64
    );
}

/// Release-candidate review (2026-10-29): the compositor composes the way Skia
/// and softbuffer compose, in the encoded space, so a window that demotes to
/// software and comes back shows the same colours. A compositor-level group
/// (one that holds a viewport) over a background must equal Skia's raster of
/// the same scene with the viewport drawn as a fill of its colour.
/// RED at HEAD: compositor groups and segments blend in linear light.
/// DO NOT delete / `#[ignore]` / weaken.
#[test]
fn compositor_groups_and_segments_compose_like_skia() {
    struct Solid(Color);
    impl ViewportFactory for Solid {
        fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>> {
            Ok(Box::new(Solid(self.0)))
        }
    }
    impl ViewportRenderer for Solid {
        fn render(&mut self, frame: ViewportFrame<'_>) -> Result<()> {
            clear(frame.encoder, frame.target, linear_color(self.0));
            Ok(())
        }
    }
    let red = Color::rgb(255, 0, 0);
    let blue = Color::rgb(0, 0, 255);
    let green = Color::rgb(0, 255, 0);
    let translucent = Color::rgba(255, 255, 255, 128);
    let viewport = Viewport::new(Solid(green), Color::rgb(0, 0, 0));
    // The compositor's scene: a group with a viewport and an overlapping fill,
    // then a translucent fill straight over the result.
    let mut r = SceneRecorder::new((48, 32), 1.).unwrap();
    r.fill_rect(Rect::new(0., 0., 24., 32.), &Paint::Solid(red));
    r.fill_rect(Rect::new(24., 0., 24., 32.), &Paint::Solid(blue));
    r.push_layer(0.5);
    draw_viewport(&mut r, &viewport, Rect::new(8., 8., 16., 16.));
    r.fill_rect(Rect::new(16., 16., 16., 12.), &Paint::Solid(red));
    r.pop_layer();
    r.fill_rect(Rect::new(0., 24., 48., 8.), &Paint::Solid(translucent));
    let scene = r.finish().unwrap();
    assert!(
        scene.contents().count() > 1,
        "precondition: the viewport keeps a compositor group"
    );

    // Skia's own raster of the same scene, the viewport as a fill of its colour.
    let mut raster = skia_safe::surfaces::raster_n32_premul((48, 32)).unwrap();
    let canvas = raster.canvas();
    canvas.clear(skia_safe::Color::TRANSPARENT);
    let fill = |canvas: &skia_safe::Canvas, x: f32, y: f32, w: f32, h: f32, c: Color| {
        let mut paint = skia_safe::Paint::default();
        paint.set_color(skia_safe::Color::from_argb(c.a(), c.r(), c.g(), c.b()));
        canvas.draw_rect(skia_safe::Rect::from_xywh(x, y, w, h), &paint);
    };
    fill(canvas, 0., 0., 24., 32., red);
    fill(canvas, 24., 0., 24., 32., blue);
    canvas.save_layer_alpha_f(None, 0.5);
    fill(canvas, 8., 8., 16., 16., green);
    fill(canvas, 16., 16., 16., 12., red);
    canvas.restore();
    fill(canvas, 0., 24., 48., 8., translucent);
    let info = skia_safe::ImageInfo::new(
        (48, 32),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut expected = vec![0u8; 48 * 32 * 4];
    assert!(raster.read_pixels(&info, &mut expected, 48 * 4, (0, 0)));

    let mut s = Session::new().unwrap();
    let present = present(&s);
    let mut store = ViewportStore::default();
    let gpu = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    encode(&gpu, &mut s, &mut store);
    let actual = gpu.pixels(&s).unwrap();
    for (i, (a, e)) in actual.iter().zip(&expected).enumerate() {
        assert!(
            a.abs_diff(*e) <= 3,
            "the composed frame must equal Skia's raster at ({}, {}) channel {}: {a} != {e} (RED at HEAD: linear-light blending)",
            i / 4 % 48,
            i / 4 / 48,
            i % 4
        );
    }
}

/// Release-candidate review (2026-10-29): a scene rebuild is every dirty
/// frame; the pipelines it needs are compiled once per session and shared.
/// RED at HEAD: every `SceneGpu::new` compiled the scene shader and its
/// pipelines anew. DO NOT delete / `#[ignore]` / weaken.
#[test]
fn scene_pipelines_are_compiled_once_per_session() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let mut r = SceneRecorder::new((64, 48), 1.).unwrap();
    r.fill_rect(
        Rect::new(0., 0., 64., 48.),
        &Paint::Solid(Color::rgb(25, 45, 60)),
    );
    let scene = r.finish().unwrap();
    let mut store = ViewportStore::default();
    let first = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    let second = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
    assert_eq!(
        first.pipeline, second.pipeline,
        "the compose pipeline is the session's, not the scene's (RED at HEAD)"
    );
    let fills = [&first.fill, &second.fill].map(|f| f.as_ref().map(|(p, _, _)| p.clone()));
    assert_eq!(fills[0], fills[1], "so is the base-layer clear pipeline");
}

/// Fix list item 2: the one linear sampler is the session's, not one per bind.
/// RED at HEAD. DO NOT delete / `#[ignore]` / weaken.
#[test]
fn the_scene_sampler_is_the_sessions() {
    let src = include_str!("scene_gpu.rs");
    assert_eq!(
        src.matches("create_sampler(").count(),
        1,
        "one sampler per session (RED at HEAD: one per bind group)"
    );
    let pipelines = src
        .split("impl ScenePipelines {")
        .nth(1)
        .expect("ScenePipelines exists")
        .split("\n}\n")
        .next()
        .expect("impl block");
    assert!(
        pipelines.contains("create_sampler("),
        "the sampler is created with the session's pipelines"
    );
}

/// Fix list item 3: every bind group's parameters come from one uniform
/// buffer per scene; no bind creates a buffer. RED at HEAD.
/// DO NOT delete / `#[ignore]` / weaken.
#[test]
fn bind_groups_take_their_parameters_from_the_scene_arena() {
    let scene = include_str!("scene_gpu.rs");
    let bind = scene
        .split("fn bind(\n")
        .nth(1)
        .expect("bind exists")
        .split("\n}\n")
        .next()
        .expect("fn body");
    assert!(
        !bind.contains("create_buffer("),
        "bind() allocates no buffer (RED at HEAD)"
    );
    assert!(
        !include_str!("material_gpu.rs").contains("create_buffer("),
        "Materials::bind allocates no buffer (RED at HEAD)"
    );
    assert_eq!(
        scene.matches("create_buffer(").count(),
        2,
        "the scene arena and the diagnostic readback are the only buffers"
    );
}
