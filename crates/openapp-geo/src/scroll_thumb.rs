//! Axis-only scrollbar thumb geometry, independent of styling and scroll state.

/// A thumb's offset, length and travel within its track. Track length and
/// content viewport are independent, so editor gutters and sticky headers do
/// not distort the thumb proportion. Visibility and scroll state remain with
/// the caller; this value contains only resolved axis geometry.
///
/// ```
/// use openapp_geo::ScrollThumb;
/// let thumb = ScrollThumb::new(100.0, 100.0, 1000.0, 900.0, 450.0, 5.0);
/// assert_eq!(thumb.length, 10.0);
/// assert_eq!(thumb.travel, 90.0);
/// assert_eq!(thumb.offset, 45.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ScrollThumb {
    /// Offset from the track's leading edge.
    pub offset: f32,
    /// Thumb extent along the track; never larger than the track.
    pub length: f32,
    /// Available movement from the leading to trailing endpoint.
    pub travel: f32,
}
impl ScrollThumb {
    /// Resolve a thumb with independently specified track and content viewport.
    /// The caller owns overflow visibility and the effective maximum scroll.
    pub fn new(
        track: f32,
        viewport: f32,
        content: f32,
        max_scroll: f32,
        scroll: f32,
        minimum: f32,
    ) -> Self {
        let track = crate::finitize_length(track);
        let viewport = crate::finitize_length(viewport);
        let content = crate::finitize_length(content);
        let proportion = if content > 0.0 {
            (f64::from(viewport) / f64::from(content)).min(1.0)
        } else {
            1.0
        };
        let length = ((proportion * f64::from(track)) as f32)
            .max(crate::finitize_length(minimum))
            .min(track);
        let travel = (track - length).max(0.0);
        let max_scroll = crate::finitize_length(max_scroll);
        let ratio = if max_scroll > 0.0 {
            (crate::finite_or(scroll, 0.0) / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            offset: ratio * travel,
            length,
            travel,
        }
    }
}
impl crate::MemoEq for ScrollThumb {
    fn memo_eq(&self, other: &Self) -> bool {
        self.offset.memo_eq(&other.offset)
            && self.length.memo_eq(&other.length)
            && self.travel.memo_eq(&other.travel)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimum_is_capped_by_track() {
        let t = ScrollThumb::new(1.0, 1.0, 1000.0, 999.0, 999.0, 24.0);
        assert_eq!(
            t,
            ScrollThumb {
                offset: 0.0,
                length: 1.0,
                travel: 0.0
            }
        );
    }
    #[test]
    fn viewport_can_differ_from_track() {
        let t = ScrollThumb::new(200.0, 100.0, 1000.0, 900.0, 450.0, 0.0);
        assert_eq!(
            t,
            ScrollThumb {
                offset: 90.0,
                length: 20.0,
                travel: 180.0
            }
        );
    }
    #[test]
    fn endpoints_clamp() {
        assert_eq!(
            ScrollThumb::new(100.0, 100.0, 200.0, 100.0, -10.0, 0.0).offset,
            0.0
        );
        assert_eq!(
            ScrollThumb::new(100.0, 100.0, 200.0, 100.0, 1000.0, 0.0).offset,
            50.0
        );
    }
    #[test]
    fn invalid_geometry_is_finite() {
        let t = ScrollThumb::new(
            f32::NAN,
            f32::INFINITY,
            -1.0,
            f32::NAN,
            f32::NAN,
            f32::INFINITY,
        );
        assert_eq!(
            t,
            ScrollThumb {
                offset: 0.0,
                length: 0.0,
                travel: 0.0
            }
        );
    }
}
