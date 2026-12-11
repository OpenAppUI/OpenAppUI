//! [`AxisMetrics`] — the monotone variable-extent prefix-sum axis (one per
//! axis: rows, cols) with a mandatory O(1) default-extent baseline.
//!
//! # The mass-scale pillar
//!
//! An [`AxisMetrics`] of a million tracks costs **O(1) baseline +
//! O(overrides)**, never a proportional allocation. [`AxisMetrics::new`] stores
//! a single `default_extent` that every track inherits; [`AxisMetrics::set_extent`]
//! records only the tracks that depart from that baseline, in a sparse
//! `BTreeMap`. A million uniform tracks allocate zero override entries — the
//! prefix sum is answered analytically from `default_extent * index`.
//!
//! # The two 1D pieces this generalizes
//!
//! - `openapp-widgets` `VirtualList` (`virtual_list/widget.rs`) inverts a
//!   scroll offset to a row with a UNIFORM division `content_y / row_height` —
//!   fixed-height only, no variable extents, no general inverse.
//! - `openapp-widgets` `TableView` (`table_view.rs`) rebuilds a full
//!   `Vec<(ColumnId, f32, f32)>` of column extents every paint, with no
//!   prefix-sum index and no virtualization.
//!
//! [`AxisMetrics`] is the shared prefix-sum primitive both fold into: variable
//! extents via sparse overrides, and a monotone [`AxisMetrics::index_at`]
//! descent that expresses the inverse the uniform division cannot.
//!
//! # Revert-replay (band-aid-immune)
//!
//! Each production line below is load-bearing against a behavioral witness arm
//! in `tests/spec_red_gr2_axis_metrics_prefix_sum.rs`:
//!
//! - Replacing [`offset_of`](AxisMetrics::offset_of)'s override-delta sum with
//!   the naive uniform `default_extent * index` (delta ≡ 0) re-REDs every
//!   override arm (`offset_of(501)` reads 10020 ≠ 10100).
//! - Making [`set_extent`](AxisMetrics::set_extent) a no-op re-REDs all override
//!   arms (the prefix sum falls back to pure uniform).
//! - Weakening [`index_at`](AxisMetrics::index_at)'s half-open probe (`<=` → `<`)
//!   re-REDs the boundary arm (`index_at(10100.0)` reads 500 ≠ 501).
//!
//! All three were dry-run reverted, observed RED, and restored → GREEN.

use std::collections::BTreeMap;

/// A monotone prefix sum over one axis of variable-extent tracks, with an O(1)
/// default-extent baseline and O(overrides) sparse departures from it.
///
/// One `AxisMetrics` describes ONE axis (all the rows, or all the columns) of a
/// grid. Every track is `default_extent` px unless [`set_extent`](Self::set_extent)
/// overrides it. The queries — [`offset_of`](Self::offset_of),
/// [`extent_of`](Self::extent_of), [`index_at`](Self::index_at),
/// [`total_extent`](Self::total_extent) — read a cumulative prefix sum that
/// composes the baseline with the sparse overrides.
///
/// # Cost
///
/// - Construction is O(1) regardless of `count` (the mass-scale pillar): a
///   million-track axis allocates no proportional storage.
/// - Storage is proportional to individual overrides, inherited ranges and
///   hidden runs. Completed inherited-range sums use one entry per range.
/// - [`offset_of`](Self::offset_of) / [`total_extent`](Self::total_extent) scan
///   inherited ranges and overrides together when overrides are present; without
///   overrides they binary-search cached inherited prefixes. Hidden runs use
///   binary search in both paths. [`index_at`](Self::index_at) performs an O(log count) descent using
///   these prefix queries. With no overrides or ranges, both remain effectively
///   O(1) / O(log count).
///
/// # Extents must be non-negative
///
/// The prefix sum is monotone only when every extent is `>= 0`. `default_extent`
/// and every value passed to [`set_extent`](Self::set_extent) are expected to be
/// non-negative and finite; a zero-extent track is a well-defined collapsed line
/// (its half-open span is empty, so [`index_at`](Self::index_at) never resolves
/// to it), but a negative extent breaks monotonicity and is a misuse.
///
/// # Example
///
/// ```
/// use openapp_grid::engine::AxisMetrics;
///
/// let mut rows = AxisMetrics::new(1000, 20.0); // 1000 tracks @ 20px baseline
/// rows.set_extent(500, 100.0);                 // one 100px override
///
/// assert_eq!(rows.offset_of(501), 10100.0);    // 501*20 + (100-20) = 10100
/// assert_eq!(rows.index_at(10050.0), 500);     // 10050 lands in the 100px track
/// assert_eq!(rows.total_extent(), 20080.0);    // 1000*20 + 80
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct AxisMetrics {
    /// Number of tracks on this axis (the `[0, count)` index domain).
    count: usize,
    /// The extent every track inherits unless overridden — the O(1) baseline.
    default_extent: f32,
    /// Sparse per-track extent overrides. Only tracks that depart from
    /// `default_extent` appear here, so storage is O(overrides), not O(count).
    /// Kept ordered (a `BTreeMap`) so the prefix sum can range over the
    /// overrides below an index and the inverse descent stays monotone.
    overrides: BTreeMap<usize, f32>,
    extent_ranges: Vec<(usize, usize, f32)>,
    // Ordered completed-range sums; never sized to the logical track count.
    extent_prefix: Vec<f64>,
    hidden_runs: Vec<(usize, usize)>,
    hidden_prefix: Vec<usize>,
}

