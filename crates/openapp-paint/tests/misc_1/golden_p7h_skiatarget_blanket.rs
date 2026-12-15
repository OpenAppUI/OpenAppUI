//! **Phase 7 hardening — cov3-skiatarget-goldens: SkiaTarget blanket
//! ABSOLUTE raster goldens (the behavior-preservation safety net for M4).**
//!
//! # Why this file exists (the coverage gap it closes)
//!
//! Phase 7 (p7-02a) introduced the SHARED-DRAW-CORE: ONE blanket
//! `impl<T: SkiaTarget> Painter for T` (crates/openapp-paint/src/skia/
//! painter.rs:1554) carries ALL ~20 drawing-method bodies ONCE — both the
//! raster `SkiaPainter` and the GPU `MetalSkiaPainter` route every draw
//! through it. Today the ONLY behavioral coverage of those shared bodies is
//! DETERMINISM (two-painters-byte-equal, e.g. p7-02b's cross-frame matrix
//! seams). Determinism would NOT catch a real DRIFT of a shared body: if a
//! shared method changed output in a way that is *identical on both sides of
//! the determinism compare* (e.g. `push_layer` started ignoring opacity, or
//! `concat` dropped the shear term, or `clip_rrect` stopped excluding the
//! corners), every determinism witness would stay GREEN while the pixels
//! silently changed. ABSOLUTE goldens are the missing axis: a committed PNG
//! pins the EXACT rendering math of the shared body, so any drift REDs.
//!
//! # PRODUCTION SYMBOL bound (no coverage theater)
//!
//! Every golden drives the REAL production blanket. `build_test_painter`
//! (crates/openapp-paint/src/test_support/mod.rs:59) returns a real
//! `crate::SkiaPainter` (via `SkiaPainter::for_test`), which gets its
//! `Painter` impl SOLELY from the blanket `impl<T: SkiaTarget> Painter for
//! T` — `SkiaPainter` has NO `impl Painter` of its own; it impls only the
//! 3-accessor `SkiaTarget` glue (painter.rs:2162). So `p.push_layer(..)`,
//! `p.concat(..)`, `p.clip_rrect(..)`, `p.fill_path(..)`, `p.stroke_path(.., &openapp_paint::Stroke::default())`,
//! `p.draw_shadow(..)` below call the EXACT blanket bodies the GPU painter
//! also runs. There is no local reimplementation; the goldens pin the
//! single source of truth.
//!
//! # Which ops, and why these (catchable by golden, NOT by determinism)
//!
//! - `push_layer(opacity)` — opacity blend of an overlapped fill. Determinism
//!   can't catch "opacity ignored" (it's symmetric). A golden can: the blend
//!   pixels differ when opacity is dropped.
//! - `concat(sheared affine)` — a SHEARED (off-diagonal) affine. The blanket's
//!   whole-matrix `Matrix::new_all(a,c,e,b,d,f,…)` mapping (painter.rs:1592)
//!   makes the shear survive; a TRS-decomposition regression that drops the
//!   skew term would still be deterministic but would shift pixels.
//! - `clip_rrect(corner-exclusion)` — a flood fill clipped to a rounded rect;
//!   the rounded CORNERS must stay background. A regression to a square clip
//!   is deterministic but paints the corners.
//! - non-empty `fill_path` / `stroke_path` / `draw_shadow` — over a REAL,
//!   non-empty `Path::rect_for_test` footprint (path.rs:45), unlike the
//!   pp-golden-5 EMPTY-path honesty goldens which raster nothing. These pin
//!   that the blanket actually rasters the path geometry / the drop-shadow
//!   filter graph.
//!
//! # Raster goldens are EXACT (TEST DOCTRINE (3) — no false green)
//!
//! These are RASTER-only (same backend, same rasterizer) so the verdict is
//! `GoldenMode::Strict` (byte-equal). TOLERANCE is reserved for CROSS-backend
//! Metal-vs-raster fidelity (NOT in scope here — see p7-02b / the live-Mac
//! fidelity gate). Every `assert_golden_with` `Result` is `.unwrap`'d/matched —
//! NEVER `let _ = …`.
//!
//! # RED-on-disk-first (AP#15, structural)
//!
//! The committed PNGs are generated once via `UPDATE_GOLDENS=1` against the
//! confirmed-correct blanket render and committed; before that the test is
//! RED (`GoldenError::Missing`). The first run is the diagnostic; the
//! committed PNG is the gate.
//!
//! # Load-bearing mutation (AP#18 / coverage-doctrine)
//!
//! `push_layer_opacity_golden_is_mutation_sensitive` re-renders the SAME
//! overlapped-fill scene but with opacity FORCED to 1.0 (the exact pixels a
//! "push_layer ignores opacity" production mutation would produce — making
//! the blanket call `save_layer_alpha_f(None, 1.0)`) and strict-compares it
//! against the COMMITTED opacity golden. The verdict MUST be a `Mismatch`:
//! if it were `Ok`, the golden would be insensitive to the opacity the
//! blanket body applies (would survive the regression); if `Missing`, the
//! reference golden was never committed. This proves the opacity golden pins
//! the blanket's rendering math, not "a draw call happened." The
//! by-hand-mutation-against-production proof (edit painter.rs:1829 to drop
//! the opacity, watch this file RED, revert) is recorded in the campaign
//! result.

