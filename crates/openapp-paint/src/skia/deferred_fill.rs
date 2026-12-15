//! Opaque fills whose drawing is held back until something needs the pixels.
//!
//! A large opaque background is often mostly covered by what is drawn next:
//! a page over a workspace, panels over a content area, the first background
//! over the frame's own clear. Drawing it at once writes pixels that are
//! replaced a moment later.
//!
//! So such a fill is recorded with the pixels it still owes. Every later
//! operation says which pixels it may touch and which it replaces outright:
//! owed pixels it may touch without replacing are written just before it
//! draws, owed pixels it replaces are never written, and the rest stay owed.
//! Whatever is still owed when the frame's pixels are read is written then.
//!
//! The rule that keeps this exact: no pixel is owed once a later operation
//! may have touched it. An owed pixel can therefore be written at any time
//! and shows exactly what drawing the fill at once would have shown.

use skia_safe::{IRect, Surface};

use super::gradient_fill::{self, Ramp};
use crate::ink::DeviceRect;

/// A fill smaller than this is drawn at once: there is too little to save.
pub(super) const WORTHWHILE: i64 = 1 << 16;
/// More owed pieces than this and the fill is written out in full: many
/// small pieces cost more to keep and to write than they can save.
const PIECES: usize = 32;
/// More fills than this at once and the oldest is written out.
const FILLS: usize = 4;

/// What a held-back fill writes.
#[derive(Clone)]
pub(crate) enum Ink {
    /// One colour, in the target's bytes.
    Flat([u8; 4]),
    /// An opaque linear gradient.
    Ramp(Ramp),
}

struct Fill {
    ink: Ink,
    /// The pixels still owed: disjoint rectangles.
    owed: Vec<DeviceRect>,
}

/// The fills currently held back for one target.
#[derive(Default)]
pub(crate) struct DeferredFills {
    fills: Vec<Fill>,
    /// Pixels written so far, and pixels held back so far.
    #[cfg(test)]
    pub(crate) tally: std::cell::Cell<(i64, i64)>,
    /// Pixels that got their final colour without their background being
    /// written first, so far: under a translucent fill or a shadow.
    #[cfg(test)]
    pub(crate) tinted: std::cell::Cell<i64>,
}

fn pixels(piece: DeviceRect) -> i64 {
    i64::from(piece.width()) * i64::from(piece.height())
}

fn write(surface: &mut Surface, ink: &Ink, piece: DeviceRect) {
    let area = IRect::from_ltrb(piece.left, piece.top, piece.right, piece.bottom);
    let wrote = match ink {
        Ink::Flat(pixel) => gradient_fill::store_flat(surface, area, *pixel),
        Ink::Ramp(ramp) => gradient_fill::store_ramp(surface, area, ramp),
    };
    // The target was checked for readable pixels when the fill was held back.
    assert!(wrote, "deferred fill: target refused owed pixels");
}

/// `from` without `cut`: at most four rectangles.
fn without(from: DeviceRect, cut: DeviceRect, out: &mut Vec<DeviceRect>) {
    let Some(shared) = from.intersection(cut) else {
        out.push(from);
        return;
    };
    let mut keep = |left, top, right, bottom| {
        let piece = DeviceRect::new(left, top, right, bottom);
        if !piece.is_empty() {
            out.push(piece);
        }
    };
    keep(from.left, from.top, from.right, shared.top);
    keep(from.left, shared.bottom, from.right, from.bottom);
    keep(from.left, shared.top, shared.left, shared.bottom);
    keep(shared.right, shared.top, from.right, shared.bottom);
}

