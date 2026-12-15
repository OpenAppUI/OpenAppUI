//! Hybrid clip backing is charged to the same per-window coverage owner.
//! Only framework-owned primitive submissions are partitioned; no user code
//! or destination-reading operation is replayed here.
use super::*;
use skia_safe::Contains;
use std::rc::Rc;

/// How far the compositor's rounded clips shrink, in logical pixels. Graphite
/// skips a rounded clip whose edge a stroke's outer edge matches exactly, so a
/// border drawn inside its box's clip is not anti-aliased twice, but only
/// while nothing else cuts the stroke: a second clip or the edge of the surface
/// brings the clip back. The raster painter always applies it. Shrunk by less
/// than one 8-bit step of coverage (up to 3x scale), the clip never matches a
/// stroke and Graphite always applies it, so a border draws the same on the
/// CPU and the GPU, and on both sides of a raster band's edge.
pub(super) const COMPOSITOR_CLIP_INSET: f32 = 1.0 / 1024.0;

struct EdgeTile {
    bounds: skia_safe::IRect,
    mask: TileMask,
}
pub(super) struct Clip {
    bounds: skia_safe::IRect,
    edges: Vec<EdgeTile>,
    full: skia_safe::Region,
    bytes: usize,
}
pub(super) struct SavedClip {
    depth: usize,
    mask: Rc<Clip>,
}
impl Clip {
    /// [`Self::sample`] for `x` in `left..left + out.len()` on row `y`.
    fn sample_row(&self, y: i32, left: i32, out: &mut [u8]) {
        out.fill(0);
        let bounds = self.bounds;
        if y < bounds.top || y >= bounds.bottom {
            return;
        }
        let lo = left.max(bounds.left);
        let hi = (left + out.len() as i32).min(bounds.right);
        if lo >= hi {
            return;
        }
        // Edge tiles come from one grid and are disjoint; the full region
        // takes precedence, as in `sample`.
        for tile in &self.edges {
            if y < tile.bounds.top || y >= tile.bounds.bottom {
                continue;
            }
            let l = lo.max(tile.bounds.left);
            let r = hi.min(tile.bounds.right);
            if l >= r {
                continue;
            }
            tile.mask.copy_row(
                (y - tile.bounds.top) as usize,
                (l - tile.bounds.left) as usize,
                &mut out[(l - left) as usize..(r - left) as usize],
            );
        }
        for (l, r) in skia_safe::region::Spanerator::new(&self.full, y, lo, hi) {
            out[(l - left) as usize..(r - left) as usize].fill(255);
        }
    }
    #[cfg(test)]
    fn sample(&self, x: i32, y: i32) -> u8 {
        if !self.bounds.contains(skia_safe::IPoint::new(x, y)) {
            return 0;
        }
        if self.full.contains(skia_safe::IPoint::new(x, y)) {
            return 255;
        }
        self.edges
            .iter()
            .find(|tile| tile.bounds.contains(skia_safe::IPoint::new(x, y)))
            .map_or(0, |tile| {
                tile.mask.sample(
                    (x - tile.bounds.left) as usize,
                    (y - tile.bounds.top) as usize,
                )
            })
    }
}
fn intersect_tile(tile: skia_safe::IRect, bounds: skia_safe::IRect) -> skia_safe::IRect {
    skia_safe::IRect::new(
        tile.left.max(bounds.left),
        tile.top.max(bounds.top),
        tile.right.min(bounds.right),
        tile.bottom.min(bounds.bottom),
    )
}
fn combine_tile(
    pixels: &mut [u8],
    tile: skia_safe::IRect,
    bounds: skia_safe::IRect,
    parent: Option<&Clip>,
) -> bool {
    let pixels = &mut pixels[..TILE_BYTES];
    let bounds = parent.map_or(bounds, |p| intersect_tile(bounds, p.bounds));
    let visible = intersect_tile(tile, bounds);
    if visible.is_empty() {
        pixels.fill(0);
        return false;
    }
    // A parent known opaque over the receiving rectangle cannot change alpha.
    // Keep intrinsic zero/full/partial samples exactly; only crop their bounds.
    let opaque_parent = parent.is_none_or(|p| p.full.contains(&visible));
    if opaque_parent && visible == tile {
        return pixels.iter().any(|&value| value > 0 && value < 255);
    }
    let left = (visible.left - tile.left) as usize;
    let right = (visible.right - tile.left) as usize;
    let top = (visible.top - tile.top) as usize;
    let bottom = (visible.bottom - tile.top) as usize;
    let width = TILE as usize;
    pixels[..top * width].fill(0);
    pixels[bottom * width..].fill(0);
    let mut partial = false;
    let mut parent_row = [0u8; TILE as usize];
    for (row_index, row) in pixels[top * width..bottom * width]
        .chunks_exact_mut(width)
        .enumerate()
    {
        row[..left].fill(0);
        row[right..].fill(0);
        let span = &mut row[left..right];
        if opaque_parent {
            partial |= span.iter().any(|&value| value > 0 && value < 255);
        } else {
            let parent = parent.expect("nonopaque composition has a parent");
            let y = tile.top + (top + row_index) as i32;
            let mask = &mut parent_row[..span.len()];
            parent.sample_row(y, tile.left + left as i32, mask);
            // (v * 255 + 127) / 255 == v and (0 * c + 127) / 255 == 0, so an
            // opaque parent row is the identity and zero coverage stays zero.
            if mask.iter().any(|&coverage| coverage != 255) {
                for (value, &coverage) in span.iter_mut().zip(mask.iter()) {
                    *value = ((u16::from(*value) * u16::from(coverage) + 127) / 255) as u8;
                }
            }
            partial |= span
                .iter()
                .fold(false, |any, &value| any | (value.wrapping_sub(1) < 254));
        }
    }
    partial
}
impl RoundedCoverage {
    pub(crate) fn restore_clips(&mut self, depth: usize) {
        if self.root_checkpoint.is_some_and(|base| depth <= base) {
            self.root_checkpoint = None;
        }
        while self.clips.last().is_some_and(|clip| clip.depth > depth) {
            self.clip_bytes -= self.clips.pop().unwrap().mask.bytes;
        }
    }
    pub(crate) fn finish_clips(&mut self) {
        self.clips.clear();
        self.clip_bytes = 0;
        self.clip_floors.clear();
        self.root_checkpoint = None;
        self.layer_scratch.end_frame();
    }
    fn checkpoint(&mut self, canvas: &Canvas, base: usize) {
        if canvas.save_count() == base && self.clip_floors.is_empty() {
            canvas.save();
            self.root_checkpoint = Some(base);
        }
    }
    pub(crate) fn frame_checkpoint(&self, depth: usize) -> bool {
        self.root_checkpoint == Some(depth)
    }
    pub(crate) fn begin_layer(&mut self, depth: usize) {
        self.clip_floors.push(depth);
    }
    pub(crate) fn end_layer(&mut self, depth: usize) {
        assert_eq!(
            self.clip_floors.pop(),
            Some(depth),
            "rounded-clip: layer order"
        );
        self.restore_clips(depth);
    }
    fn applies(&self, clip: &SavedClip) -> bool {
        self.clip_floors
            .last()
            .is_none_or(|floor| clip.depth > *floor)
    }
    #[cfg(test)]
    pub(crate) fn clip(
        &mut self,
        canvas: &Canvas,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.clip_at_depth(canvas, rect, radius, 1);
    }
    pub(crate) fn clip_at_depth(
        &mut self,
        canvas: &Canvas,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        base: usize,
    ) {
        if self.vector {
            let radius = rect.normalized_corner_radius(radius);
            let mut native = Rect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            if self.inset_clips {
                native = native.with_inset((COMPOSITOR_CLIP_INSET, COMPOSITOR_CLIP_INSET));
            }
            canvas.clip_rrect(
                skia_safe::RRect::new_rect_xy(native, radius, radius),
                None,
                true,
            );
            return;
        }
        self.restore_clips(canvas.save_count());
        let Some(plan) = coverage_plan(canvas, rect, radius, None) else {
            self.checkpoint(canvas, base);
            canvas.clip_rect(Rect::new_empty(), None, Some(false));
            return;
        };
        let receiving = canvas
            .device_clip_bounds()
            .expect("coverage plan has receiving bounds");
        #[cfg(test)]
        let direct_clip = !self.force_tiled_clip;
        #[cfg(not(test))]
        let direct_clip = true;
        if direct_clip {
            // A convex filled shape covering every corner of the receiving
            // device rectangle covers every pixel in it with alpha 255.
            // Keep inherited coverage untouched: multiplying by 255 is an
            // identity, including a parent's partially covered edge pixels.
            if plan.kernel.fully_covers(
                (
                    receiving.left - plan.integer.0 as i32,
                    receiving.top - plan.integer.1 as i32,
                ),
                (receiving.width() as usize, receiving.height() as usize),
            ) {
                return;
            }
            // Integer, axis-aligned square geometry has no antialiased edge.
            // Its native intersection retains any active rounded parent.
            if let Some(rect) = plan.opaque {
                self.checkpoint(canvas, base);
                let matrix = canvas.local_to_device();
                canvas.reset_matrix();
                canvas.clip_rect(rect, None, Some(false));
                canvas.set_matrix(&matrix);
                return;
            }
        }
        let bounds = skia_safe::IRect::new(
            (plan.left + plan.first_x * TILE + (plan.integer.0 as i32)).max(receiving.left),
            (plan.top + plan.first_y * TILE + (plan.integer.1 as i32)).max(receiving.top),
            (plan.left + plan.last_x * TILE + (plan.integer.0 as i32)).min(receiving.right),
            (plan.top + plan.last_y * TILE + (plan.integer.1 as i32)).min(receiving.bottom),
        );
        let height = usize::try_from(bounds.height()).expect("rounded-clip: invalid height");
        let parent = self
            .clips
            .last()
            .filter(|clip| self.applies(clip))
            .map(|clip| Rc::clone(&clip.mask));
        // The reusable pool is already charged to this owner. Preflight
        // counts partial tiles with the exact kernel and parent intersection;
        // no clip image or native state is allocated/mutated before refusal.
        let metadata = height
            .checked_mul(64)
            .and_then(|n| n.checked_add(TILE_BYTES + 8192))
            .expect("rounded-clip: metadata overflow");
        struct Reservation<'a> {
            owner: &'a mut RoundedCoverage,
            bytes: usize,
            committed: bool,
        }
        impl Drop for Reservation<'_> {
            fn drop(&mut self) {
                if !self.committed {
                    self.owner.clip_bytes -= self.bytes;
                }
            }
        }
        // With no inherited mask, the cached intrinsic regions and A8 data
        // already describe the exact clip. Reuse them instead of two readbacks,
        // two pixel scans and another immutable edge image per tile.
        //
        // The clip then retains exactly one shared A8 buffer per PARTIAL tile
        // (the cached tile's own data, kept alive past an eviction); a fully
        // covered tile is an integer rectangle. Charge that, not a whole
        // construction's worth per tile: an over-reservation here evicts the
        // very tiles the frame is drawing with, on every frame.
        let reuse_reserve = (direct_clip && parent.is_none())
            .then(|| {
                let mut partial = 0usize;
                for iy in plan.first_y..plan.last_y {
                    for ix in plan.first_x..plan.last_x {
                        let origin = (plan.left + ix * TILE, plan.top + iy * TILE);
                        partial += usize::from(
                            !plan
                                .kernel
                                .fully_covers(origin, (TILE as usize, TILE as usize)),
                        );
                    }
                }
                partial
                    .checked_mul(TILE_BYTES + 256)
                    .and_then(|n| n.checked_add(metadata))
            })
            .flatten();
        if let Some(reserve) = reuse_reserve
            && POOL_BYTES + 8192 + self.clip_bytes + reserve + ENTRY_BYTES <= self.budget
        {
            while self.owned_bytes() + reserve + ENTRY_BYTES > self.budget {
                self.evict_tile("rounded-clip: eviction capacity");
            }
            self.clip_bytes += reserve;
            let mut reservation = Reservation {
                owner: self,
                bytes: reserve,
                committed: false,
            };
            let mut edges = Vec::new();
            let mut full = skia_safe::Region::new();
            for iy in plan.first_y..plan.last_y {
                for ix in plan.first_x..plan.last_x {
                    let origin = (plan.left + ix * TILE, plan.top + iy * TILE);
                    let offset = (
                        origin.0 + plan.integer.0 as i32,
                        origin.1 + plan.integer.1 as i32,
                    );
                    let bounds_tile =
                        skia_safe::IRect::new(offset.0, offset.1, offset.0 + TILE, offset.1 + TILE);
                    let visible = intersect_tile(bounds_tile, bounds);
                    if plan
                        .kernel
                        .fully_covers(origin, (TILE as usize, TILE as usize))
                    {
                        full.op_rect(visible, skia_safe::region::RegionOp::Union);
                        continue;
                    }
                    let tile = reservation.owner.tile(
                        TileKey {
                            recipe: plan.recipe.clone(),
                            x: ix,
                            y: iy,
                        },
                        &plan.kernel,
                        origin,
                    );
                    full.op_region(
                        &tile.interior.translated(offset),
                        skia_safe::region::RegionOp::Union,
                    );
                    if !tile.edge.is_empty() {
                        edges.push(EdgeTile {
                            bounds: bounds_tile,
                            mask: tile.mask().clone(),
                        });
                    }
                }
            }
            full.op_rect(bounds, skia_safe::region::RegionOp::Intersect);
            let mask = Rc::new(Clip {
                bounds,
                edges,
                full,
                bytes: reserve,
            });
            reservation.owner.checkpoint(canvas, base);
            let depth = canvas.save_count();
            if let Some(old) = reservation.owner.clips.pop_if(|old| old.depth == depth) {
                reservation.owner.clip_bytes -= old.mask.bytes;
            }
            reservation.owner.clips.push(SavedClip { depth, mask });
            reservation.committed = true;
            let matrix = canvas.local_to_device();
            canvas.reset_matrix();
            canvas.clip_rect(
                Rect::from_ltrb(
                    bounds.left as f32,
                    bounds.top as f32,
                    bounds.right as f32,
                    bounds.bottom as f32,
                ),
                None,
                Some(false),
            );
            canvas.set_matrix(&matrix);
            return;
        }
        assert!(
            POOL_BYTES + 8192 + self.clip_bytes + metadata + ENTRY_BYTES <= self.budget,
            "rounded-clip: live backing exceeds per-window coverage budget before allocation"
        );
        self.pixels.resize(TILE_BYTES, 0);
        let mut edge_count = 0usize;
        for iy in plan.first_y..plan.last_y {
            for ix in plan.first_x..plan.last_x {
                let origin = (plan.left + ix * TILE, plan.top + iy * TILE);
                let tile = skia_safe::IRect::new(
                    origin.0 + plan.integer.0 as i32,
                    origin.1 + plan.integer.1 as i32,
                    origin.0 + plan.integer.0 as i32 + TILE,
                    origin.1 + plan.integer.1 as i32 + TILE,
                );
                let visible = intersect_tile(tile, bounds);
                if plan
                    .kernel
                    .fully_covers(origin, (TILE as usize, TILE as usize))
                    && parent
                        .as_ref()
                        .is_none_or(|parent| parent.full.contains(&visible))
                {
                    continue;
                }
                // Intrinsic geometry tiles contain no receiving or parent clip.
                // Read them without touching LRU/budget state during preflight;
                // a failed read falls back to the same deterministic kernel.
                let key = TileKey {
                    recipe: plan.recipe.clone(),
                    x: ix,
                    y: iy,
                };
                let cached = self.tiles.get(&key).map(|cached| cached.mask().clone());
                if let Some(cached) = &cached {
                    cached.expand(&mut self.pixels);
                } else {
                    plan.kernel
                        .fill(&mut self.pixels, origin, (TILE as usize, TILE as usize));
                    #[cfg(test)]
                    {
                        self.preflight_rasterizations += 1;
                    }
                }
                if combine_tile(&mut self.pixels, tile, bounds, parent.as_deref()) {
                    edge_count += 1;
                }
            }
        }
        // Four A8 buffers per partial tile conservatively cover retained data,
        // immutable image, construction copies and bookkeeping. Flat interiors
        // retain integer rectangles only; no whole-interior alpha image.
        let reserve = edge_count
            .checked_mul(4 * TILE_BYTES + 256)
            .and_then(|n| n.checked_add(metadata))
            .expect("rounded-clip: byte reservation overflow");
        assert!(
            POOL_BYTES + 8192 + self.clip_bytes + reserve + ENTRY_BYTES <= self.budget,
            "rounded-clip: live backing exceeds per-window coverage budget before allocation"
        );
        while self.owned_bytes() + reserve + ENTRY_BYTES > self.budget {
            self.evict_tile("rounded-clip: eviction capacity");
        }
        self.clip_bytes += reserve;
        let mut reservation = Reservation {
            owner: self,
            bytes: reserve,
            committed: false,
        };
        let mut edges = Vec::with_capacity(edge_count);
        let mut full = skia_safe::Region::new();
        let mut scratch = vec![0; TILE_BYTES];
        for iy in plan.first_y..plan.last_y {
            for ix in plan.first_x..plan.last_x {
                let origin = (plan.left + ix * TILE, plan.top + iy * TILE);
                let bounds_tile = skia_safe::IRect::new(
                    origin.0 + plan.integer.0 as i32,
                    origin.1 + plan.integer.1 as i32,
                    origin.0 + plan.integer.0 as i32 + TILE,
                    origin.1 + plan.integer.1 as i32 + TILE,
                );
                let visible = intersect_tile(bounds_tile, bounds);
                // The preflight already proves these pixels are exactly 255,
                // including their parent mask. Retain one integer rectangle;
                // avoid raster/readback, 65,536 samples and 256 row unions.
                if plan
                    .kernel
                    .fully_covers(origin, (TILE as usize, TILE as usize))
                    && parent
                        .as_ref()
                        .is_none_or(|parent| parent.full.contains(&visible))
                {
                    full.op_rect(visible, skia_safe::region::RegionOp::Union);
                    continue;
                }
                let tile = reservation.owner.tile(
                    TileKey {
                        recipe: plan.recipe.clone(),
                        x: ix,
                        y: iy,
                    },
                    &plan.kernel,
                    origin,
                );
                tile.mask().expand(&mut scratch);
                let partial = combine_tile(&mut scratch, bounds_tile, bounds, parent.as_deref());
                // Exactly opaque runs join the flat region and leave the
                // edge image.
                let mut rows = Vec::new();
                for (y, row) in scratch.chunks_exact_mut(TILE as usize).enumerate() {
                    let spans: Vec<(usize, usize)> =
                        row_runs(row, Byte::Full, Byte::NotFull).collect();
                    for &(left, right) in &spans {
                        row[left..right].fill(0);
                    }
                    rows.push((
                        bounds_tile.top + y as i32,
                        spans
                            .into_iter()
                            .map(|(l, r)| {
                                (bounds_tile.left + l as i32, bounds_tile.left + r as i32)
                            })
                            .collect(),
                    ));
                }
                full.op_region(
                    &region_from_row_spans(rows.into_iter()),
                    skia_safe::region::RegionOp::Union,
                );
                if partial {
                    edges.push(EdgeTile {
                        bounds: bounds_tile,
                        mask: TileMask::compress(&scratch),
                    });
                }
            }
        }
        assert_eq!(
            edges.len(),
            edge_count,
            "rounded-clip: preflight agrees with cached tile bytes"
        );
        let mask = Rc::new(Clip {
            bounds,
            edges,
            full,
            bytes: reserve,
        });
        // A clip at the frame baseline needs its own native checkpoint, so
        // handoff can undo it without replacing the authoritative base clip.
        // Allocation/refusal is already complete before this native mutation.
        reservation.owner.checkpoint(canvas, base);
        let depth = canvas.save_count();
        if let Some(old) = reservation.owner.clips.pop_if(|old| old.depth == depth) {
            reservation.owner.clip_bytes -= old.mask.bytes;
        }
        reservation.owner.clips.push(SavedClip { depth, mask });
        reservation.committed = true;
        let matrix = canvas.local_to_device();
        canvas.reset_matrix();
        canvas.clip_rect(
            Rect::from_ltrb(
                bounds.left as f32,
                bounds.top as f32,
                bounds.right as f32,
                bounds.bottom as f32,
            ),
            None,
            Some(false),
        );
        canvas.set_matrix(&matrix);
    }
    /// Private immediate dispatcher for known, destination-independent native
    /// primitives. State brackets and frame-reading effects stay outside it.
    pub(crate) fn submit(&mut self, canvas: &Canvas, draw: impl FnMut(&Canvas)) {
        let mask = self.active_clip(canvas);
        #[cfg(test)]
        let edge_first = self.edge_first;
        #[cfg(not(test))]
        let edge_first = false;
        submit_mask_ordered(canvas, mask, edge_first, draw);
    }
    /// Whether draws on `canvas` currently go through a rounded-clip mask.
    pub(crate) fn has_active_clip(&mut self, canvas: &Canvas) -> bool {
        self.active_clip(canvas).is_some()
    }
    pub(super) fn active_clip(&mut self, canvas: &Canvas) -> Option<Rc<Clip>> {
        self.restore_clips(canvas.save_count());
        self.clips
            .last()
            .filter(|clip| self.applies(clip))
            .map(|clip| Rc::clone(&clip.mask))
    }
}
pub(super) fn submit_mask(canvas: &Canvas, mask: Option<Rc<Clip>>, draw: impl FnMut(&Canvas)) {
    submit_mask_ordered(canvas, mask, false, draw);
}
fn submit_mask_ordered(
    canvas: &Canvas,
    mask: Option<Rc<Clip>>,
    edge_first: bool,
    mut draw: impl FnMut(&Canvas),
) {
    let Some(mask) = mask else {
        draw(canvas);
        return;
    };
    let matrix = canvas.local_to_device();
    struct Restore<'a>(&'a Canvas, usize);
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            self.0.restore_to_count(self.1);
        }
    }
    for edge_pass in [edge_first, !edge_first] {
        if edge_pass {
            for tile in &mask.edges {
                let restore = Restore(canvas, canvas.save());
                canvas.reset_matrix();
                canvas.clip_rect(
                    Rect::from_ltrb(
                        tile.bounds.left as f32,
                        tile.bounds.top as f32,
                        tile.bounds.right as f32,
                        tile.bounds.bottom as f32,
                    ),
                    None,
                    Some(false),
                );
                canvas.clip_region(&mask.full, Some(skia_safe::ClipOp::Difference));
                canvas.clip_shader(
                    tile.mask
                        .shader((tile.bounds.left as f32, tile.bounds.top as f32)),
                    Some(skia_safe::ClipOp::Intersect),
                );
                canvas.set_matrix(&matrix);
                draw(canvas);
                drop(restore);
            }
        } else {
            let restore = Restore(canvas, canvas.save());
            canvas.reset_matrix();
            canvas.clip_region(&mask.full, Some(skia_safe::ClipOp::Intersect));
            canvas.set_matrix(&matrix);
            draw(canvas);
            drop(restore);
        }
    }
}

#[cfg(test)]
#[path = "clip_tests.rs"]
mod composition_tests;
