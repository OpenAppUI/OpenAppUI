//! Phase 4.15 — **TREE-COMPLETENESS invariant (SA32 replacement)**.
//!
//! Registry: docs/build/phase4.15/INDEX.md. Phase plan:
//! `docs/build/phase4.13/proper-taffy-migration.md` (real-WidgetId keying
//! P4.15.3, shadow-parity P4.15.5, driver swap P4.15.13, hardening P4.15.16).
//! DO NOT delete. DO NOT `#[ignore]` — any test.
//!
//! # Witness-consolidation note (council-1 ledger reconcile)
//!
//! This file is the SURVIVING tree-completeness witness of the
//! near-duplicate pair flagged in the council-1 ledger reconcile (`{this
//! file}` vs the deleted `inv_p415_taffy_tree_completeness.rs`). It was kept
//! as the stronger witness: alongside the GREEN forward floor it carries
//! the genuine INTENTIONAL-RED reverse-lifecycle leg
//! (`tree_completeness_reverse_sa32_lifecycle`) that pins the REAL taffy
//! 0.7.7 SlotMap teardown CRASH ("invalid SlotMap key used",
//! taffy_tree.rs:616) and greens at P4.15.3 — the deleted sibling was fully
//! GREEN-seam-only and pinned no crash. The deleted file's UNIQUE structural
//! GREEN legs — L1 ghost-edge detection, L2 duplicate-parent-claim (the
//! Defect-B shape surfacing at the arena level), L4 population-equality
//! (children-walk count == `arena.len()`), L5 resize-recommit over a
//! viewport change (non-vacuous), and the richer Grid + container-in-cell +
//! arena-migrated ScrollArea fixture — were MERGED IN below as the
//! `structural_completeness_merged` module (additive GREEN strengthening;
//! no assertion weakened).
//!
//! # The law (per-window tree completeness, both directions)
//!
//! For every `Widget::children`-reachable id from `Runtime::root()`
//! post-solve:
//!   (i)  a node exists in the per-window Taffy tree keyed by THAT id
//!        (`taffy_node_dirty_for_test`, runtime.rs:6596 — or its successor
//!        accessor on the connected tree), AND
//!   (ii) a committed, all-FINITE `WidgetBounds` entry exists
//!        (`bounds_for_test_support`, runtime.rs:6424);
//! plus the REVERSE direction — no node for dead/unreachable ids (the SA32
//! RSS-leak half), with the per-window tree returning EXACTLY to its
//! steady-state size after teardown.
//!
//! Driven END-TO-END through the production path — real `openapp-widgets`
//! flex containers (`Column`/`Row`) + a real wrapping-capable `Text` leaf,
//! solved by `Runtime::layout(viewport)`, torn down by
//! `Runtime::remove_widget` + the genuine frame-N+1 drain
//! (`drain_drop_queue_for_test_support`, the EXACT `tick` step-1 body,
//! runtime.rs:7462) — and observed ONLY through the canonical seams listed
//! above plus `shadow_mapping_snapshot_for_test` / `shadow_total_node_count_for_test`
//! (the SA32 RSS-bound seams — w5-80 re-pointed them from the deleted, never-
//! populated per-window P3.8 tree to the shadow tree, the one layout tree). No return-value / trace proxies.
//!
//! # SPLIT STATUS — empirically re-derived 2026-06-10 at merge HEAD 682b88ed
//!
//! The planning entry predicted `is_red = false` for the WHOLE file on the
//! Phase-4.8 greenability ruling ("a clean behavioral RED is infeasible
//! pre-execution for migration infrastructure; a today-RED node-half would
//! pin sidecar-map internals — an AP#15 proxy"). Empirical verification at
//! this HEAD OVERTURNED that prediction for the REVERSE half only:
//!
//! * `tree_completeness_forward_bounds_and_container_node_floor` —
//!   **GREEN, is_red = false, SAID SO.** The full forward node-half ("every
//!   reachable id, leaves included") is indeed only assertable as a
//!   synthetic-id-collision proxy today, so the node leg ships as the
//!   MONOTONE CONTAINER FLOOR (true today, true post-migration) and the
//!   bounds leg carries the genuine downstream behavioral effect. Full
//!   node-completeness while the old driver stays authoritative is enforced
//!   by the P4.15.5 shadow-parity harness
//!   (`seam_p415_shadow_parity_harness.rs`); P4.15.16 hardens the floor to
//!   ALL reachable ids once the synthetic mint is gone.
//!
//! * `tree_completeness_reverse_sa32_lifecycle` — **INTENTIONAL RED.** A
//!   clean behavioral RED for the reverse half turned out to be FEASIBLE —
//!   and it is no proxy: the PRODUCTION teardown path itself panics. See
//!   the per-test banner below. EXPECTED TO FAIL until Phase 4.15 card
//!   P4.15.3 (real-WidgetId node keying; the wave-1 keying card) lands.
//!
//! # Why the reverse half is RED today (the gap, file:line)
//!
//! Removing ANY widget subtree containing two or more flex containers
//! panics inside taffy — i.e. every real app teardown of a nested flex
//! layout crashes the runtime:
//!
//! 1. The bridge keys flex children by declaration-order SYNTHETIC ids
//!    (`crates/openapp-widgets/src/flex_helper.rs:327-330`,
//!    `synthetic_widget_id(idx)` = `from_raw(idx + 1)`; runtime
//!    post-registration paths :554 / :639). Every container's i-th child
//!    shares the SAME key in the per-window sidecar.
//! 2. The sidecar reuse arm (`crates/openapp-layout/src/layout_ctx.rs:529`,
//!    `sidecar.get(child_id)`) therefore hands container B's i-th child the
//!    node ALREADY serving container A's i-th child; B attaches it via
//!    `new_with_children` (layout_ctx.rs:661), which in taffy 0.7.7 does
//!    NOT detach the node from A's children-Vec — A's node now holds STALE
//!    child references while `parents[child]` points at B (Defect B
//!    topology corruption, plan §3.3).
//! 3. Teardown (`remove_widget_now`, runtime.rs:7426-7427) walks REAL ids;
//!    real leaf ids 1..=fanout integer-collide with the synthetic keys and
//!    remove the SHARED child nodes; when a container's own node is then
//!    removed, `TaffyTree::remove` (taffy-0.7.7
//!    `src/tree/taffy_tree.rs:616`) walks the stale children-Vec and
//!    executes `self.parents[child] = None` on an already-freed key —
//!    **panic: "invalid SlotMap key used"**.
//! 4. Even where the integer collisions DON'T line up (real ids above the
//!    synthetic range), the synthetic sidecar entries are unreachable from
//!    the real-id teardown walk — nodes leak and the LEG-4
//!    return-to-baseline trips instead. RED either way; the P3.8 RSS test
//!    stayed green only because its single-container fixture's collisions
//!    ACCIDENTALLY performed the cleanup.
//!
//! The witness converts the production panic into ITS OWN runtime
//! assertion (LEG 0, `catch_unwind` + `assert!`) so the failure is a
//! genuine witness assertion, not a harness abort. MUST COMPILE — it does;
//! the failure is the LEG-0 assert.
//!
//! # Greening card + AP#18 revert-replay note
//!
//! P4.15.3 (the wave-1 keying card) keys every node by its REAL arena id: child nodes
//! stop being shared across containers, the teardown walk reaches every
//! node, parents/children stay consistent — LEG 0 stops panicking and LEGS
//! 3/4/5 pass by construction. Reverting P4.15.3 MUST re-redden
//! `tree_completeness_reverse_sa32_lifecycle` at LEG 0 (replay this exact
//! test); if it stays green after a revert, the fix was a band-aid (e.g. a
//! guarded `taffy.remove`) — in that case LEG 4's EXACT return-to-baseline
//! and the `redx_p415_real-widgetid-node-keying.rs` coverage legs are the
//! backstops. If the P4.15.5 reconciler re-homes node teardown from the
//! eager `remove_widget_now` site to the next-solve reconcile, LEG 3 / LEG
//! 4 move to the post-solve instant WITH that card (the one sanctioned
//! edit); LEG 5 is already timing-robust.
//!
//! Sibling witness, NO overlap: `redx_p415_real-widgetid-node-keying.rs`
//! pins the keying/coverage of the LIVE tree (which ids hold entries after
//! a solve); THIS file pins completeness of the committed-bounds output and
//! the LIFECYCLE (crash-free teardown, leak-free counts, dead-id absence).
//! Both green at P4.15.3; the observables are disjoint.
//!
//! # Band-aid immunity
//!
//! Padding the sidecar with extra synthetic entries cannot satisfy the
//! container-floor leg (queried under REAL container ids, fixture-gated
//! ABOVE the synthetic range) and trips LEG 4's exact return-to-baseline;
//! satisfying LEG 1 without a real commit walk means inventing rects for
//! ids the solver never placed — caught by the geometric oracle cluster
//! (L-INV1/2/5/6) that reads the same bounds seam; greening LEG 0 with a
//! guarded remove (swallow the stale key) leaves the leaked nodes behind —
//! LEG 4 trips.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Styled; // CARD A7
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{text, Column, Row};

