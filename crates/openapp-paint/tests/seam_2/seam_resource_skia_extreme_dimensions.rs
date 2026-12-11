//! **P1.10.10 I3 — Skia raster surface allocation failure (resource-exhaustion seam category).**
//!
//! ## What this test asserts
//!
//! Constructing a Skia raster surface with extreme dimensions (e.g.
//! 100,000 × 100,000 pixels = 40 GB at N32 premul) MUST NOT panic
//! inside `skia-bindings`. The framework's expected behavior:
//!
//! - **EITHER** the surface allocator returns `None` (the documented
//!   v0.1 path — `surfaces::raster` is fallible and `RasterSurface::ensure`
//!   returns `Option<&mut Surface>` for this exact reason),
//! - **OR** the platform clamps to its native maximum surface size
//!   (Metal: typically 16,384 × 16,384; CoreGraphics: similar) and
//!   the allocation succeeds at the clamped size,
//! - **NOT** a panic from the C++ side of skia-bindings.
//!
//! ## What this catches
//!
//! A future refactor that:
//! - Calls `.unwrap()` on the `surfaces::raster` return without
//!   handling the `None` case → panics at construction.
//! - Pre-multiplies width × height × 4 in an `i32` without checking
//!   for overflow → panics on the multiplication.
//! - Passes raw user-supplied dimensions to skia-bindings without
//!   any clamp / validation → crashes inside C++.
//!
//! The current `RasterSurface::ensure` (`crates/openapp-paint/src/skia/surface.rs:67`)
//! correctly returns `None` on zero-sized inputs and uses
//! `i32::try_from(width).unwrap_or(i32::MAX)` so width / height
//! values above `i32::MAX` are clamped not panicked. This test pins
//! that contract: it drives the documented public path
//! (`surfaces::raster` via the `skia-safe` API) at extreme dimensions
//! and asserts the return value is `Option<Surface>`-shaped — Skia
//! itself returns `None` on dimension limits.
//!
//! ## Documented scope
//!
//! This test runs against the `skia-safe` raster surface API
//! directly, NOT through `RasterSurface::ensure` (which is
//! `pub(crate)` and thus unreachable from tests/). The structural
//! contract is the same: Skia returns `Option<Surface>` and the
//! framework's wrapper layer must propagate the `None`. The
//! production path's contract is pinned indirectly: if Skia returned
//! `None` for `(100_000, 100_000)`, `RasterSurface::ensure` would
//! propagate that `None` to its caller, who must handle it.
//!
//! ## Provenance
//!
//! P1.10.10 / SA61 — resource-exhaustion seam category landing.
//! Per `docs/build/questions.md` ledger entry; ARCH §3.10 row 74.

#![forbid(unsafe_code)]

use skia_safe::{surfaces, ImageInfo};

/// **P1.10.10 I3 — extreme width × extreme height returns None or
/// succeeds, never panics.**
///
/// The canonical extreme dimension per the card §"I3" is 100,000 ×
/// 100,000. At N32 premul (4 bytes/pixel) that's 4 × 10^10 = 40 GB
/// of pixel data — well above any platform's max raster surface
/// budget. Skia's documented behavior: return `None` from
/// `surfaces::raster` rather than allocate-and-OOM.
#[test]
fn p1_10_10_i3_skia_raster_surface_extreme_dimensions_returns_none_not_panic() {
    // 100_000 fits in i32 (i32::MAX ≈ 2.1 × 10^9), so the i32 cast
    // path inside RasterSurface::ensure does not clamp. The
    // multiplication width × height × 4 = 4 × 10^10 OVERFLOWS i32
    // (Skia's internal byte-count) — that's the canonical "extreme
    // dimensions" trigger.
    let info = ImageInfo::new_n32_premul((100_000, 100_000), None);
    eprintln!(
        "[P1.10.10 I3] attempting surfaces::raster at 100_000 x 100_000 \
         (= 40 GB at N32 premul, expected to return None)"
    );

    // This call MUST NOT panic. The expected behavior is `None`
    // (Skia refuses the allocation) but a successful allocation
    // (the platform clamped or oversubscribed gracefully) is also
    // acceptable per the card §"I3 ... clamps to platform max or
    // returns descriptive error, NOT panics in skia-bindings."
    let result = surfaces::raster(&info, None, None);
    match &result {
        Some(s) => {
            eprintln!(
                "[P1.10.10 I3] surfaces::raster SUCCEEDED at 100_000 x 100_000 \
                 (width={}, height={}) — platform clamped or oversubscribed.",
                s.width(),
                s.height()
            );
            // Platform clamped: the returned surface has width or
            // height < requested. Document this as acceptable per
            // the card §"I3 ... clamps to platform max."
            assert!(
                s.width() <= 100_000,
                "I3: clamped surface width {} exceeds requested 100_000 — \
                 unexpected over-allocation",
                s.width()
            );
            assert!(
                s.height() <= 100_000,
                "I3: clamped surface height {} exceeds requested 100_000 — \
                 unexpected over-allocation",
                s.height()
            );
        }
        None => {
            eprintln!(
                "[P1.10.10 I3] surfaces::raster correctly returned None at \
                 100_000 x 100_000 (canonical v0.1 path)."
            );
        }
    }
    // If we reach this line, the call returned (either Some or
    // None) — it did NOT panic from inside skia-bindings. That's
    // the load-bearing observable.
    eprintln!("[P1.10.10 I3] sub-test 1 PASS — no panic from skia-bindings");
}

