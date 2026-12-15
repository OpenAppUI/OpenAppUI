//! P4.5 AP#11 reachability witness diagnostic — **P4.5-fix1 rewrite**.
//!
//! # P4.5-fix1 closure (§10.14 F-3 — closes the test-as-production-caller defect)
//!
//! The pre-P4.5-fix1 body of this test (committed `a7b49bb` 2026-05-17,
//! P4.25 #AP15-P45-2 redesign) constructed an Avatar `av` then drove
//! the painter directly via `fill_rect(Paint::Image)` + a hand-driven
//! `painter.draw_image_cached(key, decoder, bounds)` call — **never
//! calling `av.paint()`**. The forensic audit (`acf92e32940790785`,
//! 2026-05-19) flagged this as a Class 2 defect (test-as-production-
//! caller): the `av` binding could be deleted from the test and only
//! the `ImageHash` equality clause (one `assert!`) would fail; the
//! load-bearing painter exercise stood alone. The maker had wired the
//! painter directly, then asserted the Avatar's image_cache_key
//! matched — but that's a tautology over the source-derived hash,
//! NOT a witness that `Avatar::paint` reaches the cache.
//!
//! This P4.5-fix1 rewrite drives `av.paint(&mut ctx, bounds)` directly
//! through a `PaintCtx` constructed against the production `Renderable`
//! trait surface. The `av` binding is now **load-bearing**: deleting
//! `let av = ...` would make the test fail-to-compile at the next
//! `av.paint(...)` call. The painter's `ImageCache` hit/miss counters
//! are the runtime witness; the cache-counter assertion below is the
//! sufficient condition that production `Avatar::paint` routed through
//! `Painter::draw_image_cached` → `ImageCache::get_or_decode`.
//!
//! ## Mutation resistance (BINDING per P4.5-fix1 spec)
//!
//! The post-fix test must FAIL under each mutation:
//! - **Mutation A** — `ImageCache::get_or_decode` never increments
//!   counters: `cache.hit_count() + cache.miss_count() == 0` → assert
//!   fires.
//! - **Mutation B** — `Avatar::paint`'s `draw_image_cached` arm is
//!   stubbed to early-return: same observation (counters stay 0).
//!
//! ## Fixture choice (P4.5-fix1)
//!
//! The test mounts the SAME 74-byte magenta PNG fixture used by
//! `examples/widget-showcase`'s `section_avatar_gallery` (post-fix);
//! see `widget_showcase::magenta_4x4_png_fixture()`. Using the
//! production fixture closes the "no production binary ever
//! successfully renders an Avatar image" half of the audit finding —
//! this test exercises the SAME bytes the production user-binary
//! mounts.
//!
//! # Citations (load-bearing, verbatim)
//!
//! - `docs/build/phase4/p4-5-fix1-avatar-image-cache-gradient-fabrications.md`
//!   § Sub-deliverable C (Strengthen P4.5 AP#11 reachability diagnostic).
//! - `docs/build/phase4/p4-5-image-imagecache-gradientcache-avatar.md`
//!   § Sub-deliverable F #2 — original spec (the body has been
//!   strengthened per P4.5-fix1; the spec quote stays the bar).
//! - `docs/build/phase4/INDEX.md` § D6 amendment — the Avatar/Image
//!   seam is the canonical AP#11 production caller for the Image
//!   widget.
//! - `docs/build/phase4/CRITICAL.md` § 5 P4.5 entry — pre-fix audit
//!   classification (Class 2 test-as-production-caller defect closed
//!   here).

use std::num::NonZeroU64;
use std::sync::Arc;

use openapp_geo::{Size as GeoSize, WidgetId};
use openapp_paint::test_support::build_test_painter;
use openapp_paint::ImageSource;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{avatar, test_support};
use skia_safe::{surfaces, ImageInfo};

const SURFACE_W: i32 = 96;
const SURFACE_H: i32 = 96;

