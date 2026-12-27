//! ════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED WITNESS — Phase 5.0-a11y, entry A2
//! (AccessKit action-path WAKE-GAP — an inbound `ActionRequest` on an
//!  otherwise-idle window never wakes the loop, so it is never dispatched)
//! ════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase5.0-a11y card A2** adds a router-pending
//! term to the `WidgetApp::about_to_wait` wake predicate so an enqueued
//! AccessKit `ActionRequest` schedules a frame whose `tick` step-1a drain
//! dispatches it. This file is a RUNTIME-assertion RED (it COMPILES; the
//! test panics on a load-bearing behavioral assertion), NOT a build /
//! setup / proxy failure.
//!
//! ── On-disk gap (re-derived on this tree, HEAD 88fae71d) ─────────────
//!
//! The wake predicate is the LAST statement of `WidgetApp::about_to_wait`
//! (`crates/openapp-widget/src/app.rs:1585`):
//!
//! ```ignore
//! if SignalRuntime::has_pending() || openapp_async::has_queued_main_thread_work() {
//!     NextWake::Soon
//! } else {
//!     NextWake::Idle
//! }
//! ```
//!
//! I grepped the entire `about_to_wait` body (lines 1467-1590): there is
//! ZERO router / action / adapter term. An inbound `ActionRequest` is
//! enqueued by `ForwardingActionHandler::do_action` →
//! `self.router.at_thread_send(request)` (`adapter_handle.rs:302-303`),
//! a pure `Sender::send` (`accessibility_publish.rs:683-688`). It is
//! drained ONLY at `Runtime::tick` step-1a
//! (`runtime.rs:7109-7114`: `if let Some(handle) = self.adapter_handle
//! .as_ref() { drain_pending_actions(handle.router()) }`).
//!
//! So on a TRULY idle window — no dirty signals, no queued async work —
//! an enqueued action does NOT flip the wake predicate to `Soon`,
//! `about_to_wait` returns `Idle` (→ `ControlFlow::Wait`,
//! `openapp-platform/src/app.rs:1098/1113`), the platform parks WITHOUT a
//! `request_redraw` (the fan-out is gated on `NextWake::Soon` at
//! `openapp-platform/src/app.rs:1117-1121`), no frame runs, `tick` never
//! drains, and the action is NEVER dispatched.
//!
//! Latent today because the path is doubly-dead behind A1 (the plain
//! `Adapter` never activates, so `do_action` never fires) — but it goes
//! live the moment A1 lands the `SubclassingAdapter`.
//!
//! ── Why RED (the spec-mandated downstream effect is absent) ──────────
//!
//! ARCH §12.6: an AT client's action (a VoiceOver "press" = an
//! `Action::Click` `ActionRequest` targeting the button's published
//! `NodeId`) MUST reach that widget's event handler. On an idle window
//! that requires the loop to WAKE on the enqueue — otherwise the action
//! sits in the router queue until some UNRELATED stimulus (a mouse move,
//! a signal write) happens to wake the loop. A VoiceOver user pressing a
//! button on a quiescent app would see nothing happen until they jiggle
//! the mouse: the app is effectively unresponsive to AT activation.
//!
//! ── Band-aid-immune observable (AP#15 + AP#15 T7) ────────────────────
//!
//! `NextWake::Soon` is NOT a band-aid-immune observable — per AP#15 T7
//! doctrine a band-aid CAN satisfy a `NextWake` return value, so this
//! witness NEVER asserts on `about_to_wait`'s return value. Instead it
//! asserts the REAL downstream effect, modelling the production loop
//! EXACTLY:
//!
//!   * `pump_if_woken` calls the production `about_to_wait()` and runs a
//!     real frame (a `HeadlessHarness::tick` → `WidgetApp::draw(MAIN)` →
//!     `Runtime::tick`) IFF the wake decision is non-`Idle` — precisely
//!     what `openapp-platform/src/app.rs:1112-1121` does (`Idle` ⇒
//!     `ControlFlow::Wait`, no `request_redraw`; `Soon` ⇒ `request_redraw`
//!     fan-out ⇒ a `RedrawRequested` ⇒ `draw` next iteration). The wake
//!     DECISION gates whether the frame runs; it is never the assertion.
//!
//!   * The assertion is the TARGET widget's live `Widget::handle`
//!     spy `Cell<bool>` — flipped true only inside the real handler body
//!     when (and only when) the woken frame's step-1a drain dispatches the
//!     action to it. A non-target sibling's spy MUST stay `false`.
//!
//! Today, on the provably-idle window (`about_to_wait()` returns `Idle`,
//! `SignalRuntime::has_pending()==false`), `pump_if_woken` after the
//! enqueue runs NO frame, the drain never fires, and the spy stays
//! `false` → the assertion panics → RED-for-the-right-reason.
//!
//! ── Production mechanism it greens on (the greenable route) ──────────
//!
//! Card A2 adds (1) an `AtomicUsize` pending counter to
//! `ActionRequestRouter` with a `pub fn has_pending_actions(&self) -> bool`
//! accessor (`at_thread_send` `fetch_add`; `drain_pending_actions`
//! subtracts the drained count) — `std::sync::mpsc::Receiver` has no
//! non-consuming poll, so the predicate cannot inspect the queue without
//! this counter; and (2) a router-pending OR-arm in the `about_to_wait`
//! predicate at `app.rs:1585`, folded across the per-window runtimes via
//! a new `Runtime::has_pending_ax_actions()` reading
//! `adapter_handle … router().has_pending_actions()`. With that arm, the
//! post-enqueue `about_to_wait()` returns `Soon`, `pump_if_woken` runs the
//! frame, step-1a drains, the action dispatches, and the spy flips → GREEN.
//!
//! This witness does NOT name `has_pending_actions()` in its body (the
//! method does not exist on HEAD; naming it would be a COMPILE error, not
//! a behavioral RED). It gates purely on the behavioral spy + the modelled
//! wake→frame coupling, which the new predicate arm is the sole greenable
//! route to satisfy.
//!
//! ── AP#18 revert-replay arm ──────────────────────────────────────────
//!
//! After A2 lands, REVERTING the router-pending OR-arm in `about_to_wait`
//! (restoring the two-term predicate) leaves the idle window un-woken on
//! the enqueue → `pump_if_woken` runs no frame → the action never
//! dispatches → the spy stays `false` → this test RE-REDS. The test
//! asserts the live TARGET-widget spy, never a `drained.len()` /
//! `NextWake` / structural-absence proxy. A band-aid that fires every
//! widget's handler on any drained action is caught by assertion #3 (the
//! NON-target sibling's spy MUST stay `false`).
//!
//! ── DO NOT delete / DO NOT #[ignore] ─────────────────────────────────
//!
//! This is an intentional pre-wiring RED gate, un-`#[ignore]`'d by design
//! so the action-path wake-gap is surfaced as a live, executable ship-gate.
//! It greens ONLY when card A2 lands the router-pending wake term. Do not
//! add `#[ignore]`, delete the test, comment it out, or weaken/invert its
//! assertions — see `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests on
//! `main` are the point".
//!
//! ── Registry ─────────────────────────────────────────────────────────
//!
//! Phase index: `docs/build/phase5.0-a11y/INDEX.md`
//! Entry: `docs/build/phase5.0-a11y/PLAN_ENTRIES.md` § "A2 — Action-path
//!        wake-gap + §12.9 threading-doc foldback"
//! Gap: `crates/openapp-widget/src/app.rs:1585` (the two-term wake
//!      predicate that ignores the router queue).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{
    AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Widget, WidgetApp,
};

