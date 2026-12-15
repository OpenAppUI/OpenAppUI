//! **`openapp::paint::{PathBuilder, PathSegment}` umbrella-reachability witness
//! (public-surface gate, Doctrine rule 9). Confirmed api-gap (K7 / Chip B1).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Gap (re-derived on base `0ba2ccfe6`):
//!   - `openapp-paint` ships the whole feature-independent path-construction API
//!     — `PathBuilder` (chainable `move_to`/`line_to`/`quad_to`/`cubic_to`/
//!     `close`/`rect` → `build()`) and the `PathSegment` IR
//!     (`crates/openapp-paint/src/path.rs`), re-exported at that crate root
//!     (`crates/openapp-paint/src/lib.rs`: `pub use path::{Path, PathBuilder,
//!     PathSegment};`).
//!   - The umbrella's `pub mod paint` (`crates/openapp/src/lib.rs`) re-exported
//!     only `Path` from that trio — NOT `PathBuilder`, NOT `PathSegment`. So an
//!     umbrella-only consumer (the `examples/*` layering rule: examples must not
//!     reach into sub-crates) COULD name the opaque `Path` but had NO way to
//!     BUILD a non-empty, non-rect one through the public surface — every
//!     arbitrary-shape fill was forced through `painter.skia_scope()` into raw
//!     Skia (two logged forced call sites in CoWriter).
//!
//! Verified RED on base (pre-fix): `cargo nextest run -p openapp --test
//! seam_umbrella_reachability_path_builder` → E0432 unresolved imports
//! `openapp::paint::PathBuilder` / `openapp::paint::PathSegment` (the file does
//! not COMPILE — the honest RED for a pure-additive re-export card is the
//! import's compile failure, the canonical `seam_umbrella_reachability_icons.rs`
//! / `_grid_track.rs` shape).
//!
//! Band-aid-immune observable (AP#15). The file imports the builder trio and
//! the fill surface ONLY through the umbrella (`openapp::paint::…`,
//! `openapp::{Point, Rect}`) with NO `openapp_paint`, NO `openapp_geo`, and NO
//! `skia_scope` anywhere — a band-aid that re-exported the symbol locally is
//! forbidden by the file's import discipline. Beyond mere compilation the test
//! drives the REAL public seam end-to-end:
//!   1. builds an arbitrary (non-rect, non-axis-aligned) pentagon via
//!      `openapp::paint::PathBuilder`;
//!   2. asserts `Path::bounds()` returns `Some(rect)` matching the pentagon's
//!      extent — genuine lowered geometry, band-aid-immune vs an op-only mock:
//!      a `PathBuilder::build` that failed to lower the segments yields an
//!      empty `Path` whose `bounds()` is `None`;
//!   3. fills that path through a `Painter` (a local recorder implementing the
//!      umbrella `openapp::Painter` trait) and asserts the `fill_path`
//!      op landed exactly once carrying the pentagon geometry — the ink reached
//!      the paint surface through the umbrella trait, no `skia_scope` in sight.
//!
//! AP#18 revert-replay: delete `PathBuilder, PathSegment` from the umbrella
//! `pub mod paint` re-export list (`crates/openapp/src/lib.rs`) → this file
//! re-REDs (E0432 unresolved imports). Re-add → GREEN.
//!
//! DO NOT `#[ignore]`, delete, comment out, or weaken/invert. Its status is the
//! executable acceptance gate for the umbrella path-builder re-export.

// Gate on the umbrella `skia` feature (default-on): `Path::bounds()` computes
// real geometry only when the transitively-enabled `openapp-paint/skia` backend
// lowered the segments; under no-skia the whole primitive degrades to an
// empty-geometry stub (`bounds()` → `None`), which is a different contract not
// under test here.
#![forbid(unsafe_code)]

// ── Umbrella-ONLY imports (the reachability assertion) ────────────────────────
use openapp::paint::{Image, Paragraph, Path, PathBuilder, PathSegment, Shadow, Stroke};
use openapp::Color;
use openapp::{Paint, Painter};
type Rect = openapp::space::Rect<openapp::space::Committed>;
type Point = openapp::space::Point<openapp::space::Committed>;

// An arbitrary, non-rect, non-axis-aligned pentagon well clear of the origin,
// so its bounding box is unambiguous and its geometry cannot be mistaken for a
// `PathBuilder::rect` convenience shape.
const P0: Point = Point::new(100.0, 20.0); // apex
const P1: Point = Point::new(170.0, 80.0);
const P2: Point = Point::new(140.0, 160.0);
const P3: Point = Point::new(60.0, 160.0);
const P4: Point = Point::new(30.0, 80.0);

