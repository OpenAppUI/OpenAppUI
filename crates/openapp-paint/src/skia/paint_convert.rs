//! Translate `openapp-paint`'s [`Color`] / [`Paint`] / [`Stroke`] types into
//! `skia_safe::Paint` for the rendering backend.
//!
//! ## Color convention
//!
//! `Color(u32)` packs `0xRRGGBBAA`. We treat the channels
//! as **linear sRGB** — `Color::rgba(255, 0, 0, 255)` is opaque
//! pure red, NOT a gamma-corrected source value. Skia's
//! `ImageInfo::new_n32_premul` defaults to sRGB color space; Skia handles
//! the linear↔sRGB transform on present. The conversion below maps each
//! 8-bit channel to its `[0.0, 1.0]` linear form by dividing by 255.0.
//! Documented here so a future
//! maker doesn't accidentally double-apply gamma.

use openapp_geo::space::Committed;
type Rect = openapp_geo::space::Rect<Committed>;
use skia_safe::{
    gradient,
    matrix::ScaleToFit,
    paint::{Cap, Join, Style},
    Color4f, Data, Matrix, Paint as SkPaint, Point as SkPoint, Rect as SkRect, RuntimeEffect,
    SamplingOptions, Shader, TileMode,
};

use crate::{
    Color, EffectCache, EffectKey, EffectParams, GradientCache, GradientKey, ImagePaint, Paint,
    Stroke, StrokeCap, StrokeJoin,
};

/// Convert an `openapp-paint::Color` (0xRRGGBBAA, treated as linear sRGB)
/// to a `skia_safe::Color4f` in `[0.0, 1.0]` per channel.
pub(crate) fn to_color4f(c: Color) -> Color4f {
    Color4f {
        r: f32::from(c.r()) / 255.0,
        g: f32::from(c.g()) / 255.0,
        b: f32::from(c.b()) / 255.0,
        a: f32::from(c.a()) / 255.0,
    }
}

/// **C1 (runtime-effect fill).** Build a `skia_safe::Paint` whose shader is the
/// compiled SkSL runtime effect from `params`, evaluated with the per-call
/// uniforms over rect-local coordinates. Returns `None` — so the caller degrades
/// to the [`EffectParams::fallback`] fill — when the SkSL fails to compile, when
/// the uniform block size mismatches the shader's declared uniforms, or when
/// Skia yields no shader; each failure is reported once per source by `cache`.
///
/// The compiled [`RuntimeEffect`] is cached in `cache` keyed on the source, so
/// the expensive compile happens once and is reused across every rect and every
/// frame (mirroring [`build_fill_paint_with_cache`]'s gradient-shader cache).
/// The per-call uniforms are packed as raw little-endian `f32` bytes in
/// declaration order (see [`EffectParams`]'s uniform-layout contract) and a
/// shader local matrix translates by `rect.origin` so the shader's
/// `main(float2 coord)` receives rect-local coordinates
/// (`0..rect.width`, `0..rect.height`).
pub(crate) fn build_effect_paint(
    params: &EffectParams,
    cache: &mut EffectCache,
    rect: Rect,
) -> Option<SkPaint> {
    let key = EffectKey::from_static_source(params.sksl);
    let sksl = params.sksl;

    // What the single cache borrow resolved to. Computed inside the borrow
    // scope so the cache borrow is released before any `&mut cache` warn call
    // (a uniform mismatch needs `&mut cache` again). No `RuntimeEffect` clone.
    enum Built {
        Ready(SkPaint),
        /// (expected_bytes, got_bytes) — warn once, then fallback.
        UniformMismatch(usize, usize),
        /// Compile failure (already warned by `get_or_compile`) or Skia yielded
        /// no shader — fallback with no further warn here.
        Fallback,
    }

    let built =
        match cache.get_or_compile(key.clone(), || RuntimeEffect::make_for_shader(sksl, None)) {
            None => Built::Fallback, // compile failed; get_or_compile already warned once
            Some(effect) => {
                // Validate the uniform block size BEFORE building — a wrong-size
                // `Data` faults `make_shader` at draw time on some inputs; we
                // detect it up front and degrade cleanly.
                let expected = effect.uniform_size();
                let got = params.uniforms.len() * std::mem::size_of::<f32>();
                if got != expected {
                    Built::UniformMismatch(expected, got)
                } else {
                    // Pack uniforms as raw little-endian f32 bytes in declaration
                    // order (the EffectParams uniform-layout contract).
                    let mut bytes = Vec::with_capacity(got);
                    for u in &params.uniforms {
                        bytes.extend_from_slice(&u.to_le_bytes());
                    }
                    // Local matrix = translate(origin) ⇒ with an identity CTM the
                    // shader coordinate is `device - origin`, i.e. rect-local.
                    let local = Matrix::translate((rect.origin.x, rect.origin.y));
                    match effect.make_shader(Data::new_copy(&bytes), &[], Some(&local)) {
                        Some(shader) => {
                            let mut sk = SkPaint::default();
                            // Match the other fill paths: fills are source-over; the
                            // shader owns per-pixel color + alpha.
                            sk.set_anti_alias(false);
                            sk.set_style(Style::Fill);
                            sk.set_shader(Some(shader));
                            Built::Ready(sk)
                        }
                        None => Built::Fallback,
                    }
                }
            }
        };

    match built {
        Built::Ready(sk) => Some(sk),
        Built::UniformMismatch(expected, got) => {
            cache.warn_uniform_mismatch_once(key, expected, got);
            None
        }
        Built::Fallback => None,
    }
}

