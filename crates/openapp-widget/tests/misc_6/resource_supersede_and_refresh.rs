//! A scoped resource's superseded request is CANCELLED at its next await (never
//! polled past it, so its result is never written), and a periodic
//! `auto_refresh` keeps the prior value visible (`Ready(v) -> Reloading(v)`),
//! never blanking it to `Loading`.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::num::NonZeroU64;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use openapp_widget::{scoped_resource, Loadable, Runtime};

thread_local! {
    static CAPTURED: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

struct CaptureSpawner;
impl Spawner for CaptureSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        CAPTURED.with(|c| c.borrow_mut().push(fut));
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("no blocking work here");
    }
}

fn captured() -> usize {
    CAPTURED.with(|c| c.borrow().len())
}

/// Poll the captured future `i` once; `true` when it completed.
fn poll_once(i: usize) -> bool {
    let mut fut = CAPTURED.with(|c| std::mem::replace(&mut c.borrow_mut()[i], Box::pin(async {})));
    let done = matches!(
        fut.as_mut().poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(())
    );
    if !done {
        CAPTURED.with(|c| c.borrow_mut()[i] = fut);
    }
    done
}

/// Pending exactly once, then ready.
struct YieldOnce(bool);
impl Future for YieldOnce {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            Poll::Ready(())
        } else {
            self.0 = true;
            Poll::Pending
        }
    }
}

#[test]
fn a_superseded_request_is_cancelled_at_its_next_await() {
    on_main(|| {
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());
        let past_await = Rc::new(Cell::new(0u32));
        let scope = SignalScope::new();
        let (key, read) = scope.run(|| {
            let key = Signal::new(1u32);
            let source = key.clone();
            let past = Rc::clone(&past_await);
            let read = scoped_resource(
                move || source.get(),
                move |k: u32| {
                    let past = Rc::clone(&past);
                    async move {
                        YieldOnce(false).await;
                        past.set(past.get() + 1);
                        Ok::<u32, String>(k)
                    }
                },
            );
            (key, read)
        });
        assert_eq!(captured(), 1, "the first request starts");
        assert!(!poll_once(0), "the first request suspends at its await");

        key.set(2);
        SignalRuntime::flush();
        assert_eq!(captured(), 2, "a source change starts a new request");

        let _ = poll_once(0);
        assert_eq!(
            past_await.get(),
            0,
            "the superseded request must not run past its await"
        );
        assert!(!poll_once(1));
        assert!(poll_once(1), "the current request completes");
        assert_eq!(past_await.get(), 1);
        assert_eq!(read.state_signal().get(), Loadable::Ready(2));

        let doc = include_str!("../../src/scoped_resource.rs");
        assert!(
            doc.contains("cancelled at its next await"),
            "the ScopedResource rustdoc states that a superseded request is cancelled at its \
             next await and never publishes"
        );
        drop(scope);
    });
}

#[test]
fn auto_refresh_keeps_the_prior_value_visible() {
    on_main(|| {
        install_spawner(Arc::new(CaptureSpawner));
        CAPTURED.with(|c| c.borrow_mut().clear());
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let start = Instant::now();
        let (read, _refresh) = runtime.scope_run(|| {
            let read = scoped_resource(|| (), |()| async { Ok::<u32, String>(1) });
            let refresh = read.auto_refresh(Some(Duration::from_millis(100)));
            (read, refresh)
        });
        assert!(poll_once(0), "the first request completes");
        assert_eq!(read.state_signal().get(), Loadable::Ready(1));

        let _ = runtime.advance_intervals_at(start + Duration::from_millis(150));
        SignalRuntime::flush();
        assert!(captured() >= 2, "the refresh tick started a request");
        assert_eq!(
            read.state_signal().get(),
            Loadable::Reloading(1),
            "an auto-refresh tick must keep the prior value (Reloading), not blank it to Loading"
        );
    });
}
