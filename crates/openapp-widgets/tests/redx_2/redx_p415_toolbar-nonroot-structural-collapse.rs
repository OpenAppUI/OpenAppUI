//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ RED WITNESS — P4.15.21 Toolbar NON-ROOT structural-collapse-to-0×0. ║
//! ║ Phase 4.15 fix card P4.15.21 (own-size-only structural container     ║
//! ║ post-restamp re-solve collapse). RED at HEAD `4a0dcb2a`; GREEN after  ║
//! ║ T1 (`Toolbar::structural_placement` returns `own_size:`            ║
//! ║ `Some(own_solved_size)` — mirrors `DisclosureGroup`). DO NOT delete.  ║
//! ║ DO NOT `#[ignore]`. DO NOT relax the non-zero / sibling-not-starved   ║
//! ║ assertions to absorb the defect.                                     ║
//! ║ Registry: docs/build/phase4.15/INDEX.md (P4.15.21 ruling note).      ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # The defect this pins
//!
//! A `Toolbar`'s `taffy_style_contribution` returns an own-size-only
//! `StructuralContainer` with `children: Vec::new()` (the children solve
//! IN-FLOW on the first window-root solve, supplying the intrinsic-width
//! input the structural-placement pass reads). The post-solve
//! `structural_placement` pass then re-stamps EVERY child `position:`
//! `Absolute` (out-of-flow) and the window RE-SOLVES. At HEAD the toolbar's
//! `structural_placement` returns `own_size: None`, so the honoring path
//! (`shadow.rs::solve`) leaves the toolbar node's style `size` at the ADR
//! §(a) size-unpin `Auto` for a NON-ROOT container. With NO in-flow children
//! left (all Absolute) and the `StructuralContainer` Taffy-style arm carrying
//! no grow/stretch, the toolbar's OWN committed box collapses to `0×0` on the
//! re-solve — crushing the children that were placed relative to it.
//!
//! `DisclosureGroup` is IMMUNE because it pins `own_size: Some(definite)`
//! (its imperative `HEADER_HEIGHT + rendered_h`), so its node stays a definite
//! `Length` box through the re-solve.
//!
//! The existing `par_p415_structural_placement_substrate.rs` Toolbar legs all
//! mount the Toolbar AS THE ROOT — the root branch of the size-unpin rule pins
//! the root node to the VIEWPORT, masking the collapse. These witnesses mount
//! the Toolbar as a NON-ROOT child so the non-root `Auto` branch is exercised.
//!
//! # The two cells (band-aid-immune, AP#18)
//!
//! 1. `nonroot_toolbar_in_multichild_start_column_has_real_box` — the real
//!    showcase repro: `column().child(other).child(toolbar).child(other)`. The
//!    toolbar's resolved `WidgetBounds` must be non-zero w AND non-zero h, and
//!    its own children must be non-degenerate. (A frozen-collapse band-aid that
//!    only special-cased the root would still fail this.)
//!
//! 2. `toolbar_as_row_sibling_gets_definite_box_and_does_not_starve_siblings`
//!    — THE UNPROVEN CELL: `row().child(toolbar).child(rigid_sibling)`. After
//!    T1 the toolbar is a definite-`Length` LEAF in its parent's flex context
//!    (vs the prior `Auto`), so this witnesses BOTH (a) the toolbar gets a
//!    non-zero definite box, and (b) the rigid sibling is NOT starved by the
//!    definite-Length-vs-Auto flex-context change.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/redx_p415_toolbar-nonroot-structural-collapse/)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::{on_main, test_box};
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::{column, row, spacer_of, CollapsePriority, Toolbar};

/// Whole-px structural arithmetic; 0.5px absorbs fractional taffy rounding.
/// The defect signal here is a WHOLE collapse to 0 (≥ 30px away), not a
/// rounding nudge.
const TOLERANCE_PX: f32 = 0.5;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

fn committed(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .expect("committed bounds present for the witnessed node")
}

/// Direct children of `parent` in `Widget::children` declaration order.
fn child_ids(rt: &Runtime, parent: WidgetId) -> Vec<WidgetId> {
    let mut buf = Vec::new();
    if let Some(w) = rt.arena().get(parent) {
        w.children(&mut buf);
    }
    buf
}

