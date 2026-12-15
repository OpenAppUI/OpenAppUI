//! Per-window AccessKit `AdapterHandle` + backend abstraction — the
//! production seam that hands each frame's accessibility `TreeUpdate` to the
//! platform adapter:
//!
//! 1. `AdapterBackend` — trait whose `update_if_active(&self, TreeUpdate)`
//!    forwards the per-frame `TreeUpdate` to the OS-side adapter.
//! 2. `AdapterHandle` — wraps `Box<dyn AdapterBackend>` +
//!    `Arc<ActionRequestRouter>`. Held by each per-window
//!    [`crate::Runtime`] in its `adapter_handle: Option<AdapterHandle>`
//!    field. The per-frame [`crate::Runtime::tick`] invokes
//!    `update_if_active` after `publish_ax()`.
//! 3. `MacosAdapterBackend` (`#[cfg(target_os = "macos")]`) — wraps a live
//!    `accesskit_macos::SubclassingAdapter` (the plain
//!    `accesskit_macos::Adapter` never leaves `State::Inactive` on winit's
//!    unsubclassed `NSView`; the `SubclassingAdapter` dynamically subclasses
//!    the view to inject the NSAccessibility overrides that are the adapter's
//!    only activation path). It is built with a `RuntimeActivationHandler`
//!    (answers activation with the placeholder path and wakes the event loop,
//!    so the next frame hands VoiceOver a full tree) and registers a
//!    forwarding `ActionHandler` that pushes every AT-thread `ActionRequest`
//!    into the router's channel.
//! 4. The Windows (UI Automation, `accesskit_windows`) and Linux (AT-SPI,
//!    `accesskit_unix`) backends, built by `AdapterHandle::windows_from_hwnd`
//!    and the Linux window-creation hook.
//! 5. `NoopAdapterBackend` — discard backend for hosts with no adapter and
//!    the test default when no mock is injected.
//!
//! # Where the pieces live
//!
//! `openapp-platform`'s macOS module keeps ONLY the `NSView *` pointer
//! extraction shim (`ns_view_ptr_from_winit` — it needs `raw_window_handle`
//! / `winit`, which `openapp-widget` cannot depend on); the adapter wiring
//! lives here next to the runtime field that holds it.
//!
//! # Unsafe-code allowance
//!
//! The macOS production path invokes
//! `accesskit_macos::SubclassingAdapter::new(view_ptr, ...)` which is
//! `unsafe fn` (the NSView pointer retention contract per the upstream
//! rustdoc — it does `Id::retain(view).unwrap()`). The crate's
//! `#![deny(unsafe_code)]` is relaxed here via `#![allow(unsafe_code)]` on
//! this single module; the `# Safety` contract appears on the
//! `macos_from_ns_view` constructor.
//!
//! # Test injection
//!
//! The `Runtime::adapter_handle: Option<AdapterHandle>` slot accepts either
//! a production backend OR the test-only
//! `crate::test_support::MockAccessKitAdapter`, so a test can assert that a
//! click flows through the production
//! `Runtime::tick → publish_ax → AdapterHandle::update_if_active` chain to
//! the mock's recorded-updates list.

#![allow(unsafe_code)]

use std::sync::Arc;

use accesskit::TreeUpdate;

use crate::ax_wire::{AxActionRequest, AxTreeUpdate};

use crate::accessibility_publish::{register_action_handler, ActionRequestRouter};

// ─────────────────────────────────────────────────────────────────────
// phase5.0-a11y A3 (p5-0-a11y-02) — borrow-released-before-raise helper.
//
// The macOS backend forwards a per-frame `TreeUpdate` through a `RefCell`
// runtime borrow of `accesskit_macos::Adapter`, then raises any returned
// `QueuedEvents`. The upstream `QueuedEvents::raise` contract
// (`accesskit_macos 0.24.1` `event.rs:120-125`) states:
//
// > It is unknown whether accessibility methods on the view may be called
// > while events are being raised. This means that any locks or runtime
// > borrows required to access the adapter must not be held while this
// > method is called.
//
// `raise()` synchronously posts `NSAccessibilityPostNotification`, which a
// live AT client may answer by re-entering an NSAccessibility view method
// (`Adapter::view_children` / `focus` / `hit_test`) that re-`borrow`s the
// SAME `RefCell`. If the forwarding borrow is still alive, that re-borrow
// is a `BorrowMutError` panic.
//
// `MacosAdapterBackend::update_if_active` therefore binds the
// `Option<QueuedEvents>` in its OWN `let` so the `borrow_mut()` `RefMut`
// drops at the `;` BEFORE `raise()`. `forward_then_raise` is the generic,
// trait-abstracted EXTRACTION of that exact borrow→release→raise sequence:
// it is re-exported via the `pub` `test_support` module so the behavioral
// re-entrant-stub seam can drive the same release-before-raise contract
// over a stub that recreates a genuine same-cell re-borrow inside
// `raise()`. (The production backend uses the inline form so the A3
// structural pin's anti-drift sanity still reads `borrow_mut`/`raise` in
// the live `update_if_active` body; the helper is the test-reachable twin.)
// ─────────────────────────────────────────────────────────────────────

