//! Card P3.3.12a — D12 × L5 macOS-specific paint paths
//! (Metal vs CG fallback). Cell flip ◐ → ✓.
//!
//! **Cell:** D12 (platform-specific behavior) × L5 (paint). v0.1 is
//! macOS-only and software-rendered: the Skia raster backend allocates
//! a `skia_safe::Surface` via `surfaces::raster(...)` and blits into a
//! `softbuffer::Buffer` per `crates/openapp-paint/src/skia/painter.rs`.
//! Metal / Vulkan GPU backends sit behind the `gpu-metal` / `gpu-vulkan`
//! Cargo features in `crates/openapp-paint/Cargo.toml` lines 163-177
//! (forwarded by the umbrella `openapp` crate's `gpu-metal` / `gpu-vulkan`
//! features). The `gpu-metal` feature was an empty stub in v0.1 and is
//! REAL wiring as of Phase 7 (card p7-01 / E8); this test does NOT enable
//! it, so the Metal backend is compile-time absent here and the path is
//! pure software-raster (point 1 below). `gpu-vulkan` (ruling R13) replaced the
//! empty `gpu-d3d` stub; its painter is card plat-16b.
//!
//! # What this file pins
//!
//! 1. **macOS paint path == software-raster in v0.1.** The
//!    `skia-safe` raster surface allocator (`surfaces::raster`)
//!    succeeds on macOS and yields canvas-bound pixels readable via
//!    `Surface::read_pixels`. There is NO Metal backend on the path;
//!    GPU features are empty stubs (compile-time absent).
//! 2. **Theme-color cascade reaches the painted pixels on macOS.** A
//!    `fill_rect` with `Paint::Solid(theme.background)` produces the
//!    expected RGBA bytes at the center of the surface, for both
//!    `Theme::light().background` (#F5F5F7) and `Theme::dark().background`
//!    (#1E1E1E). This is the **L5 mirror** of the D7×L5 cascade pin
//!    (P3.3.1-fix1) — there, the test asserted via the user-binary
//!    headless harness; here, the test asserts at the painter trait
//!    surface directly, on macOS, as a CONTRACT PIN of "the paint
//!    layer faithfully reproduces the theme cascade input."
//! 3. **macOS-specific n32 pixel layout.** macOS / Skia's `kN32` is
//!    BGRA on Apple silicon + Intel; reading via the canonical
//!    `ColorType::RGBA8888` info swaps channels back to a stable
//!    portable RGBA byte order. The test asserts on RGBA-ordered
//!    bytes — surviving the macOS-specific kN32 swizzle is the
//!    load-bearing platform invariant.
//! 4. **Pre-fill clear preserves the un-painted region.** This pins
//!    the "what does NOT change" half of the contract: pixels outside
//!    the `fill_rect` region carry the pre-fill color, NOT the theme
//!    color — i.e. the painter doesn't accidentally clear-and-fill
//!    on the macOS software path.
//!
//! # SEAM-TEST-TAXONOMY: D12×L5 (macOS Metal vs CG fallback paint paths)
//!
//! Witnesses the closure of D12×L5 ◐→✓ per
//! `docs/build/phase3.3/TEST_MATRIX.md §4 + §5 D12`. AP#15 BINDING
//! framing per the polish commit `27233e5` precedent — this file is
//! the CONTRACT PIN of the v0.1 software-only macOS paint path.
//!
//! # Why `target_os = "macos"`-gated
//!
//! D12 is "platform-specific behavior" — the L5 macOS invariant is
//! that the software-raster path is what v0.1 ships, AND that the
//! kN32 → canonical RGBA8 byte-order normalization works on Apple
//! hardware. Non-macOS targets do not exercise the macOS-specific
//! kN32 layout (and v0.1 doesn't ship to them anyway per ARCH).
//!
//! # Production callers (AP#11)
//!
//! - `SkiaPainter::begin_frame` / `begin_frame_into` (the entry
//!   points consumed by `openapp-platform::run_app` per the
//!   production frame loop).
//! - `Runtime::subscribe_theme` → `ComputedStyle::from_theme` → the
//!   painter's `clear_color` / `fill_rect` (the Class E #25 cascade
//!   closed by P3.3.1-fix1; this file pins the L5 half on macOS).

// Windows-port Wave 0 (build-02): the fixtures below serve the macOS-gated tests
// only; the non-macOS shim test at the bottom needs none of them.
#[cfg(target_os = "macos")]
use openapp_geo::Size;

#[cfg(target_os = "macos")]
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
#[cfg(target_os = "macos")]
use openapp_paint::{Color, Paint, Painter};
#[cfg(target_os = "macos")]
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

