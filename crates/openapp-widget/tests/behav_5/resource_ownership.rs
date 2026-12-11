//! Deterministic lifecycle tests: manually poll suspended futures, never sleep.
use crate::resource_fixture;
use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_signals::SignalScope;
use openapp_test_worker::on_main;
use openapp_widget::Loadable;
use resource_fixture::OwnedRead;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
};

thread_local! {
    static TASKS: RefCell<Vec<LocalBoxFuture<'static, ()>>> = RefCell::new(Vec::new());
}
struct Capture;
impl Spawner for Capture {
    fn spawn_local(&self, future: LocalBoxFuture<'static, ()>) {
        TASKS.with(|tasks| tasks.borrow_mut().push(future));
    }
    fn spawn_blocking(&self, _: Box<dyn FnOnce() + Send>) {
        unreachable!()
    }
}
fn setup() {
    TASKS.with(|tasks| tasks.borrow_mut().clear());
    install_spawner(Arc::new(Capture));
}
fn poll(index: usize) -> Poll<()> {
    let mut future =
        TASKS.with(|tasks| std::mem::replace(&mut tasks.borrow_mut()[index], Box::pin(async {})));
    let result = future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()));
    if result.is_pending() {
        TASKS.with(|tasks| tasks.borrow_mut()[index] = future);
    }
    result
}
struct Dropped(Rc<Cell<usize>>);
impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn replacement_drops_suspended_fetch() {
    on_main(|| {
        setup();
        let dropped = Rc::new(Cell::new(0));
        let resource = OwnedRead::<u32, String>::new({
            let dropped = dropped.clone();
            move || {
                let guard = Dropped(dropped.clone());
                Box::pin(async move {
                    let _guard = guard;
                    std::future::pending::<()>().await;
                    Loadable::Ready(1)
                })
            }
        });
        assert!(poll(0).is_pending());
        resource.refetch();
        assert!(
            poll(0).is_ready(),
            "superseded suspended request must be cancelled"
        );
        assert_eq!(dropped.get(), 1);
        drop(resource);
        TASKS.with(|tasks| tasks.borrow_mut().clear());
        assert_eq!(dropped.get(), 2);
    });
}

#[test]
fn retired_resource_cannot_restart_or_change_state() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        let starts = Rc::new(Cell::new(0));
        let resource = OwnedRead::<u32, String>::new_in_scope(&scope, {
            let starts = starts.clone();
            move || {
                starts.set(starts.get() + 1);
                Box::pin(async { Loadable::Ready(7) })
            }
        });
        assert!(poll(0).is_ready());
        drop(scope);
        resource.refetch();
        resource.refetch_keep_prior();
        assert_eq!(starts.get(), 1, "retirement must prevent new work");
        assert_eq!(resource.get(), Loadable::Ready(7));
        assert!(!resource.loading_signal().get());
    });
}

use openapp_signals::{current_scope, effect, ScopeContext, Signal, SignalRuntime};
use openapp_widget::ResourceScopeExt;

#[test]
fn scope_owns_work_even_when_all_control_handles_are_dropped() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        let resource = scope.resource(|| 3, |key| async move { Ok::<_, String>(key) });
        let state = resource.state_signal();
        drop(resource);
        assert!(poll(0).is_ready());
        assert_eq!(state.get(), Loadable::Ready(3));
        drop(scope);
    });
}

#[test]
fn owner_disposed_before_first_poll_never_invokes_loader() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        let started = Rc::new(Cell::new(0));
        let resource = scope.resource(|| (), {
            let started = started.clone();
            move |_| {
                started.set(started.get() + 1);
                async { Ok::<_, String>(9) }
            }
        });
        drop(scope);
        assert!(poll(0).is_ready());
        resource.refresh();
        assert_eq!(started.get(), 0);
        assert_eq!(resource.state_signal().get(), Loadable::Loading);
        assert_eq!(TASKS.with(|tasks| tasks.borrow().len()), 1);
    });
}

#[test]
fn tracked_replacement_cancels_old_work_and_retirement_stops_tracking() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        let source = Signal::new(0);
        let dropped = Rc::new(Cell::new(0));
        let resource = scope.resource(
            {
                let source = source.clone();
                move || source.get()
            },
            {
                let dropped = dropped.clone();
                move |key| {
                    let guard = Dropped(dropped.clone());
                    async move {
                        let _guard = guard;
                        if key == 0 {
                            std::future::pending::<()>().await;
                        }
                        Ok::<_, String>(key)
                    }
                }
            },
        );
        assert!(poll(0).is_pending());
        source.set(1);
        SignalRuntime::flush();
        assert!(poll(1).is_ready());
        assert!(poll(0).is_ready());
        assert_eq!(dropped.get(), 2);
        assert_eq!(resource.state_signal().get(), Loadable::Ready(1));
        drop(scope);
        source.set(2);
        SignalRuntime::flush();
        resource.refresh();
        assert_eq!(TASKS.with(|tasks| tasks.borrow().len()), 2);
        assert_eq!(resource.state_signal().get(), Loadable::Ready(1));
    });
}

