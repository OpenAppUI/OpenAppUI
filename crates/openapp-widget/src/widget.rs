//! [`Renderable`] / [`Widget`] — the two-trait core. [`Widget`] carries the
//! interaction methods (`handle` / `cursor_icon` / `is_focusable`) as
//! DEFAULTED methods, so a paint-only widget writes none of them.
//!
//! All methods take `&self`. State changes flow through signal writes, never
//! through `&mut self` — this is the load-bearing trait discipline of the
//! entire framework. Caches that need interior mutability use
//! [`std::cell::Cell`] / [`std::cell::RefCell`].

use openapp_geo::{Insets, Size, WidgetId};
use openapp_platform::{CursorIcon, EventResult, UiEvent};
use openapp_style::ComputedStyle;

use crate::accessibility::AccessibilityNode;
use crate::arena::WidgetArena;
use crate::event::EventCtx;
use crate::layout::LayoutStyle;
use crate::paint::PaintCtx;

/// Model operations authorized by the runtime's composition state machine.
/// Adapters own document mutation and preedit presentation, never lifecycle flags.
#[derive(Clone, Copy, Debug)]
pub enum ImeDocumentEdit<'a> {
    /// Replace the displayed preedit with the runtime's bounded payload.
    Preedit {
        /// Canonical preedit text, already capped on a UTF-8 boundary.
        text: &'a str,
        /// Validated byte-range cursor within the preedit.
        cursor: Option<(usize, usize)>,
    },
    /// Insert the commit text using the document's normal editing operation.
    Commit(&'a str),
    /// Clear provisional presentation without changing committed text.
    Cancel,
}

impl<'a> ImeDocumentEdit<'a> {
    /// Decode public IME events; internal cancellation never needs an event encoding.
    pub fn from_event(event: &'a UiEvent<openapp_geo::space::Committed>) -> Option<Self> {
        match event {
            UiEvent::ImeCommit { text } => Some(Self::Commit(text)),
            UiEvent::ImeComposition { preedit, cursor } => Some(Self::Preedit {
                text: preedit,
                cursor: *cursor,
            }),
            _ => None,
        }
    }
}

/// Result of an IME operation. Rejection leaves provisional input owned by the target.
/// Use [`Self::completed`] to decide whether lifecycle settlement can finish:
/// a rejected edit retains the preedit, while a missing target has nothing to retain.
///
/// When focus leaves a composing field — to another widget of the window or
/// to another window — the runtime COMMITS the composition (one outcome on
/// every platform); only the system disabling the input method reverts it. A
/// custom editor without a framework text model receives
/// `UiEvent::ImeDisabled` in both cases, so it learns its composition ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeEditOutcome {
    /// The target accepted the operation.
    Applied,
    /// There was no provisional work to complete.
    Unchanged,
    /// A live target refused the operation.
    Rejected,
    /// The target or its model no longer exists.
    Missing,
}
impl ImeEditOutcome {
    /// Whether lifecycle settlement may finish (a missing target has nothing to retain).
    pub fn completed(self) -> bool {
        !matches!(self, Self::Rejected)
    }
    /// Translate a document's native edit result without discarding rejection.
    pub fn from_event(result: EventResult) -> Self {
        if result == EventResult::Ignored {
            Self::Rejected
        } else {
            Self::Applied
        }
    }
}

/// IME support for an editor whose document is not a registered TextModel.
/// The adapter exposes provisional text and applies the runtime’s validated edit
/// payload through the document’s existing editing and publication operations.
pub trait ImeDocumentAdapter {
    /// The currently displayed preedit, used to settle this document on blur.
    fn preedit(&self) -> Option<String>;
    /// Whether the active provisional text still targets the current model.
    /// The runtime checks before native IME input and implicit settlement;
    /// adapters which manage no external validity retain their normal behavior.
    fn composition_is_current(&self) -> bool {
        true
    }
    /// Whether current visible preedit can be committed through the normal
    /// native mutation tail now. Custom adapters fail closed until they provide
    /// readiness; stale/borrowed/read-only input must never be cleared on refusal.
    fn can_commit_input(&self) -> bool {
        self.preedit().is_none()
    }
    /// Apply a canonical operation to the receiving mounted widget through its
    /// existing editing, damage and publication tail. The framework supplies the
    /// live recipient; adapters own state, never a borrowed widget or raw ID.
    fn apply(
        &self,
        recipient: &dyn Widget,
        ctx: &mut EventCtx<'_>,
        edit: ImeDocumentEdit<'_>,
    ) -> ImeEditOutcome {
        if matches!(edit, ImeDocumentEdit::Cancel) && self.preedit().is_none() {
            return ImeEditOutcome::Unchanged;
        }
        if matches!(edit, ImeDocumentEdit::Commit(_)) && !self.can_commit_input() {
            return ImeEditOutcome::Rejected;
        }
        self.edit(recipient, ctx, edit)
    }

    /// Apply a validated operation to the receiving widget. The default
    /// delivers preedit and commit as the matching IME event to
    /// [`Widget::handle`] and rejects cancellation (an event-only editor has no
    /// provisional presentation to clear); a document editor's adapter
    /// overrides it to reach the editor's own editing operation.
    fn edit(
        &self,
        recipient: &dyn Widget,
        ctx: &mut EventCtx<'_>,
        edit: ImeDocumentEdit<'_>,
    ) -> ImeEditOutcome {
        let event = match edit {
            ImeDocumentEdit::Preedit { text, cursor } => UiEvent::ImeComposition {
                preedit: text.to_owned(),
                cursor,
            },
            ImeDocumentEdit::Commit(text) => UiEvent::ImeCommit {
                text: text.to_owned(),
            },
            ImeDocumentEdit::Cancel => return ImeEditOutcome::Rejected,
        };
        ImeEditOutcome::from_event(recipient.handle(ctx, &event))
    }
}

/// **Sticky-on-scroll — the edge a sticky widget pins to.**
///
/// A widget declares it through its [`Widget::mapping`] with
/// [`Mapping::sticky`](crate::Mapping::sticky) to get CSS-`position:
/// sticky`-equivalent behavior inside the nearest enclosing scroll viewport:
/// it scrolls with the content until its leading edge reaches the viewport's
/// matching edge, then PINS there while content continues to scroll under
/// it — constrained to its parent's bounds (containing-block push-out
/// semantics: when the parent's trailing edge arrives, the pinned widget is
/// pushed out with it).
///
/// Only the TOP edge exists; the enum is `#[non_exhaustive]` so
/// `Bottom` / `Left` / `Right` can be added without a breaking change.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickyEdge {
    /// Pin to the viewport's top edge (the CSS `top: 0` idiom).
    Top,
}

/// **Sticky-on-scroll — the SINGLE shared pin-math helper.**
///
/// Computes the `+pin_y` paint translate for a sticky (top-edge) node —
/// the ONE source of truth consumed by all three mirrors of the mechanism:
///
/// - **paint** — `runtime.rs::paint_subtree`'s deferred-sticky pass paints
///   the sticky subtree bracketed by `save → translate(0, pin_y) → … →
///   restore` inside the viewport's still-open clip+translate scope;
/// - **hit-test** — `hit_test.rs::visit` tests a sticky child subtree with
///   the point mapped by `−pin_y` (the inverse of paint's `+pin_y`);
/// - **damage** — `Runtime::map_content_rect_to_window` and the coarse
///   paint-side skip filter apply `+pin_y` to a pinned widget's mapped
///   rect (its ink lands at `rect − off + pin`).
///
/// All rects are COMMITTED bounds in the same (window-absolute, offset-free)
/// frame `shadow.rs::absolute_rects` commits them in:
///
/// - `rect` — the sticky node's committed bounds;
/// - `parent_rect` — its arena parent's committed bounds (the containing
///   block: the clamp stops the pin at `parent.bottom − rect.height`, so an
///   arriving next section pushes the pinned widget out);
/// - `viewport_rect` — the NEAREST enclosing scroll viewport's committed
///   bounds (a viewport's own bounds carry no scroll shift);
/// - `off` — that SAME viewport's own offset (NOT accumulated across nested
///   viewports: committed bounds are anchored per-viewport, so each
///   viewport's pin math is local to its own offset).
///
/// The unclamped pin is `off.y − (rect.y − viewport.y)`: the sticky node
/// paints at `rect.y − off.y + pin_y`, so this value pins its top exactly at
/// the viewport top once the content has scrolled past it. Clamped below by
/// `0` (not yet reached → scrolls normally) and above by the containing
/// block (`parent.bottom − rect.height − rect.y`, floored at 0).
pub(crate) fn sticky_pin_y(
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    parent_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    viewport_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    off: openapp_geo::space::Point<openapp_geo::space::Content>,
) -> f32 {
    let raw = off.y - (rect.origin.y - viewport_rect.origin.y);
    let max_pin =
        (parent_rect.origin.y + parent_rect.size.height - rect.size.height - rect.origin.y)
            .max(0.0);
    raw.clamp(0.0, max_pin)
}

/// Rendering layer: paint only. Read-only with respect to widget state.
///
/// `&self` everywhere — paint cannot mutate widget fields. All visible widget
/// state lives in signals; paint reads them, never writes. A widget's SIZE is
/// not a rendering concern: it answers the one size door
/// ([`crate::Widget::intrinsic_size`] / [`crate::Widget::measure_context`])
/// or declares a [`crate::Widget::taffy_style_contribution`], and the
/// connected layout solve places it.
///
/// The `'static` bound enables trait-object compatibility (`Box<dyn Widget>`
/// in [`crate::WidgetArena`]). It does not imply `Send`; widget access is
/// single-threaded (the main thread).
/// User-implementable: required `paint`; every other item has a default.
pub trait Renderable: 'static {
    /// Called by the renderer to draw the widget. `bounds` is the widget's
    /// committed rect in [`Committed`](openapp_geo::space::Committed)
    /// coordinates: its own committed, offset-free frame, in which the
    /// painter is already positioned (scroll offsets and ancestor transforms
    /// are applied by the runtime). `ctx` carries the painter handle and the
    /// resolved theme.
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    );
}

/// [`ModalControl::initial_focus`]: asked with the arena when the modal
/// mounts, it names the widget the modal focuses on open (or `None`).
pub type InitialFocus = std::rc::Rc<dyn Fn(&crate::WidgetArena) -> Option<crate::WidgetId>>;

/// What makes a widget a modal: the visibility signal and the dismissal
/// rules a widget hands the runtime from [`Widget::as_modal_control`].
///
/// While the signal is `true` the runtime treats the widget as the window's
/// topmost modal: it keeps the keyboard focus inside the widget, focuses
/// [`Self::initial_focus`] when the modal opens, and gives the focus back to
/// where it was when the modal closes. The signal is the single source of
/// truth. The application opens the modal with `visible.set(true)` and closes
/// it with `visible.set(false)`; Esc and a click outside the panel close it by
/// writing `false` to the same signal (each can be switched off), and
/// [`Self::close_notice`] names an event to fire for a close the widget did
/// not perform itself. `ModalDialog` and `FormDialog` are built this way.
///
/// A custom widget returns the same control for its whole life:
///
/// ```
/// use openapp_geo::space::{Committed, Rect};
/// use openapp_signals::Signal;
/// use openapp_widget::{ModalControl, PaintCtx, Renderable, StyleProps, Widget};
///
/// /// A confirmation panel, modal while `open` is true.
/// struct Confirm {
///     open: Signal<bool>,
/// }
/// impl Renderable for Confirm {
///     fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {
///         if self.open.get() {
///             // draw the panel
///         }
///     }
/// }
/// impl Widget for Confirm {
///     fn style_properties(&self) -> Option<&StyleProps> {
///         None
///     }
///     fn as_modal_control(&self) -> Option<ModalControl> {
///         // Esc closes it; a click outside the panel does not.
///         Some(ModalControl::new(self.open.clone()).dismiss_on_outside_click(false))
///     }
/// }
///
/// let open = Signal::new(false);
/// let confirm = Confirm { open: open.clone() };
/// let control = confirm.as_modal_control().expect("a modal");
/// open.set(true); // the application opens it
/// assert!(control.visible_signal().get());
/// ```
///
/// # How the runtime reads it
///
/// A widget's `&self` methods cannot mutate the runtime, so no widget can
/// push onto the per-window dialog stack itself. The runtime iterates the
/// small set of registered modal ids each frame, PEEKS `visible`
/// (non-subscribing — the widget's own reads already SUBSCRIBE, so a flip
/// schedules the frame that runs this reconcile), and pushes/pops the focus
/// scope + dialog-stack entry accordingly. Dismissal (Esc / outside-click) is
/// a `visible.set(false)` SIGNAL WRITE the widget's subscription observes to
/// unmount next frame.
///
/// This carries only `openapp-widget`-owned / `std` types across the public
/// boundary (the visibility signal, two policy bits, an optional close
/// notice and the initial-focus resolver) — no foreign type, mirroring the
/// other first-class declarative readers.
#[derive(Clone)]
pub struct ModalControl {
    /// The caller-owned visibility signal — the single source of truth for
    /// whether this modal is mounted.
    pub(crate) visible: openapp_signals::SignalBinding<bool>,
    /// `true` ⇒ Esc dismisses the modal (when topmost). Set with
    /// [`ModalControl::dismiss_on_escape`]; default `true`.
    pub(crate) dismiss_on_escape: bool,
    /// `true` ⇒ a click outside the panel rect dismisses the modal (when
    /// topmost). Set with [`ModalControl::dismiss_on_outside_click`]; default
    /// `true`.
    pub(crate) dismiss_on_outside_click: bool,
    /// The runtime → widget **close notice** ([`ModalCloseNotice`]): what the
    /// runtime notifies exactly once per genuine close that the widget did not
    /// perform itself — the Esc / outside-click dispatch arm right after its
    /// `visible.set(false)`, or the visible-flip unmount for a programmatic
    /// close. `None` (`ModalDialog`, whose close IS the `visible` write) is
    /// nothing to notify. The consumer-facing close notification stays the
    /// `visible` Signal's falling edge.
    pub(crate) close_notice: Option<ModalCloseNotice>,
    /// The widget the modal FOCUSES WHEN IT OPENS (a dialog's default
    /// action button, a form's first focus stop), asked once per mount right
    /// after the modal's focus scope is pushed — the same call that saves the
    /// pre-dialog focus, so it can never land after a close — with the arena
    /// in hand (a body's stops: [`crate::FocusManager::focus_stops_in`]).
    /// `None` focuses nothing. The focus transition stamps the opening input's
    /// modality (a keyboard-opened modal shows the ring, a click-opened one
    /// none). Set with [`ModalControl::initial_focus`].
    pub(crate) initial_focus: InitialFocus,
}

/// **What a modal's runtime close notifies** — an `Event`, never a callback.
///
/// It holds the widget's own app-facing `Event<()>` — `FormDialog` passes its
/// `cancelled()` — and fires it once for every genuine close the widget did
/// not perform itself: Esc, an outside click, an app-side `visible.set(false)`.
/// A close the widget performs (a successful Apply, a Cancel button that
/// already fired) is marked first with [`Self::mark_own_close`], and the
/// runtime consumes the mark instead of firing.
///
/// Why the app-facing event and not a widget-internal relay: delivery rides
/// the flush, and a dialog built inside `dynamic(visible, ..)` is torn
/// down by the same close, together with any subscription it holds. The app's
/// subscribers to the dialog's event live in the app's own scope, so the close
/// reaches them however the dialog was mounted.
#[derive(Clone)]
pub struct ModalCloseNotice {
    event: openapp_signals::Event<()>,
    own_close: std::rc::Rc<std::cell::Cell<bool>>,
}

impl ModalCloseNotice {
    /// Notify `event` for closes the widget does not perform itself.
    pub fn new(event: openapp_signals::Event<()>) -> Self {
        Self {
            event,
            own_close: std::rc::Rc::default(),
        }
    }

    /// Mark the next close as the widget's own: call immediately before the
    /// widget's own `visible.set(false)`. Clones share the mark.
    pub fn mark_own_close(&self) {
        self.own_close.set(true);
    }

    /// The runtime's half: consume an own-close mark, or fire the event.
    pub(crate) fn notify(&self) {
        if !self.own_close.replace(false) {
            self.event.fire(());
        }
    }
}

impl std::fmt::Debug for ModalCloseNotice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModalCloseNotice")
            .field("own_close", &self.own_close.get())
            .finish_non_exhaustive()
    }
}

impl ModalControl {
    /// Bind the caller-owned visibility cell. The runtime alone receives
    /// writable access for dismissal. Defaults: Esc and an outside click both
    /// dismiss (the dialog and popup defaults), no close notice, nothing
    /// focused on open; the builders below change them.
    pub fn new(visible: impl Into<openapp_signals::SignalBinding<bool>>) -> Self {
        Self {
            visible: visible.into(),
            dismiss_on_escape: true,
            dismiss_on_outside_click: true,
            close_notice: None,
            initial_focus: std::rc::Rc::new(|_| None),
        }
    }

    /// Whether Esc dismisses the modal while it is topmost.
    pub fn dismiss_on_escape(mut self, dismiss: bool) -> Self {
        self.dismiss_on_escape = dismiss;
        self
    }

