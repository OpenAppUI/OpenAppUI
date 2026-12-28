//! §3.4 Painter-trait CONFORMANCE — SUPPORTING TYPES.
//!
//! ARCHITECTURE.md §3.4 (`docs/ARCHITECTURE.md:703–729`) is the NORMATIVE
//! spec for the supporting paint types:
//!   - `enum Paint { Solid, LinearGradient, RadialGradient, Image }` (§3.4:706–711)
//!   - `struct Color(pub u32)  // 0xRRGGBBAA packed`                  (§3.4:713)
//!   - `struct Stroke { width, cap, join }`                          (§3.4:715)
//!   - `struct LinearGradient { start, end, stops }`                 (§3.4:717–721)
//!   - `struct Shadow { color, offset, blur, spread }`               (§3.4:723–728)
//!
//! Most are CONFORMANT GREEN. ONE is RED: the doc declares `Stroke` as a
//! first-class supporting type alongside the others (§3.4:715), and
//! §3.4:631–634 declares `stroke_rect` / `stroke_rrect` / `stroke_path`. A
//! doc reader expects the `Stroke` type (width/cap/join) to be honored by
//! the public stroke surface — but no public `Painter` method threads a
//! `Stroke`. That RED is a SOURCE-PRESENCE test (AP#15 canonical form for an
//! ABSENT symbol, per precedent
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`):
//! it reads `src/painter.rs` via `std::fs::read_to_string`, strips
//! line-comments + normalizes whitespace, and asserts the public `Painter`
//! surface declares at least one method whose signature threads the `Stroke`
//! type. It FAILS today (every stroke primitive takes `&Paint`; `Stroke`
//! never appears in painter.rs) and GREENS when a `Stroke`-threading public
//! method lands. Precondition: the `Stroke` struct itself exists in
//! `src/stroke.rs`. See the INTENTIONAL RED banner above
//! `stroke_type_reaches_public_painter`.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::{
    Color, GradientKey, Image, ImagePaint, LinearGradient, Paint, Painter, Paragraph, Path,
    RadialGradient, Shadow, Stroke,
};

// ───────────────────────────────────────────────────────────────────
// Recording painter — captures the last `&Paint` handed to the public
// fill surface, so the AP#15 gradient-reachability tests can assert the
// gradient variant actually FLOWS through `Painter::fill_rect` (an oracle
// the compiler does NOT enforce; enum construction alone is a tautology).
// ───────────────────────────────────────────────────────────────────

#[derive(Default)]
struct PaintSpy {
    last_fill: Option<Paint>,
}

impl openapp_paint::PainterSealForTest for PaintSpy {}
impl Painter for PaintSpy {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        self.last_fill = Some(paint.clone());
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        paint: &Paint,
    ) {
        self.last_fill = Some(paint.clone());
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ───────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE helpers (copied verbatim from the AP#15 precedent
// crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs),
// plus a line-comment stripper so a doc-comment containing the literal
// symbol cannot false-green the scan.
// ───────────────────────────────────────────────────────────────────

/// Reads a file relative to this crate's manifest dir (crates/openapp-paint).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop every line whose trimmed start is `//` (line-comments + doc-comments)
/// so a comment quoting the spec literal cannot false-green a `contains` scan.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ===================================================================
// Paint enum — ARCH §3.4:706–711.
// ===================================================================

