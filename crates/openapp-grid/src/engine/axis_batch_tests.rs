use super::*;
#[test]
fn batch_inherited_ranges_match_dense_oracle_and_ordered_writes() {
    let mut seed = 123456789_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..500 {
        let mut ranges = Vec::new();
        let mut expected = [10.; 48];
        for _ in 0..30 {
            let a = (next() % 64) as usize;
            let b = (next() % 64) as usize;
            let px = (next() % 9 * 5) as f32;
            ranges.push((a..b, px));
            for size in expected.iter_mut().take(b).skip(a) {
                *size = px;
            }
        }
        let mut batch = AxisMetrics::new(48, 10.);
        batch.set_extent_range(0..48, 100.); // The batch replaces prior inherited ranges.
        let mut sequential = AxisMetrics::new(48, 10.);
        batch.set_extent(7, 37.);
        sequential.set_extent(7, 37.);
        expected[7] = 37.;
        batch.set_hidden_ranges([3..5, 20..22]);
        sequential.set_hidden_ranges([3..5, 20..22]);
        for i in [3, 4, 20, 21] {
            expected[i] = 0.;
        }
        batch.set_extent_ranges(ranges.clone());
        for (range, px) in ranges {
            sequential.set_extent_range(range, px);
        }
        assert_eq!(batch, sequential);
        let mut offset = 0.;
        for (i, &size) in expected.iter().enumerate() {
            assert_eq!(batch.offset_of(i), offset);
            assert_eq!(batch.extent_of(i), size);
            if size > 0. {
                assert_eq!(batch.index_at(offset + size / 2.), i);
            }
            offset += size;
        }
        assert_eq!(batch.total_extent(), offset);
    }
}
#[test]
fn batch_inherited_ranges_keep_million_track_axes_sparse_and_clear_only_ranges() {
    let mut axis = AxisMetrics::new(1_048_576, 10.);
    axis.set_extent(1_048_575, 17.);
    axis.set_hidden_ranges(std::iter::once(0..1_048_575));
    axis.set_extent_ranges((0..4096).map(|i| (i * 3..i * 3 + 1, 20. + (i % 4) as f32 * 5.)));
    assert_eq!(axis.extent_ranges.len(), 4096);
    assert_eq!(axis.total_extent(), 17.);
    assert_eq!(axis.index_at(8.), 1_048_575);
    axis.set_extent_ranges(std::iter::empty());
    assert!(axis.extent_ranges.is_empty());
    assert_eq!(axis.extent_override(1_048_575), Some(17.));
    assert_eq!(axis.total_extent(), 17.);
}
#[test]
fn batch_inherited_ranges_coalesce_equal_ties_and_clip_extreme_bounds() {
    let mut axis = AxisMetrics::new(10, 10.);
    axis.set_extent_ranges([
        (0..usize::MAX, 20.),
        (2..4, 30.),
        (2..4, 40.),
        (4..6, 40.),
        (20..usize::MAX, 99.),
    ]);
    assert_eq!(
        axis.extent_ranges,
        vec![(0, 2, 20.), (2, 6, 40.), (6, 10, 20.)]
    );
    let mut empty = AxisMetrics::new(0, 10.);
    empty.set_extent_ranges(std::iter::once((0..usize::MAX, 20.)));
    assert!(empty.extent_ranges.is_empty());
    assert_eq!(empty.total_extent(), 0.);
}
// Compare against an independent sum of resolved track extents. The public
// f32 boundary is rounded once, rather than preserving the old cancellation bug.
fn resolved_offset(axis: &AxisMetrics, index: usize) -> f32 {
    (0..index)
        .filter(|i| !axis.is_hidden(*i))
        .map(|i| {
            f64::from(
                axis.overrides
                    .get(&i)
                    .copied()
                    .unwrap_or_else(|| axis.base_extent(i)),
            )
        })
        .sum::<f64>() as f32
}
fn same_offsets(axis: &AxisMetrics) {
    for i in 0..=axis.count + 5 {
        assert_eq!(axis.offset_of(i), resolved_offset(axis, i), "index {i}");
    }
    assert_eq!(axis.extent_prefix.len(), axis.extent_ranges.len());
}
#[test]
fn inherited_prefixes_match_resolved_extents_after_every_geometry_mutator() {
    let values = [0., -0., 0.1, 0.3, 16.5, 31.333_334, 100_001.25, 1e-30, 1e8];
    for round in 0..64 {
        let mut axis = AxisMetrics::new(64, values[round % values.len()]);
        same_offsets(&axis);
        axis.set_extent_ranges(
            (0..21).map(|i| (i * 3..i * 3 + 2, values[(round + i) % values.len()])),
        );
        same_offsets(&axis);
        axis.set_extent(7, values[(round + 2) % values.len()]);
        same_offsets(&axis);
        axis.set_hidden_ranges([2..5, 17..30, 45..55]);
        same_offsets(&axis);
        axis.set_default_extent(values[(round + 3) % values.len()]);
        same_offsets(&axis);
        axis.set_default_extent(axis.default_extent);
        same_offsets(&axis);
        axis.set_extent_range(4..29, values[(round + 4) % values.len()]);
        same_offsets(&axis);
        axis.clear_extent(7);
        same_offsets(&axis);
        axis.set_hidden_tracks([0, 1, 8, 9, 10, 63, 64, usize::MAX]);
        same_offsets(&axis);
        axis.set_extent_ranges([
            (9..12, values[(round + 5) % values.len()]),
            (1..11, values[(round + 6) % values.len()]),
        ]);
        same_offsets(&axis);
        axis.set_extent_ranges(std::iter::empty());
        same_offsets(&axis);
    }
}
#[test]
fn inherited_prefixes_stay_sparse_at_million_track_scale() {
    let mut axis = AxisMetrics::new(1_048_576, 30.);
    assert!(axis.extent_prefix.is_empty());
    axis.set_extent_ranges((0..4096).map(|i| (i * 3..i * 3 + 1, 40. + (i % 4) as f32)));
    axis.set_hidden_ranges((0..4096).map(|i| i * 3 + 1..i * 3 + 2));
    assert_eq!(axis.extent_prefix.len(), 4096);
    for i in [
        0, 1, 2, 3, 100, 1001, 12285, 12286, 12287, 12288, 20_000, 1_048_576,
    ] {
        assert_eq!(axis.offset_of(i), resolved_offset(&axis, i));
    }
    axis.set_default_extent(31.5);
    assert_eq!(
        axis.total_extent().to_bits(),
        resolved_offset(&axis, axis.count).to_bits()
    );
}
