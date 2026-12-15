//! # BEHAVIORAL GREEN SEAM — sizing-ssot S3 opt-out precedence pin
//!
//! **This file is GREEN today AND stays GREEN after the S3 cross-axis
//! default flip lands** (`is_red = false`). It is NOT an intentional-RED
//! witness — it is the *regression gate* that pins the THREE sanctioned
//! opt-out layers of the S3 flip as committed `Rect` geometry, so a
//! band-aid implementation of the flip cannot green the sibling RED
//! witnesses while quietly stampeding the opt-outs.
//!
//! ## Why a GREEN seam and not a RED witness
//!
//! The sibling RED witnesses pin the *positive* S3 contract — a BARE
//! `row()` / `container()` cross-fills its stretch-responsive child by
//! default (`redx_s3_row_default_cross_stretch`,
//! `redx_s3_container_default_child_cross_fill`). Those are RED today and
//! green ONLY when the default flips.
//!
//! THIS file pins the *negative* contract: the flip must leave the three
//! opt-outs UNTOUCHED. Every arm here uses an EXPLICIT opt-out, so it is
//! independent of the container's cross-axis DEFAULT — it holds under both
//! the current `Start` default and the flipped `Stretch` default. A clean
//! behavioral RED is therefore infeasible (there is no gap to expose:
//! correct behavior already holds), so per
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"Coverage allowance" this ships
//! as a mutation-resistant GREEN seam with the flip-to-RED mutations
//! documented below, rather than a RED witness.
//!
//! ## The three opt-out layers pinned (S3 deficiency,
//! `docs/openapp-sizing-ssot-deficiency.md` entry S3)
//!
//! * **(a) Declared cross extent defeats Stretch.** A child carrying a
//!   DEFINITE cross-axis size inside an EXPLICIT `.align(AlignItems::Stretch)`
//!   parent keeps its declared extent — taffy honors a definite size over
//!   align-stretch (`crates/openapp-widget/src/shadow.rs:2059-2075`, the
//!   no-hook-leaf `min_size`-floor-not-definite-`Length` note that spells
//!   out exactly this precedence). Arm: `row().align(Stretch)` over
//!   `container().height(Px(DECLARED_H))` — the container holds `DECLARED_H`,
//!   NOT the row's ≈500-px content box.
//!
//! * **(b) Declared `.align_self(Start)` defeats Stretch (the W1b Some-gate).**
//!   A child that DECLARES `align_self: Start` inside an EXPLICIT Stretch
//!   parent keeps its intrinsic cross extent, because
//!   `apply_declared_flex_overrides` overwrites the arm's default only when
//!   the declared `align_self` is `Some`
//!   (`crates/openapp-widget/src/shadow.rs:7240` —
//!   `if let Some(a) = ls.align_self { style.align_self = Some(..) }`). Arm:
//!   `row().align(Stretch)` over `container().align_self(Start)` wrapping a
//!   hug-natural leaf — the container hugs its ≈40-px child, NOT the ≈500-px
//!   content box.
//!
//! * **(c) Explicit parent `.align(AlignItems::Start)` keeps children at
//!   intrinsic extents.** An EXPLICIT `Start` parent leaves every
//!   stretch-responsive child at its own intrinsic cross extent (no crush,
//!   no stretch) regardless of the DEFAULT. Arm: `row().align(Start)` over
//!   two `test_box` leaves of DISTINCT heights — each keeps its own height,
//!   and the two stay distinct.
//!
//! ## The band-aid mutants this seam kills (each flips an arm RED)
//!
//! A cheap "make the RED witnesses green" band-aid might flip the default by
//! **stretching every child unconditionally / ignoring the child's declared
//! cross size / dropping the `apply_declared_flex_overrides` Some-gate**.
//! Any of those greens the positive RED witnesses but STAMPEDES an opt-out
//! here:
//!
//! * **Mutant M-a — "stretch unconditionally, ignore declared cross size":**
//!   drop the definite-size-defeats-Stretch precedence (e.g. stamp a
//!   `min_size` floor where a definite `Length` is required, or force
//!   `align_items: Stretch` to win over a definite child size). Arm (a)'s
//!   container balloons from `DECLARED_H` to the ≈500-px content box → RED at
//!   `container_keeps_declared_cross_extent`.
//! * **Mutant M-b — "drop the Some-gate":** replace the
//!   `if let Some(a) = ls.align_self` guard at shadow.rs:7240 with an
//!   unconditional stamp / delete the override so the declared
//!   `align_self: Start` no longer reaches the node. Arm (b)'s container
//!   stops hugging and cross-fills to ≈500 → RED at
//!   `align_self_start_keeps_intrinsic_cross_extent`.
//! * **Mutant M-c — "ignore declared align_items, stretch unconditionally":**
//!   make the flip stamp `Stretch` even when the parent DECLARED `Start`
//!   (e.g. flip the field write instead of only the default seed). Arm (c)'s
//!   two leaves collapse to one uniform (content-box) height → RED at both
//!   the intrinsic-height and the still-distinct assertions.
//!
//! Each mutation flips a genuine committed-`Rect` observable, so the seam is
//! band-aid-immune in the AP#15 sense even though it is GREEN by design.
//!
//! ## AP#18 revert-replay (for the GREEN seam)
//!
//! The seam is invariant under the S3 default flip itself (that is the whole
//! point). Its falsifiability is against the MUTANTS above: apply any mutant,
//! the named arm goes RED; revert it, the arm goes GREEN again. If a mutant
//! leaves every arm GREEN, an opt-out precedence has silently degraded to a
//! no-op — treat that as a false-green and re-derive the observable.
//!
//! ## Observable (band-aid-immune, AP#15)
//!
//! Every asserted quantity is a SOLVED absolute `Rect` pulled from the
//! production `WidgetBounds` sidecar (`Runtime::bounds_for_test_support`) —
//! the very sidecar paint / hit-test consume — after a real connected
//! `Runtime::layout(...)`. Never a return value, a trace, a `NextWake`, or a
//! source grep. This exercises the SAME `FlexContainer` / `FillContainer`
//! reconciler arms + `apply_declared_flex_overrides` overlay the S3 flip
//! cards edit, so it stays the regression gate over those exact seams.
//!
//! ## DO NOT
//!
//! DO NOT `#[ignore]`, delete, or weaken this seam to accommodate a flip
//! implementation — a flip that reddens an arm here is stampeding a
//! sanctioned opt-out and is WRONG. This is a falsifiable acceptance gate for
//! the S3 opt-out precedence; see
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests are the point".
//!
//! ## Registry
//!
//! `docs/build/sizing-ssot/INDEX.md` — sizing-ssot phase RED-test registry
//! (entry S3; deficiency source `docs/openapp-sizing-ssot-deficiency.md`).
//! Positive siblings: `redx_s3_row_default_cross_stretch`,
//! `redx_s3_container_default_child_cross_fill`. Opt-out analog:
//! `probe_p413_cov_layout_row_cross_axis_align_start_height`,
//! `behav_container_align_self_vs_parent_align_items`.
//!
//! Run (single named target only — never a whole-crate sweep, which carries
//! an intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --test behav_s3_stretch_optout_precedence_pin
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{Runtime, SelfAlign, Sizable, WidgetArena};
use openapp_widgets::{container, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// A viewport STRICTLY taller AND wider than every declared box, so the cross
/// axis (height) always has slack. Under a Stretch parent a stretch-responsive
/// child would fill this ≈500-px content box — a value DISTINCT from every
/// opt-out extent asserted below, so no assertion is vacuously satisfiable.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};

/// Arm (a): the container's DECLARED (definite) cross-axis height. Far below
/// the ≈500-px row content box so "kept declared extent" (150) is unmistakably
/// distinct from "stretched to fill" (≈500).
const DECLARED_H: f32 = 150.0;

/// Hug-natural leaf intrinsic size for arms (a)/(b). The 40-px height is far
/// below the ≈500-px content box, so hug (≈40) vs cross-fill (≈500) is
/// unmistakable.
const LEAF_W: f32 = 80.0;
const LEAF_H: f32 = 40.0;

/// Arm (c) leaf heights — DISTINCT so a stretch-both / crush-both regression
/// (both → one uniform height) is detectable via the surviving delta.
const TALL_H: f32 = 80.0;
const SHORT_H: f32 = 30.0;
/// Arm (c) shared leaf width (the Row MAIN axis). Two of these plus the gap fit
/// comfortably in the 600-px viewport, so the main axis never shrinks to
/// confound the cross-axis (height) assertions.
const ROW_LEAF_W: f32 = 50.0;
/// Horizontal gap between the arm (c) Row children (logical px).
const GAP: f32 = 8.0;

/// Tolerance for floating-point `Rect` comparisons (logical px). The fixtures
/// are even-integral (taffy whole-pixel rounding is the identity here), so a
/// 0.5-px window never admits a real regression: every pinned signal diverges
/// from its mutant by ≳50 px (arm c intrinsic delta) up to ≈350-460 px (arms
/// a/b opt-out-vs-fill gap).
const EPS: f32 = 0.5;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Read a widget's resolved ABSOLUTE rect from the production `WidgetBounds`
/// sidecar. A missing entry is a PRECONDITION failure (the connected solve
/// never reached the node), NOT the size observable this seam pins.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "sizing-ssot S3 opt-out seam — node `{label}` (id {raw}) has NO \
             entry in the WidgetBounds sidecar after Runtime::layout(...). The \
             connected flex solve did not reach this widget (precondition \
             failure), not the cross-axis observable.",
            raw = id.raw().get(),
        )
    })
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order).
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

