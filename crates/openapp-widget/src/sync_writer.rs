//! [`SyncWriter`] — the one named type for a SYNCHRONOUS command into a
//! widget's own model.
//!
//! Policy P11 keeps callbacks off the public API: an occurrence an app or a
//! widget observes is an `Event<T>`. A few runtime → widget hooks are not
//! occurrences at all. They are writes the runtime performs inline,
//! mid-dispatch, whose result the rest of that same dispatch reads. The caret
//! writer is the case in point: during IME dispatch the runtime mutates the
//! text model, writes the caret through the widget's writer, and the next
//! composition step and the IME cursor rectangle assume the caret is already
//! there. An `Event` would defer the write to the flush and leave the caret
//! stale between keystrokes in one batch; a `Signal` would be a second copy of
//! the caret beside the editor's own model.
//!
//! Such a hook is typed `SyncWriter<T>`, never a bare `Rc<dyn Fn(T)>`, so the
//! design reasoning and the gate agree: `tests/misc_13/conf_api_no_callbacks.rs`
//! exempts exactly this type (and pins that it is defined once, here), not a
//! name or a comment.

use std::rc::Rc;

/// A synchronous writer into a widget's own model: the runtime calls
/// [`Self::write`] inline and reads the effect in the same dispatch. Cheap to
/// clone (one `Rc`). Build one from the closure that performs the write.
#[derive(Clone)]
pub struct SyncWriter<T: 'static>(Rc<dyn Fn(T)>);

impl<T: 'static> SyncWriter<T> {
    /// The writer that performs `write`.
    pub fn new(write: impl Fn(T) + 'static) -> Self {
        Self(Rc::new(write))
    }

    /// A writer that does nothing: the default of a hook a caller need not
    /// supply (a caretless registration).
    pub fn noop() -> Self {
        Self(Rc::new(|_| {}))
    }

    /// Perform the write, now.
    pub fn write(&self, value: T) {
        (self.0)(value)
    }
}

impl<T: 'static> std::fmt::Debug for SyncWriter<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncWriter")
    }
}
