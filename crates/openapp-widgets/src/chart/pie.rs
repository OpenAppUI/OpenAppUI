//! Pie and donut: data order from 12 o'clock, clockwise; `.sorted()`,
//! `.fold_after(n)`, `.donut(ratio)`, `.center(text)`; a 2 px surface gap
//! between slices. Also the `pie_chart` constructor. (The title is the
//! widget's, painted for every kind in its own band.)
//!
//! Labels never cross a slice edge: a donut's sits ON its slice when it fits
//! there wholly and a text role reads on that slice at 4.5:1; every other
//! label (a pie's always) sits OFF the disc, on the ground, and the build
//! picks the largest radius at which all of them fit.
//!
//! A slice is one entity of the data (its `PointKey`); its palette slot is the
//! order the entity first appears in, never its rank, so `.sorted()` moves a
//! slice and keeps its colour. The palette names eight entities, and eight is
//! the default (owner: a recommendation, so no hue repeats): a pie with more
//! folds the eighth onward into "Other". `.fold_after(n)` with `n` of eight or
//! more lifts it: a slice past the eighth takes its slot's hue again, in its
//! next round, always textured (the texture turned for the round), so no two
//! slices look alike.
//!
//! A negative value is drawn by its size, as a spreadsheet draws it, and
//! reads as itself (its mark's value keeps the sign). `.rotation(degrees)`
//! starts the first slice that far clockwise from 12 o'clock. Several series
//! make several rings, the first innermost, each a whole of its own; a
//! category is one entity across the rings (one slot, one colour, one place
//! in the sweep). Only the outer ring labels off the disc; an inner ring's
//! label sits on its slice when it fits, else the tooltip and the accessible
//! name (which names the ring's series) carry it.
//!
//! Slices are drawn as polygons sampled along their arcs, each edge pulled in
//! parallel by half the gap, so the gap is the ground (whatever the chart sits
//! on) and is the same width from the centre to the rim. The same polygons
//! carry the texture: each line band is the slice polygon clipped to the band.

use std::f32::consts::{PI, TAU};
use std::rc::Rc;

use openapp_geo::space::{Local, Point, Rect};
use openapp_geo::Alignment;
use openapp_paint::{Color, Paint, Paragraph, ParagraphPlacement as _, Path, PathBuilder, TextBox};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{FillStyle, LocalPaintCtx};

use super::data::{self as chart_data, IntoRows, TypedChart};
use super::model::{
    ChartKind, ChartModel, ChartOptions, ChartState, DataPoint, Mark, MarkIndex, MarkShape,
    PointKey, Scale, SeriesInfo, SeriesKey, XValue,
};
use super::{palette, ticks, Chart};

/// A pie chart over the data as the app holds it ([`IntoRows`]): `(label,
/// value)` pairs, or rows with `.x(..)` (the slice's label) and `.y(..)` (its
/// value) — one slice per x key, in data order from 12 o'clock, clockwise.
/// Supply a stable key with `.x(..)` and a separate display name with
/// [`Chart::slice_label`] when items share the same display name.
/// `.sorted()` puts the largest first, `.fold_after(n)` folds the tail into
/// "Other", `.donut(ratio)` makes it a ring and `.center(text)` writes in the
/// hole.
pub fn pie_chart<T: Clone + 'static>(data: impl IntoRows<T>) -> TypedChart<T> {
    chart_data::front(ChartKind::Pie { donut: None }, data)
}

type SlicePresentation<T> = Box<dyn Fn(&XValue) -> Option<T>>;

#[derive(Default)]
pub(crate) struct Presentation {
    label: Option<SlicePresentation<String>>,
    style: Option<SlicePresentation<FillStyle>>,
}

/// The colour a slice's FILL part asks for: its `background`, resolved against
/// the theme. A slice is a solid wedge, so a gradient paint fails a debug
/// assertion and the palette colour is used.
fn slice_fill(style: &FillStyle, theme: &Theme) -> Option<Color> {
    let paint = style.background.as_ref()?.get().resolve(theme);
    let color = paint.solid_color();
    debug_assert!(
        color.is_some(),
        "a pie slice is a solid wedge: its FILL part's background must be a colour, not a gradient"
    );
    color
}

impl Chart {
    /// Give a pie or donut slice a display name independent of its x key.
    /// The key controls grouping and selection and can stay fixed when the
    /// name changes. Return `None` to display the formatted key. The folded
    /// “Other” slice keeps its localized name.
    ///
    /// # Panics
    /// On a chart that is not a pie chart.
    pub fn slice_label(mut self, label: impl Fn(&XValue) -> Option<String> + 'static) -> Self {
        self.require_pie("slice_label");
        self.pie.label = Some(Box::new(label));
        self
    }

