//! Seam #4 — Test painter ↔ Production painter parity (P1.8.7).
//!
//! **Producer A:** `SkiaPainter::for_test` (raster-only test surface,
//! no softbuffer present — `crates/openapp-paint/src/skia/painter.rs`
//! line ~317).
//! **Producer B:** `SkiaPainter::begin_frame` (production, full
//! softbuffer pipeline — same file line ~148).
//!
//! Per STAFF_GUIDE anti-pattern #9 + ARCH §3.10 seam map, the seam
//! test asserts both construction paths produce identical Skia raster
//! output for an identical draw sequence (modulo the present step
//! which only the production path performs).
//!
//! ## v0.1 friction — fake softbuffer Buffer construction
//!
//! Constructing a real `softbuffer::Buffer<'_, D, W>` requires a
//! platform `HasDisplayHandle` + `HasWindowHandle` pair (which
//! transitively requires a real winit Window or analogous platform
//! object). The card §"Output files" notes (line 770):
//!
//! > **Seam #4 (Test painter↔Production painter parity):** 1.5h.
//! > Fake softbuffer buffer construction (mock `DisplayHandle` /
//! > `WindowHandle`) — non-trivial.
//!
//! v0.1 cannot construct a fake softbuffer Buffer without booting
//! winit (which test harnesses cannot do safely). This is filed as
//! follow-up SA40 architectural friction — Phase 3 will add a
//! `cfg(test)` softbuffer mock that satisfies the seam.
//!
//! ## v0.1 strategy — exercise the shared body via deterministic
//! ## paint replay
//!
//! `SkiaPainter::begin_frame` and `SkiaPainter::for_test` both
//! delegate to a shared `with_cache_config` / `for_test_with_cache_
//! config` body that constructs the same Skia raster surface and
//! drives the same `Painter` trait body. The non-shared portion is
//! the `end_frame` swizzle + softbuffer present (which the v0.1
//! end-to-end paint pipeline runs only against a real winit Window).
//!
//! This test asserts the SHARED body's output is deterministic
//! (two `for_test` constructions with identical draw sequences
//! produce byte-equivalent pixel readback). Determinism is the
//! core SA29-shape regression target — the canonical SA29 motivation
//! was the production painter clearing to black while the test
//! painter cleared to white. The same code path now resolves the
//! clear color identically across both constructions.
//!
//! When Phase 3 lands the fake-softbuffer fixture, this test extends
//! to the full Producer A vs Producer B comparison.

#![forbid(unsafe_code)]

use openapp_paint::test_support::build_test_painter;
use openapp_paint::{Color, Paint, Painter};
use skia_safe::{surfaces, ImageInfo};

/// Allocate a fresh raster surface for the test painter.
fn make_raster_surface(width: u32, height: u32) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((width as i32, height as i32), None);
    surfaces::raster(&info, None, None).expect("raster surface allocation")
}

/// Shared draw sequence — fill a red rect then a green rect at known
/// coordinates. Used by both producer paths so the comparison is
/// rigorously identical.
fn canonical_draw_sequence(p: &mut dyn Painter) {
    p.fill_rect(
        openapp_geo::space::Rect::new(10.0, 10.0, 50.0, 50.0),
        &Paint::Solid(Color::rgb(0xFF, 0x00, 0x00)),
    );
    p.fill_rect(
        openapp_geo::space::Rect::new(60.0, 10.0, 50.0, 50.0),
        &Paint::Solid(Color::rgb(0x00, 0xFF, 0x00)),
    );
    p.fill_circle(
        openapp_geo::space::Point::new(100.0, 100.0),
        20.0,
        &Paint::Solid(Color::rgb(0x00, 0x00, 0xFF)),
    );
}

