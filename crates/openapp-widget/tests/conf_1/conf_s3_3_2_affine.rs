//! §3.2 CONFORMANCE — the `Affine` 2x3 transform struct.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:370–383`) is the NORMATIVE
//! SPEC:
//!
//! ```text
//! /// Affine 2x3 transform matrix. Lives in `openapp-geo`.
//! pub struct Affine([f32; 6]);
//! impl Affine {
//!     pub const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
//!     pub fn translate(dx: f32, dy: f32) -> Affine;
//!     pub fn scale(sx: f32, sy: f32) -> Affine;
//!     pub fn rotate(radians: f32) -> Affine;
//!     pub fn compose(self, other: Affine) -> Affine;
//!     pub fn invert(self) -> Option<Affine>;
//!     pub fn transform_point(self, p: Point) -> Point;
//!     pub fn is_identity(self) -> bool;
//! }
//! ```
//!
//! GREEN conformance tests — `crates/openapp-geo/src/affine.rs:46–267`
//! provides every documented method. Each test drives the spec'd
//! signature + asserts the documented mathematical behavior. `Affine` is
//! re-exported by `openapp-widget` (the consumer of `Widget::transform`),
//! so the tests name it through that path.

use openapp_geo::Point;
use openapp_widget::Affine;

const EPS: f32 = 1e-4;

/// `Point` has no `new` constructor — build via struct literal.
fn pt(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn approx(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < EPS && (a.y - b.y).abs() < EPS
}

/// §3.2:375 — `Affine::IDENTITY` is the identity matrix and
/// `is_identity()` reports it.
#[test]
fn affine_identity_const_and_predicate() {
    assert!(
        Affine::IDENTITY.is_identity(),
        "ARCH §3.2:375 — Affine::IDENTITY.is_identity() == true"
    );
    let p = pt(3.0, 7.0);
    assert!(
        approx(Affine::IDENTITY.transform_point(p), p),
        "ARCH §3.2:375 — IDENTITY leaves points unchanged"
    );
}

/// §3.2:376/381 — `translate(dx, dy)` then `transform_point` shifts a
/// point by (dx, dy).
#[test]
fn affine_translate_shifts_point() {
    let t = Affine::translate(10.0, -4.0);
    assert!(
        approx(t.transform_point(pt(1.0, 1.0)), pt(11.0, -3.0)),
        "ARCH §3.2:376 — translate(10,-4) maps (1,1) -> (11,-3)"
    );
    assert!(
        !t.is_identity(),
        "ARCH §3.2:382 — a non-trivial translate is NOT the identity"
    );
}

/// §3.2:377 — `scale(sx, sy)` scales a point about the origin.
#[test]
fn affine_scale_scales_point() {
    let s = Affine::scale(2.0, 3.0);
    assert!(
        approx(s.transform_point(pt(4.0, 5.0)), pt(8.0, 15.0)),
        "ARCH §3.2:377 — scale(2,3) maps (4,5) -> (8,15)"
    );
}

/// §3.2:378 — `rotate(radians)` rotates a point about the origin.
#[test]
fn affine_rotate_rotates_point() {
    let r = Affine::rotate(std::f32::consts::FRAC_PI_2); // +90°
                                                         // (1,0) rotated +90° -> (0,1).
    assert!(
        approx(r.transform_point(pt(1.0, 0.0)), pt(0.0, 1.0)),
        "ARCH §3.2:378 — rotate(π/2) maps (1,0) -> (0,1)"
    );
}

/// §3.2:379 — `compose(self, other)` yields the combined transform. A
/// translate composed with the identity equals the translate.
#[test]
fn affine_compose_combines_transforms() {
    let t = Affine::translate(5.0, 5.0);
    let composed = t.compose(Affine::IDENTITY);
    assert!(
        approx(composed.transform_point(pt(0.0, 0.0)), pt(5.0, 5.0)),
        "ARCH §3.2:379 — compose with IDENTITY preserves the transform"
    );
}

/// §3.2:380 — `invert(self) -> Option<Affine>`. The inverse of a translate
/// undoes it; the round-trip returns the original point.
#[test]
fn affine_invert_round_trips() {
    let t = Affine::translate(9.0, -2.0);
    let inv = t
        .invert()
        .expect("ARCH §3.2:380 — a translate is invertible");
    let p = pt(3.0, 3.0);
    let round_trip = inv.transform_point(t.transform_point(p));
    assert!(
        approx(round_trip, p),
        "ARCH §3.2:380 — invert() composed with the forward transform is the \
         identity on points"
    );
}
