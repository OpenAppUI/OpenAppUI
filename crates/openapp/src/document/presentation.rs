//! Thin confirmation composition over the existing modal host.
use super::*;
use crate::prelude::*;
/// The strings of the document close confirmation. [`Default`] takes them
/// from the bundled catalogs (`document-close-*`, `document-untitled`) in the
/// language active when it is called; an application sets its own wording by
/// replacing fields.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DocumentCloseLabels {
    /// Dialog title.
    pub title: String,
    /// Save button.
    pub save: String,
    /// Discard button.
    pub discard: String,
    /// Cancel button.
    pub cancel: String,
    /// Name for a document without a committed location.
    pub untitled: String,
}
impl Default for DocumentCloseLabels {
    fn default() -> Self {
        Self {
            title: word("document-close-title", "Save changes before closing?"),
            save: word("document-close-save", "Save changes"),
            discard: word("document-close-discard", "Discard changes"),
            cancel: word("document-close-cancel", "Keep editing"),
            untitled: word("document-untitled", "Untitled"),
        }
    }
}
/// What the close confirmation shows for a document's error, in the active
/// language. A [`DocumentError::Failed`] carries the codec's or the storage's
/// own message and is shown as it is.
fn error_text(error: &DocumentError) -> String {
    let (key, english) = match error {
        DocumentError::Busy => (
            "document-error-busy",
            "Another document operation is in progress",
        ),
        DocumentError::Unsettled => (
            "document-error-unsettled",
            "Finish composition or the edit preview before saving or closing",
        ),
        DocumentError::Retired => ("document-error-retired", "This document has been closed"),
        DocumentError::Stale => (
            "document-error-stale",
            "The document changed; confirm the operation again",
        ),
        DocumentError::NoLocation => (
            "document-error-no-location",
            "Choose a location with Save As",
        ),
        DocumentError::ExternalChange => (
            "document-error-external-change",
            "The file changed on disk; choose Save As or explicitly overwrite it",
        ),
        DocumentError::Failed(message) => return message.clone(),
    };
    word(key, english)
}
/// Mount once outside a dynamic document body. Visibility is a one-way projection
/// of the coordinator; all decisions go back through its content-token checks.
/// Escape/outside dismissal is disabled so no unrelated visibility write can
/// authorize or lose a pending document decision. Keep editing cancels it.
pub fn document_close_dialog(
    coordinator: DocumentCloseCoordinator,
    labels: DocumentCloseLabels,
) -> crate::ModalDialog {
    let visible = Signal::new(false);
    effect({
        let c = coordinator.clone();
        let visible = visible.clone();
        move || {
            visible.set_if_changed(c.prompt().is_some());
        }
    });
    let status = text_fn({
        let c = coordinator.clone();
        move || {
            c.prompt()
                .map(|p| {
                    p.documents
                        .into_iter()
                        .map(|d| {
                            let name = d
                                .location
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| labels.untitled.clone());
                            match d.error {
                                Some(error) => format!("{name}: {}", error_text(&error)),
                                None => format!("{name}{}", if d.dirty { " *" } else { "" }),
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default()
        }
    });
    let busy = derived({
        let c = coordinator.clone();
        move || {
            c.prompt().is_none_or(|p| {
                p.working || p.documents.iter().any(|d| d.phase != DocumentPhase::Idle)
            })
        }
    });
    let save = button(labels.save).disabled(busy.clone());
    save.clicked().listen({
        let c = coordinator.clone();
        move |_| {
            let _ = c.save();
        }
    });
    let discard = button(labels.discard).disabled(busy);
    discard.clicked().listen({
        let c = coordinator.clone();
        move |_| {
            let _ = c.discard();
        }
    });
    let cancel = button(labels.cancel);
    cancel.clicked().listen(move |_| coordinator.cancel());
    modal_dialog(
        visible,
        column()
            .gap(12.0)
            .child(status)
            .child(row().gap(8.0).child(cancel).child(discard).child(save)),
    )
    .title(labels.title)
    .dismiss_on_escape(false)
    .dismiss_on_outside_click(false)
}
