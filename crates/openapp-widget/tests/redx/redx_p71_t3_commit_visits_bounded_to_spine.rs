//! ════════════════════════════════════════════════════════════════════════
//! GREENED acceptance gate — Phase 7.1 / Entry T3 (Dirty-scoped commit), card
//! p7-1-20
//! ════════════════════════════════════════════════════════════════════════
//!
//! **GREENED by phase7.1 card p7-1-20** (the T3 dirty-scoped commit prune:
//! `ShadowTree::absolute_rects_pruned` / `accumulate_subtree_pruned` prune the
//! bounds-commit walk's DESCENT so a same-size-edited clean subtree is never
//! re-visited, and the runtime commit loop gates `commit_layout_side_effect`
//! / the `SizeReporter` publish on the DFS `descended` set — R3). This file
//! was authored RED (EXPECTED TO FAIL until p7-1-20) and is now an executable
//! acceptance gate that must STAY GREEN. AP#18 revert-replay recorded in the
//! p7-1-20 commit (revert the `descended` gate → both assertions re-RED;
//! record a prune-eligible root in `descended` → `clean_sum == 2` re-RED).
//!
//! Registry: docs/build/phase7.1/INDEX.md (RED-test registry, entry T3).
//! Entries source: docs/build/phase7.1/ENTRIES.md §"T3 — Dirty-scoped commit".
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## What this witness asserts (band-aid-immune, real spy counters)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Every widget in the fixture is a `CommitSpy` that OVERRIDES
//! `Widget::commit_layout_side_effect` (the leaf default no-op,
//! crates/openapp-widget/src/widget.rs:1229) to bump a per-widget
//! `Cell<u64>` counter. The counter records exactly one increment per
//! bounds-commit-walk VISIT (the runtime fires the hook once per node it
//! descends to — crates/openapp-widget/src/runtime.rs:8644-8646). This is a
//! REAL per-widget state observable, NOT a `layout::commit` trace span, a
//! return value, or a `NextWake` proxy.
//!
//! The tree (N = 12 nodes, 8 leaves ≥ the required floor) is a fixed Px×Px
//! root with THREE branches; only ONE deep leaf carries a `Signal<f32>`
//! whose set produces a SAME-SIZE change (the closure returns a FIXED extent
//! regardless of the signal value — the `"AB"`→`"BA"` equal-advance-width
//! keystroke). The other two branches (9 nodes) are entirely clean.
//!
//!   RootFrame (Px×Px)                     ← spine (has a dirty descendant)
//!   ├─ SpineBranch (flex Column)          ← spine (has a dirty descendant)
//!   │   └─ DirtyLeaf (SignalLeaf)         ← spine (the ONE dirty leaf)
//!   ├─ CleanBranchA (flex Column)         ← CLEAN — commit spy MUST stay 0
//!   │   ├─ CleanLeaf × 3                  ← CLEAN — commit spies MUST stay 0
//!   └─ CleanBranchB (flex Column)         ← CLEAN — commit spies MUST stay 0
//!       └─ CleanLeaf × 4                  ← CLEAN — commit spies MUST stay 0
//!
//! After FRAME 1 (baseline full solve+commit+paint; end-of-frame
//! `clear_all_dirty_bits` zeroes every DirtyBits) each spy's counter is reset
//! to 0. Then `Signal::set` (same-size) + `Runtime::flush_signals` +
//! `Runtime::layout(VIEWPORT)` runs FRAME 2. The two assertions:
//!
//!   ASSERTION 1 (RED today): the SUM of the 9 CLEAN-subtree spies'
//!     frame-2 commit counters == 0. Their subtrees were same-size and carry
//!     no dirty descendant, so the pruned descent never visits them.
//!
//!   ASSERTION 2 (RED today, corollary): the SUM of ALL 12 spies' frame-2
//!     commit counters ≤ the spine length (3) < N (12). Only the dirty
//!     spine (RootFrame → SpineBranch → DirtyLeaf) is descended.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why this is RED today (the gap, file:line re-derived on THIS tree)
//! ────────────────────────────────────────────────────────────────────────
//!
//! The bounds-commit walk is a FLAT loop over EVERY live node, with no
//! per-subtree prune:
//!
//! * `crates/openapp-widget/src/runtime.rs:8512` —
//!   `let connected_rects = self.shadow_tree.absolute_rects();` produces a
//!   FLAT `HashMap<WidgetId, Rect>` for EVERY live node, built by an
//!   unconditional DFS in `ShadowTree::accumulate_subtree`
//!   (crates/openapp-widget/src/shadow.rs:2492-2526 — a stack of
//!   `(node, parent_origin)` that pushes ALL children of every node reached).
//! * `crates/openapp-widget/src/runtime.rs:8513-8648` — the commit loop
//!   iterates that flat map and, PER NODE, fires
//!   `widget.commit_layout_side_effect(committed)` (runtime.rs:8644-8646).
//!   There is NO subtree prune anywhere: the loop is O(tree) every solve
//!   pass regardless of how small the dirty set is.
//!
//! So today a same-size edit on ONE deep leaf still fires the commit hook for
//! ALL 12 nodes → every CommitSpy counter is 1 in frame 2 → the 9 clean
//! spies sum to 9 (not 0) and the total is 12 (not ≤ 3). Both assertions
//! fail at the genuine downstream observable.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## What greens it (the planned production mechanism — greenability trace)
//! ────────────────────────────────────────────────────────────────────────
//!
//! T3 prunes the DESCENT inside the shadow tree's absolute-rects walk (the
//! analog of the paint commit-walk rule), NOT the flat post-hoc loop:
//!
//! 1. Give `absolute_rects` (+ its `accumulate_subtree` DFS) access to
//!    `prev_bounds` (the prior-frame committed rects) + the arena dirty set
//!    (`arena.dirty`, pub(crate) at crates/openapp-widget/src/arena.rs:310).
//!    Compute a per-subtree dirty-reachability predicate
//!    `subtree_has_dirty(node)` = ANY descendant widget's
//!    `DirtyBits.layout_dirty()` is set, built once per pass from `arena.dirty`
//!    + the shadow tree's child edges.
//! 2. In the DFS, at a subtree root whose computed absolute rect ==
//!    its `prev_bounds` rect AND `!subtree_has_dirty(node)`: DO NOT descend.
//!    Re-publish the prior-frame rects for the whole subtree verbatim (copy
//!    from `prev_bounds` into `out`) and PRUNE the children push. ANY rect
//!    change at the root (origin OR size), or any dirty descendant ⇒ descend
//!    fully (the classic pruning-bug guard: a moved parent shifts every
//!    descendant absolute rect, so a moved parent forces the full descent —
//!    pinned by the must-stay-green sibling adversarial witness).
//! 3. The runtime commit loop still iterates the resulting `out` map, so
//!    `commit_cache_hit` / `mark_paint` / the side-effect hooks fire exactly
//!    as today for the (now spine-scoped) set of genuinely-committed nodes;
//!    pruned-subtree nodes are never in `out`, so their
//!    `commit_layout_side_effect` is not called → their CommitSpy counters
//!    stay flat → ASSERTIONS 1 & 2 green.
//!
//! With T3 landed, the DirtyLeaf's same-size edit leaves the two clean
//! branches' absolute rects unchanged (`rect == prev_bounds`) AND carrying no
//! dirty descendant, so the DFS prunes them; only the spine
//! (RootFrame → SpineBranch → DirtyLeaf) has a dirty descendant and is
//! descended → 9 clean spies stay 0, total ≤ 3.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Defensive trio (ruling 3, BINDING — pinned by SIBLING witnesses)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Ruling 3 makes the defensive trio BINDING for T2/T3. This behavioral RED
//! pins the T3 prune's OBSERVABLE (commit visits ≤ spine); the trio's three
//! legs are pinned by siblings that share the same p71 harness family:
//!   (a) warm/cold equality — the `inv_p415_layout_warm_cold_equality`
//!       bit-exact oracle pattern (a fresh COLD runtime never prunes;
//!       warm-after-N-frames bounds must be `f32::to_bits`-equal), shared with
//!       T2 (see `memo_p71_warm_cold_equality_mixed_edit_sequence.rs` for the
//!       established oracle shape this phase reuses);
//!   (b) dual-walk debug cross-check — the T3 commit prune must run the
//!       UNPRUNED full accumulate into a scratch map and assert byte-identical
//!       to the pruned map under `cfg(debug_assertions)` / an env gate (the
//!       commit-walk analog of `seam_p71_dual_walk_cross_check.rs`);
//!   (c) fallback-to-full-walk — on ANY invariant violation (a pruned subtree
//!       root whose `prev_bounds` is absent, or a dual-walk mismatch) degrade
//!       to the full descent for that pass (correct-but-slow, never wrong).
//! The adversarial must-stay-green — a parent that MOVES forces every
//! descendant rect to update — is pinned by the sibling geometry witness the
//! T3 card names; THIS witness is deliberately a SAME-SIZE edit (no rect
//! change), so the prune is exercised at its intended fast path.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## AP#18 revert-replay note
//! ────────────────────────────────────────────────────────────────────────
//!
//! When T3 lands, both assertions flip GREEN. Reverting the descent-prune
//! inside `absolute_rects` / `accumulate_subtree` (back to the unconditional
//! full DFS) MUST re-RED this file at both assertions — the test asserts the
//! §T3 downstream behavior (a same-size edit on one deep leaf does commit
//! work bounded to the dirty spine), not the prune mechanism's internals. A
//! change that reds this file removed the commit prune.
//!
//! ────────────────────────────────────────────────────────────────────────
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or invert
//! its assertions (do NOT relax the clean-sum-== 0 to a bound, do NOT swap the
//! real CommitSpy `Cell` counter for a trace-span read). Per
//! docs/build/WORKFLOW_PLANNING_GUIDE.md ("RED tests on main are the point"),
//! it is an executable acceptance gate: authored RED, greened ONLY by the
//! p7-1-20 T3 production wiring, and it must STAY GREEN thereafter (a change
//! that re-REDs it removed the commit prune / the R3 `descended` gate).
//! ════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Insets, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    AlignItems, FlexDirection, LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution,
    Widget, WidgetArena,
};

