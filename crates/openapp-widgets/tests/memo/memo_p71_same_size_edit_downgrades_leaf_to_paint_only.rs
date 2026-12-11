//! INTENTIONAL RED — EXPECTED TO FAIL until phase7.1 p7-1-01
//! (Measure-memo short-circuit, the cascade stopper).
//! [Banner-alias normalization by the p7-1-01 execution maker: the
//!  entry-level id `card T1` → the canonical card id `p7-1-01`; comment-only,
//!  assertions unchanged. This file is GREEN once p7-1-01's wiring lands.]
//!
//! Registry: docs/build/phase7.1/INDEX.md (RED-test registry, entry T1).
//! Entries source: docs/build/phase7.1/ENTRIES.md §"T1 — Measure-memo
//! short-circuit (the cascade stopper)".
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHY THIS IS RED TODAY (the gap, with file:line)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! A `LayoutAffecting` signal write on a content-sized leaf UNCONDITIONALLY
//! marks the leaf `layout_dirty` and cascades a real solve — even when the
//! leaf's measured size is UNCHANGED (`"AB"` → `"BA"` at equal advance
//! width; any width-constrained editor's char counter). The
//! `LayoutAffecting` arm of `Runtime::apply_pending_signal_dirty`
//! (crates/openapp-widget/src/runtime.rs:3275-3292) does exactly two
//! things with no size check:
//!   - `arena.with_dirty_bits(id, |b| b.mark_layout())` — flips
//!     `layout_dirty` (AND `paint_dirty` + `accessibility_dirty`;
//!     dirty.rs `mark_layout`, crates/openapp-widget/src/dirty.rs:165-169);
//!   - `ancestor_walk_for_layout(id)` — cascades `mark_layout_only` up
//!     every content-dependent ancestor (runtime.rs:3286 / :3364).
//! So `layout_dirty()` is `true` for the leaf, `n_dirty_subtrees >= 1`
//! (runtime.rs:8351-8354), the P4.15.15 nothing-dirty skip gate
//! (runtime.rs:8398-8401) does NOT fire, and the SECOND layout pass runs a
//! full `compute_layout_with_measure` solve that re-invokes the leaf's
//! measure-context closure (crates/openapp-widget/src/shadow.rs:991-999).
//!
//! Both are asserted on REAL state, never a trace-span / return-value /
//! NextWake proxy (AP#15 band-aid-immune):
//!   - ASSERTION 1 fails: after `flush_signals()` the leaf's real
//!     `DirtyBits` (arena.rs:1856 `dirty_bits_for`) show
//!     `layout_dirty() == true` — the test demands it be `false`.
//!   - ASSERTION 2 fails: a real `Cell<usize>` `solve_measure_count`
//!     inside the spy widget's measure closure records ONE-OR-MORE
//!     increments across the SECOND `runtime.layout(VP)` — the test
//!     demands ZERO (the skip gate must have fired: no solve-time closure
//!     calls).
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHAT GREENS IT (the planned production mechanism — greenability trace)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! The measure-memo short-circuit in the `LayoutAffecting` arm of
//! `apply_pending_signal_dirty` (runtime.rs:3275-3292): before
//! `mark_layout()` + `ancestor_walk_for_layout`, re-invoke the leaf's
//! `measure_context(theme)` closure at its last-committed width — read from
//! the leaf's committed `bounds[leaf].size.width` (runtime.rs:173, populated
//! at commit runtime.rs:8582) — and compare the resulting raw `Size` against
//! the solve-time measure-memo entry recorded at that exact width (a minimal
//! per-widget sidecar populated at the measure-closure wrapper). [Banner
//! normalization by the p7-1-01 execution maker: the earlier prose named the
//! C61 `layout_constraints[leaf].max.width` sidecar "repopulated each solve";
//! per Ruling R1 that map is a zombie (no `.insert` anywhere), so the settled
//! mechanism sources the WIDTH from committed `bounds` and the OLD raw size
//! from the measure-memo — comment-only, the assertions never named a
//! sidecar.] On EQUALITY, downgrade the leaf's contribution to `mark_paint()`
//! ONLY (no
//! `layout_dirty`, no ancestor cascade) → ASSERTION 1 greens
//! (`paint_dirty && !layout_dirty`). With no widget `layout_dirty` this
//! frame, `n_dirty_subtrees == 0` (runtime.rs:8351-8354), the P4.15.15
//! skip gate (runtime.rs:8398-8401) fires on the second pass, the solve is
//! skipped, the closure is NOT invoked at solve time → ASSERTION 2 greens
//! (zero increments across pass 2). On INEQUALITY, cascade exactly as
//! today (the must-stay-green size-changing edit, pinned by the T1 sibling
//! guard witness). The memo's OWN re-measure runs during `flush_signals()`
//! — BEFORE the pass-2 counter snapshot — so it never pollutes ASSERTION
//! 2 (which measures increments spanning ONLY the second `layout` call).
//!
//! ═══════════════════════════════════════════════════════════════════════
//! AP#18 REVERT-REPLAY NOTE
//! ═══════════════════════════════════════════════════════════════════════
//!
//! When T1 lands, both assertions flip GREEN. Reverting the memo
//! short-circuit in the `LayoutAffecting` arm (back to the unconditional
//! `mark_layout()` + `ancestor_walk_for_layout`) MUST re-RED this file at
//! the same two assertions — the test asserts the §T1 downstream behavior
//! (equal-size content edits do zero solve work), not the memo mechanism's
//! internals. A change that reds this file removed the cascade stopper.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or invert
//! its assertions. Per docs/build/WORKFLOW_PLANNING_GUIDE.md ("RED tests on
//! main are the point"), it is an executable acceptance gate that STAYS RED
//! until the T1 production wiring lands, and is greened ONLY by that wiring.
//! ═══════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetId};
use openapp_widgets::Column;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// The openapp-signals runtime is main-thread-pinned (`assert_main_thread`);
// cargo runs each `#[test]` on its own OS thread, so ALL runtime touches
// must be serialized onto ONE long-lived worker thread. This is the same
// pattern every sibling behavioral witness in this crate uses.

