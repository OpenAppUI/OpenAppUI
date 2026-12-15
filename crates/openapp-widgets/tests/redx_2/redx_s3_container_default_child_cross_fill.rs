//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ GREENED BY sizing-ssot-21 (2026-08-06, per INDEX R2) — now a        ║
//! ║ STANDING REGRESSION PIN for the bare-`container()` child fill.      ║
//! ║                                                                    ║
//! ║ Authored citing entry S3 (cross-axis default flip); INDEX R2 moved  ║
//! ║ the `FillContainer.align: Option<Alignment>` regime ownership to    ║
//! ║ Card **-21**, which greened this witness: `align: None` (no         ║
//! ║ `.align()`) ⇒ child-facing `align_items: Stretch` + the sole-child  ║
//! ║ `flex_grow: 1` base. Under the merged -21 contract the bare         ║
//! ║ container fills its sole hug-natural child on BOTH axes, so the     ║
//! ║ original "width STAYS hug" companion arm INVERTED to `width ==      ║
//! ║ content box` (flip-to-new-contract per R2 — recorded in the INDEX,  ║
//! ║ redundant-by-design with `behav_s2_container_child_fills_both_axes`).║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # The observable (band-aid-immune, AP#15)
//!
//! Every quantity asserted here is a SOLVED absolute `Rect` pulled from the
//! production `WidgetBounds` sidecar (`Runtime::bounds_for_test_support`) —
//! the very sidecar paint / hit-test consume — after a real connected
//! `Runtime::layout(...)`. Never a return value, a trace, a `NextWake`, or a
//! source grep.
//!
//! Fixture: `row().align(Start).child( container().height(Px(200))
//! .child(test_box(60, 40)) )` at a 600×500 viewport. The inner `container()`
//! is BARE — no `.align(..)`, no `.fill()` — and carries a DEFINITE
//! `.height(200)` (honored as a non-root cross extent — proven live by the
//! sibling `CSZ-1` witness `seam_p66_shadow_sizing_main_axis.rs`). Its sole
//! child is HUG-NATURAL on the cross axis: a `test_box(60, 40)` reports a
//! fixed 40-px height and declares NO definite height of its own.
//!
//! A `Container` is a `Row`-flex internally (its MAIN axis is HORIZONTAL, its
//! CROSS axis is VERTICAL). The spec-mandated behavior (flexbox parity, owner
//! ruling 2026-08-05): a definite-height container must STRETCH a hug-natural
//! child to fill its content-box height. So the child's COMMITTED Rect height
//! must equal the container's content-box height (≈ 200, padding 0).
//!
//! **Was RED at exactly that child-height assertion** (the child committed
//! ≈ 40, its hug-natural height, NOT ≈ 200) until sizing-ssot-21 landed the
//! `align: None` ⇒ `Stretch` regime. The companion arm originally pinned the
//! MAIN axis (width) STAYS hug (≈ 60) to prove a cross-ONLY flip; under the
//! merged -21 contract (both-axes fill for a bare container's sole
//! hug-natural child) it is re-blessed to `width == content box` (the
//! sole-child `flex_grow: 1` base fills the Row-flex main axis).
//!
//! # Gap (file:line — re-derived comment-stripped on the current tree @ HEAD)
//!
//! The bare-container child anchor is hardcoded to `Start` on the cross axis:
//!   - `crates/openapp-widgets/src/container.rs:492` — the `Container`
//!     constructor defaults `align: Alignment::TopLeft`;
//!   - `crates/openapp-widget/src/shadow.rs:3740` — the `C::FillContainer`
//!     reconciler arm resolves `let (child_align_items, _) =
//!     fill_align_to_taffy(align)`, and `fill_align_to_taffy(TopLeft)` returns
//!     `(AlignItems::Start, JustifyContent::Start)` (shadow.rs:7008);
//!   - `crates/openapp-widget/src/shadow.rs:3790` — that arm stamps
//!     `align_items: Some(child_align_items)` (= `Start`) onto the container's
//!     taffy node. `align_items: Start` on the `Row`-flex container leaves a
//!     hug-natural child at its intrinsic cross (vertical) extent — the child
//!     hugs its 40-px height instead of stretching to the 200-px content box.
//!
//! # Why this is RED (not a band-aid-able compile / setup / proxy error)
//!
//! The witness COMPILES today (it names only shipped public API — `container`,
//! `row`, `test_box`, `Runtime`, `bounds_for_test_support`). It drives the
//! real connected production solve and reads the same committed geometry paint
//! consumes. A missing sidecar entry is a PRECONDITION panic (the solve never
//! reached the node), never the size observable, so the failure lands at the
//! genuine downstream child-height assertion. The EPS window (0.5 px) is far
//! narrower than the ≈ 160-px gap between hug (40) and stretch (200), so no
//! band-aid greens it short of the real cross-fill wiring.
//!
//! # Production mechanism it greened on (AP#18 revert-replay)
//!
//! Card **sizing-ssot-21** (per INDEX R2): the `FillContainer` contribution's `align` field
//! (`crates/openapp-widget/src/layout.rs:531`) becomes
//! `Option<openapp_geo::Alignment>` with the NEW `Container` default `None`
//! (`container.rs:492`). The `C::FillContainer` arm's `None` branch
//! (`shadow.rs:3740`/`:3790`) then stamps child-facing `align_items: Stretch`
//! (+ `justify_content: Start`); `Some(a)` maps to `fill_align_to_taffy(a)`
//! exactly as today. `align_items: Stretch` on the container node directly
//! governs the child's committed cross-axis Rect extent in the connected
//! solve — the child stretches to 200, greening the assertion. Reverting the
//! S3 flip (restoring the `Start` default / dropping the `None`→`Stretch`
//! branch) re-REDs it: the child hugs its 40-px height again.
//!
//! The sanctioned OPT-OUTS (all already wired, none re-introducing the bug)
//! keep the child hugging: explicit `.align(Alignment::TopLeft)` on the
//! Container, a child `.align_self(Start)` overlay, or a declared cross extent
//! on the child (a definite child height defeats Stretch, shadow.rs ~2062).
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken / invert the assertions.
//!
//! Committed AP#15 acceptance witness, GREENED by sizing-ssot-21's real
//! wiring (per INDEX R2) — now a standing regression pin on the bare-container
//! child-fill contract (read `docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! § "RED tests are the point — branch-housed reds gate the merge").
//!
//! # Registry
//!
//! `docs/build/sizing-ssot/INDEX.md` (RED-test registry; entry S3). Sibling
//! behavioral harness: `tests/seam_p66_shadow_sizing_main_axis.rs`.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test redx_s3_container_default_child_cross_fill
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{Runtime, Sizable, WidgetArena};
use openapp_widgets::{container, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point `Rect` comparisons (logical px). The fixture
/// is even-integral by construction (taffy whole-pixel rounding is the
/// identity here), so a 0.5-px window never admits a real regression: the
/// pinned signal diverges by ≈ 160 px from the bug (hug 40 vs stretch 200).
const EPS: f32 = 0.5;

/// A viewport STRICTLY larger than every declared box on both axes.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};

/// Container's declared (definite) height — its content-box height, since the
/// bare container carries zero padding.
const CONTAINER_H: f32 = 200.0;

/// The child's intrinsic (hug-natural) size. Its 40-px height is far below the
/// 200-px content box, so hug (40) vs cross-fill (200) is unmistakable.
const CHILD_W: f32 = 60.0;
const CHILD_H: f32 = 40.0;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Read a widget's resolved ABSOLUTE rect from the production `WidgetBounds`
/// sidecar. A missing entry is a PRECONDITION failure (the solve never reached
/// the node), NOT the size observable.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "S3 cross-fill witness — node `{label}` (id {raw}) has NO entry in \
             the WidgetBounds sidecar after Runtime::layout(...). The connected \
             solve did not reach this widget (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

/// Pre-order traversal of every reachable `WidgetId`.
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

/// Find the single node carrying `type_name`. Panics unless exactly one.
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
        "S3 cross-fill witness — expected exactly one `{type_name}` node; found \
         {n}. (Precondition failure.)",
        n = matches.len(),
    );
    matches[0]
}

