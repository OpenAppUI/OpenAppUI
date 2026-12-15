//! The theme's `surface` role as a fill, and the opaque legibility floor for
//! chrome widgets that fill a surface from it.
//!
//! A colour role is read from the resolved theme
//! (`ctx.app_theme()`, which a `with_theme` scope and an overlay's declaring
//! scope re-point), never from a copy on the cascade. [`surface_paint`] is the
//! one spelling of the role's `Paint` form.
//!
//! The floor guards a theme whose `surface` token is fully transparent (alpha
//! 0): an OCCLUDING overlay panel (menu / combobox / dropdown / command-palette
//! popup, the find bar, the in-window menu bar) filled with it would render
//! SEE-THROUGH, the window content bleeding through the open panel. Every one
//! of them uses [`opaque_surface_or_floor`] / [`surface_floor`]. In-flow
//! trigger chips (`MenuButton` / `Dropdown` / `DatePicker` triggers, the
//! combobox input, breadcrumb) fill with the bare [`surface_paint`].
//!
//! The floor is the MODE's surface pole (white light / black
//! dark — `defaults::surface_pole`), and a chrome label whose cascaded ink is
//! transparent falls back to the `on_background` ROLE ([`ink_or_on_background`])
//! — so the fallback pair stays legible in a dark app (a light-only white
//! floor with fixed near-black inks would read black-on-white there).

use openapp_paint::{Color, Paint};
use openapp_style::Theme;

/// The frame GEOMETRY of THE occluding popup panel: 1 logical px,
/// colour-free, for the layout and clip paths that have no theme. Its ink is
/// [`popup_panel_default`]'s.
pub(crate) fn popup_panel_frame() -> openapp_style::Border {
    openapp_style::Border::NONE.with_width(1.0)
}

/// THE occluding popup panel's stock box, the defaults a popup body's
/// `SurfaceChrome` resolves its `panel_style` override over (Dropdown,
/// Combobox, `PopupPanel`): the opaque surface floor
/// ([`opaque_surface_or_floor`], never see-through), THE derived rule ink as
/// a solid [`popup_panel_frame`] (an occluding panel's frame is decorative, so
/// `rule`, never the inherited text ink), and `radius.lg`.
pub(crate) fn popup_panel_default(theme: &Theme) -> openapp_style::Style {
    openapp_style::Style::default()
        .with_background(opaque_surface_or_floor(theme))
        .with_corner_radius(theme.radius.lg)
        .with_border(openapp_style::Border::new(
            popup_panel_frame().width,
            openapp_style::BorderStyle::Solid,
            openapp_style::defaults::rule(theme),
        ))
}

/// A declared part's reach (its shadow / border plus the AA margin);
/// ZERO for a part that declares nothing, so an unstyled widget's damage is
/// exactly what it was before it grew the axis.
pub(crate) fn declared_part_reach(part: &openapp_widget::SurfaceChrome) -> openapp_geo::Insets {
    if part.is_explicit() {
        part.overflow(openapp_style::ShadowStyle::NONE)
    } else {
        openapp_geo::Insets::ZERO
    }
}

/// [`declared_part_reach`]'s skip side: the ink a declared part has
/// outside the bounds right now.
pub(crate) fn declared_part_ink(part: &openapp_widget::SurfaceChrome) -> openapp_geo::Insets {
    if part.is_explicit() {
        part.ink_overflow()
    } else {
        openapp_geo::Insets::ZERO
    }
}

/// The PICKED row's stock lift (ReorderableColumn's `lift_style`
/// defaults): the `elevation.drag` token of the painting theme, cast from the
/// square row; no fill, no border.
pub(crate) fn reorder_lift_default(theme: &Theme) -> openapp_style::Style {
    openapp_style::Style::default().with_shadow(theme.elevation.drag)
}

/// A DockPanel title header's stock box (its `header_style`
/// defaults): the `surface` role, square.
pub(crate) fn dock_header_default() -> openapp_style::Style {
    openapp_style::Style::default().with_background(openapp_style::ColorRole::Surface)
}

/// The opaque surface legibility floor for `theme`: the mode's surface pole
/// ([`openapp_style::defaults::surface_pole`] — white on light, black on
/// dark), the side the `on_background` ink is legible on.
pub(crate) fn surface_floor(theme: &Theme) -> Color {
    openapp_style::defaults::surface_pole(theme)
}

