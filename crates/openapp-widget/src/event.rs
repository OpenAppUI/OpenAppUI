//! [`EventCtx`], [`ClickEvent`] and [`KeyEvent`] — the widget-level event
//! vocabulary.
//!
//! [`EventCtx`] is the context handed to [`crate::Widget::handle`] during
//! event dispatch. A widget stays `&self`; what it changes flows through the
//! context: signal writes, focus requests ([`EventCtx::request_focus`],
//! [`EventCtx::release_focus`]), pointer-gesture holds, damage and
//! interceptors. The runtime applies the queued requests when the dispatch
//! completes; a focus request is last-write-wins within one dispatch.
//!
//! [`ClickEvent`] and [`KeyEvent`] are the payloads of widget-derived events
//! (a click a widget recognised, a key that reached a container), delivered
//! through [`openapp_signals::Event`]s such as `Button::clicked`,
//! `Container::clicked` and `Container::key_pressed`. Raw platform events are
//! [`openapp_platform::UiEvent`].

use openapp_geo::{CursorIcon, Point, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::SignalScope;

use crate::handle::WidgetHandle;
use crate::interception::{EventFilter, InterceptionStack, InterceptorHandle};

/// The one runtime hold on an accepted pointer gesture. Runtime owns
/// its lifetime and is the only caller of `Widget::cancel_pointer_gesture`.
/// `icon` is the optional held cursor: `None` keeps hover cursor resolution
/// mid-drag; `Some` pins the intrinsic icon (the owner's explicit cursor
/// declaration still takes precedence).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GestureHold {
    pub(crate) owner: WidgetId,
    pub(crate) button: MouseButton,
    pub(crate) icon: Option<CursorIcon>,
}

/// Keyboard focus policy after an editor submits its value.
///
/// Read by the editor at the submission keystroke (see [`SubmitKey`] for WHICH
/// keystroke that is) and applied through the runtime's dispatch-effects
/// completion, so a `To` target is validated against the live arena and an
/// unknown or removed target leaves the current focus in place. Every text
/// tier accepts it as a constant or a live signal:
///
/// ```rust,ignore
/// use openapp::{text_field, SubmitFocus};
/// // A search box that hands focus to the results list once submitted.
/// let field = text_field(model).submit_focus(SubmitFocus::To(results_id));
/// // Reactive: flip the policy at runtime.
/// let field = text_field(model).submit_focus(policy_signal);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SubmitFocus {
    /// Preserve the current focus (the default).
    #[default]
    Keep,
    /// Release keyboard focus.
    Release,
    /// Request focus for a mounted widget, using normal runtime validation.
    To(WidgetId),
    /// Complete an accepted submission, close its topmost owning popup through
    /// normal teardown, then focus this live target. Inline controls just hand
    /// focus off. Invalid targets, unfinished submission and enclosing modal
    /// traps never gain an escape route. Opt in only after value validation.
    CompleteTo(WidgetId),
}

/// Which keystroke SUBMITS an editor's value (owner ruling 2026-09-13).
///
/// The default is [`SubmitKey::ShiftEnter`] for every text tier: a plain Enter
/// inserts a newline in a multi-line area and is not the single-line field's
/// business (it is left for an enclosing default action). The opt-in
/// [`SubmitKey::Enter`] restores Enter-to-submit — a login field, a chat
/// composer, a number box — and in a multi-line area moves the newline to
/// Shift+Enter. Read by the editor at the keystroke through
/// [`openapp_signals::MaybeSignal`], so an app may flip it live.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SubmitKey {
    /// Shift+Enter submits. Plain Enter: newline in an area, ignored by a field.
    #[default]
    ShiftEnter,
    /// Plain Enter submits. Shift+Enter: newline in an area, submits in a field.
    Enter,
    /// Plain and Shift+Enter both submit. Areas may opt into Alt+Enter newline.
    AnyEnter,
}

impl SubmitKey {
    /// Whether an Enter keystroke (`shift` held or not) SUBMITS a single-line
    /// field: Shift+Enter always does; a plain Enter only under the
    /// [`Self::Enter`] opt-in (otherwise it is not the field's business, and
    /// an enclosing default action may take it).
    pub fn submits_field(self, shift: bool) -> bool {
        match self {
            Self::ShiftEnter => shift,
            Self::Enter | Self::AnyEnter => true,
        }
    }

    /// Whether an Enter keystroke (`shift` held or not) SUBMITS a multi-line
    /// area; when it does not, the keystroke inserts a newline. Default:
    /// Shift+Enter submits and Enter breaks the line; under the
    /// [`Self::Enter`] opt-in the two swap.
    pub fn submits_area(self, shift: bool) -> bool {
        match self {
            Self::ShiftEnter => shift,
            Self::Enter => !shift,
            Self::AnyEnter => true,
        }
    }
}

/// Runtime's T5 decision, captured before interceptors can change live focus.
#[derive(Clone, Copy)]
pub(crate) struct KeyboardActivation {
    pub target: WidgetId,
    pub window: openapp_platform::WindowId,
}

/// Outputs of one handler walk, consumed once by runtime completion.
/// Widget code records these through EventCtx; direct-drive harnesses can inspect
/// the same complete output surface instead of silently dropping capabilities.
#[derive(Default)]
pub struct DispatchEffects {
    /// Last explicit focus request; it wins over release and implicit navigation.
    pub focus_request: Option<WidgetId>,
    /// Release focus when no explicit focus request was made.
    pub focus_release: bool,
    /// A successfully submitted control and its desired post-popup recipient.
    /// Runtime validates ownership, destination and remaining focus scopes.
    pub popup_completion: Option<(WidgetId, WidgetId)>,
    /// Repaint the resolved focused caret.
    pub caret_damage: bool,
    /// Repaint the resolved focused selection, including its previously painted area.
    pub selection_damage: bool,
    /// Terminal request scoped to the dispatch recipient, never an arbitrary target.
    pub(crate) pointer_gesture_cancel: Option<WidgetId>,
    /// Ordered content regions, each local to the widget that raised it
    /// (`None`: raised outside any widget's handler — a direct-drive context —
    /// and resolved against the focused widget).
    pub content_damage: Vec<(
        Option<WidgetId>,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )>,
    pub(crate) popup_actions: Vec<crate::runtime::PopupAction>,
    /// Applied only after interception declined; None does not clear an older key latch.
    pub(crate) keyboard_activation_target: Option<WidgetId>,
}

