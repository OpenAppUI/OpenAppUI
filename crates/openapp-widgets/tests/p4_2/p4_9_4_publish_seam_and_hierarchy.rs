//! **Phase 4.9 — P4.9.4: a11y publish-path + AxTree hierarchy through the
//! real arena resolver.**
//!
//! Closes `ax-pub-4`, `ax-focus-6` (stable GREEN guards, Phase-4.9 provenance);
//! W1–W3 keep their Phase-4.9 authorship. W4 (`ax-tree-7`, AxTree hierarchy) and
//! W5 (`ax-prog-9`, ProgressIndicator) were Phase-4.9 literal-label honest-RED
//! diagnostics and are **NOW GREEN ship-gates — CLOSED in Phase 4.12** (ax-tree-7
//! by P4.12.4 via `push_child` on the parent's children list, `tree: None` KEPT;
//! ax-prog-9 by P4.12.5 via `AxRole::ProgressIndicator` + an unconditional
//! `ProgressBar::accessibility()` override). The original P4.9.4 deliverable was
//! the publish-seam + hierarchy witnesses (test-hardening, no product surface);
//! Phase 4.12 landed the production wiring that greens W4/W5.
//!
//! # Why this file exists
//!
//! Phase 4.x shipped the a11y *node* (every Phase-4 widget's
//! `Widget::accessibility() -> Option<AccessibilityNode>`) and the *translator*
//! (`openapp_a11y::ax_node_to_accesskit`), then **tested the publish step only
//! with hardcoded stub lookups and never asserted the tree shape it emits**:
//!
//! - The two `accessibility_publish.rs` unit tests for
//!   `publish_ax_incremental_with_lookup` feed a closure that returns a
//!   **constant Button node** (`with_lookup_emits_real_node_for_found_widget`,
//!   `accessibility_publish.rs:800`) — the arena resolver
//!   (`arena.get(id).and_then(|w| w.accessibility())`) is never the lookup.
//! - The 30+ per-widget publish tests
//!   (`crates/openapp-widgets/tests/misc_21/phase4_widget_accessibility_publish.rs`)
//!   call `Widget::accessibility()` **directly** — they prove the *node* is
//!   right, never that it *survives the publish seam*.
//! - `TreeUpdate.tree` is **always `None`** (`accessibility_publish.rs:577`)
//!   and `AccessibilityNode` carries **no parent/child field**
//!   (`openapp-a11y/src/lib.rs:74`), so the publish emits a **flat dirty-set
//!   with no hierarchy links**.
//!
//! Every witness below drives the **real arena resolver** through
//! `Runtime::publish_ax` (`runtime.rs:6486`) on a **mounted real Phase-4
//! widget** and asserts on the **emitted `accesskit::TreeUpdate`** (nodes /
//! role / label / focus / tree structure) — **never** a source-presence grep
//! (TEST DOCTRINE 3).
//!
//! # Drive path (D4 / D5 / AP#11)
//!
//! The card cites P4.9.7's runtime keyboard-dispatch harness for the
//! mount-and-mark-dirty drive. Per the card's documented **bootstrap fallback**
//! (Risk § + Dispatch-readiness checklist: "directly-seeded `ax_dirty_set` if
//! the harness is not yet available"), these witnesses mount real widgets into
//! a real arena, seed the per-window `ax_dirty_set` directly (the
//! `accessibility_publish.rs` unit-test style + `ax_dirty_set_per_window.rs`
//! style), set focus through the real `FocusManager`, and drive the **real**
//! `Runtime::publish_ax` — so the **arena's** `Widget::accessibility()` is the
//! lookup (closing the `ax-pub-4` "stub closure looked tested" overclaim) and
//! the focus computation reads the **real** `FocusManager::focused()`. The
//! production publish path is **not edited** by this card (D1); the AP#18 arms
//! mutate it transiently to prove each witness load-bearing.
//!
//! # Thread-affinity
//!
//! The signal runtime is thread-affine (`openapp-signals/src/runtime.rs:47`).
//! Mounting real widgets (whose constructors touch the per-runtime signal
//! machinery) requires every body run on the SAME thread; libtest otherwise
//! schedules each `#[test]` on a distinct worker. Every body routes through a
//! singleton worker thread — the same shim
//! `ax_dirty_set_per_window.rs` / `seam_p4_4_fix1_paint_only_propagates_to_ax_dirty.rs`
//! use.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{button, ProgressBar};

