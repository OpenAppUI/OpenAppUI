//! GPU execution of the validated P1 order; CPU UI recordings stay immutable.
use super::super::damage::{self, Dependency, Filter, Region};
use super::super::{
    plan::{Pass, Plan},
    recording::{Content, RecordedScene},
    viewport::{Viewport, ViewportFrame, ViewportRenderer},
};
use super::*;
use std::cell::Cell;
use std::{collections::BTreeMap, time::Instant};
#[path = "material_gpu.rs"]
mod material_gpu;
use material_gpu::{MaterialBindings, Materials};
const FRAME_PERIOD: Duration = Duration::from_millis(16);
const BYTE_LIMIT: u64 = 512 * 1024 * 1024;
struct LiveViewport {
    handle: Viewport,
    renderer: Option<Box<dyn ViewportRenderer>>,
    texture: wgpu::Texture,
    size: (u32, u32),
    revision: u64,
    started: Instant,
    last: Option<Instant>,
    visible: bool,
    allocation: Lease,
}
#[derive(Default)]
pub(super) struct ViewportStore {
    entries: BTreeMap<u64, LiveViewport>,
}
impl ViewportStore {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.entries
            .values()
            .filter_map(|v| {
                if !v.visible {
                    return None;
                }
                if v.revision != v.handle.revision() {
                    // Use an already-observed timestamp. Returning a fresh now()
                    // here would always be later than the platform's comparison
                    // time and could starve a paused producer's explicit request.
                    Some(v.last.unwrap_or(v.started))
                } else if v.handle.animated() && v.renderer.is_some() {
                    Some(v.last.unwrap_or(v.started) + FRAME_PERIOD)
                } else {
                    None
                }
            })
            .min()
    }
    pub(super) fn lost(&mut self) {
        for v in self.entries.values_mut() {
            if let Some(renderer) = &mut v.renderer {
                renderer.device_lost();
            }
        }
    }
    fn ensure(&mut self, s: &mut Session, scene: &RecordedScene) -> Result<()> {
        let mut desired: BTreeMap<u64, (Viewport, (u32, u32))> = BTreeMap::new();
        let visible = scene.visible_viewports();
        for content in scene.contents() {
            if let Content::Viewport { handle, size, .. } = content {
                let entry = desired
                    .entry(handle.id())
                    .or_insert((handle.clone(), *size));
                entry.1 .0 = entry.1 .0.max(size.0);
                entry.1 .1 = entry.1 .1.max(size.1);
            }
        }
        let bytes: u64 = desired
            .values()
            .map(|(_, size)| texture_bytes(*size, 8))
            .sum();
        if bytes > BYTE_LIMIT / 2 {
            return Err("viewport outputs exceed 256 MiB budget".into());
        }
        let removed: Vec<_> = self
            .entries
            .keys()
            .filter(|id| !desired.contains_key(id))
            .copied()
            .collect();
        for id in removed {
            s.retire(self.entries.remove(&id).unwrap());
        }
        for (id, (handle, size)) in desired {
            if size.0 > s.device.limits().max_texture_dimension_2d
                || size.1 > s.device.limits().max_texture_dimension_2d
            {
                return Err("viewport exceeds device extent limit".into());
            }
            if let Some(v) = self.entries.get_mut(&id) {
                v.visible = visible.contains(&id);
                if v.size != size {
                    let allocation = s.reserve(texture_bytes(size, 8))?;
                    let old_allocation = std::mem::replace(&mut v.allocation, allocation);
                    let old =
                        std::mem::replace(&mut v.texture, output(&s.device, size, "viewport"));
                    s.retire((old, old_allocation));
                    v.size = size;
                    v.revision = 0;
                    if let Some(renderer) = &mut v.renderer {
                        if let Err(error) = renderer.resize(&s.device, size) {
                            log::warn!("viewport resize failed: {error}; opaque fallback");
                            v.renderer = None;
                        }
                    }
                }
            } else {
                let allocation = s.reserve(texture_bytes(size, 8))?;
                let renderer =
                    handle
                        .factory()
                        .init(&s.device, s.generation)
                        .and_then(|mut renderer| {
                            renderer.resize(&s.device, size)?;
                            Ok(renderer)
                        });
                let renderer = match renderer {
                    Ok(renderer) => Some(renderer),
                    Err(error) => {
                        log::warn!("viewport init failed: {error}; opaque fallback");
                        None
                    }
                };
                self.entries.insert(
                    id,
                    LiveViewport {
                        visible: visible.contains(&id),
                        allocation,
                        handle,
                        renderer,
                        texture: output(&s.device, size, "viewport"),
                        size,
                        revision: 0,
                        started: Instant::now(),
                        last: None,
                    },
                );
            }
        }
        Ok(())
    }
    fn render(&mut self, s: &Session, encoder: &mut wgpu::CommandEncoder) -> Vec<u64> {
        let now = Instant::now();
        let mut rendered = Vec::new();
        for v in self.entries.values_mut() {
            if !v.visible {
                continue;
            }
            if v.revision == v.handle.revision()
                && !(v.handle.animated()
                    && v.renderer.is_some()
                    && v.last
                        .is_none_or(|last| now.duration_since(last) >= FRAME_PERIOD))
            {
                continue;
            }
            let requested_revision = v.handle.revision();
            let view = v.texture.create_view(&Default::default());
            clear(encoder, &view, wgpu::Color::TRANSPARENT);
            let result = if let Some(renderer) = &mut v.renderer {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    renderer.render(ViewportFrame {
                        device: &s.device,
                        encoder,
                        target: &view,
                        size: v.size,
                        generation: s.generation,
                        elapsed: now.duration_since(v.started),
                    })
                }))
                .unwrap_or_else(|_| Err("viewport render panicked".into()))
            } else {
                Err("unavailable producer".into())
            };
            if let Err(error) = result {
                if v.renderer.is_some() {
                    log::warn!("viewport render failed: {error}; opaque fallback");
                }
                v.renderer = None;
                clear(encoder, &view, linear_color(v.handle.fallback()));
            }
            // Requests raised by the render callback belong to the NEXT frame.
            v.revision = requested_revision;
            v.last = Some(now);
            rendered.push(v.handle.id());
        }
        rendered
    }
}
fn output(device: &wgpu::Device, size: (u32, u32), label: &str) -> wgpu::Texture {
    texture(
        device,
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        LINEAR_FORMAT,
        label,
        wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
    )
}
/// An 8-bit sRGB layer: group layers, the retained frame, the backdrop snapshot.
fn layer(device: &wgpu::Device, size: (u32, u32), label: &str) -> wgpu::Texture {
    texture(
        device,
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        LAYER_FORMAT,
        label,
        wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
    )
}
/// A clear value for an encoded layer: premultiplied, sRGB-encoded.
fn encoded_color(c: Color) -> wgpu::Color {
    let a = f64::from(c.a()) / 255.;
    wgpu::Color {
        r: f64::from(c.r()) / 255. * a,
        g: f64::from(c.g()) / 255. * a,
        b: f64::from(c.b()) / 255. * a,
        a,
    }
}
fn linear_color(c: Color) -> wgpu::Color {
    let decode = |v: u8| {
        let v = f64::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let a = f64::from(c.a()) / 255.;
    wgpu::Color {
        r: decode(c.r()) * a,
        g: decode(c.g()) * a,
        b: decode(c.b()) * a,
        a,
    }
}
fn params(
    inverse: openapp_geo::Affine,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    mode: f32,
    opacity: f32,
    source_rect: Region,
    mask_rect: Region,
) -> [f32; 24] {
    let [a, b, c, d, e, f] = inverse.as_array();
    let rect = |r: Region| [r.x as f32, r.y as f32, r.width as f32, r.height as f32];
    let [sx, sy, sw, sh] = rect(source_rect);
    let [mx, my, mw, mh] = rect(mask_rect);
    [
        a,
        c,
        e,
        0.,
        b,
        d,
        f,
        0.,
        bounds.origin.x,
        bounds.origin.y,
        bounds.size.width,
        bounds.size.height,
        mode,
        opacity,
        0.,
        0.,
        sx,
        sy,
        sw,
        sh,
        mx,
        my,
        mw,
        mh,
    ]
}
/// The window region a recorded picture draws into: its trimmed cull rect,
/// rounded out by one pixel for edge sampling, clamped to the window, never
/// empty (a span that draws nothing visible still composes as one pixel).
fn content_region(picture: &skia_safe::Picture, extent: (u32, u32)) -> Region {
    let cull = picture.cull_rect();
    let finite = [cull.left, cull.top, cull.right, cull.bottom]
        .iter()
        .all(|v| v.is_finite());
    if !finite || cull.is_empty() {
        return Region {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
    }
    let x = (cull.left.floor() - 1.).max(0.) as u32;
    let y = (cull.top.floor() - 1.).max(0.) as u32;
    let right = ((cull.right.ceil() + 1.).max(0.) as u32).min(extent.0);
    let bottom = ((cull.bottom.ceil() + 1.).max(0.) as u32).min(extent.1);
    let x = x.min(extent.0.saturating_sub(1));
    let y = y.min(extent.1.saturating_sub(1));
    Region {
        x,
        y,
        width: right.saturating_sub(x).max(1),
        height: bottom.saturating_sub(y).max(1),
    }
}
fn bind(
    s: &Session,
    pipelines: &ScenePipelines,
    source: &wgpu::Texture,
    mask: &wgpu::Texture,
    values: [f32; 24],
    uniforms: &mut Uniforms,
) -> wgpu::BindGroup {
    let parameters = uniforms.write(&values);
    s.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ordered scene source"),
        layout: &pipelines.compose.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(
                    &source.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &mask.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&pipelines.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Buffer(parameters),
            },
        ],
    })
}
/// The pipelines every scene of a session shares: compiled once, cloned
/// (handles) into each scene and scratch bundle.
#[derive(Clone)]
pub(super) struct ScenePipelines {
    /// A span or viewport composed into a layer.
    pub(super) compose: wgpu::RenderPipeline,
    /// The scissored clear of the base layer.
    pub(super) solid: wgpu::RenderPipeline,
    /// The material shader's inputs.
    pub(super) effect_layout: wgpu::BindGroupLayout,
    /// The effect shader into an 8-bit group layer.
    pub(super) effect_to_layer: wgpu::RenderPipeline,
    /// The effect shader into the 16-bit float blur chain.
    pub(super) effect_to_linear: wgpu::RenderPipeline,
    /// The one linear sampler every viewport draw uses.
    pub(super) sampler: wgpu::Sampler,
}
impl ScenePipelines {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let scene = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ordered scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let compose = pipeline(
            device,
            &scene,
            "fullscreen",
            "compose",
            LAYER_FORMAT,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let solid = pipeline(device, &scene, "fullscreen", "solid", LAYER_FORMAT, None);
        let material = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("backdrop materials"),
            source: wgpu::ShaderSource::Wgsl(include_str!("material.wgsl").into()),
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let effect_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material inputs"),
            entries: &[
                texture(0),
                texture(1),
                texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(96),
                    },
                    count: None,
                },
            ],
        });
        let effect_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("effect"),
                bind_group_layouts: &[Some(&effect_layout)],
                immediate_size: 0,
            });
        let effect = |format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("effect"),
                layout: Some(&effect_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &material,
                    entry_point: Some("fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &material,
                    entry_point: Some("effect"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            compose,
            solid,
            effect_to_layer: effect(LAYER_FORMAT),
            effect_to_linear: effect(LINEAR_FORMAT),
            effect_layout,
            sampler,
        }
    }
}
/// One uniform buffer per scene: every bind group's parameters live in a slot
/// of it, written through the creation mapping (one allocation per scene, no
/// staging); the base-layer clear colour alone is rewritten per frame.
pub(super) struct Uniforms {
    buffer: wgpu::Buffer,
    slot: u64,
    next: u64,
    mapped: bool,
}
impl Uniforms {
    /// Every parameter block is six `vec4<f32>`.
    const SIZE: u64 = 96;
    fn new(device: &wgpu::Device, slots: u64) -> Self {
        let slot = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(256);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene parameters"),
            size: slot * slots.max(1),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        Self {
            buffer,
            slot,
            next: 0,
            mapped: true,
        }
    }
    /// Write one parameter block into the next slot; the binding to it.
    fn write(&mut self, values: &[f32]) -> wgpu::BufferBinding<'_> {
        let offset = self.next;
        self.next += self.slot;
        debug_assert!(
            offset + Self::SIZE <= self.buffer.size(),
            "scene arena sized by its plan"
        );
        debug_assert!(self.mapped, "slots are written before the arena is sealed");
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        self.buffer
            .slice(offset..offset + bytes.len() as u64)
            .get_mapped_range_mut()
            .expect("the arena is mapped at creation")
            .copy_from_slice(&bytes);
        wgpu::BufferBinding {
            buffer: &self.buffer,
            offset,
            size: wgpu::BufferSize::new(Self::SIZE),
        }
    }
    /// Seal the arena once every slot is written; the GPU may read it after.
    fn seal(&mut self) {
        if std::mem::take(&mut self.mapped) {
            self.buffer.unmap();
        }
    }
    /// Rewrite the block at `offset` (the per-frame clear colour).
    fn rewrite(&self, queue: &wgpu::Queue, offset: u64, values: &[f32]) {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_ne_bytes()).collect();
        queue.write_buffer(&self.buffer, offset, &bytes);
    }
}
/// What a scene needs from its scratch bundle; the memory follows the shape,
/// never the window area alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ScratchShape {
    /// Group layers including the base layer.
    depth: usize,
    /// Any group: the snapshot and the group pipeline.
    groups: bool,
    /// Any backdrop material: a retained frame (a filter's halo outside the
    /// output damage must not stay on screen) and the blur chain over `chain`,
    /// the union of the material regions expanded by their radii.
    chain: Option<Region>,
    /// The parent snapshot: the chain when the scene's only non-draw passes
    /// are backdrops (nothing else reads it), the window when a group ends.
    snapshot: Region,
}
impl ScratchShape {
    fn of(plan: &Plan<usize>, scene: &RecordedScene) -> Self {
        let mut chain: Option<Region> = None;
        for content in scene.contents() {
            if let Content::Material {
                material, output, ..
            } = content
            {
                let radius = (3. * material.blur_sigma() * scene.scale).ceil() as u32;
                let region = output.expand(radius, scene.extent);
                chain = Some(chain.map_or(region, |c| c.union(region)));
            }
        }
        let group_passes = plan
            .passes
            .iter()
            .any(|p| matches!(p, Pass::Begin { .. } | Pass::End));
        Self {
            depth: plan.max_isolated_depth() + 1,
            groups: plan.passes.iter().any(|p| !matches!(p, Pass::Draw { .. })),
            chain,
            snapshot: if group_passes {
                Region::full(scene.extent)
            } else {
                chain.unwrap_or_default()
            },
        }
    }
    fn filters(self) -> bool {
        self.chain.is_some()
    }
    /// The admission charge of this shape at `extent`.
    fn bytes(self, extent: (u32, u32)) -> u64 {
        let layers = self.depth as u64 + u64::from(self.filters());
        texture_bytes(extent, 4) * layers
            + if self.groups {
                texture_bytes((self.snapshot.width.max(1), self.snapshot.height.max(1)), 4)
            } else {
                0
            }
            + self.chain.map_or(0, |c| {
                2 * texture_bytes((c.width.max(1), c.height.max(1)), 8)
            })
    }
}
pub(super) struct Scratch {
    layers: Vec<wgpu::Texture>,
    materials: Option<Materials>,
    /// The composed frame kept apart from the base layer (filters only).
    retained: Option<wgpu::Texture>,
    extent: (u32, u32),
    shape: ScratchShape,
    allocation: Lease,
}
impl Scratch {
    pub(super) fn bytes(&self) -> u64 {
        self.allocation.bytes
    }
    fn new(s: &mut Session, extent: (u32, u32), shape: ScratchShape) -> Result<Self> {
        s.collect();
        if let Some(index) = s
            .scratch
            .iter()
            .position(|v| v.extent == extent && v.shape == shape)
        {
            s.scratch_hits += 1;
            return Ok(s.scratch.remove(index).unwrap());
        }
        let allocation = s.reserve(shape.bytes(extent))?;
        let pipelines = s.pipelines();
        Ok(Self {
            layers: (0..shape.depth)
                .map(|_| layer(&s.device, extent, "scene group"))
                .collect(),
            materials: shape
                .groups
                .then(|| Materials::new(&s.device, &pipelines, shape.snapshot, shape.chain)),
            retained: shape
                .filters()
                .then(|| layer(&s.device, extent, "retained final frame")),
            extent,
            shape,
            allocation,
        })
    }
    /// The texture the presented frame is read from.
    fn frame(&self) -> &wgpu::Texture {
        self.retained.as_ref().unwrap_or(&self.layers[0])
    }
}
fn copy_region(
    encoder: &mut wgpu::CommandEncoder,
    source: &wgpu::Texture,
    target: &wgpu::Texture,
    region: Region,
) {
    if region.empty() {
        return;
    }
    let origin = wgpu::Origin3d {
        x: region.x,
        y: region.y,
        z: 0,
    };
    let mut from = source.as_image_copy();
    from.origin = origin;
    let mut to = target.as_image_copy();
    to.origin = origin;
    encoder.copy_texture_to_texture(
        from,
        to,
        wgpu::Extent3d {
            width: region.width,
            height: region.height,
            depth_or_array_layers: 1,
        },
    );
}
/// All UI/mask resources in one immutable scene epoch; no provider owns these.
pub(super) struct SceneGpu {
    _ui: Vec<Rc<SharedUi>>,
    dependencies: Vec<Dependency>,
    epochs: Vec<(u64, u64)>,
    pub(super) segment_damage: Vec<Region>,
    initialized: Cell<bool>,
    clear_color: Cell<Option<Color>>,
    pub(super) work_pixels: Cell<u64>,
    pub(super) rasterized: u64,
    pub(super) cache_hits: u64,
    plan: Plan<usize>,
    bindings: Vec<wgpu::BindGroup>,
    group_bindings: Vec<wgpu::BindGroup>,
    scratch: Scratch,
    material_bindings: Vec<MaterialBindings>,
    pipeline: wgpu::RenderPipeline,
    /// The window region each draw can touch: a span's texture region, a
    /// viewport's output; a draw is scissored to it and skipped outside it.
    draw_regions: Vec<Region>,
    /// The scissored clear of the base layer when the frame is retained there:
    /// its pipeline, its slot in the arena, its bind group.
    fill: Option<(wgpu::RenderPipeline, u64, wgpu::BindGroup)>,
    /// Every bind group's parameters.
    uniforms: Uniforms,
    final_binding: wgpu::BindGroup,
}
impl SceneGpu {
    pub(super) fn into_scratch(self) -> Scratch {
        self.scratch
    }

