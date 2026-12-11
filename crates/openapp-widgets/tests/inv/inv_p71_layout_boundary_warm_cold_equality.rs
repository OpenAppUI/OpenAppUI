//! Phase 7.1 **T4** — DEFENSIVE-TRIO warm/cold equality gate for the
//! first-class `LayoutBoundary` (`ruling 3 (a)`: incremental result ==
//! from-scratch result).
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ GREEN WITNESS (is_red = false) — EXPECTED TO PASS today AND after  ║
//! ║ phase7.1 T4 (mechanism (a), arena-side cascade stop) lands.        ║
//! ║ This is a coverage-shaped GREEN SEAM, not an INTENTIONAL RED: the  ║
//! ║ property it pins — a layout boundary NEVER changes the solved      ║
//! ║ geometry, it is a dirtying-optimization ONLY — must hold BEFORE    ║
//! ║ AND AFTER the T4 wiring (per ENTRIES.md T4 mechanism (a): "the     ║
//! ║ boundary is a dirtying-optimization only, never changes the        ║
//! ║ solved result"; ruling 5 SAFE-BY-DEFAULT: "the flag is an          ║
//! ║ optimization hint, never a correctness lever").                    ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken `to_bits`         ║
//! ║ equality to an approximate compare. DO NOT swap the fresh-runtime  ║
//! ║ COLD oracle for a same-runtime second pass (that would degenerate  ║
//! ║ to `x == x` under any nothing-dirty skip gate).                    ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                           ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Why this is a GREEN seam (is_red = false), not an INTENTIONAL RED
//!
//! The whole point of a layout boundary (T4) is that it is a
//! *dirtying-optimization only*: it shrinks the arena-side dirty set above
//! the boundary (the cascade stops there) but it must NEVER change WHAT
//! geometry is committed. Warm/cold equality is therefore an invariant
//! that is TRUE today and MUST STAY TRUE after mechanism (a) lands — a
//! clean behavioral RED-on-`main` is infeasible for a "the optimization
//! changed nothing" property, so per the WORKFLOW_PLANNING_GUIDE coverage
//! allowance (`is_red = false`, "gate on a mutation-resistant GREEN
//! coverage seam") this ships GREEN and pins the contract by the mutation
//! that flips it RED (below).
//!
//! Mechanism (a) (the primary T4 deliverable) generalizes the runtime's
//! EXISTING cascade-stop — `ancestor_walk_for_layout`
//! (`crates/openapp-widget/src/runtime.rs:3364`) stopping at an ancestor
//! whose intrinsic size does not depend on its content
//! (`ancestor_intrinsic_dep_check` `runtime.rs:3449`, returns `false` for a
//! fully-`Px`/`Px` ancestor) — from the implicit `Px×Px` case to an
//! author-declared opt-in (`Container::layout_boundary()` →
//! `Widget::layout_boundary()`, consulted BEFORE the dep-check). This
//! witness pins the invariant on the mechanism the runtime already
//! supports (a `Px×Px` boundary that stops the cascade), so it is
//! band-aid-immune (real committed geometry, not the API name) and
//! forward-compatible: when T4 lands the flag, the boundary case it opts
//! in must satisfy the IDENTICAL warm==cold contract this seam gates.
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! On a tree that CONTAINS a layout-boundary container, across a
//! RANDOMIZED / MIXED sequence of interior edits — some **same-size**
//! (the leaf re-measures to the identical `Size`) and some
//! **size-changing** (the leaf grows/shrinks) — the committed
//! `WidgetBounds` of a **WARM** runtime (build → `layout` → paint (clears
//! DirtyBits) → for each edit: `Signal::set` + `flush_signals` + `layout`)
//! must be **bit-equal** (`f32::to_bits` on all four rect fields, same id
//! set) to a **FRESH COLD** runtime's single from-scratch solve of the
//! identical tree built at the sequence's FINAL value — for EVERY widget:
//!
//! - the dirtied INTERIOR leaf (its size actually changed → must reflow),
//! - every OTHER interior widget under the boundary,
//! - the BOUNDARY container itself,
//! - every EXTERIOR widget (root, siblings above/below the boundary).
//!
//! ```text
//!   warm_pass_final[id].{x,y,w,h}.to_bits() == cold[id].{x,y,w,h}.to_bits()
//! ```
//!
//! The COLD side genuinely computes by construction (a fresh runtime has
//! nothing cached, nothing to skip), so no present or future nothing-dirty
//! skip gate can vacuate this witness — the design delta over a plain
//! same-runtime relayout-determinism compare (which would degenerate to
//! `x == x` under a global skip gate).
//!
//! # Reuses the P4.15 `lay_out_warm_cold` harness
//!
//! Per the T4 card: this REUSES the P4.15 warm/cold harness in
//! `tests/inv_p413_common/mod.rs` — its singleton main-thread worker
//! (`on_main`, `Runtime` is `!Send`), its end-of-frame-paint DirtyBits
//! clear, its fresh-arena COLD-oracle discipline, and the `to_bits`
//! rect-equality (`rect_bits_equal`, adopted here). The one thing the
//! generic `Spec` generator CANNOT express is a container that STOPS the
//! dirty cascade (a boundary is `Px×Px`, or post-T4 an opt-in flag on an
//! Auto container — `Spec` builds only Auto flex Columns/Rows), so — as
//! the sibling `inv_p415_layout_warm_cold_equality.rs` `deep_dirty_merged`
//! module already does for its "descendant dirty, root clean" leg — the
//! boundary tree is a self-contained fixture that reuses `on_main` +
//! `rect_bits_equal` and mirrors `lay_out_warm_cold`'s warm/cold protocol.
//!
//! # THE MUTATION THAT FLIPS THIS RED (greenability / mutation-resistance)
//!
//! Any change that lets the boundary CHANGE the solved geometry (rather
//! than only prune the dirty set) flips this RED at the bit-compare —
//! i.e. the T4 mechanism-(a) failure mode ruling 3 exists to forbid:
//!
//! - **The boundary stop LEAKS A STALE INTERIOR BOUND.** A skip gate that
//!   freezes the interior subtree after the boundary breaks the cascade
//!   (keyed on "boundary clean" or "root clean" instead of "ANY widget
//!   layout_dirty") serves the interior leaf its PRE-edit rect on the warm
//!   pass, while the cold oracle solves the interior at the NEW size →
//!   `warm != cold` → RED at the interior-leaf bit-compare. (Simulate: in
//!   `ancestor_walk_for_layout` `break` at the boundary WITHOUT first
//!   `mark_layout_only()`-ing the boundary AND drop the dirtied leaf's own
//!   `mark_layout`, so the size-changing edit never reflows the interior.)
//! - **The boundary itself fails to reflow on a size-changing interior
//!   edit** (the boundary is Auto and its content genuinely grew, or —
//!   pre-T4 — the boundary is content-sized): the boundary + its exterior
//!   downstream siblings hold stale positions → RED at the boundary /
//!   exterior-sibling compare.
//! - **A same-size edit is mis-detected as size-changing and displaces the
//!   interior** (an over-eager memo mutation): warm interior diverges from
//!   cold → RED. (Guards mechanism (a)'s co-deliverable T1 memo, and the
//!   claim that a same-size edit is geometry-invariant.)
//! - **Weaken `rect_bits_equal` to an approximate compare / replace the
//!   fresh-runtime COLD oracle with a same-runtime re-pass** → the
//!   `x == x` degeneracy the banner forbids.
//!
//! # AP#18 revert-replay
//!
//! This is a GREEN acceptance seam: it stays GREEN today and after T4.
//! AP#18 for T4's execution: reverting the mechanism-(a) wiring must NOT
//! break this seam (the boundary is optimization-only; equality is
//! wiring-independent). Reverting a *correctness* regression that this
//! seam catches (a boundary that changes geometry) MUST re-RED it — that
//! is the mutation table above, exercised by hand during T4 execution.
//!
//! # Seam (canonical, Defect-E-immune)
//!
//! All rects via `Runtime::bounds_for_test_support().get(id)` (NEVER
//! `bounds_snapshot_for_test`, Defect E); ids from the recursive
//! `Widget::children` walk from `Runtime::root()`. Fresh-arena id
//! allocation is deterministic (`WidgetArena::next_id` starts at
//! `NonZeroU64::MIN` per arena), so the warm and cold runtimes enumerate
//! the IDENTICAL id set — asserted, not assumed.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{column, text, Column};

