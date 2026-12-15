//! Closed geometry coverage. No canvas, receiving clip, host libm or backend.
//! Basic IEEE binary64 operations and a fixed device-pixel sample grid are the
//! same recipe on every host; shape coordinates never contain integer placement.
use crate::{Stroke, StrokeJoin, StrokePattern};

const SAMPLES: i32 = 16;
const SAMPLE_COUNT: u32 = (SAMPLES * SAMPLES) as u32;

#[derive(Clone, Copy)]
struct Bounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

#[derive(Clone, Copy)]
struct RoundedBox {
    bounds: Bounds,
    radius: f64,
    bevel: bool,
}

impl RoundedBox {
    fn contains(self, x: f64, y: f64) -> bool {
        self.inside(x, y, false)
    }
    fn strictly_contains(self, x: f64, y: f64) -> bool {
        self.inside(x, y, true)
    }
    fn inside(self, x: f64, y: f64, strict: bool) -> bool {
        let b = self.bounds;
        if (strict && (x <= b.left || x >= b.right || y <= b.top || y >= b.bottom))
            || x < b.left
            || x > b.right
            || y < b.top
            || y > b.bottom
        {
            return false;
        }
        let qx = (b.left + self.radius - x)
            .max(0.0)
            .max(x - (b.right - self.radius));
        let qy = (b.top + self.radius - y)
            .max(0.0)
            .max(y - (b.bottom - self.radius));
        if self.radius == 0.0 {
            return true;
        }
        let (value, limit) = if self.bevel {
            (qx + qy, self.radius)
        } else {
            (qx * qx + qy * qy, self.radius * self.radius)
        };
        if strict {
            value < limit
        } else {
            value <= limit
        }
    }

    // A local-space AABB over the inverse-mapped pixel. Disjoint bounds or
    // a disjoint corner circle/triangle prove no intersection. Otherwise keep
    // sampling; four outside corners alone do NOT prove an empty pixel.
    fn disjoint(self, pixel: Bounds) -> bool {
        let b = self.bounds;
        if pixel.right < b.left
            || pixel.left > b.right
            || pixel.bottom < b.top
            || pixel.top > b.bottom
        {
            return true;
        }
        let closest_x = if pixel.right < b.left + self.radius {
            b.left + self.radius - pixel.right
        } else if pixel.left > b.right - self.radius {
            pixel.left - (b.right - self.radius)
        } else {
            0.0
        };
        let closest_y = if pixel.bottom < b.top + self.radius {
            b.top + self.radius - pixel.bottom
        } else if pixel.top > b.bottom - self.radius {
            pixel.top - (b.bottom - self.radius)
        } else {
            0.0
        };
        if self.bevel {
            closest_x + closest_y > self.radius
        } else {
            closest_x * closest_x + closest_y * closest_y > self.radius * self.radius
        }
    }
}

// Closed rectangular patterns share the same fixed area samples. Perimeter
// phase starts at the upper-left corner and proceeds clockwise. No receiving
// clip, backend path effect, trigonometry or dynamic list of dots is involved.
struct RectanglePattern {
    w: f64,
    h: f64,
    width: f64,
    kind: StrokePattern,
}
impl RectanglePattern {
    fn point(&self, t: f64) -> (f64, f64) {
        let perimeter = 2.0 * (self.w + self.h);
        let t = t - (t / perimeter).floor() * perimeter;
        if t <= self.w {
            (t, 0.0)
        } else if t <= self.w + self.h {
            (self.w, t - self.w)
        } else if t <= 2.0 * self.w + self.h {
            (2.0 * self.w + self.h - t, self.h)
        } else {
            (0.0, perimeter - t)
        }
    }
    fn contains(&self, x: f64, y: f64) -> bool {
        let cx = x.clamp(0.0, self.w);
        let cy = y.clamp(0.0, self.h);
        let candidates = [
            ((x - cx) * (x - cx) + y * y, cx),
            (
                (x - self.w) * (x - self.w) + (y - cy) * (y - cy),
                self.w + cy,
            ),
            (
                (x - cx) * (x - cx) + (y - self.h) * (y - self.h),
                2.0 * self.w + self.h - cx,
            ),
            (x * x + (y - cy) * (y - cy), 2.0 * (self.w + self.h) - cy),
        ];
        let (_, t) = candidates
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        match self.kind {
            StrokePattern::Solid => true,
            StrokePattern::Dashed => {
                let period = 6.0 * self.width;
                t - (t / period).floor() * period < 3.0 * self.width
            }
            StrokePattern::Dotted => {
                let step = 3.0 * self.width;
                let perimeter = 2.0 * (self.w + self.h);
                let count = (perimeter / step).ceil();
                let near = (t / step).floor();
                let half = self.width * 0.5;
                [near - 1.0, near, near + 1.0, 0.0, count - 1.0]
                    .into_iter()
                    .any(|n| {
                        if n < 0.0 || n >= count {
                            return false;
                        }
                        let (px, py) = self.point(n * step);
                        (x - px) * (x - px) + (y - py) * (y - py) <= half * half
                    })
            }
        }
    }
}

