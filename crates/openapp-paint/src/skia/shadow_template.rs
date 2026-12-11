//! CPU drop shadow of an axis-aligned rounded rect, built straight from the
//! geometry at template size.
//!
//! The shadow is the model of `draw_shadow_analytic` (the GPU route): the
//! body (the box outset by `spread`) in the shadow colour, over a halo — the
//! body offset by `offset`, blurred, with alpha `a · a`. Coverage is the exact
//! rounded-rect coverage kernel; the blur is three separable box passes (the
//! usual Gaussian approximation) summed in integers. Every step is exact or a
//! fixed sequence of IEEE operations on values that do not depend on where the
//! box sits, so:
//!
//! * the pixels are the same on every host;
//! * a box shortened by a whole number of device pixels (the nine-slice
//!   template) reproduces the full-size build exactly: the shared corners and
//!   edges see identical neighbourhoods, and the dropped middle columns/rows
//!   are copies of the stretch column/row.
//!
//! Cost is proportional to the template, not the box: tens of microseconds
//! instead of a full-size image-filter pass.

use crate::Color;

/// Device-space description of one shadow raster.
pub(super) struct Spec {
    /// The casting box's device size (for a template: the shortened box).
    pub size: (f32, f32),
    /// Uniform device corner radius.
    pub radius: f32,
    /// The box's top-left offset from its whole-pixel anchor, in `[0, 1)`.
    pub phase: (f32, f32),
    /// Device spread (whole pixels; negative erodes).
    pub spread: f32,
    /// Device halo offset.
    pub offset: (f32, f32),
    /// Device blur sigma.
    pub sigma: f32,
    pub color: Color,
}

/// A premultiplied RGBA8888 raster and its device origin relative to the
/// box's whole-pixel anchor.
/// Rounded-rect coverage writer: `(left_top, size, radius, origin, grid,
/// out)` (see [`build`]).
pub(super) type Coverage = fn((f32, f32), (f32, f32), f32, (i32, i32), (usize, usize), &mut [u8]);

pub(super) struct Raster {
    pub pixels: Vec<u8>,
    pub size: (usize, usize),
    pub origin: (i32, i32),
}

/// One box pass covering `[x - lo, x + hi]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BoxPass {
    lo: usize,
    hi: usize,
}

/// Three box passes approximating a Gaussian of `sigma` (the SVG/CSS
/// filter recipe): width `d = floor(sigma * 3 * sqrt(2 pi) / 4 + 0.5)`; for an
/// even `d` two offset boxes of `d` and a centred box of `d + 1`.
fn box_passes(sigma: f32) -> [BoxPass; 3] {
    let identity = [BoxPass { lo: 0, hi: 0 }; 3];
    if !(sigma.is_finite() && sigma > 0.0) {
        return identity;
    }
    let d = (f64::from(sigma) * 3.0 * (2.0 * std::f64::consts::PI).sqrt() / 4.0 + 0.5).floor();
    if d < 2.0 {
        return identity;
    }
    let d = d.min(4096.0) as usize;
    if d % 2 == 1 {
        let r = (d - 1) / 2;
        [BoxPass { lo: r, hi: r }; 3]
    } else {
        let h = d / 2;
        [
            BoxPass { lo: h, hi: h - 1 },
            BoxPass { lo: h - 1, hi: h },
            BoxPass { lo: h, hi: h },
        ]
    }
}

/// How far (device px) the blur reaches on each side.
pub(super) fn blur_reach(sigma: f32) -> i32 {
    box_passes(sigma)
        .iter()
        .map(|p| p.lo.max(p.hi))
        .sum::<usize>()
        .min(i32::MAX as usize) as i32
}

/// Exact integer lanes for the box sums (`u32` when the bound allows).
trait Lane:
    Copy + Default + std::ops::AddAssign + std::ops::SubAssign + std::iter::Sum + Into<u64>
{
    fn from_u8(v: u8) -> Self;
}
impl Lane for u32 {
    fn from_u8(v: u8) -> Self {
        u32::from(v)
    }
}
impl Lane for u64 {
    fn from_u8(v: u8) -> Self {
        u64::from(v)
    }
}