    /// Style a pie or donut slice by its x key with a FILL part: its
    /// `background` (a colour, or a theme role) paints the slice, and the
    /// same key wears it in every ring. Return `None` to use the palette.
    /// The folded “Other” slice keeps its neutral colour. A slice is a solid
    /// wedge: in debug builds a gradient background fails an assertion.
    ///
    /// # Panics
    /// On a chart that is not a pie chart.
    pub fn slice_style(mut self, style: impl Fn(&XValue) -> Option<FillStyle> + 'static) -> Self {
        self.require_pie("slice_style");
        self.pie.style = Some(Box::new(style));
        self
    }

    /// Refuse a pie / donut option on a chart of another kind, the way every
    /// kind-specific builder refuses (`Chart::area` on a bar chart, ...).
    fn require_pie(&self, builder: &str) {
        assert!(
            matches!(self.kind, ChartKind::Pie { .. }),
            "Chart::{builder} applies to a pie chart, not {:?}",
            self.kind
        );
    }

    /// Make a pie a donut: the hole's radius as a fraction of the outer radius
    /// (clamped to `0.0..=0.9`; `0.0` is a full pie).
    ///
    /// # Panics
    /// On a chart that is not a pie chart.
    pub fn donut(mut self, ratio: f32) -> Self {
        self.require_pie("donut");
        if let ChartKind::Pie { donut } = &mut self.kind {
            let ratio = if ratio.is_finite() {
                ratio.clamp(0.0, 0.9)
            } else {
                0.0
            };
            *donut = (ratio > 0.0).then_some(ratio);
        }
        self
    }

    /// The text written in a donut's hole (a total, a headline figure). A full
    /// pie has no hole and paints none.
    ///
    /// # Panics
    /// On a chart that is not a pie chart.
    pub fn center(mut self, text: impl Into<Rc<str>>) -> Self {
        self.require_pie("center");
        self.options.center = Some(text.into());
        self
    }

    /// Pie / donut: the largest slice first (from 12 o'clock), instead of data
    /// order. Each slice keeps its colour.
    ///
    /// # Panics
    /// On a chart that is not a pie chart.
    pub fn sorted(mut self) -> Self {
        self.require_pie("sorted");
        self.options.sorted = true;
        self
    }

    /// Pie / donut: keep the first `n` slices (after `.sorted()`, if set) and
    /// fold the rest into one "Other" slice, last in the sweep.
    ///
    /// # Panics
    /// On a chart that is not a pie chart.
    pub fn fold_after(mut self, n: usize) -> Self {
        self.require_pie("fold_after");
        self.options.fold_after = Some(n);
        self
    }

    /// Pie / donut: start the first slice `degrees` clockwise from 12 o'clock
    /// (a spreadsheet's "angle of first slice"; any value, one turn is 360).
    ///
    /// # Panics
    /// On a chart that is not a pie chart.
    pub fn rotation(mut self, degrees: f32) -> Self {
        self.require_pie("rotation");
        self.options.rotation = if degrees.is_finite() {
            degrees.to_radians().rem_euclid(TAU)
        } else {
            0.0
        };
        self
    }
}

/// One slice before layout.
struct Slice {
    key: PointKey,
    /// The entity's value, signed (what the slice reads as).
    value: f64,
    /// What the slice is drawn by: the value's size (a spreadsheet draws a
    /// negative value by its size).
    size: f64,
    slot: usize,
}

