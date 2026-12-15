//! Contract tests deliberately control polling and worker delivery.
use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_signals::{ScopeContext, SignalScope};
use openapp_test_worker::on_main;
use openapp_widget::{
    ProgressDelivery, ProgressSendError, ProgressSender, TaskScopeExt, TaskState,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
};
thread_local! {static TASKS:RefCell<Vec<LocalBoxFuture<'static,()>>>=RefCell::new(Vec::new());}
struct Capture;
impl Spawner for Capture {
    fn spawn_local(&self, f: LocalBoxFuture<'static, ()>) {
        TASKS.with(|q| q.borrow_mut().push(f));
    }
    fn spawn_blocking(&self, f: Box<dyn FnOnce() + Send>) {
        std::thread::spawn(f);
    }
}
fn setup() {
    TASKS.with(|q| q.borrow_mut().clear());
    install_spawner(Arc::new(Capture));
}

#[test]
fn terminal_consumer_admits_before_releasing_busy_and_cannot_lose_a_batch() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let accepted = Rc::new(RefCell::new(Vec::new()));
        let out = accepted.clone();
        let task = owner.task_with_completion(
            ProgressDelivery::Ordered(1),
            |input: u32, _: ProgressSender<()>| async move { input },
            |_| {},
            move |value| {
                out.borrow_mut().push(value);
                Ok::<_, String>(())
            },
        );
        assert!(task.submit(1));
        assert!(!task.submit(99));
        assert!(poll(0).is_ready());
        assert_eq!(*accepted.borrow(), vec![1]);
        assert!(!task.pending_signal().peek());
        assert!(task.submit(2));
        assert!(poll(1).is_ready());
        assert_eq!(*accepted.borrow(), vec![1, 2]);
    });
}
#[test]
fn retiring_during_ready_poll_prevents_terminal_consumption() {
    on_main(|| {
        setup();
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let weak = Rc::downgrade(&owner);
        let accepted = Rc::new(Cell::new(false));
        let out = accepted.clone();
        let task = owner.borrow().as_ref().unwrap().task_with_completion(
            ProgressDelivery::Ordered(1),
            move |(), _: ProgressSender<()>| {
                let weak = weak.clone();
                async move {
                    weak.upgrade().unwrap().borrow_mut().take();
                    1
                }
            },
            |_| {},
            move |_| {
                out.set(true);
                Ok::<_, String>(())
            },
        );
        task.submit(());
        assert!(poll(0).is_ready());
        assert!(!accepted.get());
        assert_eq!(
            task.phase_signal().peek(),
            openapp_widget::TaskPhase::Retired
        );
    });
}
#[test]
fn terminal_consumer_retiring_owner_keeps_retired_state() {
    on_main(|| {
        setup();
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let weak = Rc::downgrade(&owner);
        let task = owner.borrow().as_ref().unwrap().task_with_completion(
            ProgressDelivery::Ordered(1),
            |(), _: ProgressSender<()>| async {},
            |_| {},
            move |_| {
                weak.upgrade().unwrap().borrow_mut().take();
                Ok::<_, String>(())
            },
        );
        task.submit(());
        assert!(poll(0).is_ready());
        assert_eq!(task.state_signal().peek(), TaskState::Retired);
        assert!(!task.submit(()));
    });
}
fn poll(i: usize) -> Poll<()> {
    let mut f = TASKS.with(|q| std::mem::replace(&mut q.borrow_mut()[i], Box::pin(async {})));
    let p = f.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    if p.is_pending() {
        TASKS.with(|q| q.borrow_mut()[i] = f);
    }
    p
}
#[test]
fn ordered_backpressure_and_final_chunk_precede_completion() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let received = Rc::new(RefCell::new(Vec::new()));
        let task = owner.task(
            ProgressDelivery::Ordered(2),
            |(), p: ProgressSender<u32>| async move {
                for i in 0..5 {
                    p.send(i).await.unwrap();
                }
                Ok::<_, String>(9)
            },
            {
                let received = received.clone();
                move |v| received.borrow_mut().push(v)
            },
        );
        assert!(task.submit(()));
        assert!(!task.submit(()));
        assert!(poll(0).is_pending());
        assert!(received.borrow().is_empty());
        assert!(poll(0).is_pending());
        assert_eq!(*received.borrow(), vec![0, 1]);
        assert!(poll(0).is_ready());
        assert_eq!(*received.borrow(), vec![0, 1, 2, 3, 4]);
        assert_eq!(task.state_signal().get(), TaskState::Succeeded(9));
    });
}
#[test]
fn latest_coalesces_and_retained_senders_close_after_completion() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let sender = Rc::new(RefCell::new(None));
        let task = owner.task(
            ProgressDelivery::Latest,
            {
                let sender = sender.clone();
                move |(), p: ProgressSender<u32>| {
                    *sender.borrow_mut() = Some(p.clone());
                    async move {
                        for i in 0..100 {
                            p.try_send(i).unwrap();
                        }
                        Ok::<_, String>(())
                    }
                }
            },
            {
                let seen = seen.clone();
                move |v| seen.borrow_mut().push(v)
            },
        );
        task.submit(());
        assert!(poll(0).is_ready());
        assert_eq!(*seen.borrow(), vec![99]);
        assert!(matches!(
            sender.borrow().as_ref().unwrap().try_send(100),
            Err(ProgressSendError::Closed(100))
        ));
    });
}
#[test]
fn replacement_closes_old_producer_and_discards_queued_progress() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let senders = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::new(RefCell::new(Vec::new()));
        let task = owner.task(
            ProgressDelivery::Ordered(1),
            {
                let senders = senders.clone();
                move |(), p: ProgressSender<u32>| {
                    senders.borrow_mut().push(p);
                    std::future::pending::<Result<(), String>>()
                }
            },
            {
                let seen = seen.clone();
                move |v| seen.borrow_mut().push(v)
            },
        );
        task.submit(());
        assert!(poll(0).is_pending());
        senders.borrow()[0].try_send(1).unwrap();
        assert!(task.replace(()));
        assert!(senders.borrow()[0].is_closed());
        assert!(poll(0).is_ready());
        assert!(poll(1).is_pending());
        assert!(seen.borrow().is_empty());
        senders.borrow()[1].try_send(2).unwrap();
        assert!(poll(1).is_pending());
        assert_eq!(*seen.borrow(), vec![2]);
        task.cancel();
        assert!(!task.pending_signal().get());
        assert_eq!(task.state_signal().get(), TaskState::Cancelled);
    });
}
#[test]
fn retirement_wakes_blocked_worker_and_prevents_unpolled_start() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let sender = Rc::new(RefCell::new(None));
        let task = owner.task(
            ProgressDelivery::Ordered(1),
            {
                let sender = sender.clone();
                move |(), p: ProgressSender<u32>| {
                    *sender.borrow_mut() = Some(p);
                    std::future::pending::<Result<(), String>>()
                }
            },
            |_| {},
        );
        task.submit(());
        assert!(poll(0).is_pending());
        let p = sender.borrow().as_ref().unwrap().clone();
        p.try_send(1).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            tx.send(()).unwrap();
            p.send_blocking(2)
        });
        rx.recv().unwrap();
        drop(owner);
        assert_eq!(worker.join().unwrap(), Err(2));
        assert_eq!(task.state_signal().get(), TaskState::Retired);
        assert!(!task.submit(()));
        assert!(poll(0).is_ready());
        let owner = SignalScope::new();
        let called = Rc::new(Cell::new(false));
        let task = owner.task(
            ProgressDelivery::Latest,
            {
                let called = called.clone();
                move |(), _: ProgressSender<()>| {
                    called.set(true);
                    async { Ok::<_, String>(()) }
                }
            },
            |_| {},
        );
        task.submit(());
        drop(owner);
        assert!(poll(1).is_ready());
        assert!(!called.get());
    });
}
#[test]
fn producer_failure_drains_progress_and_allows_retry() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let task = owner.task(
            ProgressDelivery::Latest,
            |fail, p: ProgressSender<u32>| async move {
                p.send(7).await.unwrap();
                if fail {
                    Err("offline".to_string())
                } else {
                    Ok(())
                }
            },
            {
                let seen = seen.clone();
                move |v| seen.borrow_mut().push(v)
            },
        );
        task.submit(true);
        assert!(poll(0).is_ready());
        assert_eq!(*seen.borrow(), vec![7]);
        assert_eq!(
            task.state_signal().get(),
            TaskState::Failed("offline".into())
        );
        assert!(task.submit(false));
        assert!(poll(1).is_ready());
        assert_eq!(task.state_signal().get(), TaskState::Succeeded(()));
    });
}
#[test]
fn progress_can_retire_owner_during_final_delivery() {
    on_main(|| {
        setup();
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let weak = Rc::downgrade(&owner);
        let task = owner.borrow().as_ref().unwrap().task(
            ProgressDelivery::Ordered(2),
            |(), p: ProgressSender<u32>| async move {
                p.send(1).await.unwrap();
                p.send(2).await.unwrap();
                Ok::<_, String>(())
            },
            move |_| {
                weak.upgrade().unwrap().borrow_mut().take();
                assert!(
                    ScopeContext::current().is_none(),
                    "a retired stack frame cannot own newly registered work"
                );
            },
        );
        task.submit(());
        assert!(poll(0).is_ready());
        assert_eq!(task.state_signal().get(), TaskState::Retired);
    });
}
#[test]
fn handles_do_not_own_work_and_every_poll_and_callback_has_owner() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let turns = Rc::new(Cell::new(0));
        let task = owner.task(
            ProgressDelivery::Latest,
            {
                let turns = turns.clone();
                move |(), p: ProgressSender<u32>| {
                    assert!(ScopeContext::current().is_some());
                    let turns = turns.clone();
                    std::future::poll_fn(move |_| {
                        assert!(ScopeContext::current().is_some());
                        turns.set(turns.get() + 1);
                        if turns.get() == 1 {
                            p.try_send(1).unwrap();
                            Poll::Pending
                        } else {
                            Poll::Ready(Ok::<_, String>(()))
                        }
                    })
                }
            },
            |_| assert!(ScopeContext::current().is_some()),
        );
        let state = task.state_signal();
        task.submit(());
        drop(task);
        assert!(poll(0).is_pending());
        assert!(poll(0).is_ready());
        assert_eq!(state.get(), TaskState::Succeeded(()));
    });
}
#[test]
fn panic_closes_progress_and_releases_busy() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let sender = Rc::new(RefCell::new(None));
        let task = owner.task(
            ProgressDelivery::Latest,
            {
                let sender = sender.clone();
                move |(), p: ProgressSender<u32>| {
                    *sender.borrow_mut() = Some(p);
                    async {
                        panic!("producer panic");
                        #[allow(unreachable_code)]
                        Ok::<_, String>(())
                    }
                }
            },
            |_| {},
        );
        task.submit(());
        assert!(poll(0).is_ready());
        assert_eq!(task.state_signal().get(), TaskState::Interrupted);
        assert!(!task.pending_signal().get());
        assert!(sender.borrow().as_ref().unwrap().is_closed());
    });
}