/// Find the single node carrying `type_name`. Panics unless exactly one — the
/// arm's fixture is constructed to contain exactly one such node.
fn single_node_of_type(arena: &WidgetArena, root: WidgetId, type_name: &str) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    let matches: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "sizing-ssot S3 opt-out seam — expected exactly one `{type_name}` node; \
         found {n} (precondition failure).",
        n = matches.len(),
    );
    matches[0]
}

/// Find every `TestBox` leaf id in declaration order.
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

// ── Arm (a) — a DECLARED cross extent defeats an EXPLICIT Stretch parent. ────
//
// `row().align(Stretch)` over `container().height(DECLARED_H)`: the container's
// definite cross-axis size WINS over the parent's `align_items: Stretch`
// (shadow.rs:2059-2075 precedence). It commits `DECLARED_H`, NOT the row's
// content-box height. Kills mutant M-a ("stretch unconditionally / ignore
// declared cross size").
#[test]
fn container_keeps_declared_cross_extent_under_explicit_stretch_parent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x53_0A_01);
            let view = rt.scope_run(|| {
                row().align(AlignItems::Stretch).child(
                    container()
                        .height(Dimension::Px(DECLARED_H))
                        .body(test_box(LEAF_W, LEAF_H)),
                )
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let row_rect = bounds_of(&rt, root, "row(root, align Stretch)");
            let content_box_h = row_rect.size.height; // root fills viewport, padding 0
            let container_id = single_node_of_type(&rt.arena(), root, "Container");
            let container_rect = bounds_of(&rt, container_id, "declared-height container");

            // Non-vacuous precondition: the row content box (≈500) genuinely
            // exceeds the declared extent (150), so a stretch WOULD change the
            // height. Guards against a viewport too short to distinguish.
            assert!(
                content_box_h > DECLARED_H + EPS,
                "sizing-ssot S3 opt-out (a) precondition — the row content-box \
                 height ({content_box_h}) must exceed the declared container \
                 height ({DECLARED_H}) so 'kept declared' is distinct from \
                 'stretched to fill'. Widen VIEW.height if this trips.",
            );

            // THE OPT-OUT: the definite cross extent WINS over the parent's
            // explicit Stretch. Mutant M-a (stretch unconditionally) balloons
            // this to content_box_h → RED here.
            assert!(
                (container_rect.size.height - DECLARED_H).abs() <= EPS,
                "sizing-ssot S3 opt-out (a) — a DECLARED cross extent must defeat \
                 the parent's EXPLICIT `align(AlignItems::Stretch)`: the \
                 container must keep its declared .height({DECLARED_H}), NOT \
                 stretch to the row's content-box height ({content_box_h}). A \
                 measured ≈{content_box_h} means the definite-size-defeats-Stretch \
                 precedence (shadow.rs:2059-2075) was dropped — the flip is \
                 stretching unconditionally and ignoring the child's declared \
                 cross size. container rect = {container_rect:?}",
            );
        });
    });
}

