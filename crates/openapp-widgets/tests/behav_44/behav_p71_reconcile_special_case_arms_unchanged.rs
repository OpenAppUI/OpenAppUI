//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║ GREEN MUTATION-RESISTANT SEAM — Phase 7.1 card **T2** (dirty-scoped   ║
//! ║ reconcile), special-case-arms cards **p7-1-10 / p7-1-11**.           ║
//! ║ `is_red = false` BY DESIGN (coverage-shaped, said plainly — see      ║
//! ║ "Why this is a GREEN seam, not a RED witness" below).                ║
//! ║ MUST-STAY-GREEN across the whole phase: this file is the per-arm     ║
//! ║ warm/cold equality gate the T2 dirty-scoped-reconcile card greens    ║
//! ║ ON. DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken `to_bits`       ║
//! ║ rect equality, widen it to an approximate compare, or shrink the arm ║
//! ║ matrix.                                                              ║
//! ║ Registry: docs/build/phase7.1/INDEX.md (T2, cards p7-1-10/p7-1-11). ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # What this pins (the T2 "must-stay-green" clause)
//!
//! T2 (`ShadowTree::reconcile`, `crates/openapp-widget/src/shadow.rs:287`)
//! rewrites the O(tree) reconcile WALK into an O(dirty-spine) walk while
//! keeping the shadow nodes persistent. The hazard the card flags: the
//! walk feeds FIVE special-case arms that read a widget's inputs — or its
//! **parent's** contribution — every pass:
//!
//! - **scroll-content roots** (`shadow.rs:400-420`) — a `ScrollViewport`
//!   contribution re-homes its inner content as a separate `MaxContent`
//!   root; its solved extent is the scrollable `content_size`.
//! - **natural-measure bodies** (`shadow.rs:434-488`) — a
//!   `DisclosureGroup` body is measured cap-free for its animation target.
//! - **structural-placement containers** (`shadow.rs:490-517` + the
//!   post-solve pass `shadow.rs:2140+`) — `Sidebar` / `SplitView` /
//!   `DisclosureGroup` / `Toolbar` place their children from the SOLVED
//!   box via `Widget::structural_placement`.
//! - **grid children** (`shadow.rs:598-627`) — a leaf's cell rect is owned
//!   by the PARENT `Grid`'s `GridContainer { placements, .. }`
//!   contribution, read via `parent_of` — the child itself has no idea
//!   what cell it occupies.
//! - **full-bleed children** (`shadow.rs:585-597`) — a child whose parent
//!   is `FillContainer { full_bleed_child: true }` is `Percent(1)×
//!   Percent(1)`, again read from the PARENT's contribution.
//!
//! The last three arms are **parent-driven**: a CLEAN child reads a value
//! off its DIRTY parent's contribution. So the T2 walk MUST re-visit a
//! dirty container's children even when the children themselves are clean —
//! a dirty container whose grid placements / full-bleed / structural rect
//! changed but whose children were NOT re-visited would leave a **stale
//! cell rect** committed. This file is the acceptance gate for exactly that
//! failure: after a targeted dirty edit INSIDE each arm, the observable
//! committed through the REAL production path (`Runtime::layout`, which is
//! what T2 rewrites) must still equal the **full-walk baseline** — a fresh
//! from-scratch runtime laying out the identical FINAL tree.
//!
//! # The observable (band-aid-immune: real committed geometry, no proxy)
//!
//! For each arm the gate is a WARM-vs-COLD equality — the P4.15
//! `inv_p415_layout_warm_cold_equality` shape, per-arm:
//!
//! - **WARM** = one `Runtime::layout(vp)`, a targeted `Signal::set` INSIDE
//!   the arm, a second `Runtime::layout(vp)` — the incremental path T2
//!   rewrites.
//! - **COLD** = a FRESH `Runtime` (nothing cached, nothing to skip) laying
//!   out an identical tree already in the edited state — the full-walk
//!   baseline, correct by construction.
//!
//! WARM must equal COLD **bit-for-bit** (`f32::to_bits` on all four rect
//! fields) for the arm's observable:
//!   - scroll-root: `shadow_scroll_content_extents_for_test()` (the scroll
//!     content extent, after the content grows under the dirty edit);
//!   - structural-placement + natural-measure: the committed structural
//!     subtree rects (`bounds_for_test_support()`), after the body grows;
//!   - grid-child: the committed grid **cell** rects, after the tracks
//!     re-size under the dirty edit;
//!   - full-bleed: the committed full-bleed child rect, after the parent
//!     row re-sizes under the dirty edit.
//!
//! These are real committed rects / real solved extents — never a
//! return-value, trace-span, or `NextWake` proxy (AP#15).
//!
//! **ID determinism is the enabler.** A fresh arena's `next_id` starts at
//! `NonZeroU64::MIN` and increments deterministically (`arena.rs:572` +
//! `arena.rs:1489-1495`), so two fresh runtimes built from the identical
//! fixture in the identical insertion order mint the **identical
//! `WidgetId`s**. The WARM and COLD maps are therefore id-comparable — the
//! same fact `inv_p415_layout_warm_cold_equality` asserts as its
//! `warm_ids == cold_ids` non-vacuity gate.
//!
//! # Why this is a GREEN seam, not a RED witness (is_red = false)
//!
//! On `main` today (`b9313ab4d`) `ShadowTree::reconcile` is a FULL
//! pre-order walk every pass (`shadow.rs:319-355`, no dirty short-circuit),
//! so WARM re-derives every arm from scratch and trivially equals COLD —
//! there is no RED to assert pre-execution. A clean behavioral RED is
//! infeasible: the gap T2 closes is a PERF property (walk cost), not a
//! correctness one, and the perf-shaped RED lives in the sibling
//! `measure_context`/`taffy_style_contribution` spy-count witness. THIS
//! file is the correctness guard rail T2 must keep GREEN — the
//! "must-stay-green" leg the card names explicitly. Per the Phase-4.8
//! greenability ruling + WORKFLOW_PLANNING_GUIDE "Coverage allowance", it
//! is committed `is_red = false` and gates on mutation-resistant GREEN
//! seams instead.
//!
//! # Mutation that flips it RED (the T2 defect this catches)
//!
//! **A dirty container whose placements/tracks/full-bleed size changed but
//! whose (clean) children were NOT re-visited serves a stale cell rect.**
//! Concretely: if the T2 dirty-scoped walk enumerated only the dirty
//! `Grid` container and skipped re-styling its clean children's cell
//! placement (or skipped re-running a dirty `Sidebar`/`SplitView`/
//! `DisclosureGroup`'s `structural_placement` for its clean content child,
//! or skipped re-sizing a clean full-bleed child under a re-sized parent
//! row), the WARM tree would commit the PRE-edit cell/placement rect while
//! COLD commits the correct post-edit one → `to_bits` divergence → RED.
//! The `negative_control_*` legs below prove the comparator localizes
//! exactly this class by injecting a stale shadow style
//! (`corrupt_shadow_style_for_test`) that a re-visited child would have
//! re-stamped and asserting the shadow rect then diverges from the
//! full-walk baseline.
//!
//! # AP#18 revert-replay
//!
//! When T2 lands, reverting the dirty-scoped-reconcile wiring must keep
//! this file GREEN (the full walk is trivially correct); INTRODUCING the
//! "skip clean children of a dirty container" bug must turn the affected
//! arm's leg RED. The negative controls stand in for that bug until the
//! wiring exists, so the file is mutation-resistant on `main` today.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widget --features __test-support \
//!   --test behav_p71_reconcile_special_case_arms_unchanged
//! ```

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::GridTrack;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widget::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait
use openapp_widgets::{
    column, grid, scroll_area, selectable_row, text, DisclosureGroup, ScrollController,
};

