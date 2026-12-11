//! A2-12 — `Painter::concat` must carry a **sheared** affine on BOTH the
//! production Skia backend AND the object-safe trait default, so a sheared
//! `Widget::transform` paints identically in MockPainter/golden runs and in
//! production.
//!
//! Two painters, one shear:
//!
//!   * `SkiaPainter` (production) — a real raster surface. We `concat` a pure
//!     horizontal shear, fill an axis-aligned rect, and read the pixels back.
//!     The shear pushes the rect into a parallelogram: a probe that only lands
//!     inside the *sheared* shape is red, and the mirror probe that would be
//!     inside the *un-sheared* rect is white. This is the ground-truth oracle.
//!
//!   * `DefaultConcatSpy` (the trait default path) — a recording painter that
//!     composes the primitive transform ops into a live CTM and does NOT
//!     override `concat`, so it exercises the trait's default decomposition.
//!     Its reconstructed CTM must equal the input affine, shear component and
//!     all.
//!
//! Before the A2-12 fix the default decomposed to translate·rotate·scale — a
//! single rotation cannot express shear, so a pure horizontal shear collapsed
//! to the identity and the spy's CTM lost the `c` term while `SkiaPainter`
//! kept it: the two painters DISAGREED. The `default_path_agrees_with_skia`
//! test pins that agreement by feeding the spy's mapped point back to the Skia
//! pixels — red exactly where the default says the shear put it.
//!
//! Run:
//!   cargo nextest run -p openapp-paint \
//!     -E 'test(conf_a2_12_concat_carries_shear::)'

#![forbid(unsafe_code)]

use openapp_geo::Affine;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

const W: i32 = 64;
const H: i32 = 64;

/// The shear under test: `x' = x + k·y`, `y' = y` — array `[1, 0, k, 1, 0, 0]`.
/// Determinant 1, no rotation, no scale, so the shear component `c = k` is the
/// ONLY thing distinguishing it from the identity — exactly what the old TRS
/// default dropped.
const SHEAR_K: f32 = 1.0;

fn shear() -> Affine {
    Affine::from_array([1.0, 0.0, SHEAR_K, 1.0, 0.0, 0.0])
}

fn white() -> Paint {
    Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF))
}

fn red() -> Paint {
    Paint::Solid(Color::rgb(0xFF, 0x00, 0x00))
}

/// A fresh white-cleared raster `SkiaPainter`.
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &white(),
    );
    painter
}

fn readback(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "surface readback must succeed");
    rgba
}

fn px(buf: &[u8], x: i32, y: i32) -> (u8, u8, u8, u8) {
    let off = ((y as usize) * (W as usize) + (x as usize)) * 4;
    (buf[off], buf[off + 1], buf[off + 2], buf[off + 3])
}

fn is_red(buf: &[u8], x: i32, y: i32) -> bool {
    let (r, g, b, _a) = px(buf, x, y);
    r > 0xC0 && g < 0x40 && b < 0x40
}

fn is_white(buf: &[u8], x: i32, y: i32) -> bool {
    let (r, g, b, _a) = px(buf, x, y);
    r > 0xC0 && g > 0xC0 && b > 0xC0
}

// ── Painter #1: the production Skia backend ─────────────────────────────────

/// `SkiaPainter::concat` (the override) applies the full shear: filling the
/// axis-aligned rect `[0,10]²` under the shear paints a parallelogram, so a
/// probe that only lands inside the *sheared* shape is red and the *un-sheared*
/// mirror probe is white.
#[test]
fn skia_concat_shears_the_fill() {
    let mut p = fresh_painter();
    p.save();
    p.concat(shear());
    p.fill_rect(openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0), &red());
    p.restore();
    let buf = readback(p);

    // Under the shear, row y=8 paints x ∈ [8, 18]. Device (15, 8) is inside
    // the sheared parallelogram but OUTSIDE the axis-aligned rect (x=15 > 10),
    // so it is red ONLY because the shear was applied.
    assert!(
        is_red(&buf, 15, 8),
        "SkiaPainter::concat must apply shear: (15,8) is inside the sheared \
         parallelogram (row 8 spans x∈[8,18]) but outside the un-sheared rect; \
         got {:?}",
        px(&buf, 15, 8),
    );
    // The un-sheared rect WOULD paint (5, 8) red; under the shear that column
    // was pushed right (row 8 starts at x=8), so it is white.
    assert!(
        is_white(&buf, 5, 8),
        "the shear pushes low-x columns rightward, so (5,8) — inside the \
         un-sheared rect — must be white; got {:?}",
        px(&buf, 5, 8),
    );
}

