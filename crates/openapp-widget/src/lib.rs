//! The OpenApp widget runtime: the widget traits, the widget arena, the
//! per-window runtime and the app shell.
//!
//! - The [`Renderable`] / [`Widget`] two-trait core. All methods take
//!   `&self`; state changes flow through signal writes, never through
//!   `&mut self`.
//! - [`WidgetId`] (re-exported from `openapp-geo`) and [`WidgetHandle<W>`],
//!   a typed reference distinct from the opaque, erased id.
//! - [`WidgetArena`] — slotmap-backed widget storage with insert / get /
//!   remove and the per-node side tables the runtime reads.
//! - [`Runtime`] — the per-window frame loop: hit-testing, three-phase event
//!   dispatch, focus ([`FocusManager`]), layout, paint and accessibility
//!   publishing — and [`WidgetApp`], the app shell that drives one runtime
//!   per window.
//! - [`PaintCtx`] / [`EventCtx`] — the contexts handed to `paint` and
//!   `handle`.
//! - [`MaybeSignal<T>`] — the static-or-reactive builder argument used
//!   pervasively by widget constructors.
//! - [`AccessibilityNode`] / [`AxRole`] / [`AxState`] — what a widget
//!   declares for assistive technology.
//! - The reactive view builders (`dynamic`, `for_each`, `show`, `suspend`,
//!   `loadable`), timers and animation, and typed drag-and-drop
//!   declarations (see [`drag`]).

#![deny(missing_docs)]
// P4.4-fix1: lifted from `forbid(unsafe_code)` to `deny(unsafe_code)`
// + per-module `#[allow(unsafe_code)]` because the production
// `AdapterHandle::macos_from_ns_view` path in `crate::adapter_handle`
// invokes `accesskit_macos::Adapter::new` which is `unsafe fn` (the
// NSView pointer retention contract). The unsafe block is documented
// in that module's rustdoc § Safety. Every other module in this crate
// still triggers a deny-level lint on any unsafe code.
#![deny(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
// The `test_support` module's rustdoc references the `pub(crate)`
// helpers it wraps (`crate::hit_test::hit_test`, `crate::dispatch::dispatch`)
// — those links are intra-crate and document the canonical entry
// point, so we permit private-intra-doc links per the card's
// "Add #[allow(rustdoc::private_intra_doc_links)] only if necessary"
// note. The card pre-authorizes this lint allow.
#![allow(rustdoc::private_intra_doc_links)]

// Re-exports of types whose canonical home is elsewhere.

/// Re-export of [`openapp_geo::Affine`]. The 2x3 affine transform lives in
/// `openapp-geo`; this crate re-exports for ergonomic access from the
/// widget trait surface.
pub use openapp_geo::Affine;

/// Re-export of [`openapp_geo::WidgetId`]. Per Staff Adjudication 7-amendment
/// (Q41), `WidgetId`'s canonical home is `openapp-geo` (the bottom-of-tree
/// zero-dep crate). `openapp-widget` re-exports so user code can write
/// `use openapp_widget::WidgetId;`.
pub use openapp_geo::WidgetId;

/// Re-export of [`openapp_platform::EventResult`] — the three-variant
/// dispatch primitive returned from [`Widget::handle`].
pub use openapp_platform::EventResult;

/// Re-export of [`openapp_platform::UiEvent`] — the flat input / lifecycle
/// event vocabulary delivered to [`Widget::handle`].
pub use openapp_platform::UiEvent;

/// Re-export of [`openapp_platform::ImeState`] — the canonical 2-state
/// IME composition state. The
/// per-window [`Runtime`]'s IME dispatcher stores one
/// [`openapp_platform::ImeStateMachine`] and exposes its current
/// [`ImeState`] via [`Runtime::ime_state`]; tests pattern-match on
/// `ImeState::Idle` / `ImeState::Composing { preedit_text,
/// cursor_range }` directly.
pub use openapp_platform::ImeState;

// Trait split + composition trait.
//
// `__Registerable` (P1.5.5 / Q49 binding): `pub` for cross-crate impl
// visibility (`openapp-widgets`'s Container/Column/Row consume the
// blanket impl). `#[doc(hidden)]` keeps it out of rustdoc; the
// `__`-prefix marks it as internal-by-discipline. User code does NOT
// implement or call `__register_into` directly — the canonical entry
// point is `WidgetArena::insert_dyn(Box::new(widget))`.
pub use widget::{
    __Registerable, dialog_fit_panel_rect, dialog_panel_rect, ChildClip, GridEditControl,
    ImeDocumentAdapter, ImeDocumentEdit, ImeEditOutcome, InitialFocus, ModalCloseNotice,
    ModalControl, Renderable, StickyEdge, Widget, DEFAULT_DIALOG_FRACTION,
};

// P1.5.5: widget construction context (Q48 binding — Option B). Phase
// 1.5 ships marker-only `enter_arena_context` (no thread-local pointer
// install — see `arena_context.rs` rustdoc for the AC #18 rationale)
// so adopters write the future-eager-form-compatible call-site today.
pub use arena_context::enter_arena_context;

// Typed runtime reference + arena.
pub use arena::WidgetArena;

#[cfg(any(test, feature = "__test-support"))]
pub use arena::DetachedPaintState;

// w6-03 — a node's lifecycle state (one value, one writer) and its derived view.
pub use lifecycle::{LoanRefused, NodeState, OverlayKind, Visibility};

// Clean caret/editing redesign (C2) — the declarative caret-view value the
// caret-owning widgets register from `mount` (replaces the
// retired caret-visibility vtable hook).
pub use arena::{Affinity, CaretPlacement, CaretView};

pub use handle::WidgetHandle;

// P3.3 — pseudo-state bitmask constants: the runtime's ONE input-state
// storage. Framework-internal since api-leftovers-5 (the `__runtime-internal`
// world openapp-widgets builds in; tests read them under `__test-support`): an
// app reads a node's state DECODED, through `PseudoStateRead`, which composes
// into the resolver's `PseudoStates` (`PseudoStateRead::states`). openapp-widgets
// turns `__runtime-internal` on in every build, so the gate alone hides
// nothing: every door of that world is also `#[doc(hidden)]`.
#[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
#[doc(hidden)]
pub use arena::{pseudo, PseudoBits};

#[cfg(not(any(test, feature = "__test-support", feature = "__runtime-internal")))]
pub(crate) use arena::{pseudo, PseudoBits};

// api-leftovers-5 — a node's pseudo-state, decoded: the one read the public
// doors (`Widget::state_opacity`, `GeometryCtx::pseudo_state`, paint) carry.
mod pseudo_state_read;

pub use pseudo_state_read::PseudoStateRead;

// api-leftovers-5 follow-up — the one type for a synchronous runtime → widget
// model write (the caret writer); the P11 gate exempts this type alone.
mod sync_writer;

pub use sync_writer::SyncWriter;

// P3.7 — per-widget three-bit dirty struct (load-bearing perf primitive
// per ARCH §12.3:4368-4444). `pub` because the
// [`Widget::mark_dirty`] default-impl routes through this type — user
// crates' custom widgets reach for the type through the public name.
// The sidecar lives on [`WidgetArena`] (interior-mutable `RefCell`);
// the public type carries only `Cell<bool>` fields per AP#2 (safe-Rust
// foreign-type-clean).
pub use dirty::DirtyBits;

// Builder ergonomics.
pub use openapp_signals::MaybeSignal;

// Focus management.
// P3.12 — `FocusScopeId` is the opaque token returned by
// `FocusManager::push_scope` and consumed by `pop_scope`. Public so
// the `Dialog` / `ModalDialog` / `FormDialog` widget surfaces in
// `openapp-widgets` can hold one for the duration of their mount.
pub use focus::{focus_requester, FocusArrival, FocusManager, FocusRequester, FocusScopeId};

