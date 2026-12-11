//! Window-level transient notifications, rendered as ordinary keyed arena widgets.
//!
//! ToastQueue is a clonable domain handle. Its mounted clone owns the keyed
//! presentation, deadline and weak revision binding; unmounted pushes allocate
//! no animation or timer. Each stable toast ID owns one ordinary pill and a
//! row-local slide track in the receiving window's animation scope.

use openapp_platform::clock::Instant;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};
use std::time::Duration;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Affine, Alignment, LayoutDirection, Size, WidgetId};
type Rect = SpaceRect<Committed>;
use openapp_paint::{Paint, ParagraphPlacement as _, TextBox};
use openapp_platform::{WindowHandle, WindowId};
use openapp_signals::{derived, guarded_effect, EffectHandle, ReadSignal, Signal, WeakSignal};

use crate::badge::Severity;
use openapp_widget::{
    motion_animated, Animated, ChildSlot, DeadlineRequest, EventCtx, ForEach, GeometryBounds,
    GeometryMount, Mapping, MappingValue, PaintCtx, Renderable, Widget, WidgetArena,
};

/// A toast PILL's stock pack: its pointer rung
/// is the stock hover layer on the pill's own severity ground (a layer's ink
/// is its ground's). The pill's fill, border and radius stay the
/// `card_style` part's; the queue is an overlay with no slot stack of its own.
fn pill_slots(theme: &openapp_style::Theme, severity: Severity) -> openapp_style::StyleSlots {
    openapp_style::StyleSlots::default().with_hover(openapp_style::defaults::wash_slot(
        theme,
        severity.ground(),
        openapp_style::defaults::WashState::Hover,
    ))
}

// ─────────────────────────────────────────────────────────────────────
// ToastPosition — the queue's anchor corner/edge (WIDGETS.md §36)
// ─────────────────────────────────────────────────────────────────────

/// Anchor position for a [`ToastQueue`]'s toast stack.
///
/// Set once per queue via [`ToastQueue::position`]; default
/// [`ToastPosition::BottomTrailing`] (the macOS-notification corner).
/// Toasts slide in from the anchor edge — horizontally for the
/// trailing/leading corners, vertically for the center columns — and
/// stack AWAY from the anchored edge (bottom anchors stack upward, top
/// anchors stack downward).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ToastPosition {
    /// Bottom-right in LTR (the default).
    #[default]
    BottomTrailing,
    /// Bottom edge, horizontally centered.
    BottomCenter,
    /// Bottom-left in LTR.
    BottomLeading,
    /// Top-right in LTR.
    TopTrailing,
    /// Top edge, horizontally centered.
    TopCenter,
    /// Top-left in LTR.
    TopLeading,
}

impl ToastPosition {
    /// Anchored to the top edge (stacks downward)?
    fn is_top(self) -> bool {
        matches!(
            self,
            ToastPosition::TopTrailing | ToastPosition::TopCenter | ToastPosition::TopLeading
        )
    }

    /// Horizontally centered (slides in vertically from the anchor
    /// edge instead of horizontally from the side)?
    fn is_center(self) -> bool {
        matches!(self, ToastPosition::BottomCenter | ToastPosition::TopCenter)
    }
}

// ─────────────────────────────────────────────────────────────────────
// Inline action button (e.g. "Undo") — label + `action_activated()` event
// ─────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────
// Toast — the user-facing struct + builder API
// ─────────────────────────────────────────────────────────────────────

/// Toast — a window-level transient notification.
///
/// Construct via the kind-specific factories ([`Toast::info`],
/// [`Toast::success`], [`Toast::warning`], [`Toast::error`]) and
/// optionally chain [`Self::duration`] / [`Self::action`]. Dispatch
/// via [`Toast::show`] (which posts to the thread-local
/// [`ToastQueue`]) or [`ToastQueue::push`] (which posts to a specific
/// queue handle).
pub struct Toast {
    card_style: openapp_widget::SurfaceChrome,
    /// User-facing message text. Reactive: read where painted and
    /// published, so a live language change re-words a shown toast.
    message: openapp_widget::MaybeSignal<String>,
    /// Auto-dismiss duration. Default 4 seconds.
    duration: Duration,
    /// The severity (drives the tint and the live-region urgency).
    severity: Severity,
    /// Optional inline action-button label ("Undo", "View", …). Pressing the
    /// button fires [`Toast::action_activated`], then dismisses the toast.
    action_label: Option<openapp_widget::MaybeSignal<String>>,
    /// The action's typed PART: its label row is read
    /// through it (`typography::row(.., Part)`), so the part mechanism sizes
    /// it. No public door yet: the look is the kind's `on_*` pair.
    action_part: openapp_widget::InkSurfaceStyle,
    /// The lazily-minted event behind
    /// [`Toast::action_activated`]. Travels with the toast into the queue's
    /// slot, so the press site fires it on the stored value.
    action_activated: crate::lazy_event::LazyEvent<()>,
    /// Optional leading glyph in the toast pill. Default `None` ⇒ no glyph
    /// (the pill paints its kind strip and message only). When set, `paint_one_toast`
    /// rasterizes the `openapp_paint::Icon` at `ctx.scale_factor` and
    /// blits a leading glyph (right of the kind strip, vertically
    /// centered) via the verbatim `Button::icon` `rasterized_image` →
    /// `draw_image` pair. There is NO fabricated per-severity
    /// default icon — the glyph is explicit-only. The `Icon` resource is
    /// Debug-only / NOT `Clone`, so the toast owns it by value (the
    /// `self`-consuming builder chain works without a `Clone` bound).
    icon: Option<openapp_paint::Icon>,
    /// The optional caller-owned visibility Signal bound via
    /// [`Self::visible`]. The queue writes `true` the moment the toast takes
    /// a visible slot (push into a vacancy, or promotion from the overflow
    /// queue) and `false` when it leaves the visible set on EVERY dismissal
    /// path (auto-expire, Esc, action-button click, programmatic
    /// [`ToastQueue::dismiss`]). The falling edge of this Signal IS the
    /// dismiss notification. `None` (unbound) costs nothing: no Signal is minted for a
    /// toast nobody observes.
    visible: Option<openapp_signals::SignalBinding<bool>>,
}

/// The toast kind strip's inset from the pill's leading edge (logical px).
const STRIP_INSET_X: f32 = 6.0;
/// The kind strip's inset from the pill's top and bottom (logical px).
const STRIP_INSET_Y: f32 = 10.0;
/// The kind strip's width (logical px); its ends are fully rounded.
const STRIP_WIDTH: f32 = 3.0;

impl Toast {
    /// The caller-bound toast visibility observation. The queue owns
    /// promotion and dismissal writes; the caller retains its original cell.
    pub fn visible_signal(&self) -> Option<ReadSignal<bool>> {
        self.visible
            .as_ref()
            .map(openapp_signals::SignalBinding::read_only)
    }

    /// Override the toast box's background, border, radius and shadow.
    /// Unset fields retain their defaults; supplied fields can be reactive.
    pub fn card_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.card_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Default duration for all severity factories — 4 seconds.
    pub const DEFAULT_DURATION: Duration = Duration::from_secs(4);

    /// The canonical constructor — an Info toast with the default
    /// duration. Chain [`Self::severity`] to change the severity:
    /// `Toast::message("Connection lost").severity(Severity::Error)`.
    pub fn message(message: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        Self::with_severity(message, Severity::Info)
    }

    /// Construct an Info toast.
    pub fn info(message: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        Self::with_severity(message, Severity::Info)
    }

    /// Construct a Success toast.
    pub fn success(message: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        Self::with_severity(message, Severity::Success)
    }

    /// Construct a Warning toast.
    pub fn warning(message: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        Self::with_severity(message, Severity::Warning)
    }

    /// Construct an Error toast.
    pub fn error(message: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        Self::with_severity(message, Severity::Error)
    }

    fn with_severity(
        message: impl Into<openapp_widget::MaybeSignal<String>>,
        severity: Severity,
    ) -> Self {
        Self {
            message: message.into(),
            card_style: openapp_widget::SurfaceChrome::default(),
            duration: Self::DEFAULT_DURATION,
            severity,
            action_label: None,
            action_part: openapp_widget::InkSurfaceStyle::new(),
            action_activated: crate::lazy_event::LazyEvent::new(),
            icon: None,
            visible: None,
        }
    }

    /// Set the severity (Info / Success / Warning / Error) — the
    /// [`Severity`] the badge and the notification banner use. Equivalent to
    /// constructing via the matching factory; the last write wins.
    pub fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// Override the auto-dismiss duration. Default is 4 seconds
    /// ([`Self::DEFAULT_DURATION`]).
    pub fn duration(mut self, d: Duration) -> Self {
        self.duration = d;
        self
    }

    /// Bind the caller-owned visibility Signal (the
    /// `NotificationBanner::visible` / `ModalDialog` idiom). The queue writes
    /// `true` when the toast takes a visible slot and `false` when it leaves
    /// on every dismissal path (auto-expire, Esc, action-button click,
    /// programmatic [`ToastQueue::dismiss`]); the write lands AFTER the toast
    /// has left the visible set, so an `effect` on the falling edge may
    /// freely push new toasts (the "Undo → replacement toast" idiom).
    pub fn visible(mut self, visible: impl Into<openapp_signals::SignalBinding<bool>>) -> Self {
        let visible = visible.into();
        self.visible = Some(visible);
        self
    }

    /// Attach an inline action button labelled `label`: it fires
    /// `action_activated`, then dismisses the toast.
    /// The press is observed through
    /// [`Self::action_activated`], not a closure. One slot — a second call
    /// replaces the label.
    pub fn action(mut self, label: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        self.action_label = Some(label.into());
        self
    }

    /// **The inline action's event.** Fires once
    /// per press of the [`Self::action`] button; its write lands BEFORE the
    /// bound [`Self::visible`] Signal's `false` (the "fires then
    /// dismisses" order — both are observed at the same flush). Take the
    /// handle BEFORE [`Toast::show`] / [`ToastQueue::push`] move the toast
    /// into the queue — every call returns the same event; `listen` for the
    /// life of the current scope, or hold the guard `subscribe` returns.
    pub fn action_activated(&self) -> openapp_signals::Event<()> {
        self.action_activated.get()
    }

