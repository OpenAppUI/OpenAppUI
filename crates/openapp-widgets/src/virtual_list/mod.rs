//! A bounded virtualized list over tracked model reads.
//! A single widget prepares visible rows and shares ordinary signal-driven
//! invalidation with model-derived consumers, selection and scrolling.

pub mod widget;

pub use widget::{virtual_list, VirtualList};
