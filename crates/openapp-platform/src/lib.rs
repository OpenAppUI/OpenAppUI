//! OS-level abstractions: window creation, the event loop, native menus,
//! clipboard, file dialogs, the IME state machine and the render-backend
//! election, on macOS, Windows and Linux.
//!
//! - The event vocabulary ([`UiEvent`], [`Key`], [`MouseButton`],
//!   [`Modifiers`], [`EventResult`], [`WidgetId`]) and the [`CursorIcon`]
//!   vocabulary (re-exported from `openapp-geo`).
//! - Windows: [`WindowConfig`], [`WindowChrome`], [`WindowId`],
//!   [`WindowHandle`], the [`App`] trait, [`NextWake`] and [`run_app`].
//!   Internally a `winit::application::ApplicationHandler` shim translates
//!   winit events to [`UiEvent`]s and dispatches paint requests through
//!   `&mut dyn Painter`; winit types never appear in a public signature.
//! - The [`Clipboard`] (text and HTML), the file dialogs ([`FileDialog`] /
//!   [`FileFilter`]) and the [`Shortcut`] accelerator type.
//! - The [`ImeState`] / [`ime::ImeStateMachine`] / [`ime::ImeTransition`]
//!   vocabulary: a pure-Rust state machine (winit owns each host's native
//!   text-input plumbing).
//! - [`PlatformError`] and the [`MenuPolicy`] / [`ContextMenuPolicy`]
//!   presentation policies.

#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod app;
mod main_thread_notifier;
pub use main_thread_notifier::MainThreadNotifier;
pub mod backend;
/// Custom window chrome: the title-bar hit map shared by the live window loop
/// and the headless harness.
pub(crate) mod chrome;
pub mod clipboard;
pub mod clock;

pub mod dialog;

pub mod error;
pub mod event;
pub(crate) mod event_translate;
pub mod find_bar;

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
pub mod ime;

pub mod ime_registry;
pub mod ime_trace;

// hu-09 — record & replay: the `InputTrace` text format + env-gated recorder.
// The recorder (`record`) is the only production entry; the format vocabulary
// (`InputTrace` / `TraceStep` / `TraceEvent` / `parse`) is consumed by the
// harness `replay` and its witnesses.
pub mod input_trace;

mod memo_eq_impls;
mod quit;
mod trace_string;
pub use quit::{CloseDecision, ClosePolicy, QuitDecision, QuitPolicy, QuitReason};
pub mod pointer;
pub use pointer::PointerFacts;
pub mod shortcut;

// findable-v2 Card C5 — the reusable two-way durable-facade primitive the
// FindBar `search_text` + `scope` config are expressed on. Crate-private:
// the type is `pub(crate)`, so the module is private.
mod two_way_facade;

pub mod window;

// api-deref-removal: the intents a window was opened with, read back on its handle.
pub mod window_intents;

mod window_owner;
pub mod window_size_registry;

// P4.26a — HotkeyService trait + MockHotkeyService __test-support mock.
// The trait is public unconditionally so future P4.27a (production OS
// hotkey monitor) can name it; `MockHotkeyService` + the install /
// `current_hotkey_service` slot are gated `#[cfg(any(test, feature =
// "__test-support"))]` per Q18 __test-support exemption.
pub mod hotkey_service;

// Test-support synthetic event-injection harness (Q19 / P0.14). Gated so
// production builds never see the entry point. The soak ship-gate at
// `tests/p0_14_phase0_soak.rs` is the canonical consumer.
#[cfg(any(test, feature = "__test-support"))]
pub mod run_synthetic;

// P3.3.1 V-23 BINDING — In-process headless test harness that drives a
// real `App` through frames with a real Skia raster painter so V-23
// tests can sample pixels after each frame. The canonical consumer is
// `tests/v23_todo_user_binary.rs` (the first V-23 ship-gate; covers
// `examples/todo`'s 6 documented observations). See the module-level
// rustdoc for the Path A vs Path B decision recorded against the P3.3.1
// card spec.
//
// Native fixtures require both test support and Skia. Portable test seams
// remain available through __test-support without the native archive.
#[cfg(all(feature = "__test-support", feature = "skia"))]
pub mod headless;

/// Typed test event declarations; no dispatch or coordinate conversion.
#[cfg(any(test, feature = "__test-support"))]
pub mod input_recipe;
/// Explicit test queries, matched by the receiving widget runtime.
#[cfg(any(test, feature = "__test-support"))]
pub mod query;

