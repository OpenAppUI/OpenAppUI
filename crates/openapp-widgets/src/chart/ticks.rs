//! "Nice number" ticks with labels formatted through the i18n
//! `format::value` door (locale-aware numbers, currency, dates).
//!
//! A linear axis steps by a 1 / 2 / 2.5 / 5 × 10ⁿ number sized to the axis'
//! length; a time axis by whole years, months, days or hours; a category axis
//! has one tick per category. Labels that would collide are thinned by keeping
//! every k-th tick (so the kept ticks stay evenly stepped).

use std::{rc::Rc, sync::Arc};

use openapp_civil::{CalendarDate, DateTime, Time};
use openapp_geo::{Locale, Size};
use openapp_i18n::format::number::NumberOptions;
use openapp_i18n::format::{CurrencyCode, CurrencyOptions, DateStyle, UnitOptions, Value};

use super::model::{ChartKind, DataPoint, Scale, Tick, XValue};
use super::Chart;
use crate::bundled_i18n::tr;

/// The steps a nice number takes inside one decade.
const NICE: [f64; 5] = [1.0, 2.0, 2.5, 5.0, 10.0];
/// Pixels between ticks a value axis aims for along y / along x.
const SPACING_Y: f32 = 56.0;
const SPACING_X: f32 = 96.0;
/// The least room between two tick labels.
const LABEL_GAP: f32 = 6.0;

/// How a chart lays out one axis — automatic unless set. `.y_axis(..)` is the
/// value axis (whichever way the bars run, as `.y_format`), `.x_axis(..)` a
/// number x axis. A category or time axis accepts [`Self::gridlines`] and
/// [`Self::tick_format`]:
///
/// `chart.y_axis(ChartAxis::new().min(0.0).max(100.0).step(25.0))`,
/// `chart.y_axis(ChartAxis::new().log(10.0))`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartAxis {
    pub(crate) min: Option<f64>,
    pub(crate) max: Option<f64>,
    pub(crate) step: Option<f64>,
    pub(crate) log: Option<f64>,
    pub(crate) gridlines: Option<bool>,
    tick_format: Option<AxisFormat>,
}

impl ChartAxis {
    /// An automatic axis: its ends from the data, rounded to its step.
    pub fn new() -> Self {
        Self::default()
    }
    /// The axis starts here (a value below it is clipped at the plot's edge);
    /// the other end stays automatic unless set.
    #[must_use]
    pub fn min(mut self, min: f64) -> Self {
        self.min = Some(min);
        self
    }
    /// The axis ends here (a value above it is clipped at the plot's edge).
    #[must_use]
    pub fn max(mut self, max: f64) -> Self {
        self.max = Some(max);
        self
    }
    /// A tick (and gridline) every `step` along the axis, instead of a step
    /// sized to the axis' length. An automatic end rounds to a whole step.
    #[must_use]
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }
    /// A logarithmic axis in `base` (`10.0`, `2.0`…): a tick at every power of
    /// the base. A value at or below zero has no place on it and is not drawn.
    #[must_use]
    pub fn log(mut self, base: f64) -> Self {
        self.log = Some(base);
        self
    }
    /// Show or hide the gridlines at this axis' ticks. By default a value axis
    /// has them and an x axis does not.
    #[must_use]
    pub fn gridlines(mut self, shown: bool) -> Self {
        self.gridlines = Some(shown);
        self
    }

    /// Override this axis' tick labels. The chart's shared format still
    /// applies to the data readouts. A format that cannot handle a tick
    /// falls back to the shared format and then the automatic label.
    #[must_use]
    pub fn tick_format(mut self, format: AxisFormat) -> Self {
        self.tick_format = Some(format);
        self
    }

    fn label(
        &self,
        shared: Option<&AxisFormat>,
        x: &XValue,
        digits: Option<u8>,
        locale: &Locale,
    ) -> Option<String> {
        self.tick_format
            .iter()
            .chain(shared)
            .find_map(|f| f.x_text(x, digits, locale))
    }

    /// The log base, when it can make a log axis (finite, above one).
    pub(crate) fn log_base(&self) -> Option<f64> {
        self.log.filter(|b| b.is_finite() && *b > 1.0)
    }

    /// The step, when it can step `min..=max` in at most [`MAX_STEPS`] ticks.
    fn step_over(&self, min: f64, max: f64) -> Option<f64> {
        self.step
            .filter(|s| s.is_finite() && *s > 0.0 && (max - min) / s <= MAX_STEPS)
    }
}

/// A value its own log axis cannot show (at or below zero) reads as missing: a
/// line breaks there, a bar or a dot is not drawn. A series on the secondary
/// axis answers to that axis alone. A category axis (a bar chart's x) takes no
/// log.
pub(crate) fn off_log_axes(points: &mut [DataPoint], chart: &Chart) {
    if matches!(
        chart.kind,
        ChartKind::Pie { .. } | ChartKind::Sparkline { .. }
    ) {
        return;
    }
    let (y_log, y2_log) = (
        chart.cartesian.y_axis.log_base().is_some(),
        chart.cartesian.y2_axis.log_base().is_some(),
    );
    let x_log =
        chart.cartesian.x_axis.log_base().is_some() && !matches!(chart.kind, ChartKind::Bar { .. });
    for p in points {
        let log = if super::legend::on_secondary(chart, &p.series) {
            y2_log
        } else {
            y_log
        };
        if (log && p.y.is_some_and(|y| y <= 0.0))
            || (x_log && matches!(p.x, XValue::Number(v) if v <= 0.0))
        {
            p.y = None;
        }
    }
}