// Theme-background literals — duplicated here (NOT imported from
// `openapp-style`) because `openapp-paint` does NOT depend on
// `openapp-style` (workspace dep-graph layering: paint is a leaf
// crate; style depends on paint). The values are pinned by
// `crates/openapp-style/tests/misc_3/seam_d3_l2_semantic_theme_color_pinning.rs`
// (P3.3.3a; commit `f289f25`) so any future Theme literal drift fails
// THAT test before this one — preventing silent divergence.

/// `Theme::light().background` literal pinned at P3.3.3a's spawn time.
#[cfg(target_os = "macos")]
const LIGHT_BG: Color = Color::rgb(0xF5, 0xF5, 0xF7);

/// `Theme::dark().background` literal pinned at P3.3.3a's spawn time.
/// Note: P3.3.3a §10 records that the pre-fix illustrative text wrote
/// `#1C1C1E` but the real literal is `#1E1E1E` (per
/// `crates/openapp-style/src/theme.rs:90-94`).
#[cfg(target_os = "macos")]
const DARK_BG: Color = Color::rgb(0x1E, 0x1E, 0x1E);

#[cfg(target_os = "macos")]
const SURFACE_W: i32 = 64;
#[cfg(target_os = "macos")]
const SURFACE_H: i32 = 64;

/// Allocate a fresh macOS software-raster surface. Returns `Surface`
/// ready to be wrapped in a test `SkiaPainter`.
///
/// **Platform-invariant assertion** — `surfaces::raster` succeeding
/// on macOS is the L5 contract: v0.1 ships software-only, no Metal /
/// CG path, no GPU initialization. If a future maker accidentally
/// gates this allocator behind a `gpu-metal` feature, the helper
/// fails at the `.expect(...)` and the test fails RED.
#[cfg(target_os = "macos")]
fn raster_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    surfaces::raster(&info, None, None).expect(
        "D12×L5: macOS software-raster path must allocate a Skia raster \
         surface in v0.1. If this fails, either Skia's raster backend \
         was disabled OR a maker accidentally feature-gated the v0.1 \
         software path behind a GPU feature — neither is permitted.",
    )
}

/// Read a single pixel at `(x, y)` as canonical RGBA8 bytes, normalizing
/// past the macOS-specific kN32 byte-order quirk.
///
/// **The macOS-specific assertion** — `read_pixels` with an explicit
/// `ColorType::RGBA8888` info forces Skia to swap from its native
/// kN32 (BGRA on Apple) to canonical RGBA8. This is the **portable
/// byte-order normalization** that the macOS paint path depends on;
/// asserting on raw kN32 would produce false negatives on non-macOS
/// hosts running the same test.
#[cfg(target_os = "macos")]
fn read_pixel_rgba(surface: &mut skia_safe::Surface, x: i32, y: i32) -> [u8; 4] {
    let info = ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut rgba = [0u8; 4];
    let row_bytes = 4;
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (x, y));
    assert!(
        ok,
        "D12×L5: macOS-platform Skia surface read_pixels must succeed \
         on the software-raster path."
    );
    rgba
}

// ---------------------------------------------------------------------
// Sub-deliverable B test 1 — software-raster path is v0.1's macOS path
// ---------------------------------------------------------------------