    /// Set a leading glyph for the toast pill (drawn right of the left kind
    /// strip, vertically centered).
    ///
    /// Default `None` ⇒ no glyph (the pill paints its kind strip and message
    /// only). When set,
    /// `paint_one_toast` rasterizes the configured `openapp_paint::Icon`
    /// at `ctx.scale_factor` and blits it via the verbatim `Button::icon`
    /// mechanism (`button.rs:737`): an `Option<openapp_paint::Icon>`
    /// field + a consuming-self builder + a paint arm routing through
    /// `Icon::rasterized_image(...)` → `Painter::draw_image(...)`. There
    /// is NO fabricated per-severity default icon — the glyph is
    /// explicit-only. To draw a themed monochrome glyph, pre-`.tint(Color)`
    /// the resource before handing it here. The `Icon` resource is
    /// Debug-only / NOT `Clone`, so the toast owns it by value.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Dispatch this toast to the CURRENT window's queue: the FOCUSED window's [`ToastQueue::for_window`]-registered
    /// queue when one exists, else the thread-local default installed
    /// via [`ToastQueue::install`] / [`install_thread_local_queue`].
    ///
    /// Returns `Err(ToastShowError::NoQueueInstalled)` only when NEITHER
    /// resolves (no focused-window registration and no thread-local
    /// queue). Single-window application code installs the thread-local
    /// queue once at startup (see `examples/todo/src/lib.rs`, which calls
    /// `Toast::success("Added").show()` from its form dialog's `applied()`
    /// subscriber).
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn show(self) -> Result<(), ToastShowError> {
        // WIDGETS.md §36 — "dispatch this toast to the CURRENT window's
        // queue". Multi-window resolution order:
        //
        // 1. The FOCUSED window's registered queue
        //    ([`ToastQueue::for_window`] + the platform's live focus
        //    tracking) — so in a multi-window app the toast surfaces in
        //    the window the user is actually working in.
        // 2. The thread-local default ([`ToastQueue::install`] /
        //    [`install_thread_local_queue`]) — the single-window
        //    ergonomic, and the fallback when the focused window has no
        //    dedicated queue (or no window holds focus).
        if let Some(focused) = openapp_platform::focused_window() {
            let per_window =
                TOAST_WINDOW_REGISTRY.with(|cell| cell.borrow().get(&focused).cloned());
            if let Some(queue) = per_window {
                queue.push(self);
                return Ok(());
            }
        }
        TOAST_QUEUE_TLS.with(|cell| {
            let queue = cell
                .borrow()
                .as_ref()
                .cloned()
                .ok_or(ToastShowError::NoQueueInstalled)?;
            queue.push(self);
            Ok(())
        })
    }

    /// Dispatch this toast to a SPECIFIC window's
    /// queue (multi-window apps; [`Self::show`] targets the current
    /// window's thread-local default).
    ///
    /// Resolves the per-window queue registered by
    /// [`ToastQueue::for_window`] under `window.id()`. When the window
    /// has no dedicated queue, falls back to the THREAD-LOCAL default
    /// queue only (best effort — for single-window apps the two are the
    /// same queue). Deliberately NOT [`Self::show`]'s focused-window
    /// resolution: a window-TARGETED toast must never land in a
    /// different (focused) window's queue. With neither installed the
    /// toast is dropped.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn show_in(self, window: &WindowHandle) {
        let per_window =
            TOAST_WINDOW_REGISTRY.with(|cell| cell.borrow().get(&window.id()).cloned());
        match per_window {
            Some(queue) => queue.push(self),
            None => {
                // Fall back to the THREAD-LOCAL default only —
                // deliberately NOT `self.show()`, whose focused-window
                // resolution could reroute this window-TARGETED toast
                // into a DIFFERENT (focused) window's queue.
                let tls = TOAST_QUEUE_TLS.with(|cell| cell.borrow().as_ref().cloned());
                if let Some(queue) = tls {
                    queue.push(self);
                }
            }
        }
    }
}

/// Error type for [`Toast::show`] when no thread-local queue is
/// installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastShowError {
    /// No [`ToastQueue`] is installed on the current thread.
    NoQueueInstalled,
}

impl std::fmt::Display for ToastShowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ToastShowError::NoQueueInstalled => {
                write!(
                    f,
                    "Toast::show called but no ToastQueue is installed on this thread; \
                     call install_thread_local_queue(...) at app startup"
                )
            }
        }
    }
}

impl std::error::Error for ToastShowError {}

// ─────────────────────────────────────────────────────────────────────
// DismissTimer — the hover-pause state machine
// ─────────────────────────────────────────────────────────────────────

/// Per-toast auto-dismiss state machine.
///
/// Three observable phases:
///
/// 1. **Running** — `last_resume_at = Some(...)`; `remaining` decreases
///    as wall-clock advances.
/// 2. **Paused (hover)** — `last_resume_at = None`; `remaining` is the
///    frozen residue captured at pointer-enter.
/// 3. **Resumed** — `last_resume_at = Some(now_at_pointer_leave)`;
///    `remaining` continues from the paused residue, NOT from the
///    full original duration.
///
/// Worked example: a 4s toast hovered
/// at t=2s → `remaining = 2s` at hover-enter. Pointer-leave at t=10s
/// → schedule dismissal at t=12s (10s + 2s residue).
#[derive(Debug, Clone)]
struct DismissTimer {
    /// Time left until dismissal IF the timer is currently running.
    /// When paused, this is the captured residue from the hover-enter
    /// moment.
    remaining: Duration,
    /// `Some(t)` while the timer is running — `t` is the wall-clock
    /// instant the timer last resumed (either at push time or at the
    /// most recent pointer-leave). `None` while the timer is paused
    /// (hover).
    last_resume_at: Option<Instant>,
}

impl DismissTimer {
    fn new(duration: Duration, now: Instant) -> Self {
        Self {
            remaining: duration,
            last_resume_at: Some(now),
        }
    }

    /// Returns `true` if the timer is paused (under hover).
    fn is_paused(&self) -> bool {
        self.last_resume_at.is_none()
    }

    /// Pause the timer (pointer-enter). Captures `elapsed = now -
    /// last_resume_at` and decrements `remaining` accordingly. No-op
    /// if already paused.
    fn pause(&mut self, now: Instant) {
        if let Some(resume_at) = self.last_resume_at.take() {
            let elapsed = now.saturating_duration_since(resume_at);
            self.remaining = self.remaining.saturating_sub(elapsed);
        }
    }

    /// Resume the timer (pointer-leave). Sets `last_resume_at = now`.
    /// No-op if already running.
    fn resume(&mut self, now: Instant) {
        if self.last_resume_at.is_none() {
            self.last_resume_at = Some(now);
        }
    }

