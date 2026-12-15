//! One provisional document composition owner; model/session/history stay native.
#[cfg(test)]
use openapp_geo::space::Committed;
#[cfg(test)]
use openapp_widget::UiEvent;
use std::cell::RefCell;
use std::rc::Rc;

type Snapshot = Option<(String, Option<(usize, usize)>)>;

#[derive(Clone, Copy, PartialEq, Eq)]
struct CompositionStamp {
    revision: u64,
    selection: Option<openapp_text::DocSelection>,
}
struct Composition {
    text: String,
    cursor: Option<(usize, usize)>,
    stamp: CompositionStamp,
}

#[derive(Clone)]
pub(crate) struct DocumentPreedit {
    state: Rc<RefCell<Option<Composition>>>,
    current: Rc<dyn Fn() -> Option<CompositionStamp>>,
}

impl Default for DocumentPreedit {
    fn default() -> Self {
        Self::with_revision(|| 0)
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum DocumentPreeditEvent<'a> {
    Commit { text: &'a str, had_preedit: bool },
    Composition,
    Cancel { had_preedit: bool },
}

impl DocumentPreedit {
    /// Read the authoritative model's existing revision; never mint a clock.
    pub(crate) fn with_revision(revision: impl Fn() -> u64 + 'static) -> Self {
        Self {
            state: Rc::new(RefCell::new(None)),
            current: Rc::new(move || {
                Some(CompositionStamp {
                    revision: revision(),
                    selection: None,
                })
            }),
        }
    }
    /// Capture the existing native selection beside the existing model revision
    /// in this SAME composition. None means no supported current text target.
    /// No additional session, clock or platform ending is introduced.
    pub(crate) fn with_selection(
        revision: impl Fn() -> u64 + 'static,
        selection: impl Fn() -> Option<openapp_text::DocSelection> + 'static,
    ) -> Self {
        Self {
            state: Rc::new(RefCell::new(None)),
            current: Rc::new(move || {
                Some(CompositionStamp {
                    revision: revision(),
                    selection: Some(selection()?),
                })
            }),
        }
    }
    pub(crate) fn snapshot(&self) -> Snapshot {
        self.state
            .borrow()
            .as_ref()
            .map(|composition| (composition.text.clone(), composition.cursor))
    }
    pub(crate) fn text(&self) -> Option<String> {
        self.state
            .borrow()
            .as_ref()
            .map(|composition| composition.text.clone())
    }
    pub(crate) fn composition_is_current(&self) -> bool {
        let Some(current) = (self.current)() else {
            return false;
        };
        self.state
            .borrow()
            .as_ref()
            .is_none_or(|composition| composition.stamp == current)
    }
    /// A delayed external-change notification must not cancel a composition
    /// which started after that change and already targets the current model.
    pub(crate) fn cancel_if_stale(
        &self,
        target: &RefCell<Option<openapp_widget::RepaintHandle>>,
    ) -> bool {
        if self.composition_is_current() {
            false
        } else {
            self.cancel(target)
        }
    }
    pub(crate) fn weak_status(&self) -> Rc<dyn Fn() -> Option<bool>> {
        let state = Rc::downgrade(&self.state);
        Rc::new(move || state.upgrade().map(|state| state.borrow().is_some()))
    }
    pub(crate) fn is_active(&self) -> bool {
        self.state.borrow().is_some()
    }
    /// Deferred native cancellation must not keep a composition's model alive.
    pub(crate) fn weak_is_active(&self) -> Rc<dyn Fn() -> bool> {
        let state = Rc::downgrade(&self.state);
        Rc::new(move || {
            state
                .upgrade()
                .is_some_and(|state| state.borrow().is_some())
        })
    }
    pub(crate) fn clear(&self) -> bool {
        self.state.borrow_mut().take().is_some()
    }

    /// An external model edit discards provisional state and tells the owning
    /// mounted runtime to supersede the native composition as one ending.
    pub(crate) fn cancel(&self, target: &RefCell<Option<openapp_widget::RepaintHandle>>) -> bool {
        let had = self.clear();
        if had && let Some(target) = target.borrow().as_ref() {
            target.cancel_editor_preedit();
        }
        had
    }

    /// Mutate only provisional state, releasing its borrow before caller edits.
    /// Empty commit keeps its had-preedit observation; the editor owns damage.
    #[cfg(test)]
    pub(crate) fn apply<'a>(
        &self,
        event: &'a UiEvent<Committed>,
    ) -> Option<DocumentPreeditEvent<'a>> {
        let edit = match event {
            UiEvent::ImeCommit { text } => openapp_widget::ImeDocumentEdit::Commit(text),
            UiEvent::ImeComposition { preedit, cursor } => {
                openapp_widget::ImeDocumentEdit::Preedit {
                    text: preedit,
                    cursor: *cursor,
                }
            }
            _ => return None,
        };
        self.apply_edit(edit)
    }

