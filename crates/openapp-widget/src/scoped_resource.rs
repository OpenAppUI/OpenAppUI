//! Scope-owned asynchronous reads.
//!
//! Every read is owned by an explicit scope; there is no handle-owned
//! `Resource` type:
//! ```compile_fail
//! use openapp_widget::Resource;
//! ```
//! ```compile_fail
//! use openapp_widget::ScopedResource;
//! let read = ScopedResource::<u32, String>::new(|| async { Ok(1) });
//! ```
use crate::{reactive::ResourceDriver, Loadable};
use openapp_signals::{ReadSignal, ScopeContext, SignalScope};
use std::{
    future::{poll_fn, Future},
    rc::Rc,
    task::Poll,
};

/// Control/observation handle for a scope-owned read. Cloning or dropping this
/// handle does not change the operation's lifetime. The registering scope owns
/// it; scope disposal cancels work even if application state retains a handle.
///
/// This is for reads, not mutations: source changes replace older requests.
/// A superseded request is cancelled at its next await (it is never polled past
/// it) and its result is never published. Observations freeze at retirement; a retained handle can still read its last
/// snapshot (including a pending snapshot), but cannot restart the operation.
pub struct ScopedResource<T: Send + 'static, E: Send + 'static> {
    resource: Rc<ResourceDriver<T, E>>,
    owner: ScopeContext,
}
impl<T: Send + 'static, E: Send + 'static> Clone for ScopedResource<T, E> {
    fn clone(&self) -> Self {
        Self {
            resource: self.resource.clone(),
            owner: self.owner.clone(),
        }
    }
}
impl<T: Send + 'static, E: Send + 'static> ScopedResource<T, E> {
    /// Observe lifecycle, including interruption and owner retirement.
    pub fn phase_signal(&self) -> ReadSignal<crate::TaskPhase> {
        self.resource.phase()
    }
    /// Read-only presentation snapshot, retained at retirement. See
    /// [`Self::phase_signal`] for the lifecycle and [`Self::pending_signal`]
    /// for whether work is actually running.
    pub fn state_signal(&self) -> ReadSignal<Loadable<T, E>> {
        self.resource.state_signal()
    }
    /// Whether the current request is pending.
    pub fn pending_signal(&self) -> ReadSignal<bool> {
        self.resource.loading_signal()
    }
    /// Last successful result, retained through refresh failures.
    pub fn latest_signal(&self) -> ReadSignal<Option<T>> {
        self.resource.latest_signal()
    }
    /// Refresh while showing the previous successful value: `Ready(v)`
    /// becomes `Reloading(v)` until the new result lands; with no value to
    /// keep (idle, loading, failed) the state is `Loading`, as for
    /// [`Self::refresh`]. A retired owner makes this a no-op.
    pub fn refresh_keep_prior(&self)
    where
        T: Clone,
        E: Clone,
    {
        self.owner.try_run(|| self.resource.refetch_keep_prior());
    }
    /// Start an owner-bounded periodic refresh. Each tick keeps the previous
    /// successful value visible, as [`Self::refresh_keep_prior`] does:
    /// `Ready(v)` becomes `Reloading(v)` until the new result lands. A tick that
    /// comes while a load is still running lets it finish. The
    /// returned timer also permits early stop; disposing the resource owner
    /// disarms it.
    pub fn auto_refresh(&self, period: Option<std::time::Duration>) -> crate::IntervalHandle
    where
        T: Clone,
        E: Clone,
    {
        self.resource.auto_refresh(period)
    }
    /// Retry the current source from scratch: the state returns to
    /// [`Loadable::Loading`] until the new result lands, so a view over
    /// [`Self::state_signal`] shows its loading arm even over a value it had
    /// (the last successful value stays in [`Self::latest_signal`]). To keep
    /// that value on screen while re-reading, use [`Self::refresh_keep_prior`].
    /// A retired owner makes this a no-op.
    pub fn refresh(&self)
    where
        T: Clone,
    {
        self.owner.try_run(|| self.resource.refetch());
    }
}

