//! **P4.13 probe L5 — Row(intrinsic Buttons + Spacer) keeps every child
//! within the parent's main-axis extent AND keeps each Button at its
//! intrinsic width, with the Spacer absorbing the slack.**
//!
//! # Why this probe exists (pairs with probe T1)
//!
//! Probe T1 (`crates/openapp-layout/src/layout_ctx.rs` in-crate
//! `#[cfg(test)] mod`) is RED: it witnesses DEFECT A — intrinsic flex
//! leaves keep Taffy's default `flex_shrink = 1.0`, so under a TIGHT root
//! viewport an over-tall Column proportionally CRUSHES its intrinsic
//! leaves toward zero. The obvious "fix" is to stamp `flex_shrink = 0.0`
//! on intrinsic leaves — but that is EXACTLY the reverted P3.5.1-fix2
//! attempt (commit `eab9ca9`, reverted at `8a30c48`), which traded
//! "leaves crushed" for "Row overflows its parent's clip rect at narrow
//! viewports" (the Spacer + buttons grow geometrically past `parent_max`).
//!
//! This probe is the GREEN guard that pins the OTHER half of the
//! invariant surface: a `Row` of intrinsic-sized `Button`s + a `Spacer`,
//! in a parent NARROWER than the buttons' intrinsic-sum-plus-the-spacer-
//! at-infinity, must
//!
//!   1. keep EVERY child within the parent's main-axis extent
//!      (`origin.x >= 0` and `origin.x + width <= parent_width`), AND
//!   2. keep EACH `Button` at its own intrinsic width — the `Spacer`
//!      absorbs the slack, NOT the buttons.
//!
//! Both halves are GREEN on current main and MUST STAY green. Any future
//! fix for DEFECT A (the flex_shrink crush) must distinguish
//! intrinsic-leaf-shrink (bad — what T1 witnesses) from Spacer-slack-
//! absorption (good — what THIS probe pins). The reverted `flex_shrink:0.0`
//! fix would break assertion (1) here (the row grows past parent_max);
//! a naive "clamp every leaf to fit" fix would break assertion (2) (the
//! buttons get crushed instead of the Spacer absorbing the slack). So the
//! T1 ⇄ L5 pair fences the fix into the only correct shape:
//! `flex_shrink:0.0` on intrinsic leaves PLUS a flex-grow `Spacer` that
//! soaks the slack so the row never exceeds parent_max.
//!
//! # Distinct from `seam_row_with_spacer_stays_within_parent_bounds.rs`
//!
//! That existing AP#15 guard pins ONLY assertion (1) (within-parent
//! bounds) across the FormDialog viewport matrix. This probe ADDS
//! assertion (2) — the buttons retain their measured intrinsic widths —
//! which the AP#15 guard does not check. Without (2), a future fix could
//! keep the row within parent bounds by CRUSHING the buttons (re-
//! introducing DEFECT A on the Row axis) and still pass the AP#15 guard.
//! This probe closes that gap.
//!
//! # Observable (band-aid-immune)
//!
//! Reads the per-`Button` bounds via `Runtime::bounds_for_test_support()`
//! after a real `Runtime::layout(viewport)` — the same stored
//! `WidgetBounds` sidecar entry the painter consumes. The intrinsic width
//! oracle is an independent `Renderable::layout` of the SAME `Button`
//! under a loose (slack-rich) constraint, which returns
//! `c.constrain(intrinsic)` = the button's true intrinsic width
//! (`button.rs::Button::layout`). Asserting the laid-out width equals the
//! independently-measured intrinsic is immune to any proxy band-aid.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Renderable, Runtime, WidgetArena};
use openapp_widgets::{button, row, spacer, Button};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, solved_size};

