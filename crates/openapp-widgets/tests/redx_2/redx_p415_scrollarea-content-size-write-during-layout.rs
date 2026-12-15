//! INTENTIONAL RED — Phase 4.15 (taffy migration): the ScrollArea
//! executes a `Signal::set` on `controller.content_size` INSIDE
//! `Runtime::layout`, so every relayout of the scroll subtree — including a
//! relayout where NOTHING changed — schedules a spurious next-frame repaint
//! of the ScrollArea through the framework's own dirty-signals pipeline.
//!
//! EXPECTED TO FAIL until Phase 4.15 P4.15.13 (driver swap), which activates
//! the P4.15.10 change-guarded post-solve `content_size` commit hook
//! (ScrollArea separate-root + content_size re-home).
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! THE GAP (why this is RED):
//!
//!   1. `scroll.rs:987` — `ScrollArea::__lay_out_children` (the production
//!      arena-path child placement, invoked by the runtime layout walk's
//!      `layout_subtree_children`) calls
//!      `self.controller.set_content_size_for_test(child_size)`. This is a signal
//!      write INSIDE frame step 6, violating the step-6 contract spelled at
//!      `runtime.rs:5405-5409`: "widgets cannot mutate their own state
//!      during layout (... signal writes during layout are forbidden)".
//!      (The PRE-registration inline write at `scroll.rs:477-489` is out of
//!      scope: post-registration `child_id` is `Some`, so that branch never
//!      runs under the runtime walk — the `seam_p3_7_10_*` direct-paint
//!      tests pin it separately.)
//!   2. `scroll.rs:508` — `ScrollArea::paint` reads
//!      `self.controller.content_size().get()` under `paint_subtree`'s
//!      per-widget tracking guard (`runtime.rs:8201` pushes
//!      `(scroll_id, FieldTag::PaintOnly)`), registering a persistent
//!      `(scroll_id, content_size, PaintOnly)` auto-tracking edge on the
//!      first painted frame.
//!   3. `signal.rs:272-295` — `Signal::set` (via `set_write`) NEVER
//!      equate-skips: it unconditionally writes the cell and calls
//!      `propagate_signal_write_to_widget_dirty`, which appends
//!      `(scroll_id, PaintOnly)` to the thread-local pending-widget-dirty
//!      queue for every subscriber edge — even when the written value is
//!      BIT-IDENTICAL to the stored one.
//!   4. `runtime.rs:7728-7783` — the C61 cache gate skips only the widget's
//!      OWN `Renderable::layout` body; `layout_subtree_children` (and with
//!      it `__lay_out_children` + the write at :987) recurses
//!      unconditionally. So EVERY `Runtime::layout` pass over the scroll
//!      subtree re-fires the set.
//!   5. `runtime.rs:2143-2154` — the next frame's
//!      `apply_pending_signal_dirty` PaintOnly arm applies the queued entry
//!      via `mark_paint()`: the ScrollArea's `paint_dirty` bit flips TRUE
//!      with ZERO observable state change → a spurious repaint (and damage
//!      rect) every frame any relayout touches the scroll subtree. This is
//!      a per-frame repaint-storm feeder of exactly the class the no-op
//!      flood determination documented.
//!
//! WHAT THIS ASSERTS (the genuine downstream observable, on the REAL
//! production dirty pipeline — never a return-value/trace proxy). All seams
//! are established public test surfaces:
//! `SignalRuntime::peek_pending_widget_dirty` (precedent:
//! `seam_d5_l3_container_signal_flip_cascade.rs:117`),
//! `WidgetArena::dirty_bits_for` (`arena.rs:1370`),
//! `WidgetArena::mark_layout_dirty_for_test` (`arena.rs:1425`),
//! `Runtime::paint` end-of-frame `clear_all_dirty_bits` (`runtime.rs:6306`).
//!
//!   FRAME 1 (edge establishment): register `scroll_area(column-of-N-texts)`
//!   in a real `Runtime` arena, run the production `Runtime::layout` +
//!   `Runtime::paint` walks. The paint read at scroll.rs:508 establishes the
//!   `(scroll_id, PaintOnly)` subscription edge; end-of-paint clears all
//!   dirty bits (the production end-of-frame). Premise P1 pins the edge via
//!   `SignalRuntime::signal_widget_subscriber_count(&content_size) >= 1`.
//!
//!   FRAME 2 (write-executes + notify-on-change KEEP — green at HEAD and
//!   post-fix): overwrite `content_size` with a sentinel, force-dirty the
//!   ScrollArea, relayout at the SAME viewport. Premise P2a: the production
//!   layout write restored the solved extent (proves the write path
//!   executed — the anti-vacuity guard demanded by the phase ruling that
//!   witnesses must not go vacuous under a future nothing-dirty skip gate).
//!   Premise P2b: the CHANGED-value write enqueued `(scroll_id, PaintOnly)`
//!   — the scrollbar-reactivity keep (legitimate content changes MUST still
//!   notify; the behavioral contract probe_p413_layout_scrollarea_register
//!   anchors with its finite/positive content_size assertion).
//!
//!   FRAME 3 (the RED leg — no-change relayout): force-dirty the ScrollArea
//!   (the production trigger proxy: any layout-dirty in the subtree; also
//!   the anti-vacuity guard against a nothing-dirty skip gate), relayout at
//!   the SAME viewport with the SAME content.
//!     ASSERT A1: `SignalRuntime::peek_pending_widget_dirty()` contains NO
//!     entry for the ScrollArea id. RED TODAY: scroll.rs:987 re-set the
//!     unchanged extent, set_write never equate-skips, the queue holds
//!     `(scroll_id, PaintOnly)`.
//!     Then run the production end-of-frame (`Runtime::paint` clears all
//!     dirty bits) and the next frame's step-4 drain
//!     (`Runtime::drain_pending_signal_dirty`).
//!     ASSERT A2: `dirty_bits_for(scroll_id).paint_dirty() == false`. RED
//!     TODAY (if A1 were bypassed): the drained entry flips `paint_dirty`
//!     TRUE — the literal spurious next-frame repaint with zero state
//!     change.
//!
//! BAND-AID-IMMUNE:
//!   - Removing the paint-side `content_size.get()` (killing the edge so no
//!     enqueue happens) trips premise P1 AND premise P2b loudly — and would
//!     break scrollbar reactivity wholesale.
//!   - Removing the layout-side write unconditionally (never committing the
//!     solved extent to the controller) trips premise P2a loudly — the
//!     sentinel is never overwritten — and would freeze the scroll range.
//!   - An UNGUARDED post-solve commit hook (re-homing the write out of
//!     step 6 but still setting unconditionally) keeps A1/A2 RED, because
//!     `Signal::set` never equate-skips — the equality guard is
//!     load-bearing, not polish. The witness greens ONLY when a no-change
//!     solve produces NO notification while a changed solve still does.
//!   - A nothing-dirty layout skip gate cannot green A1 vacuously: the
//!     force-dirty + P2a sentinel-overwrite premise prove the solve and its
//!     commit path genuinely ran on this tree shape.
//!
//! AP#18 REVERT-REPLAY: revert the P4.15.10 change-guarded commit hook (or
//! the P4.15.13 driver swap that activates it) and this witness flips back
//! RED at ASSERT A1 with `(scroll_id, PaintOnly)` in the pending queue. It
//! greens only when the production pipeline stops notifying on no-change
//! relayouts while still notifying on genuine extent changes (premises
//! P2a/P2b stay green) — the exact P4.15.10 deliverable.
//!
//! DO NOT `#[ignore]` this test. DO NOT delete it. It is committed
//! un-ignored per AP#15 and stays RED until Phase 4.15 P4.15.13 lands
//! (AP#18).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, SignalRuntime, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::Styled;
use openapp_widgets::{column, scroll_area, text, ScrollController}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Number of single-line Text items stacked inside the scrolled Column —
/// enough that the content extent comfortably exceeds the tight viewport
/// (genuinely scrollable), mirroring `probe_p413_layout_scrollarea_register`.
const N_ITEMS: usize = 8;

