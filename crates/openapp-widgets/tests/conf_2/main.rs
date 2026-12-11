//! Consolidated test target `conf_2`: the second conformance family (the
//! first, `tests/conf/`, is past the ~5,000-line family split point).
//! Split at w3-00: add new conformance modules to `conf_3`. Run one file:
//! `cargo nextest run -p openapp-widgets -E "test(<module>::)"`.

#[allow(unused_imports)]
#[path = "../support/source_tree.rs"]
mod rda_source;
pub use openapp_widgets_testkit as common;

#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;

mod conf_style_every_focusable_control_shows_a_focus_visual;
mod conf_style_every_styled_widget_honours_opacity;
mod conf_style_no_ink_realpha_in_paint;
mod conf_style_no_local_color_literals;
mod conf_style_overflow_split;
mod conf_style_state_overlay_pixel_sweep;
mod conf_style_token_matrix_sweep;
mod conf_w333_combobox_trigger_box;
mod conf_w333_focus_has_a_real_rect;
mod conf_w5105a_start_follows_the_window;

#[path = "../support/mounted_tooltip_fixture.rs"]
mod mounted_tooltip_fixture;
use mounted_tooltip_fixture::native_paint_recorder;

// w6-04a2a — one editor substrate for the four pull editors (conf_6 is at the
// family line cap).
mod conf_w604a2a_one_editor_substrate;

mod conf_w604a2b_one_caret_view;
mod conf_w604a2c_one_editor_probe;
mod conf_w718a_owned_state_goes_out_read_only;