/// The rings in sweep order, innermost first — one per visible series (the
/// first series innermost) — each its slices in sweep order: entities
/// aggregated in first-appearance order, sorted if asked, the tail folded
/// into "Other". A category is one entity across the rings: one slot (its
/// first appearance in any ring, a hidden one too, so hiding a ring recolours
/// nothing), one fold, one place in the sweep.
fn rings(
    points: &[DataPoint],
    series: &[SeriesInfo],
    options: &ChartOptions,
) -> Vec<(SeriesKey, Vec<Slice>)> {
    let hidden = |p: &DataPoint| series.iter().any(|s| s.hidden && s.key == p.series);
    let mut keys: Vec<SeriesKey> = Vec::new();
    // Each category's x and its value in each ring (`None`: no value there).
    let mut cats: Vec<(XValue, Vec<Option<f64>>)> = Vec::new();
    for p in points {
        // Rows with the same x key are one entity, summed.
        let c = cats.iter().position(|(x, _)| *x == p.x).unwrap_or_else(|| {
            cats.push((p.x.clone(), Vec::new()));
            cats.len() - 1
        });
        if hidden(p) {
            continue;
        }
        let r = keys.iter().position(|k| *k == p.series).unwrap_or_else(|| {
            keys.push(p.series.clone());
            keys.len() - 1
        });
        let values = &mut cats[c].1;
        if values.len() <= r {
            values.resize(r + 1, None);
        }
        if let Some(y) = p.y {
            values[r] = Some(values[r].unwrap_or(0.0) + y);
        }
    }
    let size = |c: usize| cats[c].1.iter().flatten().map(|v| v.abs()).sum::<f64>();
    let mut kept: Vec<usize> = (0..cats.len()).collect();
    let mut folded: Vec<usize> = Vec::new();
    // Eight slots by default (owner: a recommendation, so no hue repeats):
    // the eighth entity onward fold, by entity, before any sort — so a
    // slice's colour never depends on its rank. `.fold_after(n)` with `n` of
    // eight or more lifts it.
    if options.fold_after.is_none_or(|n| n < palette::SLOTS) && cats.len() > palette::SLOTS {
        folded.extend(kept.drain(palette::SLOTS - 1..));
    }
    // A category with no value in any ring is no slice (and no share of the
    // whole); it held its slot above.
    kept.retain(|c| cats[*c].1.iter().any(Option::is_some));
    if options.sorted {
        kept.sort_by(|a, b| size(*b).total_cmp(&size(*a)));
    }
    if let Some(n) = options.fold_after
        && n < kept.len()
    {
        folded.extend(kept.drain(n..));
    }
    keys.iter()
        .enumerate()
        .map(|(r, key)| {
            let at = |c: usize| cats[c].1.get(r).copied().flatten();
            let mut slices: Vec<Slice> = kept
                .iter()
                .filter_map(|&c| {
                    at(c).map(|v| Slice {
                        key: PointKey::new(key.clone(), cats[c].0.clone()),
                        value: v,
                        size: v.abs(),
                        slot: c,
                    })
                })
                .collect();
            let values: Vec<f64> = folded.iter().filter_map(|&c| at(c)).collect();
            if !values.is_empty() {
                slices.push(Slice {
                    key: PointKey::new(key.clone(), XValue::Other),
                    value: values.iter().sum(),
                    size: values.iter().map(|v| v.abs()).sum(),
                    slot: kept.len(),
                });
            }
            (key.clone(), slices)
        })
        .collect()
}

/// How many rings `model` draws (one per visible series with slices).
pub(crate) fn ring_count(model: &ChartModel) -> usize {
    let mut seen: Vec<&SeriesKey> = Vec::new();
    for m in &model.marks.marks {
        if !seen.contains(&&m.key.series) {
            seen.push(&m.key.series);
        }
    }
    seen.len()
}

/// What a slice's label says: its name (the chart's one x formatter; the
/// fold slice is `chart-other`) and its share. Build measures this text and
/// paint draws it, so the label reserve and the ink agree. The tooltip and AX
/// speak the full `chart-slice` template.
pub(crate) fn slice_label(chart: &Chart, mark: &Mark) -> String {
    let name = slice_name(chart, &mark.key.x);
    let share = crate::collection_a11y::percent_readout(mark.share.unwrap_or(0.0) as f32);
    if name.is_empty() {
        share
    } else {
        format!("{name} {share}")
    }
}

/// The same display name in paint, tooltips and the accessible data table.
pub(crate) fn slice_name(chart: &Chart, key: &XValue) -> String {
    if *key == XValue::Other {
        return crate::bundled_i18n::tr!("chart-other").into_owned();
    }
    chart
        .pie
        .label
        .as_ref()
        .and_then(|label| label(key))
        .unwrap_or_else(|| ticks::format_x(chart, key))
}

/// The smallest disc that makes room for whole labels, as a share of the
/// largest one.
const SMALLEST_DISC: f32 = 0.3;

/// The disc of a pie whose labels are cut, as a share of the largest one.
const CUT_LABELS_DISC: f32 = 0.6;

/// The label face.
fn label_size(cascade: &ComputedStyle) -> f32 {
    crate::typography::font_size(cascade, cascade.type_scale.caption, None)
}