/// The most ticks a fixed step lays (a smaller step falls back to automatic).
const MAX_STEPS: f64 = 1000.0;

/// The domain an axis shows for values in `lo..=hi`: the axis' explicit ends,
/// the rest automatic — on a log axis whole powers of its base, else whole
/// steps of the axis' own step, else (`nice`) of the nice step for `length`
/// px, else `lo..=hi` as it is. A setting that cannot hold (an end not finite,
/// ends that do not leave `min < max`, a log end at or below zero) falls back
/// to automatic.
pub(crate) fn value_domain(
    lo: f64,
    hi: f64,
    length: f32,
    vertical: bool,
    axis: &ChartAxis,
    nice: bool,
) -> Scale {
    let ends = |auto: (f64, f64), valid: &dyn Fn(f64) -> bool| {
        let set = |v: Option<f64>| v.filter(|v| v.is_finite() && valid(*v));
        let (min, max) = (
            set(axis.min).unwrap_or(auto.0),
            set(axis.max).unwrap_or(auto.1),
        );
        if max > min {
            (min, max)
        } else {
            auto
        }
    };
    if let Some(base) = axis.log_base() {
        // A log axis shows no value at or below zero: its extent is the
        // positive values'.
        let hi = if hi > 0.0 { hi } else { base };
        let lo = if lo > 0.0 { lo } else { hi.min(1.0) };
        let power = |v: f64, up: bool| {
            let e = v.log(base);
            (if up {
                (e - 1e-9).ceil()
            } else {
                (e + 1e-9).floor()
            }) as i32
        };
        let (e0, e1) = (power(lo, false), power(hi, true));
        let auto = (base.powi(e0), base.powi(e1.max(e0 + 1)));
        let (min, max) = ends(auto, &|v| v > 0.0);
        return Scale::Log { min, max, base };
    }
    let auto = match axis.step.filter(|s| s.is_finite() && *s > 0.0) {
        Some(step) => {
            let (lo, hi) = if hi > lo {
                (lo, hi)
            } else {
                (lo.min(0.0), hi.max(0.0) + step)
            };
            (steps_below(lo, step) * step, steps_above(hi, step) * step)
        }
        None if nice => nice_domain(lo, hi, length, vertical),
        None => (lo, hi),
    };
    let (min, max) = ends(auto, &|_| true);
    Scale::Linear { min, max }
}

/// A chart value format. The chart's shared formats apply to ticks and data
/// readouts. Use [`ChartAxis::tick_format`] to override the ticks alone.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AxisFormat {
    /// A number with these fraction digits and grouping.
    Number(NumberOptions),
    /// A currency amount. Built with [`Self::currency`].
    #[non_exhaustive]
    Currency {
        /// The ISO 4217 code.
        code: CurrencyCode,
        /// Style and fraction digits.
        options: CurrencyOptions,
    },
    /// A measurement in a CLDR unit (`"kilometer"`, `"celsius"`, …). Built
    /// with [`Self::unit`].
    #[non_exhaustive]
    Unit {
        /// The CLDR unit identifier.
        unit: String,
        /// Width and fraction digits.
        options: UnitOptions,
    },
    /// A date at this length (a time axis' dates).
    Date(DateStyle),
    /// A date with its time of day at this length (a time axis' date-times).
    DateTime(DateStyle),
    /// A fraction as a percentage: `0.25` reads "25%" — the value ×100 with
    /// these digits, the percent sign the catalog's (`chart-percent`).
    Percent(NumberOptions),
    /// Scientific notation: a mantissa with these digits and a signed
    /// two-digit exponent, `12345` → "1.2345E+04".
    Scientific(NumberOptions),
    /// A currency amount as an account shows it: a negative in the catalog's
    /// accounting form (`chart-accounting-negative`, "($5.00)" in English),
    /// zero as a dash (`chart-accounting-zero`). Built with [`Self::accounting`].
    #[non_exhaustive]
    Accounting {
        /// The ISO 4217 code.
        code: CurrencyCode,
        /// Style and fraction digits.
        options: CurrencyOptions,
    },
    /// A number read as a spreadsheet date serial ([`SerialEpoch`]), shown as
    /// a date at this length. Built with [`Self::serial_date`].
    #[non_exhaustive]
    SerialDate {
        /// The date's length.
        style: DateStyle,
        /// The day the serials count from.
        epoch: SerialEpoch,
    },
    /// A number read as a spreadsheet date serial, its fraction the time of
    /// day, shown as a date with its time. Built with [`Self::serial_date_time`].
    #[non_exhaustive]
    SerialDateTime {
        /// The date's length.
        style: DateStyle,
        /// The day the serials count from.
        epoch: SerialEpoch,
    },
    /// An application-provided format, created with [`Self::custom`].
    #[non_exhaustive]
    Custom(CustomAxisFormat),
}