// Field-wise `MemoEq` — the TOTAL equality `openapp_signals::derived` memoizes
// on. `AxisMetrics` carries `f32` extents, and a track extent is arithmetic on a
// viewport measurement, so `NaN` is a reachable state and `==` goes irreflexive
// the moment one appears (adversarial finding P1: a self-unequal value defeats
// the memo permanently). Written HERE rather than in `crate::memo_eq_impls`
// because the fields are private to this module; the macro's exhaustive
// destructuring makes a new field a compile error instead of a silently dropped
// comparison. Pinned from `memo_eq_impls`'s tests so the split cannot hide it.
openapp_geo::memo_eq_fields!(AxisMetrics {
    count,
    default_extent,
    overrides,
    extent_ranges,
    extent_prefix,
    hidden_runs,
    hidden_prefix
});

impl AxisMetrics {
    /// Construct an axis of `count` tracks all sized at `default_extent` — the
    /// O(1) mass-scale baseline (a million tracks allocate no proportional
    /// storage; nothing here is sized to `count`).
    #[must_use]
    pub fn new(count: usize, default_extent: f32) -> Self {
        Self {
            count,
            default_extent,
            overrides: BTreeMap::new(),
            extent_ranges: Vec::new(),
            extent_prefix: Vec::new(),
            hidden_runs: Vec::new(),
            hidden_prefix: Vec::new(),
        }
    }

    /// Override a single track's extent — the sparse departure from the uniform
    /// baseline. Only overridden indices cost storage (O(overrides), not
    /// O(count)); re-overriding the same `index` replaces the prior value.
    ///
    /// An out-of-range `index` (`>= count`) is ignored: it has no track to size
    /// and must not perturb [`total_extent`](Self::total_extent) or any
    /// [`offset_of`](Self::offset_of).
    pub fn set_extent(&mut self, index: usize, px: f32) {
        if index < self.count {
            self.overrides.insert(index, px);
        }
    }

    /// Read an explicit single-track override, excluding inherited range/default sizes.
    pub fn extent_override(&self, index: usize) -> Option<f32> {
        self.overrides.get(&index).copied()
    }

    /// Remove a single-track override and resume the inherited range/default size.
    pub fn clear_extent(&mut self, index: usize) {
        self.overrides.remove(&index);
    }