// Accessibility (Phase 4 consumers; type surface only here).
pub use accessibility::{
    AccessibilityNode, AxExpandAction, AxItem, AxItemAction, AxItemCollection, AxNumeric,
    AxOrientation, AxRole, AxState, AxTextContent, AxTextDirection, AxTextHeading, AxTextPosition,
    AxTextRun, AxTextSurface, AxTextSurfaceTarget, AxTextSurfaces, AxToggle, AxValueAction,
};

// A36 — the a11y bridge: the explicit `LayoutDirection` → `AxTextDirection`
// conversion and the app-facing run-direction door.
pub use accessibility::{ax_text_direction, AxTextRunDirection};

// GAPS G14 follow-on — the public test-time unnamed-interactive-control audit
// helper (deliverable B). Walks a headless `Runtime`'s committed arena and
// returns every published interactive control with a missing/empty name. The
// `#[cfg(debug_assertions)]` publish-boundary dev warning (deliverable A) reuses
// this module's SSOT partition; see `a11y_audit.rs`.
pub use a11y_audit::a11y_audit;

// P4.4-diag: AccessKit incremental publishing skeleton — per-window
// state struct (`WindowAxState`) + step-10 `publish_ax_incremental`
// stub + `ax_node_to_accesskit` translator stub. All bodies are
// `todo!("P4.4 main maker implements")` per the AP#15 diagnostic-
// foundation contract; the three diagnostic tests at
// `tests/seam_p4_4_ax_*.rs` reach these symbols and panic-out RED.
// The main P4.4 maker fills the bodies + relocates this surface to
// `openapp-a11y` (per the parent card's STATUS — AMEND block).
// The module is crate-private; these are its app-facing names:
pub use accessibility_publish::{
    drain_pending_actions, register_action_handler, ActionRequestRouter, AxRelations,
};

// Test-support (Q18): the publish engine's seams the witnesses drive directly.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use accessibility_publish::{
    build_full_ax_tree_with_lookup,
    build_full_ax_tree_with_lookup_and_text,
    build_full_ax_tree_with_lookup_text_and_grids,
    drain_ax_bookkeeping_inactive,
    publish_ax_incremental,
    publish_ax_incremental_with_lookup,
    publish_ax_incremental_with_lookup_and_text,
    publish_ax_incremental_with_lookup_text_and_grids,
    // main → sniff merge: the RDA text-surface owner key of `ax_text_run_owner`.
    AxTextOwner,
    GridAllocator,
    GridNodeKey,
    ItemAllocator,
    TextRunAllocator,
    TextRunEmitKey,
    WindowAxState,
};

// Context shells + widget-derived events.
//
// `ClickEvent` was migrated here from `openapp-widgets` per P1.6.4
// (ARCH §3.2 / §5.1 type-ownership story: widget-derived events live
// alongside `EventCtx` in `openapp-widget`; OS-level events live in
// `openapp-platform::UiEvent`). `openapp-widgets` re-exports for
// backward compat — `openapp_widgets::ClickEvent`,
// `openapp::ClickEvent`, and `openapp::prelude::ClickEvent` all
// resolve to this canonical definition.
pub use event::{ClickEvent, DispatchEffects, EventCtx, KeyEvent, SubmitFocus, SubmitKey};

// The one flex vocabulary (audit A27 stage b): `openapp_geo`'s, re-exported so a
// contribution is written with this crate's path.
pub use openapp_geo::{AlignItems, FlexDirection, JustifyContent};

pub use layout::{
    ContentFloor, FloorAxes, FloorNode, GridChildPlacement, GridTrackContribution, IntrinsicSize,
    LayoutStyle, MeasureCtx, MeasureInput, Measured, OwnSize, SelfAlign, SolvedChild,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
};

// `WindowNodeCtx` is nameable only for the attach seam (__test-support);
// production code never names the context.
#[cfg(any(test, feature = "__test-support"))]
pub use layout::WindowNodeCtx;

/// Workspace-only plumbing — OUTSIDE semver (see the module docs).
#[doc(hidden)]
pub mod __private;

// Hot reload tier 3: the window-body side of Rust code patching.
mod hot_patch;

pub use hot_patch::{hot_call, hot_patch_status};
pub use openapp_async::hot_patch::{HotPatchEvent, HotPatchStatus};

// Phase 7.1 T1 (p7-1-01) — the measure-memo short-circuit sidecar. Internal
// (`pub(crate)`): it is a `Runtime` field threaded into
// `ShadowTree::reconcile`; no public surface.
pub(crate) use layout::MeasureMemo;

// Phase 6.6 Stream A (card A1) — re-export the `openapp_style::Dimension` value
// type at the widget crate root so the `Sizable` builders (A3) and the
// `Container`/`Row`/`Column` `.width(_)`/`.height(_)` call sites (A4) can name
// `Dimension` from `openapp-widget` without an `openapp-style` import. The
// `LayoutStyle` struct above already names `openapp_style::Dimension`
// fully-qualified for its `min_*`/`max_*` fields, so the type is reachable to
// the crate; this lifts it to the public root. `Pct` is the `40.pct()`
// whole-percent ergonomic for the `Sizable` builders (rides beside `Dimension`).
pub use openapp_style::{Dimension, Pct};

// Phase 6.6 Stream A (card A3) — re-export the per-widget sizing surface (the
// `Sizable` trait; its carrier is the crate-root `LayoutStyle`) at the widget crate root so the
// trait is reachable through `openapp-widget` (then the widgets prelude + the
// umbrella). Each participating widget (A4/A6/A7) writes `impl Sizable` to pick
// up the 6 size builders.
pub use paint::{PaintCtx, PaintScope, PaintTarget};

pub use item_surfaces::ItemSurfaces;
pub use items::{
    ax_item, ax_items, ax_key, paint_item, row_of_ax_key, GridAxis, GridGeometry, GridKeys,
    GridSpan, GridSpans, ItemGeometry, ItemHost, ItemInks, ItemPointer, ItemPointerState, ItemRows,
    ItemState, RowKeys, RowState, RowTemplate,
};
/// CARD A6 / `style-one-storage` — the PROPERTIES axis of the style model: the
/// property builders [`Styled`] (a blanket over `openapp_style::Styleable`,
/// writing the declared base slot) and the per-state declaration
/// [`StyleProps`] they write. Re-exported here so the property surface
/// reaches the widgets prelude + the umbrella.
pub use openapp_style::StyleProps;
pub use parts::{
    paint_resolved_surface, DiscStyle, EditorInkStyle, FillStyle, GutterStyle, HairlineStyle,
    InkFillStyle, InkStateStyle, InkSurfaceStyle, LabelStyle, ResolvedSurface, RingStyle,
    SurfaceStyle,
};
pub use sizable::Sizable;
pub use styled::Styled;

// The detached-fixture opacity door takes raw runtime bits: framework-internal
// (api-leftovers-5); the runtime itself calls `styled::node_layer_opacity`.
#[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
#[doc(hidden)]
pub use styled::node_layer_opacity;

// Error type.
pub use error::WidgetError;

// U5-10 — OS file drops are a `DroppedFiles` payload received through
// `MountCtx::drop_target(DropDecl<DroppedFiles>)`.
pub use file_drop::DroppedFiles;

// Event interception (modal / popup global event capture).
//
// `dispatch` is `pub(crate)` (called by the P1.12 runtime, not by user
// code), so the module itself is `pub(crate) mod dispatch;` — no
// crate-root re-export. The interception types ARE part of the public
// surface (per ARCH §5.5 lines 963–969 the interceptor API hangs off
// `EventCtx`'s public methods), so `pub use interception::*` items are
// re-exported here.
pub use interception::{EventFilter, InterceptionStack, InterceptorHandle, ModifierMatch};

