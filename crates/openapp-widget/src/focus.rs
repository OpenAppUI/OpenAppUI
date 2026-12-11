//! [`FocusManager`] — per-window keyboard-focus controller.
//!
//! Owns the currently focused widget (`Option<WidgetHandle<dyn Widget>>`),
//! the tab-ring rebuilt each frame from focusable widgets in declaration
//! order, and the queue of pending [`UiEvent::FocusGained`] /
//! [`UiEvent::FocusLost`] events the runtime drains and dispatches via
//! the three-phase dispatcher.
//!
//! # Ownership and lifetime
//!
//! `FocusManager` is per-window. The multi-window runtime
//! holds one `FocusManager` per window scope. The cross-window "active
//! window" choice lives at the platform layer (per-window focus events
//! arrive from `openapp-platform`); this struct is purely per-window.
//!
//! # Seams
//!
//! - **Dispatch.** The drained `(WidgetHandle<dyn Widget>, UiEvent)`
//!   pairs are walked through [`crate::Widget::handle`] along the
//!   recipient's ancestor path by the runtime — `FocusManager` owns
//!   the queue, the runtime owns the dispatch ordering. We deliberately do NOT
//!   import or call `crate::dispatch` symbols here; the seam is between
//!   the queue (this module) and the dispatcher.
//! - **Runtime.** The runtime calls `FocusManager::rebuild_tab_ring`
//!   (`pub(crate)`) after each frame's tree traversal. The runtime also
//!   drains the focus event queue with `FocusManager::drain_focus_events`
//!   (`pub(crate)`) each tick.
//! - **Slotmap generational keys.** The
//!   "focus persists across removed-then-restored widgets only when same
//!   `WidgetId` is reused" clause is unreachable — slotmap keys are
//!   never reused after removal. The reduced contract is "removing a
//!   focused widget emits `FocusLost`; `focused()` returns `None`;
//!   programmatic `focus(stale_handle)` is a no-op." See
//!   `FocusManager::rebuild_tab_ring` (`pub(crate)`) for the
//!   enforcement site.

use openapp_geo::WidgetId;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{ReadSignal, Signal};

use crate::arena::WidgetArena;
use crate::handle::WidgetHandle;
use crate::widget::Widget;

/// **Moves keyboard focus from app code** — after a failed validation, to the
/// next field of a form, back to a list once a sheet closes.
///
/// Take one with [`focus_requester`] in a window's body; it is bound to that
/// window and is `Copy`, so it moves into an event subscriber, an effect or a
/// timer and is used from there. A target is named by its id: any widget an
/// app declares on publishes it with [`crate::Accessible::publish_id`] (the
/// text-editor handles also expose `widget_id()`):
///
/// ```ignore
/// let focus = focus_requester();
/// let list_id = Signal::new(None);
/// let list = list_view(model).publish_id(&list_id);
/// sheet_closed.subscribe(move |_| {
///     if let Some(id) = list_id.get() { focus.request(id); }
/// });
/// ```
///
/// A request wakes the window and is applied at the start of its next frame,
/// through the runtime's one programmatic focus door: the focused widget gets
/// `FocusGained`, its caret and accessibility follow, the newly focused
/// control scrolls into view, and the focus ring shows by the same rule as any
/// programmatic focus (it follows the user's last input: a keyboard user sees
/// it, a pointer user does not). Within one frame the last request wins. A
/// target that is gone, disabled, not focusable, or outside the innermost
/// focus-trapping scope (an open modal dialog, a modal popup, an in-cell
/// editor) is refused and focus stays where it was; so is a widget of another
/// window (widget ids are unique across windows), a hidden widget, and any
/// request once the window has closed. A refusal is reported: a trace event,
/// and a stderr line in debug builds naming the reason.
///
/// Main-thread only: neither `Send` nor `Sync`, like the window it names.
#[derive(Clone, Copy, Debug)]
pub struct FocusRequester {
    window: WindowId,
    _main_thread: std::marker::PhantomData<*const ()>,
}

impl FocusRequester {
    pub(crate) fn for_window(window: WindowId) -> Self {
        Self {
            window,
            _main_thread: std::marker::PhantomData,
        }
    }

    /// Move keyboard focus to `widget` in this requester's window.
    pub fn request(&self, widget: WidgetId) {
        crate::runtime::queue_app_focus(self.window, Some(widget));
    }

    /// Release keyboard focus in this requester's window: no widget has it.
    pub fn clear(&self) {
        crate::runtime::queue_app_focus(self.window, None);
    }
}

/// A [`FocusRequester`] for the window whose body is being built.
///
/// # Panics
///
/// Outside a window's body (a `WidgetApp::new(|| ..)` / per-window body /
/// rebuild closure), where no window is being built: there is no window to
/// bind to. Call it once while building and keep the returned value.
pub fn focus_requester() -> FocusRequester {
    let window = crate::build_arena::current_build_arena()
        .and_then(|arena| {
            arena
                .try_borrow()
                .ok()
                .and_then(|arena| arena.owning_window_raw())
        })
        .and_then(std::num::NonZeroU64::new)
        .map(WindowId::from_raw)
        .expect(
            "focus_requester() binds to the window whose body is being built; call it inside \
             a window body (`WidgetApp::new(|| ..)`, a per-window body or a rebuild closure)",
        );
    FocusRequester::for_window(window)
}

/// Type-erased widget handle. Used by the focus manager because focus is
/// orthogonal to the focused widget's concrete type — Tab cycling and
/// programmatic focus only need an opaque reference.
type DynWidgetHandle = WidgetHandle<dyn Widget>;

/// Internal queue entry — a focus change pending dispatch.
///
/// Drained by [`FocusManager::drain_focus_events`] into the public
/// `(WidgetHandle, UiEvent)` form. Private to this module so callers
/// cannot construct or pattern-match on it.
///
/// `Debug` is hand-written because [`WidgetHandle<dyn Widget>`]'s
/// derived `Debug` requires `dyn Widget: Debug`, which `dyn Widget` is
/// not (it has no `Debug` supertrait). The id alone is
/// enough for diagnostics.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FocusChange {
    /// Focus is leaving `handle`; emit [`UiEvent::FocusLost`] there.
    Lost(DynWidgetHandle),
    /// Focus is entering `handle`; emit [`UiEvent::FocusGained`] there,
    /// with how it arrived.
    Gained(DynWidgetHandle, FocusCause),
}

impl std::fmt::Debug for FocusChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lost(h) => f.debug_tuple("Lost").field(&h.id()).finish(),
            Self::Gained(h, cause) => f.debug_tuple("Gained").field(&h.id()).field(cause).finish(),
        }
    }
}

/// **How the keyboard focus arrived** at the widget that holds it — told
/// to that widget with its [`UiEvent::FocusGained`]
/// ([`crate::EventCtx::focus_arrival`]), so a composite can place its own
/// cursor: a field that Tab enters lands on its first part, Shift+Tab on its
/// last, a press on the part under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FocusArrival {
    /// Tab moved it forward in the tab ring.
    Forward,
    /// Shift+Tab moved it backward in the tab ring.
    Backward,
    /// A pointer press put it here (the click-to-focus fallback, or a
    /// handler's focus request inside the press).
    Pointer,
    /// The program placed it: an app's focus request, a popup's autofocus, a
    /// restore after a dismissal, an `auto_focus`, the assistive technology's
    /// Focus action.
    Programmatic,
}

/// **The one record of why the focus is where it is**: how it
/// arrived, whether a pointer press put it on the press's own hit path, and
/// the user's input modality when it moved. The focus ring
/// (`pseudo::FOCUS_POINTER`) and the end-of-frame reveal read it; the focused
/// widget reads the arrival. Set by every focus change, cleared by a blur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FocusCause {
    /// How the focus arrived.
    pub(crate) arrival: FocusArrival,
    /// A pointer press put it on a node of the press's own hit path (that
    /// focus is not revealed — it is under the pointer).
    pub(crate) on_press_path: bool,
    /// The user is on the pointer for this focus — the focus-visible
    /// modality (a button-like control shows no ring then). Snapshotted when
    /// the focus moved; a later key that turns the user to the keyboard turns
    /// it off, a later press does not turn it back (the ring
    /// stays until the focus moves, the web's focus-visible).
    pub(crate) pointer_modality: bool,
}