    /// Returns `true` if the timer has expired AT `now` — i.e. the
    /// toast should be dismissed.
    ///
    /// While paused, always returns `false` regardless of how long
    /// the pause has lasted (this is the whole point of hover-pause).
    fn is_expired(&self, now: Instant) -> bool {
        match self.last_resume_at {
            None => false,
            Some(resume_at) => {
                let elapsed = now.saturating_duration_since(resume_at);
                elapsed >= self.remaining
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// ActiveToast — internal: visible toast + slide-in + timer state
// ─────────────────────────────────────────────────────────────────────

/// Plain domain state. The arena row owns the actual animation; this weak
/// observation cannot keep a retired row or its window registry alive.
struct ActiveToast {
    id: u64,
    toast: Toast,
    slide_start: Cell<f32>,
    slide_target: Cell<f32>,
    pinned_coordinate: Cell<Option<f32>>,
    slide: RefCell<Weak<Animated<f32>>>,
    timer: DismissTimer,
    hovered: bool,
}
impl ActiveToast {
    fn new(id: u64, toast: Toast, start: f32, target: f32, now: Instant) -> Self {
        let duration = toast.duration;
        if let Some(visible) = &toast.visible {
            visible.set(true);
        }
        Self {
            id,
            toast,
            slide_start: Cell::new(start),
            slide_target: Cell::new(target),
            pinned_coordinate: Cell::new(None),
            slide: RefCell::new(Weak::new()),
            timer: DismissTimer::new(duration, now),
            hovered: false,
        }
    }
    fn coordinate(&self) -> f32 {
        self.slide
            .borrow()
            .upgrade()
            .map(|track| track.value_signal().peek())
            .unwrap_or_else(|| {
                self.pinned_coordinate
                    .get()
                    .unwrap_or(self.slide_start.get())
            })
    }
    fn reanchor(&self, start: f32, target: f32, slide: (Duration, openapp_style::MotionEasing)) {
        self.slide_start.set(start);
        self.slide_target.set(target);
        self.pinned_coordinate.set(None);
        if let Some(track) = self.slide.borrow().upgrade() {
            track.snap_to(start);
            // w3-25: the `SlideIn` role (a motion track has no duration of its own).
            track.animate_to_with(target, slide);
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// ToastQueue — the per-window state container
// ─────────────────────────────────────────────────────────────────────

/// Per-window Toast queue. Holds up to `max_visible` toasts visible at
/// once (default 3); additional toasts queue in a
/// FIFO `VecDeque` and are promoted on visible-slot vacancy.
///
/// `ToastQueue` is a CHEAPLY-CLONABLE handle (`Rc<RefCell<...>>` shape)
/// — clones share the same backing state. Application code typically
/// holds one queue per window in its state struct and clones into event
/// handlers / signal-write callbacks that need to dispatch toasts.
///
/// # One presenting mount
///
/// A queue presents in ONE place. Mounting it — or any clone — again (a
/// second detached slot, or a remount whose new tree is built before the
/// old one is dropped) moves the presentation to the NEWEST mount: the
/// toasts, their expiry and Escape-to-dismiss follow it, and the earlier
/// mount goes empty. When the presenting mount unmounts, nothing presents
/// until the queue is mounted again. Give each window its own queue
/// ([`Self::for_window`]) to show toasts in several windows at once.
pub struct ToastQueue {
    inner: Rc<RefCell<ToastQueueInner>>,
    presentation: Option<ToastPresentation>,
    sizing: openapp_widget::LayoutStyle,
    /// The accessibility declaration of the queue's live-region container
    /// (`Accessible`), read once at insert. A clone carries it.
    ax: openapp_widget::AxDecl,
}
impl Clone for ToastQueue {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            presentation: None,
            sizing: self.sizing,
            ax: self.ax.clone(),
        }
    }
}

/// The shared accessibility builders for the toast region: rename it, or hide
/// a decorative region (the toasts' own alerts still announce).
impl openapp_widget::Accessible for ToastQueue {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}
struct ToastPresentation {
    rows: ForEach<u64>,
    revision: Signal<u64>,
    request: ReadSignal<Option<DeadlineRequest>>,
    generation: u64,
}
impl Drop for ToastQueue {
    fn drop(&mut self) {
        if let Some(presentation) = &self.presentation {
            let mut inner = self.inner.borrow_mut();
            if inner
                .mounted_revision
                .as_ref()
                .is_some_and(|(generation, _)| *generation == presentation.generation)
            {
                inner.mounted_revision = None;
                inner.viewport_captured = false;
            }
        }
    }
}

impl ToastQueueInner {
    /// Whether the mount minted with `generation` is the presenting one.
    fn presents(&self, generation: u64) -> bool {
        self.mounted_revision
            .as_ref()
            .is_some_and(|(current, _)| *current == generation)
    }
}

struct ToastQueueInner {
    max_visible: usize,
    visible: Vec<ActiveToast>,
    queued: VecDeque<Toast>,
    /// **overlay-node-lifecycle (a11y-airtight)** — monotonic allocator for
    /// each [`ActiveToast::id`]. Incremented once per constructed active toast
    /// (push into a free slot / promotion from the queue); never reused within
    /// a queue's lifetime, so a toast's AccessKit identity is unique + stable.
    next_toast_id: u64,
    /// Receiving window viewport, captured during structural placement.
    /// Push and promotion use it to seed each new slide plan.
    viewport_size: Size,
    /// The root's resolved spacing ramp, captured before structural placement.
    /// It supplies the stock toast margin and stacking gap.
    spacing: openapp_style::SpacingScale,
    revision: u64,
    next_mount_generation: u64,
    mounted_revision: Option<(u64, WeakSignal<u64>)>,
    /// The cascade's motion scale, captured beside
    /// [`Self::spacing`] on the root's resolved layout pass: a toast slides in
    /// over its `SlideIn` role. The stock scale until the first pass.
    motion: openapp_style::MotionScale,
    /// Has a REAL (non-degenerate) viewport ever been captured?
    ///
    /// `false` from construction until the first
    /// [`ToastQueue::set_viewport_size`] with a positive width. A `push`
    /// made while this is `false` — the "toast seeded before the app has a
    /// window", e.g. `ToastQueue::new(); queue.push(..); WidgetApp::new(..)`
    /// — computed its slide endpoints from a `0 × 0` viewport, i.e. from
    /// `vw = 0`, which for the trailing anchors is `start = 0`,
    /// `target = -TOAST_WIDTH - TOAST_MARGIN`: a slide that ends FULLY
    /// OFF-SCREEN. The first real capture re-anchors those toasts (see
    /// [`ToastQueueInner::reanchor_visible_slides`]).
    viewport_captured: bool,
    /// The queue's anchor position. Default
    /// [`ToastPosition::BottomTrailing`]; set via
    /// [`ToastQueue::position`]. Drives slot stacking, the slide-in
    /// entry axis, paint, and the hover / press hit-tests.
    position: ToastPosition,
}

impl ToastQueue {
    /// Default maximum visible toast count — 3.
    pub const DEFAULT_MAX_VISIBLE: usize = 3;
    /// The per-toast width in logical pixels a wide enough window grants; a
    /// narrower window gives the pill its width less the toast margin each
    /// side.
    pub const TOAST_WIDTH: f32 = 320.0;
    /// Default per-toast height in logical pixels.
    pub const TOAST_HEIGHT: f32 = 56.0;

    /// Construct a fresh queue with the default `max_visible = 3`.
    pub fn new() -> Self {
        Self::with_max_visible(Self::DEFAULT_MAX_VISIBLE)
    }

    /// Construct a fresh queue with a custom `max_visible` cap.
    pub fn with_max_visible(max_visible: usize) -> Self {
        Self {
            inner: Rc::new(RefCell::new(ToastQueueInner {
                max_visible,
                visible: Vec::with_capacity(max_visible),
                queued: VecDeque::new(),
                next_toast_id: 0,
                viewport_size: Size {
                    width: 0.0,
                    height: 0.0,
                },
                spacing: openapp_style::SpacingScale::baseline(),
                motion: openapp_style::MotionScale::baseline(),
                viewport_captured: false,
                revision: 0,
                next_mount_generation: 0,
                mounted_revision: None,
                position: ToastPosition::default(),
            })),
            presentation: None,
            sizing: openapp_widget::LayoutStyle::default()
                .with_width(openapp_widget::Dimension::Percent(1.0))
                .with_height(openapp_widget::Dimension::Percent(1.0)),
            ax: openapp_widget::AxDecl::default(),
        }
    }

    /// Construct the per-window queue manager for a
    /// specific window, registering it in the per-thread window→queue
    /// registry so [`Toast::show_in`] can resolve it. Apps call this
    /// once per window; a repeat call for the same window
    /// replaces the prior registration.
    ///
    /// The returned handle and the registered handle share the same
    /// backing state (`ToastQueue` is a cheaply-clonable `Rc` handle),
    /// so chaining [`Self::position`] / [`Self::install`] after
    /// `for_window` configures the registered queue too.
    ///
    /// # Lifecycle
    ///
    /// Registration makes the queue REACHABLE for [`Toast::show_in`];
    /// painting / ticking still requires mounting the queue in that window,
    /// as for any queue — a registered-but-never-driven queue accumulates
    /// toasts that never paint or expire. A window opened after startup
    /// mounts it with `WidgetApp::with_per_window_detached(ToastQueue::for_window)`,
    /// which builds and mounts one queue per window as it opens; the app's
    /// own window, before the app runs, with
    /// `app.with_detached(window, OverlayOrigin::Window, move || queue)`.
    /// When the window is torn down (OS close or
    /// programmatic close), the platform's window-close observer
    /// fan-out evicts the registration automatically; re-registering
    /// the same `WindowId` before that replaces it.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn for_window(window: &WindowHandle) -> Self {
        // Multi-window lifecycle: evict this registration when the
        // window is torn down (idempotent by fn pointer — cheap to
        // re-run on every for_window call).
        openapp_platform::__private::register_window_close_hook(toast_window_close_observer);
        let queue = Self::new();
        TOAST_WINDOW_REGISTRY.with(|cell| {
            cell.borrow_mut().insert(window.id(), queue.clone());
        });
        queue
    }

    /// Set the queue's anchor position (default
    /// [`ToastPosition::BottomTrailing`]). Consuming builder, chained
    /// off [`Self::new`] / [`Self::for_window`] during App setup.
    ///
    /// Repositioning an ALREADY-SLIDING queue is not supported: toasts
    /// visible at the time of the call keep the slide endpoints they
    /// were pushed with (set the position before the first push).
    pub fn position(self, position: ToastPosition) -> Self {
        let changed = {
            let mut inner = self.inner.borrow_mut();
            let changed = inner.position != position;
            inner.position = position;
            changed
        };
        if changed {
            self.notify();
        }
        self
    }

    /// Install this queue as the current thread's
    /// default (the queue [`Toast::show`] and the [`toast`] free
    /// function dispatch to). Consuming-builder terminal, equivalent to
    /// the free function [`install_thread_local_queue`]:
    /// `ToastQueue::new().position(...).install()`.
    pub fn install(self) {
        install_thread_local_queue(self);
    }

    /// Number of toasts currently visible (in the slot set).
    pub fn visible_count(&self) -> usize {
        self.inner.borrow().visible.len()
    }

    /// Number of toasts currently queued (awaiting promotion).
    pub fn queued_count(&self) -> usize {
        self.inner.borrow().queued.len()
    }

    /// Maximum visible toast count.
    pub fn max_visible(&self) -> usize {
        self.inner.borrow().max_visible
    }

    /// Update the viewport size — called by the application's per-frame
    /// hook (typically right before [`Self::paint`]). The size is
    /// captured so subsequent [`Self::push`] calls can compute slide-in
    /// start / target X coordinates.
    ///
    /// **First-capture re-anchor (pre-viewport push).** A toast pushed
    /// BEFORE any viewport was ever captured — `ToastQueue::new()`,
    /// `queue.push(..)`, then `app.with_detached(app_window, OverlayOrigin::Window, move || queue)`, the
    /// "seed a toast at startup" ordering — computed its slide endpoints from
    /// the `0 × 0` construction viewport, i.e. from `vw = 0`. For the trailing
    /// anchors that is `start = 0`, `target = -TOAST_WIDTH - TOAST_MARGIN`: a
    /// slide that ends FULLY OFF-SCREEN, so the toast is never seen.
    ///
    /// So the FIRST capture of a real (positive-width) viewport re-anchors
    /// every already-visible toast onto endpoints computed from THAT viewport
    /// and re-launches its slide. Later captures — a window resize — do NOT
    /// re-anchor: a visible toast keeps the endpoints it was pushed with,
    /// matching the documented [`Self::position`] behavior and leaving every
    /// post-first-frame push byte-identical to before.
    pub fn set_viewport_size(&self, size: Size) {
        let changed = {
            let mut inner = self.inner.borrow_mut();
            let changed = inner.viewport_size != size;
            let first_real_capture = !inner.viewport_captured && size.width > 0.0;
            inner.viewport_size = size;
            if first_real_capture {
                inner.viewport_captured = true;
                inner.reanchor_visible_slides();
            }
            changed || first_real_capture
        };
        if changed {
            self.notify();
        }
    }

    fn notify(&self) {
        let update = {
            let mut inner = self.inner.borrow_mut();
            inner.revision = inner.revision.wrapping_add(1);
            inner
                .mounted_revision
                .as_ref()
                .and_then(|(_, sink)| sink.upgrade())
                .map(|signal| (signal, inner.revision))
        };
        if let Some((signal, revision)) = update {
            signal.set(revision);
        }
    }

    /// Whether this mounted presenter is the queue's presenting mount (see
    /// the type docs); `false` for an unmounted handle or a displaced mount.
    fn is_presenting(&self) -> bool {
        self.presentation
            .as_ref()
            .is_some_and(|presentation| self.inner.borrow().presents(presentation.generation))
    }

    fn deadline(&self) -> Option<DeadlineRequest> {
        self.inner
            .borrow()
            .visible
            .iter()
            .filter_map(|active| {
                let at = active
                    .timer
                    .last_resume_at?
                    .checked_add(active.timer.remaining)?;
                Some(DeadlineRequest::new(active.id, at))
            })
            .min_by_key(|request| request.at)
    }

    /// Push a toast onto the queue.
    ///
    /// If a visible slot is free (`visible_count() < max_visible`),
    /// the toast becomes immediately visible and its slide-in animation
    /// starts. Otherwise the toast is appended to the FIFO `queued`
    /// `VecDeque` and is promoted when a visible-slot vacancy opens.
    ///
    /// Uses `Instant::now()` for the timer start. For deterministic
    /// tests use [`Self::push_at`].
    pub fn push(&self, toast: Toast) {
        self.push_at(toast, openapp_platform::clock::now());
    }

    /// Test-friendly variant of [`Self::push`] that accepts an explicit
    /// `Instant` for the dismiss-timer baseline.
    pub fn push_at(&self, toast: Toast, now: Instant) {
        let mut inner = self.inner.borrow_mut();
        if inner.visible.len() < inner.max_visible {
            // The toast enters the NEXT slot (append position).
            let (start, target) = inner.slide_endpoints(inner.visible.len());
            let id = inner.next_toast_id;
            inner.next_toast_id += 1;
            let active = ActiveToast::new(id, toast, start, target, now);
            inner.visible.push(active);
        } else {
            inner.queued.push_back(toast);
        }
        drop(inner);
        self.notify();
    }

    /// Programmatically dismiss the visible toast at `idx` (a no-op if
    /// `idx` is out of bounds). The next queued toast is promoted into
    /// the freed slot, and the dismissed toast's bound [`Toast::visible`]
    /// Signal is written `false` after the internal borrow is released.
    pub fn dismiss(&self, idx: usize) {
        let removed = self
            .inner
            .borrow_mut()
            .dismiss_at(idx, openapp_platform::clock::now());
        let changed = removed.is_some();
        Self::mark_dismissed(removed);
        if changed {
            self.notify();
        }
    }

    // Escape and the deterministic witnesses use dismiss_most_recent_at with
    // the clock instant supplied by their caller.

    /// Esc dismisses the most recent toast. The most
    /// recent is the LAST visible slot (both [`Self::push`] and the
    /// queued-promotion path append). Returns `true` if a toast was
    /// dismissed (the caller consumes the Escape), `false` when no
    /// toast is visible (the Escape flows onward).
    ///
    /// `now` supplies the explicit promotion baseline for the injected clock.
    pub fn dismiss_most_recent_at(&self, now: Instant) -> bool {
        let removed = {
            let mut inner = self.inner.borrow_mut();
            match inner.visible.len() {
                0 => None,
                n => inner.dismiss_at(n - 1, now),
            }
        };
        let dismissed = removed.is_some();
        Self::mark_dismissed(removed);
        if dismissed {
            self.notify();
        }
        dismissed
    }

    /// Write a dismissed toast's bound [`Toast::visible`] Signal `false` (if
    /// bound) and drop its [`ActiveToast`] state. Callers pass the
    /// [`ToastQueueInner::dismiss_at`] return value AFTER releasing the
    /// inner borrow, so the falling edge is observed (at the flush) with the
    /// queue borrow-free — an `effect` on it may push new toasts / dismiss
    /// others without a `RefCell` re-entrancy panic.
    fn mark_dismissed(removed: Option<ActiveToast>) {
        if let Some(active) = removed {
            if let Some(visible) = active.toast.visible.as_ref() {
                visible.set(false);
            }
            // Row retirement owns the animation; only domain data drops here.
        }
    }

    /// Tick the queue: drain expired toasts and promote queued toasts
    /// into freed visible slots.
    ///
    /// Explicit domain-clock drive for callers with their own clock. Mounted
    /// presentation uses its bound one-shot deadline, not per-frame polling.
    /// For deterministic inputs use [`Self::tick_at`].
    pub fn tick(&self) {
        self.tick_at(openapp_platform::clock::now());
    }

    /// Test-friendly variant of [`Self::tick`] that accepts an explicit
    /// `Instant`.
    pub fn tick_at(&self, now: Instant) {
        // Collect the expired toasts under the borrow; write their bound
        // `visible` Signals AFTER releasing it (the observer effects run at
        // the flush, borrow-free, and may push new toasts).
        let mut removed_toasts = Vec::new();
        {
            let mut inner = self.inner.borrow_mut();
            // Drain expired toasts. Walk visible in reverse so removals
            // don't shift indices we still need to inspect.
            let mut i = inner.visible.len();
            while i > 0 {
                i -= 1;
                let expired = inner.visible[i].timer.is_expired(now);
                if expired {
                    if let Some(removed) = inner.dismiss_at(i, now) {
                        removed_toasts.push(removed);
                    }
                }
            }
        }
        // The drain walked indices high -> low, so reverse to fire the
        // handlers in push (display) order, oldest first.
        let changed = !removed_toasts.is_empty();
        for removed in removed_toasts.into_iter().rev() {
            Self::mark_dismissed(Some(removed));
        }
        if changed {
            self.notify();
        }
    }

    /// Notify the queue that the pointer entered the visible toast at
    /// `idx`. Pauses the dismiss timer (hover-pause state machine
    /// entry).
    ///
    /// Uses [`Instant::now`]; for deterministic tests use
    /// [`Self::set_hover_at`].
    pub fn set_hover(&self, idx: usize, hovered: bool) {
        self.set_hover_at(idx, hovered, openapp_platform::clock::now());
    }

    /// Test-friendly variant of [`Self::set_hover`] that accepts an
    /// explicit `Instant` for the pause / resume edge.
    pub fn set_hover_at(&self, idx: usize, hovered: bool, now: Instant) {
        let changed = {
            let mut inner = self.inner.borrow_mut();
            inner.visible.get_mut(idx).is_some_and(|active| {
                if active.hovered == hovered {
                    return false;
                }
                if hovered {
                    active.timer.pause(now);
                } else {
                    active.timer.resume(now);
                }
                active.hovered = hovered;
                true
            })
        };
        if changed {
            self.notify();
        }
    }

    fn hover_id_at(&self, id: u64, hovered: bool, now: Instant) {
        let index = self
            .inner
            .borrow()
            .visible
            .iter()
            .position(|active| active.id == id);
        if let Some(index) = index {
            self.set_hover_at(index, hovered, now);
        }
    }

    fn activate_id_at(&self, id: u64, now: Instant) {
        let removed = {
            let mut inner = self.inner.borrow_mut();
            let index = inner.visible.iter().position(|active| active.id == id);
            index.and_then(|index| inner.dismiss_at(index, now))
        };
        if let Some(active) = removed.as_ref() {
            active.toast.action_activated.fire(());
        }
        let changed = removed.is_some();
        Self::mark_dismissed(removed);
        if changed {
            self.notify();
        }
    }

    /// Returns the current slide-in `t` value (0..1) for the visible
    /// toast at `idx`. Returns `None` if `idx` is out of bounds.
    ///
    /// `t = (current_x - start_x) / (target_x - start_x)` derived from
    /// the slide-in animated signal value. Used by V-22 goldens to
    /// pin the canonical slide-in midpoint and the diagnostic /
    /// mechanism-witness tests to assert pause-on-occluded preserves
    /// `t`.
    pub fn slide_in_value(&self, idx: usize) -> Option<f32> {
        let inner = self.inner.borrow();
        inner.visible.get(idx).map(ActiveToast::coordinate)
    }

    /// Pin an animation coordinate for deterministic paint fixtures. Geometry
    /// still has to be prepared afterwards, exactly as in the runtime lifecycle.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn pin_slide_coordinate_for_test(&self, idx: usize, coordinate: f32) {
        if let Some(active) = self.inner.borrow().visible.get(idx) {
            active.pinned_coordinate.set(Some(coordinate));
            if let Some(track) = active.slide.borrow().upgrade() {
                track.snap_to(coordinate);
            }
        }
    }

    /// Returns the start and target of the slide-in coordinate for the
    /// visible toast at `idx` (the left-edge X for trailing/leading
    /// anchors; the offset-from-rest Y for center anchors). Diagnostic
    /// accessor used by tests to convert the raw signal value into a
    /// normalized `t ∈ [0,1]`.
    pub fn slide_in_endpoints(&self, idx: usize) -> Option<(f32, f32)> {
        let inner = self.inner.borrow();
        if idx >= inner.visible.len() {
            return None;
        }
        Some(inner.slide_endpoints(idx))
    }

    /// Returns `true` if the dismiss timer for the visible toast at
    /// `idx` is paused (under hover). Used by the hover-pause
    /// mechanism-witness test.
    pub fn is_paused(&self, idx: usize) -> bool {
        let inner = self.inner.borrow();
        inner
            .visible
            .get(idx)
            .map(|a| a.timer.is_paused())
            .unwrap_or(false)
    }

    /// Returns the remaining duration on the dismiss timer for the
    /// visible toast at `idx`. Diagnostic accessor used by the
    /// hover-pause mechanism-witness test.
    pub fn remaining(&self, idx: usize) -> Option<Duration> {
        let inner = self.inner.borrow();
        inner.visible.get(idx).map(|a| a.timer.remaining)
    }

    /// Returns the message string of the visible toast at `idx`.
    /// Diagnostic accessor used by tests + the V-23 user-binary smoke
    /// to assert "did the right toast surface from this user action".
    pub fn message_at(&self, idx: usize) -> Option<String> {
        let inner = self.inner.borrow();
        inner.visible.get(idx).map(|a| a.toast.message.peek())
    }

    /// Returns the severity of the visible toast at `idx`. Diagnostic
    /// accessor: did the right toast surface from a user action.
    pub fn severity_at(&self, idx: usize) -> Option<Severity> {
        let inner = self.inner.borrow();
        inner.visible.get(idx).map(|a| a.toast.severity)
    }

    fn ax_node_for(active: &ActiveToast) -> openapp_widget::AccessibilityNode {
        openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Alert)
            .with_name(Some(active.toast.message.peek()))
            .with_state(openapp_widget::AxState::default().with_live_region(Some(
                match active.toast.severity {
                    Severity::Error => openapp_a11y::AxLiveRegion::Assertive,
                    _ => openapp_a11y::AxLiveRegion::Polite,
                },
            )))
    }
}

impl Default for ToastQueue {
    fn default() -> Self {
        Self::new()
    }
}

// The queue is the ordinary detached root; ForEach supplies identity and
// rebuild ownership, while this root supplies the six-anchor geometry.
impl Renderable for ToastQueue {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Sizable for ToastQueue {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for ToastQueue {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ToastQueue"
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        assert!(
            self.presentation.is_none(),
            "ToastQueue presentation registered twice"
        );
        // The newest mount presents (see the type docs): take the presentation
        // over from a still-live earlier mount and wake it so it empties.
        let (revision, generation, displaced) = {
            let mut inner = self.inner.borrow_mut();
            let displaced = inner
                .mounted_revision
                .take()
                .and_then(|(_, sink)| sink.upgrade());
            let revision = Signal::new(inner.revision);
            let generation = inner.next_mount_generation;
            inner.next_mount_generation = inner
                .next_mount_generation
                .checked_add(1)
                .expect("toast mount generation exhausted");
            inner.mounted_revision = Some((generation, revision.downgrade()));
            (revision, generation, displaced)
        };
        if let Some(displaced) = displaced {
            displaced.set(displaced.peek().wrapping_add(1));
        }
        let items_queue = self.clone();
        let items_revision = revision.clone();
        let view_queue = self.clone();
        let mut rows = openapp_widget::for_each(
            move || {
                let _ = items_revision.get();
                let inner = items_queue.inner.borrow();
                if !inner.presents(generation) {
                    return Vec::new();
                }
                inner
                    .visible
                    .iter()
                    .map(|active| active.id)
                    .collect::<Vec<_>>()
            },
            |id: &u64| *id,
            move |id: &u64| ToastRow::new(view_queue.clone(), *id),
        );
        rows.register_children(arena);
        let request_queue = self.clone();
        let request_revision = revision.clone();
        let request = derived(move || {
            let _ = request_revision.get();
            if !request_queue.inner.borrow().presents(generation) {
                return None;
            }
            request_queue.deadline()
        });
        self.presentation = Some(ToastPresentation {
            rows,
            revision,
            request,
            generation,
        });
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(presentation) = &self.presentation {
            presentation.rows.children(out);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        if let Some(presentation) = &mut self.presentation {
            presentation.rows.forget_child(id);
        }
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        let presentation = self
            .presentation
            .as_ref()
            .expect("registered toast presentation");
        presentation.rows.mount(mount);
        let queue = self.clone();
        mount.deadline(presentation.request.clone(), move |now| queue.tick_at(now));
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        if let Some(presentation) = &self.presentation {
            let _ = presentation.revision.get();
        }
        self.inner.borrow_mut().spacing = theme.spacing.clone();
        // Card `w3-25` — the motion scale rides the same capture.
        self.inner.borrow_mut().motion = theme.motion;
        self.layout_style()
    }
    fn mapping(&self) -> Mapping {
        Mapping::new().hit_self(false)
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        let mut rows = Vec::new();
        self.children(&mut rows);
        Some(openapp_widget::ContentFloor::sequence(
            openapp_widget::FlexDirection::Column,
            openapp_style::defaults::toast_spacing(&self.inner.borrow().spacing),
            openapp_widget::FloorAxes::Both,
            rows,
        ))
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        direction: LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        size: Size,
        solved: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        // Only the presenting mount owns the queue's viewport: a displaced
        // mount in another window must not overwrite it.
        if self.is_presenting() {
            self.set_viewport_size(size);
        }
        let mut ids = Vec::new();
        self.children(&mut ids);
        let inner = self.inner.borrow();
        let viewport = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO,
            size,
        };
        let children = ids
            .into_iter()
            .zip(inner.visible.iter())
            .enumerate()
            .map(|(index, (id, active))| {
                assert!(
                    solved.iter().any(|child| child.id == id),
                    "a toast row must participate in the ordinary solve"
                );
                // toast_rect remains the one pill position. The ordinary padded
                // row reserves the queue's true outer inset in its measured box.
                let pill = inner.toast_rect(index, active.slide_target.get(), viewport);
                let padding = inner.row_padding(index);
                let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                        pill.origin.x - padding.left,
                        pill.origin.y - padding.top,
                    ),
                    size: openapp_geo::ContentInsets::new(padding).expand(pill.size),
                };
                openapp_widget::StructuralChildPlacement::visual(
                    id,
                    direction.visual(viewport, rect),
                    false,
                )
            })
            .collect();
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(size))
    }
    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        use openapp_platform::{EventResult, Key, Modifiers, UiEvent};
        if matches!(event, UiEvent::KeyDown { key: Key::Escape, modifiers, repeat: false } if *modifiers == Modifiers::NONE)
            && self.is_presenting()
            && self.dismiss_most_recent_at(openapp_platform::clock::now())
        {
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // A displaced mount is no toast region; reading the mount revision
        // republishes this node when the presentation moves. An unmounted
        // queue still answers (the runtime reads the layer name at install).
        if let Some(presentation) = &self.presentation {
            let _ = presentation.revision.get();
            if !self.is_presenting() {
                return None;
            }
        }
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Generic).with_name(Some(
                crate::collection_a11y::ax_readout(crate::bundled_i18n::tr!(
                    "toast-overlay-container-label"
                )),
            )),
        )
    }
}