/// A chrome label's ink: the cascaded ink, or — when an ancestor made it fully
/// transparent — the theme's `on_background` role, never a literal near-black
/// a dark theme cannot read.
pub(crate) fn ink_or_on_background(ink: Color, theme: &Theme) -> Color {
    if ink.a() > 0 {
        ink
    } else {
        theme.on_background
    }
}

/// The theme's `surface` role as a solid fill.
pub(crate) fn surface_paint(theme: &Theme) -> Paint {
    Paint::Solid(theme.surface)
}

/// Extract a solid fill [`Color`] from a `Paint`, substituting `fallback`
/// for a non-solid or fully-transparent (alpha 0) paint.
///
/// The alpha-0 arm catches a transparent `surface` token; an opaque solid is
/// returned unchanged.
pub(crate) fn solid_or_fallback(paint: &Paint, fallback: Color) -> Color {
    // Paint::TRANSPARENT (alpha 0) — the `.no_theme()` opt-out / unseeded
    // cascade — and every non-solid paint (`Paint::solid_color` is `None`)
    // take the fallback. Gradient / image fills — v0.2 polish.
    paint
        .solid_color()
        .filter(|c| c.a() > 0)
        .unwrap_or(fallback)
}

/// The theme's `surface` as an OPAQUE `Paint::Solid`, using the
/// [`surface_floor`] when the token is fully transparent. The
/// returned `Paint` is ready to hand to `Painter::fill_rect` / `fill_rrect`.
///
/// Use this for occluding overlay panels that must never render see-through.
/// For an opaque token it is `Paint::Solid(theme.surface)` unchanged.
pub(crate) fn opaque_surface_or_floor(theme: &Theme) -> Paint {
    Paint::Solid(solid_or_fallback(
        &surface_paint(theme),
        surface_floor(theme),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_is_the_opaque_surface_pole_of_the_mode() {
        let (light, dark) = (Theme::light(), Theme::dark());
        assert_eq!(
            surface_floor(&light),
            openapp_style::defaults::surface_pole(&light)
        );
        assert_eq!(
            surface_floor(&dark),
            openapp_style::defaults::surface_pole(&dark)
        );
        for t in [&light, &dark] {
            assert_eq!(
                surface_floor(t).a(),
                0xFF,
                "the surface floor must be fully opaque"
            );
            // The fallback pair is legible: the floor is the pole OPPOSITE the
            // `on_background` ink of the mode.
            assert_ne!(surface_floor(t), t.on_background);
        }
    }

    #[test]
    fn a_transparent_ink_falls_back_to_the_on_background_role() {
        let dark = Theme::dark();
        assert_eq!(
            ink_or_on_background(Color::default(), &dark),
            dark.on_background
        );
        let ink = Color::rgb(0x12, 0x34, 0x56);
        assert_eq!(
            ink_or_on_background(ink, &dark),
            ink,
            "a visible ink is kept"
        );
    }

    #[test]
    fn transparent_surface_routes_to_the_opaque_floor() {
        // A theme whose `surface` token is fully transparent.
        let mut theme = Theme::light();
        theme.surface = Color::from_rgba_u32(0x0000_0000);
        let resolved = opaque_surface_or_floor(&theme);
        match resolved.solid_color() {
            Some(c) => {
                assert_eq!(c.a(), 0xFF, "an alpha-0 surface must resolve OPAQUE");
                assert_eq!(c, surface_floor(&theme));
            }
            None => panic!("expected an opaque Paint::Solid, got {resolved:?}"),
        }
        // A zero-alpha *Solid* is the same case (Paint::TRANSPARENT is one).
        let zero = Paint::Solid(Color::from_rgba_u32(0x0000_0000));
        assert_eq!(
            solid_or_fallback(&zero, surface_floor(&theme)),
            surface_floor(&theme)
        );
    }

    #[test]
    fn themed_surface_is_returned_unchanged() {
        // An opaque surface token must pass through untouched (no-op).
        let dark = Color::from_rgba_u32(0x2C2C_2EFF); // NEUTRAL_SURFACE_DARK
        assert_eq!(
            solid_or_fallback(&Paint::Solid(dark), surface_floor(&Theme::light())),
            dark
        );
        let mut theme = Theme::light();
        theme.surface = dark;
        let resolved = opaque_surface_or_floor(&theme);
        match resolved.solid_color() {
            Some(c) => assert_eq!(c, dark, "opaque themed surface must be unchanged"),
            None => panic!("expected Paint::Solid, got {resolved:?}"),
        }
    }
}
