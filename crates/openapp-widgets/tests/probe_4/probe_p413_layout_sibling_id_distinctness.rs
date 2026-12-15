//! Phase 4.13 probe **L1** — sibling-id distinctness across two sibling
//! flex containers (intended **PROBE**: RED if Defect B corrupts bounds,
//! GREEN regression-guard if the collision is masked on this tree).
//!
//! # Seam
//!
//! The synthetic-id sidecar collision across SIBLING flex containers.
//! The runtime layout walk lays each flex container's children out via
//! `lay_out_flex_with_rects_runtime`
//! (`crates/openapp-widgets/src/flex_helper.rs::lay_out_flex_with_rects_runtime`,
//! re-derived on this worktree @ ~:563/:589), which mints a per-child
//! `synthetic_widget_id(i)`
//! (`flex_helper.rs::synthetic_widget_id` @ ~:293 — `WidgetId::from_raw(i+1)`)
//! keyed by DECLARATION INDEX. Those synthetic ids key the ONE shared
//! per-window `widget_to_node` sidecar
//! (`crates/openapp-widget/src/runtime.rs` — `widget_to_node` field @ ~:244,
//! threaded through `layout_subtree` @ ~:5548). Two sibling Rows each have
//! a child #0 → `synthetic_widget_id(0)` = `from_raw(1)`, a child #1 →
//! `from_raw(2)`, etc. — the SAME synthetic ids — so the two containers'
//! children collide in the shared sidecar (Defect B).
//!
//! # What this probe pins (the band-aid-immune downstream observable)
//!
//! Lay out a parent Column holding TWO sibling Rows, each Row carrying
//! TWO Text children, in ONE `Runtime::layout`. The post-consumer
//! observable is the STORED per-grandchild `WidgetBounds`, read ONLY via
//! the CANONICAL accessor
//! [`Runtime::bounds_for_test_support`]`().get(real_id)`
//! (`runtime.rs::bounds_for_test_support` @ ~:6350 — keyed by REAL ids).
//! (NOT `bounds_snapshot_for_test`, which per Defect E enumerates the
//! synthetic `widget_to_node.keys()` and MISSES real flex-child bounds.)
//!
//! For EVERY real grandchild this probe asserts, at the band-aid-immune
//! downstream observable:
//!   (1) `bounds_for_test_support().get(real_id).is_some()` — no
//!       tombstone / missing entry; and
//!   (2) the grandchild's stored rect is geometrically CONTAINED within
//!       ITS OWN parent Row's stored rect — NOT the sibling Row's. The
//!       two Rows occupy DISJOINT vertical bands in the Column (Row 0
//!       above Row 1), so a child that picked up its sibling Row's rect
//!       (the collision symptom) lands in the wrong band and FAILS the
//!       containment check at a measured stored `Rect`, not at a
//!       compile/setup/precondition error.
//!
//! # WF1 / WF2 distinguisher
//!
//! Per Phase-4.13 ground truth this is the WF1/WF2 distinguisher: run it.
//!   - WF1 (collision corrupts bounds): a grandchild gets the sibling
//!     Row's rect / a `None` bounds entry → this probe is **RED**.
//!   - WF2 (masked on this tree by the deterministic outer-then-inner
//!     walk + Taffy `set_children` reparent semantics): every grandchild
//!     has a bounds entry inside its own Row → this probe is **GREEN**,
//!     a regression guard that pins the masking so a future change that
//!     un-masks the collision turns it RED. The report records which.
//!
//! CURRENT (broken): may collide → child gets sibling's rect / None
//! bounds (RED) OR masked (GREEN).
//! CORRECT: each real grandchild has a bounds entry inside its own Row.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Styled;
use openapp_widget::{test_support::WidgetBounds, Runtime};
use openapp_widgets::{column, row, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// Same shape as `tests/seam_layout_to_bounds.rs` /
// `tests/probe_p413_text_bounds_store.rs`: the Runtime + arena machinery
// is `!Send`/thread-affine, so every body runs on ONE dedicated worker
// thread.

use openapp_widgets_testkit::on_main;

/// Explicit font size so each Text leaf has a comfortably non-degenerate
/// intrinsic height — the two Rows then occupy two clearly disjoint
/// vertical bands and a wrong-band (sibling-rect) child is unambiguous.
const PROBE_FONT_SIZE: f32 = 20.0;

/// `true` iff `inner` is geometrically contained within `outer`
/// (with a small epsilon slop for f32 rounding at the edges).
fn contains(outer: Rect, inner: Rect) -> bool {
    const EPS: f32 = 0.5;
    let inner_right = inner.origin.x + inner.size.width;
    let inner_bottom = inner.origin.y + inner.size.height;
    let outer_right = outer.origin.x + outer.size.width;
    let outer_bottom = outer.origin.y + outer.size.height;
    inner.origin.x + EPS >= outer.origin.x
        && inner.origin.y + EPS >= outer.origin.y
        && inner_right <= outer_right + EPS
        && inner_bottom <= outer_bottom + EPS
}

/// PROBE L1 — sibling-id distinctness (intended PROBE: RED-or-GREEN
/// distinguisher).
///
/// Tree (one `Runtime::layout`, tight desktop-width viewport):
///
/// ```text
/// Column
///  ├─ Row 0  [ text("r0c0"), text("r0c1") ]
///  └─ Row 1  [ text("r1c0"), text("r1c1") ]
/// ```
///
/// Both Rows are siblings under the Column → their inline children mint
/// the SAME `synthetic_widget_id(i)` sequence and collide in the shared
/// `widget_to_node` sidecar (Defect B).
///
/// Asserts, at the band-aid-immune downstream observable:
///   (1) every real grandchild has a stored bounds entry via
///       `bounds_for_test_support().get(id)` (no tombstone), and
///   (2) each grandchild's stored rect is contained within ITS OWN Row's
///       stored rect (not the sibling Row's).
#[test]
fn probe_p413_sibling_flex_children_have_distinct_bounds_in_own_parent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer's public API: a Column of TWO sibling Rows,
            //    each Row with TWO Text leaves. ─────────────────────────
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let body = runtime.scope_run(|| {
                column()
                    .child(
                        row()
                            .child(text("r0c0").font_size(PROBE_FONT_SIZE))
                            .child(text("r0c1").font_size(PROBE_FONT_SIZE)),
                    )
                    .child(
                        row()
                            .child(text("r1c0").font_size(PROBE_FONT_SIZE))
                            .child(text("r1c1").font_size(PROBE_FONT_SIZE)),
                    )
            });

            // ── Consumer's public API: Runtime::layout(tight viewport) ─
            //
            // `Runtime::layout(viewport)` lays the root out under
            // `BoxConstraints::tight(viewport)` (runtime.rs `layout`).
            // 800×600 is roomy enough that NO flex_shrink crush (Defect A)
            // engages — the two Rows simply stack with positive height, so
            // the ONLY thing under test here is the sibling-id sidecar
            // collision (Defect B), not the over-tall-Column crush.
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 800.0,
                height: 600.0,
            });

            // ── Resolve the two Row ids (Column's direct children) ─────
            let row_ids: Vec<WidgetId> = {
                let arena = runtime.arena();
                let root = arena.get(root_id).expect("root Column exists in arena");
                let mut out = Vec::new();
                root.children(&mut out);
                out
            };
            assert_eq!(
                row_ids.len(),
                2,
                "precondition: the Column should register both sibling Rows in the \
                 arena (post-SA32 register_children walk). If this trips the probe \
                 is mis-wired — fix the SETUP, not the assertion."
            );

            // ── Resolve each Row's two grandchild (Text) ids ───────────
            // Collect per-Row so each grandchild is paired with its OWN
            // parent Row id — the distinctness check needs that pairing.
            let mut per_row_children: Vec<(WidgetId, Vec<WidgetId>)> = Vec::new();
            {
                let arena = runtime.arena();
                for (ri, row_id) in row_ids.iter().enumerate() {
                    let row_widget = arena
                        .get(*row_id)
                        .unwrap_or_else(|| panic!("Row {ri} ({row_id:?}) exists in arena"));
                    let mut kids = Vec::new();
                    row_widget.children(&mut kids);
                    assert_eq!(
                        kids.len(),
                        2,
                        "precondition: Row {ri} should register both Text children in \
                         the arena (post-SA32 register_children walk); got {} child \
                         ids. Fix the SETUP, not the assertion.",
                        kids.len()
                    );
                    per_row_children.push((*row_id, kids));
                }
            }

            // ── Post-consumer observable: STORED bounds via the
            //    CANONICAL accessor (NOT bounds_snapshot_for_test). ──────
            let bounds: &WidgetBounds = runtime.bounds_for_test_support();

            // Resolve each Row's OWN stored rect (the containing band).
            let mut row_rects: Vec<(WidgetId, Rect)> = Vec::new();
            for (ri, (row_id, _)) in per_row_children.iter().enumerate() {
                let r = bounds.get(*row_id).unwrap_or_else(|| {
                    panic!(
                        "[P4.13 L1] Row {ri} ({row_id:?}) has NO stored bounds entry \
                         via bounds_for_test_support() after Runtime::layout — a \
                         parent container must always be placed. (If this trips it is \
                         a containment-anchor failure, surfaced as a precondition.)"
                    )
                });
                assert!(
                    r.size.height > 0.0 && r.size.width > 0.0,
                    "[P4.13 L1] Row {ri} stored rect is degenerate ({r:?}); the \
                     containment band would be meaningless."
                );
                row_rects.push((*row_id, r));
            }

            // The two Row bands must be DISJOINT vertically (Column stacks
            // them) — otherwise "contained in own band" can't distinguish
            // a wrong-band child. This is a real geometry expectation on
            // THIS known tree (a vertical Column with two Rows), in scope
            // per the targeted-geometry rule.
            {
                let (_, r0) = row_rects[0];
                let (_, r1) = row_rects[1];
                let r0_bottom = r0.origin.y + r0.size.height;
                assert!(
                    r1.origin.y + f32::EPSILON >= r0_bottom,
                    "[P4.13 L1] the two sibling Rows must occupy disjoint vertical \
                     bands in the Column (Row 0 above Row 1): Row 0 bottom = {:.3} \
                     (origin.y {:.3} + height {:.3}) but Row 1 origin.y = {:.3}. If \
                     the Rows themselves overlap, the per-child distinctness check \
                     below can't witness a sibling-rect swap — this is a \
                     containment-precondition failure.",
                    r0_bottom,
                    r0.origin.y,
                    r0.size.height,
                    r1.origin.y
                );
            }

            // ── (1) + (2) the band-aid-immune observables, per child ───
            for (ri, (_own_row_id, kids)) in per_row_children.iter().enumerate() {
                let own_row_rect = row_rects[ri].1;
                // The SIBLING Row's rect (the rect a collision would
                // wrongly hand this child) — used only to sharpen the
                // failure message.
                let sibling_row_rect = row_rects[1 - ri].1;

                for (ci, kid) in kids.iter().enumerate() {
                    // (1) No tombstone: a stored bounds entry must exist
                    //     for every REAL grandchild id.
                    let kr = bounds.get(*kid).unwrap_or_else(|| {
                        panic!(
                            "[P4.13 L1] grandchild Row{ri}-child{ci} (real WidgetId={}) \
                             has NO stored bounds entry via bounds_for_test_support() \
                             after Runtime::layout. Defect B: the synthetic-id sidecar \
                             collision across the two sibling Rows dropped this real \
                             child's rect (tombstone). This FAILS at the missing \
                             stored-bounds observable, not at a proxy.",
                            kid.raw().get()
                        )
                    });

                    // (2) Containment in OWN band: the grandchild rect
                    //     must sit inside its OWN Row's rect, not the
                    //     sibling Row's. A collision that handed this
                    //     child the sibling Row's rect lands it in the
                    //     wrong (disjoint) band → containment FAILS at a
                    //     measured stored `Rect`.
                    let in_own = contains(own_row_rect, kr);
                    let in_sibling = contains(sibling_row_rect, kr);
                    assert!(
                        in_own,
                        "[P4.13 L1] grandchild Row{ri}-child{ci} (real WidgetId={}) \
                         stored rect {kr:?} is NOT contained within its OWN parent \
                         Row {ri} rect {own_row_rect:?} (contained in sibling Row \
                         {}'s rect {sibling_row_rect:?} instead = {in_sibling}). \
                         Defect B: the synthetic-id sidecar collision across the two \
                         sibling Rows gave this child the sibling container's \
                         geometry. CORRECT: each real grandchild is placed inside its \
                         own parent Row.",
                        kid.raw().get(),
                        1 - ri
                    );
                }
            }
        });
    })
}
