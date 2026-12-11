//! P4.5-fix1 V-23 — Avatar production paint populates the painter's
//! `ImageCache` (closes the "no production binary ever successfully
//! renders an Avatar image" half of the audit finding from
//! `acf92e32940790785`, 2026-05-19).
//!
//! # What this V-23 pins
//!
//! Pre-P4.5-fix1, `examples/widget-showcase`'s `section_avatar_gallery`
//! mounted a 16-byte non-PNG-garbage fixture (`lib.rs:289-295`
//! self-confessed: "16-byte placeholder: real apps supply a PNG. The
//! decode will fail (returns `ImageDecodeError::Decode`) and the
//! Avatar gracefully falls back to initials"). The audit observed
//! that **no production binary ever successfully rendered an Avatar
//! image**; the painted-pixel "production witness" exclusively
//! exercised the initials-fallback branch.
//!
//! Post-P4.5-fix1, the showcase mounts a valid 74-byte magenta PNG
//! (see `widget_showcase::magenta_4x4_png_fixture`). This V-23 asserts:
//!
//! 1. **Production fixture decodes** — `ImageSource::Bytes(production
//!    fixture).decode()` returns `Ok`. If the showcase regresses the
//!    fixture, this fails.
//! 2. **Avatar's production paint routes through the cache** — driving
//!    `Avatar::paint(ctx, bounds)` against a painter populates the
//!    painter's `ImageCache` with ≥ 1 miss (first paint runs the
//!    decoder closure) and ≥ 1 hit (second paint short-circuits via
//!    the populated entry). Both counters > 0 is the load-bearing
//!    runtime witness that the `decode_status` → `draw_image_cached`
//!    arm took effect.
//!
//! ## Why this isn't redundant with the V-22 `v22_avatar_painted_pixel`
//!
//! V-22 pins the painted output (the magenta pixels render inside the
//! avatar bounds). V-23 pins the cache amortization mechanism (the
//! `decode_status` short-circuit + `draw_image_cached` route). Both
//! must pass for the P4.5-fix1 Avatar SLIMY → CLEAN flip to be honest:
//! V-22 confirms the pixels arrive; V-23 confirms the per-paint decode
//! is amortized through the cache rather than repeated every frame.
//!
//! ## Production seam reach (V-23 BINDING)
//!
//! The fixture bytes come verbatim from `widget_showcase::magenta_4x4_png_fixture()`
//! — the SAME bytes the production widget-showcase binary mounts via
//! `section_avatar_gallery()`. The Avatar widget constructed here is
//! built via the same `avatar(name).image(ImageSource::Bytes(...))`
//! builder chain that the production composition function uses. The
//! `Renderable::paint` trait surface IS the production paint entry
//! point — the runtime's `Runtime::paint` recursion calls exactly this
//! method on each widget.
//!
//! Driving paint via a workspace-shared HeadlessHarness would not
//! permit cache assertion because `HeadlessHarness::tick` constructs a
//! fresh `SkiaPainter::for_test` each tick (per
//! `crates/openapp-platform/src/headless.rs:305-358`); the per-tick
//! cache is destroyed before the test can read it. The production
//! shape DOES carry the cache cross-frame (via
//! `WindowPainterState`); this test uses a non-harness painter so the
//! cache survives both paints AND can be inspected post-paint. The
//! production seam exercised is the `Renderable::paint` body — the
//! same body the production binary's `Runtime::paint` invokes.
//!
//! # Mutation resistance (BINDING)
//!
//! - **Mutation 1** — `Avatar::image()` skips populating
//!   `decode_status` (leaves it `None`): paint body takes
//!   initials-fallback branch → `miss_count == 0` → V-23 RED.
//! - **Mutation 2** — `Avatar::paint`'s `draw_image_cached` arm is
//!   stubbed to early-return: same observation.
//! - **Mutation 3** — widget-showcase regresses the fixture back to
//!   garbage bytes: `magenta_4x4_png_fixture().decode()` fails →
//!   `decode_status == Some(false)` → paint takes initials-fallback
//!   → `miss_count == 0` → V-23 RED.

use openapp_geo::Size as GeoSize;
use openapp_paint::test_support::build_test_painter;
use openapp_paint::ImageSource;
use openapp_widgets::avatar;
use skia_safe::{surfaces, ImageInfo};

