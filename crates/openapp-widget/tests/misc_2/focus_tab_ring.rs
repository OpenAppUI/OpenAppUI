//! Integration test for [PLAN §8.2 widget #6](../../../docs/PLAN.md):
//! 5 focusable widgets in declaration order; Tab cycles forward,
//! Shift+Tab cycles backward, programmatic `focus()` jumps directly,
//! and removing the focused widget clears focus + emits `FocusLost`.
//!
//! # Slotmap generational keys (Q37 binding)
//!
//! PLAN §8.2 widget #6's "focus persists across removed-then-restored
//! widgets only when same `WidgetId` is reused" clause is unreachable —
//! `slotmap`'s generational keys ensure a removed `WidgetId` is never
//! reused. This test asserts the Q37-reduced contract:
//!
//! 1. Tab cycles through 5 focusable widgets in declaration order.
//! 2. Shift+Tab cycles in reverse order.
//! 3. Programmatic `focus()` jumps directly to a specific widget.
//! 4. Removing the focused widget from the arena emits `FocusLost`,
//!    clears the focus, and a re-spawned widget gets a new `WidgetId`
//!    (focus does NOT auto-restore).

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::{EventResult, UiEvent};
use openapp_widget::{
    EventCtx, FocusManager, PaintCtx, Renderable, Widget, WidgetArena, WidgetHandle,
};

// ───────────────────────────────────────────────────────────────────────────
// task_7cb0d392 main-thread serializer. Post the reactive-focus single-source
// change, `FocusManager::new()` constructs `focused: Signal<Option<WidgetId>>`,
// so this test now touches the main-thread-pinned openapp-signals runtime. A
// single-test binary owns the runtime thread today, but this guards against a
// future second test racing for "first signal-runtime touch" ownership. This
// integration binary cannot reach the crate-private `tests_support::on_main`,
// so it carries its OWN inline serializer — the canonical singleton-worker
// pattern reproduced verbatim from the sibling
// `seam_d9_l6_focus_cleanup_on_widget_removal.rs`. HARNESS-thread detail ONLY —
// the assertions are unchanged.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any
/// panic (assert failure) back to the calling test thread so failures surface
/// normally.
use openapp_test_worker::on_main;

/// Test focusable leaf widget.
///
/// Returns `true` from [`Widget::is_focusable`] so the tab-ring
/// rebuild picks it up. No children. Renders nothing meaningful (paint
/// and layout are stubbed) — the test exercises the focus path only.
struct TestFocusable;

