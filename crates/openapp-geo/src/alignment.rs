//! Logical 2-D alignment enum.
//!
//! [`Alignment`] is the canonical 2-D alignment type, used by Container
//! `.align()` and Image `.alignment()`. The enum is BiDi-aware — the logical
//! `Start*` / `End*` variants resolve against the
//! base [`LayoutDirection`] via [`Alignment::resolve_directed`] (LTR →
//! Start=Left/End=Right, RTL → Start=Right/End=Left), while the 9 cardinal
//! variants (`TopLeft` / `Center` / `BottomRight` / etc.) are physical and
//! survive direction flips (direction-invariant).
//!
//! The 9-variant enum mirrors CSS `align-self` / `justify-self`
//! grid-cell-alignment shapes. The Image widget paint path consumes the
//! variants to
//! position rendered content within an `ImageFit::Contain` /
//! `ImageFit::ScaleDown` letterbox region.
//!
//! `#[non_exhaustive]` per the workspace's enum-stability convention —
//! downstream code MUST handle the catch-all arm, so a variant can be
//! added without a SemVer break.

use crate::{LayoutDirection, Point, Size};

/// Logical 2-D alignment used to position content within a destination
/// rect.
///
/// Consumed by `Container::align` and
/// `Image::alignment`. BiDi semantics: the
/// logical `Start*` / `End*` variants resolve against the base
/// [`LayoutDirection`] via [`Alignment::resolve_directed`] (under
/// `Ltr`: `Start` → left edge, `End` → right edge; under `Rtl` they
/// swap). The 9 cardinal variants are physical and resolve identically
/// across directions (direction-invariant); the direction-free
/// [`Alignment::resolve`] resolves only the physical variants and is
/// unchanged.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    /// Top-left physical corner — invariant across direction flips.
    TopLeft,
    /// Top-center: top edge, horizontally centered.
    TopCenter,
    /// Top-right physical corner.
    TopRight,
    /// Center-left: vertically centered, left edge.
    CenterLeft,
    /// Geometric center of the destination rect. Default variant.
    #[default]
    Center,
    /// Center-right: vertically centered, right edge.
    CenterRight,
    /// Bottom-left physical corner.
    BottomLeft,
    /// Bottom-center: bottom edge, horizontally centered.
    BottomCenter,
    /// Bottom-right physical corner.
    BottomRight,
    // ── Phase 5.0-i18n C6/B2b (`p5i18n-20`) — logical variants. ──────
    // Additive under `#[non_exhaustive]` (no SemVer break). Their
    // horizontal anchor is resolved against the base [`LayoutDirection`]
    // by [`Alignment::resolve_directed`]; the vertical anchor is
    // direction-free. They have NO direction-free [`Alignment::resolve`]
    // anchor (that method only resolves the physical cardinals) — a
    // logical variant MUST be resolved with a direction.
    /// Logical leading edge, top: `Start` (left under `Ltr`, right under
    /// `Rtl`) + top.
    StartTop,
    /// Logical leading edge, vertically centered: `Start` (left under
    /// `Ltr`, right under `Rtl`) + center.
    StartCenter,
    /// Logical leading edge, bottom: `Start` (left under `Ltr`, right
    /// under `Rtl`) + bottom.
    StartBottom,
    /// Logical trailing edge, top: `End` (right under `Ltr`, left under
    /// `Rtl`) + top.
    EndTop,
    /// Logical trailing edge, vertically centered: `End` (right under
    /// `Ltr`, left under `Rtl`) + center.
    EndCenter,
    /// Logical trailing edge, bottom: `End` (right under `Ltr`, left
    /// under `Rtl`) + bottom.
    EndBottom,
}

impl Alignment {
    /// Direction-free vertical anchor (`ay`) in `[0.0, 1.0]`: `0.0` = top
    /// edge, `0.5` = center, `1.0` = bottom edge.
    ///
    /// Exhaustive over **all** variants (physical and logical) — the
    /// vertical (block) axis is never reversed by [`LayoutDirection`]
    /// (RTL flips only the horizontal/inline axis). This is one of the
    /// two in-crate forcing functions: a future variant added to the enum
    /// fails to compile this match until it is given a vertical band,
    /// rather than getting a silent center fallback.
    #[inline]
    fn vertical_band(self) -> f32 {
        match self {
            Alignment::TopLeft
            | Alignment::TopCenter
            | Alignment::TopRight
            | Alignment::StartTop
            | Alignment::EndTop => 0.0,
            Alignment::CenterLeft
            | Alignment::Center
            | Alignment::CenterRight
            | Alignment::StartCenter
            | Alignment::EndCenter => 0.5,
            Alignment::BottomLeft
            | Alignment::BottomCenter
            | Alignment::BottomRight
            | Alignment::StartBottom
            | Alignment::EndBottom => 1.0,
        }
    }