impl openapp_widget::__private::WidgetProbes for ToastQueue {
    fn as_rebuildable(&self) -> Option<&dyn openapp_widget::Rebuildable> {
        openapp_widget::__private::WidgetProbes::as_rebuildable(&self.presentation.as_ref()?.rows)
    }
}

/// One retained key owns the receiving-window animation and one real pill.
/// The structural root places its resting frame; Mapping moves its child.
struct ToastRow {
    track: Rc<Animated<f32>>,
    queue: ToastQueue,
    id: u64,
    pill: ChildSlot<ToastPill>,
    sizing: openapp_widget::LayoutStyle,
}
impl ToastRow {
    fn new(queue: ToastQueue, id: u64) -> Self {
        let (start, target, pinned, slide) = {
            let inner = queue.inner.borrow();
            let active = inner
                .visible
                .iter()
                .find(|active| active.id == id)
                .expect("live keyed toast");
            (
                active.slide_start.get(),
                active.slide_target.get(),
                active.pinned_coordinate.get(),
                inner.slide_motion(),
            )
        };
        // Card `w3-25` — the slide reads the `SlideIn` motion role of the root's cascade.
        let track = Rc::new(motion_animated(start));
        if let Some(coordinate) = pinned {
            track.snap_to(coordinate);
        } else {
            track.animate_to_with(target, slide);
        }
        if let Some(active) = queue
            .inner
            .borrow()
            .visible
            .iter()
            .find(|active| active.id == id)
        {
            *active.slide.borrow_mut() = Rc::downgrade(&track);
        }
        let pill = ChildSlot::deferred(ToastPill {
            queue: queue.clone(),
            id,
            bounds: GeometryBounds::default(),
            hover_effect: RefCell::new(None),
            sizing: pill_style(),
            action: std::cell::Cell::new(None),
            action_hovered: Signal::new(false),
        });
        Self {
            track,
            queue,
            id,
            pill,
            sizing: openapp_widget::LayoutStyle::default(),
        }
    }
    fn padding(&self) -> openapp_geo::Insets {
        // A row's first/last status changes when a visible neighbor leaves or
        // arrives. Read the existing mount revision under this row's layout
        // tracking, so the normal reconcile refreshes its padding immediately.
        let revision = self
            .queue
            .inner
            .borrow()
            .mounted_revision
            .as_ref()
            .and_then(|(_, source)| source.upgrade());
        if let Some(revision) = revision {
            let _ = revision.get();
        }
        let inner = self.queue.inner.borrow();
        inner
            .visible
            .iter()
            .position(|active| active.id == self.id)
            .map_or(openapp_geo::Insets::ZERO, |index| inner.row_padding(index))
    }
}
fn pill_size() -> Size {
    Size {
        width: ToastQueue::TOAST_WIDTH,
        height: ToastQueue::TOAST_HEIGHT,
    }
}
fn pill_size_for_width(width: Option<f32>) -> Size {
    let mut size = pill_size();
    if let Some(width) = width {
        size.width = size.width.min(width.max(0.0));
    }
    size
}
fn pill_style() -> openapp_widget::LayoutStyle {
    // Auto width keeps the connected measure shrinkable inside the row's padding.
    // A definite width would suppress flex shrink; a no-hook leaf would impose
    // a full-viewport floor before the padded row's content width is known.
    openapp_widget::LayoutStyle::default()
        .with_height(openapp_widget::Dimension::Px(ToastQueue::TOAST_HEIGHT))
}
impl Renderable for ToastRow {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Sizable for ToastRow {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for ToastRow {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ToastRow"
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.pill.realize(arena);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.pill.id() {
            out.push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.pill.forget(id);
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // One ordinary in-flow child. Taffy's border-box includes these bands
        // once; its natural extent is the actual pill plus the outer edges.
        Some(
            openapp_widget::TaffyStyleContribution::flex(openapp_widget::FlexDirection::Row)
                .with_padding(self.padding())
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
    fn mapping(&self) -> Mapping {
        let queue = self.queue.clone();
        let id = self.id;
        let plan = MappingValue::computed(move |_| {
            let inner = queue.inner.borrow();
            let target = inner
                .visible
                .iter()
                .find(|active| active.id == id)
                .map_or(0.0, |active| active.slide_target.get());
            (target, inner.position)
        });
        let transform = MappingValue::<f32>::from(self.track.value_signal())
            .zip(plan)
            .with_direction(|(coordinate, (target, position)), direction| {
                let delta = coordinate - target;
                if position.is_center() {
                    Affine::translate(0.0, if position.is_top() { -delta } else { delta })
                } else {
                    Affine::translate(if direction.is_rtl() { -delta } else { delta }, 0.0)
                }
            });
        Mapping::new().hit_self(false).transform(transform)
    }
}

struct ToastPill {
    queue: ToastQueue,
    id: u64,
    bounds: GeometryBounds,
    hover_effect: RefCell<Option<EffectHandle>>,
    sizing: openapp_widget::LayoutStyle,
    /// The action part as last measured under the pill's
    /// cascade (`layout_style_resolved`, before any input or paint); `None`
    /// when the toast carries no action.
    action: std::cell::Cell<Option<ActionPart>>,
    /// The pointer is over the action part (its scoped hover wash).
    action_hovered: Signal<bool>,
}

/// A toast's action, a button-like PART: the label's row
/// under the part's typography (the type × the density), the button's
/// horizontal padding either side, a gutter from the content edge. Its hit
/// zone IS its painted rect.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ActionPart {
    /// The label's resolved type size.
    font: f32,
    /// The part's width: the label's advance + the padding either side.
    width: f32,
    /// The part's height: the label's row pitch.
    height: f32,
    /// The gap between the part and the content's trailing edge (and between
    /// the message and the part).
    gutter: f32,
    /// The toast's insets (the content box the part sits in).
    insets: openapp_geo::BoxInsets,
}

impl ActionPart {
    fn measure(toast: &Toast, cascade: &openapp_style::ComputedStyle) -> Option<Self> {
        let label = toast.action_label.as_ref()?.get();
        let row = crate::typography::row(
            cascade,
            cascade.type_scale.body,
            crate::typography::RowType::Part(&toast.action_part),
        );
        let advance = crate::typography::paragraph_with_options(
            cascade,
            &label,
            row.font,
            // The advance does not depend on the ink.
            openapp_paint::Color::default(),
            f32::INFINITY,
            openapp_text::ParagraphOptions::default().with_max_lines(Some(1)),
            crate::typography::MEASURE_FALLBACK,
        );
        let advance = openapp_paint::Paragraph::intrinsic_size(&advance).width;
        let padding = openapp_style::defaults::button_padding(
            &cascade.spacing,
            openapp_style::ControlSize::Small,
        );
        Some(Self {
            font: row.font,
            width: advance + padding.left + padding.right,
            height: row.pitch,
            gutter: openapp_style::defaults::toast_glyph_gutter(&cascade.spacing),
            insets: toast.card_style.box_insets(
                openapp_geo::Insets::ZERO,
                openapp_style::Border::NONE,
                &cascade.spacing,
            ),
        })
    }

