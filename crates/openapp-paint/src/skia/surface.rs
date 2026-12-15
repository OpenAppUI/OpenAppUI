//! Retained Skia raster surface, keyed on physical pixel size.
//!
//! Allocating a fresh `skia_safe::Surface` every frame shows up in the soak
//! gate as RSS thrash. [`RasterSurface`] caches the surface across
//! frames and re-allocates only on size mismatch. The Skia raster surface
//! uses N32 premul (BGRA8 on macOS / Windows, RGBA8 elsewhere); the blit
//! path in [`super::blit`] handles the byte-order swizzle into
//! softbuffer's `u32` slice.

use skia_safe::{surfaces, ImageInfo, Surface};

/// Cached Skia raster surface. Carries the last-known physical size so
/// subsequent frames at the same size reuse the allocation.
///
/// Crate-private — never crosses the framework's public surface, even via
/// [`super::SkiaPainter`]. The painter borrows the cached `Surface` for the
/// duration of one frame (in fact for the whole `Painter` impl call chain).
pub(crate) struct RasterSurface {
    /// The backing Skia raster surface. `None` until the first
    /// [`Self::ensure`] call that succeeds.
    surface: Option<Surface>,
    /// Last-known physical width in pixels. Re-allocates on mismatch.
    width: u32,
    /// Last-known physical height in pixels.
    height: u32,
    /// **Partial-repaint on-screen-black fix.** `true` whenever the
    /// backing surface is FRESH / never-fully-cleared — i.e. immediately
    /// after a first allocation or a resize/scale-factor reallocation in
    /// [`Self::ensure`], or when a caller supplies a fresh surface via
    /// [`Self::with_existing`]. A `surfaces::raster` allocation is
    /// zero-initialised (transparent-black `(0,0,0,0)`); under engaged
    /// partial repaint the whole-canvas clear in
    /// [`super::SkiaPainter::begin_frame_into`] would otherwise be
    /// suppressed and the deferred per-damage-clip clear leaves the
    /// off-damage region at that transparent-black, which the
    /// alpha-dropping present swizzle renders as OPAQUE BLACK on screen.
    /// The flag forces ONE full-surface clear of the fresh/realloc'd
    /// surface (regardless of the partial gate); it is consumed
    /// ([`Self::take_needs_full_clear`]) by `begin_frame_into` (production)
    /// or, when the painter was built bypassing that constructor, by the
    /// first deferred `clear_active_clip` of the frame.
    needs_full_clear: bool,
    /// A shadow blit held back by [`Self::defer_shadow`]. Every door to the
    /// surface draws it first, so no later op, readback or frame end can
    /// observe the surface without it.
    deferred_shadow: Option<DeferredShadow>,
    /// Opaque fills held back until their pixels are needed (see
    /// [`super::deferred_fill`]). [`Self::as_mut`] and every other door but
    /// [`Self::drawing`] write them first.
    held: super::deferred_fill::DeferredFills,
}

/// A nine-slice shadow blit held back for one op, so a fill that hides its
/// interior can skip that interior ([`super::painter::knock_out_holes`]).
pub(crate) struct DeferredShadow {
    pub(crate) raster: crate::shadow_cache::ShadowRaster,
    /// Device origin (whole px) of the template.
    pub(crate) origin: (f32, f32),
    /// Stretch copies along each axis.
    pub(crate) extra: (i32, i32),
}

impl DeferredShadow {
    /// The device pixels the blit may touch, with a pixel to spare.
    pub(crate) fn reach(&self) -> crate::ink::DeviceRect {
        let (x, y) = (self.origin.0 as i32, self.origin.1 as i32);
        crate::ink::DeviceRect::new(
            x.saturating_sub(1),
            y.saturating_sub(1),
            x.saturating_add(self.raster.image.width())
                .saturating_add(self.extra.0.max(0))
                .saturating_add(1),
            y.saturating_add(self.raster.image.height())
                .saturating_add(self.extra.1.max(0))
                .saturating_add(1),
        )
    }
}

/// A shadow template blended over one flat colour, and the device pixels
/// it is to be copied to.
pub(crate) type ShadowOverFlat = (crate::shadow_cache::ShadowRaster, Vec<skia_safe::IRect>);

/// Shadow pixels over a flat background are copied when there are at least
/// this many: fewer do not repay the two extra passes.
const SHADOW_COPY_WORTHWHILE: i64 = 1 << 12;

