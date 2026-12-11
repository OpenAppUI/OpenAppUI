// SEAM-GATE #10: Live focus-event pipeline (INV9/INV10) — ARCH §5.3 L1863-1865 — RED until migration (architectural_debt.md).
//
//! **Incomplete-migration ship-gate — focus re-dispatch lives only in
//! the test-only `Runtime::tick`, not in the production frame path.**
//!
//! # The canonical contract (ARCH §5.3 L1863-1865)
//!
//! > "When focus changes, the outgoing widget receives
//! > `UiEvent::FocusLost` and the incoming widget receives
//! > `UiEvent::FocusGained`."
//!
//! This is the live focus pipeline (INV9/INV10): a per-frame
//! `drain_focus_events` re-dispatch. The framework queues
//! `FocusChange::Lost(old)` + `FocusChange::Gained(new)` inside
//! `FocusManager::focus` (`focus.rs:363-375`); something must DRAIN that
//! queue every frame and RE-DISPATCH each queued event to the affected
//! widget's `Widget::handle` so widgets can run blur/focus effects
//! (blink the caret only while focused, etc.).
//!
//! # What is UNWIRED at HEAD
//!
//! The drain+re-dispatch loop lives ONLY in `Runtime::tick`
//! (`runtime.rs:6431-6464`), reached via the __test-support shim
//! `FocusManager::drain_focus_events_for_test_support`. `Runtime::tick`
//! is the single-tick test convenience — the PRODUCTION frame path is
//! `WidgetApp::on_event` (per-event dispatch, `app.rs:1137-1139`)
//! followed by `WidgetApp::draw` (flush → layout → paint, plus the
//! AccessKit drain/publish, `app.rs:1195-1290`). `WidgetApp::draw`
//! NEVER calls any focus drain. So in the real app, a focus change
//! queues the events but nothing ever re-dispatches them: the outgoing
//! widget never sees `FocusLost` and the incoming widget never sees
//! `FocusGained`.
//!
//! # Why this COMPILES today and FAILS today
//!
//! Both ends of the wire exist:
//!   * the SOURCE (a focus change that queues the events) — driven via
//!     the public `Runtime::focus_mut().focus(handle)` API, and
//!   * the SINK (`Widget::handle` receiving `FocusGained` /
//!     `FocusLost`) — observed by two recording fixture widgets.
//!     Only the WIRING between them — a drain call inside `WidgetApp::draw`
//!     — is absent. The test drives a focus change and then runs ONE
//!     production frame (`WidgetApp::draw`), then asserts the outgoing
//!     widget got `FocusLost` and the incoming got `FocusGained`. Today the
//!     drain never fires on the `draw` path, so neither widget records the
//!     event and the assertions FAIL.
//!
//! # Turns GREEN when
//!
//! The migration lifts the focus drain+re-dispatch out of `Runtime::tick`
//! into `WidgetApp::draw` (post-layout), calling the non-test drain
//! (`FocusManager::drain_focus_events`). At that point one `draw` frame
//! re-dispatches the queued focus events and both assertions pass.
//!
//! # Harness reuse
//!
//! * Singleton-worker `on_main` + `MockPainter` — copied verbatim from
//!   `tests/seam_input_typing_into_clicked_field.rs` (the established
//!   pattern for driving `WidgetApp::on_event` / `WidgetApp::draw` off
//!   the signal-runtime's affine main thread).
//! * Recording focusable fixtures + `Rc<RefCell<…>>` observation +
//!   `WidgetHandle::<dyn Widget>::from_id` focus driving — the
//!   `tests/focus_tab_ring.rs` / `tests/seam_d9_l6_*` pattern.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{App, EventResult, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetHandle};

// ── Singleton-worker harness ────────────────────────────────────────
//
// Mirrors `tests/seam_input_typing_into_clicked_field.rs`: the
// `openapp_signals` per-process runtime is thread-affinity-bound
// (constructing a `Runtime` calls `assert_main_thread`), so every test
// body routes through one dedicated worker thread to keep `cargo test`'s
// parallelism from tripping the assertion.

use openapp_test_worker::on_main;

// ── MockPainter — does no rendering; `WidgetApp::draw` needs a Painter
//    to run the frame's flush/layout/paint steps. Copied verbatim from
//    `tests/seam_input_typing_into_clicked_field.rs`. ────────────────

use openapp_paint::test_support::mock::MockPainter;
// ── Recording focusable fixtures ────────────────────────────────────
//
// Each leaf records, into a shared `Rc<RefCell<FocusLog>>`, whether its
// `Widget::handle` was invoked with `FocusGained` / `FocusLost`.
// The single-element `target_path = vec![handle.id()]` the focus-drain
// loop builds (`runtime.rs:6435`) routes the event straight to TARGET
// phase → `invoke_handle` → `<dyn Widget as Widget>::handle`
// (`dispatch.rs:230-238`), so this is the exact sink the canonical
// pipeline must reach.

#[derive(Default)]
struct FocusLog {
    gained: bool,
    lost: bool,
}