// ── Singleton worker (Phase-1 thread-affinity: the openapp-signals runtime
//    is main-thread-pinned; every test body runs on ONE dedicated worker so
//    parallel cargo test threads do not trip `assert_main_thread`). Mirrors
//    the `seam_p415_shadow_parity_grid_corpus` worker verbatim.

use openapp_widgets_testkit::on_main;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pinned font size so shaped intrinsic heights are host-deterministic
/// (same convention as the P4.15 scroll/structural corpora).
const FONT_SIZE: f32 = 14.0;

// ── Bit-exact rect equality (the warm/cold-equality bar, per-arm) ──────
//
// `to_bits` on all four fields — NOT an approximate compare. The whole
// point of a warm-vs-cold gate is that the two paths compute the SAME
// geometry; a stale cell rect diverges by whole pixels, far above any
// rounding. An approximate tolerance would let a sub-pixel-adjacent stale
// rect slip through, so equality is exact.

fn bits(r: Rect) -> (u32, u32, u32, u32) {
    (
        r.origin.x.to_bits(),
        r.origin.y.to_bits(),
        r.size.width.to_bits(),
        r.size.height.to_bits(),
    )
}

fn rect_bit_eq(a: Rect, b: Rect) -> bool {
    bits(a) == bits(b)
}

