//! Application trait + the [`run_app`] entry point.
//!
//! [`App`] is the user-implemented trait the runtime calls during the frame lifecycle.
//! [`NextWake`] tells the runtime when to wake next ([`NextWake::Idle`]
//! / [`NextWake::Soon`] / [`NextWake::At`]). [`run_app`] is the
//! program's `main` body for OpenApp-built apps — it constructs winit's
//! `EventLoop`, wraps it in the runtime's `OpenAppHandler`, and calls
//! `event_loop.run_app(&mut handler)`.
//!
//! ## Crate seam: `openapp_paint::Painter`
//!
//! `App::draw(&mut self, _, &mut dyn Painter, _)` takes a `Painter` trait
//! object from `openapp-paint`. The runtime passes a `SkiaPainter` bound to
//! the active frame buffer; the public `App::draw` signature does not name
//! the concrete painter, so the backend can change without touching it.
//!
//! ## winit 0.30 `ApplicationHandler` shape
//!
//! winit 0.30 replaced the `EventLoop::run(|event, target| {...})`
//! closure with the `winit::application::ApplicationHandler` trait. The
//! runtime's `OpenAppHandler` implements that trait. Its methods translate
//! winit events to [`UiEvent`]s and delegate paint to `App::draw` on
//! `WindowEvent::RedrawRequested`.
//!
//! ## macOS main-thread requirement
//!
//! winit's `EventLoop::run_app` panics if not invoked from the main
//! thread on macOS. [`run_app`] does not currently assert this — winit's
//! own panic message is the single point of enforcement.

//! Native quit FFI is main-thread-only. Retained Apple-event descriptors stay
//! alive during metadata reads; no mutable handler pointers cross the FFI boundary.

#![deny(unsafe_code)]

mod quit_handler;
#[cfg(any(test, feature = "__test-support"))]
pub use quit_handler::QuitDriver;
use quit_handler::QuitHandler;

use crate::clock::Instant;
use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use openapp_geo::Size;
use openapp_paint::Painter;
// `NoopPainter`'s Painter impl needs the full vocabulary; gated
// `#[cfg(test)]` to match the impl block.
#[cfg(test)]
use openapp_geo::Point;
#[cfg(test)]
use openapp_paint::{Image, Paint, Paragraph, Path, Shadow, Stroke};

use crate::error::PlatformError;
use crate::event::{EventResult, UiEvent};
use crate::event_translate::{translate, ClickCounter, CursorPosCache, ModifierCell, PendingDrops};
use crate::window::{
    allocate_next_window_id, make_production_dispatcher, RuntimeWindows, WindowConfig,
    WindowHandle, WindowId, WindowKind, WindowOp, CLOSE_DEFERRED_QUEUE, OPEN_DEFERRED_QUEUE,
    OPEN_DISPATCHER, WINDOW_OP_QUEUE,
};
// Phase 7 / E2 (card p7-03): the backend-election surface the per-window backend
// consultation point + the device-init seam consume (`Backend` is the enum the
// `WindowBackend` arm is built from; `DeviceHandle` is the `resolve_backend`
// device-init payload). Both are crate-root items (the enum is declared in lib.rs).
use crate::{Backend, DeviceHandle};

// ─────────────────────────────────────────────────────────────────────────
// NextWake — wake-policy hint returned from `App::about_to_wait`
// ─────────────────────────────────────────────────────────────────────────

/// Tells the runtime when to wake next. The framework's
/// wake policy is event-driven; [`NextWake::Soon`] requests the next
/// vsync, [`NextWake::At`] schedules a deadline-based wake, and
/// [`NextWake::Idle`] (the default) waits for the next platform event.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum NextWake {
    /// Wake on next platform event.
    Idle,
    /// Wake on next vsync (~16ms). The runtime calls
    /// `Window::request_redraw()` synchronously to avoid the "animation
    /// starts but runtime is in `ControlFlow::Wait`" race.
    Soon,
    /// Wake at the supplied instant (e.g., for a future-timer fire).
    At(Instant),
}

impl NextWake {
    /// The hint's short lowercase name (`"idle"`, `"soon"`, `"at"`), as a
    /// diagnostics view shows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Soon => "soon",
            Self::At(_) => "at",
        }
    }

    /// The deadline of a deadline-based wake ([`Self::At`]); `None` for
    /// every other hint.
    pub fn deadline(self) -> Option<Instant> {
        match self {
            Self::At(deadline) => Some(deadline),
            Self::Idle | Self::Soon => None,
        }
    }

    /// Whether the hint waits for the next platform event ([`Self::Idle`]).
    pub fn is_idle(self) -> bool {
        match self {
            Self::Idle => true,
            Self::Soon | Self::At(_) => false,
        }
    }

    /// Whether the hint asks for the next vsync ([`Self::Soon`]).
    pub fn is_soon(self) -> bool {
        match self {
            Self::Soon => true,
            Self::Idle | Self::At(_) => false,
        }
    }
}

/// Map the app's wake hint to the winit control-flow state — the single
/// source of truth [`OpenAppHandler::about_to_wait`] sets on the live loop.
/// The animation-start race depends on `Soon -> Poll` (paired with the
/// synchronous per-window `request_redraw` in `about_to_wait`);
/// `Idle -> Wait`; `At(t) -> WaitUntil(t)`.
///
/// Returns winit's `ControlFlow` DIRECTLY (it derives `PartialEq`/`Eq` —
/// winit-0.30.13 `event_loop.rs:155` — so the production value is unit-
/// assertable as-is). The first Rank-9 fix wrapped this in a test-only
/// `ControlFlowKind` mirror on the false premise that `ControlFlow` was
/// unobservable, leaving the real `to_winit` hop untested — the fresh-eyes
/// certification panel caught the mirror as the same swap-passes-every-test
/// hazard the fix claimed to close.
pub(crate) fn map_next_wake_to_control_flow(wake: NextWake) -> winit::event_loop::ControlFlow {
    use winit::event_loop::ControlFlow;
    match wake {
        NextWake::Idle => ControlFlow::Wait,
        NextWake::Soon => ControlFlow::Poll,
        #[cfg(not(target_arch = "wasm32"))]
        NextWake::At(t) => ControlFlow::WaitUntil(t),
        // The shared Instant is portable; the compile-parity web-loop policy
        // defers timed wakes until the web driver lands.
        #[cfg(target_arch = "wasm32")]
        NextWake::At(_) => ControlFlow::Wait,
    }
}

/// Native compositor windows own redraw coalescing and retry deadlines. A dirty
/// frame already queued for them must not keep the platform in a CPU Poll loop.
#[cfg(any(
    all(feature = "gpu-metal", target_os = "macos"),
    all(feature = "gpu-vulkan", windows),
    all(feature = "gpu-graphite", target_os = "linux")
))]
fn compositor_control_flow(
    wake: NextWake,
    compositor_owns_dirty_frames: bool,
    now: std::time::Instant,
) -> winit::event_loop::ControlFlow {
    if compositor_owns_dirty_frames && matches!(wake, NextWake::Soon) {
        winit::event_loop::ControlFlow::WaitUntil(now + IN_STREAM_FRAME_MIN_INTERVAL)
    } else {
        map_next_wake_to_control_flow(wake)
    }
}

#[cfg(all(
    test,
    any(
        all(feature = "gpu-metal", target_os = "macos"),
        all(feature = "gpu-vulkan", windows),
        all(feature = "gpu-graphite", target_os = "linux")
    )
))]
#[test]
fn compositor_dirty_frames_wait_without_delaying_explicit_timers_or_legacy_work() {
    use winit::event_loop::ControlFlow;
    let now = std::time::Instant::now();
    assert_eq!(
        compositor_control_flow(NextWake::Soon, true, now),
        ControlFlow::WaitUntil(now + IN_STREAM_FRAME_MIN_INTERVAL)
    );
    assert_eq!(
        compositor_control_flow(NextWake::Soon, false, now),
        ControlFlow::Poll
    );
    assert_eq!(
        compositor_control_flow(NextWake::Idle, true, now),
        ControlFlow::Wait
    );
    let sooner = now + std::time::Duration::from_millis(1);
    assert_eq!(
        compositor_control_flow(NextWake::At(sooner), true, now),
        ControlFlow::WaitUntil(sooner)
    );
}

/// **SSOT — the live-loop redraw GATE (humble-object sibling of
/// [`map_next_wake_to_control_flow`]).**
///
/// Decides whether a window whose paint-need is `window_needs_redraw` should
/// have `request_redraw` fanned to it on a given `wake`. This is the SINGLE
/// place the "does this wake produce a frame?" decision lives, so the live
/// winit handler ([`OpenAppHandler::about_to_wait`]) and the headless
/// [`crate::headless::HeadlessHarness::advance_live`] test driver share ONE
/// oracle — closing the historical blind spot where the harness force-painted
/// and could not observe this gate.
///
/// **Bug #1 fix — the redraw follows the paint NEED, not the wake REASON.**
/// A window is redrawn whenever it genuinely needs paint (`window_needs_redraw`)
/// AND a wake is scheduled — i.e. on BOTH [`NextWake::Soon`] AND the timed
/// [`NextWake::At`] deadline. [`NextWake::Idle`] carries no scheduled wake
/// (`ControlFlow::Wait`), so nothing is requested there.
///
/// Before this fix the fan-out fired ONLY on `Soon`, so a continuously-animating
/// window (which folds `about_to_wait` to `At(now + FRAME_BUDGET)`) ticked its
/// animation every frame but never had a paint requested — the animation froze
/// and any interaction during it was starved (Bug #1). Including `At` closes
/// that: the window's own `about_to_wait` still returns the `At` animation
/// deadline (the animation-race / at-deadline witnesses are untouched — the fix is here,
/// platform-side), and now the deadline actually produces a frame.
///
/// The `window_needs_redraw` filter is load-bearing and MUST remain per-window:
/// it is what preserves the flameflood cross-window isolation (a sibling window
/// that owes no paint is not woken) AND, symmetrically, what lets a window that
/// DOES owe paint (a keystroke/pseudo-state repaint, or its own animation) be
/// served even when the process-global wake is `At` because SOME OTHER window is
/// animating — so a spinner in window A no longer starves an edit in window B.
pub(crate) fn should_request_redraw(wake: NextWake, window_needs_redraw: bool) -> bool {
    matches!(wake, NextWake::Soon | NextWake::At(_)) && window_needs_redraw
}

/// Minimum wall-clock interval between two in-stream synchronous frame services
/// (display-ish cadence — matches the widget tier's 60 Hz `FRAME_BUDGET`
/// `Duration::from_micros(16_667)`, restated here because `openapp-platform`
/// cannot depend UP on `openapp-widget`).
///
/// A dense macOS trackpad / pointer stream delivers input FAR faster than the
/// display refreshes; painting one full frame per raw event (120 Hz+) would burn
/// CPU and stall the loop, so [`should_service_frame_in_stream`] coalesces the
/// in-stream frames to at most one per this interval — the final state always
/// still lands via the quiescence `about_to_wait` redraw.
pub(crate) const IN_STREAM_FRAME_MIN_INTERVAL: std::time::Duration =
    std::time::Duration::from_micros(16_667);

/// **SSOT — the in-stream frame-service GATE (humble-object sibling of
/// [`should_request_redraw`]).**
///
/// A continuous input gesture (a divider drag, a scroll) delivers a DENSE stream
/// of `WindowEvent`s. On macOS the run-loop-before-waiting observer that drives
/// winit's `about_to_wait` — the ONLY place the per-window redraw fan-out lives —
/// does not fire until the OS input queue drains, so during the stream
/// `about_to_wait` (and its `request_redraw`) is starved: the window's state
/// updates every event but NO intermediate frame is serviced, and geometry
/// appears to jump only at gesture start/end. This is the pointer/scroll analogue
/// of the RC2 live-resize stall that `WindowEvent::Resized` already answers with a
/// forced synchronous `redraw` (see the `Resized` arm in
/// [`OpenAppHandler::window_event`]).
///
/// The generic fix: after an input event leaves a window OWING a paint,
/// `window_event` synchronously services one frame — but PACED. This pure
/// decision is that pacing gate, factored out of the `&ActiveEventLoop`-bound
/// handler body so it is unit-witnessed (the live `redraw` wiring is the
/// live-only residue, exactly as `should_request_redraw`'s `request_redraw`
/// fan-out is):
///
/// Returns `true` iff the window owes a paint AND enough wall-clock has elapsed
/// since the last in-stream service. `since_last == None` is the FIRST event of a
/// stream (no frame serviced yet) → paint immediately (low-latency gesture
/// start). A window that owes NO paint is never serviced — that is what keeps the
/// idle/at-rest loop from busy-spinning (a held-still drag or an ended scroll
/// delivers no further events, and any event that marks no paint returns `false`
/// here) AND preserves the flameflood cross-window scoping (the caller passes
/// THIS window's own `window_needs_redraw`).
pub(crate) fn should_service_frame_in_stream(
    window_owes_paint: bool,
    since_last: Option<std::time::Duration>,
    min_interval: std::time::Duration,
) -> bool {
    window_owes_paint && since_last.is_none_or(|elapsed| elapsed >= min_interval)
}

/// What a winit window event does to the handler's recorded
/// `drag_target_window` (see `OpenAppHandler::flush_pending_drops`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragTargetAction {
    /// A per-path drag event arrived for this window — record it as the
    /// flush target.
    Record,
    /// The drag was cancelled — translate's cancel arm empties the pending
    /// batch, so the marker clears too (keeping `Some` would break the
    /// "Some ⟺ batch pending" invariant).
    Clear,
    /// Any other event leaves the marker untouched. In particular a
    /// `CursorMoved` (possibly a SIBLING window's) must NOT retarget the
    /// pending batch — that was certification-panel blocker #1.
    Keep,
}

/// Pure decision: how `window_event` updates `drag_target_window`. Factored
/// out of the `&ActiveEventLoop`-bound handler body so it is unit-witnessed
/// (the same humble-object move as [`map_next_wake_to_control_flow`]): if
/// this stopped returning `Record`, `flush_pending_drops` would become a
/// permanent no-op — and without this oracle the whole suite would stay
/// green (re-certification follow-up #1).
fn drag_target_action(event: &winit::event::WindowEvent) -> DragTargetAction {
    use winit::event::WindowEvent as W;
    match event {
        W::HoveredFile(_) | W::DroppedFile(_) => DragTargetAction::Record,
        W::HoveredFileCancelled => DragTargetAction::Clear,
        _ => DragTargetAction::Keep,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// AX lookup vocabulary (App::ax_hits seam)
// ─────────────────────────────────────────────────────────────────────────

/// What an accessibility-metadata lookup (`App::ax_hits`) resolved to.
///
/// Not every AT-visible control is an arena widget: collection widgets
/// (tabs, dropdown options, list/table rows, segments, calendar days)
/// publish their entries as SYNTHETIC per-item AX nodes
/// (`Widget::accessibility_items` in `openapp-widget`) that exist only in
/// the published tree — they have no [`WidgetId`](openapp_geo::WidgetId)
/// of their own, only a stable `(owning widget, key)` identity. A lookup
/// API that returned bare `WidgetId`s would silently miss exactly those
/// controls (a tab strip is the canonical case), so the target is a
/// two-arm enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxTarget {
    /// A real arena widget — compose with
    /// `App::widget_bounds` / `HeadlessHarness::click(widget_id)`.
    Widget(openapp_geo::WidgetId),
    /// A synthetic collection item published by `owner`
    /// (`Widget::accessibility_items`), identified by the producer's
    /// domain-stable `key` — the SAME key inbound AX item actions route on.
    Item {
        /// The collection widget that publishes this item.
        owner: openapp_geo::WidgetId,
        /// The producer-chosen stable per-item key.
        key: u64,
    },
}

/// Why a headless accessibility press was refused before enqueueing. The reason
/// distinguishes a missing tree or name, disabled control, absent Click binding,
/// and missing usable layout; successful enqueueing is not an activation result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxPressRefused {
    /// No published node has the requested announced name.
    NoSuchName,
    /// The published node is disabled.
    Disabled,
    /// The published node does not declare AccessKit's Click action.
    NoPressAction,
    /// The node has no finite, positive laid-out bounds.
    NotLaidOut,
    /// The app uses the App trait default and owns no widget action router.
    /// A widget app always supplies the per-window production route.
    NoWidgetTree,
}

impl std::fmt::Display for AxPressRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoSuchName => "no published accessibility node has that name",
            Self::Disabled => "the accessibility node is disabled",
            Self::NoPressAction => "the accessibility node declares no Click action",
            Self::NotLaidOut => "the accessibility node has no laid-out bounds",
            Self::NoWidgetTree => "the app owns no widget action router",
        })
    }
}

impl std::error::Error for AxPressRefused {}

/// The actions one published accessibility node declares, read from the
/// tree sent to assistive technology (AccessKit's `supports_action`), never
/// inferred from the node's role. A reader offers a gesture only when the node
/// publishes it (the DevTools inspector shows Focus / Press / Set value
/// for the nodes that take them).
///
/// Built from [`Self::NONE`] with the gesture setters:
/// `AxPublishedActions::NONE.press().focus()`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct AxPublishedActions {
    /// AccessKit `Click` — [`AxGesture::Press`].
    pub press: bool,
    /// AccessKit `Focus` — [`AxGesture::Focus`].
    pub focus: bool,
    /// AccessKit `SetValue` — [`AxGesture::SetValue`] (a numeric value).
    pub set_value: bool,
}

impl AxPublishedActions {
    /// A node that publishes none of the gestures.
    pub const NONE: Self = Self {
        press: false,
        focus: false,
        set_value: false,
    };

    /// This set with Click (Press) added.
    #[must_use]
    pub const fn press(mut self) -> Self {
        self.press = true;
        self
    }

    /// This set with Focus added.
    #[must_use]
    pub const fn focus(mut self) -> Self {
        self.focus = true;
        self
    }

    /// This set with SetValue added.
    #[must_use]
    pub const fn set_value(mut self) -> Self {
        self.set_value = true;
        self
    }
}

/// One published accessibility node, as returned by `App::ax_hits` — the
/// lookup seam that lets a headless test resolve controls by the SAME
/// accessibility metadata AT clients consume (role + label), instead of
/// hard-coding dump-derived pixel constants that rot on every intentional
/// layout change.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AxHit {
    /// What this node is backed by — a real widget or a synthetic item.
    pub target: AxTarget,
    /// The gestures this actual published node declares (Click, Focus,
    /// SetValue), read from publication, never inferred from its role.
    pub actions: AxPublishedActions,
    /// The node's payload (role / name / value / state), VERBATIM as the
    /// widget published it. `node.name` is the declared name only; use
    /// [`Self::announced_label`] for the name an AT would announce.
    pub node: openapp_a11y::AccessibilityNode,
    /// The name an AT announces for this node: `node.name` when declared,
    /// otherwise the name of the widget's `labelled_by` relation target
    /// (mirroring the publish path's dangling-edge gate). `None` for a
    /// genuinely unnamed node.
    pub announced_label: Option<String>,
    /// Window-local LOGICAL-pixel bounds, with scroll / sticky-pin / paint
    /// transforms folded exactly as the AX publish and hit-test paths fold
    /// them — so a click at the center lands on the control's real ink even
    /// inside a scrolled viewport. `None` for a not-yet-laid-out node.
    pub bounds: Option<openapp_geo::Rect>,
    /// The nearest ancestor in the native publication that is represented by
    /// a hit, following the publication's child-list edges. Native-only
    /// intermediate nodes are skipped; keyed-row controls may have synthetic
    /// item parents. `None` means no represented ancestor or no known native ID
    /// for this hit (including an unallocated item ID). A represented parent
    /// is listed before its children.
    pub parent: Option<AxTarget>,
}

impl AxHit {
    /// Assemble one published-node answer (the runtime's `App::ax_hits`
    /// implementation builds these; a test fixture may too).
    pub fn new(
        target: AxTarget,
        actions: AxPublishedActions,
        node: openapp_a11y::AccessibilityNode,
        announced_label: Option<String>,
        bounds: Option<openapp_geo::Rect>,
        parent: Option<AxTarget>,
    ) -> Self {
        Self {
            target,
            actions,
            node,
            announced_label,
            bounds,
            parent,
        }
    }

    /// The backing [`WidgetId`](openapp_geo::WidgetId) when this hit is a
    /// real arena widget — the composition seam with the pre-existing
    /// by-identity surface (`HeadlessHarness::click`,
    /// `App::widget_bounds`). `None` for a synthetic item.
    pub fn widget_id(&self) -> Option<openapp_geo::WidgetId> {
        match self.target {
            AxTarget::Widget(id) => Some(id),
            AxTarget::Item { .. } => None,
        }
    }
}

/// **A screen-reader-initiated action a headless test drives through
/// the production inbound-AccessKit path.**
///
/// One of these is handed to `App::ax_perform` (via
/// `HeadlessHarness::ax_press` /
/// `ax_set_value` /
/// `ax_focus`), which enqueues
/// the equivalent `accesskit::ActionRequest` on the SAME per-window action
/// router the OS AccessKit adapter feeds — so the next `Runtime::tick`
/// step-1a drain routes it through the identical inbound dispatch a real
/// VoiceOver / Voice Control gesture takes. There is no separate test-only
/// code path: `ax_perform` is the harness end of the production seam.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum AxGesture {
    /// Activate the target — AccessKit `Action::Click`, the VoiceOver
    /// "press" (a synthesized positional press+release at the control's
    /// published centre).
    Press,
    /// Move keyboard focus to the target — AccessKit `Action::Focus`. Only
    /// a widget that actually accepts focus is focused (a node publishing a
    /// focusable role whose widget is not `is_focusable` is declined, the
    /// same gate the pointer path applies).
    Focus,
    /// Set an adjustable numeric control's value — AccessKit
    /// `Action::SetValue` with a numeric payload; the owning widget clamps /
    /// quantizes into its range exactly as a Voice Control "set value to N"
    /// gesture would.
    SetValue(f64),
}

// ─────────────────────────────────────────────────────────────────────────
// Hit-test & focus explainers (hu-03 — headless transparency)
// ─────────────────────────────────────────────────────────────────────────

/// Which dispatch tier a [`HitEntry`] candidate belongs to — the layer the
/// runtime's `MouseDown` routing consults it in.
///
/// The `App::hit_chain` / `crate::headless::HeadlessHarness::hit_chain`
/// walk lists candidates top layer first: [`Popup`](HitLayer::Popup) (mounted
/// popup subtrees — MenuButton dropdowns, picker popovers, the command
/// palette), then [`Overlay`](HitLayer::Overlay) (a runtime overlay in the
/// z-channel that is not a popup-stack entry — the find bar, a grid-cell
/// editor), then [`Root`](HitLayer::Root) (the main widget tree). This is the
/// SAME order + occlusion the production hit-test folds, surfaced WITHOUT
/// dispatching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitLayer {
    /// A mounted popup subtree (topmost dispatch tier).
    Popup,
    /// A runtime overlay in the z-channel that is not a popup-stack entry.
    Overlay,
    /// The main widget tree (the root hit-test walk).
    Root,
}

/// One candidate the hit-test walk considers for a pointer event at a point —
/// surfaced by `App::hit_chain` /
/// `crate::headless::HeadlessHarness::hit_chain` in dispatch order (topmost
/// layer first, innermost-hit first within each subtree), WITHOUT dispatching.
///
/// A test asks "what is under this point, and in what order would a click be
/// offered it" — the transparency seam that replaces blind clicking. With a
/// popup open over a control, the chain lists the popup's hit first
/// ([`layer`](Self::layer) [`HitLayer::Popup`]) and the underlying control
/// after ([`HitLayer::Root`]), so a test can see BOTH the occluder and the
/// occluded candidate the dispatch would (and would not) reach.
///
/// [`PartialEq`] but not [`Eq`] — [`bounds`](Self::bounds) is an
/// `openapp_geo::Rect` (floating-point, no total equality).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct HitEntry {
    /// The candidate widget's arena id.
    pub widget: openapp_geo::WidgetId,
    /// The candidate's [`Widget::type_name`](openapp_geo) — the same
    /// `&'static str` the failure-dump `layout.txt` names, for a legible
    /// chain.
    pub type_name: &'static str,
    /// The candidate's window-local logical-pixel bounds (the rect the walk
    /// tested `point` against).
    pub bounds: openapp_geo::Rect,
    /// Which dispatch tier this candidate sits in.
    pub layer: HitLayer,
}

impl HitEntry {
    /// Assemble one hit-chain candidate.
    pub fn new(
        widget: openapp_geo::WidgetId,
        type_name: &'static str,
        bounds: openapp_geo::Rect,
        layer: HitLayer,
    ) -> Self {
        Self {
            widget,
            type_name,
            bounds,
            layer,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Frame report (hu-01 — headless frame transparency)
// ─────────────────────────────────────────────────────────────────────────

/// One event the runtime dispatched during a frame, as recorded by the
/// headless frame probe and surfaced through [`FrameReport::events`].
///
/// The three fields answer the question a keystroke/click test asks after a
/// tick — "what did the runtime do with the event I fed it": which event
/// [`kind`](Self::kind) it was, which widget the hit-test / focus routing
/// [`delivered it to`](Self::claimed_by), and the [`result`](Self::result)
/// the three-phase dispatcher returned. `claimed_by` is `Some(id)` only when
/// a real arena widget consumed the event through the generic
/// capture/target/bubble walk (the id the routing delivered to); it is `None`
/// for an event a runtime-level interceptor swallowed (undo/redo chord, focus
/// cycle) or one nothing claimed (`Ignored`).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DispatchedEvent {
    /// The `UiEvent` variant tag (`"TextInput"`, `"MouseDown"`, …) — the
    /// same `&'static str` the trace layer uses for the event kind.
    pub kind: &'static str,
    /// The widget the routing delivered the event to when a real arena
    /// widget consumed it, else `None` (see the type-level rustdoc).
    pub claimed_by: Option<openapp_geo::WidgetId>,
    /// The [`EventResult`] the three-phase dispatcher returned for this
    /// event.
    pub result: EventResult,
}

impl DispatchedEvent {
    /// Record one dispatched event.
    pub fn new(
        kind: &'static str,
        claimed_by: Option<openapp_geo::WidgetId>,
        result: EventResult,
    ) -> Self {
        Self {
            kind,
            claimed_by,
            result,
        }
    }
}

/// A value describing what one headless frame did — the transparency seam
/// behind `HeadlessHarness::last_frame`, collecting into a single value the
/// facts a test previously had to reach for one scattered `*_for_test`
/// counter at a time (damage rects, AX build count, taffy node totals) plus
/// the event log the runtime never exposed at all.
///
/// `HeadlessHarness`: crate::headless::HeadlessHarness
/// `HeadlessHarness::last_frame`: crate::headless::HeadlessHarness::last_frame
///
/// The six probe fields ([`events`](Self::events),
/// [`signal_writes`](Self::signal_writes), [`effects_run`](Self::effects_run),
/// [`layout_solved`](Self::layout_solved), [`damage`](Self::damage),
/// [`ax_builds`](Self::ax_builds)) are recorded by the per-window runtime's
/// frame probe during dispatch + the frame passes; the four assembly fields
/// ([`paint_ops`](Self::paint_ops), [`wake`](Self::wake),
/// [`full_clear`](Self::full_clear), [`frame_index`](Self::frame_index)) are
/// filled by `HeadlessHarness::tick` from the paint tee, the wake decision
/// and the surface lifecycle.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FrameReport {
    /// Every event the runtime dispatched this frame, in dispatch order.
    pub events: Vec<DispatchedEvent>,
    /// The number of dirty signals the frame's signal flush(es) drained —
    /// the `signal::flush` `n_signals` total (see
    /// [`openapp_signals::SignalRuntime`] drain stats).
    pub signal_writes: usize,
    /// The number of subscriber notifications the frame's flush(es) ran —
    /// the `signal::flush` `n_subscribers` total (deriveds + effects the
    /// drained writes notified).
    pub effects_run: usize,
    /// The number of widgets whose layout subtree was re-solved this frame
    /// (`n_dirty_subtrees`) — `0` on a fully-skipped layout pass, and always
    /// strictly less than the tree's total node count when the change was
    /// local.
    pub layout_solved: usize,
    /// The exact window-logical damage rects (with position) the frame's
    /// paint pass computed — equal to
    /// `HeadlessHarness::last_damage_rects`.
    pub damage: Vec<openapp_geo::Rect>,
    /// The number of drawing operations the frame issued through the
    /// [`Painter`] surface (counted by the harness's paint tee) — `0` on an
    /// idle-skipped paint.
    pub paint_ops: usize,
    /// The number of AccessKit `TreeUpdate`s the frame's publish step BUILT
    /// (`0` under the VoiceOver-off [`HeadlessAxDemand::Inactive`] default).
    pub ax_builds: usize,
    /// The wake decision [`App::about_to_wait`] returned after the frame.
    pub wake: NextWake,
    /// Whether the frame performed a whole-canvas clear (first frame / a
    /// post-resize frame) rather than a partial-repaint tick.
    pub full_clear: bool,
    /// The harness frame index this report describes.
    pub frame_index: u64,
    /// Why the window still owes a frame AFTER this one,
    /// read once the wake decision was made. Filled by the app's
    /// `App::take_frame_report`; an app without per-window runtimes leaves
    /// it at its all-clear default.
    pub owes: FrameDebt,
}

impl FrameReport {
    /// An empty report for frame `frame_index` with wake decision `wake`: no
    /// events, every count `0`, no damage, a partial (not full-clear) frame
    /// and an all-clear [`FrameDebt`]. The recorder fills the remaining
    /// public fields in place.
    pub fn new(frame_index: u64, wake: NextWake) -> Self {
        Self {
            events: Vec::new(),
            signal_writes: 0,
            effects_run: 0,
            layout_solved: 0,
            damage: Vec::new(),
            paint_ops: 0,
            ax_builds: 0,
            wake,
            full_clear: false,
            frame_index,
            owes: FrameDebt::default(),
        }
    }
}

/// **Why a window owes another frame.**
///
/// One field per arm of [`App::window_needs_redraw`] (the window side) plus
/// the thread's pending-work gate behind a `Soon` wake (the loop side), so a
/// window that never goes idle names its producer instead of a bare
/// `needs_redraw true`. [`Self::window_owes`] is `window_needs_redraw`'s
/// answer, arm for arm.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FrameDebt {
    /// The window is occluded: it is drawn for nothing, whatever it owes.
    pub occluded: bool,
    /// The window's own attributed pending paint (a pseudo-state or model
    /// mark made for this window).
    pub owed_paint: bool,
    /// The conservative wake-all bit: an unattributable paint every window
    /// owes. Reported when it is what makes this window owe a paint (the
    /// window holds no entry of its own).
    pub broadcast_paint: bool,
    /// The window's bucket of the pending widget-dirty queue (a signal this
    /// window's widgets read was written).
    pub widget_dirty: bool,
    /// A locale switch flipped the window's resolved direction.
    pub direction_change: bool,
    /// The window's runtime carries its own dirty state (arena dirty bits, a
    /// running animation, an owed caret repaint).
    pub runtime_dirty: bool,
    /// The thread's pending-work gate a `Soon` wake answers (dirty signals or
    /// computations, a queued reclaim, an owed paint anywhere).
    pub pending_work: bool,
    /// The global owed-paint flag behind that gate's paint arm.
    pub paint_gate: bool,
    /// The owners (opaque window tokens) holding an attributed pending paint,
    /// ascending. An owner no live window answers to keeps [`Self::paint_gate`]
    /// up with nobody to pay it off.
    pub paint_owners: Vec<u64>,
    /// Recorded attribution of unserved native read observers. These diagnostic
    /// descriptions do not query, acknowledge or own any reactive work.
    pub pending_observers: Vec<String>,
}

