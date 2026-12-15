//! `BoxConstraints` — re-exported from `openapp-geo`.
//!
//! `BoxConstraints` lives in `openapp-geo` because the
//! type is consumed by non-layout crates (`openapp-paint`'s public API
//! references it for image bounds). The `openapp-layout` crate
//! re-exports for spec compatibility (CRATES.md:855
//! `pub use constraints::BoxConstraints;`) and to give layout-using
//! widgets a single `use openapp_layout::*;` import.
//!
//! Re-exporting an `openapp-*` crate type is permitted under the public
//! API discipline.
//!
//! `BoxConstraints::constrain` already handles `NaN`,
//! negative, infinity, and malformed `max < min`.
//! This module adds NO new constraints behavior — only the re-export.

pub use openapp_geo::BoxConstraints;