    /// Does this alignment's horizontal anchor depend on the base
    /// [`LayoutDirection`]? `true` for the 6 logical `Start*` / `End*`
    /// variants, `false` for the 9 physical cardinals.
    ///
    /// For a consumer that has NO direction in hand — it holds content, not a
    /// layout context — a logical variant is not something to resolve with a
    /// default; it is a caller mistake to report. `openapp-paint`'s paragraph
    /// placement asks this and refuses the logical variants rather than
    /// silently meaning LTR.
    ///
    /// Exhaustive over **all** variants — the third of the in-crate forcing
    /// functions: a future variant fails to compile this match until it is
    /// classified.
    #[inline]
    pub fn is_logical(self) -> bool {
        match self {
            Alignment::TopLeft
            | Alignment::TopCenter
            | Alignment::TopRight
            | Alignment::CenterLeft
            | Alignment::Center
            | Alignment::CenterRight
            | Alignment::BottomLeft
            | Alignment::BottomCenter
            | Alignment::BottomRight => false,
            Alignment::StartTop
            | Alignment::StartCenter
            | Alignment::StartBottom
            | Alignment::EndTop
            | Alignment::EndCenter
            | Alignment::EndBottom => true,
        }
    }

    /// Horizontal anchor (`ax`) in `[0.0, 1.0]` resolved against the base
    /// `dir`: `0.0` = left edge, `0.5` = center, `1.0` = right edge.
    ///
    /// The 9 **physical** cardinals ignore `dir` entirely (their `ax` is a
    /// fixed left/center/right). The 6 **logical** variants resolve their
    /// leading/trailing edge against `dir`: a logical `Start` anchors at
    /// `ax = 0.0` (left) under `Ltr` and `ax = 1.0` (right) under `Rtl`;
    /// `End` is the mirror. A residual [`LayoutDirection::Auto`] reaching
    /// geo behaves as the conservative `Ltr` default (resolution happens
    /// upstream; see [`LayoutDirection`]).
    ///
    /// Exhaustive over **all** variants — the second of the two in-crate
    /// forcing functions: a future variant without a horizontal anchor
    /// fails to compile this match.
    #[inline]
    fn horizontal_anchor(self, dir: LayoutDirection) -> f32 {
        // Logical leading-edge anchor: left under Ltr/Auto, right under Rtl.
        let start_ax = if dir.is_rtl() { 1.0 } else { 0.0 };
        // Trailing edge is the mirror.
        let end_ax = 1.0 - start_ax;
        match self {
            Alignment::TopLeft | Alignment::CenterLeft | Alignment::BottomLeft => 0.0,
            Alignment::TopCenter | Alignment::Center | Alignment::BottomCenter => 0.5,
            Alignment::TopRight | Alignment::CenterRight | Alignment::BottomRight => 1.0,
            Alignment::StartTop | Alignment::StartCenter | Alignment::StartBottom => start_ax,
            Alignment::EndTop | Alignment::EndCenter | Alignment::EndBottom => end_ax,
        }
    }

    /// Normalized `(ax, ay)` anchor offsets in `[0.0, 1.0]` for this
    /// alignment under the given base direction: `0.0` = leading/top edge,
    /// `1.0` = trailing/bottom edge, `0.5` = center.
    ///
    /// Logical and physical variants share this one math path — only the
    /// horizontal anchor of the logical variants depends on `dir` (via
    /// `Self::horizontal_anchor`); the vertical band is always
    /// direction-free (via `Self::vertical_band`). The physical-only
    /// direction-free [`Self::resolve`] resolves the same `(ax, ay)` with
    /// the `Ltr` default.
    /// This alignment mirrored across the vertical axis: the physical left and
    /// right variants swap (`TopLeft` ↔ `TopRight`, …); the centred column and
    /// every logical `Start*` / `End*` variant are unchanged (a logical
    /// variant mirrors through the [`LayoutDirection`] it is resolved with).
    /// An alignment written for a left-to-right window, mirrored, is where it
    /// stands in a right-to-left one.
    pub fn mirrored_horizontally(self) -> Self {
        match self {
            Alignment::TopLeft => Alignment::TopRight,
            Alignment::TopRight => Alignment::TopLeft,
            Alignment::CenterLeft => Alignment::CenterRight,
            Alignment::CenterRight => Alignment::CenterLeft,
            Alignment::BottomLeft => Alignment::BottomRight,
            Alignment::BottomRight => Alignment::BottomLeft,
            Alignment::TopCenter
            | Alignment::Center
            | Alignment::BottomCenter
            | Alignment::StartTop
            | Alignment::StartCenter
            | Alignment::StartBottom
            | Alignment::EndTop
            | Alignment::EndCenter
            | Alignment::EndBottom => self,
        }
    }

    #[inline]
    fn anchor_directed(self, dir: LayoutDirection) -> (f32, f32) {
        (self.horizontal_anchor(dir), self.vertical_band())
    }

    /// Direction-free `(ax, ay)` for the **physical** variants — the `Ltr`
    /// default. Preserved as the anchor the direction-free [`Self::resolve`]
    /// reads; for a physical cardinal it is independent of direction, so the
    /// `Ltr` resolution is exact.
    #[inline]
    fn anchor(self) -> (f32, f32) {
        self.anchor_directed(LayoutDirection::Ltr)
    }