    /// Whether a click outside the panel dismisses the modal while it is topmost.
    pub fn dismiss_on_outside_click(mut self, dismiss: bool) -> Self {
        self.dismiss_on_outside_click = dismiss;
        self
    }

    /// Notify `notice` for closes the widget does not perform itself.
    pub fn close_notice(mut self, notice: ModalCloseNotice) -> Self {
        self.close_notice = Some(notice);
        self
    }

    /// The widget the modal focuses when it opens (see [`InitialFocus`]).
    pub fn initial_focus(mut self, initial_focus: InitialFocus) -> Self {
        self.initial_focus = initial_focus;
        self
    }

    /// The bound modal visibility, observed read-only.
    pub fn visible_signal(&self) -> openapp_signals::ReadSignal<bool> {
        self.visible.read_only()
    }
}

/// **In-cell grid-editor mount control — the reactive state the runtime's
/// per-frame grid-editor reconcile needs to mount/unmount a single live cell
/// editor into the arena.**
///
/// A grid host (`SheetView`) is a single arena LEAF: its `&self` methods cannot
/// mutate the runtime, and the trait exposes no per-frame `&mut`
/// [`WidgetArena`](crate::WidgetArena) hook, so the host cannot itself insert a
/// TextField-tier editor subtree when an edit begins. This control is the
/// signal-driven bridge — the exact analog of [`ModalControl`]: a grid host
/// returns one from [`Widget::as_grid_edit_control`]; the runtime iterates the
/// small set of registered grid-edit host ids each frame (the arena's
/// `grid_edit_ids` sidecar), PEEKS [`edit_token`](Self::edit_token) (non-
/// subscribing — the host's own `paint` already SUBSCRIBES to the
/// underlying `editing_cell`, so a `begin_edit`/`cancel_edit` schedules the
/// frame that runs this reconcile), and mounts / retargets / unmounts the
/// editor subtree accordingly. The editor is built through the runtime's
/// sanctioned arena build path, NEVER a flush-
/// time effect (which has no ambient build arena — the mount driver the
/// [`GridEditController`](../openapp_grid/index.html) engine ships is the
/// painting-free keying half; this is the arena half).
///
/// # `edit_token` identity semantics (exactly-one is STRUCTURAL)
///
/// [`edit_token`](Self::edit_token) is `ReadSignal<Option<u64>>`: `None` ⇒ no editor
/// should be mounted; `Some(token)` ⇒ an editor for `token` should be mounted.
/// The `token` is an OPAQUE identity of the edit TARGET — a stable function of
/// the live cell (e.g. its `row`/`col` packed into a `u64`), NOT a monotonic
/// counter: the same target must map to the SAME token so a re-`begin_edit` of
/// the live cell does not spuriously remount. The runtime keys the mount on it:
///
/// - `None → Some(t)` mounts the editor,
/// - `Some(t) → Some(t)` (unchanged) keeps it,
/// - `Some(a) → Some(b)` (`a != b`) EVICTS `a`'s editor (its `Drop` runs once)
///   THEN mounts `b`'s — the teardown-before-mount discipline that makes
///   exactly-one-live-editor structural at every observable point,
/// - `Some(t) → None` unmounts + severs.
///
/// The `u64` opaque token (rather than the engine's `Option<CellAddr>`) keeps
/// this control carrying only `openapp-widget` / `openapp-signals` / `std`
/// types across the public boundary — no foreign grid type crosses it,
/// mirroring [`ModalControl`].
///
/// # `build_editor` and `anchor`
///
/// [`build_editor`](Self::build_editor) is a VIEW BUILDER, not an event
/// callback: the runtime calls it once per newly-live cell to produce the
/// editor widget it inserts into the arena; the closure captures the host's
/// controller/model and reads the live cell itself, so it needs no argument.
/// [`anchor`](Self::anchor) resolves the editor overlay's current content-space
/// rectangle (the editing cell's `cell_rect`, force-pinned so a scroll-out mid-
/// edit keeps a valid rect and never tears the mount down); the runtime commits
/// it as the editor's bounds each frame so the overlay tracks the cell under
/// scroll. Both are `Rc<dyn Fn…>` so the control is cheaply `Clone` (the
/// reconcile clones an OWNED copy out of the widget before re-borrowing the
/// arena to mount — the same borrow discipline [`ModalControl`] follows).
#[derive(Clone)]
#[non_exhaustive]
pub struct GridEditControl {
    /// The caller-owned edit-target token — the single source of truth for
    /// whether an editor is mounted and for which target. `None` unmounts;
    /// `Some(token)` mounts `token`'s editor; a CHANGED token while `Some`
    /// evicts-then-remounts. See the [type docs](Self) for the identity
    /// contract (stable per target, opaque `u64`). Read-only: the runtime
    /// only ever PEEKS it — the write path is the host's
    /// own edit grammar (`begin_edit`/`commit`/`cancel`), and a `derived(..)`
    /// token (the SheetView shape) could not flow through a writable bound.
    pub edit_token: openapp_signals::ReadSignal<Option<u64>>,
    /// View builder for the editor subtree the runtime inserts when an edit
    /// begins. Called on the sanctioned arena build path (a runtime-owned
    /// `insert_dyn_scoped`), NOT a flush effect. Captures the host's
    /// controller/model + reads the live cell, so it takes no argument and
    /// returns the boxed (TextField-tier) editor.
    pub build_editor: std::rc::Rc<dyn Fn() -> Box<dyn Widget>>,
    /// Resolve the editor overlay's current anchor rect — the editing cell's
    /// content-space rectangle, force-pinned so a scroll-out mid-edit still
    /// yields a rect and never unmounts the editor. Called each frame while the
    /// editor is live; the runtime commits the returned rect as the editor's
    /// bounds (overlay-managed) so it tracks the cell under scroll. `None` ⇒
    /// skip anchoring this frame (the editor stays mounted).
    pub anchor:
        std::rc::Rc<dyn Fn() -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>,
}

impl GridEditControl {
    /// The editor control over `edit_token`, building with `build_editor`
    /// and anchoring with `anchor`.
    pub fn new(
        edit_token: openapp_signals::ReadSignal<Option<u64>>,
        build_editor: std::rc::Rc<dyn Fn() -> Box<dyn Widget>>,
        anchor: std::rc::Rc<
            dyn Fn() -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
        >,
    ) -> Self {
        Self {
            edit_token,
            build_editor,
            anchor,
        }
    }
}

/// The default modal-panel fraction: a modal whose [`Widget::mapping`]
/// leaves an axis unset centers its panel at 60% of the window on that axis.
pub const DEFAULT_DIALOG_FRACTION: f32 = 0.6;

/// Derive a modal dialog's centered PANEL rect — NOT the full-window
/// scrim — from the `window` rect and the dialog's declared [`LayoutStyle`].
///
/// Per axis the panel extent resolves from the preferred `width`/`height`
/// (`Px(v)` → `v` logical px, `Percent(f)` → `window·f`, unset / `Auto` →
/// [`DEFAULT_DIALOG_FRACTION`] of the window), is clamped by any `min_*`/`max_*`
/// (same resolution; `min` wins a `min > max` conflict, matching CSS/Taffy),
/// then clamped to `[0, window]` so a panel never overflows its scrim. The
/// resolved box is centered in the window.
///
/// This is the SINGLE source of truth for the panel rect: `ModalDialog` /
/// `FormDialog` paint their chrome + place their children through it, and the
/// runtime's outside-click hit-test (fed from the modal's laid-out content,
/// via [`Widget::mapping`]) reads it — so the painted panel and the
/// dismiss boundary are the same rect by construction. An all-default
/// [`LayoutStyle`] gives the 60%×60% default panel.
pub fn dialog_panel_rect<S>(
    window: openapp_geo::space::Rect<S>,
    sizing: &LayoutStyle,
) -> openapp_geo::space::Rect<S> {
    // Unset axis → the [`DEFAULT_DIALOG_FRACTION`] of the window (the pre-sizing
    // 60% card). The content-fit sibling [`dialog_fit_panel_rect`] shares the
    // exact axis + clamp + centering machinery, differing ONLY in this fallback.
    let fallback = Size {
        width: window.size.width * DEFAULT_DIALOG_FRACTION,
        height: window.size.height * DEFAULT_DIALOG_FRACTION,
    };
    dialog_panel_rect_with_fallback(window, sizing, fallback)
}

/// Derive a modal dialog's centered PANEL rect sized to FIT its content —
/// the content-intrinsic sibling of [`dialog_panel_rect`].
///
/// Identical to [`dialog_panel_rect`] in every respect (per-axis `Px`/`Percent`
/// preference, `min_*`/`max_*` clamp, `[0, window]` clamp, window-centering)
/// EXCEPT the unset-axis fallback: an axis the caller leaves unset takes the
/// corresponding extent of `fit_target` (the content's measured extent already
/// grown by the dialog's chrome — padding + any action-row band) instead of the
/// [`DEFAULT_DIALOG_FRACTION`]. A declared `.width()`/`.height()` still WINS its
/// axis, so `.width(520)` fixes the width at 520 and fits only the
/// height. The `min_*`/`max_*` clamps apply to the fit result exactly as they do
/// to a fraction/declared result, so `.max_height(400)` caps a
/// tall panel and `.min_width(320)` floors a narrow one.
///
/// This is the SINGLE source of truth for the FIT panel rect — the same
/// contract as [`dialog_panel_rect`]: the widget paints its chrome + places its
/// children through it, and (via the widget caching this result into
/// [`Widget::mapping`] as `Px×Px`) the runtime's outside-click
/// hit-test feeds the identical rect, so the painted panel and dismiss boundary
/// cannot desync.
///
/// **Whole-pixel, symmetric.** A content-derived extent is rarely a
/// whole pixel; centred, its edges would fall mid-pixel and the panel would
/// rasterise lopsided (an RTL mirror of the frame would not match it). So the
/// fit target is widened (never narrowed) until the window margin beside it is
/// a whole pixel on each side, before the declared / `min_*` / `max_*` rules
/// run — a declared extent is untouched.
pub fn dialog_fit_panel_rect<S>(
    window: openapp_geo::space::Rect<S>,
    sizing: &LayoutStyle,
    fit_target: Size,
) -> openapp_geo::space::Rect<S> {
    fn snap(extent: f32, window: f32) -> f32 {
        if !extent.is_finite() || extent >= window {
            return extent;
        }
        // The epsilon absorbs f32 noise (`800 × 0.6` is `480.00003`): an
        // extent a hair over a whole pixel is that pixel, not the next.
        window - 2.0 * ((window - extent) * 0.5 + 1e-3).floor()
    }
    let target = Size {
        width: snap(fit_target.width, window.size.width),
        height: snap(fit_target.height, window.size.height),
    };
    dialog_panel_rect_with_fallback(window, sizing, target)
}

/// Shared engine for the dialog panel-rect family: resolve each axis (declared
/// `Px`/`Percent` preference wins, else `fallback`), clamp by `min_*`/`max_*`
/// (same resolution against the window extent; `min` wins a `min > max`
/// conflict, matching CSS/Taffy), clamp to `[0, window]`, and center in the
/// window. [`dialog_panel_rect`] passes the 60% fraction as `fallback`;
/// [`dialog_fit_panel_rect`] passes the content-fit target.
fn dialog_panel_rect_with_fallback<S>(
    window: openapp_geo::space::Rect<S>,
    sizing: &LayoutStyle,
    fallback: Size,
) -> openapp_geo::space::Rect<S> {
    use openapp_style::Dimension;

    fn resolve(dim: Option<Dimension>, extent: f32) -> Option<f32> {
        dim.and_then(|d| d.resolve(extent))
    }

    fn axis(
        pref: Option<Dimension>,
        min: Option<Dimension>,
        max: Option<Dimension>,
        extent: f32,
        fallback: f32,
    ) -> f32 {
        let mut v = resolve(pref, extent).unwrap_or(fallback);
        if let Some(mx) = resolve(max, extent) {
            v = v.min(mx);
        }
        if let Some(mn) = resolve(min, extent) {
            v = v.max(mn);
        }
        v.clamp(0.0, extent.max(0.0))
    }

    let w = axis(
        sizing.width,
        sizing.min_width,
        sizing.max_width,
        window.size.width,
        fallback.width,
    );
    let h = axis(
        sizing.height,
        sizing.min_height,
        sizing.max_height,
        window.size.height,
        fallback.height,
    );
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            window.origin.x + (window.size.width - w) * 0.5,
            window.origin.y + (window.size.height - h) * 0.5,
        ),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// The child-subtree overflow clip a widget declares from
/// [`Widget::mapping`]: a `band` (in the widget's own committed-bounds
/// coordinate frame) plus a uniform `corner_radius`.
///
/// The runtime installs it as `save()` → clip → `restore()` around the ENTIRE
/// child recursion. `corner_radius == 0.0` is a plain axis-aligned
/// `clip_rect(band)` (byte-identical to the pre-radius square hook — the path
/// every body-band consumer like `Dialog` / `DisclosureGroup` / `FormDialog`
/// still takes); `corner_radius > 0.0` is an antialiased `clip_rrect(band,
/// corner_radius)` so a child pressed into a rounded corner is trimmed to the
/// arc instead of squaring it off. This is the `overflow: hidden`-honoring-
/// `border-radius` primitive (`Container::clip_content`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ChildClip {
    /// The clip rectangle, in the SAME coordinate frame as the widget's
    /// committed `bounds` (BEFORE any enclosing scroll `translate(-offset)`).
    pub band: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    /// Uniform corner radius in logical pixels. `0.0` ⇒ square clip.
    pub corner_radius: f32,
}

impl ChildClip {
    /// Whether a point lies in the actual rounded clip, with half-open outer edges.
    pub fn contains(
        &self,
        point: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> bool {
        crate::hit_test::child_clip_contains(*self, point)
    }

    /// A square (axis-aligned) child clip — `corner_radius == 0.0`. The
    /// body-band consumers (`Dialog` / `DisclosureGroup` / `FormDialog`)
    /// construct their clip through this so their intent (no rounding) is
    /// explicit at the call site.
    #[must_use]
    pub fn square(band: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> Self {
        Self {
            band,
            corner_radius: 0.0,
        }
    }

    /// A rounded child clip honoring `corner_radius` logical pixels.
    #[must_use]
    pub fn rounded(
        band: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        corner_radius: f32,
    ) -> Self {
        Self {
            band,
            corner_radius,
        }
    }
}

/// Composition + framework metadata. Most concrete widgets implement
/// `Widget`, which requires [`Renderable`] (the layout + paint core).
///
/// Default implementations cover leaf widgets (no children, no style
/// override, no accessibility, identity transform, `type_name` from
/// [`std::any::type_name`]) AND the interaction surface — a paint-only widget
/// exposes its property storage (or `None`) and inherits the default `handle`
/// (returns [`EventResult::Ignored`] so the event bubbles), `cursor_icon`
/// (`None`), and `is_focusable` (`false`). Interactive widgets (Button,
/// TextField, …) override those three.
///
/// # Interaction layer (`&self`)
///
/// Events cannot mutate widget fields directly. State changes happen through
/// signal writes inside `handle` — the widget itself stays `&self`. The
/// interaction methods are DEFAULTED, so a paint-only widget writes no
/// interaction `impl` at all.
///
/// The `Any` supertrait permits concrete inspection by framework adapters.
/// Find capabilities use [`Self::as_findable`] directly, without downcasts.
///
/// Object safety is preserved: `Any: 'static` is already implied by
/// the existing `Renderable: 'static` bound; `Any` has no generic methods
/// and no `Self`-typed return values.
///
/// Every item here is the widget author's contract. The probes the runtime,
/// the find bar and the framework's own widgets read off a node are the sealed
/// [`crate::WidgetInternals`], which every widget gets for free and only a
/// framework crate imports (it is not part of the `openapp` crate or its
/// prelude).
///
/// User-implementable: required `style_properties`; every other item has a default.
pub trait Widget: Renderable + std::any::Any {
    /// The borrowed dispatch contract for this node or stable-key item.
    /// Publication and inbound routing consume the same typed bindings.
    /// Disabled filtering and framework focus are applied by the runtime.
    fn accessibility_actions(&self, _target: crate::AxActionTarget) -> crate::AxActionTable<'_> {
        crate::AxActionTable::default()
    }

    /// Declare capabilities after children, text models and the canonical ID
    /// are established. Registrations share the mounted node's lifetime.
    fn mount(&self, _mount: &crate::MountCtx<'_>) {}

    /// Reveal a descendant rectangle after this host's child mapping, in the
    /// host's local frame. Custom unbounded viewports may move their mapping
    /// and return the rectangle's new position. The runtime's existing outward
    /// reveal walk calls this for focus and explicit reveal requests.
    fn reveal_child_rect(
        &self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        rect
    }

    /// Observe a descendant's event on the way down, root first.
    /// Capture is explicit: ordinary handlers run at the target and bubble.
    /// Returning Handled prevents target and bubble delivery. Interceptors
    /// remain the surface for global pre-emption.
    fn capture(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }

    /// Handle an event at this widget or bubbling from its direct child.
    /// A registered interceptor also receives events here before the tree walk.
    ///
    /// Returns whether dispatch should stop (the two-variant
    /// [`EventResult`] enum). State changes happen via signal writes inside
    /// the body; the widget itself stays `&self`.
    ///
    /// The DEFAULT returns [`EventResult::Ignored`] so the event bubbles — a
    /// paint-only widget inherits it without writing any body. Interactive
    /// widgets override.
    ///
    /// **The pointer leaving a widget is not an event.** A widget learns that
    /// the pointer moved off it through its HOVER pseudo-state, which the
    /// runtime clears (and repaints the widget for); `UiEvent::MouseLeave`
    /// means the pointer left the WINDOW. A widget with per-part hover state
    /// (a hovered star of a rating, a hovered segment) gates that state on
    /// [`crate::PseudoStateRead::hovered`] when it paints, so the part stops
    /// looking hovered once the pointer is gone.
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let _ = (ctx, event);
        EventResult::Ignored
    }

    /// Borrow this mounted node's declared style properties, if it has any.
    ///
    /// Return the same storage populated by [`crate::Styled`] builders. Builders
    /// that produce a separate widget must transfer that storage to the mounted
    /// node. This accessor must not evaluate signals or resolve properties.
    ///
    /// Required so every widget explicitly declares its property storage; nodes
    /// without instance properties return `None`. The runtime reads declared
    /// cursors centrally, with tracked reads, before consulting `cursor_icon`.
    fn style_properties(&self) -> Option<&crate::StyleProps>;

    /// **The node's OWN disabled input** — the storage its
    /// `.disabled(..)` builder writes, handed to the runtime's DISABLED
    /// producer.
    ///
    /// The runtime reads it (tracked, [`openapp_signals::FieldTag::InteractionState`])
    /// once per real frame before the tab ring is built, ORs in the parent's
    /// state, and writes [`crate::pseudo::DISABLED`] (own OR inherited) and
    /// [`crate::pseudo::DISABLED_INHERITED`]. Focus, input routing, the cursor,
    /// the accessibility tree and paint all read that ONE bit, so a disabled
    /// node is disabled everywhere at once — including before its first paint,
    /// and for every descendant of a disabled container.
    ///
    /// A clone of the handle, not a borrow: some widgets keep the input behind
    /// a `RefCell`. Must not evaluate the signal (the runtime does, tracked).
    ///
    /// The default is `None` — a node with no `.disabled(..)` builder. Because
    /// a forgotten override would make `.disabled(..)` silently lose focus,
    /// input and AX, `conf_disabled_source_is_the_builder_storage` holds every
    /// builder to it from source (with a negative control), and every
    /// forwarding wrapper must forward it.
    fn disabled_source(&self) -> Option<crate::MaybeSignal<bool>> {
        None
    }

    /// **The node's STATE-layer opacity** — the RESOLVED
    /// opacity of this widget's state rung for its live pseudo-`state`
    /// under `theme`: its declaration (`.disabled_style(Style::default().with_opacity(..))`,
    /// `.hover_style(..)`, …) over its pack's, per field —
    /// `openapp_style::resolve_state_opacity` over the SAME slots and pack the
    /// widget paints with. `state` is the node's decoded read (the same one its
    /// paint reads); compose the resolver's states with
    /// [`crate::PseudoStateRead::states`].
    ///
    /// The runtime composites the node's WHOLE subtree once at `group × state`
    /// (ONE mechanism for every rung's opacity; the widget never paints its
    /// own dim). For a DISABLED subtree the layer is pushed at the subtree
    /// ROOT only (`DISABLED && !DISABLED_INHERITED`) and its alpha is the root's
    /// disabled opacity: this hook, else the theme's
    /// `openapp_style::defaults::disabled_opacity` — a descendant's own disabled
    /// opacity is not applied on top.
    ///
    /// `None` (the default) = no state rung declares an opacity: the runtime
    /// then uses the theme's disabled dim for a disabled root and `1.0`
    /// otherwise. Every `Styleable` widget answers from its own slots, held to
    /// it from source by `conf_state_opacity_is_answered_from_the_slots`.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: crate::PseudoStateRead,
    ) -> Option<f32> {
        let _ = (theme, state);
        None
    }

