//! Opaque images on pixel-aligned rectangles, drawn as a copy of rows.
//!
//! The general route samples the image through the shader pipeline for
//! every pixel of every frame, and blends the result against the
//! destination. An image that is drawn again at the same size has the same
//! pixels each time, and an opaque one replaces the destination outright.
//!
//! So the second time an image is drawn at one size, this module renders it
//! once, through the very paint the general route uses, into a copy of
//! exactly its device pixels. When every pixel of that copy is opaque, this
//! and every later draw at that size copies rows from it. The whole-pixel
//! position of a draw does not change its pixels (that is what the general
//! route's paint guarantees), so one copy serves every position.
//!
//! Only draws whose shape this module reproduces exactly are taken: a
//! scale-and-translate transform, a rectangle whose device edges sit on
//! pixel boundaries, and a plain rectangular clip.

use std::cell::RefCell;

use skia_safe::{AlphaType, Canvas, ImageInfo, Matrix, Rect};

use super::gradient_fill::{self, Area};
use super::paint_convert;
use crate::EffectCache;

/// A copy larger than this is not kept.
const COPY_BYTES: usize = 32 << 20;
/// All kept copies together stay under this.
const KEPT_BYTES: usize = 96 << 20;
/// How many sizes are remembered as seen once or as not opaque.
const NOTES: usize = 512;

/// One image at one size: the image, the target's pixel format, the size of
/// the copy, and the image's geometry within its first device pixel.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    image: u32,
    format: skia_safe::ColorType,
    size: (i32, i32),
    geometry: [u32; 4],
    lead: (i32, i32),
}

enum Kept {
    /// Drawn once at this size so far.
    Seen,
    /// Rendered, and not opaque everywhere: the general route draws it.
    Blended,
    /// Rendered and opaque: these are its device pixels.
    Opaque(skia_safe::Image),
}

struct Entry {
    key: Key,
    kept: Kept,
    used: u64,
}

#[derive(Default)]
struct Copies {
    entries: Vec<Entry>,
    clock: u64,
}

thread_local! {
    static COPIES: RefCell<Copies> = RefCell::new(Copies::default());
}

/// An image draw this module takes.
pub(super) struct Plan {
    copy: skia_safe::Image,
    /// The device pixel of the copy's first pixel.
    origin: (i32, i32),
}

impl Plan {
    /// Draw the image. The clip of `canvas` bounds it as it would the
    /// general route.
    pub(super) fn draw(&self, canvas: &Canvas) {
        #[cfg(test)]
        TAKEN.set(TAKEN.get() + 1);
        canvas.save();
        canvas.reset_matrix();
        canvas.draw_image(
            &self.copy,
            (self.origin.0 as f32, self.origin.1 as f32),
            None,
        );
        canvas.restore();
    }
}

/// The copy of `image` to draw into `dst` on `canvas`, when this is a draw
/// this module takes and the copy exists or is due.
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn plan(
    canvas: &Canvas,
    image: &skia_safe::Image,
    dst: Rect,
    effects: &mut EffectCache,
) -> Option<Plan> {
    if !matches!(gradient_fill::area(canvas, dst), Area::Pixels(_)) {
        return None;
    }
    if canvas
        .image_info()
        .color_space()
        .is_some_and(|space| !space.is_srgb())
    {
        return None;
    }
    let whole = gradient_fill::device_rect(canvas, dst)?;
    let size = (whole.width(), whole.height());
    let bytes = (size.0 as usize)
        .checked_mul(size.1 as usize)?
        .checked_mul(4)?;
    if bytes > COPY_BYTES {
        return None;
    }
    let rect = openapp_geo::space::Rect::new(dst.left, dst.top, dst.width(), dst.height());
    let matrix = canvas.local_to_device_as_3x3();
    if !paint_convert::image_placeable(rect, &matrix) {
        return None;
    }
    let (canonical, integer) = paint_convert::image_placement(image, rect, &matrix);
    let mut m = [0.0f32; 9];
    canonical.get_9(&mut m);
    // The rectangle starts on the pixel the placement names, or (an edge a
    // hair under a boundary) on the next one.
    let lead = (whole.left - integer.0 as i32, whole.top - integer.1 as i32);
    let key = Key {
        image: image.unique_id(),
        format: canvas.image_info().color_type(),
        size,
        geometry: [
            m[0].to_bits(),
            m[4].to_bits(),
            m[2].to_bits(),
            m[5].to_bits(),
        ],
        lead,
    };
    COPIES.with_borrow_mut(|copies| {
        copies.clock += 1;
        let clock = copies.clock;
        let Some(entry) = copies.entries.iter_mut().find(|entry| entry.key == key) else {
            copies.note(key, Kept::Seen);
            return None;
        };
        entry.used = clock;
        if matches!(entry.kept, Kept::Seen) {
            entry.kept = match render(canvas, image, &canonical, lead, size, effects) {
                Some(copy) => Kept::Opaque(copy),
                None => Kept::Blended,
            };
            copies.trim();
        }
        let entry = copies.entries.iter().find(|entry| entry.key == key)?;
        match &entry.kept {
            Kept::Opaque(copy) => Some(Plan {
                copy: copy.clone(),
                origin: (whole.left, whole.top),
            }),
            Kept::Seen | Kept::Blended => None,
        }
    })
}