/// Build the model for `ChartKind::Pie` inside `area`.
pub(crate) fn build(
    chart: &Chart,
    points: &[DataPoint],
    series: &[SeriesInfo],
    area: Rect<Local>,
    cascade: &ComputedStyle,
    rtl: bool,
) -> ChartModel {
    let (kind, options) = (chart.kind, &chart.options);
    let donut = match kind {
        ChartKind::Pie { donut } => donut,
        _ => None,
    };
    let rings = rings(points, series, options);
    let centre = Point::new(
        area.origin.x + area.size.width / 2.0,
        area.origin.y + area.size.height / 2.0,
    );
    // Each ring is a whole of its own; every ring starts at the rotation.
    let mut marks: Vec<Mark> = Vec::new();
    let mut ring_of: Vec<usize> = Vec::new();
    let mut total = 0.0;
    for (r, (_, slices)) in rings.iter().enumerate() {
        let sum: f64 = slices.iter().map(|s| s.size).sum();
        total += sum;
        let mut start = options.rotation;
        for s in slices {
            let share = if sum > 0.0 { s.size / sum } else { 0.0 };
            let sweep = (share * f64::from(TAU)) as f32;
            marks.push(Mark {
                key: s.key.clone(),
                value: s.value,
                share: Some(share),
                size: None,
                shape: MarkShape::Wedge {
                    center: centre,
                    inner: 0.0,
                    outer: 0.0,
                    start,
                    sweep,
                },
                slot: s.slot,
                after_gap: false,
            });
            ring_of.push(r);
            start += sweep;
        }
    }
    let outermost = rings.len().saturating_sub(1);
    // The radius: the largest at which every slice's label, placed OFF the
    // disc (where paint puts any label that cannot sit wholly on its slice),
    // still fits the area (below the title and the legend) — so a label never
    // has to cross a slice edge.
    let pad = cascade.spacing.sm;
    let half = (area.size.width.min(area.size.height) / 2.0 - pad).max(0.0);
    // Only the outer ring labels off the disc (an inner ring's labels sit on
    // their slices, or nowhere).
    let labels: Vec<(f32, openapp_geo::Size)> = marks
        .iter()
        .zip(&ring_of)
        .filter(|(_, r)| **r == outermost)
        .map(|(m, _)| m)
        .filter_map(|m| match m.shape {
            MarkShape::Wedge { start, sweep, .. } if sweep > 0.0 => Some((
                start + sweep / 2.0,
                crate::typography::label_size(cascade, &slice_label(chart, m), label_size(cascade)),
            )),
            _ => None,
        })
        .collect();
    let fits = |r: f32| {
        labels
            .iter()
            .all(|(mid, size)| contains(area, outside_label(centre, *mid, *size, r + pad)))
    };
    let mut outer = half;
    while outer > half * SMALLEST_DISC && !fits(outer) {
        outer *= 0.95;
    }
    // Labels that no disc leaves room for are cut by paint (`fitted_label`), so
    // the disc need not be that small.
    if !fits(outer) {
        outer = half * CUT_LABELS_DISC;
    }
    // The rings share the band between the hole and the rim, the surface
    // gap between neighbours.
    let hole = donut.map_or(0.0, |r| outer * r);
    let width = (outer - hole) / rings.len().max(1) as f32;
    let gap = cascade.spacing.xs;
    for (m, &r) in marks.iter_mut().zip(&ring_of) {
        if let MarkShape::Wedge {
            inner: i, outer: o, ..
        } = &mut m.shape
        {
            *i = hole + width * r as f32;
            *o = hole + width * (r + 1) as f32
                - if r < outermost {
                    gap.min(width / 2.0)
                } else {
                    0.0
                };
        }
    }
    let state = if total > 0.0 {
        ChartState::Ready
    } else {
        ChartState::Empty
    };
    ChartModel {
        kind,
        state,
        series: series.to_vec(),
        x: Scale::None,
        y: Scale::None,
        x_ticks: Vec::new(),
        y_ticks: Vec::new(),
        plot: area,
        marks: MarkIndex { marks },
        rtl,
        total: Some(total),
        trends: Vec::new(),
        y2: Scale::None,
        y2_ticks: Vec::new(),
    }
}

/// A point `r` from `c` at `angle` radians clockwise from 12 o'clock.
fn polar(c: Point<Local>, r: f32, angle: f32) -> (f32, f32) {
    (c.x + r * angle.sin(), c.y - r * angle.cos())
}

/// Points along an arc of radius `r` from angle `a0` to `a1` (either way),
/// about one logical px apart.
fn arc(c: Point<Local>, r: f32, a0: f32, a1: f32, out: &mut Vec<(f32, f32)>) {
    let n = (((a1 - a0).abs() * r).ceil() as usize).max(2);
    for k in 0..=n {
        out.push(polar(c, r, a0 + (a1 - a0) * k as f32 / n as f32));
    }
}