/// PINS: `Paint::Solid(Color)` variant (ARCH §3.4:707). GREEN: a solid
/// paint round-trips its color.
///
/// HARDENED: the `match got == c` form leans on Rust's guaranteed enum
/// semantics — it can't distinguish a conforming impl from a tautology.
/// We instead assert against a DOC-DERIVED oracle independent of the
/// language enum guarantee: the §3.4:713 `0xRRGGBBAA` packing. We carry a
/// known-distinct RGBA through the variant and assert the EXACT packed
/// `.0` bits AND each channel decode survives — so a non-conforming change
/// (e.g. `Solid` re-packing/masking the Color, or storing a different
/// value) would flip this red while a faithful pass-through stays green.
#[test]
fn paint_solid_variant_carries_color() {
    // Distinct, asymmetric channels so a swapped/masked byte is caught.
    let c = Color::rgba(0x12, 0x34, 0x56, 0x78);
    let paint: Paint = Paint::Solid(c);
    match paint {
        Paint::Solid(got) => {
            // Oracle 1: the exact §3.4:713-packed u32 survives untouched.
            assert_eq!(
                got.to_rgba_u32(),
                0x1234_5678,
                "Solid preserves the packed 0xRRGGBBAA u32 exactly"
            );
            // Oracle 2: each documented channel decodes to its input byte
            // (pins the byte LAYOUT, not just whole-word equality).
            assert_eq!(got.r(), 0x12, "Solid preserves red (high byte)");
            assert_eq!(got.g(), 0x34, "Solid preserves green");
            assert_eq!(got.b(), 0x56, "Solid preserves blue");
            assert_eq!(got.a(), 0x78, "Solid preserves alpha (low byte)");
        }
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

/// PINS: `Paint::LinearGradient(LinearGradient)` variant (ARCH §3.4:708) is
/// REACHABLE through the public `Painter` fill surface — not merely
/// constructible in isolation.
///
/// REWRITTEN. AP#15
/// BEHAVIORAL reachability: the doc lists `LinearGradient` as a first-class
/// `Paint` material consumed by `Painter::fill_*`/`stroke_*` (paint.rs §3.4
/// "consumed by `Painter::fill_*` and `Painter::stroke_*`"). The oracle the
/// old test lacked: does a `LinearGradient`-carrying `Paint` actually FLOW
/// through the public `fn fill_rect(&mut self, rect: Rect, paint: &Paint)`
/// surface and arrive at the impl intact? We thread one through a recording
/// `&mut dyn Painter` and assert the variant + its stops survive the public
/// hand-off. A non-conforming change (e.g. `fill_rect` dropping/normalizing
/// non-solid paints, or the variant going un-wired) flips this red. GREEN
/// today: the variant reaches `fill_rect` and is also consumed by the
/// public `GradientKey::from_linear` shader-cache key.
#[test]
fn paint_linear_gradient_variant() {
    let g = LinearGradient::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        openapp_geo::space::Point::new(1.0, 0.0),
        vec![
            (0.0, Color::rgb(0, 0, 0)),
            (1.0, Color::rgb(0xFF, 0xFF, 0xFF)),
        ],
    );
    let paint = Paint::LinearGradient(g.clone());

    // Reach it through the PUBLIC Painter trait, via &mut dyn (object-safe).
    let mut concrete = PaintSpy::default();
    {
        let p: &mut dyn Painter = &mut concrete;
        p.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 4.0,
                    height: 4.0,
                },
            },
            &paint,
        );
    }
    // ORACLE: the public fill surface received a LinearGradient-carrying
    // Paint, with the start/end/stops it was handed (not a solid fallback).
    match concrete
        .last_fill
        .expect("fill_rect must forward the paint")
    {
        Paint::LinearGradient(got) => assert_eq!(
            got, g,
            "the gradient survives the public fill_rect hand-off"
        ),
        other => panic!("public fill_rect dropped the LinearGradient variant: got {other:?}"),
    }

    // ORACLE 2: the variant is independently consumed by the PUBLIC
    // shader-cache key constructor (gradient_cache.rs `pub fn from_linear`,
    // re-exported as `GradientKey`) — a second public consumption point.
    let _key = GradientKey::from_linear(&g);
}

/// PINS: `Paint::RadialGradient(RadialGradient)` variant (ARCH §3.4:709) is
/// REACHABLE through the public `Painter` fill surface.
///
/// REWRITTEN. AP#15
/// BEHAVIORAL reachability — same rationale as `paint_linear_gradient_variant`:
/// thread a `RadialGradient`-carrying `Paint` through the public
/// `Painter::fill_rect(&mut self, rect, paint: &Paint)` surface and assert
/// the variant + center/radius/stops arrive intact. GREEN today; flips red
/// if `fill_rect` stops forwarding the radial variant or it goes un-wired.
#[test]
fn paint_radial_gradient_variant() {
    let g = RadialGradient::new(
        openapp_geo::space::Point::new(5.0, 5.0),
        10.0,
        vec![(0.0, Color::rgb(0xFF, 0, 0))],
    );
    let paint = Paint::RadialGradient(g.clone());

    let mut concrete = PaintSpy::default();
    {
        let p: &mut dyn Painter = &mut concrete;
        p.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 4.0,
                    height: 4.0,
                },
            },
            &paint,
        );
    }
    match concrete
        .last_fill
        .expect("fill_rect must forward the paint")
    {
        Paint::RadialGradient(got) => assert_eq!(
            got, g,
            "the radial gradient survives the public fill_rect hand-off"
        ),
        other => panic!("public fill_rect dropped the RadialGradient variant: got {other:?}"),
    }

    // ORACLE 2: public shader-cache key constructor consumes the variant.
    let _key = GradientKey::from_radial(&g);
}

