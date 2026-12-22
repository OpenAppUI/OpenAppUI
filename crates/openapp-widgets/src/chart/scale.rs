//! Scales: data to widget-local pixels along one axis.
//!
//! A linear or time scale maps its domain onto the pixel range linearly (a
//! degenerate domain maps to the range's middle), a log scale the domain's
//! logarithms; a category scale divides the
//! range into one band per category and maps a category to its band's centre.
//! `from > to` mirrors (a y axis, or an x axis in a right-to-left window).

use openapp_civil::{DateTime, Time};

use super::model::{Scale, XValue};

impl Scale {
    /// Map the `occurrence`-th point of a series at `x` onto `from..=to`
    /// (pixels; `from > to` mirrors, e.g. RTL or a y axis); `None` when `x`
    /// does not belong to this scale's kind. On a
    /// category axis each occurrence of a repeated label is a position of its
    /// own; on a number or time axis an x sits where it sits, however often it
    /// repeats.
    pub fn map_at(&self, x: &XValue, occurrence: u32, from: f32, to: f32) -> Option<f32> {
        match (self, x) {
            (Self::Linear { min, max }, XValue::Number(v)) => Some(lerp(*v, *min, *max, from, to)),
            (Self::Log { .. }, XValue::Number(v)) => Some(self.map_value(*v, from, to)),
            (Self::Time { min, max }, XValue::Date(_) | XValue::DateTime(_)) => {
                Some(lerp(seconds(x)? as f64, *min as f64, *max as f64, from, to))
            }
            (Self::Category { labels, positions }, _) => {
                let i = positions
                    .iter()
                    .position(|(p, n)| p == x && *n == occurrence)?;
                Some(band_centre(i, labels.len(), from, to))
            }
            _ => None,
        }
    }

    /// Map a y value onto `from..=to`.
    pub fn map_value(&self, y: f64, from: f32, to: f32) -> f32 {
        match self {
            Self::Linear { min, max } => lerp(y, *min, *max, from, to),
            // A value at or below zero sits at the axis' start.
            Self::Log { min, max, base } => {
                if y > 0.0 {
                    lerp(y.log(*base), min.log(*base), max.log(*base), from, to)
                } else {
                    from
                }
            }
            Self::Time { min, max } => lerp(y, *min as f64, *max as f64, from, to),
            // A category scale reads `y` as a category index.
            Self::Category { labels, .. } => {
                from + (to - from) * ((y as f32 + 0.5) / labels.len().max(1) as f32)
            }
            _ => from,
        }
    }
}

/// `v` in `min..=max` onto `from..=to`; a degenerate domain maps to the middle.
fn lerp(v: f64, min: f64, max: f64, from: f32, to: f32) -> f32 {
    let t = if max > min {
        let span = max - min;
        if span.is_finite() {
            ((v - min) / span) as f32
        } else {
            // The ends of the f64 range are farther apart than it reaches.
            ((v / 2.0 - min / 2.0) / (max / 2.0 - min / 2.0)) as f32
        }
    } else {
        0.5
    };
    from + (to - from) * t
}

/// The centre of band `i` of `n` along `from..=to`.
pub(crate) fn band_centre(i: usize, n: usize, from: f32, to: f32) -> f32 {
    from + (to - from) * ((i as f32 + 0.5) / n.max(1) as f32)
}

/// A date or date-time as seconds since the civil epoch (a date at midnight).
pub(crate) fn seconds(x: &XValue) -> Option<i64> {
    match x {
        XValue::Date(d) => Some(DateTime::new(*d, Time::default()).to_unix_seconds()),
        XValue::DateTime(dt) => Some(dt.to_unix_seconds()),
        _ => None,
    }
}