/// A subtree's committed rects keyed by each widget's mint offset from the
/// subtree root. Widget ids are process-unique, so the same tree built in two
/// runtimes gets different ids; built the same way, it gets them in the same
/// order, so the offset names the same widget in both.
type RectMap = HashMap<i64, Rect>;

/// Bit-exact equality of a full `offset → Rect` map (same widget set, same
/// bits per widget). Returns the list of diverging offsets (empty == equal) so
/// the failure message localizes the arm's stale rect. `(offset, cold, warm?)`.
fn map_divergences(warm: &RectMap, cold: &RectMap) -> Vec<(i64, Rect, Option<Rect>)> {
    let mut out = Vec::new();
    let mut ids: Vec<i64> = cold.keys().copied().collect();
    ids.sort();
    for id in ids {
        let c = cold[&id];
        match warm.get(&id) {
            None => out.push((id, c, None)),
            Some(w) if !rect_bit_eq(*w, c) => out.push((id, c, Some(*w))),
            Some(_) => {}
        }
    }
    // A WARM widget absent from COLD is also a divergence (topology skew).
    let mut wids: Vec<i64> = warm.keys().copied().collect();
    wids.sort();
    for id in wids {
        if !cold.contains_key(&id) {
            out.push((id, Rect::new(f32::NAN, 0.0, 0.0, 0.0), Some(warm[&id])));
        }
    }
    out
}

/// The committed rects for `root` + all its arena descendants, from a
/// runtime that has already had `layout` run. Read off a COLD runtime this
/// is the "full-walk baseline"; off a WARM one it is the incremental output.
fn committed_subtree(rt: &Runtime, root: WidgetId) -> RectMap {
    let bounds = rt.bounds_for_test_support();
    let mut map = HashMap::new();
    let mut stack = vec![root];
    let base = root.raw().get() as i64;
    while let Some(id) = stack.pop() {
        if let Some(r) = bounds.get(id) {
            map.insert(id.raw().get() as i64 - base, r);
        }
        if let Some(w) = rt.arena().get(id) {
            let mut kids = Vec::new();
            w.children(&mut kids);
            stack.extend(kids);
        }
    }
    map
}

/// Drive `Runtime::layout` to a fixpoint at `vp`: repeat until the committed
/// subtree stops changing (or a hard cap). Some special-case arms settle
/// over MORE than one pass — the natural-measure re-home (DisclosureGroup)
/// measures the body cap-free in pass N and places it at the measured height
/// in pass N+1 via `measured_body_height`. Comparing WARM vs COLD is only
/// meaningful when BOTH sides are at their layout fixpoint (steady state);
/// otherwise the compare races the settling pass count, not the reconcile
/// walk. Returns the settled committed subtree. The cap is generous and a
/// panic-on-non-convergence guards against an infinite settle (a real defect
/// the harness should surface, not hang on).
fn layout_to_fixpoint(rt: &mut Runtime, vp: Size, root: WidgetId) -> RectMap {
    const MAX_PASSES: usize = 8;
    let mut prev = {
        rt.layout(vp);
        committed_subtree(rt, root)
    };
    for _ in 1..MAX_PASSES {
        rt.layout(vp);
        let next = committed_subtree(rt, root);
        if map_divergences(&next, &prev).is_empty() {
            return next;
        }
        prev = next;
    }
    panic!(
        "layout did not reach a fixpoint within {MAX_PASSES} passes — the \
         settling loop is non-convergent (a real layout defect, not a \
         reconcile-walk staleness the harness should mask)."
    );
}
fn any_rect_changed(a: &RectMap, b: &RectMap) -> bool {
    let shared: Vec<i64> = a.keys().copied().filter(|k| b.contains_key(k)).collect();
    !shared.is_empty() && shared.iter().any(|k| !rect_bit_eq(a[k], b[k]))
}

