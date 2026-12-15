//! Accessibility node types — **back-compat re-export from `openapp-a11y`**.
//!
//! The canonical home of the framework's accessibility vocabulary is
//! [`openapp_a11y`](https://docs.rs/openapp-a11y): the `AxRole`,
//! `AxState` and `AccessibilityNode` types live there, alongside the
//! `accesskit::Node` translator
//! `openapp_a11y::__private::ax_node_to_accesskit`. The re-export below
//! keeps every call site of
//! `Widget::accessibility() -> Option<AccessibilityNode>` reading the types
//! through `openapp_widget` unchanged.
//!
//! # What re-exports here
//!
//! - [`AccessibilityNode`] — canonical home
//!   `openapp_a11y::AccessibilityNode`.
//! - [`AxRole`] — canonical home
//!   `openapp_a11y::AxRole`.
//! - [`AxState`] — canonical home
//!   `openapp_a11y::AxState`.
//!
//! Downstream code reads `use openapp_widget::AccessibilityNode;`; the
//! underlying type is `openapp_a11y::AccessibilityNode`.
//! The aliases are zero-cost — `pub use` re-export, no wrapper type.
//!
//! # Why the types live in `openapp-a11y`
//!
//! Keeping them in `openapp-a11y`, next to the AccessKit publish path and the
//! `accesskit::Node` translator, keeps the AccessKit dependency out
//! of `openapp-widget`'s public surface (apart from the
//! `accessibility_publish` skeleton which is the publish-side surface,
//! not the type vocabulary).

// P4.23 — `AxLiveRegion` re-exported for downstream Toast accessibility
// publish callers (`crates/openapp-widgets/src/toast.rs` references via
// `openapp_a11y::` directly; the re-export here keeps the
// `openapp_widget::AxLiveRegion` path available for symmetry with the
// other Ax* re-exports). `#[allow(unused_imports)]` because the re-export
// is for downstream consumers, not internal use.
// P4.9.3 — `AxNumeric` re-exported alongside the other Ax* vocabulary so
// Slider / NumberField producers can publish the additive numeric carrier
// via the `openapp_widget::AxNumeric` path (ax-num-5).
#[allow(unused_imports)]
pub use openapp_a11y::{
    AccessibilityNode, AxExpandAction, AxItem, AxItemAction, AxItemCollection, AxLiveRegion,
    AxNumeric, AxOrientation, AxRole, AxState, AxTextContent, AxTextDirection, AxTextHeading,
    AxTextPosition, AxTextRun, AxTextSurface, AxTextSurfaceTarget, AxTextSurfaces, AxToggle,
    AxValueAction,
};

/// **The a11y bridge's direction conversion (audit A36).** The a11y leaf is a
/// zero-dependency vocabulary crate, so its run direction ([`AxTextDirection`],
/// the AccessKit wire vocabulary, which also grows vertical directions) cannot
/// name geo's [`LayoutDirection`](openapp_geo::LayoutDirection), the one public
/// reading direction. This crate sees both and converts explicitly: `Rtl` is
/// [`AxTextDirection::RightToLeft`]; `Ltr` and a residual `Auto` are
/// [`AxTextDirection::LeftToRight`] (geo reads a residual `Auto` as `Ltr`).
pub fn ax_text_direction(direction: openapp_geo::LayoutDirection) -> AxTextDirection {
    if direction.is_rtl() {
        AxTextDirection::RightToLeft
    } else {
        AxTextDirection::LeftToRight
    }
}

mod ax_text_run_sealed {
    pub trait Sealed {}
    impl Sealed for openapp_a11y::AxTextRun {}
}

/// **The app-facing door to an [`AxTextRun`]'s direction (audit A36).** A
/// custom accessible text surface sets a run's writing direction from the one
/// public reading direction; the a11y wire vocabulary stays off the umbrella.
///
/// ```
/// use openapp_geo::LayoutDirection;
/// use openapp_widget::{AxTextRun, AxTextRunDirection};
///
/// let run = AxTextRun::new("שלום", vec![2, 2, 2, 2]).with_layout_direction(LayoutDirection::Rtl);
/// assert_eq!(run.layout_direction(), LayoutDirection::Rtl);
/// ```
///
/// Sealed: implemented only for [`AxTextRun`].
pub trait AxTextRunDirection: ax_text_run_sealed::Sealed {
    /// This run with its writing direction set from `direction`
    /// ([`ax_text_direction`]).
    #[must_use]
    fn with_layout_direction(self, direction: openapp_geo::LayoutDirection) -> Self;
    /// The run's writing direction as the one reading direction (`Ltr` or
    /// `Rtl`, never `Auto`).
    fn layout_direction(&self) -> openapp_geo::LayoutDirection;
}

impl AxTextRunDirection for openapp_a11y::AxTextRun {
    fn with_layout_direction(self, direction: openapp_geo::LayoutDirection) -> Self {
        openapp_a11y::__private::with_run_direction(self, ax_text_direction(direction))
    }
    fn layout_direction(&self) -> openapp_geo::LayoutDirection {
        if openapp_a11y::__private::run_direction(self).is_right_to_left() {
            openapp_geo::LayoutDirection::Rtl
        } else {
            openapp_geo::LayoutDirection::Ltr
        }
    }
}