impl FrameDebt {
    /// Whether the window owes a frame: [`App::window_needs_redraw`]'s answer.
    pub fn window_owes(&self) -> bool {
        !self.occluded
            && (self.owed_paint
                || self.broadcast_paint
                || self.widget_dirty
                || self.direction_change
                || self.runtime_dirty)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Headless AX demand (G75 — production-parity AX modelling in the harness)
// ─────────────────────────────────────────────────────────────────────────

/// The AccessKit adapter demand a `HeadlessHarness` models on its
/// per-window runtime (G75).
///
/// In production the per-window runtime reads the installed
/// `accesskit_macos` adapter's activation phase and builds only what the
/// adapter can consume (the lazy-publish gate): *nothing* while no AT client
/// is active (VoiceOver off — the shipped default), a self-contained full
/// tree on the activation frame, the per-frame incremental payload while a
/// client is live. A headless harness installs **no** adapter, and a runtime
/// with no installed handle historically read the missing handle as the
/// always-consuming `Incremental` phase — so every headless keystroke built
/// (and dropped) a full document-scale `TreeUpdate`, inflating perf numbers
/// 2.3× over the VoiceOver-off frame the shipped app actually runs (a
/// consumer measured 5.25 ms headless vs 2.29 ms production for the same
/// keystroke, GAPS G75).
///
/// This platform-level enum lets a harness state which phase it is modelling.
/// It mirrors the widget layer's `AdapterDemand` (which platform cannot name
/// — `openapp-widget` sits above `openapp-platform`); the framework's
/// `WidgetApp` maps the two 1:1 when it installs the modelling adapter on the
/// matching window's runtime.
///
/// `HeadlessHarness`: crate::headless::HeadlessHarness
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeadlessAxDemand {
    /// No AT client active — the VoiceOver-off production steady state and
    /// the harness **default**. The runtime builds nothing; a keystroke frame
    /// performs no AX tree build (`App::headless_ax_publish_count` stays
    /// flat).
    Inactive,
    /// An AT client activated against a placeholder tree: the next forwarded
    /// update must be a self-contained full tree (the activation frame).
    FullTree,
    /// A live AT client (VoiceOver on): the per-frame incremental payload is
    /// built and forwarded every dirty frame. This is the phase every AX
    /// witness authored before G75 implicitly relied on.
    Incremental,
}

impl HeadlessAxDemand {
    /// Whether an AT client is active, so the runtime builds a tree at all
    /// (every phase but [`Self::Inactive`]).
    pub fn builds_tree(self) -> bool {
        match self {
            Self::Inactive => false,
            Self::FullTree | Self::Incremental => true,
        }
    }

    /// Whether the next forwarded update must be a self-contained full tree
    /// (the activation frame, [`Self::FullTree`]).
    pub fn needs_full_tree(self) -> bool {
        match self {
            Self::FullTree => true,
            Self::Inactive | Self::Incremental => false,
        }
    }
}

/// **A headless MACHINERY door's answer.**
///
/// The headless harness reaches an app through `App` trait methods (its
/// DOORS). Some of them the harness's own machinery calls on EVERY app — at
/// construction, per paint, in the settle loop, on drop — raw apps included:
/// there, "this App has no such facility" is a correct answer, not a failure.
/// It is a TYPE, never a silent `let _ = …;`, so no caller can read it as a
/// fact: the machinery calls [`Self::machinery`] (skip), and every public
/// harness accessor that NEEDS the door calls [`Self::expect_facility`]
/// (panic naming the door and the fix). A door no machinery calls has no
/// quiet answer at all — its trait default panics.
///
/// These doors are reachable only from the headless harness, which exists only
/// under `openapp-platform/__test-support`: a panic here is a loud TEST failure,
/// never a production panic.
#[must_use = "a headless door's answer says whether the App has the facility — `.machinery()` or `.expect_facility(..)`"]
#[derive(Clone, Debug, PartialEq)]
pub enum HeadlessAnswer<T> {
    /// The `App` does not implement this door (a raw-painter app, or a
    /// `WidgetApp` built without `openapp-widget`'s `__test-support` feature).
    NoFacility,
    /// The door ran and answered.
    Value(T),
}

impl<T> HeadlessAnswer<T> {
    /// The harness's OWN machinery: an app without the facility has nothing
    /// to do here, so the answer is dropped either way.
    pub fn machinery(self) {}

    /// A public accessor that needs the door: the value, or a panic naming
    /// the door and the fix.
    #[track_caller]
    pub fn expect_facility(self, door: &str) -> T {
        match self {
            Self::Value(v) => v,
            Self::NoFacility => absent_door(door),
        }
    }
}

/// The one message of a door the `App` under test does not implement: which
/// door, and how to get it.
#[cold]
#[track_caller]
pub(crate) fn absent_door(door: &str) -> ! {
    panic!(
        "App::{door}: the App under test does not implement this headless door — a bare App \
         cannot be driven through it (mount a WidgetApp), and a WidgetApp has it only with \
         `openapp-widget`'s `__test-support` feature (the door is absent without it)"
    )
}

/// **The one trace-origin door.** Every record captured while the
/// returned guard is held is stamped with `window` as its `origin_window`
/// (read at capture time through `openapp_trace::current_trace_origin`). The
/// ONLY place a window's trace origin is entered: both platform drivers (winit
/// and the headless harness) enter it at their per-window entry points (a
/// window's events, its frame, its creation and close), and `openapp-widget`'s
/// `Runtime::trace_scope` delegates here for the app's per-window work. A
/// record's origin is therefore the window whose work emitted it, stamped at
/// emission — never inferred later, and never `0` while a window's work is on
/// the stack. Nesting composes (the guard restores the prior origin on drop).
#[doc(hidden)]
#[must_use = "the origin ends when this guard drops; bind it to a named local"]
pub fn enter_window_trace_scope(window: WindowId) -> openapp_trace::TraceOriginScope {
    openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(window.raw().get()))
}

// ─────────────────────────────────────────────────────────────────────────
// App trait
// ─────────────────────────────────────────────────────────────────────────

/// User-implemented application trait. Multi-window-aware: every callback
/// names the [`WindowId`] it concerns. Single-window apps ignore the
/// parameter (their window is [`WindowId::MAIN`]).
///
/// User-implementable: required `on_event`, `draw`; every other item has a default.
/// The headless-harness hooks (environment injection, frame probes, layout and
/// accessibility queries) exist only in test-support builds: the `App` an app
/// writes in a normal build carries the production methods alone.
pub trait App: 'static {
    /// Native acceptance probe observation after a successful wgpu present.
    /// Scheduling and submission still use the production event loop.
    #[cfg(all(
        feature = "__test-support",
        any(
            all(feature = "gpu-metal", target_os = "macos"),
            all(feature = "gpu-vulkan", windows),
            all(feature = "gpu-graphite", target_os = "linux")
        )
    ))]
    #[doc(hidden)]
    fn compositor_presented_for_test(
        &mut self,
        _window: WindowId,
        _compositor: &mut openapp_paint::__private::compositor::GpuCompositor,
    ) {
    }

    /// The synchronous application-wide quit policy, captured at run start.
    fn quit_policy(&self) -> crate::QuitPolicy {
        crate::QuitPolicy::Allow
    }
    /// Prepare visible native editor input synchronously before quit policy.
    /// False cancels this exact attempt without consulting policy or tearing down.
    /// WidgetApp supplies the mounted input protocol; raw App implementations
    /// with custom input must provide their corresponding safe preparation.
    #[doc(hidden)]
    fn prepare_quit_input(&mut self) -> bool {
        true
    }
    /// Revalidate the same input owners after application policy, before the
    /// lifecycle reserves or commits quit. This is not a historical source read.
    #[doc(hidden)]
    fn quit_input_is_settled(&self) -> bool {
        true
    }
    /// App-owned window runtimes still requiring retirement, including prepared
    /// runtimes whose native windows have not materialized yet.
    #[doc(hidden)]
    fn quit_window_ids(&self) -> Vec<WindowId> {
        Vec::new()
    }
    /// Transfer the app-owned one-shot cleanup to the running lifecycle.
    #[doc(hidden)]
    fn take_final_teardown(&mut self) -> Option<Box<dyn FnOnce()>> {
        None
    }

    /// **The window this app stands for** — the ONE identity
    /// door. A single-window app is [`WindowId::MAIN`] (this default); an app
    /// built for another window (`openapp_widget::WidgetApp::new_as`) returns
    /// that window, and everything that addresses "the app's window" — the
    /// headless harness, the menu bar registry, the window-geometry key —
    /// reads it here. An `App` that wraps another app and forwards its methods
    /// MUST forward this one too, or it silently reports `MAIN` (pinned by the
    /// forwarding arm in openapp-platform's tests).
    fn primary_window(&self) -> WindowId {
        WindowId::MAIN
    }

    /// Receive native pointer coordinates and presentation authority facts.
    /// This does not imply keyboard focus or dispatch a movement event.
    fn pointer_facts_changed(&mut self, _window: WindowId, _facts: crate::PointerFacts) {}

    /// Terminate button bookkeeping when a native release has no trustworthy
    /// position. This must not activate a spatial target at invented coordinates.
    fn pointer_released_without_position(
        &mut self,
        _window: WindowId,
        _button: crate::event::MouseButton,
        _modifiers: crate::event::Modifiers,
    ) {
    }

    /// Handle a [`UiEvent`] targeting a specific window.
    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult;

    /// Paint the contents of a specific window.
    ///
    /// `painter` is a trait-object reference to the framework's `Painter`
    /// for the window's current frame (the Skia painter of the window's
    /// backend).
    fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size);

    /// Called when no events are pending; return when to wake next.
    /// Default: [`NextWake::Idle`] — wait for the next platform event.
    fn about_to_wait(&mut self) -> NextWake {
        NextWake::Idle
    }

    /// Advance any in-flight animations by an EXPLICIT `delta`.
    ///
    /// Production [`about_to_wait`](App::about_to_wait) computes a
    /// wall-clock delta (`Instant::now()` minus the previous tick,
    /// clamped) and feeds it to the per-window animation driver. In a
    /// fast headless loop that wall-clock delta is ~0, so animations
    /// never progress between [`HeadlessHarness::tick`](crate::headless::HeadlessHarness::tick) calls
    /// (`crates/openapp-platform/src/headless.rs`). This hook lets a test
    /// harness drive the SAME per-window `advance_animations` loop with a
    /// deterministic, caller-supplied `delta` — the seam
    /// [`HeadlessHarness::advance`](crate::headless::HeadlessHarness::advance) composes ahead of its `tick`.
    ///
    /// Default: no-op. Only `App` impls that own per-window animation
    /// state (the framework's `openapp_widget::WidgetApp`) override it;
    /// the test-harness ([`HeadlessHarness`](crate::headless::HeadlessHarness),
    /// itself a `__test-support` consumer) is the consumer. The hook exists
    /// only under `cfg(any(test, feature = "__test-support"))`; production
    /// drives animations from the wall-clock `about_to_wait` arm.
    #[cfg(any(test, feature = "__test-support"))]
    fn advance_animations(&mut self, _delta: std::time::Duration) {}

    /// Advance any registered per-window INTERVALS to an explicit absolute
    /// `now` (the deterministic time-injection seam mirroring
    /// [`Self::advance_animations`] for the discrete-event timer facility).
    ///
    /// Production [`about_to_wait`](App::about_to_wait) drives intervals at
    /// `Instant::now()`; in a fast headless loop real wall-clock barely moves
    /// between [`HeadlessHarness::tick`](crate::headless::HeadlessHarness::tick) calls, so a `500 ms` interval (the
    /// focus-gated caret blink) never fires. This hook lets the harness drive
    /// the SAME per-window `advance_intervals_at(now)` fold with a synthetic
    /// `now` it accumulates from the caller-supplied deltas, so a deterministic
    /// `advance(500 ms)` step lands the blink toggle.
    ///
    /// Default: no-op. Only the framework's `openapp_widget::WidgetApp`
    /// overrides it; [`HeadlessHarness::advance`](crate::headless::HeadlessHarness::advance)
    /// is the consumer. Like every harness hook on this trait, it exists only
    /// under `cfg(any(test, feature = "__test-support"))`.
    #[cfg(any(test, feature = "__test-support"))]
    fn advance_intervals(&mut self, _now: Instant) {}

    /// The laid-out bounds of `widget_id` in `window`, as recorded by the last
    /// layout pass — the inspection seam
    /// [`HeadlessHarness::click`](crate::headless::HeadlessHarness::click) reads
    /// so a test can click a widget BY IDENTITY instead of guessing pixel
    /// coordinates.
    ///
    /// **Two-level `Option`.** The OUTER `Option` says whether this `App`
    /// *implements* the probe: `None` = it does not (a bare non-widget `App`);
    /// `Some(inner)` = it does. The INNER `Option` is the answer: `Some(rect)`
    /// when the widget is laid out, `None` when it is not. A bare `App` cannot
    /// be distinguished from a widget that is merely un-laid-out without this
    /// split — the whole point of it, which stops a harness accessor over a
    /// bare `App` from reading a vacuous "empty" as a real answer.
    ///
    /// Default: `None` (this `App` does not implement the probe). Only an `App`
    /// that owns a laid-out widget tree (the framework's
    /// `openapp_widget::WidgetApp`, and the umbrella newtype that wraps it)
    /// overrides it, returning `Some(..)` and delegating the inner answer to the
    /// per-window runtime's layout snapshot. Mirrors the
    /// [`advance_animations`](App::advance_animations) default-no-op precedent
    /// (test-support gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn widget_bounds(
        &self,
        _window: WindowId,
        _widget_id: openapp_geo::WidgetId,
    ) -> Option<Option<openapp_geo::Rect>> {
        None
    }

    /// The widget currently holding keyboard focus in `window` — the seam
    /// `HeadlessHarness::focused_widget` reads to assert focus after a click.
    /// Returns `None` when nothing is focused.
    ///
    /// Default: `None`. Only `openapp_widget::WidgetApp` (and the umbrella
    /// newtype) override it, delegating to the per-window focus manager.
    #[cfg(any(test, feature = "__test-support"))]
    fn focused_widget(&self, _window: WindowId) -> Option<openapp_geo::WidgetId> {
        None
    }

    /// **The cursor icon `window`'s cursor-resolution walk last resolved.**
    ///
    /// The introspection seam
    /// [`HeadlessHarness::last_resolved_cursor`](crate::headless::HeadlessHarness::last_resolved_cursor)
    /// reads so a headless test (or the consumer) can observe the resolved
    /// pointer shape after a `MouseMove` WITHOUT installing a
    /// `Runtime::set_cursor_icon_request` recording closure. Reflects the per-window runtime's
    /// deduped `last_cursor` cell — the CURRENT resolved cursor, seeded to
    /// `CursorIcon::Default` before the first `MouseMove` and reset to it on
    /// `MouseLeave`.
    ///
    /// Default: [`CursorIcon::Default`](openapp_geo::CursorIcon::Default). Only `openapp_widget::WidgetApp` (and
    /// the umbrella newtype) override it, delegating to the per-window runtime.
    /// Mirrors the [`focused_widget`](App::focused_widget) precedent (trait
    /// default, test-support gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn last_resolved_cursor(&self, _window: WindowId) -> openapp_geo::CursorIcon {
        openapp_geo::CursorIcon::Default
    }

    /// The number of popups currently mounted in `window`'s per-window popup
    /// stack — the introspection seam
    /// [`HeadlessHarness::open_popup_count`](crate::headless::HeadlessHarness::open_popup_count)
    /// reads so a headless test can assert "a popup/overlay is open" WITHOUT
    /// pixel-probing the region where the dropdown renders.
    ///
    /// After the Popup arena-content migration a popup TRIGGER (MenuButton,
    /// Combobox/font-picker, ColorWell) mounts its content in the OVERLAY tree,
    /// off the main focus path — so a click that opens a popup returns
    /// [`EventResult::Ignored`] and leaves
    /// [`focused_widget`](App::focused_widget) `None` even when it succeeded.
    /// Neither is a reliable "did it open" signal; this count is. It reflects
    /// the arena's currently-mounted popup subtrees (MenuButton dropdowns,
    /// picker popovers, the command palette, self-managed picker popups) — NOT
    /// modal dialogs (a separate stack) nor the banner/debug overlay layer.
    ///
    /// Default: `0`. Only `openapp_widget::WidgetApp` (and the umbrella
    /// newtype) override it, delegating to the per-window runtime's popup
    /// stack. Mirrors the [`focused_widget`](App::focused_widget) precedent
    /// (trait default, test-support gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn open_popup_count(&self, _window: WindowId) -> usize {
        0
    }

    /// The widget-root ids of the popups currently mounted in `window`, topmost
    /// LAST (the same z-order as the underlying stack). The enumerating
    /// companion to [`Self::open_popup_count`] — a test that needs to NAME the
    /// mounted popup (assert its identity, or feed it to
    /// [`widget_bounds`](App::widget_bounds)) reads this instead of only its
    /// length.
    ///
    /// Default: `None` (this `App` does not implement the probe). Only
    /// `openapp_widget::WidgetApp` (and the umbrella newtype) override it,
    /// returning `Some(ids)` (`Some(empty)` when implemented but no popup is
    /// mounted).
    #[cfg(any(test, feature = "__test-support"))]
    fn mounted_popup_ids(&self, _window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        None
    }

    /// Every accessibility node currently published for `window` — the
    /// lookup seam behind `HeadlessHarness::find_by_label` /
    /// `find_by_role`, so a headless test resolves controls by the SAME
    /// accessibility metadata AT clients consume instead of hard-coding
    /// dump-derived pixel constants.
    ///
    /// Coverage contract (the framework override): the MAIN widget tree
    /// PLUS every mounted popup subtree (menus, dropdown bodies, pickers —
    /// popups are detached arena roots a main-tree walk would miss), with
    /// synthetic collection items (tabs, options, rows) expanded as
    /// [`AxTarget::Item`] hits. Pending-removal subtrees and
    /// accessibility-suppressed widgets are excluded, mirroring the publish
    /// path. Grid-cell subtrees (`accessibility_grids`) and the
    /// overlay-producer layer (toasts/banners) are NOT enumerated —
    /// neither has a clickable widget/item identity.
    ///
    /// Default: `None` (this `App` does not implement the probe). Only an
    /// `App` that owns a widget tree (`openapp_widget::WidgetApp`, and the
    /// umbrella newtype) overrides it, returning `Some(hits)` (`Some(empty)`
    /// when implemented but nothing is published), mirroring the
    /// [`widget_bounds`](App::widget_bounds) precedent (trait default,
    /// test-support gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn ax_hits(&self, _window: WindowId) -> Option<Vec<AxHit>> {
        None
    }

    /// **Perform a screen-reader `action` on `target` in `window`.**
    ///
    /// Enqueues the equivalent `accesskit::ActionRequest` on the window's
    /// per-window action router — the SAME channel the OS AccessKit adapter's
    /// `do_action` callback feeds — so the next `Runtime::tick` step-1a drain
    /// routes it through the production inbound-AccessKit dispatch (the
    /// identical path a real VoiceOver / Voice Control gesture takes). The
    /// caller ticks once after to let the drain run. Returns `true` iff the
    /// request was enqueued (the target resolved to a routable node id).
    ///
    /// This never calls a widget's action handler directly: it feeds the
    /// router and lets the runtime dispatch, so a test drives the control
    /// EXACTLY as an assistive technology would.
    ///
    /// Default: `false` (a bare `App` owns no widget tree / router). Only an
    /// `App` that owns a laid-out widget tree
    /// (`openapp_widget::WidgetApp`, and the umbrella newtype) overrides it,
    /// mirroring the [`ax_hits`](App::ax_hits) precedent.
    #[cfg(any(test, feature = "__test-support"))]
    fn ax_perform(&mut self, _window: WindowId, _target: AxTarget, _action: AxGesture) -> bool {
        false
    }

    /// **The hit-test candidate chain at `pos` in `window`.**
    ///
    /// The candidates the runtime's `MouseDown` routing would consider for a
    /// pointer event at `pos`, in dispatch order (popup stack top-down, then
    /// z-channel overlays, then the root hit-test), WITHOUT dispatching —
    /// each a [`HitEntry`] (id + type name + bounds + [`HitLayer`]). Innermost
    /// hit first within each subtree, so `chain[0]` is the topmost thing under
    /// the point and a later [`HitLayer::Root`] entry names the control a popup
    /// is occluding. The seam
    /// [`HeadlessHarness::hit_chain`](crate::headless::HeadlessHarness::hit_chain)
    /// reads so a test can ask "what is under this point" instead of clicking
    /// blind.
    ///
    /// A pure query — it must NOT mutate hover / pressed / focus state.
    ///
    /// Default: `None` (this `App` does not implement the probe). Only an
    /// `App` that owns a laid-out widget tree (`openapp_widget::WidgetApp`, and
    /// the umbrella newtype) overrides it, returning `Some(chain)`
    /// (`Some(empty)` when implemented but nothing is under the point),
    /// mirroring the [`ax_hits`](App::ax_hits) precedent (trait default,
    /// test-support gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn hit_chain(&self, _window: WindowId, _pos: openapp_geo::Point) -> Option<Vec<HitEntry>> {
        None
    }

    /// **The keyboard tab order of `window`.**
    ///
    /// The focusable widgets in `window` in Tab-traversal order — the SAME
    /// ring the runtime's focus manager cycles on a Tab keypress, so the
    /// explainer agrees with the real traversal. The seam
    /// [`HeadlessHarness::tab_order`](crate::headless::HeadlessHarness::tab_order)
    /// reads so a test can assert the tab order directly instead of pressing
    /// Tab and inferring.
    ///
    /// A pure query — it reports the ring WITHOUT mutating focus or the cached
    /// ring.
    ///
    /// Default: `None` (this `App` does not implement the probe). Only
    /// `openapp_widget::WidgetApp` (and the umbrella newtype) override it,
    /// returning `Some(ring)` (`Some(empty)` when implemented but nothing is
    /// focusable).
    #[cfg(any(test, feature = "__test-support"))]
    fn tab_order(&self, _window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        None
    }

    /// **The ancestor path root→`id` in `window`.**
    ///
    /// The arena ancestors of `id`, root FIRST and `id` LAST (inclusive) —
    /// the containment chain a focus/hit explainer walks to see where a widget
    /// sits in the tree. The seam
    /// [`HeadlessHarness::focus_path`](crate::headless::HeadlessHarness::focus_path)
    /// reads it. Empty when `id` is not mounted.
    ///
    /// Default: `None` (this `App` does not implement the probe). Only
    /// `openapp_widget::WidgetApp` (and the umbrella newtype) override it,
    /// returning `Some(path)` (`Some(empty)` when implemented but `id` is not
    /// mounted).
    #[cfg(any(test, feature = "__test-support"))]
    fn focus_path(
        &self,
        _window: WindowId,
        _id: openapp_geo::WidgetId,
    ) -> Option<Vec<openapp_geo::WidgetId>> {
        None
    }

    /// **Flameflood fix — per-window redraw selection.**
    ///
    /// When [`Self::about_to_wait`] returns [`NextWake::Soon`], the
    /// platform's `about_to_wait` handler must request a redraw for the
    /// windows that actually owe a frame — and ONLY those. Pre-fix it
    /// fanned `request_redraw` to EVERY owned window, so a DevTools-only
    /// reactive `Signal::set` (whose dirty widgets live in the DevTools
    /// window's arena ONLY) spuriously woke + ticked the inspected MAIN
    /// window, flooding the shared trace ring with MAIN's spurious frame
    /// (a DevTools feedback loop through the cross-window WAKE path).
    ///
    /// This query lets the platform window-scope that fan-out: on a
    /// `Soon` wake it asks each owned window `window_needs_redraw(id)` and
    /// redraws only the ones that answer `true`.
    ///
    /// **Conservative default = `true`.** Custom `App` impls (test
    /// harnesses, a minimal hello-window, bespoke platform clients) that do
    /// not track per-window dirtiness keep the historical all-windows
    /// fan-out by inheriting this default — `Soon` then redraws every
    /// window exactly as before. The framework's `WidgetApp` overrides to
    /// answer per-window.
    ///
    /// **Binding safety constraints the override must honor** (see the
    /// `WidgetApp` impl in `openapp-widget`):
    /// - Pseudo-state repaints (HOVER/PRESS/FOCUS) and shared-model
    ///   mutations attribute to their OWNING window via the per-window
    ///   pending-paint set
    ///   (`SignalRuntime::owner_has_pending_paint`), so the override may wake
    ///   only the owing window. A genuinely-unattributable mark (no ambient
    ///   window scope) raises the explicit global broadcast, which
    ///   `owner_has_pending_paint` reports for EVERY window — the
    ///   conservative wake-all fallback that keeps the inspector from going
    ///   blind to a real inspected-window frame.
    /// - A window with an ACTIVE animation/overlay tick must still report
    ///   `true` (the animation-start race — the all-windows fan-out's original
    ///   reason).
    fn window_needs_redraw(&self, window: WindowId) -> bool {
        let _ = window;
        true
    }

    /// Adjust `window`'s configuration before native creation. The widget
    /// application uses this to supply its desktop identity to every window
    /// and to seed a remembered window's saved frame (api-deref-removal).
    /// `window` is the id the window is about to be created under: the app's
    /// primary window for the initial `run_app` window, the pre-allocated id
    /// for a `WindowHandle::open` request.
    fn configure_window(&self, _window: WindowId, _config: &mut WindowConfig) {}

    /// Allocate application state for a new native window.
    fn create_window(&mut self, config: WindowConfig) -> WindowId {
        let _ = config;
        WindowId::MAIN
    }

    /// A window is closing: release the app's state for it. Runs on every
    /// close path — the user's (after the window's
    /// [`ClosePolicy`](crate::ClosePolicy) allowed it), the app's own
    /// [`WindowHandle::close`](crate::WindowHandle::close) and a committed
    /// quit. Only the user's close of a non-last window honors a `false`
    /// return (the window stays); the other paths close regardless, so an
    /// application's "save before closing" belongs in
    /// [`WindowConfig::close_policy`](crate::WindowConfig::close_policy).
    /// Default: `true`.
    fn on_window_close(&mut self, window: WindowId) -> bool {
        let _ = window;
        true
    }

    /// Called by the platform after a window from a deferred
    /// `WindowHandle::open(config)` request has been materialized on the
    /// next event-loop tick.
    ///
    /// `WindowHandle::open` cannot synchronously create a winit window because the dispatcher closure
    /// runs from inside `App::on_event` callbacks where winit's
    /// `&ActiveEventLoop` is unreachable. The platform instead pre-
    /// allocates a [`WindowId`] and enqueues a creation request; the next
    /// `about_to_wait` callback drains the queue, materializes each window,
    /// and then calls this hook so framework `App` impls can allocate per-
    /// window state (widget arenas, signal scopes, etc.) for the new id.
    ///
    /// The `&WindowHandle` parameter is a freshly-minted handle bound to
    /// the platform's runtime-windows registry for `id`. This is the
    /// canonical seam for per-window callback registration that needs to
    /// forward back into the platform layer (the production driver is the
    /// IME cursor-area callback registered by
    /// `openapp_widget::WidgetApp::window_created` so the post-paint
    /// step-7 publisher can call
    /// [`crate::window::WindowHandle::set_ime_cursor_area`] without
    /// going through `App::on_event`). Custom `App` impls that don't
    /// need this affordance ignore the parameter.
    ///
    /// Default: no-op. The framework's `WidgetApp` (in `openapp-widget`)
    /// overrides to allocate a per-window `Runtime` AND register the
    /// IME cursor-area callback that captures `handle.clone()`. Custom
    /// `App` impls override only if they need per-window state.
    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        let _ = (id, config, handle);
    }

    /// Native occlusion changed (including AppKit miniaturization).
    /// Pause rendering and animation clocks until the window is visible.
    fn on_window_occluded(&mut self, window: WindowId, occluded: bool) {
        let _ = (window, occluded);
    }

    /// Native minimized state changed, independently of ordinary occlusion.
    fn on_window_minimized(&mut self, window: WindowId, minimized: bool) {
        let _ = (window, minimized);
    }

    /// **Headless device-scale injection** (round-to-pixel snapping
    /// support; the scale is pulled per frame, never pushed).
    ///
    /// In production the per-window scale source is installed in
    /// [`App::window_created`], forwarding to
    /// [`crate::window::WindowHandle::scale_factor`] so each frame's
    /// `MeasureCtx` scale factor / `PaintCtx.scale_factor` carry the REAL
    /// device scale (the prerequisite the snap helpers build on). The
    /// headless test harness never runs `window_created` (there is no live
    /// winit window — `empty_window_handle_for_test_support` reports
    /// `1.0`), so without this hook a `HeadlessHarness::with_scale_factor`
    /// surface would render at `scale` on the CANVAS while the widget
    /// paint contexts still read `1.0` — and any scale-dependent paint-time
    /// transform (round-to-pixel snapping) would snap to the wrong grid.
    ///
    /// The harness calls this once in
    /// [`crate::headless::HeadlessHarness::with_scale_factor`] so the app
    /// can install a CONSTANT-scale source matching the surface scale (the
    /// headless analog of the live-window pull). The contexts then carry
    /// the same `scale` the canvas was magnified by.
    ///
    /// **Default.** [`HeadlessAnswer::NoFacility`] — custom
    /// `App` impls that don't build per-window `Runtime` contexts (a minimal
    /// hello-window, raw-painter test apps) have no scale to install. The
    /// harness's construct / replay machinery skips the answer; a test that
    /// ASKS for a scale (`HeadlessHarness::set_scale_factor`, the stale-scale
    /// faults) panics naming the fix. The framework's `WidgetApp` (in
    /// `openapp-widget`) overrides to install a constant `scale_provider` on
    /// the matching window's `Runtime`.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_scale_factor(&mut self, window: WindowId, scale: f32) -> HeadlessAnswer<()> {
        let _ = (window, scale);
        HeadlessAnswer::NoFacility
    }

    /// **Headless AccessKit-demand injection** (G75 — production-parity perf
    /// modelling in the harness).
    ///
    /// Model the AccessKit adapter activation phase this window's runtime
    /// should run under. The headless harness installs no live adapter, and a
    /// runtime with no installed handle reads the missing handle as the
    /// always-consuming `Incremental` phase — so every headless keystroke
    /// builds (and drops) a full document-scale `TreeUpdate`, overstating the
    /// shipped VoiceOver-off frame 2.3× (GAPS G75). This hook lets the harness
    /// install a demand-reporting adapter so a perf measurement models the
    /// production default ([`HeadlessAxDemand::Inactive`], VoiceOver off) and
    /// an AX witness opts explicitly INTO the publishing phase it depends on
    /// ([`HeadlessAxDemand::Incremental`]).
    ///
    /// The harness calls this once in
    /// [`crate::headless::HeadlessHarness::with_scale_factor`] (defaulting to
    /// `Inactive`) and again from
    /// [`crate::headless::HeadlessHarness::with_ax_demand`].
    ///
    /// **Default.** [`HeadlessAnswer::NoFacility`] — custom
    /// `App` impls without per-window AccessKit runtimes (a minimal
    /// hello-window, raw-painter test apps) have no adapter to install. The
    /// harness's construct-time `Inactive` install skips the answer;
    /// [`crate::headless::HeadlessHarness::with_ax_demand`] panics naming the
    /// fix. The framework's `WidgetApp` (in `openapp-widget`, under its
    /// `__test-support` feature) overrides to install a demand-reporting adapter
    /// on the matching window's `Runtime`, and to feed
    /// [`Self::headless_ax_publish_count`].
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_ax_demand(
        &mut self,
        window: WindowId,
        demand: HeadlessAxDemand,
    ) -> HeadlessAnswer<()> {
        let _ = (window, demand);
        HeadlessAnswer::NoFacility
    }

    /// **Headless AX-build observability** (G75) — the number of AccessKit
    /// `TreeUpdate`s this window's runtime has BUILT and forwarded to the
    /// harness's demand-modelling adapter since it was installed.
    ///
    /// The honest, band-aid-immune observable behind
    /// [`crate::headless::HeadlessHarness::ax_publish_count`]: it counts real
    /// forwards through the production `Runtime::tick` publish step, so it
    /// stays flat under [`HeadlessAxDemand::Inactive`] (no tree is built to
    /// forward — the whole point of the VoiceOver-off default) and climbs one
    /// per dirty frame under [`HeadlessAxDemand::Incremental`].
    ///
    /// **Default — panics**, naming the door and the fix: an
    /// `App` that installs no modelling adapter has no count, and a silent `0`
    /// would make "no AX build happened" assertions vacuous. The framework's
    /// `WidgetApp` implements it under its `__test-support` feature.
    #[cfg(any(test, feature = "__test-support"))]
    fn headless_ax_publish_count(&self, window: WindowId) -> usize {
        let _ = window;
        absent_door("headless_ax_publish_count")
    }

    /// **Headless damage-set introspection** — the exact per-window
    /// logical-pixel damage rects (with position) the LAST paint pass
    /// computed.
    ///
    /// Behind [`crate::headless::HeadlessHarness::last_damage_rects`]: lets a
    /// damage-shape test assert the frame's damage directly (a narrow caret
    /// sliver vs a whole-window repaint) instead of spying on the painter's
    /// clip ops. Empty before the first laid-out frame.
    ///
    /// **Default.** `None` (this `App` does not implement the probe) —
    /// only an `App` that owns per-window paint runtimes
    /// (`openapp_widget::WidgetApp`) records damage, returning `Some(rects)`
    /// (`Some(empty)` before the first laid-out frame); mirrors the
    /// [`widget_bounds`](App::widget_bounds) / [`ax_hits`](App::ax_hits)
    /// trait default (test-support gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn last_damage_rects(&self, window: WindowId) -> Option<Vec<openapp_geo::Rect>> {
        let _ = window;
        None
    }

    /// **The focused caret's current blink `visible` state in
    /// `window`**, or `None` when no caret-bearing widget is focused.
    ///
    /// Behind [`crate::headless::HeadlessHarness::focused_caret_visible`]: the
    /// `slow_paint` fault witness counts caret blink toggles across a run to
    /// prove that a stalled paint's clock jump never makes the blink interval
    /// BURST (timer catch-up fires at most once per frame). Reads the genuine
    /// per-caret `visible` Signal, never a harness counter.
    ///
    /// **Default — panics**, naming the door and the fix: the
    /// door's `None` means "no caret-bearing widget is focused", so it cannot
    /// also mean "this App has no caret facility". The framework's `WidgetApp`
    /// implements it under its `__test-support` feature.
    #[cfg(any(test, feature = "__test-support"))]
    fn focused_caret_visible(&self, window: WindowId) -> Option<bool> {
        let _ = window;
        absent_door("focused_caret_visible")
    }

    /// **Every laid-out widget's `(id, bounds)` in `window`**, in
    /// window-LOGICAL pixels, as recorded by the last layout pass.
    ///
    /// Behind [`crate::headless::HeadlessHarness::annotations`]: the grey
    /// widget-bounds layer of an annotated frame dump (the failure bundle's
    /// `frame.annotated.png`, testkit's `dump`) is drawn from
    /// this snapshot, so a pixel test can see WHICH widget a pixel belongs to.
    ///
    /// **Default.** `None` (this `App` does not implement the probe) —
    /// only an `App` that owns a laid-out widget tree
    /// (`openapp_widget::WidgetApp`) records bounds, returning `Some(pairs)`
    /// (`Some(empty)` before the first layout pass); mirrors the
    /// [`last_damage_rects`](App::last_damage_rects) /
    /// [`widget_bounds`](App::widget_bounds) trait default (test-support
    /// gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn bounds_snapshot(
        &self,
        window: WindowId,
    ) -> Option<Vec<(openapp_geo::WidgetId, openapp_geo::Rect)>> {
        let _ = window;
        None
    }

    /// **The `Widget::type_name` of the widget `widget_id` in
    /// `window`**, for a human-legible failure dump.
    ///
    /// Behind [`crate::headless::HeadlessHarness`]'s panic-time
    /// `layout.txt` dump: each laid-out widget's `(id, type, rect)` line
    /// names the widget's type here, so a reader of a failed test's dump can
    /// tell WHICH widget an id belongs to without re-running under a
    /// debugger. `None` when the id is not mounted (the dump omits the type
    /// column for that line).
    ///
    /// **Default.** `None` — only an `App` that owns a laid-out widget tree
    /// (`openapp_widget::WidgetApp`) can name a widget's type; mirrors the
    /// [`bounds_snapshot`](App::bounds_snapshot) /
    /// [`widget_bounds`](App::widget_bounds) trait default (test-support
    /// gated).
    #[cfg(any(test, feature = "__test-support"))]
    fn widget_type_name(
        &self,
        window: WindowId,
        widget_id: openapp_geo::WidgetId,
    ) -> Option<&'static str> {
        let _ = (window, widget_id);
        None
    }

    /// **Headless frame-probe injection** (frame transparency).
    ///
    /// Turn the per-window frame probe on or off. When `enabled`, the
    /// window's runtime records each dispatched event, the frame's
    /// signal-flush / layout / damage / AX-build facts into a
    /// [`FrameReport`] the harness drains via [`Self::take_frame_report`]
    /// after every tick. The harness calls this once in
    /// [`crate::headless::HeadlessHarness::with_scale_factor`] (defaulting to
    /// enabled), mirroring [`Self::set_headless_ax_demand`].
    ///
    /// **Default.** [`HeadlessAnswer::NoFacility`] — custom
    /// `App` impls without per-window runtimes (a minimal hello-window,
    /// raw-painter test apps) record nothing. The harness's construct-time
    /// install skips the answer, and [`Self::take_frame_report`] then answers
    /// `None` (no probe). The framework's `WidgetApp` overrides, under its
    /// `__test-support` feature, to install the probe on the matching window's
    /// `Runtime`.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_frame_probe(&mut self, window: WindowId, enabled: bool) -> HeadlessAnswer<()> {
        let _ = (window, enabled);
        HeadlessAnswer::NoFacility
    }

    /// **Headless frame report** — take and clear the
    /// [`FrameReport`] the window's frame probe accumulated since the last
    /// call (the events dispatched plus the last frame's signal-flush /
    /// layout / damage / AX-build facts), or `None` when no probe is
    /// installed. The harness fills the report's paint-op / wake / full-clear
    /// / frame-index fields itself, so this returns those four as
    /// placeholders.
    ///
    /// **Default.** `None` — an `App` that installed no probe
    /// (see [`Self::set_headless_frame_probe`]) has nothing to report.
    #[cfg(any(test, feature = "__test-support"))]
    fn take_frame_report(&mut self, window: WindowId) -> Option<FrameReport> {
        let _ = window;
        None
    }

    /// **Headless system-theme injection** (environment simulation).
    ///
    /// Route an OS appearance change (Light ⇄ Dark) into the app the way the
    /// production NSAppearance path does: the per-window cascade root re-
    /// resolves from `theme` and the next frame's window background
    /// ([`Self::clear_color`]) carries the new token. Behind
    /// [`crate::headless::HeadlessEnv::set_system_theme`], which calls this and
    /// ticks once.
    ///
    /// **Default — panics**, naming the door and the fix: a
    /// custom `App` with no theme cascade (a minimal hello-window, raw-painter
    /// test apps) cannot follow an OS appearance change, and a silent return
    /// would let a test assert against the theme it never changed. The
    /// framework's `WidgetApp` (in `openapp-widget`) overrides to drive every
    /// window's runtime through the production `Runtime::subscribe_theme`
    /// cascade seam, exactly as a live OS appearance change does — never a shortcut into `ComputedStyle`.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_system_theme(&mut self, theme: openapp_style::Theme) {
        let _ = theme;
        absent_door("set_headless_system_theme")
    }

    /// **Headless accessibility-preferences injection** (environment
    /// simulation).
    ///
    /// Install `prefs` as the process-global accessibility snapshot the way
    /// the production OS-following backend of the `WidgetApp` constructors does, so both the
    /// animation `reduce_motion` gate
    /// ([`crate::headless::HeadlessEnv::set_reduce_motion`]) and the theme
    /// cascade's `adapted_for_accessibility` ingestion edge observe the flip
    /// within one frame. Behind
    /// [`crate::headless::HeadlessEnv::set_accessibility_prefs`] /
    /// [`crate::headless::HeadlessEnv::set_reduce_motion`], each of which calls
    /// this and ticks once.
    ///
    /// **Default — panics**, naming the door and the fix: a
    /// custom `App` that reads no accessibility signal cannot follow the
    /// flip. The framework's `WidgetApp` overrides — under its `__test-support`
    /// feature, the door is ABSENT without it — to push `prefs` through
    /// `openapp_style`'s `__install_backend` seam (the same entry point
    /// the `WidgetApp` constructors use), updating the live
    /// `AccessibilityPreferences::signal`.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_accessibility_prefs(&mut self, prefs: openapp_style::AccessibilityPreferences) {
        let _ = prefs;
        absent_door("set_headless_accessibility_prefs")
    }

    /// **Headless system-locale injection** (environment simulation).
    ///
    /// Route an OS preferred-languages list (first = primary) into the app the
    /// way the production locale-source bridge does: the app re-negotiates it
    /// against its available locales and writes the active locale. Behind
    /// [`crate::headless::HeadlessEnv::set_system_locales`], which calls this and
    /// ticks once.
    ///
    /// **Default — panics**, naming the door and the fix: an
    /// `App` without a locale service cannot follow the OS language list. The
    /// umbrella `WidgetApp` overrides to feed its `LocaleService` exactly as
    /// its OS bridge effect does.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_system_locales(&mut self, locales: Vec<openapp_geo::Locale>) {
        let _ = locales;
        absent_door("set_headless_system_locales")
    }

    /// **Headless system-region injection** (environment simulation).
    ///
    /// Route the OS region setting (a region subtag, `None` for none) into the
    /// app the way the production locale-source bridge does. Behind
    /// `HeadlessEnv::set_system_region` (the `headless` module).
    ///
    /// **Default — panics**, naming the door and the fix: an
    /// `App` without a locale service cannot follow the OS region. The
    /// umbrella `WidgetApp` overrides to feed its `LocaleService`.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_system_region(&mut self, region: Option<String>) {
        let _ = region;
        absent_door("set_headless_system_region")
    }

    /// **Headless occlusion injection** (environment simulation).
    ///
    /// Mark `window` occluded / unoccluded exactly as
    /// `WindowEvent::Occluded(bool)` does in production, so a running
    /// animation or caret-blink interval on that window's runtime freezes
    /// while occluded (`Runtime::advance_animations` /
    /// `advance_intervals_at` short-circuit) and resumes from the same `t`
    /// on unocclusion. Behind
    /// [`crate::headless::HeadlessEnv::set_occluded`], which calls this and
    /// ticks once.
    ///
    /// **Default — panics**, naming the door and the fix: a
    /// custom `App` with no per-window runtime cannot freeze its animations.
    /// The framework's `WidgetApp` overrides to forward to the matching
    /// window's `Runtime::set_occluded`.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_occluded(&mut self, window: WindowId, occluded: bool) {
        let _ = (window, occluded);
        absent_door("set_headless_occluded")
    }

    /// **Headless power-pause injection** (environment simulation).
    ///
    /// Pause / resume `window`'s animation + interval clocks the way a
    /// `PowerService` `WillSleep` / `DidWake` notification does in production
    /// (the independent second pause axis, beside occlusion). Behind
    /// [`crate::headless::HeadlessEnv::set_power_paused`], which calls this and
    /// ticks once.
    ///
    /// **Default — panics**, naming the door and the fix: a
    /// custom `App` with no per-window runtime cannot pause on power. The
    /// framework's `WidgetApp` overrides, under its `__test-support` feature, to
    /// flip the matching window's `Runtime` power-pause flag (the same flag
    /// the `install_power_service` subscription drives).
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_power_paused(&mut self, window: WindowId, paused: bool) {
        let _ = (window, paused);
        absent_door("set_headless_power_paused")
    }

    /// **Restore process-global environment state on harness drop.**
    ///
    /// The theme cascade + occlusion / power flags are per-`Runtime` and die
    /// with the app, but the accessibility-preferences backend installed by
    /// [`Self::set_headless_accessibility_prefs`] is process-global (thread-
    /// local), so a leaked `reduce_motion = true` would bleed into the next
    /// test on the shared worker thread. The harness calls this on a clean
    /// drop so the `App` can restore the default backend.
    ///
    /// **Default.** No-op — a custom `App` that installed no backend has
    /// nothing to restore. The framework's `WidgetApp` overrides to reinstall
    /// the default (all-off) accessibility snapshot.
    #[cfg(any(test, feature = "__test-support"))]
    fn reset_headless_env(&mut self) {}

    /// **Drain any queued main-thread async work for `window`.**
    ///
    /// The explicit drain seam behind
    /// [`crate::headless::HeadlessHarness::tick`]: each frame calls
    /// this so a worker's `main_thread_post` continuation (or a reference
    /// spawner's drive tick) runs on the main thread BEFORE the frame that
    /// should reflect it. A custom
    /// client whose per-frame path does not itself drain the queue still
    /// settles — while keeping `openapp-platform` free of an `openapp-async`
    /// dependency edge (the framework `App` owns the call into async).
    ///
    /// **Default.** [`HeadlessAnswer::NoFacility`] — a custom
    /// `App` with no `openapp-async` queue has nothing to drain, and the
    /// harness's frame ([`crate::headless::HeadlessHarness::tick`])
    /// skips the answer. Fixtures wait for external IO outside the UI settle
    /// and then drive a frame. The framework's
    /// `WidgetApp` (in `openapp-widget`) overrides to call
    /// `openapp_async::try_drain_main_thread_queue`, the same process-global
    /// drain its own `Runtime::tick` runs at top-of-frame.
    #[cfg(any(test, feature = "__test-support"))]
    fn drain_main_thread(&mut self, window: WindowId) -> HeadlessAnswer<()> {
        let _ = window;
        HeadlessAnswer::NoFacility
    }

    /// Headless fault seam: hold (`true`) or release (`false`) the
    /// framework's main-thread drain so posted async completions stay queued
    /// for a span of synthetic time. Driven by
    /// `HeadlessHarness::faults().delay_async(d)`; the harness releases it on
    /// its clock. **Default.** [`HeadlessAnswer::NoFacility`]
    /// — an `App` without a main-thread queue has nothing to hold. The
    /// harness's drop path skips the answer; a test that ARMS the hold (the
    /// async-delay fault) panics naming the fix. The framework's `WidgetApp`
    /// forwards to `openapp_async::set_main_thread_drain_hold`.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_async_hold(&mut self, held: bool) -> HeadlessAnswer<()> {
        let _ = held;
        HeadlessAnswer::NoFacility
    }

    /// **The notifier for a fixture's real IO wait.**
    ///
    /// The [`MainThreadNotifier`](crate::MainThreadNotifier) every
    /// `main_thread_post` signals. A fixture that offloaded real IO calls
    /// `wait_for_post(timeout)` once, then
    /// [`crate::headless::HeadlessHarness::tick`] to consume the posted work.
    ///
    /// The latch lives in `openapp-async`; this crate never depends on it, so
    /// the framework `App` (which does) wraps it through
    /// `openapp_platform::__private::main_thread_notifier`.
    ///
    /// **Default.** `None` — a custom `App` with no `openapp-async` workers has
    /// no notifier. The framework's `WidgetApp` overrides to return `Some(..)`.
    #[cfg(any(test, feature = "__test-support"))]
    fn main_thread_notifier(&self) -> Option<crate::MainThreadNotifier> {
        None
    }

    /// **Headless layout-node count** — the total number of nodes in
    /// the window's layout tree, the independent denominator a frame report's
    /// [`FrameReport::layout_solved`] is cross-checked against ("the changed
    /// subtree re-solved, not the whole tree"). Behind
    /// [`crate::headless::HeadlessHarness::layout_node_count`].
    ///
    /// **Default.** `None` (this `App` does not implement the probe) — an
    /// `App` with no per-window layout tree has no nodes; the framework's
    /// `WidgetApp` overrides to return `Some(count)` (the live node count).
    #[cfg(any(test, feature = "__test-support"))]
    fn layout_node_count(&self, window: WindowId) -> Option<usize> {
        let _ = window;
        None
    }

    /// Per-window canvas-clear
    /// color the platform layer applies BEFORE [`App::draw`].
    ///
    /// The platform's `redraw` path calls this immediately before
    /// `SkiaPainter::begin_frame_into`; the returned color becomes
    /// the full-canvas clear on the default path (and the fallback clear
    /// under the partial-repaint path when no damage clip is active), so
    /// the cascade-root color decision is in the App's hands.
    ///
    /// **Default.** Returns `Color::rgb(0xF5, 0xF5, 0xF7)` — the light-theme
    /// neutral backdrop (`palette::NEUTRAL_BACKDROP_LIGHT`) — so non-WidgetApp
    /// `App` impls (test harnesses, a minimal hello-window, custom
    /// platform clients) get a light background without
    /// opting in.
    ///
    /// **`WidgetApp` override.** Reads `runtime.theme.background`
    /// for the matching `window` and returns it as a `Color`. Falls
    /// back to the trait default when the runtime is missing (e.g.,
    /// pre-`window_created` redraws) or when `theme.background` is
    /// a non-`Paint::Solid` value (gradient / image).
    fn clear_color(&self, window: WindowId) -> openapp_paint::Color {
        let _ = window;
        // P3.7.1: was `Color::rgb(0xF5, 0xF5, 0xF7)`. The
        // `openapp-platform → openapp-style` regular-dep edge already
        // exists (per `macos/appearance.rs:69`), so consuming the
        // palette here introduces no new dep cycle (Pitfall 4 verified).
        openapp_style::palette::NEUTRAL_BACKDROP_LIGHT
    }
}

