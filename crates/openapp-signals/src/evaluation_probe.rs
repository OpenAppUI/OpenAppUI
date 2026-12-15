//! Test-only actual derived-body evaluation counts, independent of output equality.
use crate::SignalId;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
thread_local! { static COUNTERS: RefCell<HashMap<SignalId,Weak<Counter>>> = RefCell::new(HashMap::new()); }
struct Counter {
    id: SignalId,
    evaluations: Cell<u64>,
}
impl Drop for Counter {
    fn drop(&mut self) {
        let _ = COUNTERS.try_with(|all| {
            all.borrow_mut().remove(&self.id);
        });
    }
}
/// Borrowed observation lifetime; retaining it does not retain any signal or computation.
#[derive(Clone)]
pub struct EvaluationCounter(Rc<Counter>);
impl EvaluationCounter {
    /// Actual closure invocations since observation began, including equal outputs.
    pub fn get(&self) -> u64 {
        self.0.evaluations.get()
    }
}
/// Observe an existing output identity. Does not evaluate or subscribe to its value.
pub fn observe(id: SignalId) -> EvaluationCounter {
    COUNTERS.with(|all| {
        let mut all = all.borrow_mut();
        if let Some(counter) = all.get(&id).and_then(Weak::upgrade) {
            return EvaluationCounter(counter);
        }
        let counter = Rc::new(Counter {
            id,
            evaluations: Cell::new(0),
        });
        all.insert(id, Rc::downgrade(&counter));
        EvaluationCounter(counter)
    })
}
/// Record one actual derived closure invocation for existing observers.
pub(crate) fn evaluated(id: SignalId) {
    let counter = COUNTERS.with(|all| all.borrow().get(&id).and_then(Weak::upgrade));
    if let Some(counter) = counter {
        counter.evaluations.set(counter.evaluations.get() + 1);
    }
}