    /// The part in the pill's LOGICAL content box (mirror through `visual`).
    fn rect(&self, pill: SpaceRect<Local>) -> SpaceRect<Local> {
        let content = self.insets.content_rect(pill);
        SpaceRect::new(
            content.origin.x + content.size.width - self.gutter - self.width,
            content.origin.y + (content.size.height - self.height) * 0.5,
            self.width,
            self.height,
        )
    }
}

impl ToastPill {
    /// The action part's VISUAL rect in the pill's local space.
    fn action_rect(&self) -> Option<SpaceRect<Local>> {
        let part = self.action.get()?;
        let bounds = self.bounds.local()?;
        Some(
            self.bounds.to_local_rect(
                self.bounds
                    .to_committed_visual_rect(self.bounds.visual(bounds, part.rect(bounds))),
            ),
        )
    }

    fn action_at_local(&self, point: SpacePoint<Local>) -> bool {
        self.action_rect().is_some_and(|rect| rect.contains(point))
    }
}
impl Renderable for ToastPill {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let inner = self.queue.inner.borrow();
        let Some(active) = inner.visible.iter().find(|active| active.id == self.id) else {
            return;
        };
        let states = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let part = self
            .action
            .get()
            .or_else(|| ActionPart::measure(&active.toast, &ctx.theme));
        paint_one_toast(
            ctx,
            &self.bounds,
            bounds,
            active,
            states,
            part,
            self.action_hovered.get(),
        );
    }
}
impl openapp_widget::Sizable for ToastPill {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl ToastPill {
    fn apply_ax_item(&self, _key: u64, action: openapp_a11y::AxItemAction) {
        if let openapp_a11y::AxItemAction::Click = action {
            self.queue
                .activate_id_at(self.id, openapp_platform::clock::now());
        }
    }
}

impl Widget for ToastPill {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::Click))
    }

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input: openapp_widget::MeasureInput| {
            let size = pill_size_for_width(input.width);
            openapp_widget::Measured::new(Size {
                width: size.width,
                height: size.height,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ToastPill"
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        // Card `w7-01b1` — measure the action part under the pill's cascade
        // (the label read live: a language change re-lays it), before any
        // input or paint reads it.
        let part = self
            .queue
            .inner
            .borrow()
            .visible
            .iter()
            .find(|active| active.id == self.id)
            .and_then(|active| ActionPart::measure(&active.toast, cascade));
        self.action.set(part);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }
    fn geometry(&self) -> Option<GeometryMount> {
        Some(GeometryMount::bounds(&self.bounds))
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let states = mount
            .arena()
            .pseudo_state_source(mount.widget_id())
            .expect("mounted pill states");
        let action_hovered = self.action_hovered.clone();
        let weak = Rc::downgrade(&self.queue.inner);
        let sizing = self.queue.sizing;
        let id = self.id;
        let hover_effect = guarded_effect(move || {
            let hovered = states.get() & openapp_widget::pseudo::HOVER != 0;
            // The part's wash follows the pill's hover out (no read of the
            // part flag here: this effect only clears it).
            if !hovered {
                action_hovered.set_if_changed(false);
            }
            if let Some(inner) = weak.upgrade() {
                let queue = ToastQueue {
                    inner,
                    presentation: None,
                    sizing,
                    ax: openapp_widget::AxDecl::default(),
                };
                queue.hover_id_at(id, hovered, openapp_platform::clock::now());
            }
        });
        *self.hover_effect.borrow_mut() = Some(hover_effect);
    }
    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_geo::CursorIcon> {
        Some(if self.action_at_local(local_pos) {
            openapp_geo::CursorIcon::Pointer
        } else {
            openapp_geo::CursorIcon::Default
        })
    }
    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        use openapp_platform::{EventResult, MouseButton, UiEvent};
        match event {
            UiEvent::MouseMove { pos, .. } => {
                let over = self.action_at_local(self.bounds.to_local(*pos));
                if self.action_hovered.peek() != over {
                    self.action_hovered.set(over);
                }
                EventResult::Ignored
            }
            UiEvent::MouseDown { pos, button, .. } => {
                if *button == MouseButton::Left && self.action_at_local(self.bounds.to_local(*pos))
                {
                    self.queue
                        .activate_id_at(self.id, openapp_platform::clock::now());
                }
                EventResult::Handled
            }
            UiEvent::MouseUp { .. } => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.queue
            .inner
            .borrow()
            .visible
            .iter()
            .find(|active| active.id == self.id)
            .map(ToastQueue::ax_node_for)
    }
    /// The action is published as a Button item of the
    /// toast's Alert, named by its label (read live in the tracked publish)
    /// and framed by its painted part.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        self.accessibility()?;
        let inner = self.queue.inner.borrow();
        let active = inner.visible.iter().find(|active| active.id == self.id)?;
        let label = active.toast.action_label.as_ref()?.peek();
        let frame = self.bounds.local()?;
        let rect = self.action_rect()?;
        let item = openapp_a11y::AxItem::new(
            0,
            0,
            crate::collection_a11y::item_node_full(
                openapp_a11y::AxRole::Button,
                Some(label).filter(|l| !l.is_empty()),
                false,
                None,
                None,
            ),
        )
        .with_rect(crate::collection_a11y::item_rect_local(frame, rect));
        Some(openapp_a11y::AxItemCollection::new(1, vec![item]))
    }

    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.queue
            .inner
            .borrow()
            .visible
            .iter()
            .find(|active| active.id == self.id)
            .map_or(openapp_geo::Insets::ZERO, |active| {
                active
                    .toast
                    .card_style
                    .overflow(openapp_paint::Shadow::NONE)
            })
    }
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.queue
            .inner
            .borrow()
            .visible
            .iter()
            .find(|active| active.id == self.id)
            .map_or(openapp_geo::Insets::ZERO, |active| {
                active.toast.card_style.ink_overflow()
            })
    }
}