type ValueFormatter = dyn Fn(&XValue, &Locale) -> Option<String> + Send + Sync;

/// The callback stored by [`AxisFormat::custom`]. Clones compare equal
/// when they share the same callback.
#[derive(Clone)]
pub struct CustomAxisFormat(Arc<ValueFormatter>);

impl std::fmt::Debug for CustomAxisFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomAxisFormat").finish_non_exhaustive()
    }
}

impl PartialEq for CustomAxisFormat {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The day a spreadsheet's date serials count from: serial `n` is that many
/// days after it, its fraction the time of day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SerialEpoch {
    /// The 1900 date system (the default): serial 1 is 1900-01-01, and serial
    /// 60 the 1900-02-29 that never was (a lotus-era leap-year error kept for
    /// compatibility; it reads as no date), so serial 61 is 1900-03-01.
    #[default]
    Excel1900,
    /// The 1904 date system: serial 0 is 1904-01-01.
    Excel1904,
}

impl AxisFormat {
    /// Format a number, date, date-time or category with a callback. Return
    /// `None` to use the next available format or the automatic label.
    pub fn custom(
        format: impl Fn(&XValue, &Locale) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        Self::Custom(CustomAxisFormat(Arc::new(format)))
    }
    /// A [`Self::Currency`] axis: amounts in `code` with these options.
    pub fn currency(code: CurrencyCode, options: CurrencyOptions) -> Self {
        Self::Currency { code, options }
    }
    /// A [`Self::Unit`] axis: measurements in the CLDR `unit` with these options.
    pub fn unit(unit: impl Into<String>, options: UnitOptions) -> Self {
        Self::Unit {
            unit: unit.into(),
            options,
        }
    }
    /// An [`Self::Accounting`] axis: amounts in `code` with these options.
    pub fn accounting(code: CurrencyCode, options: CurrencyOptions) -> Self {
        Self::Accounting { code, options }
    }
    /// A [`Self::SerialDate`] axis: date serials counted from `epoch`.
    pub fn serial_date(style: DateStyle, epoch: SerialEpoch) -> Self {
        Self::SerialDate { style, epoch }
    }
    /// A [`Self::SerialDateTime`] axis: date-time serials counted from `epoch`.
    pub fn serial_date_time(style: DateStyle, epoch: SerialEpoch) -> Self {
        Self::SerialDateTime { style, epoch }
    }
    /// `v` in this format, when this format formats numbers. `digits`: a
    /// tick's step digits, the precision of a format that sets none.
    fn number_text(&self, v: f64, digits: Option<u8>, locale: &Locale) -> Option<String> {
        let capped = |options: NumberOptions| match digits {
            Some(d) if options.max_fraction_digits == u8::MAX => {
                NumberOptions::frac(options.min_fraction_digits, d).with_grouping(options.grouping)
            }
            _ => options,
        };
        let value = match self {
            Self::Custom(format) => return (format.0)(&XValue::Number(v), locale),
            Self::Number(options) => Value::number(v, capped(*options)),
            Self::Currency { code, options } => Value::currency(v, *code, *options),
            Self::Unit { unit, options } => Value::unit(v, unit.clone(), *options),
            // A tick's digits are its fraction's: ×100 takes two of them.
            Self::Percent(options) => {
                let options = match digits {
                    Some(d) if options.max_fraction_digits == u8::MAX => {
                        NumberOptions::frac(options.min_fraction_digits, d.saturating_sub(2))
                            .with_grouping(options.grouping)
                    }
                    _ => *options,
                };
                let number = text(&Value::number(clean(v * 100.0), options), locale);
                // Bare: an isolate around the digits would part the sign from
                // its number right-to-left ("%20"); digits need no isolating.
                return Some(
                    tr!("chart-percent", value = number)
                        .chars()
                        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
                        .collect(),
                );
            }
            Self::Scientific(options) => return Some(scientific(v, *options, locale)),
            Self::Accounting { code, options } => {
                return Some(if v == 0.0 {
                    tr!("chart-accounting-zero").into_owned()
                } else if v < 0.0 {
                    tr!(
                        "chart-accounting-negative",
                        amount = text(&Value::currency(-v, *code, *options), locale)
                    )
                    .into_owned()
                } else {
                    text(&Value::currency(v, *code, *options), locale)
                });
            }
            Self::SerialDate { style, epoch } => Value::date(serial(v, *epoch)?.date, *style),
            Self::SerialDateTime { style, epoch } => Value::date_time(serial(v, *epoch)?, *style),
            _ => return None,
        };
        Some(text(&value, locale))
    }