#![forbid(unsafe_code)]

use openapp_geo::Affine;
use openapp_paint::test_support::golden::{assert_golden_with, GoldenError, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Path, Shadow};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 96;
const H: i32 = 96;

/// Allocate a fresh raster surface pre-cleared to opaque white so the diff
/// visualisation is legible and the strict compare is over a deterministic
/// backdrop (the test-mode painter does NOT clear; we clear explicitly).
fn fresh_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
    surface
}

// ── push_layer(opacity) — the opacity blend a golden catches ──────────────
//
// Paint an OPAQUE blue base rect, then `push_layer(0.5)` and paint an opaque
// red rect overlapping it; `pop_layer` composites the layer at 50% opacity.
// The overlap region is a blue/red blend that ONLY exists because the layer
// applied < 1.0 opacity. A `push_layer`-ignores-opacity regression would
// composite the red at full opacity (overlap = solid red) — a different,
// still-deterministic image this golden pins against.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=blanket-raster-push_layer-opacity-blend
#[test]
fn primitive_golden_blanket_push_layer_opacity() {
    {
        let __w606_input_0 = "p7h/skiatarget_blanket/push_layer_opacity";
        let __w606_input_1 = |p: &mut dyn Painter| {
            // Opaque base fill.
            p.fill_rect(
                openapp_geo::space::Rect::new(8.0, 8.0, 56.0, 56.0),
                &Paint::Solid(Color::rgb(0x20, 0x40, 0xC0)),
            );
            // A 50%-opacity layer over an overlapping opaque red fill.
            p.push_layer(0.5);
            p.fill_rect(
                openapp_geo::space::Rect::new(32.0, 32.0, 56.0, 56.0),
                &Paint::Solid(Color::rgb(0xE0, 0x20, 0x20)),
            );
            p.pop_layer();
        };
        let name: &str = __w606_input_0;
        let draw = __w606_input_1;

        let surface = fresh_surface();
        let mut painter = build_test_painter(surface);
        draw(&mut painter);
        let mut surface =
            drain_test_painter(painter).expect("test-mode painter must yield surface");
        assert_golden_with(name, &mut surface, GoldenMode::Strict).unwrap_or_else(|e| {
            panic!(
                "cov3-skiatarget-goldens: blanket-body raster golden {name:?} failed its STRICT \
             verdict. First run (no committed PNG) returns Missing — re-run with \
             `UPDATE_GOLDENS=1` to generate, review the PNG, and commit it. A Mismatch after \
             commit means a SHARED blanket drawing body drifted (the exact regression class \
             determinism cannot catch). Error: {e:?}"
            )
        });
    };
}