/// Context handed to [`crate::Widget::handle`] during event dispatch.
///
/// Holds framework-level handles the widget may mutate (signal scope for
/// reads/writes, dispatch effects, interception stack). The widget itself
/// stays `&self` — state changes happen through signal writes.
///
/// `#[non_exhaustive]`-equivalent: users only call methods, never
/// construct or pattern-match on the struct directly. The internal
/// constructor [`EventCtx::new`] is `#[doc(hidden)] pub fn` so only the
/// runtime (and integration tests) can produce `EventCtx` values.
pub struct EventCtx<'a> {
    pub(crate) roving_members: Vec<WidgetId>,
    pub(crate) dispatch_target: Option<WidgetId>,
    pub(crate) bubbled_from: Option<WidgetId>,
    pub(crate) keyboard_activation: Option<KeyboardActivation>,
    /// The same window-owned base direction supplied to layout and paint.
    pub(crate) direction: openapp_geo::LayoutDirection,
    /// The focus manager's cause snapshot, set only on its `FocusGained`
    /// delivery. The public arrival and internal reveal reads share this record.
    pub(crate) focus_cause: Option<crate::focus::FocusCause>,
    /// The active signal scope. Reads/writes from inside `handle` route
    /// through this.
    pub(crate) signals: &'a SignalScope,
    /// Per-window event interception stack, consulted before the three-phase
    /// walk. Users only touch the stack through
    /// [`Self::push_interceptor`] / [`Self::pop_interceptor`].
    pub(crate) interception: &'a mut InterceptionStack,
    /// Complete outputs of this dispatch; no optional capability channels.
    pub(crate) effects: &'a mut DispatchEffects,
    /// **Ghost-click gate — the release-inside-bounds half of the click
    /// contract (pointer-capture regression fix).**
    ///
    /// `true` for exactly one event: the terminating primary-button
    /// [`openapp_platform::UiEvent::MouseUp`] of an in-flight pointer-capture
    /// press cycle whose release point landed OUTSIDE the captured (press)
    /// target's bounds — i.e. a press→drag-out→release-outside sequence.
    ///
    /// Pointer capture in event dispatch KEEPS delivering
    /// that terminating `MouseUp` to the captured target so a *drag consumer*
    /// (scrollbar thumb, slider) can finalize a drag whose release lands off
    /// its handle. But the CLICK — the press→release "activation" semantic —
    /// is a separate concern: per the [`ClickEvent`] contract it fires only
    /// when the release lands INSIDE the target's bounds. A click-firing
    /// widget (`Button` / `ToggleButton` / `Checkbox` / `Switch` /
    /// `Container`) reads this flag via [`Self::press_released_outside`] and
    /// CANCELS its activation when it is `true`; a drag consumer ignores the
    /// flag and finalizes on the same delivery. This restores the standard
    /// button/hit-test "slid off before releasing → cancel" behavior that the
    /// fresh-hit-test dispatch enforced implicitly before pointer capture.
    ///
    /// A plain `bool` (not the `Option<&mut>` output-flag shape of the two
    /// damage fields): it is a read-only INPUT computed by the runtime BEFORE
    /// dispatch. `false` for every non-production / non-capture path — the
    /// [`Self::new`] constructor and every event that is not a
    /// released-outside captured `MouseUp` — so the gate is inert unless a
    /// genuine drag-out is in flight.
    pub(crate) press_released_outside: bool,
    /// The recipient is disabled, by itself or by an ancestor.
    pub(crate) recipient_disabled: bool,
    /// **Scroll-gesture LATCH delivery flag (macOS semantics).**
    ///
    /// `true` only while the runtime is delivering a mid-gesture
    /// `UiEvent::Scroll` DIRECTLY to the widget the gesture is latched to
    /// (see `Runtime::scroll_latch`): the event is addressed to the
    /// recipient by identity, not by cursor position, because macOS keeps a
    /// scroll gesture on the view it began over even when the pointer
    /// drifts. A viewport's spatial hit gate (e.g. `ScrollArea`'s
    /// `last_bounds.contains(pos)` bail) must be SKIPPED on such a
    /// delivery, or a latched gesture dies the moment the cursor leaves the
    /// viewport. Read via [`Self::scroll_latched_delivery`].
    ///
    /// A plain read-only INPUT like [`Self::press_released_outside`]:
    /// `false` for every other dispatch and for the direct-drive
    /// constructors, so the gate-skip is inert unless a latched gesture is
    /// genuinely in flight.
    pub(crate) scroll_latched_delivery: bool,
    /// **Menu-bar tracking session — hover-slide arming (GAPS G64).**
    ///
    /// `true` for exactly one dispatch: a `MouseMove` the runtime resolved to a
    /// SIBLING [`crate::WidgetInternals::is_menu_bar_trigger`] trigger while another
    /// trigger's menu is open (see the runtime's main pointer dispatch). A
    /// closed `MenuButton`'s `MouseMove` arm reads this via
    /// [`Self::menu_bar_slide_armed`] and, when set, opens itself — sliding the
    /// open menu to the hovered sibling (the NSMenu bar convention). The verdict
    /// is computed by the runtime (the sole owner of the popup stack + arena
    /// `parent_of`), so the widget needs no cross-widget knowledge.
    ///
    /// A plain read-only INPUT like [`Self::press_released_outside`] /
    /// [`Self::scroll_latched_delivery`]: `false` for every other dispatch and
    /// for the direct-drive constructors, so the slide is inert unless a
    /// genuine menu-bar session is open and the pointer is over a sibling
    /// trigger.
    pub(crate) menu_bar_slide_armed: bool,
    /// **G12 event-space re-contract — the window→recipient-local delta the
    /// dispatcher installed for THIS `handle` invocation.**
    ///
    /// The spatial `pos` a widget receives in [`crate::Widget::handle`] is now
    /// in the RECIPIENT's committed-bounds coordinate space (see
    /// `DESIGN_EVENT_SPACE.md`): `dispatch::invoke_handle` rewrote it as
    /// `pos' = pos + off − pin_y` for the recipient's accumulated enclosing
    /// scroll offset `off` and sticky pin `pin_y`. This field carries that
    /// delta `(off.x, off.y − pin_y)` so a handler can invert the mapping via
    /// [`Self::to_window`] when it needs to mint a WINDOW-space artifact from
    /// the delivered pos (e.g. a `PopupAnchor::AtPoint` context menu).
    ///
    /// `(0, 0)` for a widget with no scroll-viewport ancestor (the delivered
    /// pos is byte-identical to window space) and for every non-spatial
    /// dispatch — so [`Self::to_window`] is the identity in the overwhelmingly
    /// common case. The dispatcher sets it per invocation and restores the
    /// prior value after each `handle` call; the [`Self::new`]
    /// constructor and the direct-drive test path default it to `(0, 0)`.
    ///
    /// Ignored whenever [`Self::recipient_window_map`] is `Some` — a
    /// recipient under a TRANSFORMED ancestor needs a full affine, which the
    /// translation-only delta cannot carry.
    pub(crate) recipient_window_delta: Point,
    /// **Transform-tree companion to [`Self::recipient_window_delta`] — the
    /// full FORWARD affine `W` back to window space.**
    ///
    /// `Some(W)` only when the recipient has a transformed ancestor
    /// (`hit_test::has_transformed_ancestor`): the dispatcher delivered
    /// `pos' = W⁻¹ · pos_window` where `W = M · Tr(0, pin_y)` and `M` is the
    /// tree-order ancestor product from
    /// `hit_test::accumulated_paint_transform_for` (each ancestor's
    /// `E = Tr(o)·T·Tr(−o)` interleaved with its scroll `Tr(−off)` — the SAME
    /// map hit-test descends and paint/damage compose, so delivery stays in
    /// lockstep by construction). [`Self::to_window`] then applies `W`
    /// directly.
    ///
    /// `None` on every transform-free chain — the additive delta above stays
    /// the byte-identical hot path (no matrix walk, no invert).
    pub(crate) recipient_window_map: Option<openapp_geo::Affine>,
    /// The actual handler recipient, set around each ordinary dispatch call.
    /// Context presentation inherits its computed style and scope through
    /// `overlay_origin`; menu session takeover uses the same recipient identity.
    /// Directional popup anchoring belongs to the mounted PopupWhen host parent.
    pub(crate) recipient_id: Option<WidgetId>,
    /// The window the event is dispatched in (`None` for a hand-built
    /// context): [`Self::window_handle`].
    pub(crate) window: Option<openapp_platform::WindowId>,
    pub(crate) recipient_start_button: Option<MouseButton>,
    pub(crate) pending_hold: Option<GestureHold>,
    pub(crate) accepted_hold: Option<GestureHold>,
}