/// Sub-pixel slack for floating-point width / right-edge comparisons.
/// Paragraph shaping + the Taffy layout chain leave rounding noise below
/// the user-observable threshold. Mirrors the `RIGHT_EDGE_EPS` /
/// `WIDTH_EPS` convention in the sibling AP#15 guard.
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime` with a no-op repaint callback, seeded so
/// internal state stays isolated across the parallel-test singleton
/// scope (mirrors the sibling AP#15 guard's `make_runtime`).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Measure a `Button`'s intrinsic width independently of the Row by
/// laying it out under a SLACK-RICH loose constraint. `Button::layout`
/// returns `c.constrain(intrinsic)`; under a max far wider than any label
/// the constrain is a no-op on the width axis, so the returned width IS
/// the button's intrinsic width (label glyphs + 12+12 px padding). This
/// is the oracle assertion (2) compares the laid-out Row width against.
fn intrinsic_button_width(label: &str) -> f32 {
    let b = || button(label.to_string());
    let loose = BoxConstraints::loose(Size {
        width: 10_000.0,
        height: 10_000.0,
    });
    solved_size(loose, b).width
}

/// Pre-order collect every `WidgetId` reachable from `root`. Mirrors the
/// sibling AP#15 guard's `collect_descendants_preorder`.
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

/// Every `Button` id among the row's descendants, in declaration order.
fn find_button_ids_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "Button")
                .unwrap_or(false)
        })
        .collect()
}

/// Read a widget's stored bounds rect from the runtime's `WidgetBounds`
/// sidecar (the CORRECT post-`Runtime::layout` accessor — NOT the
/// synthetic-id-keyed `bounds_snapshot_for_test`, which probe T5 shows is
/// corrupt). Panics with a clear diagnostic if missing, so a RED here
/// would be a genuine missing-bounds defect rather than a silent skip.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "probe L5 — Button `{label}` (id {raw}) has NO entry in the \
                 WidgetBounds sidecar after Runtime::layout({viewport:?}).",
                raw = id.raw().get(),
            )
        })
}

// ─────────────────────────────────────────────────────────────────────
// The probe — Row(Button + Button + Spacer + Button) in a parent that is
// WIDER than the buttons' intrinsic-sum + gaps (so no button NEEDS to
// shrink) but NARROWER than that sum + a Spacer claiming the full width.
// On current main: buttons keep intrinsic widths, the Spacer eats the
// slack, the whole row fits within the parent.  GREEN — must stay GREEN.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=ship-gate-guard; mechanism=row-with-spacer-absorbs-slack-keeping-buttons-at-intrinsic-width-and-row-within-parent
#[test]
fn spacer_absorbs_slack_buttons_keep_intrinsic_width_row_within_parent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Three intrinsic button labels (the production todo action
            // row shape). Measured independently below.
            let labels = ["Add Item", "Mark Done", "Clear Completed"];
            let gap = 8.0_f32;

            let intrinsic: Vec<f32> = labels.iter().map(|l| intrinsic_button_width(l)).collect();
            let intrinsic_sum: f32 = intrinsic.iter().sum();
            // 3 buttons + leading Spacer ⇒ 3 inter-child gaps.
            let total_gap = gap * 3.0;

            // Choose a parent WIDE enough that the buttons + gaps fit with
            // room to spare (so none NEEDS to shrink), but NARROWER than
            // the (buttons + gaps + a Spacer claiming the rest) — i.e. the
            // Spacer must absorb a positive, bounded amount of slack.
            // 250 px of headroom guarantees the buttons-fit regime while
            // still leaving the Spacer real slack to soak.
            let parent_width = (intrinsic_sum + total_gap + 250.0).ceil();
            let viewport = Size {
                width: parent_width,
                height: 200.0,
            };

            assert!(
                parent_width > intrinsic_sum + total_gap + EPS,
                "probe L5 precondition — parent_width ({parent_width}) must \
                 exceed buttons-intrinsic-sum ({intrinsic_sum}) + gaps \
                 ({total_gap}) so no button is forced to shrink. Adjust the \
                 headroom if a future font metric change violates this.",
            );

            // row().gap(8.0).child(spacer()).child(b0).child(b1).child(b2)
            // — leading Spacer so the buttons cluster to the right; the
            // Spacer holds all of the slack.
            let mut runtime = make_runtime(0x4513_0050);
            let action_row = runtime.scope_run(|| {
                row()
                    .gap(gap)
                    .child(spacer())
                    .child(button(labels[0]))
                    .child(button(labels[1]))
                    .child(button(labels[2]))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(action_row));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let button_ids = find_button_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                button_ids.len(),
                labels.len(),
                "probe L5 — expected {} Button descendants; found {}.",
                labels.len(),
                button_ids.len(),
            );

            for (idx, label) in labels.iter().enumerate() {
                let rect = bounds_of(&runtime, button_ids[idx], label, viewport);
                let want = intrinsic[idx];
                let child_right = rect.origin.x + rect.size.width;

                // ── Assertion (1): within the parent's main-axis extent ──
                assert!(
                    rect.origin.x >= -EPS,
                    "probe L5 — Button `{label}` positioned offscreen-left at \
                     viewport {viewport:?}: bounds {rect:?} (origin.x < 0). \
                     The Row + Spacer composition pushed a child left of the \
                     parent's clip rect.",
                );
                assert!(
                    child_right <= parent_width + EPS,
                    "probe L5 — Button `{label}` OVERFLOWS the parent's right \
                     edge at viewport {viewport:?}.\n\
                       bounds:         {rect:?}\n\
                       child right:    {child_right} px\n\
                       parent width:   {parent_width} px\n\
                     THIS is the symptom the reverted P3.5.1-fix2 \
                     (`flex_shrink:0.0` on intrinsic leaves) introduced — the \
                     Spacer + buttons grew geometrically past parent_max. A \
                     fix for DEFECT A must keep the Spacer absorbing slack so \
                     the row never exceeds parent_max.",
                );

                // ── Assertion (2): Button keeps its intrinsic width ──
                // The Spacer (not the buttons) absorbs the slack. A naive
                // "clamp every leaf to fit" fix for DEFECT A would crush
                // the buttons here even while keeping the row within bounds.
                assert!(
                    (rect.size.width - want).abs() <= EPS,
                    "probe L5 — Button `{label}` did NOT keep its intrinsic \
                     width at viewport {viewport:?}.\n\
                       laid-out width:  {got} px\n\
                       intrinsic width: {want} px (measured loose)\n\
                       delta:           {delta} px (eps = {EPS})\n\
                     The Spacer should have absorbed ALL the slack, leaving \
                     each Button at its intrinsic width. A non-intrinsic \
                     width here means the buttons were stretched or crushed \
                     instead of the Spacer soaking the slack — the wrong \
                     shape for a DEFECT A fix.",
                    got = rect.size.width,
                    delta = (rect.size.width - want).abs(),
                );
            }
        });
    });
}

/// Compile-time anchor: keep the `Button` / `Renderable` imports load-
/// bearing so a refactor that renames either is caught here rather than
/// silently dropping the intrinsic-width oracle.
#[allow(dead_code)]
fn _type_anchors(_: &Button, _: &dyn Renderable) {}
