//! Workspace-only plumbing — **OUTSIDE semver**.
//!
//! The release ships ONE package; the sub-crates are internal and pinned with
//! `=`. This module is the seam a sibling crate reaches that an app never
//! sees: the umbrella does not re-export it (pinned by
//! `tests/misc_13/conf_foreign_crates_off_the_umbrella.rs`), it is
//! `#[doc(hidden)]`, and its shape changes whenever a variant is added.
//!
//! **Why it exists — growable enums are matched only at home (policy P1).**
//! [`TextAlign`], [`TextDecoration`], [`TextTransform`], [`FontStyle`],
//! [`MotionEasing`] and [`Dimension`] are `#[non_exhaustive]` input enums. A
//! sibling crate that turns one into a type this crate cannot see (a Skia
//! paragraph enum, a taffy length, the animation engine's curve) would need a
//! wildcard arm, and a wildcard arm hides the next variant. Instead, the
//! sibling fills in a table with ONE FIELD PER VARIANT and this crate does the
//! match (`TextAlignTable::pick` and friends). A new variant is a new field,
//! so every table literal in the workspace stops compiling until it says what
//! the new variant becomes — the compile-time exhaustiveness the framework's
//! own code keeps while an app's `match` needs no change.

use crate::{Dimension, FontStyle, MotionEasing, TextAlign, TextDecoration, TextTransform};

/// One value per [`TextAlign`] variant; [`Self::pick`] selects by alignment.
#[derive(Clone, Copy, Debug)]
pub struct TextAlignTable<T> {
    /// For [`TextAlign::Start`].
    pub start: T,
    /// For [`TextAlign::Center`].
    pub center: T,
    /// For [`TextAlign::End`].
    pub end: T,
    /// For [`TextAlign::Justify`].
    pub justify: T,
}

impl<T> TextAlignTable<T> {
    /// The entry for `align`.
    pub fn pick(self, align: TextAlign) -> T {
        match align {
            TextAlign::Start => self.start,
            TextAlign::Center => self.center,
            TextAlign::End => self.end,
            TextAlign::Justify => self.justify,
        }
    }
}

/// One value per [`TextDecoration`] variant; [`Self::pick`] selects.
#[derive(Clone, Copy, Debug)]
pub struct TextDecorationTable<T> {
    /// For [`TextDecoration::None`].
    pub none: T,
    /// For [`TextDecoration::Underline`].
    pub underline: T,
    /// For [`TextDecoration::Strikethrough`].
    pub strikethrough: T,
}

impl<T> TextDecorationTable<T> {
    /// The entry for `decoration`.
    pub fn pick(self, decoration: TextDecoration) -> T {
        match decoration {
            TextDecoration::None => self.none,
            TextDecoration::Underline => self.underline,
            TextDecoration::Strikethrough => self.strikethrough,
        }
    }
}

/// One value per [`TextTransform`] variant; [`Self::pick`] selects.
#[derive(Clone, Copy, Debug)]
pub struct TextTransformTable<T> {
    /// For [`TextTransform::None`].
    pub none: T,
    /// For [`TextTransform::Uppercase`].
    pub uppercase: T,
    /// For [`TextTransform::Lowercase`].
    pub lowercase: T,
    /// For [`TextTransform::Capitalize`].
    pub capitalize: T,
}

impl<T> TextTransformTable<T> {
    /// The entry for `transform`.
    pub fn pick(self, transform: TextTransform) -> T {
        match transform {
            TextTransform::None => self.none,
            TextTransform::Uppercase => self.uppercase,
            TextTransform::Lowercase => self.lowercase,
            TextTransform::Capitalize => self.capitalize,
        }
    }
}

/// One value per [`FontStyle`] variant; [`Self::pick`] selects.
#[derive(Clone, Copy, Debug)]
pub struct FontStyleTable<T> {
    /// For [`FontStyle::Normal`].
    pub normal: T,
    /// For [`FontStyle::Italic`].
    pub italic: T,
}

impl<T> FontStyleTable<T> {
    /// The entry for `style`.
    pub fn pick(self, style: FontStyle) -> T {
        match style {
            FontStyle::Normal => self.normal,
            FontStyle::Italic => self.italic,
        }
    }
}

/// One value per [`MotionEasing`] variant; [`Self::pick`] selects.
#[derive(Clone, Copy, Debug)]
pub struct MotionEasingTable<T> {
    /// For [`MotionEasing::Linear`].
    pub linear: T,
    /// For [`MotionEasing::EaseIn`].
    pub ease_in: T,
    /// For [`MotionEasing::EaseOut`].
    pub ease_out: T,
    /// For [`MotionEasing::EaseInOut`].
    pub ease_in_out: T,
}

impl<T> MotionEasingTable<T> {
    /// The entry for `easing`.
    pub fn pick(self, easing: MotionEasing) -> T {
        match easing {
            MotionEasing::Linear => self.linear,
            MotionEasing::EaseIn => self.ease_in,
            MotionEasing::EaseOut => self.ease_out,
            MotionEasing::EaseInOut => self.ease_in_out,
        }
    }
}

/// Lower a [`Dimension`] into another crate's length type: `px` gets a
/// [`Dimension::Px`] value, `percent` a [`Dimension::Percent`] fraction, and
/// `auto` stands for [`Dimension::Auto`]. Values are passed as stored (not
/// finitized). The conversion onto `taffy`'s length types in `openapp-widget`
/// goes through here; a new variant is a new parameter.
pub fn lower_dimension<T>(
    dimension: Dimension,
    px: impl FnOnce(f32) -> T,
    percent: impl FnOnce(f32) -> T,
    auto: impl FnOnce() -> T,
) -> T {
    match dimension {
        Dimension::Px(v) => px(v),
        Dimension::Percent(f) => percent(f),
        Dimension::Auto => auto(),
    }
}
