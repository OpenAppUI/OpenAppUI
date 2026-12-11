//! GREEN SEAM (is_red = false) — Phase 7.1 card **T1** (measure-memo
//! short-circuit) MUST-STAY-GREEN adversarial guard. Registry:
//! docs/build/phase7.1/INDEX.md (ENTRIES source: docs/build/phase7.1/ENTRIES.md
//! §"T1 — Measure-memo short-circuit").
//!
//! # WHY THIS IS GREEN, NOT RED (coverage-allowance, said explicitly)
//!
//! T1's *payoff* witness (an EQUAL-size content edit downgrades to
//! `paint_dirty && !layout_dirty` and does ZERO solve work) is RED today
//! and greens when the memo lands. THIS file is its adversarial TWIN: the
//! anti-band-aid guard that a memo which downgrades UNCONDITIONALLY would
//! flip RED. It asserts the behavior the memo must NOT break — a
//! size-CHANGING content edit still reflows — which is **already correct on
//! today's unconditional cascade**, so it is GREEN now and MUST STAY GREEN
//! through T1. Per the WORKFLOW_PLANNING_GUIDE coverage allowance, a card
//! whose clean behavioral RED is owned by a *sibling* witness gates its
//! anti-regression half on a mutation-resistant GREEN seam like this one.
//!
//! # WHAT THIS PINS (the genuine observable — committed `WidgetBounds`, the
//! map hit-testing + paint + the commit-walk consume; never a return-value
//! / trace-span / `NextWake` proxy)
//!
//! A content-sized leaf (`ContentProbe`) whose `Widget::measure_context`
//! closure GENUINELY resizes with a content `Signal<i32>` — the exact shape
//! of a real `Text` leaf, which reads `self.content.get()` inside its
//! measure closure (crates/openapp-widget/src/widget.rs:368; the read runs
//! under the P4.15.14-a3 `LayoutAffecting` tracking guard at both the
//! reconcile-time construction, crates/openapp-widget/src/shadow.rs:564 +
//! :943, and the solve-time invocation, shadow.rs:972+). It sits ABOVE a
//! `FixedSibling` in a `Column`, so the probe's reflowed height moves the
//! sibling's `origin.y` — the downstream reflow the commit-walk publishes.
//!
//! End-to-end, exercising the EXACT production path T1 wires into:
//!
//!   1. `Runtime::layout(viewport)` — pass 1: the probe measures at
//!      `len == 2` (height 24), the sibling is placed below it at y = 24.
//!   2. `Runtime::paint` — settles the end-of-frame dirty-bit clear so the
//!      next pass is a genuine dirty-driven frame (not a first-touch pass).
//!   3. `len.set(6)` — a `Signal::set` on the content signal. It enqueues a
//!      `(probe_id, FieldTag::LayoutAffecting)` pending-widget-dirty entry
//!      (the edge registered by the measure-closure read).
//!   4. `Runtime::flush_signals()` — drains the entry through
//!      `apply_pending_signal_dirty`'s **`FieldTag::LayoutAffecting` arm**
//!      (crates/openapp-widget/src/runtime.rs:3275-3292) — `mark_layout` on
//!      the probe + `ancestor_walk_for_layout` up the Column. THIS is the
//!      exact branch T1 inserts its memo short-circuit before.
//!   5. `Runtime::layout(viewport)` — pass 2: `n_dirty_subtrees > 0`, so the
//!      P4.15.15 nothing-dirty skip gate (runtime.rs:8398) does NOT skip; a
//!      real solve runs; the probe re-measures at `len == 6` (height 72) and
//!      the commit walk (runtime.rs:8529+) writes the NEW `WidgetBounds` for
//!      the probe AND re-places the sibling below it (y = 72), marking each
//!      `paint_dirty` on its bounds change (runtime.rs:8601).
//!
//! Assertions (strict `Rect` PartialEq — openapp-geo/src/rect.rs:22 derives
//! `PartialEq`; the observable is real geometry, read via
//! `Runtime::bounds_for_test_support`, runtime.rs:10217):
//!   - the probe's committed rect STRICTLY changed (24 → 72 px tall);
//!   - the reflowed sibling's committed rect STRICTLY changed (y 24 → 72) —
//!     the commit-walk reflow-on-bounds-change consumer, runtime.rs:8601.
//!
//! # THE MUTATION THAT FLIPS THIS RED (the band-aid this guard forbids)
//!
//! T1's payoff mechanism downgrades an EQUAL-size content-leaf edit from
//! `mark_layout` (+ cascade) to `mark_paint` only, so the P4.15.15 skip gate
//! (runtime.rs:8398 — `n_dirty_subtrees == 0` ⇒ SKIP branch re-publishes
//! `prev_bounds` verbatim, runtime.rs:8412) elides the whole pass. The
//! CORRECT memo makes this downgrade **iff the re-measured size equals the
//! last committed size**; its UNEQUAL path is byte-identical to today
//! (`mark_layout` + `ancestor_walk_for_layout`).
//!
//! An OVER-EAGER (band-aid) memo that downgrades **unconditionally** — i.e.
//! skips the `(resolved_width, measured_size)` equality check and always
//! demotes a content-leaf `LayoutAffecting` edit to `mark_paint` — leaves
//! `n_dirty_subtrees == 0` even on this SIZE-CHANGING edit. The skip gate
//! then re-publishes `prev_bounds` verbatim: the probe rect FREEZES at
//! height 24 and the sibling FREEZES at y = 24. Both `assert_ne!`s below
//! FAIL (RED). That is the exact defect this guard exists to catch: a memo
//! that "greens the perf witness" by breaking reflow. This file is what
//! makes the equality-gated memo the ONLY passing implementation.
//!
//! # AP#18 REVERT-REPLAY NOTE
//!
//! Authored GREEN on Phase 7.1 planning HEAD (pre-T1); it MUST STAY GREEN
//! when T1's memo short-circuit lands (the memo's UNEQUAL path is
//! byte-identical to today's cascade, so a size-changing edit still reflows)
//! AND when T1 is reverted (reverting T1 restores the unconditional cascade,
//! which also reflows). It asserts the ARCH §12.3 LayoutAffecting-reflow
//! CONTRACT (a genuine size change reaches committed bounds), not the memo
//! mechanism. A change that REDS this file broke size-changing reflow — that
//! is a real regression, never a reason to edit this test. Conversely,
//! deleting the memo's equality check (the band-aid mutation above) MUST
//! re-RED this file: that is the AP#18 replay that proves the guard bites.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken the strict
//! `assert_ne!` rect inequalities to size-only / approximate forms (an
//! over-eager memo that freezes the sibling's `origin.y` while the probe
//! height changes would slip past a probe-only or size-only check). It is an
//! executable acceptance gate registered in docs/build/phase7.1/INDEX.md.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetId};
use openapp_widgets::Column;

