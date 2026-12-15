//! BEHAVIORAL pixel witness — a DISABLED default-chrome `MenuButton`'s leading
//! glyph is dimmed by the SAME factor as its label (single 0.5 disabled dim),
//! read from REAL Skia pixels the production `Renderable::paint` drew.
//!
//! # The regression this pins
//!
//! The follow-foreground fix switched MenuButton's glyph blit to
//! `icon.rasterized_image_or_tinted(box, box, sf, label_color)`. On the
//! built-in (unstyled) chrome path the disabled dim is FOLDED into the ink alpha
//! (`fg = with_opacity(theme.color, 0.5)`), and `label_color == fg`. So the
//! glyph now inherits the 0.5 dim through its tint alpha — exactly like the
//! label. But `draw_content` was ALSO still wrapping the glyph blit in a second
//! `with_disabled_dim_layer(icon_opacity = 0.5)`, so a disabled default-chrome
//! glyph was DOUBLE-dimmed to ~0.25 while its label stayed at ~0.5 — the glyph
//! painted visibly fainter than its own label. The fix drops the redundant
//! inner dim layer (the glyph tracks the label's dim mechanism directly).
//!
//! Card `w3-03`: the label ink is no longer alpha-folded either — the whole
//! trigger (surface, border, label, glyph) dims ONCE in the runtime's node
//! layer at the theme's `disabled_opacity`. The harness paints through that
//! same layer (`openapp_widgets_testkit::paint_node`), and the expected ratio
//! is THE token, so a glyph dim on top of the layer (double) or a glyph that
//! escapes it (none) still fails.
//!
//! # The band-aid-immune observable (REAL pixels, self-calibrating)
//!
//! The harness hands the widget an app theme whose `surface` role is
//! TRANSPARENT, so the default-chrome trigger fills nothing — the glyph
//! composites straight onto the cleared-transparent surface, and its
//! read-back ALPHA at the solid core IS its effective opacity (`fg`'s alpha times
//! the dim layers). Render the SAME untinted solid glyph on an ENABLED and a
//! DISABLED default-chrome trigger and take each glyph core's mean alpha; their
//! ratio is the dim factor actually applied to the glyph:
//!
//!   - single dim (correct)  → ~0.50
//!   - double dim (the bug)  → ~0.25
//!
//! Band-aid immunity: this reads a composited pixel's alpha, not a layer-count /
//! getter / source string. Re-introducing the inner `with_disabled_dim_layer(0.5)`
//! around the glyph pushes the ratio back to ~0.25 → RED. A fix that instead
//! stopped dimming the glyph at all would push it to ~1.0 → also RED (upper bound).
//!
//! Run (single named target; the whole-crate suite carries an intentional RED
//! backlog):
//!
//! ```text
//! cargo test -p openapp-widgets --test behav_menu_button_disabled_icon_dim
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widgets::{menu_button, MenuButton};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A solid rect covering most of a 100×100 viewBox. UNTINTED, so at paint time
/// it follows the control's resolved foreground (the follow-fg fix) — its core
/// is a fully-covered block of `fg` ink at the control's effective opacity.
const SOLID_GLYPH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#000000"/>
</svg>"##;

const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 80;

/// Trigger origin on the surface (mirrors the sibling menu_button witnesses).
const TRIGGER_X: f32 = 12.0;
const TRIGGER_Y: f32 = 12.0;
/// `MenuButton`'s fixed trigger height + left content pad (private consts in
/// `menu_button.rs`; pinned here so the sample points track the shipped
/// geometry — the glyph is flush at `TRIGGER_X + HORIZ_PAD`, vertically centered
/// in `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;
const TRIGGER_HORIZ_PAD: f32 = 8.0;

fn glyph() -> IconResource {
    IconResource::template(SOLID_GLYPH_SVG).expect("parse solid-glyph SVG fixture")
}

fn def() -> MenuDef {
    MenuDef::new("File", vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_button_disabled_icon_dim.rs:87", openapp_signals::Event::new())])
}

fn resolve_bounds(
    w: impl FnOnce() -> MenuButton,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let size = openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    })
    .size(w);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(TRIGGER_X, TRIGGER_Y),
        size,
    }
}