const MIN_X: f32 = 30.0;
const MIN_Y: f32 = 20.0;
const MAX_X: f32 = 170.0;
const MAX_Y: f32 = 160.0;

/// A minimal recording `Painter` built over the UMBRELLA `openapp::Painter`
/// trait — no `openapp_paint`, no `test_support`. It records the geometry of
/// every `fill_path` op so the test can assert the built path reached the paint
/// surface through the umbrella trait. All other trait methods are inert
/// (the fill path is the only op under test).
#[derive(Default)]
struct RecordingPainter {
    filled_path_bounds: Vec<Option<Rect>>,
}

impl openapp_paint::PainterSealForTest for RecordingPainter {}
impl Painter for RecordingPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _dx: f32, _dy: f32) {}
    fn scale(&mut self, _sx: f32, _sy: f32) {}
    fn rotate(&mut self, _radians: f32) {}
    fn clip_rect(&mut self, _rect: openapp::space::Rect<openapp::space::Committed>) {}
    fn clip_rrect(&mut self, _rect: openapp::space::Rect<openapp::space::Committed>, _radius: f32) {
    }
    fn fill_rect(
        &mut self,
        _rect: openapp::space::Rect<openapp::space::Committed>,
        _paint: &Paint,
    ) {
    }
    fn fill_rrect(
        &mut self,
        _rect: openapp::space::Rect<openapp::space::Committed>,
        _radius: f32,
        _paint: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _rect: openapp::space::Rect<openapp::space::Committed>,
        _paint: &Paint,
        _stroke: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _rect: openapp::space::Rect<openapp::space::Committed>,
        _radius: f32,
        _paint: &Paint,
        _stroke: &Stroke,
    ) {
    }
    fn fill_path(&mut self, path: &Path, _paint: &Paint) {
        // Record the lowered geometry the fill actually received.
        self.filled_path_bounds.push(path.bounds());
    }
    fn stroke_path(&mut self, _path: &Path, _paint: &Paint, _stroke: &Stroke) {}
    fn fill_circle(
        &mut self,
        _center: openapp::space::Point<openapp::space::Committed>,
        _radius: f32,
        _paint: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _paragraph: &dyn Paragraph,
        _origin: openapp::space::Point<openapp::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _image: &Image,
        _dst: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _opacity: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _path: &Path, _shadow: &Shadow) {}
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn seam_umbrella_path_builder_fills_arbitrary_polygon_through_painter() {
    // PathSegment is part of the re-export trio — name it directly so its
    // reachability is pinned even though PathBuilder accumulates it internally.
    let opening: PathSegment = PathSegment::MoveTo(P0);
    assert_eq!(opening, PathSegment::MoveTo(P0));

    // (1) Build an arbitrary polygon through the UMBRELLA PathBuilder.
    let pentagon: Path = PathBuilder::new()
        .move_to(P0)
        .line_to(P1)
        .line_to(P2)
        .line_to(P3)
        .line_to(P4)
        .close()
        .build();

    // (2) The segments lowered into REAL geometry — bounds match the pentagon
    //     extent (an op-only mock cannot fake this; an un-lowered build → None).
    let bounds = pentagon
        .bounds()
        .expect("built pentagon must carry lowered geometry (bounds Some)");
    assert!(
        approx(bounds.origin.x, MIN_X)
            && approx(bounds.origin.y, MIN_Y)
            && approx(bounds.origin.x + bounds.size.width, MAX_X)
            && approx(bounds.origin.y + bounds.size.height, MAX_Y),
        "pentagon bounds {bounds:?} must span ({MIN_X},{MIN_Y})-({MAX_X},{MAX_Y})"
    );

    // (3) Fill it through a Painter — the ink reaches the surface via the
    //     umbrella trait, NOT skia_scope.
    let mut painter = RecordingPainter::default();
    painter.fill_path(&pentagon, &Paint::Solid(Color::rgb(0x33, 0x66, 0x99)));

    assert_eq!(
        painter.filled_path_bounds.len(),
        1,
        "exactly one fill_path op should have landed"
    );
    let filled = painter.filled_path_bounds[0]
        .expect("the filled path carried lowered geometry through the Painter");
    assert!(
        approx(filled.size.width, MAX_X - MIN_X) && approx(filled.size.height, MAX_Y - MIN_Y),
        "the filled path geometry {filled:?} must be the pentagon, not empty"
    );
}