    /// Declare geometry once when mounted. Runtime never polls this method.
    /// Detached fixtures can consume the same declaration without mounting editors.
    fn geometry(&self) -> Option<crate::GeometryMount> {
        None
    }

    /// Include the effective visible rectangle in the prepared-geometry key.
    /// Virtualized widgets reading `GeometryCtx::visible_rect` opt in so an
    /// ancestor clip change re-prepares them even when their own bounds stay fixed.
    fn geometry_uses_visible_rect(&self) -> bool {
        false
    }

    /// Prepare the authoritative geometry consumed by painting and interaction.
    /// Runs after layout publication, outside painting, using existing reactive
    /// tracking. Preserve cached results when inputs have not changed.
    fn prepare_geometry(
        &self,
        _ctx: &crate::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }

    /// Declare that this widget owns a NARROW damage channel — it re-paints
    /// itself over targeted rects (`EventCtx::damage_rect` /
    /// [`crate::MountedNode::damage_rect`](crate::NativeOverlayCtx::damage_rect)) rather than through a whole-widget
    /// paint-dirty bit. The code-editor tier (`CodeArea`, `RichDocArea`)
    /// returns `true`.
    ///
    /// The runtime consults this ONLY when tracking the signal reads inside
    /// [`Self::prepare_geometry`]: for a content-damage owner those reads
    /// (caret / anchor / version) register
    /// [`openapp_signals::FieldTag::ContentScoped`] edges instead of the
    /// default `PaintOnly`, so a caret move RE-PREPARES the geometry (the
    /// revision still bumps) without whole-marking the widget and unioning over
    /// the narrow band it already raised (the seam-#4 regression). A widget
    /// that leaves this `false` keeps `PaintOnly` geometry-preparation tracking
    /// and still whole-marks — the honest default for a widget that has no
    /// targeted-damage channel of its own. It changes nothing for a widget
    /// whose [`Self::geometry`] returns `None` (no preparation reads run).
    fn owns_content_damage(&self) -> bool {
        false
    }

    /// **The direction this widget's CONTENT runs in when the content, not
    /// the window, owns its horizontal axis.** By default (`None`) a widget
    /// mirrors with its window: in a right-to-left window its start is the
    /// right edge and everything it draws is reflected. A widget whose content
    /// lives in a coordinate space of its own keeps that content's orientation
    /// instead and says so here: a pan/zoom canvas (a timeline's time axis, a
    /// node graph's scene, a previewed page) and a code editor's
    /// left-to-right lines.
    ///
    /// The declaration covers the content only. The widget's box is still
    /// placed by the mirrored layout, and its chrome (a gutter, a scrollbar's
    /// strips, a toolbar beside it) still mirrors. The content region is
    /// where the scroll viewport the widget mounts cuts its scrolled content
    /// ([`crate::ScrollViewport::clip`]), else its own box.
    ///
    /// The contract: inside the content region a right-to-left window shows
    /// the same picture as a left-to-right one, moved with the region and not
    /// reflected. The answer must not change for the widget's lifetime. A
    /// wrapper forwards its content's answer.
    fn content_direction(&self) -> Option<openapp_geo::LayoutDirection> {
        None
    }

    /// Cancel transient pointer-gesture state without dispatching a synthetic
    /// spatial event. Clear drag latches and stop their drivers; do not commit
    /// release actions.
    ///
    /// **The one gesture-cancel door.** A press that arms a drag latch
    /// takes the runtime hold ([`crate::EventCtx::hold_pointer_gesture`] or
    /// [`crate::EventCtx::hold_cursor_until_release`]); the runtime calls this
    /// when that held gesture ends without its release: PointerCancelled,
    /// window focus loss, a widget focus-out of the owner, a second press, a
    /// release with no position, an internal-drag cancel, owner teardown or a
    /// modal takeover. A widget that latches without the hold is never told.
    /// `UiEvent::PointerCancelled` itself is informational and is not
    /// dispatched to widgets.
    fn cancel_pointer_gesture(&self) {}

    /// Reactive intrinsic cursor for this widget's held pointer gesture, even
    /// outside its hit region. None keeps the cursor pinned at gesture start.
    /// Explicit Styled::cursor declarations still win. This is read-only and
    /// queried only for the actual owner of a hold that already carries a cursor.
    fn pointer_gesture_cursor(&self) -> Option<CursorIcon> {
        None
    }

