//! Concurrency-seam F5 (ARCH §3.10 row 62) — cross-frame
//! interactivity timing.
//!
//! **Producer:** a `UiEvent::MouseDown` + `UiEvent::MouseUp` pair on a
//! Button-shaped widget whose handler writes a `Signal<i32>` — routed
//! at "frame N" through [`openapp_widget::WidgetApp::on_event`].
//!
//! **Consumer:** [`openapp_widget::WidgetApp::draw`] at frame N+1 —
//! the runtime's `flush_signals` → `layout` → `paint` chain. The
//! widget's paint body reads the same `Signal<i32>` written by the
//! click handler; the question this seam pins is: by which frame
//! number is the new value VISIBLE to the paint body?
//!
//! **Post-condition observable:** the paint body's recorded
//! observation of the signal value, indexed by frame number.
//!
//! # The contract this seam pins (v0.1 bound: 1 frame)
//!
//! Card spec at `docs/build/phase1.10/INDEX.md` lines 553-557 specifies
//! the bound: "Click button at frame N (set state); assert visible
//! effect (rendered pixel reflects new state) by frame N+1 OR N+2 with
//! a documented bound. Catches 'click takes 5 frames to repaint'
//! regressions silently introduced by cache-invalidation logic."
//!
//! **v0.1 measured bound: N+1.** ARCH §12.7 disambiguation note 1 + the
//! `runtime_observe_next_frame` integration test pin the "write-now /
//! observe-next-frame" ordering. v0.1's draw-pass shape is:
//!
//!   1. `App::on_event` invokes the widget's `handle()` body which
//!      calls `signal.set(...)` — this writes the cell synchronously
//!      AND queues an invalidation for the next flush.
//!   2. `App::draw` runs `flush_signals` (frame step 4), which fires
//!      derived recomputations + effects.
//!   3. Then layout + paint walk the tree; the paint body reads the
//!      signal via `peek()` (or `get()`) and observes the NEW value.
//!
//! So the bound for v0.1 is **N+1**: one click at "frame N", one
//! `draw` immediately after, and the paint body sees the new value.
//! There is no N+2 latency in v0.1 — the contract IS one-frame.
//!
//! # Steady-idle-skip lockstep (commit 94ba92be — ARCH §15.3)
//!
//! Under the opt-out engaged partial-repaint default, a `draw` whose
//! `DamageSet` is EMPTY (no arena widget paint-dirty) AND whose frame
//! fingerprint is unchanged SKIPS the whole-canvas clear + widget walk
//! and emits ONE `paint::idle_skip` event INSTEAD of `frame::complete`
//! (the two are mutually exclusive per frame). Genuinely-idle frames
//! legitimately paint NOTHING — the paint body does not run, so it
//! records no observation.
//!
//! This test's cross-frame contract survives that intact, because the
//! dirt that drives each painted frame flows through a LEGITIMATE
//! production channel: every left click flips the press target's
//! `pseudo::ACTIVE` bit (MouseDown sets it, MouseUp clears it) in
//! `Runtime::dispatch_event`'s T2 arm (`runtime.rs:4073`/`4085`), and
//! each flip calls `mark_paint_dirty(widget)`. So a click ALWAYS marks
//! the widget paint-dirty; the very next `draw` therefore has a
//! non-empty `DamageSet`, runs the paint walk, and the paint body
//! observes the new count at frame **N+1** — exactly the v0.1 bound.
//! (The first click ALSO flips `pseudo::FOCUS` since the widget is
//! `is_focusable`; the ACTIVE flip is the load-bearing per-click
//! channel that holds for every click.)
//!
//! What the skip retires is ONLY the OLD test's redundant steady-state
//! frame: a `draw` with NO preceding event carries no dirt, so it is a
//! genuine idle skip — it paints nothing and records no observation.
//! The old contract ("every draw repaints the unchanged tree") was an
//! artifact of the pre-skip whole-tree fallback, not a cross-frame
//! interactivity invariant. This file LOCKSTEPS that single frame to
//! the skip contract while keeping the N+1-visibility teeth sharp.
//!
//! The paint body reads `count.peek()` (a NON-subscribing read), so
//! the count write itself does NOT mark the widget dirty — the ACTIVE
//! pseudo-state flip is what reliably dirties it per click. That is
//! the production-faithful shape: the click is the dirtying event, and
//! the paint body re-reads whatever the current cell holds.
//!
//! # Mutation-resistance witness (teeth PRESERVED under the skip)
//!
//! 1. **N+1 visibility (the seam's core teeth).** A regression where a
//!    cache-invalidation gate or a stale-bounds check causes the
//!    runtime to skip the post-click paint (delaying the visible
//!    effect to frame N+2 or later) records `[0, 0]` at frame 1 and
//!    fails the frame-1 binding. Repeated across two clicks (frame 1
//!    AND frame 3) so the N→N+1 latency is pinned for EVERY click,
//!    not just the first.
//! 2. **Idle skip is an EXPLICIT skip, not a silent drop.** The
//!    no-event steady frame is asserted to emit exactly one
//!    `paint::idle_skip` and zero `frame::complete` (ARCH §15.3 mutual
//!    exclusion). A regression that turned the idle skip into a silent
//!    no-paint (dropping the event) — or that idle-skipped a CLICK
//!    frame (frame 1 / frame 3) that genuinely carries dirt — fails:
//!    the click frames assert `frame::complete == 1 && idle_skip == 0`,
//!    and the idle frame asserts the inverse. So neither a click frame
//!    nor the idle frame can flip its accounting without tripping.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton worker harness ────────────────────────────────────────