    pub(super) fn new(
        s: &mut Session,
        scene: &RecordedScene,
        viewports: &mut ViewportStore,
        present: &wgpu::RenderPipeline,
    ) -> Result<Self> {
        let (graph, resources) = scene.graph(s.generation)?;
        let plan = super::super::plan(&graph, &resources)
            .map_err(|e| format!("invalid recorded scene: {e:?}"))?;
        for content in scene.contents() {
            if let Content::Material { material, .. } = content {
                let radius = (3. * material.blur_sigma() * scene.scale).ceil();
                if !radius.is_finite() || radius > 1024. {
                    return Err("material exceeds physical blur radius limit (1024)".into());
                }
            }
        }
        let regions: Vec<Region> = scene
            .contents()
            .map(|c| content_region(c.picture(), scene.extent))
            .collect();
        let shape = ScratchShape::of(&plan, scene);
        let bytes = regions
            .iter()
            .map(|r| texture_bytes((r.width, r.height), 4))
            .sum::<u64>()
            + shape.bytes(scene.extent);
        if bytes > BYTE_LIMIT {
            return Err("recorded scene exceeds 512 MiB GPU budget".into());
        }
        // Conservative transactional admission before external Skia writes.
        // Cache eviction can turn hits into misses, so reserve the all-cold case.
        let viewport_bytes = scene
            .contents()
            .filter_map(|c| {
                if let Content::Viewport { handle, size, .. } = c {
                    Some((handle.id(), texture_bytes(*size, 8)))
                } else {
                    None
                }
            })
            .fold(BTreeMap::new(), |mut m, (id, bytes)| {
                m.entry(id)
                    .and_modify(|v: &mut u64| *v = (*v).max(bytes))
                    .or_insert(bytes);
                m
            })
            .values()
            .sum::<u64>();
        s.admit(bytes + viewport_bytes)?;
        let scratch = Scratch::new(s, scene.extent, shape)?;
        viewports.ensure(s, scene)?;
        let before_rasters = s.raster_count;
        let before_hits = s.cache_hits;
        let pipelines = s.pipelines();
        let pipeline = pipelines.compose.clone();
        // One parameter slot per content, three per material, one per group
        // end, one for the base-layer clear.
        let materials_in_scene = scene
            .contents()
            .filter(|c| matches!(c, Content::Material { .. }))
            .count();
        let ends = plan
            .passes
            .iter()
            .filter(|p| matches!(p, Pass::End))
            .count();
        let mut uniforms = Uniforms::new(
            &s.device,
            (regions.len() + 3 * materials_in_scene + ends + 1) as u64,
        );
        let fill = scratch.retained.is_none().then(|| {
            let fill = pipelines.solid.clone();
            let parameters = uniforms.write(&[0.; 24]);
            let offset = parameters.offset;
            let binding = s.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("base layer clear"),
                layout: &fill.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(parameters),
                }],
            });
            (fill, offset, binding)
        });
        let rect =
            openapp_geo::space::Rect::new(0., 0., scene.extent.0 as f32, scene.extent.1 as f32);
        let mut ui = Vec::new();
        let mut segment_damage = Vec::new();
        let mut bindings = Vec::new();
        let mut draw_regions = Vec::new();
        let keyed: Vec<_> = scene
            .contents_with_ids()
            .zip(&regions)
            .map(|((id, content), region)| (id, content.picture(), *region))
            .collect();
        let targets = s.cached_uis(&keyed)?;
        for ((content, region), (target, rasterized)) in scene.contents().zip(&regions).zip(targets)
        {
            let region = *region;
            segment_damage.push(if rasterized {
                region
            } else {
                Region::default()
            });
            let binding = match content {
                Content::Picture(_) | Content::Material { .. } => {
                    draw_regions.push(region);
                    bind(
                        s,
                        &pipelines,
                        &target.texture,
                        &target.texture,
                        params(openapp_geo::Affine::IDENTITY, rect, 0., 1., region, region),
                        &mut uniforms,
                    )
                }
                Content::Viewport {
                    handle,
                    inverse,
                    bounds,
                    output,
                    ..
                } => {
                    draw_regions.push(output.intersect(region));
                    bind(
                        s,
                        &pipelines,
                        &viewports.entries[&handle.id()].texture,
                        &target.texture,
                        params(
                            *inverse,
                            *bounds,
                            1.,
                            1.,
                            Region::full(scene.extent),
                            region,
                        ),
                        &mut uniforms,
                    )
                }
            };
            ui.push(target);
            bindings.push(binding);
        }
        let layers = &scratch.layers;
        let materials = scratch.materials.as_ref();
        let material_inputs: Vec<_> = scene
            .contents()
            .enumerate()
            .filter_map(|(i, c)| {
                if let Content::Material { material, .. } = c {
                    Some((i, *material))
                } else {
                    None
                }
            })
            .collect();
        let mut material_bindings = Vec::new();
        let mut material_index = 0;
        let mut group_bindings = Vec::new();
        let mut dependencies = Vec::new();
        let contents: Vec<_> = scene.contents().collect();
        let filter = |index: usize| {
            if let Content::Material {
                material, output, ..
            } = contents[index]
            {
                Filter {
                    output: *output,
                    radius: (3. * material.blur_sigma() * scene.scale).ceil() as u32,
                }
            } else {
                unreachable!()
            }
        };
        let mut stack = Vec::new();
        for pass in &plan.passes {
            match pass {
                Pass::Begin { opacity, backdrop } => {
                    let mask = if backdrop.is_some() {
                        let (index, material) = material_inputs[material_index];
                        material_index += 1;
                        material_bindings.push(
                            materials.ok_or("group without scratch")?.material(
                                s,
                                (&ui[index].texture, regions[index]),
                                material,
                                scene.scale,
                                true,
                                &mut uniforms,
                            )?,
                        );
                        Some(index)
                    } else {
                        None
                    };
                    dependencies.push(Dependency::Begin {
                        opacity: *opacity,
                        material: mask.map(filter),
                    });
                    stack.push((*opacity, mask));
                }
                Pass::Backdrop(_) => {
                    let (index, material) = material_inputs[material_index];
                    material_index += 1;
                    dependencies.push(Dependency::Material(filter(index)));
                    material_bindings.push(materials.ok_or("material without scratch")?.material(
                        s,
                        (&ui[index].texture, regions[index]),
                        material,
                        scene.scale,
                        false,
                        &mut uniforms,
                    )?);
                }
                Pass::End => {
                    dependencies.push(Dependency::End);
                    let depth = stack.len();
                    let (opacity, mask) = stack.pop().ok_or("invalid group stack")?;
                    group_bindings.push(materials.ok_or("group without scratch")?.group(
                        s,
                        &layers[depth],
                        mask.map(|i| (&ui[i].texture, regions[i])),
                        opacity,
                        &mut uniforms,
                    ));
                }
                Pass::Draw { resource, .. } => {
                    if let Content::Viewport { handle, output, .. } = contents[*resource] {
                        dependencies.push(Dependency::Viewport {
                            id: handle.id(),
                            output: *output,
                        });
                    }
                }
            }
        }
        let final_binding = binding(&s.device, present, scratch.frame());
        Ok(Self {
            segment_damage,
            epochs: ui
                .iter()
                .map(|target| (target.content_id, target.epoch))
                .collect(),
            _ui: ui,
            dependencies,
            initialized: Cell::new(false),
            clear_color: Cell::new(None),
            work_pixels: Cell::new(0),
            rasterized: s.raster_count - before_rasters,
            cache_hits: s.cache_hits - before_hits,
            plan,
            bindings,
            group_bindings,
            scratch,
            material_bindings,
            pipeline,
            draw_regions,
            fill,
            uniforms: {
                uniforms.seal();
                uniforms
            },
            final_binding,
        })
    }
    pub(super) fn encode(
        &self,
        s: &Session,
        viewports: &mut ViewportStore,
        encoder: &mut wgpu::CommandEncoder,
        clear_color: Color,
        timestamp_start: &mut Option<&wgpu::QuerySet>,
    ) -> Result<u64> {
        debug_assert!(self
            .epochs
            .iter()
            .zip(&self._ui)
            .all(|((id, epoch), target)| *id == target.content_id && *epoch == target.epoch));
        if self.plan.device_generation() != s.generation {
            return Err("stale scene device generation".into());
        }
        let changed = viewports.render(s, encoder);
        let size = self.scratch.extent;
        let dirty = if !self.initialized.get() || self.clear_color.get() != Some(clear_color) {
            damage::Damage {
                output: Region::full(size),
                work: Region::full(size),
            }
        } else {
            damage::propagate(&self.dependencies, &changed, size)
        };
        self.work_pixels.set(dirty.work.area());
        if dirty.output.empty() {
            return Ok(changed.len() as u64);
        }
        let region = dirty.work;
        match &self.fill {
            // The base layer IS the retained frame: clear only the damaged region.
            Some((fill, offset, binding)) => {
                let color = encoded_color(clear_color);
                let values = [
                    color.r as f32,
                    color.g as f32,
                    color.b as f32,
                    color.a as f32,
                ];
                self.uniforms.rewrite(&s.queue, *offset, &values);
                let view = self.scratch.layers[0].create_view(&Default::default());
                let attachments = [Some(attachment(&view, wgpu::LoadOp::Load))];
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &attachments,
                    ..Default::default()
                });
                pass.set_pipeline(fill);
                pass.set_scissor_rect(region.x, region.y, region.width, region.height);
                pass.set_bind_group(0, binding, &[]);
                pass.draw(0..3, 0..1);
            }
            None => clear(
                encoder,
                &self.scratch.layers[0].create_view(&Default::default()),
                encoded_color(clear_color),
            ),
        }
        let mut depth = 0;
        let mut group = 0;
        let mut material = 0;
        let materials = self.scratch.materials.as_ref();
        for pass in &self.plan.passes {
            match pass {
                Pass::Begin { backdrop, .. } => {
                    depth += 1;
                    clear(
                        encoder,
                        &self.scratch.layers[depth].create_view(&Default::default()),
                        wgpu::Color::TRANSPARENT,
                    );
                    if backdrop.is_some() {
                        if let Some(materials) = materials {
                            materials.apply(
                                encoder,
                                &self.scratch.layers[depth - 1],
                                &self.scratch.layers[depth],
                                &self.material_bindings[material],
                                region,
                            );
                        }
                        material += 1;
                    }
                }
                Pass::Backdrop(_) => {
                    if let Some(materials) = materials {
                        materials.apply(
                            encoder,
                            &self.scratch.layers[depth],
                            &self.scratch.layers[depth],
                            &self.material_bindings[material],
                            region,
                        );
                    }
                    material += 1;
                }
                Pass::Draw { resource, .. } => {
                    let touched = region.intersect(self.draw_regions[*resource]);
                    if touched.empty() {
                        continue;
                    }
                    self.draw(
                        encoder,
                        depth,
                        &self.bindings[*resource],
                        touched,
                        timestamp_start.take(),
                    )
                }
                Pass::End => {
                    depth -= 1;
                    if let Some(materials) = materials {
                        materials.end_group(
                            encoder,
                            &self.scratch.layers[depth],
                            &self.group_bindings[group],
                            region,
                        );
                    }
                    group += 1;
                }
            }
        }
        if let Some(retained) = &self.scratch.retained {
            copy_region(encoder, &self.scratch.layers[0], retained, dirty.output);
        }
        self.initialized.set(true);
        self.clear_color.set(Some(clear_color));
        Ok(changed.len() as u64)
    }
    fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        depth: usize,
        binding: &wgpu::BindGroup,
        region: Region,
        timestamp_start: Option<&wgpu::QuerySet>,
    ) {
        let view = self.scratch.layers[depth].create_view(&Default::default());
        let attachments = [Some(attachment(&view, wgpu::LoadOp::Load))];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &attachments,
            timestamp_writes: timestamp_start.map(|query_set| wgpu::RenderPassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_scissor_rect(region.x, region.y, region.width, region.height);
        pass.set_bind_group(0, binding, &[]);
        pass.draw(0..3, 0..1);
    }
    pub(super) fn pixels(&self, s: &Session) -> Result<Vec<u8>> {
        let size = self.scratch.frame().size();
        let texture = texture(
            &s.device,
            size,
            wgpu::TextureFormat::Rgba8Unorm,
            "scene diagnostic output",
            wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        );
        let shader = s.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene diagnostic encode"),
            source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
        });
        let pipeline = pipeline(
            &s.device,
            &shader,
            "fullscreen",
            "present",
            wgpu::TextureFormat::Rgba8Unorm,
            None,
        );
        let binding = binding(&s.device, &pipeline, self.scratch.frame());
        let stride = (size.width * 4).div_ceil(256) * 256;
        let buffer = s.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("diagnostic-only readback"),
            size: u64::from(stride) * u64::from(size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = s.device.create_command_encoder(&Default::default());
        {
            let view = texture.create_view(&Default::default());
            let attachments = [Some(attachment(
                &view,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            ))];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &attachments,
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &binding, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(size.height),
                },
            },
            size,
        );
        s.submit(encoder);
        let (send, recv) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        s.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(5)),
            })
            .map_err(|e| e.to_string())?;
        recv.recv_timeout(Duration::from_secs(1))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        Ok(mapped
            .chunks(stride as usize)
            .flat_map(|row| row[..size.width as usize * 4].iter().copied())
            .collect())
    }
    pub(super) fn dump_if_requested(&self, s: &Session) -> Result<()> {
        if openapp_env::frame_dump_policy().is_none() {
            return Ok(());
        }
        let bytes = self.pixels(s)?;
        let texture = &self.scratch.layers[0];
        let info = skia_safe::ImageInfo::new(
            (texture.width() as i32, texture.height() as i32),
            ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            ColorSpace::new_srgb(),
        );
        let mut raster = skia_safe::surfaces::raster(&info, None, None)
            .ok_or("diagnostic raster allocation failed")?;
        if !raster
            .canvas()
            .write_pixels(&info, &bytes, texture.width() as usize * 4, (0, 0))
        {
            return Err("diagnostic raster write failed".into());
        }
        crate::skia::painter::dump_frame_if_env(&mut raster);
        Ok(())
    }
    pub(super) fn present(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        pipeline: &wgpu::RenderPipeline,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let attachments = [Some(attachment(
            view,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        ))];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &attachments,
            timestamp_writes,
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.final_binding, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(all(
    test,
    any(target_os = "macos", windows, feature = "__vulkan-test-support")
))]
mod material_tests {
    use super::*;