pub(super) struct Kernel {
    adjugate: [f64; 4],
    phase: [f64; 2],
    outer: RoundedBox,
    inner: Option<RoundedBox>,
    pattern: Option<RectanglePattern>,
}

impl Kernel {
    pub(super) fn new(
        geometry: [f32; 3],
        stroke: &Stroke,
        linear: [f32; 4],
        phase: [f32; 2],
    ) -> Self {
        Self::from_shape(geometry, Some(stroke), linear, phase)
    }

    pub(super) fn filled(geometry: [f32; 3], linear: [f32; 4], phase: [f32; 2]) -> Self {
        Self::from_shape(geometry, None, linear, phase)
    }

    fn from_shape(
        geometry: [f32; 3],
        stroke: Option<&Stroke>,
        linear: [f32; 4],
        phase: [f32; 2],
    ) -> Self {
        assert!(
            stroke.is_none_or(
                |stroke| matches!(stroke.pattern, StrokePattern::Solid) || geometry[2] == 0.0
            ),
            "rounded-stroke: unsupported dash/dot recipe; no native delegation"
        );
        let [a, b, c, d] = linear.map(f64::from);
        let determinant = a * d - b * c;
        assert!(
            determinant.is_finite() && determinant != 0.0,
            "rounded-stroke: unsupported singular transform"
        );
        let [w, h, radius] = geometry.map(f64::from);
        let mut pattern = None;
        let (outer, inner) = if let Some(stroke) = stroke {
            let width = if stroke.width == 0.0 {
                // Device hairlines are one pixel, not one logical unit. Axis
                // permutations with uniform scale need no host-dependent sqrt.
                let scale = if b == 0.0 && c == 0.0 && a.abs() == d.abs() {
                    a.abs()
                } else if a == 0.0 && d == 0.0 && b.abs() == c.abs() {
                    b.abs()
                } else {
                    panic!(
                        "rounded-stroke: unsupported transformed hairline; no native delegation"
                    );
                };
                1.0 / scale
            } else {
                f64::from(stroke.width)
            };
            if stroke.pattern != StrokePattern::Solid {
                let magnitude = determinant.abs();
                pattern = Some(RectanglePattern {
                    w: w * magnitude,
                    h: h * magnitude,
                    width: width * magnitude,
                    kind: stroke.pattern,
                });
            }
            let half = width * 0.5;
            let (outer_radius, bevel) = if radius > 0.0 {
                (radius + half, false) // smooth closed contour: joins/caps add no ends
            } else {
                match stroke.join {
                    StrokeJoin::Miter => (0.0, false),
                    StrokeJoin::Round => (half, false),
                    StrokeJoin::Bevel => (half, true),
                }
            };
            let outer = RoundedBox {
                bounds: Bounds {
                    left: -half,
                    top: -half,
                    right: w + half,
                    bottom: h + half,
                },
                radius: outer_radius,
                bevel,
            };
            let inner = (w > width && h > width).then_some(RoundedBox {
                bounds: Bounds {
                    left: half,
                    top: half,
                    right: w - half,
                    bottom: h - half,
                },
                radius: (radius - half).max(0.0),
                bevel: false,
            });
            (outer, inner)
        } else {
            (
                RoundedBox {
                    bounds: Bounds {
                        left: 0.0,
                        top: 0.0,
                        right: w,
                        bottom: h,
                    },
                    radius,
                    bevel: false,
                },
                None,
            )
        };
        // Keep inverse coordinates homogeneous: division by the determinant
        // can nudge an EXACT inner-edge sample across its boundary. Scaling
        // the geometry by |det| instead uses basic binary operations throughout.
        let magnitude = determinant.abs();
        let scaled = |shape: RoundedBox| RoundedBox {
            bounds: Bounds {
                left: shape.bounds.left * magnitude,
                top: shape.bounds.top * magnitude,
                right: shape.bounds.right * magnitude,
                bottom: shape.bounds.bottom * magnitude,
            },
            radius: shape.radius * magnitude,
            bevel: shape.bevel,
        };
        let sign = if determinant < 0.0 { -1.0 } else { 1.0 };
        Self {
            adjugate: [d * sign, -b * sign, -c * sign, a * sign],
            phase: phase.map(f64::from),
            outer: scaled(outer),
            inner: inner.map(scaled),
            pattern,
        }
    }

