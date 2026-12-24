//! Hover (crosshair / highlighted mark) and tooltip, keyboard
//! (Tab, ←/→, ↑/↓, Enter) and the focus ring, the two-way selection, all
//! through [`MarkIndex`]. Also the query bodies of [`MarkIndex`].

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_paint::{Paint, PathBuilder, Stroke};
use openapp_platform::{Key, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{
    EventCtx, EventResult, GeometryBounds, MountCtx, PaintCtx, TooltipDecl, UiEvent,
};

use super::legend::LegendLayout;
use super::model::{
    ChartKind, ChartModel, ChartState, HiddenSeries, Mark, MarkIndex, MarkShape, PointKey,
    SeriesKey, StepDir,
};
use super::tween::TweenState;
use super::Chart;

/// A hit target reaches this far past its mark's shape, px.
const HIT_SLOP: f32 = 4.0;
/// The smallest hit target across, px: a 2 px bar or dot is still this wide to aim at.
const MIN_TARGET: f32 = 16.0;
/// How far a line's point is drawn around its vertex, px (its hover dot).
const VERTEX_RADIUS: f32 = 4.0;

/// The interaction's private chart state (hovered / focused mark, ...).
pub(crate) struct InteractState {
    /// The chart's ONE geometry handle: events map committed → local through it.
    bounds: GeometryBounds,
    /// The mark under the pointer (the snapped mark for line / area).
    hovered: Signal<Option<PointKey>>,
    /// The keyboard cursor: the mark the focus ring sits on.
    focused: Signal<Option<PointKey>>,
    /// The selection value the chart last saw; an app write that differs is
    /// the keyboard cursor from the frame it lands in ([`cursor`]).
    seen_selection: RefCell<Option<PointKey>>,
    /// The press a release must land on to activate.
    pressed: RefCell<Option<Press>>,
    /// The hidden set when the app bound none through `.hidden(..)`.
    own_hidden: openapp_signals::SignalBinding<HiddenSeries>,
    /// The hovered mark's box, node-local: the tooltip hangs under it.
    tooltip_anchor: Signal<Option<Rect<Local>>>,
    /// The tooltip text the mount declared (`ax::point_name` of the
    /// hovered mark); written on a hover change. No mount, no text to keep.
    tooltip_text: RefCell<Option<Signal<String>>>,
    /// The legend's layout, built with the model by `legend::plot_area`.
    pub(crate) legend: RefCell<Option<Rc<LegendLayout>>>,
    /// The data-change tween.
    pub(crate) tween: TweenState,
}

/// What a primary press went down on.
#[derive(Clone, Debug, PartialEq)]
enum Press {
    /// A mark.
    Mark(PointKey),
    /// A legend entry (the series it toggles).
    Legend(SeriesKey),
}

impl Default for InteractState {
    fn default() -> Self {
        Self {
            bounds: GeometryBounds::default(),
            hovered: Signal::new(None),
            focused: Signal::new(None),
            seen_selection: RefCell::new(None),
            pressed: RefCell::new(None),
            own_hidden: Signal::new(HiddenSeries::new()).into(),
            tooltip_anchor: Signal::new(None),
            tooltip_text: RefCell::new(None),
            legend: RefCell::new(None),
            tween: TweenState::default(),
        }
    }
}

impl MarkIndex {
    /// The mark under `p` (hit targets are larger than the marks): the one
    /// drawn on top where several lie under it.
    pub fn hit(&self, p: Point<Local>) -> Option<&Mark> {
        topmost(self.marks.iter(), p)
    }

    /// The mark nearest `p` (the line crosshair's snap).
    pub fn nearest(&self, p: Point<Local>) -> Option<&Mark> {
        nearest(self.marks.iter(), p)
    }

    /// The mark one keyboard step from `from`.
    pub fn step(&self, from: &PointKey, dir: StepDir) -> Option<&Mark> {
        let i = self.marks.iter().position(|m| &m.key == from)?;
        let series = &self.marks[i].key.series;
        // The series' run of marks (stored series by series).
        let start = self.marks[..i]
            .iter()
            .rposition(|m| &m.key.series != series)
            .map_or(0, |j| j + 1);
        let end = self.marks[i..]
            .iter()
            .position(|m| &m.key.series != series)
            .map_or(self.marks.len(), |j| i + j);
        match dir {
            StepDir::Next => self.marks[i + 1..end].first(),
            StepDir::Prev => self.marks[start..i].last(),
            StepDir::NextSeries => {
                let next = self.marks.get(end)?;
                self.closest_in_run(end, &next.key.series, &self.marks[i])
            }
            StepDir::PrevSeries => {
                let prev = self.marks.get(start.checked_sub(1)?)?;
                let first = self.marks[..start]
                    .iter()
                    .rposition(|m| m.key.series != prev.key.series)
                    .map_or(0, |j| j + 1);
                self.closest_in_run(first, &prev.key.series, &self.marks[i])
            }
        }
    }

    /// In the run of `series` starting at `start`: the mark with `from`'s x
    /// value, else the one whose anchor lies closest along x.
    fn closest_in_run(&self, start: usize, series: &SeriesKey, from: &Mark) -> Option<&Mark> {
        let run = self.marks[start..]
            .iter()
            .take_while(|m| &m.key.series == series);
        let x = anchor(&from.shape).x;
        run.clone()
            .find(|m| m.key.x == from.key.x && m.key.occurrence == from.key.occurrence)
            .or_else(|| {
                run.min_by(|a, b| {
                    (anchor(&a.shape).x - x)
                        .abs()
                        .total_cmp(&(anchor(&b.shape).x - x).abs())
                })
            })
    }
}

/// [`MarkIndex::hit`] among `marks`. Targets overlap where marks sit closer
/// than their slop, and marks themselves do where a line runs over the bars or
/// a small bubble lies on a big one: the closest mark (distance to what is
/// drawn of it, 0 inside it) wins, then the one painted later (a line's point
/// over a bar, a small circle over a big one), then the first.
fn topmost<'m>(marks: impl Iterator<Item = &'m Mark>, p: Point<Local>) -> Option<&'m Mark> {
    let rank = |mark: &Mark, d: f32| match mark.shape {
        MarkShape::Vertex(_) => ((d - VERTEX_RADIUS).max(0.0), 0, d),
        MarkShape::Circle { radius, .. } => (d, 1, radius),
        _ => (d, 1, 0.0),
    };
    marks
        .filter_map(|mark| Some((rank(mark, target_distance(&mark.shape, p)?), mark)))
        .min_by(|((a, over_a, size_a), _), ((b, over_b, size_b), _)| {
            a.total_cmp(b)
                .then(over_a.cmp(over_b))
                .then(size_a.total_cmp(size_b))
        })
        .map(|(_, mark)| mark)
}