// ── Singleton worker (Runtime is !Send, thread-affine; house pattern) ──

use openapp_widgets_testkit::on_main;

// ── Fixed-size leaf ────────────────────────────────────────────────────

struct TestBox {
    w: f32,
    h: f32,
}

impl Renderable for TestBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TestBox {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Maximum flex fan-out used by ANY fixture tree. Today's bridge mints
/// synthetic child keys `from_raw(1..=fanout)` per solved container
/// (flex_helper.rs:327-330), so keeping fan-out `<= 3` while the fixture
/// gate proves every container's REAL raw id is `> 3` guarantees the
/// container-keyed legs are COLLISION-FREE — they can never be satisfied
/// (or masked) by a synthetic entry.
const MAX_FANOUT: u64 = 3;

/// Tree A — the laid-out universe:
///
/// ```text
/// Column[ Row[ TestBox, Text, TestBox ],   // flex Row, 3 children
///         Column[ TestBox, TestBox ],      // nested Column, 2 children
///         TestBox ]                        // direct leaf
/// ```
///
/// 3 containers + 6 leaves = 9 widgets; both flex directions; one real
/// wrapping-capable `Text` leaf (the leaf class the migration turns into
/// Auto-sized measure-context nodes). The >= 2 flex containers are
/// LOAD-BEARING for the reverse test: node sharing across containers is
/// what corrupts the topology (banner item 2).
fn build_tree_a() -> Column {
    let row = Row::new()
        .child(TestBox { w: 40.0, h: 24.0 })
        .child(text("tree completeness invariant body copy that may wrap").font_size(14.0))
        .child(TestBox { w: 24.0, h: 24.0 });
    let inner = Column::new()
        .child(TestBox { w: 30.0, h: 18.0 })
        .child(TestBox { w: 30.0, h: 18.0 });
    Column::new()
        .child(row)
        .child(inner)
        .child(TestBox { w: 50.0, h: 20.0 })
}

/// Tree B — the replacement tree for LEG 5 (fan-out 2 `<= MAX_FANOUT`).
fn build_tree_b() -> Column {
    Column::new()
        .child(TestBox { w: 20.0, h: 20.0 })
        .child(TestBox { w: 20.0, h: 20.0 })
}

/// One walked widget: id, container-ness (non-empty `Widget::children`),
/// and `type_name` (Text-leaf coverage detection).
struct Walked {
    id: WidgetId,
    is_container: bool,
    type_name: String,
}

/// Recursive `Widget::children` walk from `root` (the SAME traversal
/// contract the L-INV oracle cluster uses — the production child walk).
fn walk(runtime: &Runtime, root: WidgetId) -> Vec<Walked> {
    let arena = runtime.arena();
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let mut kids: Vec<WidgetId> = Vec::new();
        let type_name = match arena.get(id) {
            Some(w) => {
                w.children(&mut kids);
                w.type_name().to_string()
            }
            None => "<missing-from-arena>".to_string(),
        };
        out.push(Walked {
            id,
            is_container: !kids.is_empty(),
            type_name,
        });
        stack.extend(kids);
    }
    out
}

