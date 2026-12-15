//! Explicit, serialized application edits over an owned value model.
use openapp_signals::{ReadSignal, Signal, SignalBinding, SignalEdit, SignalSetFallback};
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// Why an application edit could not proceed.
///
/// - `Busy`: [`EditStore::begin`], [`EditStore::edit`], [`EditStore::execute`],
///   [`EditStore::undo`], [`EditStore::redo`] and [`EditStore::checkpoint`],
///   while a transaction owns the model.
/// - `ForeignCheckpoint`: [`EditStore::acknowledge_saved`].
/// - `InvalidCommand`: [`EditStore::execute`] and [`EditTransaction::commit_with`].
///
/// [`Display`](std::fmt::Display) is a fixed English diagnostic for logs and
/// panics. It is not localized: an interface that tells the user about a
/// refused edit matches the variant and shows its own translated text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    /// A preview transaction already owns the model. Finish or cancel it first.
    Busy,
    /// The save checkpoint belongs to a different store.
    ForeignCheckpoint,
    /// The command did not reproduce and reverse its proposed change.
    InvalidCommand,
}
impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "an edit transaction is active",
            Self::ForeignCheckpoint => "checkpoint belongs to another edit store",
            Self::InvalidCommand => "command is not a reversible description of this edit",
        })
    }
}
impl std::error::Error for EditError {}

/// Reactive application-history metadata. Labels exclude the localized Undo/Redo prefix.
///
/// Published by [`EditStore::status_signal`], for enabling and labelling an application's Undo and Redo commands.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct EditStatus {
    /// The next undo label, or None when undo is unavailable (including during preview).
    pub undo_label: Option<String>,
    /// The next redo label, or None when redo is unavailable.
    pub redo_label: Option<String>,
    /// Whether the current value differs in revision from the acknowledged saved value.
    pub dirty: bool,
    /// Whether a transaction has exclusive write ownership.
    pub busy: bool,
}

/// An exact save payload and its revision identity. Acknowledge this token only
/// after *this payload* has been stored successfully. A later edit stays dirty.
/// Tokens from discarded undo branches remain valid descriptions of saved data.
/// The token can travel to a storage worker and back when `T: Send`; the store
/// itself remains on the UI thread.
#[derive(Clone)]
pub struct EditCheckpoint<T> {
    owner: Arc<()>,
    revision: u64,
    value: T,
}
impl<T> EditCheckpoint<T> {
    /// The immutable value to serialize or clone for a worker.
    pub fn value(&self) -> &T {
        &self.value
    }
}

/// A compact reversible application operation. Both methods must be pure,
/// deterministic transformations of the supplied value: no IO or signal writes.
/// The store validates both directions before recording the command. It may call
/// these methods multiple times on private candidates. Capture stable IDs and
/// the minimal data required to restore order and values, not mutable handles.
///
/// User-implementable: required `apply`, `undo`.
pub trait UndoCommand<T>: 'static {
    /// Apply the operation to its preceding value.
    fn apply(&self, value: &mut T);
    /// Restore its preceding value from its resulting value.
    fn undo(&self, value: &mut T);
}
struct Snapshot<T> {
    before: T,
    after: T,
}
impl<T: Clone + 'static> UndoCommand<T> for Snapshot<T> {
    fn apply(&self, value: &mut T) {
        *value = self.after.clone();
    }
    fn undo(&self, value: &mut T) {
        *value = self.before.clone();
    }
}
struct Entry<T> {
    label: String,
    command: Rc<dyn UndoCommand<T>>,
    from: u64,
    to: u64,
}
struct Core<T> {
    undo: Vec<Entry<T>>,
    redo: Vec<Entry<T>>,
    capacity: usize,
    current: u64,
    next: u64,
    saved: Option<u64>,
    busy: bool,
    preview_changed: bool,
}

