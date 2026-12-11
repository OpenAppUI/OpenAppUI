//! **P4.13 coverage probe — a leaf nested THREE flex levels deep
//! (Column > Row > Column > leaf) lands at the ABSOLUTE coordinate that
//! equals the accumulated sum of every ancestor's local origin offset
//! (local→absolute correctness across ≥3 recursion levels), under a
//! generous viewport with NO shrink pressure (positive-path /
//! correctness; expected GREEN if the feature works).**
//!
//! # Seam
//!
//! `crates/openapp-widget/src/runtime.rs` ~:7828
//! (`layout_subtree_children`):
//! `child_origin = origin + local_rect.origin`, recursed via
//! `layout_subtree_at_known_rect`. Each nesting level adds its own
//! local Taffy `location` to the running absolute origin. The per-level
//! flex placement is computed in `column.rs` (`Column::__lay_out_children`,
//! ~:421) and `row.rs` (`Row::__lay_out_children`, ~:295). Driven through
//! the production `Runtime::layout(viewport)` entry point (runtime.rs
//! ~:5357) with the production tight root viewport. Geometry is read back
//! via the CORRECT accessor `Runtime::bounds_for_test_support()`
//! (runtime.rs ~:6350) — the real `WidgetBounds` sidecar keyed by
//! canonical arena ids, NOT the corrupted `bounds_snapshot_for_test()`
//! which enumerates synthetic keys and misses real flex-child bounds
//! (DEFECT E).
//!
//! # Fixture (every level contributes a NONZERO offset)
//!
//! ```text
//! Column(gap = GAP_C, align Start)               // outer, main axis = y
//! ├─ test_box(_, SIB_C_H)  <- preceding sibling: pushes the Row DOWN by
//! │                           SIB_C_H (its height) + GAP_C
//! └─ Row(gap = GAP_R, align Start)               // main axis = x
//!    ├─ test_box(SIB_R_W, _) <- preceding sibling: pushes the inner Column
//!    │                          RIGHT by SIB_R_W (its width) + GAP_R
//!    └─ Column(align Start)                       // inner, main axis = y
//!       ├─ test_box(_, SIB_I_H) <- preceding sibling: pushes the leaf DOWN
//!       │                          by SIB_I_H (its height)
//!       └─ test_box(LEAF_W, LEAF_H) <- the DEEP LEAF under test
//! ```
//!
//! The leaves are `common::test_box(w, h)` — a `TestBox` whose
//! `type_name()` is `"TestBox"` (NOT `"Spacer"`), so it bypasses the
//! flex-helper Spacer-grow seam (`flex_helper::constrain_child_for_flex`
//! emits `flex_grow: 1.0` + a `(0,0)..parent_max` constraint ONLY for
//! `type_name() == "Spacer"`; everything else gets a TIGHT
//! `min == max == intrinsic`, `flex_grow: 0.0`). Under a viewport WIDE +
//! TALL enough for the whole tree to fit with slack to spare, Taffy
//! applies ZERO shrink pressure and every `TestBox` resolves to exactly
//! its pinned `(w, h)`. All containers default to `AlignItems::Start`, so
//! each child's CROSS-axis local origin is 0 — only the MAIN-axis stack
//! (preceding sibling + gap) contributes a nonzero offset at each level.
//!
//! Hand-computed accumulated absolute origin of the deep leaf, walking
//! the seam `child_origin = origin + local_rect.origin` down the chain:
//!
//! - **x** = outer-Col local x (0, root) + Row local x in outer-Col
//!   (0, Start cross-axis) + inner-Col local x in Row
//!   (`SIB_R_W + GAP_R`, main-axis stack past the Row's first sibling)
//!   + leaf local x in inner-Col (0, Start cross-axis)
//!   = **`SIB_R_W + GAP_R`**.
//! - **y** = Row local y in outer-Col (`SIB_C_H + GAP_C`, main-axis stack
//!   past the outer Column's first sibling) + inner-Col local y in Row
//!   (0, Start cross-axis) + leaf local y in inner-Col
//!   (`SIB_I_H`, main-axis stack past the inner Column's first sibling)
//!   = **`SIB_C_H + GAP_C + SIB_I_H`**.
//!
//! With the constants below: leaf.origin == (`58`, `67`). The two
//! coordinates are DISTINCT (58 ≠ 67) and DRAW FROM DIFFERENT LEVELS, so
//! a coincidental match cannot satisfy both. (Geometry confirmed against
//! the production `Runtime::layout` + `bounds_for_test_support` walk while
//! authoring — every intermediate frame lands on the predicted offset.)
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//!   1. `leaf.origin.x > 0` AND `leaf.origin.y > 0` — the leaf is NOT
//!      stacked at the root origin `(0, 0)` and NOT left at a single
//!      ancestor's frame. The qualitative "the offset accumulated, it did
//!      not collapse" guard (DEFECT-D / origin-stacking shape).
//!   2. `leaf.origin.x` within EPS of `SIB_R_W + GAP_R` AND
//!      `leaf.origin.y` within EPS of `SIB_C_H + GAP_C + SIB_I_H` — the
//!      EXACT hand-computed accumulation. The load-bearing assertion: it
//!      pins that EVERY level's local offset was added (drop any one term
//!      and the coordinate is wrong by that term's magnitude, all ≥ 12 px,
//!      far above EPS), AND that no level's offset was double-counted or
//!      leaked onto the wrong axis.
//!   3. `leaf.size` within EPS of `(LEAF_W, LEAF_H)` — the deep leaf was
//!      actually resolved to its pinned intrinsic (no crush), so the
//!      origin assertion is about a real placed rect, not a degenerate
//!      zero-area phantom.
//!
//! All observables are measured `Rect` geometry pulled from the runtime's
//! real bounds sidecar after a full production `layout` walk — NOT a
//! return value, a trace, or a source grep.
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): leaf.origin == (`SIB_R_W + GAP_R`,
//!   `SIB_C_H + GAP_C + SIB_I_H`) = (58, 67). This probe is GREEN when the
//!   recursive local→absolute accumulation works across ≥3 levels.
//! - If the accumulation drops a level (leaf lands at a shallower
//!   ancestor's coordinate, e.g. (0,0) or only one term), double-counts,
//!   or leaks the x stack onto y (or vice-versa), this probe FAILS RED —
//!   a NEW bug beyond the known set. The RED would be honest and is NOT
//!   to be weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `column_row_layout.rs` proptest covers at most ONE flex container at
//!   the `compute_with_child_rects_for_test` helper level (no Runtime, no
//!   recursion, no bounds sidecar) and never descends through a nested
//!   container to a leaf.
//! - Probe T4 (`probe_p413_text_flex_rect_heights.rs`) is a SINGLE-level
//!   Column; the container-padding probe is a SINGLE-level Container; the
//!   row-gap probe (`probe_p413_cov_layout_row_gap_exact_stride_runtime`)
//!   is a SINGLE-level Row stride; the row-align-center /
//!   align-items-end / justify-center coverage probes are all
//!   SINGLE-level.
//! - No existing test accumulates ≥3 levels of local→absolute offset
//!   down to the deepest leaf through the production Runtime and asserts
//!   the exact summed coordinate.
//!
//! This probe is the FIRST to pin the recursive
//! `child_origin = origin + local_rect.origin` accumulation across THREE
//! nested flex levels down to the deep leaf via `Runtime::layout` +
//! `bounds_for_test_support`.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=a-leaf-nested-three-
//! flex-levels-deep-Column>Row>Column>leaf-with-a-preceding-rigid-sibling-
//! at-every-level-must-land-at-the-absolute-origin-equal-to-the-summed-
//! local-offsets-of-its-whole-ancestor-chain-through-the-production-
//! Runtime-rects-out-recursion; P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{column, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Outer Column gap (logical px) — separates the outer sibling from the
/// Row on the outer Column's main (y) axis.
const GAP_C: f32 = 12.0;
/// Preceding sibling HEIGHT in the OUTER Column. Pushes the Row down by
/// `SIB_C_H + GAP_C`. (Its width is irrelevant to the main-axis stack.)
const SIB_C_H: f32 = 30.0;

/// Row gap (logical px) — separates the Row sibling from the inner Column
/// on the Row's main (x) axis.
const GAP_R: f32 = 18.0;
/// Preceding sibling WIDTH in the ROW. Pushes the inner Column right by
/// `SIB_R_W + GAP_R`. (Its height is irrelevant to the main-axis stack.)
const SIB_R_W: f32 = 40.0;

/// Preceding sibling HEIGHT in the INNER Column. Pushes the deep leaf
/// down by `SIB_I_H` (the inner Column has gap 0).
const SIB_I_H: f32 = 25.0;

/// The deep leaf's pinned intrinsic width / height (logical px).
const LEAF_W: f32 = 22.0;
const LEAF_H: f32 = 22.0;

/// Cross-axis sizes of the sibling boxes that do NOT drive a stack — set
/// to a small constant so the rigid boxes are non-degenerate but never
/// the widest/tallest child (they must not become the cross-axis
/// max and perturb the layout under test). Equal to the leaf width.
const SIB_CROSS: f32 = 22.0;

/// Hand-computed expected absolute x of the deep leaf:
/// `SIB_R_W + GAP_R` = 58.0 (only the Row level contributes an x stack;
/// every other level is Start cross-axis → 0).
const EXPECT_X: f32 = SIB_R_W + GAP_R; // 58.0
/// Hand-computed expected absolute y of the deep leaf:
/// `SIB_C_H + GAP_C + SIB_I_H` = 67.0 (outer Column stack to the Row +
/// inner Column stack to the leaf).
const EXPECT_Y: f32 = SIB_C_H + GAP_C + SIB_I_H; // 67.0

/// Generous viewport — far larger than the laid-out tree so Taffy has
/// slack to spare on BOTH axes and applies ZERO shrink pressure. The
/// tree's total extent is well under 200 px in each dimension; 1200×800
/// guarantees no crush, so the accumulated offsets are pure placement,
/// not shrink artifacts.
const VIEWPORT: Size = Size {
    width: 1200.0,
    height: 800.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the layout chain is not user-observable. Far smaller
/// than the smallest defect signal a dropped-level accumulation would
/// produce: the smallest single offset term is `GAP_C` = 12 px, so an
/// EPS-sized drift can never flip the verdict.
const EPS: f32 = 0.75;

/// Mint a per-test `Runtime`. Mirrors the row-gap / T4 `make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pull a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the recursive rects-out path failed to reach
/// the leaf), surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov deep-nest — widget '{label}' (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The recursive flex rects-out path \
                 (runtime.rs::layout_subtree_children -> \
                 layout_subtree_at_known_rect) did not reach this widget.",
                id_raw = id.raw().get(),
            )
        })
}

