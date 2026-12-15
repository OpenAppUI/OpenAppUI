//! Scope-owned writes: reject duplicates, never replace an accepted write.
use crate::{scoped_task, ProgressDelivery, ScopedTask, TaskState};
use openapp_signals::{ReadSignal, SignalScope};
use std::future::Future;
/// The write outcome a [`ScopedMutation`] reports: the same [`TaskState`]
/// lifecycle every scope-owned task shares.
pub type MutationState<T, E> = TaskState<T, E>;
/// Non-owning write handle. Retain its scope at application lifetime for saves
/// that must survive navigation.
///
/// A mutation has no cancel: an accepted write runs to its end, and a second
/// [`submit`](Self::submit) is refused meanwhile. Only disposing the scope
/// that registered it stops a write early, at its next await; whatever the
/// write already did outside the app (a request sent, a file written) stays
/// done.
pub struct ScopedMutation<I, T: Send + 'static, E: Send + 'static> {
    task: ScopedTask<I, (), T, E>,
}
impl<I, T: Send + 'static, E: Send + 'static> Clone for ScopedMutation<I, T, E> {
    fn clone(&self) -> Self {
        Self {
            task: self.task.clone(),
        }
    }
}
impl<I: 'static, T: Send + 'static, E: Send + 'static> ScopedMutation<I, T, E> {
    /// Observe the shared lifecycle.
    pub fn phase_signal(&self) -> ReadSignal<crate::TaskPhase> {
        self.task.phase_signal()
    }
    /// Observe the last accepted write.
    pub fn state_signal(&self) -> ReadSignal<MutationState<T, E>> {
        self.task.state_signal()
    }
    /// True from accepted submission until completion or interruption.
    pub fn pending_signal(&self) -> ReadSignal<bool> {
        self.task.pending_signal()
    }
    /// Submit a snapshot. Returns false when busy or retired.
    pub fn submit(&self, input: I) -> bool {
        self.task.submit(input)
    }
}
/// Register a write in the current explicit scope. Every poll runs under that
/// owner. Panics expose Interrupted and retain executor diagnostics.
pub fn scoped_mutation<
    I: 'static,
    T: Send + 'static,
    E: Send + 'static,
    F: Future<Output = Result<T, E>> + 'static,
>(
    operation: impl Fn(I) -> F + 'static,
) -> ScopedMutation<I, T, E> {
    ScopedMutation {
        task: scoped_task(
            ProgressDelivery::Latest,
            move |input, _| operation(input),
            |()| {},
        ),
    }
}
/// Explicit-owner counterpart to [`scoped_mutation`]: register a write with a
/// scope the caller holds instead of the current one.
/// Sealed: implemented only for [`SignalScope`].
pub trait MutationScopeExt: scope_ext_sealed::Sealed {
    /// Register a write with this owner, independently of control-handle lifetime.
    fn mutation<
        I: 'static,
        T: Send + 'static,
        E: Send + 'static,
        F: Future<Output = Result<T, E>> + 'static,
    >(
        &self,
        operation: impl Fn(I) -> F + 'static,
    ) -> ScopedMutation<I, T, E>;
}
impl MutationScopeExt for SignalScope {
    fn mutation<
        I: 'static,
        T: Send + 'static,
        E: Send + 'static,
        F: Future<Output = Result<T, E>> + 'static,
    >(
        &self,
        operation: impl Fn(I) -> F + 'static,
    ) -> ScopedMutation<I, T, E> {
        self.run(|| scoped_mutation(operation))
    }
}

mod scope_ext_sealed {
    pub trait Sealed {}
    impl Sealed for openapp_signals::SignalScope {}
}
