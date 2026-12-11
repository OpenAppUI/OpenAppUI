//! Trendlines: a least-squares fit of a series — linear, exponential,
//! logarithmic, power, polynomial — or its moving average, as a
//! spreadsheet's trendline types fit it.
//!
//! The fit is in data space: a number x as it is, a date as days, a category
//! as its position from 1 (a spreadsheet's category trendline). Each kind
//! builder [`fits`] its series before it lays out its scales (a forecast
//! widens the axes: [`widen_x`], [`widen_y`]), then [`place`]s the curves
//! through those scales into `ChartModel::trends` with their equation and R²
//! labels; paint draws them dashed in the series' colour, over the marks. A
//! fit that cannot hold (a log of a value at or below zero, fewer points
//! than its terms, a singular system) is no trendline — never a fit over the
//! points that happen to suit it.

use openapp_geo::space::{Local, Point, Rect};
use openapp_geo::{Locale, Size};
use openapp_i18n::format::number::NumberOptions;
use openapp_i18n::format::{value, Value};

use super::model::{ChartOptions, SeriesKey, Trend, Trendline, TrendlineSpec};
use super::Chart;

impl Chart {
    /// Fit every series with `kind` (a [`Trendline`], or one with options:
    /// `Trendline::Linear.forecast(2.0, 0.0).equation()`) and draw the fit
    /// over it — a line, bar or scatter chart; a stacked or radial chart
    /// takes none. A series' own [`Self::trendline_for`] wins over it.
    pub fn trendline(mut self, kind: impl Into<TrendlineSpec>) -> Self {
        self.options.trendline = Some(kind.into());
        self
    }

    /// Fit `series` with `kind` (over [`Self::trendline`] for that series).
    pub fn trendline_for(
        mut self,
        series: impl Into<SeriesKey>,
        kind: impl Into<TrendlineSpec>,
    ) -> Self {
        let series = series.into();
        self.options.series_trendlines.retain(|(s, _)| *s != series);
        self.options.series_trendlines.push((series, kind.into()));
        self
    }
}

/// The trendline `series` takes under `options`.
pub(crate) fn of(options: &ChartOptions, series: &SeriesKey) -> Option<TrendlineSpec> {
    options
        .series_trendlines
        .iter()
        .find(|(s, _)| s == series)
        .map(|(_, k)| *k)
        .or(options.trendline)
}

/// Whether `options` ask for any trendline.
pub(crate) fn any(options: &ChartOptions) -> bool {
    options.trendline.is_some() || !options.series_trendlines.is_empty()
}

/// A series to fit: its key, its palette slot and its data-space (x, y) pairs.
pub(crate) type SeriesData = (SeriesKey, usize, Vec<(f64, f64)>);

/// A coordinate's transform into the fitted space (`None`: no place there).
type Transform = fn(f64) -> Option<f64>;

/// How many samples a fitted curve takes.
const SAMPLES: usize = 128;

/// One series' fit, in data space: its curve (forecast included) and the
/// equation and R² its spec asks to show.
pub(crate) struct Fitted {
    key: SeriesKey,
    slot: usize,
    kind: Trendline,
    curve: Vec<(f64, f64)>,
    equation: Option<Equation>,
    r_squared: Option<f64>,
}

/// The fits of `series` under `options` (a series whose fit cannot hold has
/// none).
pub(crate) fn fits(options: &ChartOptions, series: Vec<SeriesData>) -> Vec<Fitted> {
    series
        .into_iter()
        .filter_map(|(key, slot, data)| {
            let spec = of(options, &key)?;
            let fit = fit(spec.kind, &data)?;
            let curve = fit.sample(SAMPLES, spec.forward, spec.backward);
            let (equation, r_squared) = match &fit {
                Fit::Moving(_) => (None, None),
                Fit::Least {
                    equation,
                    r_squared,
                    ..
                } => (
                    spec.equation.then(|| equation.clone()),
                    spec.r_squared.then_some(*r_squared),
                ),
            };
            Some(Fitted {
                key,
                slot,
                kind: spec.kind,
                curve,
                equation,
                r_squared,
            })
        })
        .collect()
}

/// `min..max` widened to every curve's x.
pub(crate) fn widen_x(fits: &[Fitted], min: f64, max: f64) -> (f64, f64) {
    fits.iter()
        .flat_map(|f| &f.curve)
        .fold((min, max), |(lo, hi), (x, _)| (lo.min(*x), hi.max(*x)))
}