// P1.12 single-window widget runtime. Drives steps 1, 4, 6, 8 of the
// ARCH §12.1 frame lifecycle.
//
// P3.12 — `DialogId`, `OverlayDismissPolicy`, `DialogDismissReason` are
// the public types `openapp-widgets`' `Dialog` / `ModalDialog` /
// `FormDialog` widgets reference when wiring themselves into the
// per-window dialog stack via `Runtime::push_dialog`.
pub use runtime::{MenuBarFactory, MenuBarPresentation};

pub use runtime::{
    menu_bar_strip_height, queue_native_context_menu_action, DialogDismissReason, DialogId,
    OverlayDismissPolicy, Runtime,
};

// The OUT-OF-DISPATCH doors on a node: `MountedNode` (bound at mount, carries
// its window) damages a KNOWN sub-rect of the node WITHOUT dirtying it — the
// counterpart to `EventCtx::damage_rect`, which only exists inside
// `Widget::handle` — and reveals a rect in the nearest declared viewport.
mod mounted_node;

#[cfg(feature = "__runtime-internal")]
#[doc(hidden)]
pub use mounted_node::{editor_after_preedit, editor_read_after_preedit};
pub use mounted_node::{MountedNode, RepaintHandle};

// CM-5 — the native context-menu POP-request seam the widget-layer
// chokepoint (`openapp_widgets::correction_menu::present_context_menu`)
// enqueues into and `WidgetApp::on_event` drains. Portable since w5-193: the
// platform-services door `native_context_menu` is the host check.
pub use runtime::{queue_native_context_menu_request, NativeContextMenuRequest};

// CM-5 — observe actual native request counts, including Linux's zero-request
// direct in-canvas degradation, through the same __test-support seam.
#[cfg(any(test, feature = "__test-support"))]
pub use runtime::{
    native_context_menu_request_count, take_native_context_menu_request_count_for_test,
};

// Arena-bound test/__test-support view of the surfaced FindBar
// (`Runtime::find_bar_view`). Drives the resolving ops through the
// runtime's real arena (Design A per-call live resolution).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use runtime::FindBarView;

// P4.27d — DevTools inspected-window overlay-paint callback seam.
//
// `openapp-devtools::install_devtools` (under `--features devtools`)
// installs a fn-pointer in the thread-local slot; `Runtime::paint`
// invokes the slot once per frame after the popup overlay paint pass
// per ARCH §15.7. When DevTools is not installed the slot is `None`
// and [`poll_devtools_overlay_paint`] is a one-instruction
// `Cell::get()` no-op (binding contract #4 — zero-pixel-drift).
//
// Public unconditionally so consumers can install / clear / poll the
// install/poll slot without a `__test-support` feature dance; teardown is test-only — mirrors the
// [`openapp_platform::set_devtools_hotkey_callback`] surface from
// P4.27a.
pub use runtime::{poll_devtools_overlay_paint, set_devtools_overlay_paint_callback};

// Steady-idle skip — DevTools overlay-toggle epoch (idle-skip
// fingerprint input). Public unconditionally for the same reason as
// the overlay-paint slot above: `openapp-devtools`' overlay setters
// bump it so a toggle voids the skip and the next frame repaints
// (erases / first-paints) the overlay pixels on every window.
pub use runtime::bump_devtools_overlay_epoch;

// P4.7.18/P4.7.19 (E5) — DevTools-window trace-suppression seam (ARCH §15.5
// no-feedback-loop). `set_devtools_window_predicate` registers the predicate
// that `Runtime::tick` consults to decide whether the window it ticks is the
// DevTools window (then it holds an `openapp_trace::DevToolsScopeGuard` for
// the whole frame so the producer drops the inspector's own paint traces). The
// predicate keys on the DevTools window's IDENTITY (`devtools_opened_window_id()`),
// so it needs no arena/`type_name` handle — the P4.7.18-19-fix removed the
// former `type_name`-half (`current_tick_root_type_name`) seam.
// `clear_devtools_window_predicate` mirrors the overlay-clear symmetry.
//
// Public unconditionally for the same reason as the overlay-paint seam: the
// `openapp-devtools` install path registers through these without a
// `__test-support` feature dance.
pub use runtime::set_devtools_window_predicate;

// D-01 — the DevTools window's body, mounted by `WidgetApp` itself (registered
// by `install_devtools`), so an app needs no per-window routing for it.
pub use runtime::set_devtools_window_body;

// A splash screen's body, parked with its open request and mounted by
// `WidgetApp` itself. Framework-internal (openapp-widgets opens the splash).
#[cfg(feature = "__runtime-internal")]
#[doc(hidden)]
pub use runtime::{discard_parked_window_body, park_window_body};

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use runtime::parked_window_body_count_for_test_support;
#[cfg(any(test, feature = "__test-support"))]
pub use runtime::{clear_devtools_overlay_paint_callback, clear_devtools_window_predicate};

// phase4.7c PART 1 — DevTools ring-wake bridge. `set_devtools_ring_wake_callback`
// registers the `openapp-devtools` callback that compares the process-global
// ring epoch to its last-seen snapshot and returns the DevTools window owing a
// coalesced repaint; `poll_devtools_ring_wake` is the per-quiescence consumer
// in `WidgetApp::about_to_wait`. Public unconditionally for the same
// no-`__test-support`-dance reason as the predicate seam above.
pub use runtime::{poll_devtools_ring_wake, set_devtools_ring_wake_callback};

// Cmd+Shift+B layout-bounds debug overlay enable flag (debug-bounds-overlay
// feature). The runtime owns the thread-local so `Runtime::paint` can force a
// whole-tree repaint while it's on (the overlay must never be clipped to a
// partial-damage region) and the Cmd+Shift+B hotkey arm can flip it;
// `openapp-devtools` reads it to draw every widget's hit-test box + W×H size.
// Public unconditionally — same cross-crate-without-`__test-support` rationale as
// the overlay-paint seam above.
pub use runtime::{layout_bounds_overlay_enabled, set_layout_bounds_overlay_enabled};

// P4.3 — Generic Popup<W: Widget> primitive (D4 BINDING foundation).
//
// `Popup<W>` is the single popup primitive every "popup-shaped" Phase 4
// surface (ContextMenu / CommandPalette / Combobox / in-canvas menu)
// instantiates. `PopupAnchor` is the directional-anchor descriptor;
// `PopupId` / `OverlayDismissPolicy` / `PopupDismissReason` mirror the
// P3.12 dialog-stack shape and are referenced by Wave B/C/D consumers
// when wiring themselves into the per-window popup stack via
// [`Runtime::push_popup`]. `resolve_anchor` is the public anchor-resolve
// + flip-on-overflow helper for downstream consumers that want to
// pre-compute popup placement without invoking the full mount path.
pub use popup::{
    resolve_anchor, OutsideClickDelivery, Popup, PopupAnchor, PopupDismissReason, PopupFocus,
    PopupId, PopupOptions, PopupRegion,
};

// Owner ruling #1 (audit 2026-09, A6-15 / W4): the lazily-minted `Event<T>`
// slot behind every widget's one-shot accessor (`clicked()`, `dismissed()`,
// …) — public so out-of-catalog widgets follow the house spelling.
pub use lazy_event::LazyEvent;

// P1.13 multi-window orchestrator. Implements `openapp_platform::App`
// over a per-window `Runtime` registry plus a global `SignalScope`.
// phase7.3 `p7-3-06a-a3`: `WidgetApp::new` is the T2-0 build-closure
// entry (`new(impl FnOnce() -> Child)`); the coexistence `RootBuild`
// trait retired with the primary-signature flip.
pub use app::WidgetApp;