/// [`MarkIndex::nearest`] among `marks`: the crosshair's column first
/// (horizontal distance), then the closest series in it (vertical distance).
fn nearest<'m>(marks: impl Iterator<Item = &'m Mark>, p: Point<Local>) -> Option<&'m Mark> {
    marks.min_by(|a, b| {
        let (pa, pb) = (anchor(&a.shape), anchor(&b.shape));
        let ka = ((pa.x - p.x).abs(), (pa.y - p.y).abs());
        let kb = ((pb.x - p.x).abs(), (pb.y - p.y).abs());
        ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
    })
}

/// Whether any of `mark` is drawn: a point an axis end cuts off has a place in
/// the model, past the plot's edge, and no ink. A slice is always drawn.
fn drawn(model: &ChartModel, mark: &Mark) -> bool {
    // Rounding leaves a point ON the edge a hair past it.
    const EDGE: f32 = 0.5;
    let reach = match mark.shape {
        MarkShape::Vertex(_) => 0.0,
        MarkShape::Circle { radius, .. } => radius,
        // A bar stops at the plot's edge; a slice has no axes.
        _ => return true,
    };
    contains(model.plot.inset(-(reach + EDGE)), anchor(&mark.shape))
}

/// The marks the pointer can reach ([`drawn`]).
fn reachable(model: &ChartModel) -> impl Iterator<Item = &Mark> {
    model.marks.marks.iter().filter(|m| drawn(model, m))
}