/// PINS: `Paint::Image(ImagePaint)` variant (ARCH §3.4:710), with the
/// doc-declared `ImagePaint { image, src }` payload (paint.rs §3.4).
///
/// HARDENED: `matches!(paint, Paint::Image(_))` only proves the variant
/// tag exists — the compiler already guarantees that. We now construct an
/// `ImagePaint` with a KNOWN `src` sub-rectangle, thread it through the
/// variant, and assert the carried `ImagePaint` fields round-trip — the
/// independent oracle being the §3.4:710 documented `ImagePaint` STRUCTURE
/// (an `image` source + an optional `src` sample rect). A change that
/// dropped or rewrote the `src` field on the way through the variant flips
/// this red. Covers BOTH the `Some(src)` and `None` (full-image) cases the
/// doc calls out.
#[test]
fn paint_image_variant() {
    // Case 1: a sub-rectangle sample (`src = Some(..)`).
    let src_rect = openapp_geo::space::Rect::<openapp_geo::space::ImagePixels> {
        origin: openapp_geo::space::Point::new(2.0, 3.0),
        size: Size {
            width: 8.0,
            height: 9.0,
        },
    };
    let ip = ImagePaint::new(Image::new_empty()).with_src(Some(src_rect));
    let paint: Paint = Paint::Image(ip);
    if let Paint::Image(got) = paint {
        assert_eq!(
            got.src,
            Some(src_rect),
            "ImagePaint carries the documented `src` sub-rectangle (§3.4:710)"
        );
    } else {
        panic!("expected Paint::Image");
    }

    // Case 2: full-image fill — the doc says `None` means "use the full
    // image bounds".
    let paint_full: Paint = Paint::Image(ImagePaint::new(Image::new_empty()));
    if let Paint::Image(got) = paint_full {
        assert_eq!(
            got.src, None,
            "ImagePaint `src = None` means full image (§3.4:710)"
        );
    } else {
        panic!("expected Paint::Image");
    }
}

// ===================================================================
// Color — ARCH §3.4:713: `pub struct Color(pub u32); // 0xRRGGBBAA packed`
// ===================================================================

/// PINS: `Color` is a newtype around a private u32 packed as `0xRRGGBBAA`
/// (ARCH §3.4:713). GREEN: asserts the EXACT documented byte
/// layout — red in the high byte, alpha in the low byte. A real
/// behavioral assertion of the doc-claimed packing, not a rubber stamp.
#[test]
fn color_is_rrggbbaa_packed_u32() {
    // Construct from the packed value; `to_rgba_u32` reads it back.
    let c = Color::from_rgba_u32(0x11_22_33_44);
    assert_eq!(
        c.to_rgba_u32(),
        0x1122_3344,
        "to_rgba_u32 reads the packed value"
    );

    // 0xRRGGBBAA: RR=0x11, GG=0x22, BB=0x33, AA=0x44.
    assert_eq!(c.r(), 0x11, "high byte is red");
    assert_eq!(c.g(), 0x22, "second byte is green");
    assert_eq!(c.b(), 0x33, "third byte is blue");
    assert_eq!(c.a(), 0x44, "low byte is alpha");
}

/// PINS: `Color::rgb` defaults alpha to 0xFF and packs RRGGBBAA
/// (consistent with the §3.4:713 layout claim). GREEN.
#[test]
fn color_rgb_packs_with_opaque_alpha() {
    let c = Color::rgb(0xAB, 0xCD, 0xEF);
    assert_eq!(
        c.to_rgba_u32(),
        0xABCD_EFFF,
        "rgb packs 0xRRGGBB and alpha=0xFF"
    );
}

// ===================================================================
// LinearGradient — ARCH §3.4:717–721.
// ===================================================================