/// Build a fill `skia_safe::Paint` from an `openapp-paint::Paint`.
///
/// Variants:
/// - [`Paint::Solid`] → `set_color4f`.
/// - [`Paint::LinearGradient`] / [`Paint::RadialGradient`] →
///   `gradient_shader::linear` / `radial` with stops mapped to
///   `Color4f` and positions in `[0.0, 1.0]`.
/// - [`Paint::Image`] — samples the decoded backing of the
///   [`ImagePaint`] via a Skia image shader honoring
///   [`ImagePaint::src`], mapped onto `dest`. See [`image_fill_shader`].
///
/// `dest` is the fill geometry (`None` for stroke / non-rectangular
/// fills, where no image-to-geometry mapping is defined); it is ignored
/// by every non-image variant.
#[cfg(test)]
pub(crate) fn build_fill_paint(paint: &Paint, dest: Option<Rect>) -> SkPaint {
    let mut sk = SkPaint::new(Color4f::new(0.0, 0.0, 0.0, 1.0), None);
    sk.set_anti_alias(true);
    sk.set_style(Style::Fill);
    apply_paint_source(&mut sk, paint, dest);
    sk
}

/// Cache-aware variant of [`build_fill_paint`].
///
/// When `paint` is a [`Paint::LinearGradient`] or
/// [`Paint::RadialGradient`], consults `cache` via
/// [`GradientCache::get_or_build`] and reuses the cached
/// `skia_safe::Shader` instead of rebuilding per call. Solid + image
/// paints route through [`apply_paint_source`] unchanged.
///
/// **Production caller** — `SkiaPainter::fill_rect` / `fill_rrect` /
/// `fill_path` / `fill_circle` consume this variant.
/// `examples/hello-window`'s gradient background
/// is a production caller too.
pub(crate) fn build_fill_paint_with_cache(
    paint: &Paint,
    cache: &mut GradientCache,
    dest: Option<Rect>,
) -> SkPaint {
    let mut sk = SkPaint::new(Color4f::new(0.0, 0.0, 0.0, 1.0), None);
    sk.set_anti_alias(true);
    sk.set_style(Style::Fill);
    apply_paint_source_with_cache(&mut sk, paint, cache, dest);
    sk
}