    /// Set a half-open range's inherited extent without expanding its tracks.
    /// Ranges are clipped to this axis; later range writes replace overlapping
    /// ranges. Individual `set_extent` overrides retain precedence. Storage and
    /// prefix work are proportional to disjoint ranges and individual overrides.
    pub fn set_extent_range(&mut self, range: std::ops::Range<usize>, px: f32) {
        let end = range.end.min(self.count);
        if range.start >= end {
            return;
        }
        let mut next = Vec::new();
        for &(a, b, v) in &self.extent_ranges {
            if b <= range.start || a >= end {
                next.push((a, b, v));
                continue;
            }
            if a < range.start {
                next.push((a, range.start, v));
            }
            if b > end {
                next.push((end, b, v));
            }
        }
        next.push((range.start, end, px));
        next.sort_by_key(|r| r.0);
        self.extent_ranges.clear();
        for (a, b, v) in next {
            if let Some(last) = self.extent_ranges.last_mut()
                && last.1 == a
                && last.2 == v
            {
                last.1 = b;
            } else {
                self.extent_ranges.push((a, b, v));
            }
        }
        self.rebuild_extent_prefix();
    }
    /// Replace all inherited ranges in O(n log n) work and O(n) storage.
    ///
    /// Ranges are clipped to this axis; later input ranges win on overlaps, as
    /// with successive `set_extent_range` calls on an empty range list. Explicit
    /// single-track overrides and hidden tracks retain their precedence. Empty
    /// input clears inherited ranges. Extents must be finite and nonnegative,
    /// just as for `set_extent` and `set_extent_range`.
    pub fn set_extent_ranges(
        &mut self,
        ranges: impl IntoIterator<Item = (std::ops::Range<usize>, f32)>,
    ) {
        let mut events = Vec::new();
        for (priority, (range, px)) in ranges.into_iter().enumerate() {
            let end = range.end.min(self.count);
            if range.start < end {
                events.push((range.start, true, priority, px));
                events.push((end, false, priority, px));
            }
        }
        events.sort_by_key(|event| event.0);
        let mut active = BTreeMap::new();
        let mut next: Vec<(usize, usize, f32)> = Vec::new();
        let mut start = 0;
        let mut i = 0;
        while i < events.len() {
            let position = events[i].0;
            if start < position
                && let Some((_, &px)) = active.last_key_value()
            {
                if let Some(last) = next.last_mut()
                    && last.1 == start
                    && last.2 == px
                {
                    last.1 = position;
                } else {
                    next.push((start, position, px));
                }
            }
            while i < events.len() && events[i].0 == position {
                let (_, entering, priority, px) = events[i];
                if entering {
                    active.insert(priority, px);
                } else {
                    active.remove(&priority);
                }
                i += 1;
            }
            start = position;
        }
        self.extent_ranges = next;
        self.rebuild_extent_prefix();
    }
    fn rebuild_extent_prefix(&mut self) {
        self.extent_prefix.clear();
        // Positive segment sums avoid cancellation when inherited sizes differ
        // greatly from the default, even when the small result is representable.
        let mut total = 0.0_f64;
        let mut cursor = 0;
        for &(a, b, px) in &self.extent_ranges {
            total += self.visible_extent(cursor, a, self.default_extent);
            total += self.visible_extent(a, b, px);
            self.extent_prefix.push(total);
            cursor = b;
        }
    }

    fn visible_extent(&self, start: usize, end: usize, px: f32) -> f64 {
        let count = end - start - (self.hidden_before(end) - self.hidden_before(start));
        count as f64 * f64::from(px)
    }

    // Walk successive disjoint intervals with a shared range cursor. Overrides
    // split segments before summing; no large default is subtracted afterward.
    fn inherited_between(&self, mut start: usize, end: usize, range: &mut usize) -> f64 {
        let mut total = 0.0;
        while start < end {
            let Some(&(a, b, px)) = self.extent_ranges.get(*range) else {
                total += self.visible_extent(start, end, self.default_extent);
                break;
            };
            if b <= start {
                *range += 1;
                continue;
            }
            if start < a {
                let stop = end.min(a);
                total += self.visible_extent(start, stop, self.default_extent);
                start = stop;
            } else {
                let stop = end.min(b);
                total += self.visible_extent(start, stop, px);
                start = stop;
            }
        }
        total
    }

    fn base_extent(&self, index: usize) -> f32 {
        let i = self.extent_ranges.partition_point(|r| r.0 <= index);
        if i > 0 && index < self.extent_ranges[i - 1].1 {
            self.extent_ranges[i - 1].2
        } else {
            self.default_extent
        }
    }
    fn next_base(&self, mut index: usize) -> Option<usize> {
        while index < self.count {
            let i = self.extent_ranges.partition_point(|r| r.0 <= index);
            if i > 0 && index < self.extent_ranges[i - 1].1 {
                let r = self.extent_ranges[i - 1];
                if r.2 > 0. {
                    return Some(index);
                }
                index = r.1;
            } else if self.default_extent > 0. {
                return Some(index);
            } else {
                let r = self.extent_ranges.get(i)?;
                index = r.0;
            }
        }
        None
    }
    fn previous_base(&self, mut index: usize) -> Option<usize> {
        loop {
            let i = self.extent_ranges.partition_point(|r| r.0 <= index);
            if i > 0 && index < self.extent_ranges[i - 1].1 {
                let r = self.extent_ranges[i - 1];
                if r.2 > 0. {
                    return Some(index);
                }
                index = r.0.checked_sub(1)?;
            } else if self.default_extent > 0. {
                return Some(index);
            } else {
                index = self
                    .extent_ranges
                    .get(i.checked_sub(1)?)?
                    .1
                    .checked_sub(1)?;
            }
        }
    }
    /// Replace hidden tracks without changing logical indices or saved sizes.
    /// Out-of-range indices are ignored; adjacent tracks share a compact run.
    pub fn set_hidden_tracks(&mut self, indices: impl IntoIterator<Item = usize>) {
        let mut indices: Vec<_> = indices.into_iter().filter(|&i| i < self.count).collect();
        indices.sort_unstable();
        indices.dedup();
        self.set_hidden_ranges(indices.into_iter().map(|i| i..i + 1));
    }

