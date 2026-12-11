//! **P4.13 coverage probe — two equal `flex_grow:1.0` Spacers split the
//! main-axis slack 1:1, each carrying EQUAL extent, centering the leaf
//! (positive-path / correctness; expected GREEN if the feature works).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/spacer.rs` (`spacer()` -> `flex_grow:1.0`
//! emitted on the Taffy leaf via the Spacer-detection seam) x2 ->
//! `crates/openapp-widgets/src/flex_helper.rs`
//! (`lay_out_flex_with_rects_runtime`), driven through the PRODUCTION
//! `Runtime::layout(viewport)` entry point with the production tight root
//! viewport. Per-child geometry is read back via the CORRECT accessor
//! `Runtime::bounds_for_test_support()` — the real `WidgetBounds` sidecar
//! keyed by canonical arena ids, NOT the corrupted
//! `bounds_snapshot_for_test()` (DEFECT E).
//!
//! This exercises the ONLY `flex_grow` the public widget API exposes:
//! `spacer()`. `row().child(spacer()).child(leaf).child(spacer())` is the
//! equal-flex_grow distribution case — two `flex_grow:1.0` leaves, each
//! must absorb exactly HALF of the row's slack.
//!
//! # What this probe asserts (meaningful, band-aid-immune correctness)
//!
//! The LOAD-BEARING observable is the DISTRIBUTION observable that
//! `seam_taffy_quirks_3` does NOT pin: the leading Spacer's resolved
//! extent and the trailing Spacer's resolved extent are EQUAL within EPS.
//! Concretely:
//!
//!   * leading_extent  = leaf.origin.x                  (leading Spacer's
//!                                                        resolved width;
//!                                                        the gap-0 row
//!                                                        starts flush at
//!                                                        x = 0)
//!   * trailing_extent = parent_width - (leaf.origin.x + leaf.size.width)
//!                                                       (= the trailing
//!                                                        Spacer's resolved
//!                                                        width)
//!
//! and the probe asserts:
//!
//!   1. (LOAD-BEARING) `|leading_extent - trailing_extent| <= EPS` — the
//!      two equal-`flex_grow:1.0` Spacers each carry the SAME extent, i.e.
//!      the slack is split 1:1. This is the equal-DISTRIBUTION observable.
//!   2. The Spacers' OWN resolved widths (read directly from each Spacer's
//!      bounds sidecar entry) equal `leading_extent` / `trailing_extent`
//!      respectively within EPS — closing the loop so the equality in (1)
//!      is genuinely the two Spacers' carried extent, not an arithmetic
//!      coincidence on the leaf alone.
//!   3. (POSITIVE SLACK) `leading_extent > EPS` — a REAL split happened
//!      (both Spacers carry a positive, non-degenerate extent); the
//!      equality in (1) is not the vacuous `0 == 0`.
//!   4. (CENTERING COROLLARY) `leaf.origin.x ≈ (parent_width -
//!      leaf.width)/2` — the equal split centers the leaf. Kept as a
//!      corollary; (1) is the primary, distinct claim.
//!   5. (NO SLACK LOST) `leading_extent + leaf.width + trailing_extent ≈
//!      parent_width` — the two Spacers + leaf exactly tile the parent's
//!      main axis (gap 0), so no slack vanished or was double-counted.
//!
//! The centered leaf is a `button(LABEL)` — a NON-Spacer
//! (`flex_grow:0.0`) intrinsic leaf, so the two flanking `spacer()`s are
//! the ONLY flex-grow nodes and absorb ALL the slack. Both flank extents
//! are derived from the leaf's ACTUALLY-RESOLVED rect (read back from the
//! bounds sidecar), so the equal-split assertion is host-INDEPENDENT: it
//! never assumes a particular leaf width — it asserts the two Spacers
//! carry the SAME extent whatever the leaf's resolved width turns out to
//! be. (Using a fixed-size `Spacer` leaf does NOT work: the Spacer-
//! detection seam keys on `type_name() == "Spacer"` regardless of the
//! `fixed` flag, so a `spacer_of(n)` ALSO receives `flex_grow:1.0` and
//! grows — confirmed empirically — defeating the fixed-leaf intent.)
//!
//! # EXPECTED vs would-be-RED
//!
//! - EXPECTED (correct behavior): two equal `flex_grow:1.0` Spacers split
//!   slack 1:1; for `parent_width = W` and resolved leaf width `L`, each
//!   Spacer's extent is `(W - L)/2`. This probe is GREEN when equal-
//!   flex_grow distribution works.
//! - If the leading and trailing extents DIVERGE (one Spacer eats more
//!   slack than the other, e.g. a first-fit / order-biased distribution,
//!   or one Spacer's `flex_grow` emission is dropped), this probe FAILS
//!   RED — a NEW bug beyond the known set. The RED would be honest and is
//!   NOT to be weakened or ignored.
//!
//! # Distinctness (DEDUP)
//!
//! - `seam_taffy_quirks_3_auto_margin_flex_grow.rs` asserts the leaf's
//!   CENTER is near the viewport center (and that the leaf does NOT fill
//!   the axis). It is framed as the auto-margin-avoidance workaround
//!   witness. It does NOT pin that the two Spacers INDIVIDUALLY carry
//!   EQUAL extent as a distribution observable — a center-only assertion
//!   can be satisfied by mechanisms other than an exact 1:1 split (e.g. a
//!   symmetric leaf-width quirk). THIS probe pins the per-Spacer extent
//!   equality directly, reading each Spacer's own resolved width from the
//!   bounds sidecar.
//! - `probe_p413_cov_layout_row_justify_center_*` centers a TWO-fixed-
//!   child cluster via `JustifyContent::Center` — a DIFFERENT seam (the
//!   justify path, not the `flex_grow` Spacer path). THIS probe exercises
//!   the `spacer()` `flex_grow:1.0` distribution, the only flex_grow the
//!   widget API exposes.
//! - `probe_p413_layout_spacer_within_parent.rs` (L5) pins a SINGLE
//!   trailing/leading Spacer absorbing slack while buttons keep intrinsic
//!   width; it never pins a PAIR of Spacers splitting slack EQUALLY.
//!
//! This probe is the FIRST to pin the equal-extent 1:1 slack split of a
//! `flex_grow:1.0` Spacer PAIR through `Runtime::layout` +
//! `bounds_for_test_support`.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=correctness; mechanism=two-equal-flex_grow:1.0-
//! Spacers-flanking-a-fixed-leaf-must-each-carry-EQUAL-resolved-extent-
//! (1:1-slack-split)-through-the-production-Runtime-rects-out-path;
//! P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{button, row, spacer};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Label of the centered leaf `button`. A NON-Spacer (`flex_grow:0.0`)
/// intrinsic leaf, so the two flanking `spacer()`s are the only flex-grow
/// nodes. Its resolved width is read back from the bounds sidecar — the
/// probe never assumes a host-specific value.
const LABEL: &str = "Centered";