impl DeferredShadow {
    /// The device pixels the blit draws on: the template, lengthened by its
    /// stretch copies on each axis it stretches on.
    fn extent(&self) -> crate::ink::DeviceRect {
        let (x, y) = (self.origin.0 as i32, self.origin.1 as i32);
        let length = |len: i32, stretch: Option<i32>, tile: bool, extra: i32| match stretch {
            Some(at) if tile && extra > 0 && at >= 0 && at < len => len.saturating_add(extra),
            _ => len,
        };
        let tiles = &self.raster.tiles;
        crate::ink::DeviceRect::new(
            x,
            y,
            x.saturating_add(length(
                self.raster.image.width(),
                self.raster.stretch.0,
                tiles.across.is_some(),
                self.extra.0,
            )),
            y.saturating_add(length(
                self.raster.image.height(),
                self.raster.stretch.1,
                tiles.down.is_some(),
                self.extra.1,
            )),
        )
    }
}

impl RasterSurface {
    /// Construct an empty surface cache. No Skia allocation happens here;
    /// the first [`Self::ensure`] does the work.
    pub(crate) fn new() -> Self {
        Self {
            surface: None,
            width: 0,
            height: 0,
            // No surface yet; the first `ensure` allocation sets this.
            needs_full_clear: false,
            deferred_shadow: None,
            held: super::deferred_fill::DeferredFills::default(),
        }
    }

