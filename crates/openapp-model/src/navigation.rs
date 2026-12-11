//! Desktop history with explicit, generation-checked leave decisions.
use openapp_signals::{ReadSignal, Signal};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Push,
    Replace,
    Back,
    Forward,
}
/// An immutable proposed transition. Keep this token across a dialog or save;
/// newer requests, cancellation and pruning make it stale. Tokens are Send when
/// routes are Send, but resolution always belongs to the controller's UI thread.
#[derive(Clone)]
pub struct NavigationRequest<R> {
    owner: Arc<()>,
    generation: u64,
    from: R,
    to: R,
    operation: Operation,
}
impl<R> NavigationRequest<R> {
    /// Committed route the user would leave.
    pub fn from(&self) -> &R {
        &self.from
    }
    /// Requested destination.
    pub fn to(&self) -> &R {
        &self.to
    }
}
impl<R: PartialEq> PartialEq for NavigationRequest<R> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.owner, &other.owner)
            && self.generation == other.generation
            && self.from == other.from
            && self.to == other.to
    }
}
impl<R: Eq> Eq for NavigationRequest<R> {}
/// Result of resolving a leave request.
///
/// `Committed`, `Cancelled` or `Stale`, answered by [`Navigator::resolve`] and [`Navigator::cancel`] for the request they were handed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationResolution {
    /// The route/history changed.
    Committed,
    /// The current route was retained and this request was dismissed.
    Cancelled,
    /// A newer request, pruning or cancellation already superseded this token.
    Stale,
}
/// Read-only navigation metadata. Requests never change the route speculatively.
///
/// Published by [`Navigator::state_signal`].
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NavigationState<R> {
    /// The committed route.
    pub current: R,
    /// Whether committed history has an earlier entry.
    pub can_back: bool,
    /// Whether committed history has a later entry.
    pub can_forward: bool,
    /// The latest unresolved leave request.
    pub pending: Option<NavigationRequest<R>>,
}
struct Core<R> {
    entries: Vec<R>,
    cursor: usize,
    capacity: usize,
    generation: u64,
}
/// Typed desktop history. Every transition is a request, including Back/Forward;
/// a single application-owned guard should resolve `state().pending`.
///
/// Resolve after a save only after rechecking the source's current edits. The
/// guard runs synchronously outside controller borrows; resolution rechecks the
/// request afterwards, so reentrant requests cannot commit stale decisions.
/// Rapid requests are relative to the last committed route, not provisional
/// history. Equal-route pushes/replacements cancel a pending decision without
/// adding entries; Back/Forward can still traverse equal adjacent entries.
/// Retain model state separately with [`crate::RetainedPanes`]; widgets still use
/// ordinary `dynamic` teardown. URL encoding and browser-history reconciliation
/// belong in an adapter: this controller does not mutate external browser history.
pub struct Navigator<R: Clone + Eq + 'static> {
    core: Rc<RefCell<Core<R>>>,
    state: Signal<NavigationState<R>>,
    owner: Arc<()>,
    current: ReadSignal<R>,
}
impl<R: Clone + Eq + 'static> Clone for Navigator<R> {
    fn clone(&self) -> Self {
        Self {
            core: self.core.clone(),
            state: self.state.clone(),
            owner: self.owner.clone(),
            current: self.current.clone(),
        }
    }
}
impl<R: Clone + Eq + 'static> Navigator<R> {
    /// Start with one committed route. Capacity includes the current entry and
    /// is at least one; pushing beyond it evicts the oldest history entry.
    pub fn new(initial: R, capacity: usize) -> Self {
        let state = Signal::new_shared_payload(NavigationState {
            current: initial.clone(),
            can_back: false,
            can_forward: false,
            pending: None,
        });
        let source = state.clone();
        let current = openapp_signals::derived_with_eq(PartialEq::eq, move || source.get().current);
        Self {
            core: Rc::new(RefCell::new(Core {
                entries: vec![initial],
                cursor: 0,
                capacity: capacity.max(1),
                generation: 0,
            })),
            state,
            current,
            owner: Arc::new(()),
        }
    }
    /// Read the complete committed state and pending decision.
    pub fn state_signal(&self) -> ReadSignal<NavigationState<R>> {
        self.state.read_only()
    }
    /// Reactive route source for `dynamic`. Like other derived sources, this
    /// projection settles on flush; use `state().peek().current` for immediate reads.
    pub fn current_signal(&self) -> ReadSignal<R> {
        self.current.clone()
    }
    fn publish(&self, pending: Option<NavigationRequest<R>>) {
        let next = {
            let c = self.core.borrow();
            NavigationState {
                current: c.entries[c.cursor].clone(),
                can_back: c.cursor > 0,
                can_forward: c.cursor + 1 < c.entries.len(),
                pending,
            }
        };
        self.state.set_if_changed(next);
    }
    fn request(&self, to: Option<R>, operation: Operation) -> Option<NavigationRequest<R>> {
        let from = self.state.peek().current;
        let request = {
            let mut c = self.core.borrow_mut();
            c.generation = c
                .generation
                .checked_add(1)
                .expect("navigation generation exhausted");
            to.filter(|to| *to != from || matches!(operation, Operation::Back | Operation::Forward))
                .map(|to| NavigationRequest {
                    owner: self.owner.clone(),
                    generation: c.generation,
                    from,
                    to,
                    operation,
                })
        };
        self.publish(request.clone());
        request
    }
    /// Request a new history entry. Successful push truncates forward history.
    pub fn push(&self, route: R) -> Option<NavigationRequest<R>> {
        self.request(Some(route), Operation::Push)
    }
    /// Request replacement of the current entry, preserving the surrounding history.
    pub fn replace(&self, route: R) -> Option<NavigationRequest<R>> {
        self.request(Some(route), Operation::Replace)
    }
    /// Request the preceding committed entry. At the boundary, cancel any pending request.
    pub fn back(&self) -> Option<NavigationRequest<R>> {
        let to = {
            let c = self.core.borrow();
            c.cursor.checked_sub(1).map(|i| c.entries[i].clone())
        };
        self.request(to, Operation::Back)
    }
    /// Request the next committed entry. At the boundary, cancel any pending request.
    pub fn forward(&self) -> Option<NavigationRequest<R>> {
        let to = {
            let c = self.core.borrow();
            c.entries.get(c.cursor + 1).cloned()
        };
        self.request(to, Operation::Forward)
    }
    /// Whether this token still owns the pending decision (including controller identity).
    pub fn is_pending(&self, request: &NavigationRequest<R>) -> bool {
        self.state.peek().pending.as_ref() == Some(request)
    }
    /// Resolve with a fresh leave check. False keeps the current route and dismisses
    /// the request. A stale request never calls the guard or changes anything.
    pub fn resolve(
        &self,
        request: &NavigationRequest<R>,
        can_leave: impl FnOnce() -> bool,
    ) -> NavigationResolution {
        if !self.is_pending(request) {
            return NavigationResolution::Stale;
        }
        let allowed = can_leave();
        if !self.is_pending(request) {
            return NavigationResolution::Stale;
        }
        if !allowed {
            self.publish(None);
            return NavigationResolution::Cancelled;
        }
        {
            let mut c = self.core.borrow_mut();
            match request.operation {
                Operation::Push => {
                    let keep = c.cursor + 1;
                    c.entries.truncate(keep);
                    c.entries.push(request.to.clone());
                    let excess = c.entries.len().saturating_sub(c.capacity);
                    c.entries.drain(..excess);
                    c.cursor = c.entries.len() - 1;
                }
                Operation::Replace => {
                    let i = c.cursor;
                    c.entries[i] = request.to.clone();
                }
                Operation::Back => c.cursor -= 1,
                Operation::Forward => c.cursor += 1,
            }
        }
        self.publish(None);
        NavigationResolution::Committed
    }
    /// Cancel only this request; late cancellation cannot dismiss a newer dialog.
    pub fn cancel(&self, request: &NavigationRequest<R>) -> NavigationResolution {
        self.resolve(request, || false)
    }
    /// Remove unavailable routes (for example a deleted document), canceling pending
    /// decisions so they cannot resurrect one. If current disappears, use fallback.
    /// The application must obtain any dirty-form close approval before calling this.
    /// The predicate must be pure; fallback must identify an available route.
    pub fn retain(&self, mut available: impl FnMut(&R) -> bool, fallback: R) {
        let (entries, cursor) = {
            let c = self.core.borrow();
            (c.entries.clone(), c.cursor)
        };
        let current_survives = available(&entries[cursor]);
        let before = entries[..cursor].iter().filter(|r| available(r)).count();
        let mut kept: Vec<_> = entries.into_iter().filter(|r| available(r)).collect();
        let new_cursor = if current_survives {
            before
        } else {
            if let Some(i) = kept.iter().position(|r| *r == fallback) {
                i
            } else {
                kept.push(fallback);
                kept.len() - 1
            }
        };
        {
            let mut c = self.core.borrow_mut();
            c.entries = kept;
            c.cursor = new_cursor;
            let excess = c.entries.len().saturating_sub(c.capacity);
            if excess > 0 {
                // Keep a bounded window containing the selected fallback.
                let start = c.cursor.saturating_sub(c.capacity - 1);
                let end = (start + c.capacity).min(c.entries.len());
                c.entries = c.entries[start..end].to_vec();
                c.cursor -= start;
            }
        }
        self.publish(None);
    }
}