/// Bit-pattern equality on all four rect fields via `f32::to_bits`
/// (adopted from `inv_p415_layout_warm_cold_equality.rs` — do NOT weaken
/// to an approximate compare, per the banner).
fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

// ── Fixtures ──────────────────────────────────────────────────────────

/// Fixed-size leaf (intrinsic = declared size). An EXTERIOR / boundary-
/// sibling anchor whose position is downstream of the boundary's committed
/// size — a warm pass that mis-commits the boundary displaces it and
/// breaks the equality.
struct FixedLeaf {
    w: f32,
    h: f32,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

/// INTERIOR leaf whose intrinsic size tracks a `Signal<f32>` read in
/// `layout()` AND `taffy_style_contribution()` — the read registers the
/// `LayoutAffecting` edge, so `Signal::set` + `Runtime::flush_signals`
/// marks exactly this leaf `layout_dirty`. A `set(v)` to a DIFFERENT value
/// is a size-CHANGING edit; a `set(v)` to the SAME value is a same-size
/// edit (the leaf re-measures to the identical `Size`).
struct BoundaryInteriorLeaf {
    side: Signal<f32>,
}
impl Renderable for BoundaryInteriorLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BoundaryInteriorLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoundaryInteriorLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

const BOUNDARY_W: f32 = 260.0;
const BOUNDARY_H: f32 = 260.0;

/// The LAYOUT-BOUNDARY container.
///
/// Because BOTH `width` and `height` are `Dimension::Px`, the dirty
/// cascade from any interior descendant STOPS here today
/// (`ancestor_intrinsic_dep_check` returns `false` for a `Px×Px`
/// ancestor), so the boundary + the root stay layout-CLEAN while a deep
/// interior leaf is dirty — the SAME regime T4's mechanism (a) generalizes
/// to an author-declared `Container::layout_boundary()` flag on an
/// Auto/flex container. The interior box is `BOUNDARY_W × BOUNDARY_H`,
/// large enough that neither edit endpoint overflows it (so the interior
/// leaf is the ONLY thing that moves; no legitimate clip/overflow regime
/// muddies the equality).
///
/// NO custom placement hook on purpose (mirroring the sibling
/// `deep_dirty_merged::FixedFrame`): the default routes children onto the
/// runtime's fallback stacking path where each child's own `layout()` runs
/// under its OWN tracking guard (precise per-leaf `LayoutAffecting`
/// attribution). If a future card retires that path, re-derive this
/// fixture — the behavioral contract (warm == cold) is what must survive.
struct LayoutBoundaryBox {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl LayoutBoundaryBox {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(BOUNDARY_W))
                .with_height(Dimension::Px(BOUNDARY_H)),
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for LayoutBoundaryBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for LayoutBoundaryBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "LayoutBoundaryBox"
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
}

const VIEWPORT: Size = Size {
    width: 520.0,
    height: 900.0,
};
const MULTILINE: &str =
    "first body line\nsecond body line\nthird body line\nfourth body line\nfifth body line";

/// Tree: production Column root over
///   [ multiline Text (EXTERIOR, above),
///     LayoutBoundaryBox [ BoundaryInteriorLeaf, FixedLeaf ]  (the boundary),
///     trailing FixedLeaf (EXTERIOR, below the boundary) ].
///
/// The trailing exterior leaf sits BELOW the boundary so its position is
/// downstream of the boundary's committed size — a warm pass that
/// mis-commits the boundary (or the interior) after the sequence of edits
/// displaces this clean sibling and breaks the equality.
fn build_boundary_tree(side: Signal<f32>) -> Box<dyn Widget> {
    let boundary = LayoutBoundaryBox::new(vec![
        Box::new(BoundaryInteriorLeaf { side }),
        Box::new(FixedLeaf { w: 60.0, h: 60.0 }),
    ]);
    let root: Column = column()
        .gap(6.0)
        .child(text(MULTILINE.to_string()).font_size(14.0))
        .child_boxed(Box::new(boundary))
        .child(FixedLeaf { w: 48.0, h: 22.0 });
    Box::new(root)
}

/// `(type_name, Option<[x,y,w,h]>)` in a stable DFS order — the real
/// geometry observable (interior AND exterior), `Send`.
type Geometry = Vec<(String, Option<[f32; 4]>)>;

fn geometry(runtime: &Runtime, root: WidgetId) -> Geometry {
    let bounds = runtime.bounds_for_test_support();
    let arena = runtime.arena();
    let mut out: Geometry = Vec::new();
    let mut stack: Vec<WidgetId> = vec![root];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        let rect = bounds
            .get(id)
            .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]);
        out.push((w.type_name().to_string(), rect));
        let mut kids: Vec<WidgetId> = Vec::new();
        w.children(&mut kids);
        // Push in reverse so the pop order is a stable pre-order DFS
        // (deterministic across warm and cold runtimes).
        for k in kids.into_iter().rev() {
            stack.push(k);
        }
    }
    out
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// Assert warm geometry bit-equals the cold oracle for EVERY widget
/// (interior + boundary + exterior), with structural + non-vacuity gates.
fn assert_warm_equals_cold(warm: &Geometry, cold: &Geometry, leg: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "WARM/COLD EQUALITY VIOLATION [{leg}]: warm walked {} widgets, cold {} — \
         identical trees must enumerate identical structures.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "WARM/COLD EQUALITY VIOLATION [{leg}]: DFS position {i} is `{wn}` warm but \
             `{cn}` cold — structural correspondence broken."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!(
                "WARM/COLD EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) has NO rect after the \
                 WARM sequence — a skip gate suppressed the bounds-commit walk for a widget the \
                 boundary should have kept correct."
            )
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("HARNESS PREMISE BROKEN [{leg}]: cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|v| v.is_finite()) && cr.iter().all(|v| v.is_finite()),
            "WARM/COLD EQUALITY VIOLATION [{leg}]: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "WARM/COLD EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) differs BIT-PATTERN between \
             the WARM incremental sequence and the COLD fresh-runtime oracle.\n  warm = {wr:?}\n  \
             cold = {cr:?}\nThe layout boundary changed the SOLVED geometry — it must be a \
             dirtying-optimization ONLY (T4 mechanism (a); ruling 3 (a) / ruling 5). The classic \
             cause is the boundary stop LEAKING A STALE INTERIOR BOUND: a skip gate keyed on \
             'boundary clean' / 'root clean' instead of 'ANY widget layout_dirty' froze the \
             interior leaf at its pre-edit size. Do NOT weaken to an approximate compare; do NOT \
             replace the cold oracle with a same-runtime re-pass."
        );
    }
    // Non-vacuity: root + Text + boundary + 2 interior + trailing leaf = 6.
    assert!(
        warm.len() >= 6,
        "NON-VACUITY [{leg}]: only {} widgets compared (need >= 6).",
        warm.len()
    );
}

