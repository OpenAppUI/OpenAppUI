//! `StyledTextModel` — the rich-text trait root.
//!
//! [`StyledTextModel`] is an **additive extension** of [`TextModel`]: it adds
//! per-range styling without any change to `TextModel`,
//! [`GapBuffer`](crate::GapBuffer), or
//! [`EditHistory<M>`](crate::edit_history::EditHistory). Existing `TextModel`
//! impls keep compiling; they simply do not also impl `StyledTextModel`.
//!
//! # Concrete [`BytePos`], no associated `type Pos`
//!
//! Every position in this trait is a concrete [`BytePos`], **not** a generic
//! associated `Pos`. The supertrait `TextModel` is already hard-committed to
//! `BytePos` (`len() -> BytePos`, `text_slice(Range<BytePos>)`,
//! `replace(Range<BytePos>) -> Result<BytePos, _>`; `BytePos(pub usize)` at
//! `caret.rs`), so a generic `Pos` on the subtrait would buy nothing while the
//! supertrait is BytePos-locked — and an associated-type *default*
//! (`type Pos = BytePos`) is unstable on stable Rust (E0658, rust-lang issue
//! #29661). The trait keeps its OTHER associated type
//! [`Style`](StyledTextModel::Style) (`Clone + PartialEq + 'static`, no
//! default — the impl chooses it; `StyledString` binds it to `RichStyle`). The
//! `PartialEq` bound is load-bearing: the run-merge contract below coalesces
//! adjacent runs whose `Style` values are equal.
//!
//! The IME / AX seams on `TextModel` keep their raw `Range<usize>` (the
//! winit / `NSTextInput` boundary) — the `BytePos` rule does not touch them.
//!
//! # Run-merging contract
//!
//! On [`replace_styled`](StyledTextModel::replace_styled) and
//! [`set_style`](StyledTextModel::set_style), an impl MUST:
//! - coalesce adjacent runs whose [`Style`](StyledTextModel::Style) values are
//!   `PartialEq`-equal,
//! - remove zero-length runs,
//! - preserve grapheme alignment of run boundaries.
//!
//! These are the invariants the run-merge / grapheme-alignment proptests
//! assert against the concrete `StyledString` impl.

use crate::caret::BytePos;
use crate::model::TextModel;
use core::any::Any;
use core::ops::Range;

/// Extension of [`TextModel`] that tracks per-range styles.
///
/// Every position in the document has a defined style; styled runs are merged
/// on edit; the trait composes with the `Caret` / IME / find pipeline
/// unchanged. The associated [`Style`](Self::Style) type is
/// owned by the impl — apps shipping rich text define their own `Style`
/// (font / weight / color / decoration / link) to match their data model.
///
/// **Positions are concrete [`BytePos`]** (there is no associated
/// `type Pos`). See the [module docs](self) for the rationale.
///
/// User-implementable: required `Style`, `runs_in`, `replace_styled`, `set_style`, `style_at`, `boundary_insertion_style`; every other item has a default.
pub trait StyledTextModel: TextModel {
    /// User-defined style type. Common shape: a struct of font + weight +
    /// slant + decoration + color + link target. Must be `Clone + PartialEq`
    /// so style-run merging can detect equality, and `'static` so an erased
    /// run payload outlives any single borrow.
    type Style: Clone + PartialEq + 'static;

    /// Iterate styled runs intersecting `range`. Each run's
    /// `(Range<BytePos>, &Style)` is grapheme-aligned (no run boundary splits
    /// an emoji ZWJ sequence). Implementations may return runs in any order;
    /// the framework sorts.
    #[rustfmt::skip]
    fn runs_in(&self, range: Range<BytePos>) -> Box<dyn Iterator<Item = (Range<BytePos>, &Self::Style)> + '_>;

    /// Replace `range` with `text`, applying `style` to the inserted span.
    /// Adjacent same-style runs MUST merge; empty runs MUST be removed.
    /// Returns the new cursor position (typically `range.start + text.len()`).
    fn replace_styled(&mut self, range: Range<BytePos>, text: &str, style: Self::Style) -> BytePos;

    /// Apply `style` to `range` without changing text. Adjacent same-style
    /// runs merge; the operation is idempotent.
    fn set_style(&mut self, range: Range<BytePos>, style: Self::Style);

    /// Style applied at a specific byte position. Used by the caret to compute
    /// the "active style" for boundary insertion.
    fn style_at(&self, pos: BytePos) -> &Self::Style;