// ─────────────────────────────────────────────────────────────────────────
// NoopPainter — Phase-0 painter test fallback (kept after P0.10 swap)
// ─────────────────────────────────────────────────────────────────────────

/// Test-only [`Painter`] stub. Records save/restore depth so unit tests
/// can exercise the `App::draw` trait-object dispatch without spinning up
/// the full Skia stack.
///
/// The production
/// `OpenAppHandler::redraw` path never constructs `NoopPainter` — it
/// uses `openapp_paint::SkiaPainter`. `NoopPainter` is preserved here as
/// a `pub(crate)` test fallback so the `app::tests::*` unit tests
/// (`noop_painter_save_restore_balances`, `noop_painter_is_dyn_painter`)
/// continue to pass without pulling Skia surface allocation into every
/// integration test.
#[cfg(test)]
pub(crate) struct NoopPainter {
    save_depth: u32,
}

#[cfg(test)]
impl NoopPainter {
    pub(crate) fn new() -> Self {
        Self { save_depth: 0 }
    }
}

#[cfg(test)]
impl openapp_paint::PainterSealForTest for NoopPainter {}
#[cfg(test)]
impl Painter for NoopPainter {
    fn save(&mut self) {
        self.save_depth += 1;
    }
    fn restore(&mut self) {
        self.save_depth = self.save_depth.saturating_sub(1);
    }
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ─────────────────────────────────────────────────────────────────────────
// OwnedWindow — a window + its softbuffer surface
// ─────────────────────────────────────────────────────────────────────────

/// **The per-window present backend.**
///
/// The active present backend for ONE window, chosen ONCE at window creation by
/// the backend election (`resolve_backend`, consulted in
/// [`OpenAppHandler::create_window_with_id`]). `redraw()` and `resize()` each
/// branch ONCE on this, so the present path is not hard-wired to softbuffer.
///
/// **Enum, NOT `Box<dyn>`:** present/surface stays per-backend
/// (the shared-draw-core blanket shares only the DRAWING ops, never the
/// present/surface machinery), and the backend set is closed (Metal +
/// softbuffer on macOS; Windows (`gpu-vulkan`) and Linux (`gpu-graphite`)
/// share the same compositor arm).
/// A plain `match` dispatch carries each arm's backend-specific payload directly
/// with zero vtable/allocation.
///
/// `pub(crate)` — winit/softbuffer/metal types never appear in any PUBLIC
/// signature (the same discipline as [`OpenAppHandler`]).
// One compositor is owned by each native window.
#[allow(clippy::large_enum_variant)]
enum WindowBackend {
    #[cfg(any(
        all(feature = "gpu-metal", target_os = "macos"),
        all(feature = "gpu-vulkan", windows),
        all(feature = "gpu-graphite", target_os = "linux")
    ))]
    Compositor(openapp_paint::__private::compositor::GpuCompositor),
    /// The software fallback — the softbuffer surface, held INSIDE this arm
    /// (reached through the backend, not as a top-level `OwnedWindow` field). Re-allocated
    /// on every `Resized` (the surface dimensions must match the window's
    /// framebuffer for `softbuffer::Surface::buffer_mut` to succeed).
    Softbuffer {
        /// Software-rendered backbuffer.
        surface: softbuffer::Surface<crate::window::NativeWindow, crate::window::NativeWindow>,
    },
}

impl WindowBackend {
    /// The concrete [`Backend`] this window is
    /// presenting through, for the `present` trace event. The election
    /// ([`crate::resolve_backend`]) already collapsed `Auto` to a concrete
    /// backend at window creation, so each arm reports its own concrete variant.
    /// Read by [`OpenAppHandler::redraw`] and routed through
    /// [`crate::backend::backend_label`] into the `present` trace's `backend`
    /// field.
    fn active_backend(&self) -> Backend {
        match self {
            #[cfg(any(
                all(feature = "gpu-metal", target_os = "macos"),
                all(feature = "gpu-vulkan", windows),
                all(feature = "gpu-graphite", target_os = "linux")
            ))]
            WindowBackend::Compositor(_) => {
                #[cfg(target_os = "macos")]
                {
                    Backend::Metal
                }
                #[cfg(any(windows, target_os = "linux"))]
                {
                    Backend::Vulkan
                }
            }
            WindowBackend::Softbuffer { .. } => Backend::Softbuffer,
        }
    }
}

/// Probe the native GPU backend before resolving Auto or an explicit request.
/// Per-window bring-up rechecks surface support and falls back to softbuffer
/// if device/context/swapchain creation fails. CPU Vulkan is __test-support only.
fn gpu_device_init() -> Option<DeviceHandle> {
    #[cfg(any(
        all(feature = "gpu-vulkan", windows),
        all(feature = "gpu-graphite", target_os = "linux")
    ))]
    {
        openapp_paint::__private::compositor::GpuCompositor::probe()
            .map(|_| DeviceHandle::default())
    }

    #[cfg(all(target_os = "macos", feature = "gpu-metal"))]
    {
        // A system-default device exists ⇒ a GPU is available; the real
        // per-window `MTLDevice`/queue/layer are acquired later in
        // the compositor session. This probe is the election-layer marker.
        metal::Device::system_default().map(|_| DeviceHandle::default())
    }
    #[cfg(not(any(
        all(target_os = "macos", feature = "gpu-metal"),
        all(feature = "gpu-vulkan", windows),
        all(feature = "gpu-graphite", target_os = "linux")
    )))]
    {
        None
    }
}

/// Owned per-window state living inside [`OpenAppHandler`]. Holds the
/// `crate::window::NativeWindow` (so [`crate::window::WindowHandle`]
/// instances can hold weak refs through the runtime's
/// [`RuntimeWindows`] map) and the per-window present [`WindowBackend`]
/// (the softbuffer surface OR, under `gpu-metal`, the Metal layer+context+
/// queue) that backs it.
///
/// **Per-window persistent painter state.** The
/// `painter` field holds an [`openapp_paint::WindowPainterState`] —
/// a lifetime-erased holder that bundles the cross-frame-persistent
/// parts of `SkiaPainter`: the per-window paint-cache LRU, the
/// cached Skia raster surface, the swizzle scratch buffer, and the
/// cumulative outcome-trace counters. Each frame's `redraw`
/// constructs a transient `SkiaPainter<'s>` borrowing from this
/// holder via `SkiaPainter::begin_frame_into`, so the cache survives
/// from frame to frame.
///
/// **Why the field is not `Option<SkiaPainter>`.** `SkiaPainter<'s>`
/// parameterizes over the per-frame softbuffer `Buffer<'s>` borrow
/// lifetime; persisting `SkiaPainter` directly across frames would
/// require either `unsafe` lifetime transmutes or a `for<'a>` HRTB on
/// the field type (not expressible for an owned field). The
/// decomposition into `WindowPainterState` + per-frame
/// `SkiaPainter<'s>` keeps the persistent LRU + raster + swizzle
/// without `unsafe`.
struct OwnedWindow {
    /// The winit window. `Rc` so both the surface and the runtime's
    /// shared window registry can hold it.
    inner: crate::window::NativeWindow,
    /// The window's structural kind, captured from its `WindowConfig` at
    /// creation. The last-window exit gate keys on it: only
    /// [`WindowKind::AppContent`] windows keep the app alive — framework
    /// chrome (DevTools) must never outlive the app content it inspects
    /// as an orphan process.
    kind: WindowKind,
    owner: Option<WindowId>,
    /// The window's close veto from its `WindowConfig`, asked on every user
    /// close request ([`crate::quit::route_user_close`]).
    close_policy: crate::ClosePolicy,
    /// The per-window present backend (the software or native GPU arm),
    /// chosen at window creation by the backend election. The softbuffer
    /// surface lives INSIDE [`WindowBackend::Softbuffer`].
    /// `redraw()`/`resize()` branch ONCE on this.
    backend: WindowBackend,
    /// Per-window persistent painter state (the SOFTBUFFER
    /// raster painter's cross-frame holder; the compositor carries its own
    /// cross-frame state inside [`WindowBackend::Compositor`]'s compositor).
    /// `None` until the first `redraw` call. Skia-gated with its type
    /// (`WindowPainterState` lives behind `openapp-paint/skia`).
    #[cfg(feature = "skia")]
    painter: Option<openapp_paint::WindowPainterState>,
    occluded: bool,
    /// The window's [`crate::WindowChrome::Custom`] title-bar hit map, from
    /// its `WindowConfig` at creation; `None` for the other chrome policies.
    chrome: Option<Rc<crate::chrome::ChromeFrame>>,
    /// The backend the election chose at creation; a window demoted to
    /// softbuffer by a frame failure re-attempts THIS one.
    #[cfg(any(
        all(feature = "gpu-metal", target_os = "macos"),
        all(feature = "gpu-vulkan", windows),
        all(feature = "gpu-graphite", target_os = "linux")
    ))]
    elected: Backend,
    /// Frame-failure recovery state (`backend::GpuRecovery`): the backoff
    /// between compositor attempts and the permanent device-lost case.
    #[cfg(any(
        all(feature = "gpu-metal", target_os = "macos"),
        all(feature = "gpu-vulkan", windows),
        all(feature = "gpu-graphite", target_os = "linux")
    ))]
    recovery: crate::backend::GpuRecovery,
}

impl OwnedWindow {
    /// Single source for this window's live OS scale factor (logical-pixel
    /// PULL model: scale is read on demand from the underlying winit window,
    /// never pushed via an event or cached). Returns winit's native **f64**
    /// so the two `to_logical::<f32>(scale)` conversion sites
    /// (`redraw`, the `Resized` arm) consume full precision; the catch-all
    /// input arm casts the result with `as f32` for its physical→logical
    /// mouse-position conversion. All three previously read
    /// `ow.inner.scale_factor()` ad-hoc; they now route through here so the
    /// raw read lives in exactly one place.
    fn scale_factor(&self) -> f64 {
        self.inner.scale_factor()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// OpenAppHandler — the winit ApplicationHandler implementation
// ─────────────────────────────────────────────────────────────────────────

/// The runtime's [`winit::application::ApplicationHandler`]. Owns the
/// app, the windows, and the shared modifier / pending-drop state.
/// Constructed by [`run_app`]; **`pub(crate)` only** — winit types
/// never appear in any public signature.
pub(crate) struct OpenAppHandler<A: App> {
    /// The user's app.
    app: A,
    quit_lifecycle: Rc<crate::quit::Lifecycle>,
    /// The shared softbuffer context. Constructed lazily from the
    /// ActiveEventLoop on the first `Resumed` callback.
    sb_context: Option<softbuffer::Context<crate::window::NativeWindow>>,
    /// Per-window state (winit window + softbuffer surface) keyed by
    /// our [`WindowId`].
    owned_windows: std::collections::HashMap<WindowId, OwnedWindow>,
    /// Shared registry of `crate::window::NativeWindow`s exposed to
    /// [`crate::window::WindowHandle`] via weak references.
    runtime_windows: Rc<RefCell<RuntimeWindows>>,
    /// Reverse lookup from winit's WindowId to ours.
    winit_to_our: std::collections::HashMap<winit::window::WindowId, WindowId>,
    /// Initial-window config, consumed on first `Resumed` callback.
    initial_config: Option<WindowConfig>,
    /// Windows prepares initial identity/config before winit creates any UI.
    #[cfg(windows)]
    initial_config_prepared: bool,
    /// Whether the initial window has been created. winit may emit
    /// `Resumed` more than once on iOS / Android; we honor only the
    /// first one on macOS / Windows / Linux.
    initial_created: bool,
    /// RAII guard for the production [`WindowHandle::open`] dispatcher.
    /// `installed` is set on first `Resumed`; the guard's `Drop` clears
    /// the thread-local dispatcher + deferred queue so subsequent runs
    /// (or __test-support installs after `run_app` returns) start from a
    /// clean thread-local state. Factored into a dedicated guard struct
    /// (rather than `impl Drop for OpenAppHandler`) so the handler stays
    /// destructurable — the __test-support [`Self::into_app`] accessor
    /// moves the `app` field out by value, which Rust forbids on types
    /// carrying their own `Drop` impl. Drop timing is identical: the
    /// guard drops exactly when the handler does.
    dispatcher_guard: DispatcherGuard,
    /// Shared modifier-state cell, updated on every `ModifiersChanged`.
    modifiers: ModifierCell,
    /// Buffered pending file-drop paths.
    pending_drops: PendingDrops,
    /// Bug #12 (CROSS-WINDOW-POS): per-window last-known logical cursor
    /// position. `MouseInput` / `MouseWheel` / `PinchGesture` /
    /// `RotationGesture` carry no position from winit; the dispatch path keys
    /// the stamped position by `our_id` here so a first-touch press (or a
    /// window-cross with no fresh `CursorMoved` for the target window) stamps
    /// THIS window's own cursor position, never a sibling's shared/stale one.
    cursor_pos: CursorPosCache,
    native_pointer_stream: crate::pointer::NativePointerStream,
    /// Windows whose current primary press the custom chrome took: its
    /// release is the chrome's too, never the app's.
    chrome_held: std::collections::HashSet<WindowId>,
    /// Multi-click tracker: mints `MouseDown.click_count`
    /// (`NSEvent.clickCount` semantics) at the translation edge — winit 0.30
    /// reports no native count. Lives beside `cursor_pos` (same per-window
    /// lifecycle; `forget` on teardown).
    click_counter: ClickCounter,
    /// The window the in-flight drag's `HoveredFile` / `DroppedFile`
    /// events targeted, recorded so [`Self::flush_pending_drops`] can
    /// dispatch the coalesced batch to the right window at the end of
    /// the event burst. `None` when no drag batch is pending.
    drag_target_window: Option<WindowId>,
    /// V02-E: wall-clock instant of the last IN-STREAM synchronous frame
    /// serviced from `window_event` (see [`should_service_frame_in_stream`]).
    /// `None` until the first in-stream frame of the process. Used ONLY to PACE
    /// the mid-gesture synchronous redraws to display cadence
    /// ([`IN_STREAM_FRAME_MIN_INTERVAL`]); the quiescence `about_to_wait` redraw
    /// path is unaffected. A single global instant (not per-window) is correct:
    /// the pace we cap is the DISPLAY refresh, which is process-global, and only
    /// one pointer/scroll stream is ever in flight at a time.
    last_in_stream_frame: Option<std::time::Instant>,
    /// K10 (G61): whether the post-launch `kAEOpenDocuments` re-registration has
    /// run. AppKit installs its OWN `kAEOpenDocuments` Apple-Event handler during
    /// `applicationDidFinishLaunching:` and `setEventHandler:` is last-write-wins,
    /// so OpenApp's early `run_app` install (before the event loop took the main
    /// thread) is silently replaced. `resumed` fires at/after
    /// `applicationDidFinishLaunching:`, so re-registering our handler there wins
    /// last — done ONCE, gated by this flag (the reregister is itself idempotent;
    /// the flag just keeps the post-launch path a single no-noise call). macOS-only.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    open_docs_reregistered: bool,
    /// CLASS E (E3): whether the `applicationShouldTerminate:` interception has
    /// been added to winit's delegate class. Done once, in `resumed` (the NSApp
    /// delegate exists by then). The install is itself idempotent; the flag just
    /// keeps it a single class lookup. macOS-only.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    should_terminate_installed: bool,
    /// Typed startup failure stashed by `resumed` when the
    /// INITIAL window fails to materialize. winit treats the subsequent
    /// `event_loop.exit()` as a NORMAL termination (`run_app` returns
    /// `Ok(())`), so an exit-code-0 process would otherwise report success
    /// on a window it never created. `run_app` consults this AFTER the loop
    /// returns and maps a stashed error to `Err(PlatformError)`, honoring
    /// its documented "returns on platform error" contract.
    startup_error: Option<PlatformError>,
}

impl<A: App> OpenAppHandler<A> {
    #[cfg(windows)]
    fn configure_initial_once(&mut self, config: &mut WindowConfig) {
        if !self.initial_config_prepared {
            let primary = self.app.primary_window();
            self.app.configure_window(primary, config);
            self.initial_config_prepared = true;
        }
    }

    /// Freeze the configured identity before any Windows UI bootstrap.
    #[cfg(windows)]
    fn prepare_initial_identity(&mut self) -> Result<(), PlatformError> {
        let Some(mut config) = self.initial_config.take() else {
            return Ok(());
        };
        self.configure_initial_once(&mut config);
        let result = crate::windows::aumid::prepare(config.app_id.as_deref());
        // Retain the configured initial window even if identity preparation fails.
        self.initial_config = Some(config);
        result
    }

    fn new(mut app: A, config: WindowConfig) -> Self {
        let quit_lifecycle = Rc::new(crate::quit::Lifecycle::new(
            app.quit_policy(),
            app.take_final_teardown(),
        ));
        Self {
            app,
            quit_lifecycle,
            sb_context: None,
            owned_windows: std::collections::HashMap::new(),
            runtime_windows: Rc::new(RefCell::new(RuntimeWindows::new())),
            winit_to_our: std::collections::HashMap::new(),
            initial_config: Some(config),
            #[cfg(windows)]
            initial_config_prepared: false,
            initial_created: false,
            dispatcher_guard: DispatcherGuard::new(),
            modifiers: ModifierCell::new(),
            pending_drops: PendingDrops::new(),
            cursor_pos: CursorPosCache::new(),
            native_pointer_stream: crate::pointer::NativePointerStream::default(),
            chrome_held: std::collections::HashSet::new(),
            click_counter: ClickCounter::new(),
            drag_target_window: None,
            last_in_stream_frame: None,
            open_docs_reregistered: false,
            should_terminate_installed: false,
            startup_error: None,
        }
    }

    /// Flush any coalesced file-drop batch to the window the drag targeted —
    /// the SOLE drain of [`PendingDrops`].
    ///
    /// The `W::HoveredFile` / `W::DroppedFile` translate arms are push-only
    /// (per-path events accumulate into ONE batched `FileHovered` /
    /// `FileDrop`). On macOS winit emits NO `CursorMoved` during
    /// a drag session (AppKit suppresses `mouseMoved`; the
    /// `NSDraggingDestination` callbacks queue only the per-path file
    /// events), so the deterministic flush point is the end of the event
    /// burst — [`Self::about_to_wait`] calls this before computing the wake
    /// policy. `translate` itself must NOT drain on `CursorMoved`: it runs
    /// per-window, and a queued mouse move over a sibling window would steal
    /// the batch and misroute the drop (certification-panel blocker #1) —
    /// only this method knows the recorded `drag_target_window`.
    ///
    /// POSITION SEMANTICS (honest, pinned by the witness below): the flushed
    /// `pos` is `PendingDrops::last_pos` — the last pre-drag cursor position,
    /// or `Point::default()` (0,0) if the pointer never moved over the window
    /// before the drag, because winit surfaces no position during the drag
    /// session (it drops AppKit's `draggingLocation`). Accurate drop-point
    /// sampling via AppKit FFI is not implemented.
    fn flush_pending_drops(&mut self) {
        let Some(target) = self.drag_target_window.take() else {
            return;
        };
        let pos = self.pending_drops.last_pos();
        let flushed = [
            self.pending_drops.drain_hover(pos),
            self.pending_drops.drain_drop(pos),
        ];
        let _origin = enter_window_trace_scope(target);
        for ev in flushed.into_iter().flatten() {
            crate::input_trace::record(target, &ev);
            let _ = self.app.on_event(target, &ev);
        }
    }

    /// Tear down a single `OwnedWindow` — the canonical removal path
    /// shared by the OS-initiated `WindowEvent::CloseRequested` arm and
    /// the programmatic [`crate::window::WindowHandle::close`] drain
    /// (`Self::drain_pending_closes`).
    ///
    /// Drops the `OwnedWindow` (its `crate::window::NativeWindow` +
    /// softbuffer `Surface`), which is what actually closes the NSWindow
    /// (winit closes it only on `winit::window::Window::drop`), and
    /// removes the `winit_to_our` reverse mapping and the
    /// [`RuntimeWindows`] registry entry.
    ///
    /// **Cached softbuffer `Context` release.** The lazily
    /// cached `self.sb_context` was built from window #1's `Rc` in
    /// `create_window_with_id`; softbuffer's CG context stores that
    /// display-handle `Rc` itself. If we drop that window's `OwnedWindow`
    /// while the cache still pins its `Rc`, the NSWindow survives as a
    /// frozen ghost whose events are silently dropped at the
    /// `winit_to_our` miss. So when the LAST remaining window is being
    /// torn down, drop the cache so no stale `Rc` survives; the next
    /// `create_window_with_id` lazily rebuilds it from the new window's
    /// display handle. (Dropping it only on the empty case is sufficient
    /// and minimal: softbuffer's CG `Context` is display-scoped, not
    /// window-scoped — any surviving window's display handle would
    /// rebuild an equivalent context — but releasing the closing window's
    /// `Rc` is what matters, and the empty case is the only one where the
    /// cache is guaranteed to be the closing window's `Rc`.)
    ///
    /// **Hazard (drag-state survives close).** If the window being torn
    /// down was the in-flight drag target, clear `drag_target_window` so a
    /// later `flush_pending_drops` cannot dispatch a coalesced file-drop
    /// at a window that no longer exists.
    ///
    /// Returns `true` when `owned_windows` is now empty (the caller
    /// decides whether to `event_loop.exit()`, consulting the deferred
    /// queues).
    /// Multi-window exit gate — does any [`WindowKind::AppContent`]
    /// window remain owned? Framework chrome (DevTools) must never keep
    /// the app alive on its own: when the last app-content window
    /// closes, the remaining chrome closes with it and the loop exits.
    fn any_app_content_windows_remain(&self) -> bool {
        self.owned_windows
            .values()
            .any(|w| w.kind == WindowKind::AppContent)
    }

    /// CLASS E (E4) — would closing `our_id` end the app? True IFF `our_id` is
    /// itself an [`WindowKind::AppContent`] window and NO OTHER app-content
    /// window remains owned (framework chrome never keeps the app alive). Read
    /// with the window STILL in `owned_windows` — the OS-initiated
    /// `CloseRequested` arm consults it BEFORE any teardown so the app-level
    /// `on_before_quit` window-alive flush (G81) can run and, on a veto, leave
    /// the window intact.
    fn is_last_app_content_window(&self, our_id: WindowId) -> bool {
        if self.owned_windows.get(&our_id).map(|w| w.kind) != Some(WindowKind::AppContent) {
            return false;
        }
        !self
            .owned_windows
            .iter()
            .any(|(id, w)| *id != our_id && w.kind == WindowKind::AppContent)
    }

    fn is_app_ending_close(&self, id: WindowId) -> bool {
        self.is_last_app_content_window(id) || !self.any_app_content_windows_remain()
    }

    /// Multi-window exit gate — is a deferred `WindowHandle::open` for
    /// an APP-CONTENT window pending? (A
    /// same-burst replacement keeps the app alive only if it is app
    /// content — a pending chrome window must not resurrect an app
    /// whose last content window just closed.)
    fn any_app_content_open_pending(&self) -> bool {
        crate::window::app_content_open_pending()
    }

    /// Tear down every remaining [`WindowKind::FrameworkChrome`] window
    /// through the CANONICAL per-window path (`Self::teardown_window` —
    /// app close hook first for runtime cleanup, then the observer
    /// fan-out, exactly as if each chrome window were closed by hand).
    /// Called when the last app-content window closes so DevTools never
    /// survives as an orphan process.
    fn close_remaining_chrome_windows(&mut self) {
        let chrome: Vec<(WindowId, winit::window::WindowId)> = self
            .owned_windows
            .iter()
            .filter(|(_, w)| w.kind == WindowKind::FrameworkChrome)
            .map(|(id, w)| (*id, w.inner.id()))
            .collect();
        for (our_id, winit_id) in chrome {
            let _origin = enter_window_trace_scope(our_id);
            crate::input_trace::record_window_close_requested(our_id);
            let _ = self.app.on_window_close(our_id);
            let _ = self.teardown_window(our_id, winit_id);
        }
    }

    fn install_owner_relation(
        &self,
        child: &crate::window::NativeWindow,
        owner: WindowId,
    ) -> Result<(), PlatformError> {
        self.owner_relation(child, owner, true)
    }
    fn owner_relation(
        &self,
        child: &crate::window::NativeWindow,
        owner: WindowId,
        attach: bool,
    ) -> Result<(), PlatformError> {
        struct Backend<'a> {
            windows: &'a std::collections::HashMap<WindowId, OwnedWindow>,
        }
        impl crate::window_owner::OwnerBackend for Backend<'_> {
            type Native = crate::window::NativeWindow;
            fn resolve(&self, id: WindowId) -> Option<Self::Native> {
                self.windows.get(&id).map(|window| window.inner.clone())
            }
            fn relation(
                &mut self,
                child: &Self::Native,
                owner: &Self::Native,
                attach: bool,
            ) -> Result<(), PlatformError> {
                if attach {
                    crate::window_owner::install_owner_relation(child, owner)
                } else {
                    crate::window_owner::detach_owner_relation(child, owner)
                }
            }
        }
        crate::window_owner::with_owner(
            &mut Backend {
                windows: &self.owned_windows,
            },
            child,
            owner,
            attach,
        )
    }
    fn detach_owner_relations(&mut self, closed: WindowId) {
        let relations: Vec<_> = self
            .owned_windows
            .iter()
            .filter_map(|(child, window)| {
                window
                    .owner
                    .filter(|owner| *child == closed || *owner == closed)
                    .map(|owner| (*child, owner))
            })
            .collect();
        for (child, owner) in relations {
            if let Some(child_window) = self.owned_windows.get(&child) {
                if let Err(error) = self.owner_relation(&child_window.inner, owner, false) {
                    log::error!("window {child:?} detaching from owner {owner:?}: {error}");
                }
            }
            if let Some(window) = self.owned_windows.get_mut(&child) {
                window.owner = None;
            }
        }
    }
    fn reassert_owner_relations(&self, changed: WindowId) {
        for (child, window) in &self.owned_windows {
            if let Some(owner) = window.owner
                && (*child == changed || owner == changed)
            {
                if let Err(error) = self.install_owner_relation(&window.inner, owner) {
                    log::error!("window {child:?} ordering above owner {owner:?}: {error}");
                }
            }
        }
    }

