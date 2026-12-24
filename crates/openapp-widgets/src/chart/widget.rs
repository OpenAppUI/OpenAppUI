//! `Renderable` / `Widget` / `Sizable` for [`super::Chart`]: the
//! rebuild pipeline and the dispatch to every chart file's hooks.
//!
//! Pipeline (frozen order): points = `source()`; series = `data::series_info`;
//! area = `legend::plot_area` (C); model = `cartesian::build` (A) |
//! `pie::build` / `scatter::build` (B); paint = `states::paint` for a
//! non-Ready state, else the kind's `paint`, then `legend::paint` and
//! `interact::paint_overlay` (C). Events go to `interact::handle` (C);
//! accessibility to `ax::node` / `ax::items` / `ax::grids` (D).
//!
//! Every INK hook (`cartesian::paint` / `paint_axes`, `pie::paint`,
//! `scatter::paint`, `states::paint`, `legend::paint`) takes
//! `(&mut LocalPaintCtx, Rect<Local>)`, so the widget, the RichDocArea embed and
//! the PDF export share one ink path; this file enters them through
//! `PaintCtx::with_local_ctx`. Only `interact::paint_overlay` (hover, focus,
//! tooltip) stays on `PaintCtx`: an embedded chart is static.
//!
//! The interaction hooks the `Widget` impl calls: `geometry()` mounts
//! `interact::geometry_bounds`; `mount()` calls `interact::mount`;
//! `is_focusable()` → `interact::is_focusable`; `cancel_pointer_gesture()` →
//! `interact::cancel`; paint hands the KIND paint `tween::displayed(..)`;
//! `series_info` reads `interact::hidden(chart).get()`. Arrow keys swap on
//! `model.rtl` (one source with the mirrored axes), not the context's direction.
//!
//! The model is (re)built in `paint` (`model_for`): the source's signal reads,
//! the `hidden` / `.state(..)` reads and the format locale's read subscribe the
//! PAINT, so a write to any of them repaints and rebuilds — the one-state
//! channel. `tween::retarget` runs right after a rebuild, in the same paint and
//! before `tween::displayed` (the rebuild lives where its reads subscribe);
//! it tweens only a data change. A rebuild only happens when
//! an input changed (`cartesian::BuildKey`).
//! Series slots stay stable across rebuilds through the chart's append-only
//! key registry, so a series filtered out of the data does not repaint the others.

use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_style::ComputedStyle;
use openapp_widget::{EventCtx, EventResult, LocalPaintCtx, PaintCtx, Renderable, UiEvent, Widget};

use super::cartesian::{self, BuildKey};
use super::model::{ChartKind, ChartModel, ChartState};
use super::{ax, data, interact, legend, pie, scatter, states, tween, Chart};

/// A chart's default aspect (width : height) where its parent leaves its height open.
const ASPECT: f32 = 16.0 / 9.0;
/// A chart's size when nothing constrains it.
const DEFAULT: Size = Size {
    width: 320.0,
    height: 180.0,
};
/// A sparkline's height (an inline strip) and its width when unconstrained.
const SPARKLINE: Size = Size {
    width: 96.0,
    height: 24.0,
};

/// The rebuild pipeline as one call (the document embed and PDF use it too):
/// source → series (via `interact::hidden`) → legend reserve → the kind's build,
/// for `area` under `cascade` / `rtl`. Cached: an unchanged input set returns
/// the last model.
pub(crate) fn model_for(
    chart: &Chart,
    area: Rect<Local>,
    cascade: &ComputedStyle,
    rtl: bool,
) -> Rc<ChartModel> {
    let mut points = data::numbered(chart.source.read());
    super::ticks::off_log_axes(&mut points, chart);
    let hidden = interact::hidden(chart).get();
    let state = chart
        .state
        .as_ref()
        .map(|s| s.get())
        .filter(|s| *s != ChartState::Ready);
    let mut series = data::series_info(&points, &hidden);
    chart.cartesian.stabilize_slots(&mut series);
    let key = BuildKey {
        points,
        series,
        area,
        rtl,
        state,
        cascade: cascade.clone(),
        faces: (
            cartesian::label_face(chart, cascade),
            cartesian::title_face(cascade),
        ),
        locale: format!("{:?}", super::ticks::locale(chart)),
    };
    if let Some(model) = chart.model.borrow().as_ref()
        && chart.cartesian.built.borrow().as_ref() == Some(&key)
    {
        return Rc::clone(model);
    }
    // The title opens the chart; the legend reserves its band below it.
    let (title_band, below_title) = cartesian::title_reserve(chart, key.area, cascade);
    let plot_area = legend::plot_area(chart, &key.series, below_title, cascade, rtl);
    let model = if let Some(state) = &key.state {
        cartesian::blank(chart.kind, state.clone(), &key.series, plot_area, rtl)
    } else if key.points.iter().all(|p| p.y.is_none()) {
        cartesian::blank(chart.kind, ChartState::Empty, &key.series, plot_area, rtl)
    } else {
        match chart.kind {
            ChartKind::Pie { .. } => {
                pie::build(chart, &key.points, &key.series, plot_area, cascade, rtl)
            }
            ChartKind::Scatter { .. } => {
                scatter::build(chart, &key.points, &key.series, plot_area, cascade, rtl)
            }
            _ => cartesian::build(chart, &key.points, &key.series, plot_area, cascade, rtl),
        }
    };
    let model = Rc::new(model);
    *chart.model.borrow_mut() = Some(Rc::clone(&model));
    *chart.cartesian.built.borrow_mut() = Some(key);
    chart
        .cartesian
        .generation
        .set(chart.cartesian.generation.get().wrapping_add(1));
    chart.cartesian.title_band.set(title_band);
    model
}

