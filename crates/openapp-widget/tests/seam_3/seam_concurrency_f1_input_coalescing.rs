//! Concurrency-seam F1 (ARCH §3.10 row 58) — high-frequency input
//! coalescing.
//!
//! **Producer:** repeated `UiEvent::MouseMove` / `UiEvent::KeyDown`
//! emissions routed through [`openapp_widget::WidgetApp::on_event`]
//! at 1000Hz-shaped frequency (16 events per simulated frame at 60Hz
//! refresh).
//!
//! **Consumer:** the per-window [`openapp_widget::Runtime`]'s
//! dispatch + paint pipeline reached via [`openapp_widget::WidgetApp::on_event`]
//! and [`openapp_widget::WidgetApp::draw`]. v0.1 explicitly separates
//! event dispatch (one `on_event` per platform event) from the per-frame
//! paint pass (one `draw` per vsync) — events accumulate state via
//! signal writes, paint runs once per frame and observes the coalesced
//! result. The card spec at `docs/build/phase1.10/INDEX.md` lines 536-540
//! locks this contract.
//!
//! **Post-condition observable:** after pumping 16 events between two
//! `draw` calls, the paint pass is invoked exactly ONCE per `draw` (one
//! paint per simulated frame, NOT one paint per event). The widget's
//! per-paint counter increments by 1 per `draw`, not by 16.
//!
//! # The defect this seam guards against (P1.10.6 F1)
//!
//! A naive event-loop wiring that triggers an immediate paint after
//! every `on_event` call would turn a 1000Hz mouse-move stream into a
//! 1000Hz paint storm — visible as battery drain on idle hover and
//! frame budget overruns under load. v0.1's contract is that
//! `App::on_event` mutates per-widget signals (which queue
//! invalidations) and `App::draw` is the SOLE driver of the
//! flush→layout→paint sequence. This seam test pins that contract so a
//! future refactor that adds a paint-per-event shortcut surfaces
//! immediately.
//!
//! # v0.1 scope honesty
//!
//! v0.1 has no display-refresh-rate accessor — the test does not
//! literally read 60Hz. It models the contract abstractly: drive 16
//! events through `on_event`, observe ONE paint per `draw`. The card
//! spec's `frame_count == 60` / `events_per_frame ≈ 16` framing is the
//! Phase-3+ shape (after the runtime exposes a vsync-tied driver); the
//! Phase-1 contract test pins the underlying invariant (events do not
//! drive paint, `draw` does) which any future vsync driver must
//! preserve.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, UiEvent, WindowId};
use openapp_trace::{TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton worker harness ────────────────────────────────────────
//
// Mirrors the seam_input_* tests; the openapp-signals runtime is
// thread-affinity-bound, so every test body runs on one dedicated
// worker thread.

use openapp_test_worker::on_main;

// ── Counting widget ────────────────────────────────────────────────
//
// CountingWidget tracks two counters:
//   - `event_count`: incremented by `Widget::handle` per event
//   - `paint_count`: incremented by `Renderable::paint` per paint pass
//
// The F1 invariant: events_count and paint_count diverge — paint stays
// at 1-per-`draw`-call regardless of how many events were pumped.

struct CountingWidget {
    event_count: Rc<Cell<u32>>,
    paint_count: Rc<Cell<u32>>,
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for CountingWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.paint_count.set(self.paint_count.get() + 1);
    }
}

impl Widget for CountingWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        self.event_count.set(self.event_count.get() + 1);
        openapp_platform::EventResult::Handled
    }
}

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
// ── Per-frame trace accounting (steady-idle skip contract) ──────────
//
// Commit 94ba92be landed the STEADY-IDLE SKIP: under engaged partial
// repaint (the opt-out default this test runs under — no
// `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` override), a frame whose
// `DamageSet` is EMPTY (no arena widget paint-dirty) with an unchanged
// frame fingerprint skips the whole-canvas clear + widget walk and
// emits ONE `paint::idle_skip` trace event INSTEAD of `frame::complete`
// (ARCH §15.3 names table). Genuinely-idle frames now legitimately
// paint NOTHING — so the F1 binding can no longer demand "every draw
// paints". It now demands the STRONGER pair: a draw either paints
// (≤1 paint, never 16) OR is an EXPLICIT idle_skip — never a silent
// drop. These counters let each `draw` be classified.
//
// Counted via the same `TestSubscriber` idiom the sibling witness
// `tests/damage_idle_skip_steady_frame.rs` and the canonical
// accounting-identity ship-gates (`tests/phase1_8_outcome_trace.rs`,
// `tests/phase1_counter_e2e.rs`) use.