// ── Phase 7.1 p7-1-01 execution-authored EQUAL-size fixture ────────────
//
// A content-sized leaf whose measure closure READS an `equal: Signal<u32>`
// (registering the LayoutAffecting edge, so `equal.set` takes the arm T1
// downgrades) but returns a FIXED size regardless of the value — so any two
// `equal` values measure BYTE-IDENTICAL (the same-size downgrade class). Used
// by the multi-dirty-isolation arm (obligation #2) and the memo-hit smoke
// (obligation #3) below. Reuses this file's harness + `Column` fixture.
const EQUAL_W: f32 = 50.0;
const EQUAL_H: f32 = 18.0;

struct EqualLeaf {
    equal: Signal<u32>,
}

impl Renderable for EqualLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for EqualLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EqualLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let equal = self.equal.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    let _ = equal.get();
                    Size {
                        width: EQUAL_W,
                        height: EQUAL_H,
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

// ── Singleton worker (thread-affinity routing, ARCH §4.3) ─────────────
// The signals runtime is pinned to the first thread that touches it and
// panics on cross-thread access; `cargo test` runs test fns on a worker
// pool, so every signal-touching body funnels onto ONE shared worker
// thread. Mirrors `seam_p415_measure_context_boundary.rs` /
// `seam_resize_reflows_layout.rs`.

use openapp_widgets_testkit::on_main;

// ── Content oracle ─────────────────────────────────────────────────────

/// Per-"line" height. The probe's height is `LINE_H * len`, so a strictly
/// different `len` is a strictly different measured size — a GENUINE
/// content-driven reflow (never an equal-size no-op).
const LINE_H: f32 = 12.0;
/// Fixed content width — width-agnostic so the reflow is unambiguously the
/// HEIGHT change (the axis that moves the sibling below it).
const CONTENT_W: f32 = 40.0;

/// `len` (a content-signal value) → the leaf's measured size. Strictly
/// monotonic in `len`, so `size_for(a) != size_for(b)` whenever `a != b`.
fn size_for(len: i32) -> Size {
    Size {
        width: CONTENT_W,
        height: LINE_H * (len.max(1) as f32),
    }
}

// ── Fixtures ──────────────────────────────────────────────────────────

/// A content-sized leaf whose measured size GENUINELY tracks a content
/// `Signal<i32>` — the shape of a real `Text` leaf (reads its content
/// signal inside the measure closure). `measure_context` returns a
/// width→`Size` closure reading `len.get()`, so:
///   - the reconcile-time construction read (shadow.rs:943) AND the
///     solve-time invocation read (shadow.rs:972+) both run under the
///     `LayoutAffecting` tracking guard, registering a
///     `(id, len, LayoutAffecting)` edge (full-tuple dedup, P3.6 SD-4);
///   - `len.set(..)` therefore enqueues a `(id, LayoutAffecting)` entry
///     that `apply_pending_signal_dirty`'s LayoutAffecting arm
///     (runtime.rs:3275) applies as `mark_layout` + ancestor walk.
/// `Renderable::layout` mirrors the SAME law for the bridged read surface.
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

    /// Content-sized leaf hook: an `Auto × Auto` node carrying this closure
    /// (the ARCH §6.2 measure-context mechanism). The closure reads the
    /// content signal, so its size tracks `len` — a strictly different `len`
    /// commits a strictly different rect. Reading `len` here (both at
    /// construction and at every invocation) is what registers the
    /// `LayoutAffecting` edge the T1 memo consults + would downgrade.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let len = self.len.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    size_for(len.get())
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A fixed-size sibling placed BELOW the probe in the `Column`. Its
/// committed `origin.y` == the probe's reflowed height, so it is the
/// downstream reflow observable: when the probe grows, the sibling must
/// move down (the commit-walk reflow-on-bounds-change consumer,
/// runtime.rs:8601). Width-agnostic, `len`-independent — it does NOT
/// subscribe to `len`, so an over-eager memo cannot "accidentally" reflow
/// it: it moves ONLY because the probe's reflow re-ran the Column solve.
struct FixedSibling;

impl Renderable for FixedSibling {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FixedSibling {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedSibling"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}

    /// Fixed intrinsic leaf on the connected tree: sizes ONLY via this hook
    /// (a hook-less content leaf collapses to 0×0 on the connected solve).
    /// Width-agnostic, `len`-independent — never subscribes to `len`.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                Size {
                    width: 30.0,
                    height: 20.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Build `Column[ContentProbe(len), FixedSibling]`, returning
/// `(runtime, probe_id, sibling_id)`. Child ids are read back from the
/// post-registration arena via `Widget::children` (declaration order, the
/// P1.5.5 children-arena contract) — the same readback the sibling seam
/// tests use.
fn build(len: Signal<i32>) -> (Runtime, WidgetId, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let column = runtime.scope_run(|| {
        Column::new()
            .child(ContentProbe { len })
            .child(FixedSibling)
    });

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
        2,
        "fixture sanity: Column registered exactly its 2 inline children"
    );
    (runtime, kids[0], kids[1])
}

// ── The guard ──────────────────────────────────────────────────────────

/// MUST-STAY-GREEN: a size-CHANGING content-signal edit STILL reflows the
/// leaf's committed bounds AND repositions its reflowed sibling.
///
/// GREEN today (unconditional LayoutAffecting cascade). GREEN after T1 (the
/// memo's UNEQUAL path is byte-identical to today). RED under the band-aid
/// (an over-eager memo that downgrades unconditionally → `n_dirty_subtrees
/// == 0` → the P4.15.15 skip gate re-publishes stale `prev_bounds` → both
/// rects freeze). See the module banner for the exact mutation.
#[test]
fn size_changing_edit_still_reflows_leaf_and_moves_sibling_bounds() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let (mut runtime, probe_id, sibling_id) = build(len.clone());

            // The viewport stays CONSTANT across both passes — so the reflow
            // in pass 2 is driven SOLELY by the content-signal edit, never by
            // a viewport change (which would reflow regardless of the memo).
            let viewport = Size {
                width: 200.0,
                height: 400.0,
            };

            // ── Pass 1 — layout at len == 2, then paint so the end-of-frame
            //    clear settles the dirty bits. Probe height = 24 (2 lines),
            //    sibling placed directly below at y = 24.
            runtime.layout(viewport);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            let probe_before = runtime
                .bounds_for_test_support()
                .get(probe_id)
                .expect("probe has committed bounds after pass 1");
            let sibling_before = runtime
                .bounds_for_test_support()
                .get(sibling_id)
                .expect("sibling has committed bounds after pass 1");

            // Setup sanity — the fixture is behaving as the reflow oracle
            // predicts BEFORE the edit (so a post-edit failure is unambiguous).
            let expected_before = size_for(2);
            assert!(
                (probe_before.size.height - expected_before.height).abs() < 0.01,
                "setup: probe must measure at len == 2 (height {}), got {probe_before:?}",
                expected_before.height
            );
            assert!(
                (sibling_before.origin.y - expected_before.height).abs() < 0.01,
                "setup: sibling must sit directly below the probe (y == {}), got {sibling_before:?}",
                expected_before.height
            );

            // ── The size-CHANGING content edit ─────────────────────────────
            // Write the content signal to a STRICTLY-DIFFERENT-size state
            // (2 → 6 ⇒ height 24 → 72). This is a genuine LayoutAffecting
            // change; the memo must NOT downgrade it. `flush_signals()` drains
            // the pending `(probe_id, LayoutAffecting)` entry through the
            // arm at runtime.rs:3275 (`mark_layout` + ancestor walk).
            len.set(6);
            let _pending = runtime.flush_signals();

            // ── Pass 2 — a real solve MUST run (n_dirty_subtrees > 0), the
            //    probe re-measures at len == 6, and the commit walk writes the
            //    grown rect + re-places the sibling below it (y = 72).
            runtime.layout(viewport);

            let probe_after = runtime
                .bounds_for_test_support()
                .get(probe_id)
                .expect("probe has committed bounds after pass 2");
            let sibling_after = runtime
                .bounds_for_test_support()
                .get(sibling_id)
                .expect("sibling has committed bounds after pass 2");

            // ── Leg 1 — the leaf's committed rect STRICTLY changed (real
            //    geometry, strict `Rect` PartialEq). If this equals the
            //    pre-edit rect, an over-eager memo downgraded a size-changing
            //    edit to paint-only and the skip gate froze the tree.
            assert_ne!(
                probe_before, probe_after,
                "T1 anti-band-aid (leg 1): a size-changing content edit \
                 (len 2 → 6) MUST reflow the content leaf's committed bounds, \
                 but the rect is unchanged ({probe_before:?}). An over-eager \
                 memo downgraded a GENUINE size change to paint-only \
                 (n_dirty_subtrees == 0), so the P4.15.15 skip gate \
                 (runtime.rs:8398) re-published stale prev_bounds \
                 (runtime.rs:8412). The memo must only downgrade on TRUE \
                 (resolved_width, measured_size) equality — its unequal path \
                 must stay the mark_layout + ancestor-walk cascade."
            );
            // Belt-and-braces on the reflow DIRECTION: the grown edit is
            // strictly taller (the §6.2 content-reflow invariant).
            let expected_after = size_for(6);
            assert!(
                (probe_after.size.height - expected_after.height).abs() < 0.01,
                "T1 anti-band-aid (leg 1): committed probe height must track \
                 len == 6 (expected {}), got {probe_after:?}",
                expected_after.height
            );

            // ── Leg 2 — the reflowed SIBLING's committed rect STRICTLY
            //    changed: the Column re-placed it below the grown probe
            //    (y 24 → 72). This is the commit-walk reflow-on-bounds-change
            //    consumer (runtime.rs:8601) that the paint-cascade decouple
            //    depends on. A memo that froze the pass would freeze the
            //    sibling too — this leg catches a probe-only band-aid that
            //    reflowed the leaf but not the surrounding layout.
            assert_ne!(
                sibling_before, sibling_after,
                "T1 anti-band-aid (leg 2): the reflowed sibling MUST move when \
                 the probe above it grows (y 24 → 72), but its committed rect \
                 is unchanged ({sibling_before:?}). The content edit's reflow \
                 did not propagate through the Column solve to the sibling — \
                 the memo suppressed an independently-observable downstream \
                 reflow (the commit-walk bounds-change consumer, \
                 runtime.rs:8601)."
            );
            assert!(
                (sibling_after.origin.y - expected_after.height).abs() < 0.01,
                "T1 anti-band-aid (leg 2): the sibling must be re-placed \
                 directly below the grown probe (y == {}), got {sibling_after:?}",
                expected_after.height
            );
        });
    });
}

