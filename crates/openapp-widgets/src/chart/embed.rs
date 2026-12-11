//! Charts inside documents: `ChartRenderer`, the
//! `TypedDocEmbedRenderer<Chart>` (payload = the `Chart` itself; insert one
//! with `handle.insert_chart(line_chart(data))`, which converts the typed
//! front to the `Chart`). `measure` = the chart's declared height, else a
//! default aspect of the wrap width; `paint` = the widget's
//! `widget::model_for` + `widget::paint_ink` (the same ink path as the widget).
//!
//! Registration has ONE door, `seed_builtin`: RichDocArea seeds its renderer
//! registry with it, and the PDF export seeds the registry it is handed, both
//! UNDER the app's own registrations (an app `embed_renderer_for::<Chart>`
//! still wins). An inserted chart therefore never paints the empty fallback.

use openapp_geo::space::{Local, Rect};
use openapp_geo::LayoutDirection;
use openapp_text::{EmbedRendererRegistry, TypedDocEmbedRenderer};
use openapp_widget::LocalPaintCtx;

use super::widget::{height_for_width, model_for, paint_ink};
use super::Chart;

/// The document renderer for a [`Chart`] embed: `handle.insert_chart(chart)`
/// puts a chart into a RichDocArea, and the document and its PDF export paint
/// it through the same ink path as the widget. Static: no hover, focus or
/// tooltip inside a document. RichDocArea and the PDF export already carry
/// it; register your own `TypedDocEmbedRenderer<Chart>` to replace it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChartRenderer;

impl TypedDocEmbedRenderer<Chart> for ChartRenderer {
    /// The chart's height at the document width: its declared height, else
    /// its default aspect (the widget's own sizing rule).
    fn measure(&self, chart: &Chart, wrap_width: f32) -> f32 {
        height_for_width(chart, wrap_width)
    }

    /// Build the chart at the row's size and paint its static ink.
    fn paint(&self, chart: &Chart, ctx: &mut LocalPaintCtx<'_, '_>, bounds: Rect<Local>) {
        let rtl = ctx.direction == LayoutDirection::Rtl;
        let model = model_for(chart, bounds, ctx.theme, rtl);
        paint_ink(chart, &model, ctx, bounds);
    }
}

/// THE seeding door: give `registry` the built-in chart renderer UNDER any
/// renderer the app already registered for `Chart` (an app's
/// `embed_renderer_for::<Chart>` wins). RichDocArea seeds its registry with it
/// at construction; the PDF export seeds a copy of the registry it is handed.
pub(crate) fn seed_builtin(registry: &mut EmbedRendererRegistry) {
    registry.insert_if_absent::<Chart>(ChartRenderer);
}
