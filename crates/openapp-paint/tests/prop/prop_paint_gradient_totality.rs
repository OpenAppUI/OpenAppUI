//! **openapp-paint airtight — card A-gradient: gradient-fill TOTALITY.**
//!
//! Property: `build_fill_paint_with_cache` (and thus the live
//! `SkiaPainter::fill_*` paint-build path) NEVER panics for an arbitrary
//! `Paint::{LinearGradient,RadialGradient}` — for ANY stop count
//! (including zero) and ANY finite radius (including strictly negative).
//! This is the band-aid-immune totality guard for the degenerate-gradient
//! fix: the cached path passes Skia's `Option<Shader>` straight to
//! `set_shader` (mirroring the non-cached sibling), so a `None` from any
//! degenerate input is a base-color fallback, never a `.expect()` panic.
//!
//! Complements `behav_paint_gradient_degenerate_no_panic.rs` (the pinned
//! empty-stops / negative-radius / happy-path observable-pixel cases) by
//! sweeping the input space. The property is over a REAL `SkiaPainter`
//! built through the __test-support constructor, exercising the production
//! `build_fill_paint_with_cache` entry, not a hand-rolled shader builder.
//!
//! Radius is restricted to FINITE values (incl. negative): per the card's
//! verified correction, Skia ACCEPTS radius `0.0` / `NaN` / `+Inf` without
//! returning `None`, so those are not panic inputs; the degenerate radial
//! case is `radius < 0.0`, which this generator covers. We still feed the
//! full finite range (negative through large-positive) to prove totality.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --features __test-support \
//!     --test prop_paint_gradient_totality
//! ```

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, LinearGradient, Paint, Painter, RadialGradient};
use proptest::prelude::*;
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 32;
const H: i32 = 32;

const RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(2.0, 2.0),
    size: openapp_geo::Size {
        width: 28.0,
        height: 28.0,
    },
};

fn fresh_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    surfaces::raster(&info, None, None).expect("alloc raster surface")
}

/// Drive a `fill_rect` with `paint` through the REAL cached paint-build
/// path. Returning at all means no panic occurred.
fn fill_no_panic(paint: &Paint) {
    let surface = fresh_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(RECT, paint);
    let _ = drain_test_painter(painter).expect("test-mode painter must yield surface");
}

/// A finite `f32` strategy spanning negative through large-positive
/// (`POSITIVE | NEGATIVE` covers normals, subnormals, and zero — all
/// finite, no `NaN`/`Inf`, which Skia accepts anyway per the card's
/// verified correction).
fn finite_f32() -> impl Strategy<Value = f32> {
    prop::num::f32::POSITIVE | prop::num::f32::NEGATIVE
}

/// 0..=4 color stops; an empty Vec is the degenerate P1 case.
fn stops_strategy() -> impl Strategy<Value = Vec<(f32, Color)>> {
    prop::collection::vec(
        (
            -1.0f32..=2.0f32,
            (0u8..=255, 0u8..=255, 0u8..=255, 0u8..=255)
                .prop_map(|(r, g, b, a)| Color::rgba(r, g, b, a)),
        ),
        0..=4, // includes the empty (zero-stop) case
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Linear gradient with arbitrary endpoints + arbitrary (incl. empty)
    /// stops never panics the fill path.
    #[test]
    fn linear_gradient_fill_is_total(
        sx in finite_f32(), sy in finite_f32(),
        ex in finite_f32(), ey in finite_f32(),
        stops in stops_strategy(),
    ) {
        let paint = Paint::LinearGradient(LinearGradient::new(Point::new (  sx,  sy ), Point::new (  ex,  ey ), stops));
        fill_no_panic(&paint);
    }

    /// Radial gradient with arbitrary center, ANY FINITE radius (incl.
    /// strictly negative — the P2 degenerate case), and arbitrary (incl.
    /// empty) stops never panics the fill path.
    #[test]
    fn radial_gradient_fill_is_total(
        cx in finite_f32(), cy in finite_f32(),
        radius in finite_f32(),
        stops in stops_strategy(),
    ) {
        let paint = Paint::RadialGradient(RadialGradient::new(Point::new (  cx,  cy ), radius, stops));
        fill_no_panic(&paint);
    }
}
