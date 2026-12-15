//! Full recomputation of bounded material filters, on the compositor queue.
use super::*;
use crate::BackdropMaterial;
/// Group and material resources, allocated only for a scene that has groups;
/// the blur chain only for a scene that filters.
pub(super) struct Materials {
    layout: wgpu::BindGroupLayout,
    /// The effect shader into an 8-bit sRGB group layer.
    to_layer: wgpu::RenderPipeline,
    /// The effect shader into the 16-bit float blur chain (filters only).
    to_linear: Option<wgpu::RenderPipeline>,
    /// The parent's pixels under the damaged region, 8-bit sRGB like the
    /// layers, covering `snapshot_region`.
    snapshot: wgpu::Texture,
    snapshot_region: Region,
    /// Horizontal and vertical blur targets (filters only), the size of
    /// `chain`: the union of the material regions expanded by their radii.
    blur: Option<(wgpu::Texture, wgpu::Texture)>,
    chain: Region,
}
pub(super) struct MaterialBindings {
    horizontal: wgpu::BindGroup,
    vertical: wgpu::BindGroup,
    apply: wgpu::BindGroup,
}
impl Materials {
    pub(super) fn new(
        device: &wgpu::Device,
        pipelines: &ScenePipelines,
        snapshot_region: Region,
        chain: Option<Region>,
    ) -> Self {
        let filters = chain.is_some();
        let chain = chain.unwrap_or_default();
        Self {
            to_layer: pipelines.effect_to_layer.clone(),
            to_linear: filters.then(|| pipelines.effect_to_linear.clone()),
            layout: pipelines.effect_layout.clone(),
            snapshot: layer(
                device,
                (snapshot_region.width.max(1), snapshot_region.height.max(1)),
                "material backdrop snapshot",
            ),
            snapshot_region,
            blur: filters.then(|| {
                let size = (chain.width.max(1), chain.height.max(1));
                (
                    output(device, size, "material horizontal blur"),
                    output(device, size, "material vertical blur"),
                )
            }),
            chain,
        }
    }
    fn rect(region: Region) -> [f32; 4] {
        [
            region.x as f32,
            region.y as f32,
            region.width as f32,
            region.height as f32,
        ]
    }
    fn bind(
        &self,
        s: &Session,
        source: &wgpu::Texture,
        parent: &wgpu::Texture,
        mask: (&wgpu::Texture, Region),
        values: [f32; 12],
        uniforms: &mut Uniforms,
    ) -> wgpu::BindGroup {
        let (mask, mask_rect) = mask;
        let values: Vec<f32> = values
            .into_iter()
            .chain(Self::rect(mask_rect))
            .chain(Self::rect(self.chain))
            .chain(Self::rect(self.snapshot_region))
            .collect();
        let parameters = uniforms.write(&values);
        let a = source.create_view(&Default::default());
        let b = parent.create_view(&Default::default());
        let c = mask.create_view(&Default::default());
        s.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material inputs"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&a),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&b),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&c),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(parameters),
                },
            ],
        })
    }
    pub(super) fn material(
        &self,
        s: &Session,
        mask: (&wgpu::Texture, Region),
        material: BackdropMaterial,
        scale: f32,
        group_root: bool,
        uniforms: &mut Uniforms,
    ) -> Result<MaterialBindings> {
        let (horizontal, filtered) = self
            .blur
            .as_ref()
            .ok_or("a material in a scene planned without filters")?;
        let sigma = material.blur_sigma() * scale;
        if !sigma.is_finite() || (3. * sigma).ceil() > 1024. {
            return Err("material exceeds physical blur radius limit (1024)".into());
        }
        let tint = linear_color(material.tint());
        let transparent_parent = if group_root { 1. } else { 0. };
        Ok(MaterialBindings {
            horizontal: self.bind(
                s,
                &self.snapshot,
                &self.snapshot,
                mask,
                [sigma, 1., 1., 0., 0., 0., 0., 0., 0., 0., 0., 0.],
                uniforms,
            ),
            vertical: self.bind(
                s,
                horizontal,
                &self.snapshot,
                mask,
                [sigma, 1., 1., 1., 0., 0., 0., 0., 0., 0., 0., 0.],
                uniforms,
            ),
            apply: self.bind(
                s,
                filtered,
                &self.snapshot,
                mask,
                [
                    sigma,
                    material.saturation(),
                    1.,
                    2.,
                    tint.r as f32,
                    tint.g as f32,
                    tint.b as f32,
                    tint.a as f32,
                    transparent_parent,
                    0.,
                    0.,
                    0.,
                ],
                uniforms,
            ),
        })
    }
    pub(super) fn group(
        &self,
        s: &Session,
        source: &wgpu::Texture,
        mask: Option<(&wgpu::Texture, Region)>,
        opacity: f32,
        uniforms: &mut Uniforms,
    ) -> wgpu::BindGroup {
        let no_mask = if mask.is_some() { 0. } else { 1. };
        self.bind(
            s,
            source,
            &self.snapshot,
            mask.unwrap_or((&self.snapshot, Region::default())),
            [0., 1., opacity, 3., 0., 0., 0., 0., 0., no_mask, 0., 0.],
            uniforms,
        )
    }
    /// Copy the parent's `region` into the snapshot at its own origin.
    fn snapshot(&self, encoder: &mut wgpu::CommandEncoder, source: &wgpu::Texture, region: Region) {
        let region = region.intersect(self.snapshot_region);
        if region.empty() {
            return;
        }
        let mut from = source.as_image_copy();
        from.origin = wgpu::Origin3d {
            x: region.x,
            y: region.y,
            z: 0,
        };
        let mut to = self.snapshot.as_image_copy();
        to.origin = wgpu::Origin3d {
            x: region.x - self.snapshot_region.x,
            y: region.y - self.snapshot_region.y,
            z: 0,
        };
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
    fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        target: &wgpu::Texture,
        binding: &wgpu::BindGroup,
        region: Region,
    ) {
        let view = target.create_view(&Default::default());
        let attachments = [Some(attachment(&view, wgpu::LoadOp::Load))];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &attachments,
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_scissor_rect(region.x, region.y, region.width, region.height);
        pass.set_bind_group(0, binding, &[]);
        pass.draw(0..3, 0..1);
    }
    pub(super) fn apply(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        target: &wgpu::Texture,
        bindings: &MaterialBindings,
        region: Region,
    ) {
        let (Some(to_linear), Some((horizontal, filtered))) = (&self.to_linear, &self.blur) else {
            return;
        };
        // The blur chain covers `chain`; outside it the material has no output.
        let region = region.intersect(self.chain);
        if region.empty() {
            return;
        }
        let local = Region {
            x: region.x - self.chain.x,
            y: region.y - self.chain.y,
            ..region
        };
        self.snapshot(encoder, source, region);
        self.draw(encoder, to_linear, horizontal, &bindings.horizontal, local);
        self.draw(encoder, to_linear, filtered, &bindings.vertical, local);
        self.draw(encoder, &self.to_layer, target, &bindings.apply, region);
    }
    pub(super) fn end_group(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        parent: &wgpu::Texture,
        binding: &wgpu::BindGroup,
        region: Region,
    ) {
        self.snapshot(encoder, parent, region);
        self.draw(encoder, &self.to_layer, parent, binding, region);
    }
}