    /// Replace hidden half-open ranges without expanding them into individual tracks.
    /// Ranges are clipped to the axis, sorted, and merged. Storage is proportional
    /// to disjoint runs; prefix and membership queries use binary search.
    pub fn set_hidden_ranges(&mut self, ranges: impl IntoIterator<Item = std::ops::Range<usize>>) {
        let mut runs: Vec<_> = ranges
            .into_iter()
            .filter_map(|r| {
                let end = r.end.min(self.count);
                (r.start < end).then_some((r.start, end))
            })
            .collect();
        runs.sort_unstable();
        self.hidden_runs.clear();
        for (start, end) in runs {
            if let Some(last) = self.hidden_runs.last_mut()
                && start <= last.1
            {
                last.1 = last.1.max(end);
            } else {
                self.hidden_runs.push((start, end));
            }
        }
        self.hidden_prefix.clear();
        let mut count = 0;
        for &(start, end) in &self.hidden_runs {
            count += end - start;
            self.hidden_prefix.push(count);
        }
        self.rebuild_extent_prefix();
    }

    fn is_hidden(&self, index: usize) -> bool {
        let run = self.hidden_runs.partition_point(|r| r.0 <= index);
        run > 0 && index < self.hidden_runs[run - 1].1
    }

    fn hidden_before(&self, index: usize) -> usize {
        let complete = self.hidden_runs.partition_point(|r| r.1 <= index);
        let count = complete.checked_sub(1).map_or(0, |i| self.hidden_prefix[i]);
        count
            + self
                .hidden_runs
                .get(complete)
                .map_or(0, |&(start, _)| index.saturating_sub(start))
    }

