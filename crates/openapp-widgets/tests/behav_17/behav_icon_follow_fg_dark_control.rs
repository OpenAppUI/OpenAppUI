//! BEHAVIORAL pixel witness — an UNTINTED icon glyph FOLLOWS the control's
//! resolved foreground (the follow-foreground fix), read from REAL Skia pixels
//! the production `Renderable::paint` drew, NOT a return value / getter / trace
//! / source text.
//!
//! # The bug this pins
//!
//! `openapp_paint::Icon::tint` is an EXPLICIT channel: an UNTINTED icon
//! (`From<OpenIcon>` / a plain SVG constructor) renders "as authored". Every
//! themed control that blit `icon.rasterized_image(box, box, sf)` therefore
//! painted a monochrome glyph in its AUTHORED colour, ignoring the control's
//! resolved foreground — so a DARK-authored glyph on a DARK button was
//! invisible / wrong. The fix switches the follow-text controls to
//! `icon.rasterized_image_or_tinted(box, box, sf, <resolved fg>)`, which
//! applies the fg as a FALLBACK tint only when the icon declares no colour
//! intent of its own (a `.tint(c)` asset still wins; `Icon::original`
//! artwork keeps its authored colours).
//!
//! # The band-aid-immune observable (REAL pixels)
//!
//! A dark-mode control: DARK navy background + a KNOWN LIGHT (near-white)
//! foreground (pinned via `.style(color = LIGHT_FG)`) + a KNOWN DARK-authored
//! (pure-black) mono glyph fixture. Three distinguishable colour classes —
//! navy bg, black authored glyph, near-white fg — so the glyph's painted
//! pixels are read unambiguously:
//!
//!   1. `button_untinted_glyph_follows_light_fg_not_dark_authored` — a
//!      dark-navy `Button` with a black-authored glyph paints ZERO black
//!      authored-glyph pixels (the glyph is no longer authored) AND paints
//!      strictly MORE near-white pixels than the same button WITHOUT the icon
//!      (the glyph now paints in the light label fg — a differential that
//!      isolates the glyph's light pixels from the label's).
//!   2. `toggle_button_untinted_glyph_follows_light_fg_not_dark_authored` —
//!      the same on `ToggleButton`.
//!   3. `button_explicit_tint_glyph_stays_tinted_not_hijacked` — the SAME dark
//!      button whose glyph carries an EXPLICIT `.tint(RED)` paints RED glyph
//!      pixels and does NOT gain light pixels: an explicit tint still wins over
//!      the fg fallback (guards the `effective_tint` explicit-wins arm + proves
//!      the fix did not blanket-recolour every glyph).
//!
//! Band-aid immunity: a paint body still calling `rasterized_image(..)` (the
//! un-fixed blit) leaves the untinted glyph BLACK → (1)/(2) re-RED (black
//! pixels present, no extra light pixels). A "fix" that ignored an explicit
//! tint and always used the fallback would paint the companion glyph light
//! (not red) → (3) re-RED.
//!
//! # AP#18 revert-replay (confirmed empirically by the maker)
//!
//! Reverting `button.rs`'s two blit sites back to `rasterized_image(..)`
//! re-REDs (1) AND (2) (the untinted glyph paints authored-black again, and the
//! light-differential collapses). (3) stays green (explicit tint is honoured on
//! both blit entries).
//!
//! Run (single named target; the whole-crate suite carries an intentional RED
//! backlog):
//!
//! ```text
//! cargo test -p openapp-widgets --test behav_icon_follow_fg_dark_control
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_signals::Signal;
use openapp_style::{Style, Styleable};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{Button, ToggleButton};

use common::on_main;

/// A solid rect covering most of a 100×100 viewBox, authored PURE BLACK. When
/// UNTINTED its rasterization is a block of black pixels (the "dark-authored
/// mono glyph"); a masking `.tint(c)` overrides that fill with `c`.
const DARK_GLYPH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#000000"/>
</svg>"##;