// ── Arm (b) — a DECLARED `.align_self(Start)` defeats an EXPLICIT Stretch
//    parent (the W1b Some-gate at shadow.rs:7240). ─────────────────────────────
//
// `row().align(Stretch)` over `container().align_self(Start)` wrapping a
// hug-natural leaf: `apply_declared_flex_overrides` overwrites the arm's
// default `Stretch` because the declared `align_self` is `Some`, so the
// container hugs its child's ≈40-px height instead of cross-filling. Kills
// mutant M-b ("drop the Some-gate").
#[test]
fn align_self_start_keeps_intrinsic_cross_extent_under_explicit_stretch_parent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x53_0B_01);
            let view = rt.scope_run(|| {
                row().align(AlignItems::Stretch).child(
                    container()
                        .align_self(SelfAlign::Start)
                        .body(test_box(LEAF_W, LEAF_H)),
                )
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let row_rect = bounds_of(&rt, root, "row(root, align Stretch)");
            let content_box_h = row_rect.size.height;
            let container_id = single_node_of_type(&rt.arena(), root, "Container");
            let container_rect = bounds_of(&rt, container_id, "align_self(Start) container");

            // Non-vacuous precondition: content box (≈500) ≫ the hugged height
            // (≈40), so a dropped Some-gate WOULD visibly cross-fill.
            assert!(
                content_box_h > LEAF_H + EPS,
                "sizing-ssot S3 opt-out (b) precondition — the row content-box \
                 height ({content_box_h}) must exceed the hug-natural leaf height \
                 ({LEAF_H}) so 'hugged' is distinct from 'cross-filled'.",
            );

            // THE OPT-OUT: declared align_self(Start) keeps the container hugging
            // its child. Mutant M-b (drop the Some-gate) cross-fills it to
            // content_box_h → RED here.
            assert!(
                (container_rect.size.height - LEAF_H).abs() <= EPS,
                "sizing-ssot S3 opt-out (b) — a DECLARED `.align_self(Start)` must \
                 defeat the parent's EXPLICIT `align(AlignItems::Stretch)` via the \
                 `apply_declared_flex_overrides` Some-gate (shadow.rs:7240): the \
                 container must hug its child's intrinsic height ({LEAF_H}), NOT \
                 cross-fill to the row's content-box height ({content_box_h}). A \
                 measured ≈{content_box_h} means the declared `align_self` stopped \
                 reaching the node — the Some-gate was dropped. container rect = \
                 {container_rect:?}",
            );
        });
    });
}