/// `lo..hi` widened to the values of every curve whose series the axis
/// predicate keeps (a log axis: the values above zero).
pub(crate) fn widen_y(
    fits: &[Fitted],
    lo: f64,
    hi: f64,
    log: bool,
    on_axis: impl Fn(&SeriesKey) -> bool,
) -> (f64, f64) {
    fits.iter()
        .filter(|f| on_axis(&f.key))
        .flat_map(|f| &f.curve)
        .filter(|(_, y)| !log || *y > 0.0)
        .fold((lo, hi), |(lo, hi), (_, y)| (lo.min(*y), hi.max(*y)))
}

/// The fits as drawn: each curve mapped through `to_px`, its equation and
/// R² labels (in `locale`, measured by `measure`) beside its forward end,
/// inside `plot`, clear of the labels of the trends before it.
pub(crate) fn place(
    fits: Vec<Fitted>,
    to_px: impl Fn(&SeriesKey, f64, f64) -> Point<Local>,
    plot: Rect<Local>,
    measure: &dyn Fn(&str) -> Size,
    locale: &Locale,
    gap: f32,
) -> Vec<Trend> {
    let mut taken: Vec<Rect<Local>> = Vec::new();
    fits.into_iter()
        .map(|f| {
            let path: Vec<Point<Local>> =
                f.curve.iter().map(|(x, y)| to_px(&f.key, *x, *y)).collect();
            let texts: Vec<String> = f
                .equation
                .as_ref()
                .map(|e| e.text(locale))
                .into_iter()
                .chain(
                    f.r_squared
                        .map(|r| format!("R² = {}", number(r, 4, locale))),
                )
                .collect();
            let labels = label_block(&path, &texts, plot, measure, gap, &mut taken);
            Trend {
                series: f.key,
                kind: f.kind,
                slot: f.slot,
                path,
                labels,
            }
        })
        .collect()
}

/// The equation / R² lines stacked beside the path's forward end (the last
/// point inside `plot`): above it, else below, slid into `plot`, moved down
/// past any block already `taken`.
fn label_block(
    path: &[Point<Local>],
    texts: &[String],
    plot: Rect<Local>,
    measure: &dyn Fn(&str) -> Size,
    gap: f32,
    taken: &mut Vec<Rect<Local>>,
) -> Vec<(Rect<Local>, String)> {
    let inside = |p: &&Point<Local>| {
        p.x >= plot.origin.x
            && p.x <= plot.origin.x + plot.size.width
            && p.y >= plot.origin.y
            && p.y <= plot.origin.y + plot.size.height
    };
    let (Some(end), false) = (path.iter().rev().find(inside), texts.is_empty()) else {
        return Vec::new();
    };
    let sizes: Vec<Size> = texts.iter().map(|t| measure(t)).collect();
    let (w, h) = (
        sizes.iter().map(|s| s.width).fold(0.0, f32::max),
        sizes.iter().map(|s| s.height).sum::<f32>(),
    );
    let x = (end.x - w).clamp(
        plot.origin.x,
        (plot.origin.x + plot.size.width - w).max(plot.origin.x),
    );
    let bottom = plot.origin.y + plot.size.height;
    let mut y = if end.y - gap - h >= plot.origin.y {
        end.y - gap - h
    } else {
        (end.y + gap).min(bottom - h)
    };
    let clash = |y: f32, taken: &[Rect<Local>]| {
        taken.iter().any(|r| {
            r.origin.y < y + h
                && y < r.origin.y + r.size.height
                && r.origin.x < x + w
                && x < r.origin.x + r.size.width
        })
    };
    while clash(y, taken) && y + h < bottom {
        y += h / texts.len() as f32;
    }
    taken.push(Rect::new(x, y, w, h));
    let mut at = y;
    texts
        .iter()
        .zip(&sizes)
        .map(|(t, s)| {
            let r = Rect::new(x + w - s.width, at, s.width, s.height);
            at += s.height;
            (r, t.clone())
        })
        .collect()
}

/// A fit: a least-squares polynomial in transformed coordinates (with its
/// equation in x and its R²), or a moving average's window means.
enum Fit {
    Least {
        kind: Trendline,
        poly: Poly,
        tx: Transform,
        lo: f64,
        hi: f64,
        equation: Equation,
        r_squared: f64,
    },
    Moving(Vec<(f64, f64)>),
}