    fn teardown_window(&mut self, our_id: WindowId, winit_id: winit::window::WindowId) -> bool {
        crate::input_trace::record_window_closed(our_id);
        self.detach_owner_relations(our_id);
        self.owned_windows.remove(&our_id);
        self.runtime_windows.borrow_mut().windows.remove(&our_id);
        self.winit_to_our.remove(&winit_id);

        // Hazard: a drag targeting the closed window must not flush later.
        if self.drag_target_window == Some(our_id) {
            self.drag_target_window = None;
        }
        // Bug #12 (CROSS-WINDOW-POS): drop the closed window's cached cursor
        // position so it can never be read again (ids are not reused within a
        // session, but the teardown owns ALL per-window state — symmetric with
        // the drag-target clear above).
        self.cursor_pos.forget(our_id);
        self.native_pointer_stream.forget(our_id);
        self.click_counter.forget(our_id);

        // Ledger #4: release the cached softbuffer Context's pinned Rc
        // once no owned window remains, so it cannot pin a ghost NSWindow.
        if self.owned_windows.is_empty() {
            self.sb_context = None;
        }

        // Multi-window "current window" tracking: a closed window can no
        // longer hold focus. Cleared BEFORE the observer fan-out so an
        // observer consulting `focused_window()` never sees the dead id.
        crate::window::note_focus_event(our_id, false);

        // Window-close observer fan-out (multi-window lifecycle): notify
        // every subsystem keying per-window state on a `WindowId` outside
        // the handler's own maps (DevTools opened-window cell, Toast
        // per-window queue registry, ...). AFTER the map cleanup above so
        // an observer that re-opens a window sees a consistent registry.
        // Both close paths (OS `CloseRequested` + the programmatic
        // `WindowHandle::close` / `request_window_close` drain) route
        // through this method, so observers see every close exactly once.
        // The framework hooks run first; then the app-facing
        // `window_closed()` Event fires (delivered on the next flush).
        crate::window::notify_window_close_observers(our_id);

        self.owned_windows.is_empty()
    }

    /// Route a translated event through the window's custom chrome. A primary
    /// press on the title bar, a window control or (without a native frame)
    /// an edge is the window's, not the app's: the chrome performs it and the
    /// press — and its release — never reach the app. `true` when the chrome
    /// took the event.
    fn chrome_press(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        our_id: WindowId,
        event: &UiEvent,
    ) -> bool {
        if let UiEvent::MouseUp {
            button: crate::event::MouseButton::Left,
            ..
        } = event
        {
            return self.chrome_held.remove(&our_id);
        }
        if !matches!(event, UiEvent::MouseDown { .. }) {
            return false;
        }
        self.chrome_held.remove(&our_id);
        let Some(window) = self.owned_windows.get(&our_id) else {
            return false;
        };
        let Some(chrome) = window.chrome.clone() else {
            return false;
        };
        let native = window.inner.clone();
        let logical = native.inner_size().to_logical::<f32>(window.scale_factor());
        let size = Size {
            width: logical.width,
            height: logical.height,
        };
        let Some(action) = chrome.press(size, event) else {
            return false;
        };
        openapp_trace::event!("window::chrome", "action" => action.label());
        // The OS owns the gesture from here; no app pointer stream holds it.
        self.native_pointer_stream.forget(our_id);
        self.chrome_held.insert(our_id);
        if crate::chrome::queue_window_op(our_id, action) {
            return true;
        }
        match action {
            crate::chrome::ChromeAction::Move => {
                #[cfg(target_os = "macos")]
                let started = crate::macos::chrome::begin_move(&native);
                #[cfg(not(target_os = "macos"))]
                let started = native.drag_window().map_err(|error| error.to_string());
                if let Err(error) = started {
                    log::warn!("custom chrome: the OS refused the window move: {error}");
                }
            }
            crate::chrome::ChromeAction::Resize(edge) => {
                use crate::chrome::ResizeEdge as E;
                use winit::window::ResizeDirection as D;
                let direction = match edge {
                    E::North => D::North,
                    E::South => D::South,
                    E::East => D::East,
                    E::West => D::West,
                    E::NorthEast => D::NorthEast,
                    E::NorthWest => D::NorthWest,
                    E::SouthEast => D::SouthEast,
                    E::SouthWest => D::SouthWest,
                };
                if let Err(error) = native.drag_resize_window(direction) {
                    log::warn!("custom chrome: the OS refused the window resize: {error}");
                }
            }
            // The close control is the window's close button: the same
            // `CloseRequested` the OS delivers for it, through the same arm.
            crate::chrome::ChromeAction::Close => {
                if let Some(winit_id) = self
                    .winit_to_our
                    .iter()
                    .find_map(|(w, o)| (*o == our_id).then_some(*w))
                {
                    winit::application::ApplicationHandler::window_event(
                        self,
                        event_loop,
                        winit_id,
                        winit::event::WindowEvent::CloseRequested,
                    );
                }
            }
            crate::chrome::ChromeAction::Minimize | crate::chrome::ChromeAction::ToggleZoom => {}
        }
        true
    }

    /// macOS re-lays the title band out on resize and on key changes: put the
    /// traffic lights of a custom title bar back where its chrome says.
    #[cfg(target_os = "macos")]
    fn relayout_traffic_lights(&self, our_id: WindowId) {
        if let Some(window) = self.owned_windows.get(&our_id) {
            if let Some(chrome) = &window.chrome {
                crate::macos::chrome::layout_traffic_lights(&window.inner, chrome);
            }
        }
    }

    /// Apply the queued [`WindowOp`]s (`crate::window::request_window_op`).
    /// Called from `about_to_wait` after [`Self::drain_pending_closes`], so an
    /// op aimed at a window closed in the same burst finds no `owned_windows`
    /// entry and is skipped.
    ///
    /// `Foreground` restores and focuses the window, or the oldest one left when
    /// it has closed; `Minimize` → `set_minimized(true)`; `ToggleZoom` →
    /// `set_maximized(!is_maximized())`; `Resize` asks the OS for that logical
    /// client size (a zero width or height is ignored) and, when the OS
    /// answers with a size, resizes the surface and delivers the matching
    /// `UiEvent::Resize` to the app. Each applied op is a `window::op` trace
    /// event.
    fn drain_pending_window_ops(&mut self) {
        let pending: Vec<(WindowId, WindowOp)> = crate::window::take_pending_window_ops();
        for (id, op) in pending {
            let id = match op {
                WindowOp::Foreground if !self.owned_windows.contains_key(&id) => {
                    let open = self.owned_windows.keys().copied();
                    match open.min_by_key(|open| open.raw()) {
                        Some(oldest) => oldest,
                        None => continue,
                    }
                }
                _ => id,
            };
            let Some(window) = self.owned_windows.get(&id) else {
                continue;
            };
            match op {
                WindowOp::Foreground => crate::window::bring_to_foreground(&window.inner),
                WindowOp::Minimize => window.inner.set_minimized(true),
                WindowOp::Resize { width, height } => {
                    if width > 0 && height > 0 {
                        if let Some(physical) = window
                            .inner
                            .request_inner_size(winit::dpi::LogicalSize::new(width, height))
                        {
                            let logical = physical.to_logical::<f32>(window.scale_factor());
                            self.resize(id, physical);
                            let event = UiEvent::Resize {
                                new_size: Size {
                                    width: logical.width,
                                    height: logical.height,
                                },
                            };
                            crate::input_trace::record(id, &event);
                            let _ = self.app.on_event(id, &event);
                        }
                    }
                }
                WindowOp::ToggleZoom => {
                    let maximized = window.inner.is_maximized();
                    window.inner.set_maximized(!maximized);
                }
                #[allow(unreachable_patterns)]
                _ => continue,
            }
            let op_str = format!("{op:?}");
            let id_str = format!("{id:?}");
            openapp_trace::event!(
                "window::op",
                "op" => op_str.as_str(),
                "window" => id_str.as_str(),
            );
        }
    }

    /// Drain the per-thread deferred-CLOSE queue. Called from
    /// `about_to_wait` after [`Self::drain_pending_windows`] (so a same-burst
    /// open is already materialised when the exit gate looks), with
    /// `&ActiveEventLoop` in scope so the last-window `event_loop.exit()` can
    /// run.
    ///
    /// Each entry is a close the handler-owned `OwnedWindow` could not take
    /// directly: a [`crate::window::WindowHandle::close`] from app code, or a
    /// user close from a menu (the Close Window role). A stale id (already
    /// torn down — e.g. the OS close box was clicked and `close()` called too)
    /// resolves to no `winit_to_our` entry and is skipped, so the drain is
    /// idempotent.
    ///
    /// A user close first asks the window's close policy, as the native close
    /// button does: keep the window, turn the close into a quit, or close. A
    /// programmatic close that would close the last app-content window (with
    /// no app-content open pending) becomes a quit request instead. Otherwise
    /// the app's close hook runs (its veto is honoured for a user close only),
    /// the window goes through [`Self::teardown_window`], and when no
    /// app-content window remains or is pending, the remaining chrome windows
    /// close and the event loop exits.
    fn drain_pending_closes(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let pending = crate::window::take_pending_closes();
        for crate::window::CloseRequest { id: our_id, user } in pending {
            // Resolve our id back to the winit id. Skip stale ids.
            let winit_id = self
                .winit_to_our
                .iter()
                .find_map(|(w, o)| (*o == our_id).then_some(*w));
            let Some(winit_id) = winit_id else {
                continue;
            };
            let app_ending =
                self.is_app_ending_close(our_id) && !self.any_app_content_open_pending();
            if user {
                // The user's close from a menu (the Close Window role): the
                // same decision the native close button takes, so the
                // window's close policy is asked before anything is torn
                // down. Cloned out so the app's decision never runs under a
                // handler borrow.
                let policy = self
                    .owned_windows
                    .get(&our_id)
                    .map(|w| w.close_policy.clone())
                    .unwrap_or_default();
                match crate::quit::route_user_close(&policy, our_id, app_ending) {
                    crate::quit::UserClose::Keep => continue,
                    crate::quit::UserClose::Quit => {
                        request_quit_reason(crate::QuitReason::LastWindow);
                        continue;
                    }
                    crate::quit::UserClose::Close => {}
                }
            } else if app_ending {
                request_quit_reason(crate::QuitReason::LastWindow);
                continue;
            }
            // Symmetry with the OS-initiated `CloseRequested` arm: run the
            // App's close hook so per-window CLEANUP happens on the
            // programmatic path too (`openapp_widget::WidgetApp::
            // on_window_close` drops the window's `Runtime` + pending
            // body — skipping it here leaked the whole per-window
            // runtime on every `WindowHandle::close`). For a programmatic
            // close the VETO return is ignored: it is the app's own
            // authoritative request, not a user prompt it may decline. (An App with genuine hide-to-tray veto semantics
            // should not route through `close()`; a non-vetoable
            // `will_close` notification is the cleaner v0.2 shape.)
            //
            // Handles remain live until canonical native retirement.
            let _origin = enter_window_trace_scope(our_id);
            crate::input_trace::record_window_close_requested(our_id);
            // A user close keeps the hook's veto, as the native close
            // button's arm does.
            if !self.app.on_window_close(our_id) && user {
                continue;
            }
            let _ = self.teardown_window(our_id, winit_id);
            // Mirror the CloseRequested arm's last-window exit gate,
            // keyed on APP CONTENT (framework chrome must not keep the
            // app alive as an orphan): when no app-content window
            // remains — and no same-burst deferred `WindowHandle::open`
            // for app content is pending (ledger #6 interlock, refined)
            // — close any remaining chrome windows through the
            // canonical per-window path and exit.
            if !self.any_app_content_windows_remain() && !self.any_app_content_open_pending() {
                self.close_remaining_chrome_windows();
                event_loop.exit();
            }
        }
    }

    /// Drain an application-requested graceful quit ([`request_quit`]).
    /// Called from `about_to_wait` AFTER `self.app.about_to_wait()` so a
    /// quit requested during that call (e.g. the widget layer resolving a
    /// [`MenuRole::Quit`](crate::MenuRole) selection to `request_quit()`)
    /// is honored in the SAME frame; `&ActiveEventLoop` is in scope so the
    /// exit can run.
    ///
    /// When the latch is set, every owned window — app content AND
    /// framework chrome alike (a quit ends the whole app, so the
    /// content/chrome exit gate the close path uses does not apply) — is
    /// torn down through the CANONICAL per-window path
    /// ([`Self::teardown_window`], preceded by the App's
    /// [`App::on_window_close`] hook exactly as the OS-initiated
    /// `CloseRequested` arm and the programmatic-close drain do), so each
    /// window's cleanup runs; then the loop exits. This is a graceful
    /// framework shutdown, not a `std::process::exit`.
    ///
    /// Idempotent: [`take_quit_request`] resets the latch, so a
    /// re-entrant frame after the windows are gone is a no-op.
    fn drain_quit_request(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if !take_quit_request() {
            return;
        }
        let reason = quit_reason();
        if self.handle_quit(crate::quit::NativeRequest::Immediate(reason)) {
            event_loop.exit();
        }
    }

    fn commit_quit(&mut self) {
        let all: Vec<_> = self
            .owned_windows
            .iter()
            .map(|(id, ow)| (*id, ow.inner.id()))
            .collect();
        for (our_id, winit_id) in all {
            let _origin = enter_window_trace_scope(our_id);
            crate::input_trace::record_window_close_requested(our_id);
            let _ = self.app.on_window_close(our_id);
            let _ = self.teardown_window(our_id, winit_id);
        }
        // App builders may prepare runtimes before native creation (or under a
        // headless driver). Retire those too; native-backed runtimes were already
        // removed by the canonical close hook above and cannot be called twice.
        for id in self.app.quit_window_ids() {
            let _ = self.app.on_window_close(id);
        }
        // The last closes are delivered to `window_closed` subscribers before
        // the final teardown: no frame follows to flush them.
        crate::window::deliver_window_closed();
        self.quit_lifecycle.finish();
        clear_quit_requests();
    }

    /// Allocate the app's declared primary id for the first native window;
    /// monotonically from the per-thread `OPEN_NEXT_ID` counter
    /// thereafter — the same counter the production dispatcher allocates
    /// from on `WindowHandle::open`. Sharing the counter ensures
    /// platform-allocated ids never collide with dispatcher pre-allocated
    /// ids.
    fn next_window_id(&mut self) -> WindowId {
        // Initial identity is the app's door; every later id comes from the
        // same monotonic native/queued mint.
        if !self.initial_created {
            let primary = self.app.primary_window();
            crate::window::reserve_window_id(primary);
            return primary;
        }
        allocate_next_window_id()
    }

    /// Build a winit `WindowAttributes` from our [`WindowConfig`].
    ///
    /// The `decorations` flag is [`WindowConfig::effective_decorations`], so
    /// the [`crate::WindowChrome`] policy (Default / None / Custom) wires
    /// through to winit. `Custom` chrome is an undecorated window on Windows
    /// and Linux (the framework routes its title bar, controls and edges —
    /// see `crate::chrome`); on macOS it keeps AppKit's titled frame with a
    /// transparent, title-less band and a full-size content view, so the
    /// traffic lights and the native resize edges stay while the app's
    /// content covers the band.
    fn build_attributes(config: &WindowConfig) -> winit::window::WindowAttributes {
        let custom_controls = match &config.chrome {
            crate::WindowChrome::Custom {
                show_window_controls,
                ..
            } => Some(*show_window_controls),
            _ => None,
        };
        let decorations = config.effective_decorations()
            || (cfg!(target_os = "macos") && custom_controls.is_some());
        let mut attrs = winit::window::Window::default_attributes()
            .with_title(config.title.clone())
            .with_resizable(config.resizable)
            .with_decorations(decorations)
            .with_transparent(config.transparent);
        #[cfg(target_os = "macos")]
        if let Some(controls) = custom_controls {
            use winit::platform::macos::WindowAttributesExtMacOS as _;
            attrs = attrs
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true)
                .with_titlebar_buttons_hidden(!controls);
        }
        // An undecorated Windows window keeps the DWM frame shadow.
        #[cfg(windows)]
        if custom_controls.is_some() {
            use winit::platform::windows::WindowAttributesExtWindows as _;
            attrs = attrs.with_undecorated_shadow(true);
        }
        // AccessKit's subclass must be installed before the first show/focus.
        #[cfg(windows)]
        {
            attrs = attrs.with_visible(false);
        }

        #[cfg(target_os = "linux")]
        if let Some(app_id) = &config.app_id {
            attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(
                attrs, app_id, app_id,
            );
            attrs = winit::platform::x11::WindowAttributesExtX11::with_name(attrs, app_id, app_id);
        }