/// A wedge's outline as closed rings (a ring with a hole is an outer ring and
/// a reversed inner one), with both straight edges pulled in by `gap / 2`.
/// Empty when the wedge is narrower than the gap.
pub(crate) fn wedge_rings(
    c: Point<Local>,
    inner: f32,
    outer: f32,
    start: f32,
    sweep: f32,
    gap: f32,
) -> Vec<Vec<(f32, f32)>> {
    if outer <= 0.0 || sweep <= 0.0 {
        return Vec::new();
    }
    if sweep >= TAU - 1e-4 {
        // A single slice is the whole disc: no edges, no gap.
        let mut ring = Vec::new();
        arc(c, outer, 0.0, TAU, &mut ring);
        let mut rings = vec![ring];
        if inner > 0.0 {
            let mut hole = Vec::new();
            arc(c, inner, TAU, 0.0, &mut hole);
            rings.push(hole);
        }
        return rings;
    }
    let h = gap / 2.0;
    let inset = |r: f32| (h / r).min(1.0).asin();
    let (a0, a1) = (start + inset(outer), start + sweep - inset(outer));
    if a1 <= a0 {
        return Vec::new();
    }
    let mut ring = Vec::new();
    arc(c, outer, a0, a1, &mut ring);
    let mid = start + sweep / 2.0;
    // Where the two pulled-in edges meet (a wedge under a half turn).
    let apex = (sweep < PI).then(|| h / (sweep / 2.0).sin());
    if inner > 0.0 && (h / inner) < 1.0 && start + sweep - inset(inner) > start + inset(inner) {
        arc(
            c,
            inner,
            start + sweep - inset(inner),
            start + inset(inner),
            &mut ring,
        );
    } else if let Some(d) = apex {
        ring.push(polar(c, d.max(inner), mid));
    } else {
        // A pie slice of a half turn or more: the corner rounds at radius h.
        arc(c, h, start + sweep - PI / 2.0, start + PI / 2.0, &mut ring);
    }
    vec![ring]
}

/// The closed rings as one path (nonzero: a reversed ring is a hole).
pub(crate) fn rings_path(rings: &[Vec<(f32, f32)>]) -> Option<Path<Local>> {
    let mut b = PathBuilder::<Local>::new();
    let mut any = false;
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        b = b.move_to(Point::new(ring[0].0, ring[0].1));
        for p in &ring[1..] {
            b = b.line_to(Point::new(p.0, p.1));
        }
        b = b.close();
        any = true;
    }
    any.then(|| b.build())
}

/// Keep the part of `ring` where `n · p >= c` (Sutherland–Hodgman against one
/// half-plane; a concave ring may come back with zero-width bridges, which
/// fill nothing).
fn clip_half(ring: &[(f32, f32)], n: (f32, f32), c: f32) -> Vec<(f32, f32)> {
    let side = |p: (f32, f32)| n.0 * p.0 + n.1 * p.1 - c;
    let mut out = Vec::with_capacity(ring.len() + 4);
    for (i, &cur) in ring.iter().enumerate() {
        let prev = ring[(i + ring.len() - 1) % ring.len()];
        let (sc, sp) = (side(cur), side(prev));
        if (sc >= 0.0) != (sp >= 0.0) {
            let t = sp / (sp - sc);
            out.push((prev.0 + (cur.0 - prev.0) * t, prev.1 + (cur.1 - prev.1) * t));
        }
        if sc >= 0.0 {
            out.push(cur);
        }
    }
    out
}

/// The texture's line bands over `rings`: lines of `width` every `spacing`
/// px, normal to `n`, anchored to the chart's origin (so neighbouring marks
/// line up), each band clipped to the rings.
pub(crate) fn texture_rings(
    rings: &[Vec<(f32, f32)>],
    n: (f32, f32),
    spacing: f32,
    width: f32,
) -> Vec<Vec<(f32, f32)>> {
    if spacing <= 0.0 || width <= 0.0 {
        return Vec::new();
    }
    let ts = rings.iter().flatten().map(|p| n.0 * p.0 + n.1 * p.1);
    let (lo, hi) = ts.fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), t| {
        (lo.min(t), hi.max(t))
    });
    if !lo.is_finite() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut k = (lo / spacing).floor();
    while k * spacing <= hi {
        let a = k * spacing;
        for ring in rings {
            let band = clip_half(&clip_half(ring, n, a), (-n.0, -n.1), -(a + width));
            if band.len() >= 3 {
                out.push(band);
            }
        }
        k += 1.0;
    }
    out
}

/// Fill `rings` in `fill`, with the texture over it when asked.
pub(crate) fn fill_mark(
    ctx: &mut LocalPaintCtx<'_, '_>,
    rings: &[Vec<(f32, f32)>],
    fill: Color,
    texture: Option<(Color, (f32, f32), f32, f32)>,
) {
    let Some(path) = rings_path(rings) else {
        return;
    };
    ctx.painter.fill_path(&path, &Paint::Solid(fill));
    if let Some((ink, normal, spacing, width)) = texture
        && let Some(lines) = rings_path(&texture_rings(rings, normal, spacing, width))
    {
        ctx.painter.fill_path(&lines, &Paint::Solid(ink));
    }
}