// ════════════════════════════════════════════════════════════════════════
// ARM 1 — GRID CHILD (parent-driven cell rect).
//
// A `Grid` whose first column is `Auto` (content-sized) holding a
// signal-driven `text`, and whose second column is a fixed `Px` leaf. When
// the text grows the Auto column widens and the fixed child shifts right —
// a parent-track change the (clean) sibling reads via the parent
// `GridContainer` contribution. WARM (edit + relayout) must equal COLD
// (fresh runtime with the final text). The card's named mutation — a dirty
// Grid whose placements changed but children were not re-visited — would
// leave the sibling in its PRE-edit cell → divergence.
// ════════════════════════════════════════════════════════════════════════

const GRID_VIEW: Size = Size {
    width: 400.0,
    height: 200.0,
};

fn build_grid(rt: &mut Runtime, label: Signal<String>) -> WidgetId {
    let g = rt.scope_run(|| {
        grid()
            .columns(vec![GridTrack::Auto, GridTrack::Px(60.0)])
            .rows(vec![GridTrack::Auto])
            .gap(8.0)
            .child_at(0, 0, text(label).font_size(FONT_SIZE))
            .child_at(1, 0, text("R").font_size(FONT_SIZE))
    });
    let (root, _h) = rt.insert_dyn_scoped(Box::new(g));
    rt.set_root(root);
    root
}