/// Pinned font size so the shaped intrinsic height is deterministic per
/// host (same convention as the sibling P4.13 scroll probes).
const FONT_SIZE: f32 = 14.0;

/// Tight viewport: width generous (each line stays single-line), height far
/// below the N-item content height. Held CONSTANT across all three frames —
/// the no-change premise of the RED leg.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 80.0,
};

/// Determinism slack for the same-process, same-tree extent recompute in
/// premise P2a. Sub-pixel only; a genuine extent change is >= one text line.
const EXTENT_EPS: f32 = 0.5;

/// Sentinel written into `content_size` before frame 2 — far from any real
/// extent (the precondition asserts the solved height exceeds the 80px
/// viewport), so "the layout write executed" is unambiguous.
const SENTINEL: Size = Size {
    width: 1.0,
    height: 1.0,
};

/// INTENTIONAL RED — a relayout of an unchanged ScrollArea must NOT enqueue
/// a `(scroll_id, PaintOnly)` dirty entry nor flip the ScrollArea's
/// `paint_dirty` bit on the next frame's drain. See the module banner for
/// the gap (scroll.rs:987 write inside step 6, runtime.rs:5405-5409
/// contract, scroll.rs:508 PaintOnly edge, signal.rs:272-295 never
/// equate-skips) and the AP#18 revert-replay note. DO NOT `#[ignore]`;
/// DO NOT delete. Greens at Phase 4.15 P4.15.13 (P4.15.10 hook active).
#[test]
fn no_change_relayout_must_not_schedule_spurious_scrollarea_repaint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build: scroll_area(column of N single-line Texts), external
            //    controller clone for reading/seeding content_size
            //    (ScrollController is Clone; content_size is a shared
            //    Signal handle — scroll.rs:83-100). ─────────────────────────
            let controller = ScrollController::new();
            let observer = controller.clone();

            let mut inner = column().gap(4.0);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0414_00E5).unwrap()));
            for i in 0..N_ITEMS {
                inner = runtime.scope_run(|| {
                    inner.child(
                        text(format!("Scroll body line {i:02} — lorem ipsum")).font_size(FONT_SIZE),
                    )
                });
            }
            let area = runtime.scope_run(|| scroll_area(inner).with_controller(controller));

            let (scroll_id, _handle) = runtime.insert_dyn_scoped(Box::new(area));
            runtime.set_root(scroll_id);

            // ══ FRAME 1 — production layout + paint; establishes the
            //    (scroll_id, PaintOnly) subscription edge via the paint
            //    read at scroll.rs:508 under paint_subtree's tracking
            //    guard (runtime.rs:8201); end-of-paint clears all dirty
            //    bits (runtime.rs:6306). ═══════════════════════════════════
            runtime.layout(VIEWPORT);
            let content_id = match runtime
                .arena()
                .get(scroll_id)
                .unwrap()
                .taffy_style_contribution()
            {
                Some(openapp_widget::TaffyStyleContribution::ScrollViewport {
                    content_id: Some(id),
                    ..
                }) => id,
                _ => panic!("fixture must declare its actual content owner"),
            };

            let h0 = observer.content_size_signal().get();
            assert!(
                h0.height.is_finite() && h0.height > VIEWPORT.height && h0.width > 0.0,
                "setup precondition (owned GREEN by \
                 probe_p413_layout_scrollarea_register): the production layout \
                 walk must store a finite content extent exceeding the tight \
                 viewport so the area is genuinely scrollable; got \
                 content_size = {h0:?} for viewport {VIEWPORT:?}. If this \
                 trips, the witness wiring (arena registration / text \
                 shaping) regressed — NOT the ScrollArea write-timing gap."
            );

            let mut frame1_painter = MockPainter::default();
            runtime.paint(&mut frame1_painter);

            // Premise P1 — the PaintOnly subscription edge on content_size
            // exists (scroll.rs:508 read under the runtime paint walk). A
            // band-aid that deletes the paint-side `.get()` to starve the
            // enqueue fails HERE loudly instead of greening the RED leg.
            let content_size_subscribers =
                SignalRuntime::signal_widget_subscriber_count(observer.content_size_signal());
            assert!(
                content_size_subscribers >= 1,
                "premise P1: after the production Runtime::paint walk, \
                 `controller.content_size` must hold at least one widget \
                 subscription edge (the ScrollArea's PaintOnly read at \
                 scroll.rs:508 under runtime.rs:8201's tracking guard); \
                 found {content_size_subscribers}. Removing this edge is \
                 the edge-starvation band-aid — it breaks scrollbar \
                 reactivity and does NOT satisfy the P4.15.10 contract."
            );

            // Deterministic clean slate for frame 2.
            Runtime::clear_pending_signal_dirty();

            // ══ FRAME 2 — write-executes + notify-on-change KEEP (green at
            //    HEAD and post-fix). Seed a sentinel, force the solve, and
            //    require the production layout write to (a) restore the
            //    solved extent and (b) notify on the genuine change. ════════
            observer.set_content_size_for_test(SENTINEL);
            // The direct seed write itself notifies through the P1 edge —
            // discard it; the premise below is about the LAYOUT-driven write.
            Runtime::clear_pending_signal_dirty();

            assert!(
                runtime.arena().mark_layout_dirty_for_test(scroll_id),
                "premise wiring: the ScrollArea must have a dirty-bits \
                 sidecar entry (arena.rs:1425) — registration regressed"
            );
            assert!(
                runtime.arena().mark_layout_dirty_for_test(content_id),
                "force the actual independent content solve, not only its viewport"
            );
            runtime.layout(VIEWPORT);

            let recomputed = observer.content_size_signal().get();
            assert!(
                (recomputed.height - h0.height).abs() <= EXTENT_EPS
                    && (recomputed.width - h0.width).abs() <= EXTENT_EPS,
                "premise P2a (anti-vacuity + write-executes): a forced-dirty \
                 relayout at the same viewport must overwrite the seeded \
                 sentinel {SENTINEL:?} with the solved content extent \
                 (frame-1 extent {h0:?}); got {recomputed:?}. Either the \
                 layout pass skipped the scroll solve entirely (a \
                 nothing-dirty gate would make the RED leg vacuous — \
                 re-anchor the force-dirty) or the content_size commit path \
                 was removed outright (the write-removal band-aid, which \
                 freezes the scroll range)."
            );
            let queue_after_change = SignalRuntime::peek_pending_widget_dirty();
            assert!(
                queue_after_change
                    .iter()
                    .any(|(wid, tag)| *wid == scroll_id && *tag == FieldTag::PaintOnly),
                "premise P2b (scrollbar-reactivity KEEP): the layout-driven \
                 content_size write that CHANGED the value (sentinel \
                 {SENTINEL:?} -> {recomputed:?}) must enqueue \
                 (scroll_id={id:?}, PaintOnly) onto the pending-widget-dirty \
                 queue so the scrollbar repaints on genuine content changes; \
                 queue = {queue_after_change:?}. The Phase 4.15 P4.15.10 \
                 equality guard must suppress ONLY no-change writes — \
                 suppressing all writes is a band-aid that kills scrollbar \
                 updates.",
                id = scroll_id,
            );

            // Production end-of-frame for frame 2: paint clears every dirty
            // bit (runtime.rs:6306); the orchestrator clears the queue.
            let mut frame2_painter = MockPainter::default();
            runtime.paint(&mut frame2_painter);
            Runtime::clear_pending_signal_dirty();

            // ══ FRAME 3 — THE RED LEG: a forced no-change relayout (same
            //    viewport, same content, content_size already holds the
            //    solved extent). The step-6 contract (runtime.rs:5405-5409)
            //    says this must be signal-write-free; scroll.rs:987 violates
            //    it and set_write (signal.rs:272-295) never equate-skips. ═══
            assert!(
                runtime.arena().mark_layout_dirty_for_test(scroll_id),
                "premise wiring: dirty-bits sidecar entry vanished between \
                 frames — arena lifecycle regressed"
            );
            assert!(
                runtime.arena().mark_layout_dirty_for_test(content_id),
                "force the actual independent content solve, not only its viewport"
            );
            runtime.layout(VIEWPORT);

            // ── ASSERT A1 (RED TODAY) — no spurious dirty enqueue. ─────────
            let queue_after_no_change = SignalRuntime::peek_pending_widget_dirty();
            let spurious: Vec<(openapp_geo::WidgetId, FieldTag)> = queue_after_no_change
                .iter()
                .copied()
                .filter(|(wid, _)| *wid == scroll_id)
                .collect();
            assert!(
                spurious.is_empty(),
                "SCROLLAREA CONTENT_SIZE WRITE DURING LAYOUT (scroll.rs:987, \
                 step-6 contract runtime.rs:5405-5409): a relayout with ZERO \
                 state change (same {VIEWPORT:?} viewport, same {n} text \
                 items, content_size already {h0:?}) enqueued {spurious:?} \
                 onto the pending-widget-dirty queue (full queue: \
                 {queue_after_no_change:?}). `__lay_out_children` re-set the \
                 UNCHANGED extent inside Runtime::layout; `Signal::set` never \
                 equate-skips (signal.rs:272-295), and the (scroll_id, \
                 PaintOnly) edge from the paint read at scroll.rs:508 \
                 propagated it — so every scroll relayout schedules a \
                 spurious next-frame repaint. RED until the P4.15.10 \
                 change-guarded post-solve content_size commit hook is \
                 activated by the Phase 4.15 P4.15.13 driver swap (AP#18).",
                n = N_ITEMS,
            );

            // Production end-of-frame for frame 3, then the NEXT frame's
            // step-4 drain (runtime.rs:2237) — the spurious entry (if any)
            // lands on the arena here.
            let mut frame3_painter = MockPainter::default();
            runtime.paint(&mut frame3_painter);
            runtime.drain_pending_signal_dirty();

            // ── ASSERT A2 (RED TODAY) — no spurious repaint scheduled. ─────
            let bits = runtime
                .arena()
                .dirty_bits_for(scroll_id)
                .expect("dirty-bits sidecar entry must exist for the laid-out ScrollArea root");
            assert!(
                !bits.paint_dirty(),
                "SCROLLAREA CONTENT_SIZE WRITE DURING LAYOUT (scroll.rs:987): \
                 after the production end-of-frame cleared every dirty bit \
                 (runtime.rs:6306), the next frame's \
                 drain_pending_signal_dirty applied the no-change relayout's \
                 spurious (scroll_id, PaintOnly) entry and flipped the \
                 ScrollArea's `paint_dirty` bit TRUE with zero observable \
                 state change — the literal spurious repaint (and damage \
                 rect) this witness pins. RED until Phase 4.15 P4.15.13 \
                 activates the P4.15.10 equality-guarded commit hook (AP#18)."
            );
        });
    });
}