impl Copies {
    fn note(&mut self, key: Key, kept: Kept) {
        self.entries.push(Entry {
            key,
            kept,
            used: self.clock,
        });
        self.trim();
    }

    /// Drop the least recently used notes and copies over the limits.
    fn trim(&mut self) {
        let held = |kept: &Kept| match kept {
            Kept::Opaque(copy) => copy.width() as usize * copy.height() as usize * 4,
            Kept::Seen | Kept::Blended => 0,
        };
        loop {
            let bytes: usize = self.entries.iter().map(|entry| held(&entry.kept)).sum();
            let notes = self
                .entries
                .iter()
                .filter(|entry| held(&entry.kept) == 0)
                .count();
            let over_bytes = bytes > KEPT_BYTES;
            if !over_bytes && notes <= NOTES {
                return;
            }
            let oldest = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| (held(&entry.kept) > 0) == over_bytes)
                .min_by_key(|(_, entry)| entry.used)
                .map(|(index, _)| index);
            match oldest {
                Some(index) => {
                    self.entries.swap_remove(index);
                }
                None => return,
            }
        }
    }
}

/// Render `image` as the general route would at a whole-pixel position, and
/// return the pixels when all of them are opaque.
fn render(
    canvas: &Canvas,
    image: &skia_safe::Image,
    canonical: &Matrix,
    lead: (i32, i32),
    size: (i32, i32),
    effects: &mut EffectCache,
) -> Option<skia_safe::Image> {
    let target = canvas.image_info();
    let info = ImageInfo::new(
        size,
        target.color_type(),
        AlphaType::Premul,
        target.color_space(),
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None)?;
    // The copy's first pixel is the rectangle's first pixel, `lead` pixels
    // past the one the image's geometry is measured from.
    let paint = paint_convert::placed_image_paint(
        image,
        canonical,
        (-f64::from(lead.0), -f64::from(lead.1)),
        &Matrix::new_identity(),
        effects,
    );
    surface
        .canvas()
        .draw_rect(Rect::from_wh(size.0 as f32, size.1 as f32), &paint);
    let pixels = surface.peek_pixels()?;
    let row_bytes = pixels.row_bytes();
    let bytes = pixels.bytes()?;
    let width = size.0 as usize * 4;
    let mut packed = Vec::with_capacity(width * size.1 as usize);
    for row in bytes.chunks(row_bytes).take(size.1 as usize) {
        let row = &row[..width];
        let (texels, _) = row.as_chunks::<4>();
        if texels.iter().any(|texel| texel[3] != 255) {
            return None;
        }
        packed.extend_from_slice(row);
    }
    skia_safe::images::raster_from_data(
        &info.with_alpha_type(AlphaType::Opaque),
        skia_safe::Data::new_copy(&packed),
        width,
    )
}

#[cfg(test)]
thread_local! {
    /// Draws this module took on this thread.
    static TAKEN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Forget every copy and note on this thread.
#[cfg(test)]
fn forget() {
    COPIES.with_borrow_mut(|copies| *copies = Copies::default());
    TAKEN.set(0);
}

#[cfg(test)]
#[path = "image_fill_tests.rs"]
mod tests;