    fn local(&self, x: f64, y: f64) -> (f64, f64) {
        let x = x - self.phase[0];
        let y = y - self.phase[1];
        let [a, b, c, d] = self.adjugate;
        (a * x + b * y, c * x + d * y)
    }

    // Convexity proves every fixed sample is inside, without changing the
    // membership recipe or consulting any receiving raster/clip.
    pub(super) fn fully_covers(&self, origin: (i32, i32), size: (usize, usize)) -> bool {
        self.pattern.is_none()
            && self.inner.is_none()
            && [
                (origin.0 as f64, origin.1 as f64),
                (origin.0 as f64 + size.0 as f64, origin.1 as f64),
                (origin.0 as f64, origin.1 as f64 + size.1 as f64),
                (
                    origin.0 as f64 + size.0 as f64,
                    origin.1 as f64 + size.1 as f64,
                ),
            ]
            .into_iter()
            .all(|(x, y)| {
                let (x, y) = self.local(x, y);
                self.outer.contains(x, y)
            })
    }
    pub(super) fn pixel(&self, x: i32, y: i32) -> u8 {
        let x = f64::from(x);
        let y = f64::from(y);
        let corners = [
            self.local(x, y),
            self.local(x + 1.0, y),
            self.local(x, y + 1.0),
            self.local(x + 1.0, y + 1.0),
        ];
        let bounds = Bounds {
            left: corners.iter().map(|p| p.0).fold(f64::INFINITY, f64::min),
            top: corners.iter().map(|p| p.1).fold(f64::INFINITY, f64::min),
            right: corners
                .iter()
                .map(|p| p.0)
                .fold(f64::NEG_INFINITY, f64::max),
            bottom: corners
                .iter()
                .map(|p| p.1)
                .fold(f64::NEG_INFINITY, f64::max),
        };
        if self.outer.disjoint(bounds) {
            return 0;
        }
        if let Some(inner) = self.inner {
            if corners.iter().all(|&(x, y)| inner.strictly_contains(x, y)) {
                return 0;
            }
        }
        if self.pattern.is_none()
            && corners.iter().all(|&(x, y)| self.outer.contains(x, y))
            && self.inner.is_none_or(|inner| inner.disjoint(bounds))
        {
            return 255;
        }
        let mut covered = 0;
        for sy in 0..SAMPLES {
            for sx in 0..SAMPLES {
                let (px, py) = self.local(
                    x + (f64::from(sx) + 0.5) / f64::from(SAMPLES),
                    y + (f64::from(sy) + 0.5) / f64::from(SAMPLES),
                );
                covered += u32::from(
                    self.outer.contains(px, py)
                        && self
                            .inner
                            .is_none_or(|inner| !inner.strictly_contains(px, py))
                        && self
                            .pattern
                            .as_ref()
                            .is_none_or(|pattern| pattern.contains(px, py)),
                );
            }
        }
        ((covered * 255 + SAMPLE_COUNT / 2) / SAMPLE_COUNT) as u8
    }