/// Inline copy of the P4.5-fix1 valid 4×4 magenta PNG fixture used by
/// `examples/widget-showcase`'s `section_avatar_gallery`. Duplicated
/// here (rather than imported from widget-showcase) so this crate's
/// tests don't take a dev-dep on the example crate — the test still
/// drives REAL `Avatar::paint` through the production `Renderable`
/// trait surface using the SAME bytes the production binary mounts.
const MAGENTA_4X4_PNG_BYTES: [u8; 74] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x26, 0x93, 0x09,
    0x29, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xf8, 0xcf, 0xf0, 0x1f,
    0x8e, 0x18, 0x88, 0xe3, 0x00, 0x00, 0x3d, 0x21, 0x1f, 0xe1, 0xa5, 0xce, 0x39, 0xfc, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn raster_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    surfaces::raster(&info, None, None)
        .expect("P4.5-fix1 AP#11 reachability: macOS raster surface must allocate")
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=diagnostic; mechanism=ap11-avatar-paint-drives-imagecache-via-production-renderable-paint-load-bearing-binding-post-P4_5-fix1
#[test]
fn ap11_avatar_image_seam_reaches_production_paint_path() {
    // P4.5-fix1 — VALID PNG fixture so the eager decode at builder time
    // succeeds; the production paint body then routes through the
    // `draw_image_cached` arm rather than the initials-fallback arm.
    // This is the load-bearing change from the pre-fix shape (which
    // used 8 bytes of invalid PNG and routed through the initials
    // fallback for the painted-pixel side, while bypassing the Avatar
    // entirely on the cache-witness side).
    let fixture_bytes: Arc<[u8]> = Arc::from(&MAGENTA_4X4_PNG_BYTES[..]);
    let av = avatar("Alice Cooper")
        .size(48.0)
        .image(ImageSource::Bytes(fixture_bytes.clone()));

    // Construct a real `PaintCtx` (the same shape `v22_image_widget_painted_pixel.rs`
    // uses) so `av.paint(&mut ctx, bounds)` reaches through the
    // production `Renderable::paint` trait surface — NOT through a
    // hand-driven painter. The painter is kept as a concrete
    // `SkiaPainter` outside the PaintCtx-scoped borrow so the cache
    // readback is reachable post-paint.
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());

    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(8.0, 8.0),
        size: GeoSize {
            width: 48.0,
            height: 48.0,
        },
    };

    // Scope the PaintCtx borrow so the painter is reborrowable after
    // for the image_cache() readback. The two paint calls happen
    // inside this scope; the cache assertion happens after the scope
    // ends.
    {
        let mut ctx =
            openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
        // P4.5-fix1 LOAD-BEARING CALL — drive Avatar's production
        // paint body. Deleting either the `let av = ...` line above
        // OR the call below makes this test fail-to-compile (av is
        // named here); the `av` binding is no longer deletable.
        // Pre-P4.5-fix1 this line did not exist and the `av` could be
        // deleted with only one tautology assert failing.
        av.paint(&mut ctx, bounds);
        // Second paint — cache hit. The painter's per-window
        // ImageCache retains entries across paint calls on the same
        // painter instance.
        av.paint(&mut ctx, bounds);
    }

    // Sufficient condition (the post-P4.25 contract preserved): the
    // painter's ImageCache recorded hit/miss counter increments. This
    // is the runtime witness that `Avatar::paint` routed through
    // `Painter::draw_image_cached` → `ImageCache::get_or_decode`. With
    // a valid PNG fixture, first paint cache-misses (decoder closure
    // runs once); second paint cache-hits. With an invalid fixture the
    // counters would stay 0 because Avatar's decode_status would be
    // `Some(false)` and the production paint body would take the
    // initials-fallback branch.
    let cache = painter.image_cache();
    let total = cache.hit_count() + cache.miss_count();
    assert!(
        total > 0,
        "P4.5-fix1 AP#11 load-bearing witness: Avatar::paint MUST route \
         through Painter::draw_image_cached → ImageCache; cache counters \
         are zero after 2 paint calls — either the decode_status branch \
         did not take the draw_image_cached arm OR the painter's \
         ImageCache never recorded the call. hit_count={}, miss_count={}",
        cache.hit_count(),
        cache.miss_count(),
    );
    // Stronger: with a valid PNG fixture, expect ≥1 miss AND ≥1 hit
    // across 2 paint calls. The first paint cache-misses (decoder runs);
    // the second paint cache-hits.
    assert!(
        cache.miss_count() >= 1,
        "P4.5-fix1 AP#11 — first paint must record a cache miss \
         (decoder closure runs once); got miss_count={}",
        cache.miss_count()
    );
    assert!(
        cache.hit_count() >= 1,
        "P4.5-fix1 AP#11 — second paint must record a cache hit \
         (decoder closure skipped via cache lookup); got hit_count={}",
        cache.hit_count()
    );

    // Necessary condition (preserved from pre-fix): the Avatar's
    // __image_cache_key matches the source-derived ImageHash. This is
    // the pure-functional half — the cache-counter assertion above is
    // the sufficient/behavioral half.
    let key = openapp_paint::ImageHash::from_source(&ImageSource::Bytes(fixture_bytes.clone()));
    assert_eq!(av.__image_cache_key(), Some(key));

    // Helper invariant (preserved): the `test_support`
    // `avatar_image_paint_path_hits_image_cache` returns true after a
    // real paint cycle. This is now redundant with the cache-counter
    // asserts above but preserved as a regression guard for the
    // helper's public contract.
    assert!(
        test_support::avatar_image_paint_path_hits_image_cache(&av, &painter),
        "P4.5-fix1 AP#11 — test_support helper must agree with the cache-counter assertion"
    );
}
