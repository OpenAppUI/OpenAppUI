//! Independent pixel oracles and producer failures on the actual Metal executor.
use super::*;
use crate::__private::compositor::{draw_viewport, SceneRecorder, ViewportFactory};
use crate::{Paint, Painter};
use openapp_geo::{space::Rect, Affine};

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
fn encode(gpu: &SceneGpu, s: &mut Session, store: &mut ViewportStore) -> Vec<u8> {
    s.flush_skia();
    let mut encoder = s.device.create_command_encoder(&Default::default());
    gpu.encode(s, store, &mut encoder, Color::rgb(0, 0, 0), &mut None)
        .unwrap();
    s.submit(encoder);
    gpu.pixels(s).unwrap()
}
struct Quadrants;
struct QuadrantRenderer(wgpu::RenderPipeline);
impl ViewportFactory for Quadrants {
    fn init(&self, device: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>> {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("asymmetric viewport oracle"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct V { @builtin(position) p: vec4f, @location(0) uv: vec2f }
@vertex fn vertex(@builtin(vertex_index) i: u32) -> V {
    let p = array(vec2f(-1,-1), vec2f(3,-1), vec2f(-1,3))[i];
    return V(vec4f(p,0,1), vec2f((p.x+1)/2, (1-p.y)/2));
}
@fragment fn fragment(v: V) -> @location(0) vec4f {
    if v.uv.y < 0.5 {
        if v.uv.x < 0.5 { return vec4f(1,0,0,1); }
        return vec4f(0,1,0,1);
    }
    if v.uv.x < 0.5 { return vec4f(0,0,1,1); }
    return vec4f(1,1,0,1);
}
"#
                .into(),
            ),
        });
        Ok(Box::new(QuadrantRenderer(pipeline(
            device,
            &shader,
            "vertex",
            "fragment",
            LINEAR_FORMAT,
            None,
        ))))
    }
}
impl ViewportRenderer for QuadrantRenderer {
    fn render(&mut self, frame: ViewportFrame<'_>) -> Result<()> {
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: frame.target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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
        pass.draw(0..3, 0..1);
        Ok(())
    }
}