/// A single interior edit in the randomized sequence.
#[derive(Clone, Copy, Debug)]
enum Edit {
    /// Set the interior leaf to a DIFFERENT value → size-changing reflow.
    SizeChange(f32),
    /// Set the interior leaf to the CURRENT value → same-size edit (the
    /// leaf re-measures to the identical `Size`; geometry must be
    /// invariant — mechanism (a)'s co-deliverable T1 memo target).
    SameSize,
}

/// Run the WARM protocol: build the boundary tree at `initial`, first
/// solve, end-of-frame paint (clears every DirtyBits — the production
/// steady state after a frame), then for EACH edit in `seq`:
/// `Signal::set` + `flush_signals` + `layout` (against WARM caches). On
/// every SIZE-CHANGING edit assert the interior leaf actually reflowed and
/// the boundary + root stayed CLEAN (the boundary-stop premise). Returns
/// (final geometry, final leaf side value).
fn run_warm_sequence(initial: f32, seq: &[Edit]) -> (Geometry, f32) {
    let scope = SignalScope::new();
    scope.run(|| {
        let side = Signal::new(initial);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4710_0001).unwrap()));
        let built = runtime.scope_run(|| build_boundary_tree(side.clone()));
        let (root_id, _h) = runtime.insert_dyn_scoped(built);
        runtime.set_root(root_id);

        // Locate the structural ids (root → [Text, boundary, FixedLeaf];
        // boundary → [interior leaf, FixedLeaf]).
        let mut top: Vec<WidgetId> = Vec::new();
        runtime.arena().get(root_id).unwrap().children(&mut top);
        assert_eq!(
            top.len(),
            3,
            "HARNESS PREMISE BROKEN: root must be [Text, LayoutBoundaryBox, FixedLeaf]"
        );
        let boundary_id = top[1];
        assert_eq!(
            runtime.arena().get(boundary_id).unwrap().type_name(),
            "LayoutBoundaryBox",
            "HARNESS PREMISE BROKEN: root child 1 must be the boundary"
        );
        let mut inner: Vec<WidgetId> = Vec::new();
        runtime.arena().get(boundary_id).unwrap().children(&mut inner);
        assert_eq!(
            inner.len(),
            2,
            "HARNESS PREMISE BROKEN: boundary must be [interior leaf, FixedLeaf]"
        );
        let leaf_id = inner[0];
        assert_eq!(
            runtime.arena().get(leaf_id).unwrap().type_name(),
            "BoundaryInteriorLeaf",
            "HARNESS PREMISE BROKEN: boundary child 0 must be the interior leaf"
        );

        // Pass 1 — first-ever solve at `initial`.
        runtime.layout(VIEWPORT);
        let leaf_r0 = runtime
            .bounds_for_test_support()
            .get(leaf_id)
            .expect("interior leaf has pass-1 bounds");
        assert!(
            approx(leaf_r0.size.width, initial) && approx(leaf_r0.size.height, initial),
            "HARNESS PREMISE BROKEN: interior leaf must lay out at its INITIAL {initial}×{initial}; \
             got {leaf_r0:?}."
        );

        // End-of-frame paint → clears every DirtyBits to CLEAN (production
        // steady state after a frame). Each edit's flush is then the ONLY
        // dirt for that pass.
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        let mut current = initial;
        for (n, edit) in seq.iter().enumerate() {
            let target = match edit {
                Edit::SizeChange(v) => *v,
                Edit::SameSize => current,
            };
            let size_changing = !approx(target, current);

            side.set(target);
            let _ = runtime.flush_signals();

            // Boundary-stop premise: the interior leaf is dirty exactly on
            // a size-changing edit; the Px×Px boundary + the root stay
            // CLEAN either way (the cascade stops at the boundary — the
            // regime T4 mechanism (a) generalizes to the opt-in flag).
            let leaf_bits = runtime
                .arena()
                .dirty_bits_for(leaf_id)
                .expect("interior leaf owns a DirtyBits sidecar");
            if size_changing {
                assert!(
                    leaf_bits.layout_dirty(),
                    "HARNESS PREMISE BROKEN [edit {n}]: a size-changing interior edit did not mark \
                     the leaf layout_dirty — the LayoutAffecting edge is not registered."
                );
            }
            let boundary_bits = runtime
                .arena()
                .dirty_bits_for(boundary_id)
                .expect("boundary owns a DirtyBits sidecar");
            assert!(
                !boundary_bits.layout_dirty(),
                "HARNESS PREMISE BROKEN [edit {n}]: the LayoutBoundaryBox went layout_dirty — the \
                 cascade no longer stops at the boundary. Re-derive the fixture (T4 mechanism (a) \
                 relies on the cascade stopping AT the boundary, which then relayouts itself; the \
                 boundary being clean here is the pre-T4 Px×Px stand-in for the flag)."
            );
            let root_bits = runtime
                .arena()
                .dirty_bits_for(root_id)
                .expect("root owns a DirtyBits sidecar");
            assert!(
                !root_bits.layout_dirty(),
                "HARNESS PREMISE BROKEN [edit {n}]: the ROOT went layout_dirty despite the \
                 boundary — the leg no longer distinguishes a boundary/root-keyed skip gate from \
                 an any-widget-keyed one. Re-derive the fixture."
            );

            // WARM pass for this edit: interior may be dirty, boundary +
            // root clean.
            runtime.layout(VIEWPORT);

            // On a size-changing edit, the interior leaf MUST have reflowed
            // to the new size against the warm caches (a stale interior
            // bound leaking past the boundary stop is exactly the RED the
            // final bit-compare catches; assert it eagerly per-edit too).
            if size_changing {
                let leaf_r = runtime
                    .bounds_for_test_support()
                    .get(leaf_id)
                    .expect("interior leaf has warm-pass bounds");
                assert!(
                    approx(leaf_r.size.width, target) && approx(leaf_r.size.height, target),
                    "STALE INTERIOR BOUND [edit {n}]: after a size-changing interior edit (boundary \
                     + root CLEAN), the warm pass left the leaf at {leaf_r:?} instead of \
                     ≈{target}×{target}. A skip gate keyed on the boundary/root being clean froze \
                     real interior work — the failure mode T4 ruling 3 (a) exists to forbid."
                );
            }

            current = target;
        }

        (geometry(&runtime, root_id), current)
    })
}