/// The drawn mark under `p`; none past the plot's edge, beyond a target's
/// slop, where a big circle is cut off.
fn hit_at(model: &ChartModel, p: Point<Local>) -> Option<&Mark> {
    let mark = topmost(reachable(model), p)?;
    let within = !matches!(mark.shape, MarkShape::Circle { .. })
        || contains(model.plot.inset(-MIN_TARGET / 2.0), p);
    within.then_some(mark)
}

/// Where a mark sits for snapping and stepping: a bar's or dot's centre, a
/// vertex, a slice's mid-angle at mid-ring.
fn anchor(shape: &MarkShape) -> Point<Local> {
    match *shape {
        MarkShape::Rect(r) => Point::new(
            r.origin.x + r.size.width / 2.0,
            r.origin.y + r.size.height / 2.0,
        ),
        MarkShape::Circle { center, .. } => center,
        MarkShape::Wedge {
            center,
            inner,
            outer,
            start,
            sweep,
        } => {
            let (a, r) = (start + sweep / 2.0, (inner + outer) / 2.0);
            Point::new(center.x + r * a.sin(), center.y - r * a.cos())
        }
        MarkShape::Vertex(p) => p,
    }
}

/// `p`'s distance to `shape` (0 inside it) when `p` lies in its hit target.
fn target_distance(shape: &MarkShape, p: Point<Local>) -> Option<f32> {
    match *shape {
        MarkShape::Rect(r) => {
            let reach = |extent: f32| HIT_SLOP.max((MIN_TARGET - extent) / 2.0);
            let dx = (r.origin.x - p.x)
                .max(p.x - (r.origin.x + r.size.width))
                .max(0.0);
            let dy = (r.origin.y - p.y)
                .max(p.y - (r.origin.y + r.size.height))
                .max(0.0);
            (dx <= reach(r.size.width) && dy <= reach(r.size.height)).then(|| dx.hypot(dy))
        }
        MarkShape::Circle { center, radius } => round_target(center, radius, p),
        MarkShape::Vertex(center) => round_target(center, 0.0, p),
        MarkShape::Wedge {
            center,
            inner,
            outer,
            start,
            sweep,
        } => {
            let (dx, dy) = (p.x - center.x, p.y - center.y);
            let r = dx.hypot(dy);
            if r < (inner - HIT_SLOP).max(0.0) || r > outer + HIT_SLOP {
                return None;
            }
            // Clockwise from 12 o'clock, y down.
            let angle = dx.atan2(-dy).rem_euclid(TAU);
            let into = (angle - start).rem_euclid(TAU);
            (sweep >= TAU || into < sweep).then(|| (inner - r).max(r - outer).max(0.0))
        }
    }
}

/// A dot's (or a vertex's, radius 0) target: its radius plus the slop, at
/// least half the minimum target.
fn round_target(center: Point<Local>, radius: f32, p: Point<Local>) -> Option<f32> {
    let d = (p.x - center.x).hypot(p.y - center.y);
    (d <= (radius + HIT_SLOP).max(MIN_TARGET / 2.0)).then(|| (d - radius).max(0.0))
}