    /// The widget's intrinsic, position-aware cursor at `local_pos`.
    ///
    /// An explicit [`crate::Styled::cursor`] declaration wins over this built-in
    /// on the same node. Resolution walks the hit path root-first: a deeper
    /// node's `Some` replaces its ancestor's cursor, while `None` inherits it.
    /// An explicit `Some(CursorIcon::Default)` claims the default arrow.
    ///
    /// Keep this query side-effect-free; use tracked reads for reactive inputs.
    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        let _ = local_pos;
        None
    }

    /// Whether this widget can receive keyboard focus. Default `false`;
    /// interactive widgets (Button, TextField) override.
    fn is_focusable(&self) -> bool {
        false
    }

    /// Declare one roving tab stop over this subtree's eligible focus members.
    /// `None` keeps ordinary Tab traversal. An empty member slice queries the
    /// declaration only; otherwise retain eligible members and return the remembered index, updating
    /// it when `focused` is a member. The common focus walk owns eligibility,
    /// group membership, tab entry/exit and scope filtering.
    fn roving_tab_stop(
        &self,
        arena: &WidgetArena,
        focused: Option<WidgetId>,
        members: &mut Vec<WidgetId>,
    ) -> Option<usize> {
        let _ = (arena, focused, members);
        None
    }

    /// **The editability gate the runtime's IME model path consults.**
    ///
    /// `true` means this widget accepts text-EDITING input: typed
    /// characters, IME pre-edit, and IME commit. **The DEFAULT is `false`
    /// (default-DENY)** — a focusable widget is presumed NON-editable unless it
    /// declares otherwise, so only a genuine text editor turns the OS IME on.
    /// (Every framework editor — `text_field` / `text_area` /
    /// `rich_text_field` / `rich_text_area`, and the `code_area` that owns
    /// its own document model — declares `-> true`; every non-text focusable
    /// widget — `button`, `checkbox`, `slider`, `switch`, `menu_button`,
    /// `segmented_control`, `toggle_button`, `radio`, `stepper`, … — inherits
    /// the deny default and thereby DISABLES the OS IME + anchors no candidate
    /// window while focused.) A permissive `true` default instead left the OS
    /// IME live over every focused button.
    /// The runtime reads it on the
    /// FOCUSED widget in the IME pre-dispatch guard. A focused widget
    /// that registered a framework `TextModel` (through
    /// [`MountCtx::editor`](crate::MountCtx::editor)) drives the framework IME
    /// model pipeline (state machine + model mutation + caret move + version
    /// bump) ONLY when this returns `true`. When it returns `false`, the IME
    /// event is NOT consumed by the model path — it falls through to the generic
    /// focused-widget dispatch exactly like any other focused event, reaching
    /// this widget's own [`Self::handle`] (which typically ignores it), so the
    /// model / caret / selection / version stay untouched and the IME state
    /// machine never advances.
    ///
    /// A `read_only` text field overrides this to `false`: it stays
    /// [`Self::is_focusable`], selectable and copyable, but must be INERT to IME
    /// pre-edit AND commit (no selection collapse, no caret move, no version
    /// bump — the read-only model adapter no-ops the text edit, but the
    /// dispatcher's caret/selection/version work must be gated too, hence this
    /// EDITABILITY gate rather than a gate at the model adapter alone). A
    /// `disabled` text field also returns `false` — it is inert to ALL input,
    /// and is additionally non-[`Self::is_focusable`], so it is not normally the
    /// focused target; the `false` here is the defense-in-depth arm for a
    /// programmatically- or reactively-focused disabled field.
    ///
    /// Overrides should read any reactive flag with a NON-subscribing peek: this
    /// is an event-dispatch query, not a reactive scope.
    ///
    /// # Custom editors: also publish a caret rect (candidate-window anchor)
    ///
    /// A **custom editor** — one that returns `true` here but drives its OWN
    /// document model inside [`Self::handle`] instead of self-registering a
    /// framework `TextModel` (the `code_area` opt-out pattern) — should ALSO
    /// register a [`CaretView`](crate::CaretView) from its [`Self::mount`]
    /// (through [`MountCtx::editor`](crate::MountCtx::editor) with an
    /// [`EditorMount::new`](crate::EditorMount::new), or
    /// [`MountCtx::caret_view`](crate::MountCtx::caret_view)) whose local-rect
    /// resolver returns the caret's widget-local rect. The runtime's step-7 IME
    /// caret-area publisher resolves that resolver + the widget's
    /// bounds to anchor the OS IME candidate window at the true caret glyph.
    /// Without a registered `CaretView`, the publisher's None-caret fallback
    /// docks the candidate window at the widget's TOP-LEFT origin (a
    /// 1×line-height rect) — legible, but not at the caret, so a CJK/JP/KR user's
    /// candidate list appears at the widget corner rather than the insertion
    /// point. This is an OPT-IN through the EXISTING caret-view door — no new
    /// surface. (Framework text widgets — `text_field` / `text_area` /
    /// `code_area` / the rich editors — already register one; this note is for
    /// third-party custom editors.)
    ///
    /// # Reached via `arena.get(id)` (the concrete widget), forwarded on `Box`
    ///
    /// The runtime resolves the focused widget with `arena.get(id)`, which
    /// derefs the stored `Box<dyn Widget>` to the concrete `&dyn Widget`, so the
    /// concrete override is hit directly (mirroring [`Self::wants_tab`]). The
    /// blanket `impl Widget for Box<dyn Widget>` forwards it too, so a
    /// boxed-wrapper caller does not silently bind the restrictive `false`
    /// default over a concrete editable widget's real `true`.
    fn accepts_text_input(&self) -> bool {
        false
    }

    /// **Secure text input — the widget masks its content and MUST NOT expose an
    /// in-flight IME composition to the OS.**
    ///
    /// A `password(true)` field (`TextField` / `RichTextField`) already renders
    /// its content as redaction bullets, refuses copy/cut, and is excluded from
    /// find. This hook extends that posture to the OS input seams. When the
    /// FOCUSED widget returns `true`, the runtime:
    ///
    ///   * **turns input methods off** for the window —
    ///     the runtime fires `set_ime_allowed(false)`, so a
    ///     CJK/JP/KR candidate IME never observes the typed password nor shows
    ///     it in the OS candidate popup (every desktop host),
    ///   * **marks the input as a password** — `set_ime_purpose(true)` on the
    ///     window, which on **macOS** turns on secure event input while the
    ///     field has focus in the focused window (other processes cannot read
    ///     the keystrokes, as with `NSSecureTextField`), on **Wayland** passes
    ///     the password purpose to the input method, and on **Windows** and
    ///     **X11** has no OS effect (neither offers an application-level
    ///     keystroke protection),
    ///   * **routes no `ImeComposition` / `ImeCommit` into the bound model** —
    ///     the IME model-target check is `false`, so no provisional
    ///     preedit is ever stored (the same inert-model path a `read_only` field
    ///     takes), and
    ///   * **anchors no candidate window** over the caret —
    ///     the IME caret-area publisher skips the publish.
    ///
    /// Regular (non-IME) keystrokes still reach [`Self::handle`] via the
    /// `KeyboardInput`→`TextInput` path (independent of IME enablement), so a
    /// Latin password types normally; only the IME composition seam is severed.
    ///
    /// Default `false` — a normal editable field takes full IME. Consulted ONLY
    /// on the currently-focused widget. Reached via `arena.get(id)` (the concrete
    /// widget) exactly like [`Self::accepts_text_input`]; the blanket
    /// `impl Widget for Box<dyn Widget>` forwards it so a boxed-wrapper caller
    /// does not silently bind the permissive `false` default over a secure field.
    fn secure_text_input(&self) -> bool {
        false
    }

    /// **Opt into raw `Tab` / `Shift+Tab` delivery — claim Tab before the
    /// focus-cycle intercept.**
    ///
    /// The runtime intercepts `Key::Tab` / `Shift+Tab` for focus cycling
    /// (`focus_next` / `focus_prev`) BEFORE the generic three-phase dispatch,
    /// so by default a focused widget's [`Self::handle`] NEVER sees Tab —
    /// Tab ALWAYS cycles focus. Returning `true` here reverses
    /// that FOR THE FOCUSED WIDGET ONLY: a bare `Tab` / `Shift+Tab` (no
    /// `Cmd`/accelerator) is routed to this widget's [`Self::handle`] first,
    /// exactly like any other `KeyDown`.
    ///
    /// The focused widget then chooses per-keystroke:
    /// - return [`EventResult::Handled`] to CONSUME the Tab (a code/text area
    ///   inserting a literal tab, a grid moving between cells, an editor
    ///   indenting/outdenting the current list paragraph), or
    /// - return [`EventResult::Ignored`] to DECLINE it — the runtime then
    ///   falls through to the default focus-cycle behavior, so a widget that
    ///   only *sometimes* owns Tab (e.g. list-indent only when a list item is
    ///   active) still cedes focus navigation when it has nothing to do.
    ///
    /// This is the OPT-IN sibling of the custom-editor IME opt-OUT: IME already reaches
    /// `handle()` by default (so a framework `TextModel` is the opt-out that
    /// diverts it to the model path), whereas Tab is unconditionally consumed
    /// by the framework, so a widget must explicitly opt IN to see it.
    ///
    /// Default `false` — every widget that does not override keeps the
    /// Tab-cycles-focus behavior. Consulted ONLY on the currently-focused
    /// widget, and only when the modifiers carry no `Cmd`/accelerator.
    fn wants_tab(&self) -> bool {
        false
    }

    /// Enumerate child widget ids for traversal.
    ///
    /// Default: no children (leaf widget). Container widgets override and
    /// push each child's [`WidgetId`] onto `out`.
    fn children(&self, out: &mut Vec<WidgetId>) {
        let _ = out;
    }

    /// Accessibility node for this widget.
    ///
    /// Widgets with semantic meaning override and return
    /// `Some(AccessibilityNode { ... })`; the runtime publishes the node to
    /// the platform accessibility API (VoiceOver, Narrator, Orca and other
    /// assistive technology) each frame it changes. `None` means "skip in
    /// the accessibility tree"; an override that answers `None` on purpose
    /// (a closed overlay) publishes nothing, whatever its declaration says.
    ///
    /// Default: the widget's DECLARATION ([`Widget::ax_decl`]) is its node.
    /// A leaf that declared a role or a name
    /// (`Accessible::accessibility_role` / `accessibility_label`) publishes
    /// the declared role, else `AxRole::Group`; the runtime folds the
    /// declared name in. A widget that declared nothing, or one with
    /// children (a wrapper whose node is its child's), publishes nothing.
    fn accessibility(&self) -> Option<AccessibilityNode> {
        let decl = self.ax_decl();
        if !decl.opted_in() {
            return None;
        }
        let mut children = Vec::new();
        self.children(&mut children);
        if !children.is_empty() {
            return None;
        }
        Some(AccessibilityNode::new(
            decl.role.unwrap_or(openapp_a11y::AxRole::Group),
        ))
    }

    /// Optional single-read publication of interdependent accessibility hooks.
    /// Runtime consumes this disposable value for node, text, headings, grids
    /// and additional text sources together. Default None preserves the legacy
    /// hooks and their existing dispatch; no cross-publication value is stored.
    fn accessibility_snapshot(&self) -> Option<crate::WidgetAccessibilitySnapshot> {
        None
    }

    /// Browse-mode TEXT SEMANTICS for editable text surfaces (CodeArea
    /// seam #5, full-a11y leg): per-line [`openapp_a11y::AxTextRun`]s plus
    /// the live caret/selection. The publish engine expands the runs into
    /// synthetic `Role::TextRun` child nodes (stable NodeIds from the
    /// reserved text-run range) and stamps the parent's `text_selection` —
    /// the structure `accesskit_consumer::supports_text_ranges` requires
    /// before macOS exposes ANY text attribute (`AXSelectedTextRange`,
    /// `AXNumberOfCharacters`, caret line reporting, …).
    ///
    /// A SEPARATE hook rather than fields on [`AccessibilityNode`]: that
    /// struct is constructed literally at ~90 sites with no `Default`, so
    /// carriers there would break every constructor; this default-`None`
    /// method is append-only (the `accessibility_labelled_by` precedent).
    /// Only consulted when [`Widget::accessibility`] also returns `Some`
    /// (runs need a parent node).
    ///
    /// Default `None` — no text semantics.
    fn accessibility_text(&self) -> Option<openapp_a11y::AxTextContent> {
        None
    }

    /// Semantic headings over the already published text stream. The default
    /// is empty; metadata cannot replace its text, run IDs or selection indices.
    fn accessibility_text_headings(
        &self,
        _content: &openapp_a11y::AxTextContent,
    ) -> Vec<openapp_a11y::AxTextHeading> {
        Vec::new()
    }

    /// Additional original text sources, published as editable siblings of the
    /// existing primary source under an explicit Group. The default preserves
    /// the existing single-source topology and stable primary run identities.
    /// All supplied geometry stays relative to this widget's own local origin.
    fn accessibility_text_surfaces(&self) -> Option<openapp_a11y::AxTextSurfaces> {
        None
    }

    /// **A suffix this widget appends to its published NAME**: composed by the runtime's publish read AFTER the one
    /// "explicit wins" fold — `name = (declared name, else the widget's own)
    /// + "  " + suffix` — so the suffix rides any name, declared or own. A
    /// `Button` with a `.shortcut()` answers its accelerator glyphs (`"⌘S"`):
    /// macOS reads no `keyboard_shortcut` field (accesskit_macos 0.26.3 maps
    /// none), so the glyphs in the name ARE the accelerator's discoverability.
    /// The day the adapter maps `keyboard_shortcut`, the honest carrier is an
    /// `AxState` field and this hook retires.
    ///
    /// A SEPARATE hook rather than a field on [`AccessibilityNode`] for the
    /// same append-only reason as [`Widget::accessibility_text`]. Default
    /// `None` — no suffix.
    fn accessibility_name_suffix(&self) -> Option<String> {
        None
    }

    /// SYNTHETIC PER-ITEM accessibility children for a COLLECTION widget
    /// (list / table / tree / virtual list): the honest full model size plus
    /// the MATERIALIZED (visible) items (see [`openapp_a11y::AxItemCollection`]).
    /// The publish engine expands each item into a stable synthetic
    /// `accesskit::Node` child parented under this widget's own node (which
    /// [`Widget::accessibility`] must also return — items need a container),
    /// stamps `position_in_set` / `size_of_set` on each item AND `size_of_set`
    /// on the container, and records a reverse edge so an inbound
    /// `Action::Click` / `Action::ScrollIntoView` on an item routes back here
    /// via [`Widget::accessibility_actions`].
    ///
    /// This is the OPT-OUT collection story: a virtualized list materializes
    /// its rows as real widgets on demand, so a row's own
    /// [`Widget::accessibility`] node can be handed back verbatim as
    /// [`openapp_a11y::AxItem::node`] — item names come for free with zero dev
    /// input. `key` is a STABLE per-item identity (a model element id, a row's
    /// stable hash) — NOT the slot / window index, so a survivor keeps its
    /// NodeId across a scroll (the toast lesson).
    ///
    /// EVERY real collection also supplies [`openapp_a11y::AxItem::rect`] — the
    /// item's WIDGET-LOCAL logical band, which the publish engine composes with
    /// this widget's window box into the item node's `bounds`. Skipping it
    /// publishes a FRAMELESS node: still enumerable, but `NSRect::ZERO` on
    /// macOS, so the accessibility cursor skips it, Voice Control cannot click
    /// it and the magnifier cannot track it.
    ///
    /// A SEPARATE hook rather than fields on [`AccessibilityNode`] for the same
    /// append-only reason as [`Widget::accessibility_text`]. Default `None` —
    /// not a collection.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        None
    }

    /// SYNTHETIC NESTED GRID subtrees for a widget hosting one or more 2D grid
    /// / table regions (for example a document's tables). Each returned
    /// `(key, grid)` pair is a two-level [`openapp_a11y::AxGrid`]
    /// (Grid → Row → Cell); the publish engine mints STABLE synthetic
    /// `accesskit::Node` descendants — one per grid, row, and cell — parented
    /// under this widget's own node (which [`Widget::accessibility`] must also
    /// return), wires the parent → child edges, and PRESERVES each node's own
    /// `position_in_set` / `size_of_set` / `row_index` / `col_index` stamps
    /// (unlike the flat [`Widget::accessibility_items`] path, which overwrites
    /// the set-membership fields — a grid's per-level cardinalities are already
    /// authoritative on the producer's nodes).
    ///
    /// `key` is a STABLE per-grid identity within this widget (e.g. a doc block
    /// id), so a grid that survives an edit to a SIBLING grid keeps its NodeIds
    /// (the toast lesson). It is DISTINCT from any `Widget::accessibility_items`
    /// key space (grid nodes are minted from a reserved NodeId range disjoint
    /// from the flat-item range).
    ///
    /// The nested-grid sibling of [`Widget::accessibility_items`] — a SEPARATE
    /// hook because the flat `AxItemCollection` cannot express Grid → Row → Cell
    /// nesting (its items are direct children of the one container). A SEPARATE
    /// hook (not fields on [`AccessibilityNode`]) for the same append-only
    /// reason as [`Widget::accessibility_text`] / [`Widget::accessibility_items`].
    /// Default `[]` — not a grid host.
    fn accessibility_grids(&self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        Vec::new()
    }

    /// **This widget's accessibility declaration**, read ONCE
    /// at insert into the arena's capability record. A widget that implements
    /// [`crate::Accessible`] answers `self.ax`, so its
    /// `.accessibility_hidden()` reaches the arena. After insert the arena
    /// owns the node's opt-out (`WidgetArena::is_ax_suppressed`): the publish
    /// engine skips a suppressed node entirely (no node, no items, no text)
    /// and evicts anything it published before. A declared default label edge
    /// (`AxDecl::labelled_by`) goes into the arena's sidecar. Default: no
    /// declaration, perceivable.
    ///
    /// The declaration is read once when the widget is inserted; the answer
    /// must not change for the widget's lifetime (a name that changes is a
    /// signal in the declared `MaybeSignal`; an opt-out decided later goes
    /// through `WidgetArena::set_ax_suppressed`). Debug builds report a
    /// widget that declares a name or role only after insert.
    fn ax_decl(&self) -> crate::AxDecl {
        crate::AxDecl::default()
    }

    /// Declare child mapping once at mount. Mutable inputs must use signals or
    /// computed properties; the framework owns observation and publication.
    ///
    /// The declaration is read once when the widget is inserted; the answer
    /// must not change for the widget's lifetime — a mapping that changes
    /// changes through the signals and computed values it declares.
    fn mapping(&self) -> crate::Mapping {
        crate::Mapping::new()
    }

    /// Relative PAINT-ORDER elevation among a parent's children. Higher paints
    /// LATER, so a raised child composites ON TOP of its lower siblings.
    ///
    /// Default `0`. The runtime's [`crate::Widget::children`]-driven paint
    /// recursion (`runtime::paint_subtree`) STABLE-sorts a parent's child list
    /// by this key before descending, so a child that returns a value `> 0`
    /// paints after every sibling that returns a lower value (ties keep
    /// `children()` order — the stable sort makes the whole feature
    /// BYTE-IDENTICAL for any tree where every node returns the default `0`).
    ///
    /// This is a PAINT-ORDER-ONLY hook. Layout (taffy), hit-test, and damage
    /// all read `children()` UNSORTED — a raised node keeps its exact layout
    /// slot, hit path, and damage rect; only its pixels move to the top. It is
    /// therefore the right tool for a TRANSIENT visual lift (a drag-reorder
    /// row floating over its neighbors — `reorderable_column`'s picked row
    /// returns `1` while dragging, `0` otherwise), NOT for interactive
    /// elevation where hit-test order must also change (use the popup / overlay
    /// z-channel for that). A value read from a `Signal`/`Cell` re-sorts on the
    /// next paint the owner marks dirty.
    fn paint_elevation(&self) -> i32 {
        0
    }

    /// Type identifier for debugging and devtools.
    ///
    /// Default uses [`std::any::type_name`] which the `'static` bound on
    /// [`Renderable`] makes available without an explicit
    /// `where Self: 'static` clause.
    fn type_name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }

    /// The widget an arena insert of this one mounts: itself. A FRONT that
    /// hands every insert another widget overrides it (a typed chart hands
    /// over its `Chart`; the front itself is never mounted). The erasure
    /// ([`Self::into_boxed_widget`], provided, never overridden) calls it.
    fn handed_over(self: Box<Self>) -> Box<dyn Widget>
    where
        Self: Sized,
    {
        self
    }

    /// Immediate-mode declaration: this widget's `paint()` reads state
    /// the signal graph does NOT track (the trace ring, a `Cell`,
    /// wall-clock time), so its pixels can change on frames where NO
    /// widget is dirty.
    ///
    /// The partial-repaint pipeline assumes paint
    /// output is a function of signal-tracked state — that assumption
    /// is what lets `Runtime::paint` steady-idle-skip a frame whose
    /// `DamageSet` is empty (`paint::idle_skip`). A widget
    /// returning `true` here voids that assumption for its whole
    /// window: the runtime never idle-skips a frame while ANY arena
    /// widget wants continuous repaint, so immediate-mode readers
    /// (canonically the DevTools panes, which render the live
    /// trace ring) stay live on every wake.
    ///
    /// Default `false` — reactive widgets read their inputs through
    /// signals and are exactly what the skip exists for. Note this
    /// declaration does NOT exempt the widget from the bounded-damage
    /// `skip_self` filter (a damage-clipped frame may still skip it);
    /// it only disables the whole-frame idle skip.
    fn wants_continuous_repaint(&self) -> bool {
        false
    }

    /// The insert-time **realize hook**: establish this widget's children as
    /// arena ids at the moment the widget itself enters the arena.
    ///
    /// Inside a build session a child is inserted into the arena when its
    /// parent adopts it (`.child(c)` while the session's build arena is
    /// active) and stored as a typed [`crate::build_arena::Child`] id, so by
    /// the time the parent inserts, that child is already resident. The hook
    /// then has two shapes:
    ///
    /// - **retained containers** — usually a no-op (children already
    ///   resident); a container that still holds a pending child value (one
    ///   adopted while the arena was busy inserting) drains it here, inserting
    ///   each through [`WidgetArena::insert_dyn`] and storing the resulting
    ///   ids, so the parent's `Widget::children(out)` returns the full list;
    /// - **reactive nodes** (`Dynamic` / `CrossFade` / `ForEach`) — the
    ///   initial-mint hook: the node's child is key-built and lazy, so it
    ///   CANNOT self-insert at construction; the node mints its initial
    ///   subtree here.
    ///
    /// # Default
    ///
    /// Leaf widgets (Button, Text, Spacer, Divider, custom user widgets)
    /// rely on the no-op default — they never own inline-boxed children.
    /// Container-shaped widgets override.
    ///
    /// # First-class (hook-removal)
    ///
    /// This is a first-class declarative insert-time method: the runtime
    /// reads it directly in [`WidgetArena::insert_dyn`] on the CONCRETE
    /// inner widget (a `&mut dyn Widget` obtained by dereffing the owned
    /// `Box<dyn Widget>`), under the `widget::register_children` trace
    /// span, so the read stays visible to the openapp-trace event log. It
    /// is intentionally NOT forwarded through `impl Widget for
    /// Box<dyn Widget>` — a bare call on a `Box<dyn Widget>` receiver would
    /// bind this trait's no-op default and silently un-register the
    /// container's children. Mirrors `register_text_model` / `forget_child`.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Leaf default: no inline children to register.
        let _ = arena;
    }

    /// First-class removal-lifecycle method: prune a removed child's id
    /// from this container's owned child-id buffer.
    ///
    /// The symmetric counterpart to [`Self::register_children`]:
    /// where the register hook mints each inline-boxed child into the
    /// arena and records the resulting [`WidgetId`] in the container's
    /// own `Vec<WidgetId>`, THIS method removes one such id when the
    /// arena drops the corresponding slot. Called by
    /// `WidgetArena::remove` on the child's PARENT (resolved
    /// via the `parent_of` reverse map) BEFORE the slotmap slot drops,
    /// so the container-owned buffer and the slotmap stay in lockstep.
    /// The arena wraps the call in a `widget::forget_child` trace span
    /// so the removal read is visible to the openapp-trace event log,
    /// matching the `widget::paint` span vocabulary.
    ///
    /// Container widgets that own a `Vec<WidgetId>` (Column, Row,
    /// Container, Grid, …) override this with an ORDER-PRESERVING
    /// retain: `self.ids.retain(|x| *x != id)`. The retain keeps the
    /// surviving siblings in their original relative order — removing
    /// the MIDDLE sibling leaves `[A, C]`, never `[C, A]`.
    ///
    /// # Default
    ///
    /// Leaf widgets (Button, Text, Spacer, Divider, custom user
    /// widgets) own no child-id buffer; the no-op default is correct
    /// for them. The arena only invokes this when `parent_of(id)`
    /// resolves to a real parent, so a standalone (root) widget's
    /// removal never reaches a `forget_child` call — preserving the
    /// single-widget insert→remove idempotency that
    /// `seam_d9_l3_widget_arena_on_remove_audit` pins.
    ///
    /// # First-class (hook-removal)
    ///
    /// Unlike [`Self::register_children`], this is a first-class
    /// declarative lifecycle method: the runtime reads it directly off
    /// the concrete parent widget handed back by the arena's slotmap, so
    /// it is intentionally NOT forwarded through
    /// `impl Widget for Box<dyn Widget>` — keeping the removal read
    /// visible to the openapp-trace event log (mirrors `transform()` /
    /// `register_text_model`).
    fn forget_child(&mut self, _id: WidgetId) {
        // Leaf default: no owned child-id buffer to prune.
    }

    /// Erase a concrete `Self` to `Box<dyn Widget>`, boxing it exactly once:
    /// a `Box<dyn Widget>` comes back unchanged (never a `Box<Box<dyn Widget>>`,
    /// whose inner box would bind the no-op `register_children` default and
    /// route paint / layout / hit-test / `type_name` through the wrapper), any
    /// other widget is boxed once.
    ///
    /// Widget contract, not a probe (API W2): the erasure a container's
    /// `_boxed` constructor or a reactive build closure's result is handed
    /// through, reached with the prelude alone. The generic reactive erasure
    /// sites (`dynamic` / `crossfade` / `for_each`, the branch builders) erase
    /// their build closure's result through it; an app does the same for a
    /// `Splitter::new_boxed` pane. Provided: the default boxes once and hands
    /// the box to [`Self::handed_over`] (itself for every widget but a FRONT),
    /// the framework's `impl Widget for Box<dyn Widget>` returns `self`
    /// (ordinary trait dispatch on the concrete `W`, no specialization); a
    /// widget never overrides it — a front overrides `handed_over`.
    ///
    /// `where Self: Sized + 'static` keeps this off the `dyn Widget` vtable
    /// (object safety preserved) and lets the body move `self`.
    fn into_boxed_widget(self) -> Box<dyn Widget>
    where
        Self: Sized + 'static,
    {
        Widget::handed_over(Box::new(self))
    }

    /// **The connected-tree text-reflow hook.**
    ///
    /// Returns this widget's width→[`Size`] **measure context** when it is a
    /// content-sized leaf whose height depends on the width Taffy proposes
    /// during the one-solve-per-root pass — a `Text` leaf (re-shape at the
    /// proposed width) or a `ChipGroup` (re-wrap at the proposed width).
    /// `None` (the default) for every container and every fixed-size leaf,
    /// whose size is already expressed by their captured `taffy::Style`.
    ///
    /// `ctx` ([`crate::MeasureCtx`]) carries the cascaded [`ComputedStyle`]
    /// in effect for this widget (its covering scope's root, the window root
    /// when unscoped), the window's resolved layout direction and its device
    /// scale. A content-sized leaf shapes with `ctx.theme()` and
    /// `ctx.direction()`, the same style and direction its paint uses, so the
    /// shadow leaf measures at the SAME style and direction the paint shapes
    /// at.
    ///
    /// This is where text layout plugs into the layout solve: there is no
    /// separate reflow pass; the returned closure is attached to the
    /// widget's shadow leaf node (an `Auto × Auto` node carrying this
    /// context) by the connected-tree reconciler
    /// (`crate::shadow::ShadowTree::reconcile`), and invoked by the ONE
    /// `compute_layout_with_measure` at the width the solve proposes.
    ///
    /// # Signature
    ///
    /// The callback is a plain `Fn(MeasureInput) -> Measured`: `Some(w)` is a
    /// definite proposed width, `None` is the max-content / single-line
    /// query. No `taffy::*` / `skia_safe::*` type crosses this signature —
    /// the input and result are engine-agnostic geometric values. This
    /// is structurally identical to the single-leaf driver's
    /// `openapp_layout::measure::TextMeasure`, and to
    /// [`crate::layout::WindowNodeCtx`]'s `measure` field, which is where the
    /// returned closure is stored on the node (the alias the tree carries).
    ///
    /// # One measurement contract
    ///
    /// Known width and height enter one `MeasureInput`; size and the shaped
    /// first baseline leave one `Measured`. Future available space belongs in
    /// that input.
    ///
    /// # First-class declarative method (hook-removal)
    ///
    /// This is a FIRST-CLASS declarative method, mirroring the shape of
    /// [`Self::mapping`] / `Self::style` / [`Self::children`] and its
    /// sibling [`Self::taffy_style_contribution`]: the runtime READS it
    /// (here, the connected-tree reconciler), it carries pure data (a
    /// dimensions-in / measured-result-out closure — no `taffy::*` type crosses the
    /// signature), and it is NOT forwarded through the
    /// `impl Widget for Box<dyn Widget>` blanket impl. The reconcile read
    /// it drives is surfaced to the openapp-trace event log via the
    /// `layout::measure_context` span
    /// (`crate::shadow::ShadowTree::reconcile`).
    ///
    /// `Text` / `ChipGroup` (the content-sized leaves that override this)
    /// live in `openapp-widgets`, while the connected tree + this trait
    /// live here in `openapp-widget` (the inverted dep direction), so the
    /// method stays `pub` for cross-crate impl visibility.
    ///
    /// An [`OwnSize::Auto`](crate::OwnSize::Auto) structural container may
    /// explicitly supply this hook for its own chrome's preferred content.
    /// The runtime measures it on the existing private in-flow proxy, keeping
    /// the container's structural sizing and real-child [`ContentFloor`](crate::ContentFloor)
    /// unchanged. It is not a hard minimum: a clippable axis returns its
    /// constrained extent when a width is proposed. Return zero on an axis
    /// whose size is owned by the existing structural declaration instead.
    ///
    /// # Intrinsic-SSOT law (binding)
    ///
    /// A widget implements EXACTLY ONE of this pair:
    ///
    /// - **size-only width-INDEPENDENT intrinsic** (a non-text leaf): implement [`Self::intrinsic_size`]
    ///   ONLY and leave this method alone — the default below derives the
    ///   constant measure closure from it, so the widget cannot carry two
    ///   competing size formulas.
    /// - **measured content** (text baseline, reflow or clamp — `Text`, `Button`,
    ///   `Checkbox`, `Image`, …): override this method ONLY and leave
    ///   [`Self::intrinsic_size`] at its `None` default.
    ///
    /// Overriding BOTH re-opens the two-formula drift this law exists to
    /// close: two formulas for one size drift apart, and the layout reserves
    /// a different size than the widget paints.
    fn measure_context(
        &self,
        ctx: &crate::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(crate::MeasureInput) -> crate::Measured>> {
        // Derived default: a widget declaring a width-independent intrinsic
        // via `intrinsic_size` gets its Mechanism-B measure closure for
        // free — ONE formula serves both size paths. A widget declaring
        // neither is not a content-sized leaf (`None`): the captured
        // `taffy::Style` already expresses its size.
        let size = self.intrinsic_size(ctx)?.size();
        Some(Box::new(move |_| crate::Measured::new(size)))
    }

    /// **Intrinsic-SSOT hook.** This widget's width-INDEPENDENT intrinsic
    /// size under `ctx` ([`crate::MeasureCtx`]), when it has one — the single
    /// formula from which the default [`Self::measure_context`] derives the
    /// connected tree's measure closure, so there is one formula for the
    /// widget's size.
    ///
    /// `None` (the default) for containers, for taffy-styled fixed leaves,
    /// and for width-DEPENDENT leaves (which override
    /// [`Self::measure_context`] instead — see the intrinsic-SSOT law
    /// there).
    fn intrinsic_size(&self, ctx: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        let _ = ctx;
        None
    }

    /// **The connected-tree flex-style hook.**
    ///
    /// Returns this widget's flex [`TaffyStyleContribution`](crate::TaffyStyleContribution) — the data the
    /// connected-tree reconciler ([`crate::shadow::ShadowTree::reconcile`])
    /// stamps onto this widget's PERSISTENT shadow node. `None` (the default) for every widget that is NOT a flex
    /// container / spacer / fill — an intrinsic leaf (`Text`, `Button`,
    /// `TestBox`, …) keeps the reconciler's captured `Length(w)×Length(h)`
    /// intrinsic style (its pre-measure IS its real content size), composed
    /// with the [`Self::measure_context`] content-sized leaf override
    /// when present.
    ///
    /// The framework's flex contributors override it:
    /// - `Row` / `Column` → [`TaffyStyleContribution::FlexContainer`](crate::TaffyStyleContribution::FlexContainer)
    ///   (`flex_direction` + both-axes `gap` + `padding` + `align_items` +
    ///   `justify_content`; the container's own size is left to the solve);
    /// - `Container` / `SelectableRow` →
    ///   [`TaffyStyleContribution::FillContainer`](crate::TaffyStyleContribution::FillContainer) (a single-child FILL —
    ///   `Row` dir, child-facing `align/justify Start`, padding; the node
    ///   KEEPS its captured `Length(content) + flex_shrink 1` GROW-FILL
    ///   size; `SelectableRow`'s child is full-bleed `Percent(1.0)`);
    /// - `Spacer` → [`TaffyStyleContribution::GrowSpacer`](crate::TaffyStyleContribution::GrowSpacer) (`spacer()`) or
    ///   [`TaffyStyleContribution::FixedSpacer`](crate::TaffyStyleContribution::FixedSpacer) (`spacer_of(n)`), branched
    ///   on the `Spacer` struct's `Some(n)`/`None` field: the container reads
    ///   the spacer's grow/fixed contribution from the node, never from a
    ///   type-name string.
    ///
    /// No `taffy::*` type crosses this signature, so contributors in
    /// `openapp-widgets` — which depends on `taffy` only as a *dev*-dep —
    /// construct the contribution from production code; the reconciler
    /// (here in `openapp-widget`, where the connected tree lives) owns the
    /// `TaffyStyleContribution` → `taffy::Style` translation.
    ///
    /// # First-class declarative method (hook-removal)
    ///
    /// This is a FIRST-CLASS declarative method, mirroring the shape of
    /// [`Self::mapping`] / `Self::style` / [`Self::children`]: the
    /// runtime READS it (here, the connected-tree reconciler), it carries
    /// pure data ([`TaffyStyleContribution`](crate::TaffyStyleContribution) — no `taffy::*` type crosses
    /// the signature), and it is NOT forwarded through the
    /// `impl Widget for Box<dyn Widget>` blanket impl. The reconcile read
    /// it drives is surfaced to the openapp-trace event log via the
    /// `layout::reconcile` span (`crate::shadow::ShadowTree::reconcile`).
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        // Leaf default: not a flex container / spacer / fill; the
        // reconciler's captured intrinsic leaf style governs this node.
        None
    }

    /// Returns this widget's first-class declarative layout-box
    /// contribution — the margin + min/max sizing [`crate::LayoutStyle`]
    /// the connected-tree reconciler ([`crate::shadow::ShadowTree::reconcile`])
    /// stamps onto this widget's PERSISTENT shadow node, ALONGSIDE its
    /// [`Self::taffy_style_contribution`] flex/grid contribution.
    ///
    /// The default ([`crate::LayoutStyle::default`] — every field `None`)
    /// is the empty contribution: no margin, no min/max clamp. Every widget
    /// that does NOT override this reader is BYTE-IDENTICAL to HEAD.
    ///
    /// No `taffy::*` type crosses this signature, so contributors in
    /// `openapp-widgets` construct the contribution from production code;
    /// the reconciler (here in `openapp-widget`, where the connected tree
    /// lives) owns the [`crate::LayoutStyle`] → `taffy::Style` translation.
    ///
    /// # First-class declarative method (hook-removal)
    ///
    /// This is a FIRST-CLASS declarative method, mirroring the shape of
    /// [`Self::mapping`] / `Self::style` / [`Self::children`] and its
    /// sibling [`Self::taffy_style_contribution`]: the runtime READS it
    /// (here, the connected-tree reconciler), it carries pure data
    /// ([`crate::LayoutStyle`] — no `taffy::*` type crosses the signature),
    /// and it is NOT forwarded through the `impl Widget for Box<dyn Widget>`
    /// blanket impl.
    fn layout_style(&self) -> crate::LayoutStyle {
        // Leaf default: no margin / no min-max clamp — the empty
        // layout-box contribution, byte-identical to HEAD.
        crate::LayoutStyle::default()
    }

    /// The cascade-RESOLVED layout box: [`Self::layout_style`] with
    /// any extent that DERIVES from the resolved cascade — a type-scaled row
    /// pitch, a spacing-token min-height — resolved against `cascade`, the SAME
    /// [`ComputedStyle`] this node's paint ([`crate::PaintCtx::app_theme`] over
    /// the covering `with_theme` scope) and its [`Self::measure_context`] /
    /// [`Self::intrinsic_size`] resolve against. [`Self::layout_style`] gets
    /// no theme, so this is where a row's PITCH follows its TYPE.
    ///
    /// # This is a DERIVED reader, mirroring `measure_context` over `intrinsic_size`
    ///
    /// The default forwards to the theme-blind [`Self::layout_style`], exactly
    /// as [`Self::measure_context`]'s default DERIVES from the simpler
    /// [`Self::intrinsic_size`]. A widget whose box does NOT depend on the
    /// cascade overrides nothing here and is BYTE-IDENTICAL. A widget whose
    /// extent tracks the resolved type (a menu row's band) overrides THIS and
    /// builds on `self.layout_style()`, so its theme-blind declarations (width,
    /// margin, the developer's `.height(..)`) stay in one place and only the
    /// type-derived extent reads the cascade.
    ///
    /// # Sharing the resolved cascade with structural placement
    ///
    /// The reconciler reads this before the node's Taffy contribution and
    /// post-solve [`Self::structural_placement`]. Structural placement receives
    /// the same current per-node cascade directly, alongside resolved direction,
    /// solved size and child declarations. It must borrow that value for this
    /// call rather than cache another live style authority or require a geometry
    /// binding before the first solve.
    ///
    /// # Where it is read — and where the theme-blind reader stays right
    ///
    /// The connected-tree reconciler ([`crate::shadow::ShadowTree::reconcile`])
    /// reads THIS at the per-node GEOMETRY sites — the node's `taffy` size and
    /// its min/max overlay — against the node's covering-scope cascade (the same
    /// `scope_of` resolution `measure_context` uses). The declaration-SHAPE
    /// reads elsewhere (the own-size-pin definiteness classification, the
    /// dirty-cascade fixed-size check, the trace snapshot) consult the
    /// theme-blind [`Self::layout_style`] directly, and are correct to: an
    /// extent's SHAPE (`Some`/`None`, `Px` vs not) must not depend on the
    /// cascade — only its numeric VALUE may. That invariant is what lets the
    /// two readers coexist without a second geometry pass.
    ///
    /// No `taffy::*` crosses this signature; the `cascade` is a borrow (no
    /// clone, no per-node allocation — [`crate::LayoutStyle`] is `Copy`).
    /// First-class declarative method — read directly, NOT forwarded through the
    /// `impl Widget for Box<dyn Widget>` blanket impl.
    fn layout_style_resolved(&self, cascade: &ComputedStyle) -> crate::LayoutStyle {
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    /// Author-declared layout boundary: when `true`, the arena layout dirty
    /// cascade (`ancestor_walk_for_layout`) STOPS at this widget — an interior
    /// `LayoutAffecting` edit leaves ancestors above it (up to and including the
    /// window root) clean, while the boundary and its interior still relayout.
    ///
    /// **Safe-by-default optimization hint — never a correctness lever.** If the
    /// boundary's OWN resolved size changes (window resize, splitter drag), it
    /// reflows exactly as today; the flag never gates that path. If interior
    /// content outgrows the boundary it clips/overflows per the container's
    /// existing overflow semantics — it never corrupts sibling layout.
    ///
    /// Default `false`. First-class declarative method (the `layout_style` /
    /// `register_children` convention) — read directly by the runtime, NOT
    /// forwarded through `impl Widget for Box<dyn Widget>`.
    fn layout_boundary(&self) -> bool {
        false
    }

    /// Does this widget consent to keyboard activation via
    /// Space/Enter?
    ///
    /// First-class declarative predicate (mirrors [`Self::mapping`] /
    /// `Self::style` / [`Self::children`]): the runtime READS it, the
    /// widget only declares its answer. The per-window runtime's PRESSED
    /// transition arm (in `Runtime::dispatch_event`) queries this on the
    /// focused widget when a `KeyDown { key: Space | Enter, .. }`
    /// arrives. If the widget returns `true`, the runtime sets the
    /// [`crate::pseudo::PRESSED`] bit on the widget's bitmask sidecar
    /// + marks paint-dirty; the matching `KeyUp` clears the bit.
    ///
    /// Returning `false` (the default) means Space/Enter on this
    /// widget is delivered to the widget's `Widget::handle` body
    /// like any other key event — a focused TextField inserts a space
    /// character, a focused TextArea inserts a newline. Only
    /// activation-shaped widgets (Button, Checkbox, Switch,
    /// RadioGroup, and the other activating controls) override.
    fn activates_on_space_enter(&self) -> bool {
        false
    }

    /// Does Enter (as well as Space) press this widget? The PRESSED arm reads
    /// this for an Enter `KeyDown` and [`Self::activates_on_space_enter`] for
    /// Space. The default follows [`Self::activates_on_space_enter`]; a
    /// Space-only control (a checkbox: Enter belongs to the form's default
    /// button) answers `false`, so Enter neither shows its pressed look nor
    /// reaches its activation.
    fn activates_on_enter(&self) -> bool {
        self.activates_on_space_enter()
    }

    /// Return `Some(self)` iff this widget exposes
    /// a [`crate::Findable`] search reach (TextField / TextArea /
    /// RichTextArea / Text — and any app's custom widget). The per-window
    /// [`crate::Runtime`] and the `FindBar` resolve a widget's live
    /// `&dyn Findable` DIRECTLY off `arena.get(id).as_findable()` through
    /// this object-safe hook — no `FindableRegistry` registration and no
    /// per-widget downcast bridge closure are needed for resolution.
    ///
    /// The coercion `&Self → &dyn Findable` happens INSIDE the concrete
    /// override's `Some(self)` body, which is always legal.
    ///
    /// # First-class declarative reader
    ///
    /// Like [`crate::WidgetInternals::as_find_bar_overlay`],
    /// this is a FIRST-CLASS declarative reader: the runtime reads it
    /// directly, it carries only a `&dyn Findable` whose trait is defined
    /// in `openapp-widget` itself (no foreign type crosses the public
    /// boundary), and it is NOT forwarded through
    /// `impl Widget for Box<dyn Widget>`.
    ///
    /// Default `None`: every non-Findable widget (Button, Container,
    /// Spacer, Divider, Row, Column, …) opts out for free. A widget may
    /// gate its `Some(self)` on an opt-out flag (e.g. TextField's
    /// `exclude_from_find` search-field short-circuit) so a `None` here
    /// keeps it out of the ⌘F focus-target resolution.
    fn as_findable(&self) -> Option<&dyn crate::findable::Findable> {
        None
    }

    /// Dedicated search field for this container. When focus is inside the
    /// container, Cmd+F focuses this active descendant instead of opening the
    /// generic document FindBar. The runtime validates ancestry and focusability.
    /// Return `None` to retain the standard FindBar behavior.
    fn find_focus_target(&self) -> Option<openapp_geo::WidgetId> {
        None
    }

    /// **Modal-dialog lifecycle opt-in — return `Some(_)` iff this widget is a
    /// modal dialog whose mount/unmount the runtime must drive.**
    ///
    /// A widget's `&self` methods cannot mutate the runtime, so a modal
    /// dialog cannot push onto the per-window dialog stack itself. This hook is
    /// the signal-driven bridge: the runtime's per-frame modal reconcile reads
    /// it off every registered modal id, PEEKS the returned [`ModalControl::visible_signal`]
    /// signal, and mounts (push focus scope + `push_dialog`) when it flips
    /// `true` / unmounts when it flips `false`. See [`ModalControl`].
    ///
    /// `ModalDialog` / `FormDialog` override this; every other widget keeps
    /// the `None` default and is never treated as modal.
    ///
    /// Whether the answer is `Some` is read once when the widget is inserted
    /// (that registers it as a modal); the answer must not change for the
    /// widget's lifetime. Debug builds report a widget whose answer changes
    /// after insert.
    ///
    /// **Forwarded through `impl Widget for Box<dyn Widget>`** (unlike the
    /// other `as_*` readers): it is a per-frame reader the arena's modal-id
    /// sidecar drives, and a boxed dialog whose forward was missing would
    /// silently register-but-never-reconcile (the a11y-default-names
    /// unforwarded-default class). The runtime reads it off the concrete
    /// arena `&dyn Widget`, and the Box forward keeps a `Box`-delegating
    /// wrapper modal too.
    fn as_modal_control(&self) -> Option<ModalControl> {
        None
    }

    /// **In-cell grid-editor mount opt-in — return `Some(_)` iff this widget is
    /// a grid host whose single live cell editor the runtime must mount.**
    ///
    /// A grid host is a single arena LEAF and its `&self` methods cannot mutate
    /// the runtime, so it cannot insert the TextField-tier editor subtree from
    /// its own body. This hook is the signal-driven bridge, the exact sibling
    /// of [`Self::as_modal_control`]: the runtime's per-frame grid-editor
    /// reconcile reads it off every registered grid-edit host id, PEEKS the returned [`GridEditControl::edit_token`],
    /// and mounts (build editor via the sanctioned arena path + push focus
    /// scope + focus the editor) when it flips to `Some` / retargets on a token
    /// change / unmounts + restores focus when it flips `None`. See
    /// [`GridEditControl`].
    ///
    /// `SheetView` overrides this; every other widget keeps the
    /// `None` default and is never treated as a grid-edit host.
    ///
    /// Whether the answer is `Some` is read once when the widget is inserted
    /// (that registers it as a grid host); the answer must not change for the
    /// widget's lifetime. Debug builds report a widget whose answer changes
    /// after insert.
    ///
    /// **Forwarded through `impl Widget for Box<dyn Widget>`** (like
    /// [`Self::as_modal_control`], unlike the insert-time `as_*` readers): it is
    /// a per-frame reader the arena's `grid_edit_ids` sidecar drives, and a
    /// boxed host whose forward was missing would silently register-but-never-
    /// reconcile (the a11y-default-names unforwarded-default class). The runtime
    /// reads it off the concrete arena `&dyn Widget`, and the Box forward keeps
    /// a `Box`-delegating wrapper host editable too.
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        None
    }

    /// Whether this widget participates in ⌘F page-scope find, and how.
    ///
    /// Page-scope find is **opt-out**: the default
    /// [`crate::FindParticipation::Auto`] means every visible widget is
    /// findable — via its precise [`Self::as_findable`] view when it has one,
    /// else via the engine's fallback synthesized from this widget's
    /// [`Self::accessibility`] node text. A widget returns
    /// [`crate::FindParticipation::Excluded`] to be skipped ENTIRELY by the
    /// [`crate::FindScope::Page`] walk (neither its `as_findable` view nor its
    /// accessible text is searched, and the engine never highlights it).
    ///
    /// Secret inputs (`TextField::password(true)`) and the find bar's own
    /// embedded search/replace fields override this to `Excluded` BY DEFAULT so
    /// a page-wide ⌘F can never surface a redacted value; any widget-builder
    /// also exposes `.find_exclude()` to opt a specific widget out.
    ///
    /// # First-class declarative reader
    ///
    /// Like [`Self::as_findable`], this is read DIRECTLY by the runtime /
    /// arena page walk on the concrete widget (`arena.get(id)` yields the
    /// concrete `&dyn Widget`), carries only a local `openapp-widget` type, and
    /// is NOT forwarded through `impl Widget for Box<dyn Widget>`.
    ///
    /// Default [`crate::FindParticipation::Auto`]: every widget participates
    /// unless it opts out.
    fn find_participation(&self) -> crate::findable::FindParticipation {
        crate::findable::FindParticipation::Auto
    }

    // Clean caret/editing redesign (C2) + IME hook-fold — ALL FOUR former IME
    // vtable hooks are RETIRED into the WidgetId-keyed arena registries each
    // `TextModel`/caret-bearing widget self-populates from
    // `mount` (post-id, post-`register_text_model`):
    //   - the caret-visibility hook → the `CaretView::visible_signal` signal,
    //   - `__ime_caret_rect_local` → the `CaretView::local_rect` resolver,
    //   - `__ime_caret_get_position` → the caret's `position_usv` `Signal`
    //     (`WidgetArena::caret_position_signal`), the SAME signal the reactive
    //     IME focus effect already subscribes to,
    //   - `__ime_caret_set_position` → the `CaretView::set_position` writer
    //     closure (calls the full `Caret::set_position`: anchor-clear +
    //     visible-bump, not just a signal write),
    //   - `__ime_text_model_token` → the `WidgetArena::ime_text_model_for`
    //     sidecar (the IME-target GATE): a present entry ⟺ the widget is a
    //     text-model-bearing IME target.
    // The dispatcher/publisher resolve all of these off the registries instead
    // of pulling them through the trait, so IME caret state flows through traced
    // signals / declarative registries rather than opaque vtable calls, and the
    // `Widget` trait carries NO IME-specific surface.

    /// **The commit-walk side-effect hook.**
    ///
    /// Fired by the runtime's single bounds-commit walk AFTER this
    /// widget's resolved rect has been committed to `WidgetBounds`, keyed by
    /// the widget's REAL arena [`WidgetId`]. A layout side-effect (a
    /// measured/sizing signal write) belongs here so it runs ONCE per pass,
    /// AFTER the rect commit, never from inside the measure phase.
    ///
    /// `committed_rect` is this widget's just-committed rect. The default is
    /// a no-op — only a widget with a layout side-effect overrides
    /// (`DisclosureGroup` publishes its body's natural measured height here,
    /// not the animated height its body rect carries).
    ///
    /// # Order + once-per-pass
    ///
    /// The runtime commits the node's rect FIRST, then calls this hook, so
    /// no side-effect reads geometry before it is committed; and the walk
    /// visits each laid-out widget exactly once per pass, so the
    /// side-effect fires exactly once.
    ///
    /// # First-class declarative method (traced)
    ///
    /// The runtime dispatches this from INSIDE the per-node `layout::commit`
    /// span (`runtime.rs`), so the call is attributed in the trace event log
    /// rather than being invisible behind a forwarded `Box<dyn Widget>` hook —
    /// hence it is a first-class `commit_*` method (mirrors
    /// [`Self::natural_measure_body`]),
    /// NOT a `__`-hidden bridge. It stays `pub` (no keyword needed in a trait)
    /// for cross-crate impl visibility (the structural widgets live in
    /// `openapp-widgets`, the runtime here).
    fn commit_layout_side_effect(
        &self,
        committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Leaf default: no re-homed layout side-effect.
        let _ = committed_rect;
    }

    /// **DAMAGE-COMPLETE (bug #16) — the per-widget, PER-EDGE paint OVERFLOW
    /// outset (logical px) the partial-repaint damage rect must be inflated
    /// by.**
    ///
    /// Many widgets paint OUTSIDE their committed [`bounds`](crate::hit_test):
    /// a focus-ring stroke sits ~1 px outside the box edge, a `Dialog` drop
    /// shadow grows `SHADOW_INSET` px out, an `Avatar` status dot extends
    /// `dot_radius + 1.5` px past the bottom-right corner. But
    /// `Runtime::compute_damage_set` contributes a dirty widget's RAW
    /// `bounds` (un-inflated) into the partial-repaint multi-clip, so that
    /// outside-`bounds` halo is EXCLUDED from the damage clip and is left as
    /// a STALE ghost under partial repaint (focus lost → ring not erased;
    /// shadow / dot change → outer ring not repainted).
    ///
    /// This reader returns the outset PER EDGE (in the widget's own
    /// coordinate frame, the same frame as `bounds`) by which
    /// `compute_damage_set` inflates the widget's contributed damage rect, so
    /// the halo band re-enters the damage set.
    ///
    /// # Why PER EDGE and not one scalar
    ///
    /// The outset is not free: an inflated damage rect reaches into whatever
    /// sits beyond that edge, and `paint_subtree`'s intersection-based
    /// `skip_self` then repaints EVERY clean widget the band touches. In a
    /// gapless stack (a `column()` with no spacing, a list row, a form field
    /// and its label) the neighbour's first device row is one logical pixel
    /// away, so a scalar outset declared for a HORIZONTAL overflow (glyph ink
    /// escaping the advance width — `Text`) silently
    /// dragged the vertically adjacent sibling into every repaint, defeating
    /// partial repaint for the most common layout there is. Declaring the
    /// edges independently keeps each widget's damage honest: `Text` outsets
    /// LEFT/RIGHT for glyph spill and TOP/BOTTOM only by the optical trim it
    /// actually hangs ink into.
    ///
    /// # The default is [`Insets::ZERO`] (no overflow) — overflow is OPT-IN
    ///
    /// The default returns [`Insets::ZERO`], NOT a focus-ring constant. A blanket non-zero
    /// default would enlarge EVERY widget's contributed damage rect, and that
    /// breaks the partial-vs-full byte-parity invariant for a widget that paints
    /// strictly inside `bounds`: the inflated damage region re-clears an
    /// off-`bounds` band the widget never repaints, so the partial frame
    /// diverges from a full repaint there (and the exact-damage regression
    /// suite, e.g. `damage_set_from_dirtied_tree_seam`, observes the enlarged
    /// rect). So `inset(0.0) == rect` keeps the damage set byte-identical to the
    /// pre-fix path for every widget that does not opt in.
    ///
    /// A widget that ACTUALLY paints outside `bounds` overrides this:
    /// - a focus-ring widget returns its ring outset (~2 px);
    /// - a LARGE-outlier halo returns its own larger outset (`Dialog` drop
    ///   shadow, `Avatar` status dot).
    ///
    /// Every edge of the returned value MUST be `>= 0.0` (a negative outset
    /// would SHRINK the damage rect and re-introduce the stale-pixel bug); the
    /// inflate site (`Runtime::inflate_by_overflow`) clamps each negative edge
    /// to `0.0`.
    ///
    /// First-class declarative method (mirrors [`Self::mapping`] /
    /// [`crate::WidgetInternals::child_group_opacity`] / `Self::style`): the runtime READS it
    /// directly in `compute_damage_set` to size the damage clip — it does NOT
    /// affect layout, hit-test, or the painted pixels themselves, only which
    /// region partial repaint re-clears + repaints.
    ///
    /// # Contract (focus-outline): the damage CONTRIBUTION of a DIRTY widget
    ///
    /// `paint_overflow` sizes what a DIRTY widget adds to the damage set, so it
    /// must cover every ink outside `bounds` that may APPEAR or DISAPPEAR this
    /// frame: the ring about to be drawn on focus gain (an "armed" reach), the
    /// ring / shadow drawn last frame that must be erased. Whether a CLEAN
    /// widget must repaint because a neighbour's damage reaches its halo is a
    /// different question, answered by [`Self::ink_overflow`] — the ink it has
    /// outside `bounds` RIGHT NOW. Invariant: `ink_overflow ⊆ paint_overflow`,
    /// per edge.
    fn paint_overflow(&self) -> Insets {
        Insets::ZERO
    }

    /// **The ink this widget has outside its `bounds` RIGHT NOW** (per edge,
    /// same frame as [`Self::paint_overflow`]) — used ONLY to decide whether a
    /// CLEAN widget can be skipped under partial repaint (`paint_subtree`'s
    /// intersection test): a clean widget whose bounds + ink do not reach the
    /// damage keeps its pixels.
    ///
    /// Distinct from [`Self::paint_overflow`], the damage CONTRIBUTION of a
    /// DIRTY widget, which must also cover ink that may appear this frame. A
    /// focusable control ARMS its focus-ring reach in `paint_overflow` so the
    /// frame that gains focus already damages the ring band, but while it is
    /// unfocused it has NO ink outside its bounds — reading the armed reach in
    /// the skip test would make every unfocused control beside changing
    /// content repaint.
    ///
    /// Default: [`Self::paint_overflow`] (a widget whose ink never changes out
    /// of bounds needs no split). Invariant `ink_overflow ⊆ paint_overflow`
    /// per edge — the runtime `debug_assert`s it where it reads both. A
    /// forwarding wrapper MUST forward this method too (a source arm pins it).
    fn ink_overflow(&self) -> Insets {
        self.paint_overflow()
    }

    /// **The reach a popup anchored to this widget clears** (no popup covers
    /// its trigger's focus ring) — read by the runtime when it
    /// anchors a popup past this widget, BEFORE the frame's paint.
    ///
    /// It must hold the ink the widget is ARMED with under THIS frame's theme:
    /// a widget whose ring reach the theme moves (increase-contrast widens the
    /// stock ring) prepares it at geometry time
    /// ([`crate::SurfacePaintState::prepare_outline`]) and answers from there
    /// ([`crate::SurfacePaintState::armed_reach`]). [`Self::paint_overflow`] is
    /// the DAMAGE union — it also holds last frame's ring and is written by the
    /// paint itself, so a popup anchored past it lands a frame (or a whole
    /// change) late.
    ///
    /// Default: [`Self::paint_overflow`] — right for a widget whose reach no
    /// theme moves. The default is a silent hazard: a NEW anchor target that
    /// forgets to provide this gets the one-frame (or one-change) lag without
    /// any error. A wrapper that forwards `paint_overflow` MUST forward this
    /// method too.
    fn anchor_reach(&self) -> Insets {
        self.paint_overflow()
    }

    /// **THE after-children paint slot** — ink that must sit ON TOP of this
    /// widget's children.
    ///
    /// The arena `paint_subtree` recursion runs [`Renderable::paint`] BEFORE it
    /// descends, so anything the body draws is covered by an opaque child
    /// fill. It calls this hook AFTER the child recursion, for every widget,
    /// in the widget's own frame (inside its transform / clip / opacity
    /// brackets; a scroll viewport's content clip + translate are already
    /// restored, so `rect`, the widget's committed bounds, is in viewport
    /// coordinates). The body must NOT also emit this ink, or it would be
    /// drawn UNDER the children. Default: nothing.
    ///
    /// Its painters:
    /// - a scroll viewport's overlay scrollbar (the macOS pattern: it floats
    ///   over the content and does not scroll with it). The viewport's body
    ///   still runs first to cache bounds and commit `viewport_size` for the
    ///   offset clamp;
    /// - a container's keyboard focus ring over its children (the Splitter's
    ///   focused seam).
    ///
    /// ONE slot with one signature for every after-children painter: there is
    /// no second door. Ink it draws outside `rect` is declared through
    /// [`Self::paint_overflow`] / [`Self::ink_overflow`] like any other.
    ///
    /// First-class declarative method (mirrors [`Self::mapping`] /
    /// `Self::style` / [`Self::children`]): the runtime READS it directly at
    /// the `paint_subtree` recursion site and wraps the call in its own
    /// `widget::paint_over_children` trace span, so the paint is attributed in
    /// the event log instead of being invisible behind a forwarded
    /// `Box<dyn Widget>` hook.
    fn paint_over_children(
        &self,
        ctx: &mut PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = (ctx, rect);
    }

    /// **Declare a body subtree for NATURAL measurement.**
    ///
    /// A structural container whose body's content height must be solved
    /// free of the container's own box returns its body's REAL arena
    /// [`WidgetId`] here. The connected solve measures that subtree as a
    /// separate `MaxContent` pass (a flex-grow leaf contributes its
    /// flex-basis, so the body resolves to its content sum) and the commit
    /// walk publishes the natural height into the owner's registered
    /// natural-body-height `Signal<f32>` (the traced
    /// `layout::commit_disclosure_natural_body_height` event), which
    /// `DisclosureGroup` and measured item hosts subscribe to.
    ///
    /// The body's committed bounds remain its structural placement. The
    /// published height can drive a disclosure animation or a measured row's
    /// axis. The default is `None` (no natural-measure body).
    ///
    /// First-class declarative method (mirrors [`Self::mapping`] /
    /// `Self::style` / [`Self::children`]): the runtime READS it during
    /// the connected solve (`ShadowTree::solve`), so reads go through the
    /// traced runtime path, not an invisible `Box<dyn Widget>` forward.
    fn natural_measure_body(&self) -> Option<WidgetId> {
        None
    }

    /// **The structural-placement hook.**
    ///
    /// A structural / overflow container (`Sidebar`, `Splitter`,
    /// `DisclosureGroup`, `Toolbar`) whose child placement is a function of
    /// the box the connected solve assigned it returns that placement here,
    /// computed by its geometry function fed the SOLVED container box
    /// (`own_solved_size`). The connected single-solve tree has no pre-solve
    /// parent size; the container's own box is known only AFTER the
    /// window-root solve, so this is a POST-SOLVE hook, called by the
    /// structural-placement pass in [`crate::shadow::ShadowTree::solve`]
    /// (alongside the scroll-content-root + natural-measure passes that
    /// already read solved geometry). The pass re-stamps the returned
    /// placements as absolutely-placed child nodes (the SAME `Absolute` +
    /// `Length` shape the reconcile's `StructuralContainer` arm produces) and
    /// re-solves the affected subtree, so the children's committed bounds
    /// reflect the just-computed placement WITHIN the same pass (no frame
    /// lag).
    ///
    /// - `own_solved_size` — the container's own box as the connected solve
    ///   assigned it: `Sidebar`'s content width clamps it, `Splitter`'s
    ///   regions split it,
    ///   `DisclosureGroup`'s body rect spans its width, `Toolbar`'s overflow
    ///   membership depends on whether the children fit it.
    /// - `solved_children` — each direct child's REAL arena [`WidgetId`] +
    ///   its own SOLVED size and node-resolved sizing, in declaration order. The
    ///   three structural families IGNORE this (their child placement is a
    ///   pure function of `own_solved_size` + their per-pass signal state);
    ///   `Toolbar` consumes it (its `decide_overflow` membership needs the
    ///   children's REAL solved widths, read from the same connected tree).
    ///
    /// The default is `None` (not a structural/overflow container — no
    /// post-solve placement to supply).
    ///
    /// This is a FIRST-CLASS declarative reader the runtime reads (mirroring
    /// [`Self::mapping`] / `Self::style` / [`Self::children`]): the
    /// structural-placement pass in [`crate::shadow::ShadowTree::solve`] calls
    /// it under a `layout::structural_placement` trace span (one span per
    /// container, carrying the container's real arena id), so the placement it
    /// drives is visible in the event log rather than hidden behind the
    /// `Box<dyn Widget>` forward.
    /// `direction` is the runtime-resolved direction for this layout.
    /// Logical leading/trailing placement must use it; physical placement may ignore it.
    /// `cascade` is the same resolved per-node style used by layout_style_resolved,
    /// supplied before any geometry preparation or paint. It may be borrowed only
    /// for this call; widgets must not cache it as an alternate live style source.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[crate::SolvedChild],
    ) -> Option<crate::StructuralPlacement> {
        // Non-structural default: no driver-independent placement to supply;
        // the reconcile's `taffy_style_contribution` contribution governs this node.
        let _ = (own_solved_size, solved_children);
        None
    }

    /// **How this container's children combine into the floor under its own
    /// box. `None` ⇒ undeclared.**
    ///
    /// **A hug structural container is floored by its content.** A
    /// [`TaffyStyleContribution::StructuralContainer`](crate::TaffyStyleContribution::StructuralContainer)
    /// places its children out of flow, so from the second solve of a topology
    /// it has no in-flow content and its `Auto` size is content-ZERO — and in
    /// a HUGGING parent that produces a fixpoint at zero, because the solve
    /// frees the container's stretch-inheriting cross axis to `Percent(1.0)` of a parent
    /// whose own extent comes from this child. The only declaration that
    /// survives that freeing is a `min_size` FLOOR, which is what this reader
    /// feeds. [`crate::ContentFloor`] carries the full account.
    ///
    /// The widget states the RULE its children follow; the RUNTIME measures
    /// them. A widget never reports a number here, so a container that echoes
    /// its own solved box cannot feed its own floor.
    ///
    /// # What this floor does and does not cover
    ///
    /// **The content floor covers a container's CHILDREN; its own chrome and
    /// its own declarations floor it separately; the three compose through
    /// `min_size`, where the larger wins.** A `TabPanel`'s tab strip is
    /// self-drawn chrome, not a child, so it keeps its own floor — without it
    /// a panel whose bodies are empty paints nothing at all. A `Sidebar`'s
    /// `resizable_width` is a DECLARATION: a rail declared 240 wide wants 240
    /// even when its content is narrower. A `DisclosureGroup`'s header band is
    /// chrome, which is what holds a COLLAPSED group at header height. None of
    /// those three is replaced by this reader, and none of them needs to be:
    /// `compose_min_floor` takes the max, so the strongest claim wins without
    /// anyone arbitrating.
    ///
    /// - [`ContentFloor::overlay`](crate::ContentFloor::overlay) — children
    ///   are layers in one box: `max` on both axes.
    /// - [`ContentFloor::sequence`](crate::ContentFloor::sequence) — children
    ///   sit end to end: `sum + gaps` along the axis, `max` across it. The
    ///   `gap` comes from the same source [`Self::structural_placement`] carves
    ///   with, never a second literal.
    /// - [`ContentFloor::Tree`](crate::ContentFloor::Tree) — the general form
    ///   both of those build: a [`FloorNode`](crate::FloorNode) tree over the
    ///   child ids, for a container whose children combine in more than one
    ///   way.
    /// - [`ContentFloor::WindowRooted`](crate::ContentFloor::WindowRooted) —
    ///   this box is the window's, not the parent's (the two scrims).
    ///
    /// The floor is stamped ONLY on an axis the container HUGS; where it FILLS,
    /// its parent hands it a box and flooring it would re-create the
    /// Support-Desk compression defect.
    ///
    /// # Why `None` exists
    ///
    /// Only so that the thousands of widgets that are NOT structural
    /// containers — and the test fixtures that roll their own — need say
    /// nothing. It is not an opt-out for a production one: the roster sweep
    /// `behav_22::behav_structural_widget_intrinsic_size` reads the source and
    /// names every `impl Widget for X` in `openapp-widgets` that constructs a
    /// `StructuralContainer` and does not override this to return `Some`, and
    /// names every wrapper that forwards `taffy_style_contribution` without
    /// forwarding this. An empty default is the house's "vacuous assertion"
    /// hazard; that arm is what closes it.
    ///
    /// **A non-structural widget must not answer `Some`.** The runtime reads
    /// this in the `C::StructuralContainer` reconcile arm and nowhere else, so
    /// a declaration anywhere else moves no pixel; the reconcile debug-asserts
    /// it rather than letting it sit there looking effective.
    fn content_floor(&self) -> Option<crate::ContentFloor> {
        // Not a structural container: nothing places children out of flow
        // here, so there is no fixpoint to break.
        None
    }

    /// The `align_items` (child CROSS-axis alignment) this widget's node
    /// applies to its IN-FLOW children in the connected solve.
    ///
    /// `None` (the default) ⇒ the reconciler leaves taffy's own default
    /// (`Stretch`) — every child fills the container's cross axis, the
    /// byte-identical HEAD behavior for every widget.
    ///
    /// This reader exists for a [`TaffyStyleContribution::StructuralContainer`](crate::TaffyStyleContribution::StructuralContainer)
    /// whose [`Self::structural_placement`] reads its children's SOLVED
    /// CROSS-axis extents. Under the default `Stretch` every child solves to
    /// the container's cross size, so its intrinsic extent is lost and the
    /// container cannot center a SHORTER child by its own height. Returning
    /// `Some(AlignItems::Center)` keeps each in-flow child at its intrinsic
    /// cross-extent in the first solve; the container's `structural_placement`
    /// then reads the true per-child heights and centers them within the band.
    ///
    /// [`crate::Widget`]-tree note: only the
    /// `TaffyStyleContribution::StructuralContainer` reconcile arm consumes
    /// this reader — it is inert for every other contribution. The sole
    /// overrider today is `Toolbar` (its band centers a plain `text(...)`
    /// label against a taller band instead of top-anchoring it, which clipped
    /// the label against the band's top edge).
    fn structural_children_align(&self) -> Option<crate::AlignItems> {
        None
    }

    // ════════════════════════════════════════════════════════════════════
    // ADR §(e) ruling = **the connected-tree REPLACEMENT HOOK** (ruling #9,
    // 2026-06-12). An external / in-tree container contributes its children
    // to the per-window connected `taffy::TaffyTree` through TWO first-class
    // seams the reconcile reads — NOT a per-frame placement Vec:
    //   1. [`Self::children`] — registers each child as a real taffy child of
    //      the container's node (keyed by the child's REAL arena
    //      [`WidgetId`], P4.15.3); the single solve then places it.
    //   2. [`Self::structural_placement`] (P4.15.14-a1) — for a container
    //      whose child placement is an IMPERATIVE function of its own SOLVED
    //      box (Sidebar / Splitter / DisclosureGroup / Toolbar / DevToolsRoot
    //      / FormDialog), the driver-independent post-solve placement hook.
    // The re-homed side-effects the old contract guarded (e.g. ScrollArea's
    // `content_size.set`) fire from the single bounds-commit walk (ADR §(f)).
    // The INVARIANT successor to the SA32 "parent pre-measured every returned
    // child" debug-assert is the tree-completeness invariant (P4.15.16: every
    // laid-out widget ↔ exactly one node). Leaf-only wrapping (BadgedWidget)
    // stays out of scope this phase (INDEX deferral D5).
    //
    // The `BadContainer` conformance fixture is updated to this ruling
    // (`lib.rs` `test_support`): it registers its child via `children()` as
    // the replacement-hook conformance shape, no longer tripping the retired
    // SA32 debug-assert.
    // ════════════════════════════════════════════════════════════════════
}