/// **THE GAP.** A bare `container().height(200)` with a hug-natural child must
/// commit that child's Rect height EQUAL to the container's content-box height
/// (flexbox-parity cross-fill, owner ruling 2026-08-05). Today
/// `fill_align_to_taffy(TopLeft)` stamps `align_items: Start`
/// (shadow.rs:3740/:3790), so the child hugs its 40-px intrinsic height —
/// RED at the child-height assertion.
#[test]
fn bare_container_stretches_hug_child_to_content_box_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x53_00_01);
            // The inner container is BARE — no `.align`, no `.fill` — with a
            // DEFINITE height and a single hug-natural child. Wrapped in a Row
            // (align Start, pinned) so the container is a NON-root flex child
            // whose declared height is honored as the Row's cross extent.
            let view = rt.scope_run(|| {
                row().align(AlignItems::Start).child(
                    container()
                        .height(Dimension::Px(CONTAINER_H))
                        .body(test_box(CHILD_W, CHILD_H)),
                )
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let container_id = single_node_of_type(&rt.arena(), root, "Container");
            let child_id = single_node_of_type(&rt.arena(), root, "TestBox");

            let container_rect = bounds_of(&rt, container_id, "s3-container");
            let child_rect = bounds_of(&rt, child_id, "s3-hug-child");

            // Precondition: the container's declared height is honored, so its
            // content box (height, padding 0) is a genuine 200-px extent the
            // child could fill. (Proven live by CSZ-1; asserted here so the
            // primary claim is non-vacuous.)
            assert!(
                (container_rect.size.height - CONTAINER_H).abs() <= EPS,
                "S3 precondition — the bare container's declared .height({CONTAINER_H}) \
                 must be honored as a non-root cross extent. rect = {container_rect:?}",
            );

            // Content-box height = border-box height − vertical padding (0 on a
            // bare container). This is the extent the child MUST fill.
            let content_box_h = container_rect.size.height; // padding == 0

            // ── THE GAP (RED today) ──────────────────────────────────────────
            // The hug-natural child's COMMITTED height must equal the
            // container's content-box height (cross-fill). RED today: it commits
            // ≈ CHILD_H (40) because `align_items: Start` leaves it hugging.
            assert!(
                (child_rect.size.height - content_box_h).abs() <= EPS,
                "S3 — a bare container().height({CONTAINER_H}) must STRETCH its \
                 hug-natural child to the content-box height ({content_box_h}), NOT \
                 leave it hugging its intrinsic {CHILD_H}px. A measured ≈{CHILD_H} \
                 means the FillContainer arm stamped `align_items: Start` \
                 (fill_align_to_taffy(TopLeft), shadow.rs:3740/:3790) instead of \
                 `Stretch`. child rect = {child_rect:?}",
            );

            // Non-vacuous floor: the child height must be strictly ABOVE its
            // hug-natural intrinsic — a stretch actually happened.
            assert!(
                child_rect.size.height > CHILD_H + EPS,
                "S3 (non-vacuous) — the committed child height ({h}) must be \
                 strictly above its intrinsic {CHILD_H}px hug. child rect = {child_rect:?}",
                h = child_rect.size.height,
            );

            // ── Companion (re-blessed at sizing-ssot-21, per INDEX R2 —
            //    flip-to-new-contract, never weaken). Originally this arm
            //    pinned "width STAYS hug ≈ CHILD_W" to prove a cross-ONLY
            //    flip; the merged -21 contract is BOTH-axes fill for a bare
            //    container's sole hug-natural child, so the child's MAIN axis
            //    (width, the Row-flex Container's horizontal) must now equal
            //    the container's content-box width (padding 0) — the
            //    sole-child `flex_grow: 1` base at work. Redundant-by-design
            //    with `behav_s2_container_child_fills_both_axes`. ────────────
            let content_box_w = container_rect.size.width; // padding == 0
            assert!(
                (child_rect.size.width - content_box_w).abs() <= EPS,
                "-21 (both-axes fill) — the child's MAIN axis (width) must FILL \
                 the container's content-box width ({content_box_w}); a value \
                 near the intrinsic {CHILD_W} means the sole-child flex_grow: 1 \
                 base was dropped. child rect = {child_rect:?}",
            );
            // Non-vacuous floor: the fill is a genuine stretch past the
            // intrinsic hug (the content box strictly exceeds CHILD_W).
            assert!(
                child_rect.size.width > CHILD_W + EPS,
                "-21 (non-vacuous) — the committed child width ({w}) must be \
                 strictly above its intrinsic {CHILD_W}px hug. child rect = {child_rect:?}",
                w = child_rect.size.width,
            );
        });
    });
}