/// Build a FRESH runtime at `final_value`, single COLD solve, return its
/// geometry — the from-scratch oracle (always computes; no cache to
/// vacuate the comparison).
fn cold_oracle(final_value: f32) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let side = Signal::new(final_value);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4710_0002).unwrap()));
        let built = runtime.scope_run(|| build_boundary_tree(side.clone()));
        let (root_id, _h) = runtime.insert_dyn_scoped(built);
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, root_id)
    })
}

/// The core check for one (initial, sequence) case: WARM incremental
/// sequence result bit-equals a COLD from-scratch solve at the final value.
///
/// MUST run on the singleton main worker (`on_main`): the openapp-signals
/// runtime is thread-affine (pinned to the first thread that touches it —
/// `openapp-signals/src/runtime.rs:48`), so every `Signal`-touching leg in
/// this binary funnels through the ONE worker thread. `check_case_on_main`
/// is the wrapper each `#[test]` calls.
fn check_case_on_main(initial: f32, seq: Vec<Edit>, leg: &'static str) {
    on_main(move || check_case(initial, &seq, leg));
}

fn check_case(initial: f32, seq: &[Edit], leg: &str) {
    let (warm, final_value) = run_warm_sequence(initial, seq);
    let cold = cold_oracle(final_value);

    // The cold oracle's interior leaf sits at the sequence's FINAL size —
    // proves the comparison is against a genuinely-recomputed target
    // (not the initial value the warm side started at).
    let cold_leaf = cold
        .iter()
        .find(|(n, _)| n == "BoundaryInteriorLeaf")
        .and_then(|(_, r)| *r)
        .expect("cold oracle contains the interior leaf with a rect");
    assert!(
        approx(cold_leaf[2], final_value) && approx(cold_leaf[3], final_value),
        "HARNESS PREMISE BROKEN [{leg}]: cold oracle's interior leaf is {cold_leaf:?}, not \
         ≈{final_value}×{final_value}."
    );

    assert_warm_equals_cold(&warm, &cold, leg);
}