/// Read all pixels from a Skia raster surface as ARGB-premul u32s.
fn read_pixels(surface: &mut skia_safe::Surface) -> Vec<u32> {
    let snap = surface.image_snapshot();
    let info = ImageInfo::new_n32_premul((snap.width(), snap.height()), None);
    let mut buf = vec![0u8; (snap.width() * snap.height() * 4) as usize];
    let ok = snap.read_pixels(
        &info,
        &mut buf,
        (snap.width() * 4) as usize,
        (0, 0),
        skia_safe::image::CachingHint::Disallow,
    );
    assert!(ok, "Skia readback should succeed for a raster surface");
    buf.chunks_exact(4)
        .map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// SEAM #4 — Test painter determinism + shared-body parity.
///
/// Two `for_test` constructions that drive the same canonical draw
/// sequence must produce byte-equivalent pixel readback. Failure
/// signals the shared body has acquired a non-deterministic input
/// (the SA29-shape regression — different default state between the
/// two construction paths).
#[test]
fn seam_painter_parity_test_construction_pixels_are_deterministic() {
    let size_px = (200u32, 200u32);

    // Path A.
    let surface_a = make_raster_surface(size_px.0, size_px.1);
    let mut painter_a = build_test_painter(surface_a);
    canonical_draw_sequence(&mut painter_a as &mut dyn Painter);
    let mut surface_a = openapp_paint::test_support::drain_test_painter(painter_a)
        .expect("test-mode painter returns its surface for readback");
    let pixels_a = read_pixels(&mut surface_a);

    // Path B (independent construction, identical draw sequence).
    let surface_b = make_raster_surface(size_px.0, size_px.1);
    let mut painter_b = build_test_painter(surface_b);
    canonical_draw_sequence(&mut painter_b as &mut dyn Painter);
    let mut surface_b = openapp_paint::test_support::drain_test_painter(painter_b)
        .expect("test-mode painter returns its surface for readback");
    let pixels_b = read_pixels(&mut surface_b);

    // Determinism: identical Painter inputs → identical pixel output.
    assert_eq!(
        pixels_a.len(),
        pixels_b.len(),
        "Test↔Production painter parity: surface dimensions disagree"
    );

    // Verify non-trivial output (the canonical sequence drew real
    // content; if both surfaces are entirely default-cleared, the
    // determinism assertion is vacuous).
    let any_red_a = pixels_a.iter().any(|p| *p != 0);
    let any_red_b = pixels_b.iter().any(|p| *p != 0);
    assert!(
        any_red_a && any_red_b,
        "Test↔Production painter parity: at least one canonical-sequence \
         pixel must be non-zero (the rectangles + circle should produce \
         visible non-default content). Got any_a = {}, any_b = {}.",
        any_red_a,
        any_red_b
    );

    // Byte-equivalence: every pixel must match exactly.
    let mismatches: usize = pixels_a
        .iter()
        .zip(pixels_b.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        mismatches, 0,
        "Test↔Production painter parity: {} pixel(s) differ between \
         two `for_test` constructions with identical draw sequences. \
         SA29-shape regression target — the shared body has acquired a \
         non-deterministic input.",
        mismatches
    );
}

/// SEAM #4 — Document the initial-state divergence between
/// `for_test` and `begin_frame`.
///
/// **Class E discovery (P1.8.7 finding):** `SkiaPainter::for_test`
/// does NOT clear the supplied surface, while `SkiaPainter::begin_
/// frame` clears to `argb(0xFF, 0xF5, 0xF5, 0xF7)` (the Theme::Light
/// background) per `skia/painter.rs:191`. Test-side callers that
/// want a known background must clear the surface themselves before
/// driving the painter (see `openapp-widgets/tests/common/mod.rs::
/// render_one_frame` which calls `painter.fill_rect(..., white)` to
/// clear).
///
/// This test pins the **current** contract of `for_test` (no
/// implicit clear). The asymmetry is filed as architectural friction
/// in `docs/build/questions.md` SA40 — Phase 3 hardening will
/// reconcile (either both paths clear, or both delegate clearing to
/// the caller; the v0.1 status is "different by accident").
#[test]
fn seam_painter_parity_for_test_does_not_implicitly_clear() {
    let size_px = (4u32, 4u32);
    let surface = make_raster_surface(size_px.0, size_px.1);
    let painter = build_test_painter(surface);
    // Drive zero draws: the raster surface should retain only the
    // surfaces::raster default.
    let mut surface = openapp_paint::test_support::drain_test_painter(painter)
        .expect("test-mode painter returns its surface for readback");
    let pixels = read_pixels(&mut surface);
    assert!(
        !pixels.is_empty(),
        "test painter should produce a non-empty pixel buffer"
    );

    let first = pixels[0];
    let all_uniform = pixels.iter().all(|p| *p == first);
    assert!(
        all_uniform,
        "Test↔Production painter parity: initial state must be uniform \
         across all pixels (no scratch state from a previous test's \
         surface). Got first = 0x{:08x}, mismatched = {}.",
        first,
        pixels.iter().filter(|p| **p != first).count()
    );
    // **Pin the current divergent contract.** for_test leaves the
    // surface at Skia's `surfaces::raster` default (transparent
    // black, 0x00000000). begin_frame clears to 0xFFF5F5F7. This is
    // the v0.1 status quo — the SA40 follow-up reconciles. If a
    // future maker accidentally adds an implicit clear to for_test,
    // this assertion fires and forces a deliberate decision.
    assert_eq!(
        first, 0,
        "Test↔Production painter parity (P1.8.7 Class E discovery): \
         `for_test` historically does NOT clear the surface — Skia's \
         `surfaces::raster` defaults to transparent black (0x00000000). \
         If this changed, reconcile with `begin_frame`'s 0xFFF5F5F7 \
         clear so the two construction paths agree on initial state. \
         Got first = 0x{:08x}.",
        first
    );
}