    pub(super) fn fill(&self, pixels: &mut [u8], origin: (i32, i32), size: (usize, usize)) {
        assert_eq!(pixels.len(), size.0 * size.1);
        if !self.fill_axis_aligned(pixels, origin, size) {
            self.fill_reference(pixels, origin, size);
        }
    }

    /// The per-pixel recipe every faster route must reproduce byte for byte.
    pub(super) fn fill_reference(
        &self,
        pixels: &mut [u8],
        origin: (i32, i32),
        size: (usize, usize),
    ) {
        assert_eq!(pixels.len(), size.0 * size.1);
        for y in 0..size.1 {
            for x in 0..size.0 {
                pixels[y * size.0 + x] = self.pixel(origin.0 + x as i32, origin.1 + y as i32);
            }
        }
    }

    /// Exact separable route for axis-aligned linear maps without a pattern.
    ///
    /// With `b == c == 0` a local x depends on the device x alone (the other
    /// product is a signed zero, which no comparison below can observe), so
    /// every predicate in [`Self::pixel`] splits into a column part and a row
    /// part. Columns and rows are classified once per tile:
    /// - `Zero`: the pixel AABB misses the outer bounds on that axis, the
    ///   first test of [`RoundedBox::disjoint`], so the pixel is 0;
    /// - `Core`/`CoreFar`: every corner and sample on that axis lies in the
    ///   straight span of the outer box (its corner term is exactly 0) and,
    ///   for a stroke, likewise in the inner box's straight span (`Core`) or
    ///   wholly outside it (`CoreFar`). The pixel then depends on the other
    ///   axis only.
    ///
    /// A row of class `Core`/`CoreFar` is therefore identical to every other
    /// row of the same class, and in any row a column run of one such class
    /// holds a single value. Only pixels whose row AND column are `Other`
    /// (the corner arcs) and one representative per run are evaluated, with
    /// the same comparisons as [`Self::pixel`]; area samples come from
    /// per-column/per-row tables instead of 256 inverse maps per pixel.
    fn fill_axis_aligned(
        &self,
        pixels: &mut [u8],
        origin: (i32, i32),
        size: (usize, usize),
    ) -> bool {
        let [a, b, c, d] = self.adjugate;
        if b != 0.0 || c != 0.0 || self.pattern.is_some() {
            return false;
        }
        let (width, height) = size;
        if width == 0 || height == 0 {
            return true;
        }
        let edges = |start: i32, count: usize, scale: f64, phase: f64| -> Vec<f64> {
            (0..=count)
                .map(|k| scale * (f64::from(start + k as i32) - phase))
                .collect()
        };
        let ex = edges(origin.0, width, a, self.phase[0]);
        let ey = edges(origin.1, height, d, self.phase[1]);
        let outer = self.outer;
        let inner = self.inner;
        let x_axis = |bounds: Bounds| (bounds.left, bounds.right);
        let y_axis = |bounds: Bounds| (bounds.top, bounds.bottom);
        let classify = |lo: f64, hi: f64, axis: fn(Bounds) -> (f64, f64)| -> Lane {
            let (ol, or) = axis(outer.bounds);
            if hi < ol || lo > or {
                return Lane::Zero;
            }
            if !(lo >= ol + outer.radius && hi <= or - outer.radius) {
                return Lane::Other;
            }
            let Some(inner) = inner else {
                return Lane::Core;
            };
            let (il, ir) = axis(inner.bounds);
            if lo > il && hi < ir && lo >= il + inner.radius && hi <= ir - inner.radius {
                Lane::Core
            } else if hi < il || lo > ir {
                Lane::CoreFar
            } else {
                Lane::Other
            }
        };
        let span = |e: &[f64], k: usize| (e[k].min(e[k + 1]), e[k].max(e[k + 1]));
        let columns: Vec<Lane> = (0..width)
            .map(|i| {
                let (lo, hi) = span(&ex, i);
                classify(lo, hi, x_axis)
            })
            .collect();
        let rows: Vec<Lane> = (0..height)
            .map(|j| {
                let (lo, hi) = span(&ey, j);
                classify(lo, hi, y_axis)
            })
            .collect();
        // Column runs of one lane; a run is filled at once when its value is
        // known for the row.
        let mut runs: Vec<(usize, usize, Lane)> = Vec::new();
        for (i, &lane) in columns.iter().enumerate() {
            match runs.last_mut() {
                Some(run) if run.2 == lane => run.1 = i + 1,
                _ => runs.push((i, i + 1, lane)),
            }
        }
        let mut column_samples: Vec<Option<SampleAxis>> = vec![None; width];
        let mut row_samples: Vec<Option<SampleAxis>> = vec![None; height];
        // First filled row of each lane, for verbatim reuse.
        let mut core_row: [Option<usize>; 2] = [None, None];
        for j in 0..height {
            let lane = rows[j];
            if lane == Lane::Zero {
                pixels[j * width..(j + 1) * width].fill(0);
                continue;
            }
            let reuse = match lane {
                Lane::Core => Some(0),
                Lane::CoreFar => Some(1),
                _ => None,
            };
            if let Some(slot) = reuse
                && let Some(source) = core_row[slot]
            {
                pixels.copy_within(source * width..(source + 1) * width, j * width);
                continue;
            }
            let row = &mut pixels[j * width..(j + 1) * width];
            let y = (ey[j], ey[j + 1]);
            for &(start, end, column_lane) in &runs {
                match column_lane {
                    Lane::Zero => row[start..end].fill(0),
                    Lane::Core | Lane::CoreFar => {
                        let value = self.pixel_separable(
                            (ex[start], ex[start + 1]),
                            y,
                            (origin.0 + start as i32, origin.1 + j as i32),
                            &mut column_samples[start],
                            &mut row_samples[j],
                        );
                        row[start..end].fill(value);
                    }
                    Lane::Other => {
                        for i in start..end {
                            row[i] = self.pixel_separable(
                                (ex[i], ex[i + 1]),
                                y,
                                (origin.0 + i as i32, origin.1 + j as i32),
                                &mut column_samples[i],
                                &mut row_samples[j],
                            );
                        }
                    }
                }
            }
            if let Some(slot) = reuse {
                core_row[slot] = Some(j);
            }
        }
        true
    }