#[test]
fn patterned_viewport_has_correct_coordinates_after_affine_cuts_and_restore() {
    let mut s = Session::new().unwrap();
    let present = present(&s);
    let viewport = Viewport::new(Quadrants, Color::rgb(255, 0, 255));
    // Rotation, shear, reflection and nonuniform scaling. The expected pixels
    // are computed from the mathematical inverse, not the compositor planner.
    for matrix in [
        [1., 0., 0., 1., 48., 40.],
        [0.8, 0.6, -0.6, 0.8, 48., 40.],
        [1., 0.25, 0.4, 1., 48., 40.],
        [-1., 0., 0., 1., 80., 40.],
        [1.4, 0., 0., 0.75, 48., 40.],
    ] {
        for scale in [1., 1.25, 1.5, 2.] {
            let extent = ((128. * scale) as u32, (112. * scale) as u32);
            let mut r = SceneRecorder::new(extent, scale).unwrap();
            r.fill_rect(
                Rect::new(0., 0., 128., 112.),
                &Paint::Solid(Color::rgb(0, 0, 0)),
            );
            r.save();
            r.concat(Affine::from_array(matrix));
            r.clip_rect(Rect::new(4., 4., 24., 24.));
            draw_viewport(&mut r, &viewport, Rect::new(0., 0., 32., 32.));
            // Ordinary UI after the cut must inherit the transform and clip.
            r.fill_rect(
                Rect::new(8., 8., 4., 4.),
                &Paint::Solid(Color::rgb(255, 255, 255)),
            );
            r.restore();
            r.fill_rect(
                Rect::new(110., 90., 8., 8.),
                &Paint::Solid(Color::rgb(255, 0, 255)),
            );
            let mut store = ViewportStore::default();
            let gpu = SceneGpu::new(&mut s, &r.finish().unwrap(), &mut store, &present).unwrap();
            let actual = encode(&gpu, &mut s, &mut store);
            let [a, b, c, d, e, f] = matrix.map(f64::from);
            let det = a * d - b * c;
            let mut checked = [0; 4];
            for y in 0..extent.1 {
                for x in 0..extent.0 {
                    let px = (f64::from(x) + 0.5) / f64::from(scale) - e;
                    let py = (f64::from(y) + 0.5) / f64::from(scale) - f;
                    let lx = (d * px - c * py) / det;
                    let ly = (-b * px + a * py) / det;
                    // Exclude filtering/AA boundary bands; interiors have exact
                    // colors and still catch flips, wrong inverses and UV scale.
                    if !(6.0..26.0).contains(&lx)
                        || !(6.0..26.0).contains(&ly)
                        || (lx - 16.).abs() < 2.
                        || (ly - 16.).abs() < 2.
                        || ((7.0..13.0).contains(&lx) && (7.0..13.0).contains(&ly))
                    {
                        continue;
                    }
                    let q = usize::from(lx >= 16.) + 2 * usize::from(ly >= 16.);
                    let expected = [
                        [255, 0, 0, 255],
                        [0, 255, 0, 255],
                        [0, 0, 255, 255],
                        [255, 255, 0, 255],
                    ][q];
                    let i = ((y * extent.0 + x) * 4) as usize;
                    assert!(
                        actual[i..i + 4]
                            .iter()
                            .zip(expected)
                            .all(|(v, e)| v.abs_diff(e) <= 2),
                        "matrix={matrix:?} scale={scale} at {x},{y}"
                    );
                    checked[q] += 1;
                }
            }
            assert!(
                checked.iter().all(|n| *n > 5),
                "oracle must sample every quadrant"
            );
            for (lx, ly, color) in [(10., 10., [255, 255, 255, 255]), (2., 20., [0, 0, 0, 255])] {
                let x = ((a * lx + c * ly + e) * f64::from(scale)) as u32;
                let y = ((b * lx + d * ly + f) * f64::from(scale)) as u32;
                let i = ((y * extent.0 + x) * 4) as usize;
                assert_eq!(
                    &actual[i..i + 4],
                    &color,
                    "cut state/clip, matrix={matrix:?} scale={scale}"
                );
            }
            let i = ((((94. * scale) as u32) * extent.0 + (114. * scale) as u32) * 4) as usize;
            assert_eq!(
                &actual[i..i + 4],
                &[255, 0, 255, 255],
                "restore must remove transform and clip"
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Failure {
    Init,
    Resize,
    Render,
    Panic,
    EncodedError,
    EncodedPanic,
}
struct Failing {
    failure: Failure,
    calls: Rc<Cell<u32>>,
    drops: Rc<Cell<u32>>,
    resizes: u32,
}
impl ViewportFactory for Failing {
    fn init(&self, _: &wgpu::Device, _: u64) -> Result<Box<dyn ViewportRenderer>> {
        if self.failure == Failure::Init {
            return Err("injected init failure".into());
        }
        Ok(Box::new(Self {
            failure: self.failure,
            calls: self.calls.clone(),
            drops: self.drops.clone(),
            resizes: 0,
        }))
    }
}
impl Drop for Failing {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}
impl ViewportRenderer for Failing {
    fn resize(&mut self, _: &wgpu::Device, _: (u32, u32)) -> Result<()> {
        self.resizes += 1;
        if self.failure == Failure::Resize && self.resizes > 1 {
            return Err("injected resize failure".into());
        }
        Ok(())
    }
    fn render(&mut self, frame: ViewportFrame<'_>) -> Result<()> {
        self.calls.set(self.calls.get() + 1);
        if self.failure == Failure::Resize {
            clear(frame.encoder, frame.target, wgpu::Color::RED);
            return Ok(());
        }
        if matches!(self.failure, Failure::EncodedError | Failure::EncodedPanic) {
            clear(frame.encoder, frame.target, wgpu::Color::RED);
        }
        if matches!(self.failure, Failure::Panic | Failure::EncodedPanic) {
            panic!("injected producer panic");
        }
        Err("injected render failure".into())
    }
}
fn failure_scene(bad: &Viewport, good: &Viewport, size: f32) -> RecordedScene {
    let mut r = SceneRecorder::new((96, 48), 1.).unwrap();
    draw_viewport(&mut r, bad, Rect::new(0., 0., size, 32.));
    draw_viewport(&mut r, good, Rect::new(48., 0., 32., 32.));
    r.finish().unwrap()
}
#[test]
fn producer_failures_preserve_fallback_other_viewports_and_resource_retirement() {
    for failure in [
        Failure::Init,
        Failure::Resize,
        Failure::Render,
        Failure::Panic,
        Failure::EncodedError,
        Failure::EncodedPanic,
    ] {
        let mut s = Session::new().unwrap();
        let present = present(&s);
        let calls = Rc::new(Cell::new(0));
        let drops = Rc::new(Cell::new(0));
        let bad = Viewport::new(
            Failing {
                failure,
                calls: calls.clone(),
                drops: drops.clone(),
                resizes: 0,
            },
            Color::rgb(0, 255, 255),
        );
        let good = Viewport::new(Quadrants, Color::rgb(255, 0, 255));
        let mut store = ViewportStore::default();
        let first = SceneGpu::new(
            &mut s,
            &failure_scene(&bad, &good, 24.),
            &mut store,
            &present,
        )
        .unwrap();
        encode(&first, &mut s, &mut store);
        s.retire_scene(first);
        let gpu = SceneGpu::new(
            &mut s,
            &failure_scene(&bad, &good, 32.),
            &mut store,
            &present,
        )
        .unwrap();
        let actual = encode(&gpu, &mut s, &mut store);
        let pixel = |x: usize, y: usize| &actual[(y * 96 + x) * 4..(y * 96 + x) * 4 + 4];
        assert_eq!(
            pixel(8, 8),
            &[0, 255, 255, 255],
            "{failure:?}: fallback must overwrite partial producer commands"
        );
        assert_eq!(
            pixel(56, 8),
            &[255, 0, 0, 255],
            "{failure:?}: healthy neighbor must render"
        );
        let before = calls.get();
        bad.request_frame();
        good.request_frame();
        assert_eq!(encode(&gpu, &mut s, &mut store), actual);
        assert_eq!(
            calls.get(),
            before,
            "failed producer must not be called again"
        );
        // A second window's independent store shares the device and still works.
        let mut other = ViewportStore::default();
        let second = SceneGpu::new(
            &mut s,
            &failure_scene(&good, &good, 32.),
            &mut other,
            &present,
        )
        .unwrap();
        let pixels = encode(&second, &mut s, &mut other);
        assert_eq!(
            &pixels[(8 * 96 + 8) * 4..(8 * 96 + 8) * 4 + 4],
            &[255, 0, 0, 255]
        );
        assert!(!s.lost.load(Ordering::Acquire));
        s.retire_scene(gpu);
        s.retire_scene(second);
        s.retire(store);
        s.retire(other);
        s.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        s.collect();
        assert!(s.retired.is_empty() && s.retired_scenes.is_empty());
        s.ui_cache.clear();
        s.scratch.clear();
        // Native writes retain their allocation until the retirement submission completes.
        s.collect();
        s.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        s.collect();
        assert_eq!(
            s.budget.used(),
            0,
            "{failure:?}: all managed leases must retire"
        );
        assert_eq!(
            drops.get(),
            u32::from(failure != Failure::Init),
            "renderer dropped exactly once before factory"
        );
    }
}
