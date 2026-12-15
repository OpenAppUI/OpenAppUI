//! Explicit preview/accept/revert over an existing binding, with optimistic conflict checks.
use crate::{ReadSignal, Signal, SignalBinding};
use std::{cell::RefCell, rc::Rc};

/// Why an [`EditSession`] or aggregate edit refused an operation: the edited value
/// changed outside the session, the session already finished, or the binding's
/// owner refused the write. Nothing is overwritten in any of these cases.
///
/// [`Display`](std::fmt::Display) is a fixed English diagnostic for logs and
/// panics. It is not localized: an interface that tells the user about a
/// refused edit matches the variant and shows its own translated text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditSessionError {
    /// Another writer changed the edited value; it must not be overwritten.
    Conflict,
    /// Accept or cancel already finished the session.
    Finished,
    /// The binding owner refused the requested write.
    Rejected,
}
impl std::fmt::Display for EditSessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Conflict => "edited value changed externally",
            Self::Finished => "edit session has finished",
            Self::Rejected => "binding owner rejected the edit",
        })
    }
}
impl std::error::Error for EditSessionError {}

/// One accepted change, suitable for recording in application history.
/// Undo/redo check the expected value before writing through the original binding.
pub struct ValueEdit<T: Clone + PartialEq + 'static> {
    target: SignalBinding<T>,
    before: T,
    after: T,
}
impl<T: Clone + PartialEq + 'static> ValueEdit<T> {
    /// Value before the first preview.
    pub fn before(&self) -> &T {
        &self.before
    }
    /// Final accepted value.
    pub fn after(&self) -> &T {
        &self.after
    }
    /// Restore the original value if the accepted value is still current.
    pub fn undo(&self) -> Result<(), EditSessionError> {
        replace(&self.target, &self.after, &self.before).map(|_| ())
    }
    /// Reapply after undo, refusing to overwrite an intervening edit.
    pub fn redo(&self) -> Result<(), EditSessionError> {
        replace(&self.target, &self.before, &self.after).map(|_| ())
    }
}
/// Replace the expected value and verify what the binding owner actually applied.
fn replace<T: Clone + PartialEq + 'static>(
    target: &SignalBinding<T>,
    expected: &T,
    next: &T,
) -> Result<T, EditSessionError> {
    let current = target.peek();
    if current != *expected {
        return Err(EditSessionError::Conflict);
    }
    // Preserve the conflict check even for a repeated value. The validated
    // snapshot is already the desired result; no write or post-write read is needed.
    if current == *next {
        return Ok(current);
    }
    target.set_if_changed(next.clone());
    let applied = target.peek();
    if applied != *next {
        return Err(EditSessionError::Rejected);
    }
    Ok(applied)
}

/// Explicit editing session. Preview writes through the original binding; no
/// second writable signal or bridge effect is created. Dropping leaves the last
/// preview in place: rollback must be requested explicitly, never during unwind.
/// Construct from a projected field to preserve unrelated concurrent changes.
#[must_use = "Accept or cancel the edit explicitly; dropping keeps its preview"]
#[derive(Clone)]
pub struct EditSession<T: Clone + PartialEq + 'static> {
    inner: Rc<SessionState<T>>,
}
struct SessionState<T: Clone + PartialEq + 'static> {
    target: SignalBinding<T>,
    before: T,
    last: RefCell<T>,
    finished: Signal<bool>,
    error: Signal<Option<EditSessionError>>,
}
impl<T: Clone + PartialEq + 'static> EditSession<T> {
    /// Capture the current value. Equality must be reflexive for session values.
    /// Clones share the session, including its completion and conflict state.
    pub fn new(target: impl Into<SignalBinding<T>>) -> Self {
        let target = target.into();
        let before = target.peek();
        Self {
            inner: Rc::new(SessionState {
                target,
                last: RefCell::new(before.clone()),
                before,
                finished: Signal::new(false),
                error: Signal::new(None),
            }),
        }
    }
    // Share the original snapshot with composed editors. It is immutable for
    // the session's lifetime; handle clones never need another value copy.
    /// Borrow the immutable original snapshot shared by all session handles.
    pub(crate) fn original(&self) -> &T {
        &self.inner.before
    }
    /// Reject finished sessions and external changes to the last preview value.
    fn check(&self) -> Result<(), EditSessionError> {
        let error = if self.inner.finished.peek() {
            Some(EditSessionError::Finished)
        } else if self.inner.target.peek() != *self.inner.last.borrow() {
            Some(EditSessionError::Conflict)
        } else {
            None
        };
        self.inner.error.set_if_changed(error);
        error.map_or(Ok(()), Err)
    }
    /// Reactive completion state, useful for disabling editing controls.
    pub fn finished_signal(&self) -> ReadSignal<bool> {
        self.inner.finished.read_only()
    }
    /// Last conflict/completion error, including writes attempted by a widget.
    pub fn error_signal(&self) -> ReadSignal<Option<EditSessionError>> {
        self.inner.error.read_only()
    }
    /// A widget binding whose writes preview through this session. Reads use the
    /// original source; no second writable value or bridge effect is created.
    /// Rejected writes leave the source unchanged and publish through
    /// [`Self::error_signal`]. Use [`Self::finished_signal`] to disable the
    /// control after accept/cancel.
    pub fn binding(&self) -> SignalBinding<T> {
        let tracked = self.inner.target.clone();
        let untracked = tracked.clone();
        let edit = self.clone();
        SignalBinding::with_accessors(
            move || tracked.get(),
            move || untracked.peek(),
            move |value| edit.preview_changed(value).unwrap_or(false),
        )
    }
    /// Apply another preview, refusing to overwrite an external change.
    pub fn preview(&self, value: T) -> Result<(), EditSessionError> {
        self.preview_changed(value).map(|_| ())
    }
    // Reuse the value that replace verified against the source. Widget writers
    // also reuse its change result, instead of cloning the collection again.
    /// Apply a preview and report whether its verified value changed.
    fn preview_changed(&self, value: T) -> Result<bool, EditSessionError> {
        self.check()?;
        let last = self.inner.last.borrow().clone();
        let applied = match replace(&self.inner.target, &last, &value) {
            Ok(applied) => applied,
            Err(error) => {
                self.inner.error.set_if_changed(Some(error));
                return Err(error);
            }
        };
        let changed = last != applied;
        *self.inner.last.borrow_mut() = applied;
        Ok(changed)
    }
    /// Accept once. An unchanged session produces no history entry.
    pub fn accept(&self) -> Result<Option<ValueEdit<T>>, EditSessionError> {
        self.check()?;
        let after = self.inner.last.borrow().clone();
        self.inner.finished.set(true);
        Ok((self.inner.before != after).then(|| ValueEdit {
            target: self.inner.target.clone(),
            before: self.inner.before.clone(),
            after,
        }))
    }
    /// Restore the original value unless another writer changed the edited field.
    pub fn cancel(&self) -> Result<(), EditSessionError> {
        self.check()?;
        let last = self.inner.last.borrow().clone();
        if let Err(error) = replace(&self.inner.target, &last, &self.inner.before) {
            self.inner.error.set_if_changed(Some(error));
            return Err(error);
        }
        self.inner.finished.set(true);
        Ok(())
    }
}
