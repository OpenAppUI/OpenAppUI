//! The legend: placement, the space it reserves, its paint and the
//! series toggle that writes `.hidden(..)` (survivors keep their colour).

use std::rc::Rc;

use openapp_geo::space::{Local, Rect};
use openapp_style::ComputedStyle;
use openapp_widget::{InkSurfaceStyle, LocalPaintCtx};

use super::model::{
    ChartKind, ChartModel, ChartState, HiddenSeries, LegendPlacement, SeriesInfo, SeriesKey,
};
use super::Chart;

/// One legend entry: a swatch in its series' palette slot and its label.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LegendEntry {
    /// The series it toggles.
    pub(crate) key: SeriesKey,
    /// Its label.
    pub(crate) label: Rc<str>,
    /// Its palette slot (the series', never its position in the legend).
    pub(crate) slot: usize,
    /// Hidden: still listed (so it can come back), drawn struck.
    pub(crate) hidden: bool,
    /// The whole entry — the click target — widget-local.
    pub(crate) rect: Rect<Local>,
    /// The swatch, widget-local.
    pub(crate) swatch: Rect<Local>,
}

/// The legend as laid out with the model: the one geometry paint draws and
/// the click hit-tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LegendLayout {
    /// The entries in series order.
    pub(crate) entries: Vec<LegendEntry>,
    /// The label size the entries were measured at.
    pub(crate) font_size: f32,
    /// What the legend leaves the chart, widget-local.
    pub(crate) rest: Rect<Local>,
}

/// Where the legend goes for `series`: `Auto` shows one only for more than
/// one series, at the top; a sparkline never has one.
fn resolved(kind: ChartKind, placement: LegendPlacement, series: usize) -> Option<LegendPlacement> {
    match placement {
        _ if matches!(kind, ChartKind::Sparkline { .. }) => None,
        LegendPlacement::Hidden => None,
        // A pie's colours are its categories, labelled on the slices: its
        // series (rings) take no automatic legend of series colours.
        LegendPlacement::Auto if matches!(kind, ChartKind::Pie { .. }) => None,
        LegendPlacement::Auto if series > 1 => Some(LegendPlacement::Top),
        LegendPlacement::Auto => None,
        other => Some(other),
    }
}

/// The legend's label size: the part's, else the cascade's `small` step.
fn font_size(chart: &Chart, cascade: &ComputedStyle) -> f32 {
    let explicit = chart
        .parts
        .legend
        .as_ref()
        .and_then(|part| part.font_size.as_ref())
        .map(|size| size.get());
    crate::typography::font_size(cascade, cascade.type_scale.small, explicit)
}

/// Whether the legend of `model` is drawn: with the marks, and where there are
/// none because a series is hidden (its entry is what brings it back). A
/// loading or failed chart draws its state alone.
pub(crate) fn shown(model: &ChartModel) -> bool {
    match model.state {
        ChartState::Ready => true,
        ChartState::Empty => model.series.iter().any(|s| s.hidden),
        _ => false,
    }
}

/// Whether `key` is drawn on a secondary value axis (a line or vertical bar
/// chart's `.secondary_axis`).
pub(crate) fn on_secondary(chart: &Chart, key: &SeriesKey) -> bool {
    matches!(
        chart.kind,
        ChartKind::Line { .. }
            | ChartKind::Bar {
                horizontal: false,
                ..
            }
    ) && chart.options.secondary.contains(key)
}

/// `series` named as on the secondary axis (legend and data table).
pub(crate) fn secondary_label(series: &str) -> String {
    let series: String = series.into();
    crate::bundled_i18n::tr!("chart-legend-secondary", series = series).into_owned()
}