        // Only set the inner-size if the user supplied a non-zero one;
        // otherwise let the OS pick.
        if config.size.width > 0.0 && config.size.height > 0.0 {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(
                f64::from(config.size.width),
                f64::from(config.size.height),
            ));
        }
        // Phase 6.1 B3 (p61-09): apply a restored outer-frame origin when
        // one was seeded onto the config; `None` lets the OS place the
        // window. Logical (not physical) coordinates keep the saved frame
        // scale-correct across display changes, consistent with the
        // `with_inner_size` block above and `WindowHandle::outer_position`
        // returning logical pixels.
        if let Some(pos) = config.position {
            attrs = attrs.with_position(winit::dpi::LogicalPosition::new(
                f64::from(pos.x),
                f64::from(pos.y),
            ));
        }
        if let Some(min) = config.min_size {
            attrs = attrs.with_min_inner_size(winit::dpi::LogicalSize::new(
                f64::from(min.width),
                f64::from(min.height),
            ));
        }
        if config.always_on_top {
            attrs = attrs.with_window_level(winit::window::WindowLevel::AlwaysOnTop);
        }

        // QoL: when the example smoke (scripts/example_smoke.py; w5-69)
        // launches a binary, it sets OPENAPP_DUMP_FRAME to a per-call PNG
        // path. Without `.with_active(false)`, the spawned macOS app calls
        // `NSApp.activate(ignoringOtherApps:)` which pops the user OUT of
        // their fullscreen Space — once per example, ~6 times per smoke
        // test run. Env-var-gated so direct `cargo run -p <example>`
        // invocations (where the user actually wants to interact)
        // retain default focus-activating behavior. winit translates
        // `with_active(false)` to `NSWindow.orderFront(_:)` on macOS,
        // so the window still renders (OPENAPP_DUMP_FRAME's per-frame
        // PNG dump path remains live) without stealing foreground focus.
        //
        // P3.3.12b D12×L7: routed through [`use_accessory_activation_policy`]
        // so the env-var gate lives in ONE place; the seam test at
        // `tests/seam_d12_l7_macos_platform_edge_cases.rs` pins both arms
        // (env-set → accessory + with_active(false); env-unset → regular
        // + default active).
        if use_accessory_activation_policy() {
            attrs = attrs.with_active(false);
        }

        attrs
    }

    /// Create a new window inside an `ActiveEventLoop` callback,
    /// allocating a fresh [`WindowId`] from the platform's monotonic
    /// counter (or [`WindowId::MAIN`] for the very first window).
    fn create_window(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        config: WindowConfig,
    ) -> Result<WindowId, PlatformError> {
        let our_id = self.next_window_id();
        self.create_window_with_id(event_loop, our_id, config)?;
        Ok(our_id)
    }

    /// Create a new window with a **caller-supplied** [`WindowId`].
    ///
    /// Used by [`Self::drain_pending_windows`] to materialize OS-level
    /// winit windows for [`WindowHandle::open`] requests that pre-
    /// allocated their id at dispatch time. The caller is responsible for
    /// ensuring `our_id` is unique within this handler (the production
    /// dispatcher and [`Self::next_window_id`] both pull from the shared
    /// per-thread counter `OPEN_NEXT_ID` so collisions do not occur).
    fn create_window_with_id(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        our_id: WindowId,
        config: WindowConfig,
    ) -> Result<(), PlatformError> {
        // Refuse a malformed custom title bar before any OS window exists.
        crate::window::validate_chrome(&config)?;
        let chrome = crate::chrome::ChromeFrame::for_config(&config).map(Rc::new);
        #[cfg(windows)]
        crate::windows::aumid::check_window(config.app_id.as_deref())?;

        if let Some(owner) = config.owner
            && !self.owned_windows.contains_key(&owner)
        {
            return Err(PlatformError::MissingWindowOwner { owner });
        }
        let mut config = config;
        if config.remember_frame {
            let primary_monitor = event_loop.primary_monitor();
            let handles: Vec<_> = event_loop.available_monitors().collect();
            let primary = handles
                .iter()
                .position(|m| Some(m) == primary_monitor.as_ref())
                .unwrap_or(0);
            let monitors: Vec<_> = handles
                .iter()
                .map(|monitor| {
                    let position = monitor.position();
                    let size = monitor.size();
                    crate::frame_restore::monitor_logical_rect(
                        (position.x, position.y),
                        (size.width, size.height),
                        monitor.scale_factor(),
                    )
                })
                .collect();
            #[cfg(target_os = "linux")]
            let mode =
                if winit::platform::wayland::ActiveEventLoopExtWayland::is_wayland(event_loop) {
                    crate::FrameRepairMode::SizeOnly
                } else {
                    crate::FrameRepairMode::PositionAndSize
                };
            #[cfg(not(target_os = "linux"))]
            let mode = crate::FrameRepairMode::PositionAndSize;
            crate::frame_restore::repair_config_frame(&mut config, &monitors, primary, mode);
        }
        let attrs = Self::build_attributes(&config);
        #[cfg(target_os = "linux")]
        let mut attrs = attrs;
        #[cfg(target_os = "linux")]
        if !self.initial_created {
            use winit::platform::startup_notify::{
                EventLoopExtStartupNotify, WindowAttributesExtStartupNotify,
            };
            if let Some(token) = event_loop.read_token_from_env() {
                attrs = attrs.with_activation_token(token);
            }
            winit::platform::startup_notify::reset_activation_token_env();
        }
        let win = event_loop
            .create_window(attrs)
            .map_err(|e| PlatformError::WindowCreation {
                backend: "winit",
                message: e.to_string(),
            })?;
        // IME enablement is FOCUS-MANAGED, not statically-on. winit defaults
        // to `false`; we keep it `false` at window creation (nothing editable
        // is focused yet) and let the widget runtime toggle it to `true` on
        // the first editable-focus edge via `WindowHandle::set_ime_allowed`
        // (Card EN-ime-enablement-lifecycle). The pre-fix static
        // `set_ime_allowed(true)` here left IME GLOBALLY allowed regardless of
        // focus, so dead-keys / composition / the OS candidate window could
        // activate over a Button or empty focus and mis-anchor. The explicit
        // `false` is documentation-as-code: it pins the initial-off contract
        // rather than relying on winit's default.
        win.set_ime_allowed(false);
        let win_rc = crate::window::NativeWindow::new(win);
        #[cfg(target_os = "linux")]
        crate::linux::dialog::register_window(our_id, &win_rc);
        if let Some(owner) = config.owner {
            self.install_owner_relation(&win_rc, owner)?;
        }

        // **Phase 7 / E2 (card p7-03) — the ONE backend-election consultation
        // point.** Runs ONCE here at window creation (NOT per frame). Reads the
        // per-window `config.backend` (default `Backend::Auto`) and resolves it
        // through the E3 election (`resolve_backend`, p7-04a): `Auto` selects
        // the platform GPU when initialization succeeds, else Softbuffer; an
        // explicit GPU request that fails device-init also falls back to
        // Softbuffer (D4). The fallback warn + the `present`-trace recording the
        // elected backend are p7-04b — this card builds the matching
        // `WindowBackend` arm from the RESOLVED concrete `Backend`.
        let resolved = crate::resolve_backend(config.backend, gpu_device_init);
        let backend = self.build_window_backend(&win_rc, resolved.backend)?;

        #[cfg(target_os = "macos")]
        if let Some(chrome) = &chrome {
            crate::macos::chrome::install(&win_rc, chrome);
        }
        let winit_id = win_rc.id();
        self.winit_to_our.insert(winit_id, our_id);
        self.owned_windows.insert(
            our_id,
            OwnedWindow {
                inner: win_rc.clone(),
                chrome,
                kind: config.kind,
                owner: config.owner,
                close_policy: config.close_policy.clone(),
                backend,
                // P1.9.3 QW2: lazily initialized on first redraw via
                // `get_or_insert_with` — defers the cache construction
                // until the first paint actually fires.
                #[cfg(feature = "skia")]
                painter: None,
                occluded: false,
                #[cfg(any(
                    all(feature = "gpu-metal", target_os = "macos"),
                    all(feature = "gpu-vulkan", windows),
                    all(feature = "gpu-graphite", target_os = "linux")
                ))]
                elected: resolved.backend,
                #[cfg(any(
                    all(feature = "gpu-metal", target_os = "macos"),
                    all(feature = "gpu-vulkan", windows),
                    all(feature = "gpu-graphite", target_os = "linux")
                ))]
                recovery: crate::backend::GpuRecovery::default(),
            },
        );
        // An explicitly opened inspector must become the keyboard target.
        // Request foreground activation after backend setup; merely creating
        // an active window can lose the race with the inspected window's
        // initial activation. Preserve the smoke harness's no-focus policy.
        #[cfg(not(windows))]
        if config.kind == crate::WindowKind::FrameworkChrome && !use_accessory_activation_policy() {
            #[cfg(target_os = "linux")]
            {
                use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
                if win_rc
                    .window_handle()
                    .is_ok_and(|handle| matches!(handle.as_raw(), RawWindowHandle::Wayland(_)))
                {
                    win_rc.request_user_attention(Some(
                        winit::window::UserAttentionType::Informational,
                    ));
                }
            }
            win_rc.focus_window();
        }
        if crate::input_trace::is_recording_enabled() {
            let scale = win_rc.scale_factor();
            let size = win_rc.inner_size().to_logical::<f32>(scale);
            crate::input_trace::record_window_state(
                our_id,
                Size {
                    width: size.width,
                    height: size.height,
                },
                scale as f32,
            );
        }
        // Native GPU bring-up can consume the initial X11 expose before the
        // event loop resumes. Explicitly schedule the first frame for idle apps.
        win_rc.request_redraw();
        self.runtime_windows
            .borrow_mut()
            .windows
            .insert(our_id, win_rc);
        Ok(())
    }

    /// Build the elected backend. Windows Vulkan and Metal use the retained compositor;
    /// initialization failure reports its cause and selects softbuffer.
    fn build_window_backend(
        &mut self,
        win_rc: &crate::window::NativeWindow,
        resolved: Backend,
    ) -> Result<WindowBackend, PlatformError> {
        #[cfg(any(
            all(feature = "gpu-metal", target_os = "macos"),
            all(feature = "gpu-vulkan", windows),
            all(feature = "gpu-graphite", target_os = "linux")
        ))]
        if resolved
            == if cfg!(target_os = "macos") {
                Backend::Metal
            } else {
                Backend::Vulkan
            }
        {
            let size = win_rc.inner_size();
            // Linux's native window is an `Arc` (shared with the X11/Wayland
            // owner adapters); the compositor retains an `Rc` on this thread.
            #[cfg(target_os = "linux")]
            let window = Rc::new(win_rc.clone());
            #[cfg(not(target_os = "linux"))]
            let window = win_rc.clone();
            match openapp_paint::__private::compositor::GpuCompositor::new(
                window,
                (size.width, size.height),
            ) {
                Ok(state) => {
                    log::info!("renderer=wgpu backend={resolved:?}");
                    return Ok(WindowBackend::Compositor(state));
                }
                Err(error) => {
                    log::warn!(
                        "wgpu {resolved:?} initialization failed: {error}; falling back to softbuffer"
                    );
                    return self.build_softbuffer_backend(win_rc);
                }
            }
        }
        // Softbuffer arm (the D4 fallback when no native GPU backend is available):
        // today's lazy Context + per-window Surface construction, moved INSIDE
        // the `WindowBackend::Softbuffer { surface }` arm.
        let _ = resolved;
        self.build_softbuffer_backend(win_rc)
    }

    /// Re-attempt a demoted window's elected compositor once its recovery
    /// backoff has elapsed. A successful build is the window's backend from
    /// this frame on; a failed one extends the backoff. Runs on the window's
    /// natural redraws, so an idle window retries on its next frame.
    #[cfg(any(
        all(feature = "gpu-metal", target_os = "macos"),
        all(feature = "gpu-vulkan", windows),
        all(feature = "gpu-graphite", target_os = "linux")
    ))]
    fn retry_compositor_if_due(&mut self, our_id: WindowId, now: std::time::Instant) {
        let Some(ow) = self.owned_windows.get(&our_id) else {
            return;
        };
        if !matches!(ow.backend, WindowBackend::Softbuffer { .. })
            || ow.elected == Backend::Softbuffer
            || !ow.recovery.retry_due(now)
        {
            return;
        }
        let (window, elected) = (ow.inner.clone(), ow.elected);
        let built = self.build_window_backend(&window, elected);
        let Some(ow) = self.owned_windows.get_mut(&our_id) else {
            return;
        };
        match built {
            Ok(backend @ WindowBackend::Compositor(_)) => {
                log::info!("wgpu {elected:?} compositor restored for window {our_id:?}");
                ow.backend = backend;
            }
            Ok(_) => {
                let fallback = ow
                    .recovery
                    .note_frame_failure(now, crate::backend::FrameFailureKind::Transient);
                log::warn!("wgpu {elected:?} compositor still unavailable for window {our_id:?}: {fallback:?}");
            }
            Err(error) => {
                let fallback = ow
                    .recovery
                    .note_frame_failure(now, crate::backend::FrameFailureKind::Transient);
                log::warn!("wgpu {elected:?} compositor retry failed for window {our_id:?}: {error} ({fallback:?})");
            }
        }
    }

    /// Build the [`WindowBackend::Softbuffer`] arm — today's softbuffer
    /// `Context`/`Surface` construction (lazy shared context, per-window
    /// surface), verbatim, just wrapped in the backend enum.
    fn build_softbuffer_backend(
        &mut self,
        win_rc: &crate::window::NativeWindow,
    ) -> Result<WindowBackend, PlatformError> {
        // Lazily construct the softbuffer Context the first time we create a
        // window (we need a display handle, which the first `Rc<winit::Window>`
        // provides since winit 0.30 wires both `HasDisplayHandle` and
        // `HasWindowHandle` through the window).
        let context = match self.sb_context.as_ref() {
            Some(c) => c.clone(),
            None => softbuffer::Context::new(win_rc.clone()).map_err(|e| {
                PlatformError::WindowCreation {
                    backend: "softbuffer",
                    message: format!("softbuffer::Context::new failed: {e}"),
                }
            })?,
        };
        if self.sb_context.is_none() {
            self.sb_context = Some(context.clone());
        }
        let mut surface = softbuffer::Surface::new(&context, win_rc.clone()).map_err(|e| {
            PlatformError::WindowCreation {
                backend: "softbuffer",
                message: format!("softbuffer::Surface::new failed: {e}"),
            }
        })?;
        // Linux-port lplat-21: size the surface now. `resize` below is only
        // reached from `WindowEvent::Resized`, and winit's X11 backend sends no
        // initial one, so an unsized surface hands the painter a zero-length
        // buffer and every frame is skipped (a black window until the first
        // user resize). Harmless where a `Resized` does follow: same size.
        let size = win_rc.inner_size();
        let resized = match (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            (Some(w), Some(h)) => surface.resize(w, h),
            _ => Ok(()),
        };
        if let Err(e) = resized {
            log::warn!(
                "softbuffer: initial surface resize to {}x{} failed: {e}",
                size.width,
                size.height
            );
        }
        Ok(WindowBackend::Softbuffer { surface })
    }

    /// Drain the per-thread deferred-creation queue. Called from
    /// `about_to_wait` (the canonical safe point — winit guarantees no
    /// `WindowEvent` callbacks are in flight here, so user code that
    /// re-enqueued more windows from inside `App::on_event` is OK).
    ///
    /// For each pending request, materializes the OS window via
    /// [`Self::create_window_with_id`] using the dispatcher's pre-
    /// allocated [`WindowId`] (so the [`WindowHandle`] returned by
    /// `WindowHandle::open` resolves to the correct registry entry), then
    /// invokes the user's [`App::window_created`] hook so frameworks
    /// (e.g., `WidgetApp`) can allocate per-window state.
    ///
    /// A fresh [`WindowHandle`] is minted bound to
    /// the platform's [`RuntimeWindows`] registry for the materialized
    /// id and passed to `App::window_created` as the fourth argument.
    /// This is the canonical seam for per-window callback registration
    /// (the production driver is `WidgetApp::window_created` registering
    /// the IME cursor-area callback so the runtime's step-7 publisher
    /// can forward to [`crate::window::WindowHandle::set_ime_cursor_area`]).
    /// The handle clones cheaply (`Rc::downgrade` internally), so the
    /// override may stash a clone for later use without ownership
    /// concerns.
    ///
    /// A failed materialization skips the `App::window_created` hook and
    /// retires the window (`crate::window::retire_failed_open`: trace event,
    /// debug stderr line, `window_closed` for its id); the dispatcher's
    /// pre-allocated [`WindowHandle`] then no-ops on every operation.
    #[cfg(windows)]
    fn show_created_window(&self, id: WindowId) {
        if let Some(window) = self.owned_windows.get(&id) {
            window.inner.request_redraw();
            window.inner.set_visible(true);
            if window.kind == crate::WindowKind::FrameworkChrome
                && !use_accessory_activation_policy()
            {
                crate::windows::focus::focus_window(&window.inner);
            }
        }
    }

    fn drain_pending_windows(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        // Snapshot-then-drain so user code that re-opens more windows from
        // inside `App::window_created` does not invalidate our iterator.
        // (The dispatcher push happens via the thread-local; we cannot
        // hold a mutable borrow on the queue across the
        // `App::window_created` call.)
        let pending: Vec<_> = crate::window::take_pending_opens();
        for mut pw in pending {
            self.app.configure_window(pw.id, &mut pw.config);
            let id = pw.id;
            let config_for_create = pw.config.clone();
            match self.create_window_with_id(event_loop, id, config_for_create) {
                Ok(()) => {
                    // Mint a `WindowHandle` bound to the same registry
                    // the platform owns — handles minted here resolve
                    // through `set_ime_cursor_area` / `set_title` /
                    // `request_redraw` against the live winit window
                    // for `id`.
                    let _origin = enter_window_trace_scope(id);
                    let handle = WindowHandle::new(id, &self.runtime_windows);
                    self.app.window_created(id, &pw.config, &handle);
                    #[cfg(windows)]
                    self.show_created_window(id);
                }
                Err(e) => crate::window::retire_failed_open(id, &e),
            }
        }
    }

    /// Resize the softbuffer surface for a window. Skips zero-area
    /// resizes (winit emits these on minimize on Windows; allocating
    /// a zero-area buffer panics inside softbuffer).
    fn resize(&mut self, our_id: WindowId, new: winit::dpi::PhysicalSize<u32>) {
        if let Some(ow) = self.owned_windows.get_mut(&our_id) {
            #[cfg(any(
                all(feature = "gpu-metal", target_os = "macos"),
                all(feature = "gpu-vulkan", windows),
                all(feature = "gpu-graphite", target_os = "linux")
            ))]
            if let WindowBackend::Compositor(state) = &mut ow.backend {
                state.resize((new.width, new.height));
            }
            let w = match NonZeroU32::new(new.width) {
                Some(w) => w,
                None => return,
            };
            let h = match NonZeroU32::new(new.height) {
                Some(h) => h,
                None => return,
            };
            match &mut ow.backend {
                WindowBackend::Softbuffer { surface } => {
                    if let Err(e) = surface.resize(w, h) {
                        // P3.3.2c D2×L7 AP#11 BINDING production caller: surface
                        // re-resize after a display change can fail when the
                        // softbuffer surface state is stale (monitor hot-swap,
                        // GPU-driver flap). Route through the named-diagnostic
                        // helper so the resulting log carries the canonical
                        // `"MonitorSwap"` substring + remediation enumeration.
                        // We `log::warn!` rather than panic per ARCH §13.1 (no
                        // defensive panics in the runloop); the diagnostic test
                        // at `tests/seam_d2_l7_monitor_swap_panic_catch.rs`
                        // pins the panic shape via the sibling
                        // `require_monitor_swap_succeeded` cfg-gated helper.
                        let named = name_monitor_swap_failure(&e);
                        log::warn!("{named}");
                    }
                }
                #[cfg(any(
                    all(feature = "gpu-metal", target_os = "macos"),
                    all(feature = "gpu-vulkan", windows),
                    all(feature = "gpu-graphite", target_os = "linux")
                ))]
                WindowBackend::Compositor(_) => (), // Updated above, including zero extents.
            }
        }
    }

    /// Render a frame for a window.
    ///
    /// The production redraw path constructs a `SkiaPainter` (never
    /// `NoopPainter`). The painter consumes the per-frame
    /// `softbuffer::Buffer` for the duration of `App::draw`, then
    /// flushes Skia + presents on `end_frame`. `NoopPainter` is preserved
    /// as a `pub(crate)` test-only fallback (referenced from
    /// `app::tests::*` to exercise the trait vocabulary without
    /// allocating a Skia surface).
    fn redraw(&mut self, our_id: WindowId) {
        // **§15.5 / P4.7c — attribute this window's out-of-tick render records.**
        //
        // The pre-draw `clear_color` signal flush and the post-draw
        // `present::pass` span are emitted by the platform OUTSIDE the widget
        // runtime's per-window `TraceOriginScope` (that scope lives inside
        // `app.draw`'s tick). Without this they capture as origin-0
        // ("unattributed") and the DevTools window's OWN present/flush leak into
        // the inspected ring (FIFO pressure + a §15.5 smell). Stamping the whole
        // redraw with THIS window's id lets the DevTools subscriber drop the
        // inspector window's render bookkeeping BY ORIGIN, while the inspected
        // window's stays attributed (and kept for the flame/perf panes). The
        // inner tick enters the SAME-id scope (RAII stash-prev → composes).
        let _trace_origin = enter_window_trace_scope(our_id);
        // Occlusion/minimisation are the native presentation guards. X11's
        // is_visible can remain false in winit's initial YesWait state after
        // Vulkan WSI bring-up, even for a mapped window; using it here would
        // permanently suppress the first frame. Wayland returns None.
        if self.owned_windows.get(&our_id).is_some_and(|w| {
            #[cfg(windows)]
            let hidden = w.inner.is_visible() == Some(false);
            #[cfg(not(windows))]
            let hidden = false;
            let suspend_gpu = w.backend.active_backend() == Backend::Vulkan;
            #[cfg(any(
                all(feature = "gpu-metal", target_os = "macos"),
                all(feature = "gpu-vulkan", windows),
                all(feature = "gpu-graphite", target_os = "linux")
            ))]
            let suspend_gpu = suspend_gpu || matches!(w.backend, WindowBackend::Compositor(_));
            suspend_gpu && (w.occluded || hidden || w.inner.is_minimized() == Some(true))
        }) {
            return;
        }
        // Read the size + scale_factor first so we don't hold the
        // mutable borrow across the call to user code.
        let (logical_size, physical_size, scale_factor) = match self.owned_windows.get(&our_id) {
            Some(ow) => {
                let phys = ow.inner.inner_size();
                // A minimized or chrome-only Win32 window has no drawable
                // client area. Do not acquire a GPU frame or an uninitialized
                // software buffer; restoration will schedule a fresh resize.
                if phys.width == 0 || phys.height == 0 {
                    return;
                }
                let scale = ow.scale_factor();
                let logical = phys.to_logical::<f32>(scale);
                (
                    Size {
                        width: logical.width,
                        height: logical.height,
                    },
                    (phys.width, phys.height),
                    scale as f32,
                )
            }
            None => return,
        };

        // A window demoted to softbuffer by a compositor frame failure gets its
        // compositor back here once the recovery backoff has elapsed.
        #[cfg(any(
            all(feature = "gpu-metal", target_os = "macos"),
            all(feature = "gpu-vulkan", windows),
            all(feature = "gpu-graphite", target_os = "linux")
        ))]
        self.retry_compositor_if_due(our_id, std::time::Instant::now());

        // `pre_present_notify` is called here so the present clock is honoured
        // regardless of how Skia drives the pixels.
        #[cfg(any(
            all(feature = "gpu-metal", target_os = "macos"),
            all(feature = "gpu-vulkan", windows),
            all(feature = "gpu-graphite", target_os = "linux")
        ))]
        let scene_ui_dirty = self.app.window_needs_redraw(our_id);
        let ow = match self.owned_windows.get_mut(&our_id) {
            Some(ow) => ow,
            None => return,
        };
        ow.inner.pre_present_notify();

        // **P3.3.1-fix1 (Class E #25 close).** Theme-sourced canvas-clear color.
        // Routed through `App::clear_color(window_id)` — the per-window theme
        // background — so dark-mode toggles produce dark background pixels.
        // (`self.app` and `self.owned_windows` are DISJOINT fields, so this
        // read does not conflict with the `&mut ow` backend borrow below.)
        crate::input_trace::record_window_state(our_id, logical_size, scale_factor);
        crate::input_trace::record_frame_boundary(
            our_id,
            &crate::input_trace::TraceEvent::PrepareFrame,
        );
        let clear_color = self.app.clear_color(our_id);

        // **Phase 7 / E3b (card p7-04b) — the active (elected) backend for the
        // `present` trace.** Read BEFORE the `&mut ow.backend` match below (the
        // present trace is emitted AFTER the present completes). The election
        // collapsed `Auto` to a concrete backend at window creation, so this is
        // the genuine per-window present backend (p7-03's `ow.backend`).
        let active_backend = ow.backend.active_backend();
        // A custom title bar's framework-drawn window controls paint over the
        // app's frame (hosts without native controls; `crate::chrome`).
        let chrome = ow.chrome.clone();

        // GPU state is owned by each window; software is an explicit fallback.
        match &mut ow.backend {
            #[cfg(any(
                all(feature = "gpu-metal", target_os = "macos"),
                all(feature = "gpu-vulkan", windows),
                all(feature = "gpu-graphite", target_os = "linux")
            ))]
            WindowBackend::Compositor(state) => {
                match state.frame_scene(
                    physical_size,
                    scale_factor,
                    clear_color,
                    scene_ui_dirty,
                    |painter| {
                        crate::input_trace::record_frame_boundary(
                            our_id,
                            &crate::input_trace::TraceEvent::Frame,
                        );
                        self.app.draw(our_id, painter, logical_size);
                        if let Some(chrome) = &chrome {
                            chrome.paint_controls(painter, logical_size, clear_color);
                        }
                    },
                ) {
                    Ok(openapp_paint::__private::compositor::FrameOutcome::Retry) => {
                        // The compositor supplies a paced retry deadline. Reposting
                        // immediately would spin while a drawable or memory is busy.
                        return;
                    }
                    Ok(openapp_paint::__private::compositor::FrameOutcome::Suspended) => return,
                    Ok(_) => ow.recovery.note_frame_presented(),
                    Err(error) => {
                        // The recovery policy decides how long this window presents
                        // through softbuffer; a transient failure is never for good.
                        let now = std::time::Instant::now();
                        let kind = match error.kind {
                            openapp_paint::__private::compositor::FrameErrorKind::DeviceLost => {
                                crate::backend::FrameFailureKind::DeviceLost
                            }
                            openapp_paint::__private::compositor::FrameErrorKind::Transient => {
                                crate::backend::FrameFailureKind::Transient
                            }
                        };
                        match ow.recovery.note_frame_failure(now, kind) {
                            crate::backend::FrameFallback::SoftbufferUntil(until) => log::warn!(
                                "wgpu {active_backend:?} frame failed: {error}; presenting through softbuffer, next compositor attempt in {:?}",
                                until.saturating_duration_since(now)
                            ),
                            crate::backend::FrameFallback::SoftbufferForWindow => log::warn!(
                                "wgpu {active_backend:?} frame failed: {error}; this window stays on softbuffer (device lost under a live native window)"
                            ),
                        }
                        // End the window borrow before constructing the replacement.
                        let window = ow.inner.clone();
                        match self.build_softbuffer_backend(&window) {
                            Ok(backend) => {
                                if let Some(ow) = self.owned_windows.get_mut(&our_id) {
                                    ow.backend = backend;
                                    ow.inner.request_redraw();
                                }
                            }
                            Err(error) => log::error!("softbuffer fallback failed: {error}"),
                        }
                        return;
                    }
                }
                #[cfg(feature = "__test-support")]
                self.app.compositor_presented_for_test(our_id, state);
            }
            // Without the `skia` feature there is no raster painter to present
            // through — the frame is a no-op until a non-Skia painter backend
            // exists for this arm (docs/WEB_PORT.md §3.3). Layout/event/runtime
            // paths above this match are unaffected.
            #[cfg(not(feature = "skia"))]
            WindowBackend::Softbuffer { .. } => {
                // Consume the frame inputs the skia arms would use, so the
                // skia-less build stays warning-free.
                let _ = (
                    logical_size,
                    physical_size,
                    scale_factor,
                    clear_color,
                    &chrome,
                );
                log::warn!("redraw skipped: no painter backend (skia feature disabled)");
            }
            #[cfg(feature = "skia")]
            WindowBackend::Softbuffer { surface } => {
                let buffer = match surface.buffer_mut() {
                    Ok(b) => b,
                    Err(e) => {
                        log::warn!("softbuffer buffer_mut failed: {e}");
                        return;
                    }
                };
                // P1.9.3 QW2: Construct the per-frame painter, moving the
                // window's persistent state into it. The state survives across
                // frames via the `take`/return pattern: `take()` here, moved into
                // the painter, then `end_frame_back_into` returns a fresh
                // `WindowPainterState` carrying the now-warmed cache + reused
                // raster surface + reused swizzle buffer back to
                // `OwnedWindow.painter` for next frame. First-frame bootstrap: if
                // `painter.is_none()`, construct a fresh `WindowPainterState`.
                let state = ow
                    .painter
                    .take()
                    .unwrap_or_else(openapp_paint::WindowPainterState::new);
                // Snapshot lifetime counters before `begin_frame_into` consumes
                // the state — `end_frame_back_into` carries them forward + adds
                // the per-frame deltas.
                let lt_glyphs = state.glyph_count_lifetime();
                let lt_fills = state.fill_pixel_count_lifetime();
                let mut painter = openapp_paint::__private::begin_frame_into(
                    state,
                    buffer,
                    physical_size,
                    scale_factor,
                    clear_color,
                );
                crate::input_trace::record_frame_boundary(
                    our_id,
                    &crate::input_trace::TraceEvent::Frame,
                );
                self.app.draw(our_id, &mut painter, logical_size);
                if let Some(chrome) = &chrome {
                    chrome.paint_controls(&mut painter, logical_size, clear_color);
                }
                // `end_frame` performs the Skia surface → softbuffer present
                // (full-surface `read_pixels` readback + BGRA→0x00RRGGBB swizzle
                // + buffer copy + `present()`). It runs OUTSIDE the runtime's
                // `frame` span (that span closes when `app.draw` returns), so
                // without this sibling span the per-keystroke present cost — the
                // dominant LIVE-only cost — is invisible to the trace tooling.
                // Named `present::pass` to sit beside `paint::pass`.
                let present_span = openapp_trace::span_enter!("present::pass");
                painter.end_frame();
                openapp_trace::span_exit!(present_span);
                ow.painter = Some(painter.end_frame_back_into(lt_glyphs, lt_fills));
            }
        }

        // **Phase 7 / E3b (card p7-04b) — the `present` trace event.** Records the
        // active (elected) backend in a `backend` field, on the present seam,
        // after the present completes. AP#15-legal ONLY because
        // `docs/ARCHITECTURE.md` §7.7:2801 mandates the trace CONTENT itself
        // ("The `present` trace event records `backend: \"softbuffer\"` instead of
        // `\"metal\"`/`\"d3d12\"`."). Routed through `backend_label` so the
        // production spelling cannot drift from the headless `run_synthetic`
        // mirror (the witness-drivable seam). Additive — no paint/present pixel
        // change. Compiles to a no-op when `openapp-trace`'s `instrumentation`
        // feature is off (same as the `present::pass` span above).
        openapp_trace::event!(
            "present",
            "backend" => crate::backend::backend_label(active_backend)
        );
    }

    /// Consume the handler and return the user's [`App`] for post-run
    /// inspection — the recovery half of the [`run_app_pumped`]
    /// __test-support seam.
    ///
    /// Moving `app` out drops every other field in place: the
    /// `owned_windows` map (closing any OS windows the pumped run left
    /// open), the softbuffer context/surfaces, and the
    /// [`DispatcherGuard`] (clearing the thread-local dispatcher +
    /// deferred queue exactly as a normal `run_app` return does).
    #[cfg(any(test, feature = "__test-support"))]
    fn into_app(self) -> A {
        self.app
    }
}

impl<A: App> winit::application::ApplicationHandler for OpenAppHandler<A> {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        // K10 (G61): re-register OpenApp's `kAEOpenDocuments` Apple-Event handler
        // AFTER AppKit's launch-time default registration. `NSApplication` installs
        // its OWN `kAEOpenDocuments` handler during `applicationDidFinishLaunching:`,
        // and `-[NSAppleEventManager setEventHandler:…]` is last-write-wins per
        // (class, id). OpenApp's early install (in `run_app`, BEFORE the event loop
        // took the main thread) lands FIRST, so AppKit's registration lands AFTER
        // and silently replaces it — and the odoc event (Finder double-click,
        // `open doc.cow`, Dock "Open With") never reaches
        // `WidgetApp::on_open_documents`. `resumed` fires at/after
        // `applicationDidFinishLaunching:`, i.e. AFTER AppKit's registration, so
        // re-applying our registration HERE wins last. The reregister REUSES the
        // process-lifetime handler installed at `run_app`, so a cold double-click's
        // buffered launch-queue and any registered sink survive. `kAEGetURL` needs
        // no re-register — AppKit registers no competing handler for it. Done once
        // (idempotent regardless); macOS-only.
        #[cfg(target_os = "macos")]
        if !self.open_docs_reregistered {
            crate::macos::open_documents_apple_event::reregister_open_documents_apple_event_handler(
            );
            self.open_docs_reregistered = true;
        }

