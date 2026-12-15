//! **P3.3.9b — D9×L6 focus cleanup on widget removal (PIN, not FIX).**
//!
//! Carrier: `docs/build/phase3.3/p3-3-9b-d9-l6-focus-cleanup-lifecycle.md`.
//! Impl doc: `docs/build/impl/p3-3-9b-d9-l6-focus-cleanup-on-widget-removal.md`.
//!
//! # Cell closure
//!
//! `TEST_MATRIX.md` §4 row D9 column L6 (◐ → ✓). Pre-P3.3.9b the cell
//! read: *"Focus cleanup on widget removal partial; some tests cover."*
//! The partial witness is `crates/openapp-widget/tests/focus_tab_ring.rs`
//! step 4a — but it pins only ONE removal scenario (a focusable leaf in
//! a `SharedContainer`). The genuine gap was per-widget × per-removal-
//! scenario coverage: two-sibling migration, container-hide semantics,
//! idempotent re-removal, anti-pattern stale-handle catch.
//!
//! # AP#15 diagnostic result — PIN, not FIX
//!
//! BEFORE writing any production fix, the diagnostic test
//! [`T1_diagnostic_single_focused_widget_removed_then_rebuild_clears_focus`]
//! observed current behavior on main HEAD `23088c7`. Result:
//!
//! 1. Insert focusable widget into [`WidgetArena`].
//! 2. Acquire focus via `FocusManager::focus`.
//! 3. Remove the widget via `WidgetArena::remove`.
//! 4. Call `FocusManager::rebuild_tab_ring_for_test_support`.
//! 5. Observe `FocusManager::focused() == None` AND
//!    `drain_focus_events_for_test_support()` yields exactly one
//!    `FocusLost` for the removed widget.
//!
//! **Behavior is correct.** The `rebuild_tab_ring` body
//! (`crates/openapp-widget/src/focus.rs:498-521`) walks the rebuilt
//! ring and clears `self.focused` + queues `FocusChange::Lost` when
//! the previously-focused widget is no longer present. The per-frame
//! runtime (P1.12) calls `rebuild_tab_ring` after each tree traversal
//! (ARCH §5.3:931), so stale focus survives at most one tick before
//! the structural cleanup runs.
//!
//! Therefore P3.3.9b ships **zero production code changes** — this
//! file is the per-scenario regression-catch pin. AP#15 BINDING per
//! Class E #24 fix1 precedent: the documentation form of the focus-
//! cleanup contract.
//!
//! # Sibling cards
//!
//! - **P3.3.9a (D9×L3)** — widget-arena removal cleanup audit at the
//!   sidecar bookkeeping layer (slotmap slot + reverse-map +
//!   `pseudo_state_bits` + `last_layout_frame` + `parent_of`). Layered
//!   above that, P3.3.9b's L6 layer (events / dispatch) pins the
//!   `FocusManager` consequence.
//! - **P3.3.9c (D9×L8)** — `FormDialog` reset on Apply (a different
//!   state-lifecycle axis at the application binary layer).
//!
//! Each cell closes a disjoint sub-axis of D9 per the parent umbrella
//! Sub-deliverable C cell-overlap discipline.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::{EventResult, UiEvent};
use openapp_widget::{
    EventCtx, FocusManager, PaintCtx, Renderable, Widget, WidgetArena, WidgetHandle,
};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the `openapp-signals` runtime (reactive-focus
// CARD-2, D7 audit item 2).
//
// `FocusManager::new()` now constructs a `Signal` (the focus signal), so it
// touches the main-thread-pinned signals runtime. Its `OnceLock<ThreadId>`
// affinity sentinel tolerates exactly ONE thread per test binary, but
// `cargo test` spawns a fresh OS thread per `#[test]`; without serialization
// the 2nd…5th tests race for the "first signal-runtime touch" thread
// ownership and panic at `assert_main_thread` (task_7cb0d392). This integration
// binary cannot reach the crate-private `tests_support::on_main`, so it carries
// its OWN inline serializer — the canonical singleton-worker pattern reproduced
// verbatim from `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`.
// HARNESS-thread detail ONLY — the assertions are unchanged.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any
/// panic (assert failure) back to the calling test thread so failures surface
/// normally.
use openapp_test_worker::on_main;

// ─── Test fixtures ─────────────────────────────────────────────────────

/// Focusable leaf — mirrors `focus_tab_ring.rs`'s `TestFocusable`.
///
/// Returns `is_focusable() == true` so the tab-ring rebuild picks it
/// up. No children. Renders nothing meaningful — the test exercises
/// the focus path only.
struct FocusableLeaf;

impl Renderable for FocusableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FocusableLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

/// Shared children store (Rc/RefCell) used by `MutableContainer`.
type ChildrenStore = Rc<RefCell<Vec<WidgetId>>>;

/// Visibility-aware container — `MutableContainer` reports its children
/// only when `visible == true`. Mirrors the `Sidebar` visibility-toggle
/// shape (P3.3.9a state-machine transitions for Sidebar) at the
/// FocusManager layer: when a container hides, its children are no
/// longer reachable by the DFS tab-ring rebuild → focused child loses
/// focus structurally.
///
/// `Widget::is_focusable()` defaults to `false` — the container
/// itself is not in the tab ring; the rebuild walk descends into
/// reported children only.
struct MutableContainer {
    children: ChildrenStore,
    visible: Rc<RefCell<bool>>,
}

impl Renderable for MutableContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for MutableContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if *self.visible.borrow() {
            out.extend(self.children.borrow().iter().copied());
        }
    }
}