/// `inner` lies wholly inside `outer`.
fn contains(outer: Rect<Local>, inner: Rect<Local>) -> bool {
    inner.origin.x >= outer.origin.x
        && inner.origin.y >= outer.origin.y
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height
}

/// The distance from `c` to the nearest point of `r` (0 when `c` is inside).
fn distance_to(c: Point<Local>, r: Rect<Local>) -> f32 {
    let dx = (r.origin.x - c.x)
        .max(c.x - (r.origin.x + r.size.width))
        .max(0.0);
    let dy = (r.origin.y - c.y)
        .max(c.y - (r.origin.y + r.size.height))
        .max(0.0);
    dx.hypot(dy)
}

/// A label's rect OFF the disc: on the ray from `c` at `mid`, the nearest place
/// where every point of the rect is at least `clear` from the centre — so it
/// touches no slice (all of them lie within the disc).
fn outside_label(c: Point<Local>, mid: f32, size: openapp_geo::Size, clear: f32) -> Rect<Local> {
    let at = |t: f32| {
        let (x, y) = polar(c, t, mid);
        Rect::new(
            x - size.width / 2.0,
            y - size.height / 2.0,
            size.width,
            size.height,
        )
    };
    // At `clear` + half the diagonal the rect clears; bisect down to the nearest.
    let (mut lo, mut hi) = (clear, clear + size.width.hypot(size.height) / 2.0);
    for _ in 0..24 {
        let t = (lo + hi) / 2.0;
        if distance_to(c, at(t)) >= clear {
            hi = t
        } else {
            lo = t
        }
    }
    at(hi)
}

/// A label OFF the disc as far as it fits `room`, and its place: whole, or cut
/// with an ellipsis. `None` when less than a few letters fit.
fn fitted_label(
    room: Rect<Local>,
    size: f32,
    text_in: impl Fn(f32) -> Rc<openapp_text::LaidOutParagraph>,
    place: impl Fn(openapp_geo::Size) -> Rect<Local>,
) -> Option<(Rc<openapp_text::LaidOutParagraph>, Rect<Local>)> {
    let mut label = text_in(f32::INFINITY);
    // A narrower label also moves, so each cut shows what is still too wide.
    for _ in 0..8 {
        let extent = label.intrinsic_size();
        let at = place(extent);
        let past_left = room.origin.x - at.origin.x;
        let past_right = at.origin.x + at.size.width - (room.origin.x + room.size.width);
        let past = past_left.max(past_right);
        if past <= 0.5 {
            return Some((label, at));
        }
        let width = extent.width - past;
        if width < size * 3.0 {
            return None;
        }
        label = text_in(width);
    }
    None
}

/// Whether two labels touch.
fn overlap(a: Rect<Local>, b: Rect<Local>) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

/// A label's rect ON its slice, centred in the band of a donut's ring at the
/// slice's middle — when every point of it lies inside the slice by `margin`
/// (inside the ring, clear of both pulled-in edges); `None` when it does not fit.
fn inside_label(
    wedge: MarkShape,
    gap: f32,
    size: openapp_geo::Size,
    margin: f32,
) -> Option<Rect<Local>> {
    let MarkShape::Wedge {
        center: c,
        inner,
        outer,
        start,
        sweep,
    } = wedge
    else {
        return None;
    };
    let (x, y) = polar(c, (inner + outer) / 2.0, start + sweep / 2.0);
    let rect = Rect::new(
        x - size.width / 2.0,
        y - size.height / 2.0,
        size.width,
        size.height,
    );
    let inside = |(px, py): (f32, f32)| {
        let r = (px - c.x).hypot(py - c.y);
        if r < inner + margin || r > outer - margin {
            return false;
        }
        let a = (px - c.x).atan2(-(py - c.y)).rem_euclid(TAU);
        let rel = (a - start).rem_euclid(TAU);
        let edge = ((gap / 2.0 + margin) / r).min(1.0).asin();
        rel >= edge && rel <= sweep - edge
    };
    // The rect's outline, sampled every logical px: the ring is not convex, so
    // corners alone do not prove the rect inside.
    let (x0, y0, w, h) = (
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    );
    let steps = (w.max(h).ceil() as usize).max(1);
    let outline = (0..=steps).flat_map(|k| {
        let t = k as f32 / steps as f32;
        [
            (x0 + w * t, y0),
            (x0 + w * t, y0 + h),
            (x0, y0 + h * t),
            (x0 + w, y0 + h * t),
        ]
    });
    outline.into_iter().all(inside).then_some(rect)
}

