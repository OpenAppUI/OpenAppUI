//! **P4.13 COVERAGE PROBE [layout/bounds] — nested-container hit-routing
//! through a REAL production layout: padding-gutter routes to the container,
//! child interior routes to the child.**
//!
//! # Seam under test
//!
//! Two seams, exercised together end-to-end:
//!
//!   1. `crates/openapp-widget/src/hit_test.rs` `visit` child recursion
//!      (`~:195`, re-derived on this worktree): the recursive visitor pushes
//!      a hit id, then descends into `widget.children()` (reverse-iterated)
//!      and short-circuits on the first child that claims the point; the
//!      path's tail is always the innermost hit. Reached through the public
//!      `openapp_widget::test_support::hit_test(arena, bounds, root, point)`
//!      shim (`lib.rs ~:374`), the same entry point the runtime's
//!      `dispatch_event` uses (`runtime.rs` numerous call sites).
//!
//!   2. `crates/openapp-widgets/src/container.rs`
//!      `Container::__lay_out_children` (`~:529-626`): the single child is
//!      placed at `Rect::new(self.padding.left, self.padding.top,
//!      child_size.width, child_size.height)` — origin offset INWARD by the
//!      configured padding, sized to the child's measured intrinsic. This
//!      leaves a PADDING GUTTER: a band that lies inside the Container's own
//!      bounds but OUTSIDE the inset child's bounds.
//!
//! Both run through the full production `Runtime::layout(viewport)` path; the
//! resolved per-widget rects are read via the CANONICAL accessor
//! `Runtime::bounds_for_test_support()` (`runtime.rs ~:6350` — NOT the
//! corrupted `bounds_snapshot_for_test`, DEFECT E, which enumerates synthetic
//! `widget_to_node` keys and omits real flex-child ids).
//!
//! # What this probe asserts (meaningful correctness, band-aid-immune)
//!
//! Tree: a `Column` root → a padded `Container` → a single intrinsic-sized
//! `Text` leaf (1 + 1 + 1 = 3 real arena widgets, giving a genuine 3-level
//! ancestor chain `[root, container, child]`).
//!
//!   * **CHILD INTERIOR routes to the child.** A point at the resolved
//!     child rect's CENTER hit-tests to a path whose `last()` is the CHILD
//!     id, whose body `contains()` the CONTAINER id, and whose `first()` is
//!     the ROOT (Column) id. The hit-test recursion descended all the way
//!     through the production container into the inset child.
//!
//!   * **PADDING GUTTER routes to the container (NOT the child).** A point in
//!     the top-left padding gutter — inside the Container's resolved rect but
//!     strictly OUTSIDE the inset child's rect — hit-tests to a path whose
//!     `last()` is the CONTAINER id (the recursion entered the container but
//!     NO child claimed the point) and which does NOT contain the child id.
//!
//! This distinguishes "hits the container background" from "hits the inset
//! child": the padding inset is hit-test-OBSERVABLE through the real layout.
//! It is NOT vacuous and NOT a proxy — both assertions read the FINAL stored
//! geometry of REAL widgets and compute the routed path through the
//! production hit-test recursion. A regression that dropped the padding
//! offset (child placed at the container origin, filling it) would make the
//! gutter point land on the child and FAIL the gutter assertion; a
//! regression that failed to descend into the container would make the child
//! center stop at the container and FAIL the interior assertion.
//!
//! # DEDUP (existing suite checked; this is a genuine gap)
//!
//!   * `crates/openapp-widget/src/hit_test.rs` inline tests
//!     `two_level_tree_returns_root_then_target` +
//!     `child_outside_parent_is_not_hit_tested` build a SYNTHETIC arena +
//!     bounds by hand (`spawn_leaf` / `spawn_with_children`) — no production
//!     layout, no Container, no padding gutter. They prove the recursion
//!     shape on a hand-rolled tree, not routing through a real padded
//!     container.
//!   * `crates/openapp-widgets/tests/probe_p413_layout_container_padding_inset.rs`
//!     (probe L3) asserts the inset GEOMETRY (child origin == (PAD, PAD),
//!     size == intrinsic) but never HIT-TESTS — it does not exercise the
//!     gutter-vs-child routing at all.
//!   * No existing test drives a production-layout Container and hit-routes a
//!     gutter point versus a child-interior point. This probe fills exactly
//!     that gap.
//!
//! # POSITIVE-PATH / GREEN-IF-CORRECT
//!
//! The inset child + container-routed gutter is the CORRECT behavior
//! (post-`0a55eda` AP#15 fix is live). This SHOULD be GREEN and stands as a
//! routing regression guard. If either routing assertion FAILS it surfaces a
//! NEW defect beyond the known set — a valid band-aid-immune RED witness
//! (record, do NOT fix, do NOT weaken, do NOT `#[ignore]`).

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::test_support::hit_test;
use openapp_widget::Runtime;
use openapp_widgets::{column, container, text};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Font size shared by the shaping oracle and the Text child under test so
/// both shaping paths take an identical `(text, font_size, color)` triple.
const FONT_SIZE: f32 = 14.0;

