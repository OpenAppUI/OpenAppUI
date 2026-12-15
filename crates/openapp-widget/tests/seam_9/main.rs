//! Consolidated test target `seam_9`: split off `seam_8` when it crossed the
//! 8,500-line family cap (see tests/misc_1/conf_no_stray_per_file_test_targets).
//! Add new seam tests as new modules here while `seam_8` stays near the cap.
//! Run one file: `cargo nextest run -p <crate> -E "test(<module>::)"`.

// LIFECYCLE-SWEEP CLASS D — ordering within one frame / dispatch + TLS teardown order.
mod seam_d_g99_popup_dismissed_in_layout_damages_this_frame;

// LIFECYCLE-SWEEP CLASS D / G120 — that teardown seed covers the panel's PAINT
// OUTSET (border stroke + shadow), not just its geometric rect.
mod seam_d_g120_popup_teardown_damage_includes_paint_outset;

mod seam_w717_registry_drop_guards;

mod seam_w5100_builder_vocabulary;

mod seam_p4_theme_fix4_widget_app_three_way_builder_matrix;
mod seam_p58_runtime_per_node_cascade_inherits_color;
mod seam_p5_2_loadable_four_state_behav;
mod seam_p71_taffy_flex_basis_wins_over_size;
mod seam_partial_repaint_background_opaque_after_partial;
