//! `Container::clip_content` — the CONTRIBUTION half of the opt-in overflow
//! clip (the runtime-HONORS half is the pixel witness
//! `pixel_container_clip_content_rounds_child_corner.rs`).
//!
//! A container declares a child-subtree clip to the runtime through
//! [`Widget::clip_children`]. This file pins, at the unit level (no arena, no
//! render — a direct trait-method call), the exact `ChildClip` a Container
//! contributes:
//!
//! - **Opt-out (default):** `clip_children` returns `None`, so the runtime
//!   installs NO bracket — byte-identical to pre-card. This is the arm that
//!   would go RED if `.clip_content()` were wired to always-clip.
//! - **Opt-in, rounded:** `.corner_radius(r).clip_content()` returns
//!   `Some(ChildClip { band: bounds, corner_radius: r })` — the full committed
//!   `bounds` (the same rounded rect the background fill uses) at the declared
//!   radius, so the runtime rounds the child clip to the corner arc.
//! - **Opt-in, square:** `.clip_content()` with no `corner_radius` returns a
//!   `corner_radius == 0.0` clip — a plain `overflow: hidden` box.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widget::{ChildClip, Widget};
use openapp_widgets::container;
use openapp_widgets::Styled;

/// A representative committed-bounds rectangle for the container under test.
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 20.0),
    size: Size {
        width: 200.0,
        height: 120.0,
    },
};

/// **Default (no opt-in) → `None`.** A container that never calls
/// `.clip_content()` declares no clip, so the runtime paint path is unchanged
/// and every pre-card golden stays byte-exact.
#[test]
fn container_without_clip_content_declares_no_clip() {
    let c = container().corner_radius(16.0);
    assert_eq!(
        c.mapping()
            .resolve(openapp_geo::LayoutDirection::Ltr, BOUNDS)
            .clip,
        None,
        "a Container that did not opt into .clip_content() must return None \
         from clip_children (no runtime bracket — byte-identical to pre-card)"
    );
}

/// **Opt-in with a rounded corner → `Some(rounded(bounds, r))`.** The band is
/// the FULL committed bounds at the declared radius, so the child is trimmed to
/// the exact corner arc the background fill rounds.
#[test]
fn container_clip_content_declares_rounded_clip_at_corner_radius() {
    let c = container().corner_radius(16.0).clip_content();
    assert_eq!(
        c.mapping()
            .resolve(openapp_geo::LayoutDirection::Ltr, BOUNDS)
            .clip,
        Some(ChildClip::rounded(BOUNDS, 16.0)),
        "clip_content() + corner_radius(16.0) must declare a rounded child \
         clip over the full committed bounds at radius 16.0"
    );
}

/// **Opt-in without a corner radius → square clip (`corner_radius == 0.0`).**
/// `overflow: hidden` on a square box: the runtime takes the plain
/// `clip_rect` path, identical to the body-band consumers.
#[test]
fn container_clip_content_without_radius_declares_square_clip() {
    let c = container().clip_content();
    let clip = c
        .mapping()
        .resolve(openapp_geo::LayoutDirection::Ltr, BOUNDS)
        .clip
        .expect("clip_content() must declare a clip even with no corner_radius");
    assert_eq!(clip.band, BOUNDS, "square clip must cover the full bounds");
    assert_eq!(
        clip.corner_radius, 0.0,
        "clip_content() with the default corner_radius must be a SQUARE clip \
         (corner_radius 0.0 → the runtime's clip_rect path)"
    );
}
