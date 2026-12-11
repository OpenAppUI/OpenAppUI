//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 7.1 / Entry T2-b (defensive dual-walk cross-check)
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase7.1 p7-1-11** (card: T2-b — the defensive
//! dual-walk cross-check + fallback-to-full-walk seam, one of the
//! defensive-trio requirements ruling 3 makes BINDING for T2/T3).
//!
//! This is an **AP#15 source-presence RED** witness. Per the AP#15 idiom for
//! an absent public seam (`feedback_ap15_red_witness_idiom.md`: "read crate
//! src + assert the FULL spec'd signature ... un-ignored, fails-when-run"),
//! it drives the **production** dirty-scoped reconcile path over a REAL
//! `Runtime` + arena and calls the spec-mandated accessor
//!
//! ```ignore
//! pub fn Runtime::shadow_dual_walk_divergence_for_test(&mut self, viewport: Size)
//!     -> Option<String>
//! ```
//!
//! which **does not exist yet** on the current tree — so the witness is RED
//! by compile/behavioral source-presence today (the symbol is absent →
//! `E0599`/`E0425`), and turns GREEN only when p7-1-11 lands the accessor +
//! the dual-walk seam it fronts. The assertion the witness makes once the
//! symbol compiles is the load-bearing, band-aid-immune one: after a MIX of
//! real dirty edits, the accessor returns **`None`** — i.e. the incremental
//! (dirty-scoped) reconcile and a scratch FULL reconcile produced
//! byte-identical `mapping_snapshot` + `children_snapshot` + per-node taffy
//! `Style` + the three pre-scan sets. It is a REAL structural-state
//! comparison surfaced as the diff string, NOT a trace span, return-value
//! sentinel, or `NextWake` proxy.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why this seam is defensively mandatory (ruling 3, BINDING)
//!
//! `docs/build/phase7.1/ENTRIES.md` — Orchestrator ruling 3 (the owner's
//! standing "no error-prone designs" doctrine): T2 and T3 MUST ship with the
//! full defensive trio —
//!   (i)   a warm/cold equality gate (the P4.15
//!         `inv_p415_layout_warm_cold_equality` pattern);
//!   (ii)  **a debug-mode dual-walk cross-check** — run the OLD full reconcile
//!         alongside the incremental one under `cfg(debug_assertions)` (or an
//!         env gate) and assert identical outcomes, `debug_assert!` on any
//!         divergence; **← this witness pins (ii)**;
//!   (iii) a clearly specified fallback to the full walk on any invariant
//!         violation (degrade to correct-but-slow, never wrong).
//!
//! Without the dual-walk cross-check, a dirty-scoped reconcile that silently
//! drops a special-case arm (a scroll-content root not re-derived, a
//! full-bleed child whose parent contribution went stale, a pre-scan set
//! entry not dropped for a removed widget) would commit WRONG topology/style
//! and only surface as a downstream geometry bug. The cross-check catches the
//! divergence AT the reconcile, in debug, as an inspectable diff.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## On-disk gap (evidence re-derived on THIS tree, 2026-07-02)
//!
//! * `crates/openapp-widget/src/shadow.rs:287` — `ShadowTree::reconcile` is a
//!   FULL pre-order walk every pass: topology snapshot into `topo`/`live` from
//!   the root via `children_of` (`shadow.rs:324-355`, no dirty short-circuit);
//!   the three pre-scan sets cleared + rederived wholesale each pass
//!   (`scroll_content_roots` / `natural_measure_bodies` /
//!   `structural_placement_containers`, `shadow.rs:304-317`); the per-node
//!   loop reads `taffy_style_contribution` + `measure_context` and rebuilds a
//!   `taffy::Style` for EVERY node. There is TODAY only ONE walk — no
//!   incremental path yet, and therefore no incremental-vs-full cross-check.
//! * `crates/openapp-widget/src/runtime.rs:10628` —
//!   `Runtime::shadow_reconcile_for_test` drives that single full reconcile;
//!   `runtime.rs:10696`/`:10729` expose `shadow_mapping_snapshot_for_test` /
//!   `shadow_children_snapshot_for_test` (the snapshot accessors the seam's
//!   diff will build on). There is **no** `shadow_dual_walk_divergence_for_test`
//!   accessor — grep-confirmed absent across `crates/` on this tree.
//!
//! The accessor + the dual-walk seam behind it land in p7-1-11 (which also
//! introduces the dirty-scoped incremental reconcile the seam cross-checks;
//! the accessor runs BOTH the incremental reconcile and a scratch full
//! reconcile of the same arena state and returns `Some(diff)` on the first
//! `mapping_snapshot` / `children_snapshot` / per-node `Style` / pre-scan-set
//! divergence, `None` on total agreement).
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why RED today
//!
//! `runtime.shadow_dual_walk_divergence_for_test(viewport)` is not a method
//! on `Runtime` on the current tree, so the witness does not compile /
//! resolves to no such method — the source-presence RED. Once p7-1-11 lands
//! the accessor AND the dirty-scoped reconcile it cross-checks, a correct
//! incremental walk agrees with the scratch full walk on the mixed-edit
//! sequence below and the accessor returns `None` → the `assert!(divergence
//! .is_none())` passes → GREEN.
//!
//! ## Band-aid immunity (band-aid-immune: asserts real snapshot equality)
//!
//! The observable is the accessor's own equality verdict over the REAL
//! production data structures the next solve consumes — `mapping_snapshot`
//! (WidgetId→NodeId), `children_snapshot` (per-node connected child lists),
//! the per-node taffy `Style`, and the three pre-scan sets — not a trace
//! span, not a return-code sentinel. A band-aid that hard-codes the accessor
//! to `None` (never actually running the second/full walk) would be caught by
//! the sibling AP#18 revert-replay + the negative-control leg the card must
//! carry (corrupt one incremental-walk node's style → the full walk disagrees
//! → the accessor MUST return `Some`). Faking agreement cannot survive a real
//! structural diff of two independently-built trees.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## AP#18 revert-replay note
//!
//! Under AP#18 revert-replay (revert the p7-1-11 dirty-scoped reconcile +
//! dual-walk seam, re-run this witness): the accessor symbol disappears and
//! the witness returns to source-presence RED (`no method named
//! shadow_dual_walk_divergence_for_test`). If a later card leaves the accessor
//! but reverts the dirty-scoped walk to the full walk, the accessor would
//! trivially return `None` (full == full) — that is a DEGENERATE green the
//! card's negative-control leg (corrupt-one-node → `Some`) is the guard
//! against; this witness plus that leg must both hold. A green here that
//! survives reverting the incremental walk means the cross-check is comparing
//! the full walk against itself and is non-load-bearing — investigate before
//! shipping.
//!
//! **DO NOT delete or `#[ignore]` this test** to make CI green. It is a
//! ship-gate for Phase 7.1 Entry T2-b / card p7-1-11. Registry pointer:
//! `docs/build/phase7.1/INDEX.md` (Entry T2 row).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::Styled;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{column, text, Column}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ─── singleton main-thread worker (Runtime is !Send, thread-affine) ─────────

use openapp_widgets_testkit::on_main;

// ─── fixtures (mirror the proven warm/cold merged-leg shape) ────────────────

/// Fixed-size leaf (intrinsic = declared size). A "genuine intrinsic" leaf
/// that both the full and the incremental reconcile stamp identically.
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

/// Leaf whose intrinsic size tracks a `Signal<f32>` read in `layout()` AND in
/// `taffy_style_contribution` — the read registers the `LayoutAffecting` edge,
/// so `Signal::set` + `Runtime::flush_signals` marks exactly this leaf
/// `layout_dirty` (a REAL production content edit, not a test-only mark). Its
/// stamped `IntrinsicLeaf` tracks the CURRENT signal value each reconcile, so
/// both the incremental and the scratch full walk see the same style — they
/// MUST agree.
struct SignalLeaf {
    side: Signal<f32>,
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
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

const FRAME_W: f32 = 240.0;
const FRAME_H: f32 = 240.0;

/// Fixed-size (Px/Px-styled) frame container. Because BOTH `width` and
/// `height` are `Dimension::Px`, the dirty cascade from its descendant STOPS
/// here — so the frame + root stay layout-CLEAN while a descendant is dirty.
/// This is exactly the "dirty container's children may have changed placements
/// that its CLEAN children read via `parent_of`" regime the dirty-scoped
/// reconcile's visit-set logic must handle, and thus the regime the dual-walk
/// cross-check must certify identical.
struct FixedFrame {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl FixedFrame {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(FRAME_W))
                .with_height(Dimension::Px(FRAME_H)),
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for FixedFrame {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedFrame {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedFrame"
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
    width: 480.0,
    height: 800.0,
};
const MULTILINE: &str =
    "first body line\nsecond body line\nthird body line\nfourth body line\nfifth body line";

/// Production `Column` root over
/// `[ multiline Text, FixedFrame[ SignalLeaf, FixedLeaf ], trailing FixedLeaf ]`.
/// The Px/Px frame pins the "descendant dirty, ancestor clean" regime; the
/// multiline Text exercises the `measure_context` read path; the trailing
/// root-level leaf sits BELOW the frame so a mis-reconciled frame displaces a
/// clean sibling — the exact class of silent structural drift the dual-walk
/// cross-check exists to catch.
fn build_tree(side: Signal<f32>) -> Box<dyn Widget> {
    let frame = FixedFrame::new(vec![
        Box::new(SignalLeaf { side }),
        Box::new(FixedLeaf { w: 70.0, h: 70.0 }),
    ]);
    let root: Column = column()
        .gap(6.0)
        .child(text(MULTILINE.to_string()).font_size(14.0))
        .child_boxed(Box::new(frame))
        .child(FixedLeaf { w: 50.0, h: 20.0 });
    Box::new(root)
}

/// **Phase 7.1 Entry T2-b — dual-walk debug cross-check (defensive-trio ii).**
///
/// After a MIX of real dirty edits — (1) a `Signal::set` + `flush_signals`
/// content edit on the deep leaf inside the clean Px/Px frame (the
/// LayoutAffecting production path), (2) a test-seam `mark_layout_dirty` on
/// the root container (a structural-placement re-derive trigger), and (3) a
/// `remove_widget` of the trailing root-level leaf (a topology mutation that
/// must drive the dead-node sweep AND drop that widget from the pre-scan sets)
/// — the dirty-scoped incremental reconcile MUST produce a tree
/// byte-identical (mapping + children + per-node `Style` + the three pre-scan
/// sets) to a scratch FULL reconcile of the same arena state.
///
/// `shadow_dual_walk_divergence_for_test` runs both walks and returns
/// `Some(diff)` on any divergence, `None` on total agreement. This witness
/// asserts `None`. RED today: the accessor is absent (source-presence RED).
/// GREEN when p7-1-11 lands the dirty-scoped reconcile + the dual-walk seam.
#[test]
fn dirty_scoped_reconcile_matches_scratch_full_reconcile_after_mixed_edits() {
    on_main(|| {
        const V0: f32 = 40.0;
        const V1: f32 = 120.0;

        let scope = SignalScope::new();
        scope.run(|| {
            let side = Signal::new(V0);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_0012).unwrap()));
            let built = runtime.scope_run({
                let side = side.clone();
                || build_tree(side)
            });
            let (root_id, _h) = runtime.insert_dyn_scoped(built);
            runtime.set_root(root_id);

            // Resolve the fixture's ids from the live topology so the mixed
            // edits below hit the intended widgets.
            let mut top: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut top);
            assert_eq!(
                top.len(),
                3,
                "HARNESS PREMISE: root must have [Text, FixedFrame, FixedLeaf]"
            );
            let frame_id = top[1];
            let trailing_leaf_id = top[2];
            let mut inner: Vec<WidgetId> = Vec::new();
            runtime.arena().get(frame_id).unwrap().children(&mut inner);
            assert_eq!(
                inner.len(),
                2,
                "HARNESS PREMISE: frame must have [SignalLeaf, FixedLeaf]"
            );
            let signal_leaf_id = inner[0];
            assert_eq!(
                runtime.arena().get(signal_leaf_id).unwrap().type_name(),
                "SignalLeaf",
                "HARNESS PREMISE: frame child 0 must be the signal leaf"
            );
            assert_eq!(
                runtime.arena().get(trailing_leaf_id).unwrap().type_name(),
                "FixedLeaf",
                "HARNESS PREMISE: root child 2 must be the trailing fixed leaf"
            );

            // ── Baseline: a full pass at V0, then clear dirty via paint so the
            // NEXT edits produce a genuinely partial dirty set. ──────────────
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // ── Mixed dirty edit (1): real content edit on the deep leaf. ────
            side.set(V1);
            let _ = runtime.flush_signals();
            assert!(
                runtime
                    .arena()
                    .dirty_bits_for(signal_leaf_id)
                    .map(|b| b.layout_dirty())
                    .unwrap_or(false),
                "HARNESS PREMISE: the Signal::set did not mark the deep leaf \
                 layout_dirty — the LayoutAffecting edge is not registered, so \
                 the dirty-scoped walk would have nothing partial to cross-check."
            );

            // ── Mixed dirty edit (2): structural re-derive on the root. ──────
            assert!(
                runtime.arena().mark_layout_dirty_for_test(root_id),
                "HARNESS PREMISE: root container must own a DirtyBits sidecar so \
                 the structural-placement re-derive arm is exercised."
            );

            // ── Mixed dirty edit (3): topology mutation — remove a clean leaf.
            //    Drives the dead-node sweep + pre-scan-set drop the dirty-scoped
            //    reconcile must maintain incrementally. ─────────────────────
            runtime.remove_widget(trailing_leaf_id);
            // `Runtime::remove_widget` RECORDS the removal intent and DEFERS the
            // genuine teardown (arena-slot removal, node free, drop) to the next
            // frame's drop-queue drain (ARCH §12.8 note 12 — the deferred-drop
            // seam). Drain it here so the arena slot is actually gone before the
            // accessor runs, giving the dead-node sweep + pre-scan-set drop real
            // work — the exact `drain_drop_queue_for_test_support` reconciliation
            // the sibling GREEN removal witness
            // (`behav_p71_reconcile_removal_frees_shadow_node_under_dirty_scope`)
            // uses after its reactive removal. (Harness-correctness only — no
            // load-bearing assertion is touched.)
            runtime.drain_drop_queue_for_test_support();
            assert!(
                runtime.arena().get(trailing_leaf_id).is_none(),
                "HARNESS PREMISE: the trailing leaf must be gone from the arena \
                 after remove_widget so the dead-node sweep has real work."
            );

            // ── LOAD-BEARING OBSERVABLE (band-aid-immune) ────────────────────
            // Run the incremental (dirty-scoped) reconcile alongside a scratch
            // FULL reconcile of the same arena state and diff mapping_snapshot +
            // children_snapshot + per-node taffy Style + the three pre-scan
            // sets. `None` == byte-identical structural state; `Some(diff)` ==
            // the incremental walk dropped/mangled an arm.
            let divergence: Option<String> = runtime.shadow_dual_walk_divergence_for_test(VIEWPORT);

            assert!(
                divergence.is_none(),
                "PHASE 7.1 T2-b DUAL-WALK DIVERGENCE: after a mix of dirty edits \
                 (deep-leaf content Signal::set, root structural re-derive, and a \
                 clean-leaf removal), the dirty-scoped incremental reconcile \
                 produced a DIFFERENT connected tree than a scratch FULL \
                 reconcile of the identical arena state.\n\n  diff = {:?}\n\n\
                 The incremental walk dropped or mangled a special-case arm \
                 (scroll-content root, natural-measure body, structural \
                 placement, full-bleed/grid child) or failed to drop a removed \
                 widget from a pre-scan set (shadow.rs:304-317). Fix the \
                 dirty-scoped reconcile so it agrees with the full walk (ruling \
                 3 defensive-trio ii) — do NOT weaken this to compare only the \
                 mapping, and do NOT hard-code the accessor to None.",
                divergence
            );
        });
    });
}

