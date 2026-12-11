//! GREEN SEAM (is_red = false) — Phase 7.1 **p7-1-01** (measure-memo
//! short-circuit) EXECUTION-AUTHORED a11y obligation (Ruling R1c(1);
//! card verification obligation #4). Registry:
//! docs/build/phase7.1/INDEX.md (RED-test registry, entry T1 / caveat #9).
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHY THIS EXISTS (the a11y keep the primary RED witness cannot pin)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! p7-1-01 downgrades an EQUAL-size `LayoutAffecting` content edit on a
//! content-sized leaf to `paint_dirty` only (so the P4.15.15 skip gate
//! elides the pass). Per Ruling R1c(1) the equal path MUST STILL perform the
//! `has_published_ax`-gated `ax_dirty_set.insert(id)` — the CONTENT republish
//! — because `publish_ax` is INCREMENTAL: it re-queries `Widget::accessibility()`
//! ONLY for `ax_dirty_set` members (`accessibility_publish.rs` drain loop),
//! and the `accessibility_dirty` `DirtyBits` bit is NOT a publish key. So an
//! equal-size content edit that changed the leaf's `accessibility().value`
//! (e.g. a counter `"count 3"` → `"count 4"` at fixed advance width) would
//! leave VoiceOver reading the STALE value unless the equal path inserts into
//! `ax_dirty_set` — exactly the P4.4-fix1 gap class that
//! `seam_p4_4_fix1_paint_only_propagates_to_ax_dirty.rs` closed for the
//! PaintOnly arm.
//!
//! The PRIMARY RED witness
//! (`memo_p71_same_size_edit_downgrades_leaf_to_paint_only.rs`) uses a leaf
//! that does NOT override `Widget::accessibility()`, so it is never published,
//! `has_published_ax` is `false`, and the insert is gated OFF — a no-op for
//! that fixture. It therefore CANNOT pin the equal-path republish (stated
//! honestly in the card). THIS witness fills that gap with an AX-PUBLISHED
//! content leaf.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! WHAT THIS PINS (genuine downstream a11y state — never a proxy)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! A content-sized leaf (`CounterLeaf`) whose:
//!   - `measure_context` closure READS a `content: Signal<u32>` (registering
//!     the `(leaf, content, LayoutAffecting)` edge so `content.set` takes the
//!     LayoutAffecting arm — the exact branch T1's downgrade lives in) and
//!     returns a FIXED `Size` regardless of `content` (so the edit is a
//!     genuine SAME-SIZE downgrade, not a reflow);
//!   - `accessibility()` returns `Some { value: Some(format!("count {N}")) }`
//!     whose `value` TRACKS `content` — so an equal-size content edit changes
//!     the a11y CONTENT even though the box is unchanged.
//!
//! Driven through the REAL production path
//! (`content.set` + `flush_signals` + `publish_ax`), it asserts on real
//! `WindowAxState` (via `ax_state_for_test()`) + the emitted `accesskit::TreeUpdate`:
//!   1. after the equal-size flush the leaf is in `ax_dirty_set`
//!      (the R1c republish enqueue);
//!   2. the next `publish_ax()` emits a `TreeUpdate` node for the leaf
//!      carrying the NEW `value` (`"count 4"`), not the stale one.
//!
//! ═══════════════════════════════════════════════════════════════════════
//! THE MUTATION THAT FLIPS THIS RED (AP#18)
//! ═══════════════════════════════════════════════════════════════════════
//!
//! Reverting ONLY the equal-path `ax_dirty_set` insert in
//! `Runtime::t1_try_downgrade_same_size` (the
//! `if self.has_published_ax(widget_id) { … ax_dirty_set.insert(widget_id); }`
//! line) — leaving the downgrade + restamp otherwise intact — makes this
//! witness RED: the AX-published leaf is ABSENT from `ax_dirty_set` after the
//! equal-size flush, and the subsequent `publish_ax()` emits no fresh node for
//! it (the AT tree strands it at the OLD `value`). The PRIMARY downgrade
//! witness stays GREEN under this revert (its leaf is non-published ⇒ the
//! insert was already a no-op for it) — which is exactly why THIS dedicated
//! published-leaf arm is required to pin the branch. The assertion is on real
//! `ax_dirty_set` membership + emitted `TreeUpdate` value, so it cannot be
//! band-aided by a return value or a trace span.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is an executable acceptance gate registered in
//! docs/build/phase7.1/INDEX.md (caveat #9, the R1c a11y obligation).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget, WidgetId};
use openapp_widgets::Column;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Fixture: an AX-published, equal-size content leaf ──────────────────
//
// The measure closure reads `content` (LayoutAffecting edge) but returns a
// FIXED size regardless of the value — so `content=3` and `content=4`
// measure BYTE-IDENTICAL (a genuine same-size downgrade). The
// `accessibility()` node's `value` TRACKS `content`, so the equal-size edit
// changes the a11y CONTENT even though the box is unchanged — the exact
// republish the R1c insert must deliver.
const FIXED_W: f32 = 80.0;
const FIXED_H: f32 = 20.0;

struct CounterLeaf {
    content: Signal<u32>,
}