/// Pointer and keyboard events.
pub(crate) fn handle(
    chart: &Chart,
    _ctx: &mut EventCtx<'_>,
    event: &UiEvent<Committed>,
) -> EventResult {
    let Some(model) = chart.model.borrow().clone() else {
        return EventResult::Ignored;
    };
    let state = &chart.interact;
    let local = |pos: Point<Committed>| state.bounds.peek().map(|_| state.bounds.to_local(pos));
    match event {
        UiEvent::MouseMove { pos, .. } => {
            hover(chart, &model, local(*pos).and_then(|p| hover_at(&model, p)));
            EventResult::Ignored
        }
        UiEvent::MouseLeave => {
            hover(chart, &model, None);
            EventResult::Ignored
        }
        UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            ..
        } => {
            let press = local(*pos).and_then(|p| press_at(chart, &model, p));
            let handled = press.is_some();
            *state.pressed.borrow_mut() = press;
            if handled {
                EventResult::Handled
            } else {
                EventResult::Ignored
            }
        }
        UiEvent::MouseUp {
            pos,
            button: MouseButton::Left,
            ..
        } => {
            let Some(press) = state.pressed.borrow_mut().take() else {
                return EventResult::Ignored;
            };
            // A release activates only over what the press went down on.
            if local(*pos)
                .and_then(|p| press_at(chart, &model, p))
                .as_ref()
                == Some(&press)
            {
                match press {
                    Press::Mark(key) => select(chart, key),
                    Press::Legend(series) => toggle(chart, series),
                }
            }
            EventResult::Handled
        }
        UiEvent::KeyDown { key, .. } => keyboard(chart, &model, key),
        _ => EventResult::Ignored,
    }
}

/// The pointer now hovers `mark`: the hover, the tooltip's anchor and (when
/// a mount declared the tooltip) its text follow.
fn hover(chart: &Chart, model: &ChartModel, mark: Option<&Mark>) {
    let key = mark.map(|m| m.key.clone());
    if chart.interact.hovered.set_if_changed(key) {
        describe(chart, model, mark);
    }
}

/// `model` replaced the one the pointer last moved over: the hovered mark's
/// tooltip follows its new value and place, and goes when the mark is gone.
pub(crate) fn follow_data(chart: &Chart, model: &ChartModel) {
    let Some(key) = chart.interact.hovered.peek() else {
        return;
    };
    let mark = (model.state == ChartState::Ready)
        .then(|| reachable(model).find(|m| m.key == key))
        .flatten();
    if mark.is_none() {
        chart.interact.hovered.set_if_changed(None);
    }
    describe(chart, model, mark);
}

/// The tooltip's anchor and text say `mark`.
fn describe(chart: &Chart, model: &ChartModel, mark: Option<&Mark>) {
    let state = &chart.interact;
    state
        .tooltip_anchor
        .set_if_changed(mark.map(|m| shape_box(&m.shape)));
    if let Some(text) = state.tooltip_text.borrow().as_ref() {
        text.set_if_changed(
            mark.map_or_else(String::new, |m| super::ax::point_name(chart, model, m)),
        );
    }
}

/// What the pointer at `p` hovers: inside a line's plot, the crosshair
/// column's closest mark; elsewhere the mark under it.
fn hover_at(model: &ChartModel, p: Point<Local>) -> Option<&Mark> {
    if model.state != ChartState::Ready {
        return None;
    }
    if is_line(model.kind) {
        return contains(model.plot, p)
            .then(|| nearest(reachable(model), p))
            .flatten();
    }
    hit_at(model, p)
}

/// What a primary press at `p` goes down on: a legend entry, else a mark.
fn press_at(chart: &Chart, model: &ChartModel, p: Point<Local>) -> Option<Press> {
    if let Some(entry) = chart
        .interact
        .legend
        .borrow()
        .as_ref()
        .filter(|_| super::legend::shown(model))
        .and_then(|l| l.entries.iter().find(|e| contains(e.rect, p)))
    {
        return Some(Press::Legend(entry.key.clone()));
    }
    if model.state != ChartState::Ready {
        return None;
    }
    hit_at(model, p).map(|m| Press::Mark(m.key.clone()))
}

/// Inclusive containment (a point on a plot's or an entry's edge is in it).
fn contains(r: Rect<Local>, p: Point<Local>) -> bool {
    p.x >= r.origin.x
        && p.x <= r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y <= r.origin.y + r.size.height
}