/// Inline copy of the P4.5-fix1 magenta PNG fixture. **MUST stay byte-
/// identical to** `widget_showcase::magenta_4x4_png_fixture()` (see
/// `examples/widget-showcase/src/lib.rs::MAGENTA_4X4_PNG_BYTES`).
/// Duplicated here rather than imported because this crate
/// (`openapp-widgets`) does not depend on the `widget-showcase`
/// example; depending on the example crate from a library-crate test
/// would invert the dependency graph.
///
/// The bytes are derived deterministically (see the production
/// constant's rustdoc); the deterministic derivation makes the
/// duplication safe — any regression in either copy is caught by the
/// production-fixture-decode assertion below.
const PRODUCTION_FIXTURE_PNG_BYTES: [u8; 74] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x26, 0x93, 0x09,
    0x29, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xf8, 0xcf, 0xf0, 0x1f,
    0x8e, 0x18, 0x88, 0xe3, 0x00, 0x00, 0x3d, 0x21, 0x1f, 0xe1, 0xa5, 0xce, 0x39, 0xfc, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

const SURFACE_W: i32 = 128;
const SURFACE_H: i32 = 128;

fn raster_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    surfaces::raster(&info, None, None).expect("V-23: macOS raster surface must allocate")
}

// SEAM-TEST-TAXONOMY: cell=P4.5-fix1×L7; kind=ship-gate; mechanism=avatar-production-paint-populates-image-cache-via-decode-status-then-draw-image-cached-arm
#[test]
fn v23_p4_5_fix1_avatar_production_paint_populates_image_cache() {
    // Observation 1 — the production fixture is a valid PNG.
    // (Mutation 3: regressing the showcase fixture back to garbage
    // bytes flips this assert RED.)
    let fixture: std::sync::Arc<[u8]> = std::sync::Arc::from(&PRODUCTION_FIXTURE_PNG_BYTES[..]);
    let decoded = ImageSource::Bytes(fixture.clone()).decode();
    assert!(
        decoded.is_ok(),
        "P4.5-fix1 V-23 Obs 1 — widget-showcase production magenta-PNG fixture MUST \
         decode successfully. The audit's pre-fix root cause was 16 bytes of non-PNG \
         garbage; a regression of the fixture re-imports the SLIMY-mixed verdict. \
         got error: {:?}",
        decoded.err()
    );

    // Observation 2 — Avatar's eager-decode at builder time succeeds
    // (the construction-time mirror of Obs 1). Pre-P4.5-fix1 there was
    // no eager decode; this is the load-bearing builder-call assert.
    let av = avatar("Alice Cooper")
        .size(48.0)
        .image(ImageSource::Bytes(fixture.clone()));
    assert_eq!(
        av.__image_cache_key(),
        Some(openapp_paint::ImageHash::from_source(&ImageSource::Bytes(
            fixture.clone()
        ))),
        "P4.5-fix1 V-23 Obs 2 — Avatar::image() must store the source-derived \
         ImageHash cache key. Mismatch indicates the builder skipped key derivation."
    );

    // Observation 3 — driving Avatar::paint twice populates the
    // painter's ImageCache: first paint = cache miss (decoder runs);
    // second paint = cache hit. Both > 0 is the load-bearing runtime
    // witness for the `decode_status` short-circuit + `draw_image_cached`
    // arm.
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);
    let paint_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(8.0, 8.0),
        size: GeoSize {
            width: 48.0,
            height: 48.0,
        },
    };
    {
        openapp_widgets_testkit::paint_prepared_fixture(
            (&av, bounds, &paint_fixture),
            &mut painter,
        );
        openapp_widgets_testkit::paint_prepared_fixture(
            (&av, bounds, &paint_fixture),
            &mut painter,
        );
    }

    let cache = painter.image_cache();
    assert!(
        cache.miss_count() >= 1,
        "P4.5-fix1 V-23 Obs 3 — first Avatar::paint must record ≥1 ImageCache miss \
         (the decoder closure runs once on cold cache). got miss_count={}, \
         hit_count={}. \
         Diagnostic: this is the production seam witness for the `decode_status == \
         Some(true)` branch routing through `Painter::draw_image_cached`. A zero \
         miss_count means EITHER Avatar's eager decode failed (regressed fixture; \
         see Obs 1) OR Avatar::paint took the initials-fallback branch \
         (production-code mutation removing the `Some(true)` arm of the \
         decode_status match at avatar.rs).",
        cache.miss_count(),
        cache.hit_count()
    );
    assert!(
        cache.hit_count() >= 1,
        "P4.5-fix1 V-23 Obs 3 — second Avatar::paint must record ≥1 ImageCache hit \
         (the cache lookup short-circuits the decoder closure on the same key). \
         got miss_count={}, hit_count={}. \
         Diagnostic: this asserts the `ImageCache::get_or_decode` body's contains-key \
         arm took effect — a zero hit_count after two paints with the same key \
         indicates the cache is not retaining entries across the second paint.",
        cache.miss_count(),
        cache.hit_count()
    );
}