/// Spawn a focusable leaf into `arena` and append its id to `store`.
fn spawn_focusable(arena: &mut WidgetArena, store: &ChildrenStore) -> WidgetId {
    let (id, _h) = arena.insert(Box::new(FocusableLeaf));
    store.borrow_mut().push(id);
    id
}

// ─── T1: single focused widget removed → focused() == None ─────────────

/// SEAM-TEST-TAXONOMY: cell=D9×L6; kind=ship-gate; mechanism=arena-remove-then-focus-state-assert
///
/// Diagnostic + pin: a single focusable widget is focused, then removed
/// from the arena. After `rebuild_tab_ring`, `focused()` is `None` and
/// exactly one `FocusLost` event is queued for the removed widget.
///
/// This is the **AP#15 diagnostic witness** referenced in the impl doc:
/// the test name encodes "the diagnostic that decided pin-not-fix".
///
/// **Ship-gate rationale (P3.7.E3 Matrix-4 L6 promotion).** This
/// invariant is release-blocking: a regression that leaves a focused
/// `WidgetId` referencing a removed arena slot silently dangles user
/// input — every subsequent keyboard event routes into a void or to a
/// stale widget. The failure mode is invisible at compile time and at
/// the per-widget unit-test level; only this cross-cutting lifecycle
/// pin catches it. AP#18 load-bearing audit: reverting the arena's
/// `remove`-then-`rebuild_tab_ring_for_test_support` path (e.g.,
/// retaining the stale `focused` slot) flips this test RED.
#[test]
fn t1_diagnostic_single_focused_widget_removed_then_rebuild_clears_focus() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let children: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
        let (root, _root_handle) = arena.insert(Box::new(MutableContainer {
            children: Rc::clone(&children),
            visible: Rc::new(RefCell::new(true)),
        }));

        let leaf = spawn_focusable(&mut arena, &children);

        let mut fm = FocusManager::new();
        fm.rebuild_tab_ring_for_test_support(&arena, root);
        fm.focus(WidgetHandle::<dyn Widget>::from_id(leaf));
        assert_eq!(
            fm.focused().map(|h| h.id()),
            Some(leaf),
            "pre-removal: focus is on the leaf"
        );
        let _ = fm.drain_focus_events_for_test_support();

        // The lifecycle witness: remove the focused widget.
        let removed = arena.remove(leaf);
        assert!(removed.is_some(), "leaf was present pre-removal");
        children.borrow_mut().retain(|id| *id != leaf);

        fm.rebuild_tab_ring_for_test_support(&arena, root);

        // CONTRACT: focused() must be None — focus is released when the
        // owning widget vanishes from the arena.
        assert!(
            fm.focused().is_none(),
            "post-removal: FocusManager.focused() is None (no stale WidgetId)"
        );

        // CONTRACT: exactly one FocusLost queued for the removed widget.
        let events = fm.drain_focus_events_for_test_support();
        assert_eq!(events.len(), 1, "exactly one focus event queued");
        assert!(
            matches!(events[0].1, UiEvent::FocusLost),
            "the queued event is FocusLost"
        );
        assert_eq!(
            events[0].0.id(),
            leaf,
            "FocusLost targets the removed widget's id"
        );
    });
}

