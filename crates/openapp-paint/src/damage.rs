//! [`DamageSet`] — disjoint dirty-region tracking for partial repaint.
//!
//! A bounded set of disjoint dirty rectangles with three
//! load-bearing heuristic limits — overlap-coalesce, capacity-8 smallest-
//! growth-ratio replacement, and 80% full-repaint fall-through.
//!
//! The set is built by the per-window paint pass between
//! `Runtime::layout()` and `Runtime::paint()`: every widget whose
//! `paint_dirty == true` contributes its `bounds_prev ∪ bounds_current`
//! rectangle via [`DamageSet::add`]. After the walk, [`DamageSet::rects`]
//! yields the disjoint regions the Skia multi-clip path will apply
//! (one SkPath built from `add_rect` per region; one `clip_path` call
//! sets the union as the active clip), and [`DamageSet::bounding_rect`]
//! yields the bounding bbox used as the widget-side fast-skip filter on
//! `PaintCtx::damage_rect`.
//!
//! ## The three limits
//!
//! The naive "union of all dirty bounds" approach defeats partial
//! repaint when dirty widgets are scattered across the window (100
//! 1-pixel-tall widgets spread across 1920×1080 have a bounding union
//! that covers ~the whole window). The DamageSet maintains a set of
//! *disjoint* dirty rects, not a single union, with these three limits
//! that each prevent a documented anti-shape:
//!
//! 1. **Overlap-coalesce.** When a new rect overlaps any existing rect,
//!    merge into the bounding union of the two. Without this, two
//!    disjoint clip rects sharing pixels would re-paint the shared
//!    region twice (incorrect plus wasteful). After each merge the new
//!    union may now overlap a third rect, so the scan iterates until
//!    the set stabilizes. One exception keeps the limit from defeating
//!    itself: when the bounding union would cover more than twice what
//!    the two rects cover (a tall side pane crossing a wide row), the
//!    existing rect stays and only the parts of the new rect outside it
//!    are added, so the set stays disjoint without the wasted area.
//!
//! 2. **Capacity-8 smallest-growth-ratio.** Beyond 8 rects the per-clip
//!    bookkeeping cost (~10µs Skia clip-path setup per rect on M-series)
//!    exceeds the savings from precise clipping. When the set is at
//!    capacity and a 9th rect arrives, the implementation scans all 36
//!    candidate unions (28 existing-existing pairs + 8 existing-new
//!    pairs) and merges the pair with the smallest
//!    `area(union) / (area(a) + area(b))` ratio — the pair "least
//!    penalized by merging". A ratio of 1.0 means the rects are
//!    touching (zero waste); ratios > 1.0 mean the union covers area
//!    that wasn't dirty.
//!
//! 3. **80% full-repaint fall-through.** When the total damage area
//!    (sum of rect areas, NOT bounding-union area) crosses 80% of the
//!    window area, the multi-clip overhead exceeds the cost of a single
//!    full-window repaint. The set collapses to a single full-window
//!    rect and [`DamageSet::is_full_repaint`] returns `true`. The
//!    inequality is **strict greater-than** (`> 0.8`); exactly 80% does
//!    NOT trigger fall-through (boundary documented for the
//!    `damage_eighty_percent_threshold_falls_through_to_single_full_window_rect`
//!    boundary test).
//!
//! ## Capacity
//!
//! The cap is `CAPACITY = 8` on every host, a fixed value rather than a
//! tunable knob.

use openapp_geo::Rect;

/// Maximum number of disjoint dirty rects retained per window.
///
/// Beyond 8 the per-clip Skia overhead exceeds the
/// savings from precise damage tracking. The value is fixed; it is not a
/// tunable.
pub const CAPACITY: usize = 8;

/// Window-area fraction above which the set collapses to a single full-
/// window rect. Strict inequality (`> 0.8`) — exactly 80% does NOT
/// trigger fall-through.
pub const FULL_REPAINT_THRESHOLD: f64 = 0.8;

/// The canonical partial-repaint engagement gate (opt-OUT: ON by default;
/// `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0` disables).
///
/// **Single source of truth (architectural_debt Entry 19).** BOTH gate
/// sites — `SkiaPainter::begin_frame_into`'s whole-canvas-clear suppression
/// (this crate) and `Runtime::paint`'s multi-clip + per-widget `skip_self`
/// gate (`openapp-widget`) — MUST call this. They previously read the env
/// independently; a one-sided flip mismatched whole-canvas-clear vs
/// partial-skip → flicker. Routing both through one function makes that
/// divergence structurally impossible.
pub fn partial_repaint_engaged() -> bool {
    openapp_env::env_flag(
        "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT",
        openapp_env::Default::On,
    )
}

/// The pure classifier behind [`partial_repaint_engaged`]: `value` is the
/// raw `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` reading (`None` = unset).
/// Unset keeps the established ON default; present values use the shared
/// strict boolean classifier (unknown values keep the ON default). Split out so the opt-out semantics are
/// pinned by a unit test WITHOUT mutating the process environment (the crate
/// is `forbid(unsafe_code)`, and `std::env::set_var` is `unsafe` from edition
/// 2024 — a lib unit test shares its process with every other unit test).
#[cfg(test)]
fn partial_repaint_engaged_from(value: Option<&std::ffi::OsStr>) -> bool {
    value.and_then(openapp_env::parse_flag).unwrap_or(true)
}

