//! C table feature witnesses on the integrated document contract.
#![forbid(unsafe_code)]
pub use openapp_widgets_testkit as common;
mod rda_feature_a_paragraph_style_contract;
mod rda_feature_a_paragraph_styles;
#[cfg(feature = "skia")]
mod rda_feature_b_spacing_placement;
mod rda_feature_d_common_ax;
