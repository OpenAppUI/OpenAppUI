use openapp_grid::engine::AxisMetrics;
#[test]
fn range_extents_compose_point_overrides_hidden_runs_and_prefix_inverse() {
    let mut a = AxisMetrics::new(1_000_000, 30.);
    a.set_extent_range(0..1_000_000, 20.);
    a.set_extent_range(100..200, 40.);
    a.set_extent(150, 60.);
    a.set_hidden_ranges(std::iter::once(110..120));
    assert_eq!(a.extent_of(99), 20.);
    assert_eq!(a.extent_of(150), 60.);
    assert_eq!(a.extent_of(115), 0.);
    assert_eq!(a.offset_of(151), 3660.);
    assert_eq!(a.index_at(3600.), 150);
    assert_eq!(a.total_extent(), 20_001_620.);
}
#[test]
fn collapsed_extent_ranges_jump_to_sparse_points_and_positive_ranges() {
    let mut a = AxisMetrics::new(1_000_000, 0.);
    a.set_extent_range(900_000..900_100, 20.);
    a.set_extent(5, 10.);
    assert_eq!(a.next_visible(0), Some(5));
    assert_eq!(a.next_visible(6), Some(900_000));
    assert_eq!(a.previous_visible(999_999), Some(900_099));
    a.set_extent_range(0..1_000_000, 0.);
    assert_eq!(a.next_visible(6), None);
    assert_eq!(a.previous_visible(999_999), Some(5));
}
#[test]
fn overlapping_range_writes_match_a_dense_prefix_and_visibility_oracle() {
    let mut axis = AxisMetrics::new(48, 10.);
    let mut dense = [10.; 48];
    for (range, size) in [
        (3..40, 20.),
        (8..22, 0.),
        (16..30, 30.),
        (25..45, 5.),
        (0..6, 0.),
    ] {
        for v in &mut dense[range.clone()] {
            *v = size;
        }
        axis.set_extent_range(range, size);
    }
    for (index, size) in [(4, 10.), (18, 0.), (27, 10.), (47, 0.)] {
        dense[index] = size;
        axis.set_extent(index, size);
    }
    axis.set_hidden_ranges([11..14, 35..38]);
    dense[11..14].fill(0.);
    dense[35..38].fill(0.);
    let mut prefix = 0.;
    for (i, &size) in dense.iter().enumerate() {
        assert_eq!(axis.offset_of(i), prefix);
        assert_eq!(axis.extent_of(i), size);
        assert_eq!(axis.next_visible(i), (i..48).find(|&j| dense[j] > 0.));
        assert_eq!(
            axis.previous_visible(i),
            (0..=i).rev().find(|&j| dense[j] > 0.)
        );
        if size > 0. {
            assert_eq!(axis.index_at(prefix + size / 2.), i);
        }
        prefix += size;
    }
    assert_eq!(axis.total_extent(), prefix);
}
#[test]
fn clearing_point_extents_restores_ranges_then_current_uniform_baseline() {
    let mut axis = AxisMetrics::new(10, 30.);
    axis.set_extent_range(2..5, 20.);
    axis.set_extent(3, 60.);
    assert_eq!(axis.extent_override(3), Some(60.));
    axis.clear_extent(3);
    assert_eq!(axis.extent_override(3), None);
    assert_eq!(axis.extent_of(3), 20.);
    axis.set_extent(8, 50.);
    axis.set_default_extent(40.);
    axis.clear_extent(8);
    assert_eq!(axis.extent_of(8), 40.);
    assert_eq!(axis.offset_of(5), 140.);
}