/// Queued-events handle whose [`AxRaise::raise`] is the borrow-free
/// synchronous flush (mirrors `accesskit_macos::QueuedEvents::raise`,
/// which the production backend raises after releasing its borrow).
///
/// Abstracted (rather than naming `accesskit_macos::QueuedEvents`
/// directly) so [`forward_then_raise`] is generic and the
/// `test_support` behavioral seam can drive a re-entrant stub through the
/// exact production borrow→release→raise sequence.
///
/// Re-exported (with [`AxForwardRaise`] + [`forward_then_raise`]) via the
/// `pub` `test_support` module (test-support builds) so the behavioral
/// re-entrant-stub seam can implement it on a stub. A `pub use` re-export
/// requires the item itself to be `pub`.
pub trait AxRaise {
    /// Synchronously raise/flush the queued events. The caller must NOT
    /// hold any runtime borrow of the adapter while this runs (upstream
    /// `event.rs:120-125`); a re-entrant accessibility callback may
    /// re-borrow the adapter from inside this call.
    fn raise(self);
}

/// Adapter-shaped forward target: takes an `Update` while mutably
/// borrowed and returns `Some(queued)` when an AT client is active
/// (mirrors `accesskit_macos::Adapter::update_if_active`).
///
/// Abstracted so [`forward_then_raise`] is generic over the real adapter
/// and the `test_support` re-entrant stub.
///
/// `pub` (rather than `pub(crate)`) only so the `test_support` module can
/// `pub use` it for the behavioral re-entrant-stub seam; see [`AxRaise`].
pub trait AxForwardRaise {
    /// The per-frame update payload (the macOS impl uses
    /// `accesskit::TreeUpdate`).
    type Update;
    /// The queued-events handle the active adapter returns.
    type Queued: AxRaise;

    /// Forward `update` to the adapter; return `Some(queued)` when an AT
    /// client is active, `None` otherwise.
    fn update_if_active(&mut self, update: Self::Update) -> Option<Self::Queued>;
}

/// Forward `update` to the adapter behind `cell`, then raise any returned
/// queued events **with the runtime borrow already released**.
///
/// # Borrow-released-before-raise invariant
///
/// The `borrow_mut()` is scoped to the first `let`: its `RefMut` is
/// dropped at the `;` BEFORE the `if let` arm reaches `raise()`. This
/// satisfies the upstream `accesskit_macos::QueuedEvents::raise`
/// contract (`event.rs:120-125`): "any locks or runtime borrows required
/// to access the adapter must not be held while this method is called."
/// `raise()` synchronously posts `NSAccessibilityPostNotification`, which
/// a live AT client may answer by re-entering an NSAccessibility view
/// method that re-`borrow`s the same `cell`; because the forwarding
/// `RefMut` is already dropped, that re-borrow succeeds instead of
/// panicking with `BorrowMutError`.
///
/// Reverting this to the inline
/// `if let Some(q) = cell.borrow_mut().update_if_active(update) { q.raise() }`
/// form re-introduces the borrow-across-`raise()` hazard (the `RefMut`
/// becomes the `if let` scrutinee, alive across the arm), and the
/// structural pin plus the behavioral re-entrant-stub test both go red.
pub fn forward_then_raise<A: AxForwardRaise>(cell: &core::cell::RefCell<A>, update: A::Update) {
    // Borrow scoped to THIS `let`: the `RefMut` drops at the `;` below,
    // BEFORE `raise()` is reached, so a re-entrant `raise()` callback can
    // re-borrow `cell` without a `BorrowMutError`.
    let queued = cell.borrow_mut().update_if_active(update);
    if let Some(q) = queued {
        q.raise();
    }
}

// The seal: a private supertrait, so only this crate's backends (the
// macOS / Unix production adapters, the no-op, the recording mock)
// implement [`AdapterBackend`]. Under __test-support it is nameable as
// `AdapterBackendSeal` so a witness can supply a recording backend.
mod sealed {
    /// The private supertrait of [`super::AdapterBackend`].
    pub trait Sealed {}
}
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use sealed::Sealed as AdapterBackendSeal;