// w6-06a — the ONE owner of the thread's clock override (the harnesses and the
// input-trace tests all go through it).
#[cfg(any(test, feature = "__test-support"))]
pub mod clock_scope;

/// `macos::appearance::test_support::SystemThemeBackend`
/// is the test-double for the NSAppearance KVO seam test in
/// `openapp-style`. The whole `macos` module is exposed publicly so
/// the dev-dep cycle (style→platform dev-dep) can reach
/// `appearance::test_support` through the public surface; the
/// `clipboard` / `dialog` submodules stay `pub(crate)` per their own
/// `mod.rs` declarations.
#[cfg(target_os = "macos")]
pub mod macos;

/// Windows-specific platform backends.
/// Declared unconditionally: the target-independent `window_handle`
/// submodule (a `RawWindowHandle` match) is compiled and witnessed on every
/// host; every submodule that touches `windows-rs` is `#[cfg(windows)]`
/// inside `windows/mod.rs`, so the non-Windows graph stays free of it.
pub mod windows;

/// Linux platform seams. Raw-handle decisions compile on every host;
/// submodules that use Linux-only APIs must gate those APIs locally.
pub mod linux;

/// Platform-neutral inbound launch routes — deep links + open-documents —
/// with the cold-launch queue. The macOS
/// Apple-Event handlers and the Windows argv/pipe routes are producers;
/// the umbrella `WidgetApp` is the consumer.
pub mod launch_routes;

/// A typed `Send` handle a worker writes a main-thread `Signal` through.
pub mod signal_sender;
pub use crate::signal_sender::SignalSender;

pub mod accessibility;

// `wake_event_loop` — async-audit-fix 2026-06-10 (deficiency A2 wiring):
// the cross-thread event-loop wake handle the `openapp-widget` layer hands
// to `openapp_async::install_spawner_with_waker` (ARCH §13.2/§13.3).
pub use crate::app::{
    run_app, wake_event_loop, App, AxGesture, AxHit, AxPressRefused, AxPublishedActions, AxTarget,
    DispatchedEvent, FrameDebt, FrameReport, HeadlessAnswer, HeadlessAxDemand, HitEntry, HitLayer,
    NextWake,
};

// `request_quit` / `quit_requested` — the application-requested graceful
// quit API (a File → "Exit" menu item, a command handler, an
// "unsaved-changes → quit anyway" dialog). Cross-platform companion to the
// macOS app-menu Quit (`terminate:`), but routed through the framework's
// own shutdown so per-window cleanup runs. See `request_quit`'s rustdoc.
pub use crate::app::{quit_requested, request_quit};

/// Inject a pre-decision session request for headless policy witnesses.
#[cfg(any(test, feature = "__test-support"))]
pub use crate::app::request_os_quit_for_test;

// `run_app_pumped` — the bounded real-loop test seam (one pumped run
// per process; see its rustdoc for the winit recreation-latch
// contract). Gated identically to `run_synthetic` / `headless` (Q18
// __test-support exemption); the canonical consumer is xtask's
// `pumped-ledger1-probe` subprocess scenario.
#[cfg(any(test, feature = "__test-support"))]
pub use crate::app::run_app_pumped;

// Let `run_app` build its event loop off the main thread on Linux/Windows;
// winit refuses by default, but the in-process real-window test runs on a
// libtest worker thread. Test-support only.
#[cfg(all(any(target_os = "linux", windows), feature = "__test-support"))]
pub use crate::app::allow_event_loop_off_main_thread_for_test;

#[doc(hidden)]
pub use crate::app::enter_window_trace_scope;

/// Workspace-only plumbing — OUTSIDE semver. The umbrella never re-exports
/// this module.
#[doc(hidden)]
pub mod __private {
    /// A [`WindowHandle`](crate::WindowHandle) for the live window `id`, or
    /// `None` when `id` names no live window. Main thread. The widget runtime's
    /// door from a widget event to its own window.
    pub fn window_handle(id: crate::WindowId) -> Option<crate::WindowHandle> {
        crate::window::live_window_handle(id)
    }

    /// The framework `App`'s door onto [`MainThreadNotifier`](crate::MainThreadNotifier):
    /// wrap the process-global settle latch `openapp-async` owns (this crate never
    /// depends on it). A custom `App` never builds one.
    pub fn main_thread_notifier(
        latch: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    ) -> crate::MainThreadNotifier {
        crate::MainThreadNotifier::from_latch(latch)
    }