/// Build `Column[EqualLeaf(equal), ContentProbe(len)]`, returning
/// `(runtime, equal_leaf_id, probe_id)`. The EqualLeaf downgrades on an
/// `equal.set`; the ContentProbe genuinely resizes on a `len.set`.
fn build_mixed(equal: Signal<u32>, len: Signal<i32>) -> (Runtime, WidgetId, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let column = runtime.scope_run(|| {
        Column::new()
            .child(EqualLeaf { equal })
            .child(ContentProbe { len })
    });

    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime
        .arena_mut()
        .get(root_id)
        .expect("root Column resides in the arena")
        .children(&mut kids);
    assert_eq!(kids.len(), 2, "fixture sanity: 2 inline children");
    (runtime, kids[0], kids[1])
}

/// **Obligation #2 (D-T1-MIXED-DIRTY-ISOLATION) — the memo removes ONLY the
/// equal leaf's own contribution; an INDEPENDENT dirty widget in the SAME
/// flush keeps the pass running.**
///
/// A same-size edit on `EqualLeaf` (downgraded to paint-only) AND a
/// size-changing edit on `ContentProbe` (genuine reflow) are flushed
/// TOGETHER. The apply loop processes each pending entry independently
/// (runtime.rs:3228), so the probe's `mark_layout` keeps `n_dirty_subtrees >
/// 0` ⇒ the P4.15.15 skip gate does NOT fire ⇒ the pass runs and the probe
/// reflows. The observable is REAL geometry (the probe's committed bounds
/// strictly change) + REAL `DirtyBits` (the equal leaf is paint-only, the
/// probe is layout_dirty) — never a proxy.
///
/// AP#18: an over-eager memo that downgraded the probe too (or that suppressed
/// the pass) would freeze the probe → the reflow assertion RED.
#[test]
fn mixed_dirty_flush_still_runs_the_pass_for_the_independent_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let equal = Signal::new(0u32);
            let len = Signal::new(2_i32);
            let (mut runtime, equal_leaf_id, probe_id) = build_mixed(equal.clone(), len.clone());

            let viewport = Size {
                width: 200.0,
                height: 400.0,
            };

            // ── Pass 1 + paint (settle dirty bits). ────────────────────────
            runtime.layout(viewport);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            let probe_before = runtime
                .bounds_for_test_support()
                .get(probe_id)
                .expect("probe has committed bounds after pass 1");

            // ── BOTH edits in the SAME flush: equal-size on EqualLeaf +
            //    size-changing on ContentProbe. ──────────────────────────────
            equal.set(1u32); // same-size ⇒ downgrade candidate
            len.set(6); // size-changing ⇒ genuine reflow
            let _ = runtime.flush_signals();

            // The equal leaf downgraded to paint-only (its OWN contribution
            // removed): paint_dirty && !layout_dirty.
            let equal_bits = runtime
                .arena()
                .dirty_bits_for(equal_leaf_id)
                .expect("equal leaf has a DirtyBits entry");
            assert!(
                equal_bits.paint_dirty() && !equal_bits.layout_dirty(),
                "mixed-dirty (obligation #2): the equal-size leaf must be \
                 downgraded to paint-only (got layout={} paint={})",
                equal_bits.layout_dirty(),
                equal_bits.paint_dirty(),
            );

            // The INDEPENDENT probe stays layout_dirty ⇒ n_dirty_subtrees > 0
            // ⇒ the pass must NOT be skipped.
            let probe_bits = runtime
                .arena()
                .dirty_bits_for(probe_id)
                .expect("probe has a DirtyBits entry");
            assert!(
                probe_bits.layout_dirty(),
                "mixed-dirty (obligation #2): the independent size-changing \
                 widget must stay layout_dirty so the pass still runs — the memo \
                 must remove ONLY the equal leaf's own contribution, never \
                 suppress an independently-dirty pass",
            );

            // ── Pass 2 — the pass MUST run: the probe reflows (real geometry).
            runtime.layout(viewport);
            let probe_after = runtime
                .bounds_for_test_support()
                .get(probe_id)
                .expect("probe has committed bounds after pass 2");
            assert_ne!(
                probe_before, probe_after,
                "mixed-dirty (obligation #2): the independent probe MUST reflow \
                 in the same flush as an equal-size downgrade — the memo removed \
                 only the equal leaf's contribution, so n_dirty_subtrees stayed \
                 > 0 and the pass ran. A frozen probe means the memo wrongly \
                 suppressed an independently-dirty pass."
            );
        });
    });
}