/// How much of the circle a slice takes.
fn sweep_of(mark: &Mark) -> f32 {
    match mark.shape {
        MarkShape::Wedge { sweep, .. } => sweep,
        _ => 0.0,
    }
}

/// Paint the slices, labels and the donut centre.
pub(crate) fn paint(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    let options = &chart.options;
    let cascade: &ComputedStyle = ctx.theme;
    let direction = ctx.direction;
    let gap = cascade.spacing.xs;
    let size = label_size(cascade);
    // Everything read from the app theme first: the painter borrows the ctx.
    let theme = ctx.app_theme();
    let looks: Vec<_> = model
        .marks
        .marks
        .iter()
        .map(|m| {
            let explicit = if m.key.x == XValue::Other {
                None
            } else {
                chart
                    .pie
                    .style
                    .as_ref()
                    .and_then(|style| style(&m.key.x))
                    .and_then(|style| slice_fill(&style, theme))
            };
            let fill = explicit.unwrap_or_else(|| palette::slice_color(theme, m));
            (
                fill,
                palette::texture_ink(theme, fill),
                palette::text_on(theme, fill),
                explicit.is_some(),
            )
        })
        .collect();
    let (spacing, width) = palette::texture_metrics(theme);
    let label_ink = palette::label_ink(theme);

    ctx.painter.save();
    ctx.painter.clip_rect(bounds);
    // The hole is the innermost ring's; the outer ring is the one whose
    // labels may sit off the disc.
    let mut hub: Option<(Point<Local>, f32)> = None;
    let mut rim = 0.0f32;
    for (m, &(fill, line_ink, _, explicit)) in model.marks.marks.iter().zip(&looks) {
        let MarkShape::Wedge {
            center,
            inner,
            outer,
            start,
            sweep,
        } = m.shape
        else {
            continue;
        };
        if hub.is_none_or(|(_, r)| inner < r) {
            hub = Some((center, inner));
        }
        rim = rim.max(outer);
        let rings = wedge_rings(center, inner, outer, start, sweep, gap);
        // A hue's second round (past the eighth slice) always wears the
        // texture, so it never looks like its first.
        let textured =
            options.texture || (!explicit && m.slot >= palette::SLOTS && m.key.x != XValue::Other);
        let texture = textured.then(|| {
            (
                line_ink,
                palette::slice_texture_normal(m.slot),
                spacing,
                width,
            )
        });
        fill_mark(ctx, &rings, fill, texture);
    }
    let donut = hub.is_some_and(|(_, r)| r > 0.0);
    // Labels: a donut's sits ON its slice when it fits there wholly and a text
    // role reads on that slice at 4.5:1; every other label sits OFF the disc
    // (a pie's always), on the ground in the ground's text role. Never across
    // a slice edge.
    let pad = cascade.spacing.sm;
    let mut labels: Vec<_> = model.marks.marks.iter().zip(&looks).collect();
    // The larger slice first: a label off the disc that would touch one that is
    // there already is left to the tooltip and the accessible name.
    labels.sort_by(|(a, _), (b, _)| sweep_of(b).total_cmp(&sweep_of(a)));
    let mut off_the_disc: Vec<Rect<Local>> = Vec::new();
    for (m, &(_, _, on_fill, _)) in labels {
        let MarkShape::Wedge {
            center,
            inner,
            outer,
            start,
            sweep,
        } = m.shape
        else {
            continue;
        };
        if sweep <= 0.0 {
            continue;
        }
        let text = slice_label(chart, m);
        let extent = crate::typography::label_size(cascade, &text, size);
        let inner_ring = outer < rim - 0.5;
        let on_slice = match on_fill {
            Some(ink) if inner > 0.0 || inner_ring => {
                inside_label(m.shape, gap, extent, cascade.spacing.xs).map(|r| (r, ink))
            }
            _ => None,
        };
        let (label, area) = match on_slice {
            Some((area, ink)) => {
                let label =
                    crate::typography::shared_paragraph(cascade, direction, &text, size, ink);
                (label, area)
            }
            // An inner ring's label that does not fit its slice is left to
            // the tooltip and the accessible name.
            None if inner_ring => continue,
            None => {
                let text_in = |width: f32| {
                    crate::typography::fitted_paragraph(
                        cascade, direction, &text, size, label_ink, width,
                    )
                };
                let mid = start + sweep / 2.0;
                let place = |size| outside_label(center, mid, size, outer + pad);
                let Some((label, area)) = fitted_label(model.plot, size, text_in, place) else {
                    continue;
                };
                if off_the_disc.iter().any(|other| overlap(*other, area)) {
                    continue;
                }
                off_the_disc.push(area);
                (label, area)
            }
        };
        let origin = label.origin_in(area, TextBox::Advance, Alignment::Center);
        ctx.painter.draw_paragraph(&label.recorded(), origin);
    }
    if let (true, Some(text), Some((center, inner))) = (donut, options.center.as_deref(), hub) {
        let label = crate::typography::shared_paragraph(
            cascade,
            direction,
            text,
            crate::typography::font_size(cascade, cascade.type_scale.title, None),
            label_ink,
        );
        let hole = Rect::new(center.x - inner, center.y - inner, 2.0 * inner, 2.0 * inner);
        let origin = label.origin_in(hole, TextBox::Ink, Alignment::Center);
        ctx.painter.save();
        ctx.painter.clip_rect(hole);
        ctx.painter.draw_paragraph(&label.recorded(), origin);
        ctx.painter.restore();
    }
    ctx.painter.restore();
}