/// PINS: `LinearGradient { start: Point, end: Point, stops: Vec<(f32,Color)> }`
/// (ARCH §3.4:717–721) — all three public fields with the documented
/// types AND the documented stop-position SEMANTICS.
///
/// HARDENED: the bare round-trip can't tell a conforming struct from one
/// whose `stops` positions are arbitrary. The doc is explicit (paint.rs
/// §3.4:717–721 doc-comments): "`start` corresponds to stop position 0.0",
/// "`end` corresponds to stop position 1.0", and stop positions are
/// normalized to `[0.0, 1.0]`. The independent oracle: boundary stops at
/// 0.0 and 1.0 are positionally meaningful — the 0.0 stop pairs with
/// `start`, the 1.0 stop pairs with `end`. We pin (1) the boundary
/// positions are stored exactly at 0.0/1.0, (2) the 0.0/1.0 ordering is
/// preserved (not re-sorted/clamped away), and (3) the public
/// `GradientKey::from_linear` shader-cache key — which keys on these
/// parameters — accepts the boundary-valued gradient.
#[test]
fn linear_gradient_has_start_end_stops() {
    let start = openapp_geo::space::Point::new(1.0, 2.0);
    let end = openapp_geo::space::Point::new(3.0, 4.0);
    let g = LinearGradient::new(
        start,
        end,
        vec![(0.0, Color::rgb(0, 0, 0)), (1.0, Color::rgb(255, 255, 255))],
    );
    assert_eq!(g.start, start);
    assert_eq!(g.end, end);
    assert_eq!(g.stops.len(), 2, "stops is a Vec<(f32, Color)>");

    // SEMANTIC ORACLE: the stop at position 0.0 maps to `start`, the stop
    // at 1.0 maps to `end` (§3.4:717–721). Pin the boundary positions
    // EXACTLY (not just "two stops exist") and pin which color sits at each
    // end of the start→end axis.
    let (p0, c0) = g.stops[0];
    let (p1, c1) = g.stops[1];
    assert_eq!(
        p0, 0.0,
        "first stop sits at position 0.0 (the `start` point)"
    );
    assert_eq!(
        c0,
        Color::rgb(0, 0, 0),
        "the start-point color (position 0.0)"
    );
    assert_eq!(p1, 1.0, "last stop sits at position 1.0 (the `end` point)");
    assert_eq!(
        c1,
        Color::rgb(255, 255, 255),
        "the end-point color (position 1.0)"
    );

    // The public shader-cache key consumes the boundary-valued gradient
    // (gradient_cache.rs `pub fn from_linear`) — proves the [0.0,1.0]
    // boundary stops are accepted by the real consumer, not just stored.
    let _key = GradientKey::from_linear(&g);
}

// ===================================================================
// RadialGradient — companion to the doc-declared `Paint::RadialGradient`
// variant (ARCH §3.4:709); the struct shape lives in paint.rs.
// ===================================================================

/// PINS: `RadialGradient { center, radius, stops }` companion shape
/// (consumed by the doc-declared `Paint::RadialGradient` at §3.4:709) AND
/// the documented radial stop SEMANTICS.
///
/// HARDENED: the doc-comments (paint.rs §3.4) state "`center` corresponds
/// to stop position 0.0", "`radius` … corresponds to stop position 1.0"
/// (the OUTER bound), and stop positions are normalized along the radius
/// from center (0.0) to `radius` (1.0). Independent oracle beyond field
/// existence: (1) the 0.0 stop is the center color, the 1.0 stop is the
/// outer-edge color, in that order (not re-sorted); (2) the public
/// `GradientKey::from_radial` shader-cache key accepts the boundary-valued
/// gradient. A change that re-ordered the stops or dropped the outer (1.0)
/// stop flips this red.
#[test]
fn radial_gradient_has_center_radius_stops() {
    let center = openapp_geo::space::Point::new(10.0, 10.0);
    let g = RadialGradient::new(
        center,
        5.0,
        vec![(0.0, Color::rgb(255, 0, 0)), (1.0, Color::rgb(0, 0, 255))],
    );
    assert_eq!(g.center, center);
    assert_eq!(
        g.radius, 5.0,
        "radius is the OUTER bound (stop position 1.0)"
    );
    assert_eq!(g.stops.len(), 2);

    // SEMANTIC ORACLE: stop 0.0 is the center color, stop 1.0 is the
    // outer-radius color, preserved in that order (§3.4:709 radial mapping).
    let (p0, c0) = g.stops[0];
    let (p1, c1) = g.stops[1];
    assert_eq!(p0, 0.0, "first stop at position 0.0 (the center)");
    assert_eq!(c0, Color::rgb(255, 0, 0), "center color (position 0.0)");
    assert_eq!(p1, 1.0, "last stop at position 1.0 (the outer radius)");
    assert_eq!(c1, Color::rgb(0, 0, 255), "outer-edge color (position 1.0)");

    // The public shader-cache key consumes the boundary-valued radial
    // gradient (gradient_cache.rs `pub fn from_radial`).
    let _key = GradientKey::from_radial(&g);
}