    use crate::__private::{begin_composition, compositor::*};
    use crate::{BackdropMaterial, CompositionIsolation, Paint, Painter};
    use openapp_geo::space::Rect;

    #[test]
    fn animated_viewport_updates_material_without_ui_replay_and_isolation_starts_transparent() {
        use std::{cell::Cell, rc::Rc};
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
        let mut session = Session::new().unwrap();
        let shader = session
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("test encode"),
                source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
            });
        let present = pipeline(
            &session.device,
            &shader,
            "fullscreen",
            "present",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            None,
        );
        let color = Rc::new(Cell::new(Color::rgb(255, 0, 0)));
        let viewport = Viewport::new(Producer(color.clone()), Color::rgb(0, 0, 0));
        // Logical sigma is multiplied by window scale, not by the later node
        // transform. A clip limits output while samples still see all earlier ink.
        let mut recorder = SceneRecorder::new((64, 64), 2.).unwrap();
        draw_viewport(&mut recorder, &viewport, Rect::new(0., 0., 32., 32.));
        recorder.save();
        recorder.clip_rect(Rect::new(8., 8., 16., 16.));
        begin_composition(
            &mut recorder,
            Rect::new(0., 0., 32., 32.),
            0.,
            BackdropMaterial::new(2., 0., Color::rgba(0, 0, 0, 0), Color::rgb(1, 2, 3)),
            None,
            false,
        );
        recorder.fill_rect(
            Rect::new(12., 12., 3., 3.),
            &Paint::Solid(Color::rgb(0, 255, 0)),
        );
        recorder.restore();
        // This independent transparent scope cannot sample the viewport outside it.
        recorder.push_layer(0.5);
        begin_composition(
            &mut recorder,
            Rect::new(0., 0., 4., 4.),
            0.,
            BackdropMaterial::new(2., 1., Color::rgba(0, 0, 0, 0), Color::rgb(1, 2, 3)),
            Some(0.5),
            false,
        );
        recorder.pop_layer();
        recorder.pop_layer();
        let scene = recorder.finish().unwrap();
        let mut viewports = ViewportStore::default();
        let gpu = SceneGpu::new(&mut session, &scene, &mut viewports, &present).unwrap();
        session.flush_skia();
        let mut previous = None;
        for next in [
            Color::rgb(255, 0, 0),
            Color::rgb(0, 0, 255),
            Color::rgb(255, 0, 0),
        ] {
            color.set(next);
            viewport.request_frame();
            let mut encoder = session.device.create_command_encoder(&Default::default());
            assert_eq!(
                gpu.encode(
                    &session,
                    &mut viewports,
                    &mut encoder,
                    Color::rgba(0, 0, 0, 0),
                    &mut None,
                )
                .unwrap(),
                1
            );
            session.submit(encoder);
            let bytes = gpu.pixels(&session).unwrap();
            let pixel = |x: usize, y: usize| &bytes[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
            assert_eq!(
                pixel(26, 26),
                &[0, 255, 0, 255],
                "foreground must remain sharp"
            );
            assert_eq!(
                pixel(4, 4),
                &[next.r(), next.g(), next.b(), 255],
                "empty isolated material must not alter parent"
            );
            let filtered = pixel(36, 36);
            assert!(
                filtered[0].abs_diff(filtered[1]) <= 1 && filtered[1].abs_diff(filtered[2]) <= 1,
                "saturation zero is gray"
            );
            if let Some(previous) = previous {
                assert_ne!(filtered[0], previous, "material must update with cached UI");
            }
            previous = Some(filtered[0]);
        }
    }
    #[test]
    fn gpu_material_matches_reference_with_masks_groups_and_zero_alpha() {
        let mut session = Session::new().unwrap();
        let shader = session
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("test encode"),
                source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
            });
        let present = pipeline(
            &session.device,
            &shader,
            "fullscreen",
            "present",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            None,
        );
        for opacity in [None, Some(1.), Some(0.5), Some(0.)] {
            for sigma in [0., 2., 5.] {
                let material = BackdropMaterial::new(
                    sigma,
                    0.4,
                    Color::rgba(40, 180, 20, 40),
                    Color::rgb(20, 30, 40),
                );
                let mut recorder = SceneRecorder::new((48, 32), 1.).unwrap();
                recorder.fill_rect(
                    Rect::new(0., 0., 24., 32.),
                    &Paint::Solid(Color::rgb(255, 0, 0)),
                );
                recorder.fill_rect(
                    Rect::new(24., 0., 24., 32.),
                    &Paint::Solid(Color::rgb(0, 0, 255)),
                );
                begin_composition(
                    &mut recorder,
                    Rect::new(20., 6., 16., 20.),
                    4.,
                    material,
                    opacity,
                    false,
                );
                recorder.fill_rect(
                    Rect::new(24., 12., 6., 6.),
                    &Paint::Solid(Color::rgb(0, 255, 0)),
                );
                if opacity.is_some() {
                    recorder.pop_layer();
                }
                let recording = recorder.finish().unwrap();
                let mut viewports = ViewportStore::default();
                let gpu =
                    SceneGpu::new(&mut session, &recording, &mut viewports, &present).unwrap();
                session.flush_skia();
                let mut encoder = session.device.create_command_encoder(&Default::default());
                gpu.encode(
                    &session,
                    &mut viewports,
                    &mut encoder,
                    Color::rgba(0, 0, 0, 0),
                    &mut None,
                )
                .unwrap();
                session.submit(encoder);
                let actual = gpu.pixels(&session).unwrap();
                let id = |slot| NodeId {
                    slot,
                    generation: 0,
                };
                let resource = |slot| ResourceId {
                    slot,
                    generation: 0,
                    device_generation: session.generation,
                };
                let mut resources = Resources::new();
                for (slot, color) in [
                    (1, Color::rgb(255, 0, 0)),
                    (2, Color::rgb(0, 0, 255)),
                    (3, Color::rgb(0, 255, 0)),
                ] {
                    resources.insert(resource(slot), Raster::solid(1, 1, color).unwrap());
                }
                let mut mat = Node::new(
                    id(3),
                    Shape {
                        bounds: openapp_geo::space::Rect::new(20., 6., 16., 20.),
                        radius: 4.,
                    },
                    NodeKind::Group(vec![id(4)]),
                );
                mat.material = material;
                mat.opacity = opacity.unwrap_or(1.);
                if opacity.is_some() {
                    mat.isolation = CompositionIsolation::Isolate;
                }
                let scene = Scene {
                    width: 48,
                    height: 32,
                    scale: 1.,
                    device_generation: session.generation,
                    roots: vec![id(1), id(2), id(3)],
                    nodes: vec![
                        Node::new(
                            id(1),
                            Shape::rect(0., 0., 24., 32.),
                            NodeKind::Segment(resource(1)),
                        ),
                        Node::new(
                            id(2),
                            Shape::rect(24., 0., 24., 32.),
                            NodeKind::Segment(resource(2)),
                        ),
                        mat,
                        Node::new(
                            id(4),
                            Shape::rect(24., 12., 6., 6.),
                            NodeKind::Segment(resource(3)),
                        ),
                    ],
                };
                let reference = execute(
                    &plan(&scene, &resources).unwrap(),
                    ReferenceOptions::default(),
                )
                .unwrap();
                // The presented frame holds premultiplied sRGB-encoded values
                // (Skia's convention); Frame::rgba8 instead exports straight RGB.
                let mut expected = Vec::new();
                for y in 0..32 {
                    for x in 0..48 {
                        let pixel = reference.pixel(x, y).unwrap();
                        for value in super::super::super::color::to_encoded_premul(pixel) {
                            expected.push((value.clamp(0., 1.) * 255.).round() as u8);
                        }
                    }
                }
                for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
                    assert!(
                        a.abs_diff(e) <= 3,
                        "sigma={sigma}, opacity={opacity:?} at ({}, {}) channel {}: {a} != {e}",
                        i / 4 % 48,
                        i / 4 / 48,
                        i % 4
                    );
                }
            }
        }
    }
}

#[cfg(all(
    test,
    any(
        target_os = "macos",
        windows,
        feature = "__vulkan-test-support",
        feature = "__graphite-test-support"
    )
))]
#[path = "retention_tests.rs"]
mod retention_tests;

#[cfg(all(
    test,
    any(target_os = "macos", windows, feature = "__vulkan-test-support")
))]
#[path = "adversarial_tests.rs"]
mod adversarial_tests;

#[cfg(all(
    test,
    any(target_os = "macos", windows, feature = "__vulkan-test-support")
))]
#[path = "randomized_scene_tests.rs"]
mod randomized_scene_tests;

#[cfg(all(
    test,
    any(target_os = "macos", windows, feature = "__vulkan-test-support")
))]
#[path = "content_pixels.rs"]
mod content_pixels;

#[cfg(all(
    test,
    any(target_os = "macos", windows, feature = "__vulkan-test-support")
))]
#[path = "capacity_tests.rs"]
mod capacity_tests;

#[cfg(all(
    test,
    any(target_os = "macos", windows, feature = "__vulkan-test-support")
))]
#[path = "fault_tests.rs"]
mod fault_tests;
