//! Lower-tier semantic deadlines must follow the harness, without sleeps.
use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::{headless::HeadlessHarness, App, EventResult, UiEvent, WindowId};
use openapp_text::{BytePos, EditHistory, TextModel};
use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll, Waker},
    time::Duration,
};
struct Blank;
impl App for Blank {
    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
    fn window_needs_redraw(&self, _: WindowId) -> bool {
        false
    }
}
#[test]
fn the_undo_typing_boundary_uses_elapsed_harness_time() {
    let mut h = HeadlessHarness::new(
        Blank,
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    let mut text = EditHistory::new(openapp_text::GapBuffer::new());
    text.set_coalesce_typing(true);
    text.replace(BytePos(0)..BytePos(0), "a").unwrap();
    h.advance(Duration::from_millis(999));
    text.replace(BytePos(1)..BytePos(1), "b").unwrap();
    assert_eq!(
        text.undo_depth(),
        1,
        "edits inside the typing window coalesce"
    );
    h.advance(Duration::from_millis(1000));
    text.replace(BytePos(2)..BytePos(2), "c").unwrap();
    assert_eq!(
        text.undo_depth(),
        2,
        "one synthetic second must end the typing run"
    );
}
#[test]
fn an_async_timer_is_ready_at_its_harness_deadline_without_wall_time() {
    let mut h = HeadlessHarness::new(
        Blank,
        Size {
            width: 16.0,
            height: 16.0,
        },
    );
    let mut timer = openapp_async::Timer::after(Duration::from_secs(30));
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(Pin::new(&mut timer).poll(&mut cx), Poll::Pending);
    h.advance(Duration::from_secs(29));
    assert_eq!(
        Pin::new(&mut timer).poll(&mut cx),
        Poll::Pending,
        "never early"
    );
    h.advance(Duration::from_secs(1));
    assert_eq!(
        Pin::new(&mut timer).poll(&mut cx),
        Poll::Ready(()),
        "no real sleep or forced future deadline"
    );
}

#[derive(Default)]
struct WakeCount(std::sync::atomic::AtomicUsize);
impl std::task::Wake for WakeCount {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn wake_by_ref(self: &std::sync::Arc<Self>) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}
#[test]
fn advancing_one_domain_cannot_fire_another_domains_timer() {
    let a = openapp_platform::clock_scope::ClockOwner::new();
    let mut timer_a = openapp_async::Timer::after(Duration::from_secs(30));
    let b = openapp_platform::clock_scope::ClockOwner::new();
    let mut timer_b = openapp_async::Timer::after(Duration::from_secs(30));
    let count_a = std::sync::Arc::new(WakeCount::default());
    let count_b = std::sync::Arc::new(WakeCount::default());
    let wa = Waker::from(count_a.clone());
    let wb = Waker::from(count_b.clone());
    assert_eq!(
        Pin::new(&mut timer_a).poll(&mut Context::from_waker(&wa)),
        Poll::Pending
    );
    assert_eq!(
        Pin::new(&mut timer_b).poll(&mut Context::from_waker(&wb)),
        Poll::Pending
    );
    b.advance(Duration::from_secs(30));
    assert_eq!(count_a.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(
        count_b.0.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "advance must deliver the wake itself"
    );
    assert_eq!(
        Pin::new(&mut timer_a).poll(&mut Context::from_waker(&wa)),
        Poll::Pending
    );
    assert_eq!(
        Pin::new(&mut timer_b).poll(&mut Context::from_waker(&wb)),
        Poll::Ready(())
    );
    a.advance(Duration::from_secs(30));
    assert_eq!(count_a.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(
        Pin::new(&mut timer_a).poll(&mut Context::from_waker(&wa)),
        Poll::Ready(())
    );
}
#[test]
fn cross_thread_polling_keeps_the_originating_clock() {
    let owner = openapp_platform::clock_scope::ClockOwner::new();
    let timer = openapp_async::Timer::after(Duration::from_secs(30));
    let (armed_tx, armed_rx) = std::sync::mpsc::channel();
    let (advance_tx, advance_rx) = std::sync::mpsc::channel();
    let count = std::sync::Arc::new(WakeCount::default());
    let other_count = count.clone();
    let thread = std::thread::spawn(move || {
        let unrelated = openapp_platform::clock_scope::ClockOwner::new();
        unrelated.advance(Duration::from_secs(3600));
        let mut timer = timer;
        let waker = Waker::from(other_count);
        let mut cx = Context::from_waker(&waker);
        assert_eq!(
            Pin::new(&mut timer).poll(&mut cx),
            Poll::Pending,
            "polling thread cannot substitute its clock"
        );
        armed_tx.send(()).unwrap();
        advance_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(Pin::new(&mut timer).poll(&mut cx), Poll::Ready(()));
    });
    armed_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    owner.advance(Duration::from_secs(30));
    assert_eq!(count.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    advance_tx.send(()).unwrap();
    thread.join().unwrap();
}
#[test]
fn repeated_polls_dedupe_and_drop_cancels_immediately() {
    let owner = openapp_platform::clock_scope::ClockOwner::new();
    let count = std::sync::Arc::new(WakeCount::default());
    let waker = Waker::from(count.clone());
    let base_refs = std::sync::Arc::strong_count(&count);
    {
        let mut timer = openapp_async::Timer::after(Duration::from_secs(30));
        for _ in 0..100 {
            assert_eq!(
                Pin::new(&mut timer).poll(&mut Context::from_waker(&waker)),
                Poll::Pending
            );
        }
        assert_eq!(
            std::sync::Arc::strong_count(&count),
            base_refs + 1,
            "one live registration"
        );
    }
    assert_eq!(
        std::sync::Arc::strong_count(&count),
        base_refs,
        "cancel releases the waker immediately"
    );
    owner.advance(Duration::from_secs(60));
    assert_eq!(count.0.load(std::sync::atomic::Ordering::SeqCst), 0);
}
#[test]
fn replacing_the_waker_and_advancing_twice_wakes_only_the_new_task_once() {
    let owner = openapp_platform::clock_scope::ClockOwner::new();
    let old = std::sync::Arc::new(WakeCount::default());
    let new = std::sync::Arc::new(WakeCount::default());
    let old_waker = Waker::from(old.clone());
    let new_waker = Waker::from(new.clone());
    let mut timer = openapp_async::Timer::after(Duration::from_secs(30));
    assert_eq!(
        Pin::new(&mut timer).poll(&mut Context::from_waker(&old_waker)),
        Poll::Pending
    );
    assert_eq!(
        Pin::new(&mut timer).poll(&mut Context::from_waker(&new_waker)),
        Poll::Pending
    );
    owner.advance(Duration::from_secs(30));
    owner.advance(Duration::from_secs(30));
    assert_eq!(old.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert_eq!(new.0.load(std::sync::atomic::Ordering::SeqCst), 1);
}
#[test]
fn advancing_time_wakes_a_real_executor_task() {
    std::thread::spawn(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = openapp_platform::clock_scope::ClockOwner::new();
        let timer = openapp_async::Timer::after(Duration::from_secs(30));
        let done = std::rc::Rc::new(std::cell::Cell::new(false));
        let observed = done.clone();
        let _task = openapp_async::spawn_local(async move {
            timer.await;
            observed.set(true);
        });
        openapp_async::drain_main_thread_queue();
        assert!(!done.get());
        owner.advance(Duration::from_secs(30));
        openapp_async::drain_main_thread_queue();
        assert!(
            done.get(),
            "the real executor receives the deadline wake without a manual Future::poll"
        );
    })
    .join()
    .unwrap();
}

#[test]
fn dropping_owners_in_either_order_never_rebinds_a_captured_timer() {
    for reverse in [false, true] {
        let a = openapp_platform::clock_scope::ClockOwner::new();
        let mut timer = openapp_async::Timer::after(Duration::from_secs(30));
        let b = openapp_platform::clock_scope::ClockOwner::new();
        let count = std::sync::Arc::new(WakeCount::default());
        let waker = Waker::from(count.clone());
        assert_eq!(
            Pin::new(&mut timer).poll(&mut Context::from_waker(&waker)),
            Poll::Pending
        );
        if reverse {
            drop(b);
            drop(a);
        } else {
            drop(a);
            drop(b);
        }
        assert_eq!(openapp_platform::clock::override_now(), None);
        let unrelated = openapp_platform::clock_scope::ClockOwner::new();
        unrelated.advance(Duration::from_secs(3600));
        assert_eq!(
            Pin::new(&mut timer).poll(&mut Context::from_waker(&waker)),
            Poll::Pending
        );
        assert_eq!(count.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}
#[test]
fn completed_timers_stay_ready_even_if_the_owner_is_explicitly_rewound() {
    let owner = openapp_platform::clock_scope::ClockOwner::new();
    let start = owner.now();
    let mut timer = openapp_async::Timer::after(Duration::from_secs(30));
    owner.advance(Duration::from_secs(30));
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(Pin::new(&mut timer).poll(&mut cx), Poll::Ready(()));
    owner.set(start);
    assert_eq!(Pin::new(&mut timer).poll(&mut cx), Poll::Ready(()));
}
