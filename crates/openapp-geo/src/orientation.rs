//! [`Orientation`] — the shared horizontal/vertical axis selector.
//!
//! This is one shared type rather than a per-widget private enum, and it
//! lives in this crate because the ONE hairline geometry
//! (`openapp_widget::HairlineStyle::rule_rect`) lives beside the part kind in
//! `openapp-widget` and has to name the axis a rule runs along, and
//! `openapp-widget` cannot see `openapp-widgets`. `openapp-widgets` (and the
//! `openapp` umbrella) re-export it, so `openapp_widgets::Orientation` still
//! names this one definition. Widgets must not define their own copy.

/// The axis a layout-bearing widget arranges itself along.
///
/// Two-valued: [`Horizontal`](Orientation::Horizontal) lays out left-to-right
/// (the default for most controls); [`Vertical`](Orientation::Vertical) lays
/// out top-to-bottom.
///
/// Taken by the controls with an `orientation(..)` builder — `RadioGroup`,
/// `Slider` and `Splitter` — by `Divider`, and by the hairline geometry (the
/// axis a rule RUNS along). This is the single shared definition; widgets
/// must not define their own copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// Lay out along the X axis (left-to-right).
    Horizontal,
    /// Lay out along the Y axis (top-to-bottom).
    Vertical,
}

impl Default for Orientation {
    /// Horizontal is the default axis (matches the `Divider` default and the
    /// common control convention).
    fn default() -> Self {
        Orientation::Horizontal
    }
}
