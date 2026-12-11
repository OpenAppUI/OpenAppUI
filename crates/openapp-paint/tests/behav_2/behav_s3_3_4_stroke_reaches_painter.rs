//! §3.4 Painter-trait BEHAVIORAL witness — `Stroke` reaches the public
//! stroke surface (ST-1, band-aid-immune companion to the source-presence
//! guard in `conf_s3_3_4_supporting_types::stroke_type_reaches_public_painter`).
//!
//! The source-presence guard only proves the `Stroke` type *appears* in a
//! parameter position — a maker could green it with a dead method that never
//! carries the caller's value. This file is the AP#15 BEHAVIORAL gate: it
//! threads a DISTINCTIVE `Stroke { width: 6.0, cap: Round, join: Bevel }`
//! through the public `stroke_rect` / `stroke_rrect` / `stroke_path` trait
//! methods on a `&mut dyn Painter` recording spy and asserts the recorded
//! `Stroke`'s width/cap/join survive the public hand-off. RED before ST-1
//! (the trait methods take no `Stroke` param, so this file does not even
//! compile against the 3-arg signature); GREEN once the `&Stroke` param is
//! threaded; AP#18 reverting the param re-REDs it (fails to compile).
//!
//! It also pins the pixel-parity contract that goldens must NOT repaint:
//! `Stroke::default()` returns EXACTLY `{ width: 1.0, cap: Butt, join: Miter }`
//! (field-by-field), so a maker cannot silently mutate the default and
//! repaint every existing stroke golden.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{
    Image, Paint, Painter, Paragraph, Path, Shadow, Stroke, StrokeCap, StrokeJoin,
};

// ───────────────────────────────────────────────────────────────────
// Recording painter — captures the last `Stroke` handed to each of the
// three public stroke primitives, so the test can assert the caller's
// width/cap/join actually FLOW through the public trait surface (not a
// backend default). The compiler does NOT enforce this — a stroke method
// could ignore its `Stroke` argument — hence the captured-value oracle.
// ───────────────────────────────────────────────────────────────────

#[derive(Default)]
struct StrokeSpy {
    last_rect_stroke: Option<Stroke>,
    last_rrect_stroke: Option<Stroke>,
    last_path_stroke: Option<Stroke>,
}

impl openapp_paint::PainterSealForTest for StrokeSpy {}
impl Painter for StrokeSpy {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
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
        stroke: &Stroke,
    ) {
        self.last_rect_stroke = Some(*stroke);
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        stroke: &Stroke,
    ) {
        self.last_rrect_stroke = Some(*stroke);
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, stroke: &Stroke) {
        self.last_path_stroke = Some(*stroke);
    }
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

fn a_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 4.0,
            height: 4.0,
        },
    }
}

/// **§3.4 BEHAVIORAL RED (ST-1).** A distinctive `Stroke` threaded through
/// each of the three public `Painter` stroke primitives on a `&mut dyn
/// Painter` arrives at the impl with its width/cap/join intact — proving the
/// caller's stroke parameters actually flow through the public hand-off, not
/// a backend default. RED before the `&Stroke` param is threaded (this file
/// won't compile against the old 3-arg signature); GREEN after.
#[test]
fn distinctive_stroke_reaches_public_painter() {
    let distinctive = Stroke::default()
        .with_width(6.0)
        .with_cap(StrokeCap::Round)
        .with_join(StrokeJoin::Bevel);
    let paint = Paint::Solid(openapp_paint::Color::rgb(0x10, 0x20, 0x30));

    let mut spy = StrokeSpy::default();
    {
        let p: &mut dyn Painter = &mut spy;
        p.stroke_rect(a_rect(), &paint, &distinctive);
        p.stroke_rrect(a_rect(), 2.0, &paint, &distinctive);

        let path = Path::new();
        p.stroke_path(&path, &paint, &distinctive);
    }

    // ORACLE: each public stroke primitive received the caller's exact
    // width/cap/join — a method that dropped/defaulted the Stroke would fail.
    for (label, got) in [
        ("stroke_rect", spy.last_rect_stroke),
        ("stroke_rrect", spy.last_rrect_stroke),
        ("stroke_path", spy.last_path_stroke),
    ] {
        let got = got.unwrap_or_else(|| panic!("{label} must forward the Stroke"));
        assert_eq!(
            got.width, 6.0,
            "{label}: caller width survives the hand-off"
        );
        assert_eq!(
            got.cap,
            StrokeCap::Round,
            "{label}: caller cap survives the hand-off"
        );
        assert_eq!(
            got.join,
            StrokeJoin::Bevel,
            "{label}: caller join survives the hand-off"
        );
    }
}

/// **Pixel-parity GREEN companion (mutation-resistant).** `Stroke::default()`
/// is EXACTLY `{ width: 1.0, cap: StrokeCap::Butt, join: StrokeJoin::Miter }`
/// — byte-identical to the Skia converter fallback. Every migrated call site
/// passes `&Stroke::default()`, so the stroke goldens must NOT repaint. This
/// field-by-field assertion KILLS a mutated default (which would repaint
/// every existing golden).
#[test]
fn stroke_default_is_one_pixel_butt_miter() {
    let d = Stroke::default();
    assert_eq!(d.width, 1.0, "default stroke width is 1.0 (1-pixel)");
    assert_eq!(d.cap, StrokeCap::Butt, "default stroke cap is Butt");
    assert_eq!(d.join, StrokeJoin::Miter, "default stroke join is Miter");
}
