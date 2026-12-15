//! **`MountedNode` — a node in the window it was mounted in.**
//!
//! Work that runs OUTSIDE event dispatch (a timer body, an async completion)
//! has no `EventCtx`, so it needs a value that names its target. A bare
//! `WidgetId` cannot: ids are per-arena and collide across windows. A
//! `MountedNode` carries the window as well, taken from the runtime whose
//! arena mounted the node. RepaintHandle adds one mount lifetime; its requests are taken only by that
//! window's drain.

use std::marker::PhantomData;

use openapp_geo::space::{Local, Rect};
use openapp_geo::WidgetId;
use openapp_platform::WindowId;

/// **A node in the window it was mounted in**, bound at mount by
/// [`crate::MountCtx::mounted_node`] — the one constructor. A widget keeps it
/// and reveals its own node from anywhere on the main thread: a timer
/// body, an async completion, a later event.
///
/// Reveal requests are queued and taken only by the drains of the window the node
/// was mounted in; a request whose node is gone by then is dropped, and a
/// window's queued requests are dropped when it closes. A handle is valid for
/// the life of its window.
///
/// `Copy` and `'static`, but neither `Send` nor `Sync`: the queues are
/// main-thread, so a request from another thread could never be served.
///
/// ```compile_fail
/// fn send<T: Send>(_: T) {}
/// fn check(node: openapp_widget::MountedNode) {
///     send(node); // a MountedNode never leaves the main thread
/// }
/// ```
///
/// ```compile_fail
/// fn check(node: openapp_widget::MountedNode) {
///     std::thread::spawn(move || node.reveal(openapp_geo::Rect::default()));
/// }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct MountedNode {
    /// The mounting runtime's window; `None` for an arena no window owns (a
    /// test arena), where every request is a no-op.
    window: Option<WindowId>,
    node: WidgetId,
    /// `!Send + !Sync`: the queues this handle writes are thread-local.
    _main_thread: PhantomData<*const ()>,
}

impl MountedNode {
    pub(crate) fn new(window: Option<WindowId>, node: WidgetId) -> Self {
        Self {
            window,
            node,
            _main_thread: PhantomData,
        }
    }

    pub(crate) fn damage_scrollbar_rect(&self, rect: Rect<Local>) {
        if let Some(window) = self.window {
            crate::runtime::queue_scrollbar_damage(window, self.node, rect);
        }
    }

    /// **Reveal `rect` of this node** (in the node's own space) in its nearest
    /// enclosing declared scroll viewport — the same walk and the same rule as
    /// the reveal of a newly focused node: the NEAREST viewport scrolls, outer
    /// ones do not follow. A rect already visible moves nothing; a node with no
    /// declared viewport above it reveals nothing. Not a user scroll: it does
    /// not flash an autohiding scrollbar.
    pub fn reveal(&self, rect: Rect<Local>) {
        if let Some(window) = self.window {
            crate::runtime::queue_reveal(window, self.node, rect);
        }
    }

    /// **Reveal `rect` of this node's OWN declared scroll
    /// viewport content** (a painted row, line or cell, in the controller's
    /// LOGICAL content frame — the frame `ScrollController::ensure_visible`
    /// takes: offset-free, horizontal positions from the reading edge)
    /// — the one clamped own-viewport reveal. Then, as for [`Self::reveal`], every enclosing viewport brings
    /// the rect into view in turn (the chained walk). A rect already visible
    /// moves nothing; a node with no declared viewport reveals nothing. Not a
    /// user scroll: no autohiding bar flashes.
    pub fn reveal_content(&self, rect: Rect<openapp_geo::space::Content>) {
        if let Some(window) = self.window {
            crate::runtime::queue_reveal_content(window, self.node, rect);
        }
    }
}