#[test]
fn arm_grid_child_dirty_edit_warm_equals_cold() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const SHORT: &str = "A";
            const LONG: &str = "A much wider grid label";

            // COLD baseline: a fresh runtime laid out with the FINAL text.
            let cold_map = {
                let mut rt = make_runtime(0x71C1_0001);
                let root = build_grid(&mut rt, Signal::new(LONG.to_string()));
                rt.layout(GRID_VIEW);
                committed_subtree(&rt, root)
            };

            // Non-vacuity oracle: a fresh SHORT layout, to prove the edit
            // actually moves geometry (SHORT != LONG).
            let short_map = {
                let mut rt = make_runtime(0x71C1_0003);
                let root = build_grid(&mut rt, Signal::new(SHORT.to_string()));
                rt.layout(GRID_VIEW);
                committed_subtree(&rt, root)
            };
            assert!(
                any_rect_changed(&short_map, &cold_map),
                "GRID-CHILD vacuity guard: the Auto track must actually \
                 re-size SHORT→LONG (some cell rect must change), else the \
                 warm/cold gate is vacuous."
            );

            // WARM: lay out SHORT, dirty the text to LONG via the real
            // signal-write path, relayout — the incremental path T2 rewrites.
            let mut rt = make_runtime(0x71C1_0002);
            let label = Signal::new(SHORT.to_string());
            let root = build_grid(&mut rt, label.clone());
            rt.layout(GRID_VIEW);
            label.set(LONG.to_string());
            rt.layout(GRID_VIEW);
            let warm_map = committed_subtree(&rt, root);

            let diver = map_divergences(&warm_map, &cold_map);
            assert!(
                diver.is_empty(),
                "GRID-CHILD arm: after a dirty text edit that re-sizes the \
                 Auto track, the WARM incremental relayout must commit the \
                 SAME grid-cell geometry as a COLD from-scratch solve of the \
                 final tree (the full-walk baseline). A dirty Grid whose \
                 placements changed but whose children were NOT re-visited \
                 leaves a stale cell rect here. Diverged (id, cold, warm):\
                 \n{diver:#?}"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 2 — SCROLL-CONTENT ROOT (separate MaxContent root, content_size).
//
// A ScrollArea over a Column of signal-driven Texts. The dirty edit grows
// the body height (a taller, multi-line text), which GROWS the scroll
// content extent. The observable is `shadow_scroll_content_extents_for_test`
// — the exact pinned seam the card names ("scroll content extent after
// content grows under a dirty edit"). WARM extent must equal COLD extent
// bit-for-bit.
// ════════════════════════════════════════════════════════════════════════

const SCROLL_VIEW: Size = Size {
    width: 300.0,
    height: 80.0,
};

fn build_scroll(rt: &mut Runtime, body: Signal<String>, ctrl: ScrollController) -> WidgetId {
    let inner = rt.scope_run(|| {
        column()
            .gap(4.0)
            .child(text("Scroll header line").font_size(FONT_SIZE))
            .child(text(body).font_size(FONT_SIZE))
    });
    let area = rt.scope_run(|| scroll_area(inner).with_controller(ctrl));
    let (root, _h) = rt.insert_dyn_scoped(Box::new(area));
    rt.set_root(root);
    root
}

/// The shadow scroll-content extent for `scroll_id` after a reconcile+solve.
fn scroll_extent(rt: &mut Runtime, vp: Size, scroll_id: WidgetId) -> Size {
    let _ = rt.shadow_parity_report_for_test(vp);
    rt.shadow_scroll_content_extents_for_test()
        .into_iter()
        .find(|(id, _)| *id == scroll_id)
        .map(|(_, s)| s)
        .expect("scroll-content root recorded for the ScrollArea")
}

#[test]
fn arm_scroll_root_dirty_edit_warm_equals_cold() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const SHORT: &str = "one line";
            // A multi-line body grows the stacked content height.
            const TALL: &str = "line one\nline two\nline three\nline four";

            // COLD baseline extent (fresh runtime, final body).
            let cold_extent = {
                let mut rt = make_runtime(0x71C2_0001);
                let root = build_scroll(
                    &mut rt,
                    Signal::new(TALL.to_string()),
                    ScrollController::new(),
                );
                rt.layout(SCROLL_VIEW);
                scroll_extent(&mut rt, SCROLL_VIEW, root)
            };

            // WARM extent: short → grow (real signal write) → relayout.
            let mut rt = make_runtime(0x71C2_0002);
            let body = Signal::new(SHORT.to_string());
            let root = build_scroll(&mut rt, body.clone(), ScrollController::new());
            rt.layout(SCROLL_VIEW);
            let short_extent = scroll_extent(&mut rt, SCROLL_VIEW, root);
            body.set(TALL.to_string());
            rt.layout(SCROLL_VIEW);
            let warm_extent = scroll_extent(&mut rt, SCROLL_VIEW, root);

            // Non-vacuity: the content genuinely grew.
            assert!(
                cold_extent.height > short_extent.height + 1.0,
                "SCROLL-ROOT vacuity guard: the TALL body must grow the \
                 content extent beyond the SHORT one (short {short_extent:?}, \
                 tall {cold_extent:?}), else the gate is vacuous."
            );

            // WARM must equal COLD bit-for-bit (both axes).
            assert_eq!(
                (warm_extent.width.to_bits(), warm_extent.height.to_bits()),
                (cold_extent.width.to_bits(), cold_extent.height.to_bits()),
                "SCROLL-ROOT arm: after a dirty edit grows the scroll body, \
                 the WARM incremental scroll content extent {warm_extent:?} \
                 must equal the COLD from-scratch extent {cold_extent:?} (the \
                 full-walk baseline). A dirty-scoped reconcile that fails to \
                 re-derive the scroll-content root for a dirty ScrollArea \
                 would re-publish the stale short extent here."
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 3 — STRUCTURAL PLACEMENT + NATURAL MEASURE (DisclosureGroup body).
//
// An expanded DisclosureGroup places its body via the post-solve
// `structural_placement` pass AND measures the body cap-free (natural
// measure). The dirty edit grows the body text; the body's committed rect
// (structural placement) must reflow. WARM committed rects must equal COLD.
// ════════════════════════════════════════════════════════════════════════

const DISCLOSURE_VIEW: Size = Size {
    width: 360.0,
    height: 400.0,
};

fn build_disclosure(rt: &mut Runtime, body: Signal<String>) -> WidgetId {
    let dg = rt.scope_run(|| {
        DisclosureGroup::new("Section", Signal::new(true))
            .body(column().gap(4.0).child(text(body).font_size(FONT_SIZE)))
    });
    let (root, _h) = rt.insert_dyn_scoped(Box::new(dg));
    rt.set_root(root);
    root
}

#[test]
fn arm_structural_and_natural_measure_dirty_edit_warm_equals_cold() {
    on_main(|| {
        // Reduce motion so the expanded body is placed at its full target
        // height immediately (no per-pass animated rect to race).
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let scope = SignalScope::new();
        scope.run(|| {
            const SHORT: &str = "short body";
            const TALL: &str = "a much\ntaller\nbody that\nspans lines";

            // COLD baseline committed subtree (fresh, final body) — driven to
            // the layout FIXPOINT (the natural-measure re-home settles over
            // two passes: measure cap-free, then place at the measured height
            // via `measured_body_height`).
            let cold_map = {
                let mut rt = make_runtime(0x71C3_0001);
                let root = build_disclosure(&mut rt, Signal::new(TALL.to_string()));
                layout_to_fixpoint(&mut rt, DISCLOSURE_VIEW, root)
            };

            // Non-vacuity oracle (also at fixpoint).
            let short_map = {
                let mut rt = make_runtime(0x71C3_0003);
                let root = build_disclosure(&mut rt, Signal::new(SHORT.to_string()));
                layout_to_fixpoint(&mut rt, DISCLOSURE_VIEW, root)
            };
            assert!(
                any_rect_changed(&short_map, &cold_map),
                "STRUCTURAL vacuity guard: the TALL body must reflow the \
                 disclosure subtree beyond the SHORT one, else the gate is \
                 vacuous."
            );

            // WARM: short (to fixpoint) → grow (real signal write) → relayout
            // to fixpoint — the incremental path T2 rewrites.
            let mut rt = make_runtime(0x71C3_0002);
            let body = Signal::new(SHORT.to_string());
            let root = build_disclosure(&mut rt, body.clone());
            let _ = layout_to_fixpoint(&mut rt, DISCLOSURE_VIEW, root);
            body.set(TALL.to_string());
            let warm_map = layout_to_fixpoint(&mut rt, DISCLOSURE_VIEW, root);

            let diver = map_divergences(&warm_map, &cold_map);
            assert!(
                diver.is_empty(),
                "STRUCTURAL/NATURAL-MEASURE arm: after a dirty edit grows the \
                 disclosure body, the WARM incremental relayout must commit \
                 the SAME structural-placement + natural-measure geometry as \
                 a COLD from-scratch solve (the full-walk baseline). A dirty \
                 container whose body re-sized but whose (clean) content \
                 child was not re-visited would keep a stale body rect here. \
                 Diverged (id, cold, warm):\n{diver:#?}"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// ARM 4 — FULL-BLEED CHILD (parent-driven Percent(1)×Percent(1)).
//
// A `SelectableRow` is a `FillContainer { full_bleed_child: true }`: it
// fills its parent, and its content child is `Percent(1)×Percent(1)` off
// the PARENT's contribution (`selectable_row.rs:408-426`). The child's size
// is governed ENTIRELY by the row's resolved box — never by its own content
// (the row reports `c.constrain(c.max)`). So the targeted dirty edit for
// this arm is a VIEWPORT-SIZE change: the row re-sizes with the viewport,
// and the full-bleed child — a CLEAN reader of its (now dirty) parent's
// contribution — must re-size to match. A dirty-scoped walk that re-solves
// the dirty row but SKIPS re-visiting its clean full-bleed child would
// leave a stale Percent-of-the-OLD-box rect. WARM (resize) must equal COLD
// (fresh at the new viewport).
// ════════════════════════════════════════════════════════════════════════

const ROW_VIEW_A: Size = Size {
    width: 320.0,
    height: 120.0,
};
const ROW_VIEW_B: Size = Size {
    width: 500.0,
    height: 260.0,
};

fn build_selectable_row(rt: &mut Runtime, label: Signal<String>) -> WidgetId {
    let sr = rt.scope_run(|| {
        selectable_row(text(label).font_size(FONT_SIZE)).selected(Signal::new(false))
    });
    let (root, _h) = rt.insert_dyn_scoped(Box::new(sr));
    rt.set_root(root);
    root
}

#[test]
fn arm_full_bleed_child_dirty_edit_warm_equals_cold() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const LABEL: &str = "row content";

            // COLD baseline: fresh runtime laid out at the FINAL viewport B.
            let cold_map = {
                let mut rt = make_runtime(0x71C4_0001);
                let root = build_selectable_row(&mut rt, Signal::new(LABEL.to_string()));
                layout_to_fixpoint(&mut rt, ROW_VIEW_B, root)
            };

            // Non-vacuity oracle: viewport A produces a different full-bleed
            // rect than viewport B (the resize genuinely re-sizes the child).
            let a_map = {
                let mut rt = make_runtime(0x71C4_0003);
                let root = build_selectable_row(&mut rt, Signal::new(LABEL.to_string()));
                layout_to_fixpoint(&mut rt, ROW_VIEW_A, root)
            };
            assert!(
                any_rect_changed(&a_map, &cold_map),
                "FULL-BLEED vacuity guard: the viewport A→B resize must \
                 re-size the full-bleed child (its Percent(1)×Percent(1) rect \
                 tracks the row box), else the gate is vacuous."
            );

            // WARM: lay out at viewport A, then RESIZE to B (the resize marks
            // layout dirty) and relayout — the incremental path T2 rewrites.
            let mut rt = make_runtime(0x71C4_0002);
            let root = build_selectable_row(&mut rt, Signal::new(LABEL.to_string()));
            let _ = layout_to_fixpoint(&mut rt, ROW_VIEW_A, root);
            let warm_map = layout_to_fixpoint(&mut rt, ROW_VIEW_B, root);

            let diver = map_divergences(&warm_map, &cold_map);
            assert!(
                diver.is_empty(),
                "FULL-BLEED arm: after a viewport resize re-sizes the row, the \
                 WARM incremental relayout must commit the SAME full-bleed \
                 child geometry as a COLD from-scratch solve at the new \
                 viewport (the full-walk baseline). A dirty-scoped walk that \
                 re-solves the dirty row but skips re-visiting its clean \
                 full-bleed child keeps a stale Percent(1)×Percent(1)-of-the-\
                 old-box rect here. Diverged (id, cold, warm):\n{diver:#?}"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// NEGATIVE CONTROLS — the comparator MUST catch a stale special-case rect.
//
// These stand in for the T2 "skip clean children of a dirty container" bug
// until the wiring exists: we inject a STALE shadow style (the rect a
// re-visited child would have re-stamped is instead left corrupted) and
// prove the comparator localizes the divergence from the full-walk
// baseline. A comparator that is hardwired-empty, drops the grid/full-bleed
// channel, or was weakened to an approximate compare would let these pass.
// The corruption is applied AFTER a reconcile (which sources the style from
// the contribution), then a BARE solve is run so it is not re-healed —
// exactly the `seam_p415_shadow_parity_grid_corpus` negative-control shape.
// ════════════════════════════════════════════════════════════════════════

/// Snapshot the SHADOW absolute rects (the driver of the committed bounds)
/// after a bare solve — no reconcile, so a prior corruption persists.
fn shadow_after_bare_solve(rt: &mut Runtime, vp: Size) -> HashMap<WidgetId, Rect> {
    rt.root_layout_for_test(vp, openapp_widget::RootLayoutTestStep::Finish);
    rt.shadow_absolute_rects_for_test().into_iter().collect()
}

#[test]
fn negative_control_stale_grid_cell_is_detected() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A fixed-track grid so the child cell rect is deterministic.
            let mut rt = make_runtime(0x71CE_0001);
            let g = rt.scope_run(|| {
                grid()
                    .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
                    .rows(vec![GridTrack::Px(50.0)])
                    .child_at(1, 0, text("cell").font_size(FONT_SIZE))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(g));
            rt.set_root(root);
            rt.layout(GRID_VIEW);

            let child = rt
                .find(openapp_platform::query::Query::type_name("Text").in_subtree(root))
                .into_iter()
                .find(|id| *id != root)
                .expect("grid child Text present");

            // COLD (== full reconcile) shadow rects — the full-walk baseline.
            let cold: HashMap<WidgetId, Rect> = rt
                .shadow_parity_report_for_test(GRID_VIEW)
                .into_iter()
                .collect();
            let cold_child = *cold.get(&child).expect("cold grid child rect");

            // Inject a STALE cell: corrupt the child to the ORIGIN cell
            // (0,0) — exactly what a dirty Grid whose child was NOT
            // re-visited (lost its grid_column/grid_row placement) would
            // leave. A BARE solve (no reconcile heal) reproduces the stale
            // rect.
            let stale = taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(50.0),
                    height: taffy::Dimension::length(50.0),
                },
                position: taffy::Position::Absolute,
                inset: taffy::Rect {
                    left: taffy::LengthPercentageAuto::length(0.0),
                    top: taffy::LengthPercentageAuto::length(0.0),
                    right: taffy::LengthPercentageAuto::auto(),
                    bottom: taffy::LengthPercentageAuto::auto(),
                },
                ..Default::default()
            };
            rt.corrupt_shadow_style_for_test(child, stale);
            let warm = shadow_after_bare_solve(&mut rt, GRID_VIEW);
            let warm_child = *warm.get(&child).expect("warm grid child rect");

            assert!(
                !rect_bit_eq(warm_child, cold_child),
                "NEGATIVE CONTROL (grid): a stale (origin-cell) grid child \
                 rect must DIFFER from the full-walk baseline cell rect \
                 (cold {cold_child:?}, warm {warm_child:?}); the comparator \
                 that gates the grid arm must localize this — a hardwired or \
                 approximate compare would miss it."
            );

            // Heal: a full reconcile re-stamps the cell → parity restored.
            let healed: HashMap<WidgetId, Rect> = rt
                .shadow_parity_report_for_test(GRID_VIEW)
                .into_iter()
                .collect();
            assert!(
                rect_bit_eq(*healed.get(&child).unwrap(), cold_child),
                "reconcile (re-stamp from GridContainer contribution) must \
                 restore the grid child to its cell rect"
            );
        });
    });
}

#[test]
fn negative_control_stale_full_bleed_rect_is_detected() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x71CE_0002);
            let root = build_selectable_row(&mut rt, Signal::new("row content".to_string()));
            rt.layout(ROW_VIEW_B);

            // The full-bleed child is the SelectableRow's content leaf.
            let child = rt
                .find(openapp_platform::query::Query::type_name("Text").in_subtree(root))
                .into_iter()
                .find(|id| *id != root)
                .expect("full-bleed Text child present");

            let cold: HashMap<WidgetId, Rect> = rt
                .shadow_parity_report_for_test(ROW_VIEW_B)
                .into_iter()
                .collect();
            let cold_child = *cold.get(&child).expect("cold full-bleed child rect");

            // Inject a STALE (shrunken) full-bleed rect — what a clean child
            // left un-re-visited under a re-sized parent would keep.
            let stale = taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(1.0),
                    height: taffy::Dimension::length(1.0),
                },
                ..Default::default()
            };
            rt.corrupt_shadow_style_for_test(child, stale);
            let warm = shadow_after_bare_solve(&mut rt, ROW_VIEW_B);
            let warm_child = *warm.get(&child).expect("warm full-bleed child rect");

            assert!(
                !rect_bit_eq(warm_child, cold_child),
                "NEGATIVE CONTROL (full-bleed): a stale (shrunken) full-bleed \
                 child rect must DIFFER from the full-walk baseline \
                 (cold {cold_child:?}, warm {warm_child:?}); the comparator \
                 gating the full-bleed arm must localize this."
            );

            let healed: HashMap<WidgetId, Rect> = rt
                .shadow_parity_report_for_test(ROW_VIEW_B)
                .into_iter()
                .collect();
            assert!(
                rect_bit_eq(*healed.get(&child).unwrap(), cold_child),
                "reconcile (re-stamp full-bleed from parent FillContainer \
                 contribution) must restore the full-bleed child rect"
            );
        });
    });
}