/// Disjoint dirty-region tracker driving partial repaint.
///
/// Built per-frame between `Runtime::layout()` and `Runtime::paint()`:
/// every widget with `paint_dirty == true` contributes a rect via
/// [`Self::add`]; the Skia paint pass consumes [`Self::rects`] for its
/// multi-clip path; the widget-side fast-skip filter consumes
/// [`Self::bounding_rect`].
///
/// The set has three states:
/// 1. Empty (zero rects, no damage, paint pass may skip entirely).
/// 2. Disjoint multi-rect (1-8 rects, multi-clip applies).
/// 3. Full-repaint ([`Self::is_full_repaint`] returns `true`; single
///    full-window rect; paint pass falls back to whole-canvas clip).
#[derive(Debug, Clone)]
pub struct DamageSet {
    /// Disjoint rectangles after applying the overlap-coalesce limit.
    /// Length bounded by [`CAPACITY`] (= 8) modulo the in-progress
    /// merges during [`Self::add`].
    rects: Vec<Rect>,
    /// Window size in logical pixels — basis for the 80% threshold
    /// computation. `(0, 0)` is permitted (degenerate window); the
    /// threshold check then trivially returns false (`area == 0`).
    window_size: (u32, u32),
    /// `true` iff the 80% threshold tripped and the set was collapsed
    /// to a single full-window rect. Surfaces via [`Self::is_full_repaint`]
    /// for the multi-clip driver's fast-path decision.
    full_repaint: bool,
}

impl DamageSet {
    /// Construct an empty `DamageSet` for a window of the given size in
    /// logical pixels.
    ///
    /// The window size is captured at construction; subsequent calls to
    /// [`Self::add`] use it to compute the 80% threshold. The window size
    /// cannot change mid-set (the runtime constructs a fresh `DamageSet`
    /// per frame).
    pub fn new(window_size: (u32, u32)) -> Self {
        Self {
            rects: Vec::with_capacity(CAPACITY),
            window_size,
            full_repaint: false,
        }
    }

