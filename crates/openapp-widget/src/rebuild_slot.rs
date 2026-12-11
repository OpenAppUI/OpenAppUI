//! [`RebuildSlot`]: what the most recent build published, reachable from
//! outside the window body.

use std::{cell::RefCell, rc::Rc};

/// The value the most recent build of a window body published, for code
/// outside that body (a test, a menu action, another window) that needs a
/// widget's handle.
///
/// Prefer handle-first wherever the widget offers it: make the handle before
/// the widget, give it with `with_handle(&handle)`, and keep the handle; it
/// follows every rebuild on its own. A `RebuildSlot` is for handles a widget
/// only hands out after it is built (`TextField::handle`, a palette's
/// signals). The body publishes them on every build, so a hot-reload rebuild
/// replaces the old build's handles instead of leaving them stale.
///
/// [`get`](Self::get) is tracked: a derived or effect that reads the slot runs
/// again when a rebuild publishes. Clones share the slot.
///
/// ```
/// use openapp_widget::RebuildSlot;
/// let slot = RebuildSlot::new();
/// assert_eq!(slot.get(), None::<u32>);
/// slot.publish(1); // the first build
/// slot.publish(2); // a rebuild replaces it
/// assert_eq!(slot.clone().get(), Some(2));
/// ```
pub struct RebuildSlot<T: 'static> {
    value: Rc<RefCell<Option<T>>>,
    published: openapp_signals::Signal<u64>,
}

impl<T: 'static> Clone for RebuildSlot<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            published: self.published.clone(),
        }
    }
}

impl<T: 'static> Default for RebuildSlot<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: 'static> RebuildSlot<T> {
    /// An empty slot: nothing built yet.
    pub fn new() -> Self {
        Self {
            value: Rc::new(RefCell::new(None)),
            published: openapp_signals::Signal::new(0),
        }
    }

    /// Replace the slot's value with this build's, dropping the previous
    /// build's, and wake every reader.
    pub fn publish(&self, value: T) {
        let previous = self.value.borrow_mut().replace(value);
        // Drop the old build's value outside the borrow: its destructor may
        // reach this slot.
        drop(previous);
        self.published.update(|n| *n = n.wrapping_add(1));
    }

    /// The most recent build's value, or `None` before the first build.
    /// Tracked: a reader runs again when a rebuild publishes.
    pub fn get(&self) -> Option<T>
    where
        T: Clone,
    {
        let _ = self.published.get();
        self.value.borrow().clone()
    }
}