/// Paint `w` through its REAL production `Renderable::paint` at scale 1.0 into a
/// fresh transparent Skia surface, returning the drained surface.
fn render(
    w: &MenuButton,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));

    let mut painter = build_test_painter(surface);
    // Touch the painter once so its trace counters initialise (mirrors the
    // sibling menu_button witnesses' harness).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        },
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );

    // ONE theme for both channels, with a transparent `surface` token: the
    // pill fills nothing, so the glyph's read-back alpha is its effective
    // opacity.
    let mut theme = openapp_style::Theme::light();
    theme.surface = Color::rgba(0, 0, 0, 0);
    // Card w3-05: the arena carries the DISABLED bit the runtime produces from
    // the trigger's `.disabled(..)` input (paint no longer writes it).
    let (arena, widget_id) = openapp_widgets_testkit::detached_arena(w);
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);

    // Card `w3-03`: as the runtime paints a node — inside its one layer.
    openapp_widgets_testkit::paint_node(&mut ctx, w, bounds);

    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let info = skia_safe::ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    buf
}

/// Mean ALPHA of the GLYPH CORE — a 3×3 patch a few px into the solid glyph
/// (flush at `TRIGGER_X + HORIZ_PAD`), at the trigger's vertical center (which is
/// also the icon-box center: `button_icon_box(14) == 14`, so the box is 14px,
/// centered in the 28px trigger). Well inside the 5%–95% solid fill. Over the
/// transparent default-chrome surface this alpha IS the glyph's effective opacity.
fn glyph_core_alpha(surface: &mut skia_safe::Surface) -> f32 {
    let buf = read_surface(surface);
    let row_bytes = (SURFACE_W as usize) * 4;
    let cx = (TRIGGER_X + TRIGGER_HORIZ_PAD + 4.0) as i32;
    let cy = (TRIGGER_Y + TRIGGER_HEIGHT * 0.5) as i32;
    let mut sum = 0.0;
    let mut n = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let i = ((cy + dy) as usize) * row_bytes + ((cx + dx) as usize) * 4;
            sum += buf[i + 3] as f32;
            n += 1.0;
        }
    }
    sum / n
}

#[test]
fn disabled_default_chrome_glyph_dim_matches_label_not_double_dimmed() {
    on_main(|| {
        // Both use the DEFAULT (unstyled) chrome path — no `.style(..)`, so
        // `paint_default_chrome` runs and folds the disabled dim into `fg`.
        let enabled_build = || menu_button(def()).icon(glyph());
        let enabled = enabled_build();
        let disabled_build = || menu_button(def()).icon(glyph()).disabled(true);
        let disabled = disabled_build();

        let be = resolve_bounds(enabled_build);
        let mut se = render(&enabled, be);
        let alpha_enabled = glyph_core_alpha(&mut se);

        let bd = resolve_bounds(disabled_build);
        let mut sd = render(&disabled, bd);
        let alpha_disabled = glyph_core_alpha(&mut sd);

        // Non-vacuous: the enabled glyph must actually paint an ~opaque solid
        // core (fg alpha 255 over the transparent surface).
        assert!(
            alpha_enabled > 200.0,
            "the enabled glyph must paint an ~opaque solid fg core (alpha_enabled={alpha_enabled:.1}); \
             the sample point missed the glyph or it did not draw."
        );

        let ratio = alpha_disabled / alpha_enabled;
        // Single dim ⇒ ~the token. A double dim ⇒ ~token² (fails the lower
        // bound). "No dim at all" ⇒ ~1.0 (fails the upper bound).
        let token = openapp_style::defaults::disabled_opacity(&openapp_style::Theme::light());
        assert!(
            (token - 0.1..=token + 0.12).contains(&ratio),
            "a DISABLED default-chrome MenuButton glyph must be dimmed by the SAME factor as its \
             label — the theme's disabled_opacity ({token}). Got {ratio:.3} \
             (alpha_disabled={alpha_disabled:.1}, alpha_enabled={alpha_enabled:.1}). ~0.25 means the \
             glyph is DOUBLE-dimmed (the redundant inner `with_disabled_dim_layer` on top of the \
             already-alpha-folded fg tint); ~1.0 means it is not dimmed at all."
        );
    });
}