// ── Painter #2: the object-safe trait DEFAULT ──────────────────────────────

/// Recording painter that composes each primitive transform op into a live
/// CTM. It intentionally does NOT override `concat`, so it exercises the
/// trait's DEFAULT decomposition — the code path A2-12 fixes.
struct DefaultConcatSpy {
    ctm: Affine,
}

impl openapp_paint::PainterSealForTest for DefaultConcatSpy {}
impl Painter for DefaultConcatSpy {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, dx: f32, dy: f32) {
        self.ctm = self.ctm.compose(Affine::translate(dx, dy));
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.ctm = self.ctm.compose(Affine::scale(sx, sy));
    }
    fn rotate(&mut self, radians: f32) {
        self.ctm = self.ctm.compose(Affine::rotate(radians));
    }
    // `concat` intentionally NOT overridden — inherit the default.
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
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

/// The trait DEFAULT `concat` reconstructs the sheared affine exactly — the
/// spy's CTM equals the input, shear component and all.
#[test]
fn default_concat_reconstructs_shear_matrix() {
    let m = shear();
    let mut spy = DefaultConcatSpy {
        ctm: Affine::IDENTITY,
    };
    spy.concat(m);

    let got = spy.ctm.as_array();
    let want = m.as_array();
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert!(
            (g - w).abs() < 1e-4,
            "default concat must reconstruct the shear matrix; component[{i}] \
             got {g}, want {w} (full: got {got:?}, want {want:?})"
        );
    }
}

/// The two painters AGREE: the source point the default-path CTM maps INTO the
/// sheared frame is exactly where `SkiaPainter` painted red. Before the fix the
/// default dropped the shear, so the spy mapped the source point to its
/// un-sheared location — which Skia (correctly sheared) leaves WHITE — and the
/// `is_red` probe fell on white: RED.
#[test]
fn default_path_agrees_with_skia() {
    // Where the DEFAULT path says the shear sends source point (5, 8).
    let src = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(5.0, 8.0);
    let mut spy = DefaultConcatSpy {
        ctm: Affine::IDENTITY,
    };
    spy.concat(shear());
    let mapped = spy.ctm.transform_point(src);
    let mx = mapped.x.round() as i32;
    let my = mapped.y.round() as i32;

    // Where SkiaPainter actually painted the same rect under the same shear.
    let mut p = fresh_painter();
    p.save();
    p.concat(shear());
    p.fill_rect(openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0), &red());
    p.restore();
    let buf = readback(p);

    // Source (5,8) is inside the filled rect, so its sheared image must be red;
    // the default path must point AT that red pixel, not at the un-sheared
    // location (5,8) which the correctly-sheared Skia leaves white.
    assert!(
        is_red(&buf, mx, my),
        "default-path CTM maps (5,8) → ({mx},{my}); SkiaPainter must have \
         painted red there (the two painters must agree on the shear); \
         got {:?}",
        px(&buf, mx, my),
    );
    assert!(
        is_white(&buf, 5, 8),
        "control: the un-sheared location (5,8) must be white under Skia's \
         real shear; got {:?}",
        px(&buf, 5, 8),
    );
    assert!(
        mx != 5,
        "the default path must MOVE the point in x (shear applied); mapped x={mx}"
    );
}