fn count_named(records: &[TraceRecord], name: &str) -> usize {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == name)
        .count()
}

fn idle_skip_count(records: &[TraceRecord]) -> usize {
    count_named(records, "paint::idle_skip")
}

fn frame_complete_count(records: &[TraceRecord]) -> usize {
    count_named(records, "frame::complete")
}

/// **Concurrency seam F1 (ARCH §3.10 row 58).** Pump 16 events between
/// two `draw` calls and observe that a `draw` produces AT MOST ONE
/// paint — events do NOT drive paint. The contract this pins: in v0.1
/// `App::on_event` mutates state, `App::draw` is the sole flush →
/// layout → paint driver. A regression that adds a paint-per-event
/// shortcut turns this test RED (paint_count jumps by 16, not ≤1).
///
/// # Steady-idle skip lockstep (commit 94ba92be, ARCH §15.3)
///
/// The OLD contract was "every `draw` paints exactly once". That is no
/// longer true: under the engaged-partial-repaint opt-out default (this
/// test sets NO `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` override), a
/// `draw` whose `DamageSet` is EMPTY with an unchanged frame
/// fingerprint legitimately paints NOTHING and emits ONE
/// `paint::idle_skip` event INSTEAD of `frame::complete`. So the two
/// bursts here diverge by design and the test must distinguish them:
///
///   * **Burst 1** moves the pointer ACROSS the widget
///     (`(0,0)..(60,60)`), and its FIRST move is a hover-ENTER
///     transition (`hovered_widget` `None`→CountingWidget). The runtime
///     `MouseMove` arm flips the `HOVER` pseudo-state bit and calls
///     `mark_paint_dirty` (runtime.rs:3937-3952). So burst-1's frame
///     has a NON-empty `DamageSet` and MUST paint — it is NOT idle.
///   * **Burst 2** parks the pointer at a single point `(50,50)` that
///     is STILL inside the same widget (`hovered_widget` unchanged), so
///     there is NO hover transition and `CountingWidget::handle` is a
///     pure counter that touches no signal / dirty bit. That frame is
///     GENUINELY idle: under the new contract it correctly idle-skips
///     (zero additional paint + one `paint::idle_skip`).
///
/// The binding KEEPS ITS TEETH under the new contract by asserting the
/// STRONGER invariant: every `draw` is accounted for as EXACTLY ONE
/// per-frame record (`frame::complete` XOR `paint::idle_skip`), so a
/// frame can never silently vanish; a painting `draw` adds ≤1 paint
/// (paint-per-event regression → 16, caught by the ceiling); and a
/// non-painting `draw` MUST be an explicit `paint::idle_skip`, never a
/// silent drop (a "blanket-skip everything" regression that drops the
/// `frame::complete`/`paint::idle_skip` record entirely fails the
/// accounting identity). Burst 1's painted-frame floor is also kept:
/// the dirtied frame MUST still paint (a regression that idle-skips a
/// dirty frame fails it).
#[test]
fn seam_concurrency_f1_events_do_not_drive_paint_per_event() {
    on_main(|| {
        // Record every per-frame trace event across ALL draws in this
        // body so each `draw` can be classified as paint vs idle-skip.
        // Mirrors the `TestSubscriber` idiom of the sibling witness
        // `tests/damage_idle_skip_steady_frame.rs`. Capture
        // `.records()` BEFORE the guard drops (end of `on_main`).
        let _installed = TestSubscriber::install();

        let event_count = Rc::new(Cell::new(0_u32));
        let paint_count = Rc::new(Cell::new(0_u32));

        let widget = CountingWidget {
            event_count: Rc::clone(&event_count),
            paint_count: Rc::clone(&paint_count),
            _children: RefCell::new(Vec::new()),
        };
        let body = || WidgetApp::root(widget);
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        // Frame 1 — initial draw populates bounds. A fresh insert is
        // all-dirty, so frame 1 can NEVER idle-skip (the fingerprint
        // starts `None`); it paints and emits `frame::complete`.
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            paint_count.get(),
            1,
            "PRE: one paint per draw (frame 1 warmup — fresh insert is \
             all-dirty, can never idle-skip)"
        );
        let baseline_paints = paint_count.get();

        // Pump 16 events through `on_event` WITHOUT a `draw` between
        // each — this is the simulated 1000Hz mouse-move burst.
        for i in 0..16 {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new((i as f32) * 4.0, (i as f32) * 4.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }

        // Load-bearing assertion: paint_count did NOT increment by 16.
        // It must still be at the baseline (events ≠ paint).
        assert_eq!(
            paint_count.get(),
            baseline_paints,
            "F1 BINDING: events MUST NOT drive paint per-event. Got \
             {} paints after 16 events (expected baseline {}). Regression: \
             a paint-per-event shortcut was added.",
            paint_count.get(),
            baseline_paints
        );

        // The events themselves DID reach `handle` — confirms the
        // events were actually dispatched, not silently dropped.
        assert_eq!(
            event_count.get(),
            16,
            "F1 sanity: all 16 events must reach the widget's handle"
        );

        // Frame 2 — one draw. Burst 1's first move was a hover-ENTER
        // transition (pointer entered the widget from "no hover"), so
        // the runtime flipped the HOVER pseudo-state bit and called
        // `mark_paint_dirty` (runtime.rs:3937-3952). This frame's
        // `DamageSet` is therefore NON-empty: it is NOT idle and MUST
        // paint exactly once (NOT 16 times — that would be the
        // paint-per-event regression this seam guards against).
        let records_before_frame_2 = _installed.subscriber().records();
        app.draw(WindowId::MAIN, &mut painter, viewport);
        let records_after_frame_2 = _installed.subscriber().records();
        assert_eq!(
            paint_count.get(),
            baseline_paints + 1,
            "F1 BINDING: ONE paint per dirtying `draw` regardless of \
             how many events were pumped between draws. Got {} paints \
             (expected {}). A value of 17 here = a paint-per-event \
             shortcut was added.",
            paint_count.get(),
            baseline_paints + 1
        );
        // Painted-frame FLOOR (teeth): a frame whose burst dirtied a
        // widget (hover-enter) MUST paint — it must emit ONE
        // `frame::complete` and MUST NOT idle-skip. A regression that
        // blanket-skips even dirty frames fails here (silent
        // under-painting), and the §15.3 mutual-exclusion would alias a
        // genuinely-painted frame as idle.
        let frame_2_completes = frame_complete_count(&records_after_frame_2)
            - frame_complete_count(&records_before_frame_2);
        let frame_2_skips =
            idle_skip_count(&records_after_frame_2) - idle_skip_count(&records_before_frame_2);
        assert_eq!(
            frame_2_completes, 1,
            "F1 BINDING (painted-frame floor): the hover-enter burst \
             dirtied the widget, so frame 2 MUST paint and emit exactly \
             ONE frame::complete (got {frame_2_completes})."
        );
        assert_eq!(
            frame_2_skips, 0,
            "F1 BINDING (painted-frame floor): a DIRTY frame must NOT \
             idle-skip (got {frame_2_skips} paint::idle_skip events on \
             frame 2)."
        );

        // Cross-shape extension — a GENUINELY-IDLE burst. Burst 2 parks
        // the pointer at a single point that is STILL inside the same
        // widget, so `hovered_widget` does NOT change: no hover
        // transition, no pseudo-state flip, no `mark_paint_dirty`. And
        // `CountingWidget::handle` only bumps an `Rc<Cell>` counter — it
        // writes no `Signal`, no `mark_dirty`, no pseudo-state. So burst
        // 2 dirties NOTHING that flows into the `DamageSet`. Under the
        // steady-idle skip contract (commit 94ba92be) this `draw`
        // legitimately paints NOTHING and emits ONE `paint::idle_skip`
        // instead of `frame::complete`.
        let paints_before_burst_2 = paint_count.get();
        let records_before_burst_2 = _installed.subscriber().records();
        for _ in 0..16 {
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(50.0, 50.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }
        app.draw(WindowId::MAIN, &mut painter, viewport);
        let records_after_burst_2 = _installed.subscriber().records();

        let additional_paints = paint_count.get() - paints_before_burst_2;
        let burst_2_completes = frame_complete_count(&records_after_burst_2)
            - frame_complete_count(&records_before_burst_2);
        let burst_2_skips =
            idle_skip_count(&records_after_burst_2) - idle_skip_count(&records_before_burst_2);

        // TEETH 1 — paint-per-event ceiling. The whole point of F1: a
        // 16-event burst followed by one draw produces AT MOST ONE
        // additional paint, NEVER 16. (Pre-94ba92be this was `== 1`;
        // post-skip a genuinely-idle burst is `== 0`. Either is fine —
        // 16 is the regression and is impossible under both.)
        assert!(
            additional_paints <= 1,
            "F1 BINDING: a 16-event burst + one draw produces ≤1 \
             additional paint (got {additional_paints}). A value of 16 \
             = the paint-per-event storm this seam guards against."
        );

        // TEETH 2 — NEVER a silent drop. This draw happened; it MUST be
        // accounted for as EXACTLY ONE per-frame record. Either it
        // painted (`frame::complete`, additional_paints == 1) OR it
        // idle-skipped (`paint::idle_skip`, additional_paints == 0) —
        // §15.3 mutual exclusion. A regression that drops the per-frame
        // record entirely (frame vanishes from the trace) fails this
        // accounting identity even though `paint_count` alone might look
        // innocuous.
        assert_eq!(
            burst_2_completes + burst_2_skips,
            1,
            "F1 BINDING (no silent drop): the burst-2 draw MUST emit \
             exactly ONE per-frame record (frame::complete XOR \
             paint::idle_skip), got {burst_2_completes} + \
             {burst_2_skips}. A frame went unaccounted — the per-frame \
             emission regressed."
        );

        // TEETH 3 — the painted/skipped record MATCHES the paint count
        // (the §15.3 mutual-exclusion is exact, not approximate). This
        // is the lockstep: a genuinely-idle burst MUST take the
        // idle_skip path (explicit, observable in the ring), not paint.
        if additional_paints == 1 {
            assert_eq!(
                (burst_2_completes, burst_2_skips),
                (1, 0),
                "F1: a painting burst-2 draw must record frame::complete, \
                 not paint::idle_skip."
            );
        } else {
            // additional_paints == 0: the genuinely-idle case. Burst 2
            // is a pure no-op for paint, so the skip MUST be explicit.
            assert_eq!(
                (burst_2_completes, burst_2_skips),
                (0, 1),
                "F1 (steady-idle skip lockstep): burst 2 dirtied nothing \
                 (same hover target, pure-counter handle), so its draw \
                 MUST emit exactly ONE paint::idle_skip and ZERO \
                 frame::complete — the skip is observable, never a \
                 silent drop."
            );
        }

        assert_eq!(
            event_count.get(),
            32,
            "F1 sanity: total events handled across both bursts = 32 \
             (events still reach `handle` even on an idle-skip frame — \
             dispatch is decoupled from paint)"
        );

        // GLOBAL accounting identity (mirrors the canonical ship-gates
        // `tests/phase1_8_outcome_trace.rs` / `tests/phase1_counter_e2e.rs`):
        // across the THREE draws in this body, the sum of per-frame
        // records equals the number of draws. No draw is double-counted
        // (paint AND skip) and none vanishes.
        let all = _installed.subscriber().records();
        assert_eq!(
            frame_complete_count(&all) + idle_skip_count(&all),
            3,
            "F1 accounting identity: 3 draws ⇒ exactly 3 per-frame \
             records (frame::complete + paint::idle_skip), got {} + {}.",
            frame_complete_count(&all),
            idle_skip_count(&all)
        );
    });
}
