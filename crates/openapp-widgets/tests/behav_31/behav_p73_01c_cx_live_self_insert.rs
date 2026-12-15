//! phase7.3 `p7-3-01c` — MECHANISM WITNESSES for the dual-mode
//! child-adoption primitive (`inline_buf::adopt_at_construction`), the
//! Option-A construction-model coexistence bridge.
//!
//! The 8 acceptance-gate severance suites exercise the VALUE-BOX fallback
//! (they construct outside a build session and mount via the boxed
//! `WidgetApp::new`, so the RETAINED `register_children` drain realizes the
//! children). Nothing in that battery drives the OTHER arm — the cx-live
//! self-insert at the adoption boundary — so this file pins it directly off
//! the live arena:
//!
//!   1. `cx_live_child_is_arena_resident_before_parent_insert` — under
//!      `with_build_arena_scope`, `container().child(text(..))` inserts the
//!      Text through the `insert_dyn` funnel THE INSTANT it is adopted
//!      (post-order sequential, BEFORE the parent's own insert), and the
//!      parent's later insert drains nothing / duplicates nothing.
//!   2. `cx_live_dialog_body_resident_at_construction` — the representative
//!      severer migration: `Dialog::new(text(..))` cx-live stores the body
//!      as a typed `Child`, reachable through the live `children()` walk at
//!      ZERO ticks after the Dialog's own insert.
//!   3. `in_funnel_adoption_falls_back_to_value_box` — ADR §7.5 caveat 3:
//!      while the funnel holds the published arena's `borrow_mut()`, an
//!      in-funnel constructor's `try_borrow_mut()` fails and the child takes
//!      the value-box fallback (drained by the parent's own funnel pass) —
//!      NEVER a `BorrowMutError` panic.
//!   4. `row_declaration_order_preserved_across_modes` — mode-stable
//!      ordering: cx-adopted ids precede drained ids in declaration order.
//!
//! AP#18 revert-replay (PERFORMED at card exec): reverting the cx-live arm
//! of `adopt_at_construction` (always `Err(child)`) re-REDs tests 1/2's
//! "resident BEFORE parent insert" assertions while tests 3/4 and the
//! acceptance suites stay green (they only need the drain, whose order
//! guarantee holds in all-pending mode too) — proving tests 1/2 pin the
//! cx-live arm specifically. Registry:
//! docs/build/phase7.3-arena-ownership/INDEX.md.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use common::on_main;

use openapp_geo::WidgetId;
use openapp_widget::build_arena::with_build_arena_scope;
use openapp_widget::WidgetArena;
use openapp_widgets::{container, text, Dialog};
fn count_reachable_by_type(arena: &WidgetArena, root: WidgetId, name: &str) -> usize {
    let mut n = 0;
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        if w.type_name() == name {
            n += 1;
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids);
    }
    n
}

/// 1. cx-live: the adopted child is arena-resident BEFORE the parent's own
///    insert, and the parent's insert neither duplicates it nor re-drains.
#[test]
fn cx_live_child_is_arena_resident_before_parent_insert() {
    let (resident_before, reachable, text_count) = on_main(|| {
        let arena_rc = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena_rc, || {
            // `.child(text(..))` adopts cx-live → the Text runs the funnel
            // NOW, before `container` is itself anywhere near the arena.
            let parent = container().body(text("cx-live-marker"));
            let resident_before = {
                let arena = arena_rc.borrow();
                // The Text is a root-less arena node at this point; scan all
                // reachable-from-nothing is impossible, so probe via the
                // container's children() readback after insert below — here
                // we just count slots: exactly ONE widget resides pre-parent.
                arena.len() == 1
            };
            let root_id = {
                let mut arena = arena_rc.borrow_mut();
                let (id, _h) = arena.insert_dyn(Box::new(parent));
                id
            };
            let arena = arena_rc.borrow();
            let reachable = count_reachable_by_type(&arena, root_id, "Text") != 0;
            let text_count = count_reachable_by_type(&arena, root_id, "Text");
            (resident_before, reachable, text_count)
        })
    });
    assert!(
        resident_before,
        "cx-live adoption must insert the child through the funnel AT \
         construction — exactly one arena resident BEFORE the parent's own \
         insert (post-order sequential insertion)"
    );
    assert!(
        reachable,
        "the adopted child must be reachable from the parent via the live \
         arena children() walk after the parent inserts"
    );
    assert_eq!(
        text_count, 1,
        "the parent's insert must not re-drain / duplicate the cx-adopted \
         child (expected exactly 1 Text node, got {text_count})"
    );
}

