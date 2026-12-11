//! w5-209: identity removal preserves slot authority, including refusal paths.
use openapp_trace::{
    clear_subscriber, set_subscriber, take_subscriber_if_current, Subscriber, SubscriberIdentity,
    Trace,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
struct Count(Arc<AtomicUsize>);
impl Subscriber for Count {
    fn on_trace(&mut self, _: Trace<'_>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
fn event() {
    openapp_trace::__dispatch(Trace::Event {
        name: "identity-control",
        parent: None,
        fields: &[],
        wall_time_ns: 0,
    });
}

// SEAM-TEST-TAXONOMY: cell=TRACE×Identity; kind=ship-gate; mechanism=wrong inner-object identity leaves current subscriber alive; correct pre-install identity reclaims exactly the same inner object
#[test]
fn mismatch_leaves_slot_untouched_and_current_take_returns_same_object() {
    let hits = Arc::new(AtomicUsize::new(0));
    let sub = Box::new(Count(hits.clone()));
    let id = SubscriberIdentity::of(sub.as_ref());
    let wrong = Box::new(Count(Arc::new(AtomicUsize::new(0))));
    let other = SubscriberIdentity::of(wrong.as_ref());
    drop(set_subscriber(sub));
    assert!(take_subscriber_if_current(other).is_none());
    event();
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "mismatch may not displace the current sink"
    );
    let taken =
        take_subscriber_if_current(id).expect("current identity must remove its subscriber");
    assert_eq!(
        SubscriberIdentity::of(taken.as_ref()),
        id,
        "inner address survives outer slot allocation"
    );
    assert!(!openapp_trace::is_active());
}

// SEAM-TEST-TAXONOMY: cell=TRACE×IdentityAuthority; kind=guard; mechanism=Copy identity carries no thread authority; foreign take refuses before reading the slot, current sink survives
#[test]
fn identity_take_refuses_foreign_thread_even_on_a_mismatch() {
    let hits = Arc::new(AtomicUsize::new(0));
    drop(set_subscriber(Box::new(Count(hits.clone()))));
    let wrong = Box::new(Count(Arc::new(AtomicUsize::new(0))));
    let id = SubscriberIdentity::of(wrong.as_ref());
    let refused = std::thread::spawn(move || {
        std::panic::catch_unwind(|| take_subscriber_if_current(id)).is_err()
    })
    .join()
    .unwrap();
    assert!(refused, "identity does not authorize foreign-thread access");
    event();
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    drop(clear_subscriber());
}

// SEAM-TEST-TAXONOMY: cell=TRACE×IdentityReentrancy; kind=guard; mechanism=reentrant identity take refuses even on mismatch before any shared slot borrow can alias dispatch's mutable borrow
#[test]
fn identity_take_refuses_during_dispatch_even_on_mismatch() {
    struct Probe {
        wrong: SubscriberIdentity,
        refused: Arc<AtomicUsize>,
    }
    impl Subscriber for Probe {
        fn on_trace(&mut self, _: Trace<'_>) {
            if std::panic::catch_unwind(|| take_subscriber_if_current(self.wrong)).is_err() {
                self.refused.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
    let wrong = Box::new(Count(Arc::new(AtomicUsize::new(0))));
    let id = SubscriberIdentity::of(wrong.as_ref());
    let refused = Arc::new(AtomicUsize::new(0));
    drop(set_subscriber(Box::new(Probe {
        wrong: id,
        refused: refused.clone(),
    })));
    event();
    event();
    assert_eq!(
        refused.load(Ordering::SeqCst),
        2,
        "each reentrant take must be refused; dispatch recovers"
    );
    drop(clear_subscriber());
}
