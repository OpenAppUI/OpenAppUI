//! Style conformance family four; split by w3-17 §6 without changing tests.
pub use openapp_widgets_testkit as common;
mod conf_w308_rtl_sweep;
mod conf_w309_coherent_fixtures;
mod conf_w309_fixture_pipeline;
mod conf_w606b8_detached_flow;
mod conf_w606b8_detached_mount;
mod conf_w606b8_fixture_doors;
mod conf_w606b8_lazy_fixture;
mod conf_w606b8_property_persistence;
mod conf_w702_composite_cost;
mod conf_w702_paragraph_door;
mod conf_w702_text_phase;
mod conf_w704_calendar_selected_part;
#[allow(dead_code, unused_imports)]
#[path = "../style_support/mod.rs"]
mod style_support;
mod w601602_capture_support;
mod w601602_rtl_capture_support;
mod w601602_tab_capture_support;
