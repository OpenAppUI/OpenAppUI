//! Shared finite-domain arithmetic for Slider, RangeSlider and Dial.
//!
//! It is also the ONE home of a ranged control's displayed value and
//! its numeric accessibility — [`NumericDomain::readout`] (the value through
//! the one format door, rounded in the formatter in f64, never by a scaled f32
//! multiply),
//! [`format_locale`] (an explicit locale, else the app's format locale live)
//! and [`numeric_ax`] (value / min / max / step, read by Slider, RangeSlider,
//! Dial and NumberField).
#[derive(Clone, Copy)]
pub(crate) struct NumericDomain {
    min: f32,
    max: f32,
    step: f32,
}
pub(crate) fn ordered_range(min: f32, max: f32) -> (f32, f32) {
    if !(min.is_finite() && max.is_finite()) {
        return (0.0, 1.0);
    }
    if min <= max {
        (min, max)
    } else {
        (max, min)
    }
}
impl NumericDomain {
    pub fn new(min: f32, max: f32, step: f32) -> Self {
        Self { min, max, step }
    }
    fn valid(self) -> bool {
        self.min.is_finite() && self.max.is_finite() && self.max > self.min
    }
    fn fallback(self) -> f32 {
        if self.min.is_finite() {
            self.min
        } else {
            0.0
        }
    }
    pub fn quantize(self, raw: f32) -> f32 {
        if !self.valid() {
            return self.fallback();
        }
        let value = raw.max(self.min).min(self.max);
        if !(self.step > 0.0 && self.step.is_finite()) {
            return value;
        }
        let min = f64::from(self.min);
        let max = f64::from(self.max);
        let step = f64::from(self.step);
        let steps = ((f64::from(value) - min) / step).round();
        (min + steps * step).max(min).min(max) as f32
    }
    /// Quantize within additional bounds without moving the domain's step origin.
    pub fn quantize_between(self, raw: f32, lower: f32, upper: f32) -> f32 {
        let lower = lower.max(self.min).min(self.max);
        let upper = upper.max(lower).min(self.max);
        let snapped = self.quantize(raw);
        if (lower..=upper).contains(&snapped) {
            return snapped;
        }
        if !(self.step > 0.0 && self.step.is_finite()) {
            return snapped.clamp(lower, upper);
        }
        let origin = f64::from(self.min);
        let step = f64::from(self.step);
        let first = ((f64::from(lower) - origin) / step).ceil();
        let last = ((f64::from(upper) - origin) / step).floor();
        if first > last {
            // No lattice point is feasible: honor the physical bounds.
            return snapped.clamp(lower, upper);
        }
        let index = ((f64::from(raw.max(lower).min(upper)) - origin) / step)
            .round()
            .clamp(first, last);
        ((origin + index * step) as f32).clamp(lower, upper)
    }
    pub fn fraction(self, value: f32) -> f32 {
        if !self.valid() || !value.is_finite() {
            return 0.0;
        }
        let span = self.max - self.min;
        let delta = value - self.min;
        if span.is_finite() && delta.is_finite() {
            return (delta / span).clamp(0.0, 1.0);
        }
        ((f64::from(value) - f64::from(self.min)) / (f64::from(self.max) - f64::from(self.min)))
            .clamp(0.0, 1.0) as f32
    }
    pub fn value_at(self, fraction: f32) -> f32 {
        if !self.valid() {
            return self.fallback();
        }
        let fraction = if fraction.is_nan() {
            0.0
        } else {
            fraction.clamp(0.0, 1.0)
        };
        if fraction == 0.0 {
            return self.min;
        }
        if fraction == 1.0 {
            return self.max;
        }
        // Weighted f64 interpolation avoids cancellation near asymmetric ends.
        ((1.0 - f64::from(fraction)) * f64::from(self.min)
            + f64::from(fraction) * f64::from(self.max)) as f32
    }

    pub fn key_step(self, fraction: f32) -> f32 {
        if self.step > 0.0 && self.step.is_finite() {
            return self.step;
        }
        if !self.valid() || !fraction.is_finite() || fraction <= 0.0 {
            return 0.0;
        }
        // Application units may be smaller than machine epsilon. Compute in
        // f64 to avoid span overflow and retain a positive subnormal result;
        // round the step up to one representable interval at either endpoint
        // when the scaled delta would disappear on addition to the value.
        let delta = (f64::from(self.max) - f64::from(self.min)) * f64::from(fraction);
        let quantum = (f64::from(self.min.next_up()) - f64::from(self.min))
            .max(f64::from(self.max) - f64::from(self.max.next_down()));
        delta.clamp(quantum, f64::from(f32::MAX)) as f32
    }