/// Build a stroke `skia_safe::Paint` from an `openapp-paint::Paint` plus a
/// [`Stroke`] (width / cap / join). Defaults to a 1-pixel butt-miter stroke
/// when the stroke parameters are absent (current trait shape doesn't pass
/// a `Stroke`; backends pick a default).
pub(crate) fn build_stroke_paint(paint: &Paint, stroke: Option<&Stroke>) -> SkPaint {
    let mut sk = SkPaint::new(Color4f::new(0.0, 0.0, 0.0, 1.0), None);
    sk.set_anti_alias(true);
    sk.set_style(Style::Stroke);
    // The absent-stroke fallback is `Stroke::default()` (1-pixel butt-miter)
    // — the SINGLE SOURCE of the historical default, so it can never drift
    // from `Stroke::default()` and silently repaint the goldens.
    let s = stroke.copied().unwrap_or_default();
    sk.set_stroke_width(s.width);
    sk.set_stroke_cap(map_cap(s.cap));
    sk.set_stroke_join(map_join(s.join));
    // Skia's path effect is shared by raster and GPU painters. Dash lengths
    // remain in logical units, so the canvas transform also scales the pattern.
    if s.width.is_finite() && s.width > 0.0 {
        use crate::StrokePattern;
        match s.pattern {
            StrokePattern::Solid => {}
            StrokePattern::Dashed => {
                sk.set_stroke_cap(skia_safe::paint::Cap::Butt);
                sk.set_path_effect(skia_safe::PathEffect::dash(
                    &[3.0 * s.width, 3.0 * s.width],
                    0.0,
                ));
            }
            StrokePattern::Dotted => {
                sk.set_stroke_cap(skia_safe::paint::Cap::Round);
                sk.set_path_effect(skia_safe::PathEffect::dash(&[0.0, 3.0 * s.width], 0.0));
            }
        }
    }

    // Strokes carry no fill geometry to map an image onto; `dest = None`
    // routes any image paint to the base-color fallback (§D2/§D4).
    apply_paint_source(&mut sk, paint, None);
    sk
}

/// Build a `skia_safe::Shader` that samples the decoded image backing an
/// [`ImagePaint`], honoring its [`ImagePaint::src`] sub-rectangle.
///
/// The shader paints in the same logical geometry space the `fill_*`
/// call site draws in — the `dest` rect. Skia resolves a texel by
/// inverting `CTM · localMatrix`, so `localMatrix = rect_2_rect(src,
/// dest, Fill)` makes a point inside `dest` sample the corresponding
/// point of the `src` sub-rect (full image bounds when `src == None`).
/// This is the same "paint in the geometry space the call site draws in"
/// discipline the gradient arms follow.
///
/// `TileMode::Clamp` on both axes (an image fills its frame; it does not
/// tile) and `SamplingOptions::default()` (nearest) — the latter keeps
/// sub-rect selection deterministic (no bilinear bleed across a texel
/// boundary).
///
/// Returns `None` — deferring to the caller's base-color fallback — when
/// the image has no decoded backing (`skia == None`), when `src`/`dest`
/// are degenerate (zero-area → `rect_2_rect` declines), or when Skia
/// declines to build the shader. Every foreign `Option` flows through
/// `?`; there is no `unwrap`/`expect`, mirroring the gradient arms.
fn image_fill_shader(ip: &ImagePaint, dest: Option<Rect>) -> Option<Shader> {
    let img = ip.image.skia.as_ref()?;
    let full = SkRect::from_iwh(img.width(), img.height());
    let src = match ip.src {
        Some(r) => SkRect::from_xywh(r.origin.x, r.origin.y, r.size.width, r.size.height),
        None => full,
    };
    let local = match dest {
        Some(d) => {
            let dst = SkRect::from_xywh(d.origin.x, d.origin.y, d.size.width, d.size.height);
            Matrix::rect_2_rect(src, dst, ScaleToFit::Fill)?
        }
        // No fill geometry (stroke / non-rectangular fill): native-scale
        // identity, src anchored at the origin (§D2).
        None => Matrix::default(),
    };
    img.to_shader(
        (TileMode::Clamp, TileMode::Clamp),
        SamplingOptions::default(),
        &local,
    )
}

