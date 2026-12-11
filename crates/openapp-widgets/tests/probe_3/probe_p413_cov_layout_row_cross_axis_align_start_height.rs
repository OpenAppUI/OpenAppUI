//! **P4.13 coverage probe — Row cross-axis (vertical) `AlignItems::Start`
//! parity for the Column-T4 main-axis non-crush (POSITIVE-PATH / GREEN
//! if correct).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/row.rs` (`Row`, default
//! `align: AlignItems::Start`, ~:81) → `flex_helper.rs`
//! `lay_out_flex_with_rects_runtime` (~:563) cross-axis placement +
//! `constrain_child_for_flex` (~:395) which, for any NON-`Stretch` align
//! mode, pins each child's cross-axis size to its INTRINSIC size
//! (`min == max == intrinsic`, ~:444-449). Driven through the
//! PRODUCTION `Runtime::layout(viewport)` with the tight root viewport
//! (`BoxConstraints { min == max == viewport }`,
//! `crates/openapp-widget/src/runtime.rs` ~:5357). Per-child bounds are
//! read via the CORRECT accessor `Runtime::bounds_for_test_support()`
//! (NOT the corrupted `bounds_snapshot_for_test()`, DEFECT E).
//!
//! # What this is the analog of
//!
//! T4 (`probe_p413_text_flex_rect_heights.rs`) pins the COLUMN MAIN-axis
//! (vertical) non-crush of Text leaves. This probe pins the ROW
//! CROSS-axis (also vertical, but now the cross axis): a Row of children
//! of DIFFERING heights under the explicit `AlignItems::Start` opt-out
//! (post-S3 the bare-`row()` default is Stretch — sizing-ssot-32) must
//!   (a) TOP-align every child (`origin.y == 0`), and
//!   (b) PRESERVE each child's own intrinsic height (the tall child stays
//!       tall, the short child stays short — no cross-axis crush AND no
//!       cross-axis stretch).
//!
//! # Existing coverage this does NOT duplicate (DEDUP)
//!
//! * `column_row_layout::row_align_items_center_centers_short_children`
//!   asserts Row CENTER cross-axis POSITION only, at the HELPER level
//!   (`common::lay_out_row`), and reads only `origin.y` of the short
//!   child — it never asserts Start, never asserts height preservation,
//!   and never drives the production `Runtime`.
//! * T4 (`probe_p413_text_flex_rect_heights.rs`) is COLUMN MAIN-axis,
//!   not Row cross-axis.
//! * `column_row_layout::column_align_items_stretch_fills_cross_axis`
//!   asserts the STRETCH branch (cross-axis size == container), the
//!   opposite of the Start no-stretch contract pinned here.
//!
//! No prior test pins Row `AlignItems::Start` cross-axis HEIGHT +
//! POSITION at the production Runtime + `bounds_for_test_support` level.
//!
//! # What this probe asserts (meaningful, band-aid-immune)
//!
//! Lay out a Row of two leaves of DISTINCT fixed heights (`50×80` and
//! `50×30`) at a viewport tall AND wide enough that neither axis is
//! squeezed, then for each leaf read its bounds rect and assert:
//!
//!   1. `origin.y` within EPS of `0` (TOP-aligned under Start), AND
//!   2. each rect's `height` within EPS of its own intrinsic height
//!      (`80` for the tall leaf, `30` for the short leaf — no crush,
//!      no stretch), AND
//!   3. the two heights are STILL distinct by ~the original delta
//!      (`tall - short`), so a regression that stretched BOTH to the
//!      row's cross-axis extent (both → 80) or crushed BOTH toward 0
//!      fails — the assertion is not vacuously satisfiable by any single
//!      uniform height.
//!
//! All three observables are measured Rect geometry pulled from the
//! runtime's real bounds sidecar — NOT a return value, trace, or source
//! grep.
//!
//! # EXPECTED outcome
//!
//! GREEN — this is the POSITIVE path. Row cross-axis Start is the
//! widget default and the non-`Stretch` branch of `constrain_child_for_flex`
//! reports each child's intrinsic size on the cross axis, so the tall and
//! short leaves should both top-align and keep their own heights. If this
//! goes RED it has surfaced a NEW cross-axis Start defect beyond the known
//! set (record it; do NOT fix, weaken, or `#[ignore]`).
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=row-of-two-leaves-of-
//! differing-heights-under-AlignItems-Start-must-top-align-(origin.y==0)-
//! and-preserve-each-leaf-cross-axis-height (no crush, no stretch);
//! P4.13 POSITIVE-PATH parity carrier for the Column-T4 main-axis
//! non-crush, through the production Runtime`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::row;

