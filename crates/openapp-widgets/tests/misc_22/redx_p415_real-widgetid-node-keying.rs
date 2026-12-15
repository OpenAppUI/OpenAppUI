//! INTENTIONAL RED — Phase 4.15 Defect B: the runtime flex path keys the
//! persistent per-window Taffy sidecar by SYNTHETIC declaration-order
//! `WidgetId`s, not by the REAL arena ids. EXPECTED TO FAIL until Phase 4.15
//! card P4.15.3 (real-WidgetId node keying) lands. DO NOT delete. DO NOT
//! `#[ignore]`. Registry: docs/build/phase4.15/INDEX.md.
//!
//! THE GAP (re-derived 2026-06-10 at merge HEAD 682b88ed):
//! - Synthetic mint: `crates/openapp-widgets/src/flex_helper.rs:327-330`
//!   (`synthetic_widget_id(idx)` = `WidgetId::from_raw(idx + 1)`), used by the
//!   RUNTIME post-registration path `lay_out_flex_with_rects_runtime`
//!   (flex_helper.rs:639) and the pre-registration paths alike — see the
//!   honest rustdoc at flex_helper.rs:577-606.
//! - Cross-container collision: every container's i-th child maps to the SAME
//!   synthetic key, so the sidecar reuse arm
//!   (`crates/openapp-layout/src/layout_ctx.rs:617-619`,
//!   `sidecar.get(child_id)`) hands a NESTED container's child the node that
//!   ALREADY serves a DIFFERENT widget under another parent.
//! - Topology corruption: the second parent attaches the shared child nodes
//!   via `new_with_children` (layout_ctx.rs:661), which in taffy 0.7.7 does
//!   NOT detach them from the previous parent's children-Vec — both parents
//!   list the same NodeIds while `parents[child]` points at the last
//!   attacher. On later passes the `same_children` compare
//!   (layout_ctx.rs:650-655) sees the stale list and skips `set_children`,
//!   freezing the corruption in. (Full children-list topology assertion needs
//!   a `taffy.children()` test accessor — added by card P4.15.3 itself; this
//!   witness pins the observable HALF that needs no new production surface.)
//!
//! WHAT THIS ASSERTS (the genuine observable). Drives the REAL production
//! path — `Runtime::layout(viewport)` twice on a nested
//! `Column[ Row[Leaf, Leaf], Leaf ]` — then reads the PERSISTENT per-window
//! tree back through the test seams
//! (`shadow_mapping_snapshot_for_test`, `shadow_total_node_count_for_test`,
//! `bounds_snapshot_for_test`; P4.15.14-a2 re-pointed the reads onto the
//! CONNECTED per-window tree — authoritative since the P4.15.13 swap and
//! the only tree that survives the P4.15.14-a old-driver deletion). No
//! return-value / trace / source-grep proxy: the mapping + node slab ARE
//! the production data structures every subsequent pass solves against.
//!
//!   LEG 1 (real-id coverage): every widget the placement walk committed
//!   bounds for (bounds is keyed by REAL arena ids — see the Defect-E note on
//!   `bounds_snapshot_for_test`, crates/openapp-widget/src/runtime.rs:6520)
//!   must have a sidecar entry under its REAL id. RED: child entries are
//!   keyed by synthetic ids 1..n, so at least one real child id (any real id
//!   numerically above the per-container child count that is not itself a
//!   container parent key) has NO entry.
//!
//!   LEG 2 (one node per widget — no aliasing): the persistent tree must hold
//!   at least one DISTINCT node per bounds-committed widget. RED: with
//!   5 widgets (Column, Row, 3 leaves) the tree holds only 4 nodes — the
//!   Row's child-slot node under the Column IS leaf A's node under the Row
//!   (shared via the synthetic-key reuse arm), and the Row itself is split
//!   across TWO nodes (its slot node + its parent node) while A has none of
//!   its own.
//!
//!   LEG 3 (two-pass stability, guard leg): the (WidgetId -> NodeId) pairs
//!   are identical across passes 1 and 2. GREEN today and must STAY green
//!   after the fix — it pins that real-id keying does not regress P3.8
//!   NodeId persistence (BT-1).
//!
//!   LEG 4 (topology — the sanctioned P4.15.3 witness EXTENSION, RED
//!   until this card lands): every NodeId in the per-window Taffy tree
//!   appears in EXACTLY ONE parent's children-Vec (no node is
//!   double-parented across containers). RED today: with synthetic
//!   keys the Row's child-slot node IS leaf A's node under the Row, so
//!   `new_with_children` (taffy 0.7.7, non-detaching, layout_ctx.rs:661)
//!   lists the SAME NodeId in two parents' children-Vecs while
//!   `parents[child]` points at the last attacher — the very topology
//!   corruption whose teardown crashes the runtime. Read through the
//!   `shadow_children_snapshot_for_test` accessor (P4.15.14-a2, the
//!   connected twin of P4.15.3's reader)
//!   itself (this is the children-list reader the original banner noted
//!   "the full children-list topology assertion needs"). GREEN once
//!   real-id keying gives each widget its own node and Taffy's
//!   `set_children` reparents cleanly.
//!
//! WHY IT IS RED NOW: registration migrates children before parents
//! (`__register_into` rustdoc, crates/openapp-widget/src/widget.rs), so the
//! 5 widgets hold real ids {1..5}; after pass 1 the sidecar holds synthetic
//! child keys {1, 2} (shared by BOTH containers, integer-colliding with two
//! real leaf ids) + the two real container parent keys = 4 entries for
//! 5 widgets, and `taffy_total_node_count_for_test() == 4 < 5`.
//!
//! AP#18 REVERT-REPLAY NOTE: this greened when the real fix landed —
//! real-arena-id node keying (P4.15.3), carried forward by the connected
//! reconcile's real-id-keyed upsert. Band-aid immunity: padding the
//! mapping with extra synthetic entries cannot satisfy LEG 1 (keys are
//! derived live from the bounds map's REAL ids); minting fresh nodes per
//! pass to satisfy LEG 2 trips LEG 3 (node-id stability) and the
//! pre-existing P3.8 BT-1 (`taffy_node_persistence_across_frames`) + SA32
//! node-count guards.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{Column, Row};