#[test]
fn async_polls_restore_owner_and_nested_listeners_retire_with_it() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let other = SignalScope::new();
        let owner_id = owner.run(current_scope);
        let source = Signal::new(0);
        let listener_runs = Rc::new(Cell::new(0));
        let resource = owner.resource(|| (), {
            let source = source.clone();
            let listener_runs = listener_runs.clone();
            move |_| {
                let source = source.clone();
                let listener_runs = listener_runs.clone();
                async move {
                    assert_eq!(current_scope(), owner_id);
                    let mut suspended = false;
                    std::future::poll_fn(move |_| {
                        if std::mem::replace(&mut suspended, true) {
                            Poll::Ready(())
                        } else {
                            Poll::Pending
                        }
                    })
                    .await;
                    assert_eq!(current_scope(), owner_id);
                    effect(move || {
                        source.get();
                        listener_runs.set(listener_runs.get() + 1);
                    });
                    Ok::<_, String>(1)
                }
            }
        });
        other.run(|| {
            let outer = current_scope();
            assert!(poll(0).is_pending());
            assert_eq!(current_scope(), outer);
            assert!(poll(0).is_ready());
            assert_eq!(current_scope(), outer);
        });
        source.set(1);
        SignalRuntime::flush();
        assert_eq!(listener_runs.get(), 2);
        let context = owner.run(|| ScopeContext::current().unwrap());
        drop(owner);
        assert!(context.try_run(|| panic!("retired context ran")).is_none());
        source.set(2);
        SignalRuntime::flush();
        assert_eq!(listener_runs.get(), 2);
        assert_eq!(resource.state_signal().get(), Loadable::Ready(1));
    });
}

#[test]
fn loader_reads_are_not_dependencies_and_failure_can_be_retried() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        let source = Signal::new(1);
        let incidental = Signal::new(10);
        let resource = scope.resource(
            {
                let source = source.clone();
                move || source.get()
            },
            {
                let incidental = incidental.clone();
                move |key| {
                    incidental.get(); // even synchronous loader construction is untracked
                    async move {
                        if key == 2 {
                            Err("missing".to_owned())
                        } else {
                            Ok(key)
                        }
                    }
                }
            },
        );
        assert!(poll(0).is_ready());
        incidental.set(11);
        SignalRuntime::flush();
        assert_eq!(TASKS.with(|tasks| tasks.borrow().len()), 1);
        source.set(2);
        SignalRuntime::flush();
        assert!(poll(1).is_ready());
        assert_eq!(
            resource.state_signal().get(),
            Loadable::Failed("missing".to_owned())
        );
        assert_eq!(resource.latest_signal().get(), Some(1));
        assert!(!resource.pending_signal().get());
        source.set(3);
        SignalRuntime::flush();
        assert!(poll(2).is_ready());
        assert_eq!(resource.state_signal().get(), Loadable::Ready(3));
        resource.refresh();
        assert!(resource.pending_signal().get());
        assert!(poll(3).is_ready());
    });
}

#[test]
fn rebuilding_a_view_retires_old_work_without_touching_new_owner() {
    on_main(|| {
        setup();
        let source = Signal::new(1); // persistent app state
        let old_scope = SignalScope::new();
        let old = old_scope.resource(
            {
                let source = source.clone();
                move || source.get()
            },
            |key| async move { Ok::<_, String>(key) },
        );
        drop(old_scope);
        let new_scope = SignalScope::new();
        let new = new_scope.resource(
            {
                let source = source.clone();
                move || source.get()
            },
            |key| async move { Ok::<_, String>(key * 10) },
        );
        assert!(poll(1).is_ready());
        assert!(poll(0).is_ready());
        assert_eq!(new.state_signal().get(), Loadable::Ready(10));
        assert_eq!(old.state_signal().get(), Loadable::Loading);
        source.set(2);
        SignalRuntime::flush();
        assert_eq!(TASKS.with(|tasks| tasks.borrow().len()), 3);
        assert!(poll(2).is_ready());
        assert_eq!(new.state_signal().get(), Loadable::Ready(20));
    });
}

