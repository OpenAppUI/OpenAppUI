//! Physical sheet edges, shared-edge resolution and clipped stroke geometry.
use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Insets, Size};
type Rect = SpaceRect<Committed>;
type CommittedPoint = SpacePoint<Committed>;
use openapp_style::ThemeColor;

/// Line pattern for a physical cell edge.
/// Patterns share the edge width and clipped fragment producer; their phase
/// stays anchored to the complete cell while the viewport scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetCellBorderPattern {
    /// One continuous strip.
    #[default]
    Solid,
    /// Repeating dashes.
    Dashed,
    /// Repeating dots with square caps.
    Dotted,
    /// Repeating dash and dot.
    DashDot,
    /// Repeating dash and two dots.
    DashDotDot,
    /// Two strips separated by a gap within the declared width.
    Double,
}
impl SheetCellBorderPattern {
    pub(crate) fn dash_lengths(self) -> &'static [f64] {
        match self {
            Self::Dashed => &[4.0, 2.0],
            Self::Dotted => &[1.0, 1.0],
            Self::DashDot => &[4.0, 2.0, 1.0, 2.0],
            Self::DashDotDot => &[4.0, 2.0, 1.0, 2.0, 1.0, 2.0],
            Self::Solid | Self::Double => &[],
        }
    }
}
/// A physical cell edge, expressed in logical window pixels.
/// The application supplies width, optional theme ink and a stroke pattern.
/// Shared sheet edges resolve once, with wider valid strokes taking priority.
#[derive(Clone)]
#[non_exhaustive]
pub struct SheetCellBorder {
    /// Full stroke width; finite positive values clamp to 0.25–16 pixels.
    pub width: f32,
    /// None uses the sheet's inherited ink.
    pub color: Option<ThemeColor>,
    /// The stroke pattern.
    pub pattern: SheetCellBorderPattern,
    /// Optional inner stroke, gap and outer stroke proportions for Double.
    /// Invalid values use three equal parts; widths scale to the declared total.
    pub double_parts: Option<[f32; 3]>,
}
impl SheetCellBorder {
    pub(crate) fn normalized_double_parts(&self) -> [f64; 3] {
        let parts = self
            .double_parts
            .filter(|p| p.iter().all(|v| v.is_finite()) && p[0] > 0.0 && p[1] >= 0.0 && p[2] > 0.0)
            .unwrap_or([1.0; 3])
            .map(f64::from);
        let total = parts.iter().sum::<f64>();
        parts.map(|part| part / total)
    }