    /// Style applied to text typed at the boundary between two runs, per the
    /// supplied [`BoundaryInsertionStyle`] mode. No default body — the impl
    /// resolves left-run / right-run / active per its own run storage.
    fn boundary_insertion_style(&self, pos: BytePos, mode: BoundaryInsertionStyle) -> Self::Style;
}

/// Which run's style new text adopts when typed at a boundary between two runs.
///
/// Consumed by [`StyledTextModel::boundary_insertion_style`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum BoundaryInsertionStyle {
    /// Adopt the style of the run immediately *before* the boundary (left-bias).
    LeftRun,
    /// Adopt the style of the run immediately *after* the boundary (right-bias).
    RightRun,
    /// Adopt the caret's currently-active style (e.g. a just-toggled bold).
    Active,
}

/// Lower-level **escape hatch** for apps whose styling is dynamically shaped
/// (e.g. JSON-style metadata) and find the static associated
/// [`StyledTextModel::Style`] rigid.
///
/// Where [`StyledTextModel`] fixes one statically-typed `Style` per impl, this
/// sibling trait fixes the run payload to an erased `Box<dyn Any>` that the
/// leaf downcasts. Loses static typing; unblocks hot-pluggable schema. The
/// `Box<dyn TextModel>` widget registry only ever needs the object-safe base
/// `TextModel`, never `dyn StyledTextModel` — so this static-vs-dynamic split
/// costs nothing at the registry boundary.
///
/// The method spelling mirrors [`StyledTextModel`] with a `dyn_` prefix and the
/// `Box<dyn Any>` style payload substituted for `Self::Style`.
///
/// User-implementable: required `dyn_runs_in`, `dyn_replace_styled`, `dyn_set_style`, `dyn_style_at`, `dyn_boundary_insertion_style`; every other item has a default.
pub trait DynStyledTextModel: TextModel {
    /// Erased twin of [`StyledTextModel::runs_in`]: each run carries a
    /// `&Box<dyn Any>` the caller downcasts to its app-specific style type.
    #[allow(clippy::type_complexity)]
    fn dyn_runs_in(
        &self,
        range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &Box<dyn Any>)> + '_>;

    /// Erased twin of [`StyledTextModel::replace_styled`].
    fn dyn_replace_styled(
        &mut self,
        range: Range<BytePos>,
        text: &str,
        style: Box<dyn Any>,
    ) -> BytePos;

    /// Erased twin of [`StyledTextModel::set_style`].
    fn dyn_set_style(&mut self, range: Range<BytePos>, style: Box<dyn Any>);

    /// Erased twin of [`StyledTextModel::style_at`].
    fn dyn_style_at(&self, pos: BytePos) -> &Box<dyn Any>;

    /// Erased twin of [`StyledTextModel::boundary_insertion_style`].
    fn dyn_boundary_insertion_style(
        &self,
        pos: BytePos,
        mode: BoundaryInsertionStyle,
    ) -> Box<dyn Any>;
}

/// The `BoundaryInsertionStyle` totality witness, moved here from
/// `tests/harden/harden_p6_trait_surfaces.rs` (api-h2 lane E2): the enum is
/// `#[non_exhaustive]` (P1), so only this crate can still match it without a
/// `_` arm.
#[cfg(test)]
mod boundary_mode_totality {
    use super::BoundaryInsertionStyle;

    /// Type-level exhaustiveness: this match (no `_` arm) compiles ONLY while
    /// the variant set is exactly {LeftRun, RightRun, Active}. Adding a 4th
    /// variant breaks it (E0004); removing one breaks the arm. It round-trips
    /// each variant to a stable discriminant tag.
    fn boundary_mode_tag(mode: BoundaryInsertionStyle) -> u8 {
        match mode {
            BoundaryInsertionStyle::LeftRun => 0,
            BoundaryInsertionStyle::RightRun => 1,
            BoundaryInsertionStyle::Active => 2,
        }
    }

    #[test]
    fn boundary_insertion_style_has_exactly_three_variants() {
        let tags = [
            boundary_mode_tag(BoundaryInsertionStyle::LeftRun),
            boundary_mode_tag(BoundaryInsertionStyle::RightRun),
            boundary_mode_tag(BoundaryInsertionStyle::Active),
        ];
        assert_eq!(tags, [0, 1, 2], "the three variants must be distinct");
    }
}
