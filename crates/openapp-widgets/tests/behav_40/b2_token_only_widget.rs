//! **CARD B2 — a token-only widget renders correctly in BOTH modes with ZERO
//! mode logic.**
//!
//! The whole point of the collapse: a widget that reaches color ONLY through
//! `ctx.app_theme()` tokens (no `is_dark`, no luminance guess) paints the
//! mode-correct colors under `Theme::light()` and `Theme::dark()` purely because
//! the two token SETS differ. This scratch widget fills with `surface`, stripes
//! with the `on_background` ink pole, and dots with the `primary` accent — three
//! token reads, no branch — and the witness paints it under both themes through a
//! `MockPainter`, asserting each recorded fill is the mode's token and that the
//! surface fill actually flips between modes.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::test_support::paint_solid_color;
use openapp_paint::{Paint, Painter};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

/// A widget whose paint reads color ONLY from the resolved `Theme` tokens — the
/// B2 end state. No `is_dark`, no cascade-luminance guess, no palette literal.
struct ScratchTokenWidget;

impl Renderable for ScratchTokenWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // THREE token reads, ZERO mode logic.
        let surface = ctx.app_theme().surface;
        let ink = ctx.app_theme().on_background;
        let accent = ctx.app_theme().primary;
        ctx.painter.fill_rect(bounds, &Paint::Solid(surface));
        let strip = openapp_geo::space::Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: 4.0,
            },
        };
        ctx.painter.fill_rect(strip, &Paint::Solid(ink));
        let dot = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(bounds.origin.x, bounds.origin.y),
            size: Size {
                width: 4.0,
                height: 4.0,
            },
        };
        ctx.painter.fill_rect(dot, &Paint::Solid(accent));
    }
}

impl Widget for ScratchTokenWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Paint the scratch widget once under `theme`, returning the solid colors of
/// every recorded fill (in call order).
fn fills_under(theme: Theme) -> Vec<openapp_paint::Color> {
    let mut painter = MockPainter::new();
    let mut arena = WidgetArena::new();
    let (id, _h) = arena.insert(Box::new(ScratchTokenWidget));
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 40.0,
            height: 24.0,
        },
    };
    {
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(&theme)
            .clone()
            .scale_factor(1.0)
            .context(&mut painter as &mut dyn Painter, id, &arena);
        // Feed the resolved `Theme` — the ONLY mode source the widget sees.
        arena.get(id).unwrap().paint(&mut ctx, bounds);
    }
    painter
        .rect_fill_calls()
        .filter_map(|(_r, p)| paint_solid_color(p))
        .collect()
}

#[test]
fn token_only_widget_paints_mode_correct_colors_both_modes() {
    let light = fills_under(Theme::light());
    let dark = fills_under(Theme::dark());

    // Same op stream shape in both modes (the widget has no mode branch).
    assert_eq!(light.len(), 3, "surface + ink strip + accent dot");
    assert_eq!(dark.len(), 3);

    // Each fill IS the corresponding token for the mode.
    let lt = Theme::light();
    let dt = Theme::dark();
    assert_eq!(light[0], lt.surface);
    assert_eq!(light[1], lt.on_background);
    assert_eq!(light[2], lt.primary);
    assert_eq!(dark[0], dt.surface);
    assert_eq!(dark[1], dt.on_background);
    assert_eq!(dark[2], dt.primary);

    // The surface + ink actually FLIP between modes — the token sets drive the
    // difference, not any widget-side logic.
    assert_ne!(light[0], dark[0], "surface must differ light vs dark");
    assert_ne!(light[1], dark[1], "ink pole must differ light vs dark");
}
