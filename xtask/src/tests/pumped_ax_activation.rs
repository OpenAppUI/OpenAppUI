//! # ⛔ INTENTIONAL RED — phase5.0-a11y A1 (do not "fix" by editing this file)
//!
//! **EXPECTED TO FAIL until phase5.0-a11y A1** swaps the production macOS
//! AccessKit backend from the plain `accesskit_macos::Adapter` to
//! `accesskit_macos::SubclassingAdapter` (with a `RuntimeActivationHandler`
//! supplying `request_initial_tree`). This is the **behavioral**
//! activation witness that complements the source-structural tripwire at
//! `crates/openapp-widget/tests/spec_2/spec_red_accesskit_inert.rs`
//! (`ledger_2_*`): it drives the REAL production path through a live winit
//! `NSView` and asserts the genuine downstream observable — the AccessKit
//! activation state-flip surfaced through the live NSAccessibility
//! protocol — not a return-value / source-substring proxy.
//!
//! * **Gap (re-derived on HEAD 88fae71d — all citations confirmed):**
//!   - Production builds the **plain** adapter at
//!     `crates/openapp-widget/src/adapter_handle.rs:218` —
//!     `unsafe { accesskit_macos::Adapter::new(ns_view_ptr, false,
//!     forwarding_handler) }`, stored in `MacosAdapterBackend { adapter:
//!     RefCell<accesskit_macos::Adapter> }` (`adapter_handle.rs:267-269`).
//!     `grep` confirms `SubclassingAdapter` appears NOWHERE in production
//!     src.
//!   - The adapter is installed from `WidgetApp::window_created` at
//!     `crates/openapp-widget/src/app.rs:1813-1818`, gated on
//!     `handle.ns_view_ptr()` being `Some` (real winit `NSView` only), then
//!     stored via `runtime.set_adapter_handle` (`app.rs:1823` →
//!     `runtime.rs:6835`). Per-frame, `runtime.rs:7304` calls
//!     `handle.update_if_active(self.publish_ax())`.
//!   - There is **no `ActivationHandler` at all** in production.
//!
//! * **Why RED (the genuine downstream failure this asserts):** a plain
//!   `accesskit_macos::Adapter` starts `State::Inactive` (adapter.rs:97)
//!   and `update_if_active` returns `None` while Inactive (adapter.rs:119);
//!   the ONLY activation path is `get_or_init_context` (adapter.rs:177),
//!   reached SOLELY from `Adapter::view_children` / `focus` / `hit_test`
//!   (adapter.rs:226/251/278) — which only run when the host `NSView`
//!   carries the NSAccessibility overrides `SubclassingAdapter` injects
//!   (`subclass.rs:181-192`). winit 0.30.13's stock `NSView` has none, so
//!   the plain Adapter NEVER activates → every per-frame `publish_ax`
//!   `TreeUpdate` is binned → VoiceOver inert end-to-end. This probe issues
//!   an in-process `NSAccessibility::accessibilityChildren` query against
//!   the live MAIN `NSView`; today that query hits winit's stock view
//!   (which exposes no AccessKit element), so the probe observes
//!   **non-activation** and FAILS at exit `3` (LEDGER #2 OBSERVED LIVE) —
//!   not at a compile / setup / proxy error.
//!
//! * **Greens on:** `AdapterHandle::macos_from_ns_view` building
//!   `accesskit_macos::SubclassingAdapter::new(ns_view_ptr,
//!   RuntimeActivationHandler{..}, ForwardingActionHandler{router})` and
//!   the backend field becoming `RefCell<SubclassingAdapter>`. Once that
//!   lands, the live `NSView` is dynamically subclassed (class name
//!   `AccessKitSubclassOf…`) with `accessibilityChildren` overridden to
//!   route into `Adapter::view_children → get_or_init_context →
//!   ActivationHandler::request_initial_tree`, activating the adapter and
//!   returning AccessKit `NSAccessibilityElement` children — both of which
//!   the probe witnesses through the live protocol, flipping it to exit
//!   `0`.
//!
//! * **AP#18 revert-replay:** after A1 greens this, reverting the adapter
//!   swap in `adapter_handle.rs` (restore `Adapter::new` /
//!   `RefCell<Adapter>`, drop the `ActivationHandler`) removes the dynamic
//!   subclass + overrides from the `NSView`, so the in-process
//!   `accessibilityChildren` query re-hits winit's stock view and surfaces
//!   no AccessKit element → the probe re-REDs at exit `3`. If a revert
//!   leaves this GREEN, the witness has been band-aided — treat that as a
//!   regression.
//!
//! * **DO NOT delete this file, DO NOT `#[ignore]` this scenario, DO NOT
//!   weaken/invert its assertions.** A RED here is a falsifiable
//!   acceptance gate, not a CI failure to be edited away — flip it GREEN
//!   only by landing the real A1 wiring.
//!
//! * **Registry:** `docs/build/phase5.0-a11y/INDEX.md` (entry A1;
//!   entries-source `docs/build/phase5.0-a11y/PLAN_ENTRIES.md`).
//!
//! ---
//!
//! ## What this drives, and why the observable is the activation state-flip
//!
//! True end-to-end VoiceOver activation cannot be witnessed headless (it
//! needs a live AT client). What CAN be witnessed in-process is the
//! **activation state-flip itself**: AccessKit's `Adapter` leaves
//! `State::Inactive` only when an NSAccessibility query reaches the
//! adapter through the host `NSView`'s overrides, and that query both (a)
//! requires the `SubclassingAdapter`-installed overrides to exist on the
//! view and (b) fires `ActivationHandler::request_initial_tree`. So the
//! probe makes the activation query happen — and observes its effect on
//! the live NSAccessibility surface — instead of asserting a return value.
//!
//! The probe:
//!
//! 1. drives [`openapp_platform::run_app_pumped`] with a probe `App` that
//!    WRAPS the production [`openapp::WidgetApp`] and DELEGATES its lifecycle
//!    callbacks to it, so a REAL winit MAIN window materializes AND the
//!    production adapter-install path inside `WidgetApp::window_created`
//!    (`crates/openapp-widget/src/app.rs:1813` → `macos_from_ns_view` →
//!    `SubclassingAdapter::new`) runs against the live `NSView` — the probe
//!    installs NO adapter of its own, so the live `SubclassingAdapter` that
//!    subclasses the view stays in place;
//! 2. once MAIN has drawn several real frames (so the adapter is installed
//!    AND its full-tree snapshot is primed by the per-frame
//!    `update_if_active`), retrieves the live `NSView *` via the public
//!    `WindowHandle::ns_view_ptr()` and, between pumps, issues an IN-PROCESS
//!    NSAccessibility query against it
//!    (`NSAccessibility::accessibilityChildren`) — the exact protocol entry
//!    point a real AT client uses to wake an AccessKit adapter; and
//! 3. asserts the **activation state-flip** reached the live view:
//!    - the view's class is the dynamic AccessKit subclass (`AccessKit…` —
//!      proof the `SubclassingAdapter` overrides were installed; winit's
//!      stock view class does not contain `AccessKit`), AND
//!    - `accessibilityChildren` surfaced at least one AccessKit
//!      accessibility element (proof the query routed through
//!      `view_children → request_initial_tree`, i.e. activation fired).
//!
//! Both halves are produced ONLY by `SubclassingAdapter::new` running on
//! the live view — a string literal, decoy, or comment cannot dynamically
//! subclass a live Objective-C object nor make winit's view answer the
//! NSAccessibility protocol with AccessKit nodes. That is the
//! band-aid-immunity.
//!
//! ## Why a subprocess (winit recreation latch)
//!
//! winit 0.30 latches `EVENT_LOOP_CREATED` process-globally on the first
//! `EventLoop` construction and never resets it, and the runner's
//! `RealWinitHarness` already owns this process's one event loop (see
//! `super::pumped_ledger1`'s module rustdoc). So the registered scenario
//! re-execs the current xtask binary with the `pumped-ax-activation-probe`
//! subcommand — a fresh process whose sole event-loop owner is
//! [`run_app_pumped`]. Also invocable directly:
//! `cargo run -p xtask -- pumped-ax-activation-probe`.
//!
//! A real macOS window flashes briefly while the probe pumps — expected.
//!
//! ## Exit-code protocol (subprocess → scenario)
//!
//! - `0`  — ACTIVATED: the live MAIN `NSView` is the AccessKit dynamic
//!   subclass AND the in-process `accessibilityChildren` query surfaced
//!   AccessKit accessibility element(s) — the adapter activated /
//!   `request_initial_tree` fired. The A1 fix is in; the scenario PASSES.
//! - `3`  — **LEDGER #2 OBSERVED LIVE**: the query was issued against the
//!   live MAIN `NSView` but the view carries no AccessKit subclass and the
//!   query surfaced no AccessKit element — the plain Adapter stayed
//!   `Inactive` / `request_initial_tree` never fired. Today's expected RED.
//! - `1`  — seam inconclusive (`run_app_pumped` errored, or the loop never
//!   reached MAIN's draw path — the activation query could not have run
//!   against a live, materialized view).
//! - `10` — `window_created` never fired for MAIN (no handle to query).
//! - `11` — MAIN never drew a real frame (the view had not materialized;
//!   the production adapter install would not have run).
//! - `12` — `WindowHandle::ns_view_ptr()` returned `None` for MAIN, so the
//!   live `NSView` was never obtained — the production adapter-install path
//!   itself never ran and there is nothing to query (inconclusive: the
//!   seam did not reach the production install path).
//! - `13` — the AX-query drive phase never ran (guards against a vacuous
//!   pass).

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSView};
use objc2_foundation::NSArray;

