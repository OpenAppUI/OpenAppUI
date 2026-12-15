//! A widget's identity is published by mount and cleared on severance.
use openapp_geo::WidgetId;
use openapp_signals::{ReadSignal, ScopeContext, Signal};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// A command that runs after focus is accepted; `None` is a plain focus.
type FocusCommand = Option<Box<dyn FnOnce()>>;

#[derive(Default)]
struct Commands {
    target: RefCell<Option<crate::RepaintHandle>>,
    /// The one latest pre-mount focus intent and its command.
    pending: RefCell<Option<FocusCommand>>,
    retired: Cell<bool>,
}

/// The single mount-bound publication for readers outside widget passes.
/// Public handles share this publication; identity readers can keep its read-only
/// signal. Commands carry the mount and window rather than a detached raw ID.
#[derive(Clone)]
pub struct IdPublication {
    pub(crate) value: Signal<Option<WidgetId>>,
    commands: Rc<Commands>,
    owner: Option<ScopeContext>,
}
impl Default for IdPublication {
    fn default() -> Self {
        Self::new()
    }
}
impl IdPublication {
    /// Construct an unbound publication; insertion supplies its identity.
    pub fn new() -> Self {
        Self {
            value: Signal::new(None),
            commands: Rc::new(Commands::default()),
            owner: ScopeContext::current(),
        }
    }
    /// A co-owned read-only identity, None before insertion and after severance.
    pub fn read_only(&self) -> ReadSignal<Option<WidgetId>> {
        self.value.read_only()
    }
}

impl IdPublication {
    /// Queue focus on this mount. Before first mount, retains one latest intent.
    /// Retired handles are inert; acceptance is decided by the receiving runtime.
    /// Requests are last-wins per window: a later request queued for the same
    /// window before its next frame supersedes this one.
    pub fn focus(&self) {
        self.request_focus(None);
    }
    /// Queue an editor command to run only after focus is accepted.
    ///
    /// Focus requests are **last-wins** per window and frame: when another
    /// focus request for the same window is queued before that window's next
    /// frame, only the later request is applied. This request's `command` is
    /// then dropped without running (never run late), and the runtime traces
    /// the drop as a `focus::command_dropped` event. Before first mount the
    /// handle likewise keeps only its latest intent.
    #[doc(hidden)]
    pub fn focus_then(&self, command: impl FnOnce() + 'static) {
        self.request_focus(Some(Box::new(command)));
    }
    fn request_focus(&self, command: FocusCommand) {
        if self.commands.retired.get() || self.owner_retired() {
            return;
        }
        let target = self.commands.target.borrow().clone();
        if let Some(target) = target {
            target.focus_then(self.owner.clone(), command);
        } else {
            *self.commands.pending.borrow_mut() = Some(command);
        }
    }
    fn owner_retired(&self) -> bool {
        self.owner.as_ref().is_some_and(|o| !o.is_live())
    }
    /// Reveal current mounted bounds without changing focus. Pre-mount calls
    /// are inert; use focus for a one-shot initial-mount intent.
    pub fn reveal(&self) {
        if self.owner_retired() {
            return;
        }
        if let Some(target) = self.commands.target.borrow().as_ref() {
            target.reveal();
        }
    }
    pub(crate) fn bind_target(&self, target: crate::RepaintHandle) {
        // Explicit re-insertion of the same widget follows the existing identity
        // publication contract. Old queued work still carries the expired lease;
        // replacement widgets/reload builds have a different publication.
        self.commands.retired.set(false);
        *self.commands.target.borrow_mut() = Some(target);
        let pending = self.commands.pending.borrow_mut().take();
        if let Some(command) = pending {
            self.request_focus(command);
        }
    }
    pub(crate) fn retire(&self) {
        self.commands.retired.set(true);
        self.commands.pending.borrow_mut().take();
        self.commands.target.borrow_mut().take();
        self.value.set(None);
    }
}