// ── concat(sheared affine) — the off-diagonal skew a golden catches ───────
//
// Concat a SHEARED affine (a unit X-shear: x' = x + 0.5·y) then fill an
// axis-aligned rect; the shear turns the rect into a parallelogram. The
// blanket's whole-matrix `Matrix::new_all` mapping carries the off-diagonal
// `c = 0.5` skew term verbatim. A TRS-decomposition regression that dropped
// the skew would paint an un-sheared rect — deterministic but different.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=blanket-raster-concat-sheared-affine
#[test]
fn primitive_golden_blanket_concat_sheared_affine() {
    {
        let __w606_input_0 = "p7h/skiatarget_blanket/concat_sheared_affine";
        let __w606_input_1 = |p: &mut dyn Painter| {
            // Affine [a, b, c, d, e, f] applies x' = a·x + c·y + e,
            // y' = b·x + d·y + f. An X-shear: a=1, d=1, c=0.5 (skewX), b=0.
            let shear = Affine::from_array([1.0, 0.0, 0.5, 1.0, 0.0, 0.0]);
            p.concat(shear);
            p.fill_rect(
                openapp_geo::space::Rect::new(8.0, 8.0, 40.0, 40.0),
                &Paint::Solid(Color::rgb(0x10, 0x80, 0x40)),
            );
        };
        let name: &str = __w606_input_0;
        let draw = __w606_input_1;

        let surface = fresh_surface();
        let mut painter = build_test_painter(surface);
        draw(&mut painter);
        let mut surface =
            drain_test_painter(painter).expect("test-mode painter must yield surface");
        assert_golden_with(name, &mut surface, GoldenMode::Strict).unwrap_or_else(|e| {
            panic!(
                "cov3-skiatarget-goldens: blanket-body raster golden {name:?} failed its STRICT \
             verdict. First run (no committed PNG) returns Missing — re-run with \
             `UPDATE_GOLDENS=1` to generate, review the PNG, and commit it. A Mismatch after \
             commit means a SHARED blanket drawing body drifted (the exact regression class \
             determinism cannot catch). Error: {e:?}"
            )
        });
    };
}

// ── clip_rrect(corner-exclusion) — the rounded corners a golden catches ───
//
// Clip to a rounded rect, then flood the FULL surface with a solid fill. The
// rounded corners outside the rrect MUST stay white (excluded). A regression
// that clipped to a SQUARE rect (radius dropped) would flood the corners too
// — deterministic but different. The golden pins the corner exclusion.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=blanket-raster-clip_rrect-corner-exclusion
#[test]
fn primitive_golden_blanket_clip_rrect_corner_exclusion() {
    {
        let __w606_input_0 = "p7h/skiatarget_blanket/clip_rrect_corner_exclusion";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.clip_rrect(openapp_geo::space::Rect::new(8.0, 8.0, 80.0, 80.0), 24.0);
            // Flood the entire surface; only the rrect interior should fill.
            p.fill_rect(
                openapp_geo::space::Rect::new(0.0, 0.0, 96.0, 96.0),
                &Paint::Solid(Color::rgb(0xC0, 0x30, 0x60)),
            );
        };
        let name: &str = __w606_input_0;
        let draw = __w606_input_1;

        let surface = fresh_surface();
        let mut painter = build_test_painter(surface);
        draw(&mut painter);
        let mut surface =
            drain_test_painter(painter).expect("test-mode painter must yield surface");
        assert_golden_with(name, &mut surface, GoldenMode::Strict).unwrap_or_else(|e| {
            panic!(
                "cov3-skiatarget-goldens: blanket-body raster golden {name:?} failed its STRICT \
             verdict. First run (no committed PNG) returns Missing — re-run with \
             `UPDATE_GOLDENS=1` to generate, review the PNG, and commit it. A Mismatch after \
             commit means a SHARED blanket drawing body drifted (the exact regression class \
             determinism cannot catch). Error: {e:?}"
            )
        });
    };
}

