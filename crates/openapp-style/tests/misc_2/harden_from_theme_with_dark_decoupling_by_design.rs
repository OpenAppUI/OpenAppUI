//! CARD B fix[8] (BY-DESIGN pin) — `ThemeSpec::light().with_dark(true)
//! .resolve()` yields a Theme whose `is_dark() == true` but whose
//! surfaces (background) stay LIGHT, and `ComputedStyle::from_theme`
//! faithfully propagates that LIGHT background.
//!
//! This is the documented D8a mode/roles DECOUPLING foot-gun, NOT a
//! defect: `with_dark` only flips the authoritative light/dark *selector*
//! (which picks the baked neutral Secondary/Toolbar palettes); it does
//! NOT swap the role palette. To get dark surfaces you start from
//! `ThemeSpec::dark()` / `from_roles(Theme::dark(), true)`.
//!
//! The pin makes the decoupling contract EXPLICIT: any future
//! "role-swapping" change to `with_dark` (that silently darkens the
//! background) trips this test. We KEEP the current behavior.

use openapp_paint::Paint;
use openapp_style::{ComputedStyle, Theme, ThemeSpec};

/// `ThemeSpec::light().with_dark(true).resolve()` is mode-dark but
/// surface-light, and `from_theme` carries the LIGHT background.
#[test]
fn with_dark_true_on_light_spec_keeps_light_background_through_from_theme() {
    let resolved = ThemeSpec::light().with_dark(true).resolve();

    // The mode selector flipped to dark...
    assert!(
        resolved.is_dark(),
        "with_dark(true) must set the authoritative mode selector to dark"
    );

    // ...but the role palette is still LIGHT: the resolved background
    // equals Theme::light().background, NOT Theme::dark().background.
    let light_bg = Theme::light().background;
    let dark_bg = Theme::dark().background;
    assert_eq!(
        resolved.background, light_bg,
        "with_dark only flips the mode selector; it must NOT swap the role \
         palette — the background stays LIGHT (D8a decoupling foot-gun)"
    );
    assert_ne!(
        resolved.background, dark_bg,
        "the decoupled spec must NOT have adopted the dark background"
    );

    // from_theme faithfully propagates the LIGHT background despite
    // is_dark() == true.
    let cs = ComputedStyle::from_theme(&resolved);
    match cs.fill(&resolved) {
        Paint::Solid(c) => {
            assert_eq!(
                (c.r(), c.g(), c.b(), c.a()),
                (light_bg.r(), light_bg.g(), light_bg.b(), light_bg.a()),
                "from_theme must carry the resolved LIGHT background through \
                 even though the Theme reports is_dark() == true (D8a \
                 mode/roles decoupling — by design)"
            );
        }
        other => panic!("expected Paint::Solid background, got {other:?}"),
    }
}
