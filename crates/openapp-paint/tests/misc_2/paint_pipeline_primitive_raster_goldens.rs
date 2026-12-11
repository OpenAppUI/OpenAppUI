//! **Phase 4.9 — P4.9.10 gap pp-golden-5: primitive raster goldens.**
//!
//! The only committed golden under `openapp-paint` is the 64×64 harness
//! self-test (`tests/goldens/golden_harness_self_test.png`); NO golden
//! pinned any `Painter` primitive raster. A rendering-math regression
//! that keeps cache semantics but draws wrong pixels (the gap's exact
//! failure mode) was invisible. This file commits one strict-verdict
//! golden per drivable `Painter` primitive over `build_test_painter`
//! (`test_support/mod.rs:59`) + `assert_golden_with(..., GoldenMode::
//! Strict)?` (`golden.rs:213`).
//!
//! # Verdict ENFORCED (TEST DOCTRINE (3) — no false green)
//!
//! Every `assert_golden_with` call's `Result` is `?`/`.expect()`'d —
//! NEVER `let _ = assert_golden_with(...)` (the pg-1 discard class the
//! phase exists to kill). With no committed PNG, `assert_golden_with`
//! returns `GoldenError::Missing` → RED until the golden is generated
//! (`UPDATE_GOLDENS=1`) and committed; the first run is the diagnostic,
//! the committed PNG is the gate.
//!
//! # RED-on-disk-first (AP#15, structural)
//!
//! YES — structurally. The committed PNGs are generated once via the
//! `UPDATE_GOLDENS` workflow against a confirmed-correct render and then
//! committed; before that the test is RED (`Missing`).
//!
//! # Load-bearing mutation (AP#18 / D6)
//!
//! For one primitive (the linear gradient), change a paint parameter —
//! the gradient stop color — and the strict-mode golden mismatches →
//! RED with a `.diff.png`. The `mutated_*` helpers below are dead at
//! rest; the test `gradient_golden_mutation_reds_the_strict_verdict`
//! exercises the mutation against the COMMITTED gradient golden and
//! asserts the strict verdict is a `Mismatch` (NOT `Ok`, NOT `Missing`),
//! proving the golden pins rendering math, not "a draw call happened."
//!
//! # The Path-primitive honesty (D8 — literal residual)
//!
//! `fill_path` / `stroke_path` / `draw_shadow` take a `&Path`, but
//! `openapp_paint::Path` ships NO public geometry-building API at v0.1
//! (`path.rs`: the `skia: Option<skia_safe::Path>` field is
//! `pub(crate)` and "always reads as `None` at runtime; P1.x adds the
//! construction API that populates this field" — that construction API
//! has not landed). A test crate can only construct `Path::new()` (an
//! EMPTY path), which rasters zero pixels. The empty-path goldens below
//! therefore pin the HONEST v0.1 behavior ("an empty path rasters
//! nothing over the background"); a geometry-fed path/shadow/stroke
//! raster is genuinely unreachable through the public surface and is
//! recorded as the labelled residual
//! `[Phase 4.9 — path-geometry raster goldens blocked: openapp-paint
//! ships no public Path-building API at v0.1; v0.x adds the geometry
//! constructor]`. This is a TRUTH-BOMB, not a stub-green: the empty-path
//! golden is a real enforced verdict on the only reachable behavior.

#![forbid(unsafe_code)]

use openapp_paint::test_support::golden::{assert_golden_with, GoldenError, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, LinearGradient, Paint, Painter, Path, RadialGradient, Shadow};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 96;
const H: i32 = 96;

/// Allocate a fresh raster surface pre-cleared to an opaque white
/// background so the diff visualisation is legible and the strict
/// comparison is over a deterministic backdrop (the test-mode painter
/// does NOT clear; we clear explicitly).
fn fresh_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
    surface
}

// ── The drivable primitive goldens ────────────────────────────────────
//
// Geometry-bearing primitives whose raster is fully determined by the
// public API: solid + gradient fills, rounded rects, strokes, circle.
// Each is one strict-enforced committed golden.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-fill_rect-solid
#[test]
fn primitive_golden_fill_rect_solid() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/fill_rect_solid";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.fill_rect(
                openapp_geo::space::Rect::new(16.0, 16.0, 64.0, 48.0),
                &Paint::Solid(Color::rgb(0x20, 0x60, 0xC0)),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-fill_rect-linear-gradient