impl Renderable for TestFocusable {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TestFocusable {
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

/// Shared children-list backing store for the test container.
///
/// Decoupled from the container itself so the test can mutate the child
/// list after `arena.insert` (which boxes the container into the arena
/// and erases the concrete type — `WidgetArena::get` returns
/// `&dyn Widget` and offers no downcast). The production runtime
/// registers children at construction time inside the signal scope
/// (P1.12 territory; Q39 cross-card seam); this test fixture sidesteps
/// that machinery with a `Rc<RefCell<Vec<WidgetId>>>`.
type ChildrenStore = Rc<RefCell<Vec<WidgetId>>>;

/// Container backed by a shared `Rc<RefCell<Vec<WidgetId>>>` so the
/// test can push new children after the container is in the arena.
///
/// `Widget::is_focusable` defaults to `false` — the rebuild walk
/// skips this widget itself but descends into its focusable children
/// (Implementation guidance §1 pitfall guard).
struct SharedContainer {
    children: ChildrenStore,
}

impl Renderable for SharedContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SharedContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
}

/// Spawn a focusable leaf and append its id to `store`.
fn spawn(arena: &mut WidgetArena, store: &ChildrenStore) -> WidgetId {
    let (id, _h) = arena.insert(Box::new(TestFocusable));
    store.borrow_mut().push(id);
    id
}

/// 5 focusable test-widget fixtures form a tab-ring; Tab cycles forward,
/// Shift+Tab cycles backward, programmatic focus jumps, and focus is
/// lost when the focused widget's slotmap key is removed.
///
/// **Slotmap's generational keys are not reused** — the persistence
/// claim of PLAN §8.2 #6 reduces to "if the slotmap key is gone, focus
/// is lost and FocusLost emits."
///
/// This test fulfills card P1.6 AC #5.
#[test]
fn tab_ring_cycles_forward_and_backward_and_handles_removal() {
    on_main(tab_ring_body);
}

/// Body of [`tab_ring_cycles_forward_and_backward_and_handles_removal`], run on
/// the singleton signals-runtime worker thread (see the serializer above).
/// Assertions are byte-identical to the pre-reactive-focus version.
fn tab_ring_body() {
    let mut arena = WidgetArena::new();
    let children: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
    let (root, _root_handle) = arena.insert(Box::new(SharedContainer {
        children: Rc::clone(&children),
    }));

    let f1 = spawn(&mut arena, &children);
    let f2 = spawn(&mut arena, &children);
    let f3 = spawn(&mut arena, &children);
    let f4 = spawn(&mut arena, &children);
    let f5 = spawn(&mut arena, &children);

    let mut fm = FocusManager::new();
    fm.rebuild_tab_ring_for_test_support(&arena, root);

    // No focus yet (fresh manager).
    assert!(
        fm.focused().is_none(),
        "fresh FocusManager has no focused widget"
    );

    // === 1. Tab cycles forward through 5 widgets in declaration order. ===
    fm.focus_next();
    assert_eq!(
        fm.focused().map(|h| h.id()),
        Some(f1),
        "Tab from None → ring[0] = f1"
    );

    for expected in [f2, f3, f4, f5, f1] {
        fm.focus_next();
        assert_eq!(
            fm.focused().map(|h| h.id()),
            Some(expected),
            "Tab cycles forward to next ring entry; expected {expected:?}"
        );
    }
    // After the loop, focus is back on f1 (one full cycle: f1→f2→…→f5→f1).
    assert_eq!(fm.focused().map(|h| h.id()), Some(f1));

    // === 2. Shift+Tab cycles backward through 5 widgets in reverse. ===
    for expected in [f5, f4, f3, f2, f1] {
        fm.focus_prev();
        assert_eq!(
            fm.focused().map(|h| h.id()),
            Some(expected),
            "Shift+Tab cycles backward; expected {expected:?}"
        );
    }
    // After this loop, focus is back on f1.
    assert_eq!(fm.focused().map(|h| h.id()), Some(f1));

    // Drain everything queued so far so the next assertions start fresh.
    let _ = fm.drain_focus_events_for_test_support();

    // === 3. Programmatic focus jumps directly to f3. ===
    fm.focus(WidgetHandle::<dyn Widget>::from_id(f3));
    assert_eq!(
        fm.focused().map(|h| h.id()),
        Some(f3),
        "programmatic focus(f3) jumps directly"
    );

    let events = fm.drain_focus_events_for_test_support();
    assert_eq!(events.len(), 2, "focus jump emits one Lost + one Gained");
    assert!(
        matches!(events[0].1, UiEvent::FocusLost),
        "outgoing widget receives FocusLost first (FIFO)"
    );
    assert_eq!(
        events[0].0.id(),
        f1,
        "FocusLost targets the prior focus (f1)"
    );
    assert!(
        matches!(events[1].1, UiEvent::FocusGained),
        "incoming widget receives FocusGained second"
    );
    assert_eq!(events[1].0.id(), f3, "FocusGained targets f3");

    // === 4a. Remove f3 from the arena. Focus is lost on next rebuild. ===
    let removed = arena.remove(f3);
    assert!(removed.is_some(), "f3 was present and was removed");
    // Also remove from the shared children list so the rebuilt ring
    // matches the production "tree no longer contains f3" state.
    children.borrow_mut().retain(|id| *id != f3);

    fm.rebuild_tab_ring_for_test_support(&arena, root);
    assert!(
        fm.focused().is_none(),
        "removing the focused widget clears focus on next rebuild"
    );
    let events = fm.drain_focus_events_for_test_support();
    assert_eq!(
        events.len(),
        1,
        "removal emits exactly one FocusLost for the gone widget"
    );
    assert!(
        matches!(events[0].1, UiEvent::FocusLost),
        "removed-focused widget emits FocusLost"
    );
    assert_eq!(
        events[0].0.id(),
        f3,
        "FocusLost targets the removed widget's old id (f3)"
    );

    // === 4b. Re-spawning a focusable in the "same logical position"
    //         gets a new WidgetId (slotmap generational key). Focus
    //         does NOT auto-restore (Q37 reduction). ===
    let f3_new = spawn(&mut arena, &children);
    assert_ne!(
        f3_new, f3,
        "slotmap generations are not reused: new spawn gets a fresh WidgetId"
    );
    fm.rebuild_tab_ring_for_test_support(&arena, root);
    assert!(
        fm.focused().is_none(),
        "re-spawned widget has new WidgetId; focus does not auto-restore"
    );
    // No new events from a clean rebuild (no focus change happened).
    assert!(
        fm.drain_focus_events_for_test_support().is_empty(),
        "rebuild without focus change emits no events"
    );

    // === 4c. Programmatic focus on a stale handle (f3, post-removal)
    //         queues events but the next rebuild corrects: focus clears
    //         because f3 is no longer in the ring. This is the Q37
    //         "programmatic focus(stale_id) returns an error / no-op"
    //         contract — the no-op part is "the next rebuild clears
    //         the bogus focus." ===
    let stale = WidgetHandle::<dyn Widget>::from_id(f3);
    fm.focus(stale);
    let events = fm.drain_focus_events_for_test_support();
    assert_eq!(events.len(), 1);
    assert!(
        matches!(events[0].1, UiEvent::FocusGained),
        "focus(stale) still queues Gained — runtime would dispatch + rebuild"
    );
    fm.rebuild_tab_ring_for_test_support(&arena, root);
    assert!(
        fm.focused().is_none(),
        "rebuild clears focus on stale handle (Q37 reduction)"
    );
    let events = fm.drain_focus_events_for_test_support();
    assert_eq!(events.len(), 1);
    assert!(
        matches!(events[0].1, UiEvent::FocusLost),
        "rebuild emits FocusLost when the previously-focused stale handle is gone"
    );
}