use openapp::Painter;
use openapp_geo::Size;
use openapp_platform::{
    run_app_pumped, App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
};
use openapp_widget::{AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Widget};

use crate::error::TestError;
use crate::runner::RealWinitHarness;
use crate::tests::pumped_common::{run_probe_subprocess, PROBE_MAX_TICKS, PROBE_TICK_TIMEOUT};

/// Subprocess exit code meaning "seam worked; ledger #2 observed live"
/// (live MAIN `NSView` queried, but no AccessKit subclass / no AccessKit
/// child surfaced — the plain Adapter never activated).
pub const EXIT_LEDGER2_OBSERVED: i32 = 3;
/// `ns_view_ptr()` returned `None` for MAIN — the production adapter
/// install path never ran, so there is no live view to query.
pub const EXIT_NO_NS_VIEW: i32 = 12;
/// The AX-query drive phase never executed (vacuous-pass guard).
pub const EXIT_DRIVE_NEVER_RAN: i32 = 13;

/// Title of the probe's MAIN window.
const MAIN_TITLE: &str = "xtask pumped-ax-activation probe";

/// How many real MAIN frames the probe waits for before issuing the
/// activation query. The production macOS adapter is installed in
/// `WidgetApp::window_created` and its shared full-tree snapshot is primed
/// by the FIRST per-frame `update_if_active` (`adapter_handle.rs:478`,
/// driven from `Runtime::tick` inside `App::draw`). The probe waits for
/// several frames so the snapshot is non-empty when
/// `accessibilityChildren → view_children → request_initial_tree` reads it
/// — otherwise `request_initial_tree` returns `None` and the activated
/// adapter exposes only the placeholder root with no children, defeating
/// the `accessibility_children_count > 0` half of the observable.
const MAIN_DRAWS_BEFORE_QUERY: u32 = 3;

