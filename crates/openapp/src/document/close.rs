//! Shared-document view registration and revalidated native close/quit decisions.
use super::*;
use crate::{
    CloseDecision, ClosePolicy, DocumentLeave, LeaveIntent, LeaveResolution, QuitDecision,
    QuitPolicy, WindowId,
};
use openapp_signals::{Event, Signal};
use std::cell::RefCell;

/// Native operation awaiting a document decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentCloseTarget {
    /// Close one window, prompting only for documents with no other registered view.
    Window(WindowId),
    /// Quit after every unique document has authorized leaving.
    Application,
}
/// One document displayed in the confirmation UI.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocumentCloseItem {
    /// Committed location, or None for an untitled/recovered document.
    pub location: Option<PathBuf>,
    /// Current unsaved state.
    pub dirty: bool,
    /// Current operation (including ongoing save).
    pub phase: DocumentPhase,
    /// Current failure; a failed save never permits automatic close.
    pub error: Option<DocumentError>,
}
/// Read-only confirmation presentation. It derives from the registered owners.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocumentClosePrompt {
    /// Which native operation is waiting.
    pub target: DocumentCloseTarget,
    /// Unique documents affected by this operation.
    pub documents: Vec<DocumentCloseItem>,
    /// Save/discard work is in progress.
    pub working: bool,
}
trait Leaving {
    fn item(&self) -> DocumentCloseItem;
    fn request(&self) -> Result<DocumentLeave, DocumentError>;
    fn check(&self, request: &DocumentLeave, intent: LeaveIntent) -> LeaveResolution;
    fn resolve(&self, request: &DocumentLeave, intent: LeaveIntent) -> LeaveResolution;
    fn cancel(&self, request: &DocumentLeave);
    fn save(&self) -> Result<(), DocumentError>;
    fn discard(&self) -> Result<(), DocumentError>;
}
impl<M: DocumentModel> Leaving for Document<M> {
    fn item(&self) -> DocumentCloseItem {
        let s = self.state_signal().get();
        DocumentCloseItem {
            location: s.location,
            dirty: self.is_dirty(),
            phase: s.phase,
            error: s.error,
        }
    }
    fn request(&self) -> Result<DocumentLeave, DocumentError> {
        self.session().request_leave()
    }
    fn check(&self, r: &DocumentLeave, intent: LeaveIntent) -> LeaveResolution {
        self.session().check_leave(r, intent)
    }
    fn resolve(&self, r: &DocumentLeave, intent: LeaveIntent) -> LeaveResolution {
        self.session().resolve_leave(r, intent)
    }
    fn cancel(&self, r: &DocumentLeave) {
        self.session().cancel_leave(r);
    }
    fn save(&self) -> Result<(), DocumentError> {
        Document::save(self)
    }
    fn discard(&self) -> Result<(), DocumentError> {
        self.discard_recovery()
    }
}
struct View {
    id: u64,
    window: WindowId,
    key: usize,
    document: Rc<dyn Leaving>,
}
#[derive(Clone)]
struct Request {
    document: Rc<dyn Leaving>,
    token: Option<DocumentLeave>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Decision,
    Save,
    Discard,
    Ready(LeaveIntent),
}
#[derive(Clone)]
struct Pending {
    target: DocumentCloseTarget,
    requests: Vec<Request>,
    mode: Mode,
    membership: u64,
}
struct CloseInner {
    views: RefCell<Vec<View>>,
    next: std::cell::Cell<u64>,
    membership: std::cell::Cell<u64>,
    revision: Signal<u64>,
    pending: RefCell<Option<Pending>>,
    scope: SignalScope,
    changed: Event<()>,
}
/// Coordinates close/quit for heterogeneous documents using existing policies.
/// Keep each returned view registration with its application pane/window state,
/// not in a transient rebuild. Confirmation UI observes prompt().
#[derive(Clone)]
pub struct DocumentCloseCoordinator(Rc<CloseInner>);
/// A registered view. Drop removes only this view, not the document/history,
/// and fires the coordinator's [`changed`](DocumentCloseCoordinator::changed)
/// like every other change of what it would ask about.
pub struct DocumentView {
    owner: std::rc::Weak<CloseInner>,
    id: u64,
}
impl Drop for DocumentView {
    fn drop(&mut self) {
        if let Some(o) = self.owner.upgrade() {
            // The registration (and the document handle it holds) leaves the
            // list before anything is notified.
            let removed: Vec<View> = {
                let mut views = o.views.borrow_mut();
                let (gone, kept) = views.drain(..).partition(|v| v.id == self.id);
                *views = kept;
                gone
            };
            drop(removed);
            o.membership.set(o.membership.get() + 1);
            DocumentCloseCoordinator(o).touch();
        }
    }
}
impl Default for DocumentCloseCoordinator {
    fn default() -> Self {
        Self::new()
    }
}
impl DocumentCloseCoordinator {
    /// Build one application-level coordinator. A weak observation callback
    /// avoids retaining the coordinator through its own effect scope.
    pub fn new() -> Self {
        let o = Rc::new(CloseInner {
            views: RefCell::new(Vec::new()),
            next: std::cell::Cell::new(0),
            membership: std::cell::Cell::new(0),
            revision: Signal::new(0),
            pending: RefCell::new(None),
            scope: SignalScope::new(),
            changed: Event::new(),
        });
        let weak = Rc::downgrade(&o);
        o.scope.run(|| {
            openapp_signals::effect(move || {
                if let Some(o) = weak.upgrade() {
                    o.revision.get();
                    DocumentCloseCoordinator(o).advance();
                }
            })
        });
        Self(o)
    }
    /// Register a view of a shared document in a native window.
    pub fn attach<M: DocumentModel>(
        &self,
        window: WindowId,
        document: &Document<M>,
    ) -> DocumentView {
        let id = self.0.next.get() + 1;
        self.0.next.set(id);
        let key = Rc::as_ptr(&document.0) as usize;
        self.0.membership.set(self.0.membership.get() + 1);
        self.0.views.borrow_mut().push(View {
            id,
            window,
            key,
            document: Rc::new(document.clone()),
        });
        self.touch();
        DocumentView {
            owner: Rc::downgrade(&self.0),
            id,
        }
    }
    fn touch(&self) {
        self.0.revision.update(|n| *n += 1);
        self.0.changed.fire(());
    }
    /// Notifications for application presentation; data still comes from prompt().
    /// Fires when a view is registered or dropped and when a pending decision
    /// starts, progresses, is cancelled or is resolved.
    pub fn changed(&self) -> Event<()> {
        self.0.changed.clone()
    }
    /// Tracked prompt projection; no duplicate editable document state.
    pub fn prompt(&self) -> Option<DocumentClosePrompt> {
        self.0.revision.get();
        let pending = self.0.pending.borrow().clone()?;
        Some(DocumentClosePrompt {
            target: pending.target,
            documents: pending.requests.iter().map(|r| r.document.item()).collect(),
            working: pending.mode != Mode::Decision,
        })
    }
    /// Install on every application document window.
    pub fn close_policy(&self) -> ClosePolicy {
        let this = self.clone();
        ClosePolicy::Decide(Rc::new(move |w| {
            if this.query(DocumentCloseTarget::Window(w)) {
                CloseDecision::Allow
            } else {
                CloseDecision::Cancel
            }
        }))
    }
    /// Install on WidgetApp; all registered documents are deduplicated.
    pub fn quit_policy(&self) -> QuitPolicy {
        let this = self.clone();
        QuitPolicy::Decide(Rc::new(move |_| {
            if this.query(DocumentCloseTarget::Application) {
                QuitDecision::Allow
            } else {
                QuitDecision::Cancel
            }
        }))
    }
    /// Both policies from one call: [`Self::close_policy`] for the windows
    /// and [`Self::quit_policy`] for the application.
    pub fn policies(&self) -> super::DocumentClosePolicies {
        super::DocumentClosePolicies {
            window: self.close_policy(),
            app: self.quit_policy(),
        }
    }
    fn affected(&self, target: DocumentCloseTarget) -> Vec<Rc<dyn Leaving>> {
        let views = self.0.views.borrow();
        let mut keys = std::collections::HashSet::new();
        views
            .iter()
            .filter(|v| match target {
                DocumentCloseTarget::Application => true,
                DocumentCloseTarget::Window(w) => {
                    v.window == w
                        && !views
                            .iter()
                            .any(|other| other.key == v.key && other.window != w)
                }
            })
            .filter(|v| keys.insert(v.key))
            .map(|v| v.document.clone())
            .collect()
    }
    /// Query without committing native teardown; also useful for application tabs.
    ///
    /// One decision is pending at a time. While a prompt is pending for a
    /// different target (for example quit requested while a window-close prompt
    /// is open), the new request is refused (`false`) without replacing it:
    /// `prompt()` keeps showing the original target until that decision is
    /// resolved or cancelled, and the refused request must be made again.
    pub fn query(&self, target: DocumentCloseTarget) -> bool {
        let pending = self.0.pending.borrow().clone();
        if let Some(p) = pending {
            if p.target != target {
                return false;
            }
            if let Mode::Ready(intent) = p.mode {
                if p.membership == self.0.membership.get()
                    && p.requests.iter().all(|r| {
                        r.token.as_ref().is_some_and(|t| {
                            r.document.check(t, intent) == LeaveResolution::Allowed
                        })
                    })
                {
                    for r in &p.requests {
                        if let Some(token) = r.token.as_ref() {
                            r.document.resolve(token, intent);
                        }
                    }
                    self.0.pending.take();
                    self.touch();
                    return true;
                }
                self.cancel();
            } else {
                return false;
            }
        }
        let documents = self.affected(target);
        if documents.iter().all(|d| {
            let item = d.item();
            !item.dirty
                && item.phase == DocumentPhase::Idle
                && item.error.is_none()
                && d.request().is_ok_and(|r| {
                    d.resolve(&r, LeaveIntent::RequireSaved) == LeaveResolution::Allowed
                })
        }) {
            return true;
        }
        let requests = documents
            .into_iter()
            .map(|document| {
                let token = document.request().ok();
                Request { document, token }
            })
            .collect();
        self.0.pending.replace(Some(Pending {
            target,
            requests,
            mode: Mode::Decision,
            membership: self.0.membership.get(),
        }));
        self.touch();
        false
    }
    /// Cancel the entire close/quit attempt; no window has been closed.
    pub fn cancel(&self) {
        let old = self.0.pending.take();
        if let Some(p) = old {
            for r in p.requests {
                if let Some(t) = r.token {
                    r.document.cancel(&t);
                }
            }
            self.touch();
        }
    }
    /// Save affected dirty documents, then automatically retry the native policy.
    /// Changed content, picker cancellation and any failure leave the prompt open.
    pub fn save(&self) -> Result<(), DocumentError> {
        self.start(Mode::Save)
    }
    /// Discard only the exact confirmed content; cleanup completes before retry.
    ///
    /// What is discarded is each affected document's recovery file
    /// ([`Document::discard_recovery`]), so the unsaved changes are not
    /// offered again by a later session. Nothing else changes: no file is
    /// written or reverted, the models keep their edits, and the documents
    /// stay retained and dirty until the application drops them, which it
    /// does when the window close or quit this decision allowed goes through.
    /// If that close does not happen (another policy refuses it), the
    /// documents are still open with their changes and the next recovery
    /// write puts the files back.
    pub fn discard(&self) -> Result<(), DocumentError> {
        self.start(Mode::Discard)
    }
    fn start(&self, mode: Mode) -> Result<(), DocumentError> {
        let mut pending = self
            .0
            .pending
            .borrow()
            .clone()
            .ok_or(DocumentError::Stale)?;
        if pending.mode != Mode::Decision {
            return Err(DocumentError::Busy);
        }
        for r in &mut pending.requests {
            let token = match &r.token {
                Some(token) => token,
                None => r.token.insert(r.document.request()?),
            };
            if mode == Mode::Discard
                && r.document.check(token, LeaveIntent::DiscardChanges) != LeaveResolution::Allowed
            {
                // Display current content, but require a fresh explicit decision.
                self.cancel();
                self.query(pending.target);
                return Err(DocumentError::Stale);
            }
        }
        // Reserve mode before invoking actions; no reentrant close can replace it.
        pending.mode = mode;
        self.0.pending.replace(Some(pending.clone()));
        for r in &pending.requests {
            let result = if mode == Mode::Save {
                let item = r.document.item();
                if item.dirty || item.error.is_some() {
                    r.document.save()
                } else {
                    Ok(())
                }
            } else {
                r.document.discard()
            };
            if let Err(e) = result {
                // An action may have re-entered the coordinator and cleared the
                // pending decision; only a still-pending one returns to Decision.
                if let Some(pending) = self.0.pending.borrow_mut().as_mut() {
                    pending.mode = Mode::Decision;
                }
                self.touch();
                return Err(e);
            }
        }
        self.touch();
        Ok(())
    }
    fn advance(&self) {
        let Some(mut p) = self.0.pending.borrow().clone() else {
            return;
        };
        // Read all owners so a completion wakes this effect even when another
        // document remains busy. Never close a partial set.
        let items: Vec<_> = p.requests.iter().map(|r| r.document.item()).collect();
        if !matches!(p.mode, Mode::Save | Mode::Discard)
            || items.iter().any(|i| i.phase != DocumentPhase::Idle)
        {
            return;
        }
        let discard = p.mode == Mode::Discard;
        let intent = if discard {
            LeaveIntent::DiscardChanges
        } else {
            LeaveIntent::RequireSaved
        };
        let ready = items
            .iter()
            .all(|i| i.error.is_none() && (discard || !i.dirty))
            && p.requests.iter().all(|r| {
                r.token
                    .as_ref()
                    .is_some_and(|t| r.document.check(t, intent) == LeaveResolution::Allowed)
            });
        if !ready {
            for r in &mut p.requests {
                if let Some(t) = r.token.take() {
                    r.document.cancel(&t);
                }
                r.token = r.document.request().ok();
            }
            p.mode = Mode::Decision;
            self.0.pending.replace(Some(p));
            self.touch();
            return;
        }
        p.mode = Mode::Ready(intent);
        let target = p.target;
        self.0.pending.replace(Some(p));
        self.touch();
        match target {
            DocumentCloseTarget::Window(w) => {
                openapp_platform::__private::request_user_window_close(w)
            }
            DocumentCloseTarget::Application => openapp_platform::request_quit(),
        }
    }
}