// ── non-empty fill_path — real path geometry a golden catches ─────────────
//
// Unlike the pp-golden-5 EMPTY-path honesty goldens (which raster nothing),
// drive `fill_path` over a REAL non-empty rectangle path built via the
// `Path::rect_for_test` seam (path.rs:45). Pins that the blanket actually
// rasters the path's geometry through `canvas.draw_path`.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=blanket-raster-fill_path-nonempty
#[test]
fn primitive_golden_blanket_fill_path_nonempty() {
    {
        let __w606_input_0 = "p7h/skiatarget_blanket/fill_path_nonempty";
        let __w606_input_1 = |p: &mut dyn Painter| {
            let path = Path::rect_for_test(openapp_geo::space::Rect::new(20.0, 20.0, 56.0, 56.0));
            p.fill_path(&path, &Paint::Solid(Color::rgb(0x30, 0x30, 0xB0)));
        };
        let name: &str = __w606_input_0;
        let draw = __w606_input_1;

        let surface = fresh_surface();
        let mut painter = build_test_painter(surface);
        draw(&mut painter);
        let mut surface =
            drain_test_painter(painter).expect("test-mode painter must yield surface");
        assert_golden_with(name, &mut surface, GoldenMode::Strict).unwrap_or_else(|e| {
            panic!(
                "cov3-skiatarget-goldens: blanket-body raster golden {name:?} failed its STRICT \
             verdict. First run (no committed PNG) returns Missing — re-run with \
             `UPDATE_GOLDENS=1` to generate, review the PNG, and commit it. A Mismatch after \
             commit means a SHARED blanket drawing body drifted (the exact regression class \
             determinism cannot catch). Error: {e:?}"
            )
        });
    };
}

// ── non-empty stroke_path — real path stroke a golden catches ─────────────

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=blanket-raster-stroke_path-nonempty
#[test]
fn primitive_golden_blanket_stroke_path_nonempty() {
    {
        let __w606_input_0 = "p7h/skiatarget_blanket/stroke_path_nonempty";
        let __w606_input_1 = |p: &mut dyn Painter| {
            let path = Path::rect_for_test(openapp_geo::space::Rect::new(24.0, 24.0, 48.0, 48.0));
            p.stroke_path(
                &path,
                &Paint::Solid(Color::rgb(0xB0, 0x60, 0x10)),
                &openapp_paint::Stroke::default(),
            );
        };
        let name: &str = __w606_input_0;
        let draw = __w606_input_1;

        let surface = fresh_surface();
        let mut painter = build_test_painter(surface);
        draw(&mut painter);
        let mut surface =
            drain_test_painter(painter).expect("test-mode painter must yield surface");
        assert_golden_with(name, &mut surface, GoldenMode::Strict).unwrap_or_else(|e| {
            panic!(
                "cov3-skiatarget-goldens: blanket-body raster golden {name:?} failed its STRICT \
             verdict. First run (no committed PNG) returns Missing — re-run with \
             `UPDATE_GOLDENS=1` to generate, review the PNG, and commit it. A Mismatch after \
             commit means a SHARED blanket drawing body drifted (the exact regression class \
             determinism cannot catch). Error: {e:?}"
            )
        });
    };
}

// ── non-empty draw_shadow — the drop-shadow filter graph a golden catches ─
//
// Drive `draw_shadow` over a REAL casting rect. The blanket composes a
// drop-shadow image filter (blur + color); the golden pins the rasterized
// shadow footprint. A regression in the filter graph (wrong offset/blur/
// color) is deterministic but produces different pixels.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=blanket-raster-draw_shadow-nonempty
#[test]
fn primitive_golden_blanket_draw_shadow_nonempty() {
    {
        let __w606_input_0 = "p7h/skiatarget_blanket/draw_shadow_nonempty";
        let __w606_input_1 = |p: &mut dyn Painter| {
            let path = Path::rect_for_test(openapp_geo::space::Rect::new(28.0, 28.0, 40.0, 40.0));
            p.draw_shadow(
                &path,
                &Shadow::new(
                    openapp_geo::space::Point::new(6.0, 6.0),
                    6.0,
                    Color::rgba(0x00, 0x00, 0x00, 0xA0),
                ),
            );
        };
        let name: &str = __w606_input_0;
        let draw = __w606_input_1;

        let surface = fresh_surface();
        let mut painter = build_test_painter(surface);
        draw(&mut painter);
        let mut surface =
            drain_test_painter(painter).expect("test-mode painter must yield surface");
        assert_golden_with(name, &mut surface, GoldenMode::Strict).unwrap_or_else(|e| {
            panic!(
                "cov3-skiatarget-goldens: blanket-body raster golden {name:?} failed its STRICT \
             verdict. First run (no committed PNG) returns Missing — re-run with \
             `UPDATE_GOLDENS=1` to generate, review the PNG, and commit it. A Mismatch after \
             commit means a SHARED blanket drawing body drifted (the exact regression class \
             determinism cannot catch). Error: {e:?}"
            )
        });
    };
}