/// Fixture sanity + the collision gate for tree A. Returns
/// `(all_ids, container_ids)`. NOT the law — fails loudly if the fixture
/// or arena id allocation ever drifts in a way that would let the
/// container-keyed legs silently lose collision-freedom.
fn tree_a_gates(walked: &[Walked], label: &str) -> (Vec<WidgetId>, Vec<WidgetId>) {
    let all_ids: Vec<WidgetId> = walked.iter().map(|w| w.id).collect();
    let container_ids: Vec<WidgetId> = walked
        .iter()
        .filter(|w| w.is_container)
        .map(|w| w.id)
        .collect();
    let text_leaves = walked.iter().filter(|w| w.type_name == "Text").count();

    assert_eq!(
        all_ids.len(),
        9,
        "fixture sanity ({label}): Column[Row[3], Column[2], leaf] must walk \
         exactly 9 widgets (got {got}: {ids:?})",
        got = all_ids.len(),
        ids = all_ids.iter().map(|i| i.raw().get()).collect::<Vec<_>>(),
    );
    assert_eq!(
        container_ids.len(),
        3,
        "fixture sanity ({label}): expected exactly 3 containers (root \
         Column, Row, nested Column)"
    );
    assert_eq!(
        text_leaves, 1,
        "non-vacuity ({label}): the tree must exercise one real Text leaf \
         (the leaf class the migration converts to Auto-sized \
         measure-context nodes)"
    );

    // Collision gate: every container's real raw id must sit ABOVE the
    // synthetic mint range `1..=MAX_FANOUT` (children register before
    // parents — `__register_into` — so with 6 leaves this holds by
    // construction; the gate fails LOUDLY if id allocation ever changes).
    let colliding: Vec<u64> = container_ids
        .iter()
        .map(|i| i.raw().get())
        .filter(|raw| *raw <= MAX_FANOUT)
        .collect();
    assert!(
        colliding.is_empty(),
        "FIXTURE GATE ({label}, not the law): container real ids \
         {colliding:?} fall inside the bridge's synthetic-key range \
         1..={MAX_FANOUT} (flex_helper.rs:327-330) — the container-keyed \
         legs would no longer be collision-free. Re-shape the fixture \
         (more leaves before the first container)."
    );

    (all_ids, container_ids)
}

/// LEG-1 helper: ids missing a committed bounds entry / holding a
/// non-finite rect.
fn bounds_violations(runtime: &Runtime, ids: &[WidgetId]) -> (Vec<u64>, Vec<u64>) {
    let bounds = runtime.bounds_for_test_support();
    let mut missing = Vec::new();
    let mut nonfinite = Vec::new();
    for id in ids {
        match bounds.get(*id) {
            Some(r) => {
                let f = [r.origin.x, r.origin.y, r.size.width, r.size.height];
                if !f.iter().all(|v| v.is_finite()) {
                    nonfinite.push(id.raw().get());
                }
            }
            None => missing.push(id.raw().get()),
        }
    }
    (missing, nonfinite)
}

/// The FORWARD law: LEG 1 (bounds half — every reachable id has a PRESENT,
/// FINITE committed rect) + LEG 2 (node half — every reachable id, LEAVES
/// INCLUDED, has a per-window node under its REAL id).
///
/// **P4.15.16 hardening (SA32-replacement role).** LEG 2 was the MONOTONE
/// CONTAINER FLOOR ("every reachable CONTAINER id has a node") while the
/// synthetic mint was live — a leaf-id floor would have tripped on the
/// synthetic-id collision. With the synthetic mint retired (P4.15.3, real-id
/// keying) and the SA32 mechanism deleted (P4.15.14-a), the floor is now
/// tightened to ALL reachable ids: every leaf must ALSO hold a per-window
/// node, the full forward half of the widget↔node bijection. The
/// `container_ids` argument is retained ONLY for the fixture collision gate
/// (caller side); the node-floor query below now walks `all_ids`.
fn assert_forward_law(
    runtime: &Runtime,
    all_ids: &[WidgetId],
    container_ids: &[WidgetId],
    label: &str,
) {
    let _ = container_ids; // collision-gated at the call site; floor walks all_ids
    let (missing, nonfinite) = bounds_violations(runtime, all_ids);
    assert!(
        missing.is_empty(),
        "TREE-COMPLETENESS LEG 1 VIOLATION ({label}): {n} children-reachable \
         id(s) have NO committed WidgetBounds entry after Runtime::layout — \
         {missing:?}. The placement/commit walk under-enumerated real widgets \
         (Defect-E failure mode); post-migration this is the single \
         bounds-commit walk dropping an arm (a leaf whose measure-context \
         node is dropped from the connected tree never receives a committed \
         rect). Do NOT weaken.",
        n = missing.len(),
    );
    assert!(
        nonfinite.is_empty(),
        "TREE-COMPLETENESS LEG 1 VIOLATION ({label}): id(s) {nonfinite:?} \
         committed a NON-FINITE rect field (NaN/Inf). Do NOT weaken."
    );

    let ids_without_node: Vec<u64> = all_ids
        .iter()
        .filter(|id| runtime.taffy_node_dirty_for_test(**id).is_none())
        .map(|id| id.raw().get())
        .collect();
    assert!(
        ids_without_node.is_empty(),
        "TREE-COMPLETENESS LEG 2 VIOLATION ({label}): reachable id(s) \
         {ids_without_node:?} (LEAVES INCLUDED) have NO per-window Taffy node \
         under their REAL arena id (taffy_node_dirty_for_test == None). The \
         connected per-window tree must hold a node for EVERY laid-out widget — \
         the forward half of the widget↔node bijection that REPLACES SA32. A \
         dropped leaf measure-context node (or a reconcile that under-enumerates \
         the arena) trips HERE. This floor was the CONTAINER-only monotone floor \
         while the synthetic mint was live; P4.15.16 hardened it to ALL reachable \
         ids once the mint was retired (P4.15.3) and SA32 was deleted \
         (P4.15.14-a). Do NOT weaken."
    );
}

/// LEG 0 driver: the GENUINE deferred-drop protocol — `remove_widget`
/// records intent, `drain_drop_queue_for_test_support` runs the EXACT
/// `tick` step-1 drain (`remove_widget_now` per queued id). The
/// `catch_unwind` exists ONLY to convert today's production panic into
/// this witness's own assertion; it adds no tolerance once green.
fn teardown_must_complete(runtime: &mut Runtime, root: WidgetId, label: &str) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        runtime.remove_widget(root);
        runtime.drain_drop_queue_for_test_support();
    }));
    if let Err(payload) = outcome {
        let msg = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_string());
        panic!(
            "TREE-COMPLETENESS LEG 0 VIOLATION ({label}) — INTENTIONAL RED, \
             EXPECTED TO FAIL until Phase 4.15 card P4.15.3 (real-WidgetId \
             node keying; the wave-1 keying card): the PRODUCTION teardown path \
             (remove_widget + the frame-N+1 tick step-1 drain, \
             runtime.rs:7426-7427) PANICKED instead of completing: \
             \"{msg}\". Mechanism: synthetic-id collisions \
             (flex_helper.rs:327-330) share child nodes across flex \
             containers (layout_ctx.rs:529 reuse arm; :661 \
             new_with_children does not detach in taffy 0.7.7), so a \
             container's children-Vec holds stale keys and \
             TaffyTree::remove (taffy-0.7.7 taffy_tree.rs:616) hits \
             'invalid SlotMap key used'. Every real app removing a nested \
             flex subtree crashes here. DO NOT band-aid with a guarded \
             remove — LEG 4 catches the leaked nodes that leaves behind."
        );
    }
}

