//! Series colours and textures from the theme's `ChartPalette`
//! (openapp-style; light and dark validated separately). Every chart paints a
//! series through these; nobody reads a palette constant.

use openapp_paint::Color;
use openapp_style::Theme;

use super::model::{Mark, XValue};
use super::Chart;

/// How many series the palette can tell apart. Past it no hue is generated
/// (eight is the recommended default): a pie
/// folds the rest into its "Other" slice unless the app lifts it
/// (`.fold_after(n)`, [`slice_color`]), a line / bar / scatter paints every
/// later series in the one "Other" grey (the basket). Tied to the palette's shape: [`categorical`] stops
/// compiling if the two ever disagree.
pub(crate) const SLOTS: usize = 8;

/// The categorical slots, typed by [`SLOTS`].
fn categorical(theme: &Theme) -> [Color; SLOTS] {
    theme.chart.categorical()
}

/// The colour of palette slot `slot`: its categorical hue for the first
/// [`SLOTS`], the "Other" grey for every slot past them — never a repeated
/// (clamped) or wrapped hue, which would give two series one identity.
pub(crate) fn series_color(theme: &Theme, slot: usize) -> Color {
    categorical(theme)
        .get(slot)
        .copied()
        .unwrap_or_else(|| other_color(theme))
}

/// A pie slice's colour: its slot's hue — round after round past the eighth
/// (only when an app lifts the eight-slice default with `.fold_after(n)`;
/// such a slice also wears the texture, [`slice_texture_normal`]) — or the
/// neutral grey for "Other". A pie names categories, not series, so its
/// later rounds repeat hues instead of falling into the basket.
pub(crate) fn slice_color(theme: &Theme, mark: &Mark) -> Color {
    if mark.key.x == XValue::Other {
        other_color(theme)
    } else {
        categorical(theme)[mark.slot % SLOTS]
    }
}

/// A slice's texture direction: [`texture_normal`], turned for each round of
/// the palette, so a repeated hue's lines run the other way from its first.
pub(crate) fn slice_texture_normal(slot: usize) -> (f32, f32) {
    texture_normal(slot + slot / SLOTS)
}

/// The colour a mark is painted in: its series' slot, or the neutral "Other"
/// for the `.fold_after(n)` slice ([`XValue::Other`]). The legend and the
/// hover highlight read marks through this too, so "Other" is one colour
/// everywhere.
pub(crate) fn mark_color(theme: &Theme, mark: &Mark) -> Color {
    if mark.key.x == XValue::Other {
        other_color(theme)
    } else {
        series_color(theme, mark.slot)
    }
}

/// "Other": the palette's neutral grey, apart from every categorical slot —
/// a pie's fold slice and the basket of series past the eighth.
pub(crate) fn other_color(theme: &Theme) -> Color {
    theme.chart.other
}

/// Data labels and the donut's centre text on the chart's ground.
pub(crate) fn label_ink(theme: &Theme) -> Color {
    theme.on_background
}

/// The text role a label laid ON a mark wears (a donut's in-ring label): the
/// theme's text role that stands out most against `fill`, when it reaches the
/// text floor (`Color::AA_TEXT_CONTRAST`, 4.5:1); `None` when no text role
/// does — the label then sits off the mark, on the ground. Text never wears a
/// series colour or a ground role.
pub(crate) fn text_on(theme: &Theme, fill: Color) -> Option<Color> {
    [theme.on_background, theme.on_primary]
        .into_iter()
        .map(|ink| (ink, ink.contrast_against(fill)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, k)| *k >= Color::AA_TEXT_CONTRAST)
        .map(|(ink, _)| ink)
}

/// The texture's line ink over `fill` (tone-on-tone, from the palette).
pub(crate) fn texture_ink(theme: &Theme, fill: Color) -> Color {
    theme.chart.texture_ink(fill)
}

/// The texture's `(spacing, line width)` in logical px.
pub(crate) fn texture_metrics(theme: &Theme) -> (f32, f32) {
    (theme.chart.texture_spacing, theme.chart.texture_width)
}

/// The texture's line direction for a slot, as the unit NORMAL of its lines
/// (screen y grows down): lines at 45° (rising to the right) on even slots,
/// the 135° mirror on odd ones, so two neighbours never share a direction.
pub(crate) fn texture_normal(slot: usize) -> (f32, f32) {
    let k = std::f32::consts::FRAC_1_SQRT_2;
    if slot % 2 == 0 {
        (k, k)
    } else {
        (k, -k)
    }
}

impl Chart {
    /// Lay a directional line fill over every series colour (one direction per
    /// slot, inked a darker tone of the fill): the series stay apart without
    /// colour — colour-vision deficiency, greyscale print, forced colours.
    pub fn texture(mut self, on: bool) -> Self {
        self.options.texture = on;
        self
    }
}

#[cfg(test)]
mod tests {
    //! The one door's slot map (the rendered basket witness is
    //! `conf_8::conf_chart_b_other_basket`, registered at consolidation).

    use super::*;

    // SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=mechanism-witness; mechanism=ten series through series_color: slots 1–8 are eight DIFFERENT categorical hues, slots 9 and 10 are both the palette's Other grey, and no hue appears twice (never a clamped or wrapped hue), in light and dark
    #[test]
    fn past_the_eighth_series_every_slot_is_the_other_grey() {
        for theme in [Theme::light(), Theme::dark()] {
            let colours: Vec<Color> = (0..10).map(|slot| series_color(&theme, slot)).collect();
            assert_eq!(
                &colours[..SLOTS],
                &theme.chart.categorical()[..],
                "slots 1-8 are the categorical hues in order"
            );
            assert_eq!(colours[8], theme.chart.other, "slot 9 is the Other grey");
            assert_eq!(colours[9], theme.chart.other, "slot 10 is the Other grey");
            for (i, c) in colours[..SLOTS].iter().enumerate() {
                assert!(
                    !colours[i + 1..].contains(c),
                    "slot {} repeats its hue {c:?}",
                    i + 1
                );
            }
        }
    }
}