#[test]
fn primitive_golden_fill_rect_linear_gradient() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/fill_rect_linear_gradient";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.fill_rect(
                openapp_geo::space::Rect::new(8.0, 8.0, 80.0, 80.0),
                &linear_gradient_ref(),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-fill_rect-radial-gradient
#[test]
fn primitive_golden_fill_rect_radial_gradient() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/fill_rect_radial_gradient";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.fill_rect(
                openapp_geo::space::Rect::new(8.0, 8.0, 80.0, 80.0),
                &Paint::RadialGradient(RadialGradient::new(
                    openapp_geo::space::Point::new(48.0, 48.0),
                    40.0,
                    vec![
                        (0.0, Color::rgb(0xFF, 0xFF, 0x00)),
                        (1.0, Color::rgb(0x00, 0x40, 0xFF)),
                    ],
                )),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-fill_rrect
#[test]
fn primitive_golden_fill_rrect() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/fill_rrect";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.fill_rrect(
                openapp_geo::space::Rect::new(16.0, 16.0, 64.0, 64.0),
                16.0,
                &Paint::Solid(Color::rgb(0xC0, 0x30, 0x40)),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-stroke_rect
#[test]
fn primitive_golden_stroke_rect() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/stroke_rect";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.stroke_rect(
                openapp_geo::space::Rect::new(20.0, 20.0, 56.0, 56.0),
                &Paint::Solid(Color::rgb(0x10, 0x80, 0x30)),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-stroke_rrect
#[test]
fn primitive_golden_stroke_rrect() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/stroke_rrect";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.stroke_rrect(
                openapp_geo::space::Rect::new(20.0, 20.0, 56.0, 56.0),
                12.0,
                &Paint::Solid(Color::rgb(0x80, 0x40, 0xC0)),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-fill_circle
