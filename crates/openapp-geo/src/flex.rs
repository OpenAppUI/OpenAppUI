//! The flex vocabulary: main axis, cross-axis alignment and main-axis
//! distribution of a flex container.
//!
//! Defined ONCE, here at the bottom of the graph, because both of its
//! consumers sit above this crate and neither depends on the other:
//! `openapp-layout` lowers these onto `taffy` for the detached solve, and
//! `openapp-widget`'s connected tree lowers them from a widget's
//! `TaffyStyleContribution::FlexContainer`.
//!
//! Nothing `taffy::*` appears here or in any `pub` signature (Q38): the
//! three enums are the framework's own words, and each lowering lives in
//! the crate that owns the `taffy` edge.

/// Direction children flow in a flex container (the main axis).
///
/// The *logical* `Row` → right-to-left reversal under
/// [`LayoutDirection::Rtl`](crate::LayoutDirection::Rtl) is NOT a separate
/// `RowReverse` variant: the lowering selects the underlying reversed
/// direction for a logical `Row` under `Rtl` (the embedder owns the reversal;
/// `taffy` has no native RTL). `Column` is direction-invariant.
///
/// Growable (`#[non_exhaustive]`): an app builds it and never matches on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FlexDirection {
    /// Children flow along the inline axis (left-to-right under `Ltr`).
    Row,
    /// Children flow top-to-bottom along the main axis.
    Column,
}

/// Cross-axis alignment of children in a flex container.
///
/// Growable (`#[non_exhaustive]`): the baseline alignments (`Baseline`,
/// `FirstBaseline`, `LastBaseline`) are the expected additions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AlignItems {
    /// Pack children at the start of the cross axis.
    Start,
    /// Center children on the cross axis.
    Center,
    /// Pack children at the end of the cross axis.
    End,
    /// Stretch children to fill the cross axis.
    Stretch,
}

/// Main-axis distribution of children in a flex container.
///
/// All six CSS main-axis distributions are shipped. Growable
/// (`#[non_exhaustive]`) because the underlying engine carries further modes
/// (`Stretch`, and the flex-relative `FlexStart` / `FlexEnd`) this vocabulary
/// deliberately does not surface, not because any distribution is deferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum JustifyContent {
    /// Pack children at the start of the main axis.
    Start,
    /// Center children on the main axis.
    Center,
    /// Pack children at the end of the main axis.
    End,
    /// Distribute remaining space between children (no leading or
    /// trailing space).
    SpaceBetween,
    /// Distribute remaining space *around* each child: every child gets an
    /// equal share of space on BOTH of its sides, so adjacent children are
    /// separated by a full share while the leading and trailing edges carry
    /// a HALF share each.
    ///
    /// With `n` children and `free` main-axis slack, each child is padded by
    /// `free / n / 2` on each side — leading edge `free / n / 2`, inter-child
    /// gap `free / n`, trailing edge `free / n / 2`.
    SpaceAround,
    /// Distribute remaining space so that the gaps are *all equal*,
    /// including the leading and trailing edges.
    ///
    /// With `n` children and `free` main-axis slack, all `n + 1` gaps
    /// (before the first child, between each adjacent pair, and after the
    /// last child) are exactly `free / (n + 1)`.
    SpaceEvenly,
}