    /// Construct a cache that already owns a [`Surface`]. Used by the
    /// test-mode constructor [`super::SkiaPainter::for_test`] which lets
    /// callers supply their own surface. Gated together with `for_test`
    /// (the __test-support exemption).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn with_existing(surface: Surface) -> Self {
        let width = surface.width().max(0) as u32;
        let height = surface.height().max(0) as u32;
        Self {
            surface: Some(surface),
            width,
            height,
            // A caller-supplied surface is treated as FRESH: it may be a
            // brand-new `surfaces::raster` (zero-init transparent-black),
            // which is the exact production fresh/realloc state the
            // partial-repaint on-screen-black fix must full-clear. The flag
            // is consumed by the first deferred `clear_active_clip`; on a
            // surface that already carries opaque content the DstOver
            // backdrop fill is a no-op, so reused/persistent test surfaces
            // are unaffected (see `SkiaPainter::clear_active_clip`).
            //
            // **Bug-A note (paint-damage erasure).** When this fresh-surface
            // backdrop fires under an ACTIVE caller damage clip,
            // `clear_active_clip` now RE-APPLIES that exact clip after escaping
            // it for the whole-surface DstOver — so the subsequent widget walk
            // stays confined to the damage region instead of painting unclipped
            // over off-damage statics (which erased them). The clip path is
            // captured by the matching `clip_to_damage_rects`. See
            // `SkiaPainter::clear_active_clip`.
            needs_full_clear: true,
            deferred_shadow: None,
            held: super::deferred_fill::DeferredFills::default(),
        }
    }

    /// Drain the cached surface back to the caller. `None` if no surface
    /// was ever allocated. Used by the test-mode painter's
    /// [`super::SkiaPainter::into_test_surface`] extractor (the
    /// __test-support exemption).
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn into_inner(mut self) -> Option<Surface> {
        self.settle_fills();
        self.surface
    }

    /// Ensure a surface of the given size is ready. Re-allocates on
    /// dimension change; returns `None` when `width == 0 || height == 0`
    /// (Skia rejects zero-sized surfaces, and platform windows can emit
    /// transient zero-sized resizes during minimize on Windows).
    pub(crate) fn ensure(&mut self, width: u32, height: u32) -> Option<&mut Surface> {
        self.settle_fills();
        if width == 0 || height == 0 {
            // Drop any cached surface — defensive: paints into a stale
            // surface should not silently render to a previous frame's
            // dimensions.
            self.surface = None;
            self.width = 0;
            self.height = 0;
            // No live surface, so nothing to full-clear; the next real
            // allocation re-arms the flag below.
            self.needs_full_clear = false;
            return None;
        }
        if self.surface.is_none() || self.width != width || self.height != height {
            // `i32::try_from` cannot fail on widths/heights that fit in
            // `u32` ≤ `i32::MAX`. The platform window dimensions are well
            // below that ceiling on every supported target. Defensive
            // fallback: clamp to `i32::MAX` rather than panic.
            let w = i32::try_from(width).unwrap_or(i32::MAX);
            let h = i32::try_from(height).unwrap_or(i32::MAX);
            // ImageInfo::new_n32_premul picks BGRA8 on macOS/Windows and
            // RGBA8 elsewhere (per skia-safe 0.93 surface.rs:51). Color
            // space defaults to sRGB.
            let info = ImageInfo::new_n32_premul((w, h), None);
            // Q15: skia-safe 0.93 uses `surfaces::raster`, not the
            // 0.84-era `Surface::new_raster_n32_premul`.
            self.surface = surfaces::raster(&info, None, None);
            self.width = width;
            self.height = height;
            // FRESH allocation (first frame) OR a resize/scale-factor
            // REALLOC: the new `surfaces::raster` is zero-init
            // transparent-black, so the next frame must full-clear the
            // whole surface once (partial-repaint on-screen-black fix).
            // Only set the flag when an allocation actually succeeded —
            // a `surfaces::raster` failure leaves `surface == None` and
            // there is nothing to clear.
            if self.surface.is_some() {
                self.needs_full_clear = true;
            }
        }
        self.surface.as_mut()
    }

    /// Borrow the cached surface, if any, with every held-back pixel
    /// written: what the caller reads or draws over is the finished surface.
    pub(crate) fn as_mut(&mut self) -> Option<&mut Surface> {
        self.settle_fills();
        self.surface.as_mut()
    }

    /// Borrow the cached surface for a drawing operation that has already
    /// said what it reaches ([`Self::fills_reached`]), or for a change of
    /// canvas state. Held-back fills stay held.
    pub(crate) fn drawing(&mut self) -> Option<&mut Surface> {
        self.flush_deferred_shadow();
        self.surface.as_mut()
    }

    /// Hold back an opaque fill of exactly the pixels `area` instead of
    /// drawing it. `false` when there is no surface to hold it for.
    pub(crate) fn hold_fill(
        &mut self,
        area: crate::ink::DeviceRect,
        ink: super::deferred_fill::Ink,
    ) -> bool {
        self.flush_deferred_shadow();
        let Some(surface) = self.surface.as_mut() else {
            return false;
        };
        self.held.hold(surface, area, ink);
        true
    }

    /// An operation is about to draw: write the held-back pixels it may
    /// touch and forget the ones it replaces.
    pub(crate) fn fills_reached(&mut self, (outer, hole, cover): super::ink_watch::Reach) {
        self.flush_deferred_shadow();
        if let Some(surface) = self.surface.as_mut() {
            self.held.touch(surface, outer, hole, cover);
        }
    }

    /// The colours flat fills still owe under `area`, when together they owe
    /// every pixel of it.
    pub(crate) fn held_flats(&mut self, area: crate::ink::DeviceRect) -> Option<Vec<[u8; 4]>> {
        self.flush_deferred_shadow();
        self.surface.as_ref()?;
        self.held.flats_under(area)
    }

    /// Keep the pixels of `area` owed, each in the colour `to` pairs with
    /// the one it was owed in (see [`Self::held_flats`]).
    pub(crate) fn recolor_held(&mut self, area: crate::ink::DeviceRect, to: &[([u8; 4], [u8; 4])]) {
        if let Some(surface) = self.surface.as_mut() {
            self.held.recolor(surface, area, to);
        }
    }

    /// `shadow` is about to be blitted, leaving `hole` alone. Where it lands
    /// on flat fills that are still held back, those pixels are held no
    /// longer: the caller copies the returned blended templates onto exactly
    /// them ([`super::painter::blit_shadow_parts`]). Empty when the shadow
    /// is to be blitted the ordinary way everywhere.
    pub(crate) fn shadow_over_flats(
        &mut self,
        shadow: &DeferredShadow,
        hole: Option<skia_safe::IRect>,
    ) -> Vec<ShadowOverFlat> {
        let Some(surface) = self.surface.as_mut() else {
            return Vec::new();
        };
        let canvas = surface.canvas();
        if !canvas.is_clip_rect() {
            return Vec::new();
        }
        let Some(area) = canvas.device_clip_bounds().and_then(|clip| {
            shadow.extent().intersection(crate::ink::DeviceRect::new(
                clip.left,
                clip.top,
                clip.right,
                clip.bottom,
            ))
        }) else {
            return Vec::new();
        };
        let hole = hole
            .map(|hole| crate::ink::DeviceRect::new(hole.left, hole.top, hole.right, hole.bottom));
        let pieces = self.held.flat_pieces(area, hole);
        let pixels: i64 = pieces
            .iter()
            .map(|(piece, _)| i64::from(piece.width()) * i64::from(piece.height()))
            .sum();
        if pixels < SHADOW_COPY_WORTHWHILE {
            return Vec::new();
        }
        let info = canvas.image_info();
        let mut over: Vec<([u8; 4], ShadowOverFlat)> = Vec::new();
        for (piece, colour) in pieces {
            let piece =
                skia_safe::IRect::from_ltrb(piece.left, piece.top, piece.right, piece.bottom);
            if let Some((_, (_, pieces))) = over.iter_mut().find(|(under, _)| *under == colour) {
                pieces.push(piece);
                continue;
            }
            let Some(blended) = super::shadow_flat::over_flat(&shadow.raster, colour, &info) else {
                // Nothing has been given up yet: the ordinary way takes all.
                return Vec::new();
            };
            over.push((colour, (blended, vec![piece])));
        }
        self.held.forget_flat_pieces(area, hole);
        #[cfg(test)]
        self.held.tinted.set(self.held.tinted.get() + pixels);
        over.into_iter().map(|(_, part)| part).collect()
    }

    /// Write every held-back pixel.
    pub(crate) fn settle_fills(&mut self) {
        self.flush_deferred_shadow();
        if let Some(surface) = self.surface.as_mut() {
            self.held.settle(surface);
        }
    }

    /// Pixels written from held fills, and pixels held, so far.
    #[cfg(test)]
    pub(crate) fn held_tally(&self) -> (i64, i64) {
        self.held.tally.get()
    }

    /// Start the held-fill tally again from nothing.
    #[cfg(test)]
    pub(crate) fn reset_held_tally(&self) {
        self.held.tally.set((0, 0));
        self.held.tinted.set(0);
    }

    /// Pixels kept held under a translucent fill so far.
    #[cfg(test)]
    pub(crate) fn held_tinted(&self) -> i64 {
        self.held.tinted.get()
    }

    /// Hold `shadow` back until the next access to the surface (which draws
    /// it whole, under the canvas state it was issued in: nothing can touch
    /// the canvas in between) or until [`Self::take_deferred_shadow`]. Hands
    /// the shadow back when there is no surface to hold it for.
    pub(crate) fn defer_shadow(&mut self, shadow: DeferredShadow) -> Option<DeferredShadow> {
        self.flush_deferred_shadow();
        if self.surface.is_none() {
            return Some(shadow);
        }
        self.deferred_shadow = Some(shadow);
        None
    }

    /// Take the held-back shadow; the caller draws it before anything else.
    pub(crate) fn take_deferred_shadow(&mut self) -> Option<DeferredShadow> {
        self.deferred_shadow.take()
    }

    fn flush_deferred_shadow(&mut self) {
        let Some(shadow) = self.deferred_shadow.take() else {
            return;
        };
        // The whole shadow is drawn. Over a flat background it replaces the
        // pixels; whatever else is still owed under it is due first.
        let over = self.shadow_over_flats(&shadow, None);
        if let Some(surface) = self.surface.as_mut() {
            self.held.touch(surface, shadow.reach(), None, None);
            super::painter::blit_shadow_parts(surface.canvas(), &shadow, &[], &over);
        }
    }

    /// **Partial-repaint on-screen-black fix.** Return whether the backing
    /// surface still needs its one full-surface clear AND atomically clear
    /// the flag (consume-once). Called by
    /// [`super::SkiaPainter::begin_frame_into`] (production) and by the
    /// first deferred `clear_active_clip` of a frame on painters built
    /// bypassing that constructor. After this returns `true`, the caller
    /// is responsible for establishing the full-surface backdrop.
    pub(crate) fn take_needs_full_clear(&mut self) -> bool {
        std::mem::replace(&mut self.needs_full_clear, false)
    }

    /// **Partial-repaint on-screen-black fix.** Non-consuming peek used by
    /// `clear_active_clip` to decide whether the deferred clear must escape
    /// the active damage clip and establish the full-surface backdrop. The
    /// actual consume is via [`Self::take_needs_full_clear`].
    pub(crate) fn needs_full_clear(&self) -> bool {
        self.needs_full_clear
    }

    /// **Fault injection** — force the one-shot `needs_full_clear` arm ON
    /// without a (re)allocation, so the NEXT `begin_test_frame_into` takes the
    /// whole-surface full-clear path exactly as a fresh/resized surface would.
    /// The harness's `Faults::force_full_clear_next` reaches this through
    /// [`super::WindowPainterState::arm_full_clear_for_test`] to model a
    /// compositor / driver forcing a full clear mid-life; `take_needs_full_clear`
    /// consumes it once, so it self-clears after that one frame.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn arm_needs_full_clear(&mut self) {
        self.needs_full_clear = true;
    }

    /// Width in physical pixels of the cached surface. Test-only: the
    /// production path reads dimensions from the embedded `Surface` directly.
    #[cfg(test)]
    pub(crate) fn width(&self) -> u32 {
        self.width
    }

    /// Height in physical pixels of the cached surface. Test-only: the
    /// production path reads dimensions from the embedded `Surface` directly.
    #[cfg(test)]
    pub(crate) fn height(&self) -> u32 {
        self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raster_surface_lazy_allocates_then_reuses() {
        let mut rs = RasterSurface::new();
        assert!(rs.surface.is_none());
        // First ensure allocates.
        {
            let s = rs.ensure(64, 48);
            assert!(s.is_some());
        }
        assert_eq!(rs.width(), 64);
        assert_eq!(rs.height(), 48);

        // Same size → same allocation. We can't check pointer equality
        // through `Option<Surface>` cleanly, so we assert dimensions are
        // unchanged after a same-size ensure.
        rs.ensure(64, 48);
        assert_eq!(rs.width(), 64);
        assert_eq!(rs.height(), 48);
    }

    #[test]
    fn raster_surface_reallocates_on_size_change() {
        let mut rs = RasterSurface::new();
        rs.ensure(32, 32);
        assert_eq!((rs.width(), rs.height()), (32, 32));
        rs.ensure(48, 24);
        assert_eq!((rs.width(), rs.height()), (48, 24));
    }

    #[test]
    fn raster_surface_zero_dim_returns_none() {
        let mut rs = RasterSurface::new();
        assert!(rs.ensure(0, 100).is_none());
        assert!(rs.ensure(100, 0).is_none());
        assert!(rs.ensure(0, 0).is_none());
        // Cache is empty after zero-dim attempts.
        assert!(rs.surface.is_none());
        assert_eq!(rs.width(), 0);
        assert_eq!(rs.height(), 0);
        // No live surface → nothing to full-clear.
        assert!(!rs.needs_full_clear());
    }

    #[test]
    fn needs_full_clear_armed_on_alloc_and_realloc_consumed_once() {
        // Partial-repaint on-screen-black fix: the flag arms on the first
        // allocation, is consumed once, re-arms on a resize realloc, and
        // is cleared (with the surface dropped) on a zero-dim ensure.
        let mut rs = RasterSurface::new();
        assert!(!rs.needs_full_clear(), "no surface yet → not armed");

        // First allocation arms the flag.
        rs.ensure(64, 48);
        assert!(
            rs.needs_full_clear(),
            "first alloc must arm the full-clear flag"
        );

        // Consume-once.
        assert!(rs.take_needs_full_clear(), "first take returns true");
        assert!(!rs.needs_full_clear(), "flag cleared after take");
        assert!(!rs.take_needs_full_clear(), "second take returns false");

        // Same-size ensure does NOT re-arm (the surface is reused, its
        // pixels persist — re-clearing would blank prior content).
        rs.ensure(64, 48);
        assert!(
            !rs.needs_full_clear(),
            "same-size reuse must NOT re-arm the flag (cross-frame persistence)"
        );

        // A resize realloc re-arms (the new `surfaces::raster` is
        // zero-init transparent-black and must be full-cleared once).
        rs.ensure(80, 60);
        assert!(rs.needs_full_clear(), "resize realloc must re-arm the flag");

        // A zero-dim ensure drops the surface and clears the flag.
        rs.ensure(0, 0);
        assert!(!rs.needs_full_clear(), "zero-dim drop clears the flag");
        assert!(rs.surface.is_none());
    }
}
