//! Small pure color/paint utilities shared across the widget tier.
//!
//! These three helpers are shared by every widget that needs them (rather
//! than copy-pasted into each widget file).
//! They operate only
//! on [`Color`] / [`Paint`], both of which live in this crate, so this is
//! their canonical home by dependency direction (every widget already depends
//! on `openapp-paint`).

use crate::{Color, Paint};

/// Apply an opacity multiplier to a [`Color`]'s alpha channel.
///
/// `opacity` is clamped to `0.0..=1.0`, multiplied into the existing alpha,
/// rounded to the nearest integer, and re-clamped to a valid `u8`. The RGB
/// channels are untouched. `opacity == 1.0` is the identity.
#[inline]
pub fn with_opacity(c: Color, opacity: f32) -> Color {
    let a = ((c.a() as f32) * opacity.clamp(0.0, 1.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    Color::rgba(c.r(), c.g(), c.b(), a)
}

/// Extract the [`Color`] of a solid [`Paint`], or `None` for a
/// gradient / image fill.
///
/// Used to read a cascaded `background` paint as a surface color for
/// contrast math.
#[inline]
pub fn solid_of(p: &Paint) -> Option<Color> {
    match p {
        Paint::Solid(c) => Some(*c),
        _ => None,
    }
}