    /// [`Self::pixel`] for an axis-aligned map: the same corner tests, then
    /// the same 16x16 area samples counted through per-axis bit masks.
    fn pixel_separable(
        &self,
        x: (f64, f64),
        y: (f64, f64),
        device: (i32, i32),
        column: &mut Option<SampleAxis>,
        row: &mut Option<SampleAxis>,
    ) -> u8 {
        let corners = [(x.0, y.0), (x.1, y.0), (x.0, y.1), (x.1, y.1)];
        let bounds = Bounds {
            left: x.0.min(x.1),
            top: y.0.min(y.1),
            right: x.0.max(x.1),
            bottom: y.0.max(y.1),
        };
        if self.outer.disjoint(bounds) {
            return 0;
        }
        if let Some(inner) = self.inner {
            if corners.iter().all(|&(x, y)| inner.strictly_contains(x, y)) {
                return 0;
            }
        }
        if corners.iter().all(|&(x, y)| self.outer.contains(x, y))
            && self.inner.is_none_or(|inner| inner.disjoint(bounds))
        {
            return 255;
        }
        let [a, _, _, d] = self.adjugate;
        let column = column.get_or_insert_with(|| {
            self.sample_axis(f64::from(device.0), a, self.phase[0], |b| (b.left, b.right))
        });
        let row = row.get_or_insert_with(|| {
            self.sample_axis(f64::from(device.1), d, self.phase[1], |b| (b.top, b.bottom))
        });
        let mut covered = 0;
        for sy in 0..SAMPLES as usize {
            let outer = shape_mask(self.outer, false, &column.outer, &row.outer, sy);
            let hole = match (self.inner, &column.inner, &row.inner) {
                (Some(inner), Some(cx), Some(cy)) => shape_mask(inner, true, cx, cy, sy),
                _ => 0,
            };
            covered += (outer & !hole).count_ones();
        }
        ((covered * 255 + SAMPLE_COUNT / 2) / SAMPLE_COUNT) as u8
    }