/// A single writable owner for an application value and its bounded undo history.
///
/// Cloning a store aliases the same owner and history; it does not fork the model.
/// Changes are opt-in: use [`Self::edit`], [`Self::begin`], or an explicitly
/// requested [`Self::binding`]. Nothing observes arbitrary signal writes.
/// `T::clone` must produce an independent value snapshot; do not put writable
/// signals, shared mutable pointers, or external resources in `T`. Snapshots cost
/// O(model size) per preview and snapshot entry. [`UndoCommand`] retains compact
/// history deltas, while still cloning private candidates for atomic validation.
/// Use persistent value collections for larger models; text documents keep their
/// specialized history. Keep selection, viewport and focused text history separate.
///
/// A live transaction serializes writers. Other edits, undo/redo and checkpoints
/// return [`EditError::Busy`]; cancellation therefore cannot overwrite unrelated
/// changes. Read-only views continue to observe previews. Retaining a store across
/// view rebuilds retains its history; dropping a transaction cancels its preview.
///
/// ```no_run
/// # use openapp_model as openapp;
/// use openapp::EditStore;
/// let document = EditStore::new(vec![10_i32, 20], 100);
/// document.edit("Delete first", |items| { items.remove(0); }).unwrap();
/// let mut drag = document.begin("Move selection").unwrap();
/// drag.preview(|items| items[0] = 25);
/// drag.preview(|items| items[0] = 30);
/// drag.commit(); // one undo entry; dropping instead would cancel
/// document.undo().unwrap();
/// assert_eq!(document.value_signal().peek(), vec![20]);
/// let saving = document.checkpoint().unwrap();
/// // Serialize saving.value(); only after that payload is saved successfully:
/// document.acknowledge_saved(&saving).unwrap();
/// ```
pub struct EditStore<T: Clone + PartialEq + 'static> {
    core: Rc<RefCell<Core<T>>>,
    value: Signal<T>,
    status: Signal<EditStatus>,
    owner: Arc<()>,
}
impl<T: Clone + PartialEq + 'static> Clone for EditStore<T> {
    fn clone(&self) -> Self {
        Self {
            core: self.core.clone(),
            value: self.value.clone(),
            status: self.status.clone(),
            owner: self.owner.clone(),
        }
    }
}
impl<T: Clone + PartialEq + 'static> EditStore<T> {
    /// Start with an acknowledged clean value. `capacity` bounds undo entries;
    /// zero disables undo retention without disabling editing or dirty tracking.
    pub fn new(value: T, capacity: usize) -> Self {
        Self {
            core: Rc::new(RefCell::new(Core {
                undo: Vec::new(),
                redo: Vec::new(),
                capacity,
                current: 0,
                next: 1,
                saved: Some(0),
                busy: false,
                preview_changed: false,
            })),
            value: Signal::new_shared_payload(value),
            status: Signal::new(EditStatus {
                undo_label: None,
                redo_label: None,
                dirty: false,
                busy: false,
            }),
            owner: Arc::new(()),
        }
    }
    /// The current model, including previews. No writable signal escapes.
    pub fn value_signal(&self) -> ReadSignal<T> {
        self.value.read_only()
    }
    /// Reactive titles, eligibility and dirty state for menus, buttons and palettes.
    pub fn status_signal(&self) -> ReadSignal<EditStatus> {
        self.status.read_only()
    }
    fn publish_status(&self) {
        let next = {
            let c = self.core.borrow();
            EditStatus {
                undo_label: if c.busy {
                    None
                } else {
                    c.undo.last().map(|e| e.label.clone())
                },
                redo_label: if c.busy {
                    None
                } else {
                    c.redo.last().map(|e| e.label.clone())
                },
                dirty: c.preview_changed || Some(c.current) != c.saved,
                busy: c.busy,
            }
        };
        self.status.set_if_changed(next);
    }
    /// Acquire exclusive write ownership. No history entry is created until commit.
    pub fn begin(&self, label: impl Into<String>) -> Result<EditTransaction<T>, EditError> {
        // Run user conversion/cloning before acquiring the lease: a panic must not lock it.
        let label = label.into();
        let before = self.value.peek();
        {
            let mut c = self.core.borrow_mut();
            if c.busy {
                return Err(EditError::Busy);
            }
            c.busy = true;
        }
        let transaction = EditTransaction {
            store: self.clone(),
            before: Some(before),
            label,
        };
        self.publish_status();
        Ok(transaction)
    }
    /// Apply one atomic edit. A panic in the closure publishes nothing and releases
    /// the transaction; an unchanged value preserves both redo and the checkpoint.
    pub fn edit(
        &self,
        label: impl Into<String>,
        edit: impl FnOnce(&mut T),
    ) -> Result<bool, EditError> {
        let mut transaction = self.begin(label)?;
        transaction.preview(edit);
        Ok(transaction.commit())
    }
    /// Execute a compact command as one entry. Invalid inverses are rejected
    /// without publishing a committed edit. Candidate cloning keeps failures atomic.
    pub fn execute(
        &self,
        label: impl Into<String>,
        command: impl UndoCommand<T>,
    ) -> Result<bool, EditError> {
        let mut edit = self.begin(label)?;
        edit.preview(|value| command.apply(value));
        edit.commit_with(command)
    }

    /// An explicit undo-recording binding. Each effective discrete write is one entry;
    /// project fields with `SignalBinding::project` or `field!` as usual. Use a
    /// transaction instead for custom gestures. Sliders and dials automatically
    /// use the binding's editing lease to group pointer previews. Writes during a
    /// transaction return false, and [`SignalBinding::begin_edit`] on this binding
    /// returns `None`; disable the control while `status_signal().get().busy`
    /// ([`Self::status_signal`]).
    pub fn binding(&self, label: impl Into<String>) -> SignalBinding<T> {
        let label = label.into();
        let writer = self.clone();
        let owner = self.clone();
        let gesture_label = label.clone();
        SignalBinding::with_writer(self.value.read_only(), move |value| {
            writer
                .edit(label.clone(), |model| *model = value)
                .unwrap_or(false)
        })
        .with_edit(move || {
            let transaction = owner.begin(gesture_label.clone()).ok()?;
            let active = Rc::new(RefCell::new(Some(transaction)));
            let writer = active.clone();
            let binding = SignalBinding::with_writer(owner.value_signal(), move |value| {
                writer
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(|edit| edit.preview(|model| *model = value))
            });
            Some(SignalEdit::new(binding, move |commit| {
                let edit = active.borrow_mut().take();
                if let Some(edit) = edit {
                    if commit {
                        edit.commit();
                    }
                }
            }))
        })
    }

    /// Undo one committed entry; false means there was no entry.
    pub fn undo(&self) -> Result<bool, EditError> {
        self.travel(false)
    }
    /// Redo one undone entry; false means there was no entry.
    pub fn redo(&self) -> Result<bool, EditError> {
        self.travel(true)
    }
    fn travel(&self, forward: bool) -> Result<bool, EditError> {
        let command = {
            let c = self.core.borrow();
            if c.busy {
                return Err(EditError::Busy);
            }
            let entries = if forward { &c.redo } else { &c.undo };
            let Some(entry) = entries.last() else {
                return Ok(false);
            };
            entry.command.clone()
        };
        let mut transaction = self.begin("History travel")?;
        transaction.preview(|value| {
            if forward {
                command.apply(value)
            } else {
                command.undo(value)
            }
        });
        {
            let mut c = self.core.borrow_mut();
            let entry = if forward {
                c.redo.pop().unwrap()
            } else {
                c.undo.pop().unwrap()
            };
            c.current = if forward { entry.to } else { entry.from };
            if forward {
                c.undo.push(entry);
            } else {
                c.redo.push(entry);
            }
            c.busy = false;
            c.preview_changed = false;
        }
        transaction.before = None;
        self.publish_status();
        Ok(true)
    }
    /// Capture the exact committed payload for a save. Preview values cannot be saved.
    pub fn checkpoint(&self) -> Result<EditCheckpoint<T>, EditError> {
        let c = self.core.borrow();
        if c.busy {
            return Err(EditError::Busy);
        }
        Ok(EditCheckpoint {
            owner: self.owner.clone(),
            revision: c.current,
            value: self.value.peek(),
        })
    }
    /// Mark recovered/imported content as not yet saved without changing history.
    pub fn mark_unsaved(&self) {
        self.core.borrow_mut().saved = None;
        self.publish_status();
    }
    /// Whether a checkpoint still names the current settled state.
    pub fn matches_checkpoint(&self, checkpoint: &EditCheckpoint<T>) -> bool {
        let c = self.core.borrow();
        Arc::ptr_eq(&self.owner, &checkpoint.owner) && !c.busy && c.current == checkpoint.revision
    }
    /// Acknowledge a successful save of this exact checkpoint. May be called while
    /// another edit is previewing; that preview remains dirty. Storage ordering and
    /// failures remain the application's responsibility. Never acknowledge on start.
    pub fn acknowledge_saved(&self, checkpoint: &EditCheckpoint<T>) -> Result<(), EditError> {
        if !Arc::ptr_eq(&self.owner, &checkpoint.owner) {
            return Err(EditError::ForeignCheckpoint);
        }
        self.core.borrow_mut().saved = Some(checkpoint.revision);
        self.publish_status();
        Ok(())
    }
}

