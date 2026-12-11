//! The sanctioned way for a background thread to feed a `Signal`: take the
//! installed `MainThreadProxy` (`openapp::main_thread_proxy`), move it into the
//! worker, and post a closure home. The closure runs on the draining (main)
//! thread, in post order, where it sets the signal.
//!
//! Observables: the signal's value after the drain, the thread each closure ran
//! on, and the order — never the proxy's own return values.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use openapp::{drain_main_thread_queue, install_spawner, main_thread_proxy, noop_spawner, Signal};

thread_local! {
    static SINK: RefCell<Option<Signal<Vec<u32>>>> = const { RefCell::new(None) };
}

#[test]
fn a_worker_feeds_a_signal_through_the_installed_proxy() {
    openapp_test_worker::on_main(|| {
        install_spawner(noop_spawner());
        let main = std::thread::current().id();
        let received = Signal::new(Vec::<u32>::new());
        SINK.with(|sink| *sink.borrow_mut() = Some(received.clone()));
        let ran_on = Arc::new(Mutex::new(Vec::new()));

        let proxy = main_thread_proxy().expect("install_spawner installs the proxy");
        let worker_ran_on = Arc::clone(&ran_on);
        std::thread::spawn(move || {
            for value in [1_u32, 2, 3] {
                let ran_on = Arc::clone(&worker_ran_on);
                proxy.post(Box::new(move || {
                    ran_on.lock().unwrap().push(std::thread::current().id());
                    SINK.with(|sink| {
                        let signal = sink
                            .borrow()
                            .clone()
                            .expect("the main thread holds the sink");
                        signal.update(|values| values.push(value));
                    });
                }));
            }
        })
        .join()
        .expect("worker");

        assert!(
            received.get().is_empty(),
            "posted work waits for the main-thread drain"
        );
        drain_main_thread_queue();
        assert_eq!(
            received.get(),
            vec![1, 2, 3],
            "every post reached the signal, in post order"
        );
        assert!(
            ran_on.lock().unwrap().iter().all(|id| *id == main),
            "every posted closure ran on the draining thread"
        );
    });
}
