//! `ScopedTask::cancel` cancels a run in flight and nothing else: with no run
//! to cancel, the last outcome stays, and `replace` still starts a run.
use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_signals::SignalScope;
use openapp_test_worker::on_main;
use openapp_widget::{
    MutationScopeExt, ProgressDelivery, ProgressSender, TaskPhase, TaskScopeExt, TaskState,
};
use std::{
    cell::RefCell,
    sync::Arc,
    task::{Context, Poll, Waker},
};

thread_local! {
    static TASKS: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}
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
fn poll(i: usize) -> Poll<()> {
    let mut f = TASKS.with(|q| std::mem::replace(&mut q.borrow_mut()[i], Box::pin(async {})));
    let p = f.as_mut().poll(&mut Context::from_waker(Waker::noop()));
    if p.is_pending() {
        TASKS.with(|q| q.borrow_mut()[i] = f);
    }
    p
}

#[test]
fn cancel_before_any_run_leaves_the_task_idle() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let task = owner.task(
            ProgressDelivery::Latest,
            |n: u32, _: ProgressSender<()>| async move { Ok::<u32, String>(n) },
            |()| {},
        );
        task.cancel();
        assert_eq!(task.state_signal().peek(), TaskState::Idle);
        assert_eq!(task.phase_signal().peek(), TaskPhase::Idle);
        assert!(!task.pending_signal().peek());
    });
}

#[test]
fn cancel_after_a_finished_run_keeps_its_outcome() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let task = owner.task(
            ProgressDelivery::Latest,
            |n: u32, _: ProgressSender<()>| async move {
                if n == 0 {
                    Err("zero".to_owned())
                } else {
                    Ok(n)
                }
            },
            |()| {},
        );
        assert!(task.submit(7));
        assert!(poll(0).is_ready());
        task.cancel();
        assert_eq!(task.state_signal().peek(), TaskState::Succeeded(7));
        assert_eq!(task.phase_signal().peek(), TaskPhase::Succeeded);

        assert!(task.submit(0));
        assert!(poll(1).is_ready());
        task.cancel();
        assert_eq!(
            task.state_signal().peek(),
            TaskState::Failed("zero".to_owned())
        );
        assert_eq!(task.phase_signal().peek(), TaskPhase::Failed);
    });
}

#[test]
fn cancel_still_cancels_a_run_in_flight_and_replace_starts_from_any_state() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let task = owner.task(
            ProgressDelivery::Latest,
            |n: u32, _: ProgressSender<()>| async move {
                if n == 99 {
                    std::future::pending::<()>().await;
                }
                Ok::<u32, String>(n)
            },
            |()| {},
        );
        // From Idle: no intermediate Cancelled outcome, the run starts.
        assert!(task.replace(99));
        assert_eq!(task.phase_signal().peek(), TaskPhase::Running);
        assert!(poll(0).is_pending());
        task.cancel();
        assert_eq!(task.state_signal().peek(), TaskState::Cancelled);
        assert_eq!(task.phase_signal().peek(), TaskPhase::Cancelled);
        assert!(!task.pending_signal().peek());
        // A second cancel has nothing to cancel.
        task.cancel();
        assert_eq!(task.phase_signal().peek(), TaskPhase::Cancelled);
        // From Cancelled, and then from Succeeded.
        assert!(task.replace(1));
        assert!(poll(1).is_ready());
        assert_eq!(task.state_signal().peek(), TaskState::Succeeded(1));
        assert!(task.replace(2));
        assert!(poll(2).is_ready());
        assert_eq!(task.state_signal().peek(), TaskState::Succeeded(2));
    });
}

/// A mutation has no cancel door: an accepted write ends early only when its
/// scope is disposed, which sheds the future at its next await.
#[test]
fn a_mutation_in_flight_stops_only_with_its_scope() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let finished = std::rc::Rc::new(std::cell::Cell::new(false));
        let save = owner.mutation({
            let finished = finished.clone();
            move |n: u32| {
                let finished = finished.clone();
                async move {
                    std::future::pending::<()>().await;
                    finished.set(true);
                    Ok::<u32, String>(n)
                }
            }
        });
        assert!(save.submit(3));
        assert!(poll(0).is_pending());
        assert!(
            !save.submit(4),
            "a second write is refused, never a replacement"
        );
        assert_eq!(save.phase_signal().peek(), TaskPhase::Running);
        drop(owner);
        assert_eq!(save.phase_signal().peek(), TaskPhase::Retired);
        assert_eq!(save.state_signal().peek(), TaskState::Retired);
        assert!(poll(0).is_ready(), "the retired write is shed at its await");
        assert!(!finished.get());
        assert!(!save.submit(5), "a retired owner accepts nothing");
    });
}