/// The static ink of a built model (state or kind paint, then the legend), on a
/// local context: the widget's paint, the RDA embed and the PDF export all draw
/// through this.
pub(crate) fn paint_ink(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    paint_ink_shown(chart, model, model, ctx, bounds);
}

/// [`paint_ink`] with the KIND paint drawing `shown` (the tween's frame) while
/// the state and the legend read the target `model`.
fn paint_ink_shown(
    chart: &Chart,
    model: &ChartModel,
    shown: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    cartesian::paint_title(chart, model, ctx, bounds);
    if model.state != ChartState::Ready {
        states::paint(chart, &model.state, ctx, bounds);
        // Nothing left to show because it is hidden: the legend brings it back.
        if legend::shown(model) {
            legend::paint(chart, model, ctx, bounds);
        }
        return;
    }
    match chart.kind {
        ChartKind::Pie { .. } => pie::paint(chart, shown, ctx, bounds),
        ChartKind::Scatter { .. } => scatter::paint(chart, shown, ctx, bounds),
        _ => cartesian::paint(chart, shown, ctx, bounds),
    }
    legend::paint(chart, model, ctx, bounds);
}

/// The chart's height at `width` — the size door's answer for a document row
/// (the document embed): a declared length height wins, else the default aspect (a
/// sparkline: its strip height).
pub(crate) fn height_for_width(chart: &Chart, width: f32) -> f32 {
    measure(chart.kind, Some(width), declared_height(chart)).height
}

/// The chart's declared `.height(..)` when it is a length.
fn declared_height(chart: &Chart) -> Option<f32> {
    // `Dimension` is growable and matched only at home (api-h2): `px`.
    openapp_widget::Sizable::sizing(chart)
        .height
        .and_then(|h| h.px())
}

/// The size door's one formula: a chart fills the width its parent gives it
/// at its 16:9 aspect (a given height wins; given only a height, the width
/// follows the aspect), 320 × 180 unconstrained; a sparkline is a 24 px strip
/// filling its width (96 px unconstrained).
fn measure(kind: ChartKind, width: Option<f32>, height: Option<f32>) -> Size {
    let width = width.filter(|w| w.is_finite() && *w > 0.0);
    let height = height.filter(|h| h.is_finite() && *h > 0.0);
    if matches!(kind, ChartKind::Sparkline { .. }) {
        return Size {
            width: width.unwrap_or(SPARKLINE.width),
            height: height.unwrap_or(SPARKLINE.height),
        };
    }
    match (width, height) {
        (Some(w), Some(h)) => Size {
            width: w,
            height: h,
        },
        (Some(w), None) => Size {
            width: w,
            height: w / ASPECT,
        },
        (None, Some(h)) => Size {
            width: h * ASPECT,
            height: h,
        },
        (None, None) => DEFAULT,
    }
}

impl Chart {
    /// The last built model (before the first paint, none).
    fn last_model(&self) -> Option<Rc<ChartModel>> {
        self.model.borrow().clone()
    }
}

impl Renderable for Chart {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let local = Rect::<Local>::new(0.0, 0.0, bounds.size.width, bounds.size.height);
        let before = self.cartesian.generation.get();
        let model = model_for(self, local, &ctx.theme, ctx.direction.is_rtl());
        if self.cartesian.generation.get() != before {
            tween::retarget(self, &model, &ctx.theme.motion);
            interact::follow_data(self, &model);
        }
        let shown = tween::displayed(self, &model);
        let geometry = interact::geometry_bounds(self);
        let ink = |l: &mut LocalPaintCtx<'_, '_>| paint_ink_shown(self, &model, &shown, l, local);
        if geometry.is_bound() {
            ctx.with_local_ctx(geometry, ink);
        } else {
            ctx.with_detached_local_ctx(ink);
        }
        if model.state == ChartState::Ready {
            interact::paint_overlay(self, &model, ctx, bounds);
        }
    }
}

impl openapp_widget::Sizable for Chart {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_label`,
/// `accessibility_role`, `accessibility_hidden`) fold onto the chart's node:
/// a declared name replaces the title or the summary.
impl openapp_widget::Accessible for Chart {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Chart {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        interact::handle(self, ctx, event)
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        interact::mount(self, mount);
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(
            interact::geometry_bounds(self),
        ))
    }

    fn cancel_pointer_gesture(&self) {
        interact::cancel(self);
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}

    fn type_name(&self) -> &'static str {
        "Chart"
    }

    fn is_focusable(&self) -> bool {
        interact::is_focusable(self)
    }

    /// **The size door** (the module's `measure` function).
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let kind = self.kind;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            openapp_widget::Measured::new(measure(kind, input.width, input.height))
        }))
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.last_model().map(|m| ax::node(self, &m))
    }

    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        self.last_model().and_then(|m| ax::items(self, &m))
    }

    fn accessibility_grids(&self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        self.last_model()
            .map(|m| ax::grids(self, &m))
            .unwrap_or_default()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Chart {
    /// The last model the chart built (its paint builds it); `None` before
    /// the first paint (test-support).
    #[doc(hidden)]
    pub fn model_for_test(&self) -> Option<Rc<ChartModel>> {
        self.last_model()
    }
}
