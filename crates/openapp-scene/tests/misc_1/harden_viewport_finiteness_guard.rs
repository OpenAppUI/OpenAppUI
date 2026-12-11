//! Finiteness guard for the typed `Viewport`.
//!
//! The viewport-collapse (`7d3e533f`) guarantees the derived matrix is
//! **non-singular** (because `Zoom > 0`), but that is *not* the same as
//! finiteness: `pan` and `rotation` are plain `f32`/`Point` and, before this
//! guard, `with_pan`/`panned_by`/`with_rotation`/`rotated_at` added raw deltas
//! with no `is_finite` check. A non-finite input (e.g. winit's
//! `PinchGesture.delta`, which *can be NaN*, flowing through `rotate_at`/
//! `zoom_at`) would poison `pan`/`rotation` → `to_affine()` yields NaN →
//! a blank / garbage render. `catch_unwind` does not catch a NaN.
//!
//! These witnesses drive NaN / ±∞ through every viewport mutator that takes a
//! caller `f32` and assert the resulting viewport stays finite. They are RED
//! before the guard (NaN/∞ propagate) and GREEN after (non-finite inputs are
//! neutralised to a no-op).

use openapp_scene::Viewport;

fn p(x: f32, y: f32) -> openapp_geo::space::Point<openapp_geo::space::Local> {
    openapp_geo::space::Point::new(x, y)
}

fn assert_finite(vp: Viewport, what: &str) {
    assert!(
        vp.pan().x.is_finite() && vp.pan().y.is_finite(),
        "{what}: pan must stay finite, got {:?}",
        vp.pan()
    );
    assert!(
        vp.rotation().is_finite(),
        "{what}: rotation must stay finite, got {}",
        vp.rotation()
    );
    // The derived projection must therefore be finite end-to-end.
    let a = vp.to_affine().as_array();
    assert!(
        a.iter().all(|c| c.is_finite()),
        "{what}: to_affine() must be finite, got {a:?}"
    );
}

#[test]
fn panned_by_neutralises_non_finite_deltas() {
    // A NaN/∞ scroll or pan delta must not poison the pan.
    assert_finite(
        Viewport::IDENTITY.panned_by(f32::NAN, 4.0),
        "panned_by(NaN, _)",
    );
    assert_finite(
        Viewport::IDENTITY.panned_by(3.0, f32::INFINITY),
        "panned_by(_, +inf)",
    );
    assert_finite(
        Viewport::IDENTITY
            .with_pan(p(10.0, -7.0))
            .panned_by(f32::NEG_INFINITY, f32::NAN),
        "panned_by(-inf, NaN) on a non-origin pan",
    );
    // A finite delta is still applied exactly (the guard is a no-op for good input).
    let moved = Viewport::IDENTITY
        .with_pan(p(5.0, 5.0))
        .panned_by(2.0, -3.0);
    assert_eq!(moved.pan().x, 7.0);
    assert_eq!(moved.pan().y, 2.0);
}

#[test]
fn with_pan_neutralises_non_finite_components() {
    assert_finite(
        Viewport::IDENTITY.with_pan(p(f32::NAN, 9.0)),
        "with_pan(NaN, _)",
    );
    assert_finite(
        Viewport::IDENTITY.with_pan(p(1.0, f32::INFINITY)),
        "with_pan(_, +inf)",
    );
}

#[test]
fn with_rotation_neutralises_non_finite() {
    assert_finite(
        Viewport::IDENTITY.with_rotation(f32::NAN),
        "with_rotation(NaN)",
    );
    assert_finite(
        Viewport::IDENTITY.with_rotation(f32::INFINITY),
        "with_rotation(+inf)",
    );
}

#[test]
fn rotated_at_neutralises_non_finite_delta() {
    // winit PinchGesture/RotationGesture deltas can be NaN; rotate_at must not poison.
    assert_finite(
        Viewport::IDENTITY.rotated_at(p(50.0, 50.0), f32::NAN),
        "rotated_at(_, NaN)",
    );
    assert_finite(
        Viewport::IDENTITY
            .with_rotation(0.4)
            .rotated_at(p(10.0, 10.0), f32::NEG_INFINITY),
        "rotated_at(_, -inf)",
    );
    // A finite rotation delta still accumulates.
    let r = Viewport::IDENTITY
        .with_rotation(0.2)
        .rotated_at(p(0.0, 0.0), 0.3);
    assert!((r.rotation() - 0.5).abs() < 1e-6);
}

#[test]
fn focal_point_non_finite_does_not_poison_zoom_or_rotation() {
    // The focal-preserving mutators recompute `pan` FROM the focal, so a
    // non-finite focal would propagate to `pan` (and `to_affine`) without a
    // guard. The gesture path always supplies a finite cursor pos; this pins
    // the guard for a direct caller, closing the last finiteness gap.
    assert_finite(
        Viewport::IDENTITY.zoomed_at(p(f32::NAN, 10.0), 2.0),
        "zoomed_at(NaN focal, _)",
    );
    assert_finite(
        Viewport::IDENTITY.zoomed_at(p(5.0, f32::INFINITY), 2.0),
        "zoomed_at(+inf focal, _)",
    );
    assert_finite(
        Viewport::IDENTITY
            .with_zoom(openapp_scene::Zoom::new(2.0))
            .rotated_at(p(f32::NAN, f32::NAN), 0.3),
        "rotated_at(NaN focal, _)",
    );
    // A FINITE focal still applies the zoom exactly (the guard is a no-op for
    // good input).
    let zoomed = Viewport::IDENTITY.zoomed_at(p(50.0, 50.0), 2.0);
    assert!((zoomed.zoom().get() - 2.0).abs() < 1e-6);
}
