//! Scope-owned progressive work with bounded, wake-driven delivery.
use openapp_async::CancelHandle;
use openapp_signals::{ReadSignal, ScopeContext, Signal, SignalScope, SignalSetFallback};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    future::{poll_fn, Future},
    pin::Pin,
    rc::Rc,
    sync::{Arc, Condvar, Mutex},
    task::{Poll, Waker},
};

/// How a [`ProgressSender`] delivers its items to the main thread. Ordered
/// queues never silently discard items.
#[derive(Clone, Copy, Debug)]
pub enum ProgressDelivery {
    /// Keep at most this many items; senders wait for capacity. Must be nonzero.
    Ordered(usize),
    /// Keep only the most recent unconsumed snapshot.
    Latest,
}
/// Payload-independent lifecycle shared by reads, writes and progressive work,
/// as [`ScopedTask::phase_signal`] reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskPhase {
    /// No run accepted yet.
    Idle,
    /// Queued or executing.
    Running,
    /// Completed successfully.
    Succeeded,
    /// Returned an expected error.
    Failed,
    /// Ended without an outcome, for example by panicking.
    Interrupted,
    /// A run in flight was explicitly cancelled; owner remains usable.
    Cancelled,
    /// Owner disposed; no more work can start.
    Retired,
}
/// Outcome of scope-owned work, as [`ScopedTask::state_signal`] reports it.
/// Cancellation never promises external rollback.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskState<T, E> {
    /// No accepted run.
    Idle,
    /// Queued or executing.
    Running,
    /// Returned a value, after all accepted progress was delivered.
    Succeeded(T),
    /// Expected failure, after all accepted progress was delivered.
    Failed(E),
    /// Future ended without a result, for example by panicking.
    Interrupted,
    /// A run in flight was explicitly cancelled; its progress is discarded.
    Cancelled,
    /// Owner was disposed; new runs are refused.
    Retired,
}
/// A nonblocking [`ProgressSender::try_send`] could not accept the item; the
/// variant says why and hands the item back.
#[derive(Debug, PartialEq)]
pub enum ProgressSendError<P> {
    /// Ordered queue is full; retry or use an awaiting/blocking send.
    Full(P),
    /// Run completed, was cancelled, replaced, or retired.
    Closed(P),
}
impl<P> std::fmt::Display for ProgressSendError<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Full(_) => f.write_str("the ordered progress queue is full"),
            Self::Closed(_) => f.write_str("the progressive run no longer accepts progress"),
        }
    }
}
impl<P: std::fmt::Debug> std::error::Error for ProgressSendError<P> {}
struct Queue<P> {
    items: VecDeque<P>,
    closed: bool,
    receiver: Option<Waker>,
    senders: Vec<Waker>,
}
struct Pipe<P> {
    queue: Mutex<Queue<P>>,
    capacity: usize,
    latest: bool,
    space: Condvar,
}
/// Sendable progress endpoint and cooperative cancellation probe for one run.
/// Clones do not keep a run alive. Completion closes all clones.
pub struct ProgressSender<P> {
    pipe: Arc<Pipe<P>>,
}
impl<P> Clone for ProgressSender<P> {
    fn clone(&self) -> Self {
        Self {
            pipe: self.pipe.clone(),
        }
    }
}
impl<P> ProgressSender<P> {
    /// True after completion, replacement, cancellation, or owner retirement.
    pub fn is_closed(&self) -> bool {
        self.pipe
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .closed
    }
    /// Try to enqueue without waiting. Latest delivery overwrites its one slot.
    pub fn try_send(&self, item: P) -> Result<(), ProgressSendError<P>> {
        let (wake, replaced) = {
            let mut q = self.pipe.queue.lock().unwrap_or_else(|e| e.into_inner());
            if q.closed {
                return Err(ProgressSendError::Closed(item));
            }
            if q.items.len() == self.pipe.capacity && !self.pipe.latest {
                return Err(ProgressSendError::Full(item));
            }
            let replaced = if self.pipe.latest {
                q.items.pop_front()
            } else {
                None
            };
            q.items.push_back(item);
            (q.receiver.take(), replaced)
        };
        if let Some(w) = wake {
            w.wake();
        }
        drop(replaced); // Payload destructors never run under the queue lock.
        Ok(())
    }
    /// Await ordered capacity. Returns the item if this run is closed.
    pub async fn send(&self, item: P) -> Result<(), P> {
        let mut item = Some(item);
        poll_fn(|cx| {
            let mut q = self.pipe.queue.lock().unwrap_or_else(|e| e.into_inner());
            if q.closed {
                return Poll::Ready(Err(item.take().unwrap()));
            }
            if q.items.len() == self.pipe.capacity && !self.pipe.latest {
                if !q.senders.iter().any(|w| w.will_wake(cx.waker())) {
                    q.senders.push(cx.waker().clone());
                }
                return Poll::Pending;
            }
            let replaced = if self.pipe.latest {
                q.items.pop_front()
            } else {
                None
            };
            q.items.push_back(item.take().unwrap());
            let wake = q.receiver.take();
            drop(q);
            if let Some(w) = wake {
                w.wake();
            }
            drop(replaced);
            Poll::Ready(Ok(()))
        })
        .await
    }
    /// Wait for capacity on a WORKER thread. Never call on the UI thread.
    /// Closing the run wakes blocked producers and returns their item.
    pub fn send_blocking(&self, item: P) -> Result<(), P> {
        let mut q = self.pipe.queue.lock().unwrap_or_else(|e| e.into_inner());
        while !q.closed && !self.pipe.latest && q.items.len() == self.pipe.capacity {
            q = self.pipe.space.wait(q).unwrap_or_else(|e| e.into_inner());
        }
        if q.closed {
            return Err(item);
        }
        let replaced = if self.pipe.latest {
            q.items.pop_front()
        } else {
            None
        };
        q.items.push_back(item);
        let wake = q.receiver.take();
        drop(q);
        if let Some(w) = wake {
            w.wake();
        }
        drop(replaced);
        Ok(())
    }
}
impl<P> Pipe<P> {
    fn close(&self) {
        let (receiver, senders, items) = {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.closed = true;
            (
                q.receiver.take(),
                std::mem::take(&mut q.senders),
                std::mem::take(&mut q.items),
            )
        };
        self.space.notify_all();
        for w in senders.into_iter().chain(receiver) {
            w.wake();
        }
        drop(items);
    }
    fn take(&self) -> Vec<P> {
        let (items, senders) = {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            (q.items.drain(..).collect(), std::mem::take(&mut q.senders))
        };
        self.space.notify_all();
        for w in senders {
            w.wake();
        }
        items
    }
}
type Completion<T, E> = Box<dyn FnOnce() -> Result<T, E>>;
type Operation<I, P, T, E> =
    dyn Fn(I, ProgressSender<P>) -> Pin<Box<dyn Future<Output = Completion<T, E>>>>;