// ── Singleton worker (thread-affinity routing) ───────────────────────
//
// Same shim as `ax_dirty_set_per_window.rs` /
// `seam_p4_4_fix1_paint_only_propagates_to_ax_dirty.rs`: route every test body
// through ONE worker thread so the thread-affine signal runtime never sees a
// cross-thread access.

use openapp_widgets_testkit::on_main;

fn make_runtime(window_raw: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(window_raw).expect("non-zero"),
    ))
}

// ═════════════════════════════════════════════════════════════════════
// W1 — `ax-pub-4`: the publish seam through the REAL arena resolver.
// ═════════════════════════════════════════════════════════════════════
//
// Mount a real Phase-4 `Button` opted into AT publication, mark it ax-dirty,
// drive `Runtime::publish_ax` so the resolver
// (`arena.get(id).and_then(|w| w.accessibility())`, `runtime.rs:6492`) is the
// lookup — NOT a hardcoded stub Button node. Assert the emitted
// `TreeUpdate.nodes` carries THAT widget's translated node with the right
// `Role` + label, proving the value came from the *mounted widget* (its label
// "Save"), not a constant.
//
// Contrast with the existing `with_lookup_emits_real_node_for_found_widget`
// (`accessibility_publish.rs:800`), which feeds a fixed node; W1's node value
// is owned by the mounted widget.
//
// AP#15 (diagnostic-first): the resolver wiring is PRESENT but UNWITNESSED, so
// W1 is proven load-bearing by the AP#18 mutation arm below (not by a pre-
// landing RED) — the COVERAGE_GAPS "present-but-unwitnessed" class.
//
// AP#18 revert/mutation arm (load-bearing proof): in `Runtime::publish_ax`
// (`crates/openapp-widget/src/runtime.rs:6492`), replace the resolver closure
// body `arena.get(id).and_then(|w| w.accessibility())` with `None` (or a
// constant-stub Button node with a different label). W1 goes RED — the emitted
// node's label no longer tracks the mounted widget's "Save". Proves W1 asserts
// the REAL arena lookup, not any node-shaped payload (the exact "stub closure
// looked tested" overclaim `ax-pub-4` names).

