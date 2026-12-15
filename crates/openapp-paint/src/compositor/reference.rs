//! Full-frame linear-light oracle. Deliberately uncached and GPU-independent.
use super::{
    color,
    plan::{Mask, MaterialPass, Pass},
    LinearRgba, Plan, SceneError,
};

/// Explicit limits and accessibility/software policy for reference execution.
#[derive(Clone, Copy, Debug)]
pub struct ReferenceOptions {
    /// Use each material's opaque fallback (software, print, reduced transparency).
    pub opaque_materials: bool,
    /// Bound simultaneous frame/scratch storage before allocating any output.
    pub max_live_bytes: usize,
    /// Maximum physical Gaussian support radius accepted by this slow oracle.
    pub max_blur_radius: u32,
}
impl Default for ReferenceOptions {
    fn default() -> Self {
        Self {
            opaque_materials: false,
            max_live_bytes: 256 * 1024 * 1024,
            max_blur_radius: 1024,
        }
    }
}
/// Complete physical-pixel output in linear premultiplied RGBA.
#[derive(Clone, Debug)]
pub struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<LinearRgba>,
}
impl Frame {
    /// Physical output dimensions.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    /// One pixel, or none outside the output extent.
    pub fn pixel(&self, x: u32, y: u32) -> Option<LinearRgba> {
        (x < self.width && y < self.height).then(|| self.pixels[(y * self.width + x) as usize])
    }
    /// Encode straight-alpha sRGB bytes for a PNG/reference artifact.
    pub fn rgba8(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|&p| color::to_straight(p))
            .collect()
    }
}
struct Layer {
    pixels: Vec<LinearRgba>,
    opacity: f32,
    replacement: Option<Vec<bool>>,
}

/// Execute a validated plan into a fresh, complete frame. Never invokes widget
/// code; all raster inputs are immutable snapshots captured by the planner.
pub fn execute(plan: &Plan, options: ReferenceOptions) -> Result<Frame, SceneError> {
    let count = plan.width as usize * plan.height as usize;
    let bytes = count
        .checked_mul(std::mem::size_of::<LinearRgba>() * (plan.max_layers + 4) + plan.max_layers)
        .ok_or(SceneError::ResourceLimit)?;
    if bytes > options.max_live_bytes {
        return Err(SceneError::ResourceLimit);
    }
    // Validate all filter budgets before creating any frame pixels.
    for pass in &plan.passes {
        let material = match pass {
            Pass::Begin { backdrop, .. } => backdrop.as_ref(),
            Pass::Backdrop(m) => Some(m),
            _ => None,
        };
        if let Some(m) = material {
            let radius = (3. * m.material.blur_sigma() * plan.scale).ceil();
            if !options.opaque_materials
                && (!radius.is_finite() || radius > options.max_blur_radius as f32)
            {
                return Err(SceneError::ResourceLimit);
            }
        }
    }
    let mut layers = vec![Layer {
        pixels: vec![[0.; 4]; count],
        opacity: 1.,
        replacement: None,
    }];
    for pass in &plan.passes {
        match pass {
            Pass::Begin { opacity, backdrop } => {
                let pixels = if let Some(material) = backdrop {
                    material_layer(
                        &layers.last().expect("root layer").pixels,
                        plan,
                        material,
                        options,
                    )
                } else {
                    vec![[0.; 4]; count]
                };
                // A root material already contains the sampled parent. Mark the
                // covered pixels so group opacity interpolates that replacement
                // once, instead of compositing the parent's alpha a second time.
                let replacement = backdrop.as_ref().map(|material| {
                    (0..count)
                        .map(|i| {
                            covered(
                                &material.coverage,
                                (i % plan.width as usize) as f32 + 0.5,
                                (i / plan.width as usize) as f32 + 0.5,
                            )
                        })
                        .collect()
                });
                layers.push(Layer {
                    pixels,
                    opacity: *opacity,
                    replacement,
                });
            }
            Pass::Backdrop(material) => {
                let target = &mut layers.last_mut().expect("root layer").pixels;
                let backdrop = material_layer(target, plan, material, options);
                for (i, (dest, source)) in target.iter_mut().zip(backdrop).enumerate() {
                    if covered(
                        &material.coverage,
                        (i % plan.width as usize) as f32 + 0.5,
                        (i / plan.width as usize) as f32 + 0.5,
                    ) {
                        *dest = source;
                    }
                }
            }
            Pass::Draw {
                resource,
                output,
                coverage,
            } => {
                let target = &mut layers.last_mut().expect("root layer").pixels;
                for y in 0..plan.height {
                    for x in 0..plan.width {
                        let px = x as f32 + 0.5;
                        let py = y as f32 + 0.5;
                        if !covered(coverage, px, py) {
                            continue;
                        }
                        let local = output.local(px, py);
                        let b = output.shape.bounds;
                        let sx = (((local.x - b.origin.x) / b.size.width * resource.width as f32)
                            as u32)
                            .min(resource.width - 1);
                        let sy = (((local.y - b.origin.y) / b.size.height * resource.height as f32)
                            as u32)
                            .min(resource.height - 1);
                        let i = (y * plan.width + x) as usize;
                        // Segments compose in the encoded space, like Skia.
                        target[i] = color::over_encoded(
                            resource.pixels[(sy * resource.width + sx) as usize],
                            target[i],
                        );
                    }
                }
            }
            Pass::End => {
                let layer = layers.pop().expect("validated balanced groups");
                let target = &mut layers.last_mut().expect("validated parent group").pixels;
                // A group composes in the encoded space, like a Skia layer.
                for (i, (dest, source)) in target.iter_mut().zip(layer.pixels).enumerate() {
                    let (d, s) = (
                        color::to_encoded_premul(*dest),
                        color::to_encoded_premul(source),
                    );
                    let mixed: [f32; 4] = if layer.replacement.as_ref().is_some_and(|mask| mask[i])
                    {
                        std::array::from_fn(|c| d[c] * (1. - layer.opacity) + s[c] * layer.opacity)
                    } else {
                        std::array::from_fn(|c| {
                            s[c] * layer.opacity + d[c] * (1. - s[3] * layer.opacity)
                        })
                    };
                    *dest = color::from_encoded_premul(mixed);
                }
            }
        }
    }
    Ok(Frame {
        width: plan.width,
        height: plan.height,
        pixels: layers.pop().expect("root layer").pixels,
    })
}