struct Inner<I, P, T: Send + 'static, E: Send + 'static> {
    owner: ScopeContext,
    alive: Cell<bool>,
    generation: Cell<u64>,
    state: Signal<TaskState<T, E>>,
    phase: Signal<TaskPhase>,
    pending: Signal<bool>,
    operation: Box<Operation<I, P, T, E>>,
    progress: Box<dyn Fn(P)>,
    delivery: ProgressDelivery,
    task: RefCell<Option<CancelHandle>>,
    pipe: RefCell<Option<Arc<Pipe<P>>>>,
}
/// Non-owning control handle. Register in a retained application scope for work
/// that survives navigation, or a view scope for work that ends with the view.
pub struct ScopedTask<I, P, T: Send + 'static, E: Send + 'static> {
    inner: Rc<Inner<I, P, T, E>>,
}
impl<I, P, T: Send + 'static, E: Send + 'static> Clone for ScopedTask<I, P, T, E> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}
impl<I, P, T: Send + 'static, E: Send + 'static> Inner<I, P, T, E> {
    fn stop(&self) -> u64 {
        let generation = self
            .generation
            .get()
            .checked_add(1)
            .expect("task generation exhausted");
        self.generation.set(generation);
        let pipe = self.pipe.borrow_mut().take();
        let task = self.task.borrow_mut().take();
        self.pending.set(false);
        // Neither user payload destructors nor wakers run under our borrows.
        if let Some(p) = pipe {
            p.close();
        }
        if let Some(t) = task {
            t.cancel();
        }
        generation
    }
}
impl<I: 'static, P: Send + 'static, T: Send + 'static, E: Send + 'static> ScopedTask<I, P, T, E> {
    /// Observe the shared lifecycle independently of payloads.
    pub fn phase_signal(&self) -> ReadSignal<TaskPhase> {
        self.inner.phase.read_only()
    }
    /// Observe the outcome of the current run.
    pub fn state_signal(&self) -> ReadSignal<TaskState<T, E>> {
        self.inner.state.read_only()
    }
    /// True from acceptance until completion or interruption.
    pub fn pending_signal(&self) -> ReadSignal<bool> {
        self.inner.pending.read_only()
    }
    /// Cancel the current run, discarding queued progress. Owner remains usable.
    /// With no run in flight (none accepted yet, or the last one already ended)
    /// this does nothing: the last outcome stays as it was.
    pub fn cancel(&self) {
        if self.inner.alive.get() && self.inner.pending.peek() {
            let generation = self.inner.stop();
            if self.inner.alive.get() && self.inner.generation.get() == generation {
                self.inner.state.set(TaskState::Cancelled);
                self.inner.phase.set(TaskPhase::Cancelled);
            }
        }
    }
    /// Explicit latest-run policy, appropriate for scans and searches, not writes:
    /// cancel the run in flight, if any, and start one for `input`.
    ///
    /// Unlike [`Self::submit`], a busy task is not a refusal. Returns `false`
    /// only when no run started: the owner has retired, or a callback run by
    /// the cancellation retired it or started a run of its own. A caller that
    /// keeps its owner alive can ignore the result.
    pub fn replace(&self, input: I) -> bool {
        if !self.inner.alive.get() {
            return false;
        }
        self.cancel();
        self.submit(input)
    }
    /// Start a run for `input` unless one is in flight. Returns `false`, and
    /// drops `input`, while busy or after the owner has retired. Reserves
    /// synchronously, before the first poll.
    pub fn submit(&self, input: I) -> bool {
        let inner = &self.inner;
        if !inner.alive.get() || inner.pending.peek() {
            return false;
        }
        let generation = inner.stop();
        if !inner.alive.get() || inner.generation.get() != generation {
            return false;
        }
        let (capacity, latest) = match inner.delivery {
            ProgressDelivery::Ordered(n) => (n, false),
            ProgressDelivery::Latest => (1, true),
        };
        let pipe = Arc::new(Pipe {
            queue: Mutex::new(Queue {
                items: VecDeque::new(),
                closed: false,
                receiver: None,
                senders: Vec::new(),
            }),
            capacity,
            latest,
            space: Condvar::new(),
        });
        *inner.pipe.borrow_mut() = Some(pipe.clone());
        inner.pending.set(true);
        inner.state.set(TaskState::Running);
        inner.phase.set(TaskPhase::Running);
        let guard = RunGuard {
            inner: inner.clone(),
            generation,
            pipe: pipe.clone(),
        };
        let task = openapp_async::spawn_local(async move {
            let inner = &guard.inner;
            let valid = || inner.alive.get() && inner.generation.get() == generation;
            let mut future = Box::pin(async {
                (inner.operation)(input, ProgressSender { pipe: pipe.clone() }).await
            });
            let result = poll_fn(|cx| {
                if !valid() {
                    return Poll::Ready(None);
                }
                pipe.queue
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .receiver = Some(cx.waker().clone());
                for item in pipe.take() {
                    if !valid() {
                        return Poll::Ready(None);
                    }
                    if inner.owner.try_run(|| (inner.progress)(item)).is_none() {
                        return Poll::Ready(None);
                    }
                }
                if !valid() {
                    return Poll::Ready(None);
                }
                let result = inner.owner.try_run(|| future.as_mut().poll(cx));
                if !valid() {
                    return Poll::Ready(None);
                }
                match result {
                    Some(Poll::Ready(value)) => {
                        // Close atomically before the final drain: racing producers
                        // cannot append behind the terminal result.
                        pipe.queue.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
                        for item in pipe.take() {
                            if !valid() {
                                return Poll::Ready(None);
                            }
                            if inner.owner.try_run(|| (inner.progress)(item)).is_none() {
                                return Poll::Ready(None);
                            }
                        }
                        if valid() {
                            Poll::Ready(Some(value))
                        } else {
                            Poll::Ready(None)
                        }
                    }
                    Some(Poll::Pending) => Poll::Pending,
                    None => Poll::Ready(None),
                }
            })
            .await;
            if let Some(complete) = result {
                let Some(result) = inner.owner.try_run(complete) else {
                    return;
                };
                // A completion consumer may cancel, replace or retire its owner.
                // Never publish the old run over that callback's new state.
                if !valid_run(inner, generation) {
                    return;
                }
                inner.phase.set(if result.is_ok() {
                    TaskPhase::Succeeded
                } else {
                    TaskPhase::Failed
                });
                inner.pending.set(false);
                inner.state.set(match result {
                    Ok(v) => TaskState::Succeeded(v),
                    Err(e) => TaskState::Failed(e),
                });
            }
        });
        if inner.alive.get() && inner.generation.get() == generation {
            *inner.task.borrow_mut() = Some(task);
        } else {
            task.cancel();
        }
        true
    }
}
fn valid_run<I, P, T: Send + 'static, E: Send + 'static>(
    inner: &Inner<I, P, T, E>,
    generation: u64,
) -> bool {
    inner.alive.get() && inner.generation.get() == generation
}
struct RunGuard<I, P, T: Send + 'static, E: Send + 'static> {
    inner: Rc<Inner<I, P, T, E>>,
    generation: u64,
    pipe: Arc<Pipe<P>>,
}
impl<I, P, T: Send + 'static, E: Send + 'static> Drop for RunGuard<I, P, T, E> {
    fn drop(&mut self) {
        self.pipe.close();
        if self.inner.alive.get()
            && self.inner.generation.get() == self.generation
            && self.inner.pending.peek()
        {
            self.inner.pending.set(false);
            self.inner.state.set(TaskState::Interrupted);
            self.inner.phase.set(TaskPhase::Interrupted);
        }
    }
}
#[must_use = "Dropping this owner retires its task; retain it for the task lifetime"]
struct OwnerGuard<I, P, T: Send + 'static, E: Send + 'static>(Rc<Inner<I, P, T, E>>);
impl<I, P, T: Send + 'static, E: Send + 'static> Drop for OwnerGuard<I, P, T, E> {
    fn drop(&mut self) {
        self.0.alive.set(false);
        self.0.stop();
        self.0.state.set(TaskState::Retired);
        self.0.phase.set(TaskPhase::Retired);
    }
}
/// Register progressive work in the current explicit scope. Every operation poll
/// and progress callback runs under that owner, outside dependency tracking.
/// Progress delivery is wake-driven, including when windows are hidden; there is
/// no presentation timer. Panics follow executor diagnostics and mark Interrupted.
///
/// # Panics
/// If `delivery` is `ProgressDelivery::Ordered(0)`, or when no explicit
/// `SignalScope` is current.
pub fn scoped_task<
    I: 'static,
    P: Send + 'static,
    T: Send + 'static,
    E: Send + 'static,
    F: Future<Output = Result<T, E>> + 'static,