// ════════════════════════════════════════════════════════════════════════
// Phase 5.4 — blanket `Widget` impl for `Box<dyn Widget>`.
//
// # Why this exists (the heterogeneous-children ergonomic)
//
// `Container`/`Column`/`Row` accept heterogeneous children one-at-a-time via
// `.child(impl Widget)` (each call monomorphizes its own concrete type). The
// N-pane `Splitter` (`openapp-widgets`, phase5.4) instead takes ALL children
// at once as `Splitter::new(panes: Vec<impl Widget>)` — a SINGLE `impl Widget`
// type for the whole vector, which is homogeneous. A real consumer (DevTools'
// `build_core_split_view`, the first `Splitter` consumer) mounts genuinely
// heterogeneous leaves (e.g. `FrameFlameGraphPane` beside a nested
// `Splitter`), so it needs `Vec<Box<dyn Widget>>` to satisfy
// `Vec<impl Widget>`. That only works if `Box<dyn Widget>` is itself a
// `Widget` — which is what this blanket impl provides.
//
// It is purely ADDITIVE: nothing previously constructed a `Box<dyn Widget>`
// AS a `Widget` (the arena's insertion API is `Box<dyn Widget>`-typed and
// `__Registerable` boxes once), so no existing behavior changes. Most methods
// — `type_name`, the per-event and per-frame readers (`handle`, `transform`,
// `style`, `children`, `is_focusable`, `activates_on_space_enter`, …), and the
// remaining `__`-prefixed runtime hooks —
// forward to the inner `dyn Widget` via `(**self)`, so a boxed leaf is
// indistinguishable from the leaf itself to the arena, the reconciler, and the
// witnesses that read `type_name`/downcast (downcast resolves through the
// `Widget: Any` supertrait upcast — `(w as &dyn std::any::Any)
// .downcast_ref::<T>()` — so no per-trait hook is needed).
//
// IMPORTANT (hook-removal): the FIRST-CLASS insert-time / lifecycle / layout
// methods are DELIBERATELY NOT forwarded by this blanket impl (the
// arena/reconciler read them directly on the concrete inner widget after a
// single deref). The impl's rustdoc carries the full list; keep the two in
// step. A consequence specific to
// `register_children`: a `Box<dyn Widget>` receiver binds the trait's no-op
// DEFAULT, NOT the inner container's override. So an already-erased child must
// reach the arena as a SINGLE box — never double-boxed (`Box<Box<dyn Widget>>`),
// which would leave the inner box's children silently un-registered. Container
// constructors fed erased children take a boxed-input path that pushes the box
// directly (`Column::child_boxed`, `Splitter::new_boxed`) instead of
// re-wrapping it.
// ════════════════════════════════════════════════════════════════════════