    fn sample_axis(
        &self,
        start: f64,
        scale: f64,
        phase: f64,
        axis: fn(Bounds) -> (f64, f64),
    ) -> SampleAxis {
        let mut coords = [0.0; SAMPLES as usize];
        for (s, coord) in coords.iter_mut().enumerate() {
            // Same expression as `pixel`: device sample, then `local`.
            let device = start + (f64::from(s as i32) + 0.5) / f64::from(SAMPLES);
            *coord = scale * (device - phase);
        }
        SampleAxis {
            outer: AxisMask::new(&coords, self.outer, false, axis),
            inner: self
                .inner
                .map(|inner| AxisMask::new(&coords, inner, true, axis)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Zero,
    Core,
    CoreFar,
    Other,
}

/// One pixel's 16 samples along one axis, against one rounded box.
#[derive(Clone)]
struct AxisMask {
    /// Samples inside the box's bounds on this axis (strict for holes).
    inside: u16,
    /// The corner term of `RoundedBox::inside` per sample.
    term: [f64; SAMPLES as usize],
    /// Every in-bounds sample has a zero corner term.
    straight: bool,
    /// In-bounds samples that pass with a zero term on the other axis.
    with_straight_other: u16,
}

#[derive(Clone)]
struct SampleAxis {
    outer: AxisMask,
    inner: Option<AxisMask>,
}

fn corner_value(shape: RoundedBox, p: f64, q: f64) -> f64 {
    if shape.bevel {
        p + q
    } else {
        p * p + q * q
    }
}

fn corner_passes(shape: RoundedBox, strict: bool, value: f64) -> bool {
    let limit = if shape.bevel {
        shape.radius
    } else {
        shape.radius * shape.radius
    };
    if strict {
        value < limit
    } else {
        value <= limit
    }
}

impl AxisMask {
    fn new(
        coords: &[f64; SAMPLES as usize],
        shape: RoundedBox,
        strict: bool,
        axis: fn(Bounds) -> (f64, f64),
    ) -> Self {
        let (lo, hi) = axis(shape.bounds);
        let mut inside = 0u16;
        let mut term = [0.0; SAMPLES as usize];
        let mut straight = true;
        let mut with_straight_other = 0u16;
        for (s, &v) in coords.iter().enumerate() {
            // The bounds and corner-term expressions of `RoundedBox::inside`.
            if (strict && (v <= lo || v >= hi)) || v < lo || v > hi {
                continue;
            }
            inside |= 1 << s;
            let t = (lo + shape.radius - v)
                .max(0.0)
                .max(v - (hi - shape.radius));
            term[s] = t;
            straight &= t == 0.0;
            if shape.radius == 0.0 || corner_passes(shape, strict, corner_value(shape, t, 0.0)) {
                with_straight_other |= 1 << s;
            }
        }
        Self {
            inside,
            term,
            straight,
            with_straight_other,
        }
    }
}

/// Columns of sample row `sy` that lie in `shape`. Equal to evaluating
/// `RoundedBox::inside` per sample: a zero term (of either sign) adds
/// exactly zero, and addition is commutative.
fn shape_mask(shape: RoundedBox, strict: bool, x: &AxisMask, y: &AxisMask, sy: usize) -> u16 {
    if y.inside & (1 << sy) == 0 {
        return 0;
    }
    if shape.radius == 0.0 {
        return x.inside;
    }
    let qy = y.term[sy];
    if qy == 0.0 {
        return x.with_straight_other;
    }
    if x.straight {
        return if corner_passes(shape, strict, corner_value(shape, 0.0, qy)) {
            x.inside
        } else {
            0
        };
    }
    let mut mask = 0u16;
    for sx in 0..SAMPLES as usize {
        if x.inside & (1 << sx) != 0
            && corner_passes(shape, strict, corner_value(shape, x.term[sx], qy))
        {
            mask |= 1 << sx;
        }
    }
    mask
}

#[cfg(test)]
#[path = "rounded_stroke_kernel_tests.rs"]
mod tests;