// ===================================================================
// Shadow — ARCH §3.4:723–728.
// ===================================================================

/// PINS: `Shadow { color: Color, offset: Point, blur: f32, spread: f32 }`
/// (ARCH §3.4:723–728) — all four public fields with documented types AND
/// the documented field SEMANTICS.
///
/// HARDENED beyond field round-trip with three doc-derived oracles:
///   (1) §3.4:728 "Negative values contract the shadow" — `spread` must
///       round-trip a NEGATIVE value (a u32-typed or unsigned field would
///       fail this; an `f32` honors it).
///   (2) `offset.x` and `offset.y` are INDEPENDENT axes — a Shadow built
///       with asymmetric offset preserves each component distinctly (a
///       collapsed/scalar offset would fail).
///   (3) `blur` (the radius) is preserved — the original test never
///       asserted a varied `blur`; we pin a distinct non-trivial value.
#[test]
fn shadow_has_color_offset_blur_spread() {
    let s = Shadow::new(
        openapp_geo::space::Point::new(1.0, 2.0),
        3.0,
        Color::rgba(0, 0, 0, 0x80),
    )
    .with_spread(4.0);
    assert_eq!(s.color, Color::rgba(0, 0, 0, 0x80));
    assert_eq!(s.offset, openapp_geo::Point::new(1.0, 2.0));
    assert_eq!(s.blur, 3.0);
    assert_eq!(s.spread, 4.0);

    // ORACLE (1): §3.4:728 — a NEGATIVE spread contracts the shadow, so the
    // field must be a signed/float type that round-trips negatives.
    let contracting = Shadow::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        1.0,
        Color::rgba(0, 0, 0, 0xFF),
    )
    .with_spread(-5.0);
    assert_eq!(
        contracting.spread, -5.0,
        "§3.4:728: negative `spread` (contracting shadow) round-trips"
    );

    // ORACLE (2): offset.x and offset.y are independent — an asymmetric
    // offset keeps each axis distinct (not collapsed to one scalar).
    let asym = Shadow::new(
        openapp_geo::space::Point::new(7.0, -11.0),
        2.0,
        Color::rgba(0, 0, 0, 0xFF),
    );
    assert_eq!(asym.offset.x, 7.0, "offset.x is independent");
    assert_eq!(asym.offset.y, -11.0, "offset.y is independent (and signed)");
    assert_ne!(asym.offset.x, asym.offset.y, "x and y are distinct axes");

    // ORACLE (3): the blur radius is preserved across a distinct value.
    assert_eq!(asym.blur, 2.0, "blur radius is preserved");
}

// ===================================================================
// Stroke — INTENTIONAL RED (banner below; doc-asserted type not wired to
// the public stroke surface).
// ===================================================================