impl Renderable for Box<dyn Widget> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        (**self).paint(ctx, bounds)
    }
}

/// A boxed widget is a widget, so a list of different widgets can be passed
/// where one widget type is expected (`Vec<Box<dyn Widget>>`).
///
/// The box answers the per-event and per-frame questions for the widget
/// inside it: events ([`handle`](Widget::handle), [`capture`](Widget::capture)),
/// focus and keyboard activation ([`is_focusable`](Widget::is_focusable),
/// [`wants_tab`](Widget::wants_tab),
/// [`activates_on_space_enter`](Widget::activates_on_space_enter),
/// [`activates_on_enter`](Widget::activates_on_enter)), text input, hit
/// testing, accessibility, style and children.
///
/// The hooks the runtime reads once from the widget itself, when it mounts,
/// measures and places it, are not forwarded; asked of a box, they give the
/// trait's default:
///
/// - mounting and ownership: [`mount`](Widget::mount),
///   [`register_children`](Widget::register_children),
///   [`forget_child`](Widget::forget_child),
///   [`handed_over`](Widget::handed_over);
/// - measuring and placing:
///   [`measure_context`](Widget::measure_context),
///   [`intrinsic_size`](Widget::intrinsic_size),
///   [`natural_measure_body`](Widget::natural_measure_body),
///   [`content_floor`](Widget::content_floor),
///   [`taffy_style_contribution`](Widget::taffy_style_contribution),
///   [`layout_style`](Widget::layout_style),
///   [`layout_style_resolved`](Widget::layout_style_resolved),
///   [`layout_boundary`](Widget::layout_boundary),
///   [`structural_placement`](Widget::structural_placement),
///   [`structural_children_align`](Widget::structural_children_align);
/// - painting order: [`paint_elevation`](Widget::paint_elevation),
///   [`paint_over_children`](Widget::paint_over_children);
/// - find: [`as_findable`](Widget::as_findable),
///   [`find_focus_target`](Widget::find_focus_target),
///   [`find_participation`](Widget::find_participation).
///
/// Two rules follow for a custom widget. Hand an already boxed child to a
/// container as it is, never inside a second box: the runtime opens one box,
/// and the inner one would answer these hooks with the defaults. And a wrapper
/// that keeps its child as a `Box<dyn Widget>` and forwards one of these hooks
/// asks the widget, not the box: `(**child).layout_style()`.
impl Widget for Box<dyn Widget> {
    fn accessibility_actions(&self, target: crate::AxActionTarget) -> crate::AxActionTable<'_> {
        (**self).accessibility_actions(target)
    }
    // `handle` / `cursor_icon` / `is_focusable` are the former `Interactive`
    // methods, now DEFAULTED on `Widget` (CARD F1). They are per-event
    // readers, so a boxed widget must forward them to the inner box — a bare
    // default would swallow the concrete widget's real event handling.
    fn reveal_child_rect(
        &self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        (**self).reveal_child_rect(rect)
    }
    fn capture(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        (**self).capture(ctx, event)
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        (**self).handle(ctx, event)
    }
    fn cancel_pointer_gesture(&self) {
        (**self).cancel_pointer_gesture();
    }
    fn pointer_gesture_cursor(&self) -> Option<CursorIcon> {
        (**self).pointer_gesture_cursor()
    }
    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        (**self).cursor_icon(local_pos)
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        (**self).style_properties()
    }
    // Card `w3-05`: an un-forwarded default would make every boxed widget's
    // `.disabled(..)` invisible to the runtime producer.
    fn disabled_source(&self) -> Option<crate::MaybeSignal<bool>> {
        (**self).disabled_source()
    }
    // Card `w3-03`: an un-forwarded default would drop a boxed widget's state
    // rung opacity (its disabled dim included) from the runtime's layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: crate::PseudoStateRead,
    ) -> Option<f32> {
        (**self).state_opacity(theme, state)
    }

    fn geometry(&self) -> Option<crate::GeometryMount> {
        (**self).geometry()
    }
    fn geometry_uses_visible_rect(&self) -> bool {
        (**self).geometry_uses_visible_rect()
    }
    fn prepare_geometry(
        &self,
        ctx: &crate::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        (**self).prepare_geometry(ctx, bounds);
    }
    fn owns_content_damage(&self) -> bool {
        (**self).owns_content_damage()
    }
    fn content_direction(&self) -> Option<openapp_geo::LayoutDirection> {
        (**self).content_direction()
    }
    fn is_focusable(&self) -> bool {
        (**self).is_focusable()
    }
    fn roving_tab_stop(
        &self,
        arena: &WidgetArena,
        focused: Option<WidgetId>,
        members: &mut Vec<WidgetId>,
    ) -> Option<usize> {
        (**self).roving_tab_stop(arena, focused, members)
    }
    // `wants_tab` is a per-event reader (the Tab opt-in): an UNFORWARDED
    // defaulted method on this blanket impl would bind the trait `false`
    // default for any caller holding the boxed widget, silently swallowing a
    // concrete widget's Tab claim (the a11y-default-names swallow class). The
    // runtime reads it via `Runtime::focused_wants_tab` off the arena-stored
    // `Box<dyn Widget>`, so it MUST forward to the inner box.
    fn wants_tab(&self) -> bool {
        (**self).wants_tab()
    }
    // Card IG — the IME editability gate is a per-event reader the runtime reads
    // off the arena-stored widget. An UNFORWARDED default here would bind the
    // restrictive `false` (default-DENY) for any caller holding the boxed
    // widget, wrongly treating a boxed editable field as NON-edit-accepting —
    // silently disabling the OS IME over a real text editor (the a11y-swallow
    // class). Forward it to the inner box.

    fn accepts_text_input(&self) -> bool {
        (**self).accepts_text_input()
    }
    // The secure-input gate is a per-focus reader the runtime reads off the
    // arena-stored widget (`Runtime::focused_is_secure_text_input` +
    // `focused_is_ime_model_target`). An UNFORWARDED default here would bind the
    // permissive `false` for any caller holding the boxed widget — silently
    // re-enabling the OS IME over a boxed secure field (the a11y-swallow class).
    // Forward it to the inner box.
    fn secure_text_input(&self) -> bool {
        (**self).secure_text_input()
    }
    // The keyboard-activation answers are per-event readers: an unforwarded
    // default would answer `false` for a boxed button, so a wrapper that asks
    // its boxed child would report a control Space and Enter never press.
    fn activates_on_space_enter(&self) -> bool {
        (**self).activates_on_space_enter()
    }
    fn activates_on_enter(&self) -> bool {
        (**self).activates_on_enter()
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        (**self).children(out)
    }

    // `hit_test_skip` is a per-hit-test reader (the pointer-transparency
    // opt-out): an UNFORWARDED defaulted method on this blanket impl would bind
    // the trait `false` default for any caller holding the boxed widget,
    // silently making a closed modal an opaque hit target again. `hit_test`
    // reads it off the arena-stored `&dyn Widget`, so it MUST forward.

    // api-h3 lane W: the menu-bar trio, the theme-scope trio and the
    // context-menu binding are framework probes on the sealed
    // `WidgetInternals` now; a `Box<dyn Widget>` forwards every probe to the
    // boxed widget (`widget_internals.rs`). The one-box erasure
    // (`into_boxed_widget`, API W2) is a provided `Widget` method again; this
    // impl overrides it to return `self` (below, after `wants_continuous_repaint`).
    // `as_modal_control` is a per-frame reader (the modal mount/unmount
    // reconcile): an UNFORWARDED defaulted method on this blanket impl would
    // bind the trait `None` default for any caller holding the boxed widget,
    // silently making every boxed dialog a non-modal (no Esc / outside-click /
    // focus-trap — the a11y-swallow class). `reconcile_modal_dialogs` reads it
    // off the arena-stored `&dyn Widget`, so it MUST forward.
    fn as_modal_control(&self) -> Option<ModalControl> {
        (**self).as_modal_control()
    }
    // `as_grid_edit_control` is a per-frame reader (the grid in-cell editor
    // mount/unmount reconcile): an UNFORWARDED defaulted method on this blanket
    // impl would bind the trait `None` default for any caller holding the boxed
    // host, silently making a boxed grid host non-editable (no editor mount /
    // focus trap). `reconcile_grid_editors` reads it off the arena-stored
    // `&dyn Widget`, so it MUST forward — same discipline as `as_modal_control`.
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        (**self).as_grid_edit_control()
    }
    // `sticky_edge` IS forwarded (unlike the insert-time lifecycle methods
    // below): it is a per-frame paint/hit-test/damage reader, and a boxed
    // widget that declares stickiness must not silently lose it to the
    // trait default.

    fn accessibility(&self) -> Option<AccessibilityNode> {
        (**self).accessibility()
    }
    fn accessibility_snapshot(&self) -> Option<crate::WidgetAccessibilitySnapshot> {
        (**self).accessibility_snapshot()
    }
    fn accessibility_text(&self) -> Option<openapp_a11y::AxTextContent> {
        (**self).accessibility_text()
    }
    fn accessibility_text_headings(
        &self,
        content: &openapp_a11y::AxTextContent,
    ) -> Vec<openapp_a11y::AxTextHeading> {
        (**self).accessibility_text_headings(content)
    }
    fn accessibility_text_surfaces(&self) -> Option<openapp_a11y::AxTextSurfaces> {
        (**self).accessibility_text_surfaces()
    }
    fn accessibility_name_suffix(&self) -> Option<String> {
        (**self).accessibility_name_suffix()
    }

    fn ax_decl(&self) -> crate::AxDecl {
        (**self).ax_decl()
    }
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        (**self).accessibility_items()
    }
    fn accessibility_grids(&self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        (**self).accessibility_grids()
    }

    fn mapping(&self) -> crate::Mapping {
        (**self).mapping()
    }
    // focus-outline — both overflow readers forward: an unforwarded default
    // on this blanket impl would bind `Insets::ZERO` / the paint_overflow
    // default for a double-boxed widget (the silent-failure class).
    fn paint_overflow(&self) -> Insets {
        (**self).paint_overflow()
    }
    fn ink_overflow(&self) -> Insets {
        (**self).ink_overflow()
    }
    fn anchor_reach(&self) -> Insets {
        (**self).anchor_reach()
    }

    fn type_name(&self) -> &'static str {
        // Forward to the inner leaf so witnesses that read `type_name` (and
        // the spacer/type-name layout sniffs) see the concrete type, NOT
        // `Box<dyn Widget>`.
        (**self).type_name()
    }
    fn wants_continuous_repaint(&self) -> bool {
        (**self).wants_continuous_repaint()
    }
    // `into_boxed_widget` is OVERRIDDEN here to return `self` with NO re-wrap
    // (API W2 restores the pre-lane-W pair). The default boxes a concrete `W`
    // once; when a build closure is already typed `-> Box<dyn Widget>`, that
    // default would mint a `Box<Box<dyn Widget>>` whose inner box's
    // first-class `register_children` (NOT forwarded by this blanket impl)
    // binds the no-op DEFAULT, silently un-registering a wrapped container's
    // children. Returning `self` keeps the REAL widget as the arena slot.
    fn into_boxed_widget(self) -> Box<dyn Widget> {
        self
    }
    // `register_children` is a FIRST-CLASS declarative insert-time method
    // (hook-removal): the runtime reads it directly in
    // `WidgetArena::insert_dyn` under the `widget::register_children` trace
    // span, on the CONCRETE inner widget (the driver derefs the owned
    // `Box<dyn Widget>` to a `&mut dyn Widget` first), so it is NOT
    // forwarded through this blanket impl — a bare forward would re-bind the
    // trait's no-op default and silently un-register children. Mirrors
    // `register_text_model`.
    // `forget_child` is a FIRST-CLASS removal-lifecycle method
    // (hook-removal): the arena reads it directly on the CONCRETE parent
    // widget stored in its slotmap (a `&mut Box<dyn Widget>` auto-derefs
    // to the inner `dyn Widget`), under the `widget::forget_child` trace
    // span in `WidgetArena::remove`. It is intentionally NOT forwarded
    // through this blanket impl so its read stays visible to the
    // openapp-trace event log — mirrors `measure_context` /
    // `register_text_model`.
    // `measure_context` is a FIRST-CLASS declarative method (hook-removal):
    // the connected-tree reconciler reads it directly in
    // `ShadowTree::reconcile` on the CONCRETE inner widget handed back by
    // `WidgetArena::get` (a `&dyn Widget` to the real widget, never a
    // `Box<dyn Widget>`), under the `layout::measure_context` trace span. It
    // is intentionally NOT forwarded through this blanket impl so its read
    // stays visible to the openapp-trace event log — mirrors
    // `taffy_style_contribution` / `natural_measure_body`.
    // `intrinsic_size` (the intrinsic-SSOT hook) follows `measure_context`'s
    // posture exactly — NOT forwarded. It is only ever consumed by the
    // default `measure_context` body, whose reads happen on the concrete
    // inner widget; on this blanket impl both bind their defaults
    // (`None` → `None`), byte-identical to the pre-SSOT default.
    // `layout_style` is a FIRST-CLASS declarative reader (hook-removal):
    // the connected-tree reconciler reads it directly in
    // `ShadowTree::reconcile` on the CONCRETE inner widget handed back by
    // `WidgetArena::get` (a `&dyn Widget` to the real widget, never a
    // `Box<dyn Widget>`), alongside `taffy_style_contribution`. It is
    // intentionally NOT forwarded through this blanket impl so a boxed
    // container's margin/min-max contribution is read off the concrete
    // inner widget — mirrors `measure_context` / `taffy_style_contribution`.
    // `structural_children_align` is a FIRST-CLASS declarative reader with the
    // SAME posture: the reconciler reads it in `ShadowTree::reconcile` on the
    // CONCRETE inner widget handed back by `WidgetArena::get` (alongside
    // `layout_style`), so it is NOT forwarded here — a boxed `Toolbar`'s
    // centered-band opt-in is read off the concrete inner widget.
    // `register_text_model` is a FIRST-CLASS declarative insert-time
    // method (hook-removal): the runtime reads it directly in
    // `WidgetArena::insert_dyn` under the `widget::register_text_model`
    // trace span, so it is NOT forwarded through this blanket impl.
    // `widget_id_sink` is a FIRST-CLASS declarative insert-time accessor
    // (hook-removal): the runtime reads it directly in
    // `WidgetArena::insert_dyn` under the `widget::bind_widget_id` trace
    // span and writes the canonical id into the returned cell, so it is NOT
    // forwarded through this blanket impl (mirrors `register_text_model` /
    // `as_findable`).
    // `mount` is a FIRST-CLASS
    // insert-time registration methods (hook-removal pass): the runtime
    // reads each directly in `WidgetArena::insert_dyn` under the
    // `widget::mount`
    // trace spans, on the CONCRETE inner widget handed back by
    // `WidgetArena::get` (a `&dyn Widget` to the real widget, never a
    // `Box<dyn Widget>`). They are intentionally NOT forwarded through
    // this blanket impl so their reads stay visible to the openapp-trace
    // event log — mirrors `register_text_model`.
    // `as_rebuildable` is a `WidgetInternals` probe (api-h3 lane W); the
    // Step-5 rebuild drain reads it on the detached `Box<dyn Widget>`, which
    // forwards it to the boxed node.

    fn commit_layout_side_effect(
        &self,
        committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        (**self).commit_layout_side_effect(committed_rect)
    }
}

