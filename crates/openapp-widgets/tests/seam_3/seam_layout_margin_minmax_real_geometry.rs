#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ WAVE-3b SEAM — band-aid-immune layout witnesses for the           ║
//! ║ `LayoutStyle` (margin / min / max) feature. AP#18 revert-replay   ║
//! ║ teeth: each test's neuter reverts the corresponding `shadow.rs`   ║
//! ║ stamp (margin / compose_min / max).                                ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken EPS / fixtures.   ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # What these witnesses pin (SOLVED rects, never source strings)
//!
//! Five behavioural `#[test]`s drive the PRODUCTION connected solve
//! (`Runtime::layout(viewport)` → `crate::shadow::ShadowTree::reconcile`
//! reads each widget's `Widget::layout_style()` → the connected
//! `compute_layout_with_measure`) and read back the resolved per-`WidgetId`
//! absolute rects via `Runtime::bounds_for_test_support()` — the very
//! `WidgetBounds` sidecar the paint / hit-test passes consume, NOT a helper
//! return value, a trace, or a grep. Every assertion is measured Rect
//! geometry under EPS 0.5 over even-integral fixtures with `test_box`
//! leaves (a fixed-intrinsic `flex_grow 0 / flex_shrink 0` leaf), so taffy's
//! whole-pixel rounding is the identity on the fixtures and any genuine
//! divergence is ≥ 1 px.
//!
//! - **W1 MARGIN** — a leading margin offsets the SOLVED child's absolute
//!   origin by exactly the margin (horizontal in a Row, plus a vertical
//!   twin in a Column). Neuter: revert the `shadow.rs` margin stamp →
//!   the child no longer shifts → RED.
//! - **W2 MIN clamps up** — the council BLOCKING-FIX cell. `container()`
//!   emits a GROW-FILL (`flex_grow 1`, `shadow.rs:1298`), so a FILL child
//!   in a Row can reach a target width via its grow share and FALSE-GREEN
//!   without the min stamp. The fixture pins the grow budget so the child's
//!   grow share is PROVABLY ≪ the declared `min_width(Px(120))` AND below
//!   any content floor (empty containers measure ~0), so ONLY the min
//!   stamp can produce a 120 px child. The width budget is documented in
//!   the test body. Neuter: revert the `shadow.rs` `compose_min` stamp →
//!   the child resolves to its 80 px grow share → RED.
//! - **W3 MAX clamps down** — a FILL child that would grow to ~300 px is
//!   capped to `max_width(Px(100))`; the freed space lands on a sibling.
//!   Neuter: revert the `shadow.rs` max stamp → the child grows past 100 →
//!   RED.
//! - **W4 MARGIN does NOT inherit** — an outer `container().margin(left:30)`
//!   shifts the outer box, but the inner child is NOT ADDITIONALLY shifted
//!   by 30 relative to its parent's content origin (guards the no-cascade
//!   decision). Neuter: were margin made to inherit, the inner child would
//!   pick up a second +30 → RED.
//! - **W5 capstone** — for a Row mixing a margined + a min-clamped + a
//!   max-clamped child, the LIVE committed bounds EQUAL the
//!   `Runtime::shadow_parity_report_for_test` connected-solve rect set
//!   (connected-vs-live parity), and one styled paint of the same tree
//!   renders without panic. Neuter: revert ANY of the three stamps → at
//!   least one live rect diverges from the parity report → RED.
//!
//! # COMPILE NOTE
//!
//! This file COMPILES only after W1 + W2 land — it names the PINNED
//! interface (`Container::margin()` / `Container::min_width()` /
//! `Container::max_width()` taking `openapp_style::Dimension`, and the
//! `Widget::layout_style()` trait method). That is BY DESIGN: it is
//! authored against the pinned interface and is the acceptance gate for it.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --test seam_layout_margin_minmax_real_geometry
//! ```

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{Runtime, Sizable};
use openapp_widgets::{column, container, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point Rect comparisons (logical px). Every
/// fixture is even-integral by construction (taffy's whole-pixel rounding
/// is the identity), so a 0.5 px window never admits a real regression: a
/// dropped margin/min/max miss is ≥ 20 px on these fixtures.
const EPS: f32 = 0.5;

/// Mint a per-test `Runtime` with a distinct window seed.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order).
fn collect_preorder(rt: &Runtime, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(w) = rt.arena().get(root) {
        w.children(&mut child_ids);
    }
    for id in child_ids {
        collect_preorder(rt, id, out);
    }
}

/// Read a widget's resolved ABSOLUTE rect from the production
/// `WidgetBounds` sidecar (`bounds_for_test_support`). A missing entry is a
/// precondition failure (the solve never reached the leaf).
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "W3b layout-seam — leaf `{label}` (id {raw}) has NO entry in the \
             WidgetBounds sidecar after Runtime::layout(...). The connected \
             solve did not reach this widget.",
            raw = id.raw().get(),
        )
    })
}