//
// ============================ INTENTIONAL RED ============================
//
// DOC FEATURE: `pub struct Stroke { pub width: f32, pub cap: StrokeCap,
//   pub join: StrokeJoin }` is declared as a first-class §3.4 supporting
//   type (ARCH §3.4:715), in the same `Supporting types` block as `Paint`,
//   `Color`, `LinearGradient`, `Shadow` — ALL of which the public Painter
//   surface consumes (Paint via every fill_*/stroke_*; Shadow via
//   draw_shadow; the gradients via Paint). The doc also declares the
//   stroke primitives `stroke_rect`/`stroke_rrect`/`stroke_path`
//   (ARCH §3.4:631–634). The reasonable doc reading: a caller builds a
//   `Stroke` (e.g. width 6, round cap, bevel join) and the painter honors
//   width/cap/join when stroking.
//
// ARCH REF: docs/ARCHITECTURE.md:715 (Stroke struct) + :631–634 (stroke_*).
//
// CODE GAP: the public stroke surface takes only `&Paint` and NEVER a
//   `Stroke`. `Stroke` is consumed solely by a `pub(crate)` Skia helper
//   (`build_stroke_paint`, crates/openapp-paint/src/skia/paint_convert.rs:77)
//   with a HARD-CODED default — see crates/openapp-paint/src/stroke.rs:1–14,
//   whose own doc states the public stroke surface "picks backend defaults
//   (a 1-pixel butt-miter stroke)" and that threading caller-supplied
//   `Stroke` values is "a registry-tracked deferral for v0.2 / Phase 6+".
//   Per the PHILOSOPHY (no "deferred" carve-out), the doc asserts it + the
//   code lacks it => RED.
//
// RED FORM (AP#15 canonical SOURCE-PRESENCE for an ABSENT symbol, per
//   precedent spec_red_arch-s3-interaction-primitives.rs): the `Painter`
//   trait surface lives in `src/painter.rs`. We read that source, strip
//   line-comments (so the `stroke_*` doc-comments + the stroke.rs-style
//   prose that mention "Stroke" cannot false-green it), normalize
//   whitespace, and assert at least one `fn` signature threads the `Stroke`
//   TYPE in a PARAMETER position (`: &Stroke` or `: Stroke`). Today no such
//   method exists — `stroke_rect`/`stroke_rrect`/`stroke_path` all take
//   `&Paint`, and the `Stroke` identifier never appears anywhere in
//   painter.rs — so the assert FAILS (RED). Precondition: the `Stroke`
//   struct exists on the public surface (declared in `src/stroke.rs`).
//
// GREENS WHEN: a public `Painter` method accepts caller-supplied `Stroke`
//   (e.g. `fn set_stroke(&mut self, stroke: &Stroke)` or a `Stroke`-
//   accepting `stroke_*` overload) so the painter can observe width/cap/join
//   — replacing the hard-coded default in stroke.rs `build_stroke_paint`.
//

/// **§3.4:715 — a public `Painter` method threads caller-supplied
/// `Stroke`.** SOURCE-PRESENCE RED today: `src/painter.rs` declares no
/// method whose parameter list mentions the `Stroke` type — every stroke
/// primitive takes `&Paint` (painter.rs:108/111/117) and the `Stroke`
/// identifier is absent from painter.rs entirely. GREENS when a public
/// stroke method threads caller `Stroke`. Not faked: requires `Stroke` in a
/// `fn` PARAMETER position, not a bare `contains("Stroke")` (which a
/// doc-comment could satisfy — hence the comment strip).
#[test]
fn stroke_type_reaches_public_painter() {
    // Precondition: the `Stroke` supporting type exists (ARCH §3.4:715),
    // declared in src/stroke.rs — otherwise there is nothing to thread.
    let stroke_src = strip_line_comments(&read_crate_source("src/stroke.rs"));
    assert!(
        stroke_src.contains("struct Stroke"),
        "precondition: the `Stroke` supporting type should exist in \
         src/stroke.rs (ARCH §3.4:715)"
    );

    // The public Painter trait surface lives in src/painter.rs.
    let painter_src = strip_line_comments(&read_crate_source("src/painter.rs"));
    assert!(
        painter_src.contains("trait Painter"),
        "precondition: the `Painter` trait should exist in src/painter.rs \
         (ARCH §3.4)"
    );
    let norm = normalize_ws(&painter_src);
    // A method "threads" Stroke iff the type appears in a parameter-type
    // position. We accept either an owned `Stroke` or a borrowed `&Stroke`.
    let threads_stroke = norm.contains(": &Stroke") || norm.contains(": Stroke");
    assert!(
        threads_stroke,
        "ARCH §3.4:715 + :631–634: the public `Painter` surface must declare \
         a method that threads the `Stroke` type (e.g. \
         `fn set_stroke(&mut self, stroke: &Stroke)` or a `Stroke`-accepting \
         `stroke_*` overload), but src/painter.rs declares no such method — \
         `stroke_rect`/`stroke_rrect`/`stroke_path` all take `&Paint` and \
         the `Stroke` identifier never appears in painter.rs. Greens when a \
         public `Painter` method observes caller-supplied width/cap/join."
    );
}
