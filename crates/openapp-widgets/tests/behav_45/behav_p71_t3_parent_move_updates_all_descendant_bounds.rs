//! GREEN SEAM (is_red = false) — Phase 7.1 card **T3** (dirty-scoped commit
//! walk) MUST-STAY-GREEN adversarial guard: the classic PRUNING-BUG guard.
//! Registry: docs/build/phase7.1/INDEX.md. Entries source:
//! docs/build/phase7.1/ENTRIES.md §"T3 — Dirty-scoped commit".
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken/invert    ║
//! ║ its assertions (do NOT relax the strict per-descendant delta equality   ║
//! ║ to a subset/origin-only/approximate form; do NOT drop the               ║
//! ║ `paint_dirty()` leg). This is an executable acceptance gate registered  ║
//! ║ in docs/build/phase7.1/INDEX.md. It is GREEN today and MUST STAY GREEN  ║
//! ║ after T3's dirty-scoped commit prune lands — a change that REDS it broke ║
//! ║ moved-subtree geometry / repaint, which is a real regression, never a   ║
//! ║ reason to edit this test.                                               ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHY THIS IS GREEN, NOT RED (coverage-allowance, said explicitly)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! T3's *payoff* witness (an N-node tree with 1 dirty leaf commits ≤ spine,
//! so a CLEAN subtree under a same-SIZE-AND-POSITION edit is never
//! descended) is RED today and greens when the commit-walk prune lands.
//! THIS file is its adversarial TWIN — the classic PRUNING-BUG guard that a
//! naive prune would flip RED. It asserts the behavior the prune must NEVER
//! break: **a parent that MOVES (its committed absolute origin shifts) must
//! force EVERY descendant's committed rect to shift by the parent's delta,
//! and mark every moved descendant `paint_dirty`** — even when each
//! descendant's LOCAL (parent-relative) rect is byte-identical to last
//! frame. This is *already correct* on today's full O(tree) commit walk
//! (runtime.rs:8512-8648 visits every node unconditionally), so it is GREEN
//! now. Per the WORKFLOW_PLANNING_GUIDE coverage allowance (§"Coverage
//! allowance"), a card whose clean behavioral RED is owned by a *sibling*
//! witness (`perf_p71_dirty_scoped_commit_visit_count` — the ≤-spine payoff)
//! gates its anti-regression half on a mutation-resistant GREEN seam like
//! this one.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHAT THIS PINS (the genuine observables — REAL geometry + REAL dirty
//! bits; never a return-value / trace-span / `NextWake` / visit-counter
//! proxy for the correctness legs)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! Fixture: `Column[ ContentProbe(len), MovedParent{ leaf_a, leaf_b } ]`.
//!   - `ContentProbe` is a content-sized leaf whose measured HEIGHT tracks a
//!     `Signal<i32>` inside its `measure_context` closure (the shape of a
//!     real `Text` leaf; the read runs under the P4.15.14-a3 `LayoutAffecting`
//!     tracking guard at reconcile-construction shadow.rs:943 + solve-time
//!     invocation shadow.rs:972+, registering a `(probe, len, LayoutAffecting)`
//!     edge — full-tuple dedup, graph.rs:320).
//!   - `MovedParent` is a nested flex container (borrows a real `Column`'s
//!     `FlexContainer` contribution) holding two FIXED-size leaves. NOTHING
//!     inside this subtree subscribes to `len`; each leaf's LOCAL rect
//!     (relative to `MovedParent`) is invariant across the edit. But because
//!     `MovedParent` sits BELOW the probe in the outer `Column`, growing the
//!     probe shifts `MovedParent`'s committed `origin.y` down by the probe's
//!     height delta — and, per absolute-rect accumulation (shadow.rs
//!     `accumulate_subtree`, the stack of `(node, parent_origin)`), the
//!     ABSOLUTE origin of `MovedParent` AND both its leaves all shift by that
//!     SAME delta. This is the exact classic prune bug: a subtree whose
//!     relative layout is a taffy cache-hit but whose absolute position
//!     moved because an ancestor moved.
//!
//! End-to-end, exercising the EXACT production path T3 prunes into:
//!   1. `Runtime::layout(VP)` — pass 1: probe at `len == 2` (height 24);
//!      `MovedParent` + its leaves placed below the probe.
//!   2. `Runtime::paint` — settles the end-of-frame dirty-bit clear
//!      (runtime.rs:9810) so pass 2 is a genuine dirty-driven frame, and
//!      snapshots `bounds_prev` (runtime.rs:9801) — the `prev_bounds` map the
//!      commit walk's `commit_cache_hit` / T3-prune predicate keys on
//!      (runtime.rs:8534).
//!   3. `len.set(6)` + `Runtime::flush_signals()` — a size-CHANGING
//!      LayoutAffecting edit on the probe (height 24 → 72). `MovedParent`'s
//!      leaves are NOT dirtied (they never subscribed to `len`).
//!   4. `Runtime::layout(VP)` — pass 2: the probe reflows; the outer Column
//!      re-places `MovedParent` 48px lower; the commit walk (runtime.rs:8512+)
//!      MUST re-derive + re-write the absolute rect of `MovedParent` AND both
//!      of its leaves (their absolute origins moved), and mark each of them
//!      `paint_dirty` (`!commit_cache_hit` ⇒ `mark_paint`, runtime.rs:8601).
//!
//! Assertions (read on the SETTLED pass-2 output BEFORE any pass-2 paint, so
//! the commit-walk-set `paint_dirty` bit is still live):
//!   - LEG 1 (real geometry, strict): for EVERY descendant of `MovedParent`
//!     (the parent itself + both leaves), `bounds_after.origin −
//!     bounds_before.origin == the probe's height delta` on the y axis and
//!     `== 0` on x — an exact per-node delta match via
//!     `Runtime::bounds_for_test_support` (runtime.rs:10217), never a subset
//!     or approximate check.
//!   - LEG 2 (real dirty bit): for EVERY moved descendant,
//!     `arena.dirty_bits_for(id).paint_dirty() == true` — the
//!     runtime.rs:8601 `!commit_cache_hit → mark_paint` consumer fired,
//!     which partial-repaint (`compute_damage_set`) needs so the moved
//!     subtree erases its OLD pixels + draws at its NEW position (no stale
//!     ghost). This is a REAL `DirtyBits` state bit (dirty.rs:262), read via
//!     `arena.dirty_bits_for` (arena.rs:1856), NOT a span/return proxy.
//!   - NON-VACUITY: the probe's height DID change (24 → 72) and the delta is
//!     STRICTLY non-zero — so the guard cannot be trivially satisfied by a
//!     no-op edit, and the "descendants shifted" law is measuring a genuine
//!     move.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! THE MUTATION THAT FLIPS THIS RED (the band-aid this guard forbids)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! T3's mechanism prunes the DESCENT inside the absolute-rects walk
//! (shadow.rs `absolute_rects` / `accumulate_subtree`): at a subtree root
//! whose computed ABSOLUTE rect == its `prev_bounds` rect AND whose subtree
//! contains no `layout_dirty` widget, it re-publishes the prior rects
//! verbatim and does NOT descend. The CORRECT predicate keys on the
//! ABSOLUTE rect: a moved subtree root's absolute rect DIFFERS from
//! `prev_bounds` (its origin shifted), so the equality FAILS and the walk
//! descends fully — every descendant's absolute rect is re-accumulated
//! against the new parent origin, and the commit loop marks each moved node
//! `paint_dirty`.
//!
//! A BAND-AID prune that keys on the WRONG signal reds this file:
//!   (a) keying on RELATIVE (parent-local) rect equality instead of
//!       ABSOLUTE — `MovedParent`'s leaves have unchanged LOCAL rects, so a
//!       relative-keyed prune skips the descent, the leaves' committed rects
//!       FREEZE at their pass-1 absolute positions (LEG 1 fails: delta 0,
//!       not 48) and are never re-marked `paint_dirty` (LEG 2 fails); OR
//!   (b) keying on the taffy subtree cache-hit ALONE (relative layout
//!       unchanged ⇒ cache-hit) without the absolute-rect / prev-bounds
//!       equality gate — same freeze; OR
//!   (c) pruning on `!subtree_has_dirty` alone (the leaves are clean) while
//!       ignoring that the ROOT's absolute rect changed — same freeze.
//! Each is the exact classic pruning bug: a moved parent lets a
//! rect-equal-to-its-own-LOCAL child be skipped even though its ABSOLUTE
//! position shifted. This file is what makes the absolute-rect-keyed prune
//! the ONLY passing implementation.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! AP#18 REVERT-REPLAY NOTE
//! ═══════════════════════════════════════════════════════════════════════
//!
//! Authored GREEN on Phase 7.1 planning HEAD (b9313ab4d, pre-T3). It MUST
//! STAY GREEN when T3's commit-walk prune lands (the prune keys on absolute
//! rect ⇒ a moved subtree root fails the equality ⇒ full descent ⇒ every
//! descendant rect updates + is re-marked paint) AND when T3 is reverted
//! (reverting restores today's unconditional O(tree) commit walk, which also
//! updates every descendant). It asserts the ARCH §12.3 moved-subtree
//! CONTRACT (a parent move reaches every descendant's committed bounds +
//! repaint), not the prune mechanism. Conversely, INTRODUCING a
//! relative-rect-keyed / cache-hit-only prune (the band-aid mutation above)
//! MUST re-RED this file — that is the AP#18 replay that proves the guard
//! bites. If a future change makes this file GREEN while a moved subtree is
//! skipped, the fix band-aided the observable — investigate, do NOT accept.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! SEAM DISCIPLINE
//! ═══════════════════════════════════════════════════════════════════════
//!
//! The dirtying goes through the production `Signal::set` + `flush_signals`
//! path (NOT a test-only mark seam), so the `LayoutAffecting` edge + reflow
//! are exercised exactly as production. Geometry is read via
//! `Runtime::bounds_for_test_support` (the committed `WidgetBounds` map hit
//! testing + paint + the commit walk consume) and the paint bit via
//! `arena.dirty_bits_for(id).paint_dirty()` — both REAL state, AP#15
//! band-aid-immune. The `!Send`, main-thread-pinned `Runtime` /
//! `SignalRuntime` run on the crate's singleton main-thread worker (the
//! `on_main` idiom the sibling `memo_p71_*` / `perf_p71_*` witnesses use);
//! the whole scenario executes + asserts inside the worker, so panics
//! surface as ordinary test failures.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};
use openapp_widgets::Column;