    /// Resolve the top-left [`Point`] at which a `child` of the given size is
    /// placed inside a `parent` of the given size, relative to the parent's
    /// origin `(0, 0)`.
    ///
    /// The offset is `(parent - child) * anchor` component-wise — the
    /// canonical 2-D alignment formula. Callers add the parent's own origin
    /// to translate into absolute coordinates.
    ///
    /// This is the geo-level home of the contract previously duplicated in
    /// `openapp-widgets` (`Image` paint path, `ImageFit::Contain` /
    /// `ScaleDown`).
    ///
    /// # Degenerate inputs
    ///
    /// Pure IEEE-754 `f32` arithmetic, no clamping: a child larger than the
    /// parent yields a negative (overhanging) offset, and non-finite extents
    /// propagate (`NaN`/`±∞`) rather than panic. An infinite parent extent
    /// against a zero anchor component is `∞ * 0.0 == NaN`.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Alignment, Point, Size};
    ///
    /// let parent = Size { width: 200.0, height: 100.0 };
    /// let child = Size { width: 100.0, height: 40.0 };
    /// // Center splits the (100, 60) slack.
    /// assert_eq!(
    ///     Alignment::Center.resolve(parent, child),
    ///     Point::new (  50.0,  30.0 ),
    /// );
    /// // TopLeft pins at the parent origin.
    /// assert_eq!(
    ///     Alignment::TopLeft.resolve(parent, child),
    ///     Point::new (  0.0,  0.0 ),
    /// );
    /// ```
    #[inline]
    pub fn resolve(self, parent: Size, child: Size) -> Point {
        let (ax, ay) = self.anchor();
        Point::new(
            (parent.width - child.width) * ax,
            (parent.height - child.height) * ay,
        )
    }

    /// Resolve physical alignment with nonnegative, finite slack. Oversized
    /// content keeps the leading origin; its size and clipping policy are
    /// unchanged. Use the signed resolver when centered overflow is intended.
    #[inline]
    pub fn resolve_clamped(self, parent: Size, child: Size) -> Point {
        let offset = self.resolve(parent, child);
        Point::new(
            crate::finitize_length(offset.x),
            crate::finitize_length(offset.y),
        )
    }

    /// **Direction-aware resolve.**
    ///
    /// The top-left [`Point`] at which a `child` of the given size is placed
    /// inside a `parent` of the given size, with the **logical** `Start*` /
    /// `End*` variants resolved against the base [`LayoutDirection`] `dir`.
    ///
    /// - **Logical** variants: a `Start` anchors the **leading** horizontal
    ///   edge (left under `Ltr`, right under `Rtl`); `End` the trailing edge
    ///   (the mirror). The vertical band is direction-free.
    /// - **Physical** variants (the 9 cardinals): `dir` is ignored entirely —
    ///   `resolve_directed(physical, .., dir)` is **byte-identical** across
    ///   all directions, and `resolve_directed(physical, .., Ltr)` equals the
    ///   direction-free [`Self::resolve`] (the physical anchor is the `Ltr`
    ///   default, which is direction-invariant for a cardinal).
    /// - A residual [`LayoutDirection::Auto`] reaching geo behaves as the
    ///   conservative `Ltr` default (resolution to a concrete base direction
    ///   happens upstream of geo via the override `>` locale-default chain).
    ///
    /// Logical and physical share the **same** `(parent − child) * anchor`
    /// math — only the logical horizontal anchor branches on `dir`, so the
    /// two code paths cannot drift.
    ///
    /// # Example
    ///
    /// ```
    /// use openapp_geo::{Alignment, LayoutDirection, Point, Size};
    ///
    /// let parent = Size { width: 200.0, height: 100.0 };
    /// let child = Size { width: 60.0, height: 20.0 };
    /// // Logical Start anchors LEFT under Ltr, RIGHT under Rtl.
    /// assert_eq!(
    ///     Alignment::StartCenter.resolve_directed(parent, child, LayoutDirection::Ltr),
    ///     Point::new (  0.0,  40.0 ),
    /// );
    /// assert_eq!(
    ///     Alignment::StartCenter.resolve_directed(parent, child, LayoutDirection::Rtl),
    ///     Point::new (  140.0,  40.0 ),
    /// );
    /// // Physical cardinals are direction-invariant.
    /// assert_eq!(
    ///     Alignment::TopRight.resolve_directed(parent, child, LayoutDirection::Rtl),
    ///     Alignment::TopRight.resolve(parent, child),
    /// );
    /// ```
    #[inline]
    pub fn resolve_directed(self, parent: Size, child: Size, dir: LayoutDirection) -> Point {
        let (ax, ay) = self.anchor_directed(dir);
        Point::new(
            (parent.width - child.width) * ax,
            (parent.height - child.height) * ay,
        )
    }
}
