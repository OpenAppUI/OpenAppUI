//! A typed form's editable values and acknowledged baseline have different lives.
use crate::FormFields;
use openapp_signals::{derived, ReadSignal, Signal, SignalSetFallback};

/// Typed form fields that support a tracked snapshot and explicit replacement.
/// `values()` retains the existing untracked submit-payload contract.
/// User-implementable: required `read_values`, `replace_values`; no item has a default.
pub trait EditableForm: FormFields + Clone {
    /// Read a snapshot while tracking dependencies for dirty-state updates.
    fn read_values(&self) -> Self::Values;
    /// Replace all editable fields with an explicit snapshot.
    fn replace_values(&self, value: &Self::Values);
}
/// Reusable state kept outside rebuildable view bodies. A save acknowledges its
/// submitted snapshot, never overwrites newer edits, and failures do nothing.
/// Construct in the application's retained scope, like other derived state.
#[derive(Clone)]
pub struct FormDraft<F: EditableForm>
where
    F::Values: Clone + PartialEq,
{
    fields: F,
    initial: F::Values,
    baseline: Signal<Option<F::Values>>,
    dirty: ReadSignal<bool>,
}
impl<F: EditableForm> FormDraft<F>
where
    F::Values: Clone + PartialEq,
{
    /// Retain a typed form and start without an acknowledged baseline.
    pub fn new(fields: F) -> Self {
        let initial = fields.values();
        let baseline = Signal::new(None::<F::Values>);
        let dirty = derived({
            let fields = fields.clone();
            let baseline = baseline.clone();
            let initial = initial.clone();
            move || {
                let current = fields.read_values();
                match baseline.get() {
                    Some(acknowledged) => acknowledged != current,
                    None => initial != current,
                }
            }
        });
        Self {
            fields,
            initial,
            baseline,
            dirty,
        }
    }
    /// The typed signals used by the form controls.
    pub fn fields(&self) -> &F {
        &self.fields
    }
    /// The last loaded or successfully saved snapshot.
    pub fn baseline_signal(&self) -> ReadSignal<Option<F::Values>> {
        self.baseline.read_only()
    }
    /// Whether the editable values differ from the acknowledged baseline, or,
    /// before the first acknowledgement, from the values the form started
    /// with: an untouched form that is still loading is not dirty.
    ///
    /// The tracked answer to the question [`Self::has_unsaved_changes`] answers
    /// synchronously; it follows the fields through
    /// [`EditableForm::read_values`] and settles with the reactive flush.
    pub fn dirty_signal(&self) -> ReadSignal<bool> {
        self.dirty.clone()
    }
    /// Synchronous leave-guard check: the same comparison as
    /// [`Self::dirty_signal`], read from the fields now. Before the first load
    /// acknowledgement it compares against the initial values, so an untouched
    /// loading form does not prompt. After a save it reads the latest fields
    /// immediately, without waiting for derived state to settle.
    pub fn has_unsaved_changes(&self) -> bool {
        let baseline = self.baseline.peek().unwrap_or_else(|| self.initial.clone());
        self.fields.values() != baseline
    }
    /// Validate and capture the submit payload synchronously.
    ///
    /// # Panics
    ///
    /// When `validate` returns an error whose
    /// [target](crate::FormErrorTarget) names no input field of
    /// [`FormFields::fields`] (a section, a note, a row, a missing index): the
    /// same check, with the same message, as `FormDialog`'s Apply. Only a
    /// refusal that names a field reads `fields()`.
    pub fn snapshot(&self) -> Result<F::Values, crate::FormError> {
        if let Err(error) = self.fields.validate() {
            crate::FormError::check_fields(&error, || self.fields.fields());
            return Err(error);
        }
        Ok(self.fields.values())
    }
    /// Apply the initial load once. Edits made while loading take precedence.
    /// Later mounts cannot replace an already acknowledged baseline.
    pub fn accept_loaded(&self, value: F::Values) {
        if self.baseline.peek().is_some() {
            return;
        }
        if self.fields.values() == self.initial {
            self.fields.replace_values(&value);
        }
        self.baseline.set(Some(value));
    }
    /// A successful write acknowledges exactly its submitted payload.
    pub fn accept_saved(&self, submitted: F::Values) {
        self.baseline.set(Some(submitted));
    }
    /// Reset to the most recently acknowledged server/disk snapshot, or the
    /// initial fields when no load/save has been acknowledged yet.
    pub fn reset(&self) {
        let value = self.baseline.peek().unwrap_or_else(|| self.initial.clone());
        self.fields.replace_values(&value);
    }
}
