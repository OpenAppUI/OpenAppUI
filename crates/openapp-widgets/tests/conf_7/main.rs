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
#[path = "../style_support/findbar_fixture.rs"]
mod findbar_fixture;
#[path = "../support/w606_source_census.rs"]
mod w606_source_census;
// From conf_3.
mod conf_w407_modal_persistence;
mod conf_w407_modal_work;
mod conf_w407_mount_frame_final;
mod conf_w407_overlay_stack_unify;
mod conf_w407_scheduler_baseline;
mod conf_w407_tooltip_viewport;
mod conf_w407_window_installation;
// From conf_4.
mod conf_quiet_resting_fills;
mod conf_row_hover_is_fainter;
// From conf_5.
mod conf_w401_popup_lifecycle;
mod conf_w401_reactive_mount_ssot;
// Heat 3 / U5-1: `conf_w401_commit_inputs` moved to conf_8 (this family crossed the 8,500-line cap).
mod conf_u4_17_direction;
mod conf_u4_4_edit_gate;
mod conf_w406_part_box_copies;
mod conf_w5120_translation_consumers;
mod conf_w5185_measured_fit;
mod conf_w5188_one_reading_scale;
mod conf_w5193_no_host_fork_in_a_widget;
mod conf_w606_cluster;
mod conf_w606b5_settle;