// ── Arm (c) — an EXPLICIT parent `.align(AlignItems::Start)` keeps children at
//    intrinsic cross extents, independent of the DEFAULT. ─────────────────────
//
// `row().align(Start)` over two `test_box` leaves of DISTINCT heights: each
// keeps its own intrinsic height (no crush, no stretch) and the two stay
// distinct. Kills mutant M-c ("ignore declared align_items, stretch
// unconditionally").
#[test]
fn explicit_start_parent_keeps_children_at_intrinsic_cross_extents() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x53_0C_01);
            let view = rt.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .gap(GAP)
                    .child(test_box(ROW_LEAF_W, TALL_H))
                    .child(test_box(ROW_LEAF_W, SHORT_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let row_rect = bounds_of(&rt, root, "row(root, align Start)");
            let content_box_h = row_rect.size.height;

            let leaf_ids = find_testbox_ids_in_order(&rt.arena(), root);
            assert_eq!(
                leaf_ids.len(),
                2,
                "sizing-ssot S3 opt-out (c) — the explicit-Start Row must \
                 enumerate exactly 2 TestBox leaves; found {found} (precondition).",
                found = leaf_ids.len(),
            );

            let tall = bounds_of(&rt, leaf_ids[0], "tall(intrinsic 80)");
            let short = bounds_of(&rt, leaf_ids[1], "short(intrinsic 30)");

            // Non-vacuous precondition: content box (≈500) ≫ the taller intrinsic
            // (80), so a stretch WOULD grow both above their intrinsics.
            assert!(
                content_box_h > TALL_H + EPS,
                "sizing-ssot S3 opt-out (c) precondition — the row content-box \
                 height ({content_box_h}) must exceed the taller intrinsic \
                 ({TALL_H}) so a stretched height is distinct from either \
                 intrinsic.",
            );

            // THE OPT-OUT: each leaf keeps its OWN intrinsic height. Mutant M-c
            // (stretch unconditionally, ignoring the declared Start) grows both
            // to content_box_h → RED at both the per-leaf and the delta asserts.
            for (label, rect, intrinsic) in [
                ("tall(intrinsic 80)", tall, TALL_H),
                ("short(intrinsic 30)", short, SHORT_H),
            ] {
                assert!(
                    (rect.size.height - intrinsic).abs() <= EPS,
                    "sizing-ssot S3 opt-out (c) — under an EXPLICIT \
                     `align(AlignItems::Start)`, leaf {label:?} must keep its own \
                     intrinsic height ({intrinsic}), NOT stretch to the row's \
                     content-box height ({content_box_h}). A measured \
                     ≈{content_box_h} means the flip stamped `Stretch` even though \
                     the parent DECLARED `Start` (mutant M-c). leaf rect = {rect:?}",
                );
            }

            // Band-aid-immunity: the two heights stay distinct by their intrinsic
            // delta. A stretch-both / crush-both regression collapses this to ~0.
            let observed_delta = tall.size.height - short.size.height;
            let expected_delta = TALL_H - SHORT_H;
            assert!(
                (observed_delta - expected_delta).abs() <= EPS,
                "sizing-ssot S3 opt-out (c) — the two leaves' heights must stay \
                 distinct by the intrinsic delta ({expected_delta}); observed \
                 {observed_delta} (tall {tall_h}, short {short_h}). A collapsed \
                 delta means both leaves were forced to one uniform (content-box) \
                 height — a stretch-both regression under a declared Start parent.",
                tall_h = tall.size.height,
                short_h = short.size.height,
            );
        });
    });
}