/// Opaque black, pinned so both shaping paths agree on the color channel.
const BLACK: Color = Color::rgb(0, 0, 0);

/// Short single-line body — fits on one line at natural width, so the
/// intrinsic is roughly one line-height tall, comfortably smaller than the
/// padded container so the gutter band is non-degenerate.
const CHILD_TEXT: &str = "Inset child — routing";

/// Uniform padding (logical px). Large enough that the top-left gutter band
/// is unambiguously wider than any sub-pixel rounding, so a gutter point sits
/// strictly inside the container yet strictly outside the inset child.
const PAD: f32 = 24.0;

/// Mint a per-test `Runtime` with a unique window id for isolation under the
/// shared singleton worker scope.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's resolved bounds rect via the CANONICAL accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test`, DEFECT E).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 cov — widget `{label}` (id {id_raw}) has NO entry in the \
                 WidgetBounds sidecar after Runtime::layout. The production layout \
                 walk did not reach this widget.",
                id_raw = id.raw().get(),
            )
        })
}

/// The single registered child id of `parent` via the canonical
/// `Widget::children` walk (asserts exactly one).
fn only_child(runtime: &Runtime, parent: WidgetId, parent_label: &str) -> WidgetId {
    let mut kids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(parent)
        .unwrap_or_else(|| panic!("P4.13 cov — {parent_label} must be in the arena after layout"))
        .children(&mut kids);
    assert_eq!(
        kids.len(),
        1,
        "P4.13 cov — {parent_label} must enumerate exactly ONE registered child after \
         Runtime::layout; found {found}. Fix the SETUP, not the assertion.",
        found = kids.len(),
    );
    kids[0]
}