fn covered(masks: &[Mask], x: f32, y: f32) -> bool {
    masks.iter().all(|m| m.contains(x, y))
}
fn material_layer(
    source: &[LinearRgba],
    plan: &Plan,
    pass: &MaterialPass,
    options: ReferenceOptions,
) -> Vec<LinearRgba> {
    let material = pass.material;
    let mut pixels = if options.opaque_materials {
        vec![color::from_color(material.opaque_fallback()); source.len()]
    } else {
        blur(
            source,
            plan.width,
            plan.height,
            material.blur_sigma() * plan.scale,
        )
    };
    let tint = color::from_color(material.tint());
    for y in 0..plan.height {
        for x in 0..plan.width {
            let pixel = &mut pixels[(y * plan.width + x) as usize];
            if !covered(&pass.coverage, x as f32 + 0.5, y as f32 + 0.5) {
                *pixel = [0.; 4];
                continue;
            }
            if !options.opaque_materials {
                let luminance = pixel[0] * 0.2126 + pixel[1] * 0.7152 + pixel[2] * 0.0722;
                for channel in 0..3 {
                    pixel[channel] = (luminance
                        + material.saturation() * (pixel[channel] - luminance))
                        .clamp(0., pixel[3]);
                }
                *pixel = color::over(tint, *pixel);
            }
        }
    }
    pixels
}
fn blur(source: &[LinearRgba], width: u32, height: u32, sigma: f32) -> Vec<LinearRgba> {
    if sigma == 0. {
        return source.to_vec();
    }
    let radius = (3. * sigma).ceil() as i32;
    let mut weights: Vec<f32> = (-radius..=radius)
        .map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp())
        .collect();
    let sum: f32 = weights.iter().sum();
    for weight in &mut weights {
        *weight /= sum;
    }
    let mut horizontal = vec![[0.; 4]; source.len()];
    let mut output = vec![[0.; 4]; source.len()];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let i = (y as u32 * width + x as u32) as usize;
            for (offset, &weight) in (-radius..=radius).zip(&weights) {
                let sx = x + offset;
                if sx >= 0 && sx < width as i32 {
                    let pixel = source[(y as u32 * width + sx as u32) as usize];
                    for (channel, value) in horizontal[i].iter_mut().zip(pixel) {
                        *channel += weight * value;
                    }
                }
            }
        }
    }
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let i = (y as u32 * width + x as u32) as usize;
            for (offset, &weight) in (-radius..=radius).zip(&weights) {
                let sy = y + offset;
                if sy >= 0 && sy < height as i32 {
                    let pixel = horizontal[(sy as u32 * width + x as u32) as usize];
                    for (channel, value) in output[i].iter_mut().zip(pixel) {
                        *channel += weight * value;
                    }
                }
            }
        }
    }
    output
}
