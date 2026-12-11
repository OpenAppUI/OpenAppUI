//! Mounted typography consumption and geometry contracts.
mod tooltip;

mod group_box;

mod inherited_font;

mod date_picker;

mod disclosure_group;

mod notification_banner;

mod form_dialog;

mod button;

mod breadcrumb;

mod badge;

mod find_bar;
mod headers;
mod hierarchy;
mod one_closed_field_row;
mod one_line_box;
mod popup_rows;
mod remaining;

mod universal;

/// One painted line's height at `px` under R15: the 1.2 em line box,
/// snapped as the engine snaps, the same on every host and in every font
/// (`openapp_widgets_testkit::line_box`). The witnesses here read "the
/// configured size reached paint" through a paragraph's `intrinsic_size`
/// height.
pub(crate) fn line(px: f32) -> f32 {
    openapp_widgets_testkit::line_box(px)
}
