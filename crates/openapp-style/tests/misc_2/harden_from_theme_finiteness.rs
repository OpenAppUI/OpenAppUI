//! CARD B fix[7] — `ComputedStyle::from_theme` MUST never let a
//! non-finite / non-positive `Theme::font_size_body` reach the cascade
//! ROOT.
//!
//! ROOT DEFECT (worklist fix_items[7], computed.rs:196):
//! `style.font_size = theme.font_size_body;` passed the public `f32`
//! through verbatim. A `Theme` constructed by direct pub-field mutation
//! with `font_size_body = NaN / Inf / -1.0` seeded a garbage cascade
//! root, and every descendant inherited it (no downstream font-size
//! finitizer).
//!
//! FIX: `style.font_size = if theme.font_size_body.is_finite() &&
//!     theme.font_size_body > 0.0 { theme.font_size_body } else {
//!     root_default().font_size };`
//!
//! # AP#18 revert-replay
//!
//! At HEAD, `from_theme(theme{font_size_body: NaN}).font_size` is NaN
//! (RED — `!is_finite()`); post-fix it falls back to `root_default()`'s
//! finite `14.0` → GREEN. Reverting re-REDs.
//!
//! The built-in `Theme::light()` / `Theme::dark()` carry a finite
//! `font_size_body`, so this guard is a no-op for them — the existing
//! `from_theme_light_carries_background_and_color` inline test (which
//! asserts `cs.font_size == theme.font_size_body`) stays green.

use openapp_style::{ComputedStyle, Theme};

/// A hostile `font_size_body` poked via direct pub-field mutation must
/// produce a finite, positive cascade-root `font_size`. RED at HEAD.
#[test]
fn from_theme_finitizes_hostile_font_size_body() {
    let root_default_font = ComputedStyle::root_default().font_size;

    for bad in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0_f32,
        0.0_f32,
    ] {
        let mut theme = Theme::light();
        theme.type_scale.body = bad;
        let cs = ComputedStyle::from_theme(&theme);
        assert!(
            cs.font_size.is_finite(),
            "from_theme(font_size_body={bad}) produced non-finite \
             font_size={} — must finitize the cascade root (fix[7])",
            cs.font_size,
        );
        assert!(
            cs.font_size > 0.0,
            "from_theme(font_size_body={bad}) produced font_size={} (<= 0) \
             — must fall back to a positive default (fix[7])",
            cs.font_size,
        );
        assert_eq!(
            cs.font_size, root_default_font,
            "from_theme must fall back to root_default().font_size ({}) for \
             a hostile font_size_body={bad}, got {}",
            root_default_font, cs.font_size,
        );
    }
}

/// The guard is a NO-OP for a finite, positive `font_size_body`: the
/// honest theme value flows through unchanged. Pins that the fix did NOT
/// regress the legitimate path (a too-aggressive `font_size = default`
/// band-aid would fail this).
#[test]
fn from_theme_preserves_finite_font_size_body() {
    let mut theme = Theme::light();
    theme.type_scale.body = 21.0;
    let cs = ComputedStyle::from_theme(&theme);
    assert_eq!(
        cs.font_size, 21.0,
        "from_theme must preserve a finite, positive font_size_body",
    );

    // Built-ins must be untouched.
    let light = ComputedStyle::from_theme(&Theme::light());
    assert_eq!(light.font_size, Theme::light().font_size_body());
    let dark = ComputedStyle::from_theme(&Theme::dark());
    assert_eq!(dark.font_size, Theme::dark().font_size_body());
}

/// END-TO-END: a non-finite root `font_size` (seeded from a hostile
/// theme) must NOT propagate to a descendant via `cascade`. Because
/// `from_theme` finitizes the root AND `cascade` finitizes its tail, an
/// inheriting child gets a finite, positive size. RED at HEAD (the
/// NaN root inherits straight through).
#[test]
fn hostile_theme_font_size_does_not_propagate_to_descendant() {
    let mut theme = Theme::light();
    theme.type_scale.body = f32::NAN;
    let root = ComputedStyle::from_theme(&theme);

    // A child with no font_size override inherits from the root.
    let child = openapp_style::cascade(&root, &openapp_style::Style::default());
    assert!(
        child.font_size.is_finite() && child.font_size > 0.0,
        "a hostile root font_size must not propagate a non-finite value to \
         a descendant; child.font_size={}",
        child.font_size,
    );
}