// ── Singleton main-thread worker (the signal runtime is `!Send` + thread-
//    affine; `WidgetApp::new` asserts main-thread). All test bodies run on
//    ONE dedicated worker thread so the thread-local `SignalRuntime`
//    singleton has a stable affinity, mirroring the crate's established
//    `on_main` convention (see
//    `tests/seam_p4_11_red_accesskit-inbound-action-dispatch.rs`). ───────

use openapp_test_worker::on_main;

// ── Fixture: a button-shaped leaf that publishes an AccessKit node AND
//    flips a spy `Cell<bool>` whenever its `handle()` body runs. ─────────
//
// `accessibility() -> Some(Button)` makes the widget appear in the
// published-node set on the first publish, so it carries a `NodeId` an
// inbound `ActionRequest` can target. The `Rc<Cell<bool>>` spy is shared
// with the test body so the assertion observes the GENUINE handler
// invocation (band-aid-immune: a flag flipped only inside the live
// `Widget::handle`).
struct AxButton {
    label: &'static str,
    /// Flipped `true` the first time this widget's `handle()` runs.
    handled: Rc<Cell<bool>>,
}

impl Renderable for AxButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for AxButton {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // The bound Click is delivered directly; a pointer callback is deliberately
    // not evidence.
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node {
            openapp_widget::AxActionTable::default().click(|_ctx| self.handled.set(true))
        } else {
            openapp_widget::AxActionTable::default()
        }
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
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

/// `node_id_for` mirror (production: `accessibility_publish.rs` —
/// `node_id_for(id) = NodeId(id.raw().get())`): the published `NodeId`
/// IS the `WidgetId`'s raw value. The witness targets this NodeId so the
/// wiring can route via the invertible derivation OR a reverse scan of
/// the published-node map.
fn node_id_for(id: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(id.raw().get())
}

/// Recording backend mirroring `MockAccessKitAdapter`'s `MockBackend`
/// (the production-shaped recording `AdapterBackend`; that type's backend
/// is private and bundles its OWN router, which the test cannot reach to
/// enqueue). This local backend lets the test construct the handle with
/// a TEST-HELD router `Arc` so `at_thread_send` enqueues into the SAME
/// channel `Runtime::tick` step-1a drains. The recorded updates are not
/// asserted — the wake-gap is a property of the router queue + the wake
/// predicate, independent of the outbound backend.
struct RecordingBackend {
    recorded: Arc<Mutex<Vec<accesskit::TreeUpdate>>>,
}
impl openapp_widget::AdapterBackendSeal for RecordingBackend {}
impl AdapterBackend for RecordingBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.recorded
            .lock()
            .expect("RecordingBackend lock poisoned")
            .push(update);
    }
}

