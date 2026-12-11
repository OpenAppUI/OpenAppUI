// style_support and styleable_roster each load canvas_editor_fixtures.rs; the
// two copies are independent fixture factories, so the duplicate is harmless.
#![allow(clippy::duplicate_mod)]
//! Style conformance family four; split by w3-17 §6 without changing tests.
#[allow(unused_imports)]
#[path = "../support/source_tree.rs"]
mod rda_source;
pub use openapp_widgets_testkit as common;
#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;
use style_support::census_identities;
mod conf_disabled_inherited_look;
mod conf_disabled_producer;
mod conf_range_surface_frames;
mod conf_style_token_readers;
mod conf_styleable_ranges;
mod conf_token_part_padding;
mod conf_token_state_scale;
mod conf_w307_row_eligibility;
mod conf_w307_row_navigation;