    /// `x` in this format, when the format fits its kind (numbers, dates).
    fn x_text(&self, x: &XValue, digits: Option<u8>, locale: &Locale) -> Option<String> {
        let value = match (self, x) {
            (Self::Custom(format), _) => return (format.0)(x, locale),
            (_, XValue::Number(v)) => return self.number_text(*v, digits, locale),
            (Self::Date(style), XValue::Date(date)) => Value::date(*date, *style),
            (Self::Date(style), XValue::DateTime(dt)) => Value::date(dt.date, *style),
            (Self::DateTime(style), XValue::DateTime(dt)) => Value::date_time(*dt, *style),
            _ => return None,
        };
        Some(text(&value, locale))
    }
}

/// `x` rounded to twelve significant digits: clear of the noise a product
/// adds (`0.07 × 100` is `7.000000000000001`).
fn clean(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let places = 11 - x.abs().log10().floor() as i32;
    if places.abs() > 290 {
        return x;
    }
    let scale = 10f64.powi(places);
    (x * scale).round() / scale
}

/// `v` in scientific notation: a mantissa in `1..10` with `options`' digits
/// (twelve significant at most), `E`, a sign and two exponent digits, the
/// digits the locale's.
fn scientific(v: f64, options: NumberOptions, locale: &Locale) -> String {
    if !v.is_finite() {
        return text(&Value::number(v, options), locale);
    }
    let places = if options.max_fraction_digits == u8::MAX {
        11
    } else {
        options
            .max_fraction_digits
            .max(options.min_fraction_digits)
            .min(15)
    };
    let round = |m: f64| {
        let scale = 10f64.powi(i32::from(places));
        (m * scale).round() / scale
    };
    let mut exponent = if v == 0.0 {
        0
    } else {
        v.abs().log10().floor() as i32
    };
    let mut mantissa = round(v / 10f64.powi(exponent));
    // Rounding can carry the mantissa to 10 (9.995 at two places).
    if mantissa.abs() >= 10.0 {
        exponent += 1;
        mantissa = round(v / 10f64.powi(exponent));
    }
    let options = NumberOptions::frac(options.min_fraction_digits, places).with_grouping(false);
    // The exponent through the one door, padded to two digits with the
    // locale's own zero.
    let power = exponent.unsigned_abs();
    let zero = if power < 10 {
        openapp_i18n::format::number::symbols(locale).digits[0].to_string()
    } else {
        String::new()
    };
    let power = text(&Value::integer(i128::from(power), false), locale);
    format!(
        "{}E{}{zero}{power}",
        text(&Value::number(mantissa, options), locale),
        if exponent < 0 { '-' } else { '+' }
    )
}

/// A spreadsheet date serial as a date-time: whole days after `epoch`, the
/// fraction the time of day (to the second). `None` for a serial before the
/// epoch, past 9999-12-31 or the 1900 system's serial 60 (1900-02-29, a day
/// that never was).
fn serial(v: f64, epoch: SerialEpoch) -> Option<DateTime> {
    if !(0.0..2_958_466.0).contains(&v) {
        return None;
    }
    let mut days = v.floor() as i64;
    let mut secs = ((v - v.floor()) * 86_400.0).round() as i64;
    if secs == 86_400 {
        (days, secs) = (days + 1, 0);
    }
    let date = match epoch {
        SerialEpoch::Excel1904 => CalendarDate::from_ymd(1904, 1, 1).add_days(days),
        SerialEpoch::Excel1900 if days == 60 => return None,
        SerialEpoch::Excel1900 if days < 60 => CalendarDate::from_ymd(1899, 12, 31).add_days(days),
        SerialEpoch::Excel1900 => CalendarDate::from_ymd(1899, 12, 30).add_days(days),
    };
    let time = Time::from_hms(
        (secs / 3600) as u8,
        (secs / 60 % 60) as u8,
        (secs % 60) as u8,
    );
    Some(DateTime::new(date, time))
}

/// What lays and labels a tick: the locale, the chart's formats and axes, and
/// the face that measures a label.
pub(crate) struct Labels<'a> {
    /// The format locale.
    pub(crate) locale: Locale,
    /// The chart's `.y_format(..)`.
    pub(crate) y_format: Option<&'a AxisFormat>,
    /// The chart's `.x_format(..)`.
    pub(crate) x_format: Option<&'a AxisFormat>,
    /// The chart's `.y_axis(..)`.
    pub(crate) y_axis: &'a ChartAxis,
    /// The chart's `.x_axis(..)`.
    pub(crate) x_axis: &'a ChartAxis,
    /// Every x value is a date, so a time axis has no hours to tick.
    pub(crate) whole_days: bool,
    /// A tick label's size in the label face.
    pub(crate) measure: &'a dyn Fn(&str) -> Size,
}

/// Which formatter an axis' labels go through.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// The x (domain) axis: `.x_format`.
    X,
    /// The value axis: `.y_format`.
    Value,
}