// ─── T2: two siblings, focus A then remove A → migrates to None ────────

/// SEAM-TEST-TAXONOMY: cell=D9×L6; kind=mechanism-witness; mechanism=arena-remove-then-focus-state-assert
///
/// Two-sibling container; focus child A; remove A. Pin which disposition
/// the framework chose: **focus does NOT auto-transfer to sibling B**;
/// it clears to `None`. Rationale per `focus.rs` rustdoc lines 33-37:
/// "removing a focused widget emits FocusLost; focused() returns None;
/// programmatic focus(stale_handle) is a no-op." Auto-transfer would be
/// a policy choice (next-sibling, prev-sibling, parent) — the framework
/// chose "clear" as the safest default; user code can call
/// `focus_next()` explicitly to advance into the surviving ring.
///
/// This test pins the disposition so a future refactor that quietly
/// changes the policy to auto-transfer fails RED and forces explicit
/// re-discussion.
#[test]
fn t2_two_sibling_container_focus_a_then_remove_a_clears_focus_to_none() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let children: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
        let (root, _root_handle) = arena.insert(Box::new(MutableContainer {
            children: Rc::clone(&children),
            visible: Rc::new(RefCell::new(true)),
        }));

        let a = spawn_focusable(&mut arena, &children);
        let b = spawn_focusable(&mut arena, &children);

        let mut fm = FocusManager::new();
        fm.rebuild_tab_ring_for_test_support(&arena, root);
        fm.focus(WidgetHandle::<dyn Widget>::from_id(a));
        let _ = fm.drain_focus_events_for_test_support();

        // Remove sibling A while it's focused; sibling B remains.
        arena.remove(a);
        children.borrow_mut().retain(|id| *id != a);

        fm.rebuild_tab_ring_for_test_support(&arena, root);

        // CONTRACT (the framework's disposition): focus clears to None.
        // NOT auto-transferred to B. The surviving ring contains exactly B;
        // `focus_next()` from None advances to ring[0] = B (counter-witness
        // proves the ring is intact).
        assert!(
            fm.focused().is_none(),
            "post-removal: focus clears to None (no auto-transfer to sibling)"
        );

        // Drain the FocusLost(a) emitted by the rebuild.
        let events = fm.drain_focus_events_for_test_support();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0.id(), a, "FocusLost targets the removed sibling");

        // Counter-witness: focus_next from None advances to ring[0] = b.
        fm.focus_next();
        assert_eq!(
            fm.focused().map(|h| h.id()),
            Some(b),
            "surviving sibling B is in the ring; focus_next reaches it"
        );
    });
}

// ─── T3: container-hide → focused descendant loses focus ───────────────