#[test]
fn polling_under_an_effect_does_not_capture_async_reads_as_parent_dependencies() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let source = openapp_signals::Signal::new(0u32);
        let parent_runs = Rc::new(Cell::new(0));
        let nested_runs = Rc::new(Cell::new(0));
        let task = owner.task(
            ProgressDelivery::Latest,
            {
                let source = source.clone();
                let nested_runs = nested_runs.clone();
                move |(), p: ProgressSender<()>| {
                    let source = source.clone();
                    let nested_runs = nested_runs.clone();
                    async move {
                        let _ = source.get();
                        openapp_signals::effect(move || {
                            let _ = source.get();
                            nested_runs.set(nested_runs.get() + 1);
                        });
                        p.send(()).await.unwrap();
                        Ok::<_, String>(())
                    }
                }
            },
            {
                let source = source.clone();
                move |_| {
                    let _ = source.get();
                }
            },
        );
        task.submit(());
        let parent = owner.run(|| {
            openapp_signals::guarded_effect({
                let parent_runs = parent_runs.clone();
                move || {
                    parent_runs.set(parent_runs.get() + 1);
                    if parent_runs.get() == 1 {
                        assert!(poll(0).is_ready());
                    }
                }
            })
        });
        source.set(1);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(parent_runs.get(), 1);
        assert_eq!(
            nested_runs.get(),
            2,
            "nested effects retain their own tracking"
        );
        drop(parent);
    });
}