// ── Fixture: a focusable button-shaped leaf that publishes an AccessKit
//    node, so the runtime's published `AxTree` (forwarded each frame to the
//    real `SubclassingAdapter` and handed to VoiceOver on activation via
//    `request_initial_tree`) contains at least one element child. Mirrors
//    `pumped_action_wake`'s `AxButton`. ─────────────────────────────────
struct AxButton {
    label: &'static str,
}

impl Renderable for AxButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
}

impl Widget for AxButton {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.label.to_string())))
    }
}

/// The outcome of issuing the in-process NSAccessibility activation query
/// against the live MAIN `NSView`.
#[derive(Clone, Copy, Debug, Default)]
struct AxQueryOutcome {
    /// The live `NSView`'s Objective-C class name contained `AccessKit`
    /// (i.e. it was dynamically subclassed by `SubclassingAdapter` to
    /// carry the NSAccessibility overrides). Winit's stock view class does
    /// not — so this is `true` only after the A1 swap lands.
    view_is_accesskit_subclass: bool,
    /// The `accessibilityChildren` query surfaced at least one element.
    /// On the activated AccessKit view this is the AccessKit platform-node
    /// tree (an `NSAccessibilityElement` subtree); the count is recorded
    /// for the report.
    accessibility_children_count: usize,
}

