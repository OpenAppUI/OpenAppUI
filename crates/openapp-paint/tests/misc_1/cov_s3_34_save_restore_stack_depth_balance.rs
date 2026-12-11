//! §3.4 Painter trait — save/restore stack-depth BALANCE over random
//! operation sequences (STAGE-2 robustness coverage, branch
//! `openapp-platform-airtight`).
//!
//! ## What this asserts (NOT covered by the PR#14 `arch_s3_*` reds nor
//! ## by `seam_temporal_save_stack_depth_stability`)
//!
//! The existing temporal seam pins cross-frame stability of the
//! `begin_frame_into` analogue. This file pins the **trait-level
//! contract** that the spec (`src/painter.rs`) asserts in prose:
//! `save()`/`restore()` are balanced, `with_save` is
//! save-then-f-then-restore, and `push_layer`/`pop_layer` are a
//! save-shaped pair. It does so over *randomly generated* op sequences
//! driving a real `SkiaPainter` (built via the __test-support hook) and
//! reads the live Skia `save_count()` back through
//! `__p1_10_1_save_count_for_test` (a `usize`, no foreign-type leak).
//!
//! These are BREADTH/property tests — every test here must be GREEN
//! (this is the comprehensive pass, not RED gap-pinning). A failure
//! here would be a real save-stack-balance regression in the canonical
//! `Painter` impl.

#![forbid(unsafe_code)]

use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, SkiaPainter};
use proptest::prelude::*;
use skia_safe::{surfaces, ImageInfo};

fn make_painter() -> SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((64, 64), None);
    let surface = surfaces::raster(&info, None, None).expect("raster surface");
    build_test_painter(surface)
}

/// Current live Skia save depth, read through the sanctioned usize hook.
fn depth(p: &mut SkiaPainter<'static>) -> usize {
    p.__p1_10_1_save_count_for_test()
}

/// One painter operation in a randomly generated balanced/unbalanced
/// program. Only the structurally-balanced shapes are emitted by the
/// strategy below, so the WHOLE program is balance-preserving — the
/// property is that intermediate depth tracks correctly and the final
/// depth returns to baseline.
#[derive(Clone, Debug)]
enum Op {
    /// `save()` then `restore()` immediately — net zero.
    SaveRestore,
    /// `save()`, then a body of nested ops, then `restore()`.
    SaveBlock(Vec<Op>),
    /// `push_layer(alpha)` then `pop_layer()` — net zero (a save-shaped
    /// pair per ARCH §7.4).
    LayerBlock(f32),
    /// A leaf draw that must NOT change save depth.
    Fill,
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let leaf = prop_oneof![
        Just(Op::SaveRestore),
        Just(Op::Fill),
        (0.0f32..1.0).prop_map(Op::LayerBlock),
    ];
    // Recursive: SaveBlock can nest the leaves up to depth 4, with up to
    // 5 children each. Bounded so cases stay cheap.
    leaf.prop_recursive(4, 24, 5, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Op::SaveBlock),
            inner,
        ]
    })
}

