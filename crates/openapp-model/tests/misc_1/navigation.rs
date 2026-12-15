use openapp_model::{NavigationResolution as N, Navigator, RetainedPanes, RetentionError};
use openapp_test_worker::on_main;

fn go(nav: &Navigator<u32>, route: u32) {
    let req = nav.push(route).unwrap();
    assert_eq!(nav.resolve(&req, || true), N::Committed);
}
#[test]
fn history_is_committed_only_after_guard_and_branches_are_bounded() {
    on_main(|| {
        let nav = Navigator::new(1, 3);
        let req = nav.push(2).unwrap();
        assert_eq!(nav.state_signal().peek().current, 1);
        assert_eq!(nav.cancel(&req), N::Cancelled);
        go(&nav, 2);
        go(&nav, 3);
        go(&nav, 4);
        for expected in [3, 2] {
            let r = nav.back().unwrap();
            nav.resolve(&r, || true);
            assert_eq!(nav.state_signal().peek().current, expected);
        }
        assert!(nav.back().is_none());
        let r = nav.forward().unwrap();
        nav.resolve(&r, || true);
        let r = nav.replace(30).unwrap();
        nav.resolve(&r, || true);
        go(&nav, 5);
        assert!(nav.forward().is_none());
        let r = nav.back().unwrap();
        nav.resolve(&r, || true);
        assert_eq!(nav.state_signal().peek().current, 30);
    });
}
#[test]
fn stale_foreign_reentrant_and_equal_route_requests_cannot_commit() {
    on_main(|| {
        let nav = Navigator::new(1, 5);
        let other = Navigator::new(1, 5);
        let old = nav.push(2).unwrap();
        let newest = nav.push(3).unwrap();
        assert_eq!(nav.resolve(&old, || panic!("stale guard ran")), N::Stale);
        assert_eq!(other.resolve(&newest, || true), N::Stale);
        assert_eq!(
            nav.resolve(&newest, || {
                nav.push(4);
                true
            }),
            N::Stale
        );
        let pending = nav.state_signal().peek().pending.unwrap();
        assert!(nav.push(1).is_none());
        assert_eq!(nav.resolve(&pending, || true), N::Stale);
        assert_eq!(nav.state_signal().peek().current, 1);
    });
}
#[test]
fn save_leave_rechecks_new_edits_and_pruning_invalidates_pending_routes() {
    on_main(|| {
        let nav = Navigator::new(1, 4);
        let value = std::cell::Cell::new(10);
        let request = nav.push(2).unwrap();
        let saving = value.get();
        value.set(20);
        assert_eq!(
            nav.resolve(&request, || value.get() == saving),
            N::Cancelled
        );
        go(&nav, 2);
        go(&nav, 3);
        let old = nav.back().unwrap();
        nav.retain(|r| *r != 2 && *r != 3, 1);
        assert_eq!(nav.state_signal().peek().current, 1);
        assert_eq!(nav.resolve(&old, || true), N::Stale);
        assert!(!nav.state_signal().peek().can_back);
        assert!(!nav.state_signal().peek().can_forward);
    });
}
#[test]
fn pane_cache_pins_state_evicts_lru_and_retires_scope() {
    use std::{cell::Cell, rc::Rc};
    struct State(Rc<Cell<usize>>);
    impl Drop for State {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    on_main(|| {
        let dropped = Rc::new(Cell::new(0));
        let cache = RetainedPanes::new(2);
        let first = cache.get_or_insert(1, || State(dropped.clone())).unwrap();
        let second = cache.get_or_insert(2, || State(dropped.clone())).unwrap();
        assert_eq!(cache.evict(&1), Err(RetentionError::InUse));
        assert!(matches!(
            cache.get_or_insert(3, || State(dropped.clone())),
            Err(RetentionError::Full)
        ));
        let after_failed = dropped.get();
        drop(first);
        let third = cache.get_or_insert(3, || State(dropped.clone())).unwrap();
        assert!(cache.get(&1).is_none());
        assert_eq!(cache.len(), 2);
        assert_eq!(dropped.get(), after_failed + 1);
        drop(second);
        assert!(cache.evict(&2).unwrap());
        drop(third);
        assert!(cache.evict(&3).unwrap());
        assert!(cache.is_empty());
    });
}

#[test]
fn replacement_can_leave_equal_adjacent_routes_without_trapping_history() {
    on_main(|| {
        let nav = Navigator::new(1, 3);
        go(&nav, 2);
        let req = nav.replace(1).unwrap();
        nav.resolve(&req, || true);
        let req = nav.back().unwrap();
        nav.resolve(&req, || true);
        assert!(!nav.state_signal().peek().can_back);
        assert!(nav.state_signal().peek().can_forward);
        let req = nav.forward().unwrap();
        nav.resolve(&req, || true);
        assert!(!nav.state_signal().peek().can_forward);
    });
}

#[test]
fn final_pane_handle_retires_owner_even_if_cache_drops_first() {
    on_main(|| {
        let cache = RetainedPanes::new(1);
        let pane = cache
            .get_or_insert(1, || openapp_signals::ScopeContext::current().unwrap())
            .unwrap();
        let context = (*pane).clone();
        drop(cache);
        assert_eq!(context.try_run(|| 1), Some(1), "external handle pins owner");
        drop(pane);
        assert_eq!(context.try_run(|| 1), None, "last handle retires owner");
    });
}