impl AxQueryOutcome {
    /// The activation state-flip reached the live view: it is the AccessKit
    /// dynamic subclass AND the protocol query surfaced AccessKit children.
    /// Both halves are producible only by `SubclassingAdapter::new`
    /// running on the live view (the activation path
    /// `view_children → request_initial_tree`).
    fn activated(self) -> bool {
        self.view_is_accesskit_subclass && self.accessibility_children_count > 0
    }
}

/// Issue the in-process NSAccessibility activation query against the live
/// `NSView` behind `ns_view_ptr`.
///
/// This is the production activation entry point an AT client uses:
/// reading `accessibilityChildren` routes (post-A1) through the injected
/// `accessibilityChildren` override → `Adapter::view_children` →
/// `get_or_init_context` → `ActivationHandler::request_initial_tree`,
/// flipping `State::Inactive → State::Active`. Pre-A1 it hits winit's
/// stock view, which exposes no AccessKit element.
///
/// # Safety
///
/// `ns_view_ptr` must be the valid, unreleased `NSView *` returned by
/// `WindowHandle::ns_view_ptr()` for a live winit window owned by the
/// pumped loop (its lifetime spans this call). The pumped loop runs on the
/// macOS main thread, so reading the NSAccessibility surface here is
/// main-thread-correct.
fn query_ax_activation(ns_view_ptr: *mut c_void) -> AxQueryOutcome {
    // SAFETY: `ns_view_ptr` is the live winit `NSView *` from
    // `ns_view_ptr()` (per the fn `# Safety` contract). `retain` takes a
    // +1 reference for the duration of this query and releases it on drop;
    // it does not consume the window's ownership.
    let view: Retained<NSView> = match unsafe { Retained::retain(ns_view_ptr.cast::<NSView>()) } {
        Some(v) => v,
        None => return AxQueryOutcome::default(),
    };

    // (a) Is the live view the AccessKit dynamic subclass? `SubclassingAdapter`
    // registers a subclass named `AccessKitSubclassOf<winit-class>`; winit's
    // stock view class name does not contain `AccessKit`.
    let class_name = (*view).class().name();
    let view_is_accesskit_subclass = class_name.contains("AccessKit");

    // (b) Issue the activation query. `accessibilityChildren` is the
    // NSAccessibility-protocol entry point; on the activated AccessKit view
    // it returns the AccessKit platform-node tree. The trait method is
    // `unsafe` (objc2 cannot prove main-thread / valid-receiver at the type
    // level); the contract above discharges it.
    // SAFETY: `view` is a live `NSView` on the main thread (see fn contract).
    let children: Option<Retained<NSArray>> = unsafe { view.accessibilityChildren() };
    let accessibility_children_count = children.map(|arr| arr.count()).unwrap_or(0);

    AxQueryOutcome {
        view_is_accesskit_subclass,
        accessibility_children_count,
    }
}

