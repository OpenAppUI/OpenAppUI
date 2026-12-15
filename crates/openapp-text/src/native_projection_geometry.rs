//! Source identity checks and drawing bounds for the same native paragraph.
#![forbid(unsafe_code)]
use crate::source_projection::{
    AuthoredSlot, NativeProjection, NativeUnits, ProjectionError, SlotRole, SourceByte,
};
use core::ops::Range;
use skia_safe::textlayout::{Paragraph, RectHeightStyle, RectWidthStyle, TextBox};

pub(crate) fn range_rects(
    paragraph: &Paragraph,
    projection: Option<&NativeProjection>,
    range: Range<NativeUnits>,
) -> Result<Vec<TextBox>, ProjectionError> {
    if range.start.0 > range.end.0 {
        return Err(ProjectionError::InvalidBoundary);
    }
    let mut boxes = paragraph.get_rects_for_range(
        range.start.0..range.end.0,
        RectHeightStyle::Tight,
        RectWidthStyle::Tight,
    );
    if projection.is_some_and(|p| p.source.has_direction_boundaries()) {
        boxes.retain(|b| b.rect.width() != 0.0 || b.rect.height() != 0.0);
    }
    Ok(boxes)
}
pub(crate) struct OriginalSlotRect {
    pub(crate) role: SlotRole,
    pub(crate) rect: Option<skia_safe::Rect>,
}
/// Retain a missing/clipped rectangle at its original object ordinal.
/// Rectangles are never compacted before they are paired with object IDs.
pub(crate) fn original_slot_rects(
    paragraph: &Paragraph,
    projection: Option<&NativeProjection>,
) -> Result<Vec<OriginalSlotRect>, ProjectionError> {
    let slots = paragraph
        .placeholder_slots()
        .map_err(ProjectionError::NativeSlots)?;
    let Some(projection) = projection else {
        return Ok(slots
            .into_iter()
            .enumerate()
            .map(|(ordinal, s)| OriginalSlotRect {
                role: SlotRole::Authored(AuthoredSlot(ordinal)),
                rect: s.geometry.map(|g| g.rect),
            })
            .collect());
    };
    if !projection
        .source
        .validate_slot_counts(slots.len(), projection.source.authored_slot_count())
    {
        return Err(ProjectionError::NativeSlotCountMismatch);
    }
    projection
        .source
        .slots()
        .map(|(ordinal, source, byte, role)| {
            let slot = &slots[ordinal.0];
            if slot.native_byte != byte.0 {
                return Err(ProjectionError::NativeSlotIdentityMismatch);
            }
            Ok(OriginalSlotRect {
                role,
                rect: (source.0 >= projection.source.window_start())
                    .then(|| slot.geometry.map(|g| g.rect))
                    .flatten(),
            })
        })
        .collect()
}

pub(crate) fn capture_projection(
    paragraph: &Paragraph,
    source: &str,
    mapping: crate::source_projection::SourceProjection,
) -> Result<NativeProjection, ProjectionError> {
    let ink = paragraph.ink_bounds().map_err(ProjectionError::NativeInk)?;
    if !ink.is_finite() {
        return Err(ProjectionError::NonFinitePlacement);
    }
    let mut result = NativeProjection {
        source: mapping,
        content_horizontal: (ink.left, ink.right),
        leaders: Vec::new(),
        ink: openapp_geo::space::Rect::new(ink.left, ink.top, ink.width(), ink.height()),
    };
    let range = result
        .source
        .native_range_for_source(source, SourceByte(0)..SourceByte(source.len()))?;
    let boxes = range_rects(paragraph, Some(&result), range)?;
    let slots = original_slot_rects(paragraph, Some(&result))?;
    let mut horizontal = (ink.left, ink.right);
    let mut include = |rect: skia_safe::Rect| -> Result<(), ProjectionError> {
        if !rect.is_finite() {
            return Err(ProjectionError::NonFinitePlacement);
        }
        horizontal.0 = horizontal.0.min(rect.left);
        horizontal.1 = horizontal.1.max(rect.right);
        Ok(())
    };
    for text in boxes {
        include(text.rect)?;
    }
    // Occupied native geometry includes whitespace/tab selection bands and
    // object allocations, independently of whether they contain text ink.
    for slot in slots {
        if let Some(rect) = slot.rect {
            include(rect)?;
        }
    }
    if source.is_empty() {
        if let Some(line) = paragraph.get_line_metrics().first() {
            let x = line.left as f32;
            include(skia_safe::Rect::new(x, 0.0, x, paragraph.height()))?;
        }
    }
    result.content_horizontal = horizontal;
    Ok(result)
}

/// Vector-only decoration of an authored native tab gap. No source characters
/// or object ordinals are added and no receiving paint frame is retained.
pub(crate) struct TabLeaderDrawing {
    pub(crate) row: usize,
    pub(crate) path: openapp_paint::Path<openapp_geo::space::Local>,
    pub(crate) paint: openapp_paint::Paint<openapp_geo::space::Local>,
    pub(crate) stroke: openapp_paint::Stroke,
    pub(crate) bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
}
impl TabLeaderDrawing {
    pub(crate) fn new(
        left: f32,
        right: f32,
        y: f32,
        width: f32,
        color: openapp_paint::Color,
        kind: crate::TabLeader,
        row: usize,
    ) -> Result<Option<Self>, ProjectionError> {
        use openapp_geo::space::{Point, Rect};
        if ![left, right, y, width].iter().all(|v| v.is_finite()) {
            return Err(ProjectionError::NonFinitePlacement);
        }
        if kind == crate::TabLeader::None || width <= 0.0 {
            return Ok(None);
        }
        let left = left + width * 2.0;
        let right = right - width * 2.0;
        if right <= left {
            return Ok(None);
        }
        let stroke = openapp_paint::Stroke::default()
            .with_width(width)
            .with_pattern(match kind {
                crate::TabLeader::Dots => openapp_paint::StrokePattern::Dotted,
                crate::TabLeader::Dashes => openapp_paint::StrokePattern::Dashed,
                _ => openapp_paint::StrokePattern::Solid,
            });
        let path = openapp_paint::PathBuilder::new()
            .move_to(Point::new(left, y))
            .line_to(Point::new(right, y))
            .build();
        Ok(Some(Self {
            row,
            path,
            paint: openapp_paint::Paint::Solid(color),
            stroke,
            bounds: Rect::new(
                left - width * 0.5,
                y - width * 0.5,
                right - left + width,
                width,
            ),
        }))
    }
}

pub(crate) fn install_tab_leaders(
    projection: &mut NativeProjection,
    leaders: Vec<TabLeaderDrawing>,
) {
    for leader in &leaders {
        projection.ink = projection.ink.union(leader.bounds);
    }
    projection.content_horizontal.0 = projection.content_horizontal.0.min(projection.ink.origin.x);
    let right = (f64::from(projection.ink.origin.x) + f64::from(projection.ink.size.width))
        .clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32;
    projection.content_horizontal.1 = projection.content_horizontal.1.max(right);
    projection.leaders = leaders;
}
