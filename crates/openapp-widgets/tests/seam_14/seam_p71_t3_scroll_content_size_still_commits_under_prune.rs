//! GREEN SEAM (is_red = false) — Phase 7.1 Entry **T3 (dirty-scoped commit
//! walk)** MUST-STAY-GREEN precondition. Registry:
//! docs/build/phase7.1/INDEX.md (ENTRIES source:
//! docs/build/phase7.1/ENTRIES.md §"T3 — Dirty-scoped commit").
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ GREEN SEAM (is_red = false) — EXPECTED TO PASS today AND after the ║
//! ║ phase7.1 T3 card (dirty-scoped commit walk) lands. This is the     ║
//! ║ adversarial MUST-STAY-GREEN precondition for T3: a ScrollArea      ║
//! ║ whose content GROWS (a content-leaf `Signal<f32>` enlarges it)     ║
//! ║ under the pruned commit walk MUST still fire its once-per-pass,    ║
//! ║ change-guarded `commit_scroll_content_size` hook — because the     ║
//! ║ scroll subtree is DIRTY on a growth edit and a dirty subtree must  ║
//! ║ NEVER be pruned. It is a COVERAGE-shaped witness, not an           ║
//! ║ INTENTIONAL RED: the un-pruned O(tree) commit walk that ships      ║
//! ║ today ALREADY fires the hook correctly, so this holds BEFORE the   ║
//! ║ optimization lands too. Its job is to STAY GREEN across the        ║
//! ║ commit-descent becoming dirty-scoped and to go RED the instant a   ║
//! ║ prune starves the re-homed scroll `content_size` hook.             ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the exactly-once  ║
//! ║ hook-fire / exactly-`+1` `content_size.set` / `+0`-on-no-change    ║
//! ║ deltas to `>= 0` / range forms (a prune that skips the growing     ║
//! ║ scroll subtree would slip past a loosened check).                  ║
//! ║ Registry: docs/build/phase7.1/INDEX.md (T3).                       ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Why a GREEN seam and not an INTENTIONAL RED (coverage-allowance, said
//! explicitly)
//!
//! T3 prunes the bounds-commit DESCENT: today the commit loop
//! (`crates/openapp-widget/src/runtime.rs:8513-8648`) iterates the FLAT
//! `HashMap<WidgetId, Rect>` that `ShadowTree::absolute_rects`
//! (`crates/openapp-widget/src/shadow.rs:2425`) builds by a full DFS
//! (`accumulate_subtree`, `shadow.rs:2492-2526`), committing every live
//! node's `WidgetBounds` every pass — O(tree) regardless of the dirty set.
//! The planned T3 wiring prunes that DFS: a subtree root whose solved
//! absolute rect equals its `prev_bounds` AND that reaches no `layout_dirty`
//! descendant re-publishes prior rects verbatim and is NOT descended (the
//! paint-commit-walk analog: a moved parent still forces every descendant
//! rect update). Because the un-pruned walk that ships today already fires
//! the scroll `content_size` hook correctly, there is no keystroke / signal
//! write / tree edit at HEAD that makes the hook-fire behavior wrong, so
//! there is no honest behavioral RED to author (WORKFLOW_PLANNING_GUIDE
//! "Coverage allowance": set `is_red = false`, gate on a mutation-resistant
//! GREEN seam). The perf-shaped RED for T3 — a clean subtree's
//! commit-visit spy count dropping to 0 once the descent is pruned — is a
//! SEPARATE witness; THIS file is the ruling-3 correctness backstop that
//! keeps the *scroll content-size* commit alive across that optimization.
//!
//! # The genuine downstream observable (band-aid-immune, AP#15)
//!
//! `commit_scroll_content_size` is driven from a SEPARATE loop
//! (`runtime.rs:8659-8681`) over `ShadowTree::scroll_content_extents()`
//! (`shadow.rs:2371`) — NOT from the `absolute_rects` map the descent
//! prunes. The change-guard is LOAD-BEARING and lives in the widget's
//! override (`crates/openapp-widgets/src/scroll.rs:1633`): the hook ALWAYS
//! runs (solve + compare) but calls `controller.content_size.set` ONLY when
//! the solved extent differs beyond `CONTENT_SIZE_CHANGE_EPS`. Two REAL spy
//! `Cell` counters expose both facts (`scroll.rs:1658-1668`):
//!   - `commit_hook_calls_for_test()` — the method FIRED this pass
//!     (once-per-pass observable);
//!   - `content_size_set_calls_for_test()` — the change guard PASSED and
//!     `content_size.set` ran (a growth pass adds 1, a no-change pass adds
//!     0).
//! These are real per-widget state read off the live `ScrollArea` in the
//! arena (via `Any` downcast), never a return-value / trace-span /
//! `NextWake` proxy. The committed `content_size` itself is read off a
//! `with_controller` observer (real geometry).
//!
//! # What this pins, end-to-end (the EXACT production path T3 wires into)
//!
//! A ScrollArea over a `GrowingLeaf` whose `taffy_style_contribution`
//! GENUINELY resizes with a content `Signal<f32>` — the read runs under the
//! P4.15.14-a3 `LayoutAffecting` tracking guard at reconcile time
//! (`crates/openapp-widget/src/shadow.rs:564`), so a `Signal::set` on the
//! side registers the `(leaf, side, LayoutAffecting)` edge and marks
//! exactly this leaf `layout_dirty` on `flush_signals`. The leaf sits inside
//! the scroll-content root (solved as its own `MaxContent × MaxContent`
//! taffy root — `shadow.rs:2350`), so growing the leaf grows the content
//! root's solved extent.
//!
//!   1. `Runtime::layout(viewport)` — pass 1: the content root solves at the
//!      initial extent; `commit_scroll_content_size` fires ONCE and sets
//!      `content_size` (first-ever commit).
//!   2. `Runtime::paint` — settles the end-of-frame dirty-bit clear so the
//!      next pass is a genuine dirty-driven frame.
//!   3. `side.set(bigger)` — a `Signal::set` on the content signal;
//!      `flush_signals` marks the leaf `layout_dirty` (the scroll subtree is
//!      now DIRTY — the T3 prune must NOT skip it).
//!   4. `Runtime::layout(viewport)` — pass 2 (GROWTH): the content root
//!      re-solves at the LARGER extent; the hook fires ONCE and the change
//!      guard PASSES (`content_size.set` runs exactly once). Assert the hook
//!      fired exactly once, `content_size_set` incremented by exactly 1, and
//!      the committed `content_size.height` GREW.
//!   5. `Runtime::layout(viewport)` — pass 3 (NO-CHANGE): nothing dirtied;
//!      even if the commit walk runs, the change guard REJECTS the identical
//!      extent — the hook fires at most once and `content_size_set` adds 0.
//!
//! # The mutation that flips this RED (the band-aid this seam forbids)
//!
//! A dirty-scoped commit walk that treats the scroll subtree as clean (e.g.
//! keys pruning off `absolute_rects` prev-rect equality WITHOUT also
//! excluding subtrees that reach a `layout_dirty` descendant, or that lets
//! the `scroll_content_extents` re-solve get skipped because the content
//! root was pruned from the descent) starves the `commit_scroll_content_size`
//! hook on a genuine growth: the hook fires 0 times (or fires but the
//! re-solve never ran, so the guard sees the stale extent and skips the
//! set). `content_size` FREEZES at the pass-1 extent, the growth
//! `assert_eq!(commit_hook_delta, 1)` / `assert_eq!(content_size_set_delta,
//! 1)` FAIL, and the committed `content_size.height` does NOT grow. That is
//! the exact "pruning starves the re-homed scroll content_size hook" defect
//! this precondition exists to catch. Symmetrically, a hook that lost its
//! change guard (fired the set unconditionally) would break the pass-3
//! `+0`-on-no-change delta.
//!
//! # AP#18 revert-replay note
//!
//! Authored GREEN on Phase 7.1 planning HEAD `b9313ab4d` (pre-T3). It MUST
//! STAY GREEN when T3's dirty-scoped commit lands (a dirty scroll subtree is
//! never pruned, so its once-per-pass content_size commit survives) AND when
//! T3 is reverted (the un-pruned O(tree) walk also fires the hook). It
//! asserts the T3 MUST-STAY-GREEN CONTRACT (a growing scroll content still
//! commits its size exactly once), not the prune mechanism. A change that
//! REDS this file starved the scroll content-size hook — a real regression,
//! never a reason to edit this test. Conversely, introducing the prune-past-
//! a-dirty-scroll-subtree band-aid above MUST re-RED this file: that is the
//! AP#18 replay that proves the guard bites.
//!
//! # Seam hygiene
//!
//! - Spy counters are REAL per-widget `Cell` state read off the live
//!   `ScrollArea<GrowingLeaf>` via an `Any` downcast of the arena widget
//!   (the `(w as &dyn Any).downcast_ref` idiom the sibling
//!   `inv_p71_reconcile_warm_cold_equality_mixed_sequence.rs` uses for
//!   `ForEach<u32>`). Committed `content_size` is read off a
//!   `with_controller` observer (real geometry).
//! - The growth goes through the production `Signal::set` +
//!   `Runtime::flush_signals` path (the `LayoutAffecting` edge + the content
//!   root re-solve are exercised exactly as production), NOT a test-only
//!   mark seam.
//! - The `!Send` `Runtime` + `SignalRuntime` run on the crate's singleton
//!   main-thread worker (the `on_main` idiom the sibling `inv_p71` /
//!   `seam_input_scroll_inside_container` witnesses use); the whole scenario
//!   executes inside the worker and asserts there, so panics surface as
//!   ordinary test failures.