use common::{on_main, test_box};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// Tall leaf height (logical px). Distinct from [`SHORT_H`] so a
/// uniform-height regression (stretch-both / crush-both) is detectable.
const TALL_H: f32 = 80.0;
/// Short leaf height (logical px).
const SHORT_H: f32 = 30.0;
/// Both leaves share this width — the Row MAIN axis is width; two of
/// these plus the gap fit comfortably in the wide viewport, so there is
/// NO main-axis shrink to confound the cross-axis (height) assertions.
const LEAF_W: f32 = 50.0;
/// Horizontal gap between Row children (logical px).
const GAP: f32 = 8.0;

/// Tolerance for floating-point Rect comparisons (logical px). Taffy
/// rounds to whole pixels by default; sub-pixel drift from the layout
/// chain is not user-observable. Far smaller than both the position
/// signal (correct origin.y == 0) and the height-delta signal
/// (`TALL_H - SHORT_H == 50` px).
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope). Mirrors T4
/// (`probe_p413_text_flex_rect_heights.rs::make_runtime`).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order). Mirrors T4.
fn collect_descendants_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(arena, child_id, out);
    }
}

/// Find every `TestBox` leaf id in declaration order (the Row's two
/// children). `TestBox::type_name()` returns `"TestBox"`
/// (`common::mod::TestBox`).
fn find_testbox_ids_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "TestBox")
                .unwrap_or(false)
        })
        .collect()
}

/// Read a leaf's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). Panics with a clear diagnostic
/// if missing (a missing entry is a precondition failure, not the
/// cross-axis observable this probe witnesses).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov Row-Start — leaf `{label}` (id {id_raw}) has NO \
                 entry in the WidgetBounds sidecar after \
                 Runtime::layout({viewport:?}). The Row flex rects-out path \
                 did not reach this widget — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + \
                 row.rs::Row::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=row-of-two-leaves-of-differing-heights-under-AlignItems-Start-must-top-align-(origin.y==0)-and-preserve-each-leaf-cross-axis-height (no crush, no stretch)