        // CLASS E (E3): add `applicationShouldTerminate:` to winit's delegate
        // class so the OS-initiated quit routes (Dock ▸ Quit, the default ⌘Q,
        // logout / shutdown, an Apple-Event `quit`) funnel through the ONE
        // graceful drain instead of AppKit's raw process kill. `resumed` fires
        // at/after `applicationDidFinishLaunching:`, so winit's delegate is
        // installed by now. Idempotent; done once.
        #[cfg(target_os = "macos")]
        if !self.should_terminate_installed {
            if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
                install_should_terminate_delegate(mtm);
                self.should_terminate_installed = true;
            }
        }

        // Install the production `WindowHandle::open` dispatcher (P1.13-
        // fix1). The dispatcher closes over a clone of `runtime_windows`
        // so handles minted by user code reach the same registry the
        // platform owns. Pre-allocated `WindowId`s are pulled from the
        // per-thread `OPEN_NEXT_ID` counter — the same counter
        // `Self::next_window_id` uses for the framework-driven path —
        // so the platform never collides on ids. The actual winit window
        // is materialized on the next `about_to_wait` tick by
        // `drain_pending_windows`.
        if !self.dispatcher_guard.installed {
            let dispatcher = make_production_dispatcher(self.runtime_windows.clone());
            crate::window::install_open_dispatcher(dispatcher);
            self.dispatcher_guard.installed = true;
        }

        if !self.initial_created {
            if let Some(mut config) = self.initial_config.take() {
                #[cfg(windows)]
                self.configure_initial_once(&mut config);
                #[cfg(not(windows))]
                {
                    let primary = self.app.primary_window();
                    self.app.configure_window(primary, &mut config);
                }
                // A window the app opened while its main window was configured
                // (a startup splash) appears BEFORE the main window: drain the
                // deferred opens now instead of at the next `about_to_wait`.
                self.drain_pending_windows(event_loop);
                // Keep a clone for the `App::window_created` hook below — the
                // create consumes its argument, exactly as `pw.config` is
                // cloned for `create_window_with_id` in `drain_pending_windows`.
                let config_for_hook = config.clone();
                match self.create_window(event_loop, config) {
                    Ok(id) => {
                        self.initial_created = true;
                        // Ledger #1 fix: fire `App::window_created` for the
                        // MAIN window exactly as `drain_pending_windows` does
                        // for every deferred `WindowHandle::open` window —
                        // mint a `WindowHandle` bound to the same registry the
                        // platform owns and invoke the hook. Without this the
                        // openapp-widget installs that live only in
                        // `window_created` (IME cursor-area forwarder, OS
                        // cursor-icon forwarder, AccessKit adapter, FollowSystem
                        // default theme) were dead on every app's main window.
                        let _origin = enter_window_trace_scope(id);
                        let handle = WindowHandle::new(id, &self.runtime_windows);
                        self.app.window_created(id, &config_for_hook, &handle);
                        #[cfg(windows)]
                        self.show_created_window(id);
                    }
                    Err(e) => {
                        // Ledger #7 fix (producer half): stash the typed
                        // `PlatformError` BEFORE exiting the loop. winit treats
                        // `event_loop.exit()` as a normal termination — `run_app`
                        // would otherwise return `Ok(())` and the process would
                        // report success on a window it never created. Recording
                        // it here lets the `run_app` tail (consumer half) surface
                        // it as `Err`, honoring the documented platform-error
                        // contract.
                        log::error!("initial window creation failed: {e}");
                        self.startup_error = Some(e);
                        event_loop.exit();
                    }
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        winit_id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        let our_id = match self.winit_to_our.get(&winit_id).copied() {
            Some(id) => id,
            // Winit may send events for a window we've already removed
            // (race during close). Drop them silently.
            None => return,
        };
        // w5-78 — every record this window's event emits (its dispatch, its
        // redraw, its resize / occlusion / close) carries its origin.
        let _origin = enter_window_trace_scope(our_id);

        // Lifecycle changes invalidate coordinates before any spatial dispatch.
        // Focus is only a resampling trigger; it never grants authority.
        if matches!(
            &event,
            winit::event::WindowEvent::CursorEntered { .. }
                | winit::event::WindowEvent::CursorLeft { .. }
                | winit::event::WindowEvent::Moved(_)
                | winit::event::WindowEvent::Resized(_)
                | winit::event::WindowEvent::ScaleFactorChanged { .. }
                | winit::event::WindowEvent::Focused(_)
                | winit::event::WindowEvent::Occluded(_)
        ) {
            self.cursor_pos.invalidate(our_id);
        }
        if let Some(window) = self.owned_windows.get(&our_id) {
            if let Some(facts) = crate::pointer::sample(&window.inner)
                .filter(|_| !self.cursor_pos.is_touch_active(our_id))
            {
                self.cursor_pos
                    .observe(our_id, self.native_pointer_stream.apply(our_id, facts));
            }
        }
        self.native_pointer_stream.update(
            our_id,
            &event,
            self.cursor_pos.facts(our_id).position.is_some(),
        );
        // Publish all windows before dispatch: a pressed native stream on A
        // suppresses B's application authority without hiding B's physical presence.
        for (id, window) in &self.owned_windows {
            let facts = crate::pointer::sample(&window.inner)
                .filter(|_| !self.cursor_pos.is_touch_active(*id))
                .unwrap_or_else(|| self.cursor_pos.facts(*id));
            self.cursor_pos
                .observe(*id, self.native_pointer_stream.apply(*id, facts));
            self.app
                .pointer_facts_changed(*id, self.cursor_pos.facts(*id));
        }

        if let Some(button) =
            crate::event_translate::release_without_position(&event, self.cursor_pos.facts(our_id))
        {
            self.app
                .pointer_released_without_position(our_id, button, self.modifiers.current());
        }

        // Record metadata before any input. DPI changes may translate into no
        // UiEvent, so capture them here as well. Avoid native geometry queries
        // entirely when recording is off.
        if crate::input_trace::is_recording_enabled() {
            if let Some(window) = self.owned_windows.get(&our_id) {
                let scale = match &event {
                    winit::event::WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                        *scale_factor
                    }
                    _ => window.scale_factor(),
                };
                let logical = window.inner.inner_size().to_logical::<f32>(scale);
                crate::input_trace::record_window_state(
                    our_id,
                    Size {
                        width: logical.width,
                        height: logical.height,
                    },
                    scale as f32,
                );
            }
        }

        // Multi-window "current window" tracking: record focus
        // transitions BEFORE translation/dispatch so any handler that
        // runs for this (or a later) event reads the up-to-date holder
        // via `crate::window::focused_window()`. Pure bookkeeping — the
        // event still flows through the arms below (Focused translates
        // to FocusGained/FocusLost for the App as before).
        // plat-05: the OS appearance flipped (winit emits ThemeChanged on
        // WM_SETTINGCHANGE). Theme is not a UiEvent — it flows through
        // openapp-style's system signal, fanned out here.
        #[cfg(windows)]
        if let winit::event::WindowEvent::ThemeChanged(theme) = &event {
            crate::windows::appearance::notify_theme_changed(matches!(
                theme,
                winit::window::Theme::Dark
            ));
            crate::windows::accessibility::refresh();
        }

        if let winit::event::WindowEvent::Focused(gained) = &event {
            crate::window::note_focus_event(our_id, *gained);
            self.reassert_owner_relations(our_id);
            #[cfg(target_os = "macos")]
            self.relayout_traffic_lights(our_id);
        }

        match event {
            winit::event::WindowEvent::CloseRequested => {
                // Ledger #6: closing the LAST window must not exit the app
                // while OPEN_DEFERRED_QUEUE holds a same-burst deferred
                // `WindowHandle::open` for app content — the replacement window
                // must materialize, not flash and die. Read here, at the top of
                // the arm, so both the E4 quit-drain gate and the exit gate see
                // it. (The ledger #6 witness
                // `last_window_close_consults_deferred_open_queue_before_exit`
                // pins this OPEN_DEFERRED_QUEUE consultation textually before
                // the `event_loop.exit()` in this arm.)
                let app_content_open_pending = crate::window::app_content_open_pending();
                // The window's own close policy is asked first, for every
                // window (the last one included), before anything is torn
                // down: a Cancel keeps the window and its content. Cloned out
                // so the app's decision never runs under a handler borrow.
                let policy = self
                    .owned_windows
                    .get(&our_id)
                    .map(|w| w.close_policy.clone())
                    .unwrap_or_default();
                let app_ending = self.is_app_ending_close(our_id) && !app_content_open_pending;
                let route = crate::quit::route_user_close(&policy, our_id, app_ending);

                if route == crate::quit::UserClose::Keep {
                    // Vetoed by the window's close policy: nothing closes.
                } else if route == crate::quit::UserClose::Quit {
                    // CLASS E (E4, lifecycle sweep): an OS close of the LAST
                    // app-content window IS an app quit (Dock ▸ close button,
                    // last window). Route it through the pre-veto OS-quit drain
                    // so the app-level `on_before_quit` window-alive flush/veto
                    // (G81) runs with the window STILL ALIVE — exactly like ⌘Q —
                    // instead of the platform tearing the window down and
                    // exiting with only the after-`run_app` teardown. Do NOT run
                    // `on_window_close`/teardown here: the widget layer resolves
                    // this latch — allow → `request_quit()` → `drain_quit_request`
                    // closes this window through the canonical per-window path
                    // (its `on_window_close` fires there, exactly once) and
                    // exits; veto → the app AND this window stay alive to prompt.
                    request_quit_reason(crate::QuitReason::LastWindow);
                } else {
                    crate::input_trace::record_window_close_requested(our_id);
                    if self.app.on_window_close(our_id) {
                        // Not an app-ending close (a non-last content window, a
                        // chrome window, or a same-burst app-content replacement is
                        // pending). Per-window teardown as before (drops the
                        // OwnedWindow → closes the NSWindow; removes the registry +
                        // reverse-map entries; releases the cached `sb_context` Rc
                        // per ledger #4; clears stale drag state). Same path the
                        // programmatic `WindowHandle::close()` drain runs.
                        let _ = self.teardown_window(our_id, winit_id);
                        // Multi-window refinement: framework chrome (DevTools) must
                        // not keep the app alive as an orphan when its last content
                        // window closes — the remaining chrome is closed through the
                        // canonical per-window path and the loop exits; a pending
                        // CHROME open must not resurrect the app.
                        if !self.any_app_content_windows_remain() && !app_content_open_pending {
                            self.close_remaining_chrome_windows();
                            event_loop.exit();
                        }
                    }
                }
            }
            winit::event::WindowEvent::Occluded(occluded) => {
                let minimized = self
                    .owned_windows
                    .get(&our_id)
                    .and_then(|window| window.inner.is_minimized())
                    .unwrap_or(false);
                if let Some(window) = self.owned_windows.get_mut(&our_id) {
                    window.occluded = occluded;
                }
                self.app.on_window_minimized(our_id, minimized);
                self.app.on_window_occluded(our_id, occluded);
                // A skipped hidden redraw may have been the only requested
                // frame of an idle app. Becoming visible must restart painting.
                if !occluded {
                    if let Some(window) = self.owned_windows.get(&our_id) {
                        window.inner.request_redraw();
                    }
                }
            }
            winit::event::WindowEvent::RedrawRequested => {
                self.redraw(our_id);
            }
            winit::event::WindowEvent::Resized(physical) => {
                self.app
                    .on_window_minimized(our_id, physical.width == 0 || physical.height == 0);
                // **Phase 7 / RC2 PART 3 — RC2-PART3-forced-synchronous-redraw.**
                // A synchronous `self.redraw(our_id)` is the FINAL statement of
                // this arm (added below, AFTER `self.resize(...)` recomputes the
                // new `drawableSize` AND AFTER the `UiEvent::Resize` dispatch).
                //
                // WHY this is REQUIRED (the corrected RC2 root cause): during a
                // live-resize drag winit's `frameDidChange:` emits
                // `WindowEvent::Resized` SYNCHRONOUSLY per drag step — so this arm
                // (and `self.resize`) runs every step — but NOTHING else on the
                // resize path drives a PAINT, so without this redraw the window
                // holds true scale (RC2 PART 1) yet the newly-exposed margin shows
                // WHITE until the drag settles. The two paths that would otherwise
                // repaint are both dead mid-drag:
                //   1. `request_redraw` is insufficient — winit coalesces it to
                //      drag-END, and a PURE resize never populates `pending_redraw`
                //      anyway (the about_to_wait redraw fan-out only wakes windows
                //      with a dirty widget; a resize marks NO dirty widget).
                //   2. The NSView is LAYER-HOSTING (`setWantsLayer`+`setLayer`), so
                //      AppKit drives NO `drawRect:`/`updateLayer` during the drag —
                //      there is no synchronous draw callback to ride.
                // So `begin_frame`/`end_frame` never run mid-drag ⇒ RC2 PART 2's
                // `presentsWithTransaction` toggle + the `end_frame` sync
                // transactional-present arm never execute. The explicit
                // `self.redraw(our_id)` is the ONLY mid-drag paint: it re-reads
                // `inLiveResize` per frame (true during the drag) ⇒
                // `set_presents_with_transaction(true)` ⇒ `end_frame` takes the
                // sync transactional-present arm ⇒ the new-size frame lands INSIDE
                // AppKit's resize CATransaction with no white gap. This is what
                // ENGAGES RC2 PART 2 — no new Part-2 wiring is added here. (The
                // softbuffer backend gets a benign idempotent extra repaint; the
                // transactional-present branch is gpu-metal-gated.)
                self.resize(our_id, physical);
                #[cfg(target_os = "macos")]
                self.relayout_traffic_lights(our_id);
                let scale = self
                    .owned_windows
                    .get(&our_id)
                    .map(|ow| ow.scale_factor())
                    .unwrap_or(1.0);
                let logical = physical.to_logical::<f32>(scale);
                let resize_event = UiEvent::Resize {
                    new_size: Size {
                        width: logical.width,
                        height: logical.height,
                    },
                };
                // hu-09 — record & replay: a live resize is part of the input
                // trace (env-gated; a captured trace self-describes its window
                // size through these `resize` steps).
                crate::input_trace::record(our_id, &resize_event);
                let _ = self.app.on_event(our_id, &resize_event);
                // RC2-PART3-forced-synchronous-redraw — the only mid-drag paint
                // (see the block above). FINAL statement of the arm: paints the
                // freshly-resized geometry inside AppKit's resize CATransaction.
                self.redraw(our_id);
            }
            other => {
                // SA34: thread scale_factor for physical→logical conversion
                // of mouse positions in event_translate. Falls back to 1.0
                // if the window's gone (close-race window — events for an
                // already-removed window are dropped earlier; this fallback
                // is defensive).
                let scale_factor = self
                    .owned_windows
                    .get(&our_id)
                    .map(|ow| ow.scale_factor() as f32)
                    .unwrap_or(1.0);
                // Record/clear the drag's target window so the batch-boundary
                // flush in `about_to_wait` can dispatch the coalesced
                // FileHovered / FileDrop to the right window (the push-only
                // arms below emit nothing themselves). Factored into the pure
                // `drag_target_action` so the decision is unit-witnessed —
                // a regression that stops recording would silently turn
                // `flush_pending_drops` into a permanent no-op while the
                // whole suite stayed green (re-certification follow-up #1).
                match drag_target_action(&other) {
                    DragTargetAction::Record => self.drag_target_window = Some(our_id),
                    DragTargetAction::Clear => self.drag_target_window = None,
                    DragTargetAction::Keep => {}
                }
                let out = translate(
                    &other,
                    our_id,
                    &self.modifiers,
                    &self.pending_drops,
                    &self.cursor_pos,
                    &self.click_counter,
                    scale_factor,
                );
                // Translation updates position/presence; native sampling can
                // supply coordinates for otherwise positionless entry events.
                if let Some(window) = self.owned_windows.get(&our_id).filter(|_| {
                    !cfg!(target_os = "linux")
                        || !matches!(other, winit::event::WindowEvent::Touch(_))
                }) {
                    if let Some(facts) = crate::pointer::sample(&window.inner)
                        .filter(|_| !self.cursor_pos.is_touch_active(our_id))
                    {
                        self.cursor_pos
                            .observe(our_id, self.native_pointer_stream.apply(our_id, facts));
                    }
                }
                self.app
                    .pointer_facts_changed(our_id, self.cursor_pos.facts(our_id));
                for ev in out.iter() {
                    // A press on a custom title bar, window control or edge is
                    // the window's: the chrome performs it, the app never sees it.
                    if self.chrome_press(event_loop, our_id, ev) {
                        continue;
                    }
                    // hu-09 — record & replay: capture every translated
                    // `UiEvent` (env-gated, zero-cost when unset) BEFORE it is
                    // dispatched, so a live session becomes a headless
                    // `InputTrace`. `ime_trace` recording is a subset of this.
                    crate::input_trace::record(our_id, ev);
                    let result = self.app.on_event(our_id, ev);
                    if matches!(ev, UiEvent::KeyDown { .. }) && result != EventResult::Handled {
                        if let Some(fallback) = &out.shortcut_fallback {
                            crate::input_trace::record(our_id, fallback);
                            let _ = self.app.on_event(our_id, fallback);
                        }
                    }
                }

                // **V02-E — service intermediate frames DURING a continuous input
                // stream.**
                //
                // A dense pointer/scroll gesture keeps the OS input queue
                // non-empty, so winit's `about_to_wait` — the ONLY place the
                // per-window `request_redraw` fan-out lives — is starved until the
                // stream quiesces: without this, geometry (a divider drag, a scroll
                // offset) updates in the model every event but paints only at
                // gesture start/end. This is the pointer/scroll analogue of the
                // `Resized` arm's RC2 forced synchronous redraw, made GENERIC: any
                // event that leaves THIS window owing a paint drives one
                // synchronous frame here — so scroll, row drags, col drags, and any
                // future continuous-gesture widget all render live through ONE
                // mechanism, no per-gesture wiring.
                //
                // PACED to display cadence via `should_service_frame_in_stream` (a
                // pure, unit-witnessed gate): at most one synchronous frame per
                // `IN_STREAM_FRAME_MIN_INTERVAL`, so a 120 Hz+ raw stream coalesces
                // to ~60 fps rather than one frame per raw event. Gated on THIS
                // window's `window_needs_redraw` (the flameflood SSOT), so a window
                // whose own arena is clean is never woken (cross-window isolation
                // preserved) and an at-rest loop never spins — a held-still drag or
                // an ended scroll delivers no further events, and any event that
                // marks no paint fails the gate. The final gesture state still
                // lands through the ordinary quiescence `about_to_wait` redraw when
                // the last event is paced out.
                let since_last = self
                    .last_in_stream_frame
                    .map(|t| std::time::Instant::now().saturating_duration_since(t));
                if should_service_frame_in_stream(
                    self.app.window_needs_redraw(our_id),
                    since_last,
                    IN_STREAM_FRAME_MIN_INTERVAL,
                ) {
                    self.redraw(our_id);
                    self.last_in_stream_frame = Some(std::time::Instant::now());
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        #[cfg(windows)]
        crate::windows::accessibility::pump();
        #[cfg(target_os = "linux")]
        {
            crate::linux::bus::pump_signals();
            crate::linux::terminate::pump();
            if let Some(dark) = crate::linux::appearance::take_pending_theme() {
                for window in self.owned_windows.values() {
                    window.inner.set_theme(Some(if dark {
                        winit::window::Theme::Dark
                    } else {
                        winit::window::Theme::Light
                    }));
                }
            }
        }
        // Drain any pending deferred-creation requests first (P1.13-fix1).
        // `&ActiveEventLoop` is in scope here; this is the canonical safe
        // point for `event_loop.create_window(attrs)` between event
        // batches. User code that called `WindowHandle::open(config)` from
        // inside `App::on_event` saw their pre-allocated id immediately;
        // the OS window appears now (≤ one frame).
        self.drain_pending_windows(event_loop);

        // Drain any programmatic `WindowHandle::close()` requests (ledger
        // #3). Runs AFTER the open drain so a same-burst open materializes
        // before the close exit-gate consults `owned_windows`; the gate
        // also consults OPEN_DEFERRED_QUEUE so a deferred replacement keeps
        // the app alive.
        self.drain_pending_closes(event_loop);

        // svc-07: programmatic minimise / zoom requests (the window menu
        // roles) — after the close drain so an op on a just-closed id is
        // skipped as stale.
        self.drain_pending_window_ops();

        // Flush any coalesced file-drop batch at the end of the event burst
        // (the deterministic flush point — see `flush_pending_drops`).
        self.flush_pending_drops();

        // Native facts only: all widget policy remains in App's framework layer.
        for (id, window) in &self.owned_windows {
            if let Some(facts) = crate::pointer::sample(&window.inner)
                .filter(|_| !self.cursor_pos.is_touch_active(*id))
            {
                self.cursor_pos
                    .observe(*id, self.native_pointer_stream.apply(*id, facts));
                self.app
                    .pointer_facts_changed(*id, self.cursor_pos.facts(*id));
            }
        }
        crate::input_trace::record_update();
        let wake = self.app.about_to_wait();
        if take_os_quit_request() {
            // Linux signals enter the same pre-decision session policy drain.
            request_quit_reason(crate::QuitReason::SessionTermination);
        }

        // Drain an application-requested graceful quit. Placed AFTER
        // `self.app.about_to_wait()` so a quit the app layer requested
        // during that call — e.g. the widget role-drain resolving a
        // `MenuRole::Quit` selection to `request_quit()` — is honored this
        // same frame. If it exits, the control-flow set + redraw fan-out
        // below are moot (winit ignores them once exit is latched).
        self.drain_quit_request(event_loop);

        #[cfg(any(
            all(feature = "gpu-metal", target_os = "macos"),
            all(feature = "gpu-vulkan", windows),
            all(feature = "gpu-graphite", target_os = "linux")
        ))]
        let control_flow = compositor_control_flow(
            wake,
            !self.owned_windows.is_empty()
                && self
                    .owned_windows
                    .values()
                    .all(|w| matches!(w.backend, WindowBackend::Compositor(_)))
                && self
                    .owned_windows
                    .keys()
                    .any(|id| self.app.window_needs_redraw(*id)),
            std::time::Instant::now(),
        );
        #[cfg(not(any(
            all(feature = "gpu-metal", target_os = "macos"),
            all(feature = "gpu-vulkan", windows),
            all(feature = "gpu-graphite", target_os = "linux")
        )))]
        let control_flow = map_next_wake_to_control_flow(wake);
        event_loop.set_control_flow(control_flow);
        // **Flameflood fix — window-scope the redraw fan-out.**
        //
        // `Soon` also wants the next vsync: synchronously request a redraw on
        // the windows that actually owe a frame (so the ARCH §12.4 animation
        // race — a frame lost between "animation started" and "runtime in
        // Poll" — doesn't bite), but ONLY those. Pre-fix this redrew EVERY
        // owned window, so a DevTools-only reactive `Signal::set` (whose dirty
        // widgets live in the DevTools window's arena only) spuriously woke +
        // ticked the inspected MAIN window, which then ran a full unguarded
        // frame and flooded the shared trace ring (ARCH §15.5
        // no-feedback-loop). `window_needs_redraw` (P4.7c Option A) is
        // per-window-attributed: it consults
        // `SignalRuntime::owner_has_pending_paint(window.raw())` — the
        // attributed owed-paint set (HOVER/PRESS/FOCUS + model-mutation
        // repaints route to the owning window via the ambient owner scope),
        // falling back to the explicit global-broadcast wake-all only for a
        // genuinely-unattributable mark — and it ALSO returns `true` for any
        // window with an active animation. So neither real pseudo-state frames
        // nor the §12.4 animation tick regress — we drop ONLY the spurious wake
        // of a window whose own arena is clean and that owes no attributed
        // paint.
        // Route through the SSOT gate (`should_request_redraw`) so the live
        // loop and the headless `advance_live` test driver make the IDENTICAL
        // paint-scheduling decision. Behavior is byte-identical to the prior
        // `if matches!(wake, NextWake::Soon) { … window_needs_redraw … }`:
        // `should_request_redraw` is `matches!(wake, Soon) && needs`, and it is
        // pure, so hoisting the `window_needs_redraw` call into it per window
        // preserves both the Soon-gating AND the per-window short-circuit.
        for (id, ow) in self.owned_windows.iter() {
            #[cfg(any(
                all(feature = "gpu-metal", target_os = "macos"),
                all(feature = "gpu-vulkan", windows),
                all(feature = "gpu-graphite", target_os = "linux")
            ))]
            if matches!(&ow.backend, WindowBackend::Compositor(_)) {
                continue;
            }
            if should_request_redraw(wake, self.app.window_needs_redraw(*id)) {
                ow.inner.request_redraw();
            }
        }
        #[cfg(any(
            all(feature = "gpu-metal", target_os = "macos"),
            all(feature = "gpu-vulkan", windows),
            all(feature = "gpu-graphite", target_os = "linux")
        ))]
        {
            let now = std::time::Instant::now();
            let mut deadline: Option<std::time::Instant> = None;
            for (id, ow) in self.owned_windows.iter_mut() {
                let visible = !(ow.occluded
                    || ow.inner.is_minimized() == Some(true)
                    || ow.inner.is_visible() == Some(false));
                if let WindowBackend::Compositor(state) = &mut ow.backend {
                    let (request, next) = state.poll_frame(
                        now,
                        visible,
                        should_request_redraw(wake, self.app.window_needs_redraw(*id)),
                    );
                    if request {
                        ow.inner.request_redraw();
                    }
                    if let Some(next) = next {
                        deadline = Some(deadline.map_or(next, |old| old.min(next)));
                    }
                }
            }
            if let Some(next) = deadline {
                match event_loop.control_flow() {
                    winit::event_loop::ControlFlow::Poll => (),
                    winit::event_loop::ControlFlow::WaitUntil(old) => event_loop
                        .set_control_flow(winit::event_loop::ControlFlow::WaitUntil(old.min(next))),
                    winit::event_loop::ControlFlow::Wait => {
                        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(next))
                    }
                }
            }
        }
    }

    /// Event loop is exiting — run lifecycle teardown.
    ///
    /// On macOS this deregisters every NSAppearance KVO observer
    /// — the appearance observers are registered on `NSApp`
    /// and write into per-window `Signal<Theme>` cells whose scopes may
    /// already be disposed by the time the loop exits. Detaching them
    /// here — on the main thread, before the process tears down — means
    /// a final OS appearance flip cannot fire `Signal::set` on a dead
    /// slotmap key. Other platforms have no observers to remove (no-op).
    fn exiting(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        crate::macos::appearance::uninstall_observers();
        #[cfg(windows)]
        crate::windows::appearance::uninstall_observers();
        #[cfg(target_os = "linux")]
        crate::linux::appearance::uninstall_observers();
        openapp_style::platform_bridge::clear_appearance_observer_hook();
    }
}

/// RAII cleanup token for the per-thread [`WindowHandle::open`]
/// dispatcher, owned by [`OpenAppHandler`] (see its `dispatcher_guard`
/// field doc for why this is a separate struct rather than a `Drop`
/// impl on the handler itself).
struct DispatcherGuard {
    /// Whether the production dispatcher has been installed on the
    /// current thread (set on the handler's first `Resumed`).
    installed: bool,
}

impl DispatcherGuard {
    fn new() -> Self {
        Self { installed: false }
    }
}

impl Drop for DispatcherGuard {
    /// Clear the per-thread `WindowHandle::open` dispatcher and any
    /// remaining deferred-queue entries when `run_app` returns. Without
    /// this, a subsequent `run_app` (or __test-support install on the same
    /// thread) would see a stale dispatcher whose registry weak-ref
    /// upgrades against a dropped runtime — handles minted before drop
    /// already gracefully no-op via the weak ref, but new
    /// `WindowHandle::open` calls would route into a dead closure.
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        if self.installed {
            OPEN_DISPATCHER.with(|cell| {
                let _ = cell.borrow_mut().take();
            });
            OPEN_DEFERRED_QUEUE.with(|q| q.borrow_mut().clear());
            // Symmetric with the open queue: a `WindowHandle::close()`
            // request still pending when `run_app` returns is meaningless
            // (its target window is gone with the runtime).
            CLOSE_DEFERRED_QUEUE.with(|q| q.borrow_mut().clear());
            WINDOW_OP_QUEUE.with(|q| q.borrow_mut().clear());
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Event-loop wake handle (async-audit-fix 2026-06-10, deficiency A2 wiring)
// ─────────────────────────────────────────────────────────────────────────

/// Process-global wake handle for the running winit event loop.
///
/// Populated exactly once by [`run_app`] (via `EventLoop::create_proxy`)
/// before the loop starts — first-install-wins, matching the
/// single-event-loop-per-process discipline. `Mutex` because winit's
/// `EventLoopProxy` is `Send` on every backend but `Sync` only on some
/// (macOS/iOS yes, Windows no); the lock is uncontended in practice (held
/// only for the duration of one `send_event` call).
///
/// No winit type appears in any public signature — the public surface is
/// the [`wake_event_loop`] free fn.
static EVENT_LOOP_WAKER: OnceLock<Mutex<winit::event_loop::EventLoopProxy<()>>> = OnceLock::new();

/// Wake the running winit event loop from **any** thread.
///
/// This is the runtime's main-thread
/// waker: the `openapp-widget` layer hands this fn to
/// `openapp_async::install_spawner_with_waker`, so every worker-thread
/// `main_thread_post` (after enqueuing — enqueue-before-wake) pings the
/// parked event loop. The woken loop's `about_to_wait` observes the queued
/// work (`openapp_async::has_queued_main_thread_work`) and answers
/// `NextWake::Soon`, scheduling the frame whose top-of-tick drain runs the
/// posted closures (the one-state wake path).
///
/// Implementation: a `()` ping through the winit `EventLoopProxy` minted by
/// [`run_app`]. The `()` user event is consumed by the default no-op
/// `ApplicationHandler::user_event`; its only effect is unparking the loop
/// so `about_to_wait` runs.
///
/// **Quiet no-op** when no event loop is running (headless/test paths drive
/// frames directly — `HeadlessHarness::tick` reaches the same drain) or
/// after the loop has exited (`send_event` returns `EventLoopClosed`,
/// ignored). Cheap, re-entrancy-safe, and callable from the main thread
/// itself — the `install_spawner_with_waker` waker contract.
pub fn wake_event_loop() {
    if let Some(proxy) = EVENT_LOOP_WAKER.get() {
        if let Ok(proxy) = proxy.lock() {
            // EventLoopClosed is the loop-exited terminal state; dropping
            // the ping is correct (there is no frame left to schedule).
            let _ = proxy.send_event(());
        }
    }
}

#[cfg(target_os = "linux")]
thread_local! {
    static EVENT_LOOP_RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(target_os = "linux")]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn event_loop_running() -> bool {
    EVENT_LOOP_RUNNING.with(|running| running.get())
}

#[cfg(target_os = "linux")]
struct LinuxEventLoopGuard;

#[cfg(target_os = "linux")]
impl LinuxEventLoopGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn enter() -> Self {
        EVENT_LOOP_RUNNING.with(|running| running.set(true));
        Self
    }
}

#[cfg(target_os = "linux")]
impl Drop for LinuxEventLoopGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        EVENT_LOOP_RUNNING.with(|running| running.set(false));
    }
}

// Application quit requests are pre-decision and retain their source reason.
thread_local! {
    static QUIT_REQUESTED: Cell<bool> = const { Cell::new(false) };
    static QUIT_REASON: Cell<crate::QuitReason> = const { Cell::new(crate::QuitReason::Command) };
    static OS_QUIT_REQUESTED: Cell<bool> = const { Cell::new(false) };
}

/// Request a policy-gated application command quit on the next event-loop turn.
/// Cancellation consumes this attempt with windows alive. After confirming or
/// saving, request quit again; the fresh attempt consults the policy again.
/// Repeated pending requests coalesce. Every committed exit retires windows
/// through App::on_window_close and canonical native teardown before final cleanup.
pub fn request_quit() {
    request_quit_reason(crate::QuitReason::Command);
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn request_quit_reason(reason: crate::QuitReason) {
    QUIT_REASON.with(|r| r.set(reason));
    QUIT_REQUESTED.with(|q| q.set(true));
    wake_event_loop();
}
/// Whether a framework quit request is queued for the next event-loop drain.
/// [`request_quit`] sets this state; the app policy decides before any windows are retired.
#[cfg_attr(debug_assertions, inline(never))]
pub fn quit_requested() -> bool {
    QUIT_REQUESTED.with(Cell::get)
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn clear_quit_requests() {
    QUIT_REQUESTED.with(|q| q.set(false));
    OS_QUIT_REQUESTED.with(|q| q.set(false));
}
#[cfg_attr(debug_assertions, inline(never))]
fn take_quit_request() -> bool {
    QUIT_REQUESTED.with(|q| q.replace(false))
}
#[cfg_attr(debug_assertions, inline(never))]
fn quit_reason() -> crate::QuitReason {
    QUIT_REASON.with(Cell::get)
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_quit_request_for_test() {
    QUIT_REQUESTED.with(|q| q.set(false));
    QUIT_REASON.with(|r| r.set(crate::QuitReason::Command));
}
/// Inject a pre-decision OS session attempt into the event-loop drain.
#[cfg(any(test, feature = "__test-support"))]
pub fn request_os_quit_for_test() {
    OS_QUIT_REQUESTED.with(|q| q.set(true));
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_os_quit_request_for_test() {
    OS_QUIT_REQUESTED.with(|q| q.set(false));
}
#[cfg(target_os = "linux")]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn request_os_quit() {
    OS_QUIT_REQUESTED.with(|q| q.set(true));
    wake_event_loop();
}
#[cfg_attr(debug_assertions, inline(never))]
fn take_os_quit_request() -> bool {
    OS_QUIT_REQUESTED.with(|q| q.replace(false))
}

/// AppKit quit is synchronous: allowed requests finish actual window teardown
/// and final cleanup before NSTerminateNow; veto returns NSTerminateCancel.
/// NEVER return NSTerminateLater: its nested _shouldTerminate run loop cannot
/// be unwound by winit's NSApplication stop: (the G121 hang regression).
#[cfg(target_os = "macos")]
extern "C" fn should_terminate_imp(
    _this: *mut objc2::runtime::AnyObject,
    _cmd: objc2::runtime::Sel,
    _sender: *mut objc2::runtime::AnyObject,
) -> objc2_app_kit::NSApplicationTerminateReply {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::quit::native_request(crate::quit::NativeRequest::Immediate(
            current_native_quit_reason(),
        ))
    }))
    .unwrap_or(false)
    {
        objc2_app_kit::NSApplicationTerminateReply::NSTerminateNow
    } else {
        objc2_app_kit::NSApplicationTerminateReply::NSTerminateCancel
    }
}