const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 80;

/// The dark-mode button's explicit background — a dark navy, distinct from BOTH
/// pure black (the authored glyph) and near-white (the fg). Note g=24 is NOT
/// `< 24`, so navy is excluded from the black predicate below.
const DARK_BG: Color = Color::rgb(0x0A, 0x18, 0x2A);
/// The KNOWN light label foreground the glyph must follow.
const LIGHT_FG: Color = Color::rgb(0xF0, 0xF5, 0xFA);
/// The explicit tint the companion glyph carries.
const RED: Color = Color::rgb(0xFF, 0x00, 0x00);

/// The dark-mode `.style` — pins the label/fg to a KNOWN light colour on a
/// KNOWN dark background, so the readback classes are unambiguous.
fn dark_mode_style() -> Style {
    Style::default()
        .with_color(LIGHT_FG)
        .with_background(DARK_BG)
}

/// An UNTINTED black-authored glyph (renders authored-black until a fallback
/// tint is applied at paint time).
fn dark_authored_glyph() -> IconResource {
    IconResource::template(DARK_GLYPH_SVG).expect("parse dark-glyph SVG fixture")
}

/// The same glyph with an EXPLICIT red tint (the explicit channel — must win
/// over any fallback fg).
fn red_tinted_glyph() -> IconResource {
    dark_authored_glyph().tint(RED)
}

fn resolve_bounds<W: openapp_widget::Widget + 'static>(
    w: impl FnOnce() -> W,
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
        origin: openapp_geo::space::Point::new(12.0, 12.0),
        size,
    }
}

/// Paint `w` through its REAL production `Renderable::paint` at scale 1.0 into
/// `bounds` and return the drained surface. Cleared TRANSPARENT so any opaque
/// pixel is one the widget painted (the button fills its own navy bg).
fn render<W: Renderable + ?Sized>(
    w: &W,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));

    let mut painter = build_test_painter(surface);
    // Touch the painter once so its trace counters initialise (mirrors the
    // sibling icon-position witnesses' harness).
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

    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);

    w.paint(&mut ctx, bounds);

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

