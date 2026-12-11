//! Consolidated test target `e2e_1`: end-to-end widget witnesses for the
//! 2026-09-02 codebase audit — text-tier editing (Card X4: context-menu
//! clipboard actions, undo funnel + replace-all, replace-undo caret, handle
//! clamping) and Wizard flow control (Card V1/T2, A3-16: Next/Back/Finish/
//! Cancel through the runtime) — driven over the real widget → runtime → App
//! stack.
//!
//! Run one file: `cargo nextest run -p openapp-widgets -E "test(<module>::)"`.

#[allow(unused_imports)]
pub use openapp_widgets_testkit as common;

mod e2e_field_focus_within;
#[cfg(feature = "__test-support")]
mod e2e_geometry_paint_coherence;
#[cfg(feature = "__test-support")]
mod e2e_overlay_cascade;
mod e2e_styleable_slots_reach_paint;
mod e2e_styleable_state_opacity_reaches_the_layer;
mod e2e_t2_wizard_dispatch;
#[cfg(feature = "__test-support")]
mod e2e_t4_handle_clamp;

mod e2e_w5130_every_focus_says_how_it_arrived;
mod e2e_w5130_the_focus_ring_follows_the_input_modality;
mod e2e_w5133_a_key_turns_the_focus_ring_on;
#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;

mod e2e_w5208_active_within;