/// Probe [`App`]: wraps the production [`openapp::WidgetApp`] and DELEGATES
/// every `App` trait method to it, so the REAL macOS adapter-install path
/// runs — `WidgetApp::window_created` (`crates/openapp-widget/src/app.rs:1813`)
/// builds `AdapterHandle::macos_from_ns_view`, which (post-A1) calls
/// `accesskit_macos::SubclassingAdapter::new(ns_view_ptr, RuntimeActivationHandler,
/// ForwardingActionHandler)` and DYNAMICALLY SUBCLASSES the live `NSView`.
/// The probe never installs or substitutes an adapter of its own (unlike
/// `pumped_action_wake`, which overwrites the macOS adapter with a
/// __test-support mock): the real `SubclassingAdapter` MUST stay installed —
/// it is the thing that subclasses the view, and that subclass is half the
/// observable.
///
/// On top of the delegation, the probe interposes a tick-driven state
/// machine: once MAIN has been created and drawn enough real frames (so the
/// adapter is installed AND its shared full-tree snapshot is primed by the
/// per-frame `update_if_active`), it retrieves MAIN's live `NSView *` via
/// the public `WindowHandle::ns_view_ptr()` and issues the in-process
/// NSAccessibility activation query against it, recording whether the
/// activation state-flip reached the live view.
struct AxActivationProbeApp {
    /// The real production orchestrator. Its `window_created` runs the
    /// macOS `SubclassingAdapter` install on the live `NSView`, and its
    /// per-frame `draw` (→ `Runtime::tick` → `update_if_active`) primes the
    /// activation snapshot the probe's query reads back.
    inner: openapp::WidgetApp,
    /// `about_to_wait` call count — the probe's clock.
    ticks: u32,
    /// Window ids `window_created` fired for.
    window_created_ids: Vec<WindowId>,
    /// MAIN's handle, stashed from `window_created`.
    main_handle: Option<WindowHandle>,
    /// Count of real MAIN frames drawn (each primes/refreshes the adapter's
    /// activation snapshot via the per-frame `update_if_active`).
    main_draws: u32,
    /// Whether the AX-query drive phase ran (the query was issued).
    drove_query: bool,
    /// `true` iff `ns_view_ptr()` returned `Some` for MAIN when the drive
    /// phase ran (the production adapter-install path had a live view).
    saw_live_ns_view: bool,
    /// The recorded activation-query outcome.
    outcome: AxQueryOutcome,
    /// Tick the drive phase ran (so we can close shortly after).
    drove_tick: Option<u32>,
}

impl AxActivationProbeApp {
    fn new() -> Self {
        // The production umbrella constructor: installs the default
        // factories + the real async spawner + the real event-loop waker,
        // and roots a focusable `AxButton` body at MAIN so the published
        // `AxTree` (forwarded each frame to the live `SubclassingAdapter`
        // and handed to VoiceOver on activation via `request_initial_tree`)
        // carries at least one element node. Its `window_created` runs the
        // real macOS adapter install (`app.rs:1813` → `macos_from_ns_view`
        // → `SubclassingAdapter::new`).
        let body = || {
            openapp::WidgetApp::root(AxButton {
                label: "AX Activation Target",
            })
        };
        Self {
            inner: openapp::WidgetApp::new(body),
            ticks: 0,
            window_created_ids: Vec::new(),
            main_handle: None,
            main_draws: 0,
            drove_query: false,
            saw_live_ns_view: false,
            outcome: AxQueryOutcome::default(),
            drove_tick: None,
        }
    }
}