impl<'a> EventCtx<'a> {
    /// The recipient whose handle is running, distinct from the event's target.
    /// Direct-drive contexts have no mounted recipient and return None.
    pub fn widget_id(&self) -> Option<WidgetId> {
        self.recipient_id
    }

    /// The runtime-supplied direction for this recipient's window, matching
    /// its layout and paint contexts. Direct-drive contexts default to LTR.
    pub fn direction(&self) -> openapp_geo::LayoutDirection {
        self.direction
    }

    /// Constructor used by the runtime.
    ///
    /// Hidden from rustdoc — user code never instantiates `EventCtx`;
    /// widgets receive it through [`crate::Widget::handle`]. Marked
    /// `pub` so the dispatch and runtime code (in `openapp-widget` itself,
    /// plus its own integration tests) can
    /// construct values; the rustdoc-hidden gate signals "internal".
    #[doc(hidden)]
    pub fn new(
        signals: &'a SignalScope,
        interception: &'a mut InterceptionStack,
        effects: &'a mut DispatchEffects,
    ) -> Self {
        Self {
            roving_members: Vec::new(),
            dispatch_target: None,
            bubbled_from: None,
            keyboard_activation: None,
            signals,
            interception,
            effects,
            direction: openapp_geo::LayoutDirection::Ltr,
            focus_cause: None,
            // Ghost-click gate: the direct-drive path never carries a
            // pointer-capture drag-out signal, so a `MouseUp` fed here always
            // reads as a normal (release-inside) click — no suppression.
            press_released_outside: false,
            recipient_disabled: false,
            // Latch flag: only the runtime's latched-gesture delivery arm
            // sets this; every other constructor path is a normal spatial
            // dispatch.
            scroll_latched_delivery: false,
            // Menu-bar tracking (G64): no hover-slide arm by default; the
            // runtime sets it only on a `MouseMove` resolved to a sibling
            // menu-bar trigger while a session is open.
            menu_bar_slide_armed: false,
            // G12: direct-drive callers do not route through the dispatcher's
            // per-recipient translation, so the delivered pos is whatever the
            // caller passed (window-space by construction) and the escape-hatch
            // `to_window` is the identity.
            recipient_window_delta: Point::new(0.0, 0.0),
            // ... and no transformed ancestor either — additive identity.
            recipient_window_map: None,
            // Auto-anchor: no dispatch recipient on the direct-drive path, so a
            // popup mounted here keeps whatever `anchor_target` the caller set
            // (the auto-default is a no-op).
            recipient_id: None,
            window: None,
            recipient_start_button: None,
            pending_hold: None,
            accepted_hold: None,
        }
    }