#[test]
fn primitive_golden_fill_circle() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/fill_circle";
        let __w606_input_1 = |p: &mut dyn Painter| {
            p.fill_circle(
                openapp_geo::space::Point::new(48.0, 48.0),
                32.0,
                &Paint::Solid(Color::rgb(0xE0, 0x80, 0x10)),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// ── The Path-primitive HONEST goldens (D8 residual) ───────────────────
//
// `fill_path` / `stroke_path` / `draw_shadow` over the only Path a test
// crate can build — an EMPTY `Path::new()`. These raster nothing over
// the white backdrop; the golden pins that HONEST v0.1 behavior. The
// geometry-fed raster is unreachable through the public surface (see
// the module rustdoc's labelled residual). The golden is still a real
// enforced verdict — it catches a regression that makes an empty-path
// draw scribble pixels.

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-fill_path-empty-honest
// [Phase 4.9 — path-geometry raster goldens blocked: openapp-paint ships no public Path-building API at v0.1; v0.x adds the geometry constructor]
#[test]
fn primitive_golden_fill_path_empty_rasters_nothing() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/fill_path_empty";
        let __w606_input_1 = |p: &mut dyn Painter| {
            let path = Path::new();
            p.fill_path(&path, &Paint::Solid(Color::rgb(0x00, 0x00, 0x00)));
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=ship-gate; mechanism=primitive-raster-draw_shadow-empty-honest
// [Phase 4.9 — path-geometry raster goldens blocked: openapp-paint ships no public Path-building API at v0.1; v0.x adds the geometry constructor]
#[test]
fn primitive_golden_draw_shadow_empty_rasters_nothing() {
    {
        let __w606_input_0 = "p4_9_10/primitive_raster/draw_shadow_empty";
        let __w606_input_1 = |p: &mut dyn Painter| {
            let path = Path::new();
            p.draw_shadow(
                &path,
                &Shadow::new(
                    openapp_geo::space::Point::new(4.0, 4.0),
                    8.0,
                    Color::rgba(0x00, 0x00, 0x00, 0x80),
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
                "P4.9.10 pp-golden-5: primitive raster golden {name:?} failed its STRICT verdict. \
             First run (no committed PNG) returns Missing — re-run with `UPDATE_GOLDENS=1` to \
             generate, review the PNG, and commit it. A Mismatch after commit means the \
             primitive's rendering math drifted. Error: {e:?}"
            )
        });
    };
}

// ── Sanity floor: the gradient golden is NON-BLANK ────────────────────
//
// Guards against a degenerate "blank golden trivially matches blank
// render" false-green for the gradient witness specifically (the
// mutation arm below depends on the gradient golden carrying real
// pixels).

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=primitive-raster-gradient-nonblank-floor
#[test]
fn linear_gradient_render_is_non_blank() {
    let surface = fresh_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::new(8.0, 8.0, 80.0, 80.0),
        &linear_gradient_ref(),
    );
    let mut surface = drain_test_painter(painter).expect("drain painter");
    let (w, h, rgba) = read_rgba(&mut surface);
    // The white backdrop is (0xFF,0xFF,0xFF,0xFF); a gradient fill must
    // introduce at least one pixel that is NOT white.
    let non_white = rgba
        .chunks_exact(4)
        .any(|px| px[0] != 0xFF || px[1] != 0xFF || px[2] != 0xFF);
    assert!(
        non_white,
        "gradient render is entirely white ({w}x{h}) — the gradient fill produced no pixels; \
         the gradient golden + its mutation arm would be vacuous."
    );
}

// ── Load-bearing mutation (AP#18 / D6) ────────────────────────────────
//
// Render the gradient with a CHANGED stop color and compare against the
// COMMITTED reference gradient golden under strict mode. The verdict
// MUST be a `Mismatch` (rendering math drifted) — NOT `Ok` (would mean
// the golden is insensitive to the stop color) and NOT `Missing` (would
// mean the reference golden was never committed). This proves the
// gradient golden pins rendering math, not "a draw call happened."

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=primitive-raster-gradient-mutation-reds-strict-verdict
#[test]
fn gradient_golden_mutation_reds_the_strict_verdict() {
    // GUARD: under `UPDATE_GOLDENS`, `assert_golden_with` WRITES the
    // surface to the golden path instead of comparing — which would
    // overwrite the REFERENCE gradient golden with the MUTATED render.
    // The mutation arm is a comparison-only test; skip it during golden
    // regeneration so the reference golden stays the unmutated render.
    if openapp_paint::test_support::golden::GoldenUpdate::from_env()
        == openapp_paint::test_support::golden::GoldenUpdate::Bless
    {
        eprintln!(
            "[AP#18] skipped under UPDATE_GOLDENS (mutation arm is comparison-only; \
             it must not rewrite the reference gradient golden)."
        );
        return;
    }

    // Render with the MUTATED stop color (red→cyan swapped end stop).
    let surface = fresh_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::new(8.0, 8.0, 80.0, 80.0),
        &linear_gradient_mutated(),
    );
    let mut surface = drain_test_painter(painter).expect("drain painter");

    // Compare the MUTATED render against the COMMITTED *reference*
    // gradient golden. Strict mode must report a mismatch.
    let verdict = assert_golden_with(
        "p4_9_10/primitive_raster/fill_rect_linear_gradient",
        &mut surface,
        GoldenMode::Strict,
    );

    match verdict {
        Err(GoldenError::Mismatch { .. }) => {
            // Expected: the committed golden's rendering math differs
            // from the mutated stop color.
        }
        Ok(()) => panic!(
            "AP#18 FAILED: the gradient golden matched a MUTATED stop color — the golden is \
             insensitive to the gradient's rendering math (would survive a rendering-math \
             regression). The golden must pin pixels, not draw-call presence."
        ),
        Err(GoldenError::Missing { path }) => panic!(
            "AP#18 cannot run: the reference gradient golden is not committed at {path:?}. \
             Generate it via `UPDATE_GOLDENS=1` against the UNMUTATED render and commit it \
             before exercising the mutation arm."
        ),
        Err(other) => panic!("AP#18: unexpected golden error (expected Mismatch): {other:?}"),
    }
}

// ── Shared fixtures ───────────────────────────────────────────────────

/// The canonical (reference) linear gradient the committed golden pins.
fn linear_gradient_ref() -> Paint {
    Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(8.0, 8.0),
        openapp_geo::space::Point::new(88.0, 88.0),
        vec![
            (0.0, Color::rgb(0xFF, 0x00, 0x00)),
            (1.0, Color::rgb(0x00, 0x00, 0xFF)),
        ],
    ))
}

/// The MUTATED linear gradient (AP#18) — the end stop is cyan instead
/// of blue. Strict-compared against the reference golden it must
/// mismatch.
fn linear_gradient_mutated() -> Paint {
    Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(8.0, 8.0),
        openapp_geo::space::Point::new(88.0, 88.0),
        vec![
            (0.0, Color::rgb(0xFF, 0x00, 0x00)),
            // Mutated: blue (0x0000FF) → cyan (0x00FFFF).
            (1.0, Color::rgb(0x00, 0xFF, 0xFF)),
        ],
    ))
}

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