use openapp_test_worker::on_main;

// ── ClickCounter widget ─────────────────────────────────────────────
//
// MouseUp arm increments `count`. Paint body reads `count.peek()` and
// records the observation per-frame.

struct ClickCounter {
    count: Signal<i32>,
    paint_observations: Rc<RefCell<Vec<i32>>>,
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for ClickCounter {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let v = self.count.peek();
        self.paint_observations.borrow_mut().push(v);
    }
}

impl Widget for ClickCounter {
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
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        if let UiEvent::MouseUp { .. } = event {
            // Increment the count — the user-visible "state change."
            self.count.update(|c| *c += 1);
            return openapp_platform::EventResult::Handled;
        }
        openapp_platform::EventResult::Handled
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
/// **Concurrency seam F5 (ARCH §3.10 row 62).** Click at frame N;
/// assert the paint body at frame N+1 observes the incremented count.
/// v0.1 documented bound: ONE frame between event dispatch and visible
/// effect. The test pins this exact bound — neither sooner (impossible
/// per write-now/observe-next-frame discipline) nor later (a
/// regression).
#[test]
fn seam_concurrency_f5_click_visible_by_next_frame() {
    on_main(|| {
        let scope = SignalScope::new();
        let (count, paint_observations, mut app) = scope.run(|| {
            let count: Signal<i32> = Signal::new(0);
            let paint_observations: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

            let widget = ClickCounter {
                count: count.clone(),
                paint_observations: Rc::clone(&paint_observations),
                _children: RefCell::new(Vec::new()),
            };
            let body = || WidgetApp::root(widget);
            let app = WidgetApp::new_once(body);
            (count, paint_observations, app)
        });

        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        // Per-draw observation: install a fresh `TestSubscriber` around
        // a single `WidgetApp::draw`, returning that frame's
        // (`frame::complete` count, `paint::idle_skip` count). ARCH §15.3
        // mutual exclusion: a frame that ran the paint walk emits exactly
        // one `frame::complete` and zero `paint::idle_skip`; a steady-idle
        // skip frame emits the inverse. Counting both lets every frame
        // assert WHICH path it took — so a regression cannot silently flip
        // a click frame into a skip (or vice versa) without tripping.
        let draw_and_observe = |app: &mut WidgetApp, painter: &mut MockPainter| -> (usize, usize) {
            let s = openapp_trace::TestSubscriber::install();
            app.draw(WindowId::MAIN, painter, viewport);
            let recs = s.subscriber().records();
            let frame_complete = recs
                .iter()
                .filter(|r| {
                    r.kind == openapp_trace::TraceKind::Event && r.name == "frame::complete"
                })
                .count();
            let idle_skip = recs
                .iter()
                .filter(|r| {
                    r.kind == openapp_trace::TraceKind::Event && r.name == "paint::idle_skip"
                })
                .count();
            (frame_complete, idle_skip)
        };

        // Frame 0 — warmup paint. Populates bounds + records the
        // initial observation (count=0). This is the BASELINE frame
        // BEFORE any click. First frame can never idle-skip (the
        // fingerprint starts `None`; fresh inserts are all paint-dirty),
        // so it always runs the paint walk.
        let (fc0, skip0) = draw_and_observe(&mut app, &mut painter);
        assert_eq!(
            (fc0, skip0),
            (1, 0),
            "F5 PRE: frame 0 is the fresh-insert all-dirty warmup paint — \
             it MUST run the paint walk (one frame::complete, zero \
             idle_skip). Got (frame_complete, idle_skip) = {:?}.",
            (fc0, skip0)
        );
        let frame_0 = paint_observations.borrow().clone();
        assert_eq!(
            frame_0,
            vec![0_i32],
            "F5 PRE: frame 0 warmup paint observes count=0. Got: {:?}.",
            frame_0
        );

        // Click at "frame N" (here: between draws 0 and 1).
        // Dispatch MouseDown + MouseUp. The MouseUp arm calls
        // `count.update(|c| *c += 1)`; the MouseDown/MouseUp pair ALSO
        // flips the widget's `pseudo::ACTIVE` bit (set then clear), and
        // each flip calls `mark_paint_dirty` — the legitimate production
        // channel that marks the widget paint-dirty so the next draw
        // genuinely carries dirt (see the module docstring).
        let click_pos = Point::new(50.0, 50.0);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // **LOAD-BEARING ASSERTION: between event dispatch and the
        // next draw, the cell IS already updated (write-now), but the
        // paint observation list has NOT yet recorded the new value
        // (observe-next-frame).**
        assert_eq!(
            count.peek(),
            1,
            "F5 mid-frame: Signal::set writes the cell synchronously \
             so `peek()` reads the new value immediately. Got {}.",
            count.peek()
        );
        let mid_frame_obs = paint_observations.borrow().clone();
        assert_eq!(
            mid_frame_obs,
            vec![0_i32],
            "F5 mid-frame: the paint observation list still contains \
             only the frame-0 snapshot (count=0). No spontaneous re-paint \
             between on_event and the next explicit draw. Got: {:?}.",
            mid_frame_obs
        );

        // Frame N+1 — first paint AFTER the click. The click flipped
        // `pseudo::ACTIVE` (+ `pseudo::FOCUS` on this first click), so
        // the widget is paint-dirty: this frame MUST run the paint walk
        // (NOT idle-skip), and the paint body observes the new count
        // value (1). This is the seam's CORE teeth — visible effect at
        // N+1.
        let (fc1, skip1) = draw_and_observe(&mut app, &mut painter);
        assert_eq!(
            (fc1, skip1),
            (1, 0),
            "F5 BINDING: the post-click frame carries dirt (the click's \
             pseudo::ACTIVE flip marked the widget paint-dirty), so it \
             MUST run the paint walk — one frame::complete, zero \
             idle_skip. A regression that idle-skipped a dirty click \
             frame records the inverse. Got (frame_complete, idle_skip) \
             = {:?}.",
            (fc1, skip1)
        );
        let frame_1 = paint_observations.borrow().clone();
        assert_eq!(
            frame_1,
            vec![0_i32, 1_i32],
            "F5 BINDING: v0.1 documented bound is N+1 (one frame between \
             event dispatch and visible effect). The paint at frame 1 \
             observes count=1 (the incremented value). Got full \
             observation sequence: {:?}. Regression target: a cache-\
             invalidation gate that skips this paint would record \
             [0, 0] (count stuck at old value through frame 1).",
            frame_1
        );

        // Frame N+2 — second draw AFTER the click, with NO intervening
        // event. The arena is clean (frame 1's paint cleared every dirty
        // bit at end-of-frame; nothing re-dirtied it) and the frame
        // fingerprint is unchanged, so this is a GENUINE steady-idle
        // skip: the runtime emits ONE `paint::idle_skip` in place of
        // `frame::complete` and runs NO paint walk — so the paint body
        // does not execute and the observation list is UNCHANGED at
        // `[0, 1]`.
        //
        // LOCKSTEP. Under the steady-idle skip (ARCH §15.3,
        // commit 94ba92be) a genuinely-idle frame legitimately paints
        // nothing. The OLD expectation was an artifact of the pre-skip
        // whole-tree fallback, NOT a cross-frame interactivity invariant.
        //
        // TEETH PRESERVED: this is an EXPLICIT skip, not a silent drop —
        // we assert exactly (0 frame::complete, 1 idle_skip) AND that the
        // observation list did not grow. A regression that (a) silently
        // dropped the frame (no event at all), (b) spuriously re-painted
        // the idle frame (recording a third observation), or (c) double-
        // fired the count would all trip here.
        let (fc2, skip2) = draw_and_observe(&mut app, &mut painter);
        assert_eq!(
            (fc2, skip2),
            (0, 1),
            "F5 BINDING (idle-skip lockstep): the no-event steady frame \
             is a GENUINE steady-idle skip — zero frame::complete, exactly \
             one paint::idle_skip (ARCH §15.3 mutual exclusion). Got \
             (frame_complete, idle_skip) = {:?}. A regression that paints \
             the idle frame anyway records (1, 0); one that drops the \
             frame silently records (0, 0).",
            (fc2, skip2)
        );
        let frame_2 = paint_observations.borrow().clone();
        assert_eq!(
            frame_2,
            vec![0_i32, 1_i32],
            "F5 BINDING (idle-skip lockstep): the steady-idle skip runs NO \
             paint walk, so the paint body does not execute and the \
             observation list stays at the frame-1 sequence [0, 1] (no \
             spontaneous re-observation, no double-fire). Got: {:?}.",
            frame_2
        );

        // Second click — exercise the N→N+1 bound across MULTIPLE clicks
        // to verify the latency holds for EVERY event, not just the
        // first. This click re-flips `pseudo::ACTIVE` (set on MouseDown,
        // clear on MouseUp), re-dirtying the widget; the count cell is
        // now 2 and frame N+1 observes it.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            count.peek(),
            2,
            "F5 mid-frame after second click: count cell = 2."
        );
        // Frame N+1 for the second click: again the click's pseudo::ACTIVE
        // flip dirtied the widget, so the frame MUST run the paint walk
        // (NOT idle-skip) and observe count=2 at the very next draw. Pins
        // that the N→N+1 latency holds AFTER an intervening idle skip —
        // the skip's fingerprint re-arm does not delay the next real
        // repaint.
        let (fc3, skip3) = draw_and_observe(&mut app, &mut painter);
        assert_eq!(
            (fc3, skip3),
            (1, 0),
            "F5 BINDING: the second click's frame carries dirt (pseudo::\
             ACTIVE re-flip), so it MUST run the paint walk — one \
             frame::complete, zero idle_skip — EVEN though the immediately \
             preceding frame was an idle skip. Got (frame_complete, \
             idle_skip) = {:?}.",
            (fc3, skip3)
        );
        let frame_3 = paint_observations.borrow().clone();
        assert_eq!(
            frame_3,
            vec![0_i32, 1_i32, 2_i32],
            "F5 BINDING: second click's visible effect lands at the \
             very next draw (N+1, NOT N+2). The observation sequence is \
             [0, 1, 2] — note the idle-skipped frame 2 contributed NO \
             observation, so the third recorded value is 2 (the second \
             click's count), not a repeat of 1. Got: {:?}.",
            frame_3
        );
    });
}