>(
    delivery: ProgressDelivery,
    operation: impl Fn(I, ProgressSender<P>) -> F + 'static,
    progress: impl Fn(P) + 'static,
) -> ScopedTask<I, P, T, E> {
    scoped_task_with_completion(delivery, operation, progress, |result| result)
}

/// Register work with a lossless, owner-guarded terminal consumer. The consumer
/// runs once after the final poll and progress drain, before releasing busy.
/// It can atomically admit data and return a compact receipt for `state()`.
/// Cancellation/retirement during the final poll prevents consumption; a
/// consumer replacing its own run prevents old terminal-state publication.
///
/// # Panics
/// Panics without a current explicit SignalScope or with Ordered(0) delivery.
pub fn scoped_task_with_completion<
    I: 'static,
    P: Send + 'static,
    T: Send + 'static,
    E: Send + 'static,
    F: Future + 'static,
>(
    delivery: ProgressDelivery,
    operation: impl Fn(I, ProgressSender<P>) -> F + 'static,
    progress: impl Fn(P) + 'static,
    complete: impl Fn(F::Output) -> Result<T, E> + 'static,
) -> ScopedTask<I, P, T, E> {
    if let ProgressDelivery::Ordered(n) = delivery {
        assert!(n > 0, "progress capacity must be nonzero");
    }
    let owner = ScopeContext::current().expect("scoped_task requires an explicit SignalScope");
    let complete = Rc::new(complete);
    let inner = Rc::new(Inner {
        owner,
        alive: Cell::new(true),
        generation: Cell::new(0),
        state: Signal::new(TaskState::Idle),
        phase: Signal::new(TaskPhase::Idle),
        pending: Signal::new(false),
        operation: Box::new(move |i, p| {
            let future = operation(i, p);
            let complete = complete.clone();
            Box::pin(async move {
                let result = future.await;
                Box::new(move || complete(result)) as Completion<T, E>
            })
        }),
        progress: Box::new(progress),
        delivery,
        task: RefCell::new(None),
        pipe: RefCell::new(None),
    });
    let guard = OwnerGuard(inner.clone());
    inner
        .owner
        .try_run(|| crate::__private::scope_owned_guard(guard));
    ScopedTask { inner }
}
/// Explicit-owner counterpart to [`scoped_task`]: register progressive work
/// with a scope the caller holds instead of the current one.
/// Sealed: implemented only for [`SignalScope`].
pub trait TaskScopeExt: scope_ext_sealed::Sealed {
    /// Register work with a guarded terminal data consumer; see
    /// [`scoped_task_with_completion`].
    fn task_with_completion<
        I: 'static,
        P: Send + 'static,
        T: Send + 'static,
        E: Send + 'static,
        F: Future + 'static,
    >(
        &self,
        delivery: ProgressDelivery,
        operation: impl Fn(I, ProgressSender<P>) -> F + 'static,
        progress: impl Fn(P) + 'static,
        complete: impl Fn(F::Output) -> Result<T, E> + 'static,
    ) -> ScopedTask<I, P, T, E>;
    /// Register progressive work with this scope.
    fn task<
        I: 'static,
        P: Send + 'static,
        T: Send + 'static,
        E: Send + 'static,
        F: Future<Output = Result<T, E>> + 'static,
    >(
        &self,
        delivery: ProgressDelivery,
        operation: impl Fn(I, ProgressSender<P>) -> F + 'static,
        progress: impl Fn(P) + 'static,
    ) -> ScopedTask<I, P, T, E>;
}
impl TaskScopeExt for SignalScope {
    fn task_with_completion<
        I: 'static,
        P: Send + 'static,
        T: Send + 'static,
        E: Send + 'static,
        F: Future + 'static,
    >(
        &self,
        delivery: ProgressDelivery,
        operation: impl Fn(I, ProgressSender<P>) -> F + 'static,
        progress: impl Fn(P) + 'static,
        complete: impl Fn(F::Output) -> Result<T, E> + 'static,
    ) -> ScopedTask<I, P, T, E> {
        self.run(|| scoped_task_with_completion(delivery, operation, progress, complete))
    }
    fn task<
        I: 'static,
        P: Send + 'static,
        T: Send + 'static,
        E: Send + 'static,
        F: Future<Output = Result<T, E>> + 'static,
    >(
        &self,
        delivery: ProgressDelivery,
        operation: impl Fn(I, ProgressSender<P>) -> F + 'static,
        progress: impl Fn(P) + 'static,
    ) -> ScopedTask<I, P, T, E> {
        self.run(|| scoped_task(delivery, operation, progress))
    }
}

mod scope_ext_sealed {
    pub trait Sealed {}
    impl Sealed for openapp_signals::SignalScope {}
}