/// Parent main-axis extent (logical px). Far wider than any plausible
/// button label so each Spacer carries a large, unambiguous, positive
/// extent.
const PARENT_W: f32 = 800.0;

/// Tight root viewport. Width is the parent main-axis extent under test;
/// height is generous (the cross axis is irrelevant to the main-axis slack
/// split). The root viewport is applied TIGHT by `Runtime::layout`.
const VIEWPORT: Size = Size {
    width: PARENT_W,
    height: 80.0,
};

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the Taffy layout chain is not user-observable. Far
/// smaller than the smallest defect signal a distribution regression would
/// produce: an order-biased split would push one Spacer toward `W - L`
/// (340 -> 680) and the other toward 0 — a swing of hundreds of px. An
/// EPS-sized drift can never flip the verdict.
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime` (seeded for isolation under the shared
/// singleton scope). Mirrors the sibling cov probes' `make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order). The two Spacers appear in declaration order so index 0/1 map to
/// leading/trailing; the single Button is the centered leaf.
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

/// Every widget id whose `type_name()` matches `kind`, in declaration
/// (pre-order) order.
fn find_ids_by_kind(arena: &WidgetArena, root: WidgetId, kind: &str) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == kind)
                .unwrap_or(false)
        })
        .collect()
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support` — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E). A missing entry is a
/// precondition failure (the rects-out path failed to reach the leaf),
/// surfaced with a clear diagnostic.
fn bounds_of(runtime: &Runtime, id: WidgetId, role: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov spacer-pair — {role} Spacer (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                 The flex rects-out path did not reach this widget — see \
                 flex_helper.rs::lay_out_flex_with_rects_runtime + spacer.rs.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=layout × layout; kind=correctness; mechanism=two-equal-flex_grow:1.0-Spacers-flanking-a-fixed-leaf-must-each-carry-EQUAL-resolved-extent-(1:1-slack-split)-through-the-production-Runtime-rects-out-path
#[test]
fn symmetric_spacer_pair_splits_slack_equally_through_production_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── row().gap(0).child(spacer()).child(button(LABEL)).
            //    child(spacer()) — the only-flex_grow-the-API-exposes
            //    centering composition. gap(0) so the two Spacers + leaf
            //    exactly tile the main axis with no inter-child gap to
            //    confound the slack arithmetic. The button is the sole
            //    non-grow leaf, so the two Spacers absorb ALL the slack.
            let mut runtime = make_runtime(0x4513_0140);
            let r = runtime.scope_run(|| {
                row()
                    .gap(0.0)
                    .child(spacer())
                    .child(button(LABEL))
                    .child(spacer())
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(r));
            runtime.set_root(root_id);
            // Production layout walk: tight root viewport -> Row flex
            // rects-out path -> bounds sidecar.
            runtime.layout(VIEWPORT);

            // ── Enumerate the two Spacers in declaration order
            //    ([0] leading, [1] trailing) and the single Button leaf.
            let spacer_ids = find_ids_by_kind(&runtime.arena(), root_id, "Spacer");
            assert_eq!(
                spacer_ids.len(),
                2,
                "P4.13 cov spacer-pair — expected 2 flanking Spacer children under \
                 Runtime::layout({VIEWPORT:?}); found {found}.",
                found = spacer_ids.len(),
            );
            let button_ids = find_ids_by_kind(&runtime.arena(), root_id, "Button");
            assert_eq!(
                button_ids.len(),
                1,
                "P4.13 cov spacer-pair — expected exactly 1 Button leaf under \
                 Runtime::layout({VIEWPORT:?}); found {found}.",
                found = button_ids.len(),
            );

            let leading = bounds_of(&runtime, spacer_ids[0], "leading");
            let leaf = bounds_of(&runtime, button_ids[0], "leaf");
            let trailing = bounds_of(&runtime, spacer_ids[1], "trailing");

            // ── Precondition — the leaf carries a real, positive resolved
            //    width (the non-grow Button kept an intrinsic extent). The
            //    probe never pins a host-specific value; it only needs the
            //    leaf to be a genuine non-degenerate leaf so the slack
            //    arithmetic below is meaningful.
            assert!(
                leaf.size.width > EPS,
                "P4.13 cov spacer-pair — centered leaf must have a positive \
                 resolved width (non-grow Button intrinsic); got {got}. \
                 leaf rect = {leaf:?}",
                got = leaf.size.width,
            );

            // Extents derived from the leaf's placement (gap-0 row starts
            // flush at x = 0).
            let leading_extent = leaf.origin.x;
            let leaf_right = leaf.origin.x + leaf.size.width;
            let trailing_extent = PARENT_W - leaf_right;

            // ── OBSERVABLE 3 (POSITIVE SLACK) — a REAL split happened;
            //    both Spacers carry a positive, non-degenerate extent, so
            //    the equality in OBSERVABLE 1 is not the vacuous 0 == 0.
            //    Checked first so a degenerate (no-slack) layout is
            //    reported plainly before the equality claim.
            assert!(
                leading_extent > EPS,
                "P4.13 cov spacer-pair — leading Spacer extent must be POSITIVE \
                 (a real slack split occurred); got {leading_extent} px. \
                 leaf rect = {leaf:?}, parent_width = {PARENT_W}. A non-positive \
                 leading extent means the leaf is flush-left — the leading Spacer \
                 absorbed no slack.",
            );

            // ── OBSERVABLE 1 (LOAD-BEARING) — the two equal-flex_grow:1.0
            //    Spacers each carry the SAME extent (1:1 slack split). This
            //    is the equal-DISTRIBUTION observable that quirk_3's
            //    center-only assertion does NOT pin.
            let extent_delta = (leading_extent - trailing_extent).abs();
            assert!(
                extent_delta <= EPS,
                "P4.13 cov spacer-pair — the two equal flex_grow:1.0 Spacers must \
                 split the main-axis slack 1:1, each carrying EQUAL extent.\n\
                 \n\
                   leading extent  : {leading_extent} px  (= leaf.origin.x)\n\
                   trailing extent : {trailing_extent} px  \
                   (= parent_width - leaf.right)\n\
                   |delta|         : {extent_delta} px  (eps = {EPS})\n\
                   leaf rect       : {leaf:?}\n\
                   parent_width    : {PARENT_W} px\n\
                 \n\
                 A divergence here means the slack distribution is NOT 1:1 \
                 (e.g. an order-biased first-fit split, or one Spacer's \
                 flex_grow:1.0 emission was dropped) — the per-Spacer extent \
                 equality is the distribution observable seam_taffy_quirks_3 \
                 does not pin. See flex_helper.rs::lay_out_flex_with_rects_runtime \
                 + spacer.rs (flex_grow:1.0 on Spacer leaves).",
            );

            // ── OBSERVABLE 2 — close the loop: each Spacer's OWN resolved
            //    width (read directly from its bounds sidecar entry) equals
            //    the corresponding derived extent. This proves the equality
            //    in OBSERVABLE 1 is genuinely the two Spacers' CARRIED
            //    extent, not an arithmetic coincidence on the leaf alone.
            assert!(
                (leading.size.width - leading_extent).abs() <= EPS,
                "P4.13 cov spacer-pair — leading Spacer's own resolved width \
                 ({got}) must equal its derived extent ({leading_extent}); \
                 leading rect = {leading:?}",
                got = leading.size.width,
            );
            assert!(
                (trailing.size.width - trailing_extent).abs() <= EPS,
                "P4.13 cov spacer-pair — trailing Spacer's own resolved width \
                 ({got}) must equal its derived extent ({trailing_extent}); \
                 trailing rect = {trailing:?}",
                got = trailing.size.width,
            );

            // ── OBSERVABLE 4 (CENTERING COROLLARY) — the equal split
            //    centers the leaf. Corollary of OBSERVABLE 1; kept for the
            //    user-observable framing.
            let expected_leading = (PARENT_W - leaf.size.width) / 2.0;
            assert!(
                (leading_extent - expected_leading).abs() <= EPS,
                "P4.13 cov spacer-pair — equal split must center the leaf: \
                 leaf.origin.x must be (parent_width - leaf.width)/2 = \
                 {expected_leading} px; got {leading_extent}. leaf rect = {leaf:?}",
            );

            // ── OBSERVABLE 5 (NO SLACK LOST) — the two Spacers + leaf
            //    exactly tile the parent's main axis (gap 0); no slack
            //    vanished or was double-counted.
            let tiled = leading_extent + leaf.size.width + trailing_extent;
            assert!(
                (tiled - PARENT_W).abs() <= EPS,
                "P4.13 cov spacer-pair — leading + leaf + trailing must tile the \
                 parent's full main-axis extent (gap 0): \
                 {leading_extent} + {leaf_w} + {trailing_extent} = {tiled} px, \
                 expected parent_width {PARENT_W}. A shortfall/overshoot means \
                 slack was lost or double-counted in the rects-out path.",
                leaf_w = leaf.size.width,
            );
        });
    });
}