/// Backend trait for the per-window AccessKit adapter wiring.
///
/// Implementations:
///
/// - `MacosAdapterBackend` (`#[cfg(target_os = "macos")]`) — wraps a live
///   `accesskit_macos::SubclassingAdapter`. Production constructor:
///   `AdapterHandle::macos_from_ns_view`.
/// - [`NoopAdapterBackend`] — discard. Non-macOS production + test
///   default when no mock is injected.
/// - `crate::test_support::MockAccessKitAdapter`'s backend (gated on
///   the `__test-support` feature) — records every forwarded
///   `TreeUpdate` for V-23 inspection.
///
/// `'static` only — **not** `Send + Sync`.
///
/// A `Send + Sync` bound would never be load-bearing:
/// `Box<dyn AdapterBackend>` lives as a per-window [`AdapterHandle`]
/// field that never crosses a thread boundary, and `Runtime` itself is
/// `!Send`. The production `MacosAdapterBackend` is inherently
/// `!Send + !Sync`: its `accesskit_macos::SubclassingAdapter` holds an
/// `Rc<NSView weak-id>` + `RefCell`, and NSView is main-thread-only. The
/// `Send + Sync` mock backend
/// (`crate::test_support::MockAccessKitAdapter`, `Arc<Mutex<…>>`-backed)
/// satisfies the `'static` bound trivially.
pub trait AdapterBackend: sealed::Sealed + 'static {
    /// smoke-round-7 — the SCROLL-SETTLE focused-element re-read, fired
    /// ONCE per scroll gesture by `Runtime::tick` when the settle
    /// countdown (`WindowAxState::ax_scroll_settle_frames`) reaches zero.
    /// The macOS backend re-posts
    /// `NSAccessibilityFocusedUIElementChangedNotification` on the
    /// still-focused element so VoiceOver re-reads its frame after the
    /// content under it scrolled. Defaulted no-op — mocks may record.
    fn notify_layout_changed(&self) {}

    /// Forward `update` to the OS-side adapter (or record it for tests).
    ///
    /// On macOS the production impl invokes
    /// `accesskit_macos::SubclassingAdapter::update_if_active(|| update)`.
    /// The mock impl records the update for V-23 assertions.
    ///
    /// **Lazy-publish contract.** The
    /// caller consults [`Self::demand`] FIRST and builds only what the
    /// backend will actually consume: nothing at all for
    /// [`AdapterDemand::Inactive`], a SELF-CONTAINED full tree
    /// (`tree: Some(..)`, root present) for [`AdapterDemand::FullTree`],
    /// the per-frame payload for [`AdapterDemand::Incremental`]. The
    /// FullTree demand is a HARD contract, not advice: the macOS adapter
    /// sits in its placeholder state then, and feeding it an incremental
    /// (`tree: None`) update panics `accesskit_consumer::Tree::new`.
    fn update_if_active(&self, update: AxTreeUpdate);

    /// **What this backend can consume from the per-frame publish step**
    /// — the lazy-publish gate (see [`AdapterDemand`]). The default is
    /// [`AdapterDemand::Incremental`]: a backend with no activation
    /// lifecycle (the Noop discard + the recording mock) behaves exactly
    /// like the pre-gate world — every frame's update is built and handed
    /// over. Only the macOS production backend reports the real
    /// activation phase.
    fn demand(&self) -> AdapterDemand {
        AdapterDemand::Incremental
    }
}

/// What an [`AdapterBackend`] can consume from the per-frame publish step —
/// the LAZY-PUBLISH gate: building a
/// book-scale `TreeUpdate` costs milliseconds, so the runtime asks first
/// and builds only what will be consumed.
///
/// Mirrors the macOS adapter's activation phases
/// (`accesskit_macos::ActivationState`):
///
/// - [`Self::Inactive`] — no AT client has activated the adapter;
///   `update_if_active` would drop the update unopened, so the runtime
///   builds NOTHING (the VoiceOver-off production steady state).
/// - [`Self::FullTree`] — an AT client activated while
///   `request_initial_tree` returned `None` (the placeholder path): the
///   next forwarded update MUST be a self-contained full tree, which
///   atomically replaces the placeholder and completes activation.
/// - [`Self::Incremental`] — the tree is live; the per-frame incremental
///   payload applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterDemand {
    /// Build nothing — no consumer exists.
    Inactive,
    /// The next update MUST be a self-contained full tree (activation).
    FullTree,
    /// The per-frame incremental payload applies.
    Incremental,
}

/// Platform-independent activation demand used by the Windows adapter.
/// A completed update is recorded when AccessKit consumes the update factory,
/// even if an unfocused window produces no queued events.
#[derive(Debug)]
pub struct ActivationPhaseTracker {
    phase: core::cell::Cell<AdapterDemand>,
}
impl Default for ActivationPhaseTracker {
    fn default() -> Self {
        Self {
            phase: core::cell::Cell::new(AdapterDemand::Inactive),
        }
    }
}
impl ActivationPhaseTracker {
    /// Current demand, consulted before the runtime builds a tree.
    pub fn demand(&self) -> AdapterDemand {
        self.phase.get()
    }
    /// An OS client requested the initial tree; the next update must be complete.
    pub fn on_request_initial_tree(&self) {
        self.phase.set(AdapterDemand::FullTree);
    }
    /// Record whether the adapter consumed the submitted tree.
    pub fn on_update_result(&self, consumed: bool) {
        if consumed && self.phase.get() == AdapterDemand::FullTree {
            self.phase.set(AdapterDemand::Incremental);
        }
    }
}

/// Per-window AccessKit adapter handle.
///
/// Constructed at window-creation time and stashed on the per-window
/// [`crate::Runtime`]'s `adapter_handle: Option<AdapterHandle>` slot.
///
/// # Per-frame use
///
/// - [`crate::Runtime::tick`] step 1 (channel-poll drain): calls
///   [`crate::accessibility_publish::drain_pending_actions`] with
///   [`Self::router`].
/// - [`crate::Runtime::tick`] post-paint (step 10 publish): calls
///   [`Self::update_if_active`] with the `publish_ax()` return value.
///
/// # Production reach
///
/// The runtime's `Option<AdapterHandle>` slot is the unique consumer of
/// the publish step's `TreeUpdate`; without it the `TreeUpdate` would be
/// discarded (`let _ax_update = self.publish_ax();`) and no assistive
/// technology would ever receive the tree.
pub struct AdapterHandle {
    backend: Box<dyn AdapterBackend>,
    router: Arc<ActionRequestRouter>,
}

