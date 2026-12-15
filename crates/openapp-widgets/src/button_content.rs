//! Shared measurement and placement of a button's physical content row.
use openapp_geo::{Alignment, ContentInsets, Size};

#[derive(Clone, Copy, Debug)]
pub(crate) struct ContentGeometry {
    pub(crate) icon: f32,
    pub(crate) gap: f32,
    pub(crate) hint: f32,
    pub(crate) width: f32,
    reserved: f32,
}
impl ContentGeometry {
    pub(crate) fn new(
        label_width: f32,
        held_width: f32,
        icon: f32,
        hint_width: Option<f32>,
        gap: f32,
    ) -> Self {
        let hint = hint_width.map_or(0.0, |width| width + gap);
        let held_width = label_width.max(held_width);
        let reserved_gap = if icon > 0.0 && held_width > 0.0 {
            gap
        } else {
            0.0
        };
        let gap = if icon > 0.0 && label_width > 0.0 {
            gap
        } else {
            0.0
        };
        Self {
            icon,
            gap,
            hint,
            width: label_width + icon + gap,
            reserved: held_width + icon + reserved_gap + hint,
        }
    }
    pub(crate) fn intrinsic_width(self) -> f32 {
        self.reserved
    }
    /// The group's left edge in a content box `width` wide at `x`.
    ///
    /// A group that FITS is anchored (`anchor` is physical: the caller
    /// resolved it against the direction). A group wider than its box is
    /// placed by what it holds, so the two directions stay mirrors of each
    /// other: a lone glyph stays centred on the box, and a label keeps its
    /// reading start (its left, or its right under `rtl`).
    pub(crate) fn left(self, x: f32, width: f32, anchor: f32, rtl: bool) -> f32 {
        let free = (width - self.hint).max(0.0) - self.width;
        if free >= 0.0 {
            x + free * anchor
        } else if self.icon > 0.0 && self.width <= self.icon {
            x + free * 0.5
        } else if rtl {
            x + free
        } else {
            x
        }
    }
}

pub(crate) fn measure_label<P: openapp_paint::Paragraph + 'static>(
    paragraph: std::rc::Rc<P>,
    preferred: Size,
    insets: ContentInsets,
    anchor: Alignment,
) -> Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured> {
    Box::new(move |input| {
        let height = input.height.unwrap_or(preferred.height);
        let content =
            insets.content_rect(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                0.0,
                0.0,
                preferred.width,
                height,
            ));
        let origin = openapp_paint::ParagraphPlacement::origin_in(
            &*paragraph,
            content,
            openapp_paint::TextBox::CapBand,
            anchor,
        )
        .y;
        openapp_widget::Measured::new(preferred)
            .with_first_baseline(paragraph.first_baseline().map(|baseline| origin + baseline))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn content_reservations_anchor_visible_group_before_hint_and_held_slack() {
        let row = ContentGeometry::new(40.0, 80.0, 16.0, Some(24.0), 8.0);
        assert_eq!(row.intrinsic_width(), 136.0);
        assert_eq!(row.width, 64.0);
        assert_eq!(row.left(10.0, 136.0, 0.0, false), 10.0);
        assert_eq!(row.left(10.0, 136.0, 0.5, false), 30.0);
        assert_eq!(row.left(10.0, 136.0, 1.0, false), 50.0);
        assert_eq!(
            row.left(10.0, 20.0, 1.0, false),
            10.0,
            "a constrained label keeps its reading start: the content's left"
        );
        assert_eq!(
            row.left(10.0, 20.0, 0.0, true) + row.width,
            10.0,
            "under RTL the reading start is the content's right edge (the mirror)"
        );
    }
    #[test]
    fn icon_only_and_hidden_labels_have_no_phantom_gap() {
        let icon = ContentGeometry::new(0.0, 0.0, 16.0, None, 8.0);
        assert_eq!(icon.intrinsic_width(), 16.0);
        assert_eq!(icon.left(0.0, 32.0, 0.5, false), 8.0);
        for rtl in [false, true] {
            assert_eq!(
                icon.left(8.0, 12.0, 0.5, rtl),
                6.0,
                "a lone glyph wider than its box stays centred on it in either direction"
            );
        }
        let label = ContentGeometry::new(40.0, 40.0, 0.0, None, 8.0);
        assert_eq!(label.intrinsic_width(), 40.0);
        let empty = ContentGeometry::new(0.0, 0.0, 0.0, None, 8.0);
        assert_eq!(empty.intrinsic_width(), 0.0);
        let held = ContentGeometry::new(0.0, 40.0, 16.0, None, 8.0);
        assert_eq!(
            held.intrinsic_width(),
            64.0,
            "held labels reserve their own gap"
        );
        assert_eq!(
            held.width, 16.0,
            "empty visible label still centers the icon alone"
        );
        let icon_hint = ContentGeometry::new(0.0, 0.0, 16.0, Some(24.0), 8.0);
        assert_eq!(
            icon_hint.intrinsic_width(),
            48.0,
            "hint separation survives an empty label"
        );
    }
}