// ── Sanity floors: the goldens carry REAL pixels (non-vacuity) ────────────
//
// Guards the mutation arm + the goldens against a degenerate "blank golden
// trivially matches blank render" false-green. The push_layer scene must
// introduce a blended (neither pure base nor pure overlay) pixel; the
// clip_rrect scene must leave a CORNER white (the exclusion) AND fill the
// centre.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=blanket-push_layer-blend-nonvacuous
#[test]
fn push_layer_opacity_render_has_a_blended_pixel() {
    let (_, _, rgba) = render_push_layer_scene(0.5);
    // The base is blueish (0x20,0x40,0xC0), the overlay red (0xE0,0x20,0x20).
    // At 50% opacity the overlap is NEITHER — a blend with a mid red channel
    // and a non-trivial blue channel. Assert at least one pixel exists that
    // is neither (near-)pure base nor (near-)pure overlay nor white.
    let blended = rgba.chunks_exact(4).any(|px| {
        let (r, g, b) = (px[0], px[1], px[2]);
        let is_white = r > 0xF0 && g > 0xF0 && b > 0xF0;
        let near_base = r < 0x60 && b > 0x90;
        let near_overlay = r > 0xC0 && g < 0x40 && b < 0x40;
        !is_white && !near_base && !near_overlay
    });
    assert!(
        blended,
        "push_layer(0.5) produced no blended pixel — the opacity golden + its mutation arm \
         would be vacuous (the layer is compositing at full opacity already)."
    );
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=blanket-clip_rrect-corner-white-floor
#[test]
fn clip_rrect_corner_exclusion_leaves_corner_white_and_centre_filled() {
    let surface = fresh_surface();
    let mut painter = build_test_painter(surface);
    painter.clip_rrect(openapp_geo::space::Rect::new(8.0, 8.0, 80.0, 80.0), 24.0);
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 96.0, 96.0),
        &Paint::Solid(Color::rgb(0xC0, 0x30, 0x60)),
    );
    let mut surface = drain_test_painter(painter).expect("drain painter");
    let (w, _h, rgba) = read_rgba(&mut surface);
    let px = |x: usize, y: usize| -> [u8; 3] {
        let i = (y * w as usize + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    // The extreme top-left corner (2,2) is OUTSIDE the rounded clip → white.
    let corner = px(2, 2);
    assert!(
        corner[0] > 0xF0 && corner[1] > 0xF0 && corner[2] > 0xF0,
        "clip_rrect corner (2,2) = {corner:?}, expected white — the rounded corner was \
         filled, so the clip is not excluding the corners (a square-clip regression would \
         look like this)."
    );
    // The centre (48,48) is INSIDE → filled with the rose fill (red-dominant).
    let centre = px(48, 48);
    assert!(
        centre[0] > 0x90 && centre[1] < 0x80,
        "clip_rrect centre (48,48) = {centre:?}, expected the rose fill — nothing was painted \
         inside the clip, the golden would be vacuous."
    );
}

// ── Load-bearing mutation (AP#18) — opacity golden is mutation-sensitive ──
//
// Re-render the EXACT push_layer scene but with opacity FORCED to 1.0 — the
// pixels a "push_layer ignores opacity" production mutation (painter.rs:1829
// `save_layer_alpha_f(None, opacity)` → `…, 1.0`) would produce — and
// strict-compare against the COMMITTED 0.5-opacity golden. Verdict MUST be a
// Mismatch (NOT Ok = golden insensitive to opacity; NOT Missing = reference
// uncommitted). This proves the golden pins the blanket's opacity math.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=blanket-push_layer-opacity-mutation-reds-strict-verdict
#[test]
fn push_layer_opacity_golden_is_mutation_sensitive() {
    // GUARD: under `UPDATE_GOLDENS`, `assert_golden_with` WRITES the surface
    // to the golden path instead of comparing — which would overwrite the
    // REFERENCE 0.5-opacity golden with the MUTATED (1.0) render. The
    // mutation arm is comparison-only; skip it during golden regeneration so
    // the reference golden stays the unmutated render.
    if openapp_paint::test_support::golden::GoldenUpdate::from_env()
        == openapp_paint::test_support::golden::GoldenUpdate::Bless
    {
        eprintln!(
            "[AP#18] skipped under UPDATE_GOLDENS (mutation arm is comparison-only; it must \
             not rewrite the reference opacity golden)."
        );
        return;
    }

    // Render the SAME scene with opacity forced to 1.0 (the mutation's pixels).
    let (w, h, _rgba) = render_push_layer_scene(1.0);
    assert!(
        w == W as u32 && h == H as u32,
        "scene dims drifted: {w}x{h}"
    );
    let surface = fresh_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::new(8.0, 8.0, 56.0, 56.0),
        &Paint::Solid(Color::rgb(0x20, 0x40, 0xC0)),
    );
    painter.push_layer(1.0); // MUTATED: 0.5 → 1.0 (opacity ignored)
    painter.fill_rect(
        openapp_geo::space::Rect::new(32.0, 32.0, 56.0, 56.0),
        &Paint::Solid(Color::rgb(0xE0, 0x20, 0x20)),
    );
    painter.pop_layer();
    let mut surface = drain_test_painter(painter).expect("drain painter");

    let verdict = assert_golden_with(
        "p7h/skiatarget_blanket/push_layer_opacity",
        &mut surface,
        GoldenMode::Strict,
    );

    match verdict {
        Err(GoldenError::Mismatch { .. }) => {
            // Expected: the committed 0.5-opacity golden differs from the
            // opacity-ignored (1.0) render.
        }
        Ok(()) => panic!(
            "AP#18 FAILED: the push_layer golden matched an opacity-IGNORED (1.0) render — the \
             golden is insensitive to the layer opacity the blanket body applies (would survive \
             a `push_layer` regression that drops opacity). The golden must pin pixels, not \
             draw-call presence."
        ),
        Err(GoldenError::Missing { path }) => panic!(
            "AP#18 cannot run: the reference opacity golden is not committed at {path:?}. \
             Generate it via `UPDATE_GOLDENS=1` against the 0.5-opacity render and commit it \
             before exercising the mutation arm."
        ),
        Err(other) => panic!("AP#18: unexpected golden error (expected Mismatch): {other:?}"),
    }
}

// ── Shared fixtures ───────────────────────────────────────────────────────

/// Render the canonical push_layer scene at the given `opacity` and read it
/// back as `(w, h, rgba)`. The drawing routes through the REAL blanket via
/// `build_test_painter`.
fn render_push_layer_scene(opacity: f32) -> (u32, u32, Vec<u8>) {
    let surface = fresh_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::new(8.0, 8.0, 56.0, 56.0),
        &Paint::Solid(Color::rgb(0x20, 0x40, 0xC0)),
    );
    painter.push_layer(opacity);
    painter.fill_rect(
        openapp_geo::space::Rect::new(32.0, 32.0, 56.0, 56.0),
        &Paint::Solid(Color::rgb(0xE0, 0x20, 0x20)),
    );
    painter.pop_layer();
    let mut surface = drain_test_painter(painter).expect("drain painter");
    read_rgba(&mut surface)
}

/// Read a surface back as `(w, h, rgba)`.
fn read_rgba(surface: &mut skia_safe::Surface) -> (u32, u32, Vec<u8>) {
    let w = surface.width() as u32;
    let h = surface.height() as u32;
    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (w as i32, h as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed for {w}x{h}");
    (w, h, rgba)
}
