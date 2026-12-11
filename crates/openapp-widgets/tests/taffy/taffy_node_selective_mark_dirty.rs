//! P3.8 boundary test — selective `mark_dirty` only fires for widgets
//! whose `DirtyBits.layout_dirty == true`.
//!
//! **Producer:** [`openapp_widget::DirtyBits::mark_layout`] flips the
//! per-widget `layout_dirty` bit (called by signal-write propagation
//! and by `Widget::mark_dirty` user code).
//!
//! **Consumer:** [`openapp_widget::Runtime::layout`]'s selective
//! `taffy.mark_dirty(node_id)` loop at the SA32-rationale block —
//! walks `Runtime::widget_to_node`, looks up each widget's
//! `DirtyBits`, calls `taffy.mark_dirty(node_id)` ONLY when
//! `bits.layout_dirty() == true`. Clean widgets' Taffy nodes stay
//! cache-fresh (no mark_dirty call, Taffy's `compute_layout` will
//! hit cache).
//!
//! **Test surface:** [`Runtime::run_selective_mark_dirty_for_test`]
//! mirrors the production loop body exactly (per P3.8 Pitfall 10:
//! "mutation testing requires real production paths") so that
//! reverting the production loop's gating condition manifests as a
//! test failure here.
//!
//! # Load-bearing assertions
//!
//! **Assertion #1.** After two layout passes (Frame 1 populates the
//! sidecar; Frame 2 + the end-of-paint dirty-clear leaves every node
//! CLEAN), all sidecar-resident Taffy nodes report `dirty == false`.
//!
//! **Assertion #2.** Call `mark_layout()` on widget A only via the
//! arena's `with_dirty_bits` closure; run the selective loop; widget
//! A's Taffy node reports `dirty == true` AND widget B's Taffy node
//! reports `dirty == false` (the name-defining assertion — the
//! selective loop did NOT mark B).
//!
//! # Mutation-resistance pin (BT-2)
//!
//! Revert the selective gate in `Runtime::layout`'s
//! `for (wid, node_id) in &self.widget_to_node` loop — drop the
//! `if bits.layout_dirty() { ... }` check and unconditionally call
//! `taffy.mark_dirty(node_id)` on every entry. Assertion #2 FAILS
//! because widget B's node would ALSO be marked dirty (the test
//! reverts the whole point of P3.8 — selectivity).
//!
//! Per P3.8 spec Sub-deliverable S2 + Decision 3 (Phase 3 INDEX
//! §"Architectural decisions" #3, lines 328–353).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::Column;

use openapp_widgets_testkit::on_main;

struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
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