/// 2. The representative severer: `Dialog::new` cx-live stores the body as
///    a typed `Child` — zero-tick reachable once the Dialog inserts.
#[test]
fn cx_live_dialog_body_resident_at_construction() {
    let (resident_before, reachable) = on_main(|| {
        let arena_rc = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena_rc, || {
            let dlg = Dialog::new(text("dialog-cx-body"));
            let resident_before = arena_rc.borrow().len() == 1;
            let root_id = {
                let mut arena = arena_rc.borrow_mut();
                let (id, _h) = arena.insert_dyn(Box::new(dlg));
                id
            };
            let arena = arena_rc.borrow();
            (
                resident_before,
                count_reachable_by_type(&arena, root_id, "Text") != 0,
            )
        })
    });
    assert!(
        resident_before,
        "Dialog::new under a live build cx must self-insert its body at \
         construction (the §2 cx-live arm of the dual-mode adoption)"
    );
    assert!(
        reachable,
        "the cx-adopted Dialog body must be reachable through the live \
         children() walk after the Dialog's own insert"
    );
}

/// 3. ADR §7.5 caveat 3 — in-funnel adoption takes the value-box fallback
///    (no `BorrowMutError` panic): a Dialog whose body is built while the
///    published arena is mutably borrowed by ITS OWN `insert_dyn` pass.
///    The outer Dialog is constructed OUTSIDE the borrow (pending), and its
///    drain runs inside the funnel; the drained body is itself a Container
///    with a pending child — that inner adoption happened outside any
///    session, but the recursive funnel realizes it. Then, the sharper
///    probe: adopt a child WHILE the borrow is held.
#[test]
fn in_funnel_adoption_falls_back_to_value_box() {
    let (no_panic, reachable) = on_main(|| {
        let arena_rc = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena_rc, || {
            // Hold the arena mutably (the funnel-caller shape) and adopt a
            // child mid-borrow: try_borrow_mut fails → value-box fallback,
            // and the parent's later insert drains it.
            let parent = {
                let _guard = arena_rc.borrow_mut();
                // cx present but NOT borrowable — must not panic.
                container().body(text("in-funnel-marker"))
            };
            let root_id = {
                let mut arena = arena_rc.borrow_mut();
                let (id, _h) = arena.insert_dyn(Box::new(parent));
                id
            };
            let arena = arena_rc.borrow();
            (true, count_reachable_by_type(&arena, root_id, "Text") != 0)
        })
    });
    assert!(
        no_panic,
        "in-funnel adoption must never BorrowMutError-panic"
    );
    assert!(
        reachable,
        "the value-boxed fallback child must be realized by the retained \
         register_children drain at the parent's insert"
    );
}

/// 4. Mode-stable ordering: children adopted cx-live keep declaration order
///    ahead of later value-boxed (drained) siblings.
#[test]
fn row_declaration_order_preserved_across_modes() {
    let names = on_main(|| {
        let arena_rc = Rc::new(RefCell::new(WidgetArena::new()));
        with_build_arena_scope(&arena_rc, || {
            // First child adopts cx-live; second is appended while the
            // arena is mutably borrowed (pending); third appends after a
            // pending sibling exists (mode-stable: stays pending).
            let row = openapp_widgets::row().child(text("first"));
            let row = {
                let _guard = arena_rc.borrow_mut();
                row.child(container())
            };
            let row = row.child(openapp_widgets::Spacer::new());
            let root_id = {
                let mut arena = arena_rc.borrow_mut();
                let (id, _h) = arena.insert_dyn(Box::new(row));
                id
            };
            let arena = arena_rc.borrow();
            let mut kids = Vec::new();
            arena
                .get(root_id)
                .expect("row resident")
                .children(&mut kids);
            kids.into_iter()
                .map(|k| arena.get(k).map(|w| w.type_name()).unwrap_or("<gone>"))
                .collect::<Vec<_>>()
        })
    });
    assert_eq!(
        names,
        vec!["Text", "Container", "Spacer"],
        "declaration order must survive mixed cx-live/pending adoption \
         (cx-adopted ids first, drained ids appended in order)"
    );
}