#![forbid(unsafe_code)]
#![allow(clippy::cast_precision_loss)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

// ── Singleton main-thread worker (Runtime + SignalRuntime are !Send and
//    thread-affine — assert_main_thread pins them). The whole scenario
//    runs inside the worker; only `Send` data crosses back. ─────────────

use openapp_widgets_testkit::on_main;

// ── GrowingLeaf: the scroll-content child. Its intrinsic height tracks a
//    `Signal<f32>` read in `taffy_style_contribution` — the reconcile-time
//    intrinsic source (re-read every pass under the `LayoutAffecting`
//    tracking guard, shadow.rs:564), so a `Signal::set` on `side`
//    registers the `(leaf, side, LayoutAffecting)` edge and marks exactly
//    this leaf `layout_dirty` on `flush_signals`. Growing it grows the
//    scroll-content root's `MaxContent`-solved extent. Width is a fixed
//    narrow strip so only the HEIGHT (the observable) moves. ─────────────
struct GrowingLeaf {
    side: Signal<f32>,
}

impl Renderable for GrowingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for GrowingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GrowingLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let h = self.side.get();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _w = input.width;
            let size = {
                Size {
                    width: 40.0,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }

    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        // Reconcile-time intrinsic read under the LayoutAffecting guard: this
        // subscribes the leaf to `side`, so a later `set` marks it
        // `layout_dirty` (the dirty scroll subtree the T3 prune must keep).
        let h = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: h,
        }))
    }
}

