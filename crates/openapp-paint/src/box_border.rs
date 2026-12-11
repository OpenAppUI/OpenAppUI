//! Box-border painting, distinct from centered path and focus-ring strokes.
use crate::{Paint, Painter, Stroke, StrokePattern};
use openapp_geo::{finitize_length, ContentInsets, Insets};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

/// Paint a uniform border entirely within an outer rounded box.
///
/// The radius describes the outer silhouette. Width and pattern retain their
/// stroke meaning, but the centerline is inset and excessive ink is clipped to
/// the box. This reserves no layout space itself: layout uses the same requested
/// width through `openapp_geo::BoxInsets`. Empty boxes and invalid widths draw
/// nothing. Device snapping is deliberately not applied independently to an
/// inner path: it would separate that path from the outer fill and clip curves.
///
/// ```
/// use openapp_paint::{paint_box_border, Color, Paint, Stroke};
/// use openapp_geo::space::Rect;
/// # fn draw(painter: &mut dyn openapp_paint::Painter) {
/// paint_box_border(painter, Rect::new(0.0, 0.0, 100.0, 40.0), 8.0,
///     &Paint::Solid(Color::rgb(0, 0, 0)), &Stroke::default().with_width(2.0));
/// # }
/// ```
pub fn paint_box_border(
    painter: &mut dyn Painter,
    bounds: Rect,
    radius: f32,
    paint: &Paint,
    stroke: &Stroke,
) {
    let width = finitize_length(stroke.width);
    if width == 0.0 || bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
        return;
    }
    let radius = bounds.normalized_corner_radius(radius);
    let shortest = bounds.size.width.min(bounds.size.height);
    if stroke.pattern == StrokePattern::Solid && width >= shortest * 0.5 {
        // Opposing borders meet: the complete outer silhouette is border ink.
        painter.fill_rrect(bounds, radius, paint);
        return;
    }
    let half = (width * 0.5).min(shortest * 0.5);
    let path = ContentInsets::new(Insets::uniform(half)).content_rect(bounds);
    painter.save();
    painter.clip_rrect(bounds, radius);
    painter.stroke_rrect(
        path,
        (radius - half).max(0.0),
        paint,
        &Stroke { width, ..*stroke },
    );
    painter.restore();
}