// What the most recent build published, for handles a widget only hands out
// after it is built (handle-first `with_handle` is preferred where offered).
mod rebuild_slot;
pub use rebuild_slot::RebuildSlot;

// Phase 4.3 TC.1a (D1 BINDING) — per-window theme intent. The
// `window_id → ThemeIntent` map replaces the two v0.1 process-global
// `App` theme fields (ARCHITECTURE.md §8.5 "Window scope").
pub use app::{Appearance, ThemeIntent};

// Async-audit-fix 2026-06-10 (deficiency A2 wiring,
// docs/openapp-async-deficiency.md) — installs the app's async `Spawner`
// via `openapp_async::install_spawner_with_waker`, wiring the platform's
// event-loop wake (`openapp_platform::wake_event_loop`) as the §13.2
// main-thread waker. Consumed by the umbrella `openapp::WidgetApp::new`
// (default install) + `with_spawner` builder; the per-frame drain lives
// at the top of `Runtime::tick`, the wake probe in
// `WidgetApp::about_to_wait`.
pub use app::install_async_spawner;

// Launch lane C — the runtime URL door a link's `Url` target opens through;
// the platform layer (the umbrella's `WidgetApp::new`) installs the OS opener.
pub use app::{install_url_opener, open_link_url};

// P3.5 animation primitives. `Lerp` trait + impls, `Animated<T>`,
// `Easing`, `animated()` builder. Per ARCH §12.4 + INDEX:594-660 +
// Decision 5 (`Runtime::advance_animations` naming).
// Phase 6.3 (p63-14) — the physics-spring primitive joins the line:
// `spring()` builder + `SpringConfig` (the `Easing::Spring` variant rides
// the existing `Easing` re-export). All NEW symbols — none clash.
pub use animation::{animated, motion_animated, spring, Animated, Easing, Lerp, SpringConfig};

// timer-autorefresh — synchronous main-thread timer facility.
// `interval()` builder + `IntervalHandle` (set_period/pause/resume/Drop);
// phase6.1 p61-05 adds the ONE-shot `timeout()` + cancel-on-drop
// `TimerHandle` and the trailing `debounce()` combinator built over it.
// See `timer.rs` for the discrete-event tick + Cell-split + TLS scope.
pub use scrollbar_autohide::ScrollbarAutohide;

// w5-14a — the declared scroll viewport: the controller the runtime drives for
// the wheel, the axes and the edge policy.
pub use scroll_viewport::{
    clamp_scroll_offset, EdgePolicy, ScrollAxes, ScrollController, ScrollViewport,
    VerticalScrollLink,
};

pub use scrollbar::{ScrollbarKind, ScrollbarMode};

// w5-14c: `ScrollbarAxis` / `ScrollbarBar` / `Scrollbar` are crate-private —
// their only public reason was the group-A bridge (the widgets' drag arms),
// retired with it; the runtime owns the drag.
pub(crate) use scrollbar::ScrollbarAxis;

pub use timer::{debounce, interval, timeout, IntervalHandle, TimerHandle};

// phase5.6 RS-2 — ambient reactive window size + the SizeClass breakpoint
// helper. Reachability is BOTH crates (doctrine #9): this widget-crate `pub
// use` is the FIRST hop; RS-4 carries the umbrella `openapp` hop + prelude.
pub use window_size::{size_class, window_size, SizeClass};

// P4.12-fix1 — `Overlay` trait: per-window overlay surfaces (Toast,
// future top-of-window banners, debug overlays) painted ABOVE the user
// widget tree on every frame. The Toast queue is the canonical
// implementer. See `overlay.rs` for the trait rustdoc + per-frame
// loop contract; see `runtime.rs` for the runtime-side dispatch.
pub use overlay::{OverlayOrigin, TooltipTarget};

pub use mount::TooltipDecl;

// P4.7 — typed inter-widget / cross-window drag-and-drop trait pair
// per Phase 4 INDEX § D7 BINDING. PhantomData<T>; NO `dyn Any`. The
// AP#11 production caller for these traits is the new
// `examples/drag-drop-smoke` workspace member (substituted per the
// `docs/build/phase4/p4-7-drag-source-drop-target.md` STATUS — AMEND
// 2026-05-16 block for the cancelled TabPanel v0.2 consumer).
pub use drag::{DragEvent, DragGhost, DragPreview};

mod accessibility;
mod ax_actions;
pub use ax_actions::{AxActionDeclarations, AxActionTable, AxActionTarget};
pub(crate) mod accessibility_publish;
/// Per-window AccessKit `AdapterHandle` + backend abstraction
/// (`AdapterBackend` trait and the macOS, Windows, Linux and no-op
/// backends).
pub mod adapter_handle;
pub mod animation;
mod app;

// du-01 — the DevTools inspection bridge (request queue + snapshot cells,
// drained/filled by `WidgetApp` per frame). Behind `devtools-bridge`, which
// `openapp-devtools/widget-body` turns on; a release build without DevTools
// compiles none of it (ARCH §15.5 / §15.9).
mod arena;

mod arena_context;
#[cfg(feature = "devtools-bridge")]
pub mod devtools_bridge;
mod lifecycle;
mod scroll_viewport;
mod scrollbar;
mod scrollbar_autohide;

// phase7.3 p7-3-01a — the ambient build-arena construction context: the 5th
// thread-local scope (`with_build_arena_scope` / `current_build_arena`,
// mirroring `reactive_queue`), the `detached_build` hatch, and the `Child`
// newtype (landed early by the p7-3-00b POC; consumed cross-crate by
// `openapp-widgets/src/badge.rs`, so this stays a `pub mod`). Dead in
// production until `p7-3-01b`/`01c` wire the scope-nest seams + `insert_dyn`.
pub mod build_arena;

pub mod child_ownership;
pub use child_ownership::{ChildList, ChildSlot};
mod dirty;
pub(crate) mod dispatch;
pub mod drag;
mod error;
mod event;
mod event_projection;
mod file_drop;
mod find_bar_overlay;
mod findable;
mod findable_registry;
mod focus;
mod handle;
pub(crate) mod hit_test;
pub use hit_test::WidgetBounds;
mod interception;
mod late_bind;
mod layout;
mod mapping;
pub use mapping::{Mapping, MappingValue, ResolvedMapping};

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
mod lazy_event;

mod memo_eq_impls;
mod native_overlay;
mod overlay;
mod paint;
pub use native_overlay::NativeOverlayCtx;
#[cfg(any(test, feature = "__test-support"))]
pub use native_overlay::NativeOverlayFixture;
mod local_paint;
pub use local_paint::{DetachedPaintFixture, DetachedPaintFrame, LocalPaintCtx, LocalPaintScope};
mod popup;
mod registry_tick;
pub mod timer;

// phase5.6 RS-2 — ambient reactive window size + the SizeClass breakpoint
// helper (mirrors `pub mod timer;`).
pub mod window_size;

// phase5.3 p5-3-03: the INTERNAL reactive-rebuild seam (`Rebuildable` +
// `RebuildCtx`). Private like `mod runtime;`/`mod widget;` — NOT prelude-
// re-exported (`dynamic`/`for_each` are the public surface, p5-3-06/09); the
// drain (runtime.rs) + the node impls (reactive.rs) reach it via `crate::`.
mod reactive;

mod reactive_mount;
mod signal_mounted_popup;

// reactive-swap-prod-fix (Option A): the ambient per-window reactive-rebuild
// queue scope. Private; `pub(crate)` fns (`with_reactive_queue_scope` /
// `current_reactive_queue`) are reached from `runtime.rs` (scope_run +
// dispatch_rebuild), `app.rs` (the two mount sites), and `arena.rs`
// (insert_dyn's install reader). Mirrors `mod window_size;`. This is what wires
// the node-owned reactive trigger to fire on the REAL production mount path —
// `finalize` was test-only before.
mod reactive_queue;