// ── Singleton worker (per Phase-1 thread-affinity routing) ────────────

use openapp_widgets_testkit::on_main;

// ── Fixture ───────────────────────────────────────────────────────────

/// Minimal fixed-size leaf. No text, no signals — keeps the persistent
/// tree's node population exactly equal to the flex path's allocations
/// (the single-leaf Text measure path uses a SEPARATE ephemeral
/// `TaffyTree<MeasureCtx>` and never touches the per-window tree, but
/// excluding Text removes even that ambiguity from LEG 2's node count).
struct LeafWidget;

impl Renderable for LeafWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LeafWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// `Column[ Row[Leaf, Leaf], Leaf ]` — the minimal NESTED two-container
/// tree. Historically both containers ran the old driver's
/// `__lay_out_children` → `lay_out_flex_with_rects_runtime` →
/// `compute_flex_inner` and both minted the SAME synthetic child keys
/// (1, 2) — the cross-container collision this witness pinned; today the
/// connected reconcile keys every node by its REAL arena id.
fn build_root() -> Column {
    let row = Row::new().child(LeafWidget).child(LeafWidget);
    Column::new().child(row).child(LeafWidget)
}

#[test]
fn flex_sidecar_keys_real_arena_ids_one_node_per_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let built = runtime.scope_run(build_root);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(built));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 200.0,
                height: 200.0,
            };

            // TWO passes: pass 1 populates the sidecar (mint arms),
            // pass 2 exercises the reuse + `same_children`-skip arms
            // (layout_ctx.rs:617-619 / :650-655) so the asserted state
            // is the STEADY-STATE persistent topology, not a
            // first-pass transient.
            runtime.layout(viewport);
            let pass1: Vec<(u64, openapp_widget::RootNodeKey)> =
                runtime.shadow_mapping_snapshot_for_test();
            runtime.layout(viewport);
            let pass2: Vec<(u64, openapp_widget::RootNodeKey)> =
                runtime.shadow_mapping_snapshot_for_test();

            // The placement walk commits bounds under REAL arena ids
            // (runtime.rs `bounds_snapshot_for_test`, Defect-E note).
            // This is the live, production-derived universe of widgets
            // that participated in layout this pass.
            let laid_out: Vec<openapp_geo::WidgetId> = {
                let mut ids: Vec<_> = runtime
                    .bounds_snapshot_for_test()
                    .into_iter()
                    .map(|(wid, _)| wid)
                    .collect();
                ids.sort_by_key(|wid| wid.raw().get());
                ids.dedup();
                ids
            };
            assert_eq!(
                laid_out.len(),
                5,
                "fixture sanity: Column + Row + 3 leaves must all receive \
                 committed bounds (got {laid_out:?})"
            );

            let sidecar: HashMap<u64, openapp_widget::RootNodeKey> =
                pass2.iter().copied().collect();

            // ── LEG 1 (RED): every laid-out widget's REAL id has a
            // sidecar entry. Today child entries are keyed by the
            // synthetic mint (flex_helper.rs:327-330), so real child
            // ids are missing (some only APPEAR present through the
            // integer-level collision documented at
            // flex_helper.rs:586-588).
            let missing: Vec<_> = laid_out
                .iter()
                .filter(|wid| !sidecar.contains_key(&wid.raw().get()))
                .collect();
            assert!(
                missing.is_empty(),
                "DEFECT B (flex_helper.rs:327-330, layout_ctx.rs:617-619): the \
                 persistent Taffy sidecar must be keyed by REAL arena WidgetIds, \
                 but {n} of {total} laid-out widgets have NO sidecar entry under \
                 their real id (missing: {missing:?}; sidecar keys: {keys:?}). \
                 The runtime flex path keys children by declaration-order \
                 synthetic ids shared across EVERY container, so nested \
                 containers' children collide onto the same nodes. GREENED by \
                 Phase 4.15 P4.15.3's real-arena-id node keying, carried by \
                 the connected reconcile's real-id-keyed upsert (AP#18).",
                n = missing.len(),
                total = laid_out.len(),
                missing = missing,
                keys = {
                    let mut k: Vec<_> = sidecar.keys().copied().collect();
                    k.sort_unstable();
                    k
                },
            );

            // ── LEG 2 (RED): one DISTINCT node per laid-out widget.
            // Today the Column's child-slot node for the Row IS leaf
            // A's node under the Row (synthetic-key reuse), so the
            // tree holds 4 nodes for 5 widgets.
            let distinct_nodes: HashSet<openapp_widget::RootNodeKey> = laid_out
                .iter()
                .filter_map(|wid| sidecar.get(&wid.raw().get()).copied())
                .collect();
            let total_nodes = runtime.shadow_total_node_count_for_test();
            assert!(
                distinct_nodes.len() == laid_out.len() && total_nodes >= laid_out.len(),
                "DEFECT B node aliasing (layout_ctx.rs:617-619 reuse arm + \
                 taffy 0.7.7 new_with_children non-detach, layout_ctx.rs:661): \
                 expected one distinct persistent node per laid-out widget \
                 ({want}), got {got} distinct sidecar-mapped nodes and a total \
                 node count of {total_nodes}. Shared child nodes mean BOTH \
                 containers' children-Vecs list the same NodeIds while \
                 parents[child] points at the last attacher — the topology the \
                 connected tree (and any dirty/cache walk over it) would solve \
                 against is corrupt. RED until Phase 4.15 P4.15.3 (AP#18).",
                want = laid_out.len(),
                got = distinct_nodes.len(),
            );

            // ── LEG 3 (guard, GREEN today AND after the fix): NodeId
            // persistence across passes — real-id keying must not
            // regress P3.8 BT-1 stability.
            let mut s1 = pass1;
            let mut s2: Vec<_> = pass2;
            s1.sort_by_key(|(wid, _)| *wid);
            s2.sort_by_key(|(wid, _)| *wid);
            assert_eq!(
                s1, s2,
                "P3.8 BT-1 guard: (WidgetId -> NodeId) pairs must be identical \
                 across two passes with an unchanged tree — a fix that mints \
                 fresh nodes per pass to dodge LEG 2 trips this leg."
            );

            // ── LEG 4 (RED, the sanctioned P4.15.3 EXTENSION): every
            // NodeId in the per-window Taffy tree appears in EXACTLY
            // ONE parent's children-Vec. Read through the NEW
            // `shadow_children_snapshot_for_test` accessor (the P4.15.14-a2
            // connected twin of the P4.15.3 reader) — one
            // (node, [child nodes]) row per mapped node.
            //
            // RED today: synthetic keys make the Row's child-slot node
            // alias leaf A's node, and taffy 0.7.7's non-detaching
            // `new_with_children` (layout_ctx.rs:661) lists the SAME
            // NodeId in BOTH the Column's and the Row's children-Vec —
            // a duplicate parent claim. GREEN once real-id keying gives
            // each widget its own node and `set_children` reparents
            // cleanly.
            let children_snapshot: Vec<(
                openapp_widget::RootNodeKey,
                Vec<openapp_widget::RootNodeKey>,
            )> = runtime.shadow_children_snapshot_for_test();

            // (a) No NodeId is claimed by two parents: the multiset of
            //     all child NodeIds across every parent's children-Vec
            //     has no duplicate.
            let mut child_claim_count: HashMap<openapp_widget::RootNodeKey, usize> = HashMap::new();
            for (_parent, kids) in &children_snapshot {
                for kid in kids {
                    *child_claim_count.entry(*kid).or_insert(0) += 1;
                }
            }
            let double_parented: Vec<openapp_widget::RootNodeKey> = {
                let mut v: Vec<openapp_widget::RootNodeKey> = child_claim_count
                    .iter()
                    .filter(|&(_, &count)| count > 1)
                    .map(|(&node, _)| node)
                    .collect();
                v.sort_unstable();
                v
            };
            assert!(
                double_parented.is_empty(),
                "DEFECT B topology (layout_ctx.rs:661 new_with_children \
                 non-detach in taffy 0.7.7): node id(s) {double_parented:?} \
                 appear in MORE THAN ONE parent's children-Vec. With \
                 synthetic keys a nested container's child-slot node is \
                 shared across containers, so both parents list the same \
                 NodeId while parents[child] points at the last attacher — \
                 the every-NodeId-in-exactly-one-parent law is violated and \
                 the teardown walk frees an already-freed key. RED until \
                 Phase 4.15 P4.15.3 keys each node by its real arena id \
                 (AP#18). Children snapshot: {children_snapshot:?}",
            );

            // (b) Every node mapped by a laid-out widget is either a
            //     root (claimed by no parent) or appears in exactly one
            //     parent's children-Vec — never zero-and-non-root via a
            //     stale edge, never more than once. Combined with LEG 2
            //     (one distinct node per widget) this pins the connected
            //     single-parent topology.
            let mapped_nodes: HashSet<openapp_widget::RootNodeKey> = laid_out
                .iter()
                .filter_map(|wid| sidecar.get(&wid.raw().get()).copied())
                .collect();
            let bad_claim_count: Vec<(openapp_widget::RootNodeKey, usize)> = {
                let mut v: Vec<(openapp_widget::RootNodeKey, usize)> = mapped_nodes
                    .iter()
                    .map(|node| (*node, child_claim_count.get(node).copied().unwrap_or(0)))
                    .filter(|(_, count)| *count > 1)
                    .collect();
                v.sort_unstable();
                v
            };
            assert!(
                bad_claim_count.is_empty(),
                "DEFECT B topology: laid-out widgets' node(s) claimed by \
                 more than one parent (node, parent_count): {bad_claim_count:?}. \
                 Each laid-out widget's node must be a root or sit in exactly \
                 one parent's children-Vec. RED until Phase 4.15 P4.15.3 \
                 (AP#18).",
            );
        });
    });
}
