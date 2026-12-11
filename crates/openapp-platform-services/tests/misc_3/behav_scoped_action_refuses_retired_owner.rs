//! `scoped_action` without a live owner registers nothing and tells the caller
//! so, instead of panicking or leaving an orphaned registration behind.
//!
//! Two ways to lose the owner: no explicit `SignalScope` is current when the
//! call starts (its scope was already dropped), or the owner retires during
//! the call because `register_action` releases the replaced handler, which
//! held the owner's last reference. Both must refuse with
//! `Err(ScopedActionRefused)` carrying the inert handle, leave the registry
//! without the identity, and must not panic.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use openapp_platform::WindowId;
use openapp_platform_services::{
    registered_actions, run_action, scoped_action, scoped_action_or_inert, ActionDef, ActionHandle,
    ActionId, ActionScopeExt, ScopedActionRefused,
};
use openapp_signals::{ScopeContext, SignalRuntime, SignalScope};

fn is_registered(id: &str) -> bool {
    registered_actions().iter().any(|def| def.id.as_str() == id)
}

#[test]
fn scoped_action_after_its_scope_dropped_registers_nothing() {
    openapp_test_worker::on_main(|| {
        let id = "witness.scoped.no_owner";
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        drop(SignalScope::new());
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            scoped_action(ActionDef::new(id, "Orphan"), move || {
                count.set(count.get() + 1)
            })
        }));
        let refused = outcome
            .expect("a missing owner is refused, never a panic")
            .expect_err("no live owner, so nothing may register");
        assert_eq!(refused.handle().id().as_str(), id);
        assert_eq!(refused.into_handle(), ActionHandle::new(id));
        assert!(!is_registered(id), "nothing registers without a live owner");
        assert!(ActionHandle::new(id).definition().is_none());
        assert!(!ActionHandle::new(id).invoke_in(WindowId::MAIN));
        assert!(!run_action(&ActionId::from(id)));
        SignalRuntime::flush();
        assert_eq!(calls.get(), 0);
    });
}

#[test]
fn an_owner_retired_during_registration_is_rolled_back() {
    openapp_test_worker::on_main(|| {
        let id = "witness.scoped.retired";
        let owner = SignalScope::new();
        let ctx = owner
            .run(ScopeContext::current)
            .expect("the owner is live while it runs");
        // The previous holder of the identity keeps the only reference to the
        // new owner: replacing it releases that handler and retires the owner.
        let old = SignalScope::new();
        old.action(ActionDef::new(id, "Old"), move || {
            let _ = &owner;
        });
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            ctx.try_run(|| scoped_action(ActionDef::new(id, "New"), || {}))
                .expect("the owner is alive when the call starts")
        }));
        let outcome = outcome.expect("a retiring owner is refused, never a panic");
        assert!(
            ctx.try_run(|| ()).is_none(),
            "the replaced handler held the owner's last reference: it retired mid-call"
        );
        assert_eq!(
            outcome.map_err(ScopedActionRefused::into_handle),
            Err(ActionHandle::new(id)),
            "the caller is told that nothing was registered"
        );
        assert!(
            ActionHandle::new(id).definition().is_none(),
            "a registration whose owner retired mid-call is rolled back"
        );
        drop(old);
        assert!(!is_registered(id));
    });
}

#[test]
fn scoped_action_or_inert_hands_back_the_inert_handle_without_an_owner() {
    openapp_test_worker::on_main(|| {
        let id = "witness.scoped.or_inert.no_owner";
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        drop(SignalScope::new());
        let handle = catch_unwind(AssertUnwindSafe(|| {
            scoped_action_or_inert(ActionDef::new(id, "Orphan"), move || {
                count.set(count.get() + 1)
            })
        }))
        .expect("a missing owner yields the inert handle, never a panic");
        assert_eq!(handle, ActionHandle::new(id));
        assert!(!is_registered(id), "nothing registers without a live owner");
        assert!(handle.definition().is_none(), "the handle is inert");
        assert!(!handle.invoke_in(WindowId::MAIN));
        SignalRuntime::flush();
        assert_eq!(calls.get(), 0);
    });
}

#[test]
fn scoped_action_or_inert_registers_under_a_live_owner() {
    openapp_test_worker::on_main(|| {
        let id = "witness.scoped.or_inert.owned";
        let owner = SignalScope::new();
        let handle = owner.run(|| scoped_action_or_inert(ActionDef::new(id, "Owned"), || {}));
        assert!(is_registered(id), "a live owner registers the action");
        assert!(handle.definition().is_some());
        drop(owner);
        assert!(!is_registered(id), "the owner's retirement removes it");
    });
}