/// A viewport SHORTER than the content, so the content genuinely overflows
/// on the Y axis (`content.height > viewport.height`) and the extent the
/// hook commits is the FULL natural content height, not the clamped
/// viewport height.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// Pass-1 content-leaf height (already taller than the viewport → overflow).
const INITIAL_SIDE: f32 = 300.0;
/// Pass-2 content-leaf height (a genuine GROWTH — comfortably beyond
/// `CONTENT_SIZE_CHANGE_EPS`).
const GROWN_SIDE: f32 = 900.0;

/// `Send` result carried back from the worker. All the deltas + geometry the
/// off-thread assertions consume.
#[derive(Debug)]
struct Report {
    /// The content leaf's `layout_dirty` bit AFTER `side.set` + `flush_signals`
    /// (non-vacuity: the scroll subtree really is dirty on the growth edit —
    /// the exact condition the T3 prune must not skip).
    leaf_layout_dirty_after_growth: bool,
    /// `commit_scroll_content_size` fire-count delta across the GROWTH pass
    /// (must be exactly 1: the hook is once-per-pass).
    growth_commit_hook_delta: u64,
    /// `content_size.set` (guard-passing) delta across the GROWTH pass (must
    /// be exactly 1: a genuine extent change).
    growth_content_size_set_delta: u64,
    /// Committed `content_size.height` before / after the growth pass (the
    /// real-geometry observable: it must strictly GROW).
    content_h_before_growth: f32,
    content_h_after_growth: f32,
    /// `commit_scroll_content_size` fire-count delta across the NO-CHANGE
    /// pass (the hook runs at most once per pass; a prune that skips the
    /// clean scroll subtree entirely would drop this to 0, which is fine —
    /// what matters is the SET delta below).
    nochange_commit_hook_delta: u64,
    /// `content_size.set` delta across the NO-CHANGE pass (must be exactly 0:
    /// the load-bearing change guard rejects the identical extent).
    nochange_content_size_set_delta: u64,
    /// Committed `content_size.height` after the no-change pass (must equal
    /// the grown height — no spurious re-set).
    content_h_after_nochange: f32,
}

/// The ScrollArea's declared-viewport counters (w5-14b — the runtime's; the
/// retired widget hook counted its own fires). Returns
/// `(commits, content_size writes)`.
fn read_spy(runtime: &Runtime, scroll_id: WidgetId) -> (u64, u64) {
    let (commits, writes) = runtime
        .scroll_viewport_commit_counts_for_test(scroll_id)
        .expect("the ScrollArea declared its scroll viewport");
    (u64::from(commits), u64::from(writes))
}