impl FocusCause {
    /// The shared reveal policy for the runtime and composite focus recipients.
    pub(crate) fn allows_reveal(self) -> bool {
        !(self.arrival == FocusArrival::Pointer && self.on_press_path)
    }
}

/// **Whether a key turns the user to the keyboard** — the ONE predicate of the
/// input modality, read by the runtime's dispatch
/// prologue for the focus record and for the focused control's ring.
///
/// Every key counts except a lone modifier key (Shift, Ctrl, Alt, Cmd, Caps
/// Lock: the user has not worked anything yet) and a Cmd / Ctrl chord (a
/// shortcut such as Cmd+S does not operate the focused control). Tab counts
/// with any modifier: it moves the focus by the keyboard. Shift+Tab, Space,
/// the arrows and Option+letter count.
///
/// When a key turns the CURRENT focus's record, the runtime re-stamps the
/// focused control's ring — except on a text-entry control
/// (`Widget::accepts_text_input`), which styles its focus on any source, so the
/// key changes nothing it paints.
pub(crate) fn key_turns_modality_to_keyboard(
    key: &openapp_platform::Key,
    modifiers: openapp_platform::Modifiers,
) -> bool {
    use openapp_platform::Key;
    match key {
        Key::Tab => true,
        Key::Shift | Key::Ctrl | Key::Alt | Key::Meta | Key::CapsLock => false,
        _ => !(modifiers.cmd || modifiers.ctrl || modifiers.accelerator),
    }
}

/// Opaque identifier for a focus scope on
/// [`FocusManager`]'s scope stack.
///
/// Minted by [`FocusManager::push_scope`] and consumed by
/// [`FocusManager::pop_scope`]. The newtype prevents callers from
/// pattern-matching on the underlying counter — only the FocusManager's
/// internal push/pop machinery interprets the value.
///
/// `Copy` because the id is just a `u64`; cheap to pass around. Dialogs
/// hold their minted `FocusScopeId` for the duration of their mount
/// lifetime and pass it back on unmount.
///
/// # Foreign-type discipline
///
/// The internal storage is a primitive `u64`; no foreign type leaks
/// through this opaque newtype. Its only consumer is the per-window
/// runtime's [`FocusManager`] (the modal and popup stacks); it is not app
/// API.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FocusScopeId(u64);

impl FocusScopeId {
    /// Crate-internal constructor — only the [`FocusManager::push_scope`]
    /// path mints scope ids.
    pub(crate) fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// Returns the underlying counter. `pub(crate)` for trace event
    /// correlation in this crate; external observability uses the
    /// `Display` representation if/when added.
    pub(crate) fn raw(self) -> u64 {
        self.0
    }
}

/// One entry on [`FocusManager`]'s scope stack.
///
/// Each entry corresponds to a currently-mounted modal dialog (a
/// **trapping** scope) OR a non-modal overlay whose own widgets must
/// join the tab ring without stealing focus from the rest of the
/// window (a **non-trapping** scope — the find bar). While a
/// trapping entry is on the stack, [`FocusManager::rebuild_tab_ring`]
/// filters the tab ring to widgets that are descendants of (or equal
/// to) `root_widget` and drops focus from any widget outside it. Push
/// order matches z-order — `last()` is topmost.
#[derive(Clone, Debug)]
pub(crate) struct FocusScope {
    /// Opaque id minted at push; consumed at pop.
    pub(crate) scope_id: FocusScopeId,
    /// Root widget of the scope's subtree. Used by the tab-ring filter
    /// as the DFS traversal anchor (mirrors the existing
    /// [`FocusManager::collect_focusable`] pattern; the runtime calls
    /// [`crate::WidgetArena::is_descendant_of`](crate::WidgetArena) via
    /// the same DFS shape to confirm membership).
    pub(crate) root_widget: WidgetId,
    /// `true` for a MODAL trap (`ModalDialog` / `CommandPalette`): the
    /// ring is filtered to this subtree and a focused widget outside it
    /// is blurred. `false` for a NON-MODAL overlay (the find bar): the
    /// scope's subtree is UNIONED into the full-window ring (so the
    /// overlay's own inputs stay Tab-reachable) but no out-of-scope
    /// focused widget is blurred — a clicked document field keeps focus
    /// across the per-frame `rebuild_tab_ring`. See
    /// [`FocusManager::rebuild_tab_ring`].
    pub(crate) trapping: bool,
    /// A missing arena root is diagnosed once per actual owner record. The
    /// latch survives repeated snapshot requests without another registry.
    missing_root_warned: std::cell::Cell<bool>,
}

/// Per-window focus manager.
///
/// Owns the currently focused widget and the tab-ring rebuilt each frame.
/// Focus changes queue [`UiEvent::FocusGained`] / [`UiEvent::FocusLost`]
/// events that the runtime drains and dispatches.
///
/// # Public API
///
/// - [`Self::focus`] — focus a specific widget by handle.
/// - [`Self::blur`] — clear focus.
/// - [`Self::focused`] — read the currently focused widget (if any).
/// - [`Self::focus_next`] — advance to the next entry in the tab-ring
///   (Tab key).
/// - [`Self::focus_prev`] — move to the previous entry (Shift+Tab).
/// - [`Self::push_scope`] / [`Self::pop_scope`] — modal-dialog
///   focus-trap scope-stack ([`FocusScopeId`]). While a scope is on the
///   stack, the tab ring is filtered to the scope's root subtree (Tab
///   cycles only within the modal).
///
/// # Crate-internal API
///
/// - `FocusManager::rebuild_tab_ring` (`pub(crate)`) — walk the arena
///   and rebuild the ring in declaration order, filtered by the
///   top-of-stack scope (if any).
/// - `FocusManager::drain_focus_events` (`pub(crate)`) — drain queued
///   focus events for the runtime to dispatch.
///
/// User code never calls the crate-internal methods; they are
/// `pub(crate)` and exist only for the runtime's per-frame work.
///
/// # Cross-window scope
///
/// `FocusManager` is per-window. Multi-window focus arbitration is
/// owned by the multi-window runtime, which holds one
/// `FocusManager` per window. This struct neither selects nor tracks the
/// "active window."
pub struct FocusManager {
    /// The currently focused widget id, the SINGLE source of truth, as a
    /// reactive `Signal`. `None` means no focus.
    ///
    /// `None` means either no focus has been requested yet OR the
    /// previously-focused widget was removed from the arena (in which case
    /// [`Self::rebuild_tab_ring`] cleared the field and queued
    /// [`FocusChange::Lost`]).
    ///
    /// Reactive so the runtime's IME focus effect subscribes to the focus
    /// edge ([`Self::focused_signal`]); synchronous event-handler reads use
    /// `.peek()` (deliberate S4-G0) via [`Self::focused`].
    focused: Signal<Option<WidgetId>>,

    /// The tab-ring — focusable widgets in declaration order.
    ///
    /// Rebuilt each frame by [`Self::rebuild_tab_ring`].
    /// User-facing operations (`focus_next` / `focus_prev`) read this
    /// cached vector; they never re-walk the arena themselves to avoid a
    /// per-keystroke perf cliff for nontrivial trees.
    tab_ring: Vec<DynWidgetHandle>,
    // Roving members share their group's one tab entry, even if an arrow
    // moved actual focus before the next frame rebuild.
    tab_groups: std::collections::HashMap<WidgetId, WidgetId>,

    /// Pending focus changes the runtime drains each tick.
    ///
    /// The order is FIFO: a focus change inserts `Lost(old)` (if any)
    /// before `Gained(new)`. The integration test asserts this order;
    /// callers that batch via a `HashSet` would shuffle and break the
    /// assertion.
    pending_focus_changes: Vec<FocusChange>,

    /// Modal-dialog focus-trap scope stack.
    ///
    /// Each modal dialog (`ModalDialog`, `FormDialog<F>`) pushes a
    /// scope on mount and pops it on unmount. While the stack is
    /// non-empty, [`Self::rebuild_tab_ring`] filters the ring to
    /// widgets reachable as descendants of the top-of-stack scope's
    /// `root_widget` (modal focus-trap; the
    /// WCAG 2.1 SC 2.1.2-inverse a11y category).
    ///
    /// Push order is z-order: `last()` is the topmost dialog whose
    /// subtree controls the tab ring. Out-of-order pops are
    /// **tolerated** (returns `false` and
    /// logs a trace warning rather than panicking) to prevent Class E
    /// crashes from sequencing bugs in dialog teardown code.
    scope_stack: Vec<FocusScope>,

