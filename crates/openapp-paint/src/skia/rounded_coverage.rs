//! Coverage owns geometry, composition owns material and receiving clip.
//! Fixed-size A8 tiles are anchored to the shape, never to a window or damage clip.
use super::paint_convert;
use crate::{Paint, Stroke, StrokeCap, StrokeJoin, StrokePattern};
use skia_safe::{Canvas, Image, ImageInfo, Matrix, Rect};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

const TILE: i32 = 256;
const TILE_BYTES: usize = (TILE * TILE) as usize;
// The pinned Skia raster pipeline has at most 16 pixels per SIMD group
// (SkRasterPipelineOpContexts::kMaxStride). Keep a transparent group on
// BOTH sides of a sparse run: new scalar heads/tails must contain only zero
// coverage, because Skia's scalar and vector blends can round differently.
const STROKE_RUN_GUARD: i32 = 16;
const POOL_BYTES: usize = TILE_BYTES;
/// Charged per cached tile for its key, cache slot and image headers.
const ENTRY_FIXED: usize = 2048;
/// The most one cached tile is charged: coverage that does not compress,
/// with full-run and native-region bookkeeping for every row.
const ENTRY_BYTES: usize = TILE_BYTES + 32 * 1024;
/// What a native region is charged: its intervals, with row headers.
fn region_bytes(region: &skia_safe::Region) -> usize {
    128 + 24 * region.compute_region_complexity()
}
const BUDGET: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ShapeKind {
    FilledRoundedRect,
    StrokedRoundedRect,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Recipe {
    kind: ShapeKind,
    geometry: [u32; 3], // width, height, normalized radius; origin becomes device phase
    width: u32,
    cap: StrokeCap,
    join: StrokeJoin,
    pattern: StrokePattern,
    linear: [u32; 4],
    phase: [u32; 2],
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct TileKey {
    recipe: Recipe,
    x: i32,
    y: i32,
}

#[derive(Clone)]
struct CoverageTile {
    coverage: Coverage,
    full: Vec<[u16; 4]>,
    interior: skia_safe::Region,
    edge: skia_safe::Region,
    support: Option<skia_safe::Region>,
    /// What this entry is charged against the budget.
    bytes: usize,
    /// The cache clock at this entry's last use.
    used: Cell<u64>,
}

/// One tile's `TILE` x `TILE` coverage without its repeated margins.
///
/// Most of a tile repeats: beside a corner the columns are all alike, below
/// it the rows are, and past the shape everything is zero. Only the rectangle
/// between the last leading and the first trailing repeat is stored; every
/// column left of it equals its first column, every column right of it its
/// last, and rows likewise. Reading with both coordinates clamped into the
/// rectangle therefore returns the tile's own byte for every pixel, which is
/// also what a clamp-tiled image shader samples.
#[derive(Clone)]
pub(super) struct TileMask {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    data: skia_safe::Data,
    image: Image,
}
impl TileMask {
    /// Leading and trailing entries equal to the first / last one, as the
    /// kept range `from..to` (one representative of each repeat stays).
    fn kept(lead: usize, trail: usize, len: usize) -> (usize, usize) {
        if lead >= len {
            (0, 1)
        } else {
            (lead - 1, len - trail + 1)
        }
    }
    pub(super) fn compress(pixels: &[u8]) -> Self {
        let side = TILE as usize;
        assert_eq!(pixels.len(), TILE_BYTES);
        let row = |y: usize| &pixels[y * side..(y + 1) * side];
        let (mut lead, mut trail) = (side, side);
        for y in 0..side {
            let row = row(y);
            let (first, last) = (row[0], row[side - 1]);
            lead = lead.min(row.iter().position(|&v| v != first).unwrap_or(side));
            trail = trail.min(row.iter().rev().position(|&v| v != last).unwrap_or(side));
        }
        let (left, right) = Self::kept(lead, trail, side);
        let lead_rows = (0..side).position(|y| row(y) != row(0)).unwrap_or(side);
        let trail_rows = (0..side)
            .rev()
            .position(|y| row(y) != row(side - 1))
            .unwrap_or(side);
        let (top, bottom) = Self::kept(lead_rows, trail_rows, side);
        let (width, height) = (right - left, bottom - top);
        let mut kept = Vec::with_capacity(width * height);
        for y in top..bottom {
            kept.extend_from_slice(&row(y)[left..right]);
        }
        let data = skia_safe::Data::new_copy(&kept);
        let info = ImageInfo::new(
            (width as i32, height as i32),
            skia_safe::ColorType::Alpha8,
            skia_safe::AlphaType::Premul,
            None,
        );
        // Coverage has no receiving canvas/clip and no native raster
        // delegation.
        let image = skia_safe::images::raster_from_data(&info, data.clone(), width)
            .expect("rounded-coverage: A8 image allocation refused");
        Self {
            left,
            top,
            width,
            height,
            data,
            image,
        }
    }
    /// Pixel bytes retained.
    fn bytes(&self) -> usize {
        self.width * self.height
    }
    fn kept_row(&self, y: usize) -> &[u8] {
        let y = y.clamp(self.top, self.top + self.height - 1) - self.top;
        &self.data[y * self.width..(y + 1) * self.width]
    }
    #[cfg(test)]
    pub(super) fn sample(&self, x: usize, y: usize) -> u8 {
        self.kept_row(y)[x.clamp(self.left, self.left + self.width - 1) - self.left]
    }
    /// Tile row `y`, columns `from..from + out.len()`.
    pub(super) fn copy_row(&self, y: usize, from: usize, out: &mut [u8]) {
        let row = self.kept_row(y);
        let to = from + out.len();
        let (left, right) = (self.left, self.left + self.width);
        let before = left.clamp(from, to) - from;
        let after = right.clamp(from, to) - from;
        out[..before].fill(row[0]);
        out[after..].fill(row[self.width - 1]);
        if before < after {
            out[before..after].copy_from_slice(&row[from + before - left..from + after - left]);
        }
    }
    /// The whole tile, `TILE_BYTES` long.
    pub(super) fn expand(&self, out: &mut [u8]) {
        assert_eq!(out.len(), TILE_BYTES);
        for (y, row) in out.chunks_exact_mut(TILE as usize).enumerate() {
            self.copy_row(y, 0, row);
        }
    }
    /// Coverage shader for a tile placed at device `placement`. It is only
    /// ever drawn under a clip inside the tile, where clamping is exact.
    pub(super) fn shader(&self, placement: (f32, f32)) -> skia_safe::Shader {
        self.image
            .to_shader(
                (skia_safe::TileMode::Clamp, skia_safe::TileMode::Clamp),
                skia_safe::SamplingOptions::default(),
                Some(&Matrix::translate((
                    placement.0 + self.left as f32,
                    placement.1 + self.top as f32,
                ))),
            )
            .expect("rounded-coverage: coverage shader allocation refused")
    }
}

/// A tile's coverage bytes, in the form its kind is composited from.
#[derive(Clone)]
enum Coverage {
    /// A fill (and so every clip): sampled through a shader.
    Mask(TileMask),
    /// A stroke: drawn as images under its support.
    Pieces(Vec<StrokePiece>),
}
impl Coverage {
    /// The whole tile, `TILE_BYTES` long.
    fn expand(&self, out: &mut [u8]) {
        match self {
            Coverage::Mask(mask) => mask.expand(out),
            Coverage::Pieces(pieces) => {
                assert_eq!(out.len(), TILE_BYTES);
                out.fill(0);
                for piece in pieces {
                    let width = piece.image.width() as usize;
                    for (row, bytes) in piece.data.chunks_exact(width).enumerate() {
                        let at = (piece.y as usize + row) * TILE as usize + piece.x as usize;
                        out[at..at + width].copy_from_slice(bytes);
                    }
                }
            }
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Coverage::Mask(mask) => mask.bytes(),
            Coverage::Pieces(pieces) => pieces.iter().map(|p| 256 + p.data.len()).sum(),
        }
    }
}
impl CoverageTile {
    /// A fill tile's coverage.
    fn mask(&self) -> &TileMask {
        match &self.coverage {
            Coverage::Mask(mask) => mask,
            Coverage::Pieces(_) => panic!("rounded-coverage: a stroke tile has no fill mask"),
        }
    }
}

/// A tile row and its column spans, left to right.
type RowSpans = (i32, Vec<(i32, i32)>);

/// A block of a stroke tile's coverage, at `(x, y)` inside the tile.
#[derive(Clone)]
struct StrokePiece {
    x: i32,
    y: i32,
    data: skia_safe::Data,
    image: Image,
}
/// The most blocks one stroke tile is split into.
const STROKE_PIECES: usize = 16;

/// A stroke tile's coverage as images that together hold every row's
/// `spans` (the tile's `support`, or whole rows without one). A stroke is
/// drawn image by image under that support, so each row is still blended as
/// the same spans as from one whole-tile image; rows are grouped into blocks
/// only to leave out the empty middle of the tile.
fn stroke_pieces(pixels: &[u8], spans: &[RowSpans]) -> Vec<StrokePiece> {
    // Bytes a block may waste on columns its rows do not all need.
    const SLACK: i32 = 1024;
    // (top, bottom, left, right, bytes its rows need)
    let mut blocks: Vec<(i32, i32, i32, i32, i32)> = Vec::new();
    for (y, row) in spans {
        let (Some(first), Some(last)) = (row.first(), row.last()) else {
            continue;
        };
        let (left, right) = (first.0, last.1);
        match blocks.last_mut() {
            Some(block)
                if block.1 == *y && {
                    let (l, r) = (block.2.min(left), block.3.max(right));
                    (r - l) * (y + 1 - block.0) - (block.4 + right - left) <= SLACK
                } =>
            {
                block.1 = y + 1;
                block.2 = block.2.min(left);
                block.3 = block.3.max(right);
                block.4 += right - left;
            }
            _ => blocks.push((*y, y + 1, left, right, right - left)),
        }
    }
    if blocks.len() > STROKE_PIECES {
        // One block over everything: still every row's spans.
        let all = blocks.iter().fold((TILE, 0, TILE, 0, 0), |all, block| {
            (
                all.0.min(block.0),
                all.1.max(block.1),
                all.2.min(block.2),
                all.3.max(block.3),
                0,
            )
        });
        blocks = vec![all];
    }
    blocks
        .into_iter()
        .map(|(top, bottom, left, right, _)| {
            let (width, height) = ((right - left) as usize, (bottom - top) as usize);
            let mut block = Vec::with_capacity(width * height);
            for y in top as usize..bottom as usize {
                let at = y * TILE as usize;
                block.extend_from_slice(&pixels[at + left as usize..at + right as usize]);
            }
            let info = ImageInfo::new(
                (width as i32, height as i32),
                skia_safe::ColorType::Alpha8,
                skia_safe::AlphaType::Premul,
                None,
            );
            let data = skia_safe::Data::new_copy(&block);
            let image = skia_safe::images::raster_from_data(&info, data.clone(), width)
                .expect("rounded-stroke: A8 image allocation refused");
            StrokePiece {
                x: left,
                y: top,
                data,
                image,
            }
        })
        .collect()
}
/// A byte class searched eight bytes at a time.
#[derive(Clone, Copy)]
enum Byte {
    Zero,
    NonZero,
    Full,
    NotFull,
}
impl Byte {
    fn matches(self, v: u8) -> bool {
        match self {
            Byte::Zero => v == 0,
            Byte::NonZero => v != 0,
            Byte::Full => v == 255,
            Byte::NotFull => v != 255,
        }
    }
    /// Whether some byte of `word` matches (exact).
    fn in_word(self, word: u64) -> bool {
        const LOW: u64 = 0x0101_0101_0101_0101;
        const HIGH: u64 = 0x8080_8080_8080_8080;
        let has_zero_byte = |x: u64| x.wrapping_sub(LOW) & !x & HIGH != 0;
        match self {
            Byte::Zero => has_zero_byte(word),
            Byte::NonZero => word != 0,
            Byte::Full => has_zero_byte(!word),
            Byte::NotFull => word != u64::MAX,
        }
    }
    fn word(row: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(row[at..at + 8].try_into().expect("eight bytes"))
    }
    /// First index at or after `from` holding a matching byte.
    fn find(self, row: &[u8], from: usize) -> Option<usize> {
        let mut i = from;
        while i % 8 != 0 && i < row.len() {
            if self.matches(row[i]) {
                return Some(i);
            }
            i += 1;
        }
        while i + 8 <= row.len() && !self.in_word(Self::word(row, i)) {
            i += 8;
        }
        (i..row.len()).find(|&i| self.matches(row[i]))
    }
    /// Last matching index.
    fn rfind(self, row: &[u8]) -> Option<usize> {
        let mut end = row.len();
        while end % 8 != 0 {
            if self.matches(row[end - 1]) {
                return Some(end - 1);
            }
            end -= 1;
        }
        while end >= 8 && !self.in_word(Self::word(row, end - 8)) {
            end -= 8;
        }
        (0..end).rev().find(|&i| self.matches(row[i]))
    }
}

/// Runs of `keep` bytes in one tile row, left to right; `skip` is its
/// complement.
fn row_runs(row: &[u8], keep: Byte, skip: Byte) -> impl Iterator<Item = (usize, usize)> {
    let mut x = 0;
    std::iter::from_fn(move || {
        let left = keep.find(row, x)?;
        let right = skip.find(row, left).unwrap_or(row.len());
        x = right;
        Some((left, right))
    })
}

/// Union of integer rectangles. Each row's spans are first extended into the
/// previous row's identical spans, then unioned pairwise as a balanced tree;
/// a region union is canonical, so the result equals sequential unions at
/// O(n log n) instead of O(n^2) span work.
fn region_from_row_spans(rows: impl Iterator<Item = (i32, Vec<(i32, i32)>)>) -> skia_safe::Region {
    let mut rects: Vec<skia_safe::IRect> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut previous: Vec<(i32, i32)> = Vec::new();
    let mut previous_y = i32::MIN;
    for (y, spans) in rows {
        if y == previous_y + 1 && spans == previous {
            for &index in &open {
                rects[index].bottom = y + 1;
            }
        } else {
            open.clear();
            for &(left, right) in &spans {
                open.push(rects.len());
                rects.push(skia_safe::IRect::new(left, y, right, y + 1));
            }
            previous = spans;
        }
        previous_y = y;
    }
    union_rects(&rects)
}

fn union_rects(rects: &[skia_safe::IRect]) -> skia_safe::Region {
    match rects {
        [] => skia_safe::Region::new(),
        [rect] => {
            let mut region = skia_safe::Region::new();
            region.set_rect(*rect);
            region
        }
        _ => {
            let (a, b) = rects.split_at(rects.len() / 2);
            let mut region = union_rects(a);
            region.op_region(&union_rects(b), skia_safe::region::RegionOp::Union);
            region
        }
    }
}

fn full_rects(pixels: &[u8]) -> (Vec<[u16; 4]>, [u16; 4]) {
    let mut rects: Vec<[u16; 4]> = Vec::new();
    let mut support = [TILE as u16, TILE as u16, 0, 0];
    for (y, row) in pixels.chunks_exact(TILE as usize).enumerate() {
        let Some(first) = Byte::NonZero.find(row, 0) else {
            continue;
        };
        let last = Byte::NonZero.rfind(row).expect("row has a sample");
        support[0] = support[0].min(first as u16);
        support[1] = support[1].min(y as u16);
        support[2] = support[2].max((last + 1) as u16);
        support[3] = support[3].max((y + 1) as u16);
        for (left, x) in row_runs(row, Byte::Full, Byte::NotFull) {
            if let Some(last) = rects
                .last_mut()
                .filter(|r| r[0] == left as u16 && r[2] == x as u16 && r[3] == y as u16)
            {
                last[3] = (y + 1) as u16;
            } else {
                rects.push([left as u16, y as u16, x as u16, (y + 1) as u16]);
            }
        }
    }
    // Filled rounded rectangles are convex, so each row has at most one
    // full run. This bounds metadata before it enters the shared budget.
    assert!(
        rects.len() <= TILE as usize,
        "rounded-fill: full-run metadata bound"
    );
    if support[2] == 0 {
        support = [0; 4];
    }
    (rects, support)
}

/// One cache moves with its window through both backend frame handoffs.
pub(crate) struct RoundedCoverage {
    vector: bool,
    /// Vector output shrinks rounded clips by [`clip::COMPOSITOR_CLIP_INSET`].
    inset_clips: bool,
    tiles: HashMap<TileKey, Rc<CoverageTile>>,
    /// Sum of the cached tiles' `bytes`.
    tile_bytes: usize,
    /// Advances on every tile use; the smallest stamp is evicted first.
    clock: u64,
    pixels: Vec<u8>,
    budget: usize,
    clips: Vec<clip::SavedClip>,
    clip_bytes: usize,
    clip_floors: Vec<usize>,
    root_checkpoint: Option<usize>,
    /// Reusable raster opacity-layer surfaces (per window, like the tiles).
    pub(crate) layer_scratch: super::layer_scratch::LayerScratch,
    #[cfg(test)]
    misses: usize,
    #[cfg(test)]
    preflight_rasterizations: usize,
    #[cfg(test)]
    edge_first: bool,
    #[cfg(test)]
    force_tiled_fill: bool,
    #[cfg(test)]
    force_tiled_clip: bool,
}
impl RoundedCoverage {
    pub(crate) fn new() -> Self {
        Self::with_budget(BUDGET)
    }
    #[cfg(any(
        feature = "pdf",
        all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        )
    ))]
    pub(crate) fn for_vector() -> Self {
        let mut result = Self::new();
        result.vector = true;
        result
    }
    /// Vector output for the GPU compositor, whose rounded clips shrink by
    /// [`clip::COMPOSITOR_CLIP_INSET`].
    #[cfg(all(
        feature = "__wgpu-core",
        any(target_os = "macos", windows, target_os = "linux")
    ))]
    pub(crate) fn for_compositor() -> Self {
        let mut result = Self::for_vector();
        result.inset_clips = true;
        result
    }
    fn with_budget(budget: usize) -> Self {
        assert!(
            budget >= POOL_BYTES + ENTRY_BYTES + 8192,
            "rounded-stroke: budget cannot hold pool and one tile"
        );
        Self {
            vector: false,
            inset_clips: false,
            tiles: HashMap::new(),
            tile_bytes: 0,
            clock: 0,
            pixels: Vec::new(),
            budget,
            clips: Vec::new(),
            clip_bytes: 0,
            clip_floors: Vec::new(),
            root_checkpoint: None,
            layer_scratch: super::layer_scratch::LayerScratch::default(),
            #[cfg(test)]
            misses: 0,
            #[cfg(test)]
            preflight_rasterizations: 0,
            #[cfg(test)]
            edge_first: false,
            #[cfg(test)]
            force_tiled_fill: false,
            #[cfg(test)]
            force_tiled_clip: false,
        }
    }
    fn owned_bytes(&self) -> usize {
        POOL_BYTES + 8192 + self.tile_bytes + self.clip_bytes
    }
    /// Drop the least recently used tile.
    fn evict_tile(&mut self, refusal: &str) {
        let victim = self
            .tiles
            .iter()
            .min_by_key(|(_, tile)| tile.used.get())
            .map(|(key, _)| key.clone())
            .expect(refusal);
        if let Some(tile) = self.tiles.remove(&victim) {
            self.tile_bytes -= tile.bytes;
        }
    }
    fn tile(
        &mut self,
        key: TileKey,
        kernel: &kernel::Kernel,
        origin: (i32, i32),
    ) -> Rc<CoverageTile> {
        self.clock += 1;
        if let Some(tile) = self.tiles.get(&key) {
            tile.used.set(self.clock);
            return tile.clone();
        }
        while self.owned_bytes() + ENTRY_BYTES > self.budget {
            self.evict_tile("rounded-clip: reserved backing leaves no tile capacity");
        }
        self.pixels.resize(TILE_BYTES, 0);
        kernel.fill(&mut self.pixels, origin, (TILE as usize, TILE as usize));
        let (full, nonzero) = if key.recipe.kind == ShapeKind::FilledRoundedRect {
            full_rects(&self.pixels)
        } else {
            (Vec::new(), [0; 4])
        };
        let interior = union_rects(
            &full
                .iter()
                .map(|&[l, t, r, b]| skia_safe::IRect::new(l as i32, t as i32, r as i32, b as i32))
                .collect::<Vec<_>>(),
        );
        let mut edge = skia_safe::Region::new();
        edge.set_rect(skia_safe::IRect::new(
            nonzero[0] as i32,
            nonzero[1] as i32,
            nonzero[2] as i32,
            nonzero[3] as i32,
        ));
        edge.op_region(&interior, skia_safe::region::RegionOp::Difference);
        // A solid stroke has at most two nonzero runs per row. Cache their
        // union so warm drawing need not blend the transparent interior.
        // Patterned strokes retain the original bounded image path.
        let stroke = key.recipe.kind == ShapeKind::StrokedRoundedRect;
        let support_spans: Option<Vec<RowSpans>> =
            (stroke && key.recipe.pattern == StrokePattern::Solid).then(|| {
                self.pixels
                    .chunks_exact(TILE as usize)
                    .enumerate()
                    .map(|(y, row)| {
                        let spans = row_runs(row, Byte::NonZero, Byte::Zero)
                            .map(|(left, right)| {
                                (
                                    (left as i32 - STROKE_RUN_GUARD).max(0),
                                    (right as i32 + STROKE_RUN_GUARD).min(TILE),
                                )
                            })
                            .collect();
                        (y as i32, spans)
                    })
                    .collect()
            });
        // The pooled bytes are copied once, without what a draw never reads.
        let coverage = match (&support_spans, stroke) {
            (Some(spans), _) => Coverage::Pieces(stroke_pieces(&self.pixels, spans)),
            // A patterned stroke is drawn without a support clip: whole rows.
            (None, true) => {
                let rows: Vec<_> = (0..TILE).map(|y| (y, vec![(0, TILE)])).collect();
                Coverage::Pieces(stroke_pieces(&self.pixels, &rows))
            }
            (None, false) => Coverage::Mask(TileMask::compress(&self.pixels)),
        };
        let support = support_spans.map(|spans| region_from_row_spans(spans.into_iter()));
        let bytes = ENTRY_FIXED
            + coverage.bytes()
            + full.len() * 8
            + region_bytes(&interior)
            + region_bytes(&edge)
            + support.as_ref().map_or(0, region_bytes);
        assert!(bytes <= ENTRY_BYTES, "rounded-coverage: entry charge bound");
        let tile = Rc::new(CoverageTile {
            coverage,
            full,
            interior,
            edge,
            support,
            bytes,
            used: Cell::new(self.clock),
        });
        self.tile_bytes += bytes;
        self.tiles.insert(key, tile.clone());
        #[cfg(test)]
        {
            self.misses += 1;
        }
        assert!(self.owned_bytes() <= self.budget, "coverage byte budget");
        tile
    }
    #[cfg(test)]
    fn tile_bytes_for_test(&self) -> Vec<(String, Vec<u8>)> {
        let mut tiles: Vec<_> = self
            .tiles
            .iter()
            .map(|(key, tile)| {
                let mut pixels = vec![0; TILE_BYTES];
                tile.coverage.expand(&mut pixels);
                (format!("{key:?}"), pixels)
            })
            .collect();
        tiles.sort_by(|a, b| a.0.cmp(&b.0));
        tiles
    }
    pub(crate) fn draw(
        &mut self,
        canvas: &Canvas,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        material: &Paint,
        stroke: &Stroke,
        caches: (&mut crate::GradientCache, &mut crate::EffectCache),
    ) {
        let (gradient, effects) = caches;
        let composition = paint_convert::normalized_stroke_paint(
            material,
            stroke,
            gradient,
            &canvas.local_to_device_as_3x3(),
            effects,
        );
        self.draw_shape(canvas, rect, radius, Some(stroke), composition);
    }
    pub(crate) fn draw_fill(
        &mut self,
        canvas: &Canvas,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        material: &Paint,
        gradient: &mut crate::GradientCache,
        effects: &mut crate::EffectCache,
    ) {
        let composition = paint_convert::normalized_fill_paint(
            material,
            gradient,
            Some(rect),
            &canvas.local_to_device_as_3x3(),
            effects,
        );
        self.draw_shape(canvas, rect, radius, None, composition);
    }
    pub(super) fn draw_shape(
        &mut self,
        canvas: &Canvas,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        declaration: Option<&Stroke>,
        composition: skia_safe::Paint,
    ) {
        if self.vector {
            let radius = rect.normalized_corner_radius(radius);
            let native = Rect::from_xywh(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            canvas.draw_rrect(
                skia_safe::RRect::new_rect_xy(native, radius, radius),
                &composition,
            );
            return;
        }
        let shape_span = openapp_trace::span_enter!("paint::rounded_shape");
        let mask = self.active_clip(canvas);
        clip::submit_mask(canvas, mask, |canvas| {
            let mut composition = composition.clone();
            let Some(CoveragePlan {
                kind,
                original,
                integer,
                left,
                top,
                right,
                bottom,
                opaque,
                first_x,
                first_y,
                last_x,
                last_y,
                recipe,
                kernel,
            }) = coverage_plan(canvas, rect, radius, declaration)
            else {
                return;
            };
            composition.set_style(skia_safe::paint::Style::Fill);
            composition.set_path_effect(None);
            let shader = composition.shader();
            let saved = canvas.save();
            canvas.reset_matrix();
            struct Restore<'a>(&'a Canvas, usize);
            impl Drop for Restore<'_> {
                fn drop(&mut self) {
                    self.0.restore_to_count(self.1);
                }
            }
            let _restore = Restore(canvas, saved);
            // Tiles are padded to 256px. Clip transparent padding before image
            // composition, using the same conservative device bounds that plan
            // coverage. Small controls must not blend a whole tile of zero alpha.
            canvas.clip_rect(
                Rect::from_ltrb(
                    (f64::from(left) + integer.0) as f32,
                    (f64::from(top) + integer.1) as f32,
                    (f64::from(right) + integer.0) as f32,
                    (f64::from(bottom) + integer.1) as f32,
                ),
                None,
                Some(false),
            );
            #[cfg(test)]
            let direct_fill = !self.force_tiled_fill;
            #[cfg(not(test))]
            let direct_fill = true;
            if let Some(rect) = opaque.filter(|_| direct_fill) {
                let mut native = composition.clone();
                if let Some(shader) = &shader {
                    native.set_shader(shader.with_local_matrix(&original));
                }
                canvas.draw_rect(rect, &native);
                return;
            }
            for iy in first_y..last_y {
                // Tiles the shape covers whole are plain rectangles of the
                // material. A run of them along the row is drawn as one wide
                // rectangle: the same pixels, in long spans instead of one
                // short span per tile and row.
                let whole = |ix: i32| {
                    direct_fill
                        && kind == ShapeKind::FilledRoundedRect
                        && kernel.fully_covers(
                            (left + ix * TILE, top + iy * TILE),
                            (TILE as usize, TILE as usize),
                        )
                };
                let mut run_end = first_x;
                for ix in first_x..last_x {
                    let tile_left = left + ix * TILE;
                    let tile_top = top + iy * TILE;
                    if ix < run_end {
                        continue;
                    }
                    if whole(ix) {
                        run_end = ix + 1;
                        while run_end < last_x && whole(run_end) {
                            run_end += 1;
                        }
                        let mut native = composition.clone();
                        if let Some(shader) = &shader {
                            native.set_shader(shader.with_local_matrix(&original));
                        }
                        let x = (f64::from(tile_left) + integer.0) as f32;
                        let y = (f64::from(tile_top) + integer.1) as f32;
                        canvas.draw_rect(
                            Rect::from_xywh(x, y, ((run_end - ix) * TILE) as f32, TILE as f32),
                            &native,
                        );
                        continue;
                    }
                    let tile = self.tile(
                        TileKey {
                            recipe: recipe.clone(),
                            x: ix,
                            y: iy,
                        },
                        &kernel,
                        (tile_left, tile_top),
                    );
                    let placement = (
                        (f64::from(tile_left) + integer.0) as f32,
                        (f64::from(tile_top) + integer.1) as f32,
                    );
                    // Skia positions an image in its image-local frame. Cancel
                    // that integer placement in the material mapping so every
                    // image samples the original logical paint, not a new gradient.
                    let material_at = |at: (f32, f32)| {
                        shader.as_ref().map(|shader| {
                            let mut mapping = original;
                            mapping.post_translate((-at.0, -at.1));
                            shader.with_local_matrix(&mapping)
                        })
                    };
                    if kind == ShapeKind::FilledRoundedRect {
                        let mut interior = tile
                            .interior
                            .translated((placement.0 as i32, placement.1 as i32));
                        if !direct_fill {
                            interior = skia_safe::Region::new();
                            for &[l, t, r, b] in &tile.full {
                                interior.op_rect(
                                    skia_safe::IRect::new(
                                        placement.0 as i32 + l as i32,
                                        placement.1 as i32 + t as i32,
                                        placement.0 as i32 + r as i32,
                                        placement.1 as i32 + b as i32,
                                    ),
                                    skia_safe::region::RegionOp::Union,
                                );
                            }
                        }
                        let mut native = composition.clone();
                        if let Some(shader) = &shader {
                            native.set_shader(shader.with_local_matrix(&original));
                        }
                        if direct_fill {
                            let count = canvas.save();
                            canvas.clip_region(&interior, Some(skia_safe::ClipOp::Intersect));
                            canvas.draw_rect(
                                Rect::from_xywh(placement.0, placement.1, TILE as f32, TILE as f32),
                                &native,
                            );
                            canvas.restore_to_count(count);
                        } else {
                            for rect in skia_safe::region::Iterator::new(&interior) {
                                canvas.draw_rect(
                                    Rect::from_ltrb(
                                        rect.left as f32,
                                        rect.top as f32,
                                        rect.right as f32,
                                        rect.bottom as f32,
                                    ),
                                    &native,
                                );
                            }
                        }
                        // Image composition is only for non-full pixels. Full pixels
                        // use the original native material, avoiding its shader/image
                        // path's one-level translucent blend change.
                        let edge = tile
                            .edge
                            .translated((placement.0 as i32, placement.1 as i32));
                        let count = canvas.save();
                        canvas.clip_region(&edge, Some(skia_safe::ClipOp::Intersect));
                        // Filled shapes and receiving clips submit the same A8 shader,
                        // avoiding the host-specific image/solid blend rounding split.
                        canvas.clip_shader(
                            tile.mask().shader(placement),
                            Some(skia_safe::ClipOp::Intersect),
                        );
                        canvas.draw_rect(
                            Rect::from_xywh(placement.0, placement.1, TILE as f32, TILE as f32),
                            &native,
                        );
                        canvas.restore_to_count(count);
                    } else {
                        let count = canvas.save();
                        if direct_fill && let Some(support) = &tile.support {
                            canvas.clip_region(
                                &support.translated((placement.0 as i32, placement.1 as i32)),
                                Some(skia_safe::ClipOp::Intersect),
                            );
                        }
                        let Coverage::Pieces(pieces) = &tile.coverage else {
                            panic!("rounded-stroke: a fill tile has no stroke pieces");
                        };
                        if direct_fill {
                            for piece in pieces {
                                let at =
                                    (placement.0 + piece.x as f32, placement.1 + piece.y as f32);
                                if let Some(material) = material_at(at) {
                                    composition.set_shader(material);
                                }
                                canvas.draw_image(&piece.image, at, Some(&composition));
                            }
                        } else {
                            // Test-only whole-tile route: one image, whole rows.
                            let mut pixels = vec![0; TILE_BYTES];
                            tile.coverage.expand(&mut pixels);
                            let rows: Vec<_> = (0..TILE).map(|y| (y, vec![(0, TILE)])).collect();
                            if let Some(material) = material_at(placement) {
                                composition.set_shader(material);
                            }
                            for piece in stroke_pieces(&pixels, &rows) {
                                canvas.draw_image(&piece.image, placement, Some(&composition));
                            }
                        }
                        canvas.restore_to_count(count);
                    }
                }
            }
        });
        openapp_trace::span_exit!(shape_span);
    }
}

