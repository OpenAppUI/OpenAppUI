use crate::common::on_main;
use openapp_signals::{effect, Event, Signal, SignalRuntime as Rt, SignalScope};
use std::{
    cell::{Cell, RefCell},
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

#[test]
fn owner_disposed_inside_callback_cannot_persist_a_new_listener_in_root() {
    on_main(|| {
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let parent = Event::<()>::new();
        let child = Event::<()>::new();
        owner.borrow().as_ref().unwrap().run(|| {
            let owner = owner.clone();
            let child = child.clone();
            parent.listen(move |_| {
                owner.borrow_mut().take();
                child.listen(|_| {});
            });
        });
        parent.fire(());
        Rt::flush();
        assert_eq!(child.subscriber_count(), 0);
    });
}

#[test]
fn signal_write_and_nested_flush_cannot_reenter_an_event_callback() {
    on_main(|| {
        let event = Event::<u32>::new();
        let state = Signal::new(0);
        let log = Rc::new(RefCell::new(Vec::new()));
        let l = log.clone();
        let s = state.clone();
        let sub = event.subscribe(move |n| {
            l.borrow_mut().push(*n);
            let before = s.get();
            s.set(before + 1);
            Rt::flush();
        });
        event.fire(0);
        event.fire(1);
        Rt::flush();
        drop(sub);
        assert_eq!(*log.borrow(), vec![0, 1]);
        assert_eq!(state.get(), 2);
    });
}

struct Payload(Arc<AtomicUsize>);
impl Drop for Payload {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn handler_panic_releases_all_event_payloads_before_another_fire() {
    on_main(|| {
        let event = Event::<Payload>::new();
        let drops = Arc::new(AtomicUsize::new(0));
        let a = event.subscribe(|_| panic!("abort this event"));
        let b = event.subscribe(|_| {});
        for _ in 0..3 {
            event.fire(Payload(drops.clone()));
        }
        assert!(catch_unwind(AssertUnwindSafe(Rt::flush)).is_err());
        Rt::take_panic_origin();
        assert_eq!(drops.load(Ordering::SeqCst), 3);
        drop(a);
        drop(b);
        Rt::flush();
        assert!(!Rt::has_pending());
    });
}

thread_local! { static DROP_HOOK: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None); }
struct HookPayload(bool);
impl Drop for HookPayload {
    fn drop(&mut self) {
        if self.0 {
            let hook = DROP_HOOK.with(|s| s.borrow_mut().take());
            if let Some(hook) = hook {
                hook();
            }
        }
    }
}

fn spawn_hop(hops: Rc<Cell<u32>>) {
    let ready = Signal::new(false);
    let r = ready.clone();
    effect(move || {
        if r.get() && hops.get() < 100 {
            hops.set(hops.get() + 1);
            spawn_hop(hops.clone());
        }
    });
    ready.set(true);
}

#[test]
fn round_abandonment_discards_event_backlog_and_cleanup_refires() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Victim precedes the active event in graph order: its queue is
            // visited first during whole-flush abandonment.
            let victim = Event::<()>::new();
            let hits = Rc::new(Cell::new(0));
            let h = hits.clone();
            let _v = victim.subscribe(move |_| h.set(h.get() + 1));
            let active = Event::<HookPayload>::new();
            let a = active.clone();
            let hops = Rc::new(Cell::new(0));
            let count = hops.clone();
            let _s = active.subscribe(move |p| {
                if !p.0 {
                    a.fire(HookPayload(true));
                    spawn_hop(count.clone());
                    Rt::flush();
                }
            });
            DROP_HOOK.with(|s| *s.borrow_mut() = Some(Box::new(move || victim.fire(()))));
            active.fire(HookPayload(false));
            let panicked = catch_unwind(AssertUnwindSafe(Rt::flush)).is_err();
            Rt::take_panic_origin();
            assert_eq!(panicked, cfg!(debug_assertions));
            assert!(hops.get() < 100);
            assert!(
                !Rt::has_pending(),
                "abandoned payload destructor rearmed an event"
            );
            Rt::flush();
            assert_eq!(hits.get(), 0);
        });
    });
}

#[test]
fn caught_inner_event_panic_does_not_discard_outer_event_batch() {
    on_main(|| {
        let outer = Event::<u32>::new();
        let inner = Event::<()>::new();
        let _inner = inner.subscribe(|_| panic!("inner fault"));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let _outer = outer.subscribe(move |n| {
            s.borrow_mut().push(*n);
            if *n == 0 {
                inner.fire(());
                assert!(catch_unwind(AssertUnwindSafe(Rt::flush)).is_err());
                Rt::take_panic_origin();
            }
        });
        outer.fire(0);
        outer.fire(1);
        Rt::flush();
        assert_eq!(*seen.borrow(), vec![0, 1]);
    });
}

#[test]
fn unwinding_current_payload_cannot_queue_another_event() {
    on_main(|| {
        let victim = Event::<()>::new();
        let hits = Rc::new(Cell::new(0));
        let h = hits.clone();
        let _victim = victim.subscribe(move |_| h.set(h.get() + 1));
        let active = Event::<HookPayload>::new();
        let _active = active.subscribe(|_| panic!("current payload unwinds"));
        DROP_HOOK.with(|s| *s.borrow_mut() = Some(Box::new(move || victim.fire(()))));
        active.fire(HookPayload(true));
        assert!(catch_unwind(AssertUnwindSafe(Rt::flush)).is_err());
        Rt::take_panic_origin();
        assert!(!Rt::has_pending());
        Rt::flush();
        assert_eq!(hits.get(), 0);
    });
}