    /// Monotonic counter for minting fresh
    /// [`FocusScopeId`]s on each `push_scope` call.
    ///
    /// Starts at `1` (zero is reserved as a "no scope" sentinel); wraps at `u64::MAX` (unreachable in
    /// practice — billions of years of dialog opens). Each push
    /// increments before minting, so successive scopes get distinct
    /// ids even if intervening pops empty the stack.
    next_scope_counter: u64,

    /// The cause of the current focus — the one record the
    /// ring and the reveal read; `None` while nothing is focused.
    cause: Option<FocusCause>,

    /// The user's input modality: `true` while the most recent
    /// focus-relevant input was a pointer press, `false` after a key — the
    /// runtime's dispatch prologue is its one producer
    /// ([`Self::note_input_is_pointer`]); a focus change snapshots it into
    /// [`Self::cause`]. (It was the runtime's `last_input_was_pointer` flag,
    /// read by the ring directly.)
    input_is_pointer: bool,
}

#[derive(Clone, Copy)]
struct FocusWalk {
    grouped: bool,
    initial: bool,
}
impl FocusWalk {
    fn committed() -> Self {
        Self {
            grouped: true,
            initial: false,
        }
    }
    fn initial() -> Self {
        Self {
            grouped: true,
            initial: true,
        }
    }
}

impl FocusManager {
    /// Construct an empty `FocusManager` — no focused widget, empty
    /// tab-ring, empty event queue.
    ///
    /// Called by the runtime once per window during scope construction.
    pub fn new() -> Self {
        Self {
            focused: Signal::new(None),
            tab_ring: Vec::new(),
            tab_groups: std::collections::HashMap::new(),
            pending_focus_changes: Vec::new(),
            scope_stack: Vec::new(),
            next_scope_counter: 0,
            cause: None,
            input_is_pointer: false,
        }
    }

    /// Push a focus scope onto the stack and return the minted
    /// [`FocusScopeId`]. The next [`Self::rebuild_tab_ring`] call will
    /// filter the tab ring to widgets reachable as descendants of (or
    /// equal to) `root_widget`.
    ///
    /// **Caller contract.** The caller (a `ModalDialog` or
    /// `FormDialog<F>` on mount) MUST retain the returned id and pass
    /// it back to [`Self::pop_scope`] on unmount. Failure to pop
    /// leaks the scope; the tab ring stays trapped inside the stale
    /// dialog's subtree until the next push/pop balances it.
    ///
    /// **Why mint instead of accepting a caller-supplied id.** The
    /// monotonic counter ensures distinct scopes get distinct ids,
    /// which makes the out-of-order-pop diagnostic in
    /// [`Self::pop_scope`] meaningful (the diagnostic compares the
    /// caller-supplied id with the current top; if the caller minted
    /// their own id from external state, the comparison reduces to a
    /// hash collision check on the user's side).
    pub fn push_scope(&mut self, root_widget: WidgetId) -> FocusScopeId {
        self.push_scope_inner(root_widget, true)
    }

    /// phase6.7 — push a NON-TRAPPING focus scope for a non-modal overlay
    /// (the find bar). Unlike [`Self::push_scope`], a non-trapping scope
    /// does NOT trap the tab ring or blur out-of-scope focus: its subtree
    /// is unioned into the full-window ring (so the overlay's own inputs are
    /// Tab-reachable and a programmatic auto-focus into them survives the
    /// per-frame rebuild) while a focused widget OUTSIDE the scope — e.g. a
    /// document field the user clicked while the find bar is open — keeps
    /// its focus across [`Self::rebuild_tab_ring`]. This is the mechanism
    /// the native macOS find bar needs: it stays surfaced and its fields
    /// stay reachable, but clicking the document returns editing to it.
    ///
    /// **Caller contract.** Same as [`Self::push_scope`]: retain the
    /// returned id and pass it back to [`Self::pop_scope`] on unmount.
    pub fn push_scope_non_trapping(&mut self, root_widget: WidgetId) -> FocusScopeId {
        self.push_scope_inner(root_widget, false)
    }

    fn push_scope_inner(&mut self, root_widget: WidgetId, trapping: bool) -> FocusScopeId {
        self.next_scope_counter = self.next_scope_counter.wrapping_add(1);
        let scope_id = FocusScopeId::from_raw(self.next_scope_counter);
        self.scope_stack.push(FocusScope {
            scope_id,
            root_widget,
            trapping,
            missing_root_warned: std::cell::Cell::new(false),
        });
        openapp_trace::event!(
            "dialog::scope_push",
            "scope_id" => scope_id.raw(),
            "root_widget" => root_widget.raw().get(),
            "trapping" => if trapping { 1u64 } else { 0u64 },
        );
        scope_id
    }

    /// Pop the focus scope with the given `scope_id` from the
    /// stack. Returns `true` if the scope was on top of the stack and
    /// was popped; returns `false` if the stack is empty OR the
    /// top-of-stack id does not match (out-of-order pop — see below).
    ///
    /// **Out-of-order pop tolerance.**
    /// In production, nested dialogs unmount in LIFO order so the
    /// top-of-stack always matches the unmounting dialog's id. Bugs
    /// in dialog teardown code (e.g., a parent dialog that drops
    /// before its child's unmount handler runs) could violate that
    /// ordering. Rather than panic and crash the runtime — a Class E
    /// defect — this method emits a
    /// `dialog::scope_pop_out_of_order` trace event, leaves the stack
    /// untouched, and returns `false`. The caller can detect the
    /// failure and decide whether to bail or proceed; the framework
    /// stays alive.
    ///
    /// **Empty stack.** Popping an empty stack returns `false`
    /// without emitting a warning (no scope-tracking violation —
    /// just a no-op).
    pub fn pop_scope(&mut self, scope_id: FocusScopeId) -> bool {
        let Some(top) = self.scope_stack.last() else {
            return false;
        };
        if top.scope_id != scope_id {
            openapp_trace::event!(
                "dialog::scope_pop_out_of_order",
                "expected_scope_id" => top.scope_id.raw(),
                "requested_scope_id" => scope_id.raw(),
            );
            return false;
        }
        let popped = self.scope_stack.pop().expect("just verified top exists");
        openapp_trace::event!(
            "dialog::scope_pop",
            "scope_id" => popped.scope_id.raw(),
        );
        true
    }

    /// **Remove a focus scope WHEREVER it sits on the stack (the
    /// anchor-death escape hatch).**
    ///
    /// [`Self::pop_scope`] is strictly topmost-LIFO by design — an out-of-order
    /// pop traces `dialog::scope_pop_out_of_order` and no-ops, which is exactly
    /// correct for the normal mount/unmount lifecycle (nested scopes unmount in
    /// LIFO order). But the popup-unification anchor-unmount teardown
    /// ([`crate::Runtime::reconcile_anchor_unmounted_popups`]) can dismiss a
    /// **NON-topmost** popup by id when its anchor widget dies: that popup's
    /// focus scope then sits MID-STACK, BELOW a surviving popup's scope. Popping
    /// it with `pop_scope` would no-op (id ≠ top), leaving a ZOMBIE scope on the
    /// stack — when the surviving popup later pops, focus would restore into the
    /// dead popup's scope (the ghost-state class this phase eradicates).
    ///
    /// `remove_scope_by_id` is the sanctioned removal for that case:
    ///
    /// - **Topmost** (`scope_id == top`) ⇒ delegates to [`Self::pop_scope`],
    ///   giving BYTE-IDENTICAL semantics + the `dialog::scope_pop` trace. So the
    ///   canonical teardown's swap from `pop_scope` to this method is a no-op for
    ///   every topmost dismissal (Escape / outside-click / self-managed
    ///   reconcile).
    /// - **Mid-stack** (`scope_id` present below the top) ⇒ retain-out that
    ///   ONE entry WITHOUT touching the active (topmost) scope, emitting a
    ///   `focus::scope_removed_mid_stack` trace. The topmost scope keeps its
    ///   position (it remains `last()`), so the tab-ring trap it governs is
    ///   undisturbed.
    /// - **Absent** (`scope_id` not on the stack) ⇒ no-op, returns `false`
    ///   (idempotent — a double removal or a stale id is harmless).
    ///
    /// Returns `true` iff a scope was removed. [`Self::pop_scope`] itself is
    /// UNTOUCHED — it keeps its strict LIFO invariant + out-of-order MISUSE
    /// trace; this is a separate, explicitly-non-LIFO door used ONLY by the
    /// anchor-death teardown.
    pub(crate) fn remove_scope_by_id(&mut self, scope_id: FocusScopeId) -> bool {
        // Topmost ⇒ identical semantics + trace as the normal-path pop.
        if self.scope_stack.last().map(|s| s.scope_id) == Some(scope_id) {
            return self.pop_scope(scope_id);
        }
        // Mid-stack ⇒ retain-out the one matching entry without perturbing the
        // topmost (active) scope. `Vec::retain` preserves the relative order of
        // the surviving entries, so the topmost scope stays `last()`.
        let before = self.scope_stack.len();
        self.scope_stack.retain(|s| s.scope_id != scope_id);
        if self.scope_stack.len() == before {
            // Not on the stack at all — idempotent no-op.
            return false;
        }
        openapp_trace::event!(
            "focus::scope_removed_mid_stack",
            "scope_id" => scope_id.raw(),
        );
        true
    }

