//! A worker thread feeds a main-thread `Signal` through a typed `Send` sender
//! the main-thread proxy posts home, with no thread-local sink in app code.

#[test]
fn a_typed_signal_sender_exists() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/signal_sender.rs");
    let source = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        source.contains("pub struct SignalSender<T"),
        "MainThreadProxy::post takes only a Send closure: a worker cannot write a \
         !Send Signal without a hand-written thread-local sink"
    );
}

#[test]
fn a_worker_send_reaches_the_signal_after_one_drain() {
    use openapp_platform::SignalSender;
    use openapp_signals::Signal;
    openapp_async::install_spawner(openapp_async::noop_spawner());
    let proxy = openapp_async::main_thread_proxy().expect("proxy installed");
    let signal = Signal::new(0u32);
    let sender = SignalSender::new(&proxy, &signal).expect("built on the runtime thread");
    let worker = sender.clone();
    std::thread::spawn(move || worker.send(5))
        .join()
        .expect("worker");
    assert_eq!(signal.get(), 0, "the write waits for the main-thread drain");
    openapp_async::drain_main_thread_queue();
    assert_eq!(signal.get(), 5);

    drop(signal);
    std::thread::spawn(move || sender.send(7))
        .join()
        .expect("worker");
    openapp_async::drain_main_thread_queue();
}

#[test]
fn a_signal_sender_is_send_and_clone() {
    fn send_clone<T: Send + Clone>() {}
    send_clone::<openapp_platform::SignalSender<String>>();
}

#[test]
fn a_sender_built_off_the_runtime_thread_is_refused() {
    use openapp_platform::{PlatformError, SignalSender};
    use openapp_signals::Signal;
    openapp_async::install_spawner(openapp_async::noop_spawner());
    let proxy = openapp_async::main_thread_proxy().expect("proxy installed");
    // A worker thread has no spawner of its own: the runtime does not run
    // there, so a sender built there could never reach its signal.
    let refused = std::thread::spawn(move || {
        let signal = Signal::new(0u32);
        matches!(
            SignalSender::new(&proxy, &signal),
            Err(PlatformError::RuntimeNotStarted { .. })
        )
    })
    .join()
    .expect("worker");
    assert!(
        refused,
        "SignalSender::new off the runtime thread must be refused"
    );
}
