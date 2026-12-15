//! [`Spacer`] — flex-grow filler with no paint.
//!
//! Two construction modes:
//!
//! - [`spacer()`] — consumes all remaining flex-grow space along the
//!   parent's main axis. Its base size is zero, so it claims no main-axis
//!   space up front; it grows through the `flex_grow: 1.0` its own layout
//!   contribution sets, which leaves its siblings at their intrinsic size.
//! - [`spacer_of(n)`] — fixed size `n` along the parent's main axis (its
//!   layout contribution sets `n` on the cross axis too). The widget paints
//!   nothing.
//!
//! All Spacers report `is_focusable() -> false`.

use openapp_geo::WidgetId;
use openapp_widget::{PaintCtx, Renderable, Widget};

/// Flex-grow filler. With [`spacer`], fills available space on the
/// parent's main axis. With [`spacer_of`], fixed size `n` logical
/// pixels.
///
/// Spacer never paints; the [`Renderable::paint`] body is a no-op.
pub struct Spacer {
    sizing: openapp_widget::LayoutStyle,
    /// `Some(n)` for `spacer_of(n)`; `None` for `spacer()`.
    fixed: Option<f32>,
}

impl Spacer {
    /// Construct a flex-grow spacer (consumes remaining space).
    pub fn new() -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            fixed: None,
        }
    }

    /// Construct a fixed-size spacer (`n` logical pixels along the
    /// parent's main axis).
    pub fn fixed(size: f32) -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            fixed: Some(size),
        }
    }
}

impl Default for Spacer {
    fn default() -> Self {
        Self::new()
    }
}

/// Spacer that consumes all remaining flex-grow space on the parent's
/// main axis. Its base size is zero, so it claims no space up front; its
/// layout contribution sets `flex_grow: 1.0` (and `flex_shrink: 1.0`), so it
/// grows into whatever main-axis slack the parent has left after its
/// siblings take their intrinsic size.
///
/// **A spacer only absorbs slack the parent HAS.** A bare `row()` is
/// content-sized on its main axis, so it has no free space and a `spacer()`
/// inside it absorbs nothing (silently inert — the row looks un-justified).
/// Give the row `.fill()` (or a definite width) so it spans its parent and the
/// spacer has real slack to eat.
pub fn spacer() -> Spacer {
    Spacer::new()
}

/// Spacer of a FIXED `size` (logical px) on the parent's main axis; its
/// layout contribution sets the same `size` on the cross axis (a
/// `Length(size, size)` box). The fixed-gap counterpart to [`spacer`],
/// which instead absorbs all remaining flex-grow slack — reach for
/// `spacer_of` when you want a constant gutter (e.g. an 8px gap between
/// row items) rather than an elastic one that grows with the window.
pub fn spacer_of(size: f32) -> Spacer {
    Spacer::fixed(size)
}

impl Renderable for Spacer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No-op. Spacer is invisible.
    }
}

impl openapp_widget::Sizable for Spacer {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Spacer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Leaf widget — no children.
    }

    fn type_name(&self) -> &'static str {
        "Spacer"
    }

    /// **The real Spacer style hook (no type-name matching).** Branches on
    /// the `Spacer` struct's
    /// `Some(n)`/`None` field — NOT on `type_name()`:
    /// - `spacer()` (`None`) → [`TaffyStyleContribution::GrowSpacer`]:
    ///   `Length(0,0)` + `flex_grow 1` + `flex_shrink 1` (absorbs main-axis
    ///   slack; cross axis stays 0);
    /// - `spacer_of(n)` (`Some(n)`) →
    ///   [`TaffyStyleContribution::FixedSpacer`]: `Length(n,n)` BOTH axes +
    ///   `flex_grow 0` + `flex_shrink 0` (the cross-axis `n` is byte-compat
    ///   BINDING — today's row-height contract).
    ///
    /// On the connected (persistent) flex path the hosting container reads
    /// this contribution from the node, so the `Widget::type_name`
    /// string (`flex_helper.rs`) is not the spacer
    /// discriminator there.
    ///
    /// [`TaffyStyleContribution::GrowSpacer`]: openapp_widget::TaffyStyleContribution::GrowSpacer
    /// [`TaffyStyleContribution::FixedSpacer`]: openapp_widget::TaffyStyleContribution::FixedSpacer
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(match self.fixed {
            Some(n) => openapp_widget::TaffyStyleContribution::fixed_spacer(n),
            None => openapp_widget::TaffyStyleContribution::GrowSpacer,
        })
    }
}