/// `area` minus the space the legend takes (all of `area` when there is none).
/// Lays the legend out and keeps the layout on the chart for paint and clicks.
pub(crate) fn plot_area(
    chart: &Chart,
    series: &[SeriesInfo],
    area: Rect<Local>,
    cascade: &ComputedStyle,
    rtl: bool,
) -> Rect<Local> {
    let Some(placement) = resolved(chart.kind, chart.options.legend, series.len()) else {
        *chart.interact.legend.borrow_mut() = None;
        return area;
    };
    let size = font_size(chart, cascade);
    let spacing = &cascade.spacing;
    // A series on the secondary axis says so (a guardrail of the second scale).
    let labels: Vec<Rc<str>> = series
        .iter()
        .map(|s| {
            if on_secondary(chart, &s.key) {
                secondary_label(&s.label).into()
            } else {
                s.label.clone()
            }
        })
        .collect();
    // An entry: swatch, gap, label. Entries sit `md` apart; the band keeps
    // `md` between itself and the plot.
    let measured: Vec<(f32, f32)> = labels
        .iter()
        .map(|label| {
            let label = crate::typography::label_size(cascade, label, size);
            // An entry as wide as the chart is the most a row holds; paint cuts
            // the label there.
            (
                (size + spacing.sm + label.width).min(area.size.width),
                label.height.max(size),
            )
        })
        .collect();
    let row = measured.iter().map(|m| m.1).fold(size, f32::max);
    let (left, top, width, height) = (
        area.origin.x,
        area.origin.y,
        area.size.width,
        area.size.height,
    );
    let mut rects: Vec<Rect<Local>> = Vec::with_capacity(series.len());
    let plot = match placement {
        LegendPlacement::Top | LegendPlacement::Bottom => {
            // Rows from the leading edge, wrapping at the area's width.
            let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
            let mut used = 0.0_f32;
            for (i, (w, _)) in measured.iter().enumerate() {
                let need = if used == 0.0 {
                    *w
                } else {
                    used + spacing.md + w
                };
                if need > width && used > 0.0 {
                    lines.push(vec![i]);
                    used = *w;
                } else {
                    lines.last_mut().expect("a line").push(i);
                    used = need;
                }
            }
            let band = lines.len() as f32 * row + (lines.len() - 1) as f32 * spacing.sm;
            let band_top = if placement == LegendPlacement::Top {
                top
            } else {
                top + height - band
            };
            for (n, line) in lines.iter().enumerate() {
                let y = band_top + n as f32 * (row + spacing.sm);
                let mut x = 0.0;
                for &i in line {
                    let w = measured[i].0;
                    let at = if rtl { left + width - x - w } else { left + x };
                    rects.push(Rect::new(at, y, w, row));
                    x += w + spacing.md;
                }
            }
            let taken = (band + spacing.md).min(height);
            if placement == LegendPlacement::Top {
                Rect::new(left, top + taken, width, height - taken)
            } else {
                Rect::new(left, top, width, height - taken)
            }
        }
        _ => {
            // A column at the leading or trailing edge.
            let column = measured
                .iter()
                .map(|m| m.0)
                .fold(0.0, f32::max)
                .min(width / 3.0);
            let on_left = matches!(
                (placement, rtl),
                (LegendPlacement::Leading, false) | (LegendPlacement::Trailing, true)
            );
            let x = if on_left { left } else { left + width - column };
            for (i, _) in measured.iter().enumerate() {
                rects.push(Rect::new(
                    x,
                    top + i as f32 * (row + spacing.sm),
                    column,
                    row,
                ));
            }
            let taken = (column + spacing.md).min(width);
            if on_left {
                Rect::new(left + taken, top, width - taken, height)
            } else {
                Rect::new(left, top, width - taken, height)
            }
        }
    };
    let entries = series
        .iter()
        .zip(labels)
        .zip(rects)
        .map(|((s, label), rect)| {
            let swatch_x = if rtl {
                rect.origin.x + rect.size.width - size
            } else {
                rect.origin.x
            };
            LegendEntry {
                key: s.key.clone(),
                label,
                slot: s.slot,
                hidden: s.hidden,
                rect,
                swatch: Rect::new(
                    swatch_x,
                    rect.origin.y + (rect.size.height - size) / 2.0,
                    size,
                    size,
                ),
            }
        })
        .collect();
    *chart.interact.legend.borrow_mut() = Some(Rc::new(LegendLayout {
        entries,
        font_size: size,
        rest: plot,
    }));
    plot
}