/// The ticks for `scale` laid along `from..=to` pixels, thinned so labels do
/// not collide: `vertical` axes compare label heights, horizontal ones widths.
pub(crate) fn ticks_with(
    scale: &Scale,
    from: f32,
    to: f32,
    labels: &Labels<'_>,
    role: Role,
    vertical: bool,
) -> Vec<Tick> {
    let length = (to - from).abs();
    let target = (length / if vertical { SPACING_Y } else { SPACING_X })
        .floor()
        .clamp(2.0, 10.0) as f64;
    let axis = if role == Role::Value {
        labels.y_axis
    } else {
        labels.x_axis
    };
    let number_tick = |(v, digits): (f64, u8)| Tick {
        position: scale.map_value(v, from, to),
        label: Rc::from(match role {
            Role::Value => value_text(labels, v, digits),
            Role::X => x_text(labels, &XValue::Number(v), digits),
        }),
    };
    let raw: Vec<Tick> = match scale {
        Scale::Linear { min, max } => match axis.step_over(*min, *max) {
            Some(step) => stepped_values(*min, *max, step),
            // Explicit ends need not be steps of a nice number: no snapping.
            None => linear_values(
                *min,
                *max,
                target,
                role == Role::Value && axis.min.is_none() && axis.max.is_none(),
            ),
        }
        .into_iter()
        .map(number_tick)
        .collect(),
        Scale::Log { min, max, base } => log_values(*min, *max, *base)
            .into_iter()
            .map(number_tick)
            .collect(),
        Scale::Time { min, max } => time_values(*min, *max, target, labels.whole_days)
            .into_iter()
            .map(|(secs, x, default)| Tick {
                position: scale.map_value(secs as f64, from, to),
                label: Rc::from(
                    axis.label(labels.x_format, &x, None, &labels.locale)
                        .unwrap_or_else(|| text(&default, &labels.locale)),
                ),
            })
            .collect(),
        Scale::Category {
            labels: cats,
            positions,
        } => cats
            .iter()
            .zip(positions)
            .enumerate()
            .map(|(i, (default, (x, _)))| Tick {
                position: super::scale::band_centre(i, cats.len(), from, to),
                label: axis
                    .label(labels.x_format, x, None, &labels.locale)
                    .map_or_else(|| Rc::clone(default), Rc::from),
            })
            .collect(),
        _ => Vec::new(),
    };
    thin(raw, labels, vertical)
}

/// Keep every k-th tick, the smallest k at which no two kept labels collide.
fn thin(raw: Vec<Tick>, labels: &Labels<'_>, vertical: bool) -> Vec<Tick> {
    let extent: Vec<f32> = raw
        .iter()
        .map(|t| {
            let s = (labels.measure)(&t.label);
            if vertical {
                s.height
            } else {
                s.width
            }
        })
        .collect();
    let fits = |k: usize| {
        (0..raw.len())
            .step_by(k)
            .zip((k..raw.len()).step_by(k))
            .all(|(a, b)| {
                (raw[a].position - raw[b].position).abs()
                    >= (extent[a] + extent[b]) * 0.5 + LABEL_GAP
            })
    };
    let k = (1..=raw.len().max(1))
        .find(|k| fits(*k))
        .unwrap_or(raw.len().max(1));
    raw.into_iter().step_by(k).collect()
}

/// The nice step at least `raw` (a 1 / 2 / 2.5 / 5 × 10ⁿ number).
pub(crate) fn nice_step(raw: f64) -> f64 {
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    NICE.iter()
        .map(|m| m * mag)
        .find(|s| *s >= raw * (1.0 - 1e-9))
        .filter(|s| s.is_finite())
        // At the end of the f64 range the next nice number is past it.
        .unwrap_or(raw)
}

/// `(max - min) / part`, also where the difference alone overflows.
fn share(min: f64, max: f64, part: f64) -> f64 {
    let span = max - min;
    if span.is_finite() {
        span / part
    } else {
        max / part - min / part
    }
}

/// The next smaller nice step.
fn smaller_step(step: f64) -> f64 {
    let mag = 10f64.powf(step.log10().floor());
    let m = step / mag;
    match NICE.iter().rposition(|n| *n < m - 1e-9) {
        Some(i) => NICE[i] * mag,
        None => 5.0 * mag / 10.0,
    }
}

/// `[min, max]` widened to whole steps of the nice step for `target` ticks —
/// the value domain the axis shows. A single value widens by one step.
pub(crate) fn nice_domain(min: f64, max: f64, length: f32, vertical: bool) -> (f64, f64) {
    let (min, max) = if max > min {
        (min, max)
    } else if min == 0.0 {
        (0.0, 1.0)
    } else {
        (min.min(0.0), max.max(0.0))
    };
    let target = (length / if vertical { SPACING_Y } else { SPACING_X })
        .floor()
        .clamp(2.0, 10.0) as f64;
    let step = nice_step(share(min, max, target));
    let end = |v: f64| v.clamp(f64::MIN, f64::MAX);
    (
        end(steps_below(min, step) * step),
        end(steps_above(max, step) * step),
    )
}

/// `v / step`, a whole number when it is one but for the rounding of the
/// division (`0.07 / 0.01` is `7.000000000000001`). That rounding grows with
/// `v`, and stays below a share of one step that no one sees: a large value a
/// few steps past a whole number is not on it.
fn steps(v: f64, step: f64) -> f64 {
    const UNSEEN: f64 = 1e-3;
    let q = v / step;
    if (q - q.round()).abs() <= (1e-9 * q.abs().max(1.0)).min(UNSEEN) {
        q.round()
    } else {
        q
    }
}