    /// Check the remaining native trapping scope before completing a popup.
    pub(crate) fn permits_after_scope_removal(
        &self,
        arena: &WidgetArena,
        removed: Option<FocusScopeId>,
        target: WidgetId,
    ) -> bool {
        self.scope_stack
            .iter()
            .rev()
            .find(|scope| scope.trapping && Some(scope.scope_id) != removed)
            .is_none_or(|scope| {
                scope.root_widget == target || arena.is_descendant_of(scope.root_widget, target)
            })
    }
    /// Returns `true` if at least one focus scope is currently
    /// on the stack (a modal dialog is currently mounted).
    ///
    /// Used by the runtime to decide whether the Esc-key dispatch arm
    /// should route to the topmost dialog's dismiss handler before the
    /// generic dispatch. The corresponding "topmost dialog widget id"
    /// query lives on [`crate::Runtime`]'s `dialog_stack` field
    /// because the dialog widget ids carry richer semantics (the
    /// dismiss-policy bits, the visibility signal back-reference) than
    /// the bare `root_widget` stored here.
    pub fn has_active_scope(&self) -> bool {
        !self.scope_stack.is_empty()
    }

    /// Returns the topmost scope's root widget id, if any.
    /// `pub(crate)` — only the per-window [`crate::Runtime`]'s
    /// rebuild path and the __test-support shim need this; user code
    /// uses the higher-level dialog widgets.
    #[cfg(test)]
    pub(crate) fn top_scope_root(&self) -> Option<WidgetId> {
        self.scope_stack.last().map(|s| s.root_widget)
    }

    /// The scopes whose root is in `roots`, in stack order.
    /// The teardown's backstop reads it: no focus scope outlives its root.
    pub(crate) fn scopes_rooted_in(
        &self,
        roots: &std::collections::HashSet<WidgetId>,
    ) -> Vec<(FocusScopeId, WidgetId)> {
        self.scope_stack
            .iter()
            .filter(|s| roots.contains(&s.root_widget))
            .map(|s| (s.scope_id, s.root_widget))
            .collect()
    }

    /// Raw records for private owner-premise controls. Production consumers
    /// validate through the shared live-root snapshot instead.
    #[cfg(test)]
    pub(crate) fn scope_roots(&self) -> impl Iterator<Item = WidgetId> + '_ {
        self.scope_stack.iter().map(|s| s.root_widget)
    }

    /// Validate existing owner records without assigning their traversal role.
    /// Pending-but-resident roots are valid records; the Runtime separately
    /// filters them as ineligible for its requested snapshot purpose.
    pub(crate) fn validated_scope_roots(
        &self,
        window: WindowId,
        is_resident: impl Fn(WidgetId) -> bool,
    ) -> Vec<WidgetId> {
        let mut roots = Vec::with_capacity(self.scope_stack.len());
        for scope in &self.scope_stack {
            let resident = is_resident(scope.root_widget);
            if !resident {
                if !scope.missing_root_warned.replace(true) {
                    openapp_trace::event!(
                        "focus::missing_scope_root",
                        "level" => "warn",
                        "window_id" => window.raw().get(),
                        "scope_id" => scope.scope_id.raw(),
                        "root_widget" => scope.root_widget.raw().get(),
                    );
                }
                debug_assert!(
                    resident,
                    "focus scope {} refers to missing root {} in window {}",
                    scope.scope_id.raw(),
                    scope.root_widget.raw().get(),
                    window.raw().get()
                );
                continue;
            }
            roots.push(scope.root_widget);
        }
        roots
    }

    /// The innermost trap remains the traversal base when an accessory is
    /// above it. Non-trapping scopes augment that base, never replace it with
    /// the window tree (a detached editor is not a child of that tree).
    fn innermost_trapping_scope(&self) -> Option<usize> {
        self.scope_stack.iter().rposition(|scope| scope.trapping)
    }

    /// Whether a focus-trapping scope (a modal dialog, a modal popup, an
    /// in-cell editor) is active.
    pub(crate) fn has_trapping_scope(&self) -> bool {
        self.innermost_trapping_scope().is_some()
    }

    /// Current depth of the scope stack. `#[doc(hidden)] pub`
    /// for __test-support inspection, like
    /// [`crate::WidgetArena::pseudo_state_sidecar_len`]. Tests use
    /// this to assert scope-stack hygiene (e.g., the
    /// `dialog_dismiss_paths` test reads `scope_stack_depth() == 0`
    /// post-dismiss to confirm the pop happened).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scope_stack_depth(&self) -> usize {
        self.scope_stack.len()
    }

    /// Focus a specific widget.
    ///
    /// Records pending [`UiEvent::FocusLost`] (for the previously-focused
    /// widget, if any) and [`UiEvent::FocusGained`] (for `handle`) events
    /// that the runtime drains on the next dispatch tick. No-op if
    /// `handle` is already focused (the contract is idempotent — calling
    /// `focus(x)` twice in succession does not double-emit).
    ///
    /// Stale handles whose `WidgetId` is no longer present in the
    /// rebuilt tab-ring are accepted by this method as a no-op equivalent
    /// to "focus a widget that is gone" — the next
    /// `rebuild_tab_ring` (`pub(crate)`) call will clear the focus and
    /// queue [`UiEvent::FocusLost`] automatically. The runtime's normal
    /// flow rebuilds-then-dispatches, so a stale focus survives at most
    /// one tick before correction.
    ///
    /// The focus's cause records [`FocusArrival::Programmatic`]: a pointer
    /// path uses the crate's press door, Tab its own.
    pub fn focus<W: ?Sized>(&mut self, handle: WidgetHandle<W>) {
        self.focus_with(handle, FocusArrival::Programmatic, false);
    }

    /// Focus `handle` because a POINTER PRESS put it there;
    /// `on_press_path` — the handle lies on the press's own hit path.
    pub(crate) fn focus_by_press<W: ?Sized>(
        &mut self,
        handle: WidgetHandle<W>,
        on_press_path: bool,
    ) {
        self.focus_with(handle, FocusArrival::Pointer, on_press_path);
    }

    /// The runtime's dispatch prologue records the user's input modality: a
    /// pointer press sets it, a key that
    /// [`key_turns_modality_to_keyboard`] clears it. Returns `true` when the
    /// CURRENT focus's record turned from the pointer to the keyboard: the
    /// focused control shows its ring from that key on, so the
    /// caller re-stamps its `FOCUS_POINTER` bit and repaints it. A press never
    /// turns a record back.
    pub(crate) fn note_input_is_pointer(&mut self, pointer: bool) -> bool {
        self.input_is_pointer = pointer;
        match &mut self.cause {
            Some(cause) if !pointer && cause.pointer_modality => {
                cause.pointer_modality = false;
                true
            }
            _ => false,
        }
    }

    /// The cause of the current focus, `None` without one.
    pub(crate) fn cause(&self) -> Option<FocusCause> {
        self.cause
    }

    /// The one focus door: move the focus and record why.
    fn focus_with<W: ?Sized>(
        &mut self,
        handle: WidgetHandle<W>,
        arrival: FocusArrival,
        on_press_path: bool,
    ) {
        let new_id = handle.id();
        // Change-guard: re-focusing the already-focused widget is a no-op.
        // `Signal::set` never compares values internally (any `set`
        // re-fires the edge), so this guard MUST live here to keep the
        // focus signal's edge meaningful and the FIFO double-emit-free.
        if self.focused.peek() == Some(new_id) {
            // w5-133: a press on the current holder keeps its keyboard ring.
            // Only a genuine next focus acquisition samples pointer modality.
            return;
        }
        // Preserve the Lost-before-Gained FIFO order the integration test
        // asserts. Reconstruct the outgoing handle from its id.
        if let Some(old_id) = self.focused.peek() {
            self.pending_focus_changes
                .push(FocusChange::Lost(WidgetHandle::from_id(old_id)));
        }
        self.focused.set(Some(new_id));
        let cause = FocusCause {
            arrival,
            on_press_path,
            pointer_modality: self.input_is_pointer,
        };
        self.cause = Some(cause);
        self.pending_focus_changes
            .push(FocusChange::Gained(WidgetHandle::from_id(new_id), cause));
    }

    /// Clear focus.
    ///
    /// Records pending [`UiEvent::FocusLost`] for the previously-focused
    /// widget, if any. After `blur()`, [`Self::focused`] returns `None`
    /// and [`Self::focus_next`] / [`Self::focus_prev`] resume from the
    /// "no current focus" branch. No-op if no widget was focused.
    pub fn blur(&mut self) {
        if let Some(old_id) = self.focused.peek() {
            self.pending_focus_changes
                .push(FocusChange::Lost(WidgetHandle::from_id(old_id)));
            // The signal must be explicitly cleared — unlike the old
            // `Option::take`, `peek()` does not mutate.
            self.focused.set(None);
            self.cause = None;
        }
    }

    /// The currently focused widget, or `None` if no widget has focus.
    ///
    /// A deliberate S4-G0 `peek` — this is the synchronous read every
    /// imperative event-handler caller needs (it returns the value NOW,
    /// without subscribing). Reactive consumers use [`Self::focused_signal`].
    pub fn focused(&self) -> Option<WidgetHandle<dyn Widget>> {
        self.focused.peek().map(WidgetHandle::from_id)
    }

    /// The tracked focus `Signal` for reactive consumers (the runtime's
    /// IME focus effect). Calling `.get()` on the returned signal from
    /// inside an effect/derived subscribes to the focus edge; synchronous
    /// callers use [`Self::focused`] instead.
    pub fn focused_signal(&self) -> ReadSignal<Option<WidgetId>> {
        self.focused.read_only()
    }

    /// The writable focus cell — in-crate unit tests only:
    /// stands in for a focus write from inside an interceptor.
    #[cfg(test)]
    pub(crate) fn focused_cell_for_test(&self) -> Signal<Option<WidgetId>> {
        self.focused.clone()
    }

    /// Advance focus to the next focusable widget in tab-ring order.
    ///
    /// If no widget is currently focused, focus the first ring entry. If
    /// the focused widget is no longer in the ring (a removed widget
    /// whose `rebuild_tab_ring` has not yet run), focus the first ring
    /// entry. The ring is cyclic — `focus_next` from the last entry
    /// wraps to the first. If the ring is empty, this is a no-op.
    ///
    /// Bound to the **Tab** key by the runtime; this method
    /// itself is policy-free with respect to which key triggers it.
    pub fn focus_next(&mut self) {
        if self.tab_ring.is_empty() {
            return;
        }
        let next =
            match self.focused.peek() {
                None => self.tab_ring[0],
                Some(curr_id) => match self.tab_ring.iter().position(|h| {
                    h.id() == self.tab_groups.get(&curr_id).copied().unwrap_or(curr_id)
                }) {
                    Some(i) => self.tab_ring[(i + 1) % self.tab_ring.len()],
                    // Focused id is no longer in the ring — fall back to
                    // ring[0]. The next `rebuild_tab_ring` call will catch up
                    // and clear `focused` cleanly.
                    None => self.tab_ring[0],
                },
            };
        self.focus_with(next, FocusArrival::Forward, false);
    }

    /// Reverse of [`Self::focus_next`]: move to the previous tab-ring
    /// entry.
    ///
    /// If no widget is currently focused, focus the last ring entry.
    /// If the ring is empty, this is a no-op. Bound to **Shift+Tab** by
    /// the runtime.
    pub fn focus_prev(&mut self) {
        if self.tab_ring.is_empty() {
            return;
        }
        let len = self.tab_ring.len();
        let prev =
            match self.focused.peek() {
                None => self.tab_ring[len - 1],
                Some(curr_id) => match self.tab_ring.iter().position(|h| {
                    h.id() == self.tab_groups.get(&curr_id).copied().unwrap_or(curr_id)
                }) {
                    Some(i) => self.tab_ring[(i + len - 1) % len],
                    // Focused id is no longer in the ring — fall back to
                    // the last entry (the symmetric counterpart of
                    // `focus_next`'s fallback).
                    None => self.tab_ring[len - 1],
                },
            };
        self.focus_with(prev, FocusArrival::Backward, false);
    }
}