/// **Phase 7.1 Entry T2-b — the BINDING negative-control leg (card p7-1-11).**
///
/// Closes the degenerate-green trap the AP#18 note describes: if the accessor
/// were written to compare the FULL walk against ITSELF (full-vs-full, e.g.
/// because the incremental walk was reverted while the accessor stayed), it
/// would ALWAYS return `None` and be non-load-bearing. This leg proves the
/// accessor cross-checks the GENUINELY-INCREMENTAL live tree (the one the next
/// solve consumes) against a freshly built full tree: corrupt ONE clean
/// incremental-walk node's `taffy::Style` via `corrupt_shadow_style_for_test`,
/// then run the accessor. The dirty-scoped incremental walk does NOT re-stamp a
/// CLEAN node (that persistence is the whole T2 optimization), so the
/// corruption SURVIVES on the incremental side — while the scratch FULL walk
/// stamps the CORRECT style → the per-node `Style` surface diverges → the
/// accessor MUST return `Some`.
///
/// A green here + a green in the positive leg above means: the accessor
/// compares a real incremental tree that AGREES with the full walk when
/// uncorrupted, and DISAGREES when one incremental node is mangled — exactly the
/// load-bearing cross-check ruling 3(b) mandates, not a full-vs-full tautology.
#[test]
fn corrupting_one_clean_incremental_node_forces_some_divergence() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side = Signal::new(40.0_f32);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_0013).unwrap()));
            let built = runtime.scope_run({
                let side = side.clone();
                || build_tree(side)
            });
            let (root_id, _h) = runtime.insert_dyn_scoped(built);
            runtime.set_root(root_id);

            // Resolve the trailing root-level FixedLeaf — a CLEAN leaf (fixed
            // intrinsic size, never edited). Its shadow node's style is
            // persistent; the incremental walk will not re-stamp it, so a
            // corruption survives to the divergence compare.
            let mut top: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut top);
            assert_eq!(
                top.len(),
                3,
                "HARNESS PREMISE: root [Text, FixedFrame, FixedLeaf]"
            );
            let clean_leaf_id = top[2];
            assert_eq!(
                runtime.arena().get(clean_leaf_id).unwrap().type_name(),
                "FixedLeaf",
                "HARNESS PREMISE: root child 2 is the clean trailing fixed leaf"
            );

            // Baseline: a full pass mints every shadow node + stamps the
            // CORRECT style; paint clears every DirtyBits so the tree is
            // SETTLED (no dirty widgets) before the corruption.
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Sanity: with a clean tree the accessor agrees (`None`) — the
            // negative control is measuring the DELTA the corruption causes,
            // not a pre-existing divergence.
            assert!(
                runtime
                    .shadow_dual_walk_divergence_for_test(VIEWPORT)
                    .is_none(),
                "HARNESS PREMISE: a settled clean tree must dual-walk-agree \
                 (`None`) before the corruption — otherwise the leg proves nothing."
            );

            // Corrupt the clean leaf's shadow style to something the correct
            // reconcile would NEVER stamp (a 1×1 absolute box).
            let stale = taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(1.0),
                    height: taffy::Dimension::length(1.0),
                },
                position: taffy::Position::Absolute,
                ..taffy::Style::default()
            };
            runtime.corrupt_shadow_style_for_test(clean_leaf_id, stale);

            // The accessor's incremental walk leaves the CLEAN corrupt node
            // untouched (not in the dirty visit set) while the scratch FULL walk
            // re-stamps the CORRECT style ⇒ the per-node `Style` surface
            // diverges ⇒ MUST return `Some`.
            let divergence: Option<String> = runtime.shadow_dual_walk_divergence_for_test(VIEWPORT);
            assert!(
                divergence.is_some(),
                "PHASE 7.1 T2-b NEGATIVE CONTROL FAILED: after corrupting one \
                 CLEAN incremental-walk node's taffy Style, the accessor returned \
                 `None` — it is comparing the full walk against ITSELF \
                 (degenerate green, full-vs-full) instead of the genuinely \
                 incremental tree against a scratch full walk. The dual-walk \
                 cross-check is NON-LOAD-BEARING as written. It MUST cross-check \
                 the real incremental tree the next solve consumes."
            );
        });
    });
}