/// Internal contract: typed insertion into a [`WidgetArena`].
///
/// Captures the "register a widget value `self` into `arena` and yield
/// its [`WidgetId`]" operation. The blanket impl for any
/// [`Widget`] + `'static` boxes `self` and calls
/// [`WidgetArena::insert_dyn`]; the arena's `insert_dyn` runs the
/// recursive [`Widget::register_children`] migration BEFORE storing
/// `self`, so by the time `__register_into` returns, every descendant of
/// `self` (and `self` itself) lives in the arena.
///
/// # Why `pub`?
///
/// Cross-crate `impl Trait for ...` requires the trait to be `pub`-
/// visible to the implementing crate. `openapp-widgets`'
/// `Container::child<W: Widget>(self, child: W)` builder needs to
/// invoke `__register_into` on the child value when an arena context
/// becomes available. `openapp-widget`'s `pub trait` is the canonical
/// seam.
///
/// # Why `#[doc(hidden)]` + `__` prefix?
///
/// The trait is conceptually internal: it is a sealed contract between
/// the `WidgetArena` insertion path and the framework's widget builders.
/// Hiding it from rustdoc keeps the user-facing surface clean; the
/// `__`-prefix discourages
/// accidental user impls. A `compile_fail` doctest in the integration
/// test suite exercises the discipline (user crates cannot meaningfully
/// implement `__Registerable` without referencing the
/// `#[doc(hidden)]`-marked trait).
///
/// # Usage
///
/// User code does NOT call `__register_into` directly. The intended
/// path is `WidgetArena::insert_dyn(Box::new(widget))` which, via the
/// blanket impl below, drives the same migration sequence. Builders
/// (`Container::child`, `Column::child`, `Row::child`) hold their
/// children as inline-boxed values until the parent itself is inserted;
/// at that point the runtime's `register_children` hook drains the
/// buffer and the arena ends up populated correctly.
///
/// # Discipline
///
/// The trait is `#[doc(hidden)]` AND not re-exported from the
/// `openapp::prelude` umbrella. User code that tries
/// to participate in the `__Registerable` protocol from outside the
/// canonical entry point (`WidgetArena::insert_dyn`) breaks against
/// the blanket impl below. The `compile_fail` doctest demonstrates
/// the discipline: a user crate that defines its own type and tries
/// to provide a custom `__Registerable` impl conflicts with the
/// blanket `impl<W: Widget + 'static> __Registerable for W` because
/// the user type either DOES implement `Widget` (hits the blanket and
/// triggers a "conflicting implementations" diagnostic) or DOES NOT
/// implement `Widget` (then the user impl fails because
/// `__register_into` returns a `WidgetId` that requires a
/// `WidgetArena::insert_*` call — which only accepts `dyn Widget`).
/// Either way, the canonical entry point is `WidgetArena::insert_dyn`.
///
/// ```compile_fail
/// use openapp_widget::{__Registerable, WidgetArena, WidgetId};
///
/// struct MyType;
///
/// // User crates cannot meaningfully provide a custom
/// // `__Registerable` impl: the trait has a blanket impl for any
/// // `W: Widget + 'static`, and `WidgetArena` only stores
/// // `dyn Widget` boxes — there is no way to insert a non-Widget
/// // type. This impl is rejected as "conflicting implementations"
/// // when `MyType` is also a `Widget` (the blanket); when it is
/// // not, the body cannot construct a `WidgetId` because the
/// // arena's insertion API is `dyn Widget`-typed.
/// impl __Registerable for MyType {
///     fn __register_into(self, arena: &mut WidgetArena) -> WidgetId {
///         // Cannot construct a `WidgetId` for a non-`Widget` type
///         // — `WidgetArena::insert_dyn` requires `Box<dyn Widget>`.
///         arena.insert_dyn(Box::new(self)).0
///     }
/// }
/// ```
#[doc(hidden)]
pub trait __Registerable {
    /// Insert `self` into `arena` and return the resulting [`WidgetId`].
    ///
    /// Recursively migrates `self`'s inline-boxed children (if any)
    /// into the arena BEFORE storing `self`, so the final layout has
    /// every descendant addressable by id.
    fn __register_into(self, arena: &mut WidgetArena) -> WidgetId;
}