/// Return the child ids of `parent` in declaration order via the
/// canonical `Widget::children` walk.
fn children_of(arena: &WidgetArena, parent: WidgetId) -> Vec<WidgetId> {
    let mut buf: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(parent) {
        w.children(&mut buf);
    }
    buf
}

/// Locate the deep leaf id by walking the KNOWN tree shape structurally
/// (outer Column → its 2nd child the Row → the Row's 2nd child the inner
/// Column → the inner Column's 2nd child the leaf). Asserts each level has
/// exactly 2 children (sibling + container/leaf) so a tree-shape
/// regression is reported plainly rather than silently grabbing the wrong
/// node.
fn descend_to_leaf(arena: &WidgetArena, root_col: WidgetId) -> WidgetId {
    let outer_children = children_of(arena, root_col);
    assert_eq!(
        outer_children.len(),
        2,
        "P4.13 cov deep-nest — outer Column must have exactly 2 children \
         (sibling + Row); got {n}: {outer_children:?}",
        n = outer_children.len(),
    );
    let row_id = outer_children[1];

    let row_children = children_of(arena, row_id);
    assert_eq!(
        row_children.len(),
        2,
        "P4.13 cov deep-nest — Row must have exactly 2 children \
         (sibling + inner Column); got {n}: {row_children:?}",
        n = row_children.len(),
    );
    let inner_col_id = row_children[1];

    let inner_children = children_of(arena, inner_col_id);
    assert_eq!(
        inner_children.len(),
        2,
        "P4.13 cov deep-nest — inner Column must have exactly 2 children \
         (sibling + leaf); got {n}: {inner_children:?}",
        n = inner_children.len(),
    );
    inner_children[1]
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=a-leaf-nested-three-flex-levels-deep-Column>Row>Column>leaf-with-a-preceding-rigid-sibling-at-every-level-must-land-at-the-absolute-origin-equal-to-the-summed-local-offsets-of-its-whole-ancestor-chain-through-the-production-Runtime-rects-out-recursion
#[test]
fn deep_three_level_nest_leaf_absolute_origin_accumulates_ancestor_offsets() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build Column(gap=GAP_C){ box, Row(gap=GAP_R){ box,
            //    Column{ box, LEAF } } } with a rigid preceding sibling
            //    at EVERY level so each level contributes a nonzero
            //    main-axis offset. All containers default to
            //    AlignItems::Start → cross-axis local origins are 0 and
            //    only the main-axis stack counts. `test_box` is NOT a
            //    Spacer, so each box resolves to its exact pinned (w, h)
            //    under the generous viewport (no grow, no crush).
            let mut runtime = make_runtime(0x0413_DEE5);
            let inner_column = runtime.scope_run(|| {
                column()
                    // preceding sibling: height SIB_I_H drives the leaf's
                    // local y inside the inner Column.
                    .child(test_box(SIB_CROSS, SIB_I_H))
                    // the deep leaf under test.
                    .child(test_box(LEAF_W, LEAF_H))
            });

            let inner_row = runtime.scope_run(|| {
                row()
                    .gap(GAP_R)
                    // preceding sibling: width SIB_R_W drives the inner
                    // Column's local x inside the Row.
                    .child(test_box(SIB_R_W, SIB_CROSS))
                    .child(inner_column)
            });

            let outer_column = runtime.scope_run(|| {
                column()
                    .gap(GAP_C)
                    // preceding sibling: height SIB_C_H drives the Row's
                    // local y inside the outer Column.
                    .child(test_box(SIB_CROSS, SIB_C_H))
                    .child(inner_row)
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(outer_column));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport -> recursive
            // Column/Row __lay_out_children -> child_origin accumulation
            // -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Locate the deep leaf by walking the known tree shape.
            let leaf_id = descend_to_leaf(&runtime.arena(), root_id);
            let leaf = bounds_of(&runtime, leaf_id, "deep leaf");

            // ── OBSERVABLE 3 (precondition) — the leaf was resolved to
            //    its pinned intrinsic (no crush). Checked first so the
            //    origin assertion is known to be about a real placed
            //    rect, not a degenerate zero-area phantom.
            assert!(
                (leaf.size.width - LEAF_W).abs() <= EPS && (leaf.size.height - LEAF_H).abs() <= EPS,
                "P4.13 cov deep-nest — deep leaf must resolve to its pinned \
                 intrinsic ({LEAF_W}, {LEAF_H}) under the generous viewport (no \
                 crush); got {size:?}. Full rect = {leaf:?}.",
                size = leaf.size,
            );

            // ── OBSERVABLE 1 — the leaf is NOT stacked at the root
            //    origin and NOT left at a single ancestor frame; the
            //    offset accumulated on BOTH axes.
            assert!(
                leaf.origin.x > EPS && leaf.origin.y > EPS,
                "P4.13 cov deep-nest — deep leaf origin must be strictly past \
                 the root origin on BOTH axes (the ancestor offsets \
                 accumulated, they did not collapse to (0,0) / a shallower \
                 ancestor's frame); got origin = {origin:?}. Full rect = {leaf:?}.",
                origin = leaf.origin,
            );

            // ── OBSERVABLE 2 (LOAD-BEARING) — the leaf landed at the
            //    EXACT hand-computed accumulation of every ancestor's
            //    local offset. x draws only from the Row level
            //    (SIB_R_W + GAP_R); y draws from the outer + inner Column
            //    levels (SIB_C_H + GAP_C + SIB_I_H). Dropping ANY level's
            //    term, double-counting one, or leaking the x stack onto y
            //    moves the coordinate by ≥ 12 px (>> EPS) and trips this.
            assert!(
                (leaf.origin.x - EXPECT_X).abs() <= EPS,
                "P4.13 cov deep-nest — deep leaf absolute origin.x WRONG.\n\
                 \n\
                   expected x : {EXPECT_X} px  (= SIB_R_W + GAP_R = {SIB_R_W} + {GAP_R}; \
                   the inner Column is the Row's 2nd child, past the {SIB_R_W}-wide \
                   sibling + {GAP_R} gap; every other level is Start cross-axis → 0)\n\
                   measured x : {got} px\n\
                   leaf rect  : {leaf:?}\n\
                   viewport   : {VIEWPORT:?}\n\
                 \n\
                 The recursive child_origin = origin + local_rect.origin walk \
                 (runtime.rs::layout_subtree_children) must accumulate the Row \
                 level's main-axis offset down to the deep leaf. A measured x of \
                 0 means the Row offset was dropped; a different value means a \
                 level was double-counted or the cross/main axis leaked.",
                got = leaf.origin.x,
            );
            assert!(
                (leaf.origin.y - EXPECT_Y).abs() <= EPS,
                "P4.13 cov deep-nest — deep leaf absolute origin.y WRONG.\n\
                 \n\
                   expected y : {EXPECT_Y} px  (= SIB_C_H + GAP_C + SIB_I_H = {SIB_C_H} + \
                   {GAP_C} + {SIB_I_H}; the Row is the outer Column's 2nd child, past \
                   the {SIB_C_H}-tall sibling + {GAP_C} gap, THEN the leaf is the \
                   inner Column's 2nd child, past the {SIB_I_H}-tall sibling)\n\
                   measured y : {got} px\n\
                   leaf rect  : {leaf:?}\n\
                   viewport   : {VIEWPORT:?}\n\
                 \n\
                 The recursive child_origin accumulation must ADD both the outer \
                 Column stack (to the Row) AND the inner Column stack (to the \
                 leaf). A measured y missing {SIB_I_H} means the inner Column \
                 level was not descended into / accumulated; a y of 0 means the \
                 whole chain collapsed to the root.",
                got = leaf.origin.y,
            );
        });
    });
}