impl ToastQueueInner {
    /// A toast's slide in: the `SlideIn` motion role.
    fn slide_motion(&self) -> (Duration, openapp_style::MotionEasing) {
        openapp_style::defaults::motion(&self.motion, openapp_style::defaults::MotionRole::SlideIn)
    }

    /// Compute the slide-in (start, target) coordinates along the
    /// queue's entry axis from the captured viewport size + anchor
    /// position (a toast slides in from the queue's anchor
    /// edge):
    ///
    /// - **Trailing anchors** (the default): the coordinate is the
    ///   toast's left-edge X — start fully off-screen-right (left edge
    ///   AT the window right), rest so the right edge sits at
    ///   `vw - TOAST_MARGIN`.
    /// - **Leading anchors**: mirrored — start fully off-screen-left,
    ///   rest at `TOAST_MARGIN`.
    /// - **Center anchors**: the entry axis is VERTICAL; the coordinate
    ///   is the offset-from-rest Y — start one pill-height-plus-margin
    ///   off the anchor edge, rest at `0.0`. `toast_rect` applies the
    ///   offset toward the anchor edge (downward for bottom, upward
    ///   for top).
    /// `slot_idx` is the slot the toast enters (for the center anchors
    /// the off-screen distance grows with the slot: the resting slot of
    /// a stacked toast sits farther from the anchor edge, so the start
    /// offset must cover margin + pill + the full slot pitch to keep
    /// the entry genuinely off the anchor edge — a slot-independent
    /// constant would materialize slot >= 1 toasts mid-viewport).
    /// Re-anchor every already-visible toast's slide onto endpoints computed
    /// from the CURRENT `viewport_size`, and re-launch it from the new start.
    ///
    /// Called exactly once per queue, from the first
    /// [`ToastQueue::set_viewport_size`] that supplies a real viewport, for
    /// the toasts that were pushed before any viewport existed and therefore
    /// carry endpoints derived from `vw = 0` (which for the trailing anchors
    /// slides them fully OFF-SCREEN — see that method's doc).
    ///
    /// `snap_to(start)` resets the `Animated`'s current/start/target to the
    /// fresh off-screen start; the following `animate_to_with(target, slide)` launches the
    /// real slide. Both take `&self` and write only this toast's own
    /// row-owned animation signal, so no user callback runs under the shared
    /// queue borrow. Before mounting only the plain plan is updated.
    fn reanchor_visible_slides(&self) {
        for (slot_idx, active) in self.visible.iter().enumerate() {
            let (start, target) = self.slide_endpoints(slot_idx);
            active.reanchor(start, target, self.slide_motion());
        }
    }

    /// The pill's width in a window `viewport_width` wide:
    /// [`ToastQueue::TOAST_WIDTH`] at most, and in a narrower window the window
    /// less the toast margin each side
    /// ([`crate::window_overlay::overlay_width_in`], the one rule for overlays
    /// that anchor to the window). The slide endpoints, the pill rect and so
    /// its content band all read it.
    fn toast_width(&self, viewport_width: f32) -> f32 {
        let margin = openapp_style::defaults::toast_margin(&self.spacing);
        crate::window_overlay::overlay_width_in(viewport_width, ToastQueue::TOAST_WIDTH, margin)
    }

    fn slide_endpoints(&self, slot_idx: usize) -> (f32, f32) {
        let vw = self.viewport_size.width;
        let width = self.toast_width(vw);
        let margin = openapp_style::defaults::toast_margin(&self.spacing);
        let spacing = openapp_style::defaults::toast_spacing(&self.spacing);
        match self.position {
            ToastPosition::BottomTrailing | ToastPosition::TopTrailing => (vw, vw - width - margin),
            ToastPosition::BottomLeading | ToastPosition::TopLeading => (-width, margin),
            ToastPosition::BottomCenter | ToastPosition::TopCenter => {
                // Off-screen distance for THIS slot: resting slot_y is
                // margin + height + slot_idx * pitch from the anchor
                // edge, and the toast is fully off-screen once the
                // offset covers all of it.
                let pitch = ToastQueue::TOAST_HEIGHT + spacing;
                (
                    ToastQueue::TOAST_HEIGHT + margin + (slot_idx as f32) * pitch,
                    0.0,
                )
            }
        }
    }

    // Each true edge margin belongs to exactly one outer row, while the
    // horizontal bands belong to every row. Inter-row spacing remains gap.
    fn row_padding(&self, slot_idx: usize) -> openapp_geo::Insets {
        let margin = openapp_style::defaults::toast_margin(&self.spacing);
        let first = slot_idx == 0;
        let last = slot_idx + 1 == self.visible.len();
        let top = if self.position.is_top() { first } else { last };
        let bottom = if self.position.is_top() { last } else { first };
        openapp_geo::Insets {
            left: margin,
            right: margin,
            top: if top { margin } else { 0.0 },
            bottom: if bottom { margin } else { 0.0 },
        }
    }

    /// The on-screen rect of the visible toast in `slot_idx` given its
    /// live slide coordinate (any anchor position).
    /// The SINGLE source of the rect math — paint, the hover hit-test,
    /// and the press hit-test all route through here so they can never
    /// drift apart.
    ///
    /// Slot stacking runs AWAY from the anchored edge: bottom anchors
    /// stack upward (slot 0 bottommost), top anchors stack downward
    /// (slot 0 topmost). For trailing/leading anchors `slide_value` is
    /// the left-edge X; for center anchors it is the offset-from-rest
    /// Y applied toward the anchor edge, with the pill horizontally
    /// centered.
    fn toast_rect<S>(
        &self,
        slot_idx: usize,
        slide_value: f32,
        viewport: openapp_geo::space::Rect<S>,
    ) -> openapp_geo::space::Rect<S> {
        let margin = openapp_style::defaults::toast_margin(&self.spacing);
        let total_h =
            ToastQueue::TOAST_HEIGHT + openapp_style::defaults::toast_spacing(&self.spacing);
        let slot_y = if self.position.is_top() {
            viewport.origin.y + margin + (slot_idx as f32) * total_h
        } else {
            viewport.origin.y + viewport.size.height
                - margin
                - ToastQueue::TOAST_HEIGHT
                - (slot_idx as f32) * total_h
        };
        let width = self.toast_width(viewport.size.width);
        let origin = if self.position.is_center() {
            let x = viewport.origin.x + (viewport.size.width - width) * 0.5;
            let y = if self.position.is_top() {
                slot_y - slide_value
            } else {
                slot_y + slide_value
            };
            openapp_geo::space::Point::<S>::new(x, y)
        } else {
            openapp_geo::space::Point::<S>::new(slide_value, slot_y)
        };
        openapp_geo::space::Rect::<S> {
            origin,
            size: Size {
                width,
                height: ToastQueue::TOAST_HEIGHT,
            },
        }
    }

