//! Consolidated test target `conf_3`: the third conformance family (`conf_2`
//! was split at w3-00 when it neared the 8,000-line cap). New conformance
//! modules go to `conf_7` (w5-190). Shared style-sweep infrastructure lives ONCE in
//! `tests/style_support/`. Run one file:
//! `cargo nextest run -p openapp-widgets -E "test(<module>::)"`.

#[allow(unused_imports)]
#[path = "../support/source_tree.rs"]
mod rda_source;
pub use openapp_widgets_testkit as common;
#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;
#[path = "../style_support/glyph_capture.rs"]
mod w405_glyph_capture;
// w5-198: the w6-06b4 census, loaded here for its uncapped control arm (conf_7 is at its line cap).
mod conf_ax_relations_one_storage;
mod conf_field_focus_within;
mod conf_no_input_state_written_in_paint;
mod conf_part_kinds_accept_every_field_they_offer;
mod conf_pseudo_bits_one_channel;
mod conf_style_editor_palettes_are_roles;
mod conf_style_no_bool_shorthand_for_a_styled_property;
mod conf_style_no_text_symbol_glyphs;
mod conf_style_one_focus_ring_painter;
mod conf_style_one_selected_mechanism;
mod conf_style_properties_are_the_same_storage;
mod conf_style_surface_paint_primitives;
mod conf_w318_idle_overlays_lay_out_nothing;
mod conf_w405_glyph_artwork;
mod conf_w405_glyph_stroke_twins;
mod conf_w405_menu_gutter_placement;
mod conf_w411_menu_surface_frames;
mod conf_w411_menu_surface_router;
mod conf_w412_absolute_rects_behavior;
mod conf_w5151_line_kinds;
mod conf_w5198_input_helper_detector_uncapped;
mod conf_w701a_census_control;
mod conf_w701a_every_stored_builder_argument_has_a_reader;
mod conf_w701c_census_control;
mod conf_w701c_every_event_arm_has_a_producer;
#[allow(dead_code)]
#[path = "../support/w606_source_census.rs"]
mod w606_source_census;
#[path = "../support/w701a_builder_reader_census.rs"]
mod w701a_builder_reader_census;
#[path = "../support/w701c_event_arm_census.rs"]
mod w701c_event_arm_census;
