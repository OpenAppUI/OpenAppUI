use super::composite_child_readiness::{Counts, Probe};
use openapp_widget::build_arena::{current_build_arena, with_build_arena_scope, Child};
use openapp_widget::{ChildList, ChildSlot, Widget, WidgetArena};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};
fn arena() -> Rc<RefCell<WidgetArena>> {
    Rc::new(RefCell::new(WidgetArena::new()))
}
fn probe() -> (Probe, Rc<Counts>) {
    let c = Rc::new(Counts::default());
    (Probe(c.clone()), c)
}

#[test]
fn default_slot_is_empty() {
    let slot: ChildSlot = ChildSlot::default();
    assert!(slot.is_empty());
    assert!(slot.id().is_none());
    assert!(slot.pending().is_none());
}
#[test]
fn pending_slot_owns_value_until_cleared() {
    on_main(|| {
        let (p, c) = probe();
        let mut slot = ChildSlot::deferred(p);
        assert!(slot.pending().is_some());
        slot.clear();
        assert!(slot.is_empty());
        assert_eq!(c.drops.get(), 1);
    });
}
#[test]
fn typed_pending_slot_realizes_once() {
    on_main(|| {
        let (p, c) = probe();
        let mut slot = ChildSlot::deferred(p);
        let mut a = WidgetArena::new();
        let id = slot.realize(&mut a);
        assert_eq!(slot.realize(&mut a), id);
        assert!(slot.pending().is_none());
        assert_eq!(c.registrations.get(), 1);
    });
}
#[test]
fn live_typed_adoption_registers_immediately() {
    on_main(|| {
        let a = arena();
        let (p, c) = probe();
        let slot = with_build_arena_scope(&a, || ChildSlot::adopt(p));
        assert_eq!(slot.id(), c.id.read_only().peek());
        assert_eq!(c.registrations.get(), 1);
    });
}
#[test]
fn erased_adoption_reaches_concrete_hooks() {
    on_main(|| {
        let a = arena();
        let (p, c) = probe();
        let slot = with_build_arena_scope(&a, || ChildSlot::new(p));
        assert_eq!(slot.id(), c.id.read_only().peek());
        assert_eq!(c.registrations.get(), 1);
    });
}
#[test]
fn boxed_pending_slot_does_not_double_box() {
    on_main(|| {
        let a = arena();
        let (p, c) = probe();
        let mut slot = with_build_arena_scope(&a, || {
            let _held = a.borrow_mut();
            ChildSlot::new(p.into_boxed_widget())
        });
        slot.realize(&mut a.borrow_mut());
        assert_eq!(slot.id(), c.id.read_only().peek());
        assert_eq!(c.registrations.get(), 1);
    });
}
#[test]
fn unrelated_forget_keeps_mounted_reference() {
    on_main(|| {
        let a = arena();
        let (p, c) = probe();
        let (other, _) = probe();
        let mut slot = with_build_arena_scope(&a, || ChildSlot::adopt(p));
        let other = with_build_arena_scope(&a, || ChildSlot::adopt(other));
        assert!(!slot.forget(other.id().unwrap()));
        assert_eq!(slot.id(), c.id.read_only().peek());
    });
}
#[test]
fn forgetting_reference_leaves_arena_as_value_owner() {
    on_main(|| {
        let a = arena();
        let (p, c) = probe();
        let mut slot = with_build_arena_scope(&a, || ChildSlot::adopt(p));
        let id = slot.id().unwrap();
        assert!(slot.forget(id));
        assert!(!slot.forget(id));
        assert!(a.borrow().get(id).is_some());
        assert_eq!(c.drops.get(), 0);
        drop(a);
        assert_eq!(c.drops.get(), 1);
    });
}
#[test]
fn taking_pending_value_transfers_ownership() {
    on_main(|| {
        let (p, c) = probe();
        let mut slot = ChildSlot::deferred(p);
        let value = slot.take_pending().unwrap();
        assert!(slot.is_empty());
        assert_eq!(c.drops.get(), 0);
        drop(value);
        assert_eq!(c.drops.get(), 1);
    });
}
#[test]
fn taking_pending_from_mounted_preserves_reference() {
    on_main(|| {
        let a = arena();
        let (p, _) = probe();
        let mut slot = with_build_arena_scope(&a, || ChildSlot::adopt(p));
        let id = slot.id();
        assert!(slot.take_pending().is_none());
        assert_eq!(slot.id(), id);
    });
}
#[test]
fn replacing_pending_slot_drops_previous_value_once() {
    on_main(|| {
        let (p, c) = probe();
        let (next, nc) = probe();
        let mut slot = ChildSlot::deferred(p);
        assert!(slot.pending().is_some());
        slot = ChildSlot::deferred(next);
        assert_eq!(c.drops.get(), 1);
        drop(slot);
        assert_eq!(nc.drops.get(), 1);
    });
}
#[test]
fn adoption_without_session_is_rejected() {
    on_main(|| {
        assert!(current_build_arena().is_none());
        let result = std::panic::catch_unwind(|| {
            let (p, _) = probe();
            ChildSlot::adopt(p)
        });
        assert!(result.is_err());
    });
}
#[test]
fn held_arena_borrow_defers_instead_of_panicking() {
    on_main(|| {
        let a = arena();
        let (p, c) = probe();
        let slot = with_build_arena_scope(&a, || {
            let _held = a.borrow_mut();
            ChildSlot::adopt(p)
        });
        assert!(slot.pending().is_some());
        assert_eq!(c.registrations.get(), 0);
    });
}
#[test]
fn nested_arena_scopes_keep_adoption_in_their_own_arena() {
    on_main(|| {
        let a = arena();
        let b = arena();
        let (p, _) = probe();
        let (q, _) = probe();
        with_build_arena_scope(&a, || {
            let x = ChildSlot::adopt(p);
            with_build_arena_scope(&b, || {
                let y = ChildSlot::adopt(q);
                assert!(b.borrow().get(y.id().unwrap()).is_some());
            });
            assert!(Rc::ptr_eq(&current_build_arena().unwrap(), &a));
            assert!(a.borrow().get(x.id().unwrap()).is_some());
        });
    });
}
#[test]
fn empty_list_has_no_pending_or_mounted_children() {
    let list = ChildList::new();
    assert!(list.is_empty());
    assert!(list.ids().is_empty());
    assert!(list.pending().is_empty());
}
#[test]
fn pending_list_realization_is_idempotent_and_ordered() {
    on_main(|| {
        let a = arena();
        let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
        let mut list = ChildList::new();
        with_build_arena_scope(&a, || {
            let _held = a.borrow_mut();
            for c in &counts {
                list.push(Probe(c.clone()));
            }
        });
        assert_eq!(list.len(), 3);
        assert!(list.ids().is_empty());
        list.realize(&mut a.borrow_mut());
        let ids = list.ids().to_vec();
        list.realize(&mut a.borrow_mut());
        assert_eq!(list.ids(), ids);
        assert_eq!(
            ids,
            counts
                .iter()
                .map(|c| c.id.read_only().peek().unwrap())
                .collect::<Vec<_>>()
        );
        for c in counts {
            assert_eq!(c.registrations.get(), 1);
        }
    });
}
#[test]
fn list_preserves_pending_suffix_when_arena_becomes_available() {
    on_main(|| {
        let a = arena();
        let counts: Vec<_> = (0..3).map(|_| Rc::new(Counts::default())).collect();
        let mut list = ChildList::new();
        with_build_arena_scope(&a, || {
            list.push(Probe(counts[0].clone()));
            {
                let _held = a.borrow_mut();
                list.push(Probe(counts[1].clone()));
            }
            list.push(Probe(counts[2].clone()));
        });
        assert_eq!(list.ids().len(), 1);
        assert_eq!(list.pending().len(), 2);
        list.realize(&mut a.borrow_mut());
        assert_eq!(
            list.ids(),
            counts
                .iter()
                .map(|c| c.id.read_only().peek().unwrap())
                .collect::<Vec<_>>()
        );
    });
}
#[test]
fn list_forget_returns_original_metadata_position() {
    on_main(|| {
        let a = arena();
        let mut list = ChildList::new();
        with_build_arena_scope(&a, || {
            for _ in 0..3 {
                list.push(probe().0);
            }
        });
        let ids = list.ids().to_vec();
        assert_eq!(list.forget(ids[1]), Some(1));
        assert_eq!(list.ids(), [ids[0], ids[2]]);
        assert_eq!(list.forget(ids[1]), None);
    });
}
#[test]
fn list_clear_drops_only_pending_values() {
    on_main(|| {
        let a = arena();
        let (p, c) = probe();
        let (q, d) = probe();
        let mut list = ChildList::new();
        with_build_arena_scope(&a, || {
            list.push(p);
            let _held = a.borrow_mut();
            list.push(q);
        });
        list.clear();
        assert!(list.is_empty());
        assert_eq!(d.drops.get(), 1);
        assert_eq!(c.drops.get(), 0);
        drop(a);
        assert_eq!(c.drops.get(), 1);
    });
}
#[test]
fn realization_callback_runs_only_for_new_children() {
    on_main(|| {
        let a = arena();
        let mut list = ChildList::new();
        with_build_arena_scope(&a, || {
            list.push(probe().0);
            let _held = a.borrow_mut();
            list.push(probe().0);
            list.push(probe().0);
        });
        let mut seen = Vec::new();
        list.realize_with(&mut a.borrow_mut(), |arena, id, _| {
            assert!(arena.get(id.id()).is_some());
            seen.push(id.id());
        });
        assert_eq!(seen, &list.ids()[1..]);
        list.realize_with(&mut a.borrow_mut(), |_, _, _| panic!("already realized"));
    });
}
#[test]
fn mounted_reference_cannot_jump_a_pending_suffix() {
    on_main(|| {
        let a = arena();
        let mut list = ChildList::new();
        let (p, c) = probe();
        with_build_arena_scope(&a, || {
            let id = ChildSlot::adopt(p).id().unwrap();
            let _held = a.borrow_mut();
            list.push(probe().0);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                list.push_mounted(Child::new(id))
            }));
            assert!(result.is_err());
        });
        assert_eq!(list.pending().len(), 1);
        assert_eq!(c.registrations.get(), 1);
    });
}
