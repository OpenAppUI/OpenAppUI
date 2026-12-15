//! Shared validated document sessions; Property owns drafts and atomic Apply.
use crate::{Property, PropertyError, PropertyValueState};
use std::{rc::Rc, sync::Arc};
pub(crate) trait RevisionedDocument: Clone + PartialEq + Send + Sync + 'static {
    fn revision(&self) -> u64;
    fn set_revision(&mut self, revision: u64);
}
/// A document validator shared by a session's previews and commits.
type Validator<T> = Rc<dyn Fn(&T) -> Result<(), PropertyError>>;
pub(crate) struct DocumentSession<T: RevisionedDocument> {
    pub property: Property<T>,
    validate: Validator<T>,
    snapshot: openapp_signals::ReadSignal<Arc<T>>,
}
impl<T: RevisionedDocument> DocumentSession<T> {
    pub fn new(
        property: Property<T>,
        validate: impl Fn(&T) -> Result<(), PropertyError> + 'static,
    ) -> Result<Self, PropertyError> {
        validate(&property.draft_cell().peek())?;
        let draft = property.draft_cell();
        let snapshot = openapp_signals::derived_with_eq(
            |a: &Arc<T>, b: &Arc<T>| a == b,
            move || Arc::new(draft.get()),
        );
        Ok(Self {
            property,
            validate: Rc::new(validate),
            snapshot,
        })
    }
    /// The source's current document. An unavailable source refuses with its
    /// own reason when it gave one.
    pub fn source(&self) -> Result<T, PropertyError> {
        match self.property.current() {
            PropertyValueState::Value(value) => Ok(value),
            PropertyValueState::Unavailable(reason) if !reason.is_empty() => Err(
                PropertyError::new(crate::PropertyErrorKind::Unavailable, reason),
            ),
            _ => Err(PropertyError::new(
                crate::PropertyErrorKind::Unavailable,
                crate::bundled_i18n::tr!("editor-error-document-unavailable"),
            )),
        }
    }
    pub fn document(&self) -> Arc<T> {
        self.snapshot.get()
    }
    pub fn begin(&self) -> Result<T, PropertyError> {
        self.property.sync_if_clean();
        self.property.check_access()?;
        if self.property.is_dirty() {
            return Err(PropertyError::new(
                crate::PropertyErrorKind::Busy,
                crate::bundled_i18n::tr!("editor-error-finish-current-edit"),
            ));
        }
        Ok(self.property.draft_cell().peek())
    }
    pub(crate) fn preview(
        &self,
        base: &T,
        edit: impl FnOnce(&mut T) -> Result<(), PropertyError>,
    ) -> Result<(), PropertyError> {
        let result = self.preview_checked(base, edit);
        if let Err(error) = &result {
            self.property.report_error(error.clone());
        }
        result
    }
    fn preview_checked(
        &self,
        base: &T,
        edit: impl FnOnce(&mut T) -> Result<(), PropertyError>,
    ) -> Result<(), PropertyError> {
        self.property.check_access()?;
        if self.source()?.revision() != base.revision() {
            return Err(PropertyError::new(
                crate::PropertyErrorKind::Stale,
                crate::bundled_i18n::tr!("editor-error-document-changed"),
            ));
        }
        let mut next = base.clone();
        edit(&mut next)?;
        if next == *base {
            self.property.draft_cell().set_if_changed(next);
            self.property.clear_error();
            return Ok(());
        }
        next.set_revision(base.revision().checked_add(1).ok_or_else(|| {
            PropertyError::new(
                crate::PropertyErrorKind::Limit,
                crate::bundled_i18n::tr!("editor-error-revision-exhausted"),
            )
        })?);
        (self.validate)(&next)?;
        self.property.draft_cell().set_if_changed(next);
        self.property.clear_error();
        Ok(())
    }
    pub fn commit(&self) -> Result<bool, PropertyError> {
        let result = (self.validate)(&self.property.draft_cell().peek())
            .and_then(|()| self.property.apply());
        if let Err(error) = &result {
            self.property.report_error(error.clone());
            self.property.rollback_after_failure();
        }
        result
    }
    pub(crate) fn edit(
        &self,
        edit: impl FnOnce(&mut T) -> Result<(), PropertyError>,
    ) -> Result<bool, PropertyError> {
        let result = (|| {
            let base = self.begin()?;
            self.preview(&base, edit)?;
            self.commit()
        })();
        if let Err(error) = &result {
            self.property.report_error(error.clone());
        }
        result
    }
    pub fn cancel(&self) {
        self.property.cancel();
    }
    pub fn validate_current(&self) -> bool {
        match (self.validate)(&self.document()) {
            Ok(()) => true,
            Err(error) => {
                self.property.report_error(error);
                false
            }
        }
    }
}