// SEAM-TEST-TAXONOMY: cell=ax-pub-4 × Lpublish-seam; kind=mechanism-witness; mechanism=Runtime::publish_ax drives publish_ax_incremental_with_lookup with the ARENA resolver (arena.get(id).accessibility(), runtime.rs:6492) on a mounted real Button — the emitted TreeUpdate.nodes carries the mounted widget's translated Role::Button + label "Save", proving the resolver (not a constant stub closure) was the lookup. AP#18: gut the resolver closure → RED.
#[test]
fn publish_through_real_arena_resolver_emits_mounted_widget_node() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(1);

            // Mount a REAL Phase-4 Button opted into AT publication. Its
            // `Widget::accessibility()` returns Some(node{ Button, "Save" })
            // ONLY through the arena's stored widget — the resolver must reach
            // it for the node to appear.
            let btn = button("Save")
                .accessibility_role(AxRole::Button)
                .accessibility_label("Save");
            let (btn_id, _h) = runtime.arena_mut().insert(Box::new(btn));

            // Mark it ax-dirty (bootstrap fallback per the card Risk §:
            // directly-seeded ax_dirty_set; the preferred P4.9.7-dispatch
            // drive is unavailable in this lineage). The publish step drains
            // this set through the real resolver.
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(btn_id);

            // Drive the REAL production publish path.
            let update = runtime.publish_ax().into_accesskit();

            // Exactly one node — the mounted Button — survived the publish
            // seam. (No focused widget set; no overlay producers; one dirty
            // widget.)
            assert_eq!(
                update.nodes.len(),
                1,
                "ax-pub-4: the real arena resolver must publish exactly the one \
                 dirtied mounted widget — got {} nodes",
                update.nodes.len()
            );

            let (_node_id, node) = &update.nodes[0];
            // Role came from the MOUNTED widget's accessibility() → Button.
            assert_eq!(
                node.role(),
                accesskit::Role::Button,
                "ax-pub-4: the published node's Role must be the mounted Button's \
                 (AxRole::Button → accesskit::Role::Button), proving the arena \
                 resolver — not a constant stub — was the lookup"
            );
            // Label came from the MOUNTED widget's accessibility() → "Save".
            // This is the load-bearing assertion: a constant-stub closure with
            // a different label (or `None`) makes this fail.
            assert_eq!(
                node.label(),
                Some("Save"),
                "ax-pub-4: the published node's label must track the MOUNTED \
                 widget's `.accessibility_role(..).accessibility_label(\"Save\")` value — NOT a \
                 hardcoded stub. If the resolver closure in Runtime::publish_ax \
                 (runtime.rs:6492) is gutted to `None`/a constant, this label no \
                 longer tracks the mounted widget and W1 goes RED (AP#18)."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// W2 — `ax-focus-6`: TreeUpdate.focus maps the focused NON-DIALOG widget
//      to its published NodeId (the common case).
// ═════════════════════════════════════════════════════════════════════
//
// `update.focus` is computed at `accessibility_publish.rs:567` as
//   focused_widget.and_then(published.get).or_else(nodes.first()).unwrap_or(NodeId(0))
// Only the DIALOG path pins focus routing today (`seam_p3_7_c4_dialog_*`). W2
// pins the common case the COVERAGE_GAPS calls out: mount two focusable real
// widgets, focus the SECOND through the real FocusManager, publish, and assert
// `update.focus == <the focused widget's published NodeId>` — NOT
// `nodes.first()`, NOT `NodeId(0)`.
//
// AP#15 (diagnostic-first): present-but-unwitnessed → proven by the AP#18 arm.
//
// AP#18 revert/mutation arm (load-bearing proof): in the focus computation
// (`crates/openapp-widget/src/accessibility_publish.rs:567`), delete the
// `.and_then(|id| state.ax_published_nodes.get(&id).copied())` arm so focus
// falls straight through to `nodes.first()`. W2 goes RED — `update.focus` no
// longer equals the focused widget's NodeId (it becomes whichever node is
// first, which the test deliberately arranges to differ). Proves W2 asserts
// the focused-widget mapping, not whatever NodeId happens to be first.

// SEAM-TEST-TAXONOMY: cell=ax-focus-6 × Lfocus-map; kind=mechanism-witness; mechanism=publish_ax computes TreeUpdate.focus from the real FocusManager::focused() → the focused non-dialog widget's published NodeId (accessibility_publish.rs:567), NOT nodes.first() and NOT NodeId(0). AP#18: delete the focused-widget map arm → focus falls to nodes.first() → RED.
#[test]
fn publish_focus_maps_focused_nondialog_widget_to_its_nodeid() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(1);

            // Two focusable, AT-publishing real Buttons. We focus the SECOND.
            let first = button("First")
                .accessibility_role(AxRole::Button)
                .accessibility_label("First");
            let (first_id, _fh) = runtime.arena_mut().insert(Box::new(first));
            let second = button("Second")
                .accessibility_role(AxRole::Button)
                .accessibility_label("Second");
            let (second_id, second_handle) = runtime.arena_mut().insert(Box::new(second));

            // Both dirty so both publish (mint NodeIds in `ax_published_nodes`).
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(first_id);
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(second_id);

            // Focus the SECOND widget through the REAL FocusManager — exactly
            // what `Runtime::publish_ax` reads (`self.focus.focused()`,
            // runtime.rs:6491). Non-dialog (no dialog stack pushed): the common
            // case the dialog-only coverage missed.
            runtime.focus_mut().focus(second_handle);

            let update = runtime.publish_ax().into_accesskit();

            // The focused (second) widget's published NodeId — looked up from
            // the per-window `ax_published_nodes` map AFTER publish minted it.
            let focused_node_id = *runtime
                .ax_state_for_test()
                .ax_published_nodes()
                .get(&second_id)
                .expect("ax-focus-6: the focused Button must have a published NodeId");

            assert_eq!(
                update.focus, focused_node_id,
                "ax-focus-6: TreeUpdate.focus must map the FOCUSED non-dialog \
                 widget (the second Button) to ITS published NodeId — not \
                 nodes.first(), not NodeId(0). If the focused-widget map arm in \
                 accessibility_publish.rs:567 is deleted, focus falls to \
                 nodes.first() and W2 goes RED (AP#18)."
            );

            // Load-bearing guard: the focused NodeId is genuinely distinct from
            // whatever happens to be first, so a fall-through to nodes.first()
            // is observably wrong (not coincidentally equal).
            let first_node_id = *runtime
                .ax_state_for_test()
                .ax_published_nodes()
                .get(&first_id)
                .expect("the first Button must also have a published NodeId");
            assert_ne!(
                focused_node_id, first_node_id,
                "setup: the focused widget's NodeId must differ from the other \
                 published widget's, so a fall-through to nodes.first() is \
                 observably distinct from the focused-widget mapping"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// W3 — `ax-focus-6`: when the FOCUSED widget is UNPUBLISHED, focus is the
//      NodeId(0) empty sentinel — NOT an arbitrary co-dirty node.
// ═════════════════════════════════════════════════════════════════════
//
// FIXED (bug #07): the publish focus computation no longer falls back to
// `nodes.first()`. When the focused widget contributes no published ax node,
// `TreeUpdate.focus` resolves to the `NodeId(0)` empty-tree sentinel
// (`focused.and_then(get).unwrap_or(NodeId(0))`) — never an unrelated co-dirty
// node, which would have made an AT (VoiceOver/NVDA) announce focus on the
// wrong control. This test pins the CORRECTED behavior.
//
// AP#18 revert/mutation arm (load-bearing proof): restore the
// `.or_else(|| nodes.first().map(|(id, _)| *id))` fallback in the focus
// computation and this test goes RED — focus would become the co-dirty
// published node's NodeId instead of NodeId(0). Proves the assertion pins the
// fix specifically, not just "some non-panicking value".

// SEAM-TEST-TAXONOMY: cell=ax-focus-6 × Lfocus-fallback; kind=behavioral; mechanism=when the focused widget publishes NO ax node, publish_ax resolves focus to the NodeId(0) empty sentinel (NOT nodes.first()) — bug #07 fix, so focus never leaks to an arbitrary co-dirty node. AP#18: restore the or_else(nodes.first()) fallback → focus becomes the co-dirty node → RED.
#[test]
fn publish_focus_is_empty_sentinel_not_arbitrary_node_when_focused_widget_unpublished() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(1);

            // A REAL publishing widget — dirty, so it publishes a node and
            // becomes `nodes.first()` (the only published node).
            let published = button("Published")
                .accessibility_role(AxRole::Button)
                .accessibility_label("Published");
            let (published_id, _ph) = runtime.arena_mut().insert(Box::new(published));

            // A REAL focusable widget that publishes NO ax node: a plain
            // Button with NO `.accessibility(..)` builder → its
            // `accessibility()` returns None (button.rs:1528 — `role?` short-
            // circuits). It is focusable (button.rs:1495), so it can hold focus
            // while contributing no published NodeId.
            let unpublished = button("NoAx");
            let (unpublished_id, unpublished_handle) =
                runtime.arena_mut().insert(Box::new(unpublished));

            // Only the publishing widget is dirty; the focused (unpublished)
            // widget contributes nothing to `ax_published_nodes`.
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(published_id);
            // (We deliberately do NOT dirty `unpublished_id`: even if we did,
            // its accessibility() is None so it would still publish no node.)
            let _ = unpublished_id;

            // Focus the UNPUBLISHED widget through the real FocusManager.
            runtime.focus_mut().focus(unpublished_handle);

            let update = runtime.publish_ax().into_accesskit();

            // `nodes.first()` is the published widget's node (the only one).
            let first_node_id = update
                .nodes
                .first()
                .map(|(id, _)| *id)
                .expect("ax-focus-6: at least the published widget's node exists");
            let published_node_id = *runtime
                .ax_state_for_test()
                .ax_published_nodes()
                .get(&published_id)
                .expect("the published widget must have a published NodeId");

            // Sanity: `nodes.first()` IS the published widget (single node).
            assert_eq!(
                first_node_id, published_node_id,
                "setup: the only published node is the publishing widget's"
            );

            // FIX #07 PINNED: focus does NOT leak to nodes.first(). When the
            // focused widget publishes nothing, focus is the NodeId(0)
            // empty-tree sentinel, so an AT never announces the wrong control.
            assert_eq!(
                update.focus,
                accesskit::NodeId(0),
                "ax-focus-6 (fix #07): when the FOCUSED widget publishes no ax \
                 node, TreeUpdate.focus is the NodeId(0) empty sentinel — the \
                 publish focus computation no longer falls back to nodes.first(). \
                 AP#18: restore the or_else(nodes.first()) fallback → focus \
                 becomes the co-dirty node → RED."
            );
            // Specifically NOT the unrelated co-dirty published node — the bug
            // we fixed (#07) was focus leaking onto an arbitrary element.
            assert_ne!(
                update.focus, first_node_id,
                "ax-focus-6: focus must NOT be the unrelated co-dirty published \
                 node (the pre-#07 footgun) — it is the NodeId(0) sentinel"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// W4 — `ax-tree-7`: AxTree hierarchy (parent/child links). NOW GREEN —
// ax-tree-7 CLOSED in Phase 4.12 (P4.12.4).
// ═════════════════════════════════════════════════════════════════════
//
// ax-tree-7 CLOSED — Phase 4.12 (P4.12.4). The publish path now carries
// parent→child topology: `publish_ax_incremental_with_lookup` `push_child`es
// the deterministic `NodeId(child.raw())` of each AX-publishing child onto the
// parent's translated `accesskit::Node`, sourced from the
// `arena.get(parent).children()` bridge built in `Runtime::publish_ax`. The
// hierarchy rides the parent's children list — `update.tree` is KEPT `None`
// (ARCH §12.6: the parent's children list IS the hierarchy carrier; the
// `update.tree` arm stays FORBIDDEN, `seam_p4_4_ax_incremental_cost.rs`
// `tree.is_none()` STAYS GREEN). This banner was a Phase-4.9 honest-RED
// truth-bomb until P4.12.4 landed the `push_child` wiring; it now flips GREEN
// on the parent-children arm and is KEPT as the published-hierarchy ship-gate.
//
// W4 mounts a real parent→child AX pair through the real arena, marks both
// dirty, drives the real publish, and asserts the emitted TreeUpdate CARRIES
// the parent/child relationship — which it now DOES (the `parent_lists_child`
// arm). It asserts the EMITTED tree structure, NOT a source-presence grep.
//
// AP#18 revert (re-REDs): drop the `push_child` wiring in
// `publish_ax_incremental_with_lookup` → the parent node's `children()` goes
// empty → W4 RED again (proving it tracks the real tree-assembly mechanism,
// NOT a constant). The `tree: Some(..)` arm is FORBIDDEN as the greening
// mechanism (it would re-RED `seam_p4_4_ax_incremental_cost.rs`'s
// `tree.is_none()` guard).

/// Parent AX widget: enumerates `child` via `children()` (so the arena records
/// the `parent_of` link) and publishes a Generic group node. Mirrors a real
/// DisclosureGroup/combobox-popup parent whose AX node should own a descendant.
struct AxGroupParent {
    child: std::cell::Cell<Option<openapp_geo::WidgetId>>,
}

impl openapp_widget::Renderable for AxGroupParent {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AxGroupParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }

    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        if let Some(c) = self.child.get() {
            out.push(c);
        }
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(AxRole::Generic)
                .with_name(Some("Group parent".to_string())),
        )
    }
}