    /// The smallest and the largest value.
    pub fn ends(self) -> [f32; 2] {
        [self.min, self.max]
    }

    /// A value of this domain as the user reads it: the locale's digits,
    /// decimal mark and grouping, with no zeros at the end. It has two decimals
    /// at most, and more where the range is shorter than 1 or the step is finer
    /// than 0.01, so that two stops of the control do not read the same.
    ///
    /// The formatter rounds the `f64` value, so every finite `f32` reads as a
    /// number, `f32::MAX` too.
    pub fn readout(self, value: f32, locale: &crate::Locale) -> String {
        use openapp_i18n::format::{number::NumberOptions, Value};
        let options = NumberOptions::frac(0, self.decimals());
        openapp_i18n::format::value(&Value::number(f64::from(value), options), locale)
    }

    /// The most decimals a value of this domain shows.
    fn decimals(self) -> u8 {
        const MOST: u8 = 12;
        let span = f64::from(self.max) - f64::from(self.min);
        // One more for each power of ten that the range is below 1. The bounds
        // are `f32`: 0.1 is a little more than a tenth.
        let of_range = if span > 0.0 {
            2.0 + (1e-3 - span.log10()).floor().max(0.0)
        } else {
            2.0
        };
        let step = f64::from(self.step);
        let of_step = (0..=MOST).find(|decimals| {
            let steps = step * 10f64.powi(i32::from(*decimals));
            steps >= 0.5 && (steps - steps.round()).abs() < steps * 1e-6
        });
        // A cast from `f64` stays in the range of the integer.
        (of_range as u8).max(of_step.unwrap_or(0)).min(MOST)
    }
}
/// The locale a value formats in: the widget's explicit `.locale(..)` (static —
/// it does not track the format locale), else the app's FORMAT locale, read
/// subscribing so a paint or an accessibility publish that formats re-runs on
/// a live switch (en-US when no locale service is installed).
pub(crate) fn format_locale(explicit: &Option<crate::Locale>) -> crate::Locale {
    crate::format_locale::resolve(
        explicit.as_ref(),
        Default::default,
        crate::format_locale::ReadMode::Tracked,
    )
}

/// What a typed cell value DISPLAYS: text verbatim, a number through the one
/// door in `locale`, a boolean through the catalog.
pub(crate) fn cell_value_display(
    value: &openapp_model::CellValue,
    locale: &crate::Locale,
) -> String {
    use openapp_model::CellValue;
    let number = |v: openapp_i18n::format::Value| openapp_i18n::format::value(&v, locale);
    match value {
        CellValue::Text(text) => text.clone(),
        CellValue::Int(n) => number(openapp_i18n::format::Value::integer(i128::from(*n), true)),
        CellValue::Float(x) => number(openapp_i18n::format::Value::number(
            *x,
            openapp_i18n::format::number::NumberOptions::defaults(),
        )),
        CellValue::Bool(true) => crate::bundled_i18n::tr!("sheet-true").to_string(),
        CellValue::Bool(false) => crate::bundled_i18n::tr!("sheet-false").to_string(),
    }
}

