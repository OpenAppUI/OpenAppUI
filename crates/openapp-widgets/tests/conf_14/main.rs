//! Style conformance family seven: the newest sniffers of `conf_3`, `conf_4`
//! and `conf_5`, split at w5-190 (line cap) without changing tests. Add new
//! conformance modules here. Shared style-sweep infrastructure lives ONCE in
//! `tests/style_support/`. Run one file:
//! `cargo nextest run -p openapp-widgets -E "test(<module>::)"`.
#[path = "../support/source_tree.rs"]
mod rda_source;
pub use openapp_widgets_testkit as common;
#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;
// The shared clip constructors are exercised by conf_6; these fixtures use full-window clips.
#[expect(
    dead_code,
    reason = "shared clip variants are covered by the canonical reference controls"
)]
#[path = "../support/canonical_outline_reference.rs"]
mod canonical_outline_reference;
mod conf_w562_dialog_action_tier;
mod conf_w565_surface_parts_reach_pixels;
mod conf_w568_interaction_is_translation_invariant;
mod conf_w568_one_door;
mod conf_w573_scroll_content_keeps_extents;
mod conf_w573_scrolled_editors_repaint;
mod conf_w582_a_row_parts_type_size_sizes_the_row;
mod conf_w588_one_number_formatter;
mod conf_w601_direction_binding;
mod conf_w601_direction_helpers;
mod conf_w604b1_selection_owner;
mod conf_w604b2_b3_editor_owners;
mod conf_w709_findbar_rounds_its_tint;
mod conf_w714_one_splitter;
mod conf_w717_builder_order_tail;
#[path = "../style_support/findbar_fixture.rs"]
mod findbar_fixture;
#[path = "../support/observed_translation_app.rs"]
mod observed_translation_app;
#[path = "../support/translation_outline_capture.rs"]
mod translation_outline_capture;
