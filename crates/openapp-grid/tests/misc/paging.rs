use openapp_grid::engine::{page_target, AxisMetrics};

#[test]
fn uniform_pages_roundtrip_and_clamp_at_sheet_edges() {
    let axis = AxisMetrics::new(100, 30.);
    assert_eq!(page_target(&axis, 0, 275., true), Some(9));
    assert_eq!(page_target(&axis, 9, 275., false), Some(0));
    assert_eq!(page_target(&axis, 98, 275., true), Some(99));
    assert_eq!(page_target(&axis, 99, 275., true), Some(99));
    assert_eq!(page_target(&axis, 0, 275., false), Some(0));
}
#[test]
fn variable_tracks_choose_nearest_start_and_escape_oversized_tracks() {
    let mut axis = AxisMetrics::new(12, 30.);
    axis.set_extent(2, 400.);
    assert_eq!(page_target(&axis, 0, 270., true), Some(3));
    assert_eq!(page_target(&axis, 2, 100., true), Some(3));
    assert_eq!(page_target(&axis, 3, 100., false), Some(2));
}
#[test]
fn hidden_million_track_runs_are_skipped_in_both_directions() {
    let mut axis = AxisMetrics::new(1_048_576, 30.);
    axis.set_hidden_ranges(std::iter::once(1..1_048_575));
    assert_eq!(page_target(&axis, 0, 300., true), Some(1_048_575));
    assert_eq!(page_target(&axis, 1_048_575, 300., false), Some(0));
    assert_eq!(page_target(&axis, 10, 300., true), None);
}
#[test]
fn invalid_distances_and_empty_axes_do_not_navigate() {
    let axis = AxisMetrics::new(5, 30.);
    for distance in [0., -1., f32::NAN, f32::INFINITY] {
        assert_eq!(page_target(&axis, 0, distance, true), None);
    }
    assert_eq!(page_target(&axis, 5, 300., true), None);
    assert_eq!(page_target(&AxisMetrics::new(0, 30.), 0, 300., true), None);
}
