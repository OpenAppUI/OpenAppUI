//! A trace emitted off the subscriber's thread is dropped, never a panic: the
//! owner of the slot is the thread that installed a subscriber, not whichever
//! thread touched the slot first.

use openapp_trace::{clear_subscriber, event, TestSubscriber};

#[test]
fn an_event_from_a_worker_thread_is_dropped_not_a_panic() {
    let installed = TestSubscriber::install();
    let worker = std::thread::spawn(|| {
        event!("h1::worker_emit", "n" => 1u64);
    });
    assert!(
        worker.join().is_ok(),
        "an event! from a worker thread panicked while a subscriber was active"
    );
    assert_eq!(
        installed.subscriber().count_events_named("h1::worker_emit"),
        0,
        "an off-thread event must not reach the main-thread subscriber"
    );
    assert!(
        openapp_trace::off_thread_dropped_traces() >= 1,
        "the dropped off-thread trace is counted"
    );
    event!("h1::main_emit");
    assert_eq!(
        installed.subscriber().count_events_named("h1::main_emit"),
        1
    );
}

#[test]
fn a_worker_touching_the_slot_first_does_not_poison_the_main_install() {
    let worker = std::thread::spawn(|| {
        let _ = clear_subscriber();
    });
    assert!(
        worker.join().is_ok(),
        "clearing an empty slot off-thread panicked"
    );
    let main_install = std::panic::catch_unwind(|| {
        let installed = TestSubscriber::install();
        event!("h1::after_worker_touch");
        installed
            .subscriber()
            .count_events_named("h1::after_worker_touch")
    });
    assert_eq!(
        main_install.ok(),
        Some(1),
        "the main thread's install after a worker touched the slot panicked or lost the event"
    );
}
