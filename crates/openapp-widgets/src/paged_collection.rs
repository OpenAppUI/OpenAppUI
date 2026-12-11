//! Owner-bound paging commands over the shared collection model and task owner.
use openapp_model::{
    Page, PageAdmissionError, PageReceipt, PageRequest, PageSide, PageTicket, PagedListModel,
};
use openapp_signals::{ReadSignal, Signal, SignalBinding, SignalScope};
use openapp_widget::{ProgressDelivery, ScopedTask, TaskPhase, TaskState};
use std::{cell::Cell, future::Future, hash::Hash, rc::Rc};

/// Expected transport or atomic admission failure. Accepted records stay readable.
///
/// `Load` carries the application's transport error and `Admission` the model's refusal of a response.
#[derive(Clone, Debug, PartialEq)]
pub enum PageError<E> {
    /// The application's loader returned an error.
    Load(E),
    /// A complete response violated the data contract.
    Admission(PageAdmissionError),
}
impl<E: std::fmt::Display> std::fmt::Display for PageError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(error) => error.fmt(f),
            Self::Admission(error) => error.fmt(f),
        }
    }
}
impl<E: std::fmt::Debug + std::fmt::Display + 'static> std::error::Error for PageError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Admission(error) => Some(error),
            Self::Load(_) => None,
        }
    }
}
struct Load<Q, C> {
    request: PageRequest<Q, C>,
    ticket: PageTicket<C>,
}
/// Non-owning control handle to a paged model. The explicit SignalScope owns
/// in-flight work, even if all handles or their views are dropped.
///
/// `E`, the loader's error, must be `Clone + Send`: a failed load is kept in
/// [`state_signal`](Self::state_signal), and a signal's value must be `Send`
/// to be stored and `Clone` to be read. The loader's future itself runs on the
/// main thread and need not be `Send`. A `String` or a small enum of your own
/// fits; wrap an error that is not `Clone` in an `Arc`.
pub struct PagedCollection<Q: 'static, T, K, C, E: Send + 'static> {
    model: Rc<PagedListModel<T, K, C>>,
    query: Signal<Q>,
    task: ScopedTask<Load<Q, C>, (), PageReceipt, PageError<E>>,
    replace: Rc<Cell<bool>>,
    auto: Signal<bool>,
    side: Signal<PageSide>,
}
impl<Q: 'static, T, K, C, E: Send + 'static> Clone for PagedCollection<Q, T, K, C, E> {
    fn clone(&self) -> Self {
        Self {
            model: self.model.clone(),
            query: self.query.clone(),
            task: self.task.clone(),
            replace: self.replace.clone(),
            auto: self.auto.clone(),
            side: self.side.clone(),
        }
    }
}
impl<
        Q: Clone + 'static,
        T: Clone + 'static,
        K: Clone + Eq + Hash + 'static,
        C: Clone + Eq + Hash + 'static,
        E: Clone + Send + 'static,
    > PagedCollection<Q, T, K, C, E>
{
    /// Register a provider in an explicit owner. Loading starts via load_more,
    /// refresh or an InfiniteScroll presentation, never a model getter.
    pub fn new<F: Future<Output = Result<Page<T, C>, E>> + 'static>(
        owner: &SignalScope,
        query: Q,
        model: Rc<PagedListModel<T, K, C>>,
        load: impl Fn(PageRequest<Q, C>) -> F + 'static,
    ) -> Self {
        owner.run(|| Self::scoped(query, model, load))
    }
    /// Register in the current explicit widget/application scope, like
    /// `scoped_resource`. The scope must outlive work that should survive views.
    ///
    /// # Panics
    ///
    /// Panics when no [`SignalScope`] is current: call it while a widget is
    /// being built or inside `scope.run(..)`, or use [`Self::new`], which
    /// takes the owning scope as an argument.
    pub fn scoped<F: Future<Output = Result<Page<T, C>, E>> + 'static>(
        query: Q,
        model: Rc<PagedListModel<T, K, C>>,
        load: impl Fn(PageRequest<Q, C>) -> F + 'static,
    ) -> Self {
        assert!(
            openapp_signals::ScopeContext::current().is_some(),
            "PagedCollection::scoped needs a current SignalScope: call it while a widget is \
             being built or inside `scope.run(..)`, or use PagedCollection::new, which takes \
             the owning scope"
        );
        let auto = Signal::new(true);
        let store = model.clone();
        let allowance = auto.clone();
        let task = openapp_widget::scoped_task_with_completion(
            ProgressDelivery::Ordered(1),
            move |input: Load<Q, C>, _| {
                let future = load(input.request);
                async move { (input.ticket, future.await) }
            },
            |_| {},
            move |(ticket, result)| {
                let page = result.map_err(PageError::Load)?;
                let empty = page.items.is_empty()
                    && match ticket.side() {
                        PageSide::Before => page.previous.is_some(),
                        PageSide::After => page.next.is_some(),
                    };
                let receipt = store.admit(&ticket, page).map_err(PageError::Admission)?;
                if empty {
                    allowance.set(false);
                }
                Ok(receipt)
            },
        );
        Self {
            model,
            query: Signal::new_shared_payload(query),
            task,
            replace: Rc::new(Cell::new(false)),
            auto,
            side: Signal::new(PageSide::After),
        }
    }
    /// Shared accepted records, usable by any ListModel consumer.
    pub fn model(&self) -> Rc<PagedListModel<T, K, C>> {
        self.model.clone()
    }
    /// Canonical operation lifecycle.
    pub fn phase_signal(&self) -> ReadSignal<TaskPhase> {
        self.task.phase_signal()
    }
    /// True until terminal data admission finishes.
    pub fn pending_signal(&self) -> ReadSignal<bool> {
        self.task.pending_signal()
    }
    /// Current compact outcome; does not retain another copy of the page.
    pub fn state_signal(&self) -> ReadSignal<TaskState<PageReceipt, PageError<E>>> {
        self.task.state_signal()
    }
    /// False after an empty nonterminal page; explicit Load more resumes it.
    pub fn automatic_allowed_signal(&self) -> ReadSignal<bool> {
        self.auto.read_only()
    }
    fn start(&self, side: PageSide, replace: bool) -> bool {
        if self.pending_signal().peek() || self.phase_signal().peek() == TaskPhase::Retired {
            return false;
        }
        let Some(ticket) = (match side {
            PageSide::Before => self.model.request_before(),
            PageSide::After if replace => self.model.request_first(),
            PageSide::After => self.model.request_next(),
        }) else {
            return false;
        };
        let request = PageRequest::new(
            self.query.peek(),
            ticket.continuation(),
            self.model.limits().max_page_items,
        )
        .with_side(side);
        self.side.set(side);
        self.replace.set(replace);
        self.task.submit(Load { request, ticket })
    }
    /// Last requested edge, including a failed request's Retry policy.
    pub fn side_signal(&self) -> ReadSignal<PageSide> {
        self.side.read_only()
    }
    /// Request earlier records using the same single-flight owner/admission path.
    pub fn load_before(&self) -> bool {
        self.auto.set(true);
        self.start(PageSide::Before, false)
    }

    /// Explicit next page. Busy/exhausted/limited/retired requests are refused.
    pub fn load_more(&self) -> bool {
        self.auto.set(true);
        self.start(PageSide::After, false)
    }
    /// Repeat a failed or interrupted request with the same policy; never
    /// automatic. `false`, starting nothing, in any other phase: after
    /// [`cancel`](Self::cancel) there is no failed request to repeat, so
    /// resume with [`load_more`](Self::load_more),
    /// [`load_before`](Self::load_before) or [`refresh`](Self::refresh).
    pub fn retry(&self) -> bool {
        if !matches!(
            self.phase_signal().peek(),
            TaskPhase::Failed | TaskPhase::Interrupted
        ) {
            return false;
        }
        self.start(self.side.peek(), self.replace.get())
    }
    /// Same-query first-page replacement. Old accepted rows remain until success.
    pub fn refresh(&self) -> bool {
        if self.phase_signal().peek() == TaskPhase::Retired {
            return false;
        }
        self.task.cancel();
        self.auto.set(true);
        self.start(PageSide::After, true)
    }
    /// Cancel work and atomically discard the old query before starting a new one.
    pub fn set_query(&self, query: Q) -> bool {
        if self.phase_signal().peek() == TaskPhase::Retired {
            return false;
        }
        self.task.cancel();
        openapp_signals::SignalSetFallback::set(&self.query, query);
        self.model.reset();
        self.auto.set(true);
        self.start(PageSide::After, false)
    }
    /// The current query.
    pub fn query_signal(&self) -> ReadSignal<Q> {
        self.query.read_only()
    }
    /// The query as a binding for an input (e.g. `text_field_bound`). Every
    /// write applies at once, as [`Self::set_query`]: in-flight work is
    /// cancelled, the old records are discarded and the first page of the new
    /// query is requested. For search-on-submit, keep the draft in the app's
    /// own signal and call [`Self::set_query`] when it is submitted.
    pub fn query_binding(&self) -> SignalBinding<Q> {
        let paging = self.clone();
        SignalBinding::with_writer(self.query.read_only(), move |query| paging.set_query(query))
    }
    /// Stop the request in flight without losing accepted data or disposing
    /// the reusable owner. The phase becomes
    /// [`TaskPhase::Cancelled`] and stays
    /// there: an [`InfiniteScroll`](crate::InfiniteScroll) over this
    /// collection says loading was cancelled and loads nothing more on its
    /// own. [`load_more`](Self::load_more), [`load_before`](Self::load_before),
    /// [`refresh`](Self::refresh) or [`set_query`](Self::set_query) start
    /// again; [`retry`](Self::retry) does not, since nothing failed.
    pub fn cancel(&self) {
        self.task.cancel();
    }
}
