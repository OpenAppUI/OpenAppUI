//! Runtime-effect fill parameters — the public, Skia-free value type for
//! [`crate::Painter::fill_rect_effect`].
//!
//! A [`EffectParams`] carries a small custom Skia **SkSL shader** source plus a
//! flat `f32` uniform block. The op fills an axis-aligned rect by evaluating the
//! shader per pixel. It is the generic substrate the disk-treemap example's
//! per-rect cushion shading (a parabolic surface light) is the first consumer
//! of; nothing here is cushion-specific.
//!
//! Public-API discipline: this type leaks
//! **no** `skia_safe::*` type — the SkSL is a plain `&'static str` and the
//! uniforms are plain `f32`. It therefore composes through `&mut dyn Painter`
//! exactly like [`crate::BackdropMaterial`].

use crate::Color;

/// Parameters for a runtime-effect rect fill
/// ([`crate::Painter::fill_rect_effect`]).
///
/// A small custom Skia SkSL *shader* is compiled **once per distinct source**
/// (cached per window and reused across frames) and evaluated per pixel across the
/// filled rect with the per-call [`uniforms`](Self::uniforms). Carries **no**
/// Skia types, so it composes through `&mut dyn Painter`.
///
/// # SkSL entry point + coordinate space
///
/// The shader's entry point is `half4 main(float2 coord) { ... }`. `coord` is
/// the **rect-local** pixel coordinate: the backend installs a shader local
/// matrix translating by the fill rect's origin, so `coord` runs
/// `(0.0, 0.0) ..= (rect.width, rect.height)` regardless of where the rect sits
/// on the canvas. Return a premultiplied-or-unpremultiplied `half4` per Skia's
/// runtime-shader convention (opaque colors are unaffected by the distinction).
///
/// # Uniform layout contract (READ THIS)
///
/// [`uniforms`](Self::uniforms) is the flat `f32` uniform block passed to the
/// shader, in the **declaration order** of the `uniform` statements in
/// [`sksl`](Self::sksl). Skia packs the block as raw little-endian bytes; each
/// `f32` is 4 bytes. A vector uniform (`float2` / `float3` / `float4`) is
/// supplied as its component floats **in order**, contiguously — e.g. a
/// `uniform float2 resolution;` consumes two consecutive `uniforms` slots.
///
/// v1 models **`float` / `floatN` uniforms only.** `int`, `half`, and matrix
/// uniforms have distinct packing and are not supported — declaring one and
/// feeding it `f32`s produces a size mismatch (below).
///
/// The total float count MUST satisfy
/// `uniforms.len() * 4 == <compiled effect>.uniform_size()`. A mismatch is
/// reported **once per shader source** as
/// [`crate::PaintError::ShaderCompilation`] and the call degrades to the
/// [`fallback`](Self::fallback) fill — it is **never** a panic (a wrong-size
/// uniform buffer would otherwise fault Skia at draw time).
///
/// # Example
///
/// ```
/// use openapp_paint::{Color, EffectParams};
///
/// // A left→right red/blue ramp keyed on the rect's own width.
/// const RAMP: &str = "\
///     uniform float2 size;\n\
///     half4 main(float2 coord) {\n\
///         float t = coord.x / size.x;\n\
///         return half4(t, 0.0, 1.0 - t, 1.0);\n\
///     }";
/// let params = EffectParams::new(RAMP, vec![100.0, 40.0], Color::rgb(0x80, 0x80, 0x80));
/// assert_eq!(params.uniforms.len(), 2); // one float2 = two floats
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct EffectParams {
    /// The SkSL shader source. `&'static str` in v1 (string literals or
    /// leaked constants) so the compile cache can key on the source cheaply
    /// and the params value stays `Copy`-of-pointer-light for per-frame reuse.
    pub sksl: &'static str,
    /// The flat `f32` uniform block, in the `uniform`-declaration order of
    /// [`sksl`](Self::sksl). See the type-level **Uniform layout contract**.
    pub uniforms: Vec<f32>,
    /// Solid color the fill degrades to when a backend cannot run a custom
    /// shader (non-Skia painters, recording stubs — via the trait's default
    /// body) **or** when the shader fails to compile / the uniform block size
    /// mismatches (the Skia backend's degrade arm).
    ///
    /// This is a **visible, representative** fill — NOT a silent no-op —
    /// mirroring the gradient base-color and glass opaque-frost degrades. For
    /// the cushion consumer it is the rect's base tint, so even a shader-less
    /// backend renders a colored rect.
    pub fallback: Color,
}

impl EffectParams {
    /// Construct effect parameters from an SkSL source, its flat `f32` uniform
    /// block (declaration order — see the type docs), and a visible fallback
    /// color for backends that cannot run the shader.
    pub fn new(sksl: &'static str, uniforms: Vec<f32>, fallback: Color) -> Self {
        Self {
            sksl,
            uniforms,
            fallback,
        }
    }
}