/// SEAM-TEST-TAXONOMY: cell=D9×L6; kind=mechanism-witness; mechanism=arena-remove-then-focus-state-assert
///
/// Focused child inside a `MutableContainer` whose visibility flips off.
/// When the container reports zero children, the DFS-based tab-ring
/// rebuild does not reach the child → focused widget is no longer in
/// the ring → focus clears + `FocusLost` queues. Models the `Sidebar`
/// visibility-toggle shape at the FocusManager layer.
///
/// Pinned disposition: container-hide is observationally equivalent
/// (at the focus layer) to arena-remove for the descendants. The
/// underlying mechanism differs (slot still alive in the arena vs slot
/// dropped) but the FocusManager rebuild observes the same "child no
/// longer reachable from root" condition and clears focus identically.
#[test]
fn t3_focused_child_in_hidden_container_loses_focus_on_rebuild() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let children: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
        let visible = Rc::new(RefCell::new(true));
        let (root, _root_handle) = arena.insert(Box::new(MutableContainer {
            children: Rc::clone(&children),
            visible: Rc::clone(&visible),
        }));

        let child = spawn_focusable(&mut arena, &children);

        let mut fm = FocusManager::new();
        fm.rebuild_tab_ring_for_test_support(&arena, root);
        fm.focus(WidgetHandle::<dyn Widget>::from_id(child));
        let _ = fm.drain_focus_events_for_test_support();
        assert_eq!(fm.focused().map(|h| h.id()), Some(child));

        // The container hides — child remains alive in the arena but is
        // no longer reachable via the DFS traversal from root.
        *visible.borrow_mut() = false;
        fm.rebuild_tab_ring_for_test_support(&arena, root);

        // CONTRACT: focus clears (same disposition as arena-remove path).
        assert!(
            fm.focused().is_none(),
            "container hide → focused descendant loses focus"
        );
        let events = fm.drain_focus_events_for_test_support();
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0].1, UiEvent::FocusLost));
        assert_eq!(events[0].0.id(), child);

        // Counter-witness: re-showing the container restores the child to
        // the ring (the child is still alive in the arena). Focus does
        // NOT auto-restore — user must re-focus explicitly per Q37.
        *visible.borrow_mut() = true;
        fm.rebuild_tab_ring_for_test_support(&arena, root);
        assert!(
            fm.focused().is_none(),
            "re-showing the container does NOT auto-restore focus (Q37)"
        );
        fm.focus_next();
        assert_eq!(
            fm.focused().map(|h| h.id()),
            Some(child),
            "child is back in the ring; focus_next reaches it"
        );
    });
}

// ─── T4: idempotent re-removal does not panic; focus state stable ──────

/// SEAM-TEST-TAXONOMY: cell=D9×L6; kind=mechanism-witness; mechanism=arena-remove-then-focus-state-assert
///
/// Removing a widget twice does not panic; FocusManager state stays
/// correct across the second (no-op) removal. The first `arena.remove`
/// returns `Some(_)`; the second returns `None` (slotmap generations
/// plus `id_to_slot.remove` reverse-map). FocusManager's
/// `rebuild_tab_ring` is also idempotent — calling it twice in a row
/// with no intervening state change emits no extra events.
///
/// Pins the lifecycle robustness that protects against double-drop bugs
/// in dialog teardown code (the parent dialog drops before the child's
/// unmount handler runs → child re-removes itself defensively).
#[test]
fn t4_idempotent_re_removal_does_not_panic_and_keeps_focus_state_correct() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let children: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
        let (root, _root_handle) = arena.insert(Box::new(MutableContainer {
            children: Rc::clone(&children),
            visible: Rc::new(RefCell::new(true)),
        }));

        let leaf = spawn_focusable(&mut arena, &children);

        let mut fm = FocusManager::new();
        fm.rebuild_tab_ring_for_test_support(&arena, root);
        fm.focus(WidgetHandle::<dyn Widget>::from_id(leaf));
        let _ = fm.drain_focus_events_for_test_support();

        // First removal — returns Some(_), focus clears on rebuild.
        let first = arena.remove(leaf);
        assert!(first.is_some(), "first remove returns Some(_)");
        children.borrow_mut().retain(|id| *id != leaf);
        fm.rebuild_tab_ring_for_test_support(&arena, root);
        assert!(fm.focused().is_none(), "focus clears after first removal");
        let events_after_first = fm.drain_focus_events_for_test_support();
        assert_eq!(
            events_after_first.len(),
            1,
            "first removal queues one FocusLost"
        );

        // Second removal — must NOT panic. Returns None (idempotent).
        let second = arena.remove(leaf);
        assert!(
            second.is_none(),
            "second remove returns None (slotmap key already gone)"
        );

        // Idempotent rebuild — focus state unchanged, no spurious events.
        fm.rebuild_tab_ring_for_test_support(&arena, root);
        assert!(
            fm.focused().is_none(),
            "focus state stays None after idempotent re-removal"
        );
        let events_after_second = fm.drain_focus_events_for_test_support();
        assert!(
            events_after_second.is_empty(),
            "no spurious focus events from a no-op re-removal"
        );
    });
}