    /// Present a framework context menu at a window point. The runtime owns
    /// its activation lifetime; directional signal-owned pickers use PopupWhen.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__runtime-internal"))]
    pub fn present_context_popup(&mut self, request: crate::ContextPopup) {
        self.effects
            .popup_actions
            .push(crate::runtime::PopupAction::Context {
                request,
                origin: self.overlay_origin(),
            });
    }

    /// **overlay-cascade — the [`crate::OverlayOrigin`] of an overlay this
    /// handler declares**: the dispatch recipient (the widget whose `handle`
    /// is running). An overlay mounted from here inherits that widget's
    /// computed style and theme scope. The direct-drive [`Self::new`] path has
    /// no recipient — it drives a widget outside any runtime tree — and
    /// answers [`crate::OverlayOrigin::Window`].
    pub fn overlay_origin(&self) -> crate::OverlayOrigin {
        self.recipient_id
            .map_or(crate::OverlayOrigin::Window, crate::OverlayOrigin::Node)
    }

    /// **The one gesture hold.** Call while handling the `MouseDown`
    /// that arms a drag latch, and return [`crate::EventResult::Handled`]. The runtime
    /// attributes the hold to this handler and the initiating button and
    /// routes movement and the matching `MouseUp` to that owner even outside its
    /// bounds, then releases the hold after delivery. Every other way the press can
    /// end retires it through [`crate::Widget::cancel_pointer_gesture`]:
    /// PointerCancelled, window focus loss, a widget focus-out of this owner,
    /// a second press, a release with no position, an internal-drag cancel,
    /// owner teardown and a modal takeover. Ignored handlers and calls outside
    /// a pointer-start dispatch take no hold. The cursor keeps its normal
    /// hover resolution; [`Self::hold_cursor_until_release`] also pins one.
    pub fn hold_pointer_gesture(&mut self) {
        self.request_hold(None);
    }

    /// [`Self::hold_pointer_gesture`] plus an intrinsic cursor held until the
    /// gesture ends (a resize arrow that must not flicker as the pointer
    /// leaves the seam). An explicit cursor declaration on the owner
    /// overrides this intrinsic icon.
    pub fn hold_cursor_until_release(&mut self, icon: CursorIcon) {
        self.request_hold(Some(icon));
    }

    /// Cancel this handler's accepted pointer gesture when dispatch completes.
    /// The runtime acts only if this recipient owns its current hold, delivering
    /// the existing [`crate::Widget::cancel_pointer_gesture`] terminal exactly
    /// once and clearing the held cursor and press capture. No release/finish or
    /// synthetic input is delivered. Other owners and direct-drive contexts
    /// without a receiving widget are unaffected; repeated requests are inert.
    pub fn cancel_pointer_gesture(&mut self) {
        if let Some(owner) = self.recipient_id {
            self.effects.pointer_gesture_cancel = Some(owner);
        }
    }

    fn request_hold(&mut self, icon: Option<CursorIcon>) {
        if let (Some(owner), Some(button)) = (self.recipient_id, self.recipient_start_button) {
            self.pending_hold = Some(GestureHold {
                owner,
                button,
                icon,
            });
        }
    }

    pub(crate) fn take_hold_request(&mut self) -> Option<GestureHold> {
        self.accepted_hold.take()
    }

    /// Take over this recipient's menu-bar session before its signal-driven
    /// popup mount. The closed ordered completion vocabulary dismisses the
    /// prior chain before the next receiving frame mounts the new owner.
    /// Direct-drive contexts without a recipient have no session to take over.
    pub fn begin_menu_bar_session(&mut self) {
        let Some(owner) = self.recipient_id else {
            return;
        };
        self.effects
            .popup_actions
            .push(crate::runtime::PopupAction::BeginMenuSession(owner));
    }

    /// **Menu-bar tracking session — the hover-slide verdict (GAPS G64).**
    ///
    /// `true` when the runtime resolved THIS dispatch's `MouseMove` to a sibling
    /// menu-bar trigger while another trigger's menu is open — the signal a
    /// closed [`crate::Widget`] menu-bar trigger reads in its `MouseMove` arm to
    /// open itself (sliding the open menu to the hovered sibling). See the field
    /// docs on [`Self::menu_bar_slide_armed`]; `false` on every other dispatch.
    pub fn menu_bar_slide_armed(&self) -> bool {
        self.menu_bar_slide_armed
    }

    /// Borrow the active signal scope.
    ///
    /// Used by widgets that read or write signals from inside
    /// [`crate::Widget::handle`]. The scope is the lifetime boundary
    /// for any signals derived inside the handler.
    pub fn signals(&self) -> &SignalScope {
        self.signals
    }

    /// **G12 escape hatch — map a recipient-local point back to WINDOW space.**
    ///
    /// The spatial `pos` delivered to [`crate::Widget::handle`] is in the
    /// recipient's committed-bounds coordinate space (see the type-level docs
    /// and `DESIGN_EVENT_SPACE.md`): the dispatcher folded in the recipient's
    /// accumulated enclosing scroll offset + sticky pin so the blessed
    /// `pos − committed_bounds` idiom is correct under any external
    /// `ScrollArea`. A handler that must mint a WINDOW-space artifact from that
    /// pos — a [`crate::PopupAnchor::AtPoint`] context menu, a toolbar overflow
    /// drawer anchored at the click — inverts the mapping through this method
    /// before handing the point to the overlay pass (which resolves anchors in
    /// window space).
    ///
    /// Concretely: on a transform-free chain `to_window(p) = p − delta` where
    /// `delta = (off.x, off.y − pin_y)` is the per-recipient delta the
    /// dispatcher installed for this invocation. For a recipient under a
    /// TRANSFORMED ancestor the dispatcher instead installed the full forward
    /// affine [`Self::recipient_window_map`] `W` (the transform tree's
    /// tree-order ancestor product, delivery was `W⁻¹·pos`), and this method
    /// applies `W` directly. Both round-trip the delivered pos back to the
    /// original window pos. For a recipient with no scroll ancestor (delta
    /// `(0, 0)`, map `None`) this is the identity — the common case — so
    /// wrapping every `AtPoint`-minting site in `ctx.to_window(pos)` is
    /// zero-cost for unscrolled trees and correct for scrolled AND
    /// transformed ones.
    pub fn to_window(&self, p: openapp_geo::space::Point<openapp_geo::space::Committed>) -> Point {
        crate::frame::committed_to_window(self.recipient_window_map, self.recipient_window_delta, p)
    }

