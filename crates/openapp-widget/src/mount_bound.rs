//! **`MountBound<T>` — a read-only source a widget receives at mount.**
//!
//! A widget is constructed before it is mounted, but some of what it reads is
//! owned by the runtime and only exists once it is mounted: its node's
//! pseudo-state bits (`WidgetArena::pseudo_state_source`), its committed
//! bounds. The widget holds a `MountBound` from construction; mount binds the
//! runtime's `ReadSignal` into it.
//!
//! Before the bind, a read answers `None`. A TRACKED read made before the bind
//! (a derived signal or an effect built with the widget) still re-runs when
//! the bind lands: the bind is itself a reactive write. A bare
//! `RefCell<Option<ReadSignal<T>>>` slot subscribes to nothing before mount, so
//! such a reader stays stale forever. That is the bug this type exists to rule
//! out, and why widgets hold this type and never an ad-hoc slot.
//!
//! A handle is bound at most once per mount: the runtime binds
//! it at mount and unbinds it when the node is removed, so a re-mount binds an
//! UNBOUND handle again. A bind on a handle that is still bound is a bug — two
//! sources raced for one reader — and panics in debug builds.
//!
//! Its sibling [`Attached`] is the one other shape: a re-pointable observer
//! that outlives the node it observes (an app-held `HoverReporter` across a
//! container rebuild). It holds a node's `MountBound`, never a raw source.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{ReadSignal, Signal};

/// A read-only source bound once by mount. The mounted owner selects the live
/// source, while consumers retain this read handle across that binding; the
/// module documents the installation and lifetime contract.
pub struct MountBound<T: Clone + 'static> {
    source: Rc<RefCell<Option<ReadSignal<T>>>>,
    /// Bumped by every bind, so a tracked read made before the bind re-runs.
    binds: Signal<u32>,
}

impl<T: Clone + 'static> Clone for MountBound<T> {
    fn clone(&self) -> Self {
        Self {
            source: Rc::clone(&self.source),
            binds: self.binds.clone(),
        }
    }
}

impl<T: Clone + 'static> Default for MountBound<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone + 'static> MountBound<T> {
    /// An unbound handle: every read answers `None` until [`Self::bind`].
    pub fn new() -> Self {
        Self {
            source: Rc::new(RefCell::new(None)),
            binds: Signal::new(0),
        }
    }

    /// Bind the runtime's source (called by mount). Every tracked reader
    /// re-runs. The handle must be unbound: a re-mount rebinds AFTER unmount
    /// unbound it; a second bind while bound panics in debug builds.
    #[track_caller]
    pub fn bind(&self, source: ReadSignal<T>) {
        debug_assert!(
            !self.is_bound(),
            "MountBound bound twice while bound — a re-mount must follow an unmount \
             (the runtime unbinds on removal); a detached fixture publishes new \
             values through its source instead of rebinding"
        );
        *self.source.borrow_mut() = Some(source);
        // The bind is a reactive write: a tracked read made before it
        // subscribed here, and re-runs now.
        self.binds.update(|n| *n = n.wrapping_add(1));
    }

    /// Unbind (called when the mounted node is removed). Every tracked reader
    /// re-runs and reads `None`; a later mount may bind again.
    pub(crate) fn unbind(&self) {
        if self.source.borrow_mut().take().is_some() {
            self.binds.update(|n| *n = n.wrapping_add(1));
        }
    }

    /// Whether mount has bound a source. Untracked.
    pub fn is_bound(&self) -> bool {
        self.source.borrow().is_some()
    }

    /// Subscribe to this existing binding without subscribing to its payload.
    pub(crate) fn track_binding(&self) {
        let _ = self.binds.get();
    }

    /// The current value, TRACKING the caller: before the bind it subscribes
    /// to the bind itself, after it to the source.
    pub fn get(&self) -> Option<T> {
        let _ = self.binds.get();
        let source = self.source.borrow().clone();
        source.map(|source| source.get())
    }

    /// The current value without adding a dependency.
    pub fn peek(&self) -> Option<T> {
        let source = self.source.borrow().clone();
        source.map(|source| source.peek())
    }
}

/// **`Attached<T>` — the re-pointable sibling of [`MountBound`]**:
/// an observer that outlives the node it observes. A rebuilt
/// container re-attaches while the old node is still mounted, so the
/// observer is re-pointed, last writer wins, and there is nothing to unbind:
/// the observed value (a node's own [`MountBound`]) is unbound by its node.
///
/// Before the first attach a read answers `None`. A TRACKED read subscribes
/// to the attach version, so it re-runs on a re-point; reading through the
/// attached value (`attached.get().and_then(|m| m.get())`) subscribes to that
/// value too.
pub struct Attached<T: Clone + 'static> {
    value: Rc<RefCell<Option<T>>>,
    /// Bumped by every attach, so a tracked read re-runs on a re-point.
    attaches: Signal<u32>,
}

impl<T: Clone + 'static> Clone for Attached<T> {
    fn clone(&self) -> Self {
        Self {
            value: Rc::clone(&self.value),
            attaches: self.attaches.clone(),
        }
    }
}

impl<T: Clone + 'static> Default for Attached<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Names whether a value is attached; the value itself is not printed.
impl<T: Clone + 'static> std::fmt::Debug for Attached<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attached")
            .field("attached", &self.value.borrow().is_some())
            .finish()
    }
}

impl<T: Clone + 'static> Attached<T> {
    /// Nothing attached: every read answers `None` until [`Self::attach`].
    pub fn new() -> Self {
        Self {
            value: Rc::new(RefCell::new(None)),
            attaches: Signal::new(0),
        }
    }

    /// Point the observer at `value` (re-points; last writer wins). Every
    /// tracked reader re-runs.
    pub fn attach(&self, value: T) {
        *self.value.borrow_mut() = Some(value);
        self.attaches.update(|n| *n = n.wrapping_add(1));
    }

    /// The attached value, TRACKING the caller (it re-runs on a re-point).
    pub fn get(&self) -> Option<T> {
        let _ = self.attaches.get();
        self.value.borrow().clone()
    }

    /// The attached value without adding a dependency.
    pub fn peek(&self) -> Option<T> {
        self.value.borrow().clone()
    }
}