/// How many whole steps reach `v` from below.
fn steps_below(v: f64, step: f64) -> f64 {
    steps(v, step).floor()
}

/// How many whole steps reach `v` from above.
fn steps_above(v: f64, step: f64) -> f64 {
    steps(v, step).ceil()
}

/// Whether `v` is a whole multiple of `step` (a value far smaller than the step
/// is none, unless it is zero).
fn multiple(v: f64, step: f64) -> bool {
    let q = v / step;
    (q - q.round()).abs() <= 1e-6 * q.abs().min(1.0)
}

/// The most fraction digits a tick label takes.
const MAX_DIGITS: u8 = 20;

/// The tick values of a linear domain, with the fraction digits their step
/// needs. `snap_ends`: the domain was niced (a value axis), so both ends are ticks.
fn linear_values(min: f64, max: f64, target: f64, snap_ends: bool) -> Vec<(f64, u8)> {
    if !(min.is_finite() && max.is_finite()) || max <= min {
        return vec![(min, 0)];
    }
    let mut step = nice_step(share(min, max, target));
    // The domain was niced to some step; the ticks take the largest nice step
    // that both ends are multiples of, so the ends are ticks. Ends that no
    // reasonable step meets keep the automatic one.
    if snap_ends {
        step = std::iter::successors(Some(step), |s| Some(smaller_step(*s)))
            .take_while(|s| share(min, max, *s) <= MAX_STEPS)
            .find(|s| multiple(min, *s) && multiple(max, *s))
            .unwrap_or(step);
    }
    let digits = (0..=MAX_DIGITS)
        .find(|d| multiple(step * 10f64.powi(i32::from(*d)), 1.0))
        .unwrap_or(MAX_DIGITS);
    let first = steps_above(min, step) as i64;
    let last = steps_below(max, step) as i64;
    (first..=last)
        .map(|i| (if i == 0 { 0.0 } else { i as f64 * step }, digits))
        .collect()
}

/// A fixed step's ticks: `min`, then every `step` up to `max`.
fn stepped_values(min: f64, max: f64, step: f64) -> Vec<(f64, u8)> {
    let digits = digits_of(step).max(digits_of(min));
    let count = ((max - min) / step + 1e-9).floor() as i64;
    (0..=count)
        .map(|i| {
            let v = min + i as f64 * step;
            // Zero, but for the rounding of the sum.
            (if v.abs() < step * 1e-9 { 0.0 } else { v }, digits)
        })
        .collect()
}

/// A log domain's ticks: each power of `base` inside it.
fn log_values(min: f64, max: f64, base: f64) -> Vec<(f64, u8)> {
    let (e0, e1) = (
        (min.log(base) - 1e-9).ceil() as i32,
        (max.log(base) + 1e-9).floor() as i32,
    );
    (e0..=e1)
        .map(|e| base.powi(e))
        .map(|v| (v, digits_of(v)))
        .collect()
}

/// The fraction digits `v` needs ([`plain_digits`] for one that never ends, a
/// power of e).
fn digits_of(v: f64) -> u8 {
    (0..=MAX_DIGITS)
        .find(|d| multiple(v * 10f64.powi(i32::from(*d)), 1.0))
        .unwrap_or_else(|| plain_digits(v))
}

/// The fraction digits a value with no format of its own is read to: two, and
/// past them as many as keep two digits of a small one (`0.0042`, not `0`).
/// Below `1e-12` a value is the noise of a sum, and reads as zero.
fn plain_digits(v: f64) -> u8 {
    let v = v.abs();
    if !(1e-12..0.1).contains(&v) {
        return 2;
    }
    (1 - v.log10().floor() as i32).clamp(2, 13) as u8
}

/// A number with no format of its own ([`plain_digits`]).
fn plain(v: f64) -> Value {
    Value::number(v, NumberOptions::frac(0, plain_digits(v)))
}