    /// Encode a terminated Windows (UTF-16) string, rejecting an embedded
    /// terminator — the native-string admission the Windows service backends
    /// share. Not app identity API: [`crate::identity`] carries only the
    /// validators.
    pub fn wide_null(text: &str) -> Result<Vec<u16>, crate::PlatformError> {
        crate::identity::wide_null(text)
    }

    /// [`wide_null`] over already-wide units (a path's), preserving unpaired
    /// surrogates.
    pub fn wide_null_units(
        units: impl IntoIterator<Item = u16>,
    ) -> Result<Vec<u16>, crate::PlatformError> {
        crate::identity::wide_null_units(units)
    }

    /// Register a FRAMEWORK subsystem's synchronous window-close hook: it runs
    /// inside the canonical teardown, before the app-facing
    /// [`window_closed`](crate::window_closed) event fires. For thread-global
    /// per-window caches (menus, toasts, DevTools, action owners) that must be
    /// evicted at teardown and have no owner to keep a subscription alive.
    /// Idempotent per fn pointer.
    pub fn register_window_close_hook(hook: fn(crate::WindowId)) {
        crate::window::register_window_close_hook(hook);
    }

    /// The Close Window menu role's door: the user's close of `window`,
    /// queued for the next drain and decided there by the window's
    /// [`ClosePolicy`](crate::ClosePolicy), exactly as its close button is.
    pub fn request_user_window_close(window: crate::WindowId) {
        crate::window::request_user_window_close(window);
    }

    /// The AccessKit action (and payload) a headless
    /// [`AxGesture`](crate::AxGesture) performs — the gesture is matched only
    /// here, at home (api-h2 lane E2); the widget runtime's `ax_perform`
    /// routes the answer through the production action queue.
    pub fn ax_gesture_to_accesskit(
        gesture: crate::AxGesture,
    ) -> (accesskit::Action, Option<accesskit::ActionData>) {
        match gesture {
            crate::AxGesture::Press => (accesskit::Action::Click, None),
            crate::AxGesture::Focus => (accesskit::Action::Focus, None),
            crate::AxGesture::SetValue(value) => (
                accesskit::Action::SetValue,
                Some(accesskit::ActionData::NumericValue(value)),
            ),
        }
    }
}

// Phase 7 / E3 (card p7-04a) — the render-backend election surface: the
// `Backend` enum (the D2 default flip resolves `Backend::Auto` to Metal on
// macOS), the pure `resolve_backend` election fn, its `ResolvedBackend` result,
// and the `DeviceHandle` device-init payload (R1 — ONE election shape). The
// per-window selector is `WindowConfig::backend` (default `Backend::Auto`).
//
// **Enum home = the crate root (p7-03 / E2).** The `Backend` enum is DECLARED
// here, not in `backend.rs`, because two source-presence witnesses read disjoint
// file sets: p7-04a's `p7_e3_backend_election_auto_to_metal.rs` reads
// {app.rs, lib.rs, backend.rs}; p7-03's `p7_e2_per_window_backend_field_source_presence.rs`
// reads {window.rs, lib.rs}. `lib.rs` is the ONE file both consult, so the
// SINGLE `pub enum Backend` declaration here greens both with no second copy
// (SSOT). `backend.rs` (the election logic) names it through this crate-root
// re-export (`use crate::Backend`).
pub use crate::backend::{resolve_backend, DeviceHandle, ResolvedBackend};

// plat-16a (ruling R13): the platform-injected election + the per-platform
// native-GPU-backend table. A SEPARATE single-line `pub use` on purpose — the
// p7 enum source-presence witness slices from the first "enum Backend" text to
// the first line-leading `}`, so a wrapped `pub use { .. }` here would end its
// slice before the enum body.
pub use crate::backend::{native_gpu_backend, resolve_backend_for};

