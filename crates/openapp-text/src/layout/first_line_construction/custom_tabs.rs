//! Native field anchors and vector decorations for the immutable tab ruler.
use super::*;
use crate::source_projection::SourceByte;
use crate::{ParagraphTabs, TabAlignment};
use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle};

pub(super) struct FieldMetrics {
    width: f32,
    decimals: Vec<(char, f32)>,
    color: openapp_paint::Color,
    size: f32,
}
impl FieldMetrics {
    pub(super) fn anchor(&self, alignment: TabAlignment) -> f32 {
        match alignment {
            TabAlignment::Leading => 0.0,
            TabAlignment::Center => self.width * 0.5,
            TabAlignment::Trailing => self.width,
            TabAlignment::Decimal(separator) => self
                .decimals
                .iter()
                .find(|(c, _)| *c == separator)
                .map_or(self.width, |(_, anchor)| *anchor),
        }
    }
}
pub(super) struct CustomTabs<'a> {
    pub(super) ruler: &'a ParagraphTabs,
    pub(super) fields: Vec<FieldMetrics>,
}
fn range_bounds(
    probe: &MappedBuild,
    source: &str,
    range: core::ops::Range<usize>,
) -> Result<Option<(f32, f32)>, ProjectionError> {
    if range.is_empty() {
        return Ok(None);
    }
    let native = probe
        .source
        .native_range_for_source(source, SourceByte(range.start)..SourceByte(range.end))?;
    let boxes = probe.paragraph.get_rects_for_range(
        native.start.0..native.end.0,
        RectHeightStyle::Tight,
        RectWidthStyle::Tight,
    );
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    for b in boxes {
        if !b.rect.is_finite() {
            return Err(ProjectionError::NonFinitePlacement);
        }
        if b.rect.width() == 0.0 {
            continue;
        }
        left = left.min(b.rect.left);
        right = right.max(b.rect.right);
    }
    Ok((left.is_finite() && right.is_finite()).then_some((left, right)))
}
fn tab_style(input: MeasuredInput<'_>, source_byte: usize, base: &TextStyle) -> TextStyle {
    let MeasuredInput::Styled(items) = input else {
        return base.clone();
    };
    let mut start = 0;
    for item in items {
        match item {
            StyledLayoutItem::Text { text, style } => {
                if (start..start + text.len()).contains(&source_byte) {
                    return resolved_over_base(style, base);
                }
                start += text.len();
            }
            StyledLayoutItem::Placeholder { .. } => start += 3,
        }
    }
    base.clone()
}
impl<'a> CustomTabs<'a> {
    pub(super) fn measure(
        engine: &TextLayoutEngine,
        input: MeasuredInput<'_>,
        base: &TextStyle,
        opts: &ParagraphOptions,
        source: &str,
        ruler: &'a ParagraphTabs,
        rtl: bool,
    ) -> Result<Self, ProjectionError> {
        // The SAME measured styled items are reused. Original object providers
        // are never called by this probe or by the bounded wrap rebuilds.
        let probe_base = TextStyle {
            align: crate::TextAlign::Start,
            ..base.clone()
        };
        let probe_opts = ParagraphOptions {
            max_lines: None,
            ellipsis: false,
            first_line: 0.0,
            ..*opts
        };
        let tabs: Vec<_> = source.match_indices('\t').map(|(i, _)| i).collect();
        let zeros = vec![0.0; tabs.len()];
        let mut probe = build(
            engine,
            input,
            &probe_base,
            &probe_opts,
            f32::INFINITY,
            Some(&zeros),
            rtl,
        )?;
        probe.paragraph.layout(f32::INFINITY);
        crate::paragraph::settle_right_to_left_with_indent(&mut probe.paragraph, rtl, 0.0);
        let mut separators: Vec<_> = ruler
            .stops()
            .iter()
            .filter_map(|s| match s.alignment {
                TabAlignment::Decimal(c) => Some(c),
                _ => None,
            })
            .collect();
        separators.sort_unstable();
        separators.dedup();
        let mut fields = Vec::with_capacity(tabs.len());
        for tab in tabs {
            let start = tab + 1;
            let suffix = &source[start..];
            let end = start
                + suffix
                    .find(['\t', '\n', '\r', '\u{2028}', '\u{2029}'])
                    .unwrap_or(suffix.len());
            let bounds = range_bounds(&probe, source, start..end)?;
            let (left, right) = bounds.unwrap_or((0.0, 0.0));
            let mut decimals = Vec::new();
            for &separator in &separators {
                if let Some(relative) = source[start..end].find(separator) {
                    let at = start + relative;
                    if let Some((dl, dr)) =
                        range_bounds(&probe, source, at..at + separator.len_utf8())?
                    {
                        let center = dl + (dr - dl) * 0.5;
                        decimals
                            .push((separator, if rtl { right - center } else { center - left }));
                    }
                }
            }
            let style = tab_style(input, tab, base);
            fields.push(FieldMetrics {
                width: (right - left).max(0.0),
                decimals,
                color: style.color,
                size: style.font_size,
            });
        }
        Ok(Self { ruler, fields })
    }
    pub(super) fn leaders(
        &self,
        built: &MappedBuild,
    ) -> Result<Vec<crate::native_projection_geometry::TabLeaderDrawing>, ProjectionError> {
        let slots = built
            .paragraph
            .placeholder_slots()
            .map_err(ProjectionError::NativeSlots)?;
        let lines = built.paragraph.get_line_metrics();
        let mut leaders = Vec::new();
        let mut tab = 0;
        for (ordinal, _, _, role) in built.source.slots() {
            if role != SlotRole::TabGap {
                continue;
            }
            let field = self
                .fields
                .get(tab)
                .ok_or(ProjectionError::NativeSlotCountMismatch)?;
            let kind = *built
                .leaders
                .get(tab)
                .ok_or(ProjectionError::NativeSlotCountMismatch)?;
            tab += 1;
            let slot = slots
                .get(ordinal.0)
                .ok_or(ProjectionError::NativeSlotCountMismatch)?;
            let Some(placed) = slot.geometry else {
                continue;
            };
            let line = lines
                .get(placed.row)
                .ok_or(ProjectionError::NativeRowMissing)?;
            if let Some(leader) = crate::native_projection_geometry::TabLeaderDrawing::new(
                placed.rect.left,
                placed.rect.right,
                line.baseline as f32 - field.size * 0.12,
                field.size / 16.0,
                field.color,
                kind,
                placed.row,
            )? {
                leaders.push(leader);
            }
        }
        Ok(leaders)
    }
}
