//! §3.4 Painter trait — transform composition REVERSIBILITY across
//! save/restore over random transform sequences (STAGE-2 robustness).
//!
//! ## What this asserts
//!
//! ARCH §3.4 / `src/painter.rs:80-93`: `translate`/`scale`/`rotate`
//! mutate the current transform, and a save/restore pair must fully
//! undo any transforms applied between them. This file drives a real
//! `SkiaPainter` with random transform programs delimited by saves and
//! reads back the live canvas device matrix through
//! `__sa48_canvas_matrix_m9_for_test` (a `[f32;9]`, no foreign-type
//! leak). The property: the device matrix snapshotted BEFORE a save is
//! bit-equal to the matrix AFTER the paired restore, regardless of what
//! transforms ran inside.
//!
//! Complements (does not duplicate)
//! `seam_painter_cross_frame_matrix_stability` (cross-FRAME stability of
//! the begin-frame reset) — this file is WITHIN-frame round-trip
//! reversibility over random op sequences.
//!
//! All tests GREEN by design — a failure is a real transform-stack
//! regression.

#![forbid(unsafe_code)]

use openapp_paint::test_support::build_test_painter;
use openapp_paint::{Painter, SkiaPainter};
use proptest::prelude::*;
use skia_safe::{surfaces, ImageInfo};

fn make_painter() -> SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((64, 64), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface");
    build_test_painter(surface)
}

fn matrix(p: &mut SkiaPainter<'static>) -> [f32; 9] {
    p.__sa48_canvas_matrix_m9_for_test()
        .expect("test painter has a raster surface")
}

#[derive(Clone, Debug)]
enum Xform {
    Translate(f32, f32),
    Scale(f32, f32),
    Rotate(f32),
}

fn xform_strategy() -> impl Strategy<Value = Xform> {
    prop_oneof![
        (-200.0f32..200.0, -200.0f32..200.0).prop_map(|(dx, dy)| Xform::Translate(dx, dy)),
        // Keep scales away from 0 (a zero scale collapses the matrix and
        // is not invertible by a restore from a non-degenerate prior — we
        // test the well-posed regime; degenerate scale is a separate
        // concern handled by the degenerate-scale unit below).
        (0.1f32..5.0, 0.1f32..5.0).prop_map(|(sx, sy)| Xform::Scale(sx, sy)),
        (-6.2831855f32..6.2831855).prop_map(Xform::Rotate),
    ]
}

fn apply(p: &mut SkiaPainter<'static>, x: &Xform) {
    match x {
        Xform::Translate(dx, dy) => p.translate(*dx, *dy),
        Xform::Scale(sx, sy) => p.scale(*sx, *sy),
        Xform::Rotate(r) => p.rotate(*r),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `save(); <random transforms>; restore()` is a perfect round-trip:
    /// the device matrix after restore is BIT-equal to the matrix before
    /// save. Mutating `restore()` to a no-op, or `save()` to not snapshot
    /// the matrix, breaks this.
    #[test]
    fn prop_save_restore_undoes_arbitrary_transforms(
        xforms in prop::collection::vec(xform_strategy(), 0..10)
    ) {
        let mut p = make_painter();
        let before = matrix(&mut p);
        p.save();
        for x in &xforms {
            apply(&mut p, x);
        }
        p.restore();
        let after = matrix(&mut p);
        prop_assert_eq!(
            before, after,
            "save/restore must bit-exactly undo all transforms applied within"
        );
    }

    /// Nested save scopes each independently round-trip: an inner
    /// save/restore restores to the OUTER (already-transformed) matrix,
    /// and the outer save/restore restores to identity-baseline. Pins
    /// that the transform stack is a real LIFO stack, not a single slot.
    #[test]
    fn prop_nested_scopes_each_restore_to_their_own_baseline(
        outer in prop::collection::vec(xform_strategy(), 0..5),
        inner in prop::collection::vec(xform_strategy(), 0..5),
    ) {
        let mut p = make_painter();
        let root = matrix(&mut p);

        p.save();
        for x in &outer { apply(&mut p, x); }
        let outer_state = matrix(&mut p);

        p.save();
        for x in &inner { apply(&mut p, x); }
        p.restore();
        prop_assert_eq!(
            matrix(&mut p), outer_state,
            "inner restore must return to the outer (transformed) baseline"
        );

        p.restore();
        prop_assert_eq!(
            matrix(&mut p), root,
            "outer restore must return to the root baseline"
        );
    }
}

/// Non-vacuity: a translate WITHOUT a surrounding save genuinely moves
/// the matrix (the snapshots are not all-equal by construction). Proves
/// the reversibility properties above aren't trivially true because
/// transforms are no-ops.
#[test]
fn prop_transform_actually_changes_matrix() {
    let mut p = make_painter();
    let before = matrix(&mut p);
    p.translate(37.0, 11.0);
    let after = matrix(&mut p);
    assert_ne!(
        before, after,
        "translate must change the device matrix (non-vacuity guard)"
    );
}

/// `with_save` (the generic sized convenience helper) is observably a
/// save/restore pair: the matrix is unchanged across the call even
/// though the closure applied transforms. Pins the spec note at
/// `src/painter.rs:62-78` that `with_save` inlines save-then-f-then-
/// restore.
#[test]
fn prop_with_save_round_trips_the_matrix() {
    let mut p = make_painter();
    let before = matrix(&mut p);
    p.with_save(|inner| {
        inner.translate(100.0, -50.0);
        inner.scale(2.0, 3.0);
        inner.rotate(0.5);
    });
    let after = matrix(&mut p);
    assert_eq!(
        before, after,
        "with_save must save-then-f-then-restore: matrix unchanged across the call"
    );
}

/// Degenerate scale (0.0) inside a save scope is still cleanly reversed
/// by the restore — the prior (well-posed) matrix is recovered from the
/// snapshot, not recomputed by inverting the collapse. Robustness edge
/// case: collapsing the matrix mid-scope must not corrupt the restore.
#[test]
fn prop_degenerate_zero_scale_is_reversed_by_restore() {
    let mut p = make_painter();
    p.translate(10.0, 20.0); // a well-posed prior state
    let before = matrix(&mut p);
    p.save();
    p.scale(0.0, 0.0); // collapse — non-invertible by math
    p.restore();
    let after = matrix(&mut p);
    assert_eq!(
        before, after,
        "restore must recover the pre-collapse matrix from its snapshot, \
         even though a 0-scale is mathematically non-invertible"
    );
}