// ── Singleton main-thread worker (Runtime + SignalRuntime are !Send and
//    thread-affine — `assert_main_thread` pins them). `cargo test` runs each
//    #[test] on its own OS thread, so every runtime-touching body funnels
//    onto ONE long-lived worker. Mirrors the sibling `memo_p71_*` /
//    `perf_p71_*` witnesses. ───────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Content oracle: the probe's height tracks `len` (strictly monotonic), so
//    a strictly different `len` is a strictly different measured height — a
//    GENUINE content-driven reflow that shifts everything below it. ─────────
const LINE_H: f32 = 12.0;
const PROBE_W: f32 = 40.0;

fn probe_size_for(len: i32) -> Size {
    Size {
        width: PROBE_W,
        height: LINE_H * (len.max(1) as f32),
    }
}

// ── ContentProbe: a content-sized leaf whose measured HEIGHT tracks a
//    content `Signal<i32>` — the shape of a real `Text` leaf. Reading `len`
//    inside `measure_context` registers the `(id, len, LayoutAffecting)`
//    edge, so `len.set(..)` marks ONLY this probe `layout_dirty` (+ ancestor
//    cascade up the outer Column). ───────────────────────────────────────────
struct ContentProbe {
    len: Signal<i32>,
}

impl Renderable for ContentProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ContentProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ContentProbe"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let len = self.len.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    probe_size_for(len.get())
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

