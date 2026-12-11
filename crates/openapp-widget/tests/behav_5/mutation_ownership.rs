//! Mutation policy differs from reads: reject duplicates, never replace a write.
use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_signals::SignalScope;
use openapp_test_worker::on_main;
use openapp_widget::{MutationScopeExt, MutationState};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
};
thread_local! { static TASKS: RefCell<Vec<LocalBoxFuture<'static, ()>>> = RefCell::new(Vec::new()); }
struct Capture;
impl Spawner for Capture {
    fn spawn_local(&self, f: LocalBoxFuture<'static, ()>) {
        TASKS.with(|t| t.borrow_mut().push(f));
    }
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send>) {
        unreachable!()
    }
}
fn setup() {
    TASKS.with(|t| t.borrow_mut().clear());
    install_spawner(Arc::new(Capture));
}
fn poll(i: usize) -> Poll<()> {
    let mut f = TASKS.with(|t| std::mem::replace(&mut t.borrow_mut()[i], Box::pin(async {})));
    let p = f.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    if p.is_pending() {
        TASKS.with(|t| t.borrow_mut()[i] = f);
    }
    p
}
#[test]
fn duplicates_are_rejected_before_poll_and_while_suspended() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let ready = Rc::new(Cell::new(false));
        let task = owner.mutation({
            let ready = ready.clone();
            move |n: u32| {
                let ready = ready.clone();
                std::future::poll_fn(move |_| {
                    if ready.get() {
                        Poll::Ready(Ok::<_, String>(n))
                    } else {
                        Poll::Pending
                    }
                })
            }
        });
        assert!(task.submit(1));
        assert!(!task.submit(2));
        assert!(poll(0).is_pending());
        assert!(!task.submit(3));
        ready.set(true);
        assert!(poll(0).is_ready());
        assert_eq!(task.state_signal().get(), MutationState::Succeeded(1));
        assert!(task.submit(4));
        assert!(poll(1).is_ready());
        assert_eq!(task.state_signal().get(), MutationState::Succeeded(4));
    });
}
#[test]
fn screen_disposal_does_not_cancel_application_save() {
    on_main(|| {
        setup();
        let app = SignalScope::new();
        let screen = SignalScope::new();
        let task = app.mutation(|n| async move { Ok::<_, String>(n) });
        assert!(screen.run(|| task.submit(7)));
        drop(screen);
        assert!(poll(0).is_ready());
        assert_eq!(task.state_signal().get(), MutationState::Succeeded(7));
    });
}
#[test]
fn retired_owner_rejects_submission_and_prevents_unpolled_write() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let calls = Rc::new(Cell::new(0));
        let task = owner.mutation({
            let calls = calls.clone();
            move |()| {
                calls.set(calls.get() + 1);
                async { Ok::<_, String>(()) }
            }
        });
        assert!(task.submit(()));
        drop(owner);
        assert!(poll(0).is_ready());
        assert_eq!(calls.get(), 0);
        assert!(!task.submit(()));
        assert_eq!(task.state_signal().get(), MutationState::Retired);
    });
}
#[test]
fn failure_can_be_retried_without_replacing_payload() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let task = owner.mutation(|n| async move {
            if n == 1 {
                Err("offline".to_string())
            } else {
                Ok(n)
            }
        });
        assert!(task.submit(1));
        assert!(poll(0).is_ready());
        assert_eq!(
            task.state_signal().get(),
            MutationState::Failed("offline".into())
        );
        assert!(task.submit(2));
        assert!(poll(1).is_ready());
        assert_eq!(task.state_signal().get(), MutationState::Succeeded(2));
    });
}

#[test]
fn dropping_control_handles_does_not_drop_owned_write() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let calls = Rc::new(Cell::new(0));
        let task = owner.mutation({
            let calls = calls.clone();
            move |()| {
                let calls = calls.clone();
                async move {
                    calls.set(calls.get() + 1);
                    Ok::<_, String>(())
                }
            }
        });
        assert!(task.submit(()));
        drop(task);
        assert!(poll(0).is_ready());
        assert_eq!(calls.get(), 1);
    });
}
#[test]
fn panic_releases_busy_gate_and_records_unknown_outcome() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let task = owner.mutation(|()| async {
            panic!("write failed unexpectedly");
            #[allow(unreachable_code)]
            Ok::<_, String>(())
        });
        assert!(task.submit(()));
        assert!(poll(0).is_ready());
        assert!(!task.pending_signal().get());
        assert_eq!(task.state_signal().get(), MutationState::Interrupted);
    });
}
#[test]
fn disposal_during_ready_poll_cannot_publish_success() {
    on_main(|| {
        setup();
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let task = owner.borrow().as_ref().unwrap().mutation({
            let owner = owner.clone();
            move |()| {
                let owner = owner.clone();
                async move {
                    owner.borrow_mut().take();
                    Ok::<_, String>(())
                }
            }
        });
        assert!(task.submit(()));
        assert!(poll(0).is_ready());
        assert_eq!(task.state_signal().get(), MutationState::Retired);
    });
}

#[test]
fn retirement_cancels_suspended_continuation() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let ready = Rc::new(Cell::new(false));
        let completions = Rc::new(Cell::new(0));
        let task = owner.mutation({
            let ready = ready.clone();
            let completions = completions.clone();
            move |()| {
                let ready = ready.clone();
                let completions = completions.clone();
                async move {
                    std::future::poll_fn(move |_| {
                        if ready.get() {
                            Poll::Ready(())
                        } else {
                            Poll::Pending
                        }
                    })
                    .await;
                    completions.set(completions.get() + 1);
                    Ok::<_, String>(())
                }
            }
        });
        assert!(task.submit(()));
        assert!(poll(0).is_pending());
        drop(owner);
        ready.set(true);
        assert!(poll(0).is_ready());
        assert_eq!(completions.get(), 0);
        assert_eq!(task.state_signal().get(), MutationState::Retired);
    });
}