/// Direct children of `root` in declaration order.
fn children_of(rt: &Runtime, root: WidgetId) -> Vec<WidgetId> {
    let mut kids: Vec<WidgetId> = Vec::new();
    rt.arena()
        .get(root)
        .expect("root present in arena")
        .children(&mut kids);
    kids
}

// ─────────────────────────────────────────────────────────────────────────
// W1 — MARGIN offsets the solved child (horizontal + a vertical twin).
// ─────────────────────────────────────────────────────────────────────────

/// A leading margin shifts the SOLVED child's absolute origin by EXACTLY
/// the margin on the relevant axis. The reference is the SAME tree with NO
/// margin: the margined child's origin must equal the un-margined child's
/// origin PLUS the margin, with identical resolved size. Reading the delta
/// against the no-margin baseline makes the witness immune to the leaf's
/// content size and to any container inset — only the margin stamp can
/// produce the shift.
#[test]
fn margin_offsets_solved_child_horizontal_and_vertical() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Even-integral fixtures; test_box is a fixed-intrinsic
            // flex_grow 0 / flex_shrink 0 leaf, so it neither grows nor
            // shrinks and sits at the container's content origin.
            const LEAF_W: f32 = 40.0;
            const LEAF_H: f32 = 20.0;
            const MARGIN_X: f32 = 30.0;
            const MARGIN_Y: f32 = 24.0;
            const VIEW: Size = Size {
                width: 400.0,
                height: 300.0,
            };

            // ── HORIZONTAL: Row child with a LEFT margin. Baseline (no
            //    margin) vs margined, identical otherwise.
            let baseline_origin_x = {
                let mut rt = make_runtime(0x3B_00_01);
                let r = rt.scope_run(|| row().child(test_box(LEAF_W, LEAF_H)));
                let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
                rt.set_root(root);
                rt.layout(VIEW);
                let kid = children_of(&rt, root)[0];
                bounds_of(&rt, kid, "baseline-row-child").origin.x
            };

            let margined = {
                let mut rt = make_runtime(0x3B_00_02);
                let inner = test_box(LEAF_W, LEAF_H);
                // The margined child is a Container wrapper carrying the
                // LEFT margin via the pinned `LayoutStyle`. The Container
                // FILLs around its fixed leaf, but its OWN origin is what
                // the margin shifts.
                let wrapped = rt.scope_run(|| {
                    container()
                        .margin(Insets {
                            left: MARGIN_X,
                            ..Insets::ZERO
                        })
                        .body(inner)
                });
                let r = rt.scope_run(|| row().child(wrapped));
                let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
                rt.set_root(root);
                rt.layout(VIEW);
                let kid = children_of(&rt, root)[0];
                bounds_of(&rt, kid, "margined-row-child").origin.x
            };

            assert!(
                (margined - (baseline_origin_x + MARGIN_X)).abs() <= EPS,
                "W1 MARGIN (horizontal) — margined child origin.x ({margined}) must \
                 equal baseline origin.x ({baseline_origin_x}) + margin ({MARGIN_X}) = \
                 {expected}. The shadow.rs margin stamp inserts the leading inset; \
                 reverting it collapses the shift to 0.",
                expected = baseline_origin_x + MARGIN_X,
            );

            // ── VERTICAL TWIN: Column child with a TOP margin.
            let baseline_origin_y = {
                let mut rt = make_runtime(0x3B_00_03);
                let c = rt.scope_run(|| column().child(test_box(LEAF_W, LEAF_H)));
                let (root, _h) = rt.insert_dyn_scoped(Box::new(c));
                rt.set_root(root);
                rt.layout(VIEW);
                let kid = children_of(&rt, root)[0];
                bounds_of(&rt, kid, "baseline-col-child").origin.y
            };

            let margined_y = {
                let mut rt = make_runtime(0x3B_00_04);
                let inner = test_box(LEAF_W, LEAF_H);
                let wrapped = rt.scope_run(|| {
                    container()
                        .margin(Insets {
                            top: MARGIN_Y,
                            ..Insets::ZERO
                        })
                        .body(inner)
                });
                let c = rt.scope_run(|| column().child(wrapped));
                let (root, _h) = rt.insert_dyn_scoped(Box::new(c));
                rt.set_root(root);
                rt.layout(VIEW);
                let kid = children_of(&rt, root)[0];
                bounds_of(&rt, kid, "margined-col-child").origin.y
            };

            assert!(
                (margined_y - (baseline_origin_y + MARGIN_Y)).abs() <= EPS,
                "W1 MARGIN (vertical twin) — margined Column child origin.y \
                 ({margined_y}) must equal baseline origin.y ({baseline_origin_y}) + \
                 margin ({MARGIN_Y}) = {expected}.",
                expected = baseline_origin_y + MARGIN_Y,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W2 — MIN clamps up (council BLOCKING-FIX: grow-FILL must not false-green).
// ─────────────────────────────────────────────────────────────────────────

/// `min_width(Px(120))` clamps a FILL child UP to exactly 120 px.
///
/// # The false-green hazard and the width budget (documented per council)
///
/// `container()` emits a `FillContainer` → `flex_grow: 1` (`shadow.rs:1298`),
/// so a FILL child in a Row reaches a width via its grow share. If we put a
/// single FILL child in a 120-wide Row it would reach 120 by GROW and pass
/// even with the min stamp REVERTED (false green). To force the min stamp to
/// be the ONLY producer of 120:
///
///   * The parent Row is **480 px** wide, gap 0, padding 0.
///   * It holds **6** FILL `container()` children (all empty → content
///     floor ~0, flex_basis ~0), each `flex_grow 1`.
///   * Equal grow distribution ⇒ each child's grow share is
///     **480 / 6 = 80 px**, which is **PROVABLY below** the declared
///     `min_width(Px(120))` and below the ~0 content floor.
///   * Only child[0] carries `min_width(Px(120))`. With the min stamp the
///     solver takes 120 off the top for child[0]; the remaining 360 px
///     distributes among the other 5 → **72 px** each (all integral).
///
/// So a measured 120 on child[0] can ONLY come from the min stamp: the bare
/// grow share is 80. Reverting `compose_min` drops child[0] to ~80 → RED.
#[test]
fn min_width_clamps_fill_child_up_past_its_grow_share() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const VIEW: Size = Size {
                width: 480.0,
                height: 200.0,
            };
            const SIBLINGS: usize = 6;
            const MIN_W: f32 = 120.0;
            // Width budget (see doc): bare grow share = 480 / 6 = 80 ≪ 120.
            const BARE_GROW_SHARE: f32 = 80.0;
            const OTHER_SHARE: f32 = 72.0; // (480 - 120) / 5

            // Sanity-pin the budget invariant the witness relies on: the
            // bare grow share MUST be strictly below the min, else a min
            // hit would be indistinguishable from grow.
            assert!(
                BARE_GROW_SHARE + EPS < MIN_W,
                "W2 PRECONDITION — bare grow share ({BARE_GROW_SHARE}) must be strictly \
                 below the declared min ({MIN_W}) so only the min stamp can produce {MIN_W}.",
            );

            let mut r = row();
            // child[0] under test: FILL with min_width(120).
            let mut rt = make_runtime(0x3B_00_10);
            r = rt.scope_run(|| r.child(container().min_width(Dimension::Px(MIN_W))));
            // 5 plain FILL siblings — they absorb the freed budget.
            for _ in 1..SIBLINGS {
                r = rt.scope_run(|| r.child(container()));
            }

            let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
            rt.set_root(root);
            rt.layout(VIEW);

            let kids = children_of(&rt, root);
            assert_eq!(
                kids.len(),
                SIBLINGS,
                "W2 — Row must expose its {SIBLINGS} declared FILL children",
            );

            let child0 = bounds_of(&rt, kids[0], "min-child");
            assert!(
                (child0.size.width - MIN_W).abs() <= EPS,
                "W2 MIN clamps up — child[0] width ({w}) must be the declared min \
                 ({MIN_W}), NOT its bare grow share (~{BARE_GROW_SHARE}). A measured \
                 ~{BARE_GROW_SHARE} means the `compose_min` stamp was dropped (the FILL \
                 grew to its flex share, false-greening without the min). child[0] = \
                 {child0:?}",
                w = child0.size.width,
            );

            // The freed budget lands on the siblings: each of the other 5
            // resolves to ~72 px (= (480 - 120) / 5). This pins that the
            // clamp took real space FROM the distribution (not a phantom
            // over-allocation that would overflow the Row).
            for (i, id) in kids.iter().enumerate().skip(1) {
                let sib = bounds_of(&rt, *id, "fill-sibling");
                assert!(
                    (sib.size.width - OTHER_SHARE).abs() <= EPS,
                    "W2 MIN clamps up (freed space) — sibling[{i}] width ({w}) must be \
                     ~{OTHER_SHARE} (= (480 - {MIN_W}) / 5); the min clamp on child[0] \
                     redistributes the remaining budget. sibling = {sib:?}",
                    w = sib.size.width,
                );
            }
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W3 — MAX clamps down (a child that would grow to ~300 capped to 100).
// ─────────────────────────────────────────────────────────────────────────

/// `max_width(Px(100))` caps a FILL child that would otherwise grow much
/// wider, and the freed space lands on a sibling.
///
/// # Width budget
///
///   * Row **400 px** wide, gap 0, padding 0, **2** FILL children.
///   * Bare grow share each = **200 px**. (Asserted as a precondition.)
///   * child[0] carries `max_width(Px(100))`. With the max stamp child[0]
///     is capped to 100; the sibling absorbs the freed 100 → **300 px**.
///
/// So a measured 100 on child[0] (and 300 on the sibling) can only come from
/// the max stamp: the bare share is 200. Reverting the max stamp lets
/// child[0] grow back to ~200 → RED.
#[test]
fn max_width_clamps_fill_child_down_and_frees_sibling_space() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const VIEW: Size = Size {
                width: 400.0,
                height: 200.0,
            };
            const MAX_W: f32 = 100.0;
            const BARE_GROW_SHARE: f32 = 200.0; // 400 / 2
            const SIBLING_EXPECTED: f32 = 300.0; // 400 - 100

            assert!(
                MAX_W + EPS < BARE_GROW_SHARE,
                "W3 PRECONDITION — declared max ({MAX_W}) must be strictly below the bare \
                 grow share ({BARE_GROW_SHARE}) so the cap is observable.",
            );

            let mut rt = make_runtime(0x3B_00_20);
            let r = rt.scope_run(|| {
                row()
                    .child(container().max_width(Dimension::Px(MAX_W)))
                    .child(container())
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
            rt.set_root(root);
            rt.layout(VIEW);

            let kids = children_of(&rt, root);
            assert_eq!(kids.len(), 2, "W3 — Row must expose its 2 FILL children");

            let child0 = bounds_of(&rt, kids[0], "max-child");
            assert!(
                (child0.size.width - MAX_W).abs() <= EPS,
                "W3 MAX clamps down — child[0] width ({w}) must be the declared max \
                 ({MAX_W}), NOT its bare grow share (~{BARE_GROW_SHARE}). A measured \
                 ~{BARE_GROW_SHARE} means the max stamp was dropped. child[0] = {child0:?}",
                w = child0.size.width,
            );

            let sibling = bounds_of(&rt, kids[1], "freed-sibling");
            assert!(
                (sibling.size.width - SIBLING_EXPECTED).abs() <= EPS,
                "W3 MAX clamps down (freed space) — the sibling width ({w}) must absorb \
                 the capped budget = {SIBLING_EXPECTED} (= 400 - {MAX_W}). sibling = \
                 {sibling:?}",
                w = sibling.size.width,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W2v / W3v — VERTICAL min/max in a Column (the height arms of the stamp).
// ─────────────────────────────────────────────────────────────────────────

/// `min_height(Px(120))` clamps a FILL child UP to 120 px tall in a Column —
/// the vertical twin of W2. Pins `style.min_size.height` (a distinct arm from
/// `min_size.width`): a bug that drops the height arm, or stamps `min_height`
/// into `min_size.width`, leaves W2 green but reds here. Budget: a 480-tall
/// Column of 6 FILL children → bare grow share 80 ≪ 120; the min on child[0]
/// pulls it to 120 and the other 5 absorb (480 - 120) / 5 = 72.
#[test]
fn min_height_clamps_fill_child_up_in_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const VIEW: Size = Size {
                width: 200.0,
                height: 480.0,
            };
            const SIBLINGS: usize = 6;
            const MIN_H: f32 = 120.0;
            const BARE_GROW_SHARE: f32 = 80.0; // 480 / 6
            const OTHER_SHARE: f32 = 72.0; // (480 - 120) / 5
            assert!(
                BARE_GROW_SHARE + EPS < MIN_H,
                "W2v PRECONDITION — bare grow share ({BARE_GROW_SHARE}) must be below the \
                 declared min height ({MIN_H}) so only the min stamp can produce {MIN_H}.",
            );

            let mut rt = make_runtime(0x3B_00_11);
            let mut col = rt.scope_run(|| column().child(container().min_height(Dimension::Px(MIN_H))));
            for _ in 1..SIBLINGS {
                col = rt.scope_run(|| col.child(container()));
            }
            let (root, _h) = rt.insert_dyn_scoped(Box::new(col));
            rt.set_root(root);
            rt.layout(VIEW);

            let kids = children_of(&rt, root);
            assert_eq!(kids.len(), SIBLINGS, "W2v — Column must expose its {SIBLINGS} children");
            let child0 = bounds_of(&rt, kids[0], "min-height-child");
            assert!(
                (child0.size.height - MIN_H).abs() <= EPS,
                "W2v MIN height clamps up — child[0] height ({h}) must be the declared min \
                 ({MIN_H}), NOT its bare grow share (~{BARE_GROW_SHARE}). A measured \
                 ~{BARE_GROW_SHARE} means the `min_size.height` arm was dropped. child[0] = {child0:?}",
                h = child0.size.height,
            );
            for (i, id) in kids.iter().enumerate().skip(1) {
                let sib = bounds_of(&rt, *id, "fill-sibling");
                assert!(
                    (sib.size.height - OTHER_SHARE).abs() <= EPS,
                    "W2v (freed space) — sibling[{i}] height ({h}) must be ~{OTHER_SHARE}. sib = {sib:?}",
                    h = sib.size.height,
                );
            }
        });
    });
}