/// One exact vertical box pass, row by row: a running sum over whole rows,
/// so every step is a contiguous (vectorizable) row add.
fn box_rows<T: Lane>(src: &[T], out: &mut [T], width: usize, pass: BoxPass) {
    let height = src.len() / width;
    let row = |y: usize| &src[y * width..(y + 1) * width];
    let mut sum = vec![T::default(); width];
    for y in 0..pass.hi.min(height) {
        for (s, &v) in sum.iter_mut().zip(row(y)) {
            *s += v;
        }
    }
    for y in 0..height {
        if y + pass.hi < height {
            for (s, &v) in sum.iter_mut().zip(row(y + pass.hi)) {
                *s += v;
            }
        }
        out[y * width..(y + 1) * width].copy_from_slice(&sum);
        if y >= pass.lo {
            for (s, &v) in sum.iter_mut().zip(row(y - pass.lo)) {
                *s -= v;
            }
        }
    }
}

/// Separable three-pass box blur of 0..=255 `coverage` in exact integers;
/// returns the sums (as `u64`) and their common denominator.
fn blur_lanes<T: Lane>(coverage: &[u8], width: usize, passes: [BoxPass; 3]) -> (Vec<u64>, u64) {
    let widths: u64 = passes.iter().map(|p| (p.lo + p.hi + 1) as u64).product();
    let mut a: Vec<T> = coverage.iter().map(|&v| T::from_u8(v)).collect();
    if widths == 1 {
        return (a.into_iter().map(Into::into).collect(), 1);
    }
    let height = a.len() / width;
    let mut b = vec![T::default(); a.len()];
    // Vertical passes row by row; then the horizontal ones the same way on
    // the transpose (a running sum along a row cannot vectorize, a row add
    // can). Integer sums: the order does not change the result.
    for pass in passes {
        box_rows(&a, &mut b, width, pass);
        std::mem::swap(&mut a, &mut b);
    }
    transpose(&a, &mut b, width, height);
    std::mem::swap(&mut a, &mut b);
    for pass in passes {
        box_rows(&a, &mut b, height, pass);
        std::mem::swap(&mut a, &mut b);
    }
    transpose(&a, &mut b, height, width);
    (b.into_iter().map(Into::into).collect(), widths * widths)
}

/// `out` (height x width) = transpose of `src` (width x height), in tiles.
fn transpose<T: Copy>(src: &[T], out: &mut [T], width: usize, height: usize) {
    const TILE: usize = 32;
    for y0 in (0..height).step_by(TILE) {
        for x0 in (0..width).step_by(TILE) {
            for y in y0..(y0 + TILE).min(height) {
                for x in x0..(x0 + TILE).min(width) {
                    out[x * height + y] = src[y * width + x];
                }
            }
        }
    }
}

/// The blur, choosing `u32` lanes whenever `255 * widths²` fits.
fn blur(coverage: &[u8], width: usize, passes: [BoxPass; 3]) -> (Vec<u64>, u64) {
    let widths: u64 = passes.iter().map(|p| (p.lo + p.hi + 1) as u64).product();
    if widths
        .checked_mul(widths)
        .and_then(|w| w.checked_mul(255))
        .is_some_and(|max| max <= u64::from(u32::MAX))
    {
        blur_lanes::<u32>(coverage, width, passes)
    } else {
        blur_lanes::<u64>(coverage, width, passes)
    }
}

