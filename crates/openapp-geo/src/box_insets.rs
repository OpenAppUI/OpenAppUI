//! Separate border and padding bands using the existing inset arithmetic.
use crate::space::Rect;
use crate::{BoxConstraints, ContentInsets, Insets, MemoEq, Size};

/// Border and padding reservations for a widget's outer allocation.
///
/// Both bands contribute to natural size. Padding is never compressed to spare
/// content: a constrained content box can become empty, while the requested
/// reservations remain intact for later measurements and allocations. This is
/// an arithmetic value, not retained geometry or a layout solver.
///
/// ```
/// use openapp_geo::{BoxInsets, Insets, Rect, Size};
/// let edges = BoxInsets::new(Insets::uniform(2.0), Insets::uniform(10.0));
/// assert_eq!(edges.expand(Size { width: 100.0, height: 30.0 }),
///            Size { width: 124.0, height: 54.0 });
/// assert_eq!(edges.content_rect(Rect::new(0.0, 0.0, 100.0, 50.0)),
///            Rect::new(12.0, 12.0, 76.0, 26.0));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxInsets {
    border: ContentInsets,
    padding: ContentInsets,
}

impl BoxInsets {
    /// Normalize the two bands independently; invalid or negative edges are zero.
    pub fn new(border: Insets, padding: Insets) -> Self {
        Self {
            border: ContentInsets::new(border),
            padding: ContentInsets::new(padding),
        }
    }

    /// Requested border edges, independent of color or painting visibility.
    pub fn border(self) -> ContentInsets {
        self.border
    }

    /// Requested padding, unchanged by the current allocation.
    pub fn padding(self) -> ContentInsets {
        self.padding
    }

    /// Combined reservation for measurement and layout-engine integration.
    /// Finite overflow saturates rather than turning a large edge into zero.
    pub fn combined(self) -> ContentInsets {
        let b = self.border.edges();
        let p = self.padding.edges();
        ContentInsets::new(Insets {
            top: (b.top + p.top).min(f32::MAX),
            right: (b.right + p.right).min(f32::MAX),
            bottom: (b.bottom + p.bottom).min(f32::MAX),
            left: (b.left + p.left).min(f32::MAX),
        })
    }

    /// Space inside the border, including the requested padding band.
    pub fn padding_rect<S>(self, outer: Rect<S>) -> Rect<S> {
        self.border.content_rect(outer)
    }

    /// Space available to content, bounded inside the border first.
    /// An undersized box gets empty content without moving it past the allocation.
    pub fn content_rect<S>(self, outer: Rect<S>) -> Rect<S> {
        self.padding.content_rect(self.padding_rect(outer))
    }

    /// Natural outer size including both bands.
    pub fn expand(self, content: Size) -> Size {
        self.combined().expand(content)
    }

    /// Content constraints after reserving both bands; unbounded maxima survive.
    pub fn constraints(self, outer: BoxConstraints) -> BoxConstraints {
        self.combined().constraints(outer)
    }

    /// Amount by which border plus padding exceeds each allocated dimension.
    /// Zero means the bands fit; this does not diagnose ordinary content overflow.
    pub fn shortfall(self, allocated: Size) -> Size {
        let required = self.expand(Size::default());
        Size {
            width: (required.width - allocated.width.max(0.0)).max(0.0),
            height: (required.height - allocated.height.max(0.0)).max(0.0),
        }
    }
}

impl MemoEq for BoxInsets {
    fn memo_eq(&self, other: &Self) -> bool {
        self.border.memo_eq(&other.border) && self.padding.memo_eq(&other.padding)
    }
}