impl App for AxActivationProbeApp {
    fn primary_window(&self) -> WindowId {
        self.inner.primary_window()
    }

    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        self.inner.on_event(window, event)
    }

    fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size) {
        if window == WindowId::MAIN {
            self.main_draws += 1;
        }
        // Delegate the real frame (layout + paint + `Runtime::tick`, whose
        // post-paint arm forwards `publish_ax()` through the live adapter's
        // `update_if_active` — priming the activation snapshot the probe's
        // query reads back).
        self.inner.draw(window, painter, size);
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.ticks += 1;

        // Drive phase: once MAIN's `window_created` fired (so the production
        // adapter-install path ran against the live `NSView`) AND MAIN has
        // drawn enough real frames (so the adapter's full-tree snapshot is
        // primed), issue the in-process activation query against MAIN's live
        // `NSView`. Run it exactly once.
        let main_created = self.window_created_ids.contains(&WindowId::MAIN);
        if !self.drove_query && main_created && self.main_draws >= MAIN_DRAWS_BEFORE_QUERY {
            if let Some(handle) = self.main_handle.clone() {
                match handle.ns_view_ptr() {
                    Some(ptr) => {
                        self.saw_live_ns_view = true;
                        self.outcome = query_ax_activation(ptr);
                    }
                    None => {
                        // No live NSView — the production adapter install
                        // never ran; the probe cannot witness activation.
                        self.saw_live_ns_view = false;
                    }
                }
                self.drove_query = true;
                self.drove_tick = Some(self.ticks);
            }
        }

        // A couple ticks after driving, close MAIN so the loop exits cleanly
        // rather than burning to tick exhaustion.
        if let Some(t) = self.drove_tick {
            if self.ticks >= t + 2 {
                if let Some(h) = self.main_handle.take() {
                    h.close();
                    return NextWake::Idle;
                }
            }
        }

        // Before the drive phase, keep the loop spinning via the production
        // wake so MAIN materializes + redraws (priming the snapshot); after
        // the close is issued, settle to `Idle`. The probe never coerces
        // the production wake when it would mask materialization.
        if self.main_handle.is_none() {
            NextWake::Idle
        } else {
            NextWake::Soon
        }
    }

    fn create_window(&mut self, config: WindowConfig) -> WindowId {
        self.inner.create_window(config)
    }

    fn on_window_close(&mut self, window: WindowId) -> bool {
        self.inner.on_window_close(window)
    }

    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        self.window_created_ids.push(id);
        if id == WindowId::MAIN {
            self.main_handle = Some(handle.clone());
        }
        // Run the production per-window allocation + macOS adapter install
        // (`app.rs:1813`: on a `Some` `ns_view_ptr()` this builds the live
        // `SubclassingAdapter` that subclasses the `NSView`). The probe does
        // NOT overwrite it.
        self.inner.window_created(id, config, handle);
    }

    fn clear_color(&self, window: WindowId) -> openapp::Color {
        self.inner.clear_color(window)
    }
}