// ── Deterministic legs (pinned; reproduce without a proptest seed) ─────

/// A MIXED sequence: same-size, size-change up, same-size, size-change
/// down, same-size — interleaving both edit kinds so both the memo/no-op
/// path and the reflow path run against warm caches within one sequence.
#[test]
fn boundary_warm_cold_equal_mixed_sequence_fixed() {
    // All endpoints fit inside BOUNDARY_W×BOUNDARY_H so the interior leaf
    // is the ONLY thing that moves (no legitimate overflow/clip regime).
    check_case_on_main(
        40.0,
        vec![
            Edit::SameSize,
            Edit::SizeChange(130.0),
            Edit::SameSize,
            Edit::SizeChange(75.0),
            Edit::SameSize,
        ],
        "fixed/mixed",
    );
}

/// A sequence of ONLY same-size edits: the interior geometry must be
/// invariant and equal to a cold solve at the unchanged value (pins the
/// "same-size edit changes nothing" claim mechanism (a)/T1 rest on).
#[test]
fn boundary_warm_cold_equal_all_same_size_fixed() {
    check_case_on_main(
        90.0,
        vec![Edit::SameSize, Edit::SameSize, Edit::SameSize],
        "fixed/same-size-only",
    );
}

/// A sequence of ONLY size-changing edits (monotone then non-monotone):
/// every reflow against warm caches must converge to the cold from-scratch
/// solve at the final value.
#[test]
fn boundary_warm_cold_equal_size_changes_fixed() {
    check_case_on_main(
        30.0,
        vec![
            Edit::SizeChange(160.0),
            Edit::SizeChange(55.0),
            Edit::SizeChange(200.0),
        ],
        "fixed/size-changes",
    );
}