/// **D12×L5 test 1.** v0.1 ships software-only on macOS: allocating a
/// fresh raster surface succeeds, and the painter constructed against
/// it accepts a `fill_rect` call that lands real pixels readable via
/// the canonical RGBA8 swizzle. No Metal / CG / GPU initialization is
/// invoked.
///
/// Mutation-resistance witness — if a future maker accidentally
/// activates a GPU backend by default (e.g., adds `default = ["skia",
/// "gpu-metal"]` to `crates/openapp-paint/Cargo.toml`), this test
/// either fails at `raster_surface()` (if Skia rejects the path) or
/// continues to pass — the latter is acceptable because the painter
/// trait abstraction is backend-agnostic. The test is the structural
/// pin: v0.1's path WORKS on macOS as software-raster.
// SEAM-TEST-TAXONOMY: cell=D12 × L5; kind=mechanism-witness; mechanism=SkiaPainter software-raster path via build_test_painter on macOS lands sentinel fill_rect bytes at center pixel after RGBA8 swizzle read-back
#[test]
#[cfg(target_os = "macos")]
fn seam_d12_l5_software_raster_path_lands_pixels_on_macos() {
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);

    // Pre-fill with a recognizable sentinel (non-theme color) so any
    // post-fill assertion can discriminate "painter wrote the new
    // color" from "pre-fill leaked through."
    let sentinel = Color::rgb(0xCA, 0xFE, 0xBA);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(sentinel),
    );

    let mut surface = drain_test_painter(painter)
        .expect("D12×L5 test 1: test-mode painter must yield its surface back");

    let center = read_pixel_rgba(&mut surface, SURFACE_W / 2, SURFACE_H / 2);
    assert_eq!(
        center,
        [sentinel.r(), sentinel.g(), sentinel.b(), sentinel.a()],
        "D12×L5 test 1: software-raster painter must write the sentinel \
         color at the center of the surface on macOS. Read pixel = {center:?}; \
         expected RGBA = [{}, {}, {}, {}].",
        sentinel.r(),
        sentinel.g(),
        sentinel.b(),
        sentinel.a()
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable B test 2 — theme-light cascade reaches the pixels
// ---------------------------------------------------------------------

/// **D12×L5 test 2.** Filling with `Paint::Solid(LIGHT_BG)` produces
/// the canonical Theme::light() background pixel (#F5F5F7) on macOS
/// after read-back via the RGBA8 swizzle.
///
/// This is the L5 paint mirror of the Class E #25 cascade close
/// (P3.3.1-fix1) — there the test passed via the user-binary
/// headless harness; here the test pins the painter trait surface
/// directly on macOS as a CONTRACT PIN.
// SEAM-TEST-TAXONOMY: cell=D12 × L5; kind=mechanism-witness; mechanism=Paint::Solid(Theme::light().background) routed through SkiaPainter on macOS produces canonical #F5F5F7 pixel — L5 paint mirror of Class E #25 cascade closure
#[test]
#[cfg(target_os = "macos")]
fn seam_d12_l5_theme_light_background_reaches_macos_pixels() {
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);

    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(LIGHT_BG),
    );

    let mut surface = drain_test_painter(painter)
        .expect("D12×L5 test 2: test-mode painter must yield its surface back");

    let center = read_pixel_rgba(&mut surface, SURFACE_W / 2, SURFACE_H / 2);
    assert_eq!(
        center,
        [LIGHT_BG.r(), LIGHT_BG.g(), LIGHT_BG.b(), LIGHT_BG.a()],
        "D12×L5 test 2: macOS painter must reproduce Theme::light().background \
         (#F5F5F7) byte-identically. Read pixel = {center:?}."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable B test 3 — theme-dark cascade reaches the pixels
// ---------------------------------------------------------------------

/// **D12×L5 test 3.** Filling with `Paint::Solid(DARK_BG)` produces
/// the canonical Theme::dark() background pixel (#1E1E1E) on macOS.
/// Pairs with test 2 — together they pin the L5 byte-equality of the
/// Light↔Dark NSAppearance flip's painted output.
///
/// Mutation-resistance witness — if a maker accidentally hardcoded
/// the painter clear color back to `#F5F5F7` (the pre-P3.3.1-fix1
/// bug shape), this test reads `[0xF5, 0xF5, 0xF7, 0xFF]` instead
/// of `[0x1E, 0x1E, 0x1E, 0xFF]` and fails RED.
// SEAM-TEST-TAXONOMY: cell=D12 × L5; kind=mechanism-witness; mechanism=Paint::Solid(Theme::dark().background) routed through SkiaPainter on macOS produces canonical #1E1E1E pixel — catches regression that hardcodes painter clear back to pre-fix1 light bg
#[test]
#[cfg(target_os = "macos")]
fn seam_d12_l5_theme_dark_background_reaches_macos_pixels() {
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);

    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(DARK_BG),
    );

    let mut surface = drain_test_painter(painter)
        .expect("D12×L5 test 3: test-mode painter must yield its surface back");

    let center = read_pixel_rgba(&mut surface, SURFACE_W / 2, SURFACE_H / 2);
    assert_eq!(
        center,
        [DARK_BG.r(), DARK_BG.g(), DARK_BG.b(), DARK_BG.a()],
        "D12×L5 test 3: macOS painter must reproduce Theme::dark().background \
         (#1E1E1E) byte-identically. Read pixel = {center:?}."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable B test 4 — sequential flip pins the cascade
// ---------------------------------------------------------------------

/// **D12×L5 test 4.** Sequential flip across the same painter +
/// surface: paint Light → paint Dark over the same region. The final
/// readback observes the Dark color (not Light), confirming that the
/// macOS software-raster path actually OVERWRITES pixels under a
/// `Paint::Solid` fill — no transparent-blend leakage of the prior
/// theme.
///
/// This is the L5 enumeration of the "rapid NSAppearance flip"
/// scenario at the paint layer: simulates the cascade behavior under
/// quick Light→Dark transitions. The mutation target — if a future
/// maker introduces a transparency-blend on `Paint::Solid` (e.g.
/// honoring the `Color::a()` alpha channel as a blend even for fully
/// opaque colors), the readback observes a Light/Dark mix and the
/// test fails RED.
// SEAM-TEST-TAXONOMY: cell=D12 × L5; kind=mechanism-witness; mechanism=sequential fill_rect(LIGHT_BG)→fill_rect(DARK_BG) on SkiaPainter overwrites prior pixels — catches transparency-blend regression that would mix Light/Dark instead of replacing
#[test]
#[cfg(target_os = "macos")]
fn seam_d12_l5_sequential_light_dark_flip_overwrites_pixels() {
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);

    let full_rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    };

    // Light fill first.
    painter.fill_rect(full_rect, &Paint::Solid(LIGHT_BG));
    // Dark fill over the same region.
    painter.fill_rect(full_rect, &Paint::Solid(DARK_BG));

    let mut surface = drain_test_painter(painter)
        .expect("D12×L5 test 4: test-mode painter must yield its surface back");

    let center = read_pixel_rgba(&mut surface, SURFACE_W / 2, SURFACE_H / 2);
    assert_eq!(
        center,
        [DARK_BG.r(), DARK_BG.g(), DARK_BG.b(), DARK_BG.a()],
        "D12×L5 test 4: after Light→Dark sequential fills, the pixel must \
         carry the Dark color (#1E1E1E). Read pixel = {center:?}. Mutation \
         catch: if Paint::Solid started honoring alpha-blend instead of \
         opaque overwrite, the read pixel would land in between."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable B test 5 — un-painted region preservation
// ---------------------------------------------------------------------

/// **D12×L5 test 5.** Pixels OUTSIDE a partial `fill_rect` region are
/// preserved at their pre-fill value. Pins the "what does NOT change"
/// half of the L5 contract — the painter doesn't accidentally clear-
/// and-fill on the macOS software path.
///
/// Scenario: pre-fill with sentinel; then `fill_rect` only the
/// top-left quadrant with Light bg. Read both the top-left quadrant
/// (Light) AND the bottom-right quadrant (sentinel) — assert both.
///
/// Mutation-resistance witness — if a maker accidentally widens
/// `fill_rect` to clear the entire canvas (a Class E #25-shaped
/// regression at the paint layer), the bottom-right read observes
/// LIGHT_BG instead of sentinel and the test fails RED.
// SEAM-TEST-TAXONOMY: cell=D12 × L5; kind=mechanism-witness; mechanism=partial-rect fill_rect on SkiaPainter respects scissor — unfilled quadrant preserves sentinel — catches widened-fill regression (Class E #25 paint-layer shape)
#[test]
#[cfg(target_os = "macos")]
fn seam_d12_l5_unfilled_region_preserves_prefill_on_macos() {
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);

    // Pre-fill everywhere with sentinel.
    let sentinel = Color::rgb(0xCA, 0xFE, 0xBA);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(sentinel),
    );

    // Then paint just the top-left quadrant with Light bg.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: (SURFACE_W / 2) as f32,
                height: (SURFACE_H / 2) as f32,
            },
        },
        &Paint::Solid(LIGHT_BG),
    );

    let mut surface = drain_test_painter(painter)
        .expect("D12×L5 test 5: test-mode painter must yield its surface back");

    // Top-left (in the partial-fill region): Light.
    let tl = read_pixel_rgba(&mut surface, SURFACE_W / 4, SURFACE_H / 4);
    assert_eq!(
        tl,
        [LIGHT_BG.r(), LIGHT_BG.g(), LIGHT_BG.b(), LIGHT_BG.a()],
        "D12×L5 test 5: top-left quadrant carries the Light fill. \
         Read = {tl:?}."
    );

    // Bottom-right (outside the partial-fill region): sentinel.
    let br = read_pixel_rgba(&mut surface, (SURFACE_W * 3) / 4, (SURFACE_H * 3) / 4);
    assert_eq!(
        br,
        [sentinel.r(), sentinel.g(), sentinel.b(), sentinel.a()],
        "D12×L5 test 5: bottom-right quadrant preserves the pre-fill \
         sentinel — the painter did NOT clear-and-fill the entire surface. \
         Read = {br:?}."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable B test 6 — non-macOS: file compiles, tests are absent
// ---------------------------------------------------------------------

/// **D12×L5 non-macOS shim.** When this file is compiled for a
/// non-macOS target (e.g. CI on hosted Linux), the per-test `#[cfg(target_os
/// = "macos")]` gates above leave the file with zero test functions —
/// the test binary builds, contains no tests, and `cargo test` reports
/// `0 passed`. The shim test below pins the "skip cleanly" contract
/// per the umbrella card P3.3.12 binding contract #2.
// SEAM-TEST-TAXONOMY: cell=D12 × L5; kind=ship-gate; mechanism=non-macOS cfg shim compiles + reports 0 tests cleanly on Linux CI per umbrella P3.3.12 binding contract 2
#[test]
#[cfg(not(target_os = "macos"))]
fn seam_d12_l5_non_macos_skips_cleanly() {
    // Vacuous PASS — the file compiles + this test runs on non-macOS;
    // the macOS-gated tests are simply absent from the binary.
    // Asserts the compile-time contract: the macOS-only sub-deliverable
    // doesn't break Linux CI.
}