    pub(crate) fn apply_edit<'a>(
        &self,
        edit: openapp_widget::ImeDocumentEdit<'a>,
    ) -> Option<DocumentPreeditEvent<'a>> {
        match edit {
            openapp_widget::ImeDocumentEdit::Cancel => Some(DocumentPreeditEvent::Cancel {
                had_preedit: self.clear(),
            }),
            openapp_widget::ImeDocumentEdit::Commit(text) => Some(DocumentPreeditEvent::Commit {
                text,
                had_preedit: self.clear(),
            }),
            openapp_widget::ImeDocumentEdit::Preedit { text, cursor } => {
                let current = (self.current)();
                let stamp = self
                    .state
                    .borrow()
                    .as_ref()
                    .map(|composition| composition.stamp)
                    .or(current);
                if !text.is_empty() && stamp.is_none() {
                    return None;
                }
                *self.state.borrow_mut() = if text.is_empty() {
                    None
                } else {
                    stamp.map(|stamp| Composition {
                        text: text.to_owned(),
                        cursor,
                        stamp,
                    })
                };
                Some(DocumentPreeditEvent::Composition)
            }
        }
    }

    /// Cursor END is the active composition insertion point, clamped downward
    /// to a valid UTF-8 boundary. None means the text end; range start is inert.
    pub(crate) fn caret_end(text: &str, cursor: Option<(usize, usize)>) -> usize {
        openapp_platform::ime::NormalizedPreedit::new(text, cursor).caret_byte()
    }

    /// Compose raw model bytes before the caller substitutes any object labels.
    /// Only the changed run loses its cached geometry and publication version.
    pub(crate) fn splice_ax_run(
        &self,
        run: &mut openapp_a11y::AxTextRun,
        model_text: &str,
        byte: usize,
        project: impl FnOnce(&str, &[usize], usize) -> (String, Vec<u8>),
    ) -> Option<usize> {
        let (preedit, cursor) = self.snapshot()?;
        let mut byte = byte.min(model_text.len());
        byte = openapp_text::grapheme::floor_char_boundary(model_text, byte);
        let composed = format!("{}{}{}", &model_text[..byte], preedit, &model_text[byte..]);
        let starts = crate::text_ax::character_starts(&composed);
        let caret_byte = byte + Self::caret_end(&preedit, cursor);
        let character = starts.partition_point(|&start| start < caret_byte);
        let (text, lengths) = project(&composed, &starts, preedit.len());
        run.text = text;
        run.character_lengths = lengths;
        run.word_starts = crate::text_ax::word_starts_for_line(&composed, &starts);
        run.bounds = None;
        run.character_positions = None;
        run.character_widths = None;
        run.version = None;
        Some(character)
    }

    pub(crate) fn adapter_with_settlement(
        &self,
        ready: impl Fn() -> bool + 'static,
        edit: Box<super::caret::DocumentEdit>,
    ) -> Rc<dyn openapp_widget::ImeDocumentAdapter> {
        let state = self.clone();
        let validity = self.clone();
        Rc::new(
            super::caret::DocumentIme::new(
                move || state.text(),
                move || validity.composition_is_current(),
                edit,
            )
            .with_settlement(ready),
        )
    }
    /// The runtime observes this exact shared cell through its existing door.
    #[cfg(test)]
    pub(crate) fn adapter(&self) -> Rc<dyn openapp_widget::ImeDocumentAdapter> {
        let state = self.clone();
        let validity = self.clone();
        Rc::new(super::caret::DocumentIme::new(
            move || state.text(),
            move || validity.composition_is_current(),
            Box::new(|_, _, _| openapp_widget::ImeEditOutcome::Rejected),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provisional_state_is_shared_with_adapter_without_changing_commits() {
        let state = DocumentPreedit::default();
        let twin = state.clone();
        let observer = state.adapter();
        let composition = UiEvent::ImeComposition {
            preedit: "漢🙂".into(),
            cursor: Some((0, 3)),
        };
        assert_eq!(
            state.apply(&composition),
            Some(DocumentPreeditEvent::Composition)
        );
        assert_eq!(twin.text().as_deref(), Some("漢🙂"));
        assert_eq!(observer.preedit().as_deref(), Some("漢🙂"));
        let commit = UiEvent::ImeCommit {
            text: "確定".into(),
        };
        assert_eq!(
            twin.apply(&commit),
            Some(DocumentPreeditEvent::Commit {
                text: "確定",
                had_preedit: true
            })
        );
        assert!(!state.is_active());
        assert_eq!(observer.preedit(), None);
        assert_eq!(
            state.apply(&commit),
            Some(DocumentPreeditEvent::Commit {
                text: "確定",
                had_preedit: false
            })
        );
        assert!(
            !DocumentPreedit::default().is_active(),
            "another editor has independent state"
        );
    }

    #[test]
    fn reset_and_empty_commit_keep_their_distinct_existing_observations() {
        let state = DocumentPreedit::default();
        let _ = state.apply(&UiEvent::ImeComposition {
            preedit: "abc".into(),
            cursor: None,
        });
        let before = state.snapshot();
        assert_eq!(
            state.apply(&UiEvent::FocusGained),
            None,
            "unrelated events do not apply a provisional transition"
        );
        assert_eq!(
            state.snapshot(),
            before,
            "unrelated events preserve the actual owner state"
        );
        let empty = UiEvent::ImeCommit {
            text: String::new(),
        };
        assert_eq!(
            state.apply(&empty),
            Some(DocumentPreeditEvent::Commit {
                text: "",
                had_preedit: true
            })
        );
        let _ = state.apply(&UiEvent::ImeComposition {
            preedit: "abc".into(),
            cursor: None,
        });
        assert_eq!(
            state.apply(&UiEvent::ImeComposition {
                preedit: String::new(),
                cursor: Some((0, 0))
            }),
            Some(DocumentPreeditEvent::Composition)
        );
        assert!(!state.clear(), "reset already ended provisional state");
    }

    #[test]
    fn active_end_is_bounded_utf8_and_independent_of_range_start() {
        for start in [0, 1, 3, usize::MAX] {
            assert_eq!(DocumentPreedit::caret_end("abcd", Some((start, 3))), 3);
        }
        assert_eq!(DocumentPreedit::caret_end("é🙂x", Some((0, 4))), 2);
        assert_eq!(DocumentPreedit::caret_end("é🙂x", Some((9, usize::MAX))), 7);
        assert_eq!(DocumentPreedit::caret_end("é🙂x", None), 7);
        assert_eq!(DocumentPreedit::caret_end("", Some((9, 9))), 0);
    }
    #[test]
    fn adapter_validity_uses_the_authoritative_revision_and_new_composition_survives_delayed_change(
    ) {
        let revision = Rc::new(std::cell::Cell::new(7));
        let source = Rc::clone(&revision);
        let state = DocumentPreedit::with_revision(move || source.get());
        let observer = state.adapter();
        assert!(
            observer.composition_is_current(),
            "an absent holder is default-valid; explicit cancellation remains a separate operation"
        );
        let event = UiEvent::ImeComposition {
            preedit: "old".into(),
            cursor: None,
        };
        let _ = state.apply(&event);
        assert!(observer.composition_is_current());
        revision.set(8);
        assert!(
            !observer.composition_is_current(),
            "a changed model invalidates this same provisional owner"
        );
        let _ = state.apply(&event);
        assert!(
            !observer.composition_is_current(),
            "a preedit update cannot silently rebase an already stale composition"
        );
        state.clear();
        let _ = state.apply(&UiEvent::ImeComposition {
            preedit: "new".into(),
            cursor: None,
        });
        assert!(
            observer.composition_is_current(),
            "new composition captures the current authoritative revision"
        );
        assert!(
            !state.cancel_if_stale(&RefCell::new(None)),
            "an older deferred model notification cannot cancel the fresh composition"
        );
        assert_eq!(observer.preedit().as_deref(), Some("new"));
    }

    #[test]
    fn equal_revision_source_switch_and_unavailable_target_do_not_rebind_old_composition() {
        use openapp_text::{
            Affinity, BytePos, DocCaret, DocSelection, ResolvedDocAddress, RichDocModel,
        };
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "same");
        model.push_paragraph("same", openapp_text::RichStyle::plain());
        let at = |block| {
            model
                .address_of(ResolvedDocAddress::Document {
                    caret: DocCaret {
                        block,
                        pos: BytePos(1),
                    },
                    affinity: Affinity::Downstream,
                })
                .unwrap()
        };
        let initial = DocSelection::new(at(0));
        let other = DocSelection::new(at(1));
        let selected = Rc::new(std::cell::Cell::new(Some(initial)));
        let read = selected.clone();
        let state = DocumentPreedit::with_selection(|| 7, move || read.get());
        let adapter = state.adapter();
        state.apply(&UiEvent::ImeComposition {
            preedit: "x".into(),
            cursor: None,
        });
        assert!(adapter.composition_is_current());
        selected.set(Some(other));
        assert!(!adapter.composition_is_current());
        state.apply(&UiEvent::ImeComposition {
            preedit: "xy".into(),
            cursor: None,
        });
        assert!(
            !adapter.composition_is_current(),
            "a later update cannot rebind the first composition stamp"
        );
        state.cancel(&RefCell::new(None));
        state.apply(&UiEvent::ImeComposition {
            preedit: "new".into(),
            cursor: None,
        });
        assert!(adapter.composition_is_current());
        selected.set(None);
        assert!(!adapter.composition_is_current());
        state.cancel(&RefCell::new(None));
        assert!(state
            .apply(&UiEvent::ImeComposition {
                preedit: "refused".into(),
                cursor: None
            })
            .is_none());
        assert!(!state.is_active());
    }
    #[test]
    fn changing_only_native_selection_anchor_invalidates_the_original_input_range() {
        use openapp_text::{
            Affinity, BytePos, DocCaret, DocSelection, ResolvedDocAddress, RichDocModel,
        };
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "range");
        let at = |byte| {
            model
                .address_of(ResolvedDocAddress::Document {
                    caret: DocCaret {
                        block: 0,
                        pos: BytePos(byte),
                    },
                    affinity: Affinity::Downstream,
                })
                .unwrap()
        };
        let selected = Rc::new(std::cell::Cell::new(Some(
            DocSelection::new(at(3)).with_anchor(Some(at(0))),
        )));
        let read = selected.clone();
        let state = DocumentPreedit::with_selection(|| 9, move || read.get());
        state.apply(&UiEvent::ImeComposition {
            preedit: "x".into(),
            cursor: None,
        });
        assert!(state.composition_is_current());
        selected.set(Some(DocSelection::new(at(3)).with_anchor(Some(at(1)))));
        assert!(!state.composition_is_current());
        assert_eq!(state.text().as_deref(), Some("x"));
    }
}