/// Create a read owned by the current explicit build scope. `source` runs
/// synchronously under dependency tracking; `load` runs outside tracking, under
/// the same owner on EVERY poll. Only the latest request may publish.
///
/// Dropping the returned handle does not detach the work. The owner keeps it
/// until teardown. For an explicit application lifetime use
/// [`ResourceScopeExt::resource`] on a retained [`SignalScope`].
///
/// # Panics
/// Panics outside an explicit scope, or if no asynchronous executor is installed.
/// Loader panics follow the executor's panic policy; use `Result` for expected
/// failures. Cancellation is cooperative and cannot undo external side effects.
pub fn scoped_resource<K, T, E, F>(
    source: impl Fn() -> K + 'static,
    load: impl Fn(K) -> F + 'static,
) -> ScopedResource<T, E>
where
    K: 'static,
    T: Clone + Send + 'static,
    E: Send + 'static,
    F: Future<Output = Result<T, E>> + 'static,
{
    let owner = ScopeContext::current().expect("scoped_resource requires an explicit SignalScope");
    let load = Rc::new(load);
    let control_owner = owner.clone();
    let resource = Rc::new(ResourceDriver::new_tracked(move || {
        let key = source();
        let load = load.clone();
        let owner = owner.clone();
        // Construct the loader lazily, so only source() contributes dependencies.
        let mut future = Box::pin(async move { load(key).await });
        Box::pin(async move {
            let result = poll_fn(move |cx| {
                owner
                    .try_run(|| future.as_mut().poll(cx).map(Some))
                    .unwrap_or(Poll::Ready(None))
            })
            .await;
            match result {
                Some(Ok(value)) => Loadable::Ready(value),
                Some(Err(error)) => Loadable::Failed(error),
                None => Loadable::Idle, // retirement guard suppresses publication
            }
        })
    }));
    // An effect owns the retirement guard, not the caller's control handle.
    // It has no dependencies and is swept by the existing scope machinery.
    let guard = OwnedResource(resource.clone());
    // source() may retire its own scope during the initial tracked evaluation.
    // If so, dropping the uncalled closure retires this guard immediately.
    control_owner.try_run(|| crate::__private::scope_owned_guard(guard));
    ScopedResource {
        resource,
        owner: control_owner,
    }
}

struct OwnedResource<T: Send + 'static, E: Send + 'static>(Rc<ResourceDriver<T, E>>);
impl<T: Send + 'static, E: Send + 'static> Drop for OwnedResource<T, E> {
    fn drop(&mut self) {
        self.0.retire();
    }
}

/// Explicit-owner counterpart to [`scoped_resource`].
/// Sealed: implemented only for [`SignalScope`].
pub trait ResourceScopeExt: scope_ext_sealed::Sealed {
    /// Start a tracked read owned by this scope, independent of handle lifetime.
    fn resource<K, T, E, F>(
        &self,
        source: impl Fn() -> K + 'static,
        load: impl Fn(K) -> F + 'static,
    ) -> ScopedResource<T, E>
    where
        K: 'static,
        T: Clone + Send + 'static,
        E: Send + 'static,
        F: Future<Output = Result<T, E>> + 'static;
}
impl ResourceScopeExt for SignalScope {
    fn resource<K, T, E, F>(
        &self,
        source: impl Fn() -> K + 'static,
        load: impl Fn(K) -> F + 'static,
    ) -> ScopedResource<T, E>
    where
        K: 'static,
        T: Clone + Send + 'static,
        E: Send + 'static,
        F: Future<Output = Result<T, E>> + 'static,
    {
        self.run(|| scoped_resource(source, load))
    }
}

mod scope_ext_sealed {
    pub trait Sealed {}
    impl Sealed for openapp_signals::SignalScope {}
}