impl AdapterHandle {
    /// Install the Windows UI Automation adapter before this HWND is first shown.
    /// The caller must run on the window's owning thread and drop this handle
    /// before its native window. The platform creation hook guarantees both.
    #[cfg(windows)]
    pub fn windows_from_hwnd(hwnd: isize, router: Arc<ActionRequestRouter>) -> Self {
        let phase = std::rc::Rc::new(ActivationPhaseTracker::default());
        let adapter = accesskit_windows::SubclassingAdapter::new(
            accesskit_windows::HWND(hwnd as _),
            WindowsActivationHandler(phase.clone()),
            ForwardingActionHandler {
                router: router.clone(),
            },
        );
        Self {
            backend: Box::new(WindowsAdapterBackend {
                adapter: core::cell::RefCell::new(adapter),
                phase,
            }),
            router,
        }
    }

    /// Linux AT-SPI adapter. Foreign-thread handlers only queue actions and
    /// request a main-thread full tree; they never read reactive UI state.
    #[cfg(target_os = "linux")]
    pub(crate) fn unix(
        window: openapp_platform::WindowHandle,
        router: Arc<ActionRequestRouter>,
    ) -> Self {
        if openapp_env::env_flag("OPENAPP_AX_DEBUG", openapp_env::Default::Off) {
            eprintln!(
                "[openapp] ax-debug: Unix adapter installed for {:?}",
                window.id()
            );
        }
        let phase = Arc::new(std::sync::atomic::AtomicU8::new(0));
        let adapter = accesskit_unix::Adapter::new(
            UnixActivation(phase.clone()),
            ForwardingActionHandler {
                router: router.clone(),
            },
            UnixDeactivation(phase.clone()),
        );
        Self {
            backend: Box::new(UnixAdapterBackend {
                adapter: core::cell::RefCell::new(adapter),
                phase,
                window,
                scale: core::cell::Cell::new(1.0),
            }),
            router,
        }
    }
    /// Construct an [`AdapterHandle`] from a custom backend + router.
    ///
    /// Test-support uses this to inject a [`MockAccessKitAdapter`]-
    /// shaped backend (`crate::test_support::MockAccessKitAdapter`).
    /// Production code uses `Self::macos_from_ns_view` / [`Self::noop`].
    ///
    /// [`MockAccessKitAdapter`]: crate::test_support::MockAccessKitAdapter
    ///
    /// api-plumbing-drop: `AdapterBackend` is sealed and off the release
    /// surface; this injecting constructor exists only under __test-support.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn new(backend: Box<dyn AdapterBackend>, router: Arc<ActionRequestRouter>) -> Self {
        Self { backend, router }
    }

    /// Construct a non-recording, non-forwarding [`AdapterHandle`].
    ///
    /// Used where no platform adapter is installed (a host without one, and
    /// the test default). The backend silently discards every `update_if_active` call; the
    /// router is freshly minted (its `drain_pending_actions` always
    /// returns empty since no AT thread feeds it).
    pub fn noop() -> Self {
        let router = Arc::new(register_action_handler(|_req| {}));
        Self {
            backend: Box::new(NoopAdapterBackend),
            router,
        }
    }

    /// Forward `update` to the wrapped backend. Called by
    /// [`crate::Runtime::tick`] after `publish_ax()` produces the
    /// per-frame `TreeUpdate`.
    /// smoke-round-7 — see [`AdapterBackend::notify_layout_changed`].
    pub fn notify_layout_changed(&self) {
        self.backend.notify_layout_changed();
    }

    /// Forward the per-frame `TreeUpdate` to the backend (see
    /// [`AdapterBackend::update_if_active`]) — the payload shape is
    /// whatever [`Self::demand`] asked for.
    pub fn update_if_active(&self, update: AxTreeUpdate) {
        self.backend.update_if_active(update);
    }

    /// See [`AdapterBackend::demand`] — consulted by
    /// [`crate::Runtime::tick`]'s publish step BEFORE building anything,
    /// and by the `about_to_wait` wake fold (a pending [`AdapterDemand::FullTree`]
    /// means an AT client is mid-activation and owes a frame).
    pub fn demand(&self) -> AdapterDemand {
        self.backend.demand()
    }

    /// Borrow the per-window [`ActionRequestRouter`].
    ///
    /// Used by [`crate::Runtime::tick`] step 1 to call
    /// [`crate::accessibility_publish::drain_pending_actions`].
    pub fn router(&self) -> &ActionRequestRouter {
        &self.router
    }

    /// **Production macOS constructor** — build an [`AdapterHandle`]
    /// bound to the supplied NSView pointer, wrapping a live
    /// `accesskit_macos::SubclassingAdapter`.
    ///
    /// # The real outbound adapter
    ///
    /// `accesskit_macos` depends on the same `accesskit` version as this
    /// crate's workspace pin, so the `TreeUpdate` / `ActionRequest` boundary
    /// types are shared.
    ///
    /// This constructor builds a
    /// `SubclassingAdapter`, NOT the plain `accesskit_macos::Adapter`. The
    /// plain adapter starts `State::Inactive` and never activates on
    /// winit's unsubclassed `NSView` (its only activation path —
    /// `view_children`/`focus`/`hit_test` → `get_or_init_context` — needs
    /// NSAccessibility overrides the stock view lacks), so every per-frame
    /// `TreeUpdate` would be binned and VoiceOver would be inert end-to-end. The
    /// `SubclassingAdapter` dynamically subclasses the live view to inject
    /// exactly those overrides. It builds:
    ///
    /// 1. A [`ForwardingActionHandler`] wrapping a clone of `router` —
    ///    its `accesskit::ActionHandler::do_action` runs on the
    ///    AccessKit AT thread and feeds each inbound `ActionRequest`
    ///    into the router's channel via
    ///    [`ActionRequestRouter::at_thread_send`] (the
    ///    inbound drain consumed by `Runtime::tick` step 1a).
    /// 2. A [`RuntimeActivationHandler`] — its `request_initial_tree` answers
    ///    `None` (the accesskit placeholder path) and wakes the event loop, so
    ///    the next frame's publish step hands the adapter a freshly built full
    ///    tree when an AT client first activates it.
    /// 3. `accesskit_macos::SubclassingAdapter::new(ns_view_ptr,
    ///    activation_handler, action_handler)` — both handlers are passed
    ///    **by value** (`SubclassingAdapter::new` takes
    ///    `impl 'static + ActivationHandler` / `impl 'static + ActionHandler`;
    ///    there is no `impl …Handler for Box<…>`). It is `unsafe` and does
    ///    `Id::retain(view).unwrap()` — the SAME NSView-validity contract
    ///    the plain `Adapter::new` had.
    /// 4. The adapter is stored in a [`MacosAdapterBackend`]; each
    ///    per-frame `update_if_active` pushes the publish step's
    ///    `TreeUpdate` to the OS and raises the
    ///    returned focus/announce [`accesskit_macos::QueuedEvents`].
    ///
    /// The real-world acceptance is the manual VoiceOver smoke (the
    /// platform roundtrip is not `cargo test`-reachable — winit's
    /// `EventLoop` is macOS-main-thread-only); the `MockAccessKitAdapter`
    /// publish seam + `foreign_type_discipline` + the
    /// activation pumped probe are the automatable gates.
    ///
    /// # Safety
    ///
    /// `ns_view_ptr` must be a valid, unreleased `NSView *` pointer
    /// owned by a `winit::Window` whose lifetime exceeds the returned
    /// [`AdapterHandle`]'s (per `accesskit_macos::SubclassingAdapter::new`'s
    /// own safety contract). The call site
    /// (`app.rs` window-created path) holds the `Rc<winit::Window>`
    /// that outlives the per-window `Runtime` carrying this handle.
    // TESTED-BY: openapp-widget::native_window_macos::window_view_carries_the_accesskit_subclass
    #[cfg(target_os = "macos")]
    pub(crate) unsafe fn macos_from_ns_view(
        ns_view_ptr: *mut std::ffi::c_void,
        router: Arc<ActionRequestRouter>,
    ) -> Self {
        let forwarding_handler = ForwardingActionHandler {
            router: Arc::clone(&router),
        };
        // Lazy-publish activation (paged-keystroke perf, phase 2 — replaces
        // the phase5.0-a11y A1 snapshot cell).
        //
        // The `SubclassingAdapter` activates lazily: an AT client
        // (VoiceOver) flips it out of `State::Inactive` by querying the
        // subclassed view's NSAccessibility surface, which routes
        // `view_children → get_or_init_context →
        // ActivationHandler::request_initial_tree`. The old design kept an
        // always-fresh full-tree snapshot cell for that moment — an
        // O(document) `publish_full_ax_tree` EVERY a11y-dirty frame, paid
        // with VoiceOver off. The new design answers the activation with
        // `None`, which per the accesskit contract drops the adapter into
        // its PLACEHOLDER state; the handler then pings the event loop
        // (see [`RuntimeActivationHandler`]) so the very next frame's
        // publish step — seeing [`AdapterDemand::FullTree`] — hands the
        // adapter one freshly built full tree, completing activation. The
        // AT client sees the placeholder for at most one frame; no
        // per-frame snapshot work exists at all.
        let activation_handler = RuntimeActivationHandler;
        // SAFETY: forwarded from this fn's `# Safety` contract —
        // `ns_view_ptr` is a valid, unreleased `NSView *` that outlives
        // TESTED-BY: openapp-widget::native_window_macos::window_view_carries_the_accesskit_subclass
        // the returned handle (see the call-site SAFETY note in
        // `app.rs`). `SubclassingAdapter::new` retains the view internally
        // (`Id::retain(view).unwrap()` — the SAME NSView-validity contract
        // the plain `Adapter::new` had; it panics on null exactly like the
        // plain adapter's retain).
        let adapter = unsafe {
            accesskit_macos::SubclassingAdapter::new(
                ns_view_ptr,
                activation_handler,
                forwarding_handler,
            )
        };
        Self {
            backend: Box::new(MacosAdapterBackend {
                adapter: core::cell::RefCell::new(adapter),
            }),
            router,
        }
    }
}