/// Paint the legend (static: also used by the RichDocArea embed and PDF; the
/// interactive toggle lives in `interact`).
pub(crate) fn paint(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    _bounds: Rect<Local>,
) {
    let Some(layout) = chart.interact.legend.borrow().clone() else {
        return;
    };
    if layout.entries.is_empty() {
        return;
    }
    let part = chart.parts.legend.as_ref();
    let theme = ctx.app_theme().clone();
    let cascade = ctx.theme;
    // The part's surface sits behind the whole band, padded out by its own padding.
    if let Some(part) = part {
        let band = layout
            .entries
            .iter()
            .skip(1)
            .fold(layout.entries[0].rect, |a, e| union(a, e.rect));
        let pad = part
            .surface
            .resolve_padding(openapp_geo::Insets::ZERO, &cascade.spacing);
        let band = Rect::new(
            band.origin.x - pad.left,
            band.origin.y - pad.top,
            band.size.width + pad.left + pad.right,
            band.size.height + pad.top + pad.bottom,
        );
        let radius = part.surface.resolve_corner_radius(0.0, &cascade.radius);
        let fill = local_paint(
            part.surface
                .resolve_background(openapp_paint::Paint::TRANSPARENT, &theme),
        );
        ctx.painter.fill_rrect(band, radius, &fill);
        let border = part.surface.resolve_border(openapp_style::Border::NONE);
        if border.width > 0.0 {
            let color = border.color.resolve(&theme);
            ctx.painter.stroke_rrect(
                band,
                radius,
                &openapp_paint::Paint::Solid(color),
                &openapp_paint::Stroke::default().with_width(border.width),
            );
        }
    }
    let ink = part
        .and_then(|p| p.color.as_ref())
        .map_or_else(|| cascade.ink(&theme), |c| c.get().resolve(&theme));
    let dimmed = openapp_style::defaults::disabled_opacity(&theme);
    let radius = (layout.font_size / 4.0).min(theme.radius.sm);
    for entry in &layout.entries {
        let color = super::palette::series_color(&theme, entry.slot);
        // The label sits `sm` past the swatch on the reading side (the gap
        // plot_area measured into the entry).
        let gap = cascade.spacing.sm;
        let label_box = if model.rtl {
            Rect::new(
                entry.rect.origin.x,
                entry.rect.origin.y,
                (entry.swatch.origin.x - gap - entry.rect.origin.x).max(0.0),
                entry.rect.size.height,
            )
        } else {
            let x = entry.swatch.origin.x + entry.swatch.size.width + gap;
            Rect::new(
                x,
                entry.rect.origin.y,
                (entry.rect.origin.x + entry.rect.size.width - x).max(0.0),
                entry.rect.size.height,
            )
        };
        let paragraph = crate::typography::fitted_paragraph(
            cascade,
            ctx.direction,
            &entry.label,
            layout.font_size,
            ink,
            label_box.size.width,
        );
        let align = if model.rtl {
            openapp_geo::Alignment::CenterRight
        } else {
            openapp_geo::Alignment::CenterLeft
        };
        let origin = openapp_paint::ParagraphPlacement::origin_in(
            &*paragraph,
            label_box,
            openapp_paint::TextBox::Advance,
            align,
        );
        if entry.hidden {
            // A hidden series stays listed (a click brings it back): a hollow
            // swatch in its own colour and a dimmed label.
            ctx.painter.stroke_rrect(
                entry.swatch,
                radius,
                &openapp_paint::Paint::Solid(color),
                &openapp_paint::Stroke::default().with_width(1.5),
            );
            ctx.painter.push_layer(dimmed);
            ctx.painter.draw_paragraph(
                &openapp_paint::RecordedParagraph::record(&*paragraph),
                origin,
            );
            ctx.painter.pop_layer();
        } else if super::cartesian::is_line(chart, &entry.key) {
            // A combo's line series: a line swatch, as its mark is a line.
            let s = entry.swatch;
            let thickness = cascade.spacing.xs;
            let line = Rect::new(
                s.origin.x,
                s.origin.y + (s.size.height - thickness) / 2.0,
                s.size.width,
                thickness,
            );
            ctx.painter
                .fill_rrect(line, thickness / 2.0, &openapp_paint::Paint::Solid(color));
            ctx.painter.draw_paragraph(
                &openapp_paint::RecordedParagraph::record(&*paragraph),
                origin,
            );
        } else {
            ctx.painter
                .fill_rrect(entry.swatch, radius, &openapp_paint::Paint::Solid(color));
            ctx.painter.draw_paragraph(
                &openapp_paint::RecordedParagraph::record(&*paragraph),
                origin,
            );
        }
    }
}

fn union(a: Rect<Local>, b: Rect<Local>) -> Rect<Local> {
    a.union(b)
}

/// A resolved fill on the local ink path (its geometry already local to the band).
fn local_paint(paint: openapp_paint::Paint) -> openapp_paint::Paint<Local> {
    // `Paint` is growable and matched only at home (api-h2): `in_space` maps
    // every kind, a later one included.
    paint.in_space::<Local>()
}

impl Chart {
    /// Bind the hidden-series set: the legend toggles a series in it, and the
    /// app may write it too. A hidden series keeps its palette slot, so the
    /// others never change colour.
    pub fn hidden(
        mut self,
        hidden: impl Into<openapp_signals::SignalBinding<HiddenSeries>>,
    ) -> Self {
        let hidden = hidden.into();

        self.hidden = Some(hidden);
        self
    }

    /// Where the legend sits ([`LegendPlacement::Auto`]: none for one series).
    pub fn legend(mut self, placement: LegendPlacement) -> Self {
        self.options.legend = placement;
        self
    }

    /// The legend part: its surface, label ink and size.
    pub fn legend_style(mut self, style: InkSurfaceStyle) -> Self {
        self.parts.legend = Some(style);
        self
    }

    /// The hover tooltip part: its surface, text ink and size.
    pub fn tooltip_style(mut self, style: InkSurfaceStyle) -> Self {
        self.parts.tooltip = Some(style);
        self
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Chart {
    /// Lay out the legend for the shown model's series inside `area`; the plot rect.
    #[doc(hidden)]
    pub fn plot_area_for_test(
        &self,
        area: Rect<Local>,
        cascade: &ComputedStyle,
        rtl: bool,
    ) -> Rect<Local> {
        let series = self
            .model
            .borrow()
            .as_ref()
            .map(|m| m.series.clone())
            .unwrap_or_default();
        plot_area(self, &series, area, cascade, rtl)
    }

    /// The legend's entry labels as drawn.
    #[doc(hidden)]
    pub fn legend_labels_for_test(&self) -> Vec<String> {
        self.interact
            .legend
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |layout| {
                layout.entries.iter().map(|e| e.label.to_string()).collect()
            })
    }

    /// The laid-out legend: (series, palette slot, entry rect, hidden) per entry.
    #[doc(hidden)]
    pub fn legend_entries_for_test(&self) -> Vec<(SeriesKey, usize, Rect<Local>, bool)> {
        self.interact
            .legend
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |layout| {
                layout
                    .entries
                    .iter()
                    .map(|e| (e.key.clone(), e.slot, e.rect, e.hidden))
                    .collect()
            })
    }
}