/// Read optional native quit metadata while AppKit is handling the quit event.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // ObjC messages follow the same descriptor contract as open-doc events.
fn current_native_quit_reason() -> crate::QuitReason {
    use objc2::msg_send;
    use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};
    debug_assert!(
        objc2_foundation::MainThreadMarker::new().is_some(),
        "native quit requires the AppKit main thread"
    );
    // TESTED-BY: openapp-widget::native_window_macos::appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running
    // SAFETY: AppKit invokes this on its main thread while handling termination.
    // Foundation forbids retaining/mutating currentAppleEvent. Borrow its pointer
    // only during this callback; child descriptors may be retained for the read.
    unsafe {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        let event: *const NSAppleEventDescriptor = msg_send![&*manager, currentAppleEvent];
        event
            .as_ref()
            .map(quit_event_reason)
            .unwrap_or(crate::QuitReason::Command)
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // Local retained Apple-event descriptors, no handler pointer or global AppKit mutation.
fn quit_event_reason(event: &objc2_foundation::NSAppleEventDescriptor) -> crate::QuitReason {
    use objc2::rc::Retained;
    use objc2::{msg_send, msg_send_id};
    use objc2_foundation::NSAppleEventDescriptor;
    // TESTED-BY: openapp-platform::app::native_quit_descriptors_read_enum_attributes_and_optional_parameters
    // SAFETY: this descriptor remains valid for the full read; retained child
    // descriptors remain alive, and all selector argument widths match the SDK.
    let code = unsafe {
        let event_id: u32 = msg_send![event, eventID];
        let event_class: u32 = msg_send![event, eventClass];
        if event_class != u32::from_be_bytes(*b"aevt") || event_id != u32::from_be_bytes(*b"quit") {
            return crate::QuitReason::Command;
        }
        let keyword = u32::from_be_bytes(*b"why?");
        let attribute: Option<Retained<NSAppleEventDescriptor>> =
            msg_send_id![event, attributeDescriptorForKeyword: keyword];
        let reason = attribute.or_else(|| {
            let parameter: Option<Retained<NSAppleEventDescriptor>> =
                msg_send_id![event, paramDescriptorForKeyword: keyword];
            parameter
        });
        reason.map(|reason| reason.enumCodeValue())
    };
    crate::quit::apple_event_reason(code)
}

/// CLASS E (E3) — install [`should_terminate_imp`] as
/// `applicationShouldTerminate:` on winit's live NSApp delegate class.
///
/// winit owns the single NSApp delegate slot; OpenApp must never
/// `setDelegate:`. winit's `WinitApplicationDelegate` does not implement
/// `applicationShouldTerminate:`, so we add the method to its CLASS via the
/// Objective-C runtime (the delegate object is untouched). Idempotent and
/// guarded: a no-op when there is no delegate yet, when the class already
/// responds (a second `resumed`, or a future winit that learns the method),
/// or when the class cannot be resolved.
///
/// SAFETY-critical detail: the method type encoding is built from objc2's
/// `Encode` impls, never hand-typed, so the NSUInteger return width matches
/// the platform ABI.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // objc runtime FFI (delegate lookup + class_addMethod); module is otherwise deny(unsafe_code)
fn install_should_terminate_delegate(mtm: objc2_foundation::MainThreadMarker) {
    use objc2::runtime::{AnyClass, AnyObject, Sel};
    use objc2::{sel, Encode};

    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    // TESTED-BY: openapp-widget::native_window_macos::appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running
    // SAFETY: main-thread marker held; `delegate` returns winit's delegate
    // (installed in `EventLoop::new`). We use it only as the "winit is up"
    // signal; the class is resolved by name below.
    let has_delegate = unsafe { app.delegate() }.is_some();
    if !has_delegate {
        return;
    }
    let sel = sel!(applicationShouldTerminate:);
    // winit's delegate class (pinned winit 0.30; a future rename resolves to
    // `None` here and the interception simply no-ops — the source-presence
    // witness still holds and an AppKit smoke would catch the regression).
    let Some(cls) = AnyClass::get("WinitApplicationDelegate") else {
        return;
    };
    if cls.responds_to(sel) {
        return;
    }

    // `(id self, SEL _cmd, id sender) -> NSUInteger` — widths from `Encode`.
    let types = std::ffi::CString::new(format!(
        "{}{}{}{}",
        <objc2_app_kit::NSApplicationTerminateReply as Encode>::ENCODING,
        <*mut AnyObject as Encode>::ENCODING,
        <Sel as Encode>::ENCODING,
        <*mut AnyObject as Encode>::ENCODING,
    ))
    .expect("objc type encoding has no interior NUL");

    let imp: extern "C" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
    ) -> objc2_app_kit::NSApplicationTerminateReply = should_terminate_imp;

    // TESTED-BY: openapp-widget::native_window_macos::appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running
    // SAFETY: `cls` is winit's live delegate class; `sel` is the AppKit
    // selector; `imp` has exactly the `(id, SEL, id) -> NSUInteger` signature
    // `applicationShouldTerminate:` requires; `types` encodes that signature.
    // `class_addMethod` copies nothing that outlives `imp` (a `'static` fn) and
    // returns NO only when the method already exists (guarded by `responds_to`
    // above). We ignore the return: a NO would mean an idempotent re-add.
    unsafe {
        objc2::ffi::class_addMethod(
            cls as *const AnyClass as *mut objc2::ffi::objc_class,
            sel.as_ptr(),
            Some(std::mem::transmute::<
                extern "C" fn(
                    *mut AnyObject,
                    Sel,
                    *mut AnyObject,
                ) -> objc2_app_kit::NSApplicationTerminateReply,
                unsafe extern "C" fn(),
            >(imp)),
            types.as_ptr(),
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// P3.3.2b D2×L7 panic-name pin — EventLoop init failure (FD exhaustion)
// ─────────────────────────────────────────────────────────────────────────

/// Canonical named-substring for the EventLoop construction failure
/// mode. The diagnostic test at
/// `crates/openapp-platform/tests/misc_4/seam_d2_l7_eventloop_init_panic_name.rs`
/// pins this exact literal — changing it means changing that test too.
///
/// The named-substring convention is "PascalCase failure-mode
/// nickname", here specialized for the FD-exhaustion arm.
/// Public so the diagnostic test at
/// `tests/seam_d2_l7_eventloop_init_panic_name.rs` can `assert_eq!` it
/// against the verbatim literal `"EventLoopInit"` (Tier-4 pin). Public
/// visibility is harmless — the constant is a string literal with no
/// runtime cost; downstream consumers may also grep against it.
pub const EVENT_LOOP_INIT_PANIC_SUBSTRING: &str = "EventLoopInit";

/// Format a named, actionable `PlatformError::WindowCreation` for an
/// EventLoop construction failure (the FD-exhaustion arm).
///
/// **What this helper does.** `winit::event_loop::EventLoop::builder().build()`
/// fails for a small set of reasons; on Unix the canonical one is FD
/// exhaustion (the EPOLL / KQueue file-descriptor allocation inside
/// winit fails because the process has hit `RLIMIT_NOFILE`). The raw
/// `EventLoopError` carries the upstream cause but no remediation hint;
/// this helper attaches both the canonical
/// [`EVENT_LOOP_INIT_PANIC_SUBSTRING`] CONTRACT PIN substring (so
/// `grep "EventLoopInit"` over a user crash report unambiguously
/// identifies the failure mode) and a remediation hint ("raise
/// `ulimit -n`" / "close FD-leaking child processes").
///
/// **Why this is a `map_err` and not a panic.** The single-event-loop
/// discipline forbids defensive panics in `run_app`'s
/// startup path. The runloop must surface the failure as a typed
/// `PlatformError` so the caller (the user's `main()`) can decide
/// whether to retry, fall back, or abort. The DIAGNOSTIC test pins the
/// substring shape via the sibling
/// `require_event_loop_construction_succeeded` helper which DOES
/// panic — that helper is gated behind `#[cfg(any(test, feature =
/// "__test-support"))]` so the production runloop never reaches it.
///
/// **Production caller.** This helper is invoked from
/// [`run_app`] on every `EventLoop::builder().build()` failure — see
/// the call site at the `name_event_loop_init_failure(&e)` mapping
/// just below the `winit::event_loop::EventLoop::builder()` block.
pub fn name_event_loop_init_failure(cause: &dyn core::fmt::Display) -> PlatformError {
    let cause = cause.to_string();
    let message = if names_missing_display_server(&cause) {
        // Linux-port lplat-20: winit's "no display" errors used to be
        // reported as FD exhaustion, which sent the reader to `ulimit`.
        format!(
            "EventLoopInit: winit::event_loop::EventLoop::builder().build() \
             failed (D2×L7 P3.3.2b). Upstream cause: {cause}. Likely \
             cause: no display server. Remediation: set DISPLAY (X11) or \
             WAYLAND_DISPLAY (Wayland); headless, run under `xvfb-run -a` or \
             a `weston --backend=headless` compositor. (A Wayland socket \
             path longer than 108 bytes is unreachable too.)"
        )
    } else {
        format!(
            "EventLoopInit: winit::event_loop::EventLoop::builder().build() \
             failed (D2×L7 P3.3.2b). Upstream cause: {cause}. Likely \
             cause: FD exhaustion (process hit RLIMIT_NOFILE). \
             Remediation: raise the process FD limit (`ulimit -n` on \
             Unix; equivalent shell-builtin on Windows), close any \
             FD-leaking child processes, or restart the host shell. \
             Other causes: display-server unreachable (Wayland/X11 \
             socket gone; macOS WindowServer not booted)."
        )
    };
    PlatformError::WindowCreation {
        backend: "winit",
        message,
    }
}

/// Whether winit's event-loop error says no display server was reachable
/// (Linux: neither a Wayland compositor nor an X server), rather than an
/// OS resource failure.
fn names_missing_display_server(cause: &str) -> bool {
    [
        "WAYLAND_DISPLAY",
        "wayland compositor",
        "failed to open display",
        "XOpenDisplay",
        "DISPLAY is set",
    ]
    .iter()
    .any(|needle| cause.contains(needle))
}

/// Whether [`run_app`] may build its event loop off the process main thread.
/// winit refuses that on Linux and Windows unless the builder sets
/// `with_any_thread`; the one in-process real-window test runs on a libtest
/// worker thread. Exists only in __test-support builds, so production code
/// cannot contain the opt-in.
#[cfg(all(any(target_os = "linux", windows), feature = "__test-support"))]
static EVENT_LOOP_ANY_THREAD_FOR_TEST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Let [`run_app`] / [`run_app_pumped`] build their winit loops off the main thread on Linux or
/// Windows (__test-support only). For a real-window test on a libtest worker
/// thread; production apps always run on the main thread.
#[cfg(all(any(target_os = "linux", windows), feature = "__test-support"))]
pub fn allow_event_loop_off_main_thread_for_test() {
    EVENT_LOOP_ANY_THREAD_FOR_TEST.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(all(any(target_os = "linux", windows), feature = "__test-support"))]
fn configure_test_event_loop_thread<T: 'static>(
    builder: &mut winit::event_loop::EventLoopBuilder<T>,
) {
    if !EVENT_LOOP_ANY_THREAD_FOR_TEST.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    #[cfg(all(target_os = "linux", feature = "__test-support"))]
    {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_any_thread(true);
    }
    #[cfg(all(windows, feature = "__test-support"))]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_any_thread(true);
    }
}

/// Diagnostic helper that converts a `Result<T, E>` from
/// `EventLoop::builder().build()` into either `T` or a NAMED panic
/// pinning the [`EVENT_LOOP_INIT_PANIC_SUBSTRING`] substring.
///
/// **Test-only.** The sibling [`name_event_loop_init_failure`] is the
/// production path (returns a `PlatformError`); this helper is the
/// diagnostic CONTRACT PIN that the
/// `seam_d2_l7_eventloop_init_panic_name.rs` test invokes with a
/// synthetic `Err` to verify the named-substring shape is preserved
/// across refactors.
///
/// **Why this is `cfg(any(test, feature = "__test-support"))`.** There
/// are no defensive panics in the runloop, so the production
/// runloop never reaches this helper. The `#[cfg]` gate guarantees
/// the panic site cannot accidentally appear in a release binary —
/// `nm`-grepping a `--release` build for `EventLoopInit` yields zero
/// hits.
///
/// **Cross-test isolation (Pitfall 5).** The helper takes its
/// `Result` argument by value; there's no shared static / thread-local
/// flag. Each `#[test]` constructs its own synthetic `Err` and invokes
/// the helper directly — no cross-test contamination is possible.
///
/// **Panic-payload shape.** On `Err`, the helper invokes
/// [`name_event_loop_init_failure`] to format the message + then
/// `panic!`s with that message. The
/// [`EVENT_LOOP_INIT_PANIC_SUBSTRING`] literal appears verbatim in
/// the payload via the `name_event_loop_init_failure` formatting.
#[cfg(any(test, feature = "__test-support"))]
pub fn require_event_loop_construction_succeeded<T, E>(result: Result<T, E>) -> T
where
    E: core::fmt::Display,
{
    match result {
        Ok(t) => t,
        Err(e) => {
            let err = name_event_loop_init_failure(&e);
            // `PlatformError::Display` includes the message verbatim; the
            // panic payload therefore carries the
            // `EVENT_LOOP_INIT_PANIC_SUBSTRING` substring.
            panic!("{err}");
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// D2 × L7 P3.3.2c — Monitor-swap failure-mode named-panic CONTRACT PIN
// ─────────────────────────────────────────────────────────────────────────
//
// Sibling of the P3.3.2a (NSApp construction) + P3.3.2b (EventLoop init)
// arms. Closes the D2×L7 cell verdict from ◐ Partial → ✓ Covered when this
// commit lands (3/3 of the failure-mode trio per the P3.3.2 umbrella's
// binding contract).
//
// **Failure mode covered.** A monitor / display hot-swap during runtime
// (cable yanked, display sleep / wake, macOS Spaces transition, multi-
// monitor disconnect, a Hyper-V GPU passthrough flap on Windows) can
// produce a follow-on softbuffer / surface resize that fails with a
// platform error. Today the OpenAppHandler::resize path `log::warn!`s
// and proceeds (no panic — ARCH §13.1 forbids defensive panics in the
// runloop). The DIAGNOSTIC arm here pins a named-substring panic shape
// for test injection; the PRODUCTION arm wraps the surface-resize error
// in a `PlatformError::WindowCreation` carrying the canonical
// [`MONITOR_SWAP_PANIC_SUBSTRING`] tag plus an actionable remediation
// enumeration. Test-only callers exercise the substring shape; the
// production caller (in `resize`) is the AP#11 BINDING wiring.

/// Canonical named-panic substring for the monitor-swap failure
/// mode. The diagnostic test at
/// `crates/openapp-platform/tests/misc_4/seam_d2_l7_monitor_swap_panic_catch.rs`
/// pins this exact literal — changing it means changing that test too.
///
/// The named-substring convention is "PascalCase failure-mode
/// nickname" — the same shape as the `"EventLoopInit"` substring,
/// specialized for the monitor-swap arm. Public so the diagnostic test can `assert_eq!` it
/// against the verbatim literal `"MonitorSwap"` (Tier-4 pin).
pub const MONITOR_SWAP_PANIC_SUBSTRING: &str = "MonitorSwap";

/// Format a named, actionable `PlatformError::WindowCreation` for a
/// monitor-swap follow-on failure (the surface-resize-after-display-
/// change arm).
///
/// **What this helper does.** A monitor / display hot-swap can produce
/// a downstream `softbuffer::SoftBufferError` when the surface tries to
/// re-resize against the new monitor's logical-to-physical conversion;
/// similar failures arise from the winit monitor-list cache going
/// stale across a macOS Spaces transition or a multi-display
/// disconnect. The raw upstream error carries the cause but no
/// remediation hint; this helper attaches both the canonical
/// [`MONITOR_SWAP_PANIC_SUBSTRING`] CONTRACT PIN substring (so
/// `grep "MonitorSwap"` over a user crash report unambiguously
/// identifies the failure mode) and a remediation enumeration ("re-plug
/// the affected display", "force a window re-create via Cmd+W /
/// Cmd+N", "clear stale-monitor-list state via app restart").
///
/// **Why this is a `map_err` and not a panic.** The single-event-loop
/// discipline forbids defensive panics in the runloop.
/// The production `resize` path currently `log::warn!`s; an enhanced
/// future path may surface the typed error to the caller. The
/// DIAGNOSTIC test pins the substring shape via the sibling
/// `require_monitor_swap_succeeded` helper which DOES panic — that
/// helper is gated behind `#[cfg(any(test, feature = "__test-support"))]`
/// so the production runloop never reaches it.
///
/// **Production caller.** This helper is invoked from
/// `OpenAppHandler::resize`'s `softbuffer::Surface::resize` failure
/// path — see the call site in the `if let Err(e) = ow.surface.resize`
/// branch. The `log::warn!` is upgraded to log the named, actionable
/// message produced by this helper so a user crash log carries the
/// canonical substring even when the production path stays
/// non-panicking.
pub fn name_monitor_swap_failure(cause: &dyn core::fmt::Display) -> PlatformError {
    PlatformError::WindowCreation {
        backend: "softbuffer",
        message: format!(
            "MonitorSwap: surface re-resize after a display / monitor \
             hot-swap failed (D2×L7 P3.3.2c). Upstream cause: {cause}. \
             Likely cause: monitor / display hot-swap during runtime \
             (cable yanked, display sleep/wake, macOS Spaces transition, \
             multi-monitor disconnect) left the winit monitor-list cache \
             or softbuffer surface in a stale state. Remediation: re-plug \
             the affected display, force a window re-create (Cmd+W / \
             Cmd+N), or restart the app to clear stale monitor-list \
             state. Other causes: GPU-driver flap (Hyper-V passthrough, \
             eGPU hot-unplug); Wayland output gone away."
        ),
    }
}

/// Diagnostic helper that converts a `Result<T, E>` from a monitor-
/// swap follow-on operation into either `T` or a NAMED panic pinning
/// the [`MONITOR_SWAP_PANIC_SUBSTRING`] substring.
///
/// **Test-only.** The sibling [`name_monitor_swap_failure`] is the
/// production path (returns a `PlatformError`); this helper is the
/// diagnostic CONTRACT PIN that the
/// `seam_d2_l7_monitor_swap_panic_catch.rs` test invokes with a
/// synthetic `Err` to verify the named-substring shape is preserved
/// across refactors.
///
/// **Why this is `cfg(any(test, feature = "__test-support"))`.** There
/// are no defensive panics in the runloop, so the production
/// runloop never reaches this helper. The `#[cfg]` gate guarantees
/// the panic site cannot accidentally appear in a release binary —
/// `nm`-grepping a `--release` build for `MonitorSwap` yields zero
/// hits.
///
/// **Cross-test isolation (Pitfall 5).** The helper takes its
/// `Result` argument by value; there's no shared static / thread-local
/// flag. Each `#[test]` constructs its own synthetic `Err` and invokes
/// the helper directly — no cross-test contamination is possible.
///
/// **Panic-payload shape.** On `Err`, the helper invokes
/// [`name_monitor_swap_failure`] to format the message + then
/// `panic!`s with that message. The
/// [`MONITOR_SWAP_PANIC_SUBSTRING`] literal appears verbatim in the
/// payload via the `name_monitor_swap_failure` formatting.
#[cfg(any(test, feature = "__test-support"))]
pub fn require_monitor_swap_succeeded<T, E>(result: Result<T, E>) -> T
where
    E: core::fmt::Display,
{
    match result {
        Ok(t) => t,
        Err(e) => {
            let err = name_monitor_swap_failure(&e);
            // `PlatformError::Display` includes the message verbatim; the
            // panic payload therefore carries the
            // `MONITOR_SWAP_PANIC_SUBSTRING` substring.
            panic!("{err}");
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// P3.3.12b D12×L7 — NSApp activation-policy disposition helper
// ─────────────────────────────────────────────────────────────────────────

/// Canonical name of the env-var gate that flips the macOS NSApp
/// activation policy from `.Regular` (production direct invocation)
/// to `.Accessory` (subprocess test runs).
///
/// **Why this is a public const.** Two production call sites read this
/// var: `OpenAppHandler::build_attributes` (per-window `with_active`
/// gate) AND [`run_app`] (NSApp `with_activation_policy` gate). Both
/// route through [`use_accessory_activation_policy`] so the gate lives
/// in ONE place. The seam test at
/// `tests/seam_d12_l7_macos_platform_edge_cases.rs` pins the literal
/// against this const (Tier-4 pin — a future maker who renames the
/// env-var fails the test RED before shipping).
///
/// The env-var was chosen because
/// the `scripts/example_smoke.py` gate leg sets it per spawn for
/// frame-dump test binaries (the path where Spaces-yank causes user
/// pain); interactive `cargo run -p <example>` invocations never set
/// it. The two paths share the same disposition by construction.
pub const ACCESSORY_ACTIVATION_POLICY_ENV_VAR: &str = "OPENAPP_DUMP_FRAME";

/// Returns `true` when the runtime should route through the macOS
/// `.Accessory` NSApp activation policy (no Dock icon, no Spaces yank,
/// no aggressive activation — but windows still render). Returns
/// `false` when the runtime should route through `.Regular` (default;
/// production direct invocations).
///
/// **Disposition.** The decision is purely a function of
/// [`ACCESSORY_ACTIVATION_POLICY_ENV_VAR`] presence — any value (even
/// empty) flips to `.Accessory`, at both the window and the NSApp layer:
/// the test harness `OPENAPP_DUMP_FRAME=/path/to.png` invocations
/// take `.Accessory`; interactive `cargo run -p <example>` never sets
/// the var and takes `.Regular`.
///
/// **Production callers.**
///
/// 1. `OpenAppHandler::build_attributes` — when `true`, attaches
///    `WindowAttributes::with_active(false)` so the NEW WINDOW does
///    not become key (winit translates to `NSWindow.orderFront(_:)`
///    instead of `makeKeyAndOrderFront(_:)`).
/// 2. [`run_app`] — when `true` AND `cfg(target_os = "macos")`, calls
///    `EventLoopBuilder::with_activation_policy(.Accessory)` so the
///    NSApp does not foreground / pull the user out of fullscreen
///    Spaces.
///
/// The two production calls are complementary: window-level gate
/// (#1) handles per-NSWindow key-status; NSApp-level gate (#2)
/// handles the application-level activation policy. Both share this
/// helper's disposition.
///
/// **Cross-OS shape.** The helper is target-OS-agnostic so the L7
/// seam test compiles on Linux CI; the macOS-only NSApp call is
/// gated separately inside `run_app`. The helper itself returns
/// `false` on non-macOS hosts only insofar as the gating env-var is
/// typically unset there; the function's return value is purely a
/// reflection of the env-var.
pub fn use_accessory_activation_policy() -> bool {
    openapp_env::configured(ACCESSORY_ACTIVATION_POLICY_ENV_VAR)
}

// ─────────────────────────────────────────────────────────────────────────
// run_app — the program's main body for OpenApp-built apps
// ─────────────────────────────────────────────────────────────────────────

/// Windows main-thread init: runs on the winit thread right after
/// the event loop is built and BEFORE the first window.
///
/// * The message window — a failure is logged, not fatal (the
///   dependent services degrade loudly).
/// * The main thread becomes an STA via `com::ensure_main_sta`;
///   `OleInitialize`, which winit calls at window creation, accepts only
///   that mode, so a refusal here is returned as the app's startup error
///   instead of surfacing as winit's panic at the first window.
#[cfg(windows)]
fn windows_main_thread_init() -> Result<(), PlatformError> {
    let mw = crate::windows::message_window::install()?;
    log::info!(
        "[svc-03] session message window ready: hwnd {:#x}",
        mw.hwnd()
    );
    crate::windows::com::ensure_main_sta()?;
    crate::windows::accessibility::on_main_sta_ready();
    Ok(())
}

/// Run the app. This is the program's `main` body for OpenApp-built
/// apps. Returns on normal app exit (last window closed) or on
/// platform error.
///
/// **Main thread:** must be called from the main thread. On macOS winit's
/// `EventLoop::new` panics otherwise, and its panic message is the
/// diagnostic.
///
/// Opens the app's own window from `config`; further windows open through
/// [`WindowHandle::open`](crate::WindowHandle::open).
///
/// **macOS, memory:** unless the process was started with
/// `MallocSpaceEfficient` set, this first replaces the process with itself
/// in the system allocator's space-efficient mode, which returns freed
/// memory to the system instead of keeping it. The process id, arguments
/// and standard streams are kept, but the program starts over, so whatever
/// `main` did before this call happens a second time. Set
/// `OPENAPP_COMPACT_MEMORY=0` to keep the process as it was started.
pub fn run_app<A: App>(config: WindowConfig, app: A) -> Result<(), PlatformError> {
    #[cfg(all(target_os = "macos", not(test)))]
    crate::macos::compact_memory::relaunch();
    let mut handler = QuitHandler::new(app, config);
    #[cfg(windows)]
    handler.inner.borrow_mut().prepare_initial_identity()?;
    // Every host scans its cold-start argv (a terminal launch such as
    // `my-app notes://x`); documents LaunchServices opens arrive by Apple
    // Event, and its argv carries none, so nothing is delivered twice.
    crate::launch_routes::push_launch_args(std::env::args_os());
    // Register the cross-crate NSAppearance KVO observer hook on
    // macOS so any `Theme::system_signal()` (for example one passed to
    // `WidgetApp::theme(Theme::system_signal())`) auto-follows OS
    // Appearance changes.
    // Signals constructed BEFORE this point are drained from the
    // `openapp_style::platform_bridge::PENDING_SIGNALS` queue atomically.
    // No-op on non-macOS (the bridge module's static state stays
    // empty; the `cfg(target_os = "macos")` arm in
    // `Theme::system_signal()` never fires).
    #[cfg(target_os = "macos")]
    crate::macos::appearance::register_appearance_observer_hook();
    // plat-05: the Windows twin — registry reader + ThemeChanged fan-out.
    #[cfg(windows)]
    crate::windows::appearance::register_appearance_observer_hook();
    #[cfg(target_os = "linux")]
    crate::linux::appearance::register_appearance_observer_hook();

    // P3.3.polish-fix1: macOS NSApp activation-policy gating.
    //
    // The prior polish commit `27233e5` added
    // `WindowAttributes::with_active(false)` to `build_attributes`,
    // which controls per-NSWindow key-status (winit translates to
    // `NSWindow.orderFront(_:)` instead of `makeKeyAndOrderFront(_:)`
    // on macOS). That stops the WINDOW from becoming key — i.e., the
    // user's keyboard focus stays with whatever app was previously
    // focused.
    //
    // However, `with_active(false)` does NOT touch
    // `NSApplicationActivationPolicy`. On first window creation,
    // NSApp activates per its default `.regular` policy: Dock icon
    // appears, the app foregrounds, and on macOS with multiple Spaces
    // the user may be yanked OUT of a fullscreen Space. The user
    // confirmed post-`27233e5` that subprocess-spawned test binaries
    // (the example smoke, now `scripts/example_smoke.py` — w5-69 — which
    // sets `OPENAPP_DUMP_FRAME`
    // per spawn) STILL pop windows over their fullscreen workspace
    // despite the per-window fix — because the gap is at the NSApp
    // layer, not the NSWindow layer.
    //
    // `EventLoopBuilder::with_activation_policy(.Accessory)` closes
    // that gap. `.Accessory` is the menu-bar-style policy: no Dock
    // icon, no Spaces yank, no aggressive activation — but windows
    // still render (so the frame-dump path remains live). `.Regular`
    // (the default) is preserved for production direct invocations
    // because the env-var gate matches `27233e5`'s gate exactly:
    // `OPENAPP_DUMP_FRAME` is only set by the test harness, never
    // by interactive users. The two fixes are complementary; both
    // remain in place.
    //
    // Manual smoke is the BINDING acceptance witness (per card-spec
    // pitfall (e)): the staff engineer runs the demo-apps smoke from
    // a fullscreen Space and confirms no Space-switch occurs.
    // Mechanical CI cannot witness the user-observable Space yank.
    let event_loop = {
        let mut builder = winit::event_loop::EventLoop::builder();
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            // P3.3.12b D12×L7: routed through the shared helper so the
            // disposition is consistent with `build_attributes`'s
            // `with_active(false)` gate. The seam test at
            // `tests/seam_d12_l7_macos_platform_edge_cases.rs` pins both
            // arms in one place.
            if use_accessory_activation_policy() {
                builder.with_activation_policy(ActivationPolicy::Accessory);
            }
        }
        #[cfg(all(any(target_os = "linux", windows), feature = "__test-support"))]
        configure_test_event_loop_thread(&mut builder);
        // P3.3.2b D2×L7: route the construction failure through the
        // named-diagnostic helper so the resulting PlatformError carries
        // the canonical `"EventLoopInit"` substring + FD-exhaustion
        // remediation hint. The helper is the AP#11 BINDING production
        // caller for `name_event_loop_init_failure`; the diagnostic test
        // at `tests/seam_d2_l7_eventloop_init_panic_name.rs` pins the
        // panic shape via the `require_event_loop_construction_succeeded`
        // sibling.
        builder
            .build()
            .map_err(|e| name_event_loop_init_failure(&e))?
    };

    // Windows-port Wave 2 (svc-03 / WIN-MSGWIN + svc-04 / COM): the hidden
    // top-level message window the Windows service backends share for
    // broadcasts, and the main-thread STA. Both HERE — on the winit thread,
    // after the loop exists, before the first window — so the WndProc runs
    // inside winit's own PeekMessageW/DispatchMessageW pump (every reactive
    // write lands on the main thread) and winit's OleInitialize at window
    // creation finds a compatible apartment. See `windows_main_thread_init`.
    #[cfg(windows)]
    windows_main_thread_init()?;

    // p5ps-14: register the OpenApp-owned NSAppleEventManager `kAEGetURL` Apple
    // Event handler — the inbound-URL deep-link route. This registers on the
    // shared NSAppleEventManager and DOES NOT call `NSApp.setDelegate`: winit
    // already installed its own NSApplicationDelegate inside `EventLoop::new()`
    // (above, in `builder.build()`), and `setDelegate:` is a single-slot setter,
    // so replacing it would clobber winit's `applicationDidFinishLaunching:`
    // launch bootstrap (is_launched / activation-policy / dispatch_init_events).
    // The Apple-Event manager is independent of the delegate slot, so winit's
    // delegate stays installed and intact. Lands HERE (after the `EventLoop` is
    // built, so winit's delegate already exists, the NSApp singleton is live, and
    // a `MainThreadMarker` is resolvable; before the waker mint + `run_app` takes
    // the main thread), mirroring how `register_appearance_observer_hook()` sits
    // at the top of this fn. The handler reads each delivered URL string and feeds
    // the parsed `url::Url` to the deep-link sink the consumer bridge (p5ps-15)
    // registers via `url_apple_event::register_deep_link_sink`. No-op on
    // non-macOS. The build-failure `?` above short-circuits BEFORE this, so the
    // handler is never installed on the EventLoop-init error path.
    #[cfg(target_os = "macos")]
    crate::macos::url_apple_event::install_url_apple_event_handler();

    // K6 (Chip A): register the OpenApp-owned NSAppleEventManager
    // `kAEOpenDocuments` Apple Event handler — the inbound "open document(s)"
    // route (Finder double-click, `open doc.cow`, Dock "Open With"). Same siting
    // rationale + delegate-slot independence as the `kAEGetURL` install directly
    // above (registers on the shared NSAppleEventManager, DOES NOT call
    // `NSApp.setDelegate` — winit owns the single delegate slot). The handler
    // parses each event's document descriptor into an ordered `Vec<PathBuf>` and
    // feeds it to the open-documents sink the consumer bridge
    // (`WidgetApp::on_open_documents`) registers via
    // `open_documents_apple_event::register_open_documents_sink`. No-op on
    // non-macOS. The build-failure `?` above short-circuits BEFORE this.
    #[cfg(target_os = "macos")]
    crate::macos::open_documents_apple_event::install_open_documents_apple_event_handler();

    // P4.27a-macos: install the production `NSEvent` global+local hotkey
    // monitor so registered hotkeys (v0.1: Cmd+Shift+I → DevTools) ACTUALLY
    // fire — including the out-of-app path a global monitor provides. Runs
    // HERE (main thread; `EventLoop` built so the `NSApp` singleton is live
    // and a `MainThreadMarker` resolves), mirroring the appearance-observer /
    // Apple-Event installs above. Self-gating + idempotent: no-op unless a
    // DevTools hotkey action was armed (via `openapp_devtools::install_devtools`,
    // which the user calls BEFORE `run_app` — see `examples/widget-showcase`),
    // and a no-op if a service is already installed. No-op on non-macOS. See
    // `crate::hotkey_service::install_system_hotkey_service`.
    crate::hotkey_service::install_system_hotkey_service();

    // Async-audit-fix 2026-06-10 (deficiency A2 wiring): mint the
    // cross-thread wake handle BEFORE the loop starts so the waker the
    // widget layer installed via `install_spawner_with_waker` (see
    // `wake_event_loop` above) is live for the app's whole run.
    // First-install-wins (§13.1 single-event-loop discipline): a second
    // `run_app` in the same process keeps the first proxy — its loop has
    // exited, so `send_event` returns `EventLoopClosed` and the wake
    // degrades to the pre-fix behavior (drain on next natural frame).
    let _ = EVENT_LOOP_WAKER.set(Mutex::new(event_loop.create_proxy()));

    #[cfg(target_os = "linux")]
    let _terminate_guard = crate::linux::terminate::TerminateGuard::install().map_err(|error| {
        PlatformError::WindowCreation {
            backend: "linux-signals",
            message: error.to_string(),
        }
    })?;
    #[cfg(target_os = "linux")]
    let _dialog_guard = LinuxEventLoopGuard::enter();
    event_loop
        .run_app(&mut handler)
        .map_err(|e| PlatformError::WindowCreation {
            backend: "winit",
            message: format!("EventLoop::run_app failed: {e}"),
        })?;
    // Ledger #7 fix (consumer half): winit maps `event_loop.exit()` to a
    // NORMAL termination, so the `run_app` above returns `Ok(())` even when
    // the INITIAL window never materialized (e.g. a malformed custom title
    // bar `validate_chrome` refuses). `resumed`'s error arm stashes the
    // typed `PlatformError` on the handler; consult it here before the final
    // `Ok(())` so a real startup failure surfaces as `Err`, never exit-0.
    if let Some(e) = handler.inner.borrow_mut().startup_error.take() {
        return Err(e);
    }
    // Committed quits already performed window and final cleanup in the handler.
    Ok(())
}

/// Run the app through the **real** winit event loop in bounded,
/// pumped steps, then hand the [`App`] back for inspection — the
/// __test-support twin of [`run_app`].
///
/// Where [`run_app`] calls `EventLoop::run_app` (which takes ownership
/// of the main thread and never returns until exit), this entry point
/// drives the SAME production `OpenAppHandler` via winit's
/// `EventLoopExtPumpEvents::pump_app_events`: up to `max_ticks` pump
/// rounds, each blocking at most `tick_timeout`, stopping early when
/// the loop reports `PumpStatus::Exit` (e.g., last window closed).
/// Everything between the pumps is the untestable band the
/// certification scoped out — real `Resumed` → `create_window`, real
/// `WindowEvent` translation, real `about_to_wait` wake mapping, real
/// softbuffer/Skia redraws on a real OS window — now observable from a
/// test by inspecting the returned `App`'s recorded callbacks.
///
/// ## One pumped run per process (winit recreation latch)
///
/// winit 0.30 sets a process-global `EVENT_LOOP_CREATED` latch on the
/// first `EventLoop` construction and NEVER resets it (verified at
/// `winit-0.30.13/src/event_loop.rs:119`); a second construction —
/// whether via this fn, [`run_app`], or an external harness like
/// xtask's `RealWinitHarness` — fails with the canonical
/// `"EventLoopInit"` [`PlatformError`]. Callers therefore get exactly
/// ONE pumped run per process, and it must be the process's FIRST
/// event-loop owner (winit additionally delivers `Resumed` — the hook
/// that creates the MAIN window — only on the first pump after launch,
/// so even a hypothetical shared-loop variant would find the init
/// events already consumed). The xtask consumer honors this by running
/// each pumped scenario in a fresh subprocess.
///
/// ## Loop residue on tick exhaustion
///
/// If `max_ticks` expires before the handler requests exit, the AppKit
/// run state is abandoned mid-run (winit keeps `is_running` latched).
/// That is fine for the intended consumer — a short-lived test
/// subprocess that exits immediately after inspecting the returned
/// app — but it is another reason this fn is test-support-gated and
/// not a production entry point.
///
/// ## macOS contract
///
/// Must be called from the main thread, same as [`run_app`] (winit
/// panics otherwise). The accessory-activation-policy gate
/// ([`use_accessory_activation_policy`]) and the
/// `EVENT_LOOP_WAKER` install mirror [`run_app`] so the pumped loop
/// is production-faithful.
#[cfg(any(test, feature = "__test-support"))]
pub fn run_app_pumped<A: App>(
    config: WindowConfig,
    app: A,
    max_ticks: u32,
    tick_timeout: std::time::Duration,
) -> Result<A, PlatformError> {
    run_app_pumped_with_hook(config, app, max_ticks, tick_timeout, || {})
}

/// Pump the real native loop, delivering probe actions outside any handler borrow.
/// The hook runs before each pump and must be bounded; one loop per process.
#[cfg(any(test, feature = "__test-support"))]
pub fn run_app_pumped_with_hook<A: App>(
    config: WindowConfig,
    app: A,
    max_ticks: u32,
    tick_timeout: std::time::Duration,
    mut hook: impl FnMut(),
) -> Result<A, PlatformError> {
    let mut handler = QuitHandler::new(app, config);
    #[cfg(windows)]
    handler.inner.borrow_mut().prepare_initial_identity()?;
    // Every host scans its cold-start argv (a terminal launch such as
    // `my-app notes://x`); documents LaunchServices opens arrive by Apple
    // Event, and its argv carries none, so nothing is delivered twice.
    crate::launch_routes::push_launch_args(std::env::args_os());
    // Mirror run_app's startup sequence exactly (appearance hook →
    // builder + activation-policy gate → waker mint → handler).
    #[cfg(target_os = "macos")]
    crate::macos::appearance::register_appearance_observer_hook();
    #[cfg(windows)]
    crate::windows::appearance::register_appearance_observer_hook();
    #[cfg(target_os = "linux")]
    crate::linux::appearance::register_appearance_observer_hook();

    let mut event_loop = {
        let mut builder = winit::event_loop::EventLoop::builder();
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            if use_accessory_activation_policy() {
                builder.with_activation_policy(ActivationPolicy::Accessory);
            }
        }
        #[cfg(all(any(target_os = "linux", windows), feature = "__test-support"))]
        configure_test_event_loop_thread(&mut builder);
        builder
            .build()
            .map_err(|e| name_event_loop_init_failure(&e))?
    };

    // svc-03/svc-04: same siting as `run_app` (see there).
    #[cfg(windows)]
    windows_main_thread_init()?;

    let _ = EVENT_LOOP_WAKER.set(Mutex::new(event_loop.create_proxy()));

    #[cfg(target_os = "linux")]
    let _terminate_guard = crate::linux::terminate::TerminateGuard::install().map_err(|error| {
        PlatformError::WindowCreation {
            backend: "linux-signals",
            message: error.to_string(),
        }
    })?;

    {
        #[cfg(target_os = "linux")]
        let _dialog_guard = LinuxEventLoopGuard::enter();
        use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
        for _ in 0..max_ticks {
            hook();
            if let PumpStatus::Exit(_) =
                event_loop.pump_app_events(Some(tick_timeout), &mut handler)
            {
                break;
            }
        }
    }
    if let Some(error) = handler.inner.borrow_mut().startup_error.take() {
        return Err(error);
    }
    Ok(handler.into_app())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn windows_initial_configuration_hook_is_once_without_native_bootstrap() {
        use std::cell::Cell;
        struct CountingApp(Rc<Cell<u32>>);
        impl App for CountingApp {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
            fn configure_window(&self, _window: WindowId, config: &mut WindowConfig) {
                self.0.set(self.0.get() + 1);
                config.app_id = Some("com.openapp.todo".into());
            }
        }
        let calls = Rc::new(Cell::new(0));
        let app = CountingApp(calls.clone());
        let mut config = WindowConfig::default();
        let mut handler = OpenAppHandler::new(app, config.clone());
        // Both startup routes and resumed use this same once-only hook.
        handler.configure_initial_once(&mut config);
        handler.configure_initial_once(&mut config);
        assert_eq!(calls.get(), 1);
        assert_eq!(config.app_id.as_deref(), Some("com.openapp.todo"));
    }

    #[test]
    fn declared_primary_reaches_native_mint_and_later_windows_never_reuse_it() {
        struct Explicit;
        impl App for Explicit {
            fn primary_window(&self) -> WindowId {
                WindowId::from_raw(std::num::NonZeroU64::new(817).unwrap())
            }
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }
        let mut handler = OpenAppHandler::new(Explicit, WindowConfig::default());
        let primary = handler.app.primary_window();
        assert_eq!(handler.next_window_id(), primary);
        handler.initial_created = true;
        let next = handler.next_window_id();
        assert!(
            next.raw().get() > primary.raw().get(),
            "the shared mint reserves the actual primary"
        );
        assert!(handler.owned_windows.is_empty());
        assert!(
            handler.next_window_id().raw().get() > next.raw().get(),
            "an empty map after close cannot reuse primary"
        );
    }

    /// winit's no-display error (verbatim from winit 0.30's Linux
    /// backend selection) names the display server, not FD exhaustion; a
    /// generic OS failure keeps the FD-exhaustion text and its `ulimit -n`.
    #[test]
    fn a_missing_display_server_is_named_as_such_not_as_fd_exhaustion() {
        let message = |cause: &str| match name_event_loop_init_failure(&cause) {
            PlatformError::WindowCreation { message, .. } => message,
            other => panic!("unexpected {other:?}"),
        };
        for cause in [
            "os error at src/platform_impl/linux/mod.rs:763: neither WAYLAND_DISPLAY nor WAYLAND_SOCKET nor DISPLAY is set.",
            "Could not find wayland compositor",
            "failed to open display :99",
        ] {
            let m = message(cause);
            assert!(m.contains(EVENT_LOOP_INIT_PANIC_SUBSTRING), "{m}");
            assert!(m.contains("no display server"), "{m}");
            assert!(!m.contains("RLIMIT_NOFILE"), "{m}");
        }
        let m = message("Too many open files (os error 24)");
        assert!(
            m.contains("RLIMIT_NOFILE") && m.contains("ulimit -n"),
            "{m}"
        );
    }

    // `QUIT_REQUESTED` is a thread-local; the default libtest harness runs
    // each `#[test]` on its own thread, so these three cases cannot
    // contaminate each other's latch.

    /// `request_quit()` sets the observable latch, and the handler's
    /// private `take_quit_request()` consumes it exactly once (a second
    /// take reports `false`) — the drain-idempotency contract
    /// `drain_quit_request` relies on to run the shutdown a single time.
    #[test]
    fn request_quit_sets_latch_and_take_consumes_it_once() {
        reset_quit_request_for_test();
        assert!(!quit_requested(), "latch starts clear");
        request_quit();
        assert!(quit_requested(), "request_quit sets the latch");
        // The latch is observable-but-not-consumed by the public query.
        assert!(quit_requested(), "quit_requested does not consume");
        assert!(take_quit_request(), "first take reports the request");
        assert!(
            !take_quit_request(),
            "second take reports false — the drain runs once"
        );
        assert!(!quit_requested(), "latch is clear after being taken");
    }

    /// The __test-support reset clears a pending request (used to isolate
    /// cases that share a main-thread worker across the wider suite).
    #[test]
    fn reset_quit_request_for_test_clears_the_latch() {
        request_quit();
        assert!(quit_requested());
        reset_quit_request_for_test();
        assert!(!quit_requested(), "reset clears the latch");
    }

    /// CLASS E (lifecycle sweep) — the pre-veto OS-quit latch (set by the
    /// `applicationShouldTerminate:` interception and the last-app-content-window
    /// OS close) round-trips: the __test-support setter arms it,
    /// `take_os_quit_request()` consumes it exactly once, and the reset clears
    /// it. This is the seam the widget-layer harness drives to exercise the
    /// OS-quit drain (`on_before_quit` → `resolve_os_quit`) without a live NSApp.
    #[test]
    fn os_quit_latch_round_trips_via_test_support_seams() {
        reset_os_quit_request_for_test();
        assert!(!take_os_quit_request(), "OS-quit latch starts clear");
        request_os_quit_for_test();
        assert!(
            take_os_quit_request(),
            "first take reports the OS-quit request"
        );
        assert!(
            !take_os_quit_request(),
            "second take reports false — the drain runs once"
        );
        // The reset clears a still-pending request (case isolation).
        request_os_quit_for_test();
        reset_os_quit_request_for_test();
        assert!(
            !take_os_quit_request(),
            "reset clears a pending OS-quit request"
        );
    }

    /// CARD AQ — the platform-side seams the widget layer installs into: the ONE
    /// final teardown runs EXACTLY ONCE via [`run_final_teardown`] (its `take()`
    /// once-latch), and [`run_os_terminate_resolver_for_test`] returns the
    /// installed resolver's allow/veto (or `None` when none is installed). This
    /// pins the once-latch + resolver plumbing at the crate that owns them; the
    /// widget-layer harness (`openapp-widget/tests/seam_8/
    /// class_e_final_teardown_runtime`) drives the real `WidgetApp`-built
    /// resolver on top of these seams.
    #[test]
    fn teardown_window_notifies_close_observers() {
        use std::num::NonZeroU64;
        use std::sync::atomic::{AtomicU64, Ordering};

        static SEEN_RAW: AtomicU64 = AtomicU64::new(0);
        fn recording_observer(id: WindowId) {
            SEEN_RAW.store(id.raw().get(), Ordering::SeqCst);
        }

        struct DummyApp;
        impl App for DummyApp {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }

        crate::window::register_window_close_hook(recording_observer);
        let mut handler = OpenAppHandler::new(DummyApp, WindowConfig::default());
        let our_id = WindowId::from_raw(NonZeroU64::new(77).unwrap());
        // Teardown of a window the handler never materialized still runs
        // the full removal + fan-out path (map removals are no-ops).
        // A closed window can no longer be the focused ("current")
        // window — teardown must clear the holder.
        crate::window::set_focused_window_for_test_support(Some(our_id));
        let now_empty = handler.teardown_window(our_id, winit::window::WindowId::dummy());
        assert!(now_empty, "no owned windows remain");
        assert_eq!(
            crate::window::focused_window(),
            None,
            "teardown_window must clear the focused-window cell when the \
             closed window held focus"
        );
        assert_eq!(
            SEEN_RAW.load(Ordering::SeqCst),
            77,
            "teardown_window must notify every registered window-close \
             observer with the closed WindowId — the DevTools reopen + \
             Toast registry-eviction fixes stand on this exact call"
        );
    }

    /// Multi-window exit gate: the pending-open interlock keys on APP
    /// CONTENT — a deferred chrome open must not resurrect an app whose
    /// last content window closed; a deferred content open must.
    #[test]
    fn app_content_open_pending_ignores_chrome() {
        use crate::window::PendingWindow;
        use std::num::NonZeroU64;

        struct DummyApp;
        impl App for DummyApp {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }
        let handler = OpenAppHandler::new(DummyApp, WindowConfig::default());

        // Empty handler: no app-content windows, nothing pending — the
        // exit path is well-defined.
        assert!(!handler.any_app_content_windows_remain());
        OPEN_DEFERRED_QUEUE.with(|q| q.borrow_mut().clear());
        assert!(!handler.any_app_content_open_pending());

        // A pending CHROME open (DevTools) must NOT count as a
        // replacement...
        OPEN_DEFERRED_QUEUE.with(|q| {
            q.borrow_mut().push_back(PendingWindow {
                id: WindowId::from_raw(NonZeroU64::new(91).unwrap()),
                config: WindowConfig::default().kind(WindowKind::FrameworkChrome),
            })
        });
        assert!(
            !handler.any_app_content_open_pending(),
            "a pending FrameworkChrome open must not keep the app alive"
        );

        // ...but a pending APP-CONTENT open must.
        OPEN_DEFERRED_QUEUE.with(|q| {
            q.borrow_mut().push_back(PendingWindow {
                id: WindowId::from_raw(NonZeroU64::new(92).unwrap()),
                config: WindowConfig::default(),
            })
        });
        assert!(
            handler.any_app_content_open_pending(),
            "a pending AppContent open keeps the app alive (ledger #6)"
        );
        OPEN_DEFERRED_QUEUE.with(|q| q.borrow_mut().clear());
    }

    /// `NoopPainter::save` / `restore` correctly track depth.
    #[test]
    fn noop_painter_save_restore_balances() {
        let mut p = NoopPainter::new();
        p.save();
        p.save();
        p.restore();
        assert_eq!(p.save_depth, 1);
        p.restore();
        assert_eq!(p.save_depth, 0);
        // Saturating: extra restore stays at 0.
        p.restore();
        assert_eq!(p.save_depth, 0);
    }

    /// `&mut dyn Painter` coercion for the painter the runtime hands
    /// to `App::draw` — object-safety witness for the cross-crate seam.
    #[test]
    fn noop_painter_is_dyn_painter() {
        let mut p = NoopPainter::new();
        let _dyn_p: &mut dyn Painter = &mut p;
    }

    /// Default `App::about_to_wait` returns `Idle`.
    #[test]
    fn default_app_about_to_wait_is_idle() {
        struct DummyApp;
        impl App for DummyApp {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }
        let mut app = DummyApp;
        assert!(matches!(app.about_to_wait(), NextWake::Idle));
        assert!(matches!(
            app.create_window(WindowConfig::default()),
            WindowId::MAIN
        ));
        assert!(app.on_window_close(WindowId::MAIN));
    }

    /// Audit Rank 7: `build_attributes` is the sole production WindowConfig→
    /// winit translation, yet only `effective_decorations` (1 of 6 fields) was
    /// asserted. Pin the rest: resizable, transparent, window_level,
    /// min_inner_size, and the `size > 0` guard on inner_size.
    #[test]
    fn build_attributes_maps_window_config_to_winit_fields() {
        struct A0;
        impl App for A0 {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }

        let cfg = WindowConfig::default()
            .title("attr-mapping-test")
            .resizable(true)
            .transparent(true)
            .always_on_top(true)
            .size(Size {
                width: 640.0,
                height: 480.0,
            })
            .min_size(Size {
                width: 200.0,
                height: 100.0,
            });
        let a = OpenAppHandler::<A0>::build_attributes(&cfg);
        assert_eq!(
            a.title, "attr-mapping-test",
            "title threads through verbatim"
        );
        assert!(a.resizable, "resizable(true) → attrs.resizable");
        assert!(a.transparent, "transparent(true) → attrs.transparent");
        assert!(
            matches!(a.window_level, winit::window::WindowLevel::AlwaysOnTop),
            "always_on_top(true) → WindowLevel::AlwaysOnTop"
        );
        assert!(a.inner_size.is_some(), "non-zero size → inner_size set");
        assert!(a.min_inner_size.is_some(), "min_size → min_inner_size set");

        // The size > 0 guard: a zero-size config lets the OS pick (no inner_size).
        let cfg2 = WindowConfig::default().resizable(false).size(Size {
            width: 0.0,
            height: 0.0,
        });
        let a2 = OpenAppHandler::<A0>::build_attributes(&cfg2);
        assert!(!a2.resizable, "resizable(false) → !attrs.resizable");
        assert!(!a2.transparent, "default transparent is false");
        assert!(
            a2.inner_size.is_none(),
            "zero-size config → inner_size None (OS picks the size)"
        );
        assert!(
            matches!(a2.window_level, winit::window::WindowLevel::Normal),
            "default (no always_on_top) → WindowLevel::Normal"
        );
    }

    /// Behavioral — the load-bearing half: a
    /// `WindowConfig::position(Some(..))` MUST reach winit via
    /// `WindowAttributes::with_position`, and a `None` position MUST leave
    /// the OS to place the window (`attrs.position == None`). This is the
    /// band-aid-immune observable: a decoy
    /// `position` field that never reaches `build_attributes` cannot green
    /// this — the real downstream observable is the winit
    /// `WindowAttributes.position` field (mirrors how the test above
    /// asserts `attrs.inner_size.is_some()` for the `size` path).
    ///
    /// `build_attributes` is `pub(crate)`/private to this module, so the
    /// `with_position` observable is pinned here inline; the external
    /// `tests/behav_p61_window_config_position.rs` pins the config-state
    /// round-trip through the production deferred-open path + the
    /// `outer_position` stale-handle fallback. Dropping the
    /// `with_position` block from `build_attributes` while keeping the
    /// field re-REDs this test (`a.position` goes back to `None`).
    #[test]
    fn build_attributes_threads_window_config_position_into_winit() {
        struct A0;
        impl App for A0 {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }

        // A config carrying a restored origin → attrs.position is set.
        let cfg = WindowConfig::default().position(openapp_geo::Point::new(120.0, 80.0));
        let a = OpenAppHandler::<A0>::build_attributes(&cfg);
        assert!(
            a.position.is_some(),
            "Some(position) config → WindowAttributes.position is set (the field is \
             load-bearing — it reaches the OS window, not a dead field)"
        );

        // The default config (position == None) → OS places the window.
        let cfg_none = WindowConfig::default();
        assert!(
            cfg_none.position.is_none(),
            "default WindowConfig leaves position None (OS-places-it default)"
        );
        let a_none = OpenAppHandler::<A0>::build_attributes(&cfg_none);
        assert!(
            a_none.position.is_none(),
            "None position config → WindowAttributes.position None (let the OS place the window)"
        );
    }

    /// File-drop batch-boundary flush — the REAL macOS callback trace
    /// (certification-panel blindspot #2: witness the platform's actual
    /// event order, not the fix's design). On macOS winit emits NO
    /// `CursorMoved` during a drag session (verified against winit 0.30.13
    /// `macos/window_delegate.rs`), so the trace is: `HoveredFile`×N →
    /// burst end (flush) → `DroppedFile`×N → burst end (flush). Pins, with
    /// PAYLOAD values (panel blindspot #3): exactly one coalesced
    /// `FileHovered` then one `FileDrop`, to the drag's target window, path
    /// contents in arrival order, no double-emission — and the HONEST pos
    /// semantics: with no `CursorMoved` ever, pos is `Point::default()`
    /// (0,0); winit surfaces no drag position (accurate AppKit sampling is
    /// not implemented).
    #[test]
    fn flush_pending_drops_dispatches_coalesced_batch_to_target_window() {
        use std::cell::RefCell;
        use std::path::PathBuf;
        use std::rc::Rc;
        use winit::event::WindowEvent as W;

        struct Recorder {
            events: Rc<RefCell<Vec<(WindowId, UiEvent)>>>,
        }
        impl App for Recorder {
            fn on_event(&mut self, w: WindowId, e: &UiEvent) -> EventResult {
                self.events.borrow_mut().push((w, e.clone()));
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }

        let events: Rc<RefCell<Vec<(WindowId, UiEvent)>>> = Rc::new(RefCell::new(Vec::new()));
        let mut handler = OpenAppHandler::new(
            Recorder {
                events: events.clone(),
            },
            WindowConfig::default(),
        );

        // Hover burst: per-path winit events accumulate; translate emits
        // NOTHING (push-only) — exactly what a real drag delivers.
        for p in ["/tmp/a", "/tmp/b", "/tmp/c"] {
            let out = translate(
                &W::HoveredFile(PathBuf::from(p)),
                WindowId::MAIN,
                &handler.modifiers,
                &handler.pending_drops,
                &handler.cursor_pos,
                &handler.click_counter,
                1.0,
            );
            assert_eq!(out.iter().count(), 0, "HoveredFile is push-only");
        }
        handler.drag_target_window = Some(WindowId::MAIN);

        // Burst end: ONE coalesced FileHovered, full payload, honest pos.
        handler.flush_pending_drops();
        {
            let got = events.borrow();
            assert_eq!(got.len(), 1, "exactly one event flushed, got {got:?}");
            match &got[0] {
                (id, UiEvent::FileHovered { paths, pos }) => {
                    assert_eq!(*id, WindowId::MAIN, "dispatched to the drag's window");
                    assert_eq!(
                        *paths,
                        vec![
                            PathBuf::from("/tmp/a"),
                            PathBuf::from("/tmp/b"),
                            PathBuf::from("/tmp/c"),
                        ],
                        "all three paths, arrival order"
                    );
                    assert_eq!(
                        *pos,
                        Point::default(),
                        "no CursorMoved ever arrived (the real macOS drag \
                         trace), so pos is the honest (0,0) default"
                    );
                }
                other => panic!("expected FileHovered, got {other:?}"),
            }
        }

        // A second flush with nothing pending is a no-op (no double emit).
        handler.flush_pending_drops();
        assert_eq!(events.borrow().len(), 1, "no double emission");

        // Drop burst — with a CROSS-WINDOW CursorMoved interleaved
        // (certification-panel blocker #1): a queued mouse move belonging to
        // a SIBLING window between performDragOperation and about_to_wait
        // must NOT steal the pending batch. translate has no window identity,
        // so the no-drain rule guarantees this structurally; the move only
        // refreshes last_pos (improving the flush position).
        for p in ["/tmp/x", "/tmp/y"] {
            let out = translate(
                &W::DroppedFile(PathBuf::from(p)),
                WindowId::MAIN,
                &handler.modifiers,
                &handler.pending_drops,
                &handler.cursor_pos,
                &handler.click_counter,
                1.0,
            );
            assert_eq!(out.iter().count(), 0, "DroppedFile is push-only");
        }
        handler.drag_target_window = Some(WindowId::MAIN);
        let sibling_move: Vec<UiEvent> = translate(
            &W::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(70.0, 80.0),
            },
            WindowId::MAIN,
            &handler.modifiers,
            &handler.pending_drops,
            &handler.cursor_pos,
            &handler.click_counter,
            1.0,
        )
        .iter()
        .cloned()
        .collect();
        assert!(
            sibling_move.len() == 1 && matches!(sibling_move[0], UiEvent::MouseMove { .. }),
            "a CursorMoved (possibly a sibling window's) must NOT drain the \
             pending drop batch; got {sibling_move:?}"
        );

        handler.flush_pending_drops();
        {
            let got = events.borrow();
            assert_eq!(got.len(), 2, "exactly one more event flushed");
            match &got[1] {
                (id, UiEvent::FileDrop { paths, pos }) => {
                    assert_eq!(
                        *id,
                        WindowId::MAIN,
                        "FileDrop must go to the drag's RECORDED target window, \
                         not whichever window a queued mouse move belonged to"
                    );
                    assert_eq!(
                        *paths,
                        vec![PathBuf::from("/tmp/x"), PathBuf::from("/tmp/y")],
                        "both dropped paths, arrival order"
                    );
                    assert_eq!(
                        *pos,
                        Point::new(70.0, 80.0),
                        "a same-burst post-drop mouse move refreshes the flush pos"
                    );
                }
                other => panic!("expected FileDrop, got {other:?}"),
            }
        }
    }

    /// Re-certification follow-up #1: the `drag_target_window` recording
    /// decision is the one link in the blocker-1 chain that lived only
    /// inside the `&ActiveEventLoop`-bound `window_event` body — if it
    /// stopped returning `Record`, `flush_pending_drops` would become a
    /// permanent no-op and every other witness would stay green. Pin the
    /// pure decision: drag events record, cancel clears, everything else
    /// (especially a possibly-sibling `CursorMoved`) keeps.
    #[test]
    fn drag_target_action_records_clears_and_keeps() {
        use std::path::PathBuf;
        use winit::event::WindowEvent as W;

        assert_eq!(
            drag_target_action(&W::HoveredFile(PathBuf::from("/tmp/a"))),
            DragTargetAction::Record,
            "per-path hover records the flush target"
        );
        assert_eq!(
            drag_target_action(&W::DroppedFile(PathBuf::from("/tmp/a"))),
            DragTargetAction::Record,
            "per-path drop records the flush target"
        );
        assert_eq!(
            drag_target_action(&W::HoveredFileCancelled),
            DragTargetAction::Clear,
            "cancel clears the marker (batch was emptied by translate)"
        );
        assert_eq!(
            drag_target_action(&W::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(1.0, 2.0),
            }),
            DragTargetAction::Keep,
            "a (possibly sibling-window) CursorMoved must NOT retarget the batch"
        );
        assert_eq!(
            drag_target_action(&W::Focused(true)),
            DragTargetAction::Keep,
            "unrelated events leave the marker untouched"
        );
    }

    /// Certification-panel advisory: `wake_event_loop` with no waker
    /// installed (the lib-test environment never runs `run_app`) must be a
    /// silent no-op — its documented pre-loop totality branch.
    #[test]
    fn wake_event_loop_without_waker_is_a_noop() {
        // No EVENT_LOOP_WAKER is installed in the unit-test process; the
        // call must neither panic nor block.
        wake_event_loop();
    }

    /// Certification-panel advisory: a fresh handler with zero owned windows
    /// allocates `WindowId::MAIN` first — the canonical id single-window
    /// apps rely on (the non-empty branch needs a live winit window and is
    /// covered at the integration level).
    #[test]
    fn next_window_id_starts_at_main_for_first_window() {
        struct A1;
        impl App for A1 {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }
        let mut handler = OpenAppHandler::new(A1, WindowConfig::default());
        assert_eq!(
            handler.next_window_id(),
            WindowId::MAIN,
            "first window gets the canonical MAIN id"
        );
    }

    /// Audit Rank 9 (re-fixed after the certification panel): pin the
    /// `NextWake -> ControlFlow` mapping against the PRODUCTION winit values
    /// — `ControlFlow` derives `PartialEq`, so no test-only mirror is needed
    /// and the asserted value is exactly what `about_to_wait` sets on the
    /// live loop. A `Wait`↔`Poll` swap (silently breaking the
    /// animation-start wake) now fails here.
    #[test]
    fn next_wake_maps_to_winit_control_flow() {
        use winit::event_loop::ControlFlow;
        assert_eq!(
            map_next_wake_to_control_flow(NextWake::Idle),
            ControlFlow::Wait,
            "Idle waits for the next platform event"
        );
        assert_eq!(
            map_next_wake_to_control_flow(NextWake::Soon),
            ControlFlow::Poll,
            "Soon polls (paired with the request_redraw fan-out)"
        );
        let t = Instant::now() + std::time::Duration::from_millis(16);
        assert_eq!(
            map_next_wake_to_control_flow(NextWake::At(t)),
            ControlFlow::WaitUntil(t),
            "At(t) waits until the deadline, preserving the instant"
        );
    }

    /// **Bug #1 SSOT gate contract — [`should_request_redraw`].**
    ///
    /// The redraw follows the paint NEED (`window_needs_redraw`) on any scheduled
    /// wake — `Soon` OR the timed `At` deadline — and never on `Idle`. The
    /// load-bearing line is `(At, true) == true`: an animating (or otherwise
    /// paint-owing) window gets its frame requested at the deadline. That is the
    /// Bug #1 fix; before it, `(At, true)` was `false` (the animation froze). The
    /// `_ , false` rows pin the flameflood filter — a window that owes no paint is
    /// never woken, regardless of wake.
    #[test]
    fn should_request_redraw_follows_paint_need_on_any_scheduled_wake() {
        let t = Instant::now() + std::time::Duration::from_millis(16);
        // Soon fans a redraw only to windows that actually need one.
        assert!(should_request_redraw(NextWake::Soon, true));
        assert!(!should_request_redraw(NextWake::Soon, false));
        // Idle carries no scheduled wake → nothing is requested.
        assert!(!should_request_redraw(NextWake::Idle, true));
        assert!(!should_request_redraw(NextWake::Idle, false));
        // BUG #1 FIX: the At-deadline wake (what an animating window folds to)
        // now requests a redraw when the window genuinely needs paint — so the
        // animation actually paints at the deadline instead of freezing.
        assert!(
            should_request_redraw(NextWake::At(t), true),
            "Bug #1 fix: an animating window (wake=At, needs=true) MUST get its \
             redraw requested at the deadline"
        );
        // …but the per-window filter still holds: no paint owed ⇒ no redraw,
        // preserving the flameflood cross-window isolation on At-wakes too.
        assert!(!should_request_redraw(NextWake::At(t), false));
    }

    /// **V02-E in-stream frame-service GATE contract — [`should_service_frame_in_stream`].**
    ///
    /// Pins the mechanism the V02-E fix introduces: `window_event` synchronously
    /// services one paced frame per continuous-gesture input event so a dense
    /// pointer/scroll stream renders live instead of only at gesture start/end.
    /// The live `self.redraw(our_id)` wiring is the live-only residue (winit's
    /// `window_event` needs a real `&ActiveEventLoop`, so the loop seam is not
    /// headless-drivable — see the module doc + the widget-tier per-move geometry
    /// witness that pins the OTHER half); this contract pins the pure PACING
    /// DECISION the wiring calls, exactly as `should_request_redraw` pins the
    /// gate its own live `request_redraw` fan-out calls.
    ///
    /// The three load-bearing properties:
    ///   1. FIRST event of a stream (`since_last == None`) + owes paint → SERVICE
    ///      (low-latency gesture start; the intermediate frame the live bug drops).
    ///   2. owes paint but TOO SOON (`< min_interval`) → SKIP (frame pacing — a
    ///      120 Hz+ raw stream must NOT paint one frame per raw event; the final
    ///      state still lands via the quiescence `about_to_wait` redraw).
    ///   3. owes NO paint → NEVER service, regardless of elapsed time (no
    ///      busy-spin at rest / on a held-still drag; the flameflood cross-window
    ///      scoping the caller enforces by passing THIS window's own
    ///      `window_needs_redraw`).
    #[test]
    fn should_service_frame_in_stream_paces_to_owed_paint_and_interval() {
        let min = IN_STREAM_FRAME_MIN_INTERVAL;

        // (1) First event of a stream: no prior frame → service immediately IF the
        // window owes paint.
        assert!(
            should_service_frame_in_stream(true, None, min),
            "first in-stream event that owes paint must service a frame immediately"
        );
        // …but a first event that owes NO paint services nothing.
        assert!(
            !should_service_frame_in_stream(false, None, min),
            "a first event that owes no paint must not service a frame"
        );

        // (2) Owes paint, at/after the interval → service; strictly under → skip
        // (frame pacing — coalesce a faster-than-display raw stream).
        assert!(
            should_service_frame_in_stream(true, Some(min), min),
            "an owed frame exactly at the pacing interval services"
        );
        assert!(
            should_service_frame_in_stream(
                true,
                Some(min + std::time::Duration::from_millis(5)),
                min
            ),
            "an owed frame past the pacing interval services"
        );
        assert!(
            !should_service_frame_in_stream(true, Some(std::time::Duration::ZERO), min),
            "an owed frame with ~no elapsed time is PACED OUT (no per-raw-event paint)"
        );
        assert!(
            !should_service_frame_in_stream(
                true,
                Some(min - std::time::Duration::from_micros(1)),
                min
            ),
            "an owed frame just under the interval is paced out"
        );

        // (3) No paint owed → never service, at any elapsed time (no busy-spin;
        // held-still drag / ended scroll / paint-less event burns no frames).
        assert!(!should_service_frame_in_stream(false, Some(min), min));
        assert!(!should_service_frame_in_stream(
            false,
            Some(min + std::time::Duration::from_secs(1)),
            min
        ));
        assert!(!should_service_frame_in_stream(false, None, min));

        // The interval is the 60 Hz FRAME_BUDGET (display-ish cadence), restated
        // platform-side because openapp-platform cannot depend up on openapp-widget.
        assert_eq!(
            IN_STREAM_FRAME_MIN_INTERVAL,
            std::time::Duration::from_micros(16_667),
            "in-stream pacing matches the widget tier's 60 Hz FRAME_BUDGET"
        );
    }
}

#[cfg(all(target_os = "linux", feature = "__test-support"))]
fn reset_event_loop_thread_policy_for_test() {
    EVENT_LOOP_ANY_THREAD_FOR_TEST.store(false, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform::app::quit",
        Affinity::OwnerThread,
        &[
            "openapp_platform::app::QUIT_REQUESTED",
            "openapp_platform::app::QUIT_REASON",
        ],
        reset_quit_request_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::app::os_quit",
        Affinity::OwnerThread,
        &["openapp_platform::app::OS_QUIT_REQUESTED"],
        reset_os_quit_request_for_test,
    ))?;
    #[cfg(all(target_os = "linux", feature = "__test-support"))]
    registry.register(Reset::new(
        "openapp_platform::app::event_loop_thread_policy",
        Affinity::AnyThread,
        &["openapp_platform::app::EVENT_LOOP_ANY_THREAD_FOR_TEST"],
        reset_event_loop_thread_policy_for_test,
    ))?;
    Ok(())
}

#[cfg(test)]
#[test]
fn w606_registered_lifecycle_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        QUIT_REQUESTED.with(|c| c.set(true));
        OS_QUIT_REQUESTED.with(|c| c.set(true));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&[
                "openapp_platform::app::quit",
                "openapp_platform::app::os_quit",
            ])
            .unwrap();
        assert!(!QUIT_REQUESTED.with(|c| c.get()));
        assert!(!OS_QUIT_REQUESTED.with(|c| c.get()));
    });
}