impl Default for FocusManager {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Crate-internal API — only the runtime (P1.12) calls these.
// =============================================================================

impl FocusManager {
    /// Walk the arena from `root` and rebuild the tab-ring in declaration
    /// order from widgets returning [`crate::Widget::is_focusable`]
    /// `== true`.
    ///
    /// The tab-ring is rebuilt after each frame's tree
    /// traversal. The runtime calls this once per frame.
    ///
    /// If the previously-focused widget is no longer present in the
    /// rebuilt ring (its `WidgetId` was removed from the arena), focus
    /// is cleared and a [`UiEvent::FocusLost`] event is queued for the
    /// next dispatch tick.
    ///
    /// # Slotmap generational keys
    ///
    /// `slotmap`'s generational keys
    /// ensure that a removed `WidgetId` is never reused. A widget
    /// re-spawned in the "same logical position" gets a *new* `WidgetId`
    /// with a different generation — focus persistence reduces to "if the
    /// slotmap key is gone, focus is lost."
    ///
    /// # Traversal
    ///
    /// Depth-first pre-order from `root`. For each visited widget, if
    /// `Widget::is_focusable() == true` push the type-erased handle
    /// onto the ring; descend into children regardless of the parent's
    /// own focusability (containers are typically not focusable but
    /// their focusable-leaf descendants are).
    ///
    /// The innermost trapping scope (a dialog or detached cell editor) is
    /// the traversal base. Accessories above it join that ring without
    /// blurring its editor or exposing the window behind the trap. Without
    /// a trap, the window and all non-trapping scopes share the ring.
    /// Removed focused widgets still receive FocusLost and lose focus.
    pub(crate) fn rebuild_tab_ring(
        &mut self,
        arena: &WidgetArena,
        root: WidgetId,
        detached: &[WidgetId],
    ) {
        self.tab_ring.clear();
        self.tab_groups.clear();
        // Reusable child-id buffer; fixed-capacity start to avoid a
        // micro-allocation per visited widget for typical small trees.
        let mut child_buf: Vec<WidgetId> = Vec::with_capacity(16);
        let trap = self.innermost_trapping_scope();
        if trap.is_none() {
            Self::collect_focusable(
                arena,
                root,
                &mut self.tab_ring,
                &mut child_buf,
                self.focused.peek(),
                &mut self.tab_groups,
                FocusWalk::committed(),
            );
        }
        // A popup attached to a detached editor must retain both the editor's
        // focusables and its trap. The same rule keeps a dialog's accessory
        // from making the window behind the dialog reachable with Tab.
        for scope in &self.scope_stack[trap.unwrap_or(0)..] {
            Self::collect_focusable(
                arena,
                scope.root_widget,
                &mut self.tab_ring,
                &mut child_buf,
                self.focused.peek(),
                &mut self.tab_groups,
                FocusWalk::committed(),
            );
        }
        if trap.is_none() {
            for &root in detached {
                Self::collect_focusable(
                    arena,
                    root,
                    &mut self.tab_ring,
                    &mut child_buf,
                    self.focused.peek(),
                    &mut self.tab_groups,
                    FocusWalk::committed(),
                );
            }
        }
        let mut seen = std::collections::HashSet::new();
        self.tab_ring.retain(|handle| seen.insert(handle.id()));

        // Drop focus if the previously-focused widget is gone OR (for a
        // TRAPPING scope) is outside that scope. For a non-trapping find-bar
        // scope the document widgets are in the union ring above, so this
        // only fires when the focused widget was genuinely removed.
        if let Some(prev_id) = self.focused.peek() {
            if !self.tab_ring.iter().any(|h| h.id() == prev_id)
                && !self.tab_groups.contains_key(&prev_id)
            {
                self.pending_focus_changes
                    .push(FocusChange::Lost(WidgetHandle::from_id(prev_id)));
                self.focused.set(None);
                self.cause = None;
            }
        }
    }

