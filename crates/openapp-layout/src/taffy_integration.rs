//! The flex vocabulary this crate lowers onto `taffy`.
//!
//! Following the public API discipline, nothing
//! `taffy::*` ever appears in a `pub` signature. The three enums are
//! [`openapp_geo`]'s: ONE flex vocabulary,
//! defined at the bottom of the graph, which this crate and `openapp-widget`
//! both lower in their own `taffy` edge.

pub use openapp_geo::{AlignItems, FlexDirection, JustifyContent};
