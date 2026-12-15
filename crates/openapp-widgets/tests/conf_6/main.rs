//! Style conformance family six: the declared scroll viewport's arms (w5-14a
//! wheel, w5-14b content, w5-14c thumb, w5-81 appearance flash, w5-110
//! corner, w5-111 oversized reveal, w5-104 scrolled-content clip, w6-05a row pointer producer), split from `conf_5` (line cap) without changing tests.
#[allow(dead_code)] // some users of these helpers are not in this repository
#[path = "../support/source_tree.rs"]
mod rda_source;
pub use openapp_widgets_testkit as common;
mod conf_observed_app_forwards_every_callback;
mod conf_outline_reference_controls;
mod conf_w402_worker_behavior;
mod conf_w403_live_root_behavior;
#[allow(dead_code)] // some users of these helpers are not in this repository
#[path = "../support/scroll_geometry_fixture.rs"]
mod scroll_geometry_fixture;