impl<W> __Registerable for W
where
    W: Widget + 'static,
{
    fn __register_into(self, arena: &mut WidgetArena) -> WidgetId {
        // Box and route through the canonical erased-insertion path.
        // `WidgetArena::insert_dyn` is the place that triggers
        // `register_children` on the parent; the recursion is
        // structural — every inline-boxed descendant flows through the
        // same hook.
        let (id, _handle) = arena.insert_dyn(Box::new(self));
        id
    }
}

#[cfg(test)]
mod as_any_upcast_tests {
    use super::*;

    // A tiny concrete `Widget` with no special upcast plumbing. The
    // `Widget: std::any::Any` supertrait is the ONLY thing that makes the
    // `&dyn Widget -> &dyn Any` upcast (and the resulting downcast) work.
    struct UpcastLeaf;

    impl Renderable for UpcastLeaf {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for UpcastLeaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    // A DIFFERENT concrete `Widget` used to prove the downcast is type-checked
    // (a wrong-type downcast returns `None`).
    struct OtherLeaf;

    impl Renderable for OtherLeaf {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for OtherLeaf {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }

    /// The old per-trait Any-conversion hook is GONE. This proves the Rust
    /// 1.86 language upcast (`&dyn Widget` -> `&dyn ::std::any::Any`, enabled
    /// by the `Widget: Any` supertrait) fully replaces it: a `&dyn Widget`
    /// upcasts to `&dyn Any` and downcasts back to the concrete leaf, while a
    /// wrong-type downcast yields `None`.
    #[test]
    fn dyn_widget_upcasts_to_any_without_hook() {
        let boxed: Box<dyn Widget> = Box::new(UpcastLeaf);
        let w: &dyn Widget = &*boxed;

        // The upcast that used to require an explicit trait hook.
        let any: &dyn ::std::any::Any = w as &dyn ::std::any::Any;

        // Correct concrete type resolves.
        assert!(
            any.downcast_ref::<UpcastLeaf>().is_some(),
            "&dyn Widget should upcast+downcast to its concrete UpcastLeaf"
        );

        // Wrong concrete type does NOT resolve.
        assert!(
            any.downcast_ref::<OtherLeaf>().is_none(),
            "downcast to a wrong type must be None"
        );
    }
}