/// A time domain's ticks in its largest fitting unit: (seconds, the x value, the default label).
/// `whole_days`: the data is dates alone, so no tick falls between two days.
fn time_values(min: i64, max: i64, target: f64, whole_days: bool) -> Vec<(i64, XValue, Value)> {
    const DAY: i64 = 86_400;
    let span_days = (max - min) as f64 / DAY as f64;
    let start = DateTime::from_unix_seconds(min);
    let in_range = |secs: i64| secs >= min && secs <= max;
    let mut out = Vec::new();
    if span_days >= 730.0 {
        let step = (nice_step(span_days / 365.25 / target).round() as i32).max(1);
        let mut year = start.date.year;
        while year <= DateTime::from_unix_seconds(max).date.year {
            let date = CalendarDate::from_ymd(year, 1, 1);
            let secs = DateTime::new(date, Time::default()).to_unix_seconds();
            if year % step == 0 && in_range(secs) {
                out.push((
                    secs,
                    XValue::Date(date),
                    Value::integer(i128::from(year), false),
                ));
            }
            year += 1;
        }
    } else if span_days >= 60.0 {
        let months = span_days / 30.44;
        let step = [1u8, 2, 3, 6, 12]
            .into_iter()
            .find(|s| f64::from(*s) >= months / target)
            .unwrap_or(12);
        let (mut year, mut month) = (start.date.year, start.date.month);
        loop {
            let date = CalendarDate::from_ymd(year, month, 1);
            let secs = DateTime::new(date, Time::default()).to_unix_seconds();
            if secs > max {
                break;
            }
            if (month - 1) % step == 0 && in_range(secs) {
                out.push((secs, XValue::Date(date), Value::year_month(date)));
            }
            (year, month) = if month == 12 {
                (year + 1, 1)
            } else {
                (year, month + 1)
            };
        }
    } else if whole_days || span_days >= 2.0 {
        let step = [1i64, 2, 7, 14, 28]
            .into_iter()
            .find(|s| *s as f64 >= span_days / target)
            .unwrap_or(28);
        let mut date = start.date;
        let mut secs = DateTime::new(date, Time::default()).to_unix_seconds();
        if secs < min {
            date = date.add_days(1);
            secs += DAY;
        }
        while secs <= max {
            out.push((
                secs,
                XValue::Date(date),
                Value::date(date, DateStyle::Medium),
            ));
            date = date.add_days(step);
            secs += step * DAY;
        }
    } else {
        const HOUR: i64 = 3_600;
        const STEPS: [i64; 17] = [
            1,
            2,
            5,
            10,
            15,
            30,
            60,
            120,
            300,
            600,
            900,
            1_800,
            HOUR,
            2 * HOUR,
            3 * HOUR,
            6 * HOUR,
            12 * HOUR,
        ];
        let step = STEPS
            .into_iter()
            .find(|s| *s as f64 >= (max - min) as f64 / target)
            .unwrap_or(12 * HOUR);
        // A time of day repeats once the domain runs into another day, so there
        // midnight reads as the date it begins.
        let days = start.date != DateTime::from_unix_seconds(max).date;
        let seconds = step < 60 && (min != max || min % 60 != 0);
        let mut secs = (min + step - 1).div_euclid(step) * step;
        while secs <= max {
            let dt = DateTime::from_unix_seconds(secs);
            let label = if days && dt.time == Time::default() {
                Value::date(dt.date, DateStyle::Medium)
            } else {
                Value::time(dt.time, seconds)
            };
            out.push((secs, XValue::DateTime(dt), label));
            secs += step;
        }
    }
    out
}

/// A formatted value in `locale`.
fn text(value: &Value, locale: &Locale) -> String {
    openapp_i18n::format::value(value, locale)
}

/// A plain number with exactly `digits` fraction digits, grouped.
fn number(v: f64, digits: u8) -> Value {
    Value::number(v, NumberOptions::frac(digits, digits))
}

/// A value-axis label: the chart's `.y_format`, else a number at the step's digits.
fn value_text(labels: &Labels<'_>, v: f64, digits: u8) -> String {
    labels
        .y_axis
        .label(
            labels.y_format,
            &XValue::Number(v),
            Some(digits),
            &labels.locale,
        )
        .unwrap_or_else(|| text(&number(v, digits), &labels.locale))
}

/// An x-axis label for a number: the chart's `.x_format`, else a number at the step's digits.
fn x_text(labels: &Labels<'_>, x: &XValue, digits: u8) -> String {
    match labels
        .x_axis
        .label(labels.x_format, x, Some(digits), &labels.locale)
    {
        Some(text) => text,
        None => match x {
            XValue::Number(v) => text(&number(*v, digits), &labels.locale),
            other => default_x_text(other, &labels.locale),
        },
    }
}

/// A category label for an x value (a bar chart's numeric / date category):
/// the chart's `.x_format`, else the value's default text.
pub(crate) fn x_label(labels: &Labels<'_>, x: &XValue) -> String {
    labels
        .x_format
        .and_then(|format| format.x_text(x, None, &labels.locale))
        .unwrap_or_else(|| default_x_text(x, &labels.locale))
}

/// An x value's default text: a number to two fraction digits (a small one to
/// two of its own), a date or
/// date-time at the medium length, a category's own label.
pub(crate) fn default_x_text(x: &XValue, locale: &Locale) -> String {
    match x {
        XValue::Number(v) => text(&plain(*v), locale),
        XValue::Date(date) => text(&Value::date(*date, DateStyle::Medium), locale),
        XValue::DateTime(date_time) => {
            text(&Value::date_time(*date_time, DateStyle::Medium), locale)
        }
        XValue::Category(c) => c.to_string(),
        _ => crate::bundled_i18n::tr!("chart-other").into_owned(),
    }
}

/// The format locale: the chart's `.locale(..)`, else the process-global
/// format-locale signal (read in paint it subscribes the chart, so a locale
/// switch re-labels it).
pub(crate) fn locale(chart: &Chart) -> Locale {
    crate::numeric_domain::format_locale(&chart.cartesian.locale)
}