struct CoveragePlan {
    kind: ShapeKind,
    original: Matrix,
    integer: (f64, f64),
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    opaque: Option<Rect>,
    first_x: i32,
    first_y: i32,
    last_x: i32,
    last_y: i32,
    recipe: Recipe,
    kernel: kernel::Kernel,
}
/// `rect` as [`coverage_plan`] can place it on the `f32` pixel grid: `rect`
/// itself unless it reaches past that grid. A shape that does is `None` when it
/// lies outside `clip`; else its edges far outside `clip` are brought near it,
/// which leaves every pixel in `clip` as it was — an edge moves only where the
/// clip shows the straight inside of the shape, clear of its corners and outline.
fn near_clip(
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    radius: f32,
    stroke: &Stroke,
    matrix: [f32; 9],
    clip: skia_safe::IRect,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    // Half the grid, so the outline and the antialiased fringe fit too.
    const REACH: f64 = 8_388_608.0;
    let [a, b, tx, c, d, ty] = [0, 1, 2, 3, 4, 5].map(|i| f64::from(matrix[i]));
    let (left, top) = (f64::from(rect.origin.x), f64::from(rect.origin.y));
    let right = left + f64::from(rect.size.width);
    let bottom = top + f64::from(rect.size.height);
    let reaches =
        |x: f64, y: f64| (a * x + b * y + tx).abs() > REACH || (c * x + d * y + ty).abs() > REACH;
    let corners = [(left, top), (right, top), (left, bottom), (right, bottom)];
    if !corners.into_iter().any(|(x, y)| reaches(x, y)) {
        return Some(rect);
    }
    // The clip in the shape's own coordinates.
    let determinant = a * d - b * c;
    let shown = [
        (clip.left, clip.top),
        (clip.right, clip.top),
        (clip.left, clip.bottom),
        (clip.right, clip.bottom),
    ]
    .map(|(x, y)| {
        let (x, y) = (f64::from(x) - tx, f64::from(y) - ty);
        ((d * x - b * y) / determinant, (a * y - c * x) / determinant)
    });
    let pixel = (a.abs() + b.abs() + c.abs() + d.abs()) / determinant.abs();
    let margin = 2.0 * (f64::from(radius) + f64::from(stroke.width) + pixel);
    let near = |from: f64, to: f64, axis: fn((f64, f64)) -> f64| {
        let shown = shown.map(axis);
        let low = shown.into_iter().fold(f64::INFINITY, f64::min) - margin;
        let high = shown.into_iter().fold(f64::NEG_INFINITY, f64::max) + margin;
        (from < high && to > low).then(|| (from.max(low), to.min(high)))
    };
    let (left, right) = near(left, right, |p| p.0)?;
    let (top, bottom) = near(top, bottom, |p| p.1)?;
    Some(openapp_geo::space::Rect::new(
        left as f32,
        top as f32,
        (right - left) as f32,
        (bottom - top) as f32,
    ))
}
fn coverage_plan(
    canvas: &Canvas,
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    radius: f32,
    declaration: Option<&Stroke>,
) -> Option<CoveragePlan> {
    let radius = rect.normalized_corner_radius(radius);
    let stock = Stroke::default();
    let stroke = declaration.unwrap_or(&stock);
    let kind = if declaration.is_some() {
        ShapeKind::StrokedRoundedRect
    } else {
        ShapeKind::FilledRoundedRect
    };
    let original = canvas.local_to_device_as_3x3();
    assert!(
        !original.has_perspective(),
        "rounded-stroke: unsupported perspective transform"
    );
    assert!(
        original.is_finite(),
        "rounded-stroke: unsupported non-finite transform"
    );
    let mut v = [0.0; 9];
    original.get_9(&mut v);
    let determinant = f64::from(v[0]) * f64::from(v[4]) - f64::from(v[1]) * f64::from(v[3]);
    assert!(
        determinant.is_finite() && determinant != 0.0,
        "rounded-stroke: unsupported singular transform"
    );
    assert!(
        [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
            stroke.width
        ]
        .iter()
        .all(|x| x.is_finite())
            && stroke.width >= 0.0,
        "rounded-stroke: unsupported non-finite geometry or negative width"
    );
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return None;
    }
    let clip = canvas.device_clip_bounds()?;
    let rect = near_clip(rect, radius, stroke, v, clip)?;
    // Normalize the geometry origin before f32 device addition. Integer
    // placement is not part of coverage identity and is applied once below.
    let x = f64::from(v[0]) * f64::from(rect.origin.x)
        + f64::from(v[1]) * f64::from(rect.origin.y)
        + f64::from(v[2]);
    let y = f64::from(v[3]) * f64::from(rect.origin.x)
        + f64::from(v[4]) * f64::from(rect.origin.y)
        + f64::from(v[5]);
    let integer = (x.floor(), y.floor());
    let phase = ((x - integer.0) as f32, (y - integer.1) as f32);
    assert!(
        super::paint_convert::on_pixel_grid(integer),
        "rounded-stroke: unsupported device placement range"
    );
    let canonical = Matrix::new_all(v[0], v[1], phase.0, v[3], v[4], phase.1, 0.0, 0.0, 1.0);
    let geometry = Rect::from_xywh(0.0, 0.0, rect.size.width, rect.size.height);
    let geometry_recipe = [rect.size.width, rect.size.height, radius];
    let linear = [v[0], v[1], v[3], v[4]];
    let fractional = [phase.0, phase.1];
    let kernel = match kind {
        ShapeKind::StrokedRoundedRect => {
            kernel::Kernel::new(geometry_recipe, stroke, linear, fractional)
        }
        ShapeKind::FilledRoundedRect => kernel::Kernel::filled(geometry_recipe, linear, fractional),
    };
    let recipe = Recipe {
        kind,
        geometry: [
            rect.size.width.to_bits(),
            rect.size.height.to_bits(),
            radius.to_bits(),
        ],
        width: stroke.width.to_bits(),
        cap: stroke.cap,
        join: stroke.join,
        pattern: stroke.pattern,
        linear: [
            v[0].to_bits(),
            v[1].to_bits(),
            v[3].to_bits(),
            v[4].to_bits(),
        ],
        phase: [phase.0.to_bits(), phase.1.to_bits()],
    };
    // Exactly integer, axis-aligned square fills have no partial samples.
    // Use f64 products of the original f32 inputs; an f32 map_rect could
    // round a fractional edge to an integer and incorrectly elect this path.
    let end = (
        integer.0 + f64::from(v[0]) * f64::from(rect.size.width),
        integer.1 + f64::from(v[4]) * f64::from(rect.size.height),
    );
    let opaque = (kind == ShapeKind::FilledRoundedRect
        && radius == 0.0
        && v[1] == 0.0
        && v[3] == 0.0
        && phase == (0.0, 0.0)
        && end.0.fract() == 0.0
        && end.1.fract() == 0.0
        && end.0.abs() <= 16_777_216.0
        && end.1.abs() <= 16_777_216.0)
        .then(|| {
            Rect::from_ltrb(
                integer.0.min(end.0) as f32,
                integer.1.min(end.1) as f32,
                integer.0.max(end.0) as f32,
                integer.1.max(end.1) as f32,
            )
        });
    let (bounds, _) = canonical.map_rect(geometry);
    // Conservative default miter limit (4) plus the AA fringe. Hairlines
    // have device width one regardless of the linear transform.
    let norm = (v[0].abs() + v[1].abs()).max(v[3].abs() + v[4].abs());
    let pad = if declaration.is_some() {
        (2.0 * stroke.width * norm).max(1.0) + 1.0
    } else {
        1.0
    };
    let bounds = Rect::from_ltrb(
        (bounds.left - pad).floor(),
        (bounds.top - pad).floor(),
        (bounds.right + pad).ceil(),
        (bounds.bottom + pad).ceil(),
    );
    assert!(
        bounds.is_finite()
            && [bounds.left, bounds.top, bounds.right, bounds.bottom]
                .iter()
                .all(|n| n.abs() <= 16_777_216.0),
        "rounded-stroke: unsupported coverage extent"
    );
    // The receiving clip may expose only the fully opaque interior of a
    // rounded shape. In that case the exact coverage is a device rect;
    // no padded tiles, region construction or mask shader are needed.
    let opaque = opaque.or_else(|| {
        (kind == ShapeKind::FilledRoundedRect
            && kernel.fully_covers(
                (clip.left - integer.0 as i32, clip.top - integer.1 as i32),
                (clip.width() as usize, clip.height() as usize),
            ))
        .then(|| {
            Rect::from_ltrb(
                clip.left as f32,
                clip.top as f32,
                clip.right as f32,
                clip.bottom as f32,
            )
        })
    });
    let left = bounds.left as i32;
    let top = bounds.top as i32;
    let right = bounds.right as i32;
    let bottom = bounds.bottom as i32;
    let visible_left = (clip.left as f64 - integer.0).max(f64::from(bounds.left));
    let visible_top = (clip.top as f64 - integer.1).max(f64::from(bounds.top));
    let visible_right = (clip.right as f64 - integer.0).min(f64::from(bounds.right));
    let visible_bottom = (clip.bottom as f64 - integer.1).min(f64::from(bounds.bottom));
    if visible_left >= visible_right || visible_top >= visible_bottom {
        return None;
    }
    let first_x = ((visible_left - f64::from(left)) / f64::from(TILE)).floor() as i32;
    let first_y = ((visible_top - f64::from(top)) / f64::from(TILE)).floor() as i32;
    let last_x = ((visible_right - f64::from(left)) / f64::from(TILE)).ceil() as i32;
    let last_y = ((visible_bottom - f64::from(top)) / f64::from(TILE)).ceil() as i32;
    Some(CoveragePlan {
        kind,
        original,
        integer,
        left,
        top,
        right,
        bottom,
        opaque,
        first_x,
        first_y,
        last_x,
        last_y,
        recipe,
        kernel,
    })
}

/// Exact 0..=255 coverage of an axis-aligned rounded rect with device
/// top-left `left_top`, device `size` and uniform `radius`, written into the
/// `grid`-sized `out`: pixel `(x, y)` is device pixel `origin + (x, y)`. The
/// same recipe as rounded fills, so it is host-independent and shifting the
/// rect by whole pixels shifts the coverage exactly.
pub(super) fn rrect_coverage(
    left_top: (f32, f32),
    size: (f32, f32),
    radius: f32,
    origin: (i32, i32),
    grid: (usize, usize),
    out: &mut [u8],
) {
    let anchor = (left_top.0.floor(), left_top.1.floor());
    let kernel = kernel::Kernel::filled(
        [size.0, size.1, radius],
        [1.0, 0.0, 0.0, 1.0],
        [left_top.0 - anchor.0, left_top.1 - anchor.1],
    );
    kernel.fill(
        out,
        (origin.0 - anchor.0 as i32, origin.1 - anchor.1 as i32),
        grid,
    );
}

mod clip;

#[path = "rounded_stroke_kernel.rs"]
mod kernel;

#[cfg(test)]
#[path = "rounded_coverage_tests.rs"]
mod tests;