/// PROBE — padding-gutter-vs-child hit-routing through a production layout.
///
/// ```text
/// Column (root)
///  └─ Container  (padding = 24 all sides)
///       └─ Text("Inset child — routing")   ← inset by (PAD, PAD)
/// ```
///
/// A point at the child-rect center routes to `[root, container, child]`
/// (tail == child); a point in the container's top-left padding gutter routes
/// to a path with tail == container (NO child).
#[test]
fn padding_gutter_routes_to_container_child_interior_routes_to_child() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Shaping oracle: the child's TRUE single-line intrinsic
            //    size. If the host font collection yields zero-size glyph
            //    metrics there is no inset child to route to and the gutter
            //    seam cannot be witnessed — HOST-CAPABILITY skip (NOT a
            //    success-faking weakening).
            let engine = TextLayoutEngine::new();
            let style = TextStyle::plain(FONT_SIZE, BLACK);
            let intrinsic = engine
                .layout(
                    CHILD_TEXT,
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size();
            if intrinsic.height <= 1.0 || intrinsic.width <= 1.0 {
                eprintln!(
                    "P4.13 cov INCONCLUSIVE on this host: Text intrinsic size ≈ 0 \
                     ({intrinsic:?}). Host font collection likely yields zero-size \
                     glyph metrics; the padding-gutter hit-routing seam cannot be \
                     witnessed here. Re-run on a host with system fonts."
                );
                return;
            }

            // ── GENEROUS viewport — no flex-shrink crush (DEFECT A cannot
            //    fire); the Column root sizes its single Container child to a
            //    large rect, so the inset child sits well within a wide
            //    padding gutter.
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };

            let pad = Insets {
                top: PAD,
                right: PAD,
                bottom: PAD,
                left: PAD,
            };
            // Column root → padded Container → intrinsic-sized Text leaf.
            // The Column root gives a genuine 3-level ancestor chain so the
            // routed path's first() (root) is DISTINCT from the container.
            let mut runtime = make_runtime(0x0413_C047);
            let root = runtime.scope_run(|| {
                column().child(
                    container()
                        .padding(pad)
                        .body(text(CHILD_TEXT).font_size(FONT_SIZE).color(BLACK)),
                )
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            // ── Locate the real ids via the canonical children walk.
            let container_id = only_child(&runtime, root_id, "Column root");
            let child_id = only_child(&runtime, container_id, "Container");

            let root_rect = bounds_of(&runtime, root_id, "Column root");
            let container_rect = bounds_of(&runtime, container_id, "Container");
            let child_rect = bounds_of(&runtime, child_id, CHILD_TEXT);

            // ── SETUP INVARIANTS (defeat vacuity) ──────────────────────────
            // The child must be strictly inset within the container so a
            // top-left gutter band of positive width exists on both axes.
            assert!(
                child_rect.origin.x > container_rect.origin.x + 1.0
                    && child_rect.origin.y > container_rect.origin.y + 1.0,
                "P4.13 cov SETUP — the child must be strictly inset within the \
                 container so a top-left padding gutter exists.\n\
                   container rect : {container_rect:?}\n\
                   child rect     : {child_rect:?}\n\
                 If the child origin coincides with the container origin the gutter \
                 is degenerate and the routing distinction is unobservable (this is \
                 itself the dropped-padding regression — record as RED)."
            );
            // The container must be strictly larger than the child so the
            // gutter exists AND the child center is genuinely interior.
            assert!(
                container_rect.size.width > child_rect.size.width + 1.0
                    && container_rect.size.height > child_rect.size.height + 1.0,
                "P4.13 cov SETUP — the container must be strictly larger than its \
                 inset child so the gutter band is non-degenerate.\n\
                   container rect : {container_rect:?}\n\
                   child rect     : {child_rect:?}"
            );

            // ── ASSERTION 1 — CHILD INTERIOR routes to the child ───────────
            // A point at the resolved child rect CENTER. The hit-test
            // recursion must descend root → container → child.
            let child_center = openapp_geo::space::Point::new(
                child_rect.origin.x + child_rect.size.width / 2.0,
                child_rect.origin.y + child_rect.size.height / 2.0,
            );
            // Center must be a genuine interior point of the child (defeats a
            // boundary-rounding false read of the half-open `contains`).
            assert!(
                child_rect.contains(child_center),
                "P4.13 cov SETUP — computed child center {child_center:?} is not \
                 inside the child rect {child_rect:?} (degenerate child)."
            );

            let interior_path = hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root_id,
                // No transforms/scroll in this fixture: native input equals the canonical probe.
                openapp_geo::Point::new(child_center.x, child_center.y),
            );

            assert_eq!(
                interior_path.last().copied(),
                Some(child_id),
                "P4.13 cov — CHILD-INTERIOR routing FAILED.\n\
                 \n\
                 A point at the child rect center {child_center:?} should route to a \
                 path whose TAIL is the CHILD (the recursion descends all the way \
                 through the production padded Container into the inset child), but the \
                 tail was {got:?}.\n\
                 \n\
                   routed path    : {interior_path:?}\n\
                   root  id       : {root_raw}\n\
                   container id   : {cont_raw}\n\
                   child id       : {child_raw}\n\
                   child rect     : {child_rect:?}\n\
                 \n\
                 hit_test.rs::visit (~:195) must descend through Container::children() \
                 into the child. If the tail stops at the container, the recursion \
                 failed to enter the child — a NEW defect (record RED, do NOT fix).",
                got = interior_path.last().copied(),
                root_raw = root_id.raw().get(),
                cont_raw = container_id.raw().get(),
                child_raw = child_id.raw().get(),
            );
            assert!(
                interior_path.contains(&container_id),
                "P4.13 cov — CHILD-INTERIOR routing: the routed path \
                 {interior_path:?} for the child-center point must CONTAIN the \
                 container id ({cont_raw}) — the chain must pass THROUGH the \
                 production container, not bypass it.",
                cont_raw = container_id.raw().get(),
            );
            assert_eq!(
                interior_path.first().copied(),
                Some(root_id),
                "P4.13 cov — CHILD-INTERIOR routing: the routed path \
                 {interior_path:?} must START at the ROOT (Column) id ({root_raw}); \
                 the full ancestor chain is [root, container, child].",
                root_raw = root_id.raw().get(),
            );
            // Pin the exact 3-level chain (strongest correctness statement).
            assert_eq!(
                interior_path,
                vec![root_id, container_id, child_id],
                "P4.13 cov — CHILD-INTERIOR routing: expected the exact ancestor \
                 chain [root, container, child] = [{root_raw}, {cont_raw}, \
                 {child_raw}] but got {interior_path:?}.",
                root_raw = root_id.raw().get(),
                cont_raw = container_id.raw().get(),
                child_raw = child_id.raw().get(),
            );

            // ── ASSERTION 2 — PADDING GUTTER routes to the container ───────
            // A point in the top-left padding gutter: inside the container
            // rect, strictly OUTSIDE the inset child rect. Place it halfway
            // into the gutter band on both axes (between the container origin
            // and the child origin).
            let gutter_point = openapp_geo::space::Point::new(
                (container_rect.origin.x + child_rect.origin.x) / 2.0,
                (container_rect.origin.y + child_rect.origin.y) / 2.0,
            );
            // Defeat vacuity: the gutter point MUST be inside the container
            // and MUST NOT be inside the child — otherwise the routing
            // distinction is meaningless.
            assert!(
                container_rect.contains(gutter_point),
                "P4.13 cov SETUP — gutter point {gutter_point:?} must lie inside the \
                 container rect {container_rect:?}."
            );
            assert!(
                !child_rect.contains(gutter_point),
                "P4.13 cov SETUP — gutter point {gutter_point:?} must lie OUTSIDE the \
                 inset child rect {child_rect:?}; otherwise it is not a gutter point."
            );

            let gutter_path = hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root_id,
                // No transforms/scroll in this fixture: native input equals the canonical probe.
                openapp_geo::Point::new(gutter_point.x, gutter_point.y),
            );

            assert_eq!(
                gutter_path.last().copied(),
                Some(container_id),
                "P4.13 cov — PADDING-GUTTER routing FAILED.\n\
                 \n\
                 A point in the top-left padding gutter {gutter_point:?} (inside the \
                 container, OUTSIDE the inset child) should route to a path whose TAIL \
                 is the CONTAINER (the recursion entered the container but NO child \
                 claimed the point), but the tail was {got:?}.\n\
                 \n\
                   routed path    : {gutter_path:?}\n\
                   root  id       : {root_raw}\n\
                   container id   : {cont_raw}\n\
                   child id       : {child_raw}\n\
                   container rect : {container_rect:?}\n\
                   child rect     : {child_rect:?}\n\
                 \n\
                 If the tail is the CHILD, the padding inset was NOT observed in \
                 hit-routing — the child was placed at the container origin (filling \
                 it) instead of inset by padding (DEFECT: dropped padding offset). \
                 Record the RED witness; do NOT fix, do NOT weaken.",
                got = gutter_path.last().copied(),
                root_raw = root_id.raw().get(),
                cont_raw = container_id.raw().get(),
                child_raw = child_id.raw().get(),
            );
            assert!(
                !gutter_path.contains(&child_id),
                "P4.13 cov — PADDING-GUTTER routing: the routed path {gutter_path:?} \
                 for the gutter point must NOT contain the child id ({child_raw}) — a \
                 gutter point that reaches the inset child means the inset is not \
                 hit-test-observable (dropped-padding regression). Record RED.",
                child_raw = child_id.raw().get(),
            );
            assert_eq!(
                gutter_path,
                vec![root_id, container_id],
                "P4.13 cov — PADDING-GUTTER routing: expected the chain to stop at \
                 the container [root, container] = [{root_raw}, {cont_raw}] but got \
                 {gutter_path:?}.",
                root_raw = root_id.raw().get(),
                cont_raw = container_id.raw().get(),
            );

            // Sanity: the root rect must contain BOTH probe points (the
            // Column root spans the viewport), so neither assertion above is
            // a false negative from a too-small root.
            assert!(
                root_rect.contains(child_center) && root_rect.contains(gutter_point),
                "P4.13 cov SETUP — root rect {root_rect:?} must contain both probe \
                 points; otherwise hit_test would short-circuit at the root."
            );
        });
    });
}