/// Count canonical-RGBA pixels matching `pred` across the whole surface.
fn count(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> u32 {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut n = 0;
    for y in 0..SURFACE_H {
        for x in 0..SURFACE_W {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            if pred(buf[i], buf[i + 1], buf[i + 2], buf[i + 3]) {
                n += 1;
            }
        }
    }
    n
}

/// Near-white opaque pixel = the light fg (label text AND, post-fix, the
/// glyph). Navy bg (10,24,42) and black glyph (0,0,0) are both excluded.
fn is_light(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 200 && g > 200 && b > 200
}

/// Pure-dark opaque pixel = the AUTHORED black glyph. Navy bg (g=24, b=42) is
/// excluded (needs all channels `< 24`); anti-aliasing of near-white text over
/// navy never reaches all-`< 24`.
fn is_authored_black(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r < 24 && g < 24 && b < 24
}

/// RED-dominant opaque pixel = the explicitly-tinted companion glyph.
fn is_red(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && g < 90 && b < 90
}

// ── (1) Button — untinted glyph follows the light fg, not authored-black. ────

#[test]
fn button_untinted_glyph_follows_light_fg_not_dark_authored() {
    on_main(|| {
        let with_icon_build = || {
            Button::new("Sync")
                .style(dark_mode_style())
                .icon(dark_authored_glyph())
        };
        let with_icon = with_icon_build();
        let label_only_build = || Button::new("Sync").style(dark_mode_style());
        let label_only = label_only_build();

        let b_with = resolve_bounds(with_icon_build);
        let mut s_with = render(&with_icon, b_with);
        let buf_with = read_surface(&mut s_with);

        let b_only = resolve_bounds(label_only_build);
        let mut s_only = render(&label_only, b_only);
        let buf_only = read_surface(&mut s_only);

        let black = count(&buf_with, is_authored_black);
        assert_eq!(
            black, 0,
            "the UNTINTED glyph must NOT paint its authored (pure-black) colour — the follow-fg \
             fix renders it in the resolved light fg. Got {black} black authored-glyph pixels: the \
             blit is still `rasterized_image(..)` (authored) instead of \
             `rasterized_image_or_tinted(.., color)`."
        );

        let light_with = count(&buf_with, is_light);
        let light_only = count(&buf_only, is_light);
        assert!(
            light_with > light_only + 40,
            "the untinted glyph must paint in the LIGHT label fg — the with-icon render must show \
             strictly more near-white pixels than the label-only render (the glyph's own light \
             pixels). Got light_with={light_with}, light_only={light_only} (Δ must exceed 40). A \
             glyph left authored-black adds no light pixels → Δ≈0."
        );
    });
}

// ── (2) ToggleButton — same follow-fg observable. ────────────────────────────

#[test]
fn toggle_button_untinted_glyph_follows_light_fg_not_dark_authored() {
    on_main(|| {
        let with_icon_build = || {
            ToggleButton::new("Bold", Signal::new(false))
                .style(dark_mode_style())
                .icon(dark_authored_glyph())
        };
        let with_icon = with_icon_build();
        let label_only_build =
            || ToggleButton::new("Bold", Signal::new(false)).style(dark_mode_style());
        let label_only = label_only_build();

        let b_with = resolve_bounds(with_icon_build);
        let mut s_with = render(&with_icon, b_with);
        let buf_with = read_surface(&mut s_with);

        let b_only = resolve_bounds(label_only_build);
        let mut s_only = render(&label_only, b_only);
        let buf_only = read_surface(&mut s_only);

        let black = count(&buf_with, is_authored_black);
        assert_eq!(
            black, 0,
            "ToggleButton: the UNTINTED glyph must not paint authored-black; got {black} black \
             pixels (blit still `rasterized_image(..)` instead of `rasterized_image_or_tinted`)."
        );

        let light_with = count(&buf_with, is_light);
        let light_only = count(&buf_only, is_light);
        assert!(
            light_with > light_only + 40,
            "ToggleButton: the untinted glyph must paint in the light label fg — with-icon light \
             pixels ({light_with}) must exceed label-only ({light_only}) by >40."
        );
    });
}

// ── (3) Explicit tint still wins (guards the fix did not hijack every glyph). ─

#[test]
fn button_explicit_tint_glyph_stays_tinted_not_hijacked() {
    on_main(|| {
        let tinted_build = || {
            Button::new("Sync")
                .style(dark_mode_style())
                .icon(red_tinted_glyph())
        };
        let tinted = tinted_build();
        let label_only_build = || Button::new("Sync").style(dark_mode_style());
        let label_only = label_only_build();

        let b_tint = resolve_bounds(tinted_build);
        let mut s_tint = render(&tinted, b_tint);
        let buf_tint = read_surface(&mut s_tint);

        let b_only = resolve_bounds(label_only_build);
        let mut s_only = render(&label_only, b_only);
        let buf_only = read_surface(&mut s_only);

        let red = count(&buf_tint, is_red);
        assert!(
            red > 0,
            "an EXPLICITLY `.tint(RED)` glyph must still paint RED — the explicit tint wins over \
             the fg fallback. Got {red} red pixels."
        );

        // The tinted glyph must NOT have been recoloured to the light fg: its
        // light-pixel count stays ≈ the label-only render (only the label is
        // light; the glyph is red).
        let light_tint = count(&buf_tint, is_light);
        let light_only = count(&buf_only, is_light);
        assert!(
            light_tint <= light_only + 40,
            "the explicitly-tinted glyph must NOT be recoloured to the light fg — with-tint light \
             pixels ({light_tint}) must stay ≈ label-only ({light_only}). A fix that ignored the \
             explicit tint and always applied the fallback would paint the glyph light."
        );
    });
}