// ─── singleton main-thread worker (Runtime is !Send, thread-affine) ─────────
//
// The openapp-signals runtime is main-thread-pinned (`assert_main_thread`);
// cargo runs each `#[test]` on its own OS thread, so ALL runtime touches must
// be serialized onto ONE long-lived worker thread. This is the same pattern
// every sibling behavioral witness in this crate uses.

use openapp_test_worker::on_main;

// ─── the CommitSpy observable ───────────────────────────────────────────────
//
// A per-widget `Cell<u64>` bumped once per bounds-commit-walk visit. The
// runtime fires `Widget::commit_layout_side_effect(committed)` once per node
// it descends to (runtime.rs:8644-8646); overriding the leaf-default no-op
// (widget.rs:1229) to bump the cell makes each descent a real, inspectable
// state increment — the band-aid-immune commit-visit observable.
type Spy = Rc<Cell<u64>>;

// ─── fixtures ───────────────────────────────────────────────────────────────

const LEAF_W: f32 = 40.0;
const LEAF_H: f32 = 20.0;

/// A fixed-size CLEAN leaf. Its intrinsic size is a compile-time constant, so
/// nothing dirties it across the same-size edit — its CommitSpy MUST stay 0 in
/// frame 2 once T3 prunes its (clean) branch.
struct CleanLeaf {
    spy: Spy,
}
impl Renderable for CleanLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CleanLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CleanLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: LEAF_W,
            height: LEAF_H,
        }))
    }
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // REAL commit-visit observable: bump once per commit-walk descent.
        self.spy.set(self.spy.get() + 1);
    }
}