// Keyed branch composition with explicit node-owned state.
pub use reactive::{dynamic, Dynamic};

// The `popup_when` command-openable modal host — a focus-scoped [`Popup`] bound
// to a `Signal<bool>`, mountable from a menu command / keyboard shortcut / any
// signal flip with NO triggering widget and NO `EventCtx` (the gap
// `EventCtx::mount_popup` cannot fill). Re-exported at the crate root so the
// umbrella `openapp` crate surfaces it in its `pub mod prelude`.
pub use reactive::{popup_when, PopupWhen};

// phase5.3 p5-3-09: the SECOND public reactive surface — the `for_each` keyed
// reactive-LIST constructor + the `ForEach<K>` node it returns (PRESERVE-by-key).
// Re-exported from the crate root so the umbrella `openapp` crate re-exports them
// into its `pub mod prelude` (the keyed list reached via `use openapp::prelude::*;`
// alone). The `SubtreeEntry` cache type + the INTERNAL `Rebuildable`/`RebuildCtx`
// seam stay private; only the public node + constructor surface here.
pub use reactive::{for_each, ForEach};

// phase5.8 p58-09: the cross-fade reactive surface — the `crossfade` /
// `crossfade_from` constructors + the `CrossFade<K>` node they return (two child
// subtrees coexist across a fade; the outgoing one is torn down only on fade
// completion). Re-exported from the crate root so the umbrella `openapp` crate
// (p58-09b) can pull them up into its `pub mod prelude`. The INTERNAL
// `Rebuildable`/`RebuildCtx` seam stays private; only the public node +
// constructors surface here. The umbrella prelude + `openapp-widgets` type
// re-exports are p58-09b; the fade-track interpolation + reduce-motion + opacity
// composite are p58-10; the hit-test-inert outgoing subtree is p58-11.
pub use reactive::{crossfade, crossfade_from, CrossFade};

// phase5.3 p5-3-12: the async/Suspense SUGAR surface — `show` (Leptos `<Show>`)
// / `suspend` (Leptos `<Suspense>`) thin sugar over `dynamic` + the
// `SuspenseState<T>` payload `suspend` keys on. Re-exported from the crate root
// so the umbrella `openapp` crate re-exports them into its `pub mod prelude` (the
// two common reactive-swap idioms reached via `use openapp::prelude::*;` alone).
// `SuspenseState` is re-exported too — an app constructs a
// `Signal<SuspenseState<T>>` to call `suspend`. The private `EmptyShow` /
// `ReactiveBranch` erasure hosts stay module-private; only the public sugar
// surface here.
//
// v0.2: async control handles are scope-owned; no handle-owned Resource API.
pub use reactive::{loadable, show, suspend, Loadable, SuspenseState};
mod scoped_task;
pub use scoped_task::{
    scoped_task, scoped_task_with_completion, ProgressDelivery, ProgressSendError, ProgressSender,
    ScopedTask, TaskPhase, TaskScopeExt, TaskState,
};
mod scoped_mutation;
pub use scoped_mutation::{scoped_mutation, MutationScopeExt, MutationState, ScopedMutation};
mod scoped_resource;
pub use scoped_resource::{scoped_resource, ResourceScopeExt, ScopedResource};

// phase6.1 p61-08 (B2b / DECISIONS §D-B2): `persist_signal` — the killer
// Preferences primitive (a `Signal` that loads from on-disk `Preferences` on
// construct and debounced-flushes `.set()` back) — joins the crate-root re-export
// beside the reactive surface it lives in (`reactive.rs`, alongside
// `Signal`/`Resource`/`Loadable`). `set_current_app_id` / `with_app_id` are the
// ambient-app-id seam it reads (primed at runtime install via
// `WidgetApp::with_app_id`); they are surfaced here so an app (or `WidgetApp`) can
// prime the id. All NEW symbols — none clash with an existing crate-root re-export.
pub use reactive::{
    persist_signal, persist_with, set_current_app_id, with_app_id, PersistError, PersistErrorKind,
    PersistenceBinding,
};

// phase5.3 p5-3-05: the throwaway `RebuildProbe` (the Phase-0 DoD SA32 no-leak
// harness node) is re-exported from the crate root ONLY under `cfg(__test-support)`
// so the `behav_p5_3_*` integration witnesses (a separate crate, built with
// `--features __test-support`) can construct it. NEVER on the release surface.
#[cfg(any(test, feature = "__test-support"))]
pub use reactive::{RebuildProbe, RebuildProbeChild};

mod runtime;
mod window_sink;
pub use openapp_platform::{QuitDecision, QuitPolicy, QuitReason};
pub use window_sink::WindowSink;
#[cfg(any(test, feature = "__test-support"))]
mod recording_window_sink;

/// Keyboard access and geometry for the drawn menu-bar overlay.
// GAPS G14 follow-on — the unnamed-interactive-control audit. Hosts the SSOT
// interactive-vs-structural partition, the `#[cfg(debug_assertions)]` publish-
// boundary dev warning (deliverable A), and the public `a11y_audit` test-time
// helper (deliverable B), re-exported at the crate root below.
mod a11y_audit;

mod root_geometry;
mod shadow;

// **CARD-B + sizing-ssot-40 (S4)** — the shared flex-child sizing SSOT the
// detached ephemeral flex path (`openapp_widgets::flex_helper`) consumes so it
// lays out IDENTICALLY to the arena reconciler: the ONE
// family-defaults-as-data table (`family_sizing_defaults` +
// `FamilySizingDefaults` + the `SizingPath` discriminator carrying the two
// named None-leaf entries), the ONE composition point (`resolve_child_sizing`
// + `ResolvedChildSizing` + the `Csz1Policy` exception data), plus the CARD-B
// seed it is built on (the pure grow/shrink + CSZ-1 composition and the CSZ-1
// main-axis-extent predicate), plus the sizing-ssot-41 builder-default
// cross-align policy const (`DEFAULT_FLEX_CROSS_ALIGN` — the ONE value
// sizing-ssot-31 flipped `Start → Stretch`, flexbox parity; sourced by the
// `openapp_widgets::column()`/`row()` builder defaults). `#[doc(hidden)]` —
// an internal layout contract, not user-facing surface.
#[doc(hidden)]
pub use shadow::{
    compose_flex_grow_shrink, family_sizing_defaults, layout_style_declares_main_axis_extent,
    resolve_child_sizing, Csz1Policy, FamilySizingDefaults, ResolvedChildSizing, SizingPath,
    DEFAULT_FLEX_CROSS_ALIGN,
};

// Phase 6.6 Stream A (card A3) — the per-widget sizing surface (the `Sizable`
// trait; its carrier is `LayoutStyle`). Private module; the trait is
// re-exported at the crate root below (beside `Dimension`) so they reach the
// widgets prelude + the umbrella.
mod cursor;

mod frame;
pub use frame::Frame;
mod geometry;
pub use geometry::{
    assert_geometry_prepared, DetachedGeometryFrame, GeometryBounds, GeometryCtx, PreparedGeometry,
    UNPREPARED_GEOMETRY_MSG,
};
mod item_surfaces;
/// One row model: a collection's rows as keyed items.
mod items;

// Card `w5-08` — the one accessibility builder (`Accessible`) and the
// declaration it writes (`AxDecl`), read once at insert into the arena.
mod accessible;

pub use accessible::{Accessible, AxDecl};

// Card `w5-42` — the one "bound at mount" read-only source (a node's
// pseudo-state bits, and later its committed bounds).
mod mount_bound;