/// **Obligation #3 (memo-lookup-hit smoke) — the memo actually holds an entry
/// at the leaf's committed width after pass 1.**
///
/// The downgrade's greenability depends on the solve invoking the closure at
/// EXACTLY the width the flush reads (`bounds[leaf].size.width`). This
/// confirms — via the test-only accessor
/// `t1_memo_has_entry_at_committed_width_for_test` (NO new public API) — that
/// the memo is populated at that width for a Start-aligned content leaf.
/// If a leaf class committed a width its closure never saw (cross-axis
/// stretch), this would be a correct-but-unoptimized MISS, not a bug — the
/// documented D-T1-CROSS-AXIS-STRETCH-FENCE. This fixture uses `Column::new()`
/// (AlignItems::Start default), so it HITS.
#[test]
fn memo_holds_entry_at_committed_width_after_solve() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let equal = Signal::new(0u32);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let column = runtime.scope_run(|| Column::new().child(EqualLeaf { equal }));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
            runtime.set_root(root_id);
            let mut kids = Vec::new();
            runtime
                .arena_mut()
                .get(root_id)
                .expect("root Column resides in the arena")
                .children(&mut kids);
            let leaf_id = kids[0];

            // Before any solve: no committed bounds ⇒ no memo hit (the
            // conservative first-frame miss).
            assert!(
                !runtime.t1_memo_has_entry_at_committed_width_for_test(leaf_id),
                "obligation #3: before the first solve the memo must have NO \
                 entry (no committed bounds yet — the conservative first-frame \
                 miss falls through to today's cascade)"
            );

            // ── Pass 1 (real solve) populates the memo at the committed
            //    width. ───────────────────────────────────────────────────────
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // The memo now holds an entry at bounds[leaf].size.width — the
            // exact width the flush short-circuit reads. This is what makes the
            // downgrade greenable for the Start-aligned content-leaf class.
            assert!(
                runtime.t1_memo_has_entry_at_committed_width_for_test(leaf_id),
                "obligation #3 (memo-hit smoke): after the mount solve the memo \
                 MUST hold an entry for the leaf at its committed \
                 bounds[leaf].size.width — the width the flush short-circuit \
                 re-measures at. A miss here means the solve never invoked the \
                 closure at the committed width (the greenability precondition \
                 the downgrade rests on)."
            );
        });
    });
}