impl Renderable for CounterLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for CounterLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CounterLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let content = self.content.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    // Read the content signal so the LayoutAffecting edge registers
                    // under the reconcile's tracking guard.
                    let _ = content.get();
                    // FIXED size, regardless of content value — the SAME-SIZE
                    // property the downgrade requires.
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

    /// AX-published content node whose `value` tracks `content` — the CONTENT
    /// that changes on the equal-size edit, and that the next `publish_ax`
    /// must re-emit.
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Paragraph)
                .with_name(Some("counter".to_string()))
                .with_value(Some(format!("count {}", self.content.get()))),
        )
    }
}

/// Build `Column[CounterLeaf]`, returning `(runtime, leaf_id, content)`.
fn build() -> (Runtime, WidgetId, Signal<u32>) {
    let content = Signal::new(3u32);
    let leaf = CounterLeaf {
        content: content.clone(),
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
    (runtime, kids[0], content)
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

#[test]
fn equal_size_content_edit_republishes_new_ax_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, leaf_id, content) = build();

            // ── Frame 1: layout + paint + publish so the leaf is PUBLISHED
            //    (`has_published_ax` returns true on subsequent frames). ─────
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Setup sanity — exactly one LayoutAffecting edge to `content`
            // (else `content.set` would not take the LayoutAffecting arm and
            // the witness would be a proxy).
            assert_eq!(
                SignalRuntime::widget_subscription_count(leaf_id),
                1,
                "test setup: the counter leaf must register exactly one \
                 (leaf, content, LayoutAffecting) edge from its measure closure",
            );

            // Seed the leaf into ax_dirty_set + publish so ax_published_nodes
            // records it (the documented __test-support escape hatch, same as
            // seam_p4_4_fix1). This establishes the FIRST published value.
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(leaf_id);
            let initial = runtime.publish_ax().into_accesskit();
            assert!(
                runtime
                    .ax_state_for_test()
                    .ax_published_nodes()
                    .contains_key(&leaf_id),
                "pre-condition: ax_published_nodes must contain the leaf after \
                 the first publish_ax (so has_published_ax is true)",
            );
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().is_empty(),
                "pre-condition: ax_dirty_set must be empty post-publish (drained)",
            );
            // The published NodeId the incremental publish will re-emit under.
            let published_node_id = runtime
                .ax_state_for_test()
                .ax_published_nodes()
                .get(&leaf_id)
                .copied()
                .expect("leaf must be in ax_published_nodes");
            // Sanity: the initial publish carried the OLD value ("count 3").
            let initial_value = initial
                .nodes
                .iter()
                .find(|(nid, _)| *nid == published_node_id)
                .and_then(|(_, node)| node.value().map(str::to_string));
            assert_eq!(
                initial_value.as_deref(),
                Some("count 3"),
                "pre-condition: the first publish must carry the initial value \
                 (\"count 3\"); got {initial_value:?}",
            );

            // ── The same-size content edit (3 → 4): equal advance width,
            //    changed a11y value. ─────────────────────────────────────────
            content.set(4u32);

            // Drain the pending (leaf, LayoutAffecting) entry through the
            // arm at runtime.rs:3275 — T1's downgrade fires here, and (R1c)
            // performs the has_published_ax-gated ax_dirty_set insert.
            let _ = runtime.flush_signals();

            // ── ASSERTION 1 (R1c) — the downgraded leaf is in ax_dirty_set ──
            // AP#18: reverting ONLY the equal-path ax_dirty_set insert leaves
            // this set empty → RED.
            assert!(
                runtime
                    .ax_state_for_test()
                    .ax_dirty_set()
                    .contains(&leaf_id),
                "R1c (p7-1-01): a same-size content edit on an AX-published leaf \
                 must land it in ax_dirty_set so the next publish re-queries its \
                 changed accessibility() content. got ax_dirty_set = {:?}. The \
                 equal-path downgrade must perform the has_published_ax-gated \
                 ax_dirty_set.insert (mirroring the PaintOnly arm); reverting it \
                 REDs this assertion.",
                runtime.ax_state_for_test().ax_dirty_set(),
            );

            // ── ASSERTION 2 (R1c end-to-end) — publish_ax emits the NEW value ─
            // The whole point of the insert: the next publish re-queries
            // accessibility() and emits the FRESH "count 4", not the stale
            // "count 3".
            let update = runtime.publish_ax().into_accesskit();
            let republished_value = update
                .nodes
                .iter()
                .find(|(nid, _)| *nid == published_node_id)
                .and_then(|(_, node)| node.value().map(str::to_string));
            assert_eq!(
                republished_value.as_deref(),
                Some("count 4"),
                "R1c (p7-1-01) end-to-end: after a same-size content edit on an \
                 AX-published leaf, the next publish_ax must emit a TreeUpdate node \
                 for the leaf carrying the NEW value (\"count 4\"); got \
                 {republished_value:?}. If None, the leaf was not in ax_dirty_set \
                 so the incremental publish never re-queried it — the equal-path \
                 ax_dirty_set insert is missing (AP#18 revert). The publish path \
                 re-queries ONLY ax_dirty_set members, so omitting the insert \
                 strands the AT node at the OLD value.",
            );
        });
    });
}