impl std::fmt::Debug for AdapterHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdapterHandle")
            .field("backend", &"<dyn AdapterBackend>")
            .field("router", &"<ActionRequestRouter>")
            .finish()
    }
}

/// Discard backend — hosts with no platform adapter + test default.
#[derive(Debug)]
struct NoopAdapterBackend;

#[cfg(target_os = "linux")]
struct UnixActivation(Arc<std::sync::atomic::AtomicU8>);

#[cfg(target_os = "linux")]
impl accesskit::ActivationHandler for UnixActivation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        if openapp_env::env_flag("OPENAPP_AX_DEBUG", openapp_env::Default::Off) {
            eprintln!("[openapp] ax-debug: Unix activation requested off main");
        }
        self.0.store(1, std::sync::atomic::Ordering::Release);
        openapp_platform::wake_event_loop();
        None
    }
}

#[cfg(target_os = "linux")]
struct UnixDeactivation(Arc<std::sync::atomic::AtomicU8>);

#[cfg(target_os = "linux")]
impl accesskit::DeactivationHandler for UnixDeactivation {
    fn deactivate_accessibility(&mut self) {
        self.0.store(0, std::sync::atomic::Ordering::Release);
        openapp_platform::wake_event_loop();
    }
}

#[cfg(target_os = "linux")]
struct UnixAdapterBackend {
    adapter: core::cell::RefCell<accesskit_unix::Adapter>,
    phase: Arc<std::sync::atomic::AtomicU8>,
    window: openapp_platform::WindowHandle,
    scale: core::cell::Cell<f64>,
}

