//! `auto_refresh` with a request that takes longer than the period. A tick that
//! arrives while a request is still running leaves that request alone: starting
//! a new one would cancel it, so no result would ever arrive.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{scoped_resource, Loadable, Runtime};

thread_local! {
    static RUNNING: std::cell::RefCell<Vec<LocalBoxFuture<'static, ()>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

struct HeldSpawner;
impl Spawner for HeldSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        RUNNING.with(|running| running.borrow_mut().push(fut));
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("no blocking work here");
    }
}

/// Poll every running request once and forget the finished ones.
fn poll_all() {
    let mut running = RUNNING.with(|running| std::mem::take(&mut *running.borrow_mut()));
    running.retain_mut(|fut| {
        fut.as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
            .is_pending()
    });
    RUNNING.with(|slot| {
        // Requests started while polling run after the ones that were there.
        running.append(&mut slot.borrow_mut());
        *slot.borrow_mut() = running;
    });
}

#[test]
fn a_request_slower_than_the_period_still_delivers() {
    on_main(|| {
        install_spawner(Arc::new(HeldSpawner));
        RUNNING.with(|running| running.borrow_mut().clear());
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let start = Instant::now();
        let period = Duration::from_millis(100);
        // The clock the requests read: each one needs 250 ms.
        let clock = Rc::new(Cell::new(Duration::ZERO));
        let started = Rc::new(Cell::new(0u32));
        let (source, read, _refresh) = runtime.scope_run(|| {
            let source = Signal::new(1u32);
            let key = source.clone();
            let (clock, started) = (Rc::clone(&clock), Rc::clone(&started));
            let read = scoped_resource(
                move || key.get(),
                move |key| {
                    let clock = Rc::clone(&clock);
                    let due = clock.get() + Duration::from_millis(250);
                    started.set(started.get() + 1);
                    let answer = key * 1000 + started.get();
                    async move {
                        std::future::poll_fn(|_| match clock.get() >= due {
                            true => std::task::Poll::Ready(()),
                            false => std::task::Poll::Pending,
                        })
                        .await;
                        Ok::<u32, String>(answer)
                    }
                },
            );
            let refresh = read.auto_refresh(Some(period));
            (source, read, refresh)
        });
        let advance_to = |ms: u64| {
            for at in (clock.get().as_millis() as u64 / 10 + 1)..=(ms / 10) {
                let now = Duration::from_millis(at * 10);
                clock.set(now);
                let _ = runtime.advance_intervals_at(start + now);
                SignalRuntime::flush();
                poll_all();
                SignalRuntime::flush();
            }
        };

        advance_to(200);
        assert_eq!(read.state_signal().peek(), Loadable::Loading);
        assert_eq!(started.get(), 1, "a tick leaves the running request alone");
        advance_to(290);
        assert_eq!(
            read.state_signal().peek(),
            Loadable::Ready(1001),
            "the first request delivers although two ticks passed while it ran"
        );

        advance_to(1500);
        assert_eq!(
            read.latest_signal().peek().map(|answer| answer > 1001),
            Some(true),
            "later ticks keep refreshing"
        );

        // A changed source still replaces the request that runs.
        source.set(2);
        advance_to(2000);
        assert_eq!(read.latest_signal().peek().map(|a| a / 1000), Some(2));
    });
}