// A real natural-height change must wake the owned root, but the publication
// subscription must not turn repeated bare layout calls into repeated solves.
#[test]
fn disclosure_natural_height_subscription_settles_to_zero_idle_solves() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x71C3_0010);
            let body = Signal::new("short body".to_string());
            let root = build_disclosure(&mut rt, body.clone());
            let short = layout_to_fixpoint(&mut rt, DISCLOSURE_VIEW, root);
            body.set("a much\ntaller\nbody that\nspans lines".to_string());
            let tall = layout_to_fixpoint(&mut rt, DISCLOSURE_VIEW, root);
            assert!(
                any_rect_changed(&short, &tall),
                "the natural extent must really change"
            );
            // This fixture owns exactly one runtime. Consume its pending
            // dirty intents without flushing effects; Runtime::layout only
            // peeks the shared queue so other windows can still consume it.
            // Replaying that queue would not be an idle frame.
            for _ in 0..2 {
                rt.drain_pending_signal_dirty();
                rt.layout(DISCLOSURE_VIEW);
            }
            let count = |runtime: &Runtime| {
                runtime
                    .root_solve_work_for_test()
                    .into_iter()
                    .find(|(id, _, _, _)| *id == root)
                    .expect("the actual disclosure root was solved")
                    .3
            };
            let before = count(&rt);
            assert!(before > 0);
            for _ in 0..4 {
                rt.drain_pending_signal_dirty();
                rt.layout(DISCLOSURE_VIEW);
            }
            assert_eq!(
                count(&rt),
                before,
                "unchanged natural height must cause zero idle root solves"
            );
            assert!(
                map_divergences(&committed_subtree(&rt, root), &tall).is_empty(),
                "idle calls must retain the settled committed geometry"
            );
        });
    });
}