// ── Generative leg — randomized/mixed sequences over the boundary tree ─

use openapp_widget::Styled;
use proptest::prelude::*; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Endpoints stay in `[10, 230]` so every interior size fits inside the
/// `BOUNDARY_W×BOUNDARY_H` box (no legitimate overflow muddies equality).
fn edit_strategy() -> impl Strategy<Value = Edit> {
    prop_oneof![
        // Roughly half same-size, half size-changing — a genuine MIX.
        1 => Just(Edit::SameSize),
        1 => (10.0f32..230.0).prop_map(Edit::SizeChange),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// T4 ruling-3 (a) warm/cold equality gate, generative: across a
    /// RANDOMIZED / MIXED sequence of interior same-size and size-changing
    /// edits on a tree containing a layout boundary, the WARM incremental
    /// result bit-equals a COLD from-scratch solve at the final value for
    /// EVERY widget (interior AND exterior).
    #[test]
    fn boundary_warm_cold_equal_random_mixed_sequence(
        initial in 10.0f32..230.0,
        seq in prop::collection::vec(edit_strategy(), 1..=8),
    ) {
        // `Runtime` + the openapp-signals runtime are thread-affine; run
        // the whole case on the singleton main worker. `on_main` catches a
        // case panic and resumes it on THIS proptest thread, so wrap the
        // call to convert that resume into a `TestCaseError` (proptest must
        // observe a shrinkable failure, not an abort).
        let seq_v = seq.clone();
        let res = std::panic::catch_unwind(move || {
            check_case_on_main(initial, seq_v, "proptest/random-mixed");
        });
        if let Err(e) = res {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "non-string panic in boundary warm/cold case".to_string());
            return Err(TestCaseError::fail(msg));
        }
    }
}