/// Subprocess body for the `pumped-ax-activation-probe` subcommand.
/// Returns the exit code per the module-level protocol.
pub fn run_probe() -> i32 {
    let config = WindowConfig::default().title(MAIN_TITLE).size(Size {
        width: 320.0,
        height: 200.0,
    });

    let app = match run_app_pumped(
        config,
        AxActivationProbeApp::new(),
        PROBE_MAX_TICKS,
        PROBE_TICK_TIMEOUT,
    ) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[pumped-ax-activation-probe] run_app_pumped failed: {e}");
            return 1;
        }
    };

    let main_drawn = app.main_draws > 0;
    eprintln!(
        "[pumped-ax-activation-probe] ticks={} created={:?} main_draws={} \
         drove_query={} drove_tick={:?} saw_live_ns_view={} \
         view_is_accesskit_subclass={} accessibility_children_count={}",
        app.ticks,
        app.window_created_ids,
        app.main_draws,
        app.drove_query,
        app.drove_tick,
        app.saw_live_ns_view,
        app.outcome.view_is_accesskit_subclass,
        app.outcome.accessibility_children_count,
    );

    // Seam-liveness gate: the probe is only conclusive if the real loop
    // demonstrably materialized + drew MAIN (so the production
    // adapter-install path ran against a real view).
    if app.ticks == 0 || !main_drawn {
        eprintln!(
            "[pumped-ax-activation-probe] INCONCLUSIVE: the pumped loop never \
             reached MAIN's draw path, so the activation query could not run \
             against a live, materialized NSView"
        );
        return 1;
    }
    if !app.window_created_ids.contains(&WindowId::MAIN) {
        eprintln!("[pumped-ax-activation-probe] window_created never fired for MAIN");
        return 10;
    }
    if !main_drawn {
        eprintln!("[pumped-ax-activation-probe] MAIN never drew a real frame");
        return 11;
    }
    if !app.drove_query {
        eprintln!(
            "[pumped-ax-activation-probe] the AX-query drive phase never ran — \
             the activation query was not issued (would be a vacuous pass)"
        );
        return EXIT_DRIVE_NEVER_RAN;
    }
    if !app.saw_live_ns_view {
        eprintln!(
            "[pumped-ax-activation-probe] ns_view_ptr() returned None for MAIN — \
             the production adapter-install path never obtained a live NSView, \
             so the activation query had nothing to drive (inconclusive)"
        );
        return EXIT_NO_NS_VIEW;
    }

    if app.outcome.activated() {
        eprintln!(
            "[pumped-ax-activation-probe] ACTIVATED: the live MAIN NSView is the \
             AccessKit dynamic subclass and the in-process accessibilityChildren \
             query surfaced {} AccessKit element(s) — the adapter activated / \
             request_initial_tree fired. Ledger #2 is FIXED.",
            app.outcome.accessibility_children_count
        );
        0
    } else {
        eprintln!(
            "[pumped-ax-activation-probe] *** RED (exit {EXIT_LEDGER2_OBSERVED}) — NOT \
             ACTIVATED — LEDGER #2 STILL OPEN ***: the in-process NSAccessibility \
             query was issued against the live MAIN NSView, but the view is NOT the \
             AccessKit dynamic subclass (view_is_accesskit_subclass={}) and the query \
             surfaced no AccessKit element (accessibility_children_count={}) — so the \
             macOS AccessKit adapter never left State::Inactive and VoiceOver is inert \
             end-to-end. THIS IS A FAILURE, NOT A PASS. \
             Root cause when this RED appears: the production \
             `AccessibilityNode`/`SubclassingAdapter` install at \
             `AdapterHandle::macos_from_ns_view` (built in \
             `crates/openapp-widget/src/adapter_handle.rs`) did NOT run against \
             MAIN's live NSView, so no NSAccessibility overrides were injected and \
             the activation path (view_children → request_initial_tree) never fires. \
             The phase5.0-a11y A1 fix HOISTS that install out of the eager-MAIN-dead \
             `if !runtime_was_present` gate in `WidgetApp::window_created` \
             (crates/openapp-widget/src/app.rs); if you are seeing this RED after \
             that fix, the hoist has regressed (AP#18 revert-replay) — do NOT edit \
             this probe to silence it. See docs/openapp-platform-deficiency.md \
             §Untestable-band inspection ledger, bug #2.",
            app.outcome.view_is_accesskit_subclass, app.outcome.accessibility_children_count,
        );
        EXIT_LEDGER2_OBSERVED
    }
}

/// Registered `test-real-winit` scenario: re-exec the current xtask binary
/// with the `pumped-ax-activation-probe` subcommand (fresh process — winit's
/// event-loop recreation latch is process-global; see the module rustdoc)
/// and translate its exit code into the house PASSED/FAILED result.
///
/// EXPECTED TODAY: FAILED with "LEDGER #2 OBSERVED LIVE" — this scenario is
/// the behavioral RED witness for untestable-band ledger bug #2 and flips
/// GREEN only when the phase5.0-a11y A1 `SubclassingAdapter` swap lands.
///
/// The `&mut RealWinitHarness` parameter is unused (the probe must NOT touch
/// this process's event loop) but kept so the scenario registers in the
/// standard `TestFn` table.
pub fn ax_activation_scenario(_harness: &mut RealWinitHarness) -> Result<(), TestError> {
    run_probe_subprocess("pumped-ax-activation-probe")
}
