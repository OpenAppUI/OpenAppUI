//! Dawn's `ExpandResolveTexture` load operation, on `wgpu`.
//!
//! With `TransientAttachments`, Skia gives its MSAA attachments no backing memory, so their
//! contents cannot outlive a render pass. When a pass must keep what its resolve target already
//! holds, Skia begins it with the load operation `ExpandResolveTexture` (`DawnLoadResolveTexture`):
//! the MSAA attachment starts out with the resolve target's pixels, one value for all samples of a
//! pixel, and the pass resolves into the target at its end (`FEATURES.md`).
//!
//! `wgpu` has no such load operation, and it forbids reading a texture in a pass that resolves
//! into it. The shim therefore copies the resolve target into a scratch texture before the pass,
//! begins the pass with a clearing load, which a transient attachment allows, and draws the
//! scratch texture into every sample of the MSAA attachment before Skia's first command. Dawn
//! expands the same way on backends without a native counterpart: a draw at the start of the pass.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::wgpu;

/// The resolve targets that a device keeps scratch copies for. A frame typically loads one or two
/// targets of the same size, so the oldest copy goes when a new size or format exceeds this.
const MAX_SCRATCH_TEXTURES: usize = 4;

const SHADER: &str = r"
@group(0) @binding(0) var source: texture_2d<f32>;

// A triangle that covers the whole attachment.
@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

// Runs once per pixel, so that every sample of the pixel gets the resolve target's value.
@fragment
fn fragment_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    return textureLoad(source, vec2i(position.xy), 0);
}
";

/// The pipeline state that the expanding draw shares with the pass it runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineKey {
    color_format: wgpu::TextureFormat,
    sample_count: u32,
    depth_stencil_format: Option<wgpu::TextureFormat>,
}

/// A copy of a resolve target, and the bind group that reads it.
#[derive(Debug)]
struct Scratch {
    format: wgpu::TextureFormat,
    size: wgpu::Extent3d,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// What the expansion of one resolve target needs, from the copy to the draw.
#[derive(Debug)]
pub struct Expansion {
    bind_group: wgpu::BindGroup,
}

/// The resolve target of a pass that loads it, as the shim's texture view describes it.
#[derive(Debug, Clone, Copy)]
pub struct ResolveTarget<'a> {
    pub texture: &'a wgpu::Texture,
    pub format: wgpu::TextureFormat,
    pub mip_level: u32,
    pub array_layer: u32,
}

/// The expanding draws of one device: a shader, its pipelines, and scratch copies of resolve
/// targets. Every command encoder of the device shares it.
#[derive(Debug)]
pub struct ExpandResolve {
    device: wgpu::Device,
    /// Created on the first expansion, so that devices that never load an MSAA attachment from
    /// its resolve target pay nothing.
    shared: OnceLock<Shared>,
    pipelines: Mutex<HashMap<PipelineKey, wgpu::RenderPipeline>>,
    /// Least recently used first.
    scratch: Mutex<Vec<Scratch>>,
}

#[derive(Debug)]
struct Shared {
    module: wgpu::ShaderModule,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
}

impl ExpandResolve {
    pub fn new(device: wgpu::Device) -> Self {
        Self {
            device,
            shared: OnceLock::new(),
            pipelines: Mutex::default(),
            scratch: Mutex::default(),
        }
    }