    /// Did the terminating captured `MouseUp` release OUTSIDE the press
    /// target's bounds? — the release-inside-bounds half of the click
    /// contract (see [`Self::press_released_outside`] field docs).
    ///
    /// A click-firing widget (`Button` / `ToggleButton` / `Checkbox` /
    /// `Switch` / `Container`) consults this in its `MouseUp` activation arm
    /// and CANCELS the click when it returns `true` (the user pressed the
    /// control, dragged off, and released outside — the standard
    /// "slid off → cancel" behavior). A drag-consuming widget (scrollbar
    /// thumb, slider) does NOT consult it and finalizes its drag on the same
    /// delivery, so pointer capture keeps working for drags.
    ///
    /// Also `true` for the release that ends a drag, wherever it lands: that
    /// press was a drag and not a click.
    ///
    /// `false` for every event that is not such a captured
    /// primary-button `MouseUp`, and for the direct-drive `EventCtx`,
    /// so the gate is inert on the normal press-release-inside click path.
    pub fn press_released_outside(&self) -> bool {
        self.press_released_outside
    }

    /// Whether the widget handling this event is disabled, by itself or
    /// because it stands in a disabled container.
    ///
    /// A disabled widget gets no presses and no keys, but still gets the
    /// wheel, so that a disabled list can be scrolled. A control that changes
    /// its value with the wheel asks here first.
    #[doc(hidden)]
    pub fn recipient_disabled(&self) -> bool {
        self.recipient_disabled
    }

    /// **Scroll-gesture LATCH delivery** — `true` only while the runtime is
    /// delivering a mid-gesture [`openapp_platform::UiEvent::Scroll`]
    /// directly to the widget the gesture is latched to (macOS keeps a
    /// scroll gesture on the view it began over even when the pointer
    /// drifts). A viewport widget skips its spatial hit gate (the
    /// bounds-contains-pos bail) on such a delivery: the event is addressed
    /// to it by IDENTITY, not by cursor position. See the field docs on
    /// `Runtime::scroll_latch` for the full latch contract.
    pub fn scroll_latched_delivery(&self) -> bool {
        self.scroll_latched_delivery
    }

    /// Push a global event interceptor — the **in-handler** register door.
    ///
    /// The widget identified by `widget` receives matching events — those
    /// for which `filter` returns true — BEFORE normal three-phase dispatch.
    /// A matching interceptor that returns
    /// [`crate::EventResult::Handled`] consumes the event and the three-phase
    /// walk is skipped.
    ///
    /// This is the door for a widget that registers from INSIDE its own
    /// [`crate::Widget::handle`] (it already holds an [`EventCtx`]). The
    /// interceptor joins the window's interception stack and is consulted
    /// on every later dispatch until it is popped.
    ///
    /// **Precedence:** the runtime's own framework handling — menu
    /// accelerators, the popup and dialog stacks, the find bar's chords and
    /// Escape, Tab focus cycling, input-method composition and file drops —
    /// runs FIRST, so a user interceptor sits below it (it cannot take
    /// Cmd+F from the find bar) and above the focused widget: framework
    /// handling → user interceptors → three-phase walk.
    ///
    /// Returns an opaque [`InterceptorHandle`] the caller passes to
    /// [`Self::pop_interceptor`] when the modal / popup / router closes. The
    /// removal of `widget` ends the interceptor too, so a widget that is
    /// unmounted while it intercepts leaves nothing behind.
    ///
    /// `widget: WidgetHandle<W>` is generic over the widget's concrete
    /// type; only its inner [`openapp_geo::WidgetId`] is stored on the
    /// stack. This door registers a widget the caller inserted (a child); a
    /// widget registers ITSELF with [`Self::push_self_interceptor`].
    ///
    /// # Example
    ///
    /// ```no_run
    /// use openapp_widget::{EventCtx, EventFilter, InterceptorHandle,
    ///     Renderable, UiEvent, EventResult, WidgetHandle, Widget};
    /// # use openapp_geo::{Rect, Size};
    /// # use openapp_widget::PaintCtx;
    ///
    /// // A widget that, from inside its own handler, registers a child overlay
    /// // as a global interceptor once. Removing the overlay ends it.
    /// struct Overlay { child: WidgetHandle<dyn Widget>, handle: std::cell::Cell<Option<InterceptorHandle>> }
    /// # impl Renderable for Overlay {
    /// #   fn paint(&self, _: &mut PaintCtx<'_>, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    /// # }
    /// impl Widget for Overlay {
    ///     fn style_properties(&self) -> Option<&openapp_widget::StyleProps> { None }
    ///     fn handle(&self, ctx: &mut EventCtx<'_>, _e: &UiEvent<openapp_geo::space::Committed>) -> EventResult {
    ///         if self.handle.get().is_none() {
    ///             let h = ctx.push_interceptor(self.child, EventFilter::All);
    ///             self.handle.set(Some(h)); // pop it early with pop_interceptor
    ///         }
    ///         EventResult::Ignored
    ///     }
    /// }
    /// ```
    pub fn push_interceptor<W: ?Sized>(
        &mut self,
        widget: WidgetHandle<W>,
        filter: EventFilter,
    ) -> InterceptorHandle {
        self.interception.push(widget.id(), filter)
    }