/// ←/→ walk the points (slices) of the cursor's series, swapped when the
/// chart runs right to left; ↓/↑ walk the series at the same x; Enter
/// selects. The first arrow lands on the first mark. The arrows stop at the
/// ends and stay the chart's there, so an overshoot does not move focus.
fn keyboard(chart: &Chart, model: &ChartModel, key: &Key) -> EventResult {
    follow_selection(chart);
    let dir = match key {
        Key::ArrowRight if model.rtl => StepDir::Prev,
        Key::ArrowRight => StepDir::Next,
        Key::ArrowLeft if model.rtl => StepDir::Next,
        Key::ArrowLeft => StepDir::Prev,
        Key::ArrowDown => StepDir::NextSeries,
        Key::ArrowUp => StepDir::PrevSeries,
        Key::Enter => {
            let Some(focused) = chart.interact.focused.peek() else {
                return EventResult::Ignored;
            };
            if chart.selection.is_none() {
                return EventResult::Ignored;
            }
            select(chart, focused);
            return EventResult::Handled;
        }
        _ => return EventResult::Ignored,
    };
    if model.state != ChartState::Ready || model.marks.marks.is_empty() {
        return EventResult::Ignored;
    }
    let state = &chart.interact;
    let cursor = state
        .focused
        .peek()
        .filter(|k| model.marks.marks.iter().any(|m| &m.key == k));
    let next = match cursor {
        None => model.marks.marks.first().map(|m| m.key.clone()),
        Some(from) => Some(model.marks.step(&from, dir).map_or(from, |m| m.key.clone())),
    };
    state.focused.set_if_changed(next);
    EventResult::Handled
}

/// The keyboard cursor: an app write to `.selection(..)` the chart has not
/// seen yet, else the mark the arrows moved to. `tracked` subscribes the
/// caller (paint) to both, so a selection write repaints the focus ring and
/// republishes the chart's value in the next frame, with no key in between.
fn effective_cursor(chart: &Chart, tracked: bool) -> Option<PointKey> {
    let focused = if tracked {
        chart.interact.focused.get()
    } else {
        chart.interact.focused.peek()
    };
    let Some(selection) = &chart.selection else {
        return focused;
    };
    let current = if tracked {
        selection.get()
    } else {
        selection.peek()
    };
    if current.is_some() && *chart.interact.seen_selection.borrow() != current {
        current
    } else {
        focused
    }
}

/// Settle an app write to `.selection(..)` the chart has not seen yet into
/// the keyboard cursor (before a key moves it).
fn follow_selection(chart: &Chart) {
    let Some(selection) = &chart.selection else {
        return;
    };
    let current = selection.peek();
    let mut seen = chart.interact.seen_selection.borrow_mut();
    if *seen != current {
        seen.clone_from(&current);
        if current.is_some() {
            chart.interact.focused.set_if_changed(current);
        }
    }
}

/// Select `key` (Enter, a click): the selection and the cursor move to it.
fn select(chart: &Chart, key: PointKey) {
    if let Some(selection) = &chart.selection {
        selection.set_if_changed(Some(key.clone()));
        *chart.interact.seen_selection.borrow_mut() = Some(key.clone());
    }
    chart.interact.focused.set_if_changed(Some(key));
}

/// A legend click: hide `series`, or show it again.
fn toggle(chart: &Chart, series: SeriesKey) {
    let hidden = hidden(chart);
    let mut next = hidden.peek();
    if !next.remove(&series) {
        next.insert(series);
    }
    hidden.set(next);
}