// ════════════════════════════════════════════════════════════════════════
// CELL 1 — non-root Toolbar inside a MULTI-CHILD Start column (the real
// showcase repro). The toolbar's OWN committed box must be non-zero in BOTH
// axes, and its children must be non-degenerate.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn nonroot_toolbar_in_multichild_start_column_has_real_box() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A column with THREE in-flow children; the MIDDLE one is the
            // toolbar. Top + bottom are rigid 40px-tall boxes so the toolbar
            // is genuinely non-root and laid out in-flow alongside siblings.
            let mut tb = Toolbar::new().collapse_priority(CollapsePriority::RightToLeft);
            let mut rt = make_runtime(0x14A1_2100);
            for _ in 0..3 {
                // Three 60px children, generous viewport — all fit (no overflow).
                tb = rt.scope_run(|| tb.child(test_box(60.0, 32.0)));
            }
            let col = rt.scope_run(|| {
                column()
                    .child(test_box(120.0, 40.0))
                    .child(tb)
                    .child(test_box(120.0, 40.0))
            });

            let vp = Size {
                width: 600.0,
                height: 400.0,
            };
            let (root, _h) = rt.insert_dyn_scoped(Box::new(col));
            rt.set_root(root);
            rt.layout(vp);

            // The toolbar is the column's MIDDLE child.
            let col_kids = child_ids(&rt, root);
            assert_eq!(
                col_kids.len(),
                3,
                "premise: the column must have its 3 declared children"
            );
            let toolbar_id = col_kids[1];

            // (1) THE COLLAPSE — the toolbar's OWN committed box.
            let tb_box = committed(&rt, toolbar_id);
            assert!(
                tb_box.size.width > TOLERANCE_PX,
                "non-root Toolbar committed a COLLAPSED width {:?} — the \
                 own-size-only StructuralContainer's Auto box collapsed to 0 \
                 after the post-restamp re-solve (the children are all Absolute \
                 / out-of-flow, so nothing keeps the Auto width open). T1 \
                 (own_size: Some(own_solved_size)) pins it. tb_box={tb_box:?}",
                tb_box,
            );
            assert!(
                tb_box.size.height > TOLERANCE_PX,
                "non-root Toolbar committed a COLLAPSED height {:?} — same \
                 collapse on the cross axis. tb_box={tb_box:?}",
                tb_box,
            );

            // (2) The toolbar's CHILDREN must be non-degenerate (the collapse
            //     crushes them; a real box keeps them real).
            // `toolbar_declared_children` excludes the resident overflow
            // trigger; every declared item and its box assertions stay.
            let tb_kids = common::toolbar_declared_children(&rt.arena(), toolbar_id);
            assert_eq!(
                tb_kids.len(),
                3,
                "premise: the toolbar must carry its 3 declared children"
            );
            for (i, &cid) in tb_kids.iter().enumerate() {
                let r = committed(&rt, cid);
                assert!(
                    r.size.width > TOLERANCE_PX && r.size.height > TOLERANCE_PX,
                    "toolbar child #{i} committed a DEGENERATE rect {r:?} — \
                     crushed by the collapsed toolbar box. After T1 each fitting \
                     child keeps a real placement.",
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// CELL 2 — Toolbar as a Row SIBLING alongside a rigid flex child (THE
// UNPROVEN CELL). T1 makes the toolbar a definite-`Length` leaf in its
// parent's flex context; this witnesses BOTH that the toolbar gets a non-zero
// definite box AND that the rigid sibling is NOT starved by the
// definite-Length-vs-Auto flex-context change.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn toolbar_as_row_sibling_gets_definite_box_and_does_not_starve_siblings() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A row: [ toolbar(2×60px children) , rigid 100×40 sibling ].
            // `spacer_of(100.0)` is a RIGID flex child — Length(100,100),
            // flex_grow 0 + flex_shrink 0 — so its width is a fixed contract
            // (100px) the witness can assert is NOT starved regardless of the
            // toolbar's box.
            let mut tb = Toolbar::new().collapse_priority(CollapsePriority::RightToLeft);
            let mut rt = make_runtime(0x14A1_2110);
            for _ in 0..2 {
                tb = rt.scope_run(|| tb.child(test_box(60.0, 32.0)));
            }
            let sibling_w = 100.0_f32;
            let r = rt.scope_run(|| row().child(tb).child(spacer_of(sibling_w)));

            let vp = Size {
                width: 600.0,
                height: 80.0,
            };
            let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
            rt.set_root(root);
            rt.layout(vp);

            let row_kids = child_ids(&rt, root);
            assert_eq!(
                row_kids.len(),
                2,
                "premise: the row must have its 2 declared children"
            );
            let toolbar_id = row_kids[0];
            let sibling_id = row_kids[1];

            // (1) The toolbar gets a non-zero definite box.
            let tb_box = committed(&rt, toolbar_id);
            assert!(
                tb_box.size.width > TOLERANCE_PX && tb_box.size.height > TOLERANCE_PX,
                "Toolbar-as-Row-sibling committed a COLLAPSED box {tb_box:?} — \
                 the own-size-only StructuralContainer collapsed to 0 in the \
                 Row's flex context. T1 (own_size: Some) makes it a definite \
                 Length leaf.",
            );

            // The toolbar's own children stay real.
            // `toolbar_declared_children` excludes the resident overflow
            // trigger; every declared item and its box assertions stay.
            let tb_kids = common::toolbar_declared_children(&rt.arena(), toolbar_id);
            assert_eq!(tb_kids.len(), 2, "premise: toolbar carries 2 children");
            for (i, &cid) in tb_kids.iter().enumerate() {
                let cr = committed(&rt, cid);
                assert!(
                    cr.size.width > TOLERANCE_PX && cr.size.height > TOLERANCE_PX,
                    "toolbar child #{i} committed a DEGENERATE rect {cr:?} — \
                     crushed by the collapsed toolbar box.",
                );
            }

            // (2) The rigid sibling is NOT starved — it keeps its full 100px
            //     definite width. This is the definite-Length-vs-Auto
            //     flex-context change witnessed: making the toolbar a definite
            //     Length leaf must NOT steal the sibling's space.
            let sib_box = committed(&rt, sibling_id);
            assert!(
                (sib_box.size.width - sibling_w).abs() <= TOLERANCE_PX,
                "Row sibling committed width {} (expected the rigid {sibling_w}) — \
                 the toolbar's box must not starve its flex siblings. sib_box={sib_box:?}",
                sib_box.size.width,
            );
            assert!(
                sib_box.size.height > TOLERANCE_PX,
                "Row sibling committed a degenerate height {sib_box:?}",
            );
        });
    });
}
