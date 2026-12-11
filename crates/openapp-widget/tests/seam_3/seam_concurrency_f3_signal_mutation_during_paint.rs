//! Concurrency-seam F3 (ARCH §3.10 row 60) — signal mutation during
//! paint (recursion guard / re-entry contract).
//!
//! **Producer:** a widget whose `paint()` body invokes
//! [`openapp_signals::Signal::set`] (or `update`) — i.e., writes a
//! signal from inside paint. This is the canonical "re-entry" shape:
//! paint is mid-frame; the write would, in a naive non-guarded design,
//! synchronously re-fire subscribers and cascade back into another
//! flush + paint pass on the same call stack.
//!
//! **Consumer:** [`openapp_signals::SignalRuntime`]'s thread-affinity
//! contract: `assert_main_thread()` debug-mode `ThreadId`-guarded
//! single-thread check at
//! `crates/openapp-signals/src/runtime.rs:41-53`, plus the `RefCell`-
//! based `with_runtime` reentrancy shape at lines 342-354 which keeps
//! reentrant borrows safe. Signal writes do NOT synchronously re-fire
//! subscribers (per ARCH §4.3 "Frame alignment" and `docs/ARCHITECTURE.md`
//! line 1355) — they queue invalidations; `Runtime::flush_signals`
//! drains the queue once per frame at step 4.
//!
//! **Post-condition observable:**
//!
//! 1. `paint()` returns normally — no `BorrowMutError`, no recursion
//!    panic, no deadlock (the test would hang or panic if the guard
//!    failed).
//! 2. The in-paint write does NOT synchronously re-fire subscribers and
//!    cascade into ANOTHER paint within the SAME `draw` call stack — the
//!    single painted frame records the signal value EXACTLY once
//!    (`paint_count` advances by at most 1 per `draw`, not 2+).
//!
//! # Idle-skip interaction (commit 94ba92be — ARCH §15.3:6046-6047)
//!
//! Under the engaged steady-idle skip (default-on partial repaint), a
//! frame whose `DamageSet` is EMPTY with an unchanged fingerprint skips
//! the whole-canvas clear + widget walk and emits ONE `paint::idle_skip`
//! event INSTEAD of `frame::complete`. This fixture reads `state` via
//! `peek()`, so the widget NEVER subscribes to `state`: the in-paint
//! `state.set()` enqueues a write whose `propagate_signal_write_to_widget_dirty`
//! walk finds an EMPTY `widget_subscribers` list (`signal.rs:506-508` →
//! `runtime.rs:506` early-return), marking ZERO widgets paint-dirty. So
//! every frame after the first is GENUINELY idle: `compute_damage_set`
//! returns an empty set, the fingerprint is unchanged, and the runtime
//! legitimately idle-skips. This is NOT lost dirt — a no-subscriber
//! write SHOULD invalidate nothing. The first frame always paints
//! (fingerprint starts `None`; fresh inserts are all-dirty), which is
//! the load-bearing painted-frame floor below. The original pre-94ba92be
//! oracle ("every `draw` paints") only held because the whole-tree
//! fallback repainted idle frames; this is lockstepped to the idle-skip
//! contract while KEEPING the no-recursion teeth (see the test body).
//!
//! # The defect this seam guards against (P1.10.6 F3)
//!
//! The card spec at `docs/build/phase1.10/INDEX.md` lines 545-549
//! identifies the gap: v0.1's `ThreadId`-guarded recursion check at
//! `runtime.rs` keeps the single-thread invariant but there is no
//! standalone test that pins the "mutation during paint queues for
//! next frame, no synchronous cascade" contract end-to-end. A future
//! refactor that synchronously re-fires subscribers on write (the
//! eager-reactivity anti-pattern) would compile clean, hit every
//! single-emission test, and silently regress this contract.
//!
//! # Honest scope (v0.1)
//!
//! Per the card framing: F3 is principally a signal-runtime concern,
//! and the actual recursion-resistance mechanism is the queue-and-
//! flush shape of `Signal::set` (ARCH §4.3:1355 "frame alignment").
//! The `ThreadId` guard is orthogonal — it prevents cross-thread
//! misuse, not same-thread re-entry. This test exercises BOTH: it
//! drives the write from inside paint (which IS same-thread re-entry)
//! AND it asserts the write does not synchronously recurse (the
//! frame-alignment shape).

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{App, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_trace::TestSubscriber;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton worker harness ────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Widget that mutates a signal from inside paint ─────────────────
//
// Each paint pass:
//   1. Reads `state` to observe the value.
//   2. Calls `state.set(state.peek() + 1)` — the load-bearing re-entry.
//
// The contract under test: the set MUST queue (not synchronously
// re-fire subscribers and cascade back into another paint within the
// same call stack). The observation_count counter would explode under
// synchronous recursion; the test asserts it stays at exactly one per
// `draw` call.

struct SelfMutatingWidget {
    state: Signal<i32>,
    observed_values: Rc<RefCell<Vec<i32>>>,
    paint_count: Rc<Cell<u32>>,
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for SelfMutatingWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Snapshot what paint observes this frame. Use `peek()` (not
        // `get()`) so the read does NOT subscribe — we want to drive
        // the re-entry shape explicitly via `set` below, not via a
        // dependency-tracked re-run.
        let v = self.state.peek();
        self.observed_values.borrow_mut().push(v);
        self.paint_count.set(self.paint_count.get() + 1);

        // **THE LOAD-BEARING RE-ENTRY.** Write to `state` from inside
        // paint. If signals were synchronously reactive, this would
        // re-fire subscribers and cascade into another paint frame
        // before this paint body returns — visible as paint_count
        // jumping by >1 per `draw` call, or as a stack overflow, or
        // as a `BorrowMutError` from the runtime's RefCell.
        //
        // The contract: `Signal::set` writes the cell and queues an
        // invalidation; subscribers (including this widget on the
        // next layout/paint cycle) are NOT fired synchronously. The
        // re-entry returns cleanly.
        self.state.set(v + 1);
    }
}

impl Widget for SelfMutatingWidget {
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
        openapp_platform::EventResult::Ignored
    }
}

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
/// **Concurrency seam F3 (ARCH §3.10 row 60).** A widget's `paint()`
/// body writes a signal. The write MUST queue (no synchronous re-fire
/// of subscribers, no recursion into another paint within the same
/// call stack, no deadlock). A single `draw` produces AT MOST ONE paint
/// pass even though paint mutates the signal it reads.
///
/// **Idle-skip lockstep (94ba92be).** The widget reads via `peek()` and
/// never subscribes to `state`, so the in-paint write marks NO widget
/// dirty (empty `widget_subscribers`). Every frame after the first is
/// therefore GENUINELY idle and legitimately idle-skips (empty
/// `DamageSet`, unchanged fingerprint). The accounting identity
/// `widget::paint frames + paint::idle_skip == draws` plus the
/// painted-frame floor (frame 1 MUST paint) keeps this oracle sharp.
#[test]
fn seam_concurrency_f3_signal_set_inside_paint_does_not_recurse() {
    on_main(|| {
        // Install the trace ring on THIS (singleton-worker) thread so the
        // `paint::idle_skip` / `frame::complete` events the per-window
        // runtime emits land in `records`. The guard restores the prior
        // subscriber on drop at end of closure. The whole F3 closure runs
        // on the worker thread (via `on_main`), matching the
        // install-on-emitting-thread contract used by
        // `tests/phase1_counter_e2e.rs`.
        let installed = TestSubscriber::install();

        let scope = SignalScope::new();
        let (state, observed_values, paint_count, mut app) = scope.run(|| {
            let state: Signal<i32> = Signal::new(0);
            let observed_values: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let paint_count = Rc::new(Cell::new(0_u32));

            let widget = SelfMutatingWidget {
                state: state.clone(),
                observed_values: Rc::clone(&observed_values),
                paint_count: Rc::clone(&paint_count),
                _children: RefCell::new(Vec::new()),
            };
            let body = || WidgetApp::root(widget);
            let app = WidgetApp::new_once(body);
            (state, observed_values, paint_count, app)
        });

        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        // Frame 1 — first frame can NEVER idle-skip (fingerprint starts
        // `None`; fresh inserts are all-dirty), so it paints. paint reads
        // 0, then sets 1.
        //
        // **THE LOAD-BEARING NO-RECURSION TEETH.** Under the
        // queue-and-flush contract, the in-paint `set` does NOT re-fire
        // subscribers and cascade into another paint within THIS `draw`
        // call stack: `paint_count` goes from 0 to EXACTLY 1. The pre-fix
        // synchronous-reactive-cascade regression would record 2+ here
        // (or stack-overflow / `BorrowMutError`). This assertion is
        // UNAFFECTED by the idle-skip lockstep — frame 1 always paints —
        // so it remains the primary regression detector for F3.
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            paint_count.get(),
            1,
            "F3 BINDING (no-recursion teeth): ONE paint within a single \
             `draw` even when paint body writes a signal. Got {} paints \
             (expected 1). Pre-fix synchronous reactive cascade would \
             record 2+ within this one draw.",
            paint_count.get()
        );

        let snapshot_1: Vec<i32> = observed_values.borrow().clone();
        assert_eq!(
            snapshot_1,
            vec![0_i32],
            "F3 BINDING (no-recursion teeth): frame 1 paint observed \
             state=0 EXACTLY once. Got: {:?}. A synchronous re-paint \
             cascade would record additional values within this one draw.",
            snapshot_1
        );

        // State was written to 1 during paint, but the value is
        // observable via `peek()` immediately (the cell write happens
        // synchronously; only the subscriber-fire is queued).
        assert_eq!(
            state.peek(),
            1,
            "F3 BINDING: Signal::set writes the cell synchronously \
             (peek observes the new value); only the subscriber-fire \
             is queued for the next flush."
        );

        // Frames 2 and 3 — GENUINELY idle (idle-skip lockstep).
        //
        // The widget read `state` via `peek()`, so it never subscribed:
        // the frame-1 in-paint `set(1)` enqueued a write that, when
        // flushed at the top of frame 2, marked ZERO widgets dirty
        // (`propagate_signal_write_to_widget_dirty` finds an empty
        // `widget_subscribers` list). With no dirty widget,
        // `compute_damage_set` returns an EMPTY set and the fingerprint is
        // unchanged, so the runtime legitimately idle-skips: no clear, no
        // widget walk, NO new observation, NO `state` mutation. This is
        // correct — a no-subscriber write must invalidate nothing — so we
        // lockstep the oracle to it (pre-94ba92be these frames repainted
        // only via the now-removed whole-tree fallback).
        app.draw(WindowId::MAIN, &mut painter, viewport);
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Painted-frame count is FROZEN at 1: frames 2 and 3 skipped the
        // widget walk. (Still teeth: a regression that wrongly repaints an
        // idle frame would bump this past 1, and a regression that DROPS
        // the painted-frame floor — never painting at all — would leave it
        // at 0, caught by the floor assertion below.)
        let final_snapshot: Vec<i32> = observed_values.borrow().clone();
        assert_eq!(
            final_snapshot,
            vec![0_i32],
            "F3 BINDING (idle-skip lockstep): 1 painted frame across 3 \
             draws — frames 2 & 3 are genuinely idle (no `state` \
             subscriber, empty DamageSet) and idle-skip, so only the \
             frame-1 observation of 0 is recorded. Got: {:?}.",
            final_snapshot
        );
        assert_eq!(
            paint_count.get(),
            1,
            "F3 BINDING (idle-skip lockstep): paint_count frozen at 1 — \
             only frame 1 painted; frames 2 & 3 idle-skipped. Got {}.",
            paint_count.get()
        );
        assert_eq!(
            state.peek(),
            1,
            "F3 BINDING: `state` cell reflects the frame-1 in-paint set \
             (1) and is NOT further advanced — frames 2 & 3 idle-skipped \
             so their paint bodies (which would `set`) never ran."
        );

        // ── Accounting identity + painted-frame floor (canonical
        //    patterns: tests/phase1_8_outcome_trace.rs &
        //    tests/phase1_counter_e2e.rs). ──
        //
        // Per ARCH §15.3:6046-6047, a frame emits EITHER `frame::complete`
        // (it ran the paint walk) OR `paint::idle_skip` (it skipped) — the
        // two are mutually exclusive per frame. So across 3 draws:
        //   frame::complete + paint::idle_skip == 3   (every frame records)
        //   frame::complete >= 1                      (painted-frame floor)
        //   paint::idle_skip == 2                     (frames 2 & 3 skipped)
        //
        // The painted-frame floor is the load-bearing teeth that prevents
        // this lockstep from degenerating into a vacuous "nothing ever
        // paints" oracle: if a regression made frame 1 ALSO skip (the
        // window goes permanently blank), `frame::complete` drops to 0 and
        // the floor fails. If a regression broke the idle-skip and
        // repainted idle frames, `paint::idle_skip` drops below 2.
        let frame_completes = installed.subscriber().count_events_named("frame::complete");
        let idle_skips = installed
            .subscriber()
            .count_events_named("paint::idle_skip");

        assert_eq!(
            frame_completes + idle_skips,
            3,
            "F3 accounting identity: 3 draws → 3 per-frame records \
             (frame::complete + paint::idle_skip). Got {frame_completes} \
             + {idle_skips}. A frame can vanish from frame::complete only \
             by reappearing as a paint::idle_skip (ARCH §15.3 mutual \
             exclusion)."
        );
        assert!(
            frame_completes >= 1,
            "F3 painted-frame floor: at least the first (all-dirty) frame \
             MUST paint (emit frame::complete). Got {frame_completes} — a \
             permanently-blank window would be 0. This keeps the \
             idle-skip lockstep non-vacuous."
        );
        assert_eq!(
            idle_skips, 2,
            "F3 idle-skip lockstep: frames 2 & 3 are genuinely idle (no \
             `state` subscriber → no dirty widget → empty DamageSet → \
             unchanged fingerprint) and MUST idle-skip. Got {idle_skips} \
             (expected 2). Fewer means an idle frame wrongly repainted; \
             more means the painted frame-1 also skipped."
        );
    });
}