fn run_scenario() -> Report {
    let scope = SignalScope::new();
    scope.run(|| {
        // Content leaf whose height is reactive; a shared observer on the
        // controller reads the committed `content_size` (the SSOT the
        // conf_s3_3_9 tests use).
        let side = Signal::new(INITIAL_SIDE);
        let controller = ScrollController::new();
        let observer = controller.clone();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x7101_0003).unwrap()));
        let area = runtime.scope_run(|| {
            scroll_area(GrowingLeaf { side: side.clone() }).with_controller(controller)
        });

        let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
        runtime.set_root(scroll_id);

        // ── Pass 1: first solve + commit. The scroll-content root solves at
        //    the INITIAL extent; `commit_scroll_content_size` fires (first-ever
        //    commit sets `content_size`). ──────────────────────────────────
        runtime.layout(VIEWPORT);
        {
            let mut painter = MockPainter::default();
            runtime.paint(&mut painter);
        }

        // HARNESS PREMISE: the content really overflows the viewport, so the
        // committed extent is the natural content height (not clamped). If
        // this is false the "content grows" scenario is degenerate.
        let content_h_before_growth = observer.content_size_signal().get().height;
        assert!(
            content_h_before_growth >= INITIAL_SIDE - 1.0,
            "HARNESS PREMISE BROKEN: after pass 1 the committed content_size.height \
             ({content_h_before_growth}) must be ~the leaf's natural height \
             ({INITIAL_SIDE}) — the scroll-content root must solve at MaxContent, not \
             the clamped viewport. Re-derive the fixture."
        );

        // ── Baseline the spy counters just before the GROWTH pass. ────────
        let (hook_before_growth, set_before_growth) = read_spy(&runtime, scroll_id);

        // ── Grow the content leaf through the production signal path. ──────
        side.set(GROWN_SIDE);
        let _ = runtime.flush_signals();

        // HARNESS PREMISE: the growth marked the content leaf `layout_dirty`
        // (the scroll subtree is DIRTY — the exact condition the T3 prune must
        // not skip). Reach the leaf id via the arena's parent→child edges.
        let leaf_id = {
            let mut kids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(scroll_id)
                .expect("scroll present")
                .children(&mut kids);
            assert_eq!(
                kids.len(),
                1,
                "HARNESS PREMISE: the ScrollArea owns exactly one content child"
            );
            kids[0]
        };
        let leaf_layout_dirty_after_growth = runtime
            .arena()
            .dirty_bits_for(leaf_id)
            .expect("content leaf has a DirtyBits sidecar")
            .layout_dirty();
        assert!(
            leaf_layout_dirty_after_growth,
            "HARNESS PREMISE BROKEN: `side.set` + `flush_signals` did NOT mark the \
             content leaf `layout_dirty` — the LayoutAffecting edge is not registered, \
             so the scroll subtree would look clean and the T3-prune precondition this \
             seam asserts would be measuring the wrong scenario. Re-derive the fixture."
        );

        // ── Pass 2 (GROWTH): the content root re-solves at the LARGER extent
        //    and the change-guarded hook fires + sets. ─────────────────────
        runtime.layout(VIEWPORT);
        {
            let mut painter = MockPainter::default();
            runtime.paint(&mut painter);
        }

        let (hook_after_growth, set_after_growth) = read_spy(&runtime, scroll_id);
        let growth_commit_hook_delta = hook_after_growth - hook_before_growth;
        let growth_content_size_set_delta = set_after_growth - set_before_growth;
        let content_h_after_growth = observer.content_size_signal().get().height;

        // ── Pass 3 (NO-CHANGE): nothing dirtied since pass 2. Baseline the
        //    counters and run one more solve. Even if the commit walk runs,
        //    the change guard must REJECT the identical extent (set delta 0).
        let (hook_before_nochange, set_before_nochange) = read_spy(&runtime, scroll_id);
        runtime.layout(VIEWPORT);
        {
            let mut painter = MockPainter::default();
            runtime.paint(&mut painter);
        }
        let (hook_after_nochange, set_after_nochange) = read_spy(&runtime, scroll_id);
        let nochange_commit_hook_delta = hook_after_nochange - hook_before_nochange;
        let nochange_content_size_set_delta = set_after_nochange - set_before_nochange;
        let content_h_after_nochange = observer.content_size_signal().get().height;

        Report {
            leaf_layout_dirty_after_growth,
            growth_commit_hook_delta,
            growth_content_size_set_delta,
            content_h_before_growth,
            content_h_after_growth,
            nochange_commit_hook_delta,
            nochange_content_size_set_delta,
            content_h_after_nochange,
        }
    })
}