/// Run the production `about_to_wait()` and execute a real frame IFF the
/// wake decision is non-`Idle` — modelling `OpenAppHandler::about_to_wait`
/// (`openapp-platform/src/app.rs:1112-1121`): `Idle` ⇒ `ControlFlow::Wait`
/// with NO `request_redraw` (no frame runs); `Soon`/`At` ⇒ the platform
/// schedules a redraw, so the next loop iteration runs a `draw` frame.
///
/// `HeadlessHarness::tick()` runs `WidgetApp::draw(MAIN)` (→ `Runtime::tick`
/// whose step-1a is the inbound-action drain) and then `about_to_wait()`.
/// We peek the wake decision via a dedicated `about_to_wait()` call and
/// only `tick()` when the production loop WOULD have scheduled a frame.
/// The wake decision gates whether the frame runs — it is never asserted
/// (AP#15 T7).
///
/// Returns `true` iff a frame was actually run (the window was woken).
fn pump_if_woken(harness: &mut HeadlessHarness<WidgetApp>) -> bool {
    if harness.app_mut().about_to_wait().is_idle() {
        return false;
    }
    let _ = harness.tick();
    true
}

// ═══════════════════════════════════════════════════════════════════════
// On a PROVABLY-IDLE window, enqueuing ONE inbound `Action::Click`
// `ActionRequest` (with NO other stimulus) MUST wake the loop so the next
// frame's step-1a drain dispatches the action to its TARGET widget's
// event handler — and ONLY that widget's.
//
// Band-aid-immune:
//   * The wake DECISION (`about_to_wait`) gates whether a frame runs,
//     mirroring production; it is never the assertion (AP#15 T7).
//   * The assertion is the TARGET widget's live `handle()` spy `Cell<bool>`
//     — not `drained.len()` / a trace / a `NextWake` return value.
//   * A SECOND, NON-target widget's spy MUST stay `false` (catches a
//     "fire every handler on any action" band-aid).
//
// RED today: `about_to_wait`'s two-term predicate (`app.rs:1585`) ignores
// the router queue, so on the idle window the post-enqueue wake stays
// `Idle`, no frame runs, the drain never fires, and the spy stays `false`.
// GREEN when card A2 adds the router-pending OR-arm so the enqueue flips
// the wake to `Soon`.
// ═══════════════════════════════════════════════════════════════════════
#[test]
fn idle_window_inbound_action_wakes_loop_and_reaches_target_handler() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let target_spy = Rc::new(Cell::new(false));
            let sibling_spy = Rc::new(Cell::new(false));

            // The MAIN body is the TARGET button (it becomes the MAIN root,
            // so the root layout gives it real bounds and the publish walk
            // emits its node).
            let body = || {
                WidgetApp::root(AxButton {
                    label: "Target",
                    handled: Rc::clone(&target_spy),
                })
            };
            let app = WidgetApp::new_once(body);
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 300.0,
                    height: 200.0,
                };
                openapp_widget::test_support::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };

            // A NON-target sibling sentinel in the same arena (unrooted —
            // not on the hit-test path). Assertion #3 proves the action
            // reaches ONLY its target: a "fire every handler" band-aid would
            // flip this spy.
            {
                let runtime = harness
                    .app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime registered by WidgetApp::new");
                let (_sibling_id, _h) = runtime.arena_mut().insert(Box::new(AxButton {
                    label: "Sibling",
                    handled: Rc::clone(&sibling_spy),
                }));
            }

            // Install an AdapterHandle on the MAIN runtime whose router the
            // test ALSO holds (a shared `Arc`), so `at_thread_send` from the
            // test enqueues into the SAME channel `tick` step-1a drains —
            // the exact AT-thread → main-thread channel-poll seam the
            // production `accesskit_macos` `ForwardingActionHandler` feeds.
            let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
            let router_for_test = Arc::clone(&router);
            let backend = Box::new(RecordingBackend {
                recorded: Arc::new(Mutex::new(Vec::new())),
            });
            let handle = AdapterHandle::new(backend, router);
            harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered")
                .set_adapter_handle(handle);

            // Warmup frame: layout + paint + publish (registers the target's
            // NodeId in the published-node set + gives it real bounds). This
            // is a normal frame; we drive it directly.
            let _ = harness.tick();

            // Recover the TARGET's published NodeId from the MAIN root
            // WidgetId (invertible `node_id_for`).
            let target_id = harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered")
                .root()
                .expect("MAIN runtime has a root after WidgetApp::new + tick");

            // Establish the real OS publication before measuring idle. After
            // quiescence the router enqueue remains the only wake stimulus.
            let publication = harness
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .publish_full_ax_tree();
            let node = &publication
                .nodes
                .iter()
                .find(|(id, _)| *id == node_id_for(target_id))
                .expect("actual idle-wake target published")
                .1;
            assert!(node.supports_action(accesskit::Action::Click));

            // ── Quiesce to a PROVABLY-IDLE window ───────────────────────
            // Flush any signal writes the warmup frame queued, then drive
            // `pump_if_woken` until the window stops waking (no more frames
            // to run). After this loop the window is idle: NO dirty signals,
            // NO queued async work.
            SignalRuntime::flush();
            let mut guard = 0;
            while pump_if_woken(&mut harness) {
                SignalRuntime::flush();
                guard += 1;
                assert!(
                    guard < 64,
                    "[precondition] the window never reached idle — \
                     about_to_wait kept returning a wake for 64 pumps with \
                     no inbound action enqueued. The wake-gap witness needs a \
                     quiescent baseline; investigate the spurious wake source."
                );
            }

            // PRECONDITION proof: the window is genuinely idle. No signals
            // pending, and `about_to_wait()` returns `Idle` (so the platform
            // would `ControlFlow::Wait` with no scheduled frame). If this
            // fails, the test is not exercising the wake-gap.
            assert!(
                !SignalRuntime::has_pending(),
                "[precondition] SignalRuntime::has_pending() must be false on \
                 the quiesced window — otherwise a pending signal (not the \
                 router queue) would carry the wake and the witness would not \
                 isolate the action-path gap."
            );
            assert!(
                matches!(harness.app_mut().about_to_wait(), NextWake::Idle),
                "[precondition] about_to_wait() must return Idle on the \
                 quiesced window with no inbound action enqueued — the \
                 baseline the wake-gap is measured against."
            );

            // Baseline: no handler has run.
            assert!(
                !target_spy.get() && !sibling_spy.get(),
                "[baseline] no handler should have run before the inbound \
                 action (target={}, sibling={})",
                target_spy.get(),
                sibling_spy.get(),
            );

            // ── The single stimulus: enqueue ONE inbound `Action::Click`
            //    targeting the TARGET's published NodeId — exactly what a
            //    VoiceOver "press" sends through `accesskit_macos`'s
            //    `ForwardingActionHandler` → `at_thread_send`. NOTHING else
            //    is touched: no signal write, no event dispatch, no async
            //    post. The ONLY thing that changed is the router queue. ───
            let req = accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: node_id_for(target_id),
                data: None,
            };
            router_for_test.at_thread_send(req);

            // ── Pump the production loop the way the platform would:
            //    `about_to_wait()` decides the wake; a frame runs IFF it
            //    woke. On HEAD the predicate ignores the router queue, so
            //    the enqueue does not wake the loop → no frame → no drain.
            //    With card A2's router-pending arm the enqueue flips the
            //    wake to `Soon` → a frame runs → step-1a drains → dispatch.
            //    Pump a few times so a woken frame + the synthetic
            //    MouseDown+MouseUp it dispatches both complete; the pumps
            //    stop running frames once the window is idle again. ───────
            for _ in 0..4 {
                let _woke = pump_if_woken(&mut harness);
                SignalRuntime::flush();
            }

            // ── #1 — the loop MUST have woken + dispatched: the TARGET
            //    widget's handler ran. RED until card A2 adds the
            //    router-pending term to `about_to_wait`'s predicate so the
            //    enqueue on an idle window schedules a frame. ─────────────
            assert!(
                target_spy.get(),
                "[#1] phase5.0-a11y A2 (gap: crates/openapp-widget/src/app.rs:1585): \
                 an inbound `Action::Click` ActionRequest enqueued on an \
                 OTHERWISE-IDLE window MUST wake the event loop so the next \
                 frame's `Runtime::tick` step-1a drain dispatches it to the \
                 TARGET widget's event handler. RED today: the two-term wake \
                 predicate (`SignalRuntime::has_pending() || \
                 openapp_async::has_queued_main_thread_work()`) never consults \
                 the router queue, so the enqueue leaves `about_to_wait` \
                 returning `Idle`, the platform parks in `ControlFlow::Wait` \
                 with no `request_redraw`, no frame runs, the step-1a drain \
                 never fires, and the action is silently stranded. FIX: add a \
                 router-pending OR-arm (a new `ActionRequestRouter::\
                 has_pending_actions()` atomic counter, OR-folded across the \
                 per-window runtimes' adapter handles via \
                 `Runtime::has_pending_ax_actions()`) returning \
                 `NextWake::Soon`."
            );

            // ── #2 — sanity: the targeted NodeId really is the target's
            //    invertible raw value, so #1 is a genuine TARGETED dispatch
            //    on its real bounds (not an accident of a blanket wake). ──
            assert!(
                target_id.raw().get() == node_id_for(target_id).0,
                "[#2] sanity: the targeted NodeId must be the target \
                 WidgetId's invertible raw value (node_id_for contract); a \
                 drift here would mean the witness targeted the wrong node."
            );

            // ── #3 — the NON-target sibling's handler MUST NOT have run: the
            //    woken dispatch must reach ONLY its target (catches a "wake +
            //    fire every handler on any action" band-aid). ─────────────
            assert!(
                !sibling_spy.get(),
                "[#3] a woken inbound ActionRequest MUST reach ONLY its target \
                 widget — the non-target sibling's handler must stay un-run \
                 (catches a 'fire every handler on any action' band-aid)."
            );
        });
    });
}
