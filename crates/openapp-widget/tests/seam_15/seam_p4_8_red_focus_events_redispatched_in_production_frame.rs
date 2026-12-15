//! INTENTIONAL RED — Phase 4.8 AP#15 event-dispatch diagnostic (lands on
//! the branch RED by design; un-`#[ignore]`'d).
//!
//! EXPECTED TO FAIL until **Phase 4.8 card P4.8.4** (lift the focus-event
//! drain + re-dispatch loop into the production `WidgetApp::draw` frame,
//! running it AFTER layout via the production `FocusManager::drain_focus_events`)
//! lands. It pins the §5.3/INV9-INV10 *focus-event ordering* gap: a
//! `UiEvent::FocusLost` that `Runtime::layout` itself enqueues (when
//! `rebuild_tab_ring` discovers the focused widget has left the active
//! focus ring) is NOT re-dispatched within the same production frame,
//! because the only focus drain on the frame path runs BEFORE layout.
//!
//! DO NOT "fix" this by deleting it, `#[ignore]`-ing it, or relaxing the
//! ship-gate assertion — it is a TRACKED intentional RED witnessing
//! `docs/architectural_debt.md` Entry 5 (Status: Active/confirmed/high).
//! It flips GREEN ONLY when the production wiring genuinely lands.
//! Registry: `docs/build/phase4.8/INDEX.md` § RED-test registry (P4.8.4).
//!
//! # The gap (event-dispatch correctness — Entry 5, the ORDERING residual)
//!
//! ARCHITECTURE.md §5.3 (`docs/ARCHITECTURE.md` L1863-1865) mandates the
//! live focus pipeline (INV9/INV10):
//!
//! ```text
//! "the tab ring is rebuilt after each frame's tree traversal ... When
//!  focus changes, the outgoing widget receives UiEvent::FocusLost and the
//!  incoming widget receives UiEvent::FocusGained."
//! ```
//!
//! A *simple* A→B focus change already re-dispatches on the production
//! frame path today (P4.2.0c routed `WidgetApp::draw` → `Runtime::tick`,
//! whose focus drain at `crates/openapp-widget/src/runtime.rs:6404-6428`
//! fires; the pre-existing `seam_gate_10_live_focus_pipeline_draw.rs` is
//! GREEN). The residual gap Entry 5's migration note flags is the
//! **ordering** one:
//!
//! > "Because rebuild_tab_ring runs inside Runtime::layout and can enqueue
//! >  FocusLost, the drain must run AFTER layout (or run a second drain
//! >  post-layout) so removal-induced FocusLost is caught."
//!
//! On this worktree HEAD the per-frame steps inside `Runtime::tick` run in
//! this order:
//!
//! ```text
//!   Step 1  — dispatch platform events            runtime.rs:6401-6403
//!   (drain) — drain queued focus events            runtime.rs:6404-6428   <-- the ONLY drain
//!   Step 4  — flush_signals                        runtime.rs:6430
//!   Step 5  — overlay tick                         runtime.rs:6456
//!   Step 6  — layout pass  → Runtime::layout       runtime.rs:6479
//!               └─ rebuild_tab_ring               runtime.rs:5130 → focus.rs:498
//!                    └─ pushes FocusChange::Lost(prev) when the focused
//!                       widget left the ring        focus.rs:515-519
//! ```
//!
//! The drain (`runtime.rs:6404`, via the __test-support shim
//! `FocusManager::drain_focus_events_for_test_support`, `focus.rs:608`)
//! runs at the TOP of the frame; the layout pass that enqueues the
//! removal-/scope-induced `FocusLost` runs LATER (`runtime.rs:6479`). So
//! the `FocusLost` that THIS frame's layout produced sits in the queue
//! until the NEXT frame's drain — the outgoing widget never sees its
//! `FocusLost` handler run within the frame that removed it from the ring.
//! (The pre-existing `seam_d9_l6_focus_cleanup_on_widget_removal.rs` banner
//! confirms the mechanism: "stale focus survives at most one tick before
//! the structural cleanup runs.")
//!
//! This is a *partial-job* frame path: it drains the events queued BEFORE
//! the frame, but skips the spec-mandated re-dispatch of the events the
//! frame's own layout produced. Both halves of the seam exist —
//!
//! * the SINK (`Widget::handle` receiving `FocusLost`) — observed by
//!   a recording fixture widget; and
//! * the production-callable, non-test drain
//!   `FocusManager::drain_focus_events` (`focus.rs:564`, `pub(crate)`,
//!   currently ZERO production callers — only the `*_for_test_support`
//!   shim at `focus.rs:608` is called, from `Runtime::tick`).
//!
//! ONLY the wiring is missing: a focus drain that runs AFTER the layout
//! pass on the production `WidgetApp::draw` frame.
//!
//! (NOTE: `architectural_debt.md` Entry 5 cites the drain loop at
//! `runtime.rs:6431-6464` and its shim call at `runtime.rs:6432`; those
//! citations have drifted — the live lines on this worktree HEAD are the
//! loop `runtime.rs:6404-6428` and the shim call `runtime.rs:6405`
//! (`tick` itself is `runtime.rs:6351`, not `:6386`). The shim is
//! `focus.rs:608` and the production drain is `focus.rs:564`. Gap and
//! behavior are identical; this witness re-pins them. Entry 5's headline
//! "production App::draw never drains" is itself STALE — P4.2.0c closed the
//! never-drains half; this witness pins the surviving ORDERING half.)
//!
//! # Why this COMPILES today and FAILS today, GREENs only on the real fix
//!
//! Every symbol used here exists on the public surface now: `WidgetApp::new`,
//! `WidgetApp::draw` (via the `openapp_platform::App` trait), `runtime_mut`,
//! `arena_mut().insert(..)`, `set_root`, `focus_mut().focus(WidgetHandle::from_id(..))`,
//! `focus_mut().push_scope(..)`, `focus().focused()`. The witness drives the
//! GENUINE PRODUCTION FRAME path (`WidgetApp::draw`, NOT `Runtime::tick`
//! directly and NOT the `*_for_test_support` shim) with a real widget tree:
//! a non-focusable root container holding (a) a focusable `RecordingFocusable`
//! leaf `A` and (b) a focusable `ScopeRoot` container `B`. Focus is seeded on
//! `A`, then a focus scope is pushed rooted at `B` (the production
//! `FocusManager::push_scope` API the modal-dialog path uses,
//! `focus.rs:260`). `push_scope` itself enqueues nothing; the `FocusLost(A)`
//! is produced ONLY when this frame's `rebuild_tab_ring` (inside the layout
//! pass) finds `A` outside the now-restricted ring (`focus.rs:508` filters
//! to `B`'s subtree; `focus.rs:515-519` drops `A`'s focus + queues
//! `FocusLost`). `A` STAYS in the arena (it is still the root's child), so
//! `dispatch::invoke_handle`'s `arena.get(id)` (`dispatch.rs:241`) can still
//! reach it — the re-dispatch is reachable, only mis-ORDERED.
//!
//! The GENUINE observable asserted is `A`'s `FocusLost` handler invocation —
//! an `Rc<Cell<bool>>` spy flipped to `true` inside `A`'s
//! `Widget::handle` on `UiEvent::FocusLost`. Today the drain ran at the
//! top of THIS frame (queue empty), then layout enqueued `FocusLost(A)` with
//! no later drain, so the spy stays `false` within this frame → the ship-gate
//! assertion FAILS (a runtime assertion failure, never a build error). When
//! P4.8.4 adds a post-layout drain on `WidgetApp::draw` (calling the
//! production `FocusManager::drain_focus_events`), the `FocusLost(A)` this
//! frame's layout produced is re-dispatched within the same frame → the spy
//! flips `true` → GREEN.
//!
//! **Band-aid-immune:** the assertion observes the real downstream
//! `Widget::handle` invocation via a spy, NEVER a return value, a
//! `NextWake`, or the `focused()` bookkeeping (the focus state flips
//! synchronously inside `rebuild_tab_ring` regardless of the wiring — that is
//! the fixture-sanity guard, not the gate). A trace flag or a return-value
//! tweak cannot flip the spy; only genuinely re-dispatching the
//! layout-produced `FocusLost` through `A`'s `handle()` within the same frame
//! does.
//!
//! # AP#18 revert-replay arm
//!
//! Revert-replay: with a post-layout focus drain wired into `WidgetApp::draw`
//! (calling `FocusManager::drain_focus_events`) → the `FocusLost(A)` that this
//! frame's `rebuild_tab_ring` enqueued is re-dispatched within the frame and
//! the spy flips `true` (GREEN); revert it (drain only at the top of `tick`,
//! before layout) → the layout-produced `FocusLost(A)` is left in the queue
//! and the spy stays `false` within the frame (RED). Mechanism proven: the
//! in-frame `FocusLost` is delivered by the real post-layout drain on the
//! production frame path, not by a proxy.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p48-cache
//! cargo test --release -p openapp-widget \
//!   --test seam_p4_8_red_focus_events_redispatched_in_production_frame
//! ```

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{App, EventResult, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetHandle};