    /// Add a dirty rect, applying the three-limit heuristic
    /// described in the module docs.
    ///
    /// **Limit 1 — overlap-coalesce.** If `r` overlaps any existing
    /// rect, replace that rect with the bounding union of the two. The
    /// new union may now overlap a third existing rect, so the scan
    /// restarts from the beginning until the set stabilizes (no
    /// overlaps remain). Termination is guaranteed: each merge reduces
    /// the rect count by 1, so the loop runs at most [`CAPACITY`] = 8
    /// times.
    ///
    /// **Limit 2 — capacity-8 smallest-growth-ratio.** If the set
    /// already holds [`CAPACITY`] rects and `r` doesn't overlap any of
    /// them, scan all 36 candidate unions (28 existing-existing pairs +
    /// 8 existing-new pairs with `r`) and merge the pair with the
    /// smallest `area(union) / (area(a) + area(b))` ratio. Tie-break
    /// deterministically (lowest combined index first). Both the
    /// "incoming `r` merges with an existing rect" path and the
    /// "two existing rects merge; `r` inserts standalone" path are
    /// candidates — picking only one of the two subsets is a documented
    /// wrong shape (see [`DamageSet`] module docs).
    ///
    /// **Limit 3 — 80% full-repaint fall-through.** After limits 1+2,
    /// the implementation sums the area of every rect in the set and
    /// compares to the window area. If the ratio is strictly greater
    /// than [`FULL_REPAINT_THRESHOLD`] (0.8), the set collapses to a
    /// single full-window rect and [`Self::is_full_repaint`] returns
    /// `true` for the rest of this `DamageSet`'s lifetime. The
    /// threshold uses **sum of rect areas**, NOT bounding-union area —
    /// two 50K-pixel rects on opposite corners of a 1M-pixel window
    /// sum to 100K (10%, multi-clip is worthwhile) even though their
    /// bounding union covers ~1M (would incorrectly fall through if you
    /// used union area).
    ///
    /// Once `full_repaint == true`, further `add` calls are no-ops
    /// (the set is already at its maximally-coarse representation;
    /// adding more rects cannot improve precision).
    ///
    /// Empty rects (`width <= 0.0 || height <= 0.0`) are silently
    /// dropped — they contribute zero pixels and cannot be made
    /// non-empty by union.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a full set whose capacity-8 merge scan yields no candidate pair.
    pub fn add(&mut self, r: Rect) {
        // Once we're in full-repaint mode, further adds are no-ops: the
        // single full-window rect already covers any incoming damage.
        if self.full_repaint {
            return;
        }
        // Drop empty / degenerate rects — they cannot contribute any
        // pixels and would only churn the heuristic.
        if r.size.width <= 0.0 || r.size.height <= 0.0 {
            return;
        }
        // ── Limit 1: overlap-coalesce, or split when the union wastes ─
        // `pending` holds rects still to be placed: the incoming rect, and
        // the parts of it that a split left outside an existing rect.
        let mut pending = vec![r];
        let mut steps = 0;
        'place: while let Some(mut current) = pending.pop() {
            // Each split replaces a rect by smaller parts that clear one
            // existing rect, so the work is finite; the bound makes that
            // unconditional by falling back to plain merging.
            steps += 1;
            let may_split = steps <= 4 * CAPACITY;
            while let Some(idx) = self
                .rects
                .iter()
                .position(|existing| existing.intersects(current))
            {
                let existing = self.rects[idx];
                let merged = bounding_union(existing, current);
                if may_split && wastes(existing, current, merged) {
                    // Keep `existing`; place what `current` adds beside it.
                    pending.extend(outside(current, existing));
                    continue 'place;
                }
                // Merge into the bounding union; it may overlap a third
                // rect, so the scan continues with the union.
                self.rects.swap_remove(idx);
                current = merged;
            }
            self.insert_disjoint(current);
        }
        // ── Limit 3: 80% full-repaint fall-through ───────────────────
        let window_area = (self.window_size.0 as f64) * (self.window_size.1 as f64);
        if window_area > 0.0 {
            let total_area: f64 = self.rects.iter().map(|r| rect_area_f64(*r)).sum();
            let ratio = total_area / window_area;
            // Strict greater-than per the documented boundary contract
            // — exactly 80% does NOT trigger fall-through.
            if ratio > FULL_REPAINT_THRESHOLD {
                self.full_repaint = true;
                self.rects.clear();
                let full = Rect::new(
                    0.0,
                    0.0,
                    self.window_size.0 as f32,
                    self.window_size.1 as f32,
                );
                self.rects.push(full);
            }
        }
    }

    /// Limit 2: place a rect that overlaps nothing in the set, merging the
    /// least-penalized pair when the set is at capacity.
    fn insert_disjoint(&mut self, current: Rect) {
        if self.rects.len() < CAPACITY {
            // Room at the inn — insert directly.
            self.rects.push(current);
        } else {
            // At capacity. Build the candidate set: 28 existing-existing
            // pairs + 8 existing-new pairs (with `current`). Pick the
            // pair with the smallest area(union) / (area(a) + area(b))
            // ratio. Tie-break by lowest combined index for
            // determinism.
            //
            // The candidate set MUST include both subsets — merging
            // `current` with an adjacent existing rect can be the
            // smallest-growth move when `current` is touching an
            // existing rect, AND merging two adjacent existing rects
            // (letting `current` insert standalone) can be the smallest
            // move when two existing rects are touching each other.
            // Picking only one subset is the documented wrong shape.
            let n = self.rects.len();
            // best = (growth_ratio, i, j, is_new_pair)
            // For existing-existing pairs (i < j < n), `is_new_pair = false`.
            // For existing-new pairs (i < n, j = n), `is_new_pair = true`.
            let mut best: Option<(f64, usize, usize, bool)> = None;
            // 28 existing-existing pairs.
            for i in 0..n {
                for j in (i + 1)..n {
                    let ratio = growth_ratio(self.rects[i], self.rects[j]);
                    if best.is_none_or(|(b, _, _, _)| ratio < b) {
                        best = Some((ratio, i, j, false));
                    }
                }
            }
            // 8 existing-new pairs.
            for i in 0..n {
                let ratio = growth_ratio(self.rects[i], current);
                if best.is_none_or(|(b, _, _, _)| ratio < b) {
                    best = Some((ratio, i, n, true));
                }
            }
            // best is always Some here because n == CAPACITY >= 1 so
            // the existing-new loop ran at least once. The unwrap is
            // documented unreachable on degenerate inputs.
            let (_ratio, i, j, is_new_pair) =
                best.expect("capacity-8 smallest-growth candidate scan produced no candidate");
            if is_new_pair {
                // Merge `current` with rects[i]; rects stays at n entries.
                let merged = bounding_union(self.rects[i], current);
                self.rects[i] = merged;
            } else {
                // Merge rects[i] with rects[j]; insert `current` into
                // the freed slot. swap_remove the higher index first to
                // keep the lower index stable.
                let merged = bounding_union(self.rects[i], self.rects[j]);
                self.rects.swap_remove(j);
                self.rects[i] = merged;
                self.rects.push(current);
            }
            // Re-coalesce: the capacity-8 merge replaced a rect with a
            // bounding union, and that union can geometrically OVERLAP
            // another rect that neither input overlapped before — engulfing
            // a rect that previously sat in the gap between the two merged
            // rects. This applies to BOTH branches:
            //   • existing-existing: the union of rects[i] and rects[j] can
            //     engulf the standalone-pushed `current`;
            //   • existing-new: the union of rects[i] and `current` can
            //     engulf a third existing rect that lay between them.
            // (Both paths are reachable — verified by the live-add witnesses
            // `capacity_8_existing_existing_merge_keeps_set_disjoint` and
            // the `prop_damage_disjoint` oracle.) Limit 1 only coalesced the
            // *incoming* rect against the set; it cannot foresee an overlap
            // created later by a capacity merge. Restore the documented
            // DISJOINT invariant (module docs §1) before Limit 3 sums areas,
            // so the overlap is not double-counted into a spurious
            // full-window repaint.
            self.coalesce_overlaps();
        }
    }

    /// Fold any pairwise-intersecting rects in `self.rects` into their
    /// bounding unions until the set is pairwise-disjoint again.
    ///
    /// Mirrors the Limit-1 overlap-coalesce loop but operates over the whole
    /// retained set (not an external incoming rect). Used to restore the
    /// documented DISJOINT invariant after a capacity-8 merge replaces a
    /// rect with a bounding union that may overlap a third rect (see the
    /// call site in [`Self::add`]).
    ///
    /// Termination is guaranteed: every merge reduces the rect count by 1,
    /// so the outer loop runs at most [`CAPACITY`] times. The defensive
    /// bound (`2 × CAPACITY`) matches the Limit-1 loop.
    fn coalesce_overlaps(&mut self) {
        let mut guard = 0;
        loop {
            guard += 1;
            debug_assert!(
                guard <= 2 * CAPACITY,
                "coalesce_overlaps loop exceeded defensive iteration bound"
            );
            // Find the first intersecting pair (i < j), if any.
            let mut found: Option<(usize, usize)> = None;
            'scan: for i in 0..self.rects.len() {
                for j in (i + 1)..self.rects.len() {
                    if self.rects[i].intersects(self.rects[j]) {
                        found = Some((i, j));
                        break 'scan;
                    }
                }
            }
            match found {
                Some((i, j)) => {
                    // Fold j into i, drop j. swap_remove the higher index
                    // (j) so the lower index (i) stays stable.
                    let merged = bounding_union(self.rects[i], self.rects[j]);
                    self.rects.swap_remove(j);
                    self.rects[i] = merged;
                }
                None => break,
            }
        }
    }

    /// Iterator over the disjoint dirty regions.
    ///
    /// In the full-repaint state ([`Self::is_full_repaint`] returns
    /// `true`) this yields a single full-window rect; in the multi-rect
    /// state it yields up to [`CAPACITY`] (= 8) disjoint rectangles; in
    /// the empty state it yields nothing (the paint pass may skip
    /// entirely).
    pub fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        self.rects.iter().copied()
    }

    /// Bounding rectangle of all rects in the set, or `None` if empty.
    ///
    /// The widget-side fast-skip filter (`PaintCtx::damage_rect`) reads
    /// this: a widget whose bounds do NOT intersect the bounding rect
    /// is provably outside damage and can skip its paint pass. The Skia
    /// multi-clip provides the precise per-pixel mask inside the
    /// bounding rect — two layers, two granularities, both correct.
    pub fn bounding_rect(&self) -> Option<Rect> {
        Rect::union_all(self.rects.iter().copied())
    }

    /// `true` iff the 80% threshold fall-through tripped and the set
    /// holds a single full-window rect.
    ///
    /// The Skia multi-clip driver consults this on entry: when `true`,
    /// it skips the multi-clip path and lets the baseline whole-canvas
    /// clip from `begin_frame_into` cover the paint pass; when `false`
    /// and `rects.len() > 0`, it builds an SkPath from `add_rect`-per-
    /// region and calls `canvas.clip_path` once.
    pub fn is_full_repaint(&self) -> bool {
        self.full_repaint
    }

    /// `true` iff the set holds zero rects (no damage, paint pass may
    /// skip entirely).
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// Number of disjoint rects currently in the set. Bounded by
    /// [`CAPACITY`] in the non-full-repaint state; `1` in the full-
    /// repaint state.
    pub fn len(&self) -> usize {
        self.rects.len()
    }
}