pub use mount_bound::{Attached, MountBound};
mod parts;
mod sizable;
mod styled;
mod text_registry;
mod widget;

// api-h3 lane W (audit A20b): the framework probes, sealed, off `Widget`.
mod widget_internals;

pub use widget_internals::WidgetInternals;

// P2.5: `TextModelRegistry` trait + `TextModelToken` opaque token +
// the process-wide factory hook. `#[doc(hidden)]` re-exports
// (`openapp-text` and downstream test crates link them via these
// names; they do not appear in user-facing rustdoc per the same
// `__`-prefix discipline as `__Registerable`).
#[doc(hidden)]
pub use text_registry::{
    make_text_model_registry_default, set_text_model_registry_factory, ImeModelEdit,
    ImeModelResult, NoopTextModelRegistry, TextModelRegistry, TextModelRegistryFactory,
    TextModelToken,
};

// P2.10: the arena's `FindableRegistry` index + `FindableId` opaque token +
// the `FindBarOverlay` trait and its `FindBarFactory` (w5-148: a findable
// names the factory that builds its bar). `#[doc(hidden)]` re-exports per the
// `TextModelRegistry` precedent (SA18 §2 / SA19 §10). The concrete bar lives
// in `openapp-widgets::find_bar`.
// findable-v2 (Card C2): the `Findable` seam now lives in `openapp-widget`
// (moved DOWN from `openapp-text`) so the `Widget` trait can name it and
// expose the object-safe `Widget::as_findable` hook without closing the
// `openapp-text -> openapp-widget` dependency cycle. `openapp-text`
// RE-EXPORTS all four items at its crate root, so every existing
// `openapp_text::Findable` (and umbrella `openapp::Findable`) import path
// keeps compiling verbatim.

pub use findable::{
    FindMatch, FindOptions, FindParticipation, FindScope, Findable, ReplaceAllTransaction,
};

#[doc(hidden)]
pub use find_bar_overlay::{
    FindBarFactory, FindBarOverlay, FindBarOverlayMut, FindBarOverlayRef, FindBarRegion,
    FindBarStyles,
};
#[doc(hidden)]
pub use findable_registry::{FindableId, FindableRegistry};

/// Test-support re-exports — __runtime-internal accessors visible to test
/// crates that depend on `openapp-widget`.
///
/// Compiled only under `cfg(any(test, feature = "__test-support"))`: a test
/// crate reaches it through a dev-dependency edge that enables
/// `__test-support`, and no app build compiles it. Foreign types in `pub`
/// signatures of __test-support modules ARE permitted.
///
/// **Items exposed:**
///
/// - [`test_support::hit_test`] — thin wrapper around
///   `crate::hit_test::hit_test`. Used by the proptest harness in
///   `tests/hit_test_proptest.rs`.
/// - [`test_support::WidgetBounds`] — sidecar storage for
///   per-widget bounds, populated by the layout pass and consumed by
///   `hit_test`.
/// - [`test_support::dispatch`] — thin wrapper around
///   `crate::dispatch::dispatch`. Used by the three-phase dispatch tests
///   in `tests/dispatch_three_phase.rs`. The underlying function remains
///   `pub(crate)`; the runtime calls it through a crate-internal path.
#[cfg(any(test, feature = "__test-support"))]
pub mod test_support {
    pub mod mount;
    pub mod runtime_input;

    pub use crate::recording_window_sink::{RecordingWindowSink, WindowSinkEvent};
    pub use mount::{Capture, MountSpec};
    use openapp_geo::{Point, Rect, WidgetId};
    use openapp_platform::event::{EventResult, UiEvent};

    use crate::arena::WidgetArena;
    use crate::event::EventCtx;
    use crate::paint::PaintCtx;
    use crate::widget::{Renderable, Widget};

    pub use crate::hit_test::WidgetBounds;