#[cfg(test)]
mod tests {
    //! The slice list behind the pixels: what the framedump witnesses
    //! (`conf_8::conf_chart_b_radial_and_scatter`) cannot see.

    use std::sync::Arc;

    use super::*;
    use crate::chart::model::SeriesKey;

    fn points(values: &[f64]) -> Vec<DataPoint> {
        values
            .iter()
            .enumerate()
            .map(|(i, &y)| {
                DataPoint::new(
                    SeriesKey::single(),
                    XValue::Category(Arc::from(format!("s{i}"))),
                    y,
                )
            })
            .collect()
    }

    fn info() -> Vec<SeriesInfo> {
        vec![SeriesInfo {
            key: SeriesKey::single(),
            label: Rc::from(""),
            slot: 0,
            hidden: false,
        }]
    }

    /// The one ring of a single-series pie.
    fn slices(points: &[DataPoint], series: &[SeriesInfo], options: &ChartOptions) -> Vec<Slice> {
        rings(points, series, options)
            .into_iter()
            .next()
            .map(|(_, s)| s)
            .unwrap_or_default()
    }

    // SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=mechanism-witness; mechanism=nine entities fold the eighth onward into ONE Other slice (the palette names eight and is never cycled), with no slot reused, and the fold happens by entity before .sorted() so a kept slice's slot is its insertion order
    #[test]
    fn a_ninth_entity_folds_and_no_slot_repeats() {
        let pts = points(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]);
        for sorted in [false, true] {
            let s = slices(
                &pts,
                &info(),
                &ChartOptions {
                    sorted,
                    ..ChartOptions::default()
                },
            );
            assert_eq!(
                s.len(),
                palette::SLOTS,
                "sorted={sorted}: seven kept + Other"
            );
            let other = s.last().unwrap();
            assert_eq!(other.key.x, XValue::Other);
            assert_eq!(
                other.value,
                8.0 + 9.0,
                "Other sums the folded tail (the eighth and ninth)"
            );
            let mut slots: Vec<usize> = s.iter().map(|s| s.slot).collect();
            slots.sort_unstable();
            slots.dedup();
            assert_eq!(slots.len(), s.len(), "sorted={sorted}: a slot is reused");
            for k in &s[..s.len() - 1] {
                let XValue::Category(name) = &k.key.x else {
                    panic!("a kept slice lost its key")
                };
                assert_eq!(
                    *name,
                    Arc::from(format!("s{}", k.slot)),
                    "a kept slice's slot is its insertion order"
                );
            }
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=mechanism-witness; mechanism=fold_after(n) after .sorted() keeps the n largest BY SIZE and folds the rest last; a negative value is sized by its magnitude and keeps its sign (a spreadsheet's rule), a NaN is missing
    #[test]
    fn fold_after_keeps_the_largest_when_sorted_and_a_negative_is_sized() {
        let pts = points(&[1.0, 5.0, -3.0, f64::NAN, 4.0]);
        let s = slices(
            &pts,
            &info(),
            &ChartOptions {
                sorted: true,
                fold_after: Some(2),
                ..ChartOptions::default()
            },
        );
        let kept: Vec<usize> = s
            .iter()
            .filter(|s| s.key.x != XValue::Other)
            .map(|s| s.slot)
            .collect();
        assert_eq!(kept, vec![1, 4], "the two largest, largest first");
        let other = s.last().map(|o| (o.key.x.clone(), o.value, o.size));
        assert_eq!(
            other,
            Some((XValue::Other, 1.0 - 3.0, 1.0 + 3.0)),
            "Other reads as the folded sum and is drawn by their sizes"
        );
    }
}
