//! Read-only identities on this editor's existing native history.
use super::*;
impl RichDocAreaHandle {
    /// Current native content/history checkpoint for app sidecar data. Native
    /// Undo/Redo restore it with content/session; pending-only changes do not.
    pub fn history_checkpoint(&self) -> openapp_text::DocHistoryCheckpoint {
        drop(self.model.try_borrow_untracked());
        self.history.borrow().checkpoint()
    }
    /// Current/reachable native checkpoints for bounded app sidecar retention.
    /// This exposes neither native snapshots nor mutable history access.
    pub fn history_checkpoints(&self) -> Vec<openapp_text::DocHistoryCheckpoint> {
        drop(self.model.try_borrow_untracked());
        self.history.borrow().checkpoints()
    }
}