/// Hover highlight, crosshair, focus ring and tooltip, over the kind's paint.
pub(crate) fn paint_overlay(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
) {
    if model.state != ChartState::Ready {
        return;
    }
    let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
    let theme = ctx.app_theme_handle();
    let ink = ctx.theme.ink(&theme);
    let find = |key: &Option<PointKey>| {
        key.as_ref()
            .and_then(|k| reachable(model).find(|m| &m.key == k))
    };
    // Tracked reads: a hover, a cursor move or an app selection repaints.
    let hovered = chart.interact.hovered.get();
    let focused = effective_cursor(chart, true);
    let selected = chart.selection.as_ref().and_then(|s| s.get());
    let line = is_line(model.kind);

    // The selection: a solid outline in the ink, hovered or not.
    if let Some(mark) = find(&selected) {
        outline(ctx, bounds, &mark.shape, &Paint::Solid(ink), 2.0);
    }
    // The hover, while the runtime's HOVER bit is up (it drops when the
    // pointer leaves, whatever the last move left in `hovered`).
    if psr.hovered() {
        if let Some(mark) = find(&hovered) {
            if line {
                // The crosshair through the snapped mark's column, in the grid
                // part's ink (else the rule role: a line between things), and
                // the mark as a dot ringed by the surface.
                let at = anchor(&mark.shape);
                let rule = chart.parts.grid.as_ref();
                let stock = openapp_style::defaults::rule(&theme);
                let color = rule.map_or(stock, |r| {
                    r.resolve_color(openapp_style::ThemeColor::Literal(stock), &theme)
                });
                let width = rule.map_or(1.0, |r| r.resolve_thickness(1.0));
                let plot = model.plot;
                let x = bounds.origin.x + at.x;
                ctx.painter.fill_rect(
                    Rect::new(
                        x - width / 2.0,
                        bounds.origin.y + plot.origin.y,
                        width,
                        plot.size.height,
                    ),
                    &Paint::Solid(color),
                );
                let centre =
                    Point::<Committed>::new(bounds.origin.x + at.x, bounds.origin.y + at.y);
                ctx.painter
                    .fill_circle(centre, 6.0, &Paint::Solid(theme.surface));
                ctx.painter.fill_circle(
                    centre,
                    4.0,
                    &Paint::Solid(super::palette::series_color(&theme, mark.slot)),
                );
            } else {
                // The border role: a silhouette that clears 3:1 on its ground.
                outline(
                    ctx,
                    bounds,
                    &mark.shape,
                    &Paint::Solid(openapp_style::defaults::border(&theme)),
                    2.0,
                );
            }
        }
    }
    // The keyboard cursor: the stock focus ring around its mark, shown only
    // under keyboard focus (focus-visible). Before the first arrow there is no
    // cursor mark, so the ring falls back to just inside the whole chart
    // (CalendarView's idiom): focus is always visible.
    let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, &theme);
    if ring.is_visible() {
        match find(&focused) {
            Some(mark) => {
                let r = shape_box(&mark.shape);
                let target = Rect::<Committed>::new(
                    bounds.origin.x + r.origin.x,
                    bounds.origin.y + r.origin.y,
                    r.size.width,
                    r.size.height,
                );
                openapp_widget::paint_outline_ring(ctx, target, theme.radius.sm, ring);
            }
            None => openapp_widget::paint_outline_ring(ctx, bounds, theme.radius.md, ring.inside()),
        }
    }
}

/// Kinds that hover by the crosshair column.
fn is_line(kind: ChartKind) -> bool {
    matches!(
        kind,
        ChartKind::Line { .. } | ChartKind::Sparkline { bars: false }
    )
}

/// A mark's box, widget-local (a vertex's box is its minimum hit target).
fn shape_box(shape: &MarkShape) -> Rect<Local> {
    match *shape {
        MarkShape::Rect(r) => r,
        MarkShape::Circle { center, radius } => Rect::new(
            center.x - radius,
            center.y - radius,
            radius * 2.0,
            radius * 2.0,
        ),
        MarkShape::Vertex(p) => {
            let half = MIN_TARGET / 2.0;
            Rect::new(p.x - half, p.y - half, MIN_TARGET, MIN_TARGET)
        }
        MarkShape::Wedge { center, .. } => {
            // The slice's own points: the centre (or the hole's rim) and the
            // outer arc, sampled.
            let pts = wedge_outline(shape);
            let (mut l, mut t, mut r, mut b) = (center.x, center.y, center.x, center.y);
            for p in pts {
                l = l.min(p.x);
                t = t.min(p.y);
                r = r.max(p.x);
                b = b.max(p.y);
            }
            Rect::new(l, t, r - l, b - t)
        }
    }
}