/// Exclusive, scoped edit ownership. Preview as often as necessary, then commit
/// once or cancel. Dropping this guard (including on unwinding/teardown) cancels.
/// Preview closures modify a private candidate; a panic leaves the last preview
/// intact until this guard is cancelled/dropped. No callbacks run under model borrows.
#[must_use = "dropping the transaction cancels its preview"]
pub struct EditTransaction<T: Clone + PartialEq + 'static> {
    store: EditStore<T>,
    before: Option<T>,
    label: String,
}
impl<T: Clone + PartialEq + 'static> EditTransaction<T> {
    /// Change the latest preview atomically. Return whether the model changed.
    pub fn preview(&mut self, edit: impl FnOnce(&mut T)) -> bool {
        // `before` is present until the transaction finishes or cancels.
        let Some(before) = self.before.as_ref() else {
            return false;
        };
        let mut candidate = self.store.value.peek();
        edit(&mut candidate);
        let changed_from_start = candidate != *before;
        let changed = self.store.value.set_if_changed(candidate);
        self.store.core.borrow_mut().preview_changed = changed_from_start;
        self.store.publish_status();
        changed
    }
    /// Commit all previews as one entry. Returning to the starting value is a no-op
    /// that preserves redo. Every effective commit gets a never-reused revision.
    pub fn commit(self) -> bool {
        let Some(before) = self.before.clone() else {
            return false;
        };
        let command = Snapshot {
            before,
            after: self.store.value.peek(),
        };
        self.finish(Rc::new(command))
    }
    /// Commit a preview using a compact command instead of retaining full model
    /// snapshots. Validate both directions; rejection cancels the preview.
    pub fn commit_with(self, command: impl UndoCommand<T>) -> Result<bool, EditError> {
        let Some(before) = self.before.as_ref() else {
            return Ok(false);
        };
        let after = self.store.value.peek();
        let mut applied = before.clone();
        command.apply(&mut applied);
        let mut reverted = after.clone();
        command.undo(&mut reverted);
        if applied != after || reverted != *before {
            return Err(EditError::InvalidCommand);
        }
        Ok(self.finish(Rc::new(command)))
    }
    fn finish(mut self, command: Rc<dyn UndoCommand<T>>) -> bool {
        let changed = self
            .before
            .as_ref()
            .is_some_and(|before| self.store.value.peek() != *before);
        let retired = {
            let mut c = self.store.core.borrow_mut();
            let mut retired = Vec::new();
            if changed {
                let to = c.next;
                c.next = c.next.checked_add(1).expect("edit revision exhausted");
                let entry = Entry {
                    label: self.label.clone(),
                    command,
                    from: c.current,
                    to,
                };
                c.current = to;
                retired.append(&mut c.redo);
                c.undo.push(entry);
                let excess = c.undo.len().saturating_sub(c.capacity);
                retired.extend(c.undo.drain(..excess));
            }
            c.busy = false;
            c.preview_changed = false;
            retired
        };
        self.before = None;
        self.store.publish_status();
        drop(retired);
        changed
    }
    /// Restore the starting value without changing history or saved identity.
    pub fn cancel(self) {
        drop(self);
    }
}
impl<T: Clone + PartialEq + 'static> Drop for EditTransaction<T> {
    fn drop(&mut self) {
        if let Some(before) = self.before.take() {
            if self.store.core.borrow().preview_changed {
                self.store.value.set(before);
            }
            {
                let mut c = self.store.core.borrow_mut();
                c.busy = false;
                c.preview_changed = false;
            }
            self.store.publish_status();
        }
    }
}