/// The render backend a window presents through.
///
/// `#[non_exhaustive]` so a future backend is a non-breaking addition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Backend {
    /// CPU raster — always available; the universal fallback when no GPU
    /// device can be created.
    Softbuffer,
    /// macOS GPU (Metal/Ganesh) — the default on macOS, elected via
    /// [`Backend::Auto`] when `MTLCreateSystemDefaultDevice()` succeeds.
    Metal,
    /// Windows + Linux GPU (Vulkan/Ganesh) — the native GPU backend off macOS,
    /// elected via [`Backend::Auto`] when the
    /// Vulkan loader and a device come up. One Skia backend for both platforms;
    /// only the surface extension differs.
    Vulkan,
    /// Pick the best available backend — **the default**. Tries the
    /// platform's native GPU backend ([`native_gpu_backend`]: Metal on macOS,
    /// Vulkan on Windows/Linux) and falls back to Softbuffer when no device
    /// comes up or the GPU path is not compiled in.
    Auto,
}
pub use crate::clipboard::{
    Clipboard, ClipboardFormat, ClipboardPasteRefused, MAX_CLIPBOARD_HTML_BYTES,
    MAX_CLIPBOARD_TEXT_BYTES,
};
pub use crate::dialog::{FileDialog, FileFilter};
pub use crate::error::{ContextMenuPolicy, MenuPolicy, PlatformError};
pub use crate::event::{EventResult, Key, Modifiers, MouseButton, ScrollPhase, UiEvent, WidgetId};
pub use crate::find_bar::{FindBarController, FindOptions, FindQueryStatus, FindScope};
pub use crate::ime::{ImeState, ImeStateMachine, ImeTransition};
pub use crate::ime_registry::{ime_state_for, ImeStateHandle};
pub use crate::shortcut::{EditCommand, ModifierMatch, Shortcut};
pub use crate::window::{
    focused_window, request_window_close, request_window_op, window_closed, ThemeIntent,
    WindowChrome, WindowConfig, WindowHandle, WindowId, WindowKind, WindowOp,
    DEVTOOLS_WINDOW_TITLE,
};
pub use crate::window_size_registry::{window_size_for, WindowSizeHandle};
pub use openapp_geo::CursorIcon;

// P4.26a — Re-export the HotkeyService trait + Hotkey enum at the crate
// root for consumer ergonomics (matches the shortcut / WindowHandle
// pattern). The __test-support `MockHotkeyService` + `MockHandle` stay
// under the gated module path so the stable surface excludes them
// (Q18 / __test-support exemption). P4.26h Sub-deliverable E lifted the
// gate on `current_hotkey_service` — the read side is now public so
// openapp-devtools' `install_devtools` can read the slot regardless of
// feature flags. When no service is installed (the production default),
// it returns `None`.
pub use crate::hotkey_service::{
    current_hotkey_service, fire_devtools_hotkey, install_system_hotkey_service,
    poll_devtools_hotkey, set_devtools_hotkey_callback, set_devtools_poll_callback, Hotkey,
    HotkeyError, HotkeyService,
};

#[cfg(any(test, feature = "__test-support"))]
pub use crate::hotkey_service::{
    clear_devtools_hotkey_callback, clear_devtools_poll_callback, MockHandle, MockHotkeyService,
};

// Re-export the synthetic harness entry under the __test-support gate so
// downstream test crates can reach it as `openapp_platform::run_synthetic`
// (module and function share the name; Rust namespaces them separately).
#[cfg(any(test, feature = "__test-support"))]
pub use crate::run_synthetic::{run_synthetic, SyntheticReport};

// Geometric primitives re-exported for downstream convenience per
// CRATES.md:373 and ARCHITECTURE.md §3.1.
pub use openapp_geo::{BoxConstraints, Insets, Point, Rect, Size};

#[cfg(all(
    feature = "__test-support",
    feature = "skia",
    not(target_arch = "wasm32")
))]
pub mod headless_session;
pub mod input_session;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        app::register_resets(registry)?;
        hotkey_service::register_resets(registry)?;
        launch_routes::register_resets(registry)?;
        window::register_resets(registry)
    })
}

/// Run-owned quit driver for deterministic protocol witnesses.
#[cfg(any(test, feature = "__test-support"))]
pub use app::QuitDriver;

// api-h1-census (public-API policy P6): the auto traits of the value types an
// app stores across threads are pinned here, in the defining crate, so a field
// that drops `Send` / `Sync` (an `Rc`, a `Cell`) fails this crate's build
// instead of silently breaking a downstream app.
const _: () = {
    const fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<Shortcut>();
    assert_send_sync::<Modifiers>();
    assert_send_sync::<WindowId>();
};

/// Portable app identity and native string admission.
pub mod identity;

mod frame_restore;
pub use frame_restore::{repair_window_frame, FrameRepairMode};