    /// Return visible stroke rectangles in the supplied committed coordinate
    /// space. Widths use that space's units; geometry clamps to 0.01–16 units.
    /// Pattern phase stays anchored to the complete cell even when clipped.
    /// Subpixel or extremely dense patterns become continuous strokes.
    pub fn fragments(&self, rect: Rect, clip: Rect, side: SheetCellBorderSide) -> Vec<Rect> {
        fragments(rect, clip, side, self)
    }
    pub(crate) fn width(&self) -> Option<f32> {
        (self.width.is_finite() && self.width > 0.0).then(|| self.width.clamp(0.25, 16.0))
    }
}
/// Optional physical edges of one cell.
/// Each side can carry its own width, theme ink and pattern; absent sides keep
/// the normal grid rule. Border projection leaves values and track sizes intact.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct SheetCellBorders {
    /// Top edge.
    pub top: Option<SheetCellBorder>,
    /// Right edge.
    pub right: Option<SheetCellBorder>,
    /// Bottom edge.
    pub bottom: Option<SheetCellBorder>,
    /// Left edge.
    pub left: Option<SheetCellBorder>,
}
pub(crate) fn choose(
    first: Option<&SheetCellBorder>,
    second: Option<&SheetCellBorder>,
) -> Option<SheetCellBorder> {
    let first = first.filter(|e| e.width().is_some());
    let second = second.filter(|e| e.width().is_some());
    let priority = |e: &SheetCellBorder| match e.pattern {
        SheetCellBorderPattern::Double => 3,
        SheetCellBorderPattern::Solid => 2,
        _ => 1,
    };
    match (first, second) {
        (Some(a), Some(b)) => Some(
            if (a.width.min(16.0), priority(a)) >= (b.width.min(16.0), priority(b)) {
                a.clone()
            } else {
                b.clone()
            },
        ),
        (Some(a), None) | (None, Some(a)) => Some(a.clone()),
        _ => None,
    }
}
impl SheetCellBorders {
    pub(crate) fn padded(&self, mut base: Insets) -> Insets {
        let inset = |edge: &Option<SheetCellBorder>| {
            edge.as_ref()
                .and_then(SheetCellBorder::width)
                .map_or(0.0, |w| w + 1.0)
        };
        base.top = base.top.max(inset(&self.top));
        base.right = base.right.max(inset(&self.right));
        base.bottom = base.bottom.max(inset(&self.bottom));
        base.left = base.left.max(inset(&self.left));
        base
    }
}
/// A physical side of a cell rectangle.
/// This selects top, right, bottom or left in the supplied coordinate space,
/// independently of text direction, for the shared clipped-stroke producer.
#[derive(Clone, Copy)]
pub enum SheetCellBorderSide {
    /// Top edge, fully inside its owning cell.
    Top,
    /// Right edge, fully inside its owning cell.
    Right,
    /// Bottom edge, fully inside its owning cell.
    Bottom,
    /// Left edge, fully inside its owning cell.
    Left,
}
pub(crate) type Side = SheetCellBorderSide;
/// Visible fragments only; the full edge origin anchors pattern phase.
pub(crate) fn fragments(rect: Rect, clip: Rect, side: Side, edge: &SheetCellBorder) -> Vec<Rect> {
    let Some(width) =
        (edge.width.is_finite() && edge.width > 0.0).then(|| edge.width.clamp(0.01, 16.0))
    else {
        return Vec::new();
    };
    let vertical = matches!(side, Side::Left | Side::Right);
    let origin = if vertical {
        rect.origin.y
    } else {
        rect.origin.x
    };
    let limit = origin
        + if vertical {
            rect.size.height
        } else {
            rect.size.width
        };
    let lo = origin.max(if vertical {
        clip.origin.y
    } else {
        clip.origin.x
    });
    let hi = limit.min(if vertical {
        clip.origin.y + clip.size.height
    } else {
        clip.origin.x + clip.size.width
    });
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return Vec::new();
    }
    let cross = match side {
        Side::Top => rect.origin.y,
        Side::Bottom => rect.origin.y + rect.size.height - width,
        Side::Left => rect.origin.x,
        Side::Right => rect.origin.x + rect.size.width - width,
    };
    let strip = |start: f32, len: f32, offset: f32, thickness: f32| {
        if vertical {
            Rect {
                origin: CommittedPoint::new(cross + offset, start),
                size: Size {
                    width: thickness,
                    height: len,
                },
            }
        } else {
            Rect {
                origin: CommittedPoint::new(start, cross + offset),
                size: Size {
                    width: len,
                    height: thickness,
                },
            }
        }
    };
    if edge.pattern == SheetCellBorderPattern::Solid || width < 0.25 {
        return vec![strip(lo, hi - lo, 0.0, width)];
    }
    if edge.pattern == SheetCellBorderPattern::Double {
        let parts = edge.normalized_double_parts().map(|p| p as f32 * width);
        let (first, last) = if matches!(side, Side::Top | Side::Left) {
            (parts[2], parts[0])
        } else {
            (parts[0], parts[2])
        };
        return vec![
            strip(lo, hi - lo, 0.0, first),
            strip(lo, hi - lo, width - last, last),
        ];
    }
    let lengths = edge.pattern.dash_lengths();
    let period = lengths.iter().sum::<f64>() as f32 * width;
    if (hi - lo) / period * (lengths.len() / 2) as f32 > 32768.0 {
        return vec![strip(lo, hi - lo, 0.0, width)];
    }
    let mut start = lo - (lo - origin).rem_euclid(period);
    let mut output = Vec::new();
    // Work is proportional to the visible window rather than a huge cell track.
    while start < hi && output.len() < 32768 {
        let mut offset = 0.0;
        for (i, length) in lengths.iter().enumerate() {
            let end = start + offset + *length as f32 * width;
            if i % 2 == 0 {
                let a = (start + offset).max(lo);
                let b = end.min(hi);
                if b > a {
                    output.push(strip(a, b - a, 0.0, width));
                }
            }
            offset += *length as f32 * width;
        }
        let next = start + period;
        if next <= start {
            break;
        }
        start = next;
    }
    output
}

impl SheetCellBorder {
    /// Construct one explicit physical edge; the existing renderer validates width.
    pub fn new(
        width: f32,
        color: Option<ThemeColor>,
        pattern: SheetCellBorderPattern,
        double_parts: Option<[f32; 3]>,
    ) -> Self {
        Self {
            width,
            color,
            pattern,
            double_parts,
        }
    }
}