/// A wedge's outline: the outer arc clockwise, then the inner arc (or the
/// centre) back; sampled every few degrees.
fn wedge_outline(shape: &MarkShape) -> Vec<Point<Local>> {
    let MarkShape::Wedge {
        center,
        inner,
        outer,
        start,
        sweep,
    } = *shape
    else {
        return Vec::new();
    };
    let steps = ((sweep.abs() / (TAU / 90.0)).ceil() as usize).max(1);
    let at = |angle: f32, radius: f32| {
        Point::new(
            center.x + radius * angle.sin(),
            center.y - radius * angle.cos(),
        )
    };
    let mut points: Vec<Point<Local>> = (0..=steps)
        .map(|i| at(start + sweep * i as f32 / steps as f32, outer))
        .collect();
    if inner > 0.0 {
        points.extend(
            (0..=steps)
                .rev()
                .map(|i| at(start + sweep * i as f32 / steps as f32, inner)),
        );
    } else {
        points.push(center);
    }
    points
}

/// Stroke `shape`'s outline (offset into the widget's committed frame).
fn outline(
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
    shape: &MarkShape,
    paint: &Paint,
    width: f32,
) {
    let stroke = Stroke::default().with_width(width);
    let shift = |r: Rect<Local>| {
        Rect::<Committed>::new(
            bounds.origin.x + r.origin.x,
            bounds.origin.y + r.origin.y,
            r.size.width,
            r.size.height,
        )
    };
    match *shape {
        MarkShape::Rect(r) => ctx.painter.stroke_rect(shift(r), paint, &stroke),
        MarkShape::Circle { radius, .. } => {
            ctx.painter
                .stroke_rrect(shift(shape_box(shape)), radius, paint, &stroke)
        }
        MarkShape::Vertex(p) => {
            // A ring around the vertex, the size of the line's hover dot ring.
            let ring = Rect::new(p.x - 5.0, p.y - 5.0, 10.0, 10.0);
            ctx.painter
                .stroke_rrect(shift(ring), ring.size.width / 2.0, paint, &stroke);
        }
        MarkShape::Wedge { .. } => {
            let points = wedge_outline(shape);
            let Some(first) = points.first() else { return };
            let at = |p: &Point<Local>| {
                openapp_geo::space::Point::<Committed>::new(
                    bounds.origin.x + p.x,
                    bounds.origin.y + p.y,
                )
            };
            let path = points
                .iter()
                .skip(1)
                .fold(PathBuilder::new().move_to(at(first)), |b, p| {
                    b.line_to(at(p))
                })
                .close()
                .build();
            ctx.painter.stroke_path(&path, paint, &stroke);
        }
    }
}

/// The chart's ONE geometry handle (committed → local for events, hit-testing
/// and AX bounds). `Widget::geometry` mounts it; it lives in
/// `InteractState`.
pub(crate) fn geometry_bounds(chart: &Chart) -> &GeometryBounds {
    &chart.interact.bounds
}

/// Mount-time declarations (the tooltip text / anchor / style signals).
pub(crate) fn mount(chart: &Chart, mount: &MountCtx<'_>) {
    // An empty text shows no bubble; hover fills it with the hovered mark's
    // name (the AX item's own words) and hangs the bubble under the mark.
    let text = Signal::new(String::new());
    *chart.interact.tooltip_text.borrow_mut() = Some(text.clone());
    let mut tooltip = TooltipDecl::new(text).anchor(chart.interact.tooltip_anchor.read_only());
    if let Some(style) = chart.parts.tooltip.clone() {
        tooltip = tooltip.style(style);
    }
    mount.declare_tooltip(tooltip);
}