/// Bounding union of two rectangles — the smallest axis-aligned rect
/// containing both.
///
/// Used by the overlap-coalesce limit (merging two intersecting rects
/// into a single covering rect) and by the capacity-8 limit (merging
/// the smallest-growth-ratio pair).
fn bounding_union(a: Rect, b: Rect) -> Rect {
    a.union(b)
}

/// `area(union(a, b)) / (area(a) + area(b))` — the merge cost metric
/// used by the capacity-8 smallest-growth-ratio limit.
///
/// A ratio of 1.0 means the two rects are exactly touching (zero
/// wasted pixels in the union); ratios > 1.0 mean the union covers
/// area that wasn't dirty in either input. Picking the pair with the
/// smallest ratio gives the merge that "wastes" the least extra
/// painted area.
///
/// Returns `f64::INFINITY` if both inputs are empty (zero combined
/// area) — degenerate; should not occur because `add()` drops empty
/// rects, but defensive against future mutation.
fn growth_ratio(a: Rect, b: Rect) -> f64 {
    let area_a = rect_area_f64(a);
    let area_b = rect_area_f64(b);
    let union_area = rect_area_f64(bounding_union(a, b));
    let denom = area_a + area_b;
    if denom <= 0.0 {
        f64::INFINITY
    } else {
        union_area / denom
    }
}

/// Area of a rectangle in `f64` (the 80% threshold and growth-ratio
/// computations work in `f64` to avoid premature precision loss on
/// large windows).
///
/// Negative dimensions clamp to zero (the rest of the crate treats
/// negative-size rects as empty per `Rect::contains` semantics).
fn rect_area_f64(r: Rect) -> f64 {
    let w = r.size.width.max(0.0) as f64;
    let h = r.size.height.max(0.0) as f64;
    w * h
}

fn right_of(r: Rect) -> f32 {
    r.origin.x + r.size.width
}

fn bottom_of(r: Rect) -> f32 {
    r.origin.y + r.size.height
}