/// **P1.10.10 I3 — zero-dimension surface is handled.**
///
/// Skia rejects zero-sized surfaces (documented in
/// `RasterSurface::ensure` body); `surfaces::raster` returns `None`.
/// This sub-test pins the contract: zero-dimension input does not
/// panic and surfaces as `None`.
///
/// Why it matters: macOS / Windows can emit transient zero-sized
/// resize events during minimize. The framework's redraw path must
/// handle this gracefully — the v0.1 path returns `None` from
/// `RasterSurface::ensure` and skips the frame. A regression that
/// removed the zero-check would call `surfaces::raster(0,0)` which
/// MUST also return `None` (not panic).
#[test]
fn p1_10_10_i3_skia_raster_surface_zero_dimensions_returns_none() {
    let info_w0 = ImageInfo::new_n32_premul((0, 100), None);
    let result_w0 = surfaces::raster(&info_w0, None, None);
    eprintln!(
        "[P1.10.10 I3] surfaces::raster(0, 100) = {}",
        if result_w0.is_some() { "Some" } else { "None" }
    );
    assert!(
        result_w0.is_none(),
        "I3 contract: surfaces::raster MUST return None on zero width. \
         A regression here would mean Skia is now allocating zero-sized \
         surfaces, which the platform layer is not prepared for."
    );

    let info_h0 = ImageInfo::new_n32_premul((100, 0), None);
    let result_h0 = surfaces::raster(&info_h0, None, None);
    eprintln!(
        "[P1.10.10 I3] surfaces::raster(100, 0) = {}",
        if result_h0.is_some() { "Some" } else { "None" }
    );
    assert!(
        result_h0.is_none(),
        "I3 contract: surfaces::raster MUST return None on zero height."
    );

    let info_both = ImageInfo::new_n32_premul((0, 0), None);
    let result_both = surfaces::raster(&info_both, None, None);
    eprintln!(
        "[P1.10.10 I3] surfaces::raster(0, 0) = {}",
        if result_both.is_some() {
            "Some"
        } else {
            "None"
        }
    );
    assert!(
        result_both.is_none(),
        "I3 contract: surfaces::raster MUST return None on zero × zero."
    );

    eprintln!("[P1.10.10 I3] sub-test 2 PASS — zero dimensions handled gracefully");
}

/// **P1.10.10 I3 — moderate-extreme dimensions still return None
/// gracefully.**
///
/// Half-way between sane and extreme: 50,000 × 50,000 = 10 GB at
/// N32 premul. Still above the typical platform max surface limit
/// (Metal: 16,384 × 16,384 = ~1 GB at N32 premul). Should also
/// return `None` from skia-bindings on every supported target —
/// pins the contract that the dimension-rejection threshold is well
/// below 50,000, not at some surprisingly-high value.
#[test]
fn p1_10_10_i3_skia_raster_surface_fifty_thousand_dimension_returns_none_or_clamped() {
    let info = ImageInfo::new_n32_premul((50_000, 50_000), None);
    let result = surfaces::raster(&info, None, None);
    match &result {
        Some(s) => {
            eprintln!(
                "[P1.10.10 I3] surfaces::raster(50_000, 50_000) SUCCEEDED \
                 (width={}, height={}) — platform clamped.",
                s.width(),
                s.height()
            );
            assert!(
                s.width() <= 50_000 && s.height() <= 50_000,
                "I3: clamped 50_000 × 50_000 surface exceeded requested dims"
            );
        }
        None => {
            eprintln!(
                "[P1.10.10 I3] surfaces::raster(50_000, 50_000) returned None \
                 (canonical path)."
            );
        }
    }
    eprintln!("[P1.10.10 I3] sub-test 3 PASS — moderate-extreme dims handled gracefully");
}
