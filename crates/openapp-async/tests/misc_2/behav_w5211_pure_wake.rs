//! w5-211: the native wake door has no FIFO or pending-count side effect.
use openapp_async::{
    has_queued_main_thread_work, install_spawner, install_spawner_with_waker, main_thread_post,
    try_drain_main_thread_queue, try_wake_main_thread, LocalBoxFuture, Spawner,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
struct Quiet;
impl Spawner for Quiet {
    fn spawn_local(&self, _: LocalBoxFuture<'static, ()>) {}
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send + 'static>) {}
}
// SEAM-TEST-TAXONOMY: cell=ASYNC×ChannelWake; kind=ship-gate; mechanism=absent and manual proxies return false, native and foreign-thread wakes fire without jobs, and post uses the same wake implementation
#[test]
fn native_wake_and_post_share_one_waker_without_dummy_jobs() {
    assert!(!try_wake_main_thread());
    assert!(!has_queued_main_thread_work());
    install_spawner(Arc::new(Quiet));
    assert!(!try_wake_main_thread());
    assert!(try_drain_main_thread_queue());
    let wakes = Arc::new(AtomicUsize::new(0));
    let observed = wakes.clone();
    install_spawner_with_waker(Arc::new(Quiet), move || {
        observed.fetch_add(1, Ordering::SeqCst);
    });
    assert!(try_wake_main_thread());
    assert!(std::thread::spawn(try_wake_main_thread).join().unwrap());
    assert_eq!(wakes.load(Ordering::SeqCst), 2);
    assert!(!has_queued_main_thread_work());
    assert!(try_drain_main_thread_queue());
    let ran = Arc::new(AtomicUsize::new(0));
    let posted = ran.clone();
    main_thread_post(move || {
        posted.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(wakes.load(Ordering::SeqCst), 3);
    assert!(has_queued_main_thread_work());
    assert!(try_drain_main_thread_queue());
    assert_eq!(ran.load(Ordering::SeqCst), 1);
    assert!(!has_queued_main_thread_work());
}