// ─── T5: anti-pattern pin — stale-WidgetId-in-focus-after-remove ──────

/// SEAM-TEST-TAXONOMY: cell=D9×L6; kind=mechanism-witness; mechanism=arena-remove-then-focus-state-assert
///
/// **Anti-pattern pin.** Constructs the structurally-forbidden shape:
/// programmatic `focus(stale_handle)` against a `WidgetId` whose arena
/// slot has been removed. The freshness invariant: after the next
/// `rebuild_tab_ring`, `focused()` does NOT return the stale id. This
/// is the dual of `focus_tab_ring.rs` step 4c — the same invariant
/// expressed as a per-removal-scenario pin.
///
/// The runtime's normal frame loop is "dispatch events, then rebuild
/// tab ring" — so a stale focus from `focus(stale)` survives at most
/// the in-flight dispatch tick before the next rebuild corrects it.
/// User code that observes `focused()` between `focus()` and the
/// runtime's next rebuild MAY see the stale id — that's intentional
/// per the rustdoc lines 356-362: "the next `rebuild_tab_ring` call
/// will clear the focus and queue UiEvent::FocusLost automatically."
///
/// The structural invariant: **freshness on the rebuild boundary**.
#[test]
fn t5_anti_pattern_stale_widget_id_in_focus_after_remove_is_structurally_forbidden() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let children: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
        let (root, _root_handle) = arena.insert(Box::new(MutableContainer {
            children: Rc::clone(&children),
            visible: Rc::new(RefCell::new(true)),
        }));

        let leaf = spawn_focusable(&mut arena, &children);

        let mut fm = FocusManager::new();
        fm.rebuild_tab_ring_for_test_support(&arena, root);

        // Remove the leaf BEFORE focusing — set up the stale-handle scenario.
        arena.remove(leaf);
        children.borrow_mut().retain(|id| *id != leaf);

        // Save the stale handle from before removal — this is the
        // anti-pattern shape: user code holds a `WidgetHandle` whose
        // `WidgetId` is no longer live.
        let stale: WidgetHandle<dyn Widget> = WidgetHandle::from_id(leaf);

        // Programmatic focus on the stale handle. Per the rustdoc, this
        // queues a Gained event (the focus() method does not inspect the
        // arena; it trusts the caller). The runtime would dispatch +
        // rebuild — we simulate that here.
        fm.focus(stale);
        let queued = fm.drain_focus_events_for_test_support();
        assert_eq!(queued.len(), 1, "focus(stale) queues one event");
        assert!(
            matches!(queued[0].1, UiEvent::FocusGained),
            "focus(stale) queues a Gained event (runtime's job to detect staleness)"
        );

        // Now the rebuild — the freshness invariant fires here.
        fm.rebuild_tab_ring_for_test_support(&arena, root);

        // CONTRACT (the freshness invariant): focused() does NOT return
        // the stale id. The rebuild observed that the stale id is not in
        // the ring and cleared focus + queued FocusLost.
        assert!(
            fm.focused().is_none(),
            "freshness invariant: focused() does not return a stale WidgetId after rebuild"
        );
        let corrected = fm.drain_focus_events_for_test_support();
        assert_eq!(corrected.len(), 1, "rebuild queues one corrective event");
        assert!(
            matches!(corrected[0].1, UiEvent::FocusLost),
            "the corrective event is FocusLost"
        );
        assert_eq!(
            corrected[0].0.id(),
            leaf,
            "FocusLost targets the stale id (so dispatch can reach handlers)"
        );

        // Structural counter-witness: focused() is genuinely None — not
        // "Some(handle) whose id happens to match a non-existent slot."
        assert!(
            arena.get(leaf).is_none(),
            "double-check: the stale id has no arena slot"
        );
        assert!(
            fm.focused().is_none(),
            "and FocusManager agrees: focused() is None (not Some(stale))"
        );
    });
}