    fn shared(&self) -> &Shared {
        self.shared.get_or_init(|| {
            let module = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("skia-wgpu expand resolve"),
                    source: wgpu::ShaderSource::Wgsl(SHADER.into()),
                });
            let bind_group_layout =
                self.device
                    .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("skia-wgpu expand resolve"),
                        entries: &[wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            // `textureLoad` needs no filtering, so any float format works.
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        }],
                    });
            let pipeline_layout =
                self.device
                    .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("skia-wgpu expand resolve"),
                        bind_group_layouts: &[Some(&bind_group_layout)],
                        immediate_size: 0,
                    });
            Shared {
                module,
                bind_group_layout,
                pipeline_layout,
            }
        })
    }

    /// Copies the resolve target into a scratch texture, in `encoder` before the pass begins.
    ///
    /// The target needs `COPY_SRC`. The shim adds that usage to every single-sampled color
    /// texture that Skia creates as a render attachment, and `skia-safe` asks it of the textures
    /// that an application wraps as surfaces.
    pub fn copy(&self, encoder: &mut wgpu::CommandEncoder, target: ResolveTarget<'_>) -> Expansion {
        let size = wgpu::Extent3d {
            depth_or_array_layers: 1,
            ..target
                .texture
                .size()
                .mip_level_size(target.mip_level, target.texture.dimension())
        };
        let bind_group = self.scratch(target.format, size, |scratch| {
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: target.texture,
                    mip_level: target.mip_level,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: target.array_layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                scratch.as_image_copy(),
                size,
            );
        });
        Expansion { bind_group }
    }

    /// Finds or creates the scratch texture of `format` and `size`, runs `fill` with it, and
    /// returns the bind group that reads it.
    fn scratch(
        &self,
        format: wgpu::TextureFormat,
        size: wgpu::Extent3d,
        fill: impl FnOnce(&wgpu::Texture),
    ) -> wgpu::BindGroup {
        let mut scratch = self.scratch.lock().unwrap();
        let index = match scratch
            .iter()
            .position(|s| s.format == format && s.size == size)
        {
            Some(index) => index,
            None => {
                if scratch.len() == MAX_SCRATCH_TEXTURES {
                    scratch.remove(0);
                }
                // The copy's destination may differ from the target in its sRGB suffix only, so
                // the format of the target's view also reads the copy as the pass writes it.
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("skia-wgpu expand resolve"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("skia-wgpu expand resolve"),
                    layout: &self.shared().bind_group_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    }],
                });
                scratch.push(Scratch {
                    format,
                    size,
                    texture,
                    bind_group,
                });
                scratch.len() - 1
            }
        };
        let entry = scratch.remove(index);
        fill(&entry.texture);
        let bind_group = entry.bind_group.clone();
        scratch.push(entry);
        bind_group
    }

    /// Draws the copy into every sample of the pass's MSAA attachment. Runs first in the pass, so
    /// the pass state that Skia sets afterwards is all its own.
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        expansion: &Expansion,
        color_format: wgpu::TextureFormat,
        sample_count: u32,
        depth_stencil_format: Option<wgpu::TextureFormat>,
    ) {
        let key = PipelineKey {
            color_format,
            sample_count,
            depth_stencil_format,
        };
        let pipeline = self
            .pipelines
            .lock()
            .unwrap()
            .entry(key)
            .or_insert_with(|| self.pipeline(key))
            .clone();
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, Some(&expansion.bind_group), &[]);
        pass.draw(0..3, 0..1);
    }

    fn pipeline(&self, key: PipelineKey) -> wgpu::RenderPipeline {
        let shared = self.shared();
        // A pipeline must match every attachment of its pass. The draw leaves depth and stencil
        // untouched, which Skia cleared or loaded with the pass.
        let depth_stencil = key.depth_stencil_format.map(|format| {
            let depth = format.has_depth_aspect();
            wgpu::DepthStencilState {
                format,
                depth_write_enabled: depth.then_some(false),
                depth_compare: depth.then_some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }
        });
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("skia-wgpu expand resolve"),
                layout: Some(&shared.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shared.module,
                    entry_point: Some("vertex_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil,
                multisample: wgpu::MultisampleState {
                    count: key.sample_count,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shared.module,
                    entry_point: Some("fragment_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: key.color_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use skia_bindings as sb;

    use super::super::api::{BackendHandles, TextureHandle};
    use super::super::encoder::{
        wgpuCommandEncoderBeginRenderPass, wgpuCommandEncoderFinish, wgpuCommandEncoderRelease,
        wgpuDeviceCreateCommandEncoder, wgpuRenderPassEncoderEnd, wgpuRenderPassEncoderRelease,
    };
    use super::super::queue::wgpuQueueSubmit;
    use super::super::texture::{wgpuTextureCreateView, wgpuTextureViewRelease};
    use super::super::{testing, wgpu};

    const SIZE: u32 = 16;
    const TOP: [u8; 4] = [255, 0, 0, 255];
    const BOTTOM: [u8; 4] = [0, 0, 255, 128];

    /// A pass that begins with `ExpandResolveTexture` and draws nothing resolves the target's own
    /// pixels back into it. The target's halves differ, so a flipped or offset expansion fails.
    #[test]
    fn expanding_a_transient_attachment_keeps_the_resolve_target() {
        expand_and_check(None);
    }

    /// Skia's MSAA passes also have a transient depth-stencil attachment, which the expanding
    /// pipeline must match.
    #[test]
    fn expanding_works_with_a_depth_stencil_attachment() {
        expand_and_check(Some(wgpu::TextureFormat::Depth24PlusStencil8));
    }

    fn expand_and_check(depth_stencil_format: Option<wgpu::TextureFormat>) {
        let Some((device, queue)) = testing::device() else {
            return;
        };
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let handles = BackendHandles::new(&device, &queue);
        let texture = |format, sample_count, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let transient =
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        let target = texture(
            wgpu::TextureFormat::Rgba8Unorm,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
        );
        let msaa = texture(wgpu::TextureFormat::Rgba8Unorm, 4, transient);
        let depth_stencil = depth_stencil_format.map(|format| texture(format, 4, transient));

        let mut pixels = Vec::new();
        for y in 0..SIZE {
            for _ in 0..SIZE {
                pixels.extend_from_slice(if y < SIZE / 2 { &TOP } else { &BOTTOM });
            }
        }
        queue.write_texture(
            target.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: None,
            },
            target.size(),
        );

        let target_handle = TextureHandle::new(&target).unwrap();
        let msaa_handle = TextureHandle::new(&msaa).unwrap();
        let depth_stencil_handle = depth_stencil
            .as_ref()
            .map(|t| TextureHandle::new(t).unwrap());
        unsafe {
            let target_view = wgpuTextureCreateView(target_handle.handle(), ptr::null());
            let msaa_view = wgpuTextureCreateView(msaa_handle.handle(), ptr::null());
            let depth_stencil_view = depth_stencil_handle
                .as_ref()
                .map(|h| wgpuTextureCreateView(h.handle(), ptr::null()));

            let color = sb::WGPURenderPassColorAttachment {
                nextInChain: ptr::null_mut(),
                view: msaa_view,
                depthSlice: sb::WGPU_DEPTH_SLICE_UNDEFINED,
                resolveTarget: target_view,
                loadOp: sb::WGPULoadOp::WGPULoadOp_ExpandResolveTexture,
                storeOp: sb::WGPUStoreOp::WGPUStoreOp_Discard,
                clearValue: std::mem::zeroed(),
            };
            let depth_stencil_attachment = depth_stencil_view.map(|view| {
                let mut a: sb::WGPURenderPassDepthStencilAttachment = std::mem::zeroed();
                a.view = view;
                a.depthLoadOp = sb::WGPULoadOp::WGPULoadOp_Clear;
                a.depthStoreOp = sb::WGPUStoreOp::WGPUStoreOp_Discard;
                a.depthClearValue = 1.0;
                a.stencilLoadOp = sb::WGPULoadOp::WGPULoadOp_Clear;
                a.stencilStoreOp = sb::WGPUStoreOp::WGPUStoreOp_Discard;
                a
            });
            let mut descriptor: sb::WGPURenderPassDescriptor = std::mem::zeroed();
            descriptor.colorAttachmentCount = 1;
            descriptor.colorAttachments = &color;
            descriptor.depthStencilAttachment = depth_stencil_attachment
                .as_ref()
                .map_or(ptr::null(), |a| a as *const _);

            let encoder = wgpuDeviceCreateCommandEncoder(handles.device(), ptr::null());
            let pass = wgpuCommandEncoderBeginRenderPass(encoder, &descriptor);
            wgpuRenderPassEncoderEnd(pass);
            wgpuRenderPassEncoderRelease(pass);
            let commands = wgpuCommandEncoderFinish(encoder, ptr::null());
            wgpuCommandEncoderRelease(encoder);
            wgpuQueueSubmit(handles.queue(), 1, &commands);
            super::super::encoder::wgpuCommandBufferRelease(commands);
            wgpuTextureViewRelease(target_view);
            wgpuTextureViewRelease(msaa_view);
            if let Some(view) = depth_stencil_view {
                wgpuTextureViewRelease(view);
            }
        }

        assert!(
            super::super::future::block_on(errors.pop()).is_none(),
            "the expansion raised a validation error"
        );
        let resolved = read(&device, &queue, &target);
        assert_eq!(&resolved[..4], &TOP, "the top half changed");
        let last = resolved.len() - 4;
        assert_eq!(&resolved[last..], &BOTTOM, "the bottom half changed");
        assert_eq!(resolved, pixels, "the resolve target changed");
    }

    fn read(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<u8> {
        // 16 pixels of RGBA8 make 64-byte rows; copies need 256-byte rows.
        let row = 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * SIZE),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .unwrap();
        let mapped = buffer.get_mapped_range(..).unwrap();
        (0..SIZE)
            .flat_map(|y| {
                let start = (y * row) as usize;
                mapped[start..start + (SIZE * 4) as usize].to_vec()
            })
            .collect()
    }
}
