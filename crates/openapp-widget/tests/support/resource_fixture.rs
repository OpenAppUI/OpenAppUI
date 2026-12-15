//! Migration fixture for historical read regressions. The fixture owns a real
//! scope; production control handles do not. Keeping these old scenario builders
//! avoids losing their out-of-order, SWR, teardown and timer assertions.
#![allow(dead_code)]
use openapp_async::LocalBoxFuture;
use openapp_signals::{ReadSignal, SignalScope};
use openapp_widget::{scoped_resource, Loadable, ScopedResource};
pub struct OwnedRead<T: Clone + Send + 'static, E: Send + 'static> {
    read: ScopedResource<T, E>,
    _owner: Option<SignalScope>,
}
impl<T: Clone + Send + 'static, E: Send + 'static> OwnedRead<T, E> {
    pub fn new(fetch: impl Fn() -> LocalBoxFuture<'static, Loadable<T, E>> + 'static) -> Self {
        let owner = SignalScope::new();
        let mut read = Self::new_in_scope(&owner, fetch);
        read._owner = Some(owner);
        read
    }
    pub fn new_tracked(
        fetch: impl Fn() -> LocalBoxFuture<'static, Loadable<T, E>> + 'static,
    ) -> Self {
        if openapp_signals::ScopeContext::current().is_some() {
            Self {
                read: scoped_resource(fetch, |future| async move {
                    match future.await {
                        Loadable::Ready(v) => Ok(v),
                        Loadable::Failed(e) => Err(e),
                        _ => panic!("invalid fixture result"),
                    }
                }),
                _owner: None,
            }
        } else {
            Self::new(fetch)
        }
    }
    pub fn new_in_scope(
        owner: &SignalScope,
        fetch: impl Fn() -> LocalBoxFuture<'static, Loadable<T, E>> + 'static,
    ) -> Self {
        let read = owner.run(|| {
            scoped_resource(fetch, |future| async move {
                match future.await {
                    Loadable::Ready(v) => Ok(v),
                    Loadable::Failed(e) => Err(e),
                    _ => panic!("fixture fetch must return Ready or Failed"),
                }
            })
        });
        Self { read, _owner: None }
    }
    pub fn get(&self) -> Loadable<T, E>
    where
        E: Clone,
    {
        self.read.state_signal().get()
    }
    pub fn refetch(&self) {
        self.read.refresh()
    }
    pub fn refetch_keep_prior(&self)
    where
        E: Clone,
    {
        self.read.refresh_keep_prior()
    }
    pub fn state_signal(&self) -> ReadSignal<Loadable<T, E>> {
        self.read.state_signal()
    }
    pub fn loading_signal(&self) -> ReadSignal<bool> {
        self.read.pending_signal()
    }
    pub fn latest_signal(&self) -> ReadSignal<Option<T>> {
        self.read.latest_signal()
    }
    pub fn auto_refresh(
        &self,
        period: Option<std::time::Duration>,
    ) -> openapp_widget::IntervalHandle
    where
        E: Clone,
    {
        self.read.auto_refresh(period)
    }
}