/// The ONE dirty leaf: its intrinsic size reads a `Signal<f32>` (registering
/// the `(leaf, side, LayoutAffecting)` edge under the reconcile's per-node
/// tracking guard, shadow.rs:564-577) but returns a FIXED extent regardless of
/// the signal value — so `Signal::set(_)` genuinely dirties it via the real
/// production path while its measured size stays EQUAL (the same-size edit T3's
/// prune keys on). Also a CommitSpy so the spine visit is counted.
struct SignalLeaf {
    side: Signal<f32>,
    spy: Spy,
}
impl Renderable for SignalLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SignalLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SignalLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        // The read here (under the reconcile's per-node LayoutAffecting guard)
        // is what registers the edge; the size is FIXED regardless of value.
        let _ = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: LEAF_W,
            height: LEAF_H,
        }))
    }
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.spy.set(self.spy.get() + 1);
    }
}

/// A flex-Column branch container (Auto-sized). Also a CommitSpy. Used both
/// for the dirty spine's inner branch and for the two clean branches.
struct Branch {
    name: &'static str,
    spy: Spy,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Branch {
    fn new(name: &'static str, spy: Spy, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            name,
            spy,
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Branch {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Branch {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        self.name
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
        Some(
            TaffyStyleContribution::flex(FlexDirection::Column)
                .with_gap(4.0)
                .with_padding(Insets {
                    top: 2.0,
                    right: 2.0,
                    bottom: 2.0,
                    left: 2.0,
                })
                .with_align(AlignItems::Start),
        )
    }
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.spy.set(self.spy.get() + 1);
    }
}

const FRAME_W: f32 = 400.0;
const FRAME_H: f32 = 400.0;

/// Fixed-size (Px/Px-styled) ROOT frame. Because BOTH `width` and `height` are
/// `Dimension::Px`, the dirty cascade from the deep leaf STOPS here
/// (`ancestor_intrinsic_dep_check` returns `false`), so the frame + its clean
/// branches stay layout-CLEAN while the deep leaf is dirty — the "descendant
/// dirty, ancestor clean" regime T3's commit prune keys on. Also a CommitSpy.
struct RootFrame {
    spy: Spy,
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl RootFrame {
    fn new(spy: Spy, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            spy,
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(FRAME_W))
                .with_height(Dimension::Px(FRAME_H)),
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for RootFrame {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootFrame {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootFrame"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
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
    fn commit_layout_side_effect(
        &self,
        _committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.spy.set(self.spy.get() + 1);
    }
}

const VIEWPORT: Size = Size {
    width: 480.0,
    height: 800.0,
};

/// Every spy the fixture minted, so the test can reset all counters at
/// end-of-frame-1 and read them after frame 2.
struct Spies {
    root: Spy,
    spine_branch: Spy,
    dirty_leaf: Spy,
    /// The 9 CLEAN-subtree spies (CleanBranchA + its 3 leaves + CleanBranchB +
    /// its 4 leaves) — these MUST all read 0 after frame 2 once T3 prunes.
    clean: Vec<Spy>,
}
impl Spies {
    fn reset_all(&self) {
        self.root.set(0);
        self.spine_branch.set(0);
        self.dirty_leaf.set(0);
        for s in &self.clean {
            s.set(0);
        }
    }
    fn clean_sum(&self) -> u64 {
        self.clean.iter().map(|s| s.get()).sum()
    }
    fn total_sum(&self) -> u64 {
        self.root.get() + self.spine_branch.get() + self.dirty_leaf.get() + self.clean_sum()
    }
}

/// Build the fixture: RootFrame(Px×Px) over
/// [ SpineBranch[ SignalLeaf ], CleanBranchA[ 3×CleanLeaf ],
///   CleanBranchB[ 4×CleanLeaf ] ] and return `(runtime, root_id, side, spies)`.
fn build() -> (Runtime, WidgetId, Signal<f32>, Spies) {
    let side = Signal::new(1.0f32);

    // Spine spies.
    let root_spy: Spy = Rc::new(Cell::new(0));
    let spine_branch_spy: Spy = Rc::new(Cell::new(0));
    let dirty_leaf_spy: Spy = Rc::new(Cell::new(0));

    // Clean spies (9 total): branch A + 3 leaves, branch B + 4 leaves.
    let clean_a_spy: Spy = Rc::new(Cell::new(0));
    let clean_a_leaf_spies: Vec<Spy> = (0..3).map(|_| Rc::new(Cell::new(0))).collect();
    let clean_b_spy: Spy = Rc::new(Cell::new(0));
    let clean_b_leaf_spies: Vec<Spy> = (0..4).map(|_| Rc::new(Cell::new(0))).collect();

    let spine_branch = Branch::new(
        "SpineBranch",
        Rc::clone(&spine_branch_spy),
        vec![Box::new(SignalLeaf {
            side: side.clone(),
            spy: Rc::clone(&dirty_leaf_spy),
        })],
    );
    let clean_a = Branch::new(
        "CleanBranchA",
        Rc::clone(&clean_a_spy),
        clean_a_leaf_spies
            .iter()
            .map(|s| Box::new(CleanLeaf { spy: Rc::clone(s) }) as Box<dyn Widget>)
            .collect(),
    );
    let clean_b = Branch::new(
        "CleanBranchB",
        Rc::clone(&clean_b_spy),
        clean_b_leaf_spies
            .iter()
            .map(|s| Box::new(CleanLeaf { spy: Rc::clone(s) }) as Box<dyn Widget>)
            .collect(),
    );

    let root = RootFrame::new(
        Rc::clone(&root_spy),
        vec![Box::new(spine_branch), Box::new(clean_a), Box::new(clean_b)],
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_0003).unwrap()));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    // Collect the 9 clean spies for the assertion set.
    let mut clean: Vec<Spy> = Vec::with_capacity(9);
    clean.push(clean_a_spy);
    clean.extend(clean_a_leaf_spies);
    clean.push(clean_b_spy);
    clean.extend(clean_b_leaf_spies);

    let spies = Spies {
        root: root_spy,
        spine_branch: spine_branch_spy,
        dirty_leaf: dirty_leaf_spy,
        clean,
    };
    (runtime, root_id, side, spies)
}

/// **Phase 7.1 Entry T3 — dirty-scoped commit (commit visits ≤ spine).**
///
/// After a SAME-SIZE `Signal::set` on the ONE deep leaf, the bounds-commit
/// walk must visit only the dirty spine (RootFrame → SpineBranch → DirtyLeaf);
/// the two clean branches (9 nodes) must NOT be re-committed. Asserted on real
/// per-widget CommitSpy `Cell<u64>` counters. RED today: the flat commit loop
/// (runtime.rs:8513-8648) visits ALL 12 nodes every pass.
#[test]
fn commit_visits_bounded_to_spine_after_same_size_edit() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, root_id, side, spies) = build();

            // Resolve the topology so we can sanity-check the fixture shape.
            let mut top: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut top);
            assert_eq!(
                top.len(),
                3,
                "HARNESS PREMISE: RootFrame must own [SpineBranch, CleanBranchA, CleanBranchB]"
            );
            let spine_branch_id = top[0];
            let mut spine_kids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(spine_branch_id)
                .unwrap()
                .children(&mut spine_kids);
            assert_eq!(
                spine_kids.len(),
                1,
                "HARNESS PREMISE: SpineBranch must own exactly [SignalLeaf]"
            );
            let dirty_leaf_id = spine_kids[0];
            assert_eq!(
                runtime.arena().get(dirty_leaf_id).unwrap().type_name(),
                "SignalLeaf",
                "HARNESS PREMISE: the deep spine leaf must be the SignalLeaf"
            );