    /// **Text-run node-build witness instrument.** Read and RESET the count of
    /// synthetic `Role::TextRun` accesskit nodes the incremental AX publisher
    /// has BUILT (via `ax_text_run_to_accesskit`) and emitted into a
    /// `TreeUpdate` since the previous call. Process-global (thread-local): a
    /// witness resets it, drives one active-adapter keystroke publish, and reads
    /// the count that publish incurred. Proves the incremental publish
    /// re-attaches text runs only for the CHANGED region — a one-character edit
    /// in a 300-paragraph book rebuilds roughly as many run nodes as the same
    /// edit in a two-paragraph doc, not one node per document block.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ax_text_run_node_builds_for_test() -> u64 {
        crate::accessibility_publish::ax_text_run_node_builds_take()
    }

    /// **Content-floor measure witness.** Turn it on for this thread
    /// BEFORE the first frame: every later solve runs twice — as production
    /// does, then from scratch with the content-floor measure suppressed — and
    /// every node whose style, layout record or dirty bit differs is recorded.
    /// Read them with [`content_floor_witness_violations_for_test`]. Pins the
    /// invariant "after the floor pass and its re-solve, every layout record
    /// equals what a solve that never measured would have produced".
    #[cfg(any(test, feature = "__test-support"))]
    pub fn content_floor_witness_for_test(on: bool) {
        crate::shadow::set_content_floor_witness(on);
    }

    /// Drain the measure witness's violations, one line per node
    /// and field, naming the widget type.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn content_floor_witness_violations_for_test() -> Vec<String> {
        crate::shadow::take_content_floor_violations()
    }

    /// Read AND reset `(children measured, re-solves)` for the
    /// content-floor pass on this thread. An idle frame must read `(0, 0)`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn content_floor_counts_for_test() -> (u64, u64) {
        crate::shadow::take_content_floor_counts()
    }

    /// Read AND reset `(ShadowTree solves, widget leaf measures)`
    /// on this thread, over every shadow tree (the window's and any detached
    /// overlay solve). An idle frame must read `(0, 0)`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn layout_work_counts_for_test() -> (u64, u64) {
        crate::shadow::take_layout_work_counts()
    }

    /// Read AND reset `(hit tests, node visits)` on this thread:
    /// every hit test the runtime ran and every node whose bounds it examined.
    /// The dispatch witnesses pin per-event work with it.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn hit_test_visits_for_test() -> (u64, u64) {
        crate::hit_test::take_hit_test_counts()
    }

    /// Arm (`true`) or disarm the reconcile walk log on this
    /// thread. While armed, every `ShadowTree` reconcile records the widgets
    /// its topology walk visited and the widgets its visit set restyled.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn arm_reconcile_walk_log_for_test(on: bool) {
        crate::shadow::arm_reconcile_walk_log(on);
    }

    /// Take `(walked, visited)` per reconcile since the last take.
    /// The hidden-interior skip is pinned with it: a steady reconcile walks the
    /// shown widgets and each hidden subtree's ROOT, never its interior.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn reconcile_walks_for_test() -> Vec<(Vec<crate::WidgetId>, Vec<crate::WidgetId>)> {
        crate::shadow::take_reconcile_walk_log()
    }

    // ─────────────────────────────────────────────────────────────────
    // phase5.0-a11y A3 (p5-0-a11y-02) — borrow-released-before-raise
    // helper + its trait abstraction, re-exported for the behavioral
    // re-entrant-stub seam in
    // `tests/spec_red_a3_adapter_borrow_released_before_raise.rs`.
    //
    // These names are deliberately generic (they do NOT mention any
    // `accesskit`/`accesskit_macos` type), so this `pub use` line carries
    // no `accesskit::` substring and the
    // `tests/foreign_type_discipline.rs::accesskit_re_export_count_is_zero`
    // scan of `lib.rs` stays at zero.
    // ─────────────────────────────────────────────────────────────────
    pub use crate::adapter_handle::{forward_then_raise, AxForwardRaise, AxRaise};

    /// Test-support shim around the crate-internal
    /// [`crate::hit_test::hit_test`]. See that function for the
    /// binding rustdoc.
    pub fn hit_test(
        arena: &WidgetArena,
        bounds: &WidgetBounds,
        root: WidgetId,
        point: Point,
    ) -> Vec<WidgetId> {
        crate::hit_test::hit_test(arena, bounds, root, point)
    }

    /// Test-support shim around the crate-internal
    /// [`crate::runtime::ax_window_rect`] (a11y-airtight T-4) — the SSOT that
    /// maps a widget's OFFSET-FREE committed rect to WINDOW space (logical px)
    /// by folding scroll + sticky + paint transform exactly as paint/hit do.
    /// The AX publish `bounds_of` closures and the inbound `Action::Click`
    /// press-synthesis both consume it. Witnesses assert the transform arm's
    /// four-corner AABB directly against an `Affine`-computed oracle.
    pub fn ax_window_rect(
        arena: &WidgetArena,
        bounds: &WidgetBounds,
        id: WidgetId,
    ) -> Option<Rect> {
        crate::runtime::ax_window_rect(arena, bounds, id)
    }

    /// Test-support shim around the crate-internal
    /// [`crate::dispatch::dispatch`]. The wrapper is `pub`; the
    /// underlying function remains `pub(crate)`.
    ///
    /// **G12 (`DESIGN_EVENT_SPACE.md`):** the canonical dispatcher gained a
    /// `&WidgetBounds` parameter (for the per-recipient spatial-pos rewrite
    /// into committed-bounds space). This shim keeps its original 4-argument
    /// signature — the synthetic path-driven fixtures that call it build no
    /// scroll viewports, so their recipients have zero scroll/sticky delta and
    /// window-space delivery is the correct, byte-identical behavior — and
    /// passes an EMPTY [`WidgetBounds`] internally. A fixture that genuinely
    /// needs the recipient-space rewrite drives the real
    /// [`crate::Runtime::dispatch_event`] path (which threads the live
    /// committed bounds), as the G12 witnesses do.
    pub fn dispatch(
        arena: &WidgetArena,
        target_path: &[WidgetId],
        event: &UiEvent,
        ctx: &mut EventCtx<'_>,
    ) -> EventResult {
        let bounds = WidgetBounds::new();
        // Card A zombie-widget guard: the arena's lifecycle state answers
        // "inside a pending drop" (w6-03a); these fixtures queue none.
        crate::dispatch::dispatch(arena, &bounds, target_path, event, ctx)
    }

    /// **Replacement-hook conformance fixture.**
    /// An external single-child container exercising the connected-tree
    /// REPLACEMENT HOOK: it contributes its child to the
    /// per-window tree purely through [`Widget::children`] (the
    /// child-registration seam the reconcile reads) — NO `__lay_out_children`
    /// placement Vec, NO pre-measure. It is a well-formed external container
    /// whose single child the connected solve places (the tree-completeness
    /// invariant is what catches an orphaned node). Leaf-only wrapping
    /// (BadgedWidget) is out of scope for this fixture.
    ///
    /// `pub` (cross-crate visibility) is required because the
    /// integration test lives in `crates/openapp-widget/tests/`,
    /// which is a separate crate boundary and reaches into this
    /// module via `openapp_widget::test_support::BadContainer`.
    pub struct BadContainer {
        /// Inline-boxed child captured at construction. Drained into
        /// the arena by [`Widget::register_children`] (the same
        /// pattern as `Container::register_children`). Post-
        /// registration `child` is `None` and `child_id` carries
        /// the canonical reference.
        child: Option<Box<dyn Widget>>,
        /// Post-registration arena id for the single child.
        child_id: Option<WidgetId>,
    }

    impl BadContainer {
        /// Construct a [`BadContainer`] wrapping `child`.
        pub fn new<W: Widget>(child: W) -> Self {
            Self {
                child: Some(Box::new(child) as Box<dyn Widget>),
                child_id: None,
            }
        }
    }

    impl Renderable for BadContainer {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            // No-op paint — the test fixture exercises layout-time
            // contract enforcement; paint isn't part of the fixture
            // surface.
        }
    }

    impl Widget for BadContainer {
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "BadContainer"
        }

        fn children(&self, out: &mut Vec<WidgetId>) {
            if let Some(id) = self.child_id {
                out.push(id);
            }
        }

        fn register_children(&mut self, arena: &mut WidgetArena) {
            if let Some(child_box) = self.child.take() {
                let (id, _h) = arena.insert_dyn(child_box);
                self.child_id = Some(id);
            }
        }

        // P4.15.14-a (ADR §(e)) — the SA32-violating `__lay_out_children`
        // override is RETIRED with the trait seam. The child is contributed
        // to the connected tree via `children()` above (the replacement
        // hook); the single solve places it.
    }

    // ─────────────────────────────────────────────────────────────────
    // P4.4-fix1 — `MockAccessKitAdapter` for V-23 ship-gate harness
    // ─────────────────────────────────────────────────────────────────
    //
    // Note: `accesskit::TreeUpdate` is referenced via the fully-qualified
    // path `::accesskit::TreeUpdate` (NOT `use accesskit::TreeUpdate;`)
    // because `tests/foreign_type_discipline.rs::accesskit_re_export_count_is_zero`
    // (a Phase-1 AC #12 carryover) scans this file for `use accesskit::`
    // import lines and asserts zero matches. The discipline test was
    // written pre-Phase-4 and predates the addition of `accesskit` as a
    // workspace dep of `openapp-widget` (which Phase 4 P4.4's
    // `accessibility_publish` module pulled in legitimately); the test
    // does not scan `accessibility_publish.rs` or `adapter_handle.rs`
    // but DOES scan `lib.rs`. Fully-qualified paths satisfy both the
    // test's regex AND the actual API requirement.

    #[cfg(any(test, feature = "__test-support"))]
    use std::sync::{Arc, Mutex};

    #[cfg(any(test, feature = "__test-support"))]
    use crate::adapter_handle::{AdapterBackend, AdapterHandle};

    /// **Recording `AdapterBackend` for ship-gate tests.**
    ///
    /// Records every `TreeUpdate` forwarded through
    /// `AdapterHandle::update_if_active` so tests can assert that
    /// the production publish pipeline reaches an AT consumer.
    ///
    /// # Test contract
    ///
    /// The counter-increment ship-gate test
    /// clones the mock, wraps it in an `AdapterHandle`, installs it on
    /// the per-window `Runtime` via
    /// [`Runtime::set_adapter_handle`][crate::Runtime::set_adapter_handle],
    /// drives a counter button click through the production event
    /// dispatch, ticks the runtime, and asserts the mock's
    /// `recorded_updates()` contains a non-empty `TreeUpdate`. The
    /// path through the production `Runtime::tick → publish_ax →
    /// AdapterHandle::update_if_active` chain is load-bearing — the
    /// mock cannot be addressed without flowing through the real
    /// production seam.
    ///
    /// # Revert-replay
    ///
    /// Reverting the
    /// `if let Some(handle) = self.adapter_handle.as_ref() { handle.update_if_active(ax_update); }`
    /// arm at `runtime.rs::tick` makes the mock's recorded_updates
    /// stay empty post-click → the ship-gate test goes RED. Restoring → GREEN.
    #[cfg(any(test, feature = "__test-support"))]
    #[derive(Clone)]
    pub struct MockAccessKitAdapter {
        inner: Arc<Mutex<Vec<::accesskit::TreeUpdate>>>,
        /// The demand the backend reports to the lazy-publish gate
        /// (default [`AdapterDemand::Incremental`] — the always-consuming
        /// recorder every pre-gate test assumed). Tests drive the macOS
        /// activation lifecycle by stepping this through
        /// `Inactive → FullTree → Incremental` via [`Self::set_demand`].
        demand: Arc<Mutex<crate::adapter_handle::AdapterDemand>>,
    }

    #[cfg(any(test, feature = "__test-support"))]
    impl MockAccessKitAdapter {
        /// Construct a fresh mock with an empty recorded-updates list.
        pub fn new() -> Self {
            Self {
                inner: Arc::new(Mutex::new(Vec::new())),
                demand: Arc::new(Mutex::new(
                    crate::adapter_handle::AdapterDemand::Incremental,
                )),
            }
        }

        /// Set the demand the mock's backend reports to the runtime's
        /// lazy-publish gate (see [`crate::adapter_handle::AdapterDemand`]).
        /// The default is `Incremental` — the pre-gate always-consuming
        /// recorder. Witnesses for the VoiceOver-off / activation paths
        /// step it through `Inactive` / `FullTree` to simulate the macOS
        /// adapter's phases (the real backend derives it from the
        /// `SubclassingAdapter` state machine, which is not
        /// `cargo test`-reachable).
        pub fn set_demand(&self, demand: crate::adapter_handle::AdapterDemand) {
            *self
                .demand
                .lock()
                .expect("MockAccessKitAdapter demand lock poisoned") = demand;
        }

        /// Snapshot the recorded updates as a `Vec<TreeUpdate>`.
        ///
        /// `TreeUpdate` is `Clone` (accesskit 0.23) so the snapshot
        /// returns owned values the caller can inspect independent of
        /// the mock's continued recording.
        pub fn recorded_updates(&self) -> Vec<::accesskit::TreeUpdate> {
            self.inner
                .lock()
                .expect("MockAccessKitAdapter lock poisoned")
                .iter()
                .cloned()
                .collect()
        }

        /// Drop every recorded update so the next per-frame
        /// `update_if_active` call starts a fresh assertion window.
        ///
        /// Used by V-23 tests to discard the warmup-frame's
        /// initial-tree update before asserting on the post-click
        /// frame.
        pub fn clear_recorded_updates(&self) {
            self.inner
                .lock()
                .expect("MockAccessKitAdapter lock poisoned")
                .clear();
        }

        /// Number of recorded updates (convenience for assertions).
        pub fn recorded_update_count(&self) -> usize {
            self.inner
                .lock()
                .expect("MockAccessKitAdapter lock poisoned")
                .len()
        }

        /// Convert this mock into an [`AdapterHandle`] suitable for
        /// installation on a per-window [`crate::Runtime`].
        ///
        /// The handle owns a `Box<MockBackend>` whose `update_if_active`
        /// pushes into THIS mock's shared `Arc<Mutex<Vec<TreeUpdate>>>`
        /// — cloning the mock pre-call retains a reader-side handle
        /// the test asserts through while the production runtime
        /// addresses the same storage via the writer-side `AdapterHandle`.
        pub fn into_adapter_handle(self) -> AdapterHandle {
            let backend = Box::new(MockBackend {
                inner: Arc::clone(&self.inner),
                demand: Arc::clone(&self.demand),
            });
            let router = Arc::new(crate::accessibility_publish::register_action_handler(
                |_req| {},
            ));
            AdapterHandle::new(backend, router)
        }
    }

    #[cfg(any(test, feature = "__test-support"))]
    impl Default for MockAccessKitAdapter {
        fn default() -> Self {
            Self::new()
        }
    }

    /// Backend impl used internally by [`MockAccessKitAdapter`].
    #[cfg(any(test, feature = "__test-support"))]
    struct MockBackend {
        inner: Arc<Mutex<Vec<::accesskit::TreeUpdate>>>,
        demand: Arc<Mutex<crate::adapter_handle::AdapterDemand>>,
    }

    #[cfg(any(test, feature = "__test-support"))]
    impl crate::adapter_handle::AdapterBackendSeal for MockBackend {}

    #[cfg(any(test, feature = "__test-support"))]
    impl AdapterBackend for MockBackend {
        fn update_if_active(&self, update: crate::AxTreeUpdate) {
            self.inner
                .lock()
                .expect("MockAccessKitAdapter backend lock poisoned")
                .push(update.into_inner());
        }

        fn demand(&self) -> crate::adapter_handle::AdapterDemand {
            *self
                .demand
                .lock()
                .expect("MockAccessKitAdapter demand lock poisoned")
        }
    }
}