    /// Push a global event interceptor for the widget whose handler is
    /// running — the widget registers ITSELF. The same filter, precedence and
    /// pop contract as [`Self::push_interceptor`]: the returned handle is
    /// passed to [`Self::pop_interceptor`], and removing the widget ends the
    /// interceptor.
    ///
    /// ```no_run
    /// # use openapp_widget::{EventCtx, EventFilter};
    /// # fn demo(ctx: &mut EventCtx<'_>) {
    /// // From inside this widget's own handle: see every later key first.
    /// let handle = ctx.push_self_interceptor(EventFilter::KeyboardOnly);
    /// # let _ = handle;
    /// # }
    /// ```
    ///
    /// # Panics
    ///
    /// In a context built outside the runtime's event dispatch (a test's
    /// hand-built `EventCtx`), which has no widget to register.
    pub fn push_self_interceptor(&mut self, filter: EventFilter) -> InterceptorHandle {
        let widget = self.recipient_id.expect(
            "EventCtx::push_self_interceptor: this context has no widget (it was built outside \
             the runtime's event dispatch); register a child with push_interceptor instead",
        );
        self.interception.push(widget, filter)
    }

    /// **The window this event is dispatched in** — every window, the main
    /// window of a widget app included. The door to what a
    /// [`openapp_platform::WindowHandle`] offers a widget:
    /// `drag_window` (how a window without system chrome is moved),
    /// `file_drop_supported`, a toast shown in this window, a file dialog
    /// parented to it.
    ///
    /// `None` only in a context built outside the runtime's event dispatch,
    /// or once the window has closed.
    pub fn window_handle(&self) -> Option<openapp_platform::WindowHandle> {
        self.window
            .and_then(openapp_platform::__private::window_handle)
    }

    /// Pop a previously-[`Self::push_interceptor`]'d interceptor by handle.
    /// No-op if the handle is stale (already popped, or from a different
    /// stack) — so a double-pop is harmless.
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use openapp_widget::{EventCtx, EventFilter, InterceptorHandle};
    /// # fn demo(ctx: &mut EventCtx<'_>, handle: InterceptorHandle) {
    /// // When the overlay closes, remove the interceptor registered earlier.
    /// ctx.pop_interceptor(handle);
    /// # }
    /// ```
    pub fn pop_interceptor(&mut self, handle: InterceptorHandle) {
        self.interception.pop(handle);
    }

    /// **How this widget's focus arrived**: `Some` only while
    /// it handles its [`openapp_platform::UiEvent::FocusGained`] — Tab
    /// ([`crate::FocusArrival::Forward`]), Shift+Tab (`Backward`), a pointer
    /// press (`Pointer`; a press the widget saw first), or the program. `None`
    /// on every other event. A composite places its own cursor by it.
    pub fn focus_arrival(&self) -> Option<crate::FocusArrival> {
        self.focus_cause.map(|cause| cause.arrival)
    }

    /// Whether this focus delivery permits revealing a composite's active part.
    /// Reads the focus manager's cause snapshot: an on-hit-path press suppresses
    /// reveal, but redirected pointer focus, Tab and programmatic focus allow it.
    /// False outside a runtime-delivered FocusGained notification.
    #[cfg(feature = "__runtime-internal")]
    #[doc(hidden)]
    pub fn focus_reveal_allowed(&self) -> bool {
        self.focus_cause.is_some_and(|cause| cause.allows_reveal())
    }

    /// The original dispatch target, including while an ancestor handles it.
    pub fn target(&self) -> Option<WidgetId> {
        self.dispatch_target
    }

    /// The direct child this event came up through during bubble delivery.
    /// None at the target, during capture/interception, and direct delivery.
    /// Nested dispatch restores the enclosing recipient's child identity.
    pub fn bubbled_from(&self) -> Option<WidgetId> {
        self.bubbled_from
    }

