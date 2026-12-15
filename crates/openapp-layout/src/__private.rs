//! Workspace-only plumbing — **OUTSIDE semver**.
//!
//! The release ships ONE package; the sub-crates are internal and pinned with
//! `=`. This module is the seam a sibling crate reaches that an app never
//! sees: the umbrella does not re-export it (pinned by
//! `tests/misc_13/conf_foreign_crates_off_the_umbrella.rs`), it is
//! `#[doc(hidden)]`, and its shape changes whenever a variant is added.
//!
//! **Why it exists — growable enums are matched only at home (policy P1).**
//! [`GridTrack`] is a `#[non_exhaustive]` input enum. `openapp-widgets` turns
//! it into the `openapp_widget` grid contribution type, which this crate cannot
//! name (`openapp-widget` sits above it). Instead of a wildcard arm there
//! (which would lay a new track out as the default, silently), the consumer
//! hands one closure per variant and this crate does the match. A new variant
//! is a new parameter, so every consumer stops compiling until it says what
//! the new variant becomes.

use crate::GridTrack;

/// Lower a [`GridTrack`] into another crate's track type: `px` gets a
/// [`GridTrack::Px`] value, `fr` a [`GridTrack::Fr`] value, `auto` stands for
/// [`GridTrack::Auto`], and `min_max` gets the two bounds of a
/// [`GridTrack::MinMax`] (the caller recurses, and bounds the depth). Values
/// are passed as stored (not finitized). A new variant is a new parameter.
pub fn lower_grid_track<T>(
    track: &GridTrack,
    px: impl FnOnce(f32) -> T,
    fr: impl FnOnce(f32) -> T,
    auto: impl FnOnce() -> T,
    min_max: impl FnOnce(&GridTrack, &GridTrack) -> T,
) -> T {
    match track {
        GridTrack::Px(v) => px(*v),
        GridTrack::Fr(v) => fr(*v),
        GridTrack::Auto => auto(),
        GridTrack::MinMax(min, max) => min_max(min, max),
    }
}
