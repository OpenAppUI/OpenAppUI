//! Consolidated test target `e2e_2`: end-to-end widget witnesses split off
//! `e2e_1` at the 5000-line chunk rule (`consolidate_tests.py --max-lines
//! 5000`, alphabetical) — text-tier editing (Card X4: context-menu clipboard
//! actions, undo funnel, multicursor, visual navigation), dock / spell /
//! clipboard session witnesses, and the theme-scope / selection-pair style
//! witnesses — driven over the real widget → runtime → App stack.
//!
//! Run one file: `cargo nextest run -p openapp-widgets -E "test(<module>::)"`.

#[allow(unused_imports)]
pub use openapp_widgets_testkit as common;

#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;

mod e2e_container_hover_within;
mod e2e_labeled_names_every_control;

#[cfg(feature = "__test-support")]
mod e2e_t4_menu_clipboard;
#[cfg(feature = "__test-support")]
mod e2e_t4_multicursor_unicode;
#[cfg(feature = "__test-support")]
mod e2e_t4_perf;
#[cfg(feature = "__test-support")]
mod e2e_t4_undo;
#[cfg(feature = "__test-support")]
mod e2e_t4_visual_nav;
mod e2e_theme_scope_reaches_paint;
#[cfg(feature = "__test-support")]
mod e2e_v2_dock_raw_drag;
#[cfg(feature = "__test-support")]
mod e2e_v3_typing_undo;
#[cfg(feature = "__test-support")]
mod e2e_v5_clipboard_transfer;
#[cfg(feature = "__test-support")]
mod e2e_v6_spell_session;
#[cfg(feature = "__test-support")]
mod e2e_w303_selection_pairs;
mod e2e_w320_highlighter_sees_the_theme;
mod e2e_w329_decorations_follow_the_painting_theme;
