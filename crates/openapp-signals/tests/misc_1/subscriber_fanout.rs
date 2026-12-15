use openapp_signals::{derived, Signal, SignalRuntime};
use std::{cell::Cell, rc::Rc};

#[test]
fn large_fanout_retracks_branches() {
    let left = Signal::new(1_u32);
    let right = Signal::new(10_u32);
    let choose_left = Signal::new(true);
    let calls = Rc::new(Cell::new(0));
    let consumers: Vec<_> = (0..512)
        .map(|_| {
            let (left, right, choose_left, calls) = (
                left.clone(),
                right.clone(),
                choose_left.clone(),
                calls.clone(),
            );
            derived(move || {
                calls.set(calls.get() + 1);
                if choose_left.get() {
                    left.get()
                } else {
                    right.get()
                }
            })
        })
        .collect();
    for value in 2..20 {
        calls.set(0);
        left.set(value);
        SignalRuntime::flush();
        assert_eq!(calls.get(), 512);
        assert!(consumers.iter().all(|consumer| consumer.peek() == value));
    }
    choose_left.set(false);
    SignalRuntime::flush();
    calls.set(0);
    left.set(100);
    SignalRuntime::flush();
    assert_eq!(calls.get(), 0, "old branch must have no subscribers");
    right.set(20);
    SignalRuntime::flush();
    assert_eq!(calls.get(), 512);
    assert!(consumers.iter().all(|consumer| consumer.peek() == 20));
}

#[test]
fn panic_restores_old_edge_into_a_large_subscriber_list() {
    let source = Signal::new(0_u32);
    let panic_now = Rc::new(Cell::new(false));
    let troublesome = derived({
        let source = source.clone();
        let panic_now = panic_now.clone();
        move || {
            // Panic BEFORE reading source: recovery must restore the old edge.
            assert!(!panic_now.get(), "intentional subscriber recovery test");
            source.get()
        }
    });
    let peers: Vec<_> = (0..512)
        .map(|_| {
            let source = source.clone();
            derived(move || source.get())
        })
        .collect();
    panic_now.set(true);
    source.set(1);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush)).is_err());
    assert_eq!(troublesome.peek(), 0);
    panic_now.set(false);
    source.set(2);
    SignalRuntime::flush();
    assert_eq!(troublesome.peek(), 2);
    assert!(peers.iter().all(|peer| peer.peek() == 2));
}

#[test]
fn large_fanout_disposes_effect_handles() {
    let source = Signal::new(0_u32);
    let calls = Rc::new(Cell::new(0));
    let mut handles: Vec<_> = (0..512)
        .map(|_| {
            let source = source.clone();
            let calls = calls.clone();
            openapp_signals::guarded_root_effect(move || {
                let _ = source.get();
                calls.set(calls.get() + 1);
            })
        })
        .collect();
    calls.set(0);
    handles.truncate(32);
    source.set(1);
    SignalRuntime::flush();
    assert_eq!(calls.get(), 32);
    handles.clear();
    calls.set(0);
    source.set(2);
    SignalRuntime::flush();
    assert_eq!(calls.get(), 0);
}