    /// First non-collapsed track at or after `index`, or None past the axis.
    #[must_use]
    pub fn next_visible(&self, mut index: usize) -> Option<usize> {
        loop {
            if index >= self.count {
                return None;
            }
            let point = self
                .overrides
                .range(index..)
                .find(|(_, p)| **p > 0.)
                .map(|(i, _)| *i);
            index = match (self.next_base(index), point) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => return None,
            };
            let run = self.hidden_runs.partition_point(|r| r.1 <= index);
            if let Some(&(a, b)) = self.hidden_runs.get(run)
                && index >= a
            {
                index = b;
                continue;
            }
            if self.extent_of(index) > 0. {
                return Some(index);
            }
            index += 1;
        }
    }
    /// Last non-collapsed track at or before `index`, or None before the axis.
    #[must_use]
    pub fn previous_visible(&self, mut index: usize) -> Option<usize> {
        index = index.min(self.count.checked_sub(1)?);
        loop {
            let point = self
                .overrides
                .range(..=index)
                .rev()
                .find(|(_, p)| **p > 0.)
                .map(|(i, _)| *i);
            index = match (self.previous_base(index), point) {
                (Some(a), Some(b)) => a.max(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => return None,
            };
            let run = self.hidden_runs.partition_point(|r| r.0 <= index);
            if run > 0 && index < self.hidden_runs[run - 1].1 {
                index = self.hidden_runs[run - 1].0.checked_sub(1)?;
                continue;
            }
            if self.extent_of(index) > 0. {
                return Some(index);
            }
            index = index.checked_sub(1)?;
        }
    }
    /// Enumerate only non-collapsed logical tracks within a half-open range.
    /// Use this for paint/accessibility windows: ranges may span hidden runs.
    pub fn visible_indices(
        &self,
        range: std::ops::Range<usize>,
    ) -> impl Iterator<Item = usize> + '_ {
        let mut next = range.start;
        std::iter::from_fn(move || {
            let index = self.next_visible(next)?;
            if index >= range.end {
                return None;
            }
            next = index + 1;
            Some(index)
        })
    }

    /// Re-size the uniform baseline every non-overridden track inherits — a
    /// host whose default track extent derives from its theme (a sheet's row
    /// pitch: the row type × the density) restates it when the
    /// theme moves. Overridden tracks keep their extents.
    pub fn set_default_extent(&mut self, px: f32) {
        if self.default_extent.to_bits() == px.to_bits() {
            return;
        }
        self.default_extent = px;
        self.rebuild_extent_prefix();
    }

    /// The cumulative extent BEFORE `index` — the prefix sum of every track in
    /// `[0, index)`. `offset_of(0) == 0.0`; `offset_of(count) ==`
    /// [`total_extent`](Self::total_extent).
    ///
    /// Sum resolved visible segments in f64, narrowing once at the boundary.
    /// Uniform axes answer in O(1); inherited ranges use cached positive prefixes
    /// when there are no overrides, otherwise a sparse range/override sweep.
    /// No default-minus-correction cancellation enters layout or hit testing.
    #[must_use]
    pub fn offset_of(&self, index: usize) -> f32 {
        self.offset_precise(index) as f32
    }

    fn offset_precise(&self, index: usize) -> f64 {
        if self.overrides.is_empty() {
            let completed = self.extent_ranges.partition_point(|r| r.1 <= index);
            let (sum, start) = if completed == 0 {
                (0.0, 0)
            } else {
                (
                    self.extent_prefix[completed - 1],
                    self.extent_ranges[completed - 1].1,
                )
            };
            let mut range = completed;
            return sum + self.inherited_between(start, index, &mut range);
        }
        let mut total = 0.0;
        let mut start = 0;
        let mut range = 0;
        for (&track, &px) in self.overrides.range(..index) {
            total += self.inherited_between(start, track, &mut range);
            if !self.is_hidden(track) {
                total += f64::from(px);
            }
            start = track + 1;
        }
        total + self.inherited_between(start, index, &mut range)
    }

    /// A single track's resolved extent: its override if one was set, else the
    /// `default_extent` baseline.
    #[must_use]
    pub fn extent_of(&self, index: usize) -> f32 {
        if self.is_hidden(index) {
            return 0.0;
        }
        self.overrides
            .get(&index)
            .copied()
            .unwrap_or_else(|| self.base_extent(index))
    }

    /// The inverse map: the track whose half-open span
    /// `[offset_of(i), offset_of(i) + extent_of(i))` contains `offset_px` — the
    /// O(log count) descent that turns a scroll offset into its first-visible
    /// track (the 2D-window entry point).
    ///
    /// Half-open discipline: an `offset_px` exactly at a track boundary resolves
    /// to the track that STARTS there (e.g. with `offset_of(501) == 10100.0`,
    /// `index_at(10100.0) == 501`, not `500`). A zero-extent (collapsed) track
    /// has an empty span and is never resolved to. An `offset_px <= 0.0`
    /// resolves to the first non-collapsed track; an `offset_px` at or past
    /// [`total_extent`](Self::total_extent) clamps to the last track
    /// that is not collapsed. An empty axis (`count == 0`) resolves to `0`.
    #[must_use]
    pub fn index_at(&self, offset_px: f32) -> usize {
        if self.count == 0 {
            return 0;
        }
        if offset_px <= 0.0 {
            return self.next_visible(0).unwrap_or(0);
        }
        // Largest `i` in `[0, count]` with `offset_of(i) <= offset_px`. Because
        // `offset_of` is monotone non-decreasing, this is exactly the track
        // whose half-open span contains `offset_px` (a run of zero-extent
        // tracks shares one offset, so the largest such `i` is the first track
        // that actually spans the offset). Binary search keeps the descent
        // O(log count).
        let (mut lo, mut hi) = (0usize, self.count);
        while lo < hi {
            // Bias the midpoint UP so the loop converges on the largest
            // satisfying index without overshooting (`hi = mid - 1` is safe:
            // `mid > lo >= 0`).
            let mid = lo + (hi - lo).div_ceil(2);
            if self.offset_of(mid) <= offset_px {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        // `lo` is in `[0, count]`; clamp a past-the-end offset to the last real
        // track so the result is always a dereferenceable index.
        if lo < self.count {
            self.next_visible(lo).unwrap_or(0)
        } else {
            self.previous_visible(self.count - 1).unwrap_or(0)
        }
    }

    /// The whole axis's cumulative extent — the prefix sum over every track,
    /// i.e. `offset_of(count)`.
    #[must_use]
    pub fn total_extent(&self) -> f32 {
        self.offset_of(self.count)
    }

    /// The number of tracks on this axis — the finite scrollable extent the
    /// axis supplies (independent of the model's own sparse address space). A
    /// consumer publishing the honest FULL collection cardinality (e.g. a
    /// virtualized sheet's accessibility `size_of_set`) reads it here.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count
    }
}