impl DeferredFills {
    /// Hold back a fill of `area` with `ink`. `surface` is the target it
    /// would have been drawn on.
    pub(crate) fn hold(&mut self, surface: &mut Surface, area: DeviceRect, ink: Ink) {
        #[cfg(test)]
        self.tally
            .set((self.tally.get().0, self.tally.get().1 + pixels(area)));
        // The new fill replaces every pixel of its area: nothing older is
        // owed there any more, whatever the caller's own bookkeeping said.
        // This comes before anything is written out below, so that a fill
        // the new one covers is dropped and not written.
        let mut keep = Vec::new();
        for fill in &mut self.fills {
            if !fill
                .owed
                .iter()
                .any(|owed| owed.intersection(area).is_some())
            {
                continue;
            }
            keep.clear();
            for owed in fill.owed.drain(..) {
                without(owed, area, &mut keep);
            }
            std::mem::swap(&mut fill.owed, &mut keep);
        }
        self.fills.retain(|fill| !fill.owed.is_empty());
        // No two fills owe the same pixel, so the same colour again is more
        // of a fill already held (the rows of a striped table), and takes no
        // place of its own.
        if let Ink::Flat(pixel) = &ink
            && let Some(same) = self.fills.iter_mut().find(|fill| {
                matches!(&fill.ink, Ink::Flat(have) if have == pixel) && fill.owed.len() < PIECES
            })
        {
            same.owed.push(area);
            return;
        }
        if self.fills.len() == FILLS {
            let oldest = self.fills.remove(0);
            for piece in oldest.owed {
                self.wrote(piece);
                write(surface, &oldest.ink, piece);
            }
        }
        self.fills.push(Fill {
            ink,
            owed: vec![area],
        });
    }

    /// An operation is about to draw on `surface`. It may touch the pixels of
    /// `outer` outside `hole`, and replaces every pixel of `cover`.
    pub(crate) fn touch(
        &mut self,
        surface: &mut Surface,
        outer: DeviceRect,
        hole: Option<DeviceRect>,
        cover: Option<DeviceRect>,
    ) {
        let mut pieces = Vec::new();
        let mut due = Vec::new();
        let mut next = Vec::new();
        #[cfg(test)]
        let tally = &self.tally;
        let wrote = |piece: DeviceRect| {
            #[cfg(test)]
            tally.set((tally.get().0 + pixels(piece), tally.get().1));
            #[cfg(not(test))]
            let _ = piece;
        };
        self.fills.retain_mut(|fill| {
            pieces.clear();
            for owed in fill.owed.drain(..) {
                let Some(reached) = owed.intersection(outer) else {
                    pieces.push(owed);
                    continue;
                };
                // Drawing that only touches, across a good part of the
                // piece's width (a line of text on its background): the
                // whole rows are written. What is left stays in full-width
                // bands, which are few and fast to write, where exact
                // cutting would leave a strip at each end of every line.
                let wide = hole.is_none()
                    && cover.is_none()
                    && i64::from(reached.width()) * 4 >= i64::from(owed.width());
                let (outer, reached) = if wide {
                    let rows = DeviceRect::new(owed.left, reached.top, owed.right, reached.bottom);
                    (rows, rows)
                } else {
                    (outer, reached)
                };
                // Outside the operation's reach: still owed.
                without(owed, outer, &mut pieces);
                // Inside its hole: untouched, still owed.
                let inside_hole = hole.and_then(|hole| reached.intersection(hole));
                if let Some(untouched) = inside_hole {
                    pieces.push(untouched);
                }
                // Touched but not replaced: due now. Replaced: never written.
                due.clear();
                match inside_hole {
                    Some(untouched) => without(reached, untouched, &mut due),
                    None => due.push(reached),
                }
                if let Some(cover) = cover {
                    next.clear();
                    for piece in due.drain(..) {
                        without(piece, cover, &mut next);
                    }
                    std::mem::swap(&mut due, &mut next);
                }
                for piece in due.drain(..) {
                    wrote(piece);
                    write(surface, &fill.ink, piece);
                }
            }
            if pieces.len() > PIECES {
                for piece in pieces.drain(..) {
                    wrote(piece);
                    write(surface, &fill.ink, piece);
                }
            }
            std::mem::swap(&mut fill.owed, &mut pieces);
            !fill.owed.is_empty()
        });
    }

