//! Hidden axes keep logical addresses and a bounded visible viewport.
use openapp_grid::engine::AxisMetrics;
#[test]
fn hidden_runs_preserve_geometry_boundaries_sizes_and_navigation() {
    let mut a = AxisMetrics::new(10, 20.0);
    a.set_extent(2, 70.0);
    a.set_hidden_tracks([0, 1, 2, 5, 8, 9]);
    assert_eq!(a.offset_of(3), 0.0);
    assert_eq!(a.total_extent(), 80.0);
    assert_eq!(a.index_at(0.0), 3);
    assert_eq!(a.index_at(40.0), 6);
    assert_eq!(a.index_at(80.0), 7);
    assert_eq!(a.next_visible(5), Some(6));
    assert_eq!(a.previous_visible(2), None);
    assert_eq!(
        a.visible_indices(0..10).collect::<Vec<_>>(),
        vec![3, 4, 6, 7]
    );
    a.set_hidden_tracks([]);
    assert_eq!(a.extent_of(2), 70.0);
    assert_eq!(a.total_extent(), 250.0);
}
#[test]
fn a_hundred_thousand_hidden_rows_do_not_become_visible_cells() {
    let mut a = AxisMetrics::new(1_048_576, 30.0);
    a.set_hidden_tracks(1..100_001);
    assert_eq!(a.index_at(30.0), 100_001);
    assert_eq!(a.offset_of(100_002), 60.0);
    assert_eq!(a.visible_indices(0..100_020).count(), 20);
    a.set_hidden_tracks(0..1_048_576);
    assert_eq!(a.total_extent(), 0.0);
    assert_eq!(a.next_visible(0), None);
    assert_eq!(a.previous_visible(1_048_575), None);
    assert_eq!(a.visible_indices(0..1_048_576).count(), 0);
}
#[test]
fn zero_size_overrides_share_the_collapse_contract() {
    let mut a = AxisMetrics::new(4, 10.0);
    a.set_extent(0, 0.0);
    a.set_extent(3, 0.0);
    assert_eq!(a.index_at(0.0), 1);
    assert_eq!(a.index_at(20.0), 2);
    assert_eq!(a.visible_indices(0..4).collect::<Vec<_>>(), vec![1, 2]);
}
#[test]
fn a_collapsed_default_axis_jumps_sparse_positive_overrides() {
    let mut a = AxisMetrics::new(1_000_000, 0.0);
    a.set_extent(12, 20.0);
    a.set_extent(500_000, 30.0);
    a.set_hidden_tracks([12]);
    assert_eq!(a.next_visible(0), Some(500_000));
    assert_eq!(a.previous_visible(999_999), Some(500_000));
    assert_eq!(
        a.visible_indices(0..1_000_000).collect::<Vec<_>>(),
        vec![500_000]
    );
}