use openapp_widgets_testkit::on_main;

// ── Spy fixture: an equal-size content leaf ────────────────────────────
//
// A content-sized leaf that overrides `measure_context` (the §6.2
// content-leaf shape — an `Auto × Auto` node whose size the solve derives
// from the callback; crates/openapp-widget/src/shadow.rs:1001-1017). The
// closure:
//   (1) READS the `content` Signal — this is what registers the
//       `(leaf, content, LayoutAffecting)` subscription edge, because the
//       reconcile wraps every measure-closure invocation in a
//       `push_widget_tracking(id, FieldTag::LayoutAffecting)` guard
//       (shadow.rs:991-999). So a later `content.set(..)` takes the
//       LayoutAffecting arm at runtime.rs:3275 — the gap under test.
//   (2) Returns a FIXED `Size` REGARDLESS of the content value — so
//       `"AB"` and `"BA"` measure BYTE-IDENTICAL (the same-size edit T1
//       must downgrade to paint-only).
//   (3) Increments a real `Cell<usize>` on EVERY invocation — the
//       band-aid-immune solve-work observable (a real counter, never a
//       trace span).
struct EqualSizeContentLeaf {
    /// Swapping this LayoutAffecting-tagged signal is the "content edit".
    content: Signal<u32>,
    /// Real spy counter: bumped once per measure-closure invocation.
    solve_measure_count: Rc<Cell<usize>>,
}

/// The fixed measured extent — independent of `content`, so any two
/// content values measure equal. Chosen well inside the viewport so the
/// solve never re-wraps.
const FIXED_W: f32 = 80.0;
const FIXED_H: f32 = 20.0;