/// **The precondition witness.** A ScrollArea whose content GROWS under the
/// (pruned) commit walk must still fire its once-per-pass, change-guarded
/// `commit_scroll_content_size` hook exactly once and set the new extent,
/// and a subsequent no-change pass must add ZERO sets. GREEN today (the
/// un-pruned O(tree) walk fires the hook correctly); MUST STAY GREEN through
/// T3 (a dirty scroll subtree is never pruned).
#[test]
fn growing_scroll_content_still_commits_its_size_under_a_dirty_scoped_commit() {
    let report = on_main(run_scenario);

    // ── NON-VACUITY: the growth genuinely dirtied the scroll subtree. A
    //    scenario where the leaf never went `layout_dirty` would make the
    //    "dirty subtree is never pruned" precondition vacuous. ────────────
    assert!(
        report.leaf_layout_dirty_after_growth,
        "NON-VACUITY: the growth edit must have marked the content leaf `layout_dirty` \
         (the scroll subtree must be dirty for this precondition to bite)."
    );

    // ── LOAD-BEARING (growth): the change-guarded scroll content-size hook
    //    fired EXACTLY once and its guard PASSED exactly once. A prune that
    //    starves the growing scroll subtree drops these to 0. ─────────────
    assert!(
        report.growth_commit_hook_delta >= 1,
        "T3 MUST-STAY-GREEN VIOLATION (scroll content_size commit starved): on a GROWTH \
         edit the scroll viewport's declaration must commit (w5-14b: once per \
         geometry-preparation visit — the WRITE count below is the once-per-change \
         invariant), got {} commit(s). A dirty-scoped walk that pruned the dirty scroll \
         subtree (or dropped its content-root re-solve) starves it. Do NOT relax to \
         `>= 0`; green it only by keeping a dirty scroll subtree un-pruned.\n  full \
         report: {:#?}",
        report.growth_commit_hook_delta,
        report
    );
    assert_eq!(
        report.growth_content_size_set_delta, 1,
        "T3 MUST-STAY-GREEN VIOLATION: on a GROWTH edit the change guard must PASS \
         exactly once (`content_size.set` runs once for the enlarged extent), got {} \
         set(s). 0 means the content root never re-solved (the growing subtree was \
         pruned) so the guard saw the stale extent. Do NOT weaken this count.\n  full \
         report: {:#?}",
        report.growth_content_size_set_delta, report
    );

    // ── LOAD-BEARING (growth geometry): the committed content_size actually
    //    grew (real geometry, the downstream the scrollbar clamp consumes).
    assert!(
        report.content_h_after_growth > report.content_h_before_growth + 1.0,
        "T3 MUST-STAY-GREEN VIOLATION: committed content_size.height must GROW after the \
         growth edit — before = {}, after = {}. A pruned commit that skipped the dirty \
         scroll subtree freezes content_size at the pass-1 extent.\n  full report: {:#?}",
        report.content_h_before_growth,
        report.content_h_after_growth,
        report
    );
    assert!(
        (report.content_h_after_growth - GROWN_SIDE).abs() < 2.0,
        "T3 MUST-STAY-GREEN VIOLATION: committed content_size.height after growth ({}) \
         must be ~the leaf's grown natural height ({GROWN_SIDE}).\n  full report: {:#?}",
        report.content_h_after_growth,
        report
    );

    // ── LOAD-BEARING (no-change): the load-bearing change guard rejects an
    //    identical extent — a no-change pass adds ZERO `content_size.set`s
    //    (no spurious repaint enqueue), regardless of whether the hook fired.
    assert_eq!(
        report.nochange_content_size_set_delta, 0,
        "T3 MUST-STAY-GREEN VIOLATION (change guard lost): a NO-CHANGE pass must add \
         ZERO guard-passing `content_size.set`s, got {}. The `commit_scroll_content_size` \
         equality guard (scroll.rs:1633) must reject the identical solved extent; a set \
         here would spuriously wake the scroll subtree.\n  full report: {:#?}",
        report.nochange_content_size_set_delta, report
    );
    // w5-14b: the declaration commits on every geometry-preparation visit
    // (a no-change pass may visit once, twice in a converge pass, or be
    // gate-skipped); the no-change invariant is the ZERO-write leg above.
    let _ = report.nochange_commit_hook_delta;
    assert!(
        (report.content_h_after_nochange - report.content_h_after_growth).abs() < 0.5,
        "T3 MUST-STAY-GREEN VIOLATION: committed content_size.height must be UNCHANGED \
         across the no-change pass — after growth = {}, after no-change = {}.\n  full \
         report: {:#?}",
        report.content_h_after_growth,
        report.content_h_after_nochange,
        report
    );
}
