//! Style conformance family six: the declared scroll viewport's arms (w5-14a
//! wheel, w5-14b content, w5-14c thumb, w5-81 appearance flash, w5-110
//! corner, w5-111 oversized reveal, w5-104 scrolled-content clip, w6-05a row pointer producer), split from `conf_5` (line cap) without changing tests.
pub use openapp_widgets_testkit as common;
mod conf_w403_live_roots_iterator;
mod conf_w403_visual_order;
mod conf_w406_part_box_parity;
mod conf_w5111_an_oversized_reveal_moves_only_from_outside;
mod conf_w5173_time_spacing;
mod conf_w5186_merged_cell_paint;
mod conf_w597_builder_order;
// w6-04a1 — one editor typography resolver + the hoisted helpers.
mod conf_w604a1_one_editor_typography;
mod conf_w607a_one_tree_contract;
mod conf_w715_viewport_writes_go_through_the_engine;
