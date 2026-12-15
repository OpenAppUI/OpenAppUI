//! Phase 6.2 App-Shell hardening — bug `chip_widget-1` regression witness.
//!
//! # The defect this guards (chip_widget-1, P2)
//!
//! `Chip::paint_at` computes a `disabled` flag (`psr.disabled ||
//! self.is_disabled.get()`) and routes it into `compute_palette`, which greys
//! the LABEL color (`CHIP_LABEL_DISABLED`). But the Phase-6.2 leading-icon arm
//! blits a PRE-RASTERIZED resource via `Painter::draw_image` whose RGBA cannot
//! be recolored per-paint — so before the fix a disabled chip-with-icon painted
//! a FULL-opacity, full-tint glyph beside a visibly-greyed label (a
//! half-disabled affordance that mis-signals interactivity). The arm's own
//! rustdoc claimed to "Mirror `Button::icon`'s Leading arm", but `Button::paint`
//! draws its icon INSIDE `pseudo_state_paint::with_disabled_dim_layer` so the
//! glyph dims as ONE unit with the label; `Chip::paint_at` wrapped its body in
//! NO such layer.
//!
//! # The band-aid-immune behavioral observable
//!
//! REAL Skia pixels read back from the GENUINE production `Chip::paint` body
//! (NOT a return value, getter, trace, or source text) — the SAME idiom as the
//! shipped `tests/behav_p62_toggle_chip_icon_leading.rs`:
//!
//! 1. **Icon dims:** the RED leading-icon glyph of a `.disabled(true)`
//!    chip-with-icon composites at ~50% opacity over the transparent surface, so
//!    its peak red-pixel alpha is roughly HALF the enabled chip's (~128 vs
//!    ~255). A band-aid that dimmed only the label would leave the icon at full
//!    alpha and re-RED this.
//! 2. **One-unit dim:** the chip's dark LABEL glyphs ALSO drop in peak alpha on
//!    the disabled chip — the background + label + icon dim together (the fix
//!    brackets the WHOLE body in one opacity layer, not just the icon).
//! 3. **Enabled is unchanged:** the enabled chip-with-icon paints a full-opacity
//!    (~255-alpha) red glyph — the dim layer is a strict no-op at opacity `1.0`,
//!    so an enabled chip is byte-identical to pre-fix (no spurious dim).
//!
//! # Card `w3-03`
//!
//! The ONE layer is now the runtime's: a chip paints no dim of its own, and
//! `paint_subtree` composites the node at its disabled rung (the chip pack
//! declares THE token, `defaults::disabled_opacity`). The harness paints
//! through that same layer (`openapp_widgets_testkit::paint_node`), and the
//! expected band is centred on the token, not on a literal 50 %.
//!
//! # AP#18 revert-replay
//!
//! Reverting the fix (remove the `with_disabled_dim_layer` bracket around
//! `Chip::paint_at`'s body) re-REDs `chip_disabled_icon_red_pixels_are_dimmed`
//! and `chip_disabled_label_also_dims_as_one_unit`: the disabled icon's peak red
//! alpha jumps back to ~255 (equal to enabled) and the label peak alpha stops
//! dropping. `enabled_chip_icon_is_full_opacity_no_spurious_dim` stays GREEN
//! across the revert (enabled paths are untouched).
//!
//! # DO NOT delete / `#[ignore]` / weaken / invert the assertions.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support --test behav_p62_chip_disabled_icon_dim
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod behavioral {
    use openapp_geo::{BoxConstraints, Size};
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use openapp_paint::{Color, Icon as IconResource, Paint, Painter};

    use openapp_widgets::Chip;

    use super::common::on_main;

    /// A single solid filled rect covering most of a 100×100 viewBox — a known
    /// shape so the icon's painted bbox is a solid RED block (the `.tint(RED)`
    /// masks the authored fill), unambiguous against the dark label glyphs and
    /// the light chip background.
    const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

    const SURFACE_W: i32 = 400;
    const SURFACE_H: i32 = 80;

    /// A fresh RED-tinted icon RESOURCE (the type `Chip::icon` takes).
    fn red_icon() -> IconResource {
        IconResource::template(SOLID_RECT_SVG)
            .expect("parse solid-rect SVG fixture")
            .tint(Color::rgb(0xFF, 0x00, 0x00))
    }

    /// Solve the chip's genuine `Renderable::layout` against a loose constraint,
    /// anchored at a fixed offset inside the surface — so the icon-reserved
    /// production size is used, not a hand-picked rect.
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

    /// Paint `w` through its REAL production `Renderable::paint` into a fresh
    /// transparent surface at scale 1.0 into `bounds`, returning the drained
    /// surface. A transparent clear means any non-zero alpha is exactly a pixel
    /// the widget composited — so a dim layer that composites the body at 50%
    /// shows up directly as halved pixel alpha.
    /// The peak alpha a fully opaque pixel keeps under THE disabled token
    /// (`defaults::disabled_opacity`), with the band the literal-50 % version
    /// used (−32 / +42 around 128: AA + sRGB), so the arms track the token.
    fn token_band() -> std::ops::RangeInclusive<u8> {
        let token = openapp_style::defaults::disabled_opacity(&openapp_style::Theme::light());
        let want = (token * 255.0).round();
        ((want - 32.0).max(0.0) as u8)..=((want + 42.0).min(255.0) as u8)
    }

    fn render(
        w: &dyn openapp_widget::Widget,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> skia_safe::Surface {
        let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0, 0, 0, 0));

        let mut painter = build_test_painter(surface);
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
        // Card w3-05: the arena carries the DISABLED bit the runtime produces
        // from the chip's `.disabled(..)` input (paint no longer writes it).
        let (arena, widget_id) = crate::common::detached_arena(w);
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);

        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
        geometry_owner.publish_with_theme(
            w,
            bounds,
            ctx.theme.clone(),
            ctx.app_theme_handle(),
            ctx.direction,
            ctx.arena.pseudo_state_bits(ctx.widget_id()),
        );
        openapp_signals::SignalRuntime::settle_derived();
        let geometry = openapp_widget::GeometryCtx::new_detached(
            &ctx.theme,
            ctx.app_theme(),
            ctx.arena,
            ctx.widget_id(),
            openapp_geo::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
            ctx.scale_factor,
            ctx.direction,
        );
        geometry.prepare_detached(w, bounds);
        openapp_signals::SignalRuntime::settle_derived();
        let alpha = openapp_widget::node_layer_opacity(
            w,
            ctx.app_theme(),
            ctx.arena.pseudo_state_bits(ctx.widget_id()),
        );
        if alpha < 1.0 {
            ctx.painter.push_layer(alpha);
        }
        geometry_owner.paint_body(&mut ctx, w);
        if alpha < 1.0 {
            ctx.painter.pop_layer();
        }

        drain_test_painter(painter).expect("test-mode painter yields surface")
    }

    /// Canonical platform-independent RGBA8888/Unpremul ImageInfo (`[R,G,B,A]`
    /// per pixel regardless of the surface's native kN32 byte order) — so the
    /// alpha channel we read is the TRUE composited coverage, not premultiplied.
    fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
        skia_safe::ImageInfo::new(
            (w, h),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        )
    }

    fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
        let info = canonical_rgba_info(SURFACE_W, SURFACE_H);
        let row_bytes = (SURFACE_W as usize) * 4;
        let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
        let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
        assert!(ok, "whole-surface read_pixels failed");
        buf
    }

    /// Peak alpha over every pixel matching `pred` (canonical `(r,g,b,a)`), and
    /// the count of matching pixels. `(0, 0)` when no pixel matches.
    fn peak_alpha(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> (u8, usize) {
        let row_bytes = (SURFACE_W as usize) * 4;
        let mut peak = 0u8;
        let mut count = 0usize;
        for y in 0..SURFACE_H {
            for x in 0..SURFACE_W {
                let i = (y as usize) * row_bytes + (x as usize) * 4;
                let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
                if pred(r, g, b, a) {
                    peak = peak.max(a);
                    count += 1;
                }
            }
        }
        (peak, count)
    }

    /// RED-dominant pixel = the tinted icon glyph. NOTE: the alpha gate is low
    /// (`a > 20`) on PURPOSE — at 50% dim the disabled glyph is still RED-toned
    /// but its alpha drops, so a high alpha gate would FILTER OUT the very pixels
    /// the witness measures. The hue gate (red-dominant) keeps it the icon.
    fn is_icon_red(r: u8, g: u8, b: u8, a: u8) -> bool {
        a > 20 && r > 120 && g < 90 && b < 90
    }

    /// The light-neutral Chip BACKGROUND fill (`NEUTRAL_FILL_LIGHT` =
    /// `0xE5E5EA`). The hue is fixed (disabled does NOT change the fill colour —
    /// only `compute_palette`'s label colour), so any alpha drop on these pixels
    /// is purely the body-wide opacity layer. The alpha gate is low so the
    /// dimmed (~128) disabled fill is still matched.
    fn is_chip_fill(r: u8, g: u8, b: u8, a: u8) -> bool {
        a > 20 && r > 190 && g > 190 && b > 190 && r < 250 && g < 250 && b < 250
    }

    // ── (1) The headline: the disabled leading icon dims ~50% vs enabled. ────

    #[test]
    fn chip_disabled_icon_red_pixels_are_dimmed() {
        on_main(|| {
            let enabled_build = || Chip::new("urgent").icon(red_icon());
            let enabled = enabled_build();
            let disabled = Chip::new("urgent").icon(red_icon()).disabled(true);

            // Same resolved bounds (disabled does not change intrinsic size), so
            // the icon lands at the same place — a pure alpha comparison.
            let bounds = resolve_bounds(enabled_build);

            let mut surf_en = render(&enabled, bounds);
            let buf_en = read_surface(&mut surf_en);
            let (icon_peak_en, icon_count_en) = peak_alpha(&buf_en, is_icon_red);

            let mut surf_dis = render(&disabled, bounds);
            let buf_dis = read_surface(&mut surf_dis);
            let (icon_peak_dis, icon_count_dis) = peak_alpha(&buf_dis, is_icon_red);

            // The enabled glyph composites opaque (~255).
            assert!(
                icon_count_en > 50 && icon_peak_en > 230,
                "enabled chip-with-icon must paint an opaque RED glyph: \
                 peak_alpha={icon_peak_en}, count={icon_count_en} (expected count>50, peak>230)"
            );
            // The disabled glyph is still DRAWN (the chip is not blank) ...
            assert!(
                icon_count_dis > 50,
                "disabled chip-with-icon must STILL draw its RED glyph (count={icon_count_dis}); \
                 the dim must reduce alpha, not erase the icon"
            );
            // ... but its peak alpha is roughly HALVED by the 50% disabled dim
            // layer. chip_widget-1: before the fix the icon blitted at FULL
            // opacity (icon_peak_dis would equal icon_peak_en ~255). The fix
            // brackets the whole body in `with_disabled_dim_layer(.., 0.5)` so
            // the glyph composites at ~128. Assert a clear margin below enabled
            // and near the 50% target (band ~96..170 absorbs AA + sRGB).
            assert!(
                icon_peak_dis < icon_peak_en.saturating_sub(50),
                "chip_widget-1: the disabled leading icon must dim — disabled peak red alpha \
                 ({icon_peak_dis}) must be well below the enabled peak ({icon_peak_en}). \
                 A full-opacity disabled glyph (peak == enabled) is the unfixed half-disabled bug."
            );
            assert!(
                token_band().contains(&icon_peak_dis),
                "chip_widget-1: the disabled icon must dim to THE disabled token, not to an \
                 arbitrary value: disabled peak red alpha={icon_peak_dis} (band {:?})",
                token_band()
            );
        });
    }

    // ── (2) The dim is ONE UNIT: the BACKGROUND fill dims with the icon. ─────
    //
    // The strongest distinguisher between the real body-bracket fix and an
    // icon-only band-aid: the chip's light-neutral BACKGROUND fill keeps the
    // SAME colour when disabled (`compute_palette` recolours only the label, not
    // the fill), yet its peak alpha must HALVE on the disabled chip — which can
    // ONLY happen if the whole body composites through one opacity layer. An
    // icon-only band-aid (dim just the `draw_image`) leaves the fill at full
    // opacity and re-REDs this; a label-colour-only change leaves the fill at
    // full opacity and re-REDs this.

    #[test]
    fn chip_disabled_background_fill_also_dims_as_one_unit() {
        on_main(|| {
            let enabled_build = || Chip::new("urgent").icon(red_icon());
            let enabled = enabled_build();
            let disabled = Chip::new("urgent").icon(red_icon()).disabled(true);
            let bounds = resolve_bounds(enabled_build);

            let mut surf_en = render(&enabled, bounds);
            let buf_en = read_surface(&mut surf_en);
            let (fill_peak_en, fill_count_en) = peak_alpha(&buf_en, is_chip_fill);

            let mut surf_dis = render(&disabled, bounds);
            let buf_dis = read_surface(&mut surf_dis);
            let (fill_peak_dis, fill_count_dis) = peak_alpha(&buf_dis, is_chip_fill);

            assert!(
                fill_count_en > 200 && fill_peak_en > 230,
                "enabled chip must paint an OPAQUE light-neutral background fill: \
                 peak_alpha={fill_peak_en}, count={fill_count_en} (expected count>200, peak>230)"
            );
            assert!(
                fill_count_dis > 200,
                "disabled chip must STILL paint its background fill, just dimmer \
                 (count={fill_count_dis})"
            );
            // The fix dims the WHOLE body (background + label + icon) in ONE
            // opacity layer — so the SAME-coloured fill drops to ~50% alpha on
            // the disabled chip. This pins the "one unit" guarantee: the icon
            // dims because the BODY dims, not via an icon-special-case.
            assert!(
                fill_peak_dis < fill_peak_en.saturating_sub(50),
                "chip_widget-1: the disabled chip must dim as ONE unit — the (identically \
                 coloured) background fill peak alpha on the disabled chip ({fill_peak_dis}) \
                 must be well below the enabled peak ({fill_peak_en}); the body-wide opacity \
                 layer dims fill + label + icon together. A full-opacity fill is the unfixed \
                 (or icon-only band-aided) state."
            );
            assert!(
                token_band().contains(&fill_peak_dis),
                "chip_widget-1: the disabled background fill must dim to THE disabled token: \
                 disabled fill peak alpha={fill_peak_dis} (band {:?})",
                token_band()
            );
        });
    }

    // ── (3) Enabled chip is untouched (no spurious dim). ─────────────────────

    #[test]
    fn enabled_chip_icon_is_full_opacity_no_spurious_dim() {
        on_main(|| {
            // An ENABLED chip-with-icon resolves the disabled opacity to 1.0, so
            // `with_disabled_dim_layer` takes NO layer round-trip — the glyph
            // composites opaque. This stays GREEN across the AP#18 revert (the
            // fix only changes the disabled path), proving the fix is scoped and
            // does not regress the common enabled case.
            let enabled_build = || Chip::new("urgent").icon(red_icon());
            let enabled = enabled_build();
            let bounds = resolve_bounds(enabled_build);
            let mut surf = render(&enabled, bounds);
            let buf = read_surface(&mut surf);
            let (icon_peak, icon_count) = peak_alpha(&buf, is_icon_red);

            assert!(
                icon_count > 50,
                "enabled chip must draw its RED glyph (count={icon_count})"
            );
            assert!(
                icon_peak > 230,
                "enabled chip-with-icon must paint the RED glyph at FULL opacity (peak \
                 alpha={icon_peak}, expected >230) — no spurious dim when not disabled."
            );
        });
    }

    // ── (4) Coverage: a removable disabled chip dims the dismiss `×` too. ────
    //
    // The dismiss-× glyph + its circle background are drawn INSIDE the same
    // bracketed body, so a removable disabled chip dims them with everything
    // else — exercising the `self.removable` arm of the wrapped closure under
    // the disabled path (the icon-only tests above take the non-removable arm).

    #[test]
    fn disabled_removable_chip_dims_uniformly_including_dismiss() {
        on_main(|| {
            let enabled_build = || Chip::new("urgent").icon(red_icon()).removable(true);
            let enabled = enabled_build();
            let disabled = Chip::new("urgent")
                .icon(red_icon())
                .removable(true)
                .disabled(true);
            let bounds = resolve_bounds(enabled_build);

            let mut surf_en = render(&enabled, bounds);
            let buf_en = read_surface(&mut surf_en);
            let (icon_peak_en, _) = peak_alpha(&buf_en, is_icon_red);

            let mut surf_dis = render(&disabled, bounds);
            let buf_dis = read_surface(&mut surf_dis);
            let (icon_peak_dis, icon_count_dis) = peak_alpha(&buf_dis, is_icon_red);

            assert!(
                icon_count_dis > 50,
                "disabled removable chip must still draw its glyph (count={icon_count_dis})"
            );
            assert!(
                icon_peak_dis < icon_peak_en.saturating_sub(50),
                "chip_widget-1: a removable disabled chip must dim its body too — disabled icon \
                 peak alpha ({icon_peak_dis}) must be well below enabled ({icon_peak_en}). \
                 (Exercises the `removable` arm inside the dim bracket.)"
            );
        });
    }
}
