//! The width of an overlay that anchors to the window.
//!
//! A few overlays place themselves against the WINDOW rather than against an
//! owner: the FindBar (top trailing corner), the ToastQueue (a corner or the
//! centre of an edge). Each has a width it wishes for; in a window narrower
//! than that wish plus its margins it used to run past the window's edge — the
//! FindBar's 400 px in a 360-px window started 56 px outside it.
//!
//! One rule sizes them all: the wish, at most the window less the overlay's
//! margin on each side. The overlay's own layout then gives in its flexible
//! part (the FindBar's query field), never in a fixed one.
//!
//! Overlays that anchor to an OWNER (menus, tooltips, pickers) are placed by
//! the popup solve and are not this rule's.

/// The width an overlay that wishes for `wish` takes in a window
/// `viewport_width` wide, keeping `margin` from each side edge: `wish`, at most
/// `viewport_width - 2 × margin`, never negative.
pub(crate) fn overlay_width_in(viewport_width: f32, wish: f32, margin: f32) -> f32 {
    wish.min(viewport_width - 2.0 * margin).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::overlay_width_in;

    #[test]
    fn a_wide_window_grants_the_wish_and_a_narrow_one_its_room() {
        assert_eq!(overlay_width_in(800.0, 400.0, 16.0), 400.0);
        assert_eq!(overlay_width_in(432.0, 400.0, 16.0), 400.0);
        assert_eq!(overlay_width_in(360.0, 400.0, 16.0), 328.0);
        assert_eq!(overlay_width_in(280.0, 400.0, 16.0), 248.0);
        assert_eq!(overlay_width_in(20.0, 400.0, 16.0), 0.0);
    }
}
