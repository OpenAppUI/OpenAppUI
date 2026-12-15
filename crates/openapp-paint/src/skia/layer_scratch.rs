//! Reusable backing stores for raster opacity layers, and the exact extent
//! of what a layer drew.
//!
//! A layer's backing follows the receiving window (so coordinates, clips and
//! quantization match the parent exactly). Allocating, clearing and blending
//! a whole window per layer costs far more than the layer's content, so:
//!
//! * a finished layer's surface is wiped (only where it has ink) and kept for
//!   the next layer — every pooled surface is fully transparent;
//! * composition covers only the layer's ink bounds. Outside them every
//!   source pixel is transparent black, which source-over leaves the
//!   destination byte for byte unchanged by, so the result is the same as
//!   blending the whole window.

use skia_safe::{IRect, Surface};

/// Surfaces kept between layers (nesting deeper than this allocates).
const KEEP: usize = 4;
/// A backing starts on a multiple of this many pixels of the surface under
/// it, so position-dependent patterns (ordered dither) keep their phase.
const ORIGIN_GRID: i32 = 16;
/// A backing's sides are multiples of this, so layers of nearly the same
/// size share pooled surfaces.
const SIZE_GRID: i32 = 64;
/// The pool may always hold this many bytes, whatever was returned last.
const POOL_FLOOR: usize = 4 << 20;

/// The backing for a layer confined to `confined` on a surface of `parent`
/// pixels: where its first pixel sits and how large it is. The whole parent
/// when a smaller backing would save less than a quarter of it.
pub(crate) fn backing(confined: IRect, parent: (i32, i32)) -> ((i32, i32), (i32, i32)) {
    let whole = ((0, 0), parent);
    let left = confined.left.div_euclid(ORIGIN_GRID) * ORIGIN_GRID;
    let top = confined.top.div_euclid(ORIGIN_GRID) * ORIGIN_GRID;
    let up = |length: i32| (length + SIZE_GRID - 1).div_euclid(SIZE_GRID) * SIZE_GRID;
    let (width, height) = (up(confined.right - left), up(confined.bottom - top));
    let (area, parent_area) = (
        i64::from(width) * i64::from(height),
        i64::from(parent.0) * i64::from(parent.1),
    );
    if left < 0 || top < 0 || width <= 0 || height <= 0 || area * 4 > parent_area * 3 {
        return whole;
    }
    ((left, top), (width, height))
}

#[derive(Default)]
pub(crate) struct LayerScratch {
    /// Fully transparent surfaces at save depth 1 with no clip or matrix.
    free: Vec<Surface>,
    used_this_frame: bool,
    /// Test oracle: layers take the unpooled whole-window route.
    #[cfg(test)]
    pub(crate) reference: bool,
}

impl LayerScratch {
    /// A fully transparent surface of exactly `size`, if one is pooled.
    pub(crate) fn take(&mut self, size: (i32, i32)) -> Option<Surface> {
        self.used_this_frame = true;
        let at = self
            .free
            .iter()
            .position(|surface| (surface.width(), surface.height()) == size)?;
        Some(self.free.swap_remove(at))
    }

    /// Return a surface that is fully transparent again and whose canvas is
    /// back at save depth 1 without clip or matrix. The pool keeps the most
    /// recently returned surfaces.
    pub(crate) fn give(&mut self, surface: Surface) {
        let bytes = |surface: &Surface| surface.width() as usize * surface.height() as usize * 4;
        // Room for a nested pair of this size; small layers share the rest.
        let budget = (bytes(&surface) * 2).max(POOL_FLOOR);
        self.free.push(surface);
        while self.free.len() > KEEP || self.free.iter().map(bytes).sum::<usize>() > budget {
            self.free.remove(0);
        }
    }

    /// Bytes of pixel storage the pool holds.
    #[cfg(test)]
    pub(crate) fn pooled_bytes(&self) -> usize {
        self.free
            .iter()
            .map(|surface| surface.width() as usize * surface.height() as usize * 4)
            .sum()
    }

    /// Frame boundary: a frame without layers releases the pool.
    pub(crate) fn end_frame(&mut self) {
        if !std::mem::take(&mut self.used_this_frame) {
            self.free.clear();
        }
    }

    /// Whether layers may use pooled surfaces and ink-bounded composition.
    pub(crate) fn enabled(&self) -> bool {
        #[cfg(test)]
        if self.reference {
            return false;
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn pooled(&self) -> usize {
        self.free.len()
    }
}

/// Whether any byte of `bytes` is nonzero.
fn any_ink(bytes: &[u8]) -> bool {
    let mut chunks = bytes.chunks_exact(64);
    for chunk in &mut chunks {
        // A fixed-size OR fold vectorizes; the exit test is per 16 pixels.
        if chunk.iter().fold(0u8, |acc, &b| acc | b) != 0 {
            return true;
        }
    }
    chunks.remainder().iter().any(|&b| b != 0)
}

/// The smallest pixel rectangle inside `within` that contains every
/// non-transparent-black pixel of a 4-byte-per-pixel store (`None`: no ink).
/// `within` must lie inside the store.
pub(crate) fn ink_bounds(bytes: &[u8], row_bytes: usize, within: IRect) -> Option<IRect> {
    if within.is_empty() || within.left < 0 || within.top < 0 {
        return None;
    }
    let (left, right) = (within.left as usize, within.right as usize);
    let (top, bottom) = (within.top as usize, within.bottom as usize);
    if right * 4 > row_bytes || (bottom - 1) * row_bytes + right * 4 > bytes.len() {
        return None;
    }
    let span =
        |y: usize, from: usize, to: usize| &bytes[y * row_bytes + from * 4..y * row_bytes + to * 4];
    let first = (top..bottom).find(|&y| any_ink(span(y, left, right)))?;
    let last = (first..bottom)
        .rev()
        .find(|&y| any_ink(span(y, left, right)))
        .unwrap_or(first);
    // Columns: per row only the part outside the bounds found so far can
    // widen them.
    let (mut min_x, mut max_x) = (right, left);
    for y in first..=last {
        if min_x > left {
            let head = span(y, left, min_x);
            if any_ink(head)
                && let Some(i) = head.chunks_exact(4).position(|px| px != [0, 0, 0, 0])
            {
                min_x = left + i;
            }
        }
        let from = max_x.max(min_x);
        if from < right {
            let tail = span(y, from, right);
            if any_ink(tail)
                && let Some(i) = tail.chunks_exact(4).rposition(|px| px != [0, 0, 0, 0])
            {
                max_x = from + i + 1;
            }
        }
    }
    (min_x < max_x).then(|| IRect::new(min_x as i32, first as i32, max_x as i32, last as i32 + 1))
}

#[cfg(test)]
#[path = "layer_scratch_tests.rs"]
mod tests;
