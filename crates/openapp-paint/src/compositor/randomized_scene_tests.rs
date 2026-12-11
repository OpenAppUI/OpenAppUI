//! Native mutation differential with an independent, uncached CPU oracle.
//!
//! Supported subset: integer axis-aligned translation/scaling, rectangular clips,
//! opaque solid inputs, isolated groups, zero-blur saturation/tint materials.
//! Every pixel is checked: no AA/filter boundary exclusion can hide stale pixels.
//! Three byte levels cover RGBA16F/Skia/sRGB quantization; partial/full allows one.
//! Curves, rotation and blur are covered by the existing material/reference tests.
use super::*;
use crate::__private::{
    begin_composition,
    compositor::{draw_viewport, SceneRecorder, ViewportFactory},
};
use crate::{BackdropMaterial, Paint};
use openapp_geo::space::Rect;
const W: usize = 64;
const H: usize = 48;
const STEPS: usize = 30;
const SEEDS: [u64; 3] = [0x0197_2026, 0x5eed_cafe, 0xc011_ab1e];
type Pixel = [f32; 4];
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
// Stable algorithm independent of rand versions and PROPTEST_CASES.
struct Rng(u64);
impl Rng {
    fn pick(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % u64::from(n)) as u32
    }
    fn color(&mut self) -> [u8; 3] {
        std::array::from_fn(|_| (32 + self.pick(192)) as u8)
    }
}
fn color(c: [u8; 3]) -> Color {
    Color::rgb(c[0], c[1], c[2])
}
#[derive(Clone, Debug)]
struct Node {
    active: bool,
    viewport: bool,
    xy: [i32; 2],
    scale: [i32; 2],
    clipped: bool,
    isolated: bool,
    opacity: f32,
    material: bool,
    saturation: f32,
    rgb: [u8; 3],
    ink: [u8; 3],
}
#[derive(Clone, Debug)]
struct Model {
    nodes: Vec<Node>,
    order: Vec<usize>,
}
impl Model {
    fn new(rng: &mut Rng) -> Self {
        Self {
            nodes: (0..4)
                .map(|i| Node {
                    active: true,
                    viewport: i < 2,
                    xy: [4 + i * 7, 5 + i * 5],
                    scale: [1, 1],
                    clipped: i % 2 == 0,
                    isolated: i % 2 != 0,
                    opacity: 0.625,
                    material: true,
                    saturation: 0.4,
                    rgb: rng.color(),
                    ink: rng.color(),
                })
                .collect(),
            order: vec![0, 1, 2, 3],
        }
    }
    fn mutate(&mut self, step: usize, rng: &mut Rng) -> String {
        let i = rng.pick(4) as usize;
        let n = &mut self.nodes[i];
        match step % 10 {
            // Alternate viewport and UI removal/addition. Viewport 0 remains
            // visible as the guaranteed partial-work witness.
            0 | 1 => {
                let index = if (step / 10).is_multiple_of(2) { 1 } else { 3 };
                self.nodes[index].active = step % 10 == 1;
                format!(
                    "{} node {index}",
                    if step % 10 == 0 { "remove" } else { "add" }
                )
            }
            2 => {
                n.xy = [3 + rng.pick(24) as i32, 3 + rng.pick(16) as i32];
                format!("move {i}")
            }
            3 => {
                self.order.swap(i, (i + 1) % 4);
                format!("reorder {i}")
            }
            4 => {
                let axis = rng.pick(2) as usize;
                n.scale[axis] = 3 - n.scale[axis];
                format!("transform {i}")
            }
            5 => {
                n.clipped = !n.clipped;
                format!("clip {i}")
            }
            6 => {
                n.isolated = !n.isolated;
                format!("isolation {i}")
            }
            7 => {
                n.material = !n.material;
                n.saturation = rng.pick(3) as f32 * 0.5;
                format!("material {i}")
            }
            8 => {
                n.isolated = true;
                n.opacity = [0.25, 0.5, 0.75][rng.pick(3) as usize];
                format!("opacity {i}")
            }
            _ => {
                n.rgb = rng.color();
                n.ink = rng.color();
                format!("content {i}")
            }
        }
    }
    fn record(&self, viewports: &[Viewport]) -> RecordedScene {
        let mut r = SceneRecorder::new((W as u32, H as u32), 1.).unwrap();
        r.fill_rect(
            Rect::new(0., 0., W as f32, H as f32),
            &Paint::Solid(color([24, 40, 56])),
        );
        for &i in &self.order {
            let n = &self.nodes[i];
            if !n.active {
                continue;
            }
            r.save();
            r.translate(n.xy[0] as f32, n.xy[1] as f32);
            r.scale(n.scale[0] as f32, n.scale[1] as f32);
            if n.clipped {
                r.clip_rect(Rect::new(2., 1., 9., 9.));
            }
            if n.isolated {
                r.push_layer(n.opacity);
            }
            let rect = Rect::new(0., 0., 12., 12.);
            if n.viewport {
                draw_viewport(&mut r, &viewports[i], rect);
            } else {
                r.fill_rect(rect, &Paint::Solid(color(n.rgb)));
            }
            // Overlapping children distinguish group opacity from per-child alpha.
            r.fill_rect(Rect::new(5., 4., 9., 6.), &Paint::Solid(color(n.ink)));
            if n.material {
                begin_composition(
                    &mut r,
                    Rect::new(3., 2., 9., 12.),
                    0.,
                    BackdropMaterial::new(
                        0.,
                        n.saturation,
                        Color::rgba(160, 48, 112, 64),
                        Color::rgb(9, 9, 9),
                    ),
                    None,
                    false,
                );
            }
            if n.isolated {
                r.pop_layer();
            }
            r.restore();
        }
        // Disjoint occurrence guarantees a visible change even under occlusion.
        draw_viewport(&mut r, &viewports[0], Rect::new(56., 3., 4., 4.));
        r.finish().unwrap()
    }
    fn reference(&self) -> Vec<u8> {
        let mut frame = vec![linear([24, 40, 56]); W * H];
        for &i in &self.order {
            let n = &self.nodes[i];
            if !n.active {
                continue;
            }
            let mut layer = if n.isolated {
                vec![[0.; 4]; W * H]
            } else {
                frame.clone()
            };
            for y in 0..H {
                for x in 0..W {
                    let u = (x as f32 + 0.5 - n.xy[0] as f32) / n.scale[0] as f32;
                    let v = (y as f32 + 0.5 - n.xy[1] as f32) / n.scale[1] as f32;
                    if n.clipped && !inside(u, v, [2., 1., 9., 9.]) {
                        continue;
                    }
                    let p = &mut layer[y * W + x];
                    if inside(u, v, [0., 0., 12., 12.]) {
                        *p = linear(n.rgb);
                    }
                    if inside(u, v, [5., 4., 9., 6.]) {
                        *p = linear(n.ink);
                    }
                    if n.material && inside(u, v, [3., 2., 9., 12.]) {
                        let luminance = p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722;
                        let tint = linear([160, 48, 112]);
                        let alpha = 64. / 255.;
                        for c in 0..3 {
                            p[c] = (luminance + n.saturation * (p[c] - luminance)).clamp(0., p[3])
                                * (1. - alpha)
                                + tint[c] * alpha;
                        }
                        p[3] = alpha + p[3] * (1. - alpha);
                    }
                }
            }
            if n.isolated {
                // Every group composes in the encoded space softbuffer composes
                // in: a picture-only group as a Skia layer inside the span, a
                // group with a viewport or a material as a compositor group.
                for (dst, src) in frame.iter_mut().zip(layer) {
                    let (d, s) = (encode_premultiplied(*dst), encode_premultiplied(src));
                    let mut out = [0.; 4];
                    for c in 0..4 {
                        out[c] = s[c] * n.opacity + d[c] * (1. - s[3] * n.opacity);
                    }
                    *dst = decode_premultiplied(out);
                }
            } else {
                frame = layer;
            }
        }
        for y in 3..7 {
            for x in 56..60 {
                frame[y * W + x] = linear(self.nodes[0].rgb);
            }
        }
        frame
            .into_iter()
            .flat_map(|p| {
                p.into_iter()
                    .enumerate()
                    .map(|(c, v)| {
                        let v = if c == 3 {
                            v
                        } else if v <= 0.0031308 {
                            12.92 * v
                        } else {
                            1.055 * v.powf(1. / 2.4) - 0.055
                        };
                        (v.clamp(0., 1.) * 255.).round() as u8
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}
fn inside(x: f32, y: f32, r: [f32; 4]) -> bool {
    x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]
}
/// Premultiplied linear → premultiplied sRGB-encoded (Skia's N32 storage).
fn encode_premultiplied(p: Pixel) -> Pixel {
    if p[3] <= 0. {
        return [0.; 4];
    }
    let mut out = [0., 0., 0., p[3]];
    for c in 0..3 {
        let v = (p[c] / p[3]).clamp(0., 1.);
        let e = if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        };
        out[c] = e * p[3];
    }
    out
}
/// The inverse of [`encode_premultiplied`].
fn decode_premultiplied(p: Pixel) -> Pixel {
    if p[3] <= 0. {
        return [0.; 4];
    }
    let mut out = [0., 0., 0., p[3]];
    for c in 0..3 {
        let v = (p[c] / p[3]).clamp(0., 1.);
        let d = if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
        out[c] = d * p[3];
    }
    out
}
// No production planner, masks, reference code, snapshots or readback in oracle.
fn linear(rgb: [u8; 3]) -> Pixel {
    let mut p = [0., 0., 0., 1.];
    for c in 0..3 {
        let v = f32::from(rgb[c]) / 255.;
        p[c] = if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
    }
    p
}
fn present(s: &Session) -> wgpu::RenderPipeline {
    let shader = s.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("randomized scene test presentation"),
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
fn compare(actual: &[u8], expected: &[u8], tolerance: u8, context: &str) {
    assert_eq!(actual.len(), expected.len(), "{context}");
    if let Some((i, (&a, &b))) = actual
        .iter()
        .zip(expected)
        .enumerate()
        .find(|(_, (a, b))| a.abs_diff(**b) > tolerance)
    {
        panic!("{context}\nfirst divergent pixel=({}, {}) channel={} actual={a} expected={b} tolerance={tolerance}", i / 4 % W, i / 4 / W, i % 4);
    }
}
#[test]
fn seeded_scene_mutations_match_full_redraw_and_independent_cpu() {
    let mut s = Session::new().expect("native GPU required; do not silently skip");
    println!("randomized scenes adapter: {:?}", s.adapter.get_info());
    let present = present(&s);
    for seed in SEEDS {
        let mut rng = Rng(seed);
        let mut model = Model::new(&mut rng);
        let colors: Vec<_> = model
            .nodes
            .iter()
            .map(|n| Rc::new(Cell::new(color(n.rgb))))
            .collect();
        let viewports: Vec<_> = colors
            .iter()
            .map(|c| Viewport::new(Producer(c.clone()), Color::rgb(0, 0, 0)))
            .collect();
        let mut store = ViewportStore::default();
        let mut history = Vec::new();
        let mut partial_frames = 0;
        let mut changed_mutations = 0;
        let mut previous = model.reference();
        for step in 0..STEPS {
            history.push(model.mutate(step, &mut rng));
            for (i, n) in model.nodes.iter().enumerate() {
                colors[i].set(color(n.rgb));
                viewports[i].request_frame();
            }
            // Bounded prefix through the FIRST failure and complete model provide
            // replay context; subsequent mutations cannot obscure the failure.
            let context =
                format!("seed={seed:#x} step={step} replay-prefix={history:?}\nmodel={model:#?}");
            let reference = model.reference();
            changed_mutations += usize::from(reference != previous);
            let scene = model.record(&viewports);
            let retained = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
            let full = SceneGpu::new(&mut s, &scene, &mut store, &present).unwrap();
            assert_eq!(
                full.rasterized, 0,
                "identical recording must reuse UI textures: {context}"
            );
            encode(&retained, &mut s, &mut store);
            compare(
                &retained.pixels(&s).unwrap(),
                &reference,
                3,
                &format!("replacement CPU: {context}"),
            );
            let rasters = s.raster_count;
            for update in 0..2 {
                let before = retained.pixels(&s).unwrap();
                let old = model.nodes[0].rgb;
                model.nodes[0].rgb = [255 - old[0], 255 - old[1], 255 - old[2]];
                colors[0].set(color(model.nodes[0].rgb));
                viewports[0].request_frame();
                encode(&retained, &mut s, &mut store);
                let work = retained.work_pixels.get();
                assert!(
                    work > 0 && work < (W * H) as u64,
                    "expected genuine partial work, got {work}: {context}"
                );
                partial_frames += 1;
                let actual = retained.pixels(&s).unwrap();
                assert_ne!(
                    actual, before,
                    "content update must change pixels: {context}"
                );
                full.initialized.set(false);
                encode(&full, &mut s, &mut store);
                assert_eq!(
                    full.work_pixels.get(),
                    (W * H) as u64,
                    "forced full: {context}"
                );
                let context = format!(
                    "update={update}, current producer RGB={:?}: {context}",
                    model.nodes[0].rgb
                );
                compare(
                    &actual,
                    &full.pixels(&s).unwrap(),
                    1,
                    &format!("partial/full: {context}"),
                );
                compare(
                    &actual,
                    &model.reference(),
                    3,
                    &format!("partial/CPU: {context}"),
                );
                encode(&retained, &mut s, &mut store);
                assert_eq!(retained.work_pixels.get(), 0, "idle: {context}");
                assert_eq!(actual, retained.pixels(&s).unwrap(), "idle: {context}");
            }
            assert_eq!(
                s.raster_count, rasters,
                "partial updates must retain UI rasters: {context}"
            );
            previous = model.reference();
            s.retire_scene(retained);
            s.retire_scene(full);
            s.collect();
        }
        assert_eq!(partial_frames, STEPS * 2);
        assert!(
            changed_mutations >= 20,
            "seed={seed:#x}: only {changed_mutations} visible mutations"
        );
        println!("seed={seed:#x}: {STEPS} mutations ({changed_mutations} visibly changed), {partial_frames} changing partial frames, CPU/full/idle comparisons passed");
    }
}