/// **GREEN — is_red = false, SAID SO** (Phase-4.8 greenability ruling:
/// migration-infrastructure). LEG 2 was a MONOTONE CONTAINER FLOOR while the
/// synthetic mint was live (the full forward node-half was only RED-able then
/// as a synthetic-id-collision proxy); P4.15.16 TIGHTENED it to ALL reachable
/// ids (leaves included) now that the mint is retired (P4.15.3) and SA32 is
/// deleted (P4.15.14-a) — the full forward half of the widget↔node bijection.
/// Mutation-resistant: deleting the container registration / reconcile arm
/// trips LEG 2; a dropped leaf measure-context node ALSO trips LEG 2 now (the
/// hardening); deleting a placement/commit arm trips LEG 1. Extends the
/// already-GREEN L-INV3 law (`inv_p413_layout_bounds_finite_and_present.rs`)
/// toward the single-solve model. Must stay GREEN at EVERY migration commit.
#[test]
fn tree_completeness_forward_bounds_and_container_node_floor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0007).unwrap()));
            let built = runtime.scope_run(build_tree_a);
            let (root, _h) = runtime.insert_dyn_scoped(Box::new(built));
            runtime.set_root(root);
            runtime.layout(Size {
                width: 800.0,
                height: 600.0,
            });

            let walked = walk(&runtime, root);
            let (all_ids, container_ids) = tree_a_gates(&walked, "forward");
            assert_forward_law(&runtime, &all_ids, &container_ids, "forward");
        });
    });
}