/// Apply the source (color or shader) of an `openapp_paint::Paint` to a
/// `skia_safe::Paint`. Used by both fill + stroke builders. `dest` is the
/// fill geometry the image shader maps `src` onto (ignored by the
/// non-image variants; `None` for strokes / non-rectangular fills).
fn apply_paint_source(sk: &mut SkPaint, paint: &Paint, dest: Option<Rect>) {
    match paint {
        Paint::Solid(c) => {
            sk.set_color4f(to_color4f(*c), None);
        }
        Paint::LinearGradient(g) => {
            let (colors, positions) = gradient_stops(&g.stops);
            let positions_slice: Option<&[f32]> = if positions.is_empty() {
                None
            } else {
                Some(&positions)
            };
            let grad_colors =
                gradient::Colors::new(colors.as_slice(), positions_slice, TileMode::Clamp, None);
            let grad = gradient::Gradient::new(grad_colors, gradient::Interpolation::default());
            let shader = gradient::shaders::linear_gradient(
                (
                    SkPoint::new(g.start.x, g.start.y),
                    SkPoint::new(g.end.x, g.end.y),
                ),
                &grad,
                None,
            );
            sk.set_shader(shader);
        }
        Paint::RadialGradient(g) => {
            let (colors, positions) = gradient_stops(&g.stops);
            let positions_slice: Option<&[f32]> = if positions.is_empty() {
                None
            } else {
                Some(&positions)
            };
            let grad_colors =
                gradient::Colors::new(colors.as_slice(), positions_slice, TileMode::Clamp, None);
            let grad = gradient::Gradient::new(grad_colors, gradient::Interpolation::default());
            let shader = gradient::shaders::radial_gradient(
                (SkPoint::new(g.center.x, g.center.y), g.radius),
                &grad,
                None,
            );
            sk.set_shader(shader);
        }
        Paint::Pattern(pattern) => {
            sk.set_shader(super::pattern_shader::shader(pattern));
        }
        Paint::Image(ip) => match image_fill_shader(ip, dest) {
            Some(shader) => {
                sk.set_shader(Some(shader));
            }
            None => {
                // No decoded backing (or a degenerate src/dest): preserve
                // the historical opaque-white output (§D4). The widget
                // layer owns the not-ready fallback (initials / no-op
                // surface), so a `None`-backed image should never reach
                // production paint — this arm is defense-in-depth and
                // never panics on any input.
                sk.set_color4f(Color4f::new(1.0, 1.0, 1.0, 1.0), None);
            }
        },
    }
}

/// Cache-aware sibling of [`apply_paint_source`]. On gradient
/// variants, builds the [`GradientKey`] and consults
/// [`GradientCache::get_or_build`]; the cached `skia_safe::Shader` is
/// cloned (refcount bump, no shader-program recompile) and set on
/// `sk`. Solid + image variants fall through unchanged.
pub(crate) fn apply_paint_source_with_cache(
    sk: &mut SkPaint,
    paint: &Paint,
    cache: &mut GradientCache,
    dest: Option<Rect>,
) {
    match paint {
        Paint::LinearGradient(g) => {
            let key = GradientKey::from_linear(g);
            let g_clone = g.clone();
            let builder = move || -> Option<Shader> {
                let (colors, positions) = gradient_stops(&g_clone.stops);
                let positions_slice: Option<&[f32]> = if positions.is_empty() {
                    None
                } else {
                    Some(&positions)
                };
                let grad_colors = gradient::Colors::new(
                    colors.as_slice(),
                    positions_slice,
                    TileMode::Clamp,
                    None,
                );
                let grad = gradient::Gradient::new(grad_colors, gradient::Interpolation::default());
                // Pass Skia's raw `Option<Shader>` through untouched: a
                // degenerate gradient (e.g. empty stops) yields `None`,
                // which the cache forwards to `set_shader` for a
                // base-color fallback — no `.expect()` panic. Mirrors the
                // non-cached `apply_paint_source` sibling.
                gradient::shaders::linear_gradient(
                    (
                        SkPoint::new(g_clone.start.x, g_clone.start.y),
                        SkPoint::new(g_clone.end.x, g_clone.end.y),
                    ),
                    &grad,
                    None,
                )
            };
            let shader = cache.get_or_build(key, builder);
            sk.set_shader(shader);
        }
        Paint::RadialGradient(g) => {
            let key = GradientKey::from_radial(g);
            let g_clone = g.clone();
            let builder = move || -> Option<Shader> {
                let (colors, positions) = gradient_stops(&g_clone.stops);
                let positions_slice: Option<&[f32]> = if positions.is_empty() {
                    None
                } else {
                    Some(&positions)
                };
                let grad_colors = gradient::Colors::new(
                    colors.as_slice(),
                    positions_slice,
                    TileMode::Clamp,
                    None,
                );
                let grad = gradient::Gradient::new(grad_colors, gradient::Interpolation::default());
                // Pass Skia's raw `Option<Shader>` through untouched: a
                // degenerate gradient (empty stops OR a strictly-negative
                // radius) yields `None` → base-color fallback, not a
                // `.expect()` panic. Mirrors `apply_paint_source`.
                gradient::shaders::radial_gradient(
                    (
                        SkPoint::new(g_clone.center.x, g_clone.center.y),
                        g_clone.radius,
                    ),
                    &grad,
                    None,
                )
            };
            let shader = cache.get_or_build(key, builder);
            sk.set_shader(shader);
        }
        // Non-gradient variants — same as the non-cached path.
        Paint::Solid(c) => {
            sk.set_color4f(to_color4f(*c), None);
        }
        // Image fills build a shader from the decoded backing; they do not
        // consult the gradient cache (no sound non-`PartialEq` key, §D6).
        // The shared `image_fill_shader` helper guarantees byte-parity
        // with the non-cache arm.
        Paint::Pattern(pattern) => {
            sk.set_shader(super::pattern_shader::shader(pattern));
        }
        Paint::Image(ip) => match image_fill_shader(ip, dest) {
            Some(shader) => {
                sk.set_shader(Some(shader));
            }
            None => {
                // No decoded backing (or degenerate src/dest) → opaque
                // white fallback (§D4). Never panics.
                sk.set_color4f(Color4f::new(1.0, 1.0, 1.0, 1.0), None);
            }
        },
    }
}

