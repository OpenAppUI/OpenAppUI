//! Style conformance family eight: split from conf_7 at the 8500-line cap.
#[path = "../support/source_tree.rs"]
mod rda_source;
pub use openapp_widgets_testkit as common;
mod conf_w5100_primary_selected;
#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;

mod conf_w5201_optional_number;
mod conf_w721b_the_chrome_hooks_are_retired;

mod conf_u45_one_context_menu_capability;

mod conf_u409_column_doors;

// U4-9: moved from conf_6 before its call-graph repair, under the family cap.
mod conf_w607b_one_row_vocabulary;

mod conf_u410_axis_foundation;
mod conf_u42_rects_foundation;

mod conf_u410_strip_cursor;

mod conf_u4_6a_one_popup_when;
mod conf_w5206_a_host_width_is_declared;
mod conf_w531_one_tooltip_door;

mod conf_u42_strip_items;

mod conf_u42b_breadcrumb_items;

mod conf_b27_mounted_chip_group;

mod conf_b30_tree_ax_key;

mod conf_b14_combobox_real_popup;

mod conf_rda0_module_ownership;

// Heat 1 lane D (hunt U6-12): value controls bind one way.
mod conf_h1_value_controls_bind_one_way;

// Heat 1 lane B — U5-5 / U6-10 / U5-7 source arms.
mod conf_h1_u55_two_state_chrome_reads_roles;

mod conf_h1_u57_find_bar_chrome_from_the_packs;

// Heat 1 / U6-9: every spoken word (AX name/value) is the catalog's.
mod conf_h1_u69_spoken_values_are_the_catalogs;

// Heat 1 consolidation: moved from conf_3, which sat at 8,588 lines (over the 8,500 family cap) on the heat-1 base.

mod conf_h2_u5_15_dump_policy;
#[path = "../support/w606_source_census.rs"]
#[allow(dead_code)]
mod w606_source_census;

// Heat 2 / U6-1 a: one civil date/time family, one arithmetic (source arm).

// Heat 2 / U5-6: grid rows keyed, grid roles stamped in collection_a11y.rs (source arm).

// Heat 3 / U6-1 b: the Value date arms carry the civil family (source arm).
mod conf_h3_u61b_typed_value_arms;

// Heat 3 / U5-11 B: a row's hover rung follows the theme's hover wash, ordered below the quiet selection.
mod conf_h3_u511b_row_hover_follows_the_wash;

// Heat 3 / U5-1 b1/b2/c: Renderable is paint-only (source arms).

// Heat 3 / U5-1: moved from conf_7, which crossed the 8,500-line family cap.
mod conf_w401_commit_inputs;

mod conf_chart_b_bubbles;
mod conf_chart_b_labels_and_title;
mod conf_chart_b_other_basket;
mod conf_chart_b_radial_and_scatter;

// Launch-widgets heat, lane B: alert / confirm — every ending answers once, destructive Return cancels, AX AlertDialog, RTL row.
mod conf_launch_b_alert_confirm;

// The crate's docs describe the code as it is now (source arms).

// One modal card layout for the five modal dialogs.
mod conf_modal_card_layout;