#[cfg(target_os = "linux")]
impl sealed::Sealed for UnixAdapterBackend {}
#[cfg(target_os = "linux")]
impl AdapterBackend for UnixAdapterBackend {
    fn demand(&self) -> AdapterDemand {
        let mut adapter = self.adapter.borrow_mut();
        adapter.update_window_focus_state(self.window.has_native_focus());
        if let Some((outer, inner)) = self.window.accessibility_window_bounds() {
            let rect = |r: openapp_geo::Rect| {
                accesskit::Rect::new(
                    r.origin.x as f64,
                    r.origin.y as f64,
                    (r.origin.x + r.size.width) as f64,
                    (r.origin.y + r.size.height) as f64,
                )
            };
            adapter.set_root_window_bounds(rect(outer), rect(inner));
        }
        let scale = self.window.scale_factor() as f64;
        if self.scale.replace(scale) != scale
            && self.phase.load(std::sync::atomic::Ordering::Acquire) == 2
        {
            self.phase.store(1, std::sync::atomic::Ordering::Release);
        }
        match self.phase.load(std::sync::atomic::Ordering::Acquire) {
            0 => AdapterDemand::Inactive,
            1 => AdapterDemand::FullTree,
            _ => AdapterDemand::Incremental,
        }
    }

    fn update_if_active(&self, update: AxTreeUpdate) {
        let update = update.into_inner();
        if self.phase.load(std::sync::atomic::Ordering::Acquire) == 1
            && openapp_env::env_flag("OPENAPP_AX_DEBUG", openapp_env::Default::Off)
        {
            eprintln!(
                "[openapp] ax-debug: Unix full tree: {} nodes, initialized={}",
                update.nodes.len(),
                update.tree.is_some()
            );
        }
        // The shared publisher already maps all node/text bounds to physical
        // pixels. Scaling the root here would scale every descendant twice.
        self.adapter.borrow_mut().update_if_active(|| {
            self.phase.store(2, std::sync::atomic::Ordering::Release);
            update
        });
    }
}

impl sealed::Sealed for NoopAdapterBackend {}
impl AdapterBackend for NoopAdapterBackend {
    fn update_if_active(&self, _update: AxTreeUpdate) {
        // Intentional discard: no AT consumer on this build.
    }
}

// ─────────────────────────────────────────────────────────────────────
// macOS production backend — P4.11.1.2 (Entry 18c) + phase5.0-a11y A1,
// the real outbound `accesskit_macos::SubclassingAdapter` (live VoiceOver).
// ─────────────────────────────────────────────────────────────────────

/// macOS production [`AdapterBackend`] wrapping a live
/// `accesskit_macos::SubclassingAdapter`.
///
/// Constructed by [`AdapterHandle::macos_from_ns_view`]. Each
/// per-frame [`AdapterBackend::update_if_active`] forwards the publish
/// step's `TreeUpdate` to the OS and raises any
/// returned focus/announce events.
///
/// This wraps a `SubclassingAdapter`,
/// not the plain `accesskit_macos::Adapter`. The plain adapter could
/// never leave `State::Inactive` on winit's unsubclassed `NSView`
/// (VoiceOver inert); the `SubclassingAdapter` dynamically subclasses the
/// view to inject the NSAccessibility overrides that are the adapter's
/// only activation path, and a [`RuntimeActivationHandler`] answers the
/// activation with the placeholder path so the next frame hands VoiceOver
/// a freshly built full tree.
///
/// The adapter lives behind a `RefCell` because
/// `accesskit_macos::SubclassingAdapter::update_if_active` takes
/// `&mut self` while the [`AdapterBackend`] trait method takes `&self`
/// (the runtime holds the handle by shared reference). The runtime is
/// main-thread-only and drives `update_if_active` from a single per-frame
/// call site, **but the per-frame call is NOT free of re-entrancy**:
/// `update_if_active` raises the returned
/// [`accesskit_macos::QueuedEvents`], whose `raise()` synchronously posts
/// `NSAccessibilityPostNotification`, and a live AT client may answer that
/// post by re-entering an NSAccessibility view method
/// (`view_children` / `focus` / `hit_test`) that re-`borrow`s this same
/// `RefCell`. The per-frame borrow is therefore
/// **released before `raise()` is called**: `update_if_active` binds the
/// returned `Option<QueuedEvents>` in its own `let` so the `borrow_mut()`
/// `RefMut` drops at the `;` before `raise()` runs (the inline form of the
/// borrow-scoped [`forward_then_raise`] helper). A re-entrant callback
/// therefore re-borrows the adapter safely instead of hitting a
/// `BorrowMutError` (upstream `accesskit_macos 0.24.1` `event.rs:120-125`
/// contract).
#[cfg(target_os = "macos")]
struct MacosAdapterBackend {
    adapter: core::cell::RefCell<accesskit_macos::SubclassingAdapter>,
}