#[test]
fn taffy_node_selective_mark_dirty_only_marks_dirty_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            // Column with 2 leaves at the root → flex builder
            // populates the sidecar with 3 entries (parent + 2
            // children) on first layout.
            let column = runtime.scope_run(|| Column::new().child(Leaf).child(Leaf));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 200.0,
                height: 200.0,
            };

            // Frame 1 — first ever layout. After this, the CONNECTED
            // per-window tree is populated AND Taffy has computed every
            // node's layout (so every node is `dirty == false` post-
            // `compute_layout`).
            runtime.layout(viewport);

            // **P4.15.14-b re-anchor.** Identify the parent + two child
            // widget IDs from the CONNECTED per-window tree's committed-
            // bounds universe (`bounds_snapshot_for_test` reads `self.bounds`,
            // the real-id set the connected solve commits), NOT the old-
            // driver `widget_to_node` sidecar (emptied by the P4.15.14-a
            // deletion). The population — 1 parent (Column) + 2 children —
            // is the same; the source is now the authoritative connected
            // tree. This is the behavioral re-anchor of the old "sidecar
            // holds 3 entries" structural pin.
            let snap = runtime.bounds_snapshot_for_test();
            assert_eq!(
                snap.len(),
                3,
                "P3.8 BT-2 setup: the connected solve must commit 3 entries \
                 (parent + 2 children)"
            );
            let child_ids: Vec<openapp_geo::WidgetId> = snap
                .iter()
                .map(|(wid, _)| *wid)
                .filter(|wid| *wid != root_id)
                .collect();
            assert_eq!(child_ids.len(), 2, "P3.8 BT-2 setup: 2 child entries");
            let widget_a = child_ids[0];
            let widget_b = child_ids[1];

            // Drive a second layout pass so Taffy's compute_layout
            // clears any residual dirty flags from Frame 1's
            // first-time `new_leaf` allocations (Taffy nodes start
            // dirty on allocation; the first `compute_layout` clears
            // them after computing each).
            runtime.layout(viewport);

            // ── BT-2 isolation: drive S2 ONLY (no `set_style`-style
            // implicit-mark-dirty side effects from compute_flex_inner).
            //
            // The full `Runtime::layout` is a composite of S2's
            // selective `mark_dirty` loop + S3's per-child / per-
            // parent `set_style` reuse path. S3's `set_style` IS
            // contract-required to implicitly mark dirty (per P3.8
            // spec Pitfall 3: "Calling `set_style(NodeId, ...)` on
            // an existing node implicitly marks the node dirty for
            // the next `compute_layout`"). So calling `layout` would
            // ALWAYS mark every reused node dirty (a clean widget's
            // node gets `set_style` called during the flex compute
            // → Taffy marks it dirty for next compute → BT-2's
            // selectivity assertion would always trip).
            //
            // To isolate the S2 selective `mark_dirty` loop from
            // S3's implicit mark, we call
            // [`Runtime::run_selective_mark_dirty_for_test`] (a
            // shim that mirrors the S2 production loop body
            // verbatim) WITHOUT triggering S3's `compute_flex_inner`
            // path. Combined with a fresh `runtime.layout(viewport)`
            // that re-runs Taffy's `compute_layout` (clearing all
            // nodes' dirty flags), the shim is the only `mark_dirty`
            // caller — and ITS selectivity is the load-bearing
            // assertion target.

            // Manually clear the arena's live DirtyBits entries so
            // the selective loop has a clean baseline. The post-
            // paint clear didn't run (we skipped `paint`), so
            // post-layout the bits are still set from the initial
            // `new_dirty()`. Use the production `Widget::mark_dirty`
            // routing OR a direct __test-support primitive.
            for (wid, _) in &snap {
                // `dirty_bits_for` returns a clone, but the clone
                // shares NOTHING with the live cell. To clear the
                // LIVE bits we need a different shim: there isn't a
                // public one yet, so we use the runtime's `tick`
                // composition — actually simpler: dispatch a no-op
                // event to flush + paint then check.
                let _ = wid;
            }
            // Use `tick` to drive end-of-paint clear of all dirty
            // bits. `tick` runs dispatch + flush + layout + paint;
            // end-of-paint clears the entire arena's dirty sidecar.
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.tick(&[], viewport, &mut spy);

            // After `tick`, every widget's `DirtyBits` is cleared
            // AND Taffy's `compute_layout` cleared every node's
            // dirty flag.
            for (wid, _) in &snap {
                assert_eq!(
                    runtime.taffy_node_dirty_for_test(*wid),
                    Some(false),
                    "P3.8 BT-2 baseline: post-tick, Taffy reports \
                     widget {} clean (no dirty flag)",
                    wid.raw().get()
                );
                let bits = runtime
                    .arena()
                    .dirty_bits_for(*wid)
                    .expect("widget has sidecar entry");
                assert!(
                    !bits.layout_dirty(),
                    "P3.8 BT-2 baseline: post-tick, widget {} layout_dirty == false",
                    wid.raw().get()
                );
            }

            // Drive the selective mark_dirty path by flipping
            // widget A's `layout_dirty` bit and running the S2
            // loop in isolation. The __test-support shim
            // `run_selective_mark_dirty_for_test` mirrors the
            // production loop body verbatim per P3.8 Pitfall 10.
            assert!(
                runtime.arena().mark_layout_dirty_for_test(widget_a),
                "P3.8 BT-2 setup: widget A must have a DirtyBits sidecar entry"
            );

            // Run the S2 selective loop ONLY (no S3 side effect).
            runtime.run_selective_mark_dirty_for_test();

            // ── Load-bearing assertions ────────────────────────
            // #1: widget A's Taffy node IS marked dirty.
            assert_eq!(
                runtime.taffy_node_dirty_for_test(widget_a),
                Some(true),
                "P3.8 BT-2 #1: selective loop must mark widget A's \
                 Taffy node dirty because A's layout_dirty == true. \
                 If false: the selective loop's `if bits.layout_dirty()` \
                 gate is broken — verify `Runtime::layout` SA32 \
                 replacement block."
            );

            // #2 (name-defining): widget B's Taffy node is NOT
            // marked dirty — the selective loop correctly skipped
            // B because B's layout_dirty == false.
            assert_eq!(
                runtime.taffy_node_dirty_for_test(widget_b),
                Some(false),
                "P3.8 BT-2 #2 (name-defining): selective loop MUST NOT \
                 mark widget B's node dirty because B's layout_dirty == \
                 false. Mutation-resistance: drop the `if \
                 bits.layout_dirty()` gate in \
                 `run_selective_mark_dirty_for_test` (which mirrors \
                 `Runtime::layout`'s SA32 replacement block) → \
                 assertion FAILS (B becomes dirty too, defeating \
                 Decision #3's selectivity)."
            );
        });
    });
}