impl Fit {
    /// The curve from `backward` before the least x to `forward` past the
    /// greatest (a log in x stops short of zero; a moving average is its
    /// window means, with no forecast).
    fn sample(&self, samples: usize, forward: f64, backward: f64) -> Vec<(f64, f64)> {
        let Fit::Least {
            kind,
            poly,
            tx,
            lo,
            hi,
            ..
        } = self
        else {
            let Fit::Moving(points) = self else {
                unreachable!()
            };
            return points.clone();
        };
        let start =
            if lo - backward > 0.0 || !matches!(kind, Trendline::Logarithmic | Trendline::Power) {
                lo - backward
            } else {
                *lo
            };
        let end = hi + forward;
        let back = |v: f64| {
            if matches!(kind, Trendline::Exponential | Trendline::Power) {
                v.exp()
            } else {
                v
            }
        };
        let samples = samples.max(2);
        (0..samples)
            .map(|k| {
                let x = start + (end - start) * k as f64 / (samples - 1) as f64;
                (x, back(poly.at(tx(x).unwrap_or(f64::NAN))))
            })
            .filter(|(_, y)| y.is_finite())
            .collect()
    }
}

/// The fit of `data` (x, y pairs). `None` when it cannot hold.
fn fit(kind: Trendline, data: &[(f64, f64)]) -> Option<Fit> {
    let mut data: Vec<(f64, f64)> = data
        .iter()
        .copied()
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .collect();
    data.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Trendline::MovingAverage(period) = kind {
        let period = period.max(2);
        if data.len() < period {
            return None;
        }
        return Some(Fit::Moving(
            data.windows(period)
                .map(|w| {
                    (
                        w[period - 1].0,
                        w.iter().map(|p| p.1).sum::<f64>() / period as f64,
                    )
                })
                .collect(),
        ));
    }
    let (lo, hi) = (data.first()?.0, data.last()?.0);
    if hi <= lo {
        return None;
    }
    // Each kind is a polynomial fit of transformed coordinates.
    let (order, tx, ty): (usize, Transform, Transform) = match kind {
        Trendline::Linear => (1, Some, Some),
        Trendline::Polynomial(n) => (usize::from(n.clamp(2, 6)), Some, Some),
        Trendline::Exponential => (1, Some, |v| (v > 0.0).then(|| v.ln())),
        Trendline::Logarithmic => (1, |v| (v > 0.0).then(|| v.ln()), Some),
        Trendline::Power => (
            1,
            |v| (v > 0.0).then(|| v.ln()),
            |v| (v > 0.0).then(|| v.ln()),
        ),
        Trendline::MovingAverage(_) => unreachable!("handled above"),
    };
    let points: Vec<(f64, f64)> = data
        .iter()
        .map(|&(x, y)| Some((tx(x)?, ty(y)?)))
        .collect::<Option<_>>()?;
    let poly = polyfit(&points, order)?;
    // R² in the fitted space (a spreadsheet's: of ln y for an exponential).
    let mean = points.iter().map(|p| p.1).sum::<f64>() / points.len() as f64;
    let residual: f64 = points.iter().map(|(u, v)| (v - poly.at(*u)).powi(2)).sum();
    let total: f64 = points.iter().map(|(_, v)| (v - mean).powi(2)).sum();
    let r_squared = if total > 0.0 {
        (1.0 - residual / total).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let c = poly.in_x();
    let equation = match kind {
        Trendline::Exponential => Equation::Exponential {
            a: c[0].exp(),
            b: c[1],
        },
        Trendline::Logarithmic => Equation::Logarithmic { a: c[1], b: c[0] },
        Trendline::Power => Equation::Power {
            a: c[0].exp(),
            b: c[1],
        },
        _ => Equation::Polynomial(c),
    };
    Some(Fit::Least {
        kind,
        poly,
        tx,
        lo,
        hi,
        equation,
        r_squared,
    })
}

/// The fitted curve of `data` as data-space samples over its x extent (no
/// forecast): `samples` of them for a fit, the window means of a moving
/// average. `None` when the fit cannot hold.
#[cfg(test)]
fn curve(kind: Trendline, data: &[(f64, f64)], samples: usize) -> Option<Vec<(f64, f64)>> {
    let out = fit(kind, data)?.sample(samples, 0.0, 0.0);
    (!out.is_empty()).then_some(out)
}

/// A fit's equation in x, as a spreadsheet writes it.
#[derive(Clone, Debug)]
enum Equation {
    /// `y = c₀ + c₁x + c₂x² + …`.
    Polynomial(Vec<f64>),
    /// `y = a·e^(b·x)`.
    Exponential { a: f64, b: f64 },
    /// `y = a·ln(x) + b`.
    Logarithmic { a: f64, b: f64 },
    /// `y = a·x^b`.
    Power { a: f64, b: f64 },
}

impl Equation {
    /// "y = 2x + 1", "y = 2e^(0.4x)", "y = 3ln(x) + 1", "y = 2x^1.5",
    /// "y = x² - 4x + 5": coefficients to four significant digits in
    /// `locale`'s digits, a coefficient of one left out.
    fn text(&self, locale: &Locale) -> String {
        let n = |v: f64| significant(v, locale);
        let rhs = match self {
            Equation::Polynomial(c) => terms(
                c.iter()
                    .enumerate()
                    .rev()
                    .map(|(k, v)| (*v, power(k)))
                    .collect(),
                locale,
            ),
            Equation::Logarithmic { a, b } => {
                terms(vec![(*a, "ln(x)".to_string()), (*b, String::new())], locale)
            }
            Equation::Exponential { a, b } => format!("{}e^({}x)", coefficient(*a, locale), n(*b)),
            Equation::Power { a, b } => format!("{}x^{}", coefficient(*a, locale), n(*b)),
        };
        format!("y = {rhs}")
    }
}

/// `x` to the `k`: "", "x", "x²" … "x⁶".
fn power(k: usize) -> String {
    const SUPERSCRIPTS: [&str; 7] = ["", "", "²", "³", "⁴", "⁵", "⁶"];
    match k {
        0 => String::new(),
        k => format!("x{}", SUPERSCRIPTS.get(k).copied().unwrap_or("")),
    }
}

/// Signed terms joined: the first with its sign, the rest " + " / " - ",
/// a zero term left out (all zero: "0").
fn terms(terms: Vec<(f64, String)>, locale: &Locale) -> String {
    let mut out = String::new();
    for (v, var) in terms {
        let magnitude = if var.is_empty() {
            significant(v.abs(), locale)
        } else {
            coefficient(v.abs(), locale)
        };
        if significant(v.abs(), locale) == significant(0.0, locale) {
            continue;
        }
        let sign = v < 0.0;
        out = match (out.is_empty(), sign) {
            (true, false) => format!("{magnitude}{var}"),
            (true, true) => format!("-{magnitude}{var}"),
            (false, false) => format!("{out} + {magnitude}{var}"),
            (false, true) => format!("{out} - {magnitude}{var}"),
        };
    }
    if out.is_empty() {
        significant(0.0, locale)
    } else {
        out
    }
}

/// A coefficient before a variable: its value, or nothing when it reads one.
fn coefficient(v: f64, locale: &Locale) -> String {
    let text = significant(v, locale);
    if text == significant(1.0, locale) {
        String::new()
    } else {
        text
    }
}

/// `v` to four significant digits, through the value door.
fn significant(v: f64, locale: &Locale) -> String {
    let digits = if v == 0.0 || !v.is_finite() {
        0
    } else {
        (3 - v.abs().log10().floor() as i32).clamp(0, 10)
    };
    number(v, digits as u8, locale)
}

/// `v` with at most `digits` fraction digits, through the value door.
fn number(v: f64, digits: u8, locale: &Locale) -> String {
    value(&Value::number(v, NumberOptions::frac(0, digits)), locale)
}

/// A fitted polynomial in a centred, scaled variable (`u = (x - mid) / span`,
/// so a high order over large x stays well conditioned).
struct Poly {
    c: Vec<f64>,
    mid: f64,
    span: f64,
}

impl Poly {
    fn at(&self, x: f64) -> f64 {
        let u = (x - self.mid) / self.span;
        self.c.iter().rev().fold(0.0, |acc, c| acc * u + c)
    }

    /// The coefficients in x itself (`c₀ + c₁x + …`): each `cₖ·uᵏ` expanded
    /// binomially in `(x - mid) / span`.
    fn in_x(&self) -> Vec<f64> {
        let mut out = vec![0.0f64; self.c.len()];
        for (k, ck) in self.c.iter().enumerate() {
            let scale = ck / self.span.powi(k as i32);
            let mut binomial = 1.0f64;
            for (j, slot) in out.iter_mut().enumerate().take(k + 1) {
                *slot += scale * binomial * (-self.mid).powi((k - j) as i32);
                binomial = binomial * (k - j) as f64 / (j + 1) as f64;
            }
        }
        out
    }
}

/// The least-squares polynomial of `order` through `points`: the normal
/// equations, solved by Gaussian elimination with partial pivoting. `None`
/// with fewer distinct x than terms, or a singular system.
fn polyfit(points: &[(f64, f64)], order: usize) -> Option<Poly> {
    let terms = order + 1;
    let mut xs: Vec<f64> = points.iter().map(|p| p.0).collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    if xs.len() < terms {
        return None;
    }
    let (lo, hi) = (xs[0], xs[xs.len() - 1]);
    let (mid, span) = ((lo + hi) / 2.0, ((hi - lo) / 2.0).max(f64::MIN_POSITIVE));
    // The augmented normal matrix [Σu^(i+j) | Σu^i·y].
    let mut m = vec![vec![0.0f64; terms + 1]; terms];
    for &(x, y) in points {
        let u = (x - mid) / span;
        let powers: Vec<f64> = (0..2 * terms)
            .scan(1.0, |p, _| {
                let v = *p;
                *p *= u;
                Some(v)
            })
            .collect();
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().take(terms).enumerate() {
                *cell += powers[i + j];
            }
            row[terms] += powers[i] * y;
        }
    }
    for col in 0..terms {
        let pivot = (col..terms).max_by(|a, b| m[*a][col].abs().total_cmp(&m[*b][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        let pivot_row = m[col].clone();
        for (row, cells) in m.iter_mut().enumerate() {
            if row != col {
                let f = cells[col] / pivot_row[col];
                for (cell, p) in cells.iter_mut().zip(&pivot_row).skip(col) {
                    *cell -= f * p;
                }
            }
        }
    }
    let c: Vec<f64> = (0..terms).map(|i| m[i][terms] / m[i][i]).collect();
    c.iter()
        .all(|v| v.is_finite())
        .then_some(Poly { c, mid, span })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A curve exact data lies on.
    type Curve = fn(f64) -> f64;

    // SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=mechanism-witness; mechanism=each fit recovers the curve exact data lies on (linear, exponential, logarithmic, power, cubic over large x), and refuses a log of a non-positive value and too few points
    #[test]
    fn each_fit_recovers_its_curve_and_refuses_what_cannot_hold() {
        let cases: Vec<(Trendline, Curve)> = vec![
            (Trendline::Linear, |x| 3.0 - 0.5 * x),
            (Trendline::Exponential, |x| 1.5 * (0.3 * x).exp()),
            (Trendline::Logarithmic, |x| 2.0 + 4.0 * x.ln()),
            (Trendline::Power, |x| 0.5 * x.powf(2.5)),
            (Trendline::Polynomial(3), |x| {
                (x - 45_000.0).powi(3) * 1e-3 + 7.0
            }),
        ];
        for (kind, f) in cases {
            let base = if matches!(kind, Trendline::Polynomial(_)) {
                44_990.0
            } else {
                0.0
            };
            let data: Vec<(f64, f64)> = (1..=12)
                .map(|i| (base + f64::from(i) * 2.0, f(base + f64::from(i) * 2.0)))
                .collect();
            let curve = curve(kind, &data, 23).unwrap_or_else(|| panic!("{kind:?} fits"));
            for (x, y) in curve {
                assert!(
                    (y - f(x)).abs() <= 1e-6 * f(x).abs().max(1.0),
                    "{kind:?} at {x}: {y} vs {}",
                    f(x)
                );
            }
        }
        assert!(
            curve(
                Trendline::Exponential,
                &[(1.0, 1.0), (2.0, -1.0), (3.0, 4.0)],
                8
            )
            .is_none(),
            "ln of a negative value"
        );
        assert!(
            curve(
                Trendline::Logarithmic,
                &[(0.0, 1.0), (2.0, 2.0), (3.0, 4.0)],
                8
            )
            .is_none(),
            "ln of x = 0"
        );
        assert!(
            curve(
                Trendline::Polynomial(4),
                &[(1.0, 1.0), (2.0, 2.0), (3.0, 4.0), (4.0, 1.0)],
                8
            )
            .is_none(),
            "four points, five terms"
        );
        assert_eq!(
            curve(
                Trendline::MovingAverage(3),
                &[(1.0, 3.0), (2.0, 6.0), (3.0, 9.0), (4.0, 0.0)],
                8
            ),
            Some(vec![(3.0, 6.0), (4.0, 5.0)])
        );
    }
}