    /// The colours flat fills still owe under `area`, when together they owe
    /// every pixel of it.
    pub(crate) fn flats_under(&self, area: DeviceRect) -> Option<Vec<[u8; 4]>> {
        let mut colours = Vec::new();
        let mut owed_here = 0;
        for fill in &self.fills {
            let shared: i64 = fill
                .owed
                .iter()
                .filter_map(|owed| owed.intersection(area))
                .map(pixels)
                .sum();
            if shared == 0 {
                continue;
            }
            let Ink::Flat(colour) = fill.ink else {
                return None;
            };
            owed_here += shared;
            if !colours.contains(&colour) {
                colours.push(colour);
            }
        }
        (owed_here == pixels(area)).then_some(colours)
    }

    /// The pixels of `area` outside `hole` that flat fills still owe, each
    /// with its colour.
    pub(crate) fn flat_pieces(
        &self,
        area: DeviceRect,
        hole: Option<DeviceRect>,
    ) -> Vec<(DeviceRect, [u8; 4])> {
        let mut found = Vec::new();
        let mut pieces = Vec::new();
        for fill in &self.fills {
            let Ink::Flat(colour) = fill.ink else {
                continue;
            };
            for owed in &fill.owed {
                let Some(shared) = owed.intersection(area) else {
                    continue;
                };
                pieces.clear();
                match hole {
                    Some(hole) => without(shared, hole, &mut pieces),
                    None => pieces.push(shared),
                }
                found.extend(pieces.iter().map(|piece| (*piece, colour)));
            }
        }
        found
    }

    /// The pixels [`Self::flat_pieces`] names are about to be replaced by
    /// one drawing: they are owed no longer, and are not written.
    pub(crate) fn forget_flat_pieces(&mut self, area: DeviceRect, hole: Option<DeviceRect>) {
        let mut keep = Vec::new();
        for fill in &mut self.fills {
            if !matches!(fill.ink, Ink::Flat(_)) {
                continue;
            }
            keep.clear();
            for owed in fill.owed.drain(..) {
                let Some(shared) = owed.intersection(area) else {
                    keep.push(owed);
                    continue;
                };
                without(owed, area, &mut keep);
                if let Some(untouched) = hole.and_then(|hole| shared.intersection(hole)) {
                    keep.push(untouched);
                }
            }
            std::mem::swap(&mut fill.owed, &mut keep);
        }
        self.fills.retain(|fill| !fill.owed.is_empty());
    }

    /// A translucent colour is laid over `area`, every pixel of which a flat
    /// fill still owes ([`Self::flats_under`]): the pixels stay owed, in the
    /// colour `to` pairs with the one they were owed in.
    pub(crate) fn recolor(
        &mut self,
        surface: &mut Surface,
        area: DeviceRect,
        to: &[([u8; 4], [u8; 4])],
    ) {
        #[cfg(test)]
        self.tinted.set(self.tinted.get() + pixels(area));
        let mut moved: Vec<Fill> = Vec::new();
        for fill in &mut self.fills {
            let Ink::Flat(from) = fill.ink else {
                continue;
            };
            let mut keep = Vec::new();
            let mut inside = Vec::new();
            for owed in fill.owed.drain(..) {
                match owed.intersection(area) {
                    None => keep.push(owed),
                    Some(shared) => {
                        without(owed, area, &mut keep);
                        inside.push(shared);
                    }
                }
            }
            fill.owed = keep;
            if inside.is_empty() {
                continue;
            }
            let colour = to
                .iter()
                .find(|(under, _)| *under == from)
                .expect("deferred fill: no colour for an owed one")
                .1;
            match moved
                .iter_mut()
                .find(|fill| matches!(fill.ink, Ink::Flat(held) if held == colour))
            {
                Some(fill) => fill.owed.append(&mut inside),
                None => moved.push(Fill {
                    ink: Ink::Flat(colour),
                    owed: inside,
                }),
            }
        }
        self.fills.retain(|fill| !fill.owed.is_empty());
        for fill in moved {
            if self.fills.len() == FILLS {
                let oldest = self.fills.remove(0);
                for piece in oldest.owed {
                    self.wrote(piece);
                    write(surface, &oldest.ink, piece);
                }
            }
            self.fills.push(fill);
        }
    }