/// The navigable numeric carrier a ranged or numeric control publishes beside
/// its spoken value: value, bounds and the step — `None`
/// for a non-positive step (a continuous control). One construction for
/// Slider, RangeSlider, Dial and NumberField.
pub(crate) fn numeric_ax(value: f64, min: f64, max: f64, step: f64) -> openapp_widget::AxNumeric {
    openapp_widget::AxNumeric::default()
        .with_value(Some(value))
        .with_min(Some(min))
        .with_max(Some(max))
        .with_step((step > 0.0).then_some(step))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_domains_preserve_endpoints_and_proportionate_keyboard_steps() {
        for (min, max) in [
            (0.0, 1e-8),
            (-1.0, 1e-8),
            (-1e8, 1.0),
            (-1e-8, 1e-8),
            (-10.0, 30.0),
            (f32::MIN, f32::MAX),
        ] {
            let d = NumericDomain::new(min, max, 0.0);
            assert_eq!(d.value_at(0.0), min);
            assert_eq!(d.value_at(1.0), max);
            assert_eq!(d.fraction(min), 0.0);
            assert_eq!(d.fraction(max), 1.0);
            for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
                assert!((d.fraction(d.value_at(fraction)) - fraction).abs() < 1e-6);
            }
            let expected = (f64::from(max) - f64::from(min)) * 0.01;
            assert!((f64::from(d.key_step(0.01)) / expected - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn smallest_domain_keyboard_step_is_representable() {
        let unit = f32::from_bits(1);
        let d = NumericDomain::new(0.0, unit, 0.0);
        assert_eq!(d.fraction(unit), 1.0);
        assert_eq!(d.key_step(0.01), unit);
    }

    #[test]
    fn adjacent_large_bounds_have_a_keyboard_step_that_can_move() {
        let min = 1e8_f32;
        let max = min.next_up();
        let d = NumericDomain::new(min, max, 0.0);
        assert_eq!(d.fraction(max), 1.0);
        assert_eq!(d.value_at(0.0), min);
        assert_eq!(d.value_at(1.0), max);
        assert_eq!(min + d.key_step(0.01), max);
    }

    #[test]
    fn invalid_ranges_have_one_fallback() {
        for (a, b) in [
            (f32::NAN, 7.0),
            (4.0, f32::INFINITY),
            (f32::NEG_INFINITY, 0.0),
        ] {
            assert_eq!(ordered_range(a, b), (0.0, 1.0));
        }
    }
    #[test]
    fn reversed_ranges_are_sorted() {
        assert_eq!(ordered_range(7.0, -2.0), (-2.0, 7.0));
    }
    #[test]
    fn huge_finite_range_has_finite_endpoints_and_midpoint() {
        let d = NumericDomain::new(f32::MIN, f32::MAX, 0.0);
        assert_eq!(d.fraction(f32::MIN), 0.0);
        assert_eq!(d.fraction(0.0), 0.5);
        assert_eq!(d.fraction(f32::MAX), 1.0);
        assert_eq!(d.value_at(0.0), f32::MIN);
        assert_eq!(d.value_at(0.5), 0.0);
        assert_eq!(d.value_at(1.0), f32::MAX);
    }
    #[test]
    fn tiny_step_does_not_snap_midpoint_to_upper_endpoint() {
        let d = NumericDomain::new(0.0, 1.0, f32::from_bits(1));
        assert_eq!(d.quantize(0.5), 0.5);
    }
    #[test]
    fn huge_finite_range_keyboard_step_stays_finite() {
        let d = NumericDomain::new(f32::MIN, f32::MAX, 0.0);
        let step = d.key_step(0.01);
        assert!(step.is_finite());
        assert!(step > 0.0 && step < f32::MAX);
    }
    #[test]
    fn ordinary_quantization_is_bounded_and_within_half_a_step() {
        for min in [-10.0, 0.0, 1.0] {
            for step in [0.1, 0.25, 2.0] {
                for i in 0..100 {
                    let raw = i as f32 / 7.0;
                    let domain = NumericDomain::new(min, 20.0, step);
                    let snapped = domain.quantize(raw);
                    assert!((min..=20.0).contains(&snapped));
                    assert!((snapped - raw.clamp(min, 20.0)).abs() <= step * 0.5 + 1e-6);
                }
            }
        }
    }
    #[test]
    fn extreme_quantization_never_produces_nonfinite_values() {
        for step in [0.0, f32::from_bits(1), 0.1, 1.0, f32::MAX, f32::INFINITY] {
            let d = NumericDomain::new(f32::MIN, f32::MAX, step);
            for v in [f32::MIN, -1.0, 0.0, 1.0, f32::MAX, f32::NAN, f32::INFINITY] {
                assert!(d.quantize(v).is_finite());
            }
        }
    }
    #[test]
    fn ordinary_fraction_value_roundtrip() {
        let d = NumericDomain::new(-10.0, 30.0, 0.0);
        for v in [-10.0, 0.0, 10.0, 20.0, 30.0] {
            assert_eq!(d.value_at(d.fraction(v)), v);
        }
    }
    #[test]
    fn interpolation_clamps_nonfinite_positions() {
        let d = NumericDomain::new(2.0, 8.0, 0.0);
        assert_eq!(d.value_at(f32::NAN), 2.0);
        assert_eq!(d.value_at(f32::INFINITY), 8.0);
        assert_eq!(d.value_at(f32::NEG_INFINITY), 2.0);
    }
}
