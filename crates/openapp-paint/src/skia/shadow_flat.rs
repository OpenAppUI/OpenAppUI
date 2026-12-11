//! Shadows already blended over one flat colour.
//!
//! A shadow is a blit of a translucent template: every pixel under it is
//! read, blended and written back. Where the pixels under it are a flat
//! background that has not been written yet (see `deferred_fill`), each of
//! them is that one colour, so the result is the template blended over that
//! colour: the same picture wherever the shadow lands. This module keeps
//! that picture, made by the very blit the template would have got, so such
//! pixels are written once, as a copy, and their background never.

use std::cell::RefCell;

use skia_safe::{AlphaType, IRect, ImageInfo};

use super::gradient_fill;
use crate::shadow_cache::{ShadowRaster, ShadowTiles};

/// All kept pictures together stay under this: what the shadow cache may
/// hold in templates, since each picture here is made from one of them.
const KEPT_BYTES: usize = crate::shadow_cache::DEFAULT_BUDGET_BYTES;

/// A picture not asked for during this many lookups is dropped, or during
/// [`IDLE_ROUNDS`] times the number of pictures kept when that is more.
///
/// A picture is asked for once each time its shadow is drawn, so a frame
/// asks for each picture on screen about once. One that has gone unasked
/// for several frames' worth of lookups belongs to a shadow that scrolled
/// away or changed, and its template may be gone from the shadow cache, in
/// which case nothing can ask for it again.
const IDLE_LOOKUPS: u64 = 256;
/// See [`IDLE_LOOKUPS`].
const IDLE_ROUNDS: u64 = 4;

struct Entry {
    /// The template's image, the target's pixel format, the colour under it.
    key: (u32, skia_safe::ColorType, [u8; 4]),
    over: ShadowRaster,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Kept {
    entries: Vec<Entry>,
    clock: u64,
}

impl Kept {
    /// Drop the pictures no shadow has asked for lately ([`IDLE_LOOKUPS`]).
    fn drop_idle(&mut self) {
        let idle = IDLE_LOOKUPS.max(IDLE_ROUNDS * self.entries.len() as u64);
        let clock = self.clock;
        self.entries.retain(|entry| clock - entry.used <= idle);
    }

    #[cfg(test)]
    fn bytes(&self) -> usize {
        self.entries.iter().map(|entry| entry.bytes).sum()
    }
}

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::new(Kept::default());
}

/// `raster` as it comes out blended over pixels of `under` on a target like
/// `target`: the same template with opaque images. `None` when the target is
/// not one whose pixels this module can write.
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn over_flat(
    raster: &ShadowRaster,
    under: [u8; 4],
    target: &ImageInfo,
) -> Option<ShadowRaster> {
    if target.color_space().is_some_and(|space| !space.is_srgb()) {
        return None;
    }
    let key = (raster.image.unique_id(), target.color_type(), under);
    KEPT.with_borrow_mut(|kept| {
        kept.clock += 1;
        let clock = kept.clock;
        kept.drop_idle();
        if let Some(entry) = kept.entries.iter_mut().find(|entry| entry.key == key) {
            entry.used = clock;
            return Some(entry.over.clone());
        }
        let blend = |image: &skia_safe::Image| blended(image, under, target);
        let part = |image: &Option<skia_safe::Image>| match image {
            Some(image) => blend(image).map(Some),
            None => Some(None),
        };
        let over = ShadowRaster {
            image: blend(&raster.image)?,
            tiles: ShadowTiles {
                across: part(&raster.tiles.across)?,
                down: part(&raster.tiles.down)?,
                centre: part(&raster.tiles.centre)?,
            },
            ..raster.clone()
        };
        let bytes = [
            Some(&over.image),
            over.tiles.across.as_ref(),
            over.tiles.down.as_ref(),
            over.tiles.centre.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|image| image.width() as usize * image.height() as usize * 4)
        .sum();
        kept.entries.push(Entry {
            key,
            over: over.clone(),
            bytes,
            used: clock,
        });
        while kept.entries.len() > 1
            && kept.entries.iter().map(|entry| entry.bytes).sum::<usize>() > KEPT_BYTES
        {
            let oldest = kept
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(index, _)| index)?;
            kept.entries.swap_remove(oldest);
        }
        Some(over)
    })
}

/// `image` blitted over pixels of `under`, by the blit a shadow template
/// gets, as an opaque image.
fn blended(
    image: &skia_safe::Image,
    under: [u8; 4],
    target: &ImageInfo,
) -> Option<skia_safe::Image> {
    let size = (image.width(), image.height());
    let info = ImageInfo::new(
        size,
        target.color_type(),
        AlphaType::Premul,
        target.color_space(),
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None)?;
    if !gradient_fill::store_flat(&mut surface, IRect::from_wh(size.0, size.1), under) {
        return None;
    }
    surface
        .canvas()
        .draw_image(image, (0.0, 0.0), Some(&skia_safe::Paint::default()));
    let pixels = surface.peek_pixels()?;
    let row_bytes = pixels.row_bytes();
    let bytes = pixels.bytes()?;
    let width = size.0 as usize * 4;
    let rows = || bytes.chunks(row_bytes).take(size.1 as usize);
    let opaque = rows().all(|row| {
        let (texels, _) = row[..width].as_chunks::<4>();
        texels.iter().all(|texel| texel[3] == 255)
    });
    if !opaque {
        return None;
    }
    // Tightly packed rows are copied once, straight into the image.
    let data = if row_bytes == width {
        skia_safe::Data::new_copy(&bytes[..width * size.1 as usize])
    } else {
        let mut packed = Vec::with_capacity(width * size.1 as usize);
        for row in rows() {
            packed.extend_from_slice(&row[..width]);
        }
        skia_safe::Data::new_copy(&packed)
    };
    skia_safe::images::raster_from_data(&info.with_alpha_type(AlphaType::Opaque), data, width)
}