// ── FixedLeaf: a fixed-size content leaf (sizes ONLY via `measure_context`,
//    like the sibling seams' `FixedSibling`; a hook-less content leaf
//    collapses to 0×0 on the connected solve). It does NOT subscribe to any
//    signal, so its LOCAL rect is invariant across the edit — the whole
//    point of the guard: it moves ONLY because its parent moved. ─────────────
struct FixedLeaf {
    w: f32,
    h: f32,
}

impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

// ── MovedParent: a nested flex container holding two `FixedLeaf`s. It is the
//    subtree root that MOVES (its absolute origin shifts when the probe above
//    it grows) while its interior LOCAL layout is a taffy cache-hit. It emits
//    its children via `children` (so the topology walk finds them) + inserts
//    them in `register_children` (the recursive-drain contract). It borrows a
//    real `Column`'s `FlexContainer` contribution so reconcile treats it as a
//    flex container whose intrinsic size depends on its children (Auto ×
//    Auto). ─────────────────────────────────────────────────────────────────
struct MovedParent {
    /// Boxed children pending `register_children` insertion.
    inline: Vec<Box<dyn Widget>>,
    /// Arena ids after insertion.
    ids: Vec<WidgetId>,
    /// A real `Column` borrowed only for its `taffy_style_contribution`
    /// (a flex container whose intrinsic size depends on its children).
    proto: Column,
}