    /// Dismiss the visible toast at `idx` and promote the next queued
    /// toast (if any) into the freed slot. Returns the removed
    /// [`ActiveToast`] so the CALLER can write its bound [`Toast::visible`]
    /// after releasing the `RefCell` borrow
    /// ([`ToastQueue::mark_dismissed`]) — the observer effects run at the
    /// flush, so a re-entrant queue access from one cannot panic.
    fn dismiss_at(&mut self, idx: usize, now: Instant) -> Option<ActiveToast> {
        if idx >= self.visible.len() {
            return None;
        }
        let removed = self.visible.remove(idx);
        // Promote the front of `queued` into the freed slot.
        if let Some(queued) = self.queued.pop_front() {
            // The promoted toast appends into the NEXT slot.
            let (start, target) = self.slide_endpoints(self.visible.len());
            let id = self.next_toast_id;
            self.next_toast_id += 1;
            let active = ActiveToast::new(id, queued, start, target, now);
            self.visible.push(active);
        }
        Some(removed)
    }
}

/// Paint one visible toast at its computed rect.
///
/// The rect arrives precomputed from `ToastQueueInner::toast_rect` —
/// the position-aware single source of the slot-stacking + slide-in
/// math shared with the hover / press hit-tests.
///
/// Takes `ctx: &mut PaintCtx<'_>` so the per-kind
/// background resolution can consult the cascade root AND the painter
/// calls flow through the same single-borrow handle.
/// The optional leading glyph's square side — a 24 px icon in the 56 px pill.
const GLYPH_SIDE: f32 = 24.0;

fn paint_one_toast(
    ctx: &mut PaintCtx<'_>,
    geometry: &GeometryBounds,
    toast_rect: Rect,
    active: &ActiveToast,
    psr: crate::pseudo_state_paint::PseudoStateRead,
    action: Option<ActionPart>,
    action_hovered: bool,
) {
    // P4.21 #D9-1 — theme-aware background. CARD B2: read the resolved `Theme`
    // through `ctx.app_theme()` — each pill is its severity role + `on_*` ink
    // (theme-roles), the hover tint / focus ring are the `on_background` /
    // `primary` tokens — so there is no `is_dark` flag and no luminance guess.
    // The ordinary runtime node layer owns disabled opacity; no private
    // overlay opacity multiplication or per-colour alpha remains here.
    let (toast_bg, toast_ink) = active.toast.severity.fill_and_ink(ctx.app_theme());
    let radius = active
        .toast
        .card_style
        .radius(ctx.app_theme().radius.xl, &ctx.theme.radius);
    let bg_paint = active
        .toast
        .card_style
        .background(Paint::Solid(toast_bg), ctx.app_theme());
    active
        .toast
        .card_style
        .paint_shadow(ctx, toast_rect, radius, openapp_paint::Shadow::NONE);
    // P4.22 §3.12 — the pill UNDER THE POINTER takes the hover layer (the
    // WIDGETS.md hover-pause surface: its auto-dismiss is paused), through
    // the one item resolver over the pill's pack, composed with the card's
    // fill in the shared surface painter. The pointer state is the PILL's own
    // (`active.hovered`, hit-tested per pill): the queue paints under the
    // window ROOT, so the pseudo bits it reads are the root's, not a pill's —
    // they washed every pill at once. A disabled host's pill takes no layer.
    let looks = openapp_widget::ItemSurfaces::resolve(
        &ctx.theme,
        &openapp_style::StyleSlots::default(),
        &pill_slots(ctx.app_theme(), active.toast.severity),
        openapp_style::AccessibilityPreferences::default(),
        openapp_style::PseudoStates::new().with_hover(active.hovered && !psr.disabled()),
    );
    let wash = looks
        .pointer
        .as_ref()
        .map_or(openapp_widget::ResolvedSurface::NO_WASH, |look| {
            openapp_widget::ResolvedSurface::of(look, ctx.app_theme()).wash
        });
    let pill = openapp_widget::ResolvedSurface::new(
        bg_paint,
        wash,
        openapp_style::ResolvedBorder::NONE,
        openapp_paint::Shadow::NONE,
    );
    openapp_widget::paint_resolved_surface(ctx, toast_rect, radius, &pill);
    // The card's stock boundary is THE derived border ink (owner-look): some
    // severity fills fail 3:1 against the page by themselves (light success
    // / warning, dark info), so the pill's silhouette is the border — a part
    // default, overridable through `card_style`. Keyboard focus is the ring
    // below (focus-outline), not a border swap.
    let border = openapp_style::Border::new(
        1.0,
        openapp_style::BorderStyle::Solid,
        openapp_style::defaults::border(ctx.app_theme()),
    );
    active.toast.card_style.paint_border(
        ctx,
        toast_rect,
        radius,
        active
            .toast
            .card_style
            .resolved_border(border, ctx.app_theme()),
    );

    // Focus ink is decorative; only an explicitly requested card border
    // reserves space inside this fixed-size notification.
    let clip = active.toast.card_style.content_clip(
        toast_rect,
        ctx.app_theme().radius.xl,
        openapp_style::Border::NONE,
        &ctx.theme.radius,
    );
    let insets = active.toast.card_style.box_insets(
        openapp_geo::Insets::ZERO,
        openapp_style::Border::NONE,
        &ctx.theme.spacing,
    );
    let clips_border = insets.border().edges() != openapp_geo::Insets::ZERO;
    if clips_border {
        ctx.painter.save();
        ctx.painter.clip_rrect(clip.band, clip.corner_radius);
    }
    let toast_local = insets.content_rect(
        geometry
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
    );
    let place = |rect: SpaceRect<Local>| {
        geometry.to_committed_visual_rect(geometry.visual(toast_local, rect))
    };

    // Foreground indicator strip (visual marker for kind; helps a11y
    // users distinguish kinds at a glance even when the background tint
    // is desaturated by reduced-contrast accessibility settings). A
    // rounded bar INSIDE the pill, in the role's ink ON the role's fill
    // (contrast-safe by the role contract) — flush on the edge it painted
    // over the rounded corners, the ink on the page (owner-look).
    let strip_w = 4.0;
    let strip_rect = SpaceRect::<Local> {
        origin: SpacePoint::new(
            toast_local.origin.x + STRIP_INSET_X,
            toast_local.origin.y + STRIP_INSET_Y,
        ),
        size: Size {
            width: STRIP_WIDTH,
            height: (toast_local.size.height - 2.0 * STRIP_INSET_Y).max(0.0),
        },
    };
    let fg_paint = Paint::Solid(toast_ink);
    ctx.painter
        .fill_rrect(place(strip_rect), STRIP_WIDTH * 0.5, &fg_paint);

    // Icon-sweep C / phase6.2 (p62-10): optional leading glyph. v0.1
    // paints ONLY the explicit `.icon` glyph — there is NO fabricated
    // per-severity default. When `None`, this arm is skipped entirely
    // (byte-identical to v0.1: background pill + kind strip only). When
    // set, rasterize the resource through its `&self` cache at
    // `ctx.scale_factor` and blit it via the EXISTING `Painter::draw_image`
    // — the verbatim `Button::icon` pair (`button.rs:1705-1706`); the
    // toast learns nothing about SVG/Skia (the path walk lives in
    // `openapp-paint`). The glyph is placed right of the 4px kind strip,
    // vertically centered in the toast pill.
    if let Some(icon) = active.toast.icon.as_ref() {
        // A 24px square glyph, inset from the strip by an 8px gutter,
        // vertically centered in the 56px-tall pill.
        let glyph_gutter = openapp_style::defaults::toast_glyph_gutter(&ctx.theme.spacing);
        let glyph_rect = SpaceRect::<Local> {
            origin: SpacePoint::new(
                toast_local.origin.x + strip_w + glyph_gutter,
                toast_local.origin.y + (toast_local.size.height - GLYPH_SIDE) * 0.5,
            ),
            size: Size {
                width: GLYPH_SIDE,
                height: GLYPH_SIDE,
            },
        };
        if let Some(image) = icon.rasterized_image(GLYPH_SIDE, GLYPH_SIDE, ctx.scale_factor) {
            ctx.painter.draw_image(&image, place(glyph_rect));
        }
    }

    // ── The MESSAGE ──
    // w3-06: the pill announced its message to assistive technology
    // (`accessibility_nodes` names the node with it) and never painted it —
    // a toast showed as an empty coloured card. It reads in the kind's own
    // `on_*` ink, the pair the strip already uses (contrast-safe by the role
    // contract), on ONE ellipsised line in the band the strip and the optional
    // glyph leave, centred on its cap band.
    let message = active.toast.message.get();
    if !message.is_empty() {
        let gutter = openapp_style::defaults::toast_glyph_gutter(&ctx.theme.spacing);
        let leading = STRIP_INSET_X
            + STRIP_WIDTH
            + gutter
            + if active.toast.icon.is_some() {
                GLYPH_SIDE + gutter
            } else {
                0.0
            };
        // Card `w7-01b1` — the band ends a gutter before the action part
        // (it ran under the action's band, which nothing painted).
        let trailing = gutter + action.map_or(0.0, |part| part.width + part.gutter);
        let band = SpaceRect::<Local> {
            origin: SpacePoint::new(toast_local.origin.x + leading, toast_local.origin.y),
            size: Size {
                width: (toast_local.size.width - leading - trailing).max(0.0),
                height: toast_local.size.height,
            },
        };
        let band = place(band);
        if band.size.width > 0.0 {
            let para = crate::typography::paragraph_with_options(
                &ctx.theme,
                &message,
                crate::typography::font_size(&ctx.theme, ctx.theme.type_scale.body, None),
                toast_ink,
                band.size.width,
                openapp_text::ParagraphOptions::default()
                    .with_max_lines(Some(1))
                    .with_ellipsis(true),
                ctx.direction,
            );
            // Card `w7-01b1` — the line stays inside its band: under Rtl an
            // ellipsised line anchored at the band's right edge measured wider
            // than the band and ran on into the action part.
            ctx.painter.save();
            ctx.painter.clip_rect(band);
            ctx.painter.draw_paragraph(
                &para,
                para.origin_in(
                    band,
                    TextBox::CapBand,
                    if ctx.direction.is_rtl() {
                        Alignment::CenterRight
                    } else {
                        Alignment::CenterLeft
                    },
                ),
            );
            ctx.painter.restore();
        }
    }
    // ── The ACTION (card `w7-01b1`) ──
    // A button-like part on the trailing side: its label in the kind's own
    // `on_*` ink (the pair the strip and the message read), centred on its cap
    // band; under the pointer, the pill's item resolver's hover wash scoped
    // to the part. Its rect is the hit zone (`ToastPill::action_rect`).
    if let (Some(part), Some(label)) = (action, active.toast.action_label.as_ref()) {
        let label = label.get();
        let pill_local = geometry
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let rect =
            geometry.to_committed_visual_rect(geometry.visual(pill_local, part.rect(pill_local)));
        if action_hovered && !psr.disabled() {
            let looks = openapp_widget::ItemSurfaces::resolve(
                &ctx.theme,
                &openapp_style::StyleSlots::default(),
                &pill_slots(ctx.app_theme(), active.toast.severity),
                openapp_style::AccessibilityPreferences::default(),
                openapp_style::PseudoStates::new().with_hover(true),
            );
            if let Some(look) = looks.pointer.as_ref() {
                let part_surface = openapp_widget::ResolvedSurface::new(
                    Paint::TRANSPARENT,
                    openapp_widget::ResolvedSurface::of(look, ctx.app_theme()).wash,
                    openapp_style::ResolvedBorder::NONE,
                    openapp_paint::Shadow::NONE,
                );
                openapp_widget::paint_resolved_surface(
                    ctx,
                    rect,
                    ctx.app_theme().radius.sm,
                    &part_surface,
                );
            }
        }
        if !label.is_empty() {
            let para = crate::typography::paragraph_with_options(
                &ctx.theme,
                &label,
                part.font,
                toast_ink,
                f32::INFINITY,
                openapp_text::ParagraphOptions::default().with_max_lines(Some(1)),
                ctx.direction,
            );
            ctx.painter.draw_paragraph(
                &para,
                para.origin_in(rect, TextBox::CapBand, Alignment::Center),
            );
        }
    }
    if clips_border {
        ctx.painter.restore();
    }
}