/// **INTENTIONAL RED — EXPECTED TO FAIL until Phase 4.15 card P4.15.3
/// (real-WidgetId node keying; the wave-1 keying card).** Fails at LEG 0 (cycle 1):
/// the production teardown path panics inside taffy — see the file banner
/// for the full gap (file:line), greening trace, and AP#18 revert-replay
/// note. DO NOT delete. DO NOT `#[ignore]`.
/// Registry: docs/build/phase4.15/INDEX.md.
///
/// Post-green structure (all on the production path, one runtime):
///   CYCLE 1: build tree A, solve, forward law, LEG 0 teardown — then
///     snapshot the STEADY-STATE baseline (sidecar len + total node
///     count). Capturing the baseline AFTER one full cycle keeps LEG 4
///     valid in both eras even if either tree lazily allocates persistent
///     infrastructure nodes (e.g. a window root) on first solve.
///   CYCLE 2: build tree A again (fresh ids), solve, forward law, LEG 0.
///   LEG 3: post-drain instant — every cycle-2 dead id answers
///     `taffy_node_dirty_for_test == None` (eager SA32 teardown,
///     runtime.rs:7426-7428).
///   LEG 4: sidecar len + total node count return EXACTLY to the
///     steady-state baseline (the SA32 no-monotonic-growth RSS bound).
///   LEG 5: build + solve replacement tree B in the SAME runtime:
///     (a) no dead id (cycle 1 or 2) has committed bounds (WidgetBounds is
///         rebuilt per solve — a dead id with a rect is hit-testable
///         garbage);
///     (b) the forward law holds on tree B;
///     (c) timing-robust steady-state node-reverse: dead CONTAINER ids
///         still have NO node after the next solve (collision-free above
///         the synthetic range per the fixture gate; P4.15.15 hardens to
///         ALL dead ids once the mint is gone).
#[test]
fn tree_completeness_reverse_sa32_lifecycle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0008).unwrap()));
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };

            // ── CYCLE 1 ────────────────────────────────────────────────
            let built = runtime.scope_run(build_tree_a);
            let (root_1, _h1) = runtime.insert_dyn_scoped(Box::new(built));
            runtime.set_root(root_1);
            runtime.layout(viewport);
            let walked_1 = walk(&runtime, root_1);
            let (cycle1_ids, cycle1_containers) = tree_a_gates(&walked_1, "cycle 1");
            assert_forward_law(&runtime, &cycle1_ids, &cycle1_containers, "cycle 1");

            // LEG 0 — RED TODAY, right here (cycle 1).
            teardown_must_complete(&mut runtime, root_1, "cycle 1");

            // Steady-state baseline AFTER one full build/solve/teardown
            // cycle (see rustdoc — robust to lazily-created persistent
            // infrastructure nodes in both eras).
            let base_sidecar_len = runtime.shadow_mapping_snapshot_for_test().len();
            let base_node_count = runtime.shadow_total_node_count_for_test();

            // ── CYCLE 2 ────────────────────────────────────────────────
            let built = runtime.scope_run(build_tree_a);
            let (root_2, _h2) = runtime.insert_dyn_scoped(Box::new(built));
            runtime.set_root(root_2);
            runtime.layout(viewport);
            let walked_2 = walk(&runtime, root_2);
            let (cycle2_ids, cycle2_containers) = tree_a_gates(&walked_2, "cycle 2");
            assert_forward_law(&runtime, &cycle2_ids, &cycle2_containers, "cycle 2");

            // FIXTURE GATE: ids must never be re-issued across cycles —
            // re-use would make the dead-id legs vacuous.
            let cycle1_raw: HashSet<u64> = cycle1_ids.iter().map(|i| i.raw().get()).collect();
            assert!(
                cycle2_ids
                    .iter()
                    .all(|i| !cycle1_raw.contains(&i.raw().get())),
                "FIXTURE GATE: cycle-2 ids overlap cycle-1 dead ids — \
                 WidgetIds must never be re-issued."
            );

            teardown_must_complete(&mut runtime, root_2, "cycle 2");

            // ── LEG 3 — no node for ANY cycle-2 dead id at the
            //    post-drain instant (eager SA32 teardown,
            //    runtime.rs:7426-7428). If P4.15.5 re-homes teardown into
            //    the next-solve reconcile, this leg moves to the
            //    post-solve instant WITH that card (sanctioned edit — see
            //    banner); LEG 5c below is already timing-robust.
            let dead_with_node: Vec<u64> = cycle2_ids
                .iter()
                .filter(|id| runtime.taffy_node_dirty_for_test(**id).is_some())
                .map(|id| id.raw().get())
                .collect();
            assert!(
                dead_with_node.is_empty(),
                "TREE-COMPLETENESS LEG 3 VIOLATION (SA32 RSS-leak half): dead \
                 id(s) {dead_with_node:?} STILL have a shadow node \
                 after remove_widget + the frame-N+1 drain. The atomic \
                 teardown (the shadow tree's remove on remove_widget) \
                 was bypassed — exactly the shape that \
                 regresses the phase1_counter_e2e RSS bound. Do NOT weaken."
            );

            // ── LEG 4 — exact return to the steady-state baseline.
            let sidecar_len = runtime.shadow_mapping_snapshot_for_test().len();
            let node_count = runtime.shadow_total_node_count_for_test();
            assert!(
                sidecar_len == base_sidecar_len && node_count == base_node_count,
                "TREE-COMPLETENESS LEG 4 VIOLATION (SA32 no-growth): after a \
                 full build/solve/teardown cycle the per-window tree must \
                 return EXACTLY to its steady-state baseline — sidecar \
                 {sidecar_len} (baseline {base_sidecar_len}), total nodes \
                 {node_count} (baseline {base_node_count}). Leaked entries \
                 are the SA32 monotonic-RSS failure mode. Do NOT weaken."
            );

            // ── LEG 5 — replacement tree B in the same runtime ─────────
            let built = runtime.scope_run(build_tree_b);
            let (root_b, _hb) = runtime.insert_dyn_scoped(Box::new(built));
            runtime.set_root(root_b);
            runtime.layout(viewport);

            let walked_b = walk(&runtime, root_b);
            let b_ids: Vec<WidgetId> = walked_b.iter().map(|w| w.id).collect();
            let b_containers: Vec<WidgetId> = walked_b
                .iter()
                .filter(|w| w.is_container)
                .map(|w| w.id)
                .collect();
            assert_eq!(
                b_ids.len(),
                3,
                "fixture sanity: replacement Column[2 leaves] must walk 3 widgets"
            );
            let dead_raw: HashSet<u64> = cycle1_ids
                .iter()
                .chain(cycle2_ids.iter())
                .map(|i| i.raw().get())
                .collect();
            assert!(
                b_ids.iter().all(|i| !dead_raw.contains(&i.raw().get())),
                "FIXTURE GATE: replacement-tree ids overlap dead ids — id \
                 reuse would make LEG 5a vacuous."
            );

            // LEG 5a — dead ids have NO committed bounds after the next
            // solve.
            let dead_with_bounds: Vec<u64> = {
                let bounds = runtime.bounds_for_test_support();
                cycle1_ids
                    .iter()
                    .chain(cycle2_ids.iter())
                    .filter(|id| bounds.get(**id).is_some())
                    .map(|id| id.raw().get())
                    .collect()
            };
            assert!(
                dead_with_bounds.is_empty(),
                "TREE-COMPLETENESS LEG 5a VIOLATION (reverse, bounds half): \
                 dead id(s) {dead_with_bounds:?} still hold committed \
                 WidgetBounds after teardown + a fresh solve — unreachable \
                 widgets must never be hit-testable. Do NOT weaken."
            );

            // LEG 5b — the forward law holds on the replacement tree.
            assert_forward_law(&runtime, &b_ids, &b_containers, "tree B (LEG 5b)");

            // LEG 5c — timing-robust node-reverse: dead CONTAINER ids
            // (collision-free above the synthetic range, see gate) still
            // have NO node after the next solve. Catches a reconciler that
            // resurrects or leaks nodes keyed by dead real ids.
            let dead_containers_with_node: Vec<u64> = cycle1_containers
                .iter()
                .chain(cycle2_containers.iter())
                .filter(|id| runtime.taffy_node_dirty_for_test(**id).is_some())
                .map(|id| id.raw().get())
                .collect();
            assert!(
                dead_containers_with_node.is_empty(),
                "TREE-COMPLETENESS LEG 5c VIOLATION (reverse, steady-state): \
                 dead container id(s) {dead_containers_with_node:?} \
                 re-acquired or retained a per-window Taffy node across a \
                 subsequent solve — a dead-id node leak (SA32 RSS half). Do \
                 NOT weaken."
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════
// MERGED STRUCTURAL LEGS (council-1 consolidation) — adopted verbatim from
// the deleted `inv_p415_taffy_tree_completeness.rs`. GREEN seam,
// is_red = false BY DESIGN (Phase-4.8 greenability: the connected,
// real-WidgetId-keyed tree only becomes authoritative at the P4.15.13
// driver swap, so the taffy-side completeness law is asserted via the
// P4.15.5 shadow-parity harness while these legs pin the ARENA-side half
// — population/edge/finiteness — that is already a production contract).
// These legs are UNIQUE to the deleted sibling and STRENGTHEN the
// completeness law over a richer fixture: L1 ghost-edges, L2 duplicate
// parent claims (the Defect-B shape at the arena level), L3 commit
// completeness + finiteness, L4 population-equality (walk == arena.len()),
// L5 resize-recommit (non-vacuous). DO NOT delete. DO NOT `#[ignore]`.
//
// P4.15.16 EXTENSION CONTRACT (maker instructions; do not fork): extend THIS
// module (not a sibling) with the SINGLE-PARENT TOPOLOGY leg — the node→parent
// half that, paired with the forward widget→node floor (LEG 2 of
// `assert_forward_law`, hardened to ALL reachable ids by this same card),
// constitutes the SA32-replacement contract (widget↔node bijection +
// single-parent topology). The accessors a2 actually authored on `Runtime`
// (gated `#[cfg(any(test, feature = "__test-support"))]`, reading the CONNECTED
// `ShadowTree` that survives the P4.15.14-a old-driver deletion — NOT the
// emptied `self.widget_to_node`/`self.taffy`) are
// `shadow_children_snapshot_for_test()` (`Vec<(parent_node, [child_node])>`)
// and `shadow_mapping_snapshot_for_test()` (`Vec<(widget_raw, node_raw)>`);
// the leg reads THOSE (the same accessor the sibling
// `redx_p415_real-widgetid-node-keying.rs` LEG-4 topology leg reads — disjoint
// CORPORA, identical accessor). The scroll-content-root exception is binding
// (scroll-content subtree roots are taffy ROOTS per the P4.15.10 separate-root
// design — a `ScrollArea`'s direct child has NO parent edge in the per-window
// tree and must be treated as a legitimate root, never an orphan).
// Overlay/popup subtrees stay EXCLUDED per the P4.15.1 ADR overlay-exclusion
// ruling.
//
// (Doc-drift resolution, atomic with this card per the STAFF_GUIDE: the
// original contract above cited P4.15.14-a and hypothetical
// `taffy_*_for_test_support` accessor names; a2 re-pointed the topology reads
// onto the shadow-backed twins above and the INDEX card-table numbering
// authority assigns this hardening to P4.15.16, so both citations are
// corrected here.)
// ═══════════════════════════════════════════════════════════════════════

mod structural_completeness_merged {
    use std::collections::{BTreeMap, HashSet};
    use std::num::NonZeroU64;

    use openapp_geo::{Insets, Size, WidgetId};
    use openapp_layout::{AlignItems, GridTrack, JustifyContent};
    use openapp_platform::WindowId;
    use openapp_signals::SignalScope;
    use openapp_widget::Styled;
    use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
    use openapp_widgets::{column, grid, row, scroll_area, text}; // CARD A7

    struct TestBox {
        w: f32,
        h: f32,
    }
    impl Renderable for TestBox {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for TestBox {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: self.w,
                height: self.h,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn children(&self, _out: &mut Vec<WidgetId>) {}
        fn type_name(&self) -> &'static str {
            "TestBox"
        }
    }

    fn insets(p: f32) -> Insets {
        Insets {
            top: p,
            right: p,
            bottom: p,
            left: p,
        }
    }

    /// Heterogeneous fixture spanning the widget classes the per-window
    /// connected taffy tree must cover. 23 arena widgets, 8 containers,
    /// 9 Text leaves (hard-break multi-line + soft-wrap + short), 1 Grid
    /// (with a CONTAINER in a cell), 1 arena-migrated ScrollArea content
    /// subtree, max children-walk depth >= 3.
    fn build_fixture() -> Box<dyn Widget> {
        let fixture = column()
            .align(AlignItems::Start)
            .justify(JustifyContent::Start)
            .gap(6.0)
            .padding(insets(8.0))
            .child(text("first line\nsecond line\nthird line").font_size(14.0))
            .child(
                row()
                    .align(AlignItems::Start)
                    .justify(JustifyContent::Start)
                    .gap(4.0)
                    .padding(insets(4.0))
                    .child(TestBox { w: 40.0, h: 18.0 })
                    .child(
                        text(
                            "the quick brown fox jumps over the lazy sleeping dog again and again",
                        )
                        .font_size(13.0),
                    )
                    .child(TestBox { w: 24.0, h: 24.0 }),
            )
            .child(
                grid()
                    .columns(vec![GridTrack::Px(120.0), GridTrack::Px(120.0)])
                    .rows(vec![GridTrack::Px(60.0), GridTrack::Px(80.0)])
                    .gap(6.0)
                    .child_at(0, 0, TestBox { w: 30.0, h: 20.0 })
                    .child_at(1, 0, text("Save").font_size(12.0))
                    .child_at(
                        0,
                        1,
                        column()
                            .align(AlignItems::Start)
                            .justify(JustifyContent::Start)
                            .gap(2.0)
                            .padding(insets(2.0))
                            .child(TestBox { w: 16.0, h: 16.0 })
                            .child(text("ok").font_size(12.0)),
                    )
                    .child_at(1, 1, TestBox { w: 30.0, h: 20.0 }),
            )
            .child(scroll_area(
                column()
                    .align(AlignItems::Start)
                    .justify(JustifyContent::Start)
                    .gap(2.0)
                    .child(text("scroll item one").font_size(12.0))
                    .child(text("scroll item two").font_size(12.0))
                    .child(text("scroll item three").font_size(12.0)),
            ))
            .child(
                column()
                    .align(AlignItems::Start)
                    .justify(JustifyContent::Start)
                    .gap(3.0)
                    .padding(insets(3.0))
                    .child(
                        row()
                            .align(AlignItems::Start)
                            .justify(JustifyContent::Start)
                            .gap(2.0)
                            .child(TestBox { w: 20.0, h: 12.0 })
                            .child(text("Tab").font_size(12.0)),
                    )
                    .child(
                        text("alpha bravo charlie delta echo foxtrot golf hotel india juliet")
                            .font_size(13.0),
                    ),
            );
        Box::new(fixture)
    }

    struct Walk {
        parent_edges: BTreeMap<u64, Option<u64>>,
        rects: BTreeMap<u64, [f32; 4]>,
        ghost_edges: Vec<(u64, u64)>,
        duplicate_claims: Vec<(u64, Option<u64>, u64)>,
        missing_bounds: Vec<(u64, &'static str)>,
        nonfinite_bounds: Vec<(u64, &'static str, [f32; 4])>,
        containers: usize,
        texts: usize,
        grids: usize,
        scroll_areas: usize,
        max_depth: usize,
    }

    fn walk_tree(runtime: &Runtime, root: WidgetId) -> Walk {
        let bounds = runtime.bounds_for_test_support();
        let arena = runtime.arena();

        let mut w = Walk {
            parent_edges: BTreeMap::new(),
            rects: BTreeMap::new(),
            ghost_edges: Vec::new(),
            duplicate_claims: Vec::new(),
            missing_bounds: Vec::new(),
            nonfinite_bounds: Vec::new(),
            containers: 0,
            texts: 0,
            grids: 0,
            scroll_areas: 0,
            max_depth: 0,
        };

        let mut seen: HashSet<u64> = HashSet::new();
        let mut stack: Vec<(WidgetId, Option<u64>, usize)> = vec![(root, None, 0)];

        while let Some((id, parent_raw, depth)) = stack.pop() {
            let raw = id.raw().get();

            let Some(widget) = arena.get(id) else {
                w.ghost_edges.push((parent_raw.unwrap_or(0), raw));
                continue;
            };

            if !seen.insert(raw) {
                let first = w.parent_edges.get(&raw).copied().flatten();
                w.duplicate_claims
                    .push((raw, first, parent_raw.unwrap_or(0)));
                continue;
            }
            w.parent_edges.insert(raw, parent_raw);
            w.max_depth = w.max_depth.max(depth);

            let tname = widget.type_name();
            match tname {
                "Text" => w.texts += 1,
                "Grid" => w.grids += 1,
                "ScrollArea" => w.scroll_areas += 1,
                _ => {}
            }

            match bounds.get(id) {
                Some(r) => {
                    let arr = [r.origin.x, r.origin.y, r.size.width, r.size.height];
                    if !arr.iter().all(|v| v.is_finite()) {
                        w.nonfinite_bounds.push((raw, tname, arr));
                    }
                    w.rects.insert(raw, arr);
                }
                None => w.missing_bounds.push((raw, tname)),
            }

            let mut kids: Vec<WidgetId> = Vec::new();
            widget.children(&mut kids);
            if !kids.is_empty() {
                w.containers += 1;
            }
            for k in kids {
                stack.push((k, Some(raw), depth + 1));
            }
        }

        w
    }

    fn assert_complete(w: &Walk, arena_len: usize, pass: &str) {
        assert!(
            w.ghost_edges.is_empty(),
            "[{pass}] L1 GHOST EDGES: children() lists name ids absent from the arena \
             (parent_raw, ghost_raw): {:?} — a container lists a child it never registered.",
            w.ghost_edges
        );
        assert!(
            w.duplicate_claims.is_empty(),
            "[{pass}] L2 DUPLICATE PARENT CLAIMS: ids reached via two parent edges \
             (child, first_parent, second_parent): {:?} — the arena parent edge is not unique; \
             this is the Defect-B corruption shape at the arena level.",
            w.duplicate_claims
        );
        assert!(
            w.missing_bounds.is_empty(),
            "[{pass}] L3 SILENT SKIP: {} reachable widget(s) have NO committed bounds after \
             Runtime::layout (id, type): {:?} — the exact failure shape SA32's recorder existed \
             to catch, now caught structurally.",
            w.missing_bounds.len(),
            w.missing_bounds
        );
        assert!(
            w.nonfinite_bounds.is_empty(),
            "[{pass}] L3 NON-FINITE COMMIT: committed rects with non-finite fields \
             (id, type, rect): {:?}",
            w.nonfinite_bounds
        );
        assert_eq!(
            w.parent_edges.len(),
            arena_len,
            "[{pass}] L4 POPULATION MISMATCH: canonical children()-walk from root reached {} \
             widget(s) but the arena holds {} — orphan arena widgets (registered, never listed) \
             or an unreachable subtree.",
            w.parent_edges.len(),
            arena_len
        );
    }

    /// Cold solve: one production `Runtime::layout` over the heterogeneous
    /// fixture, then the full L1-L4 audit + non-vacuity.
    #[test]
    fn completeness_cold_solve_covers_arena_with_committed_finite_bounds() {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0001).unwrap()));
            let built = runtime.scope_run(build_fixture);
            let (root_id, _h) = runtime.insert_dyn_scoped(built);
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 900.0,
                height: 900.0,
            });

            let w = walk_tree(&runtime, root_id);
            let arena_len = runtime.arena().len();
            assert_complete(&w, arena_len, "cold");

            assert_eq!(
                w.parent_edges.get(&root_id.raw().get()),
                Some(&None),
                "root must carry the None parent edge"
            );
            assert_eq!(
                w.parent_edges.values().filter(|p| p.is_none()).count(),
                1,
                "exactly one walk root expected (the window root)"
            );

            assert!(
                w.parent_edges.len() >= 20,
                "fixture rot: expected >= 20 arena widgets, walked {}",
                w.parent_edges.len()
            );
            assert!(
                w.containers >= 8,
                "fixture rot: expected >= 8 containers, found {}",
                w.containers
            );
            assert_eq!(w.texts, 9, "fixture rot: expected 9 Text leaves");
            assert_eq!(w.grids, 1, "fixture rot: expected 1 Grid");
            assert_eq!(w.scroll_areas, 1, "fixture rot: expected 1 ScrollArea");
            assert!(
                w.max_depth >= 3,
                "fixture rot: expected children-walk depth >= 3, got {}",
                w.max_depth
            );
        });
    }

    /// Resize recommit: a genuine viewport change (asserted non-vacuously —
    /// at least one rect must change, so a future nothing-dirty skip gate
    /// can never silently turn this leg into a no-op; ruling 4) must
    /// recommit EVERY reachable widget. This is the seam the C61 retirement
    /// (P4.15.15) and every future reconciler resize-sync arm must keep green.
    #[test]
    fn completeness_resize_relayout_recommits_every_reachable_widget() {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0002).unwrap()));
            let built = runtime.scope_run(build_fixture);
            let (root_id, _h) = runtime.insert_dyn_scoped(built);
            runtime.set_root(root_id);

            runtime.layout(Size {
                width: 900.0,
                height: 900.0,
            });
            let pass1 = walk_tree(&runtime, root_id);
            assert_complete(&pass1, runtime.arena().len(), "pre-resize");

            runtime.layout(Size {
                width: 360.0,
                height: 1400.0,
            });
            let pass2 = walk_tree(&runtime, root_id);
            assert_complete(&pass2, runtime.arena().len(), "post-resize");

            let ids1: Vec<u64> = pass1.parent_edges.keys().copied().collect();
            let ids2: Vec<u64> = pass2.parent_edges.keys().copied().collect();
            assert_eq!(
                ids1, ids2,
                "resize must not change the reachable widget population"
            );
            assert_eq!(
                pass1.parent_edges, pass2.parent_edges,
                "resize must not rewire parent edges"
            );

            let any_rect_changed = pass1
                .rects
                .iter()
                .any(|(id, r1)| pass2.rects.get(id).map(|r2| r2 != r1).unwrap_or(true));
            assert!(
                any_rect_changed,
                "VACUOUS RESIZE: 900x900 -> 360x1400 changed no committed rect; the \
                 re-layout was skipped or replayed stale — this leg no longer witnesses \
                 the recommit walk"
            );
        });
    }

    /// Collect the SANCTIONED-ROOT widget ids of the laid-out tree: the
    /// window root + every `ScrollArea`'s direct child (the scroll-content
    /// subtree roots, which the P4.15.10 separate-root design solves as their
    /// OWN `MaxContent` taffy roots — they carry NO parent edge in the
    /// per-window tree and are legitimately orphan-of-parent). Overlay/popup
    /// subtrees are out of this fixture (and excluded per the P4.15.1 ADR).
    fn sanctioned_root_widgets(runtime: &Runtime, root: WidgetId) -> HashSet<u64> {
        let arena = runtime.arena();
        let mut roots: HashSet<u64> = HashSet::new();
        roots.insert(root.raw().get());
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let Some(widget) = arena.get(id) else {
                continue;
            };
            let mut kids: Vec<WidgetId> = Vec::new();
            widget.children(&mut kids);
            if widget.type_name() == "ScrollArea" {
                // A ScrollArea's direct child is its content-subtree root.
                for k in &kids {
                    roots.insert(k.raw().get());
                }
            }
            stack.extend(kids);
        }
        roots
    }

    /// **P4.15.16 — SINGLE-PARENT TOPOLOGY leg (the SA32-replacement
    /// node→parent half).** Paired with the forward widget→node floor
    /// (`assert_forward_law` LEG 2, hardened to ALL reachable ids), this pins
    /// the full widget↔node bijection + single-parent topology that SA32's
    /// `record_pre_measure` recorder side-channel + its contract-enforcement
    /// assertion guarded before P4.15.14-a retired that mechanism.
    ///
    /// Reads the CONNECTED tree through the a2-authored
    /// `shadow_children_snapshot_for_test` (node→child topology) +
    /// `shadow_mapping_snapshot_for_test` (widget→node) accessors — the SAME
    /// accessor the sibling `redx_p415_real-widgetid-node-keying.rs` LEG-4
    /// topology leg reads, over a DISJOINT corpus (the sibling pins the
    /// `Column[Row[Leaf,Leaf],Leaf]` tree; THIS leg pins the heterogeneous
    /// `build_fixture` corpus incl. the arena-migrated ScrollApp).
    ///
    /// Asserts:
    ///   (a) NO node is double-parented — the multiset of all child NodeIds
    ///       across every parent's children-Vec contains no duplicate (a
    ///       node claimed by two parents is the Defect-B corruption the
    ///       synthetic mint produced via taffy 0.7.7's non-detaching
    ///       `new_with_children`);
    ///   (b) the set of mapped nodes that appear in ZERO parent's
    ///       children-Vec (the per-window-tree roots) is EXACTLY the
    ///       sanctioned-root set — the window root + the scroll-content
    ///       roots. An UNSANCTIONED orphan (a node parented nowhere that is
    ///       not a legitimate root) is a dropped/leaked edge → RED; a missing
    ///       sanctioned root (a content root that got swallowed into a
    ///       parent) is also caught.
    ///
    /// GREEN seam (`is_red = false`): post-P4.15.3 real-id keying + the
    /// P4.15.13 connected swap, the topology is clean. Mutation-resistant:
    /// double-parenting one node fails (a); orphaning a non-root node (or
    /// dropping a sanctioned root into a parent) fails (b). Do NOT weaken.
    #[test]
    fn completeness_single_parent_topology_no_orphans_beyond_sanctioned_roots() {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0003).unwrap()));
            let built = runtime.scope_run(build_fixture);
            let (root_id, _h) = runtime.insert_dyn_scoped(built);
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 900.0,
                height: 900.0,
            });

            // Non-vacuity: the fixture MUST exercise the scroll-content-root
            // exception, or this leg is not testing the exemption at all.
            let sanctioned = sanctioned_root_widgets(&runtime, root_id);
            assert!(
                sanctioned.len() >= 2,
                "non-vacuity: build_fixture must contain at least one ScrollArea \
                 so the scroll-content-root exemption is exercised (sanctioned \
                 roots = {sanctioned:?}; expected the window root + >= 1 \
                 scroll-content root)"
            );

            // widget_raw -> node_raw, and the inverse node_raw -> widget_raw.
            let mapping: std::collections::HashMap<u64, openapp_widget::RootNodeKey> = runtime
                .shadow_mapping_snapshot_for_test()
                .into_iter()
                .collect();
            assert!(
                !mapping.is_empty(),
                "non-vacuity: the connected shadow tree mapped NO widget to a node \
                 — the topology leg would be vacuous (did the solve run / did the \
                 a2 re-point break?)"
            );
            let node_to_widget: std::collections::HashMap<openapp_widget::RootNodeKey, u64> =
                mapping.iter().map(|(w, n)| (*n, *w)).collect();

            let children_snapshot: Vec<(
                openapp_widget::RootNodeKey,
                Vec<openapp_widget::RootNodeKey>,
            )> = runtime.shadow_children_snapshot_for_test();

            // (a) No NodeId claimed by two parents.
            let mut claim_count: std::collections::HashMap<openapp_widget::RootNodeKey, usize> =
                std::collections::HashMap::new();
            for (_parent, kids) in &children_snapshot {
                for kid in kids {
                    *claim_count.entry(*kid).or_insert(0) += 1;
                }
            }
            let double_parented: Vec<openapp_widget::RootNodeKey> = {
                let mut v: Vec<openapp_widget::RootNodeKey> = claim_count
                    .iter()
                    .filter(|&(_, &c)| c > 1)
                    .map(|(&n, _)| n)
                    .collect();
                v.sort_unstable();
                v
            };
            assert!(
                double_parented.is_empty(),
                "TREE-COMPLETENESS TOPOLOGY VIOLATION (a) — DOUBLE-PARENTED: \
                 node id(s) {double_parented:?} appear in MORE THAN ONE parent's \
                 children-Vec. Every per-window node must sit in exactly one \
                 parent's list (or be a sanctioned root). This is the Defect-B \
                 corruption shape (taffy 0.7.7 non-detaching new_with_children) \
                 that the synthetic mint produced; the SA32-replacement \
                 single-parent law forbids it. Children snapshot: \
                 {children_snapshot:?}. Do NOT weaken."
            );

            // (b) The mapped nodes claimed by ZERO parent (= the tree roots)
            //     must be EXACTLY the sanctioned-root set (window root +
            //     scroll-content roots).
            let observed_roots: HashSet<u64> = mapping
                .values()
                .filter(|node| !claim_count.contains_key(node))
                .filter_map(|node| node_to_widget.get(node).copied())
                .collect();
            let unsanctioned: Vec<u64> = {
                let mut v: Vec<u64> = observed_roots.difference(&sanctioned).copied().collect();
                v.sort_unstable();
                v
            };
            let missing_sanctioned: Vec<u64> = {
                let mut v: Vec<u64> = sanctioned.difference(&observed_roots).copied().collect();
                v.sort_unstable();
                v
            };
            assert!(
                unsanctioned.is_empty() && missing_sanctioned.is_empty(),
                "TREE-COMPLETENESS TOPOLOGY VIOLATION (b) — ORPHAN/ROOT MISMATCH: \
                 the per-window-tree roots (mapped nodes claimed by no parent) \
                 must be EXACTLY the sanctioned roots (window root + \
                 scroll-content roots). UNSANCTIONED orphan widget(s) \
                 {unsanctioned:?} (a node parented nowhere that is not a \
                 legitimate root — a dropped/leaked parent edge), MISSING \
                 sanctioned root(s) {missing_sanctioned:?} (a content root \
                 swallowed into a parent). Sanctioned = {sanctioned:?}, observed \
                 roots = {observed_roots:?}. The scroll-content roots are \
                 legitimately orphan-of-parent (P4.15.10 separate-root design); \
                 every OTHER node must have exactly one parent. Do NOT weaken."
            );
        });
    }
}