    pub(crate) fn with_bubbled_from<T>(
        &mut self,
        child: Option<WidgetId>,
        f: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let previous = std::mem::replace(&mut self.bubbled_from, child);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.bubbled_from = previous;
        match result {
            Ok(value) => value,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    /// The current roving group's eligible members during keyboard delivery.
    /// Computed by the shared focus walk; direct-drive/non-group contexts are empty.
    pub fn roving_focus_members(&self) -> &[WidgetId] {
        &self.roving_members
    }

    /// Request that the runtime focus the given widget at the end of
    /// this event dispatch.
    ///
    /// **Lifetime:** the call records a [`WidgetId`] (extracted from
    /// [`WidgetHandle::id`]); the handle itself is not retained beyond
    /// the call. No additional lifetime constraints on `'a` or `W`.
    ///
    /// **Last write wins within one dispatch.** Multiple calls within a
    /// single event dispatch resolve to the LAST call's
    /// [`WidgetHandle`]. Bubble order means inner widgets call first and
    /// outer ancestors after them, so a parent that wants to take focus
    /// from a child calls `request_focus` in its own bubble-phase handler.
    ///
    /// **Auto-focus fallback interaction.** If at least one widget in
    /// the dispatch called `request_focus`, the runtime applies that
    /// request and DOES NOT apply the auto-focus-leaf fallback. If NO
    /// widget called it AND the event was a left-click
    /// [`openapp_platform::UiEvent::MouseDown`] AND the hit-test path's
    /// leaf-most focusable widget exists, the runtime auto-focuses
    /// that leaf. Right-click and middle-click keep the current focus, so
    /// opening a context menu does not take focus from the field being
    /// edited.
    ///
    /// **`W: ?Sized` parameter** mirrors [`Self::push_interceptor`] —
    /// the handle's concrete widget type is not needed; only its
    /// [`WidgetId`] is retained.
    ///
    /// # Getting a handle to pass
    ///
    /// `request_focus` takes a [`WidgetHandle`] to the widget you want focused.
    /// There is **no** `Widget::widget_handle()` trait method that hands a
    /// widget its own handle — the framework text widgets that appear to call
    /// `self.widget_handle()` use a *private, inherent* method backed by an id
    /// they cached at build time; it is not part of the [`crate::Widget`] trait.
    /// A general widget reaches a handle one of three ways:
    ///
    /// - **A container** focuses one of its children — it already owns their
    ///   [`WidgetHandle`]s and can pass one directly (the example below).
    /// - **A plain leaf** usually needs to do NOTHING: on a left-click
    ///   `MouseDown` with no `request_focus`, the runtime auto-focuses the
    ///   hit-test path's leaf-most focusable widget (the fallback described
    ///   above), so a focusable widget gains focus with no handler code.
    /// - **From an id** — a widget that knows a [`WidgetId`] (its own, from
    ///   [`Self::widget_id`], or one it captured at build time) queues the
    ///   same request with `ctx.apply_submit_focus(SubmitFocus::To(id))`
    ///   ([`Self::apply_submit_focus`]).
    ///
    /// # Example
    ///
    /// A container claims focus for a specific child on left-click. It holds a
    /// [`WidgetHandle`] to the child (which is [`Copy`]), so no self-handle is
    /// needed:
    ///
    /// ```ignore
    /// fn handle(&self, ctx: &mut EventCtx<'_>, e: &UiEvent<openapp_geo::space::Committed>) -> EventResult {
    ///     if let UiEvent::MouseDown { button: MouseButton::Left, .. } = e {
    ///         ctx.request_focus(self.field_handle);
    ///         return EventResult::Handled;
    ///     }
    ///     EventResult::Ignored
    /// }
    /// ```
    pub fn request_focus<W: ?Sized>(&mut self, widget: WidgetHandle<W>) {
        self.effects.focus_request = Some(widget.id());
    }

    /// Queue submission's focus policy for the normal dispatch completion.
    pub fn apply_submit_focus(&mut self, policy: SubmitFocus) {
        match policy {
            SubmitFocus::Keep => {}
            SubmitFocus::Release => self.release_focus(),
            SubmitFocus::To(id) => self.effects.focus_request = Some(id),
            SubmitFocus::CompleteTo(id) => {
                if let Some(source) = self.widget_id() {
                    self.effects.popup_completion = Some((source, id));
                }
            }
        }
    }

    /// **Release keyboard focus after this dispatch.**
    ///
    /// The blur counterpart of [`Self::request_focus`]. A widget's
    /// [`crate::Widget::handle`] body calls this when it is done with the
    /// keyboard and wants focus to go NOWHERE — the single-line-field
    /// Enter-submit-and-hand-back gesture (a toolbar spinner, a form field
    /// whose owner wants the keyboard returned to the document). The runtime
    /// drains the request at end-of-dispatch and calls
    /// [`crate::FocusManager::blur`], which queues a real
    /// [`openapp_platform::UiEvent::FocusLost`] for this widget and clears
    /// [`crate::FocusManager::focused`] to `None`. Every focus-derived surface
    /// — the `FOCUS` pseudo-state (caret paint + focus ring), a text field's
    /// `has_focus_signal` — then follows the ONE real path, so the paint
    /// never desyncs from the [`crate::FocusManager`].
    ///
    /// An explicit [`Self::request_focus`] made in the SAME dispatch WINS: a
    /// widget that both moves focus and releases is honoring the move (the
    /// release is the "focus nowhere" fallback, not an override).
    ///
    pub fn release_focus(&mut self) {
        self.effects.focus_release = true;
    }

    /// **Clean caret/editing redesign (C3) — request a caret-sliver repaint on
    /// THIS window after a caret MOVE / edit.**
    ///
    /// A widget's [`crate::Widget::handle`] body that mutates the caret
    /// position (click-to-position, ArrowLeft/Right/Up/Down, Home/End,
    /// word/line nav, or an edit that lands at the caret) calls this so the
    /// runtime repaints the caret. The wake is WINDOW-SCOPED: the runtime
    /// records the caret's window rect into the caret damage hint (UNION'd with
    /// the previously-painted rect so a move erases the old glyph) and sets the
    /// runtime's `caret_needs_redraw`, which `App::window_needs_redraw` reads
    /// for THIS window only. It does NOT touch the process-global
    /// `mark_pending_paint` — a caret move in one window must not wake a sibling
    /// window (the cross-window-wake fingerprint).
    ///
    /// **Why this is needed (the "arrows don't repaint" mechanism).** A pure
    /// `Caret::set_position` writes a Signal that paint reads via `.peek()`, so
    /// it produces no widget-dirty and no pending-paint — the event loop never
    /// wakes and the moved caret never repaints. `damage_caret` is the explicit
    /// repaint request every caret-move path must make.
    ///
    /// **Idempotence within dispatch.** Multiple calls within one
    /// event dispatch coalesce to a single post-dispatch
    /// drain (the flag is a `bool`); the drain recomputes the CURRENT caret rect
    /// from the focused field, so the last move within a dispatch wins
    /// naturally.
    ///
    pub fn damage_caret(&mut self) {
        self.effects.caret_damage = true;
    }

    /// **BUG 3 — request a SELECTION-HIGHLIGHT repaint on THIS window after a
    /// drag-extend / Shift+arrow that grew or shrank the selection.**
    ///
    /// The sibling of [`Self::damage_caret`] for the selection region. A widget
    /// drag arm (`MouseMove`/`MouseUp` while dragging) or a Shift+arrow nav arm
    /// calls this when the selection's active end actually moved (the
    /// `select_to` / shift-`move_caret` path returned `true`). The runtime drain
    /// records the UNION of the OLD and NEW selection regions in window coords
    /// (so a shrinking selection erases the stale highlight) and sets THIS
    /// window's `caret_needs_redraw` — never the process-global
    /// `mark_pending_paint`, so a selection change in one window does not wake a
    /// sibling window.
    ///
    /// **Why `damage_caret` alone is insufficient.** `damage_caret` damages only
    /// the caret SLIVER. Live, the runtime repaints each frame, so the painted
    /// caret advances one glyph per pointer move and the caret-union damage is
    /// ~one glyph wide near the active end. The selection-highlight FILL spanning
    /// the anchor..active range is then never in the damage clip, so
    /// `paint_subtree`'s intersection-based skip leaves it unpainted — the user
    /// sees no highlight. This is the explicit "repaint the whole selection
    /// region" request the drag / shift-select arms must make.
    ///
    /// **Additive + self-healing.** Like [`Self::damage_caret`], the flag is a
    /// single `bool`; the runtime recomputes the CURRENT selection region from
    /// the focused field at drain, unions it with the previously-painted
    /// selection region, and the hint is cleared at end-of-paint so a
    /// dropped/coalesced redraw self-heals next frame.
    ///
    pub fn damage_selection(&mut self) {
        self.effects.selection_damage = true;
    }

    /// **CodeArea seam #4 — request a repaint of a widget-LOCAL content
    /// sub-rect on THIS window (line-granular damage for editor-tier
    /// surfaces).**
    ///
    /// The content generalization of [`Self::damage_caret`] /
    /// [`Self::damage_selection`]: when a `handle` body's edit changes a
    /// KNOWN sub-region of the widget's own pixels — a code editor's edited
    /// line band, everything below an inserted/removed line, a canvas tile —
    /// pass that region here in the widget's LOCAL coordinate space (origin =
    /// the widget's own top-left) instead of dirtying the whole widget
    /// through a paint-subscribed signal write. The rect is local to the
    /// widget whose handler raises it, focused or not. The runtime drains the
    /// rects post-dispatch: each is resolved against its raiser's committed
    /// bounds, folded through ancestor scroll offsets into window coords, and
    /// contributed ADDITIVELY to the frame's damage; the wake is
    /// window-scoped (never the process-global pending-paint). A rect whose
    /// raiser has no laid-out bounds is dropped (with a stderr line in debug
    /// builds).
    ///
    /// The widget must then arrange for its paint body to actually RUN
    /// without the dirty bit: read the changing state via `peek()` in paint
    /// (the [`Self::damage_caret`] discipline) — `paint_subtree`'s
    /// intersection-based skip repaints the widget over the damaged region
    /// because its bounds intersect. Paint may consult
    /// [`crate::PaintCtx::damage_rect`] to skip work outside the region.
    ///
    /// Rects are trusted verbatim (only the widget knows what an edit
    /// dirtied): a rect that UNDER-covers the changed pixels leaves stale
    /// ink on screen. When the changed region is unknowable, don't use this
    /// — a plain subscribed-signal bump (whole-widget damage) is the honest
    /// fallback. Multiple calls within one dispatch accumulate.
    ///
    /// ```compile_fail
    /// fn window_damage(ctx: &mut openapp_widget::EventCtx<'_>, rect: openapp_geo::Rect) {
    ///     ctx.damage_rect(rect);
    /// }
    /// ```
    pub fn damage_rect(&mut self, rect: openapp_geo::space::Rect<openapp_geo::space::Local>) {
        self.effects.content_damage.push((self.recipient_id, rect));
    }
}

/// The payload of a widget's click event — `Button::clicked`,
/// `Container::clicked` and the other `clicked()` events, each an
/// [`openapp_signals::Event<ClickEvent>`].
///
/// A widget fires it when a primary-button press is released inside its
/// bounds, and when the focused widget is activated from the keyboard (Space
/// or Enter). It is a marker with no fields: a subscriber learns that the
/// widget was activated, not where or with which button. Raw platform input is
/// [`openapp_platform::UiEvent`].
///
/// `#[non_exhaustive]`, so a field can be added later without breaking code
/// that only receives it; build one with `ClickEvent::default()`.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct ClickEvent;

/// The payload of `Container::key_pressed`: a key that reached the container,
/// with the pressed [`Key`], the held [`Modifiers`] and the OS key-repeat flag,
/// lifted out of the raw [`openapp_platform::UiEvent::KeyDown`].
///
/// A `KeyDown` follows keyboard **focus**, not the pointer: it reaches a
/// container that is itself focused, or **bubbles up** from a focused
/// descendant that left the key unhandled. The container fires
/// `key_pressed` for every such key; which keys it consumes (stopping the
/// bubble) is declared up front with `Container::keys` and a `KeyClaim`, so
/// no subscriber decides dispatch. A focused text field consumes its own
/// keystrokes first, so a container's `j`/`k`/`Enter` navigation never fires
/// while the user types. Framework-reserved chords (Tab / Shift+Tab focus
/// cycling, the find bar's Escape, Cmd/Ctrl menu accelerators) are handled
/// before the bubble walk and never arrive here.
///
/// `#[non_exhaustive]`, so a field (for example a resolved logical key) can be
/// added later; build one with [`KeyEvent::new`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct KeyEvent {
    /// The key whose press produced this event — mirrors the `key` field of
    /// [`openapp_platform::UiEvent::KeyDown`].
    pub key: Key,
    /// Modifier keys held at the time of the press (mirrors the `modifiers`
    /// field of [`openapp_platform::UiEvent::KeyDown`]).
    pub modifiers: Modifiers,
    /// `true` when this is an OS auto-repeat (key held down), `false` on the
    /// initial press. Mirrors the `repeat` field of
    /// [`openapp_platform::UiEvent::KeyDown`]: a navigation handler typically
    /// acts on both, an activation handler gates on `!repeat`.
    pub repeat: bool,
}

impl KeyEvent {
    /// Construct a key event from its parts — what a widget does when it
    /// lifts a routed [`openapp_platform::UiEvent::KeyDown`] into its own
    /// key event (`Container` does this for `key_pressed`).
    pub fn new(key: Key, modifiers: Modifiers, repeat: bool) -> Self {
        Self {
            key,
            modifiers,
            repeat,
        }
    }
}