    /// The FIRST focusable widget in document order within `root`'s subtree
    /// (inclusive), or `None` if the subtree has no focusable widget.
    ///
    /// Reuses the [`Self::rebuild_tab_ring`] DFS ([`Self::collect_focusable`]),
    /// so "first focusable" is the exact widget `focus_next` would land on for a
    /// trapping scope rooted at `root`. The sole consumer is the
    /// [`crate::Popup::autofocus`] mount path, which places initial focus inside
    /// a just-mounted modal's trapping scope WITHOUT waiting for the next
    /// per-frame ring rebuild. Initial focus is a mount declaration: it may
    /// precede the receiving layout (including lent rows with old hidden bounds).
    /// The committed ring validates it when that layout is published.
    pub(crate) fn first_focusable_in(arena: &WidgetArena, root: WidgetId) -> Option<WidgetId> {
        let mut ring: Vec<DynWidgetHandle> = Vec::new();
        let mut child_buf: Vec<WidgetId> = Vec::new();
        Self::collect_focusable(
            arena,
            root,
            &mut ring,
            &mut child_buf,
            None,
            &mut std::collections::HashMap::new(),
            FocusWalk::initial(),
        );
        ring.first().map(|h| h.id())
    }

    /// **The focus STOPS of `root`'s subtree (inclusive), in tab
    /// order** — exactly the widgets a trapping scope rooted at `root` would
    /// cycle (the [`Self::rebuild_tab_ring`] walk: hidden, hit-test-skipped and
    /// disabled nodes are not stops). A modal names its initial focus from it
    /// ([`crate::ModalControl::initial_focus`]).
    pub fn focus_stops_in(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
        let mut ring: Vec<DynWidgetHandle> = Vec::new();
        let mut child_buf: Vec<WidgetId> = Vec::new();
        Self::collect_focusable(
            arena,
            root,
            &mut ring,
            &mut child_buf,
            None,
            &mut std::collections::HashMap::new(),
            FocusWalk::initial(),
        );
        ring.into_iter().map(|h| h.id()).collect()
    }

    /// A READ-ONLY snapshot of the tab ring the next
    /// [`Self::rebuild_tab_ring`] would produce, returned as `WidgetId`s in
    /// traversal order, WITHOUT mutating the cached ring or focus state.
    ///
    /// Applies the SAME active-focus-scope filter as `rebuild_tab_ring` (a
    /// trapping scope anchors the walk and its accessories augment that ring;
    /// without a trap, the window and non-trapping scopes share the ring), so the
    /// `tab_order` explainer agrees with the ring a real Tab keypress cycles.
    /// Backs `Runtime::tab_order` → `App::tab_order`.
    pub(crate) fn tab_ring_snapshot(
        &self,
        arena: &WidgetArena,
        root: WidgetId,
        detached: &[WidgetId],
    ) -> Vec<WidgetId> {
        let mut ring: Vec<DynWidgetHandle> = Vec::new();
        let mut child_buf: Vec<WidgetId> = Vec::with_capacity(16);
        let trap = self.innermost_trapping_scope();
        if trap.is_none() {
            Self::collect_focusable(
                arena,
                root,
                &mut ring,
                &mut child_buf,
                None,
                &mut std::collections::HashMap::new(),
                FocusWalk::committed(),
            );
        }
        for scope in &self.scope_stack[trap.unwrap_or(0)..] {
            Self::collect_focusable(
                arena,
                scope.root_widget,
                &mut ring,
                &mut child_buf,
                None,
                &mut std::collections::HashMap::new(),
                FocusWalk::committed(),
            );
        }
        if trap.is_none() {
            for &root in detached {
                Self::collect_focusable(
                    arena,
                    root,
                    &mut ring,
                    &mut child_buf,
                    None,
                    &mut std::collections::HashMap::new(),
                    FocusWalk::committed(),
                );
            }
        }
        let mut seen = std::collections::HashSet::new();
        ring.retain(|handle| seen.insert(handle.id()));
        ring.into_iter().map(|h| h.id()).collect()
    }

    /// Every eligible focus member of a subtree, including all members of
    /// nested roving groups. Uses the tab walk's structural, hidden, mapping
    /// and disabled rules; unlike focus_stops_in it does not collapse groups.
    pub fn focus_members_in(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
        let mut ring = Vec::new();
        let mut children = Vec::new();
        Self::collect_focusable(
            arena,
            root,
            &mut ring,
            &mut children,
            None,
            &mut std::collections::HashMap::new(),
            FocusWalk {
                grouped: false,
                initial: false,
            },
        );
        ring.into_iter().map(|h| h.id()).collect()
    }

    /// The declaring group's narrowed, read-only keyboard membership.
    pub(crate) fn roving_members_in(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
        let eligible = Self::focus_members_in(arena, root);
        let mut members = eligible.clone();
        if let Some(widget) = arena.get(root) {
            let _ = widget.roving_tab_stop(arena, None, &mut members);
            members.retain(|id| eligible.contains(id));
        }
        members
    }

    /// Internal recursive helper used by [`Self::rebuild_tab_ring`].
    ///
    /// `&self`-free static method (the borrow checker is happier when
    /// the recursive walk doesn't hold a `&mut self` while reading the
    /// arena).
    fn collect_focusable(
        arena: &WidgetArena,
        id: WidgetId,
        ring: &mut Vec<DynWidgetHandle>,
        child_buf: &mut Vec<WidgetId>,
        focused: Option<WidgetId>,
        groups: &mut std::collections::HashMap<WidgetId, WidgetId>,
        walk: FocusWalk,
    ) {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            let Some(widget) = arena.get(id) else {
                continue;
            };
            // A hit-test-skipped subtree (a CLOSED modal dialog: its children
            // stay arena-resident and `children()` reports them unconditionally)
            // is imperceptible and non-interactable — it must not be
            // tab-reachable either. The same `hit_test_skip` gate serves both
            // walks, so the pointer and keyboard stories cannot diverge.
            if arena
                .mapping_for(
                    id,
                    openapp_geo::space::Rect::<openapp_geo::space::Committed>::default(),
                )
                .skip
            {
                continue;
            }
            // w3-16 — a subtree its container placed HIDDEN is out of sight, so it
            // is out of the ring too; the rebuild then drops a focus it still held,
            // via the same `FocusLost` path a disabled node takes.
            if !arena.subtree_visible(id) {
                continue;
            }
            if walk.grouped
                && widget
                    .roving_tab_stop(arena, None, &mut Vec::new())
                    .is_some()
            {
                let mut all = Vec::new();
                Self::collect_focusable(
                    arena,
                    id,
                    &mut all,
                    child_buf,
                    focused,
                    groups,
                    FocusWalk {
                        grouped: false,
                        ..walk
                    },
                );
                if all.is_empty() {
                    continue;
                }
                let mut members: Vec<_> = all.iter().map(|h| h.id()).collect();
                let selected_index = widget
                    .roving_tab_stop(arena, focused, &mut members)
                    .unwrap_or(0);
                // A declaration may narrow this subtree, never introduce an
                // unavailable/outside member. The common walk remains authoritative.
                members.retain(|id| all.iter().any(|handle| handle.id() == *id));
                if members.is_empty() {
                    continue;
                }
                let index = selected_index.min(members.len() - 1);
                let selected = WidgetHandle::from_id(members[index]);
                for member in members {
                    groups.insert(member, selected.id());
                }
                ring.push(selected);
                continue;
            }
            // Card `w3-05`: a DISABLED node (its own input OR an ancestor's — the
            // runtime's bit, produced before this rebuild) holds no focus and is
            // not in the ring; the rebuild then drops a focus it still held, via
            // the ordinary `FocusLost` path below.
            if (walk.initial || arena.has_committed_area(id))
                && widget.is_focusable()
                && arena.pseudo_state_bits(id) & crate::arena::pseudo::DISABLED == 0
            {
                ring.push(WidgetHandle::from_id(id));
            }
            child_buf.clear();
            arena.structural_children(id, child_buf);
            // LIFO reversal retains document-order DFS, with one work buffer
            // instead of a separately allocated child-list clone at every node.
            pending.extend(child_buf.iter().rev().copied());
        }
    }