/// `max_height(Px(100))` caps a FILL child in a Column — the vertical twin of
/// W3, pinning `style.max_size.height`. Budget: a 400-tall Column of 2 FILL
/// children → bare share 200; the max caps child[0] to 100 and the sibling
/// absorbs the freed 100 → 300.
#[test]
fn max_height_clamps_fill_child_down_in_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const VIEW: Size = Size {
                width: 200.0,
                height: 400.0,
            };
            const MAX_H: f32 = 100.0;
            const BARE_GROW_SHARE: f32 = 200.0; // 400 / 2
            const SIBLING_EXPECTED: f32 = 300.0; // 400 - 100
            assert!(
                MAX_H + EPS < BARE_GROW_SHARE,
                "W3v PRECONDITION — declared max ({MAX_H}) must be below the bare share \
                 ({BARE_GROW_SHARE}) so the cap is observable.",
            );

            let mut rt = make_runtime(0x3B_00_21);
            let col = rt.scope_run(|| {
                column()
                    .child(container().max_height(Dimension::Px(MAX_H)))
                    .child(container())
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(col));
            rt.set_root(root);
            rt.layout(VIEW);

            let kids = children_of(&rt, root);
            assert_eq!(
                kids.len(),
                2,
                "W3v — Column must expose its 2 FILL children"
            );
            let child0 = bounds_of(&rt, kids[0], "max-height-child");
            assert!(
                (child0.size.height - MAX_H).abs() <= EPS,
                "W3v MAX height clamps down — child[0] height ({h}) must be the declared max \
                 ({MAX_H}), NOT its bare grow share (~{BARE_GROW_SHARE}). child[0] = {child0:?}",
                h = child0.size.height,
            );
            let sibling = bounds_of(&rt, kids[1], "freed-sibling");
            assert!(
                (sibling.size.height - SIBLING_EXPECTED).abs() <= EPS,
                "W3v (freed space) — sibling height ({h}) must absorb the capped budget = \
                 {SIBLING_EXPECTED}. sibling = {sibling:?}",
                h = sibling.size.height,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W4 — MARGIN does NOT inherit (no-cascade guard).
// ─────────────────────────────────────────────────────────────────────────

/// An outer `container().margin(left:30)` shifts the OUTER box, but its
/// inner child is NOT ADDITIONALLY shifted by 30 — the margin applies once,
/// to the widget that declares it, and does not cascade to descendants.
///
/// The witness reads the inner child's offset RELATIVE TO ITS PARENT'S
/// resolved origin: if margin (incorrectly) inherited, the inner child would
/// pick up a SECOND +30 relative to the outer box. The relative offset must
/// equal the parent's content inset (its padding), NOT the parent inset +
/// the margin again.
#[test]
fn margin_does_not_inherit_to_inner_child() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const MARGIN_X: f32 = 30.0;
            const LEAF_W: f32 = 40.0;
            const LEAF_H: f32 = 20.0;
            const VIEW: Size = Size {
                width: 400.0,
                height: 200.0,
            };

            // Outer container with a LEFT margin wrapping an inner child.
            // The inner child's origin RELATIVE to the outer container's
            // origin is what must NOT carry the margin a second time.
            let inner = test_box(LEAF_W, LEAF_H);
            let mut rt = make_runtime(0x3B_00_30);
            let outer = rt.scope_run(|| {
                container()
                    .margin(Insets {
                        left: MARGIN_X,
                        ..Insets::ZERO
                    })
                    .body(inner)
            });
            // Wrap in a Row so the outer container is a flex child whose
            // origin the margin shifts.
            let r = rt.scope_run(|| row().child(outer));

            let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
            rt.set_root(root);
            rt.layout(VIEW);

            // outer container = the Row's first child.
            let outer_id = children_of(&rt, root)[0];
            let outer_rect = bounds_of(&rt, outer_id, "outer-container");

            // inner = the outer container's child.
            let inner_id = children_of(&rt, outer_id)[0];
            let inner_rect = bounds_of(&rt, inner_id, "inner-child");

            // Baseline: the SAME tree with NO margin on the outer
            // container. The inner-relative offset (inner.x - outer.x) is
            // the container's own content inset and must be IDENTICAL
            // whether or not the outer carries a margin — i.e. the margin
            // shifts the outer box but does not re-shift the inner child.
            let baseline_relative = {
                let mut rtb = make_runtime(0x3B_00_31);
                let inner_b = test_box(LEAF_W, LEAF_H);
                let outer_b = rtb.scope_run(|| container().body(inner_b));
                let rb = rtb.scope_run(|| row().child(outer_b));
                let (rootb, _h) = rtb.insert_dyn_scoped(Box::new(rb));
                rtb.set_root(rootb);
                rtb.layout(VIEW);
                let ob = children_of(&rtb, rootb)[0];
                let ob_rect = bounds_of(&rtb, ob, "baseline-outer");
                let ib = children_of(&rtb, ob)[0];
                let ib_rect = bounds_of(&rtb, ib, "baseline-inner");
                ib_rect.origin.x - ob_rect.origin.x
            };

            let margined_relative = inner_rect.origin.x - outer_rect.origin.x;

            assert!(
                (margined_relative - baseline_relative).abs() <= EPS,
                "W4 MARGIN does NOT inherit — the inner child's offset relative to its \
                 parent must be IDENTICAL with and without the outer margin \
                 (margined-relative {margined_relative}, baseline-relative \
                 {baseline_relative}). A difference of ~{MARGIN_X} means the margin \
                 cascaded to the descendant (the no-cascade decision was broken). \
                 outer = {outer_rect:?}, inner = {inner_rect:?}",
            );

            // And positively: the outer box itself DID shift (so the test
            // is not vacuously green on a tree where margin never applied).
            assert!(
                outer_rect.origin.x >= MARGIN_X - EPS,
                "W4 PRECONDITION — the outer container must itself be shifted by the \
                 margin ({MARGIN_X}); got origin.x = {ox}. If this fails the margin \
                 never applied and the no-inherit assertion is vacuous.",
                ox = outer_rect.origin.x,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W5 — CAPSTONE: live bounds == shadow parity report, + styled paint.
// ─────────────────────────────────────────────────────────────────────────

/// For a Row mixing a margined + a min-clamped + a max-clamped child, the
/// LIVE committed `WidgetBounds` rects EQUAL the connected-solve rect set
/// returned by `Runtime::shadow_parity_report_for_test` (connected-vs-live
/// parity over the full `LayoutStyle` feature), and one styled paint of the
/// same tree renders without panic.
///
/// AP#18 teeth: reverting ANY of the three `shadow.rs` stamps (margin /
/// compose_min / max) makes at least one live rect diverge from the parity
/// report → RED (or, for a stamp the parity path ALSO reads, both sides move
/// but away from the documented even-integral target the per-child checks
/// below pin).
#[test]
fn capstone_live_bounds_match_shadow_parity_and_styled_paint_ok() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 360-wide Row, gap 0, 3 FILL children. Bare grow share =
            // (360 - 30 margin) / 3 = 110, which is BELOW the 120 min — so
            // the min BINDS (reverting the min stamp drops child[1] to ~115,
            // failing the exact anchor). Without a binding min, the capstone
            // min-anchor would be vacuous (the council found this at 600px).
            const VIEW: Size = Size {
                width: 360.0,
                height: 200.0,
            };
            const MARGIN_X: f32 = 30.0;
            const MIN_W: f32 = 120.0;
            const MAX_W: f32 = 100.0;

            // A Row of three FILL children, each carrying a DISTINCT
            // LayoutStyle facet: margin, min, max.
            let mut rt = make_runtime(0x3B_00_50);
            let build = rt.scope_run(|| {
                || {
                    row()
                        .child(
                            container()
                                .margin(Insets {
                                    left: MARGIN_X,
                                    ..Insets::ZERO
                                })
                                .background(Paint::Solid(Color::rgba(0x20, 0x60, 0xC0, 0xFF))),
                        )
                        .child(
                            container()
                                .min_width(Dimension::Px(MIN_W))
                                .background(Paint::Solid(Color::rgba(0xC0, 0x40, 0x40, 0xFF))),
                        )
                        .child(
                            container()
                                .max_width(Dimension::Px(MAX_W))
                                .background(Paint::Solid(Color::rgba(0x40, 0xA0, 0x40, 0xFF))),
                        )
                }
            });

            let built = rt.scope_run(build);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(built));
            rt.set_root(root);
            rt.layout(VIEW);

            // LIVE — committed bounds for every reachable widget.
            let mut all_ids: Vec<WidgetId> = Vec::new();
            collect_preorder(&rt, root, &mut all_ids);

            // CONNECTED — the shadow parity report (takes &mut; snapshot
            // into an owned map FIRST, then read live bounds).
            let report: std::collections::HashMap<WidgetId, Rect> =
                rt.shadow_parity_report_for_test(VIEW).into_iter().collect();

            // Parity: every widget the live solve committed must appear in
            // the connected report with an EQUAL rect.
            let mut compared = 0usize;
            for id in &all_ids {
                let live = match rt.bounds_for_test_support().get(*id) {
                    Some(r) => r,
                    None => continue, // overlay/synthetic-only nodes excluded
                };
                let conn = match report.get(id) {
                    Some(r) => *r,
                    None => continue,
                };
                let l = [
                    live.origin.x,
                    live.origin.y,
                    live.size.width,
                    live.size.height,
                ];
                let c = [
                    conn.origin.x,
                    conn.origin.y,
                    conn.size.width,
                    conn.size.height,
                ];
                for k in 0..4 {
                    assert!(
                        (l[k] - c[k]).abs() <= EPS,
                        "W5 capstone parity — widget id {raw} live rect {l:?} != \
                         connected-solve rect {c:?} (component {k}, EPS {EPS}). The \
                         live committed bounds and the connected shadow solve must \
                         agree over the margin / min / max LayoutStyle facets.",
                        raw = id.raw().get(),
                    );
                }
                compared += 1;
            }
            assert!(
                compared >= 4,
                "W5 capstone parity — expected ≥4 widgets compared (root + 3 \
                 LayoutStyle children), compared {compared}; the parity sweep must not \
                 be vacuous.",
            );

            // Per-child anchors so the parity is pinned to the DOCUMENTED
            // even-integral targets (not merely self-consistent between two
            // paths that could both be wrong). Budget for a 360-wide Row,
            // gap 0, 3 FILL children (each flex_grow 1), bare share 110:
            //   - child[0]: shifted right by the 30 px margin → origin.x ≈ 30
            //     (and width 110 = 360 - 30 - 120 - 100).
            //   - child[1]: min_width(120) BINDS (110 < 120) → width = 120.
            //   - child[2]: max_width(100) → width = 100.
            let kids = children_of(&rt, root);
            assert_eq!(kids.len(), 3, "W5 — Row must expose its 3 children");
            let c0 = bounds_of(&rt, kids[0], "margin-child");
            let c1 = bounds_of(&rt, kids[1], "min-child");
            let c2 = bounds_of(&rt, kids[2], "max-child");
            assert!(
                c0.origin.x >= MARGIN_X - EPS,
                "W5 — margined child[0] must be shifted ≥ {MARGIN_X} px (origin.x = {ox}). \
                 c0 = {c0:?}",
                ox = c0.origin.x,
            );
            assert!(
                (c1.size.width - MIN_W).abs() <= EPS,
                "W5 — min-clamped child[1] width ({w}) must be EXACTLY {MIN_W}: the 360-wide \
                 budget makes the 120 min BIND (bare grow share 110), so reverting the min \
                 stamp drops it to ~115 ≠ 120. c1 = {c1:?}",
                w = c1.size.width,
            );
            assert!(
                (c2.size.width - MAX_W).abs() <= EPS,
                "W5 — max-clamped child[2] width ({w}) must be ≈ {MAX_W}. c2 = {c2:?}",
                w = c2.size.width,
            );

            // One styled paint of the SAME tree must render without panic.
            // (A fresh tree so paint drives the Container backgrounds; the
            // assertion is the absence of a panic across the paint walk.)
            let mut harness = common::mount(VIEW, move || {
                container()
                    .background(Paint::Solid(Color::rgba(0x10, 0x10, 0x10, 0xFF)))
                    .body(build())
            });
            let mut painter = common::MockPainter::new();
            common::paint_frame_into(&mut harness, &mut painter);
            assert!(
                !painter.calls.is_empty(),
                "the styled mounted tree must actually paint"
            );
        });
    });
}
