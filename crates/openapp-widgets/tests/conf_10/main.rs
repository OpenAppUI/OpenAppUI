//! Consolidated test target `conf_10` (split from `conf_3` at the 8,500-line family cap): the third conformance family (`conf_2`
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
mod conf_w412_absolute_rects_delegate;
mod conf_w413_disabled_samples;
mod conf_w414_pixel_helpers;
mod conf_w5141b1_the_caret_is_read_at_its_placement;
mod conf_w5192_one_context_menu_door;
mod conf_w716_capability_doors;
mod conf_w721a_one_chrome_layer;
#[allow(dead_code)]
#[path = "../support/w606_source_census.rs"]
mod w606_source_census;