/// Split `(position, color)` stops into separate `Color4f` and `f32`
/// arrays (the shape `gradient::Colors::new` expects).
fn gradient_stops(stops: &[(f32, Color)]) -> (Vec<Color4f>, Vec<f32>) {
    let colors: Vec<Color4f> = stops.iter().map(|(_, c)| to_color4f(*c)).collect();
    let positions: Vec<f32> = stops.iter().map(|(p, _)| *p).collect();
    (colors, positions)
}

/// Map `openapp-paint::StrokeCap` → `skia_safe::paint::Cap`.
fn map_cap(cap: StrokeCap) -> Cap {
    match cap {
        StrokeCap::Butt => Cap::Butt,
        StrokeCap::Round => Cap::Round,
        StrokeCap::Square => Cap::Square,
    }
}

/// Map `openapp-paint::StrokeJoin` → `skia_safe::paint::Join`.
fn map_join(join: StrokeJoin) -> Join {
    match join {
        StrokeJoin::Miter => Join::Miter,
        StrokeJoin::Round => Join::Round,
        StrokeJoin::Bevel => Join::Bevel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_color4f_unpacks_rgba_in_linear_form() {
        let c = Color::rgba(255, 0, 0, 255);
        let c4 = to_color4f(c);
        assert!((c4.r - 1.0).abs() < f32::EPSILON);
        assert!(c4.g.abs() < f32::EPSILON);
        assert!(c4.b.abs() < f32::EPSILON);
        assert!((c4.a - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn to_color4f_zero_alpha_passes_through() {
        let c = Color::rgba(0, 0, 0, 0);
        let c4 = to_color4f(c);
        assert!(c4.a.abs() < f32::EPSILON);
    }

    #[test]
    fn build_fill_paint_solid_sets_color() {
        let p = build_fill_paint(&Paint::Solid(Color::rgba(255, 0, 0, 255)), None);
        let c = p.color4f();
        assert!((c.r - 1.0).abs() < f32::EPSILON);
        assert!(c.g.abs() < f32::EPSILON);
        assert!(c.b.abs() < f32::EPSILON);
        assert!((c.a - 1.0).abs() < f32::EPSILON);
        assert!(p.is_anti_alias());
    }

    #[test]
    fn build_stroke_paint_defaults_to_one_pixel_butt_miter() {
        let p = build_stroke_paint(&Paint::Solid(Color::rgba(0, 0, 0, 255)), None);
        assert!((p.stroke_width() - 1.0).abs() < f32::EPSILON);
        assert!(matches!(p.stroke_cap(), Cap::Butt));
        assert!(matches!(p.stroke_join(), Join::Miter));
    }

    // ── C1: build_effect_paint (runtime-effect fill) ──────────────────────────

    fn rect(w: f32, h: f32) -> Rect {
        Rect {
            origin: openapp_geo::space::Point::<Committed>::new(0.0, 0.0),
            size: openapp_geo::Size {
                width: w,
                height: h,
            },
        }
    }

    /// A valid shader declaring ONE `float2` uniform (8 bytes = 2 f32s). With
    /// the matching uniform count it produces a `Some(SkPaint)` shader; the
    /// compiled effect is cached (len 1) on the first build.
    #[test]
    fn build_effect_paint_matching_uniforms_yields_shader() {
        const SRC: &str =
            "uniform float2 size; half4 main(float2 c) { return half4(c.x / size.x, 0.0, 0.0, 1.0); }";
        let mut cache = EffectCache::new(4);
        let params = EffectParams::new(SRC, vec![100.0, 50.0], Color::rgba(0, 0, 0, 255));
        let got = build_effect_paint(&params, &mut cache, rect(100.0, 50.0));
        assert!(got.is_some(), "matching-uniform effect must yield a shader");
        assert_eq!(cache.len(), 1, "the compiled effect must be cached");
        assert_eq!(cache.miss_count(), 1);
    }

    /// **Uniform size mismatch is handled as an error, not a panic.** The same
    /// shader (expects 2 f32s) fed 1 f32 returns `None` (→ caller fallback fill)
    /// WITHOUT faulting Skia's draw-time uniform check, and the compiled effect
    /// stays cached (the shader is fine; only the caller's uniform count was
    /// wrong). Reverting the up-front size check in `build_effect_paint` would
    /// hand a wrong-size `Data` to `make_shader` — this witness proves we detect
    /// it first and degrade cleanly.
    #[test]
    fn build_effect_paint_uniform_mismatch_returns_none_not_panic() {
        const SRC: &str =
            "uniform float2 size; half4 main(float2 c) { return half4(c.x / size.x, 0.0, 0.0, 1.0); }";
        let mut cache = EffectCache::new(4);
        // Only ONE float supplied for a `float2` uniform (needs two).
        let params = EffectParams::new(SRC, vec![100.0], Color::rgba(0, 0, 0, 255));
        let got = build_effect_paint(&params, &mut cache, rect(100.0, 50.0));
        assert!(
            got.is_none(),
            "a uniform-block size mismatch must degrade to None, not build a \
             wrong-size shader"
        );
        // The shader itself compiled fine and is cached — only the caller's
        // uniform count was wrong (the per-source warn-dedup is covered by the
        // in-crate `effect_cache::tests` unit test).
        assert_eq!(
            cache.len(),
            1,
            "the effect compiled + cached despite the mismatch"
        );
    }

    /// Degenerate SkSL returns `None` (→ fallback) and caches nothing.
    #[test]
    fn build_effect_paint_degenerate_sksl_returns_none() {
        const SRC: &str = "definitely not sksl ((((";
        let mut cache = EffectCache::new(4);
        let params = EffectParams::new(SRC, vec![], Color::rgba(0, 0, 0, 255));
        let got = build_effect_paint(&params, &mut cache, rect(10.0, 10.0));
        assert!(got.is_none(), "degenerate SkSL must return None");
        assert_eq!(
            cache.len(),
            0,
            "a failed compile must not populate the cache"
        );
    }

    #[test]
    fn map_cap_round_trips_all_variants() {
        assert!(matches!(map_cap(StrokeCap::Butt), Cap::Butt));
        assert!(matches!(map_cap(StrokeCap::Round), Cap::Round));
        assert!(matches!(map_cap(StrokeCap::Square), Cap::Square));
    }

    #[test]
    fn map_join_round_trips_all_variants() {
        assert!(matches!(map_join(StrokeJoin::Miter), Join::Miter));
        assert!(matches!(map_join(StrokeJoin::Round), Join::Round));
        assert!(matches!(map_join(StrokeJoin::Bevel), Join::Bevel));
    }
}

#[cfg(test)]
mod pattern_raster_tests {
    use super::*;
    // SEAM-TEST-TAXONOMY: cell=Stroke × L8; kind=mechanism-witness; mechanism=shared stroke conversion makes flat dashes and circular dots in raster pixels
    #[test]
    fn dash_lengths_and_round_dot_caps_reach_pixels() {
        use crate::StrokePattern;
        for pattern in [
            StrokePattern::Solid,
            StrokePattern::Dashed,
            StrokePattern::Dotted,
        ] {
            let mut surface = skia_safe::surfaces::raster_n32_premul((80, 24)).unwrap();
            surface.canvas().clear(skia_safe::Color::WHITE);
            let paint = build_stroke_paint(
                &Paint::Solid(crate::Color::rgb(0, 0, 0)),
                Some(&Stroke {
                    width: 6.0,
                    pattern,
                    ..Default::default()
                }),
            );
            surface
                .canvas()
                .draw_line((10.0, 12.0), (70.0, 12.0), &paint);
            let info = skia_safe::ImageInfo::new(
                (80, 24),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
                None,
            );
            let mut rgba = vec![0; 80 * 24 * 4];
            assert!(surface.read_pixels(&info, &mut rgba, 80 * 4, (0, 0)));
            let ink = |x: usize, y: usize| rgba[(y * 80 + x) * 4] < 100;
            assert!(ink(11, 12));
            match pattern {
                StrokePattern::Solid => assert!(ink(34, 12)),
                StrokePattern::Dashed => {
                    assert!(ink(24, 12));
                    assert!(!ink(34, 12));
                }
                StrokePattern::Dotted => {
                    assert!(!ink(18, 12));
                    assert!(ink(28, 12));
                    assert!(!ink(30, 14), "dot corners are rounded, not square");
                }
            }
        }
    }
}

// w7-02: evaluate the unchanged immutable image after removing whole-device
// placement. A native inverse combining the large destination with the scale
// rounded image samples differently at otherwise identical integer placements.
pub(crate) fn normalized_image_paint(
    image: &skia_safe::Image,
    dst: Rect,
    original: &Matrix,
    cache: &mut EffectCache,
) -> SkPaint {
    let inverse = original
        .invert()
        .expect("image-sampler: unsupported singular transform");
    let (canonical, integer) = image_placement(image, dst, original);
    placed_image_paint(image, &canonical, integer, &inverse, cache)
}

/// Whether whole-pixel `placement` is one the `f32` pixel grid can name.
/// Farther out neighbouring pixels share a coordinate.
pub(super) fn on_pixel_grid(placement: (f64, f64)) -> bool {
    placement.0.abs() <= 16_777_216.0 && placement.1.abs() <= 16_777_216.0
}

/// Where `dst`'s first corner lands under `original`, in device pixels.
fn image_corner(dst: Rect, original: &Matrix) -> (f64, f64) {
    let mut matrix = [0.0; 9];
    original.get_9(&mut matrix);
    (
        f64::from(matrix[0]) * f64::from(dst.origin.x)
            + f64::from(matrix[1]) * f64::from(dst.origin.y)
            + f64::from(matrix[2]),
        f64::from(matrix[3]) * f64::from(dst.origin.x)
            + f64::from(matrix[4]) * f64::from(dst.origin.y)
            + f64::from(matrix[5]),
    )
}

/// Whether [`image_placement`] can place `dst` under `original`: its corner
/// is a pixel of the grid.
pub(crate) fn image_placeable(dst: Rect, original: &Matrix) -> bool {
    let (x, y) = image_corner(dst, original);
    on_pixel_grid((x.floor(), y.floor()))
}

/// Where an image drawn into `dst` under `original` lands: the image's own
/// geometry with only the fractional part of its device position, and the
/// whole device pixels that were taken out of it.
pub(crate) fn image_placement(
    image: &skia_safe::Image,
    dst: Rect,
    original: &Matrix,
) -> (Matrix, (f64, f64)) {
    assert!(
        original.is_finite() && !original.has_perspective(),
        "image-sampler: unsupported non-finite or perspective transform"
    );
    assert!(
        [dst.origin.x, dst.origin.y, dst.size.width, dst.size.height]
            .iter()
            .all(|value| value.is_finite()),
        "image-sampler: non-finite destination"
    );
    let mut matrix = [0.0; 9];
    original.get_9(&mut matrix);
    let (x, y) = image_corner(dst, original);
    let integer = (x.floor(), y.floor());
    assert!(
        on_pixel_grid(integer),
        "image-sampler: unsupported device placement range"
    );
    let scale = (
        dst.size.width / image.width() as f32,
        dst.size.height / image.height() as f32,
    );
    let canonical = Matrix::new_all(
        matrix[0] * scale.0,
        matrix[1] * scale.1,
        (x - integer.0) as f32,
        matrix[3] * scale.0,
        matrix[4] * scale.1,
        (y - integer.1) as f32,
        0.0,
        0.0,
        1.0,
    );
    (canonical, integer)
}

/// The paint that draws `image` with the geometry `canonical`, moved by the
/// whole device pixels `integer`. `inverse` undoes the transform of the
/// canvas it is drawn on.
pub(crate) fn placed_image_paint(
    image: &skia_safe::Image,
    canonical: &Matrix,
    integer: (f64, f64),
    inverse: &Matrix,
    cache: &mut EffectCache,
) -> SkPaint {
    let material = image
        .to_shader(
            (TileMode::Decal, TileMode::Decal),
            SamplingOptions::default(),
            Some(canonical),
        )
        .expect("image-sampler: immutable material refused");
    normalized_device_material(material, integer, inverse, cache)
}

// One device evaluator for immutable material: integer placement is applied
// once after the source shader's fractional geometry has been constructed.
fn normalized_device_material(
    material: Shader,
    integer: (f64, f64),
    inverse: &Matrix,
    cache: &mut EffectCache,
) -> SkPaint {
    assert!(
        on_pixel_grid(integer),
        "material-sampler: unsupported device placement range"
    );
    const SOURCE:&str="uniform float2 placement; uniform shader material; half4 main(float2 p) { return material.eval(p - placement); }";
    let effect = cache
        .get_or_compile(EffectKey::from_static_source(SOURCE), || {
            RuntimeEffect::make_for_shader(SOURCE, None)
        })
        .expect("material-sampler: normalized evaluator unavailable; no native fallback");
    let uniforms = [
        (integer.0 as f32).to_le_bytes(),
        (integer.1 as f32).to_le_bytes(),
    ]
    .concat();
    let shader = effect
        .make_shader(
            Data::new_copy(&uniforms),
            &[skia_safe::runtime_effect::ChildPtr::Shader(material)],
            Some(inverse),
        )
        .expect("material-sampler: normalized evaluator refused; no native fallback");
    let mut paint = SkPaint::default();
    paint.set_shader(shader);
    paint
}

/// Remove only whole-device translation from the receiving transform. Gradient
/// coordinates remain declared material inputs, including arbitrary finite
/// endpoints: an off-screen anchor is not a device-placement refusal.
pub(crate) fn normalized_fill_paint(
    paint: &Paint,
    gradient: &mut GradientCache,
    dest: Option<Rect>,
    original: &Matrix,
    effects: &mut EffectCache,
) -> SkPaint {
    if !matches!(paint, Paint::LinearGradient(_) | Paint::RadialGradient(_)) {
        return build_fill_paint_with_cache(paint, gradient, dest);
    }
    assert!(
        original.is_finite() && !original.has_perspective(),
        "gradient-sampler: unsupported non-finite or perspective transform"
    );
    let inverse = original
        .invert()
        .expect("gradient-sampler: unsupported singular transform");
    let mut matrix = [0.0; 9];
    original.get_9(&mut matrix);
    let integer = (f64::from(matrix[2]).floor(), f64::from(matrix[5]).floor());
    if !on_pixel_grid(integer) {
        // No whole pixel to measure the material from: it maps natively.
        return build_fill_paint_with_cache(paint, gradient, dest);
    }
    let canonical = Matrix::new_all(
        matrix[0],
        matrix[1],
        (f64::from(matrix[2]) - integer.0) as f32,
        matrix[3],
        matrix[4],
        (f64::from(matrix[5]) - integer.1) as f32,
        0.0,
        0.0,
        1.0,
    );
    let declared = build_fill_paint_with_cache(paint, gradient, dest);
    // Degenerate gradients retain their existing declared base-colour policy.
    let Some(shader) = declared.shader() else {
        return declared;
    };
    let mut result = normalized_device_material(
        shader.with_local_matrix(&canonical),
        integer,
        &inverse,
        effects,
    );
    result.set_anti_alias(true);
    result
}

pub(crate) fn normalized_stroke_paint(
    paint: &Paint,
    stroke: &Stroke,
    gradient: &mut GradientCache,
    original: &Matrix,
    effects: &mut EffectCache,
) -> SkPaint {
    if !matches!(paint, Paint::LinearGradient(_) | Paint::RadialGradient(_)) {
        return build_stroke_paint(paint, Some(stroke));
    }
    let mut result = build_stroke_paint(&Paint::TRANSPARENT, Some(stroke));
    // The shader owns the declared colour/alpha. Its neutral receiver must
    // be fully opaque; the transparent constructor is only an ink-free way
    // to establish stroke geometry and path-effect fields.
    result.set_alpha(255);
    let material = normalized_fill_paint(paint, gradient, None, original, effects);
    result.set_shader(material.shader());
    result
}

pub(crate) fn build_native_background(paint: &Paint) -> SkPaint {
    let mut result = SkPaint::default();
    apply_paint_source(&mut result, paint, None);
    result
}