#[cfg(test)]
mod hidden_range_tests {
    use super::*;
    #[test]
    fn million_track_ranges_keep_prefix_inverse_navigation_and_saved_sizes_sparse() {
        let mut axis = AxisMetrics::new(1_048_576, 10.0);
        axis.set_extent(2, 90.0);
        axis.set_extent(1_048_575, 25.0);
        axis.set_hidden_ranges([2..1_048_575, 40..80, 9..10]);
        assert_eq!(axis.hidden_runs.len(), 1);
        assert_eq!(axis.hidden_prefix.len(), 1);
        assert_eq!(axis.offset_of(1_048_575), 20.0);
        assert_eq!(axis.total_extent(), 45.0);
        assert_eq!(axis.next_visible(2), Some(1_048_575));
        assert_eq!(axis.previous_visible(1_048_574), Some(1));
        assert_eq!(axis.index_at(20.0), 1_048_575);
        assert_eq!(
            axis.visible_indices(0..1_048_576).collect::<Vec<_>>(),
            vec![0, 1, 1_048_575]
        );
        axis.set_hidden_ranges(std::iter::empty());
        assert_eq!(axis.extent_of(2), 90.0);
        assert_eq!(axis.extent_of(1_048_575), 25.0);
        axis.set_hidden_ranges(std::iter::once(0..usize::MAX));
        assert_eq!(axis.total_extent(), 0.0);
        assert_eq!(axis.next_visible(0), None);
        assert_eq!(axis.previous_visible(1_048_575), None);
    }
    #[test]
    fn canonical_ranges_match_an_independent_finite_extent_and_inverse_walk() {
        let mut seed = 71u64;
        for _ in 0..80 {
            let mut axis = AxisMetrics::new(64, 7.0);
            let mut sizes = vec![7.0; 64];
            let mut hidden = [false; 64];
            let mut ranges = Vec::new();
            for _ in 0..20 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let first = (seed >> 32) as usize % 80;
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let end = (seed >> 32) as usize % 80;
                ranges.push(first..end);
                for value in hidden.iter_mut().take(end.min(64)).skip(first) {
                    *value = true;
                }
            }
            for (i, size) in sizes.iter_mut().enumerate() {
                if i % 3 == 0 {
                    *size = (i % 5) as f32 * 3.0;
                    axis.set_extent(i, *size);
                }
            }
            axis.set_hidden_ranges(ranges);
            let mut offset = 0.0;
            for i in 0..64 {
                assert_eq!(axis.offset_of(i), offset);
                let expected = if hidden[i] { 0.0 } else { sizes[i] };
                assert_eq!(axis.extent_of(i), expected);
                if expected > 0.0 {
                    assert_eq!(axis.index_at(offset + expected * 0.5), i);
                }
                offset += expected;
            }
            assert_eq!(axis.total_extent(), offset);
        }
    }
}

#[cfg(test)]
#[path = "axis_batch_tests.rs"]
mod extent_batch_tests;

#[cfg(test)]
mod precision_regressions {
    use super::*;
    #[test]
    fn inherited_ranges_preserve_large_representable_boundaries() {
        for px in [1.0, 21.0] {
            let mut axis = AxisMetrics::new(1_000_000, 80.0);
            axis.set_extent_range(0..1_000_000, px);
            for i in 900_000..900_020 {
                let boundary = (i as f64 * f64::from(px)) as f32;
                assert_eq!(axis.offset_of(i), boundary);
                // At magnitudes with a 2px ULP, odd integer boundaries round;
                // only exactly representable coordinates assert identity.
                if f64::from(boundary) == i as f64 * f64::from(px) {
                    assert_eq!(axis.index_at(boundary), i);
                }
            }
        }
    }
}