thread_local! {
    /// Templates and the bounds of their shadow, most recently used last.
    static INK: RefCell<Vec<(u32, Option<IRect>)>> = const { RefCell::new(Vec::new()) };
}

/// How many templates' bounds are remembered.
const INK_KEPT: usize = 128;

/// The smallest rectangle of `image` outside which every pixel is fully
/// transparent: a shadow template fades to nothing before its edge. `None`
/// when the image is opaque or its pixels cannot be read, and then all of
/// it counts.
///
/// A stretched template repeats one column and one row, so the stretch
/// lengthens the rectangle without changing what lies outside it.
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn ink_bounds(image: &skia_safe::Image) -> Option<IRect> {
    if image.is_opaque() {
        return None;
    }
    let id = image.unique_id();
    INK.with_borrow_mut(|known| {
        if let Some(at) = known.iter().position(|(known, _)| *known == id) {
            let entry = known.remove(at);
            known.push(entry);
            return entry.1;
        }
        let bounds = measure(image);
        if known.len() == INK_KEPT {
            known.remove(0);
        }
        known.push((id, bounds));
        bounds
    })
}

fn measure(image: &skia_safe::Image) -> Option<IRect> {
    let pixels = image.peek_pixels()?;
    let info = pixels.info();
    if info.bytes_per_pixel() != 4
        || !matches!(
            info.color_type(),
            skia_safe::ColorType::RGBA8888 | skia_safe::ColorType::BGRA8888
        )
    {
        return None;
    }
    let (width, height) = (info.width() as usize, info.height() as usize);
    let row_bytes = pixels.row_bytes();
    let bytes = pixels.bytes()?;
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0usize, 0usize);
    for (y, row) in bytes.chunks(row_bytes).take(height).enumerate() {
        let (texels, _) = row[..width * 4].as_chunks::<4>();
        let Some(first) = texels.iter().position(|texel| texel[3] != 0) else {
            continue;
        };
        let last = texels
            .iter()
            .rposition(|texel| texel[3] != 0)
            .unwrap_or(first);
        left = left.min(first);
        right = right.max(last + 1);
        top = top.min(y);
        bottom = y + 1;
    }
    // Nothing at all: an empty rectangle, and nothing is drawn.
    Some(if right <= left {
        IRect::new_empty()
    } else {
        IRect::from_ltrb(left as i32, top as i32, right as i32, bottom as i32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(shade: u8) -> ShadowRaster {
        let info = ImageInfo::new_n32_premul((64, 64), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(90, shade, shade, shade));
        ShadowRaster::for_test(surface.image_snapshot(), 0.0, 0.0, 64.0, 64.0)
    }

    /// Pictures of shadows that stopped being drawn are dropped, and the
    /// ones drawn every frame stay the same pictures. A scroll through many
    /// shadows leaves only what is on screen, well under the byte cap.
    #[test]
    fn pictures_of_shadows_no_longer_drawn_are_dropped() {
        let target = ImageInfo::new_n32_premul((8, 8), None);
        let under = [250, 250, 250, 255];
        let shown: Vec<ShadowRaster> = (0..3).map(template).collect();
        let first: Vec<u32> = shown
            .iter()
            .map(|raster| {
                over_flat(raster, under, &target)
                    .expect("kept")
                    .image
                    .unique_id()
            })
            .collect();
        // Scroll past 500 other shadows, each drawn for a few frames, with
        // the three shown ones drawn every frame.
        let mut most = 0;
        for shade in 0..500u32 {
            let passing = template((shade % 250) as u8 + 3);
            for _ in 0..3 {
                over_flat(&passing, under, &target).expect("kept");
                for (raster, was) in shown.iter().zip(&first) {
                    let again = over_flat(raster, under, &target).expect("kept");
                    assert_eq!(
                        again.image.unique_id(),
                        *was,
                        "a shown shadow was blended again"
                    );
                }
            }
            most = most.max(KEPT.with_borrow(|kept| kept.entries.len()));
        }
        assert!(most <= 3 + IDLE_LOOKUPS as usize, "{most} pictures kept");
        // The scroll is over: frames draw the shown shadows alone.
        for _ in 0..IDLE_LOOKUPS {
            for raster in &shown {
                over_flat(raster, under, &target).expect("kept");
            }
        }
        KEPT.with_borrow(|kept| {
            assert_eq!(kept.entries.len(), shown.len());
            assert!(kept.bytes() < KEPT_BYTES / 100, "{} bytes", kept.bytes());
        });
    }
}