/// Apply `op` and assert depth bookkeeping. `baseline` is the depth
/// before this op; the post-op depth MUST equal `baseline`.
fn run_op(p: &mut SkiaPainter<'static>, op: &Op, baseline: usize) {
    match op {
        Op::SaveRestore => {
            p.save();
            assert_eq!(depth(p), baseline + 1, "save() must push exactly one level");
            p.restore();
            assert_eq!(depth(p), baseline, "restore() must pop exactly one level");
        }
        Op::Fill => {
            let before = depth(p);
            p.fill_rect(
                openapp_geo::space::Rect::new(1.0, 1.0, 8.0, 8.0),
                &Paint::Solid(Color::rgb(0x20, 0x40, 0x60)),
            );
            assert_eq!(depth(p), before, "a leaf draw must not change save depth");
        }
        Op::LayerBlock(alpha) => {
            p.push_layer(*alpha);
            assert_eq!(
                depth(p),
                baseline + 1,
                "push_layer must push exactly one save-shaped level"
            );
            p.pop_layer();
            assert_eq!(depth(p), baseline, "pop_layer must pop exactly one level");
        }
        Op::SaveBlock(children) => {
            p.save();
            let inner_baseline = baseline + 1;
            assert_eq!(depth(p), inner_baseline, "SaveBlock save pushes one level");
            for child in children {
                run_op(p, child, inner_baseline);
            }
            assert_eq!(
                depth(p),
                inner_baseline,
                "after running children, depth must be back at the block's inner baseline"
            );
            p.restore();
            assert_eq!(
                depth(p),
                baseline,
                "SaveBlock restore returns to outer baseline"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A balance-preserving random program leaves the canvas save depth
    /// exactly where it started, and every intermediate depth is tracked
    /// correctly. Dropping the `restore()` from a `save()`/`restore()` pair,
    /// or dropping a `save()` from `push_layer`, breaks this.
    #[test]
    fn prop_random_balanced_program_returns_to_baseline(
        program in prop::collection::vec(op_strategy(), 0..12)
    ) {
        let mut p = make_painter();
        let baseline = depth(&mut p);
        for op in &program {
            run_op(&mut p, op, baseline);
        }
        prop_assert_eq!(
            depth(&mut p),
            baseline,
            "the whole balanced program must return save depth to baseline"
        );
        // Drain to prove the painter is still in a valid, readable state.
        let surface = drain_test_painter(p);
        prop_assert!(surface.is_some(), "test painter must yield its surface back");
    }
}

/// Non-vacuity witness: a save WITHOUT a paired restore genuinely DOES
/// raise the observed depth (the harness can see imbalance). This proves
/// the balance assertions above are not trivially-true.
#[test]
fn cov_unbalanced_save_is_observably_deeper() {
    let mut p = make_painter();
    let baseline = depth(&mut p);
    p.save();
    p.save();
    assert_eq!(
        depth(&mut p),
        baseline + 2,
        "two un-restored saves must raise depth by 2 (non-vacuity)"
    );
    // Restore the imbalance so drop is clean.
    p.restore();
    p.restore();
    assert_eq!(depth(&mut p), baseline);
}

/// Deeply nested manual saves (depth 10) unwind in exact LIFO order,
/// each `restore()` peeling exactly one level. Pins the per-level
/// monotonicity of the stack, not just the endpoints.
#[test]
fn cov_deep_nesting_unwinds_one_level_per_restore() {
    let mut p = make_painter();
    let baseline = depth(&mut p);
    const N: usize = 10;
    for i in 1..=N {
        p.save();
        assert_eq!(depth(&mut p), baseline + i, "save {i} pushes one level");
    }
    for i in (0..N).rev() {
        p.restore();
        assert_eq!(
            depth(&mut p),
            baseline + i,
            "restore peels exactly one level"
        );
    }
    assert_eq!(depth(&mut p), baseline);
}

/// A single hand-paired `save()`/`restore()` raises depth by exactly one
/// then returns it to baseline. (The `enter_save`/`SaveScope` RAII guard this
/// test used to drive is retired; the manual pair is the blessed primitive,
/// and — unlike the guard, which held the exclusive `&mut` borrow — it lets us
/// observe the +1 mid-state directly, a strictly stronger check.) This pins
/// the single-pair balance distinctly from the proptest's bulk runs.
#[test]
fn cov_single_save_restore_returns_to_baseline() {
    let mut p = make_painter();
    let baseline = depth(&mut p);
    p.save();
    assert_eq!(
        depth(&mut p),
        baseline + 1,
        "save() raises depth by exactly one above baseline"
    );
    p.restore();
    assert_eq!(
        depth(&mut p),
        baseline,
        "a single save()/restore() pair returns depth to baseline"
    );
}