#[test]
fn row_align_items_start_top_aligns_and_preserves_each_child_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── A Row with the EXPLICIT AlignItems::Start opt-out (post-S3
            //    the bare-`row()` default is now Stretch — sizing-ssot-32) of
            //    two leaves of DISTINCT fixed heights. The Row main axis
            //    is WIDTH; cross axis is HEIGHT. Under Start every child
            //    sits at the cross-axis origin (top, y == 0) and keeps
            //    its own intrinsic height (non-`Stretch` branch of
            //    constrain_child_for_flex pins min==max==intrinsic on the
            //    cross axis).
            let mut runtime = make_runtime(0x0413_C0A5);
            let tree = runtime.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .gap(GAP)
                    .child(test_box(LEAF_W, TALL_H))
                    .child(test_box(LEAF_W, SHORT_H))
            });

            // ── Viewport tall AND wide enough that NEITHER axis is
            //    squeezed: height (300) far exceeds the tallest child
            //    (80) so the cross axis has slack to reveal Start vs
            //    Center vs End; width (600) far exceeds 2×LEAF_W + GAP so
            //    the main axis never shrinks. Any height collapse or
            //    top-misalignment is therefore attributable to the
            //    cross-axis placement under test, not to a squeezed
            //    viewport.
            let viewport = Size {
                width: 600.0,
                height: 300.0,
            };

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(tree));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let leaf_ids = find_testbox_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                leaf_ids.len(),
                2,
                "P4.13 cov Row-Start — Row must enumerate exactly 2 TestBox \
                 leaves under Runtime::layout({viewport:?}); found {found}.",
                found = leaf_ids.len(),
            );

            let tall = bounds_of(&runtime, leaf_ids[0], "tall(50x80)", viewport);
            let short = bounds_of(&runtime, leaf_ids[1], "short(50x30)", viewport);

            // ── OBSERVABLE 1 — TOP-aligned under Start: both children's
            //    cross-axis origin (y) is 0. A Center/End regression
            //    (or a stretch that re-anchored the box) shifts y off 0.
            for (label, rect) in [("tall(50x80)", tall), ("short(50x30)", short)] {
                assert!(
                    rect.origin.y.abs() <= EPS,
                    "P4.13 cov Row-Start — cross-axis Start TOP-alignment FAILED.\n\
                     \n\
                     Leaf {label:?} did NOT top-align: origin.y={got} (expected ~0).\n\
                       resolved rect : {rect:?}\n\
                       viewport      : {viewport:?}\n\
                     \n\
                     Under the explicit AlignItems::Start opt-out, every Row child's \
                     cross-axis (vertical) origin must be 0 — see \
                     flex_helper.rs cross-axis placement in \
                     lay_out_flex_with_rects_runtime. A non-zero origin.y is a \
                     NEW cross-axis Start defect (record RED; do NOT fix).",
                    got = rect.origin.y,
                );
            }

            // ── OBSERVABLE 2 — each child PRESERVES its own intrinsic
            //    height (no cross-axis crush AND no cross-axis stretch).
            //    The non-`Stretch` branch of constrain_child_for_flex
            //    reports the child's intrinsic size on the cross axis.
            assert!(
                (tall.size.height - TALL_H).abs() <= EPS,
                "P4.13 cov Row-Start — tall leaf cross-axis height NOT preserved.\n\
                 \n\
                   resolved height : {got} px\n\
                   intrinsic height: {TALL_H} px\n\
                   resolved rect   : {tall:?}\n\
                   viewport        : {viewport:?}\n\
                 \n\
                 Under AlignItems::Start the tall leaf must keep its own \
                 height ({TALL_H} px) — neither crushed toward 0 nor stretched \
                 to the row cross-axis extent. A divergence is a NEW cross-axis \
                 Start defect (record RED; do NOT fix).",
                got = tall.size.height,
            );
            assert!(
                (short.size.height - SHORT_H).abs() <= EPS,
                "P4.13 cov Row-Start — short leaf cross-axis height NOT preserved.\n\
                 \n\
                   resolved height : {got} px\n\
                   intrinsic height: {SHORT_H} px\n\
                   resolved rect   : {short:?}\n\
                   viewport        : {viewport:?}\n\
                 \n\
                 Under AlignItems::Start the short leaf must keep its own \
                 height ({SHORT_H} px) — NOT stretched up to the tall sibling's \
                 {TALL_H} px (that would be the Stretch semantic, not Start). A \
                 divergence is a NEW cross-axis Start defect (record RED; do \
                 NOT fix).",
                got = short.size.height,
            );

            // ── OBSERVABLE 3 — the two heights remain DISTINCT by ~the
            //    original delta. This makes the probe band-aid-immune: a
            //    regression that stretched BOTH leaves to the row extent
            //    (both → 80) or crushed BOTH toward a single uniform
            //    height would still satisfy a naive single-height check,
            //    but it CANNOT satisfy "the heights differ by ~50 px".
            let observed_delta = tall.size.height - short.size.height;
            let expected_delta = TALL_H - SHORT_H;
            assert!(
                (observed_delta - expected_delta).abs() <= EPS,
                "P4.13 cov Row-Start — the two leaves' heights are no longer \
                 distinct by the intrinsic delta.\n\
                 \n\
                   tall height   : {tall_h} px\n\
                   short height  : {short_h} px\n\
                   observed delta: {observed_delta} px\n\
                   expected delta: {expected_delta} px (TALL_H - SHORT_H)\n\
                 \n\
                 Under Start each leaf keeps its OWN height, so the heights must \
                 differ by ~{expected_delta} px. A collapsed delta means both \
                 leaves were forced to one uniform height (a stretch-both or \
                 crush-both regression) — a NEW cross-axis Start defect (record \
                 RED; do NOT fix).",
                tall_h = tall.size.height,
                short_h = short.size.height,
            );
        });
    });
}
