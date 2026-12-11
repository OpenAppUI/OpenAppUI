//! ARCHITECTURE.md §7.3 L2219, L2228 — `draw_paragraph_cached` with a
//! `cache_key()` of `None` (the `Paragraph` trait default impl) MUST
//! fall through to the cache-bypass `draw_paragraph` path and be
//! observably equivalent (byte-identical pixels) to calling
//! `draw_paragraph` directly. It MUST NOT silently skip the draw.
//!
//! # Why this is a *separate* test from `painter_trait_is_object_safe`
//!
//! The in-crate `painter::tests::painter_trait_is_object_safe` test
//! coerces a `NoopPainter` to `&mut dyn Painter` and calls
//! `draw_paragraph_cached` with a `DefaultParagraph` (cache_key None),
//! but its only assertion is `save_depth == 0` — which concerns
//! `enter_save`'s `Drop`, NOT the draw effect. `NoopPainter` draws no
//! pixels and `DefaultParagraph::paint` is empty, so making the `None`
//! arm of `SkiaPainter::draw_paragraph_cached` a no-op leaves that test
//! green. It legitimately witnesses object-safety/callability only.
//!
//! This test pins the §7.3-L2228 *equivalence* invariant with a real
//! pixel oracle: two real `SkiaPainter`s over equal raster surfaces, a
//! glyph-emitting `Paragraph` whose `paint()` actually draws, rendered
//! once via `draw_paragraph` (painter A) and once via
//! `draw_paragraph_cached` with `cache_key()==None` (painter B). The
//! surfaces must be byte-equivalent.
//!
//! # Perturbation this catches
//!
//! Making the `None` arm of `SkiaPainter::draw_paragraph_cached`
//! (`skia/painter.rs`) a no-op (skip `self.draw_paragraph(&*paragraph,
//! origin)`) so cache-key-less paragraphs silently render nothing:
//! painter B renders blank while painter A renders the rect, so the
//! `compare_surfaces` strict (byte-exact) comparison FAILS.

use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::test_support::golden::{compare_surfaces, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Paragraph};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 64;
const H: i32 = 64;

/// A `Paragraph` whose `cache_key()` returns `None` (inherits the trait
/// default → cache-bypass path) and whose `paint()` ACTUALLY draws — it
/// fills a solid rect through the painter. The drawing body is what
/// makes the `None`-arm no-op perturbation observable: if the `None`
/// arm skips the draw, this rect never lands.
struct DrawingParagraph;

impl openapp_paint::__private::ParagraphSeal for DrawingParagraph {}
impl Paragraph for DrawingParagraph {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 32.0,
            height: 16.0,
        }
    }

    fn record(&self, painter: &mut openapp_paint::ParagraphRecorder) {
        // Draw at a fixed position (independent of origin) so painter A
        // and painter B render identically. A solid blue rect over the
        // canonical clear background gives an unmistakable signal.
        painter.fill_rect(
            openapp_geo::space::Rect::new(8.0, 8.0, 32.0, 16.0),
            &Paint::Solid(Color::rgb(0x00, 0x33, 0xCC)),
        );
    }

    // cache_key() inherits the trait default → None (cache-bypass).
}

/// Render `DrawingParagraph` via the DIRECT `draw_paragraph` path and
/// return the raster surface for comparison.
fn render_via_draw_paragraph() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface A");
    let mut painter = build_test_painter(surface);

    let para = DrawingParagraph;
    painter.draw_paragraph(&para, openapp_geo::space::Point::new(0.0, 0.0));

    drain_test_painter(painter).expect("test-mode painter A must yield surface")
}

/// Render `DrawingParagraph` via `draw_paragraph_cached` with a
/// `cache_key()` of `None` (the cache-bypass arm) and return the raster
/// surface for comparison.
fn render_via_draw_paragraph_cached_none() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface B");
    let mut painter = build_test_painter(surface);

    let para: Arc<dyn Paragraph> = Arc::new(DrawingParagraph);
    debug_assert!(
        para.cache_key().is_none(),
        "fixture must have a None cache_key so the cache-bypass arm is exercised"
    );
    painter.draw_paragraph_cached(para, openapp_geo::space::Point::new(0.0, 0.0));

    drain_test_painter(painter).expect("test-mode painter B must yield surface")
}

/// **ARCHITECTURE.md §7.3 L2228 equivalence witness.**
/// `draw_paragraph_cached(cache_key=None)` must be byte-equivalent to
/// `draw_paragraph`.
#[test]
fn draw_paragraph_cached_none_cache_key_is_byte_equivalent_to_draw_paragraph() {
    let mut surface_direct = render_via_draw_paragraph();
    let mut surface_cached_none = render_via_draw_paragraph_cached_none();

    // Strict (byte-exact, max_channel_delta == 0) comparison: the two
    // paths must produce identical pixels. Under a perturbation that
    // makes the None arm of draw_paragraph_cached a no-op, painter B
    // renders nothing (blank clear background) while painter A renders
    // the blue rect → the comparison fails.
    compare_surfaces(
        &mut surface_cached_none,
        &mut surface_direct,
        GoldenMode::Strict,
    )
    .expect(
        "ARCHITECTURE.md §7.3 L2228: draw_paragraph_cached with cache_key()==None must be \
         byte-equivalent to draw_paragraph (cache-bypass path must NOT skip the draw). \
         A blank painter-B surface means the None arm silently rendered nothing.",
    );
}

/// Sanity floor: the rendered surface is NOT blank — both paths must
/// actually emit pixels. Guards against the degenerate "both blank →
/// trivially equal" false-green where the equivalence check would pass
/// vacuously.
#[test]
fn draw_paragraph_cached_none_actually_renders_non_blank() {
    let mut surface = render_via_draw_paragraph_cached_none();

    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let read_ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(read_ok, "surface readback must succeed");

    // The blue rect (0x00, 0x33, 0xCC) must appear somewhere. If the
    // None arm no-ops, the surface stays at the clear background and no
    // blue pixel exists.
    let has_blue = rgba.chunks_exact(4).any(|px| {
        // Tolerate sRGB rounding; the rect is a strong, saturated blue.
        px[2] > 0x80 && px[0] < 0x40
    });
    assert!(
        has_blue,
        "draw_paragraph_cached(cache_key=None) must actually render the \
         DrawingParagraph's blue rect; a blank surface proves the None \
         cache-bypass arm skipped the draw (ARCHITECTURE.md §7.3 L2228)."
    );
}