/// Work requested by one mounted node, addressed to its receiving window.
/// Cloneable and main-thread only. Retained handles become inert on severance
/// or window teardown; ambient paint/layout tracking never chooses the target.
#[derive(Clone, Debug)]
pub struct RepaintHandle {
    target: MountedNode,
    live: std::rc::Weak<()>,
}
impl RepaintHandle {
    pub(crate) fn new(target: MountedNode, live: std::rc::Weak<()>) -> Self {
        Self { target, live }
    }
    pub(crate) fn focus_then(
        &self,
        owner: Option<openapp_signals::ScopeContext>,
        command: Option<Box<dyn FnOnce()>>,
    ) {
        if self.live.upgrade().is_none() {
            return;
        }
        if let Some(window) = self.target.window {
            crate::runtime::queue_app_focus_command(
                window,
                self.target.node,
                self.live.clone(),
                owner,
                command,
            );
        }
    }
    /// Cancel this node's accepted pointer hold through the runtime terminal.
    pub fn cancel_pointer_gesture(&self) {
        if self.live.upgrade().is_none() {
            return;
        }
        if let Some(window) = self.target.window {
            crate::runtime::queue_pointer_cancel(window, self.target.node);
        }
    }
    pub(crate) fn reveal(&self) {
        if self.live.upgrade().is_none() {
            return;
        }
        if let Some(window) = self.target.window {
            crate::runtime::queue_reveal_bounds(window, self.target.node);
        }
    }
    /// Whether the receiving mount still exists. Retained command handles use
    /// the same lifetime token as repaint requests before touching scoped state.
    pub fn is_live(&self) -> bool {
        self.live.upgrade().is_some()
    }
    fn request(&self, tag: openapp_signals::FieldTag) {
        if !self.is_live() {
            return;
        }
        if let Some(window) = self.target.window {
            crate::runtime::queue_widget_repaint(window, self.target.node, tag);
        }
    }
    /// Paint this node from a timer, completion or event callback.
    pub fn paint(&self) {
        self.request(openapp_signals::FieldTag::PaintOnly);
    }
    /// Reconcile layout, paint and accessibility through the existing dirty cascade.
    pub fn layout(&self) {
        self.request(openapp_signals::FieldTag::LayoutAffecting);
    }
    /// Publish changed accessibility without owing a paint.
    pub fn accessibility(&self) {
        self.request(openapp_signals::FieldTag::AccessibilityOnly);
    }
    /// Framework-only: discard this editor's provisional composition through
    /// the receiving runtime. A retained or foreign owner cannot cancel it.
    #[cfg(feature = "__runtime-internal")]
    #[doc(hidden)]
    pub fn cancel_editor_preedit(&self) {
        if self.live.upgrade().is_none() {
            return;
        }
        let Some(window) = self.target.window else {
            return;
        };
        if !crate::runtime::editor_owns_composition(window, self.target.node, &self.live) {
            return;
        }
        crate::runtime::queue_editor_cancel(window, self.target.node, self.live.clone());
        self.paint();
    }
    /// Repaint a known region in this node’s local coordinates. Unknown damage
    /// should use paint() so its complete allocation is serviced.
    pub fn content(&self, rect: Rect<Local>) {
        if self.live.upgrade().is_none() {
            return;
        }
        if let Some(window) = self.target.window {
            crate::runtime::queue_content_damage(window, self.target.node, rect);
        }
    }
}

/// Framework-only typed reader sequencing. Uses the same receiving-runtime
/// queue and composition ending as editor commands, including idle requests.
/// Neither callback is an application mutation surface.
#[cfg(feature = "__runtime-internal")]
#[doc(hidden)]
pub fn editor_read_after_preedit(
    target: &RepaintHandle,
    ready: impl Fn() -> bool + 'static,
    complete: impl FnOnce(bool) + 'static,
) {
    if target.live.upgrade().is_none() {
        complete(false);
        return;
    }
    let Some(window) = target.target.window else {
        complete(false);
        return;
    };
    crate::runtime::queue_editor_read(
        window,
        target.target.node,
        target.live.clone(),
        Box::new(ready),
        Box::new(complete),
    );
    target.paint();
}

/// Framework-only editor sequencing over the existing receiving-node lifetime.
/// Ordinary applications continue to declare editors through MountCtx::editor.
#[cfg(feature = "__runtime-internal")]
#[doc(hidden)]
pub fn editor_after_preedit(target: &RepaintHandle, command: impl FnOnce() + 'static) {
    if target.live.upgrade().is_none() {
        return;
    }
    let Some(window) = target.target.window else {
        return;
    };
    let composing =
        crate::runtime::editor_owns_composition(window, target.target.node, &target.live);
    if composing {
        crate::runtime::queue_editor_command(
            window,
            target.target.node,
            target.live.clone(),
            Box::new(command),
        );
        target.paint();
    } else {
        command();
    }
}
