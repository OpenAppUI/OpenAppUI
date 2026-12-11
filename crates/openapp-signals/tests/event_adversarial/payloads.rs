use crate::common::on_main;
use openapp_signals::{Event, EventSubscription, SignalRuntime as Rt, SignalScope};
use std::{
    cell::RefCell,
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

struct Payload(Arc<AtomicUsize>);
impl Drop for Payload {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
fn dropped(n: &Arc<AtomicUsize>) -> usize {
    n.load(Ordering::SeqCst)
}

#[test]
fn shared_nonclone_payload_drops_once_after_all_listeners() {
    on_main(|| {
        let ev = Event::<Payload>::new();
        let count = Arc::new(AtomicUsize::new(0));
        let addresses = Rc::new(RefCell::new(Vec::new()));
        let mut subs = Vec::new();
        for _ in 0..20 {
            let addresses = addresses.clone();
            subs.push(ev.subscribe(move |p| addresses.borrow_mut().push(p as *const _ as usize)));
        }
        ev.fire(Payload(count.clone()));
        assert_eq!(dropped(&count), 0);
        Rt::flush();
        assert_eq!(dropped(&count), 1);
        assert_eq!(addresses.borrow().len(), 20);
        assert!(addresses
            .borrow()
            .iter()
            .all(|p| *p == addresses.borrow()[0]));
    });
}

#[test]
fn queued_payloads_release_when_last_listener_is_cancelled_without_flush() {
    on_main(|| {
        let ev = Event::<Payload>::new();
        let count = Arc::new(AtomicUsize::new(0));
        let s = ev.subscribe(|_| {});
        for _ in 0..100 {
            ev.fire(Payload(count.clone()));
        }
        drop(s);
        assert_eq!(dropped(&count), 100);
        Rt::flush();
        assert_eq!(dropped(&count), 100);
    });
}

#[test]
fn no_listener_drops_payload_immediately() {
    on_main(|| {
        let ev = Event::<Payload>::new();
        let count = Arc::new(AtomicUsize::new(0));
        ev.fire(Payload(count.clone()));
        assert_eq!(dropped(&count), 1);
    });
}

#[test]
fn partial_listener_cancellation_keeps_payload_until_last_delivery() {
    on_main(|| {
        let ev = Event::<Payload>::new();
        let count = Arc::new(AtomicUsize::new(0));
        let a = ev.subscribe(|_| {});
        let b = ev.subscribe(|_| {});
        ev.fire(Payload(count.clone()));
        drop(a);
        assert_eq!(dropped(&count), 0);
        Rt::flush();
        assert_eq!(dropped(&count), 1);
        drop(b);
    });
}

thread_local! { static DROP_HOOK: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None); }
struct HookPayload;
impl Drop for HookPayload {
    fn drop(&mut self) {
        let hook = DROP_HOOK.with(|slot| slot.borrow_mut().take());
        if let Some(hook) = hook {
            hook();
        }
    }
}

#[test]
fn payload_destructor_can_refire_same_event() {
    on_main(|| {
        let ev = Event::<HookPayload>::new();
        let hits = Rc::new(RefCell::new(0));
        let h = hits.clone();
        let _s = ev.subscribe(move |_| *h.borrow_mut() += 1);
        let e = ev.clone();
        DROP_HOOK.with(|s| *s.borrow_mut() = Some(Box::new(move || e.fire(HookPayload))));
        ev.fire(HookPayload);
        Rt::flush();
        assert_eq!(*hits.borrow(), 2);
    });
}

#[test]
fn payload_destructor_can_cancel_sibling_during_delivery() {
    on_main(|| {
        // Different payload types let A's final payload destructor dispose B while the graph is flushing.
        let a = Event::<HookPayload>::new();
        let b = Event::<()>::new();
        let _a = a.subscribe(|_| {});
        let held = Rc::new(RefCell::new(None::<EventSubscription>));
        let h = held.clone();
        DROP_HOOK.with(|s| {
            *s.borrow_mut() = Some(Box::new(move || {
                h.borrow_mut().take();
            }))
        });
        *held.borrow_mut() = Some(b.subscribe(|_| {}));
        a.fire(HookPayload);
        b.fire(());
        Rt::flush();
        assert_eq!(b.subscriber_count(), 0);
    });
}

#[test]
fn cancellation_destructor_can_register_and_fire_a_replacement() {
    on_main(|| {
        let ev = Event::<HookPayload>::new();
        let hits = Rc::new(RefCell::new(0));
        let replacement = Rc::new(RefCell::new(None));
        let r = replacement.clone();
        let e = ev.clone();
        let h = hits.clone();
        let original = ev.subscribe(|_| {});
        ev.fire(HookPayload);
        DROP_HOOK.with(|s| {
            *s.borrow_mut() = Some(Box::new(move || {
                *r.borrow_mut() = Some(e.subscribe(move |_| *h.borrow_mut() += 1));
                e.fire(HookPayload);
            }))
        });
        drop(original);
        Rt::flush();
        replacement.borrow_mut().take();
        assert_eq!(*hits.borrow(), 1);
    });
}

#[test]
fn payload_destructor_panic_does_not_poison_future_deliveries() {
    on_main(|| {
        let ev = Event::<HookPayload>::new();
        let hits = Rc::new(RefCell::new(0));
        let h = hits.clone();
        let _s = ev.subscribe(move |_| *h.borrow_mut() += 1);
        DROP_HOOK.with(|s| *s.borrow_mut() = Some(Box::new(|| panic!("payload destructor fault"))));
        ev.fire(HookPayload);
        assert!(catch_unwind(AssertUnwindSafe(Rt::flush)).is_err());
        Rt::take_panic_origin();
        ev.fire(HookPayload);
        Rt::flush();
        assert_eq!(*hits.borrow(), 2);
    });
}

#[test]
fn queued_payloads_are_reclaimed_after_panicking_dispatch_is_torn_down() {
    on_main(|| {
        let scope = SignalScope::new();
        let count = Arc::new(AtomicUsize::new(0));
        let ev = scope.run(|| {
            let ev = Event::<Payload>::new();
            ev.listen(|_| panic!("fault"));
            ev.listen(|_| {});
            ev
        });
        for _ in 0..3 {
            ev.fire(Payload(count.clone()));
        }
        assert!(catch_unwind(AssertUnwindSafe(Rt::flush)).is_err());
        Rt::take_panic_origin();
        drop(scope);
        drop(ev);
        Rt::flush();
        assert_eq!(dropped(&count), 3);
    });
}

struct OnDrop(Option<Box<dyn FnOnce()>>);
impl Drop for OnDrop {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

#[test]
fn handler_capture_destructor_can_subscribe_during_unsubscribe() {
    on_main(|| {
        let ev = Event::<()>::new();
        let slot = Rc::new(RefCell::new(None));
        let s = slot.clone();
        let e = ev.clone();
        let count = Rc::new(RefCell::new(0));
        let c = count.clone();
        let guard = OnDrop(Some(Box::new(move || {
            *s.borrow_mut() = Some(e.subscribe(move |_| *c.borrow_mut() += 1));
            e.fire(());
        })));
        let sub = ev.subscribe(move |_| {
            let _ = &guard;
        });
        drop(sub);
        Rt::flush();
        slot.borrow_mut().take();
        assert_eq!(*count.borrow(), 1);
    });
}

#[test]
fn panicking_handler_capture_destructor_still_removes_subscription() {
    on_main(|| {
        let ev = Event::<()>::new();
        let guard = OnDrop(Some(Box::new(|| panic!("capture destructor fault"))));
        let sub = ev.subscribe(move |_| {
            let _ = &guard;
        });
        let result = catch_unwind(AssertUnwindSafe(|| drop(sub)));
        assert!(result.is_err());
        assert_eq!(ev.subscriber_count(), 0);
        let count = Rc::new(RefCell::new(0));
        let c = count.clone();
        let _new = ev.subscribe(move |_| *c.borrow_mut() += 1);
        ev.fire(());
        Rt::flush();
        assert_eq!(*count.borrow(), 1);
    });
}
