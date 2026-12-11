//! Shared unwind-safe ownership for a detached timer or animation tick.
use std::{any::Any, cell::RefCell, rc::Rc};

pub(crate) trait TickRegistry {
    type Entry: ?Sized;
    fn entries_mut(&mut self) -> &mut Vec<(u64, Box<Self::Entry>)>;
    fn advancing_mut(&mut self) -> &mut bool;
}

pub(crate) struct AdvanceGuard<R: TickRegistry> {
    registry: Rc<RefCell<R>>,
    pub(crate) entries: Vec<(u64, Box<R::Entry>)>,
}

impl<R: TickRegistry> AdvanceGuard<R> {
    pub(crate) fn new(registry: &Rc<RefCell<R>>) -> Self {
        let mut inner = registry.borrow_mut();
        *inner.advancing_mut() = true;
        let entries = std::mem::take(inner.entries_mut());
        Self {
            registry: Rc::clone(registry),
            entries,
        }
    }
}

impl<R: TickRegistry> Drop for AdvanceGuard<R> {
    fn drop(&mut self) {
        let mut inner = self.registry.borrow_mut();
        // Mid-tick registrations are already in the registry. Retain them and
        // append the surviving detached entries, on normal return or unwind.
        inner.entries_mut().append(&mut self.entries);
        *inner.advancing_mut() = false;
    }
}

#[derive(Default)]
pub(crate) struct TickPanics {
    first: Option<Box<dyn Any + Send>>,
}

impl TickPanics {
    pub(crate) fn record(&mut self, registry: &str, id: u64, payload: Box<dyn Any + Send>) {
        if self.first.is_none() {
            self.first = Some(payload);
        } else {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("<non-string panic>");
            log::error!(target: "openapp::widget", "additional {registry} tick panic: entry={id} panic_msg={message}");
        }
    }

    pub(crate) fn resume(self) {
        if let Some(payload) = self.first {
            std::panic::resume_unwind(payload);
        }
    }
}

pub(crate) fn catch_tick<T>(tick: impl FnOnce() -> T) -> std::thread::Result<T> {
    let depth = openapp_trace::__parent_depth();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(tick));
    if result.is_err() {
        openapp_trace::__truncate_parent_stack(depth);
    }
    result
}