/// Build the raster. `coverage(left, top, size, radius, origin, grid, out)`
/// writes the 0..=255 coverage of the rounded rect whose device top-left is
/// `(left, top)` into the `grid`-sized `out`, pixel `(x, y)` being device
/// pixel `origin + (x, y)` relative to the anchor.
pub(super) fn build(spec: &Spec, coverage: Coverage) -> Option<Raster> {
    let finite = [
        spec.size.0,
        spec.size.1,
        spec.radius,
        spec.phase.0,
        spec.phase.1,
        spec.spread,
        spec.offset.0,
        spec.offset.1,
        spec.sigma,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finite {
        return None;
    }
    let body_size = (
        spec.size.0 + 2.0 * spec.spread,
        spec.size.1 + 2.0 * spec.spread,
    );
    if !(body_size.0 > 0.0 && body_size.1 > 0.0) {
        // An erode past the box leaves nothing, as in the filter.
        return None;
    }
    let body = (spec.phase.0 - spec.spread, spec.phase.1 - spec.spread);
    let halo = (body.0 + spec.offset.0, body.1 + spec.offset.1);
    let radius = spec
        .radius
        .max(0.0)
        .min(body_size.0 * 0.5)
        .min(body_size.1 * 0.5);
    let passes = box_passes(spec.sigma);
    let reach = blur_reach(spec.sigma) + 1;
    let x0 = body.0.min(halo.0).floor() as i64 - i64::from(reach);
    let y0 = body.1.min(halo.1).floor() as i64 - i64::from(reach);
    let x1 = (body.0.max(halo.0) + body_size.0).ceil() as i64 + i64::from(reach);
    let y1 = (body.1.max(halo.1) + body_size.1).ceil() as i64 + i64::from(reach);
    let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
    // Pathological footprint guard (the caller falls back to the filter).
    if width.checked_mul(height)? > 16 * 1024 * 1024 {
        return None;
    }
    let origin = (i32::try_from(x0).ok()?, i32::try_from(y0).ok()?);
    let mut body_cov = vec![0u8; width * height];
    coverage(
        body,
        body_size,
        radius,
        origin,
        (width, height),
        &mut body_cov,
    );
    let mut halo_cov = vec![0u8; width * height];
    if spec.offset.0.fract() == 0.0 && spec.offset.1.fract() == 0.0 {
        // A whole-pixel offset: the halo's coverage is the body's, shifted
        // (the kernel is exact under whole-pixel translation).
        let (dx, dy) = (spec.offset.0 as i64, spec.offset.1 as i64);
        for y in 0..height as i64 {
            let sy = y - dy;
            if sy < 0 || sy >= height as i64 {
                continue;
            }
            for x in 0..width as i64 {
                let sx = x - dx;
                if sx >= 0 && sx < width as i64 {
                    halo_cov[(y * width as i64 + x) as usize] =
                        body_cov[(sy * width as i64 + sx) as usize];
                }
            }
        }
    } else {
        coverage(
            halo,
            body_size,
            radius,
            origin,
            (width, height),
            &mut halo_cov,
        );
    }
    let (halo_sum, denominator) = blur(&halo_cov, width, passes);
    // Composite in f32 (a fixed sequence of IEEE operations per pixel, so
    // still the same bytes on every host): body over halo, one colour.
    let a = f32::from(spec.color.a()) / 255.0;
    let rgb = [
        f32::from(spec.color.r()),
        f32::from(spec.color.g()),
        f32::from(spec.color.b()),
    ];
    let body_alpha: [f32; 256] = std::array::from_fn(|v| a * v as f32 / 255.0);
    let halo_scale = (f64::from(a) * f64::from(a) / (255.0 * denominator as f64)) as f32;
    let mut pixels = vec![0u8; width * height * 4];
    for ((px, &body), &halo) in pixels
        .chunks_exact_mut(4)
        .zip(body_cov.iter())
        .zip(halo_sum.iter())
    {
        let alpha_body = body_alpha[usize::from(body)];
        let alpha_halo = halo_scale * halo as f32;
        let alpha = alpha_body + alpha_halo * (1.0 - alpha_body);
        px[0] = (rgb[0] * alpha + 0.5) as u8;
        px[1] = (rgb[1] * alpha + 0.5) as u8;
        px[2] = (rgb[2] * alpha + 0.5) as u8;
        px[3] = (255.0 * alpha + 0.5) as u8;
    }
    Some(Raster {
        pixels,
        size: (width, height),
        origin,
    })
}

#[cfg(test)]
#[path = "shadow_template_tests.rs"]
mod tests;