            // ── FRAME 1: baseline full solve + commit + paint ──────────────
            // Populates prev_bounds + committed bounds; the reconcile registers
            // the (dirty_leaf, side, LayoutAffecting) edge; end-of-frame paint
            // clears every DirtyBits.
            runtime.layout(VIEWPORT);
            let mut spy_painter = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy_painter);

            // Setup sanity: the deep leaf registered exactly one LayoutAffecting
            // edge to `side`. Without it, side.set() would not dirty the leaf
            // and the witness would be a proxy — fail LOUD as a SETUP error,
            // distinct from the two downstream assertions.
            assert_eq!(
                SignalRuntime::widget_subscription_count(dirty_leaf_id),
                1,
                "HARNESS PREMISE: the SignalLeaf must register exactly one \
                 (leaf, side, LayoutAffecting) edge from its taffy_style_contribution \
                 / layout read — without it, side.set() would not take the \
                 LayoutAffecting arm and the witness would be a proxy"
            );

            // Setup sanity: FRAME 1 DID commit every node (flat walk visited
            // all 12), so the fixture's spies are genuinely wired to the
            // commit hook. If any is 0 here the observable is broken.
            assert!(
                spies.root.get() >= 1
                    && spies.spine_branch.get() >= 1
                    && spies.dirty_leaf.get() >= 1,
                "HARNESS PREMISE: frame-1 full commit walk must have visited every \
                 spine node (root={}, spine_branch={}, dirty_leaf={}) — the \
                 CommitSpy hook is not wired if any is 0",
                spies.root.get(),
                spies.spine_branch.get(),
                spies.dirty_leaf.get(),
            );
            assert_eq!(
                spies.clean_sum(),
                9,
                "HARNESS PREMISE: frame-1 full commit walk must have visited all 9 \
                 clean-subtree nodes exactly once (got sum {}) — confirms every \
                 clean CommitSpy is wired and the flat walk is O(tree) today",
                spies.clean_sum(),
            );

            // ── Reset ALL spy counters at end-of-frame-1 ───────────────────
            spies.reset_all();

            // ── The SAME-SIZE content edit ─────────────────────────────────
            // Swap the signal to a DIFFERENT value; the leaf's measured size is
            // FIXED regardless, so this is the "AB"→"BA" equal-advance keystroke.
            side.set(2.0f32);
            let _ = runtime.flush_signals();

            // Confirm the edit genuinely dirtied ONLY the deep leaf's layout
            // (production LayoutAffecting path), so frame 2 has a real, minimal
            // dirty spine to scope the commit to.
            assert!(
                runtime
                    .arena()
                    .dirty_bits_for(dirty_leaf_id)
                    .map(|b| b.layout_dirty())
                    .unwrap_or(false),
                "HARNESS PREMISE: the same-size Signal::set must still mark the deep \
                 leaf layout_dirty via the LayoutAffecting edge — else frame 2 has \
                 no dirty spine to scope commit to (T1's paint-only downgrade is a \
                 SEPARATE card and is NOT landed on this tree)"
            );

            // ── FRAME 2: solve + commit (the pruned walk once T3 lands) ────
            runtime.layout(VIEWPORT);

            // ── ASSERTION 1 (RED today) — clean-subtree commit visits == 0 ──
            let clean_sum = spies.clean_sum();
            assert_eq!(
                clean_sum, 0,
                "PHASE 7.1 T3 (RED today): after a SAME-SIZE edit on the ONE deep \
                 leaf, the bounds-commit walk must NOT re-visit the 9 clean-subtree \
                 nodes (CleanBranchA + 3 leaves, CleanBranchB + 4 leaves) — their \
                 subtrees are same-size and carry no dirty descendant, so the pruned \
                 descent skips them and their CommitSpy Cell<u64> counters stay 0. \
                 Got clean-subtree commit-visit sum = {clean_sum} (each clean node \
                 was committed anew). gap: runtime.rs:8512-8648 iterates the FLAT \
                 absolute_rects map (built by the unconditional \
                 shadow.rs:2492-2526 DFS) and fires \
                 commit_layout_side_effect (runtime.rs:8644-8646) for EVERY node, \
                 with no per-subtree prune. The T3 descent-prune inside \
                 absolute_rects / accumulate_subtree (skip a subtree whose rect == \
                 prev_bounds AND !subtree_has_dirty) greens this. AP#18: reverting \
                 the prune re-REDs this assertion."
            );

            // ── ASSERTION 2 (RED today, corollary) — total ≤ spine < N ──────
            // Spine = RootFrame → SpineBranch → DirtyLeaf = 3 nodes; N = 12.
            const SPINE_LEN: u64 = 3;
            const N: u64 = 12;
            let total = spies.total_sum();
            assert!(
                total <= SPINE_LEN,
                "PHASE 7.1 T3 (RED today): total bounds-commit visits across frame 2 \
                 must be bounded to the dirty spine length ({SPINE_LEN}) < N ({N}) \
                 after a same-size edit on one deep leaf. Got total commit-visit sum \
                 = {total} (root={}, spine_branch={}, dirty_leaf={}, clean_sum={}). \
                 gap: the flat commit loop (runtime.rs:8513-8648) is O(tree) every \
                 pass — it visits all {N} nodes regardless of the dirty set. The T3 \
                 descent-prune bounds the visited set to the spine. AP#18: reverting \
                 the prune re-REDs this assertion.",
                spies.root.get(),
                spies.spine_branch.get(),
                spies.dirty_leaf.get(),
                spies.clean_sum(),
            );
        });
    });
}
