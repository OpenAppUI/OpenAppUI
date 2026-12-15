//! Typed read-only input handoff over the receiving runtime's native queue.
use super::*;

/// Observable completion of an owner-bound source read. Refusal never adopts
/// another document or weakens the application's persistence/review policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocInputReadStatus {
    /// Waiting for the receiving native runtime.
    Pending,
    /// A settled immutable source snapshot is available.
    Ready,
    /// Source/mount/input changed, was borrowed/busy, or the request was cancelled.
    Refused,
}
openapp_geo::reflexive_eq!(DocInputReadStatus);
/// Immutable source at a completed native input barrier. Later model edits do
/// not change this historical value; inspection grants no restore authority.
#[derive(Clone)]
pub struct DocInputSnapshot {
    model: Rc<RichDocModel>,
    checkpoint: openapp_text::DocHistoryCheckpoint,
}
impl DocInputSnapshot {
    /// Settled canonical original source; no provisional byte projection.
    pub fn model(&self) -> &RichDocModel {
        &self.model
    }
    /// Revision captured after native settlement, suitable for later edit guards.
    pub fn revision(&self) -> u64 {
        self.model.version()
    }
    /// Existing native sidecar key for the captured source/history position.
    pub fn checkpoint(&self) -> openapp_text::DocHistoryCheckpoint {
        self.checkpoint.clone()
    }
}
/// A cancellable native source-read request. Drop before service refuses the
/// read without committing input. Keep it until status becomes Ready/Refused.
#[must_use = "retain the request until Ready/Refused; dropping a pending request cancels it"]
pub struct DocInputRead {
    status: Signal<DocInputReadStatus>,
    snapshot: Rc<RefCell<Option<DocInputSnapshot>>>,
}
impl DocInputRead {
    /// Reactive readiness, separate from GUI focus ownership.
    pub fn status_signal(&self) -> openapp_signals::ReadSignal<DocInputReadStatus> {
        self.status.read_only()
    }
    /// Historical settled source, only after successful completion.
    pub fn snapshot(&self) -> Option<DocInputSnapshot> {
        self.snapshot.borrow().clone()
    }
    /// Cancel a pending read. An already completed snapshot remains historical.
    pub fn cancel(&self) {
        if self.status.peek() == DocInputReadStatus::Pending {
            self.status.set(DocInputReadStatus::Refused);
        }
    }
}
impl Drop for DocInputRead {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl RichDocAreaHandle {
    // One readiness and native rewrite predictor for queued G233 source reads
    // and synchronous run-owned quit. A live writer guard is tested before any
    // platform ending can clear visible provisional input.
    pub(super) fn input_settlement_revision(&self, revision: u64) -> Option<u64> {
        if self.history.try_borrow_mut().is_err()
            || !self.preedit.composition_is_current()
            || !self.gesture.try_borrow().is_ok_and(|v| v.is_none())
        {
            return None;
        }
        let model = self.model.try_borrow_mut().ok()?;
        if model.version() != revision {
            return None;
        }
        let Some(text) = self.preedit.text() else {
            return Some(revision);
        };
        if !self.edit_gate.permits_edit() {
            return None;
        }
        let pending = self.pending_format.try_borrow().ok()?;
        let draft = openapp_text::SharedRichDocModel::new(model.clone());
        let mut source = draft.borrow_mut();
        Self::apply_native_text_input(
            &mut source,
            self.session.edit_state().selection,
            openapp_text::DocTextEdit::Insert(&text),
            pending.clone(),
            false,
        )?;
        Some(source.version())
    }

    /// Settle this mounted editor's visible preedit exactly once and capture
    /// its canonical source through the existing runtime input protocol. The
    /// requested revision must still be authoritative when service begins.
    /// No disk, chooser, adoption, review acceptance or arbitrary callback runs.
    pub fn read_after_input(&self, revision: u64) -> DocInputRead {
        let request = DocInputRead {
            status: Signal::new(DocInputReadStatus::Pending),
            snapshot: Rc::new(RefCell::new(None)),
        };
        let Some(target) = self.editor_repaint.borrow().clone() else {
            request.status.set(DocInputReadStatus::Refused);
            return request;
        };
        let before = self.clone();
        let after = self.clone();
        let ready = request.status.clone();
        let done = ready.clone();
        let result = request.snapshot.clone();
        // Predict only the native revision delta using the SAME source rewrite
        // on a disposable private draft. No callbacks/layout, clock, source ID
        // registry or persistent second model are introduced. Any reentrant
        // source edit during settlement invalidates the expected final revision.
        let expected = Rc::new(Cell::new(revision));
        let accepted = expected.clone();
        openapp_widget::editor_read_after_preedit(
            &target,
            move || {
                if ready.peek() != DocInputReadStatus::Pending {
                    return false;
                }
                let Some(revision) = before.input_settlement_revision(revision) else {
                    return false;
                };
                accepted.set(revision);
                true
            },
            move |receiving| {
                if done.peek() != DocInputReadStatus::Pending {
                    return;
                }
                let capture = (|| {
                    if !receiving
                        || after.preedit.is_active()
                        || !after.gesture.try_borrow().is_ok_and(|v| v.is_none())
                    {
                        return None;
                    }
                    let model = after.model.try_borrow_untracked().ok()?;
                    if model.version() != expected.get() {
                        return None;
                    }
                    Some(DocInputSnapshot {
                        model: Rc::new(model.clone()),
                        checkpoint: after.history_checkpoint(),
                    })
                })();
                if let Some(source) = capture {
                    *result.borrow_mut() = Some(source);
                    done.set(DocInputReadStatus::Ready);
                } else {
                    done.set(DocInputReadStatus::Refused);
                }
            },
        );
        request
    }
}