#[cfg(target_os = "macos")]
impl sealed::Sealed for MacosAdapterBackend {}
#[cfg(target_os = "macos")]
impl AdapterBackend for MacosAdapterBackend {
    /// smoke-round-7 — scroll-settle focus re-read. The vendored
    /// `SubclassingAdapter::scroll_settled_event` re-posts
    /// `NSAccessibilityFocusedUIElementChangedNotification` on the
    /// still-focused element — the documented trigger that makes
    /// VoiceOver re-read the element's frame after the content under it
    /// scrolled. `Runtime::tick` calls this ONCE per scroll gesture
    /// (settle-coalesced), never per frame. Round 5's bare view-level
    /// `LayoutChanged` post is GONE: no engine posts scroll/layout
    /// notifications on the view, and at scroll rate it was pure spam.
    ///
    /// Borrow contract: the adapter borrow is bound in
    /// its OWN `let` and dropped at the `;` BEFORE `raise()` — a raise
    /// can synchronously re-enter the platform accessibility surface.
    fn notify_layout_changed(&self) {
        let queued = self.adapter.borrow().scroll_settled_event();
        if openapp_env::env_flag("OPENAPP_AX_DEBUG", openapp_env::Default::Off) {
            eprintln!(
                "[openapp] ax-debug: backend scroll-settle re-read: {}",
                if queued.is_some() {
                    "raising focus re-post"
                } else {
                    "no focused node / inactive — skipped"
                }
            );
        }
        if let Some(q) = queued {
            q.raise();
        }
    }

    fn update_if_active(&self, update: AxTreeUpdate) {
        // The per-frame forward. The payload shape follows the demand the
        // runtime consulted BEFORE building (see [`AdapterBackend::demand`]):
        // incremental for an ACTIVE adapter, a self-contained FULL tree for
        // the PLACEHOLDER (activation-completing) frame — the accesskit
        // update_if_active contract when `request_initial_tree` returned
        // `None`. An INACTIVE adapter never reaches here (the runtime
        // builds nothing), though reaching it anyway would be a harmless
        // drop (the factory result is discarded unopened).
        //
        // When a client is active this returns the focus/announce
        // `QueuedEvents`, which the caller MUST `.raise()` per the upstream
        // contract — AND that contract requires the runtime borrow to be
        // RELEASED before `raise()` (`event.rs:120-125`: a re-entrant
        // accessibility callback may re-borrow the adapter from inside
        // `raise()`). So the `Option<QueuedEvents>` is bound in its OWN
        // `let`: the `borrow_mut()` `RefMut` drops at the `;` below, BEFORE
        // `raise()` runs — it is NOT the `if let` scrutinee (phase5.0-a11y
        // A3 / p5-0-a11y-02). This is the inline form of the borrow-scoped
        // `forward_then_raise` helper (extracted + re-exported via
        // `test_support` for the behavioral re-entrant-stub seam).
        let queued = self
            .adapter
            .borrow_mut()
            .update_if_active(|| update.into_inner());
        if openapp_env::env_flag("OPENAPP_AX_DEBUG", openapp_env::Default::Off) {
            eprintln!(
                "[openapp] ax-debug: backend update_if_active: adapter {}",
                if queued.is_some() {
                    "ACTIVE (raising queued events)"
                } else {
                    "inactive (update dropped)"
                }
            );
        }
        if let Some(q) = queued {
            q.raise();
        }
    }

    fn demand(&self) -> AdapterDemand {
        // A real AT client's first query activates the adapter.
        // Read-only phase probe (OPENAPP-PATCH-ACTIVATION-STATE). The borrow
        // is released before this returns — never held across a `raise()`.
        match self.adapter.borrow().activation_state() {
            accesskit_macos::ActivationState::Inactive => AdapterDemand::Inactive,
            accesskit_macos::ActivationState::Placeholder => AdapterDemand::FullTree,
            accesskit_macos::ActivationState::Active => AdapterDemand::Incremental,
        }
    }
}

