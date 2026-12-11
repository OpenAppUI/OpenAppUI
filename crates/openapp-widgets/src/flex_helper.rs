//! The documented-band floors the flex containers and field widgets share.

/// **A documented size band's FLOOR is the node's minimum width.**
/// A narrower tight parent, or a declared `.width(..)` below it, gets the
/// floor and overflows (CSS `min-width` semantics — a widget cannot be smaller
/// than it can render); an author's declared `.min_width(..)` is the override
/// and wins. The one door every band / fill widget floors through.
/// The documented floor of the field / trigger bands: the
/// `TextField`, `NumberField`, `Combobox`, `Dropdown` and `DatePicker` are
/// never narrower than 120 px (their measures floor at it; their nodes'
/// minimum is it).
pub(crate) const FIELD_BAND_FLOOR: f32 = 120.0;

pub(crate) fn floor_min_width(
    mut style: openapp_widget::LayoutStyle,
    floor: f32,
) -> openapp_widget::LayoutStyle {
    if style.min_width.is_none() {
        style.min_width = Some(openapp_style::Dimension::Px(floor));
    }
    style
}

/// The height twin of [`floor_min_width`]: a documented
/// height's floor is the node's minimum height (a shorter tight parent or a
/// declared `.height(..)` below it gets the floor and overflows — the box
/// exists so the content is never clipped); a declared `.min_height(..)` wins.
pub(crate) fn floor_min_height(
    mut style: openapp_widget::LayoutStyle,
    floor: f32,
) -> openapp_widget::LayoutStyle {
    if style.min_height.is_none() {
        style.min_height = Some(openapp_style::Dimension::Px(floor));
    }
    style
}

#[cfg(test)]
mod policy_pins {
    /// **The policy-const value pin.** The shared
    /// builder-default policy const IS `AlignItems::Stretch` — the flexbox-parity
    /// cross-axis default the `redx_s3_column_default_cross_stretch`
    /// / `redx_s3_row_default_cross_stretch` tests also pin.
    #[test]
    fn default_flex_cross_align_resolves_to_stretch() {
        assert_eq!(
            openapp_widget::DEFAULT_FLEX_CROSS_ALIGN,
            openapp_layout::AlignItems::Stretch,
            "sizing-ssot-31 landed the cross-default flip: the shared policy const \
             must be `Stretch` (flexbox parity). If it is anything else, the \
             column()/row() bare-default contract has silently reverted — see \
             redx_s3_column/row_default_cross_stretch.",
        );
    }
}
