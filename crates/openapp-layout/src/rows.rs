//! Fixed-pitch row geometry in content coordinates; no model or scroll state.
use openapp_geo::finitize_length;
use openapp_geo::space::{Content, Rect as SpaceRect};
type Rect = SpaceRect<Content>;
use std::ops::Range;

/// Fixed row pitch shared by content, viewport and reveal calculations.
#[derive(Clone, Copy, Debug)]
pub struct FixedRows {
    pitch: f32,
}
impl FixedRows {
    /// Construct from a concrete pitch. Invalid or negative values become zero.
    pub fn new(pitch: f32) -> Self {
        Self {
            pitch: finitize_length(pitch),
        }
    }
    /// The finite nonnegative pitch.
    pub fn pitch(self) -> f32 {
        self.pitch
    }
    /// Full content extent, with overflow saturated to a finite length.
    pub fn extent(self, count: usize) -> f32 {
        (f64::from(self.pitch) * count as f64).min(f64::from(f32::MAX)) as f32
    }
    /// An unscrolled content-local row rectangle. No viewport/header offset is
    /// applied here; offscreen content rows are valid.
    pub fn rect(self, index: usize, width: f32) -> Rect {
        Rect::new(0.0, self.extent(index), finitize_length(width), self.pitch)
    }
    /// Unbounded content-local row containing a finite nonnegative coordinate.
    pub fn index_at(self, coordinate: f32) -> Option<usize> {
        if self.pitch <= 0.0 || !coordinate.is_finite() || coordinate < 0.0 {
            return None;
        }
        Some((f64::from(coordinate) / f64::from(self.pitch)).floor() as usize)
    }
    /// Pick a content-local row, clamping positions outside the model to its
    /// endpoints. Empty models or zero/invalid pitch have no row. NaN and
    /// negative coordinates select the first row; positive infinity selects last.
    /// This is a picking policy, distinct from the visible-range intersection.
    pub fn index_clamped(self, count: usize, coordinate: f32) -> Option<usize> {
        if count == 0 || self.pitch <= 0.0 {
            return None;
        }
        Some(((f64::from(coordinate) / f64::from(self.pitch)).floor() as usize).min(count - 1))
    }
    /// Exactly the intersecting row indices for a concrete viewport. No hidden
    /// overscan is added. Empty/invalid viewports or pitches produce no rows.
    pub fn visible(self, count: usize, offset: f32, viewport: f32) -> Range<usize> {
        let viewport = finitize_length(viewport);
        if self.pitch <= 0.0 || viewport <= 0.0 {
            return 0..0;
        }
        let offset = f64::from(finitize_length(offset));
        let pitch = f64::from(self.pitch);
        let first = ((offset / pitch).floor() as usize).min(count);
        let end = (((offset + f64::from(viewport)) / pitch).ceil() as usize).min(count);
        first..end.max(first)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_are_content_local() {
        assert_eq!(
            FixedRows::new(24.0).rect(2, 200.0),
            Rect::new(0.0, 48.0, 200.0, 24.0)
        );
    }
    #[test]
    fn visible_window_includes_partial_edges() {
        assert_eq!(FixedRows::new(24.0).visible(100, 49.0, 48.0), 2..5);
        assert_eq!(FixedRows::new(24.0).visible(100, 48.0, 48.0), 2..4);
    }
    #[test]
    fn offscreen_and_empty_windows_are_bounded() {
        assert_eq!(FixedRows::new(24.0).visible(10, 10000.0, 48.0), 10..10);
        assert_eq!(FixedRows::new(24.0).visible(10, 1.0, 0.0), 0..0);
    }
    #[test]
    fn huge_model_does_not_expand_visible_window() {
        assert_eq!(FixedRows::new(24.0).visible(usize::MAX, 48.0, 48.0), 2..4);
    }
    #[test]
    fn invalid_pitch_and_extreme_extent_are_finite() {
        assert_eq!(FixedRows::new(f32::NAN).extent(100), 0.0);
        assert_eq!(FixedRows::new(f32::MAX).extent(usize::MAX), f32::MAX);
    }
}

#[cfg(test)]
mod index_tests {
    use super::*;
    #[test]
    fn clamped_index_owns_exact_boundaries_and_offscreen_policy() {
        let rows = FixedRows::new(24.0);
        for (y, index) in [
            (-1.0, 0),
            (0.0, 0),
            (23.99, 0),
            (24.0, 1),
            (48.0, 2),
            (999.0, 2),
        ] {
            assert_eq!(rows.index_clamped(3, y), Some(index));
        }
    }
    #[test]
    fn empty_or_invalid_pitch_has_no_pickable_row() {
        assert_eq!(FixedRows::new(24.0).index_clamped(0, 0.0), None);
        for pitch in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(FixedRows::new(pitch).index_clamped(3, 20.0), None);
        }
    }
    #[test]
    fn invalid_coordinates_and_huge_models_are_bounded() {
        let rows = FixedRows::new(24.0);
        assert_eq!(rows.index_clamped(3, f32::NAN), Some(0));
        assert_eq!(rows.index_clamped(3, f32::NEG_INFINITY), Some(0));
        assert_eq!(rows.index_clamped(3, f32::INFINITY), Some(2));
        assert_eq!(
            rows.index_clamped(usize::MAX, f32::INFINITY),
            Some(usize::MAX - 1)
        );
    }
}

#[cfg(test)]
mod lower_e_inverse_precision {
    use super::*;
    #[test]
    fn large_content_coordinates_do_not_round_picking_up_a_row() {
        // 50_331_652 / 3 lies inside row 16_777_217. f32 division rounds
        // the quotient up to the next representable integer, 16_777_218.
        let rows = FixedRows::new(3.0);
        assert_eq!(rows.index_at(50_331_652.0), Some(16_777_217));
        assert_eq!(
            rows.index_clamped(usize::MAX, 50_331_652.0),
            Some(16_777_217)
        );
        assert_eq!(rows.index_at(-1.0), None);
        assert_eq!(rows.index_at(f32::INFINITY), None);
        assert_eq!(FixedRows::new(f32::NAN).index_at(0.0), None);
    }
}