/// The chart takes keyboard focus.
pub(crate) fn is_focusable(_chart: &Chart) -> bool {
    true
}

/// A cancelled pointer gesture drops a pending press on a mark / legend entry.
pub(crate) fn cancel(chart: &Chart) {
    chart.interact.pressed.borrow_mut().take();
}

/// The series turned off: the app's `.hidden(..)` signal, else a chart-owned
/// one, so a legend click works with no `.hidden(..)` bound (no inert control).
/// `data::series_info` reads THIS.
pub(crate) fn hidden(chart: &Chart) -> openapp_signals::SignalBinding<HiddenSeries> {
    chart
        .hidden
        .clone()
        .unwrap_or_else(|| chart.interact.own_hidden.clone())
}

/// The keyboard cursor's mark (what the arrows moved to), untracked: the AX
/// node speaks it as the chart's value, so an arrow step is announced.
pub(crate) fn cursor(chart: &Chart) -> Option<PointKey> {
    effective_cursor(chart, false)
}

impl Chart {
    /// Two-way selection: Enter or a click on a mark writes the mark's key;
    /// an app write moves the keyboard cursor onto it in the next frame (the
    /// focus ring and the chart's accessible value follow it).
    pub fn selection(
        mut self,
        selection: impl Into<openapp_signals::SignalBinding<Option<PointKey>>>,
    ) -> Self {
        let selection = selection.into();

        self.selection = Some(selection);
        self
    }
}

/// Test-support doors: a chart over a hand-built [`ChartModel`].
#[cfg(any(test, feature = "__test-support"))]
impl Chart {
    /// A chart showing `model`, laid out at committed `bounds`.
    #[doc(hidden)]
    pub fn from_model_for_test(model: ChartModel, bounds: Rect<Committed>) -> Self {
        let chart = Chart::with_kind(model.kind, super::model::ChartSource::new(Vec::new));
        chart
            .interact
            .bounds
            .bind(Signal::new(Some(bounds)).read_only());
        chart.set_model_for_test(model);
        chart
    }

    /// Replace the shown model (a rebuild), without a tween.
    #[doc(hidden)]
    pub fn set_model_for_test(&self, model: ChartModel) {
        let model = Rc::new(model);
        *self.model.borrow_mut() = Some(Rc::clone(&model));
        super::tween::settle(self, &model);
    }

    /// Deliver `event` to the chart's event hook.
    #[doc(hidden)]
    pub fn dispatch_for_test(&self, event: &UiEvent<Committed>) -> EventResult {
        let scope = openapp_signals::SignalScope::new();
        let mut interception = openapp_widget::InterceptionStack::default();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
        handle(self, &mut ctx, event)
    }

    /// The hovered mark.
    #[doc(hidden)]
    pub fn hovered_for_test(&self) -> Option<PointKey> {
        self.interact.hovered.peek()
    }

    /// The keyboard cursor.
    #[doc(hidden)]
    pub fn focused_for_test(&self) -> Option<PointKey> {
        cursor(self)
    }

    /// The mark the tooltip speaks for.
    #[doc(hidden)]
    pub fn tooltip_for_test(&self) -> Option<PointKey> {
        self.interact.hovered.get()
    }

    /// The text the mounted chart's tooltip shows (empty: no bubble).
    #[doc(hidden)]
    pub fn tooltip_text_for_test(&self) -> String {
        self.interact
            .tooltip_text
            .borrow()
            .as_ref()
            .map_or_else(String::new, Signal::peek)
    }

    /// The box the tooltip hangs under (node-local).
    #[doc(hidden)]
    pub fn tooltip_anchor_for_test(&self) -> Option<Rect<Local>> {
        self.interact.tooltip_anchor.peek()
    }

    /// The hidden-series set the chart reads.
    #[doc(hidden)]
    pub fn hidden_for_test(&self) -> HiddenSeries {
        hidden(self).peek()
    }
}