/// AT-thread `accesskit::ActionHandler` that feeds inbound
/// `ActionRequest`s into the per-window [`ActionRequestRouter`]'s
/// channel.
///
/// `accesskit_macos` invokes [`accesskit::ActionHandler::do_action`] on
/// the AccessKit AT thread (no `&mut Runtime` reachable there). This
/// handler is a queue-feeder only: it pushes each request into the
/// router via [`ActionRequestRouter::at_thread_send`]; the SPEC-mandated
/// routing (reverse-lookup to the target `WidgetId` + `dispatch_event`)
/// runs on the main thread in `Runtime::tick` step 1a where the drained
/// requests are consumed (the inbound path).
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
struct ForwardingActionHandler {
    router: Arc<ActionRequestRouter>,
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
impl accesskit::ActionHandler for ForwardingActionHandler {
    fn do_action(&mut self, request: accesskit::ActionRequest) {
        forward_action(
            &self.router,
            AxActionRequest::from_accesskit(request),
            openapp_platform::wake_event_loop,
        );
    }
}

// Native accessibility callbacks need not pass through winit's event dispatch.
// Even a same-thread macOS callback must unpark an otherwise idle event loop.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn forward_action(
    router: &ActionRequestRouter,
    request: crate::AxActionRequest,
    wake: impl FnOnce(),
) {
    if openapp_env::env_flag("OPENAPP_AX_DEBUG", openapp_env::Default::Off) {
        eprintln!("[openapp] ax-debug: action enqueue");
    }
    router.at_thread_send(request);
    wake();
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod action_wake_tests {
    #[test]
    fn accessibility_action_is_queued_before_waking_an_idle_loop() {
        use super::*;
        let router = register_action_handler(|_| {});
        let mut woke = false;
        forward_action(
            &router,
            crate::AxActionRequest::from_accesskit(accesskit::ActionRequest {
                action: accesskit::Action::Focus,
                target_tree: accesskit::TreeId::ROOT,
                target_node: accesskit::NodeId(7),
                data: None,
            }),
            || {
                assert!(router.has_pending_actions());
                let queued = crate::accessibility_publish::drain_pending_actions(&router);
                assert_eq!(queued.len(), 1);
                assert_eq!(
                    queued.into_iter().next().unwrap().into_inner().target_node,
                    accesskit::NodeId(7)
                );
                woke = true;
            },
        );
        assert!(woke);
        assert!(!router.has_pending_actions());
    }
}

/// Main-thread [`accesskit::ActivationHandler`] for the lazy-publish
/// activation path.
///
/// The `SubclassingAdapter` activates lazily: an AT client (VoiceOver)
/// queries the dynamically-subclassed view's NSAccessibility surface
/// (`accessibilityChildren` / `accessibilityFocusedUIElement` /
/// `accessibilityHitTest:`), which routes `view_children →
/// get_or_init_context → request_initial_tree`, flipping the adapter out
/// of `State::Inactive`. This handler answers `None` — the accesskit
/// contract's sanctioned PLACEHOLDER path: the adapter serves a bare
/// placeholder tree until the next `update_if_active` supplies a full
/// tree. The runtime's publish step observes the placeholder phase
/// through [`AdapterBackend::demand`] (→ [`AdapterDemand::FullTree`])
/// and forwards one freshly built `publish_full_ax_tree()` on the very
/// next frame, completing activation.
///
/// **The wake is load-bearing.** An NSAccessibility query is not a winit
/// event, so an IDLE app would otherwise never run that next frame — the
/// AT client would sit on the placeholder indefinitely. Two arms close
/// that, belt-and-braces:
///
/// 1. This handler pings the parked event loop via the async main-thread
///    queue (`openapp_async::main_thread_post` of a no-op — the same
///    waker channel worker completions ride), forcing an `about_to_wait`
///    pass promptly.
/// 2. The `about_to_wait` wake fold carries a pending-activation OR-arm
///    (`Runtime::has_pending_ax_activation`, demand == FullTree), so the
///    woken pass schedules a real frame even though the no-op ping
///    itself dirties nothing (the frameless drain would otherwise
///    swallow it).
///
/// Main-thread-only: `accesskit_macos` calls `request_initial_tree` on
/// the main thread (this is OUTBOUND activation — it does NOT route
/// through the `at_thread_send` channel; that hop is for INBOUND
/// actions, A2). The ping closure is `Send`-trivial (it captures
/// nothing).
#[cfg(target_os = "macos")]
struct RuntimeActivationHandler;

#[cfg(target_os = "macos")]
impl accesskit::ActivationHandler for RuntimeActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        if openapp_env::env_flag("OPENAPP_AX_DEBUG", openapp_env::Default::Off) {
            eprintln!("[openapp] ax-debug: macOS activation requested");
        }
        // Placeholder activation + event-loop ping (see the struct doc).
        // `None` is deliberate and STATE-CHANGING: the adapter records the
        // placeholder phase, which the publish step reads back as
        // `AdapterDemand::FullTree` next frame.
        openapp_async::main_thread_post(|| {});
        None
    }
}

// plat-02: activation runs on the HWND owner thread; inbound actions queue only.
#[cfg(windows)]
struct WindowsActivationHandler(std::rc::Rc<ActivationPhaseTracker>);
#[cfg(windows)]
impl accesskit::ActivationHandler for WindowsActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.on_request_initial_tree();
        // WM_GETOBJECT can arrive without an async spawner. Wake the owning
        // platform loop directly; its FullTree demand schedules the next frame.
        openapp_platform::wake_event_loop();
        None
    }
}
#[cfg(windows)]
struct WindowsAdapterBackend {
    adapter: core::cell::RefCell<accesskit_windows::SubclassingAdapter>,
    phase: std::rc::Rc<ActivationPhaseTracker>,
}
#[cfg(windows)]
impl sealed::Sealed for WindowsAdapterBackend {}
#[cfg(windows)]
impl AdapterBackend for WindowsAdapterBackend {
    fn demand(&self) -> AdapterDemand {
        self.phase.demand()
    }
    fn update_if_active(&self, update: AxTreeUpdate) {
        let update = update.into_inner();
        let consumed = core::cell::Cell::new(false);
        // Release the adapter borrow before raising UIA events, which can re-enter.
        let queued = self.adapter.borrow_mut().update_if_active(|| {
            consumed.set(true);
            update
        });
        self.phase.on_update_result(consumed.get());
        if let Some(events) = queued {
            events.raise();
        }
    }
}