impl Renderable for EqualSizeContentLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for EqualSizeContentLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let content = self.content.clone();
        let counter = Rc::clone(&self.solve_measure_count);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    // (1) Read the content signal so the LayoutAffecting edge
                    //     registers under the reconcile's tracking guard.
                    let _ = content.get();
                    // (3) Record this solve-time invocation.
                    counter.set(counter.get() + 1);
                    // (2) FIXED size, regardless of content value.
                    Size {
                        width: FIXED_W,
                        height: FIXED_H,
                    }
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Build `Column[EqualSizeContentLeaf]` and return
/// `(runtime, leaf_id, content_signal, solve_measure_count)`. The leaf id
/// is read back from the arena via `Widget::children` (declaration order,
/// per the P1.5.5 children-arena contract), exactly as
/// `seam_p415_measure_context_boundary` does.
fn build() -> (Runtime, WidgetId, Signal<u32>, Rc<Cell<usize>>) {
    let content = Signal::new(0u32);
    let counter: Rc<Cell<usize>> = Rc::new(Cell::new(0));
    let leaf = EqualSizeContentLeaf {
        content: content.clone(),
        solve_measure_count: Rc::clone(&counter),
    };
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let column = runtime.scope_run(|| Column::new().child(leaf));

    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime
        .arena_mut()
        .get(root_id)
        .expect("root Column resides in the arena")
        .children(&mut kids);
    assert_eq!(
        kids.len(),
        1,
        "fixture sanity: Column registered exactly its 1 inline child"
    );
    (runtime, kids[0], content, counter)
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

#[test]
fn memo_p71_same_size_edit_downgrades_leaf_to_paint_only() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, leaf_id, content, counter) = build();

            // ── Pass 1: full solve + paint (clears dirty bits) ─────────
            // The solve invokes the leaf's measure closure, registering
            // the `(leaf, content, LayoutAffecting)` edge and populating
            // the solve-time measure-memo (the `(width → size)` pairs the
            // closure produced) + the committed `bounds[leaf]` sidecar (the
            // width source) the flush short-circuit reads. [Banner
            // normalization by the p7-1-01 maker: the earlier prose named the
            // C61 `layout_constraints[leaf]` zombie map — comment-only.]
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Setup sanity: the leaf registered exactly one LayoutAffecting
            // edge to `content`. If this is 0 the whole witness is a proxy
            // (the edit would not take the LayoutAffecting arm) — fail loud
            // as a SETUP error, distinct from the downstream assertions.
            assert_eq!(
                SignalRuntime::widget_subscription_count(leaf_id),
                1,
                "test setup: the content-leaf must register exactly one \
                 (leaf, content, LayoutAffecting) edge from its measure \
                 closure — without it, content.set() would not take the \
                 LayoutAffecting arm and the witness would be a proxy",
            );

            // Setup sanity: dirty bits are CLEAN after the pass-1 paint
            // (end-of-frame `clear_all_dirty_bits`, runtime.rs:9810).
            let post_paint = runtime
                .arena()
                .dirty_bits_for(leaf_id)
                .expect("leaf must have a DirtyBits sidecar entry");
            assert!(
                !post_paint.layout_dirty() && !post_paint.paint_dirty(),
                "test setup: end-of-frame clear must zero the leaf's bits \
                 after pass-1 paint (got layout={} paint={})",
                post_paint.layout_dirty(),
                post_paint.paint_dirty(),
            );

            // ── The same-size content edit ─────────────────────────────
            // Swap to a DIFFERENT content value whose measured size is
            // EQUAL (the closure returns FIXED_W×FIXED_H regardless). This
            // is the `"AB"` → `"BA"` equal-advance-width keystroke.
            content.set(1u32);

            // Drain the pending widget-dirty entry into the arena sidecar.
            // The T1 memo hooks the LayoutAffecting arm reached from here.
            let _ = runtime.flush_signals();

            // ── ASSERTION 1 — real DirtyBits state ─────────────────────
            // T1 must downgrade the equal-size edit to paint-only.
            let bits = runtime
                .arena()
                .dirty_bits_for(leaf_id)
                .expect("leaf must have a DirtyBits sidecar entry");
            assert!(
                bits.paint_dirty(),
                "T1 assertion 1a: a same-size content edit must still repaint \
                 the leaf (paint_dirty). gap: runtime.rs:3275-3292 does not \
                 downgrade — this arm is unreachable RED today only because \
                 assertion 1b trips first, but the memo must set paint_dirty.",
            );
            assert!(
                !bits.layout_dirty(),
                "T1 assertion 1b (RED today): a same-size content edit must NOT \
                 mark the leaf layout_dirty — it must downgrade to paint-only so \
                 the P4.15.15 skip gate fires. gap: the LayoutAffecting arm at \
                 crates/openapp-widget/src/runtime.rs:3275-3292 unconditionally \
                 calls mark_layout() (dirty.rs:165-169) with no size check, so \
                 layout_dirty() is true. The T1 measure-memo short-circuit \
                 (re-measure at layout_constraints[leaf].max.width, compare to \
                 bounds[leaf].size, downgrade to mark_paint on equality) greens \
                 this. AP#18: reverting the memo re-REDs this assertion.",
            );

            // ── Snapshot the spy counter, then run pass 2 ──────────────
            // Any memo re-measure fired DURING flush_signals() above; the
            // snapshot here means ASSERTION 2 counts ONLY solve-time
            // invocations across the SECOND layout pass (band-aid-immune).
            let count_before_pass2 = counter.get();

            // ── Pass 2: SAME viewport ──────────────────────────────────
            // With T1 landed the leaf is paint-only → n_dirty_subtrees == 0
            // (runtime.rs:8351-8354) → the P4.15.15 skip gate fires
            // (runtime.rs:8398-8401) → the solve is skipped → the measure
            // closure is NOT invoked. Today the leaf is layout_dirty → the
            // solve runs → the closure IS invoked → the delta is >= 1.
            runtime.layout(VIEWPORT);

            // ── ASSERTION 2 — real Cell<usize> spy counter ─────────────
            let count_after_pass2 = counter.get();
            let solve_invocations = count_after_pass2 - count_before_pass2;
            assert_eq!(
                solve_invocations, 0,
                "T1 assertion 2 (RED today): the SECOND layout pass after an \
                 equal-size content edit must do ZERO solve work — the measure \
                 closure's real Cell<usize> counter must record no invocations \
                 across pass 2 (the skip gate fired). gap: today the \
                 LayoutAffecting arm (runtime.rs:3275-3292) leaves the leaf \
                 layout_dirty, so n_dirty_subtrees >= 1 and the P4.15.15 skip \
                 gate (runtime.rs:8398-8401) does NOT fire — the solve runs and \
                 re-invokes the closure (shadow.rs:991-999), so the delta is \
                 {solve_invocations}, not 0. The T1 downgrade-to-paint-only \
                 greens this. AP#18: reverting the memo re-REDs this assertion.",
            );
        });
    });
}