type SharedLog = Rc<RefCell<FocusLog>>;

struct RecordingFocusable {
    log: SharedLog,
}

impl Renderable for RecordingFocusable {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RecordingFocusable {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::FocusGained => {
                self.log.borrow_mut().gained = true;
                EventResult::Handled
            }
            UiEvent::FocusLost => {
                self.log.borrow_mut().lost = true;
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

/// Container holding two focusable children (so both leaves live in the
/// runtime's arena and are reachable by id for the focus re-dispatch).
/// `is_focusable` defaults to `false` — the container itself never
/// takes focus.
struct TwoChildContainer {
    children: Rc<RefCell<Vec<WidgetId>>>,
}

impl Renderable for TwoChildContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TwoChildContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
}

/// **SEAM-GATE #10 — live focus pipeline through the PRODUCTION frame
/// path (`WidgetApp::draw`), NOT the test-only `Runtime::tick`.**
///
/// Drive a focus change (outgoing widget A → incoming widget B) through
/// the public `Runtime::focus_mut().focus(handle)` API, then run ONE
/// production frame via `WidgetApp::draw`. Per ARCH §5.3 L1863-1865 the
/// outgoing widget must receive `FocusLost` and the incoming widget must
/// receive `FocusGained` within that frame.
///
/// Today the focus drain+re-dispatch lives only in `Runtime::tick`, so
/// `WidgetApp::draw` does not drain the queue: neither leaf records its
/// event and BOTH assertions FAIL. The gate turns GREEN when the
/// migration lifts the drain into `WidgetApp::draw`.
#[test]
fn seam_gate_10_focus_change_redispatches_through_widgetapp_draw() {
    on_main(|| {
        let log_a: SharedLog = Rc::new(RefCell::new(FocusLog::default()));
        let log_b: SharedLog = Rc::new(RefCell::new(FocusLog::default()));

        let children: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));
        let container = TwoChildContainer {
            children: Rc::clone(&children),
        };
        let body = || WidgetApp::root(container);

        let mut app = WidgetApp::new_once(body);

        // Insert the two recording focusable children into the MAIN
        // runtime's arena and register them as the container's children
        // so they are reachable by id during re-dispatch.
        let (id_a, id_b) = {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist immediately after WidgetApp::new");
            let (id_a, _ha) = runtime.arena_mut().insert(Box::new(RecordingFocusable {
                log: Rc::clone(&log_a),
            }));
            let (id_b, _hb) = runtime.arena_mut().insert(Box::new(RecordingFocusable {
                log: Rc::clone(&log_b),
            }));
            children.borrow_mut().push(id_a);
            children.borrow_mut().push(id_b);
            (id_a, id_b)
        };

        // Warm-up frame: populate layout bounds + tab ring before the
        // focus change. (Also confirms the pre-wiring `draw` path is a
        // no-op for focus, since nothing is queued yet.)
        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── DRIVE the canonical scenario: focus A, then change focus to
        //    B. `FocusManager::focus` queues `FocusChange::Gained(A)`,
        //    then `FocusChange::Lost(A)` + `FocusChange::Gained(B)`. No
        //    drain has run, so all three events sit in the queue. ────
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id_a));
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id_b));
            // Focus state itself flips synchronously regardless of the
            // wiring gap — guards the fixture (the gap is the *event
            // re-dispatch*, not the focus bookkeeping).
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(id_b),
                "fixture sanity: focus() bookkeeping moved focus to B"
            );
        }

        // ── Run ONE PRODUCTION frame. THIS is the wire under test:
        //    `WidgetApp::draw` must drain the focus-event queue and
        //    re-dispatch each event to the affected widget. ──────────
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── Assert the CANONICAL wired behavior (ARCH §5.3 L1863-1865).
        //    RED today: `WidgetApp::draw` never drains, so both
        //    `borrow()`s read `false`. GREEN once the drain is lifted
        //    into `WidgetApp::draw`. ──────────────────────────────────
        assert!(
            log_a.borrow().lost,
            "SEAM-GATE #10 (ARCH §5.3 L1863-1865): outgoing widget A must \
             receive UiEvent::FocusLost re-dispatched within the production \
             WidgetApp::draw frame after focus moved A→B. RED today because \
             the focus drain+re-dispatch lives only in the test-only \
             Runtime::tick (runtime.rs:6431-6464); WidgetApp::draw \
             (app.rs:1195) has no drain call. GREEN once the migration \
             lifts the non-test FocusManager::drain_focus_events into \
             WidgetApp::draw."
        );
        assert!(
            log_b.borrow().gained,
            "SEAM-GATE #10 (ARCH §5.3 L1863-1865): incoming widget B must \
             receive UiEvent::FocusGained re-dispatched within the \
             production WidgetApp::draw frame after focus moved A→B. RED \
             today (same unwired-drain cause as the FocusLost assertion). \
             GREEN once WidgetApp::draw drains the focus-event queue."
        );
    });
}