impl MovedParent {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
            proto: Column::new().gap(0.0),
        }
    }
}

impl Renderable for MovedParent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for MovedParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "MovedParent"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // Borrow a real `Column` (FlexContainer) contribution: a flex
        // container whose intrinsic size depends on its children, so it does
        // NOT pin a fixed `Px×Px` box and therefore lays its children out at
        // interior-relative positions that are invariant across the edit.
        self.proto.taffy_style_contribution()
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 600.0,
};

/// Ids of the moved subtree, plus the probe (whose growth causes the move).
struct Ids {
    probe: WidgetId,
    /// The subtree root that moves.
    parent: WidgetId,
    /// Every descendant of `parent` (the two fixed leaves).
    descendants: Vec<WidgetId>,
}

/// Build `Column[ ContentProbe(len), MovedParent{ FixedLeaf, FixedLeaf } ]`
/// and read back the ids via the post-registration arena topology
/// (`Widget::children`, declaration order — the P1.5.5 children-arena
/// contract). Returns `(runtime, ids)`.
fn build(len: Signal<i32>) -> (Runtime, Ids) {
    let moved = MovedParent::new(vec![
        Box::new(FixedLeaf { w: 30.0, h: 20.0 }),
        Box::new(FixedLeaf { w: 25.0, h: 15.0 }),
    ]);
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7101_0003).unwrap()));
    let column = runtime.scope_run(|| {
        Column::new()
            .child(ContentProbe { len })
            .child_boxed(Box::new(moved))
    });

    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
    runtime.set_root(root_id);

    // Outer Column children: [probe, moved].
    let mut top_kids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root Column resides in the arena")
        .children(&mut top_kids);
    assert_eq!(
        top_kids.len(),
        2,
        "fixture sanity: outer Column registered exactly its 2 inline children"
    );
    let probe = top_kids[0];
    let parent = top_kids[1];
    assert_eq!(
        runtime.arena().get(probe).unwrap().type_name(),
        "ContentProbe",
        "fixture sanity: first child is the ContentProbe"
    );
    assert_eq!(
        runtime.arena().get(parent).unwrap().type_name(),
        "MovedParent",
        "fixture sanity: second child is the MovedParent"
    );

    // MovedParent's descendants: [leaf_a, leaf_b].
    let mut descendants = Vec::new();
    runtime
        .arena()
        .get(parent)
        .expect("MovedParent resides in the arena")
        .children(&mut descendants);
    assert_eq!(
        descendants.len(),
        2,
        "fixture sanity: MovedParent registered exactly its 2 inline leaves"
    );
    for id in &descendants {
        assert_eq!(
            runtime.arena().get(*id).unwrap().type_name(),
            "FixedLeaf",
            "fixture sanity: every MovedParent child is a FixedLeaf"
        );
    }

    (
        runtime,
        Ids {
            probe,
            parent,
            descendants,
        },
    )
}