/// Child AX widget: a publishable leaf that should be a child of the parent's
/// AX node in a correct hierarchy.
struct AxGroupChild;

impl openapp_widget::Renderable for AxGroupChild {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AxGroupChild {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(openapp_geo::Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(AxRole::ListItem)
                .with_name(Some("Group child".to_string())),
        )
    }
}

// SEAM-TEST-TAXONOMY: cell=ax-tree-7 × Lhierarchy; kind=ship-gate; mechanism=publish_ax now carries parent→child topology — publish_ax_incremental_with_lookup push_childs NodeId(child.raw()) onto the parent's translated accesskit::Node from arena.get(parent).children(), so a genuinely-nested parent→child AX pair publishes PARENTED via the parent's children list. NOW GREEN — ax-tree-7 CLOSED in Phase 4.12 (P4.12.4). TreeUpdate.tree is KEPT None (ARCH §12.6: children list IS the carrier). AP#18 revert: drop the push_child loop → parent.children()==[] → re-RED.
#[test]
fn publish_emits_flat_tree_no_hierarchy_links() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── ax-tree-7 CLOSED — Phase 4.12 (P4.12.4) ──────────────────
            // The publish path now carries parent→child topology via the
            // parent's children list: publish_ax_incremental_with_lookup
            // push_childs NodeId(child.raw()) onto the parent's translated
            // accesskit::Node, sourced from arena.get(parent).children(). This
            // was a Phase-4.9 honest-RED truth-bomb ("AxTree hierarchy assembly
            // — deferred to the build_tree/Publisher product card") until
            // P4.12.4 landed the push_child wiring; it now flips GREEN on the
            // parent-children arm. KEPT as the published-hierarchy ship-gate;
            // never #[ignore]'d, never deleted. (`update.tree` stays None —
            // ARCH §12.6 — the children list is the carrier.)
            const AX_TREE_7_DEFERRAL: &str =
                "ax-tree-7 CLOSED in Phase 4.12 (P4.12.4): parent→child topology now \
                 rides the parent's children list (push_child(NodeId(child.raw())) from \
                 arena.get(parent).children()); update.tree KEPT None per ARCH §12.6";

            let mut runtime = make_runtime(1);

            // Mount the child first, then the parent that enumerates it via
            // `children()` — the arena records the `parent_of` link
            // (arena.rs:1060). This is a GENUINELY-nested AX case: the parent's
            // AX node should own the child's NodeId.
            let (child_id, _ch) = runtime.arena_mut().insert(Box::new(AxGroupChild));
            let parent = AxGroupParent {
                child: std::cell::Cell::new(Some(child_id)),
            };
            let (parent_id, _ph) = runtime.arena_mut().insert(Box::new(parent));

            // The parent enumerates the child via `children()`, so the arena
            // records the structural parent→child link (`parent_of`, populated
            // at arena.rs:1060). The hierarchy thus EXISTS at the arena level;
            // the `ax-tree-7` gap is that the publish path never carries it into
            // the emitted TreeUpdate. (`parent_of` is `pub(crate)`, so this
            // integration test cannot read it back directly; the genuine
            // nesting is established by `AxGroupParent::children()` returning
            // the child id.)

            // Both nodes dirty → both publish.
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(parent_id);
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(child_id);

            let update = runtime.publish_ax().into_accesskit();

            // Both nodes ARE published (flat) — the parent and child each
            // appear, UNPARENTED.
            assert_eq!(
                update.nodes.len(),
                2,
                "{AX_TREE_7_DEFERRAL}: both the parent and child nodes publish \
                 (the flat dirty-set), but UNPARENTED — got {} nodes",
                update.nodes.len()
            );

            // Resolve the published NodeIds for parent + child.
            let child_node_id = *runtime
                .ax_state_for_test()
                .ax_published_nodes()
                .get(&child_id)
                .expect("child published a node");
            let parent_node = update
                .nodes
                .iter()
                .find_map(|(nid, n)| {
                    if *nid
                        == *runtime
                            .ax_state_for_test()
                            .ax_published_nodes()
                            .get(&parent_id)
                            .expect("parent published a node")
                    {
                        Some(n)
                    } else {
                        None
                    }
                })
                .expect("the parent's published node is in the emitted update");

            // ── THE SHIP-GATE ASSERTION (ax-tree-7 — CLOSED P4.12.4) ─────
            // The emitted TreeUpdate must CARRY the parent/child relationship.
            // It now DOES, via the `parent_lists_child` arm: P4.12.4 push_childs
            // NodeId(child.raw()) onto the parent's translated accesskit::Node
            // from arena.get(parent).children(). The `tree_carries_hierarchy`
            // arm stays FORBIDDEN as the greening mechanism (`update.tree` is
            // KEPT None per ARCH §12.6; `seam_p4_4_ax_incremental_cost.rs`
            // asserts `tree.is_none()` and STAYS GREEN). AP#18 revert: drop the
            // push_child wiring → `parent_lists_child` false → W4 RED again.
            let tree_carries_hierarchy = update.tree.is_some();
            let parent_lists_child = parent_node.children().contains(&child_node_id);

            assert!(
                tree_carries_hierarchy || parent_lists_child,
                "{AX_TREE_7_DEFERRAL}\n\
                 ax-tree-7 SHIP-GATE: the emitted TreeUpdate must CARRY the \
                 parent/child relationship. `update.tree` is {:?} (KEPT None per \
                 ARCH §12.6 — the carrier is the parent's children list, NOT \
                 update.tree) and the parent node's children() is {:?}. P4.12.4 \
                 push_childs NodeId(child.raw()) onto the parent's translated \
                 node from arena.get(parent).children(): the parent \
                 ({parent_id:?}) now OWNS the child ({child_id:?}). If this is \
                 RED, the push_child wiring regressed (AP#18 revert: drop the \
                 push_child loop → parent.children()==[]).",
                update.tree,
                parent_node.children(),
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════
// W5 — `ax-prog-9`: ProgressBar a11y. NOW GREEN — ax-prog-9 CLOSED in
// Phase 4.12 (P4.12.5).
// ═════════════════════════════════════════════════════════════════════
//
// ax-prog-9 CLOSED — Phase 4.12 (P4.12.5). P4.12.5 added the
// `#[non_exhaustive]` `AxRole::ProgressIndicator` variant + translator arm
// (additive, non-breaking) and an UNCONDITIONAL `ProgressBar::accessibility()`
// override returning a `{role: ProgressIndicator, value, numeric}` node — so a
// mounted determinate `ProgressBar` now publishes a progress node through the
// real `Runtime::publish_ax` (AT clients announce "42%"). This was a Phase-4.9
// flag-only honest-RED v0.2 deferral until P4.12.5 shipped the role v0.1.
//
// W5 mounts a real ax-dirtied determinate `ProgressBar(0.42)`, drives the real
// `Runtime::publish_ax`, and asserts the emitted TreeUpdate carries the
// progress node — which it now DOES. This is the GREEN ship-gate; KEEP it (do
// NOT delete/`#[ignore]`). The band-aid-immune semantic proof (real
// accesskit::Node `role()==ProgressIndicator` + `numeric_value()==Some(0.42)`)
// lives in the sibling `ax_progress_round_through_translation.rs`.
//
// AP#18 revert (re-REDs): drop the `ProgressBar::accessibility()` override OR
// the translator arm → no progress node published → W5 RED again.

// SEAM-TEST-TAXONOMY: cell=ax-prog-9 × Lprogress; kind=ship-gate; mechanism=a mounted determinate ProgressBar marked ax-dirty now publishes a progress node through Runtime::publish_ax — its accessibility() returns Some(ProgressIndicator node) and AxRole::ProgressIndicator + its translator arm exist (P4.12.5, progress.rs / openapp-a11y). NOW GREEN — ax-prog-9 CLOSED in Phase 4.12 (P4.12.5). AP#18: drop the accessibility() override or the translator arm → no node published → re-RED. The band-aid-immune role+numeric proof lives in ax_progress_round_through_translation.rs.
#[test]
fn progress_bar_publishes_no_ax_node_v0_2_progressindicator_deferred() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── ax-prog-9 CLOSED — Phase 4.12 (P4.12.5) ──────────────────
            // P4.12.5 shipped `AxRole::ProgressIndicator` (+ its translator arm)
            // and an UNCONDITIONAL `ProgressBar::accessibility()` override, so a
            // mounted determinate ProgressBar now publishes a progress node and
            // AT clients announce its value. This was a Phase-4.9 flag-only
            // honest-RED v0.2 deferral until P4.12.5 landed the role v0.1.
            const AX_PROG_9_DEFERRAL: &str =
                "ax-prog-9 CLOSED in Phase 4.12 (P4.12.5): AxRole::ProgressIndicator + its \
                 translator arm + an unconditional ProgressBar::accessibility() override now \
                 publish a determinate progress node through Runtime::publish_ax (GREEN \
                 ship-gate; AP#18 revert: drop the override or the translator arm → re-RED).";

            let mut runtime = make_runtime(1);

            // A REAL determinate ProgressBar bound to a caller-owned signal at
            // 42% — a value AT clients SHOULD be able to announce.
            let pct: Signal<f32> = Signal::new(0.42);
            let bar = ProgressBar::new(pct);
            let (bar_id, _bh) = runtime.arena_mut().insert(Box::new(bar));

            // Mark it dirty: if it published anything, the publish step would
            // mint a node for it.
            runtime
                .ax_state_for_test()
                .ax_dirty_set_mut()
                .insert(bar_id);

            let update = runtime.publish_ax().into_accesskit();

            // ── v0.2 FACT (Phase 4.12 / P4.12.5 — ax-prog-9 CLOSED) ──────
            // The determinate ProgressBar NOW mints an ax_published_nodes entry:
            // P4.12.5 landed an UNCONDITIONAL `ProgressBar::accessibility()`
            // override returning Some(AxRole::ProgressIndicator node) (progress.rs).
            // RECONCILED from the v0.1 `.is_none()` baseline (the role was absent
            // pre-4.12) to `.is_some()` — this is a SETUP precondition that pinned
            // the now-obsolete v0.1 fact and would otherwise panic on the shipped
            // v0.2 reality. The load-bearing ship-gate assertion is still the
            // publish-reaches-TreeUpdate check below; the band-aid-immune proof
            // (real accesskit::Node getters) lives in the sibling
            // ax_progress_round_through_translation.rs.
            assert!(
                runtime
                    .ax_state_for_test()
                    .ax_published_nodes()
                    .contains_key(&bar_id),
                "v0.2 fact (Phase 4.12 / ax-prog-9): the determinate ProgressBar MINTS \
                 an ax_published_nodes entry — its accessibility() returns \
                 Some(ProgressIndicator node) (progress.rs). If this is None, the \
                 P4.12.5 override regressed (AP#18 revert: drop the override)."
            );

            // ── THE SHIP-GATE ASSERTION (ax-prog-9 — CLOSED P4.12.5) ─────
            // A mounted determinate ProgressBar publishes a progress node so AT
            // announces "42%". It now DOES: P4.12.5 added AxRole::ProgressIndicator
            // + its translator arm + an unconditional ProgressBar::accessibility()
            // override, so TreeUpdate.nodes carries the progress node. GREEN
            // ship-gate; KEEP it. AP#18 revert: drop the override or the
            // translator arm → no node published → RED again.
            assert!(
                !update.nodes.is_empty(),
                "{AX_PROG_9_DEFERRAL}\n\
                 ax-prog-9 SHIP-GATE: a mounted, ax-dirtied determinate \
                 ProgressBar at 42% publishes a progress node through \
                 Runtime::publish_ax so AT clients announce its value — \
                 TreeUpdate.nodes carries {} node(s). P4.12.5 shipped \
                 AxRole::ProgressIndicator + its translator arm + an \
                 unconditional ProgressBar::accessibility() override returning \
                 Some(ProgressIndicator node). If this is EMPTY, the P4.12.5 \
                 publish regressed (AP#18 revert: drop the override or the \
                 translator arm). KEEP this witness as the published-progress- \
                 node ship-gate; the band-aid-immune role+numeric proof lives in \
                 ax_progress_round_through_translation.rs.",
                update.nodes.len()
            );
        });
    });
}
