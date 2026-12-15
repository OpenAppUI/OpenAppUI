//! [`Chip`] and [`ChipGroup<T>`] — label tokens, and a group that lays out one
//! chip per item of a `Signal<Vec<T>>` and reports removals.

mod chip_widget;
mod group;

pub use chip_widget::{chip, Chip, ChipVariant};
pub use group::{chip_group, ChipGroup};

pub(crate) use group::ChipFocus;
