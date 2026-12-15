//! Imported native sheet/editor witnesses, consolidated by family.
#[allow(unused_imports)]
pub use openapp_widgets_testkit as common;
mod container_key_claim_matches_like_editors;
mod editor_input_layout;
mod editor_key_claims;
mod menu_content_width;
mod modal_initial_focus;
mod multiline_editor;

// AP#11: MatchScore built by an app matcher + SheetEditSession::field_version_signal, from outside the crate.
mod match_score_and_sheet_field_version_from_outside_the_crate;

mod parked_modal_tab_layout;
mod sheet_borders_projection;
mod sheet_cell_actions;
mod sheet_context;

mod chart_kind_builders_refuse_other_kinds;
mod clickable_container_is_a_control;
mod column_view_never_rewrites_a_bound_selection;
mod detached_presenter_keeps_the_idle_skip;
mod disclosure_group_has_one_binding;
mod first_invalid_focus_reports_no_error;
mod form_dialog_apply_keeps_bound_values;
mod form_draft_checks_error_targets;
mod form_error_summary_tab_stop;
mod menu_policy_names_what_it_does;
mod multiline_editor_tab_contract;
mod number_field_binds_plain_numbers;
mod pickers_bind_and_style_alike;
mod property_editor_apply;
mod public_baseline;
mod rich_doc_table_doors_address_by_block_id;
mod rich_doc_table_doors_respect_read_only;
mod rich_text_handles_format;
mod shared_doc_undo_survives_sibling_edits;
#[path = "../support/sheet_policy.rs"]
mod sheet_policy;
mod sidebar_width_bounds_are_one_call;
mod splash_screen_requires_a_size;
mod toast_queue_mounts_twice;
mod token_handle_from_a_field_is_live_at_once;
mod validation_summary_row_is_the_catalogs;
mod volatile_mapping_keeps_the_geometry_gate;

mod projected_values;

mod action_controls;
mod focus_commands_are_last_wins;
// Toolbar children are centred on whole pixel rows.
mod toolbar_children_start_on_whole_pixel_rows;