// ─────────────────────────────────────────────────────────────────────
// Thread-local queue slot — supports the `Toast::show()` free function
// ─────────────────────────────────────────────────────────────────────

thread_local! {
    /// The thread-local Toast queue slot. Installed by application
    /// code at startup via [`install_thread_local_queue`]; consumed by
    /// [`Toast::show`]. Inner `Option` so the slot can be cleared on
    /// shutdown (or absent in tests that drive a [`ToastQueue`]
    /// handle directly).
    static TOAST_QUEUE_TLS: RefCell<Option<ToastQueue>> = const { RefCell::new(None) };

    /// The per-window queue registry backing
    /// [`ToastQueue::for_window`] / [`Toast::show_in`]. Keyed by
    /// [`WindowId`]; thread-local because both `ToastQueue`
    /// (`Rc<RefCell<…>>`) and [`WindowHandle`] are main-thread-only.
    /// The TLS slot above stays the "current window" default that
    /// [`Toast::show`] and the [`toast`] free function dispatch to;
    /// this registry adds window-TARGETED dispatch on top.
    static TOAST_WINDOW_REGISTRY: RefCell<HashMap<WindowId, ToastQueue>> =
        RefCell::new(HashMap::new());
}

/// Multi-window lifecycle — the platform window-close observer that
/// evicts a closed window's queue from [`struct@TOAST_WINDOW_REGISTRY`].
/// Registered (idempotently, by fn pointer) on the first
/// [`ToastQueue::for_window`] call via
/// `openapp_platform::__private::register_window_close_hook`; fires for
/// every window teardown (OS close AND programmatic close), so a
/// closed window's queue — its visible `ActiveToast`s' signal state and
/// its queued backlog — drops instead of leaking for the thread's
/// lifetime. Unrelated window ids miss the map and no-op.
#[cfg_attr(debug_assertions, inline(never))]
fn toast_window_close_observer(closed: WindowId) {
    TOAST_WINDOW_REGISTRY.with(|cell| {
        cell.borrow_mut().remove(&closed);
    });
}

/// Convenience free function: dispatch an Info toast
/// with the default duration to the current window's queue (the one
/// installed via [`ToastQueue::install`] /
/// [`install_thread_local_queue`]).
///
/// ```ignore
/// // Anywhere in app code:
/// toast("Saved.");
/// ```
///
/// With no queue installed on the current thread the toast is dropped
/// (the spec'd signature returns unit; apps that want the error use
/// `Toast::message(...).show()` directly).
pub fn toast(message: impl Into<openapp_widget::MaybeSignal<String>>) {
    let _ = Toast::info(message).show();
}

/// Install a [`ToastQueue`] handle in the thread-local slot.
///
/// Application code calls this once at startup so subsequent
/// [`Toast::show`] calls (in event handlers, signal-write callbacks,
/// etc.) post to the installed queue without naming it explicitly.
///
/// Idempotency: a subsequent install replaces the prior handle. The
/// per-thread storage is `RefCell<Option<ToastQueue>>`; both `Clone`d
/// handles point at the same backing `Rc<RefCell<ToastQueueInner>>`,
/// so writes through the TLS handle and writes through retained
/// app-side clones converge on the same queue.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_thread_local_queue(queue: ToastQueue) {
    TOAST_QUEUE_TLS.with(|cell| {
        *cell.borrow_mut() = Some(queue);
    });
}

/// Clear the thread-local queue slot. Test-support hook — production
/// code does not call this. Used by integration tests to avoid leaking
/// a queue between test functions, AND by the inline `toast_show_*`
/// unit tests in this module to reset state between tests.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
#[allow(dead_code)] // pub __test-support hook; consumed by integration tests
pub(crate) fn clear_thread_local_queue() {
    TOAST_QUEUE_TLS.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

/// Clear the per-window queue registry. Test-support hook mirroring
/// [`clear_thread_local_queue`] — production code does not call this.
/// Used by tests exercising [`ToastQueue::for_window`] /
/// [`Toast::show_in`] to avoid leaking registrations between test
/// functions on the same thread.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
#[allow(dead_code)] // pub __test-support hook; consumed by integration tests
pub(crate) fn clear_window_queue_registry() {
    TOAST_WINDOW_REGISTRY.with(|cell| {
        cell.borrow_mut().clear();
    });
}

// ─────────────────────────────────────────────────────────────────────
// In-crate unit tests (state-machine + builder shapes)
// ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=dismiss-timer-pause-then-resume-residue
    #[test]
    fn dismiss_timer_pause_captures_residue() {
        // PLAN §8.5 #26 worked example, distilled to the timer alone:
        // 4s timer at t=0; pause at t=2; remaining must equal 2s.
        let t0 = Instant::now();
        let mut timer = DismissTimer::new(Duration::from_secs(4), t0);
        let t2 = t0 + Duration::from_secs(2);
        timer.pause(t2);
        assert!(timer.is_paused());
        assert!(
            (timer.remaining.as_secs_f32() - 2.0).abs() < 0.01,
            "remaining after pause-at-t=2 of a 4s timer must be ~2s, got {:?}",
            timer.remaining
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=dismiss-timer-resume-from-residue-not-full
    #[test]
    fn dismiss_timer_resume_continues_from_residue_not_from_full() {
        // PLAN §8.5 #26 worked example continuation: 4s timer, paused
        // at t=2 (residue 2s), resumed at t=10. The timer must expire
        // at t=12, NOT at t=14 (which would be "restart from full
        // duration") and NOT at t=10 (which would be "ignore residue").
        let t0 = Instant::now();
        let mut timer = DismissTimer::new(Duration::from_secs(4), t0);
        let t2 = t0 + Duration::from_secs(2);
        timer.pause(t2);
        let t10 = t0 + Duration::from_secs(10);
        timer.resume(t10);
        // At t=11 (1s after resume, residue still 1s), NOT expired.
        let t11 = t0 + Duration::from_secs(11);
        assert!(!timer.is_expired(t11), "1s post-resume must NOT be expired");
        // At t=12 (2s after resume = residue), expired.
        let t12 = t0 + Duration::from_secs(12);
        assert!(
            timer.is_expired(t12),
            "2s post-resume (residue exhausted) MUST be expired"
        );
        // At t=13 still expired (monotonic).
        let t13 = t0 + Duration::from_secs(13);
        assert!(timer.is_expired(t13));
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=dismiss-timer-not-expired-while-paused
    #[test]
    fn dismiss_timer_is_not_expired_while_paused() {
        // No matter how long the pause lasts, `is_expired` returns
        // false while `last_resume_at` is None.
        let t0 = Instant::now();
        let mut timer = DismissTimer::new(Duration::from_millis(100), t0);
        let t1 = t0 + Duration::from_millis(50);
        timer.pause(t1);
        let t_far_future = t0 + Duration::from_secs(3600);
        assert!(
            !timer.is_expired(t_far_future),
            "paused timer must never be expired, even hours later"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=ship-gate; mechanism=toast-builder-default-duration-4s
    #[test]
    fn toast_default_duration_is_4_seconds() {
        // Per PLAN §8.5 #26 fixture: a 4s toast is the canonical
        // duration. The builder defaults match.
        let t = Toast::info("hello");
        assert_eq!(t.duration, Duration::from_secs(4));
        let t = Toast::success("hello");
        assert_eq!(t.duration, Duration::from_secs(4));
        let t = Toast::warning("hello");
        assert_eq!(t.duration, Duration::from_secs(4));
        let t = Toast::error("hello");
        assert_eq!(t.duration, Duration::from_secs(4));
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=ship-gate; mechanism=toast-builder-kind-routing
    #[test]
    fn toast_builders_set_kind_correctly() {
        assert_eq!(Toast::info("x").severity, Severity::Info);
        assert_eq!(Toast::success("x").severity, Severity::Success);
        assert_eq!(Toast::warning("x").severity, Severity::Warning);
        assert_eq!(Toast::error("x").severity, Severity::Error);
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=ship-gate; mechanism=toast-builder-action-attaches-dismiss-action
    #[test]
    fn toast_action_builder_attaches_action_label() {
        let t = Toast::info("hi").action("Undo");
        assert_eq!(
            t.action_label.as_ref().map(|l| l.peek()).as_deref(),
            Some("Undo")
        );
        assert!(
            !t.action_activated.is_armed(),
            "no listener yet: nothing minted"
        );
        let a = t.action_activated();
        let b = t.action_activated();
        assert_eq!(
            a.id(),
            b.id(),
            "one event per toast, every call the same handle"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=ship-gate; mechanism=toast-show-without-installed-queue-returns-error
    #[test]
    fn toast_show_without_installed_queue_returns_error() {
        clear_thread_local_queue();
        let err = Toast::info("x").show().unwrap_err();
        assert_eq!(err, ToastShowError::NoQueueInstalled);
    }
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widgets::toast::thread_queue",
        Affinity::OwnerThread,
        &["openapp_widgets::toast::TOAST_QUEUE_TLS"],
        clear_thread_local_queue,
    ))?;
    registry.register(Reset::new(
        "openapp_widgets::toast::window_queues",
        Affinity::OwnerThread,
        &["openapp_widgets::toast::TOAST_WINDOW_REGISTRY"],
        clear_window_queue_registry,
    ))
}

#[test]
#[cfg(test)]
fn w606_registered_toast_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let queue = ToastQueue::new();
        TOAST_QUEUE_TLS.with(|c| *c.borrow_mut() = Some(queue.clone()));
        TOAST_WINDOW_REGISTRY.with(|c| {
            c.borrow_mut().insert(WindowId::MAIN, queue);
        });
        let mut r = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(&mut r, crate::__test_resets()).unwrap();
        r.reset_selected(&[
            "openapp_widgets::toast::thread_queue",
            "openapp_widgets::toast::window_queues",
        ])
        .unwrap();
        assert!(TOAST_QUEUE_TLS.with(|c| c.borrow().is_none()));
        assert!(TOAST_WINDOW_REGISTRY.with(|c| c.borrow().is_empty()));
    });
}