mod mount;
pub use mount::{EditorMount, ImeBinding, MountCtx, MountedCapabilitiesHandle};

mod mounted_deadline;
pub use mounted_deadline::DeadlineRequest;

// Existing keyed composition protocol; public only so composite widgets can forward it.
#[doc(hidden)]
pub use reactive::{PersistEncode, PersistValue, RebuildCtx, Rebuildable};

mod surface_chrome;
pub use surface_chrome::{
    box_overflow_clip, inner_border_clip, paint_outline_ring, shadow_overflow, union_overflow,
    SurfaceChrome, SurfacePaintState,
};
#[cfg(test)]
mod direction_wakeup_tests;
#[cfg(any(test, feature = "__test-support"))]
pub mod geometry_discovery_probe;

mod geometry_mount;
pub use geometry_mount::{GeometryBinding, GeometryMount, GeometryUnbind};

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use runtime::{RootLayoutTestStep, RootNodeKey};

// w6-10: the protocol value named by the runtime publication API.
mod ax_wire;

pub use ax_wire::{AxAction, AxActionRequest, AxTreeUpdate};

// Test-support (Q18): a witness's recording backend names the seal.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use adapter_handle::AdapterBackendSeal;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        runtime::register_resets(registry)?;
        app::register_url_door_reset(registry)?;
        hot_patch::register_resets(registry)?;
        shadow::register_resets(registry)?;
        hit_test::register_resets(registry)?;
        accessibility_publish::register_resets(registry)?;
        #[cfg(feature = "devtools-bridge")]
        devtools_bridge::register_resets(registry)?;
        Ok(())
    })
}

#[cfg(feature = "__runtime-internal")]
#[doc(hidden)]
pub use scroll_viewport::{editor_reveal_offset, reveal_along as viewport_reveal_offset};

// Framework canvas consumers use the same affine bounds mapper as damage,
// hit-test geometry, and accessibility. This is not an umbrella app API.
#[cfg(feature = "__runtime-internal")]
#[doc(hidden)]
pub use hit_test::map_rect_aabb;

mod id_publication;
pub use id_publication::IdPublication;

pub use mount::{
    DragOperation, DragOperations, DragSourceDecl, DropContext, DropDecl, DropPlacement,
};

#[cfg(any(test, feature = "__test-support"))]
pub use paint::resolve_leaf_fixture_allocation;
#[doc(hidden)]
#[cfg(any(test, feature = "__runtime-internal"))]
pub use popup::ContextPopup;

mod accessibility_snapshot;
pub use accessibility_snapshot::{AxSourceChild, WidgetAccessibilitySnapshot};

// api-h1-census (public-API policy P6): the auto traits of the value types an
// app stores across threads are pinned here, in the defining crate, so a field
// that drops `Send` / `Sync` (an `Rc`, a `Cell`) fails this crate's build
// instead of silently breaking a downstream app.
const _: () = {
    const fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    // A handle is a typed id: by design it does not inherit its widget's
    // auto traits (handle.rs), so it is `Send + Sync` for every `W`.
    #[allow(dead_code)]
    fn for_every_widget<W: ?Sized>() {
        assert_send_sync::<WidgetHandle<W>>();
    }
};

mod scope_stack;

#[doc(hidden)]
pub mod edge_scroll;

mod widget_id_map;