#[test]
fn real_executor_wakes_for_bounded_worker_progress_without_a_timer() {
    on_main(|| {
        install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let task = owner.task(
            ProgressDelivery::Ordered(2),
            |(), p: ProgressSender<u32>| async move {
                openapp_async::unblock(move || {
                    for n in 0..128 {
                        p.send_blocking(n).unwrap();
                    }
                })
                .await;
                Ok::<_, String>(())
            },
            {
                let seen = seen.clone();
                move |n| seen.borrow_mut().push(n)
            },
        );
        task.submit(());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while task.pending_signal().get() && std::time::Instant::now() < deadline {
            openapp_async::drain_main_thread_queue();
            std::thread::yield_now();
        }
        assert_eq!(task.state_signal().get(), TaskState::Succeeded(()));
        assert_eq!(*seen.borrow(), (0..128).collect::<Vec<_>>());
    });
}

thread_local! {
    static REENTER: RefCell<Option<openapp_widget::ScopedTask<u32, ReentrantProgress, (), String>>> = const { RefCell::new(None) };
}
#[derive(Debug)]
struct ReentrantProgress;
impl Drop for ReentrantProgress {
    fn drop(&mut self) {
        let task = REENTER.with(|slot| slot.borrow().clone()).unwrap();
        assert!(
            task.submit(2),
            "cancel must release admission before dropping queued payloads"
        );
    }
}
#[test]
fn cancelling_payload_can_start_next_run_without_old_cleanup_stealing_it() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let sender = Rc::new(RefCell::new(None));
        let starts = Rc::new(RefCell::new(Vec::new()));
        let task = owner.task(
            ProgressDelivery::Latest,
            {
                let sender = sender.clone();
                let starts = starts.clone();
                move |input, p: ProgressSender<ReentrantProgress>| {
                    starts.borrow_mut().push(input);
                    *sender.borrow_mut() = Some(p);
                    std::future::pending::<Result<(), String>>()
                }
            },
            |_| {},
        );
        REENTER.with(|slot| *slot.borrow_mut() = Some(task.clone()));
        assert!(task.submit(1));
        assert!(poll(0).is_pending());
        sender
            .borrow()
            .as_ref()
            .unwrap()
            .try_send(ReentrantProgress)
            .unwrap();
        task.cancel();
        assert!(task.pending_signal().get());
        assert_eq!(task.state_signal().get(), TaskState::Running);
        assert!(poll(0).is_ready());
        assert!(poll(1).is_pending());
        assert_eq!(*starts.borrow(), vec![1, 2]);
        REENTER.with(|slot| slot.borrow_mut().take());
        drop(owner);
        assert_eq!(
            task.phase_signal().get(),
            openapp_widget::TaskPhase::Retired
        );
    });
}