/// **The classic pruning-bug guard (MUST STAY GREEN).**
///
/// A parent that moves (its committed absolute origin shifts because a
/// sibling above it grew) forces EVERY descendant's committed rect to shift
/// by the SAME delta and marks each moved descendant `paint_dirty`. GREEN on
/// today's full O(tree) commit walk; MUST STAY GREEN after T3's
/// absolute-rect-keyed prune. A relative-rect-keyed / cache-hit-only prune
/// (the band-aid mutations in the banner) reds this file — that is the whole
/// point of the guard.
#[test]
fn parent_move_shifts_every_descendant_bounds_and_repaints_them() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let (mut runtime, ids) = build(len.clone());

            // ── Pass 1 — layout at len == 2, then paint. Paint settles the
            //    end-of-frame dirty-bit clear (runtime.rs:9810) AND snapshots
            //    `bounds_prev` (runtime.rs:9801) — the `prev_bounds` map the
            //    T3-prune predicate keys on. ────────────────────────────────
            runtime.layout(VIEWPORT);
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }

            // Snapshot the pre-edit committed rects of the WHOLE moved subtree.
            let probe_before = runtime
                .bounds_for_test_support()
                .get(ids.probe)
                .expect("probe committed after pass 1");
            let parent_before = runtime
                .bounds_for_test_support()
                .get(ids.parent)
                .expect("MovedParent committed after pass 1");
            let desc_before: Vec<(WidgetId, Rect)> = ids
                .descendants
                .iter()
                .map(|id| {
                    (
                        *id,
                        runtime
                            .bounds_for_test_support()
                            .get(*id)
                            .expect("descendant committed after pass 1"),
                    )
                })
                .collect();

            // Setup sanity — the moved subtree sits directly below the probe
            // (its origin.y == the probe's height). If not, the fixture is not
            // the reflow oracle we think it is and a later failure would be
            // ambiguous.
            assert!(
                (parent_before.origin.y - probe_size_for(2).height).abs() < 0.01,
                "setup: MovedParent must sit directly below the probe \
                 (y == {}), got {parent_before:?}",
                probe_size_for(2).height
            );

            // ── The size-CHANGING content edit on the PROBE only. Its leaves
            //    never subscribed to `len`, so ONLY the probe is dirtied; the
            //    moved subtree is CLEAN (the prune's tempting-to-skip case).
            len.set(6);
            let _pending = runtime.flush_signals();

            // Pass-2 non-vacuity: only the PROBE went layout_dirty; the moved
            // subtree stayed clean. If a leaf is dirty here the guard would be
            // measuring a self-dirtied node, not a purely-moved one.
            assert!(
                runtime
                    .arena()
                    .dirty_bits_for(ids.probe)
                    .expect("probe DirtyBits sidecar")
                    .layout_dirty(),
                "NON-VACUITY: the probe must be layout_dirty after the edit."
            );
            for id in &ids.descendants {
                assert!(
                    !runtime
                        .arena()
                        .dirty_bits_for(*id)
                        .expect("descendant DirtyBits sidecar")
                        .layout_dirty(),
                    "NON-VACUITY: descendant {id:?} must be CLEAN (it never \
                     subscribed to `len`) — the guard tests a PURELY-MOVED \
                     subtree, so a self-dirtied descendant would invalidate it."
                );
            }

            // ── Pass 2 — a real solve runs (probe is dirty); the outer Column
            //    re-places the moved subtree lower; the commit walk MUST
            //    re-derive + re-write every descendant's absolute rect and
            //    mark each moved node paint_dirty. We read the output BEFORE
            //    any pass-2 paint, so the commit-walk-set paint_dirty bit is
            //    still live (paint clears it at runtime.rs:9810).
            runtime.layout(VIEWPORT);

            let probe_after = runtime
                .bounds_for_test_support()
                .get(ids.probe)
                .expect("probe committed after pass 2");
            let parent_after = runtime
                .bounds_for_test_support()
                .get(ids.parent)
                .expect("MovedParent committed after pass 2");

            // ── NON-VACUITY: the probe genuinely grew, so the delta is a
            //    STRICTLY non-zero downward shift. A no-op edit would make the
            //    "descendants shifted" law vacuous. ──────────────────────────
            let expected_delta_y = probe_size_for(6).height - probe_size_for(2).height;
            assert!(
                expected_delta_y > 0.5,
                "NON-VACUITY: the probe's height must strictly grow (delta \
                 {expected_delta_y}), else the parent never moves and the law \
                 is vacuous."
            );
            assert!(
                (probe_after.size.height - probe_size_for(6).height).abs() < 0.01,
                "setup: probe must measure at len == 6 (height {}), got {probe_after:?}",
                probe_size_for(6).height
            );
            // The probe's OWN height genuinely changed (24 → 72): the edit was
            // a real reflow, so the measured `expected_delta_y` is the probe's
            // committed growth, not an assumption.
            let probe_grew = probe_after.size.height - probe_before.size.height;
            assert!(
                (probe_grew - expected_delta_y).abs() < 0.01,
                "NON-VACUITY: the probe's committed height must grow by \
                 {expected_delta_y} (before {probe_before:?}, after \
                 {probe_after:?}), got growth {probe_grew}."
            );
            // The parent itself moved by exactly the probe's growth.
            let parent_shift_y = parent_after.origin.y - parent_before.origin.y;
            assert!(
                (parent_shift_y - expected_delta_y).abs() < 0.01,
                "NON-VACUITY: MovedParent's origin.y must shift by the probe's \
                 height delta ({expected_delta_y}), got shift {parent_shift_y} \
                 (before {parent_before:?}, after {parent_after:?})."
            );

            // ── LEG 1 — REAL GEOMETRY: EVERY descendant's committed rect
            //    shifted by EXACTLY the parent's delta (dy == expected, dx ==
            //    0) and its SIZE is unchanged (a pure translation). This is
            //    the classic prune-bug law: a moved parent must never let a
            //    rect-equal-to-its-own-LOCAL child be skipped. A
            //    relative-rect-keyed / cache-hit-only prune freezes these at
            //    their pass-1 positions (dy == 0) → RED. ──────────────────────
            let mut frozen: Vec<(WidgetId, Rect, Rect)> = Vec::new();
            for (id, before) in &desc_before {
                let after = runtime
                    .bounds_for_test_support()
                    .get(*id)
                    .expect("descendant committed after pass 2");
                let dy = after.origin.y - before.origin.y;
                let dx = after.origin.x - before.origin.x;
                let size_moved = (after.size.width - before.size.width).abs() >= 0.01
                    || (after.size.height - before.size.height).abs() >= 0.01;
                if (dy - expected_delta_y).abs() >= 0.01 || dx.abs() >= 0.01 || size_moved {
                    frozen.push((*id, *before, after));
                }
            }
            assert!(
                frozen.is_empty(),
                "T3 CLASSIC-PRUNE-BUG VIOLATION (leg 1 — real geometry): {} \
                 descendant(s) of the MOVED parent did NOT shift by the \
                 parent's delta (expected dy == {expected_delta_y}, dx == 0, \
                 size unchanged). Offenders (id, before, after): {frozen:?}. A \
                 moved parent MUST force every descendant's absolute rect to \
                 update; a prune that keys on RELATIVE-rect / taffy-cache-hit \
                 (ignoring that the ABSOLUTE origin shifted) froze them at \
                 their pass-1 positions. The commit-walk prune must key on the \
                 ABSOLUTE rect vs prev_bounds (runtime.rs:8534), so a moved \
                 subtree root fails the equality and descends fully. Do NOT \
                 relax this delta equality; do NOT `#[ignore]`.",
                frozen.len()
            );

            // ── LEG 2 — REAL DIRTY BIT: EVERY moved descendant is
            //    `paint_dirty` (the runtime.rs:8601 `!commit_cache_hit →
            //    mark_paint` consumer fired). Partial-repaint's
            //    `compute_damage_set` needs this so the moved subtree erases
            //    its OLD pixels + draws at its NEW position (no stale ghost).
            //    Read BEFORE any pass-2 paint (paint clears bits at
            //    runtime.rs:9810). A prune that skips the descent never marks
            //    these → RED. ─────────────────────────────────────────────────
            let mut unrepainted: Vec<WidgetId> = Vec::new();
            for id in &ids.descendants {
                let paint_dirty = runtime
                    .arena()
                    .dirty_bits_for(*id)
                    .expect("descendant DirtyBits sidecar (post pass 2)")
                    .paint_dirty();
                if !paint_dirty {
                    unrepainted.push(*id);
                }
            }
            assert!(
                unrepainted.is_empty(),
                "T3 CLASSIC-PRUNE-BUG VIOLATION (leg 2 — real repaint bit): {} \
                 moved descendant(s) were NOT marked paint_dirty after they \
                 shifted position: {unrepainted:?}. The commit walk's \
                 `!commit_cache_hit → mark_paint` (runtime.rs:8601-8603) must \
                 fire for every widget whose absolute rect changed, or \
                 partial-repaint leaves a STALE GHOST at the vacated region. A \
                 prune that skipped the moved subtree's descent never re-marked \
                 these. Do NOT weaken this leg; do NOT `#[ignore]`.",
                unrepainted.len()
            );
        });
    });
}