    /// Drain queued [`UiEvent::FocusGained`] / [`UiEvent::FocusLost`]
    /// events.
    ///
    /// Returns owned `(WidgetHandle<dyn Widget>, UiEvent)` pairs in FIFO
    /// queue order. The runtime walks each pair through
    /// [`crate::Widget::handle`] along the recipient's ancestor
    /// path via the three-phase dispatcher.
    ///
    /// After a successful drain the queue is empty; the next call
    /// returns the empty `Vec` until the next focus change.
    ///
    /// A `FocusGained` carries its recorded cause, even if another focus change
    /// has updated the manager before the queue is drained.
    pub(crate) fn drain_focus_events(
        &mut self,
    ) -> Vec<(WidgetHandle<dyn Widget>, UiEvent, Option<FocusCause>)> {
        self.pending_focus_changes
            .drain(..)
            .map(|change| match change {
                FocusChange::Lost(handle) => (handle, UiEvent::FocusLost, None),
                FocusChange::Gained(handle, cause) => (handle, UiEvent::FocusGained, Some(cause)),
            })
            .collect()
    }
}

// =============================================================================
// Test-support shims — `#[doc(hidden)]` thunks for cross-crate tests.
// =============================================================================
//
// Integration tests in `tests/` are separate crates and cannot reach
// the `pub(crate)` runtime accessors. These shims forward to the
// canonical methods with deliberately-verbose names (`*_for_test_support`)
// so accidental production calls still announce "not a stable API."
//
// Per Phase 1 INDEX "Sanctioned escape hatches" + Q18: __test-support
// modules are an internal affordance for downstream test crates; they
// are not part of the v0.1 stable user-facing surface. Both shims are
// `#[doc(hidden)]` so they don't appear in the user-visible rustdoc.
// The `__test-support` feature in Cargo.toml is currently a marker
// (Cargo emits no warning if it's enabled with no effect) — kept so
// downstream cards that follow the Q18 pattern can extend without
// touching the manifest.