/// Deliver a synchronous [`crate::QuitReason`] through the run-owned handler for a real-window probe.
/// Call outside a handler borrow: a nested delivery cancels without retiring the live app.
#[cfg(any(test, feature = "__test-support"))]
pub fn deliver_native_quit_for_test(reason: crate::QuitReason) -> bool {
    crate::quit::native_request(crate::quit::NativeRequest::Immediate(reason))
}
/// Deliver a session query through the installed run-owned handler without an OS broadcast.
/// Windows __test-support builds exercise the message window; approval retains roots until a matching end.
#[cfg(any(test, feature = "__test-support"))]
pub fn deliver_session_query_for_test() -> bool {
    #[cfg(all(windows, feature = "__test-support"))]
    {
        crate::windows::message_window::send_session_message_for_test(true, false)
    }
    #[cfg(not(all(windows, feature = "__test-support")))]
    {
        crate::quit::native_request(crate::quit::NativeRequest::SessionQuery)
    }
}
/// Complete or cancel a preceding session approval through the installed handler.
/// A committed end retires windows before final cleanup; cancellation keeps them available for a fresh query.
#[cfg(any(test, feature = "__test-support"))]
pub fn deliver_session_end_for_test(committed: bool) {
    #[cfg(all(windows, feature = "__test-support"))]
    {
        crate::windows::message_window::send_session_message_for_test(false, committed);
    }
    #[cfg(not(all(windows, feature = "__test-support")))]
    {
        crate::quit::native_request(crate::quit::NativeRequest::SessionEnd(committed));
    }
}
/// Invoke AppKit's actual terminate route on the main thread and outside a handler borrow.
/// Cancellation leaves the app usable; an allowed reply cleans up its windows and terminates this process.
#[cfg(all(target_os = "macos", feature = "__test-support"))]
#[allow(unsafe_code)] // AppKit probe, always called outside a handler borrow on the main thread.
pub fn terminate_appkit_for_test() {
    let mtm =
        objc2_foundation::MainThreadMarker::new().expect("AppKit quit probe requires main thread");
    // TESTED-BY: openapp-widget::native_window_macos::appkit_terminate_asks_the_quit_policy_and_a_cancel_keeps_running
    // SAFETY: the marker proves AppKit thread affinity; NSApp owns its delegate
    // and invokes the installed synchronous termination IMP.
    unsafe {
        objc2_app_kit::NSApplication::sharedApplication(mtm).terminate(None);
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[allow(unsafe_code)] // Construct local Foundation descriptors; no NSApplication termination or global handler mutation.
fn native_quit_descriptors_read_enum_attributes_and_optional_parameters() {
    use objc2::rc::Retained;
    use objc2::{msg_send, msg_send_id, ClassType};
    use objc2_foundation::NSAppleEventDescriptor as Descriptor;
    // TESTED-BY: openapp-platform::app::native_quit_descriptors_read_enum_attributes_and_optional_parameters
    // SAFETY: descriptors are constructed and retained on this test thread;
    // setters/readers use SDK OSType=u32, AEReturnID=i16, AETransactionID=i32.
    unsafe {
        let target = Descriptor::nullDescriptor();
        let make = |event_id| -> Retained<Descriptor> {
            msg_send_id![Descriptor::class(), appleEventWithEventClass: u32::from_be_bytes(*b"aevt") eventID: event_id targetDescriptor: &*target returnID: -1i16 transactionID: 0i32]
        };
        let event = make(u32::from_be_bytes(*b"quit"));
        assert_eq!(quit_event_reason(&event), crate::QuitReason::Command);
        let reason = Descriptor::descriptorWithEnumCode(u32::from_be_bytes(*b"rlgo"));
        let _: () = msg_send![&*event, setAttributeDescriptor: &*reason forKeyword: u32::from_be_bytes(*b"why?")];
        assert_eq!(
            quit_event_reason(&event),
            crate::QuitReason::SessionTermination
        );
        let parameter = make(u32::from_be_bytes(*b"quit"));
        let _: () = msg_send![&*parameter, setParamDescriptor: &*reason forKeyword: u32::from_be_bytes(*b"why?")];
        assert_eq!(
            quit_event_reason(&parameter),
            crate::QuitReason::SessionTermination
        );
        let unrelated = make(u32::from_be_bytes(*b"odoc"));
        let _: () = msg_send![&*unrelated, setAttributeDescriptor: &*reason forKeyword: u32::from_be_bytes(*b"why?")];
        assert_eq!(quit_event_reason(&unrelated), crate::QuitReason::Command);
    }
}