// ───────────────────────────────────────────────────────────────────
// Singleton-worker harness — `openapp_signals` is thread-affinity-bound
// (constructing a `Runtime` calls `assert_main_thread`), so every test
// body routes through one dedicated worker thread to keep `cargo test`'s
// parallelism from tripping the assertion. Copied verbatim from
// `tests/seam_gate_10_live_focus_pipeline_draw.rs`, the established
// pattern for driving `WidgetApp::draw` off the signal-runtime's affine
// main thread.
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── MockPainter — `WidgetApp::draw` needs a Painter to run the frame's
//    flush/layout/paint steps. Copied verbatim from
//    `tests/seam_gate_10_live_focus_pipeline_draw.rs`. ────────────────

use openapp_paint::test_support::mock::MockPainter;
// ── Recording focusable leaf `A` ────────────────────────────────────
//
// Records, into a shared `Rc<RefCell<FocusLog>>`, whether its
// `Widget::handle` was invoked with `FocusLost`. This is the exact
// downstream sink the canonical §5.3 pipeline must reach when `A` leaves
// the focus ring during the frame.

#[derive(Default)]
struct FocusLog {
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
        if matches!(event, UiEvent::FocusLost) {
            self.log.borrow_mut().lost = true;
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

// ── `ScopeRoot` `B` — a focusable container that becomes the pushed
//    focus scope's root. Its subtree stays in the ring after the scope
//    push, so `A` (its sibling under the top-level container) is the one
//    filtered out → `FocusLost(A)`. ─────────────────────────────────

struct ScopeRoot;

impl Renderable for ScopeRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ScopeRoot {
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
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

/// Non-focusable top-level container holding `A` and `B` so both live in
/// the runtime's arena and are reachable by id for the focus re-dispatch.
struct TopContainer {
    children: Rc<RefCell<Vec<WidgetId>>>,
}

impl Renderable for TopContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TopContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
}

/// **Phase 4.8 P4.8.4 — live focus pipeline ORDERING gap through the
/// PRODUCTION frame path (`WidgetApp::draw`), NOT the test-only
/// `Runtime::tick` / `*_for_test_support` shim.**
///
/// Drive a focus change that is produced BY the frame's own layout pass
/// (push a focus scope that filters the focused widget `A` out of the
/// ring) and run ONE production frame via `WidgetApp::draw`. Per ARCH
/// §5.3 L1863-1865, `A` must receive `UiEvent::FocusLost` within that
/// frame.
///
/// RED today: the only focus drain on the frame path runs BEFORE layout
/// (`runtime.rs:6404-6428`), and `rebuild_tab_ring` enqueues the
/// `FocusLost(A)` only later inside the layout pass (`runtime.rs:6479` →
/// `focus.rs:515-519`); with no post-layout drain, the event is left in
/// the queue and `A`'s `FocusLost` handler never runs this frame. GREEN
/// once P4.8.4 adds a post-layout drain on `WidgetApp::draw` calling the
/// production `FocusManager::drain_focus_events`.
#[test]
fn seam_p4_8_layout_induced_focuslost_redispatches_in_production_draw_frame() {
    on_main(|| {
        let log_a: SharedLog = Rc::new(RefCell::new(FocusLog::default()));

        let children: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));
        let container = TopContainer {
            children: Rc::clone(&children),
        };
        let body = || WidgetApp::root(container);

        let mut app = WidgetApp::new_once(body);

        // Insert the focusable leaf `A` and the focusable `ScopeRoot` `B`
        // into the MAIN runtime's arena and register both as the top
        // container's children so they are reachable by id during
        // re-dispatch.
        let (id_a, id_b) = {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist immediately after WidgetApp::new");
            let (id_a, _ha) = runtime.arena_mut().insert(Box::new(RecordingFocusable {
                log: Rc::clone(&log_a),
            }));
            let (id_b, _hb) = runtime.arena_mut().insert(Box::new(ScopeRoot));
            children.borrow_mut().push(id_a);
            children.borrow_mut().push(id_b);
            (id_a, id_b)
        };

        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();

        // Warm-up frame: populate layout bounds + tab ring (which now
        // includes both A and B). No scope is active yet, so nothing is
        // queued.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── DRIVE the canonical scenario: focus A, then push a focus
        //    scope rooted at B. `push_scope` itself enqueues NOTHING — it
        //    only restricts which subtree the NEXT `rebuild_tab_ring`
        //    walks. So after this block the focus queue is still empty;
        //    the FocusLost(A) is produced only inside the upcoming frame's
        //    layout pass. ──────────────────────────────────────────────
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id_a));
            let _scope_id = runtime.focus_mut().push_scope(id_b);
            // Fixture sanity: focus bookkeeping still points at A right
            // after the scope push (the ring is rebuilt only on the next
            // layout pass — `push_scope` does not itself drop focus).
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(id_a),
                "fixture sanity: A holds focus immediately after push_scope (before the next layout rebuild)"
            );
        }

        // ── Run ONE PRODUCTION frame. THIS is the wire under test: the
        //    frame's layout pass (`rebuild_tab_ring`) enqueues
        //    `FocusLost(A)` because A is now outside the B-scoped ring,
        //    and `WidgetApp::draw` must re-dispatch that event to A WITHIN
        //    the same frame. ──────────────────────────────────────────
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── Fixture sanity (NOT the gate): the layout pass DID drop A's
        //    focus bookkeeping (proves the scenario produced a real
        //    FocusLost(A) inside this frame's layout). This flips
        //    synchronously regardless of the re-dispatch wiring. ───────
        {
            let runtime = app
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                None,
                "fixture sanity: this frame's rebuild_tab_ring dropped A's focus \
                 (scope filtered A out) — so a FocusLost(A) was genuinely produced \
                 inside this frame's layout pass"
            );
        }

        // ── Assert the CANONICAL wired behavior (ARCH §5.3 L1863-1865).
        //    RED today: the only focus drain on the frame path runs BEFORE
        //    layout (runtime.rs:6404-6428), so the FocusLost(A) that THIS
        //    frame's layout enqueued (runtime.rs:6479 → focus.rs:515-519)
        //    is left in the queue with no later drain — A's FocusLost
        //    handler never runs this frame and the spy stays `false`.
        //    GREEN once P4.8.4 adds a post-layout drain on WidgetApp::draw
        //    calling the production FocusManager::drain_focus_events. ────
        assert!(
            log_a.borrow().lost,
            "P4.8.4 (ARCH §5.3 L1863-1865, Entry 5): the outgoing widget A must \
             receive UiEvent::FocusLost re-dispatched WITHIN the production \
             WidgetApp::draw frame whose layout pass produced the FocusLost \
             (A left the focus ring when a scope was pushed). RED today because \
             the only focus drain on the frame path runs at the TOP of \
             Runtime::tick (runtime.rs:6404-6428) — BEFORE the layout pass \
             (runtime.rs:6479) that enqueues this FocusLost via rebuild_tab_ring \
             (focus.rs:515-519); with no post-layout drain the event waits a \
             whole frame. GREEN once P4.8.4 lifts a post-layout drain into \
             WidgetApp::draw, calling the production \
             FocusManager::drain_focus_events (focus.rs:564), NOT the \
             *_for_test_support shim (focus.rs:608)."
        );
    });
}
