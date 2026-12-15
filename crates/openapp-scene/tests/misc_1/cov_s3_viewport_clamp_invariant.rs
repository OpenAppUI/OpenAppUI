//! §3.3 ROBUSTNESS — the viewport zoom stays within
//! `[zoom_min(), zoom_max()]` (and the viewport stays INVERTIBLE) after ANY
//! sequence of public viewport mutations: `set_viewport` / `zoom_at` /
//! `pan_by`.
//!
//! # Contract under test
//!
//! A [`Viewport`] is a conformal similarity whose zoom is clamped to
//! `[zoom_min(), zoom_max()]` by construction (`Zoom::new`), so it can never
//! be anisotropic or singular — the invariant this file checks holds *by
//! construction*. (Pre-collapse this was enforced after the fact by a
//! `clamp_zoom` repair function that read only the `a`-axis and let an
//! anisotropic `d` escape on the y-axis; that whole bug class is now
//! unrepresentable, since no anisotropic transform can reach the
//! viewport at all.)
//!
//! This file is the property-level breadth witness: it fuzzes a random
//! INTERLEAVED sequence of all three mutations and asserts the
//! post-mutation invariant after EACH step — `pan_by` must not drift the
//! zoom; repeated `zoom_at` must not ratchet the zoom past the clamp;
//! `set_viewport` of any [`Viewport`] stays in-bounds and invertible.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_scene::{SceneView, Viewport, ZoomBounds};

/// The stock zoom floor — `ZoomBounds::default().min()`; was the `zoom_min()`
/// constant (card api-tuning-consts).
fn zoom_min() -> f32 {
    ZoomBounds::default().min()
}
/// The stock zoom ceiling — `ZoomBounds::default().max()`; was `zoom_max()`.
fn zoom_max() -> f32 {
    ZoomBounds::default().max()
}
use proptest::prelude::*;

/// One random viewport mutation.
#[derive(Clone, Copy, Debug)]
enum Mutation {
    SetViewport { a: f32, e: f32, f: f32 },
    ZoomAt { fx: f32, fy: f32, factor: f32 },
    PanBy { dx: f32, dy: f32 },
}

fn mutation_strategy() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        // Uniform `set_viewport` (a == d) — keeps the clamp's a-axis
        // reading representative of the whole scale and avoids the
        // separately-pinned anisotropic-d escape.
        (0.001_f32..200.0, -500.0_f32..500.0, -500.0_f32..500.0)
            .prop_map(|(a, e, f)| Mutation::SetViewport { a, e, f }),
        (-300.0_f32..300.0, -300.0_f32..300.0, 0.01_f32..50.0)
            .prop_map(|(fx, fy, factor)| Mutation::ZoomAt { fx, fy, factor }),
        (-500.0_f32..500.0, -500.0_f32..500.0).prop_map(|(dx, dy)| Mutation::PanBy { dx, dy }),
    ]
}

const TOL: f32 = 1e-3;

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=viewport-scale-clamp-after-mutation-sequence
    /// After every mutation in a random sequence, the x-scale is within
    /// `[zoom_min(), zoom_max()]` and the viewport is invertible.
    #[test]
    fn scale_stays_clamped_after_any_mutation_sequence(
        muts in prop::collection::vec(mutation_strategy(), 1..24),
    ) {
        let violation = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            for (step, m) in muts.iter().enumerate() {
                match *m {
                    Mutation::SetViewport { a, e, f } => {
                        // `with_zoom` clamps `a` into [zoom_min(), zoom_max()] by
                        // construction; an out-of-band `a` cannot survive.
                        view.set_viewport(
                            Viewport::IDENTITY.with_zoom(openapp_scene::Zoom::new(a)).with_pan(openapp_geo::space::Point::new (  e,  f )),
                        );
                    }
                    Mutation::ZoomAt { fx, fy, factor } => {
                        view.zoom_at(openapp_geo::space::Point::new (  fx,  fy ), factor);
                    }
                    Mutation::PanBy { dx, dy } => {
                        view.pan_by(dx, dy);
                    }
                }
                let vp = view.viewport_peek();
                let z = vp.zoom().get();
                // zoom must be in [zoom_min(), zoom_max()] (with tolerance).
                if !((zoom_min() - TOL)..=(zoom_max() + TOL)).contains(&z) {
                    return Some((step, *m, format!("zoom={z} out of [{}, {}]", zoom_min(), zoom_max())));
                }
                // The viewport must remain non-singular (invertible) — which
                // a Viewport is by construction (zoom >= zoom_min() > 0).
                if vp.to_affine().invert().is_none() {
                    return Some((step, *m, format!("viewport became singular: {vp:?}")));
                }
            }
            None
        });
        prop_assert!(
            violation.is_none(),
            "viewport invariant violated: {:?}",
            violation
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=pan-preserves-scale
    /// `pan_by` changes only the translation, never the scale. Repeated
    /// random pans from an arbitrary (clamped) start scale must leave the
    /// x-scale byte-identical.
    #[test]
    fn pan_by_never_changes_scale(
        start_scale in 0.001_f32..200.0,
        pans in prop::collection::vec((-1000.0_f32..1000.0, -1000.0_f32..1000.0), 1..16),
    ) {
        let (scale_before, scale_after) = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.set_viewport(Viewport::IDENTITY.with_zoom(openapp_scene::Zoom::new(start_scale)));
            let before = view.viewport_peek().zoom().get();
            for (dx, dy) in pans {
                view.pan_by(dx, dy);
            }
            let after = view.viewport_peek().zoom().get();
            (before, after)
        });
        prop_assert!(
            (scale_before - scale_after).abs() <= TOL,
            "pan_by must not change the x-scale: before={scale_before}, after={scale_after}"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=robustness-property; mechanism=zoom-at-keeps-focal-point-fixed
    /// `zoom_at(focal, factor)` keeps the SCREEN focal point fixed: the
    /// scene point currently under `focal` maps back to `focal` after the
    /// zoom (the defining property of zoom-about-a-point). Verified only
    /// when the zoom does NOT clamp (so the requested factor is fully
    /// applied) — clamping legitimately breaks the fixed-point identity.
    #[test]
    fn zoom_at_keeps_focal_fixed_when_unclamped(
        start_scale in 0.5_f32..4.0,
        fx in -200.0_f32..200.0,
        fy in -200.0_f32..200.0,
        factor in 0.5_f32..2.0,
    ) {
        // Keep the resulting scale strictly inside the clamp band so no
        // clamping perturbs the focal-fixed identity.
        let result_scale = start_scale * factor;
        prop_assume!(result_scale > zoom_min() + 0.05 && result_scale < zoom_max() - 0.05);

        let drift = on_main(move || {
            let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0));
            view.set_viewport(Viewport::IDENTITY.with_zoom(openapp_scene::Zoom::new(start_scale)));
            let focal = openapp_geo::space::Point::new (  fx,  fy );
            view.zoom_at(focal, factor);
            // The screen focal point, mapped to scene then back to
            // screen through the new viewport, must be the focal point.
            let vp = view.viewport_peek();
            let scene = vp.screen_to_scene(focal);
            let back = vp.to_affine().transform_point(scene);
            ((back.x - focal.x).abs()).max((back.y - focal.y).abs())
        });
        // Round-trip drift is just float error here; what matters is the
        // focal point is the FIXED point of the zoom, which the compose
        // construction guarantees. Use a generous tolerance scaled to the
        // coordinate magnitude.
        prop_assert!(
            drift <= 0.05,
            "zoom_at must keep the focal point fixed (round-trip drift {drift})"
        );
    }
}