#[test]
fn superseded_unpolled_request_does_not_start_loader() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        let source = Signal::new(1);
        let started = Rc::new(RefCell::new(Vec::new()));
        let read = scope.resource(
            {
                let source = source.clone();
                move || source.get()
            },
            {
                let started = started.clone();
                move |key| {
                    started.borrow_mut().push(key);
                    async move { Ok::<_, String>(key) }
                }
            },
        );
        source.set(2);
        SignalRuntime::flush();
        assert!(poll(0).is_ready());
        assert!(poll(1).is_ready());
        assert_eq!(*started.borrow(), vec![2]);
        assert_eq!(read.state_signal().get(), Loadable::Ready(2));
    });
}

#[test]
fn captured_owner_restores_outer_context_after_unwind() {
    on_main(|| {
        let owner = SignalScope::new();
        let context = owner.run(|| ScopeContext::current().unwrap());
        let outer = SignalScope::new();
        outer.run(|| {
            let before = current_scope();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                context.try_run(|| panic!("loader panicked"));
            }));
            assert!(outcome.is_err());
            assert_eq!(current_scope(), before);
        });
        assert!(ScopeContext::current().is_none());
    });
}

#[test]
fn replacement_during_ready_poll_still_rejects_old_completion() {
    on_main(|| {
        setup();
        let scope = SignalScope::new();
        let source = Signal::new(1);
        let read = scope.resource(
            {
                let source = source.clone();
                move || source.get()
            },
            {
                let source = source.clone();
                move |key| {
                    let source = source.clone();
                    async move {
                        if key == 1 {
                            source.set(2);
                            SignalRuntime::flush();
                        }
                        // No suspension: cooperative cancellation cannot stop this
                        // poll. Only the completion generation guard rejects it.
                        Ok::<_, String>(key)
                    }
                }
            },
        );
        assert!(poll(0).is_ready());
        assert_eq!(read.state_signal().get(), Loadable::Loading);
        assert_eq!(read.latest_signal().get(), None);
        assert!(poll(1).is_ready());
        assert_eq!(read.state_signal().get(), Loadable::Ready(2));
    });
}

#[test]
fn owner_retired_during_ready_poll_cannot_publish() {
    on_main(|| {
        setup();
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let read = owner.borrow().as_ref().unwrap().resource(|| (), {
            let owner = owner.clone();
            move |_| {
                let owner = owner.clone();
                async move {
                    drop(owner.borrow_mut().take());
                    Ok::<_, String>(42)
                }
            }
        });
        assert!(poll(0).is_ready());
        assert_eq!(read.state_signal().get(), Loadable::Loading);
        assert_eq!(read.latest_signal().get(), None);
    });
}

#[test]
fn retirement_and_panic_have_explicit_phase_and_clear_pending() {
    on_main(|| {
        setup();
        let owner = SignalScope::new();
        let read = owner.resource(
            || (),
            |()| async {
                panic!("read interrupted");
                #[allow(unreachable_code)]
                Ok::<_, String>(1u32)
            },
        );
        assert!(poll(0).is_ready());
        assert!(!read.pending_signal().get());
        assert_eq!(
            read.phase_signal().get(),
            openapp_widget::TaskPhase::Interrupted
        );
        drop(owner);
        assert_eq!(
            read.phase_signal().get(),
            openapp_widget::TaskPhase::Retired
        );
        let owner = SignalScope::new();
        let read = owner.resource(|| (), |()| std::future::pending::<Result<u32, String>>());
        drop(owner);
        assert!(!read.pending_signal().get());
        assert_eq!(
            read.phase_signal().get(),
            openapp_widget::TaskPhase::Retired
        );
        assert!(poll(1).is_ready());
    });
}

#[test]
fn source_retiring_its_owner_during_registration_returns_a_retired_read() {
    on_main(|| {
        setup();
        let owner = Rc::new(RefCell::new(Some(SignalScope::new())));
        let context = owner
            .borrow()
            .as_ref()
            .unwrap()
            .run(|| ScopeContext::current().unwrap());
        let weak = Rc::downgrade(&owner);
        let calls = Rc::new(Cell::new(0));
        let read = context
            .try_run(|| {
                openapp_widget::scoped_resource(
                    move || {
                        weak.upgrade().unwrap().borrow_mut().take();
                    },
                    {
                        let calls = calls.clone();
                        move |()| {
                            calls.set(calls.get() + 1);
                            async { Ok::<_, String>(1) }
                        }
                    },
                )
            })
            .unwrap();
        assert_eq!(
            read.phase_signal().get(),
            openapp_widget::TaskPhase::Retired
        );
        assert!(!read.pending_signal().get());
        assert!(poll(0).is_ready());
        assert_eq!(calls.get(), 0);
        read.refresh();
        assert_eq!(calls.get(), 0);
    });
}