impl FocusManager {
    /// Observe the recorded focus modality without exposing a production setter.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn pointer_modality_for_test_support(&self) -> Option<bool> {
        self.cause().map(|cause| cause.pointer_modality)
    }

    /// Test-support shim around the `pub(crate)` [`Self::rebuild_tab_ring`].
    ///
    /// Forwards verbatim. Hidden from rustdoc and named to discourage
    /// production use; integration tests are the sole intended caller.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn rebuild_tab_ring_for_test_support(&mut self, arena: &WidgetArena, root: WidgetId) {
        self.rebuild_tab_ring(arena, root, &[]);
    }

    /// Test-support shim around the `pub(crate)` [`Self::drain_focus_events`].
    ///
    /// Forwards verbatim. Hidden from rustdoc and named to discourage
    /// production use; integration tests are the sole intended caller.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn drain_focus_events_for_test_support(
        &mut self,
    ) -> Vec<(WidgetHandle<dyn Widget>, UiEvent)> {
        self.drain_focus_events()
            .into_iter()
            .map(|(handle, event, _)| (handle, event))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! Inline unit tests for [`FocusManager`] internal contracts.
    //!
    //! These exercise the queue-and-drain path without an arena; the
    //! `tests/focus_tab_ring.rs` integration test covers the full
    //! rebuild + cycling + removal path.

    use super::*;
    use crate::runtime::tests_support::on_main;
    use openapp_geo::WidgetId;
    use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};
    use std::cell::Cell;
    use std::num::NonZeroU64;
    use std::rc::Rc;

    /// Construct a synthetic `WidgetHandle<dyn Widget>` for testing.
    ///
    /// Uses [`WidgetHandle::from_id`] (the `#[doc(hidden)]` constructor)
    /// to fabricate a handle with a specific id without an arena. The
    /// handle's id is the only load-bearing field; the phantom marker
    /// is purely a type-system affordance.
    fn fake_handle(raw: u64) -> WidgetHandle<dyn Widget> {
        let id = WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero"));
        WidgetHandle::from_id(id)
    }

    #[test]
    fn new_focus_manager_has_no_focus() {
        // ACCEPTANCE CRITERION #4 — exact name `focus::tests::new_focus_manager_has_no_focus`.
        // Wrapped in `on_main`: `FocusManager::new()` now constructs a
        // `Signal` (touches the main-thread-pinned signals runtime).
        on_main(|| {
            let fm = FocusManager::new();
            assert!(
                fm.focused().is_none(),
                "fresh FocusManager has no focused widget"
            );
            // Default is also empty (Pitfall A — `Default` impl ships).
            let fm_default = FocusManager::default();
            assert!(
                fm_default.focused().is_none(),
                "Default::default() also yields an empty FocusManager"
            );
        });
    }

    #[test]
    fn queued_focus_events_preserve_each_recipients_reveal_cause() {
        on_main(|| {
            let mut fm = FocusManager::new();
            fm.focus_by_press(fake_handle(1), true);
            fm.focus_by_press(fake_handle(2), false);
            fm.focus(fake_handle(3));
            let causes: Vec<_> = fm
                .drain_focus_events()
                .into_iter()
                .filter_map(|(_, _, cause)| cause)
                .collect();
            assert_eq!(causes.len(), 3);
            assert_eq!(causes[0].arrival, FocusArrival::Pointer);
            assert!(!causes[0].allows_reveal());
            assert_eq!(causes[1].arrival, FocusArrival::Pointer);
            assert!(
                causes[1].allows_reveal(),
                "a redirected pointer focus must reveal"
            );
            assert_eq!(causes[2].arrival, FocusArrival::Programmatic);
            assert!(causes[2].allows_reveal());
        });
    }

    #[test]
    fn focus_records_lost_then_gained_in_order() {
        // ACCEPTANCE CRITERION #4 — Pitfall B: drain order is FIFO,
        // [Lost(old), Gained(new)] for a focus jump from old → new.
        on_main(|| {
            let mut fm = FocusManager::new();
            let h1 = fake_handle(1);
            let h2 = fake_handle(2);

            // First focus: only Gained, no Lost (no previous focus).
            fm.focus(h1);
            let events = fm.drain_focus_events();
            assert_eq!(events.len(), 1, "first focus emits exactly one event");
            assert!(
                matches!(events[0].1, UiEvent::FocusGained),
                "first focus emits FocusGained"
            );
            assert_eq!(events[0].0.id(), h1.id());

            // Jump from h1 to h2: emits Lost(h1) then Gained(h2) in that order.
            fm.focus(h2);
            let events = fm.drain_focus_events();
            assert_eq!(events.len(), 2, "focus jump emits Lost + Gained");
            assert!(
                matches!(events[0].1, UiEvent::FocusLost),
                "outgoing widget receives FocusLost first (FIFO)"
            );
            assert_eq!(events[0].0.id(), h1.id(), "Lost targets the old handle");
            assert!(
                matches!(events[1].1, UiEvent::FocusGained),
                "incoming widget receives FocusGained second"
            );
            assert_eq!(events[1].0.id(), h2.id(), "Gained targets the new handle");

            // Idempotent re-focus on the already-focused widget — no events.
            fm.focus(h2);
            let events = fm.drain_focus_events();
            assert!(
                events.is_empty(),
                "focus on already-focused widget is a no-op"
            );
            assert_eq!(fm.focused().map(|h| h.id()), Some(h2.id()));
        });
    }

    #[test]
    fn blur_clears_focus_and_emits_lost() {
        // ACCEPTANCE CRITERION #4.
        on_main(|| {
            let mut fm = FocusManager::new();
            let h1 = fake_handle(1);

            // Blur with no focus is a no-op (no events).
            fm.blur();
            assert!(
                fm.drain_focus_events().is_empty(),
                "blur with no focus emits no events"
            );

            // Focus h1, drain, then blur — Lost(h1) is emitted, focus clears.
            fm.focus(h1);
            let _ = fm.drain_focus_events();
            fm.blur();
            assert!(fm.focused().is_none(), "blur() clears the focused widget");
            let events = fm.drain_focus_events();
            assert_eq!(events.len(), 1, "blur emits exactly one FocusLost");
            assert!(
                matches!(events[0].1, UiEvent::FocusLost),
                "blur emits FocusLost"
            );
            assert_eq!(
                events[0].0.id(),
                h1.id(),
                "FocusLost targets the prior focused widget"
            );
        });
    }

    #[test]
    fn focus_next_on_empty_ring_is_noop() {
        // Empty-ring guard for both `focus_next` and `focus_prev`
        // (Implementation guidance §2). No new public test name; this
        // is belt-and-braces coverage over the empty branch.
        on_main(|| {
            let mut fm = FocusManager::new();
            fm.focus_next();
            fm.focus_prev();
            assert!(fm.focused().is_none());
            assert!(fm.drain_focus_events().is_empty());
        });
    }

    /// CARD-2 — `focused_signal()` is the SAME tracked signal `focus()`
    /// writes, AND the `focus()` peek-guard makes a same-id re-focus a
    /// zero-effect no-op.
    ///
    /// Installs a counting effect on `fm.focused_signal().get()`, flushes
    /// to absorb the registration fire, then:
    ///   1. `focus(h1)` + flush → the effect re-runs exactly once (the
    ///      focus edge fired), proving `focused_signal()` is reactive and
    ///      shared with `focus()`'s write.
    ///   2. re-`focus(h1)` (same id) + flush → the effect does NOT re-run,
    ///      proving the `focus()` peek-guard suppresses the redundant
    ///      `set` (since `Signal::set` itself never compares values, the
    ///      guard MUST live in `focus()`).
    #[test]
    fn same_holder_explicit_press_refreshes_only_canonical_modality() {
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut fm = FocusManager::new();
                let holder = fake_handle(1);
                let focused = fm.focused_signal();
                let runs = Rc::new(Cell::new(0));
                let seen = runs.clone();
                let _watch = guarded_effect(move || {
                    let _ = focused.get();
                    seen.set(seen.get() + 1);
                });
                fm.focus(holder);
                SignalRuntime::flush();
                let before = runs.get();
                let arrival = fm.cause().unwrap().arrival;
                let _ = fm.drain_focus_events();
                fm.note_input_is_pointer(true);
                assert!(
                    !fm.cause().unwrap().pointer_modality,
                    "background input alone cannot change current focus"
                );
                fm.focus_by_press(holder, true);
                // The keyboard ring stays until focus moves.
                assert!(
                    !fm.cause().unwrap().pointer_modality,
                    "same-holder press preserves keyboard modality"
                );
                assert_eq!(
                    fm.cause().unwrap().arrival,
                    arrival,
                    "no new acquisition event"
                );
                assert!(fm.drain_focus_events().is_empty());
                SignalRuntime::flush();
                assert_eq!(
                    runs.get(),
                    before,
                    "same identity must not publish its Signal again"
                );
                // A real new acquisition remains pointer focus: this is not
                // an oracle that simply requires the pointer bit always off.
                fm.blur();
                fm.focus_by_press(holder, true);
                assert!(fm.cause().unwrap().pointer_modality);
                assert_eq!(fm.cause().unwrap().arrival, FocusArrival::Pointer);
                let _ = fm.drain_focus_events();
                assert!(fm.note_input_is_pointer(false));
                assert!(!fm.cause().unwrap().pointer_modality);
                fm.note_input_is_pointer(true);
                fm.focus_by_press(holder, true);
                assert!(
                    !fm.cause().unwrap().pointer_modality,
                    "click after keyboard operation preserves ring"
                );
                assert!(fm.drain_focus_events().is_empty());
            });
        });
    }

    #[test]
    fn focused_signal_is_tracked_and_same_id_refocus_is_zero_effect() {
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut fm = FocusManager::new();
                let h1 = fake_handle(1);

                let sig = fm.focused_signal();
                let fire_count = Rc::new(Cell::new(0usize));
                let fire_count_eff = Rc::clone(&fire_count);
                // Reading `sig.get()` inside the effect subscribes it to the
                // focus edge.
                let _eff = guarded_effect(move || {
                    let _ = sig.get();
                    fire_count_eff.set(fire_count_eff.get() + 1);
                });

                // Registration fire — absorb it so the deltas below are real.
                SignalRuntime::flush();
                let baseline = fire_count.get();
                assert!(
                    baseline >= 1,
                    "the effect ran at least once on registration (got {baseline})"
                );

                // (1) A genuine focus change fires the edge exactly once.
                fm.focus(h1);
                SignalRuntime::flush();
                assert_eq!(
                    fire_count.get(),
                    baseline + 1,
                    "focus(h1) drives the shared focus signal → the subscribed \
                     effect re-runs exactly once. A non-shared focused_signal() \
                     (or a focus() that does not set the signal) leaves this at \
                     the baseline."
                );

                // (2) Same-id re-focus is a zero-effect no-op (peek-guard).
                fm.focus(h1);
                SignalRuntime::flush();
                assert_eq!(
                    fire_count.get(),
                    baseline + 1,
                    "re-focus(h1) on the already-focused id must NOT re-fire the \
                     effect. Signal::set never compares values internally, so the \
                     change-guard MUST live in focus(); deleting it re-fires here."
                );
            });
        });
    }

    /// All three arms of [`FocusManager::remove_scope_by_id`]:
    ///
    ///   * **topmost** ⇒ delegates to `pop_scope` (removes the top, returns
    ///     `true`, `scope_stack_depth()` drops by one);
    ///   * **mid-stack** ⇒ retains that ONE scope out WITHOUT disturbing the
    ///     topmost scope (which stays `last()`), returns `true`;
    ///   * **absent** ⇒ idempotent no-op, returns `false`, depth unchanged.
    ///
    /// This is the anchor-death escape hatch: dismissing a non-topmost popup
    /// by id must remove its mid-stack scope so a later topmost pop cannot
    /// restore focus into the dead popup's scope. `pop_scope` (LIFO) cannot
    /// do this — it no-ops on a non-top id.
    #[test]
    fn remove_scope_by_id_handles_topmost_midstack_and_absent() {
        on_main(|| {
            let mut fm = FocusManager::new();
            let a = fm.push_scope(WidgetId::from_raw(NonZeroU64::new(0xA).unwrap()));
            let b = fm.push_scope(WidgetId::from_raw(NonZeroU64::new(0xB).unwrap()));
            let c = fm.push_scope(WidgetId::from_raw(NonZeroU64::new(0xC).unwrap()));
            assert_eq!(fm.scope_stack_depth(), 3, "three scopes pushed [A,B,C]");

            // ── ABSENT: a stale/never-pushed id is a no-op (returns false). ──
            let bogus = FocusScopeId::from_raw(0xDEAD_BEEF);
            assert!(
                !fm.remove_scope_by_id(bogus),
                "removing a scope id that is not on the stack is a no-op → false"
            );
            assert_eq!(
                fm.scope_stack_depth(),
                3,
                "absent-id removal left the stack untouched"
            );

            // ── MID-STACK: remove A (the bottom) — B, C survive; C stays top. ──
            assert!(
                fm.remove_scope_by_id(a),
                "removing the mid/bottom scope A retains it out → true"
            );
            assert_eq!(
                fm.scope_stack_depth(),
                2,
                "mid-stack removal drops depth by exactly one (A retained out; B,C survive)"
            );
            assert_eq!(
                fm.top_scope_root(),
                Some(WidgetId::from_raw(NonZeroU64::new(0xC).unwrap())),
                "the topmost scope (C) is UNDISTURBED by a mid-stack removal — \
                 `pop_scope` (LIFO) would have no-op'd on A instead"
            );

            // ── TOPMOST: remove C — delegates to pop_scope, B becomes top. ──
            assert!(
                fm.remove_scope_by_id(c),
                "removing the topmost scope C delegates to pop_scope → true"
            );
            assert_eq!(
                fm.scope_stack_depth(),
                1,
                "topmost removal drops depth to one (B)"
            );
            assert_eq!(
                fm.top_scope_root(),
                Some(WidgetId::from_raw(NonZeroU64::new(0xB).unwrap())),
                "B is now the topmost surviving scope"
            );

            // ── A double-remove of an already-removed id is idempotent. ──
            assert!(
                !fm.remove_scope_by_id(a),
                "re-removing the already-retained-out A is an idempotent no-op → false"
            );
            assert!(fm.remove_scope_by_id(b), "removing the last scope B → true");
            assert_eq!(fm.scope_stack_depth(), 0, "the scope stack is now empty");
        });
    }
}
