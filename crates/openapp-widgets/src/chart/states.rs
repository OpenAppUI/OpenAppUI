//! The empty, loading and error states (catalog text).
//!
//! A state replaces the plot: its catalog message (the `chart-state-*`
//! keys) centred in the chart in the muted ink; an error adds the app's own
//! message on a second line.

use openapp_geo::space::{Local, Rect};
use openapp_geo::Alignment;
use openapp_paint::{ParagraphPlacement, TextBox};
use openapp_signals::ReadSignal;
use openapp_widget::LocalPaintCtx;

use super::model::ChartState;
use super::Chart;
use crate::bundled_i18n::tr;

impl Chart {
    /// The app's data state: [`ChartState::Loading`] or
    /// [`ChartState::Error`] paint their catalog text instead of the plot.
    /// Without it (or at [`ChartState::Ready`]) a source with no points paints
    /// the empty state.
    pub fn state(mut self, state: impl Into<ReadSignal<ChartState>>) -> Self {
        self.state = Some(state.into());
        self
    }
}

/// Paint a non-`Ready` state over the chart's bounds.
pub(crate) fn paint(
    chart: &Chart,
    state: &ChartState,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    let (message, detail): (String, Option<&str>) = match state {
        ChartState::Ready => return,
        ChartState::Empty => (tr!("chart-state-empty").into_owned(), None),
        ChartState::Loading => (tr!("chart-state-loading").into_owned(), None),
        ChartState::Error(detail) => (tr!("chart-state-error").into_owned(), Some(detail.as_ref())),
    };
    let theme = ctx.app_theme();
    // The message reads in the chart's label ink: the label part's colour, else the muted ink.
    let muted = openapp_style::defaults::muted_ink(theme, openapp_style::GroundRole::Surface);
    let ink = chart
        .parts
        .label
        .as_ref()
        .map_or_else(|| muted.resolve(theme), |l| l.resolve_color(muted, theme));
    let face = crate::typography::font_size(ctx.theme, ctx.theme.type_scale.body, None);
    let small = crate::typography::font_size(ctx.theme, ctx.theme.type_scale.caption, None);
    let lines: Vec<(String, f32)> = std::iter::once((message, face))
        .chain(detail.map(|d| (d.to_owned(), small)))
        .collect();
    let paragraphs: Vec<_> = lines
        .iter()
        .map(|(text, size)| {
            crate::typography::paragraph(ctx.theme, ctx.direction, text, *size, ink)
        })
        .collect();
    let sizes: Vec<_> = paragraphs
        .iter()
        .map(openapp_paint::Paragraph::intrinsic_size)
        .collect();
    let gap = ctx.theme.spacing.xs;
    let total: f32 = sizes.iter().map(|s| s.height).sum::<f32>() + gap * (sizes.len() as f32 - 1.0);
    // The lines stack as one block centred in the chart; each line is placed
    // in its band by the one helper.
    let mut top = bounds.origin.y + (bounds.size.height - total) * 0.5;
    for (p, s) in paragraphs.iter().zip(&sizes) {
        let band = Rect::<Local>::new(bounds.origin.x, top, bounds.size.width, s.height);
        let origin = p.origin_in(band, TextBox::CapBand, Alignment::Center);
        ctx.painter.draw_paragraph(&p.recorded(), origin);
        top += s.height + gap;
    }
}