/// Bounding-union area, as a multiple of the area two overlapping rects
/// actually cover, beyond which they are kept apart instead of merged.
const SPLIT_WASTE: f64 = 2.0;

/// Whether merging overlapping `a` and `b` into `merged` would repaint more
/// than [`SPLIT_WASTE`] times what they cover: a tall side pane and a wide
/// row crossing at one corner cover little, but bound most of the window.
fn wastes(a: Rect, b: Rect, merged: Rect) -> bool {
    let w = (right_of(a).min(right_of(b)) - a.origin.x.max(b.origin.x)).max(0.0) as f64;
    let h = (bottom_of(a).min(bottom_of(b)) - a.origin.y.max(b.origin.y)).max(0.0) as f64;
    let covered = rect_area_f64(a) + rect_area_f64(b) - w * h;
    rect_area_f64(merged) > SPLIT_WASTE * covered
}

/// The parts of `rect` outside `cover`, as up to four disjoint rects: the
/// full-width bands above and below, then the left and right remainders of
/// the rows the two share.
fn outside(rect: Rect, cover: Rect) -> impl Iterator<Item = Rect> {
    let top = cover.origin.y.clamp(rect.origin.y, bottom_of(rect));
    let bottom = bottom_of(cover).clamp(rect.origin.y, bottom_of(rect));
    let left = cover.origin.x.clamp(rect.origin.x, right_of(rect));
    let right = right_of(cover).clamp(rect.origin.x, right_of(rect));
    [
        Rect::new(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            top - rect.origin.y,
        ),
        Rect::new(
            rect.origin.x,
            bottom,
            rect.size.width,
            bottom_of(rect) - bottom,
        ),
        Rect::new(rect.origin.x, top, left - rect.origin.x, bottom - top),
        Rect::new(right, top, right_of(rect) - right, bottom - top),
    ]
    .into_iter()
    .filter(|part| part.size.width > 0.0 && part.size.height > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covered(set: &DamageSet, x: f32, y: f32) -> bool {
        set.rects()
            .any(|r| x >= r.origin.x && x < right_of(r) && y >= r.origin.y && y < bottom_of(r))
    }

    fn pairwise_disjoint(set: &DamageSet) -> bool {
        let rects: Vec<Rect> = set.rects().collect();
        (0..rects.len()).all(|i| (i + 1..rects.len()).all(|j| !rects[i].intersects(rects[j])))
    }

    #[test]
    fn a_side_pane_crossing_a_wide_row_is_not_merged_into_their_bounding_box() {
        let mut set = DamageSet::new((1280, 800));
        let pane = Rect::new(0.0, 141.0, 230.0, 626.0);
        let row = Rect::new(225.0, 350.0, 1055.0, 70.0);
        set.add(pane);
        set.add(row);
        let area: f64 = set.rects().map(rect_area_f64).sum();
        // What the two cover, not the 1280 x 626 box around them.
        let overlap = 5.0 * 70.0;
        assert_eq!(area, rect_area_f64(pane) + rect_area_f64(row) - overlap);
        assert!(pairwise_disjoint(&set));
        assert!(!set.is_full_repaint());
        for (x, y) in [
            (1.0, 142.0),
            (229.0, 766.0),
            (226.0, 351.0),
            (1279.0, 419.0),
        ] {
            assert!(covered(&set, x, y), "({x}, {y}) is damaged");
        }
        assert!(!covered(&set, 700.0, 200.0), "the area between stays clean");
    }

    #[test]
    fn the_same_crossing_in_either_order_covers_the_same_pixels() {
        let pane = Rect::new(0.0, 141.0, 230.0, 626.0);
        let row = Rect::new(225.0, 350.0, 1055.0, 70.0);
        let mut a = DamageSet::new((1280, 800));
        a.add(pane);
        a.add(row);
        let mut b = DamageSet::new((1280, 800));
        b.add(row);
        b.add(pane);
        assert!(pairwise_disjoint(&b));
        for x in (0..1280).step_by(7) {
            for y in (0..800).step_by(7) {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                assert_eq!(covered(&a, x, y), covered(&b, x, y), "({x}, {y})");
            }
        }
    }

    #[test]
    fn a_moved_widgets_old_and_new_bounds_still_merge_into_one_rect() {
        let mut set = DamageSet::new((1280, 800));
        set.add(Rect::new(100.0, 100.0, 200.0, 50.0));
        set.add(Rect::new(110.0, 104.0, 200.0, 50.0));
        assert_eq!(set.len(), 1);
        assert_eq!(
            set.bounding_rect(),
            Some(Rect::new(100.0, 100.0, 210.0, 54.0))
        );
    }

    #[test]
    fn a_rect_splits_around_a_small_one_in_its_middle_only_when_merging_wastes() {
        // Enclosing an existing rect is a merge: the union IS the new rect.
        let mut set = DamageSet::new((1280, 800));
        set.add(Rect::new(300.0, 300.0, 20.0, 20.0));
        set.add(Rect::new(100.0, 100.0, 400.0, 400.0));
        assert_eq!(set.len(), 1);
        assert_eq!(
            set.bounding_rect(),
            Some(Rect::new(100.0, 100.0, 400.0, 400.0))
        );
    }

    /// Regression guard for the opt-out gate semantics (architectural_debt
    /// Entry 19). Both production gate sites call `partial_repaint_engaged`,
    /// which delegates to the shared environment parser with default ON over
    /// the live env reading — so pinning the classifier here pins BOTH; a
    /// one-sided / inverted flip cannot recur. The end-to-end env wiring is
    /// exercised by the `openapp-widget` `damage_*` integration tests, which
    /// set the variable per-process under nextest. If this goes RED the
    /// default behavior changed.
    #[test]
    fn partial_repaint_engaged_keeps_its_default_and_shared_false_values_disable() {
        use std::ffi::OsStr;
        assert!(
            partial_repaint_engaged_from(None),
            "unset must be ENGAGED (opt-out default-on)"
        );
        assert!(
            !partial_repaint_engaged_from(Some(OsStr::new("0"))),
            "\"0\" must DISABLE"
        );
        assert!(
            partial_repaint_engaged_from(Some(OsStr::new("1"))),
            "\"1\" must engage"
        );
        assert!(
            partial_repaint_engaged_from(Some(OsStr::new("anything-else"))),
            "Was: any nonempty value enabled; an unknown value now reads the declared ON default"
        );
        assert!(
            !partial_repaint_engaged_from(Some(OsStr::new(""))),
            "an explicit empty setting disables through the shared parser"
        );
    }

    /// A fresh `DamageSet` is empty, has no bounding rect, and is not
    /// in full-repaint state.
    #[test]
    fn new_is_empty_and_not_full_repaint() {
        let set = DamageSet::new((1920, 1080));
        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
        assert!(!set.is_full_repaint());
        assert_eq!(set.bounding_rect(), None);
    }

    /// Adding a single non-empty rect populates the set with one entry.
    #[test]
    fn add_single_rect_yields_one_entry() {
        let mut set = DamageSet::new((1000, 1000));
        set.add(Rect::new(10.0, 20.0, 30.0, 40.0));
        assert_eq!(set.len(), 1);
        assert_eq!(set.bounding_rect(), Some(Rect::new(10.0, 20.0, 30.0, 40.0)));
    }

    /// Empty rects are silently dropped — they cannot contribute pixels.
    #[test]
    fn add_empty_rect_is_noop() {
        let mut set = DamageSet::new((1000, 1000));
        set.add(Rect::new(0.0, 0.0, 0.0, 100.0)); // zero width
        set.add(Rect::new(0.0, 0.0, 100.0, 0.0)); // zero height
        set.add(Rect::new(0.0, 0.0, -5.0, 100.0)); // negative width
        assert!(set.is_empty());
    }

    /// Limit 1 — overlap-coalesce replaces two intersecting rects with
    /// their bounding union.
    #[test]
    fn overlap_coalesce_replaces_intersecting_rect_with_bounding_union() {
        let mut set = DamageSet::new((1000, 1000));
        set.add(Rect::new(0.0, 0.0, 100.0, 100.0));
        set.add(Rect::new(50.0, 50.0, 100.0, 100.0));
        assert_eq!(set.len(), 1);
        assert_eq!(set.rects().next(), Some(Rect::new(0.0, 0.0, 150.0, 150.0)));
    }

    /// Limit 2 — capacity stays bounded at 8 even under repeated
    /// non-overlapping inserts.
    #[test]
    fn capacity_stays_bounded_at_eight() {
        let mut set = DamageSet::new((10_000, 10_000));
        // Insert 20 disjoint 10×10 rects on a 100-px grid.
        for i in 0..20 {
            let x = (i as f32) * 100.0;
            set.add(Rect::new(x, 0.0, 10.0, 10.0));
        }
        assert!(set.len() <= CAPACITY, "len={} exceeds capacity", set.len());
        // No full-repaint trigger — total area = 20 × 100 = 2000 px²
        // out of 100M px², far below the 80% threshold.
        assert!(!set.is_full_repaint());
    }

    /// Limit 2 — the capacity-8 smallest-growth-ratio scan MUST consider
    /// BOTH the 28 existing-existing pairs AND the 8 existing-new pairs.
    /// `capacity_stays_bounded_at_eight` above only checks the bound, which
    /// holds under ANY merge policy that keeps len ≤ 8 — including an
    /// existing-new-only policy. This test pins WHICH pair merges.
    ///
    /// Build the set at capacity with one adjacent (touching) existing-
    /// existing pair (ratio 1.0) and an incoming rect far from everything.
    /// The smallest-growth move is the adjacent existing-existing merge, so
    /// the incoming rect inserts standalone. Dropping the existing-existing
    /// subset (the `for i in 0..n { for j in (i+1)..n {...} }` loop above)
    /// would force the incoming rect to merge into the nearest existing rect
    /// (large ratio) and leave the adjacent pair separate, so the 20×10 union
    /// rect would be absent and assertion (2) below would fail.
    #[test]
    fn capacity_8_picks_smallest_growth_pair_across_both_subsets() {
        let mut set = DamageSet::new((10_000, 10_000));
        // Adjacent pair: touching at x=10 (intersects() is strict, so they do
        // NOT coalesce on insert → both stay in the set).
        set.add(Rect::new(0.0, 0.0, 10.0, 10.0));
        set.add(Rect::new(10.0, 0.0, 10.0, 10.0));
        // Six far-apart rects → 8 total (at capacity).
        for k in 1..=6 {
            set.add(Rect::new((k as f32) * 1000.0, 0.0, 10.0, 10.0));
        }
        assert_eq!(set.len(), CAPACITY, "must be at capacity before 9th add");

        // 9th rect, far from everything → every existing-new growth_ratio is
        // large; the adjacent existing-existing pair (ratio 1.0) wins.
        set.add(Rect::new(9000.0, 0.0, 10.0, 10.0));

        let rects: Vec<Rect> = set.rects().collect();
        assert_eq!(set.len(), CAPACITY, "stays at capacity; rects={rects:?}");
        assert!(
            rects.iter().any(|r| *r == Rect::new(0.0, 0.0, 20.0, 10.0)),
            "adjacent existing-existing pair (ratio 1.0) must be chosen — its \
             20×10 union must be present; rects={rects:?}"
        );
        assert!(
            rects
                .iter()
                .any(|r| *r == Rect::new(9000.0, 0.0, 10.0, 10.0)),
            "distant incoming rect must insert standalone; rects={rects:?}"
        );
    }

    /// Limit 3 — total area below the 80% threshold keeps the multi-
    /// rect form.
    #[test]
    fn area_below_threshold_keeps_multi_rect_form() {
        let mut set = DamageSet::new((1000, 1000));
        // 8 rects × 100×100 each = 80K px² = 8% of 1M px².
        for i in 0..8 {
            let x = (i as f32) * 110.0;
            set.add(Rect::new(x, 0.0, 100.0, 100.0));
        }
        assert!(!set.is_full_repaint());
        assert_eq!(set.len(), 8);
    }

    /// Limit 3 — total area strictly above the 80% threshold collapses
    /// to a single full-window rect.
    #[test]
    fn area_above_threshold_falls_through_to_full_window() {
        let mut set = DamageSet::new((1000, 1000));
        // 1 huge rect covering 900×900 = 810K px² = 81% of 1M px².
        set.add(Rect::new(0.0, 0.0, 900.0, 900.0));
        assert!(set.is_full_repaint());
        assert_eq!(set.len(), 1);
        assert_eq!(
            set.rects().next(),
            Some(Rect::new(0.0, 0.0, 1000.0, 1000.0))
        );
    }

    /// `bounding_union` semantics — covers both inputs even when
    /// disjoint.
    #[test]
    fn bounding_union_covers_both_inputs() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(100.0, 100.0, 10.0, 10.0);
        let u = bounding_union(a, b);
        assert_eq!(u, Rect::new(0.0, 0.0, 110.0, 110.0));
    }

    /// `growth_ratio` returns 1.0 for two adjacent rects (zero wasted
    /// pixels in the union).
    #[test]
    fn growth_ratio_one_for_adjacent_rects() {
        // Two 10×10 rects touching at x=10 → union is 20×10 = 200,
        // sum-of-areas = 200, ratio = 1.0.
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(10.0, 0.0, 10.0, 10.0);
        let r = growth_ratio(a, b);
        assert!((r - 1.0).abs() < 1e-9, "expected 1.0, got {r}");
    }

    /// `growth_ratio` > 1.0 when the union covers area not in either
    /// input (the union "wastes" pixels).
    #[test]
    fn growth_ratio_greater_than_one_for_disjoint_rects() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(100.0, 100.0, 10.0, 10.0);
        let r = growth_ratio(a, b);
        // union = 110×110 = 12100; sum = 200. ratio = 60.5.
        assert!(r > 1.0);
        assert!((r - 60.5).abs() < 1e-9, "expected 60.5, got {r}");
    }

    /// cache-damage-1 (P2) — DISJOINTNESS regression witness for the
    /// capacity-8 existing-existing merge branch (`is_new_pair == false`).
    ///
    /// The pre-fix code, after merging two existing rects into their
    /// bounding union and pushing the incoming `current` standalone, NEVER
    /// re-ran the Limit-1 overlap-coalesce scan. The merged bounding-union
    /// rect can geometrically CONTAIN the standalone `current`, leaving the
    /// set holding a strictly-intersecting pair — a breach of the documented
    /// DISJOINT invariant (module docs, point 1) — whose overlap area is then
    /// double-counted in Limit-3's `total_area`, risking a spurious
    /// full-window repaint.
    ///
    /// Deterministic repro: build the set to capacity with two non-touching
    /// horizontal strips `i = (0,0,100,10)` and `j = (0,20,100,10)` (gap at
    /// y∈[10,20)) plus six far-apart rects, then add `(40,10,10,10)`. The
    /// global smallest growth pair is the existing-existing `(i, j)` pair
    /// (`union (0,0,100,30)` area 3000 / sum 2000 = ratio 1.5) which beats
    /// merging the incoming rect into any existing one. So `i,j` merge to
    /// `(0,0,100,30)` and `(40,10,10,10)` pushes standalone — but
    /// `(0,0,100,30)` CONTAINS `(40,10,10,10)`. Pre-fix the set holds an
    /// intersecting pair; post-fix the re-coalesce pass folds them.
    ///
    /// Asserts BOTH (a) every retained pair is pairwise non-intersecting and
    /// (b) the set did NOT spuriously collapse to a single full-window rect
    /// (`is_full_repaint() == false`; the geometry is far below 80%).
    #[test]
    fn capacity_8_existing_existing_merge_keeps_set_disjoint() {
        let mut set = DamageSet::new((10_000, 10_000));
        // Two non-touching strips (gap y∈[10,20)) → both stay in the set.
        set.add(Rect::new(0.0, 0.0, 100.0, 10.0)); // i
        set.add(Rect::new(0.0, 20.0, 100.0, 10.0)); // j
                                                    // Six far-apart rects → 8 total (at capacity). Far enough that every
                                                    // existing-new growth_ratio for the upcoming insert is large, so the
                                                    // existing-existing (i, j) pair (ratio 1.5) is the global minimum.
        for k in 1..=6 {
            set.add(Rect::new((k as f32) * 1000.0, 5000.0, 10.0, 10.0));
        }
        assert_eq!(set.len(), CAPACITY, "must be at capacity before 9th add");

        // 9th rect lands INSIDE the bounding union of (i, j) = (0,0,100,30).
        set.add(Rect::new(40.0, 10.0, 10.0, 10.0));

        let rects: Vec<Rect> = set.rects().collect();

        // (a) Pairwise disjointness — the documented core invariant.
        for a in 0..rects.len() {
            for b in (a + 1)..rects.len() {
                assert!(
                    !rects[a].intersects(rects[b]),
                    "DISJOINT invariant breached: rects[{a}]={:?} intersects \
                     rects[{b}]={:?}; full set = {rects:?}",
                    rects[a],
                    rects[b],
                );
            }
        }

        // (b) The set must NOT have spuriously fallen through to a single
        // full-window rect — total damage area here is a tiny fraction of
        // the 100M-px² window, nowhere near the 80% threshold.
        assert!(
            !set.is_full_repaint(),
            "set spuriously collapsed to full-repaint; rects={rects:?}"
        );
    }

    /// cache-damage-1 (P2) — DISJOINTNESS regression witness for the OTHER
    /// capacity-8 merge branch (`is_new_pair == true`).
    ///
    /// A tempting shortcut holds that merging `current` into one
    /// existing rect "cannot create a new overlap with another existing that
    /// current already didn't overlap". That is FALSE: the bounding union of
    /// `rects[i]` and `current` can engulf a THIRD existing rect that lay in
    /// the gap between them, even though neither `rects[i]` nor `current`
    /// individually overlapped it. So the re-coalesce pass must cover BOTH
    /// branches, not just existing-existing.
    ///
    /// Repro (verified reachable via the live `add` path): a wide `left`
    /// strip and a NARROW `mid` rect just to its right (in the gap), six
    /// far-apart fillers → 8 at capacity, then a wide `right` strip whose
    /// cheapest merge is into `left` (existing-new). The `left ∪ right` union
    /// spans across `mid` and engulfs it. Pre-fix the set holds an
    /// intersecting pair; post-fix the re-coalesce pass folds `mid` in too.
    #[test]
    fn capacity_8_existing_new_merge_keeps_set_disjoint() {
        let mut set = DamageSet::new((10_000, 10_000));
        let left = Rect::new(0.0, 18.0, 35.0, 14.7);
        // Narrow rect in the gap to the right of `left` — merging the
        // incoming wide `right` strip into it would be costly, so the
        // existing-new (left, right) pair wins instead, and the union
        // engulfs this rect.
        let mid = Rect::new(37.3, 21.0, 3.9, 5.9);
        set.add(left);
        set.add(mid);
        for k in 1..=5 {
            set.add(Rect::new(5000.0 + (k as f32) * 1000.0, 5000.0, 10.0, 10.0));
        }
        set.add(Rect::new(9000.0, 9000.0, 10.0, 10.0));
        assert_eq!(set.len(), CAPACITY, "must be at capacity before 9th add");

        // 9th rect: wide `right` strip aligned with `left`. Cheapest merge is
        // (left, right) → union (0,18,72.6,14.7) which engulfs `mid`.
        set.add(Rect::new(42.8, 18.0, 29.8, 14.7));

        let rects: Vec<Rect> = set.rects().collect();
        for a in 0..rects.len() {
            for b in (a + 1)..rects.len() {
                assert!(
                    !rects[a].intersects(rects[b]),
                    "DISJOINT invariant breached (is_new_pair path): \
                     rects[{a}]={:?} intersects rects[{b}]={:?}; full set = {rects:?}",
                    rects[a],
                    rects[b],
                );
            }
        }
        assert!(
            !set.is_full_repaint(),
            "set spuriously collapsed to full-repaint; rects={rects:?}"
        );
    }

    /// Once in full-repaint state, further `add()` calls are no-ops.
    #[test]
    fn full_repaint_state_makes_further_adds_no_ops() {
        let mut set = DamageSet::new((1000, 1000));
        set.add(Rect::new(0.0, 0.0, 1000.0, 1000.0)); // tripped
        assert!(set.is_full_repaint());
        assert_eq!(set.len(), 1);
        // Adding more rects should not change the set.
        set.add(Rect::new(5000.0, 5000.0, 10.0, 10.0));
        assert!(set.is_full_repaint());
        assert_eq!(set.len(), 1);
        assert_eq!(
            set.rects().next(),
            Some(Rect::new(0.0, 0.0, 1000.0, 1000.0))
        );
    }
}