    /// Write everything still owed.
    pub(crate) fn settle(&mut self, surface: &mut Surface) {
        let fills = std::mem::take(&mut self.fills);
        for fill in fills {
            for piece in fill.owed {
                self.wrote(piece);
                write(surface, &fill.ink, piece);
            }
        }
    }

    fn wrote(&self, piece: DeviceRect) {
        #[cfg(test)]
        self.tally
            .set((self.tally.get().0 + pixels(piece), self.tally.get().1));
        #[cfg(not(test))]
        let _ = piece;
    }
}

thread_local! {
    /// A strip of pixels to try a blend on, and blends already tried.
    static BLENDS: std::cell::RefCell<Blends> = const {
        std::cell::RefCell::new(Blends {
            strip: None,
            known: Vec::new(),
        })
    };
}

type Blend = (skia_safe::ColorType, [u8; 4], [u8; 4]);

struct Blends {
    strip: Option<Surface>,
    known: Vec<(Blend, Option<[u8; 4]>)>,
}

/// How many blends are remembered.
const BLENDS_KEPT: usize = 64;
/// The strip is long enough for the wide and the single-pixel loops of a
/// row blit to both run.
const STRIP: i32 = 19;

/// The one opaque colour that drawing `paint`, a flat `colour`, over pixels
/// of `under` leaves on a target like `target`. `None` when the target's
/// own drawing does not leave one such colour.
///
/// The target's drawing is asked, not imitated: the answer is whatever it
/// writes on a strip of such pixels.
#[cfg_attr(debug_assertions, inline(never))]
pub(super) fn blend(
    target: &skia_safe::ImageInfo,
    under: [u8; 4],
    colour: [u8; 4],
    paint: &skia_safe::Paint,
) -> Option<[u8; 4]> {
    if target.color_space().is_some_and(|space| !space.is_srgb()) {
        return None;
    }
    let key = (target.color_type(), under, colour);
    BLENDS.with_borrow_mut(|blends| {
        if let Some((_, known)) = blends.known.iter().find(|(known, _)| *known == key) {
            return *known;
        }
        let fits = blends
            .strip
            .as_mut()
            .is_some_and(|strip| strip.image_info().color_type() == target.color_type());
        if !fits {
            let info = skia_safe::ImageInfo::new(
                (STRIP, 1),
                target.color_type(),
                skia_safe::AlphaType::Premul,
                target.color_space(),
            );
            blends.strip = skia_safe::surfaces::raster(&info, None, None);
        }
        let strip = blends.strip.as_mut()?;
        let whole = IRect::from_wh(STRIP, 1);
        let found = gradient_fill::store_flat(strip, whole, under)
            .then(|| {
                strip
                    .canvas()
                    .draw_rect(skia_safe::Rect::from_wh(STRIP as f32, 1.0), paint);
                let pixels = strip.peek_pixels()?;
                let (texels, _) = pixels.bytes()?.as_chunks::<4>();
                let first = *texels.first()?;
                (first[3] == 255 && texels[..STRIP as usize].iter().all(|texel| *texel == first))
                    .then_some(first)
            })
            .flatten();
        if blends.known.len() == BLENDS_KEPT {
            blends.known.remove(0);
        }
        blends.known.push((key, found));
        found
    })
}

#[cfg(test)]
#[path = "deferred_fill_tests.rs"]
mod tests;