/// The text of an x value as the axis, the tooltip and the accessible names
/// read it: the chart's [`Chart::x_format`], else the locale's default for
/// its kind (a number in the locale's digits, a date, a category's label,
/// the catalog's "Other").
pub(crate) fn format_x(chart: &Chart, x: &XValue) -> String {
    let locale = locale(chart);
    chart
        .cartesian
        .x_format
        .as_ref()
        .and_then(|f| f.x_text(x, None, &locale))
        .unwrap_or_else(|| default_x_text(x, &locale))
}

/// The text of a y value: the chart's [`Chart::y_format`], else a number in
/// the locale's digits.
pub(crate) fn format_y(chart: &Chart, y: f64) -> String {
    format_with(chart, chart.cartesian.y_format.as_ref(), y)
}

/// The text of a bubble's size: a plain number, for the value axis' format (a
/// percentage, a currency) is not the size's.
pub(crate) fn format_size(chart: &Chart, size: f64) -> String {
    format_with(chart, None, size)
}

/// The text of `series`' value `y`: its axis' format (`.y2_format` for a
/// series on the secondary axis).
pub(crate) fn format_series_y(chart: &Chart, series: &super::model::SeriesKey, y: f64) -> String {
    if chart.options.secondary.contains(series) {
        format_with(chart, chart.cartesian.y2_format.as_ref(), y)
    } else {
        format_y(chart, y)
    }
}

fn format_with(chart: &Chart, format: Option<&AxisFormat>, y: f64) -> String {
    let locale = locale(chart);
    format
        .and_then(|f| f.number_text(y, None, &locale))
        .unwrap_or_else(|| text(&plain(y), &locale))
}

impl Chart {
    /// How the value axis, the tooltip and the accessible names format a
    /// value: `.y_format(AxisFormat::currency(code, options))`.
    pub fn y_format(mut self, format: AxisFormat) -> Self {
        self.cartesian.y_format = Some(format);
        self
    }

    /// How an x value is formatted (a date's length, a number's digits); a
    /// value the format does not fit keeps its default.
    pub fn x_format(mut self, format: AxisFormat) -> Self {
        self.cartesian.x_format = Some(format);
        self
    }

    /// How the value axis is laid out: its ends, its step, a logarithmic
    /// scale, its gridlines ([`ChartAxis`]).
    pub fn y_axis(mut self, axis: ChartAxis) -> Self {
        self.cartesian.y_axis = axis;
        self
    }

    /// How the secondary value axis formats its values ([`Chart::secondary_axis`]).
    pub fn y2_format(mut self, format: AxisFormat) -> Self {
        self.cartesian.y2_format = Some(format);
        self
    }

    /// How the secondary value axis is laid out ([`ChartAxis`]).
    pub fn y2_axis(mut self, axis: ChartAxis) -> Self {
        self.cartesian.y2_axis = axis;
        self
    }

    /// How the x axis is laid out ([`ChartAxis`]). A category or time axis
    /// accepts its gridline visibility and tick format.
    pub fn x_axis(mut self, axis: ChartAxis) -> Self {
        self.cartesian.x_axis = axis;
        self
    }

    /// The locale the axis labels, the tooltip and the accessible names format
    /// in; without it, the app's format locale (a live locale switch re-labels).
    pub fn locale(mut self, locale: Locale) -> Self {
        self.cartesian.locale = Some(locale);
        self
    }
}

#[cfg(test)]
mod tests {
    use openapp_i18n::format::{CurrencyCode, CurrencyOptions};

    use super::{format_y, AxisFormat, NumberOptions};
    use crate::chart::Chart;

    /// `format_y` (the tooltip's and the accessible names' value text) of a
    /// one-point line chart in en-US, without bidi isolation marks.
    fn says(format: AxisFormat, y: f64) -> String {
        let chart = Chart::from(
            crate::chart::line_chart(vec![1.0])
                .y_format(format)
                .locale("en-US".parse().expect("en-US")),
        );
        format_y(&chart, y)
            .chars()
            .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
            .collect()
    }

    /// The catalog's percentage of an already formatted number.
    fn percent_of(number: String) -> String {
        crate::bundled_i18n::tr!("chart-percent", value = number)
            .chars()
            .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
            .collect()
    }

    #[test]
    fn a_tooltip_speaks_the_formatted_value_without_float_noise() {
        let percent = AxisFormat::Percent(NumberOptions::defaults());
        assert_eq!(
            says(percent.clone(), 0.07),
            percent_of("7".into()),
            "0.07 × 100 is 7.000000000000001 in floats"
        );
        assert_eq!(says(percent, 0.125), percent_of("12.5".into()));
        assert_eq!(
            says(AxisFormat::Scientific(NumberOptions::defaults()), 12345.0),
            "1.2345E+04"
        );
        assert_eq!(
            says(AxisFormat::Scientific(NumberOptions::defaults()), -0.00012),
            "-1.2E-04"
        );
        let usd = CurrencyCode::new("USD").expect("USD");
        assert_eq!(
            says(
                AxisFormat::accounting(usd, CurrencyOptions::defaults()),
                0.0
            ),
            "-"
        );
    }
}
