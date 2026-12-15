//! INTENTIONAL RED until phase5.6 RS-6 lands — Tier-2 airtight gate:
//! reactive-container-size-after-layout + the no-re-layout-storm deferral gate.
//!
//! ════════════════════════════════════════════════════════════════════
//! What this witness pins (RS-7 owns it; RS-6 is the producer that greens it)
//! ════════════════════════════════════════════════════════════════════
//!
//! Two band-aid-immune arms over the `openapp_widgets::SizeReporter` opt-in
//! handle + `Container::with_size_reporter` builder + the runtime-side
//! commit-walk reporter publish (the `WidgetId → Signal<Size>` registry RS-6
//! wires at the `bounds.insert` site, `runtime.rs` commit walk):
//!
//! - **Arm (6) — SIZE-AFTER-LAYOUT (liveness).** After a real layout pass
//!   commits, an opt-in container's `SizeReporter` `Signal<Size>` holds
//!   EXACTLY the size the runtime committed for that `WidgetId` — i.e.
//!   `reporter.size_signal().get() == runtime.bounds_for_test_support()
//!   .get(reporter_id).unwrap().size`. Both derive from the SAME committed
//!   `Rect`, so the equality is exact (not epsilon-fuzzy). Logical pixels
//!   throughout (the platform `to_logical` boundary already converted before
//!   any size reached the runtime — INDEX Decision 2, no scale math).
//!
//! - **Arm (7) — NO RE-LAYOUT STORM (THE DEFERRAL GATE).** After the publish
//!   in arm (6), a CLEAN follow-up frame (no widget dirtied, viewport
//!   unchanged) MUST still take the nothing-dirty skip path — it emits one
//!   `layout::solve { solve_skipped == true }` span and ZERO
//!   `layout::commit` spans. The producer's `Signal::set` into the registry
//!   must therefore be NON-LayoutAffecting / PaintOnly: it may NOT mark any
//!   widget `layout_dirty`, or the next frame would re-solve forever (the
//!   container reports its size → the report dirties layout → the dirty
//!   forces a solve → the solve re-commits and re-reports …). This is the
//!   band-aid-immune linchpin of the whole tier.
//!
//! ════════════════════════════════════════════════════════════════════
//! AP#18 revert-replay mutation targets (each MUST flip the named arm RED)
//! ════════════════════════════════════════════════════════════════════
//!
//! - **Arm (6) mutation:** make RS-6's registry write publish a constant /
//!   pre-layout size, register the wrong id, or skip the write entirely →
//!   `reporter.size_signal().get()` no longer equals the committed size → arm (6)
//!   RED.
//! - **Arm (7) mutation (THE GATE):** tag the RS-6 registry `Signal::set`
//!   `LayoutAffecting` (e.g. drop the `CONTAINER_SIZE_CHANGE_EPS` change-guard
//!   AND have the reporting widget read its reporter from `layout()` so the
//!   edge is LayoutAffecting, OR directly call the widget-dirty path after the
//!   publish) → the published widget is `layout_dirty` on frame N+1 →
//!   `n_dirty_subtrees != 0` → `solve_skipped == false` → arm (7) RED.
//!   Restoring the PaintOnly + EPS-guarded write re-greens it. This is the
//!   mutation that AUTHORIZES the tier: it must demonstrably flip the bit.
//!
//! ════════════════════════════════════════════════════════════════════
//! RED-for-the-right-reason at HEAD
//! ════════════════════════════════════════════════════════════════════
//!
//! Before RS-6 the `SizeReporter` / `.with_size_reporter(handle)` API does not
//! exist, so this file does not even COMPILE — the strongest RED-for-right-
//! reason (the symbol the feature ships is absent). Lands `#[ignore]`-FREE.
//! Exec MUST NOT run a full-workspace `--tests` sweep while it is RED (INDEX
//! §3); scope to `--test seam_container_size_signal`.
//!
//! ════════════════════════════════════════════════════════════════════
//! Filler-widget shim (P3.7 `WidgetId(1)` collision dodge)
//! ════════════════════════════════════════════════════════════════════
//!
//! The per-arena `WidgetId` counter starts minting at 1. The P3.7 prev-frame
//! bounds snapshot + the cross-frame `commit_cache_hit` read key on
//! `WidgetId`. A reporter container minted at `WidgetId(1)` risks colliding
//! with a root / internal first-id assumption that would confound the
//! id-keyed read in arm (6). We therefore insert a no-subscription
//! `PlainLeaf` filler FIRST (clone of `ax_dirty_set_per_window.rs:136-158`),
//! so the reporter container is minted at `WidgetId(2)` or later. The filler
//! attaches NO `SizeReporter` (never appears in the registry) and is never
//! read — DO NOT "clean up" the seemingly-pointless filler.
//!
//! ════════════════════════════════════════════════════════════════════
//! Thread-affinity
//! ════════════════════════════════════════════════════════════════════
//!
//! Signals are thread-affine (`task_7cb0d392`); every test body funnels
//! through the `on_main` singleton-worker serializer (precedent:
//! `damage_idle_skip_steady_frame.rs:116-134` / `taffy_node_cache_hit_*`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{container, Column, SizeReporter};

// ── on_main singleton-worker serializer (thread-affine signals) ───────

use openapp_widgets_testkit::on_main;

// ── Filler shim (P3.7 WidgetId(1) collision dodge) ────────────────────

/// No-subscription filler: inserted FIRST so the reporter container is
/// minted off `WidgetId(1)`, dodging the per-arena minting collision the
/// P3.7 prev-frame bounds snapshot is sensitive to (clone of
/// `ax_dirty_set_per_window.rs:136-158`). Attaches no `SizeReporter`.
struct PlainLeaf;
impl Renderable for PlainLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlainLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 1.0,
            height: 1.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PlainLeaf"
    }
}

/// Fixed-size leaf used as the reporter container's child so the
/// container's committed size is deterministic and ≫ `Size::ZERO` (the
/// reporter's initial value) by ≫ the `CONTAINER_SIZE_CHANGE_EPS = 0.5`
/// change-guard slack — so the publish in arm (6) definitely fires (arm (6)
/// is NOT testing the epsilon; RS-5's no-spurious-fire arm owns the dedup
/// proof).
struct FixedLeaf {
    w: f32,
    h: f32,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
}

/// Reads the reporter signal from `paint()` — registering the
/// `(widget_id, signal_key, FieldTag::PaintOnly)` auto-tracking edge (the
/// production read discipline: a `SizeReporter` is ALWAYS read from
/// paint/derived, NEVER `layout()`). This makes arm (7) genuinely
/// band-aid-immune: a downstream consumer DOES subscribe to the reporter, so
/// the producer's `Signal::set` reaches a real subscriber. Because the edge is
/// PaintOnly, the drain before the clean follow-up frame marks at most
/// PAINT-dirty — never LAYOUT-dirty — so the layout skip still fires. If RS-6's
/// write were instead LayoutAffecting, the same drain would mark this leaf
/// layout_dirty and break the skip (the AP#18 mutation).
struct ReporterPaintReader {
    reporter: SizeReporter,
}
impl Renderable for ReporterPaintReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The PaintOnly subscription edge: a real consumer reacting to the
        // container's reported size.
        let _ = self.reporter.size_signal().get();
    }
}
impl Widget for ReporterPaintReader {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ReporterPaintReader"
    }
}

const VIEWPORT: Size = Size {
    width: 480.0,
    height: 320.0,
};

// ════════════════════════════════════════════════════════════════════
// Arm (6) — SIZE-AFTER-LAYOUT (liveness)
// ════════════════════════════════════════════════════════════════════

/// **Arm (6).** After a real layout pass, the opt-in container's
/// `SizeReporter` signal equals the size the runtime committed for that
/// container's `WidgetId`.
///
/// AP#18 mutation: make RS-6's registry write publish a constant / pre-layout
/// size (or skip the write) → the signal no longer equals the committed size
/// → RED.
#[test]
fn reporter_signal_equals_committed_container_size_after_layout() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5600_0006).unwrap()));

            // Filler FIRST → reporter container is minted off WidgetId(1).
            let _filler = runtime.insert_dyn_scoped(Box::new(PlainLeaf));

            // Reporter container (root): a fill-the-viewport box with an
            // attached SizeReporter and a fixed-size child.
            let reporter = SizeReporter::new();
            let view = runtime.scope_run(|| {
                container()
                    .with_size_reporter(reporter.clone())
                    .body(FixedLeaf { w: 120.0, h: 80.0 })
            });
            let (reporter_id, _h) = runtime.insert_dyn_scoped(Box::new(view));
            runtime.set_root(reporter_id);

            // Sentinel: the reporter starts at Size::default() (zero), so the
            // publish must overwrite it with the committed (non-zero) size.
            assert_eq!(
                reporter.size_signal().get(),
                Size::default(),
                "HARNESS PREMISE: a fresh SizeReporter starts at Size::default()"
            );

            runtime.layout(VIEWPORT);

            // Ground truth: the size the runtime committed for reporter_id.
            let committed = runtime
                .bounds_for_test_support()
                .get(reporter_id)
                .expect("reporter container has committed bounds after layout")
                .size;

            // The committed size must be a real, non-zero size (≫ the EPS
            // slack) so this is a genuine publish, not a sentinel match.
            assert!(
                committed.width > 0.5 && committed.height > 0.5,
                "HARNESS PREMISE: the reporter container must commit a non-zero \
                 size (got {committed:?}); otherwise arm (6) cannot distinguish \
                 a real publish from the Size::default() sentinel."
            );

            // ── The band-aid-immune assertion: the SizeReporter signal holds
            //    EXACTLY the committed size. A no-op registry (signal stuck at
            //    the sentinel), a stale/constant/wrong-id publish, or a
            //    physical-px publish all flip this exact-Size equality.
            let published = reporter.size_signal().get();
            assert_eq!(
                published, committed,
                "RS-6 arm (6): after layout the SizeReporter signal must equal \
                 the size the runtime committed for the container's WidgetId. \
                 published={published:?}, committed={committed:?}. If RED, the \
                 commit-walk reporter publish is missing, publishes the wrong \
                 value, or keys the wrong id."
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Arm (7) — NO RE-LAYOUT STORM (the deferral gate)
// ════════════════════════════════════════════════════════════════════

/// **Arm (7) — THE TIER DEFERRAL GATE.** After a container publishes its size
/// (arm 6), a CLEAN follow-up frame (no widget dirtied, viewport unchanged)
/// MUST still take the nothing-dirty skip path: it emits exactly one
/// `layout::solve { solve_skipped == true }` span and ZERO `layout::commit`
/// spans. This proves RS-6's registry `Signal::set` is non-LayoutAffecting /
/// PaintOnly — it did not re-dirty layout.
///
/// AP#18 mutation (THE GATE): tag the RS-6 registry write `LayoutAffecting`
/// — concretely, after `reporter.set(committed.size)` in the runtime commit
/// walk, drop the `CONTAINER_SIZE_CHANGE_EPS` guard (so it fires every pass)
/// AND mark the published widget on the LAYOUT path (e.g.
/// `self.arena.with_dirty_bits(*id, |b| b.mark_layout())`, or have the
/// reporting widget read the reporter from `layout()` so the auto-tracked edge
/// is LayoutAffecting). Then the size `Signal::set` reaches a LayoutAffecting
/// subscriber → the frame-N+1 `drain_pending_signal_dirty` (driven below,
/// matching production's tick cadence) marks a widget `layout_dirty` →
/// `n_dirty_subtrees != 0` → `solve_skipped == false` → RED. Restoring the
/// PaintOnly + EPS-guarded write re-greens it. **If this arm cannot be made
/// GREEN, RS-6 reverts and Tier 2 stays deferred (INDEX Decision 3 + §5).**
///
/// The fixture includes a `ReporterPaintReader` leaf that reads the reporter
/// from `paint()` (a PaintOnly subscription edge) so the producer's
/// `Signal::set` reaches a REAL subscriber — the test is sensitive to the
/// edge's tag, not just to the absence of any reader. The frame cadence drains
/// pending signal dirty before frame N+1 exactly as production's tick does, so
/// a LayoutAffecting producer genuinely storms here.
#[test]
fn clean_frame_after_size_publish_still_skips_layout_solve() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut trace = TestSubscriber::install();

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5600_0007).unwrap()));

            // Filler FIRST → reporter container off WidgetId(1).
            let _filler = runtime.insert_dyn_scoped(Box::new(PlainLeaf));

            // Root Column: [reporter container (gets the size published), a
            // ReporterPaintReader that subscribes to the reporter from paint
            // (PaintOnly edge)]. The reader makes the no-storm proof sensitive
            // to the producer's edge tag — a LayoutAffecting producer would
            // dirty the reader's layout on the drain before frame N+1.
            let reporter = SizeReporter::new();
            let root = runtime.scope_run(|| {
                Column::new()
                    .child(
                        container()
                            .with_size_reporter(reporter.clone())
                            .body(FixedLeaf { w: 120.0, h: 80.0 }),
                    )
                    .child(ReporterPaintReader {
                        reporter: reporter.clone(),
                    })
            });
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);

            // Resolve the reporter container's WidgetId (Column's first child).
            let mut top: Vec<openapp_geo::WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut top);
            assert_eq!(
                top.len(),
                2,
                "HARNESS: root Column must have [reporter container, reader leaf]"
            );
            let reporter_id = top[0];

            // ── Frame N — a real solve publishes the container's size. We use
            //    the PRODUCTION step order (ARCH §12.1): flush_signals (step 4)
            //    → layout (step 6) → paint (step 8). The reporter publish fires
            //    during layout (step 6), i.e. AFTER this frame's flush — so any
            //    pending widget-dirty it enqueues is carried to the NEXT frame's
            //    flush, exactly as it would be in a live tick. (If we flushed
            //    AFTER layout, that drain would consume the publish's pending
            //    dirty same-frame and mask a real storm — the trap this cadence
            //    avoids.)
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                let _ = runtime.flush_signals();
                runtime.layout(VIEWPORT);
                runtime.paint(&mut spy);
            }

            // Confirm the publish actually happened on frame N (so the gate is
            // testing a frame that DID publish, not a vacuous no-publish skip).
            let committed = runtime
                .bounds_for_test_support()
                .get(reporter_id)
                .expect("reporter container has committed bounds")
                .size;
            assert_eq!(
                reporter.size_signal().get(),
                committed,
                "HARNESS PREMISE: frame N must have published the committed size \
                 before the no-storm gate is exercised on frame N+1."
            );

            // Confirm the clean baseline so the skip claim is honest: after a
            // full layout+paint frame the reporter container's layout_dirty bit
            // is clear.
            let bits = runtime
                .arena()
                .dirty_bits_for(reporter_id)
                .expect("reporter container has a sidecar entry");
            assert!(
                !bits.layout_dirty(),
                "HARNESS PREMISE: after a full layout+paint frame the reporter \
                 container's layout_dirty bit must be clear — else the skip gate \
                 cannot be exercised. If THIS fails, RS-6's publish marked the \
                 widget layout_dirty (the storm regression) on frame N already."
            );

            // Drain setup records so the next-frame query sees ONLY the clean
            // frame's spans.
            let _ = trace.subscriber_mut().drain();

            // ── Frame N+1 — CLEAN: same viewport, no NEW signal write, no arena
            //    mutation. We FIRST flush_signals (production step 4) — this
            //    drains the pending widget-dirty the frame-N publish enqueued.
            //    A LayoutAffecting subscriber would be marked layout_dirty HERE
            //    (that is precisely what the AP#18 mutation triggers, storming
            //    the next solve). With the correct PaintOnly producer the
            //    publish's subscriber is marked at most paint-dirty, never
            //    layout-dirty, so the nothing-dirty skip gate MUST still fire.
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);

            // ── Observable A: exactly one `layout::solve` span, carrying
            //    `solve_skipped == true`.
            let skipped = trace.subscriber().find(
                "layout::solve",
                &[("solve_skipped", OwnedFieldValue::Bool(true))],
            );
            assert!(
                !skipped.is_empty(),
                "RS-6 arm (7) THE GATE: the CLEAN follow-up frame after a size \
                 publish must carry `solve_skipped == true`. If RED, RS-6's \
                 registry write is LayoutAffecting (it marked a widget \
                 layout_dirty) → frame N+1 re-solves → a relayout storm. Tier 2 \
                 must revert. Mutation that proves the bit is real: tag the \
                 write LayoutAffecting → this flips RED."
            );

            // Cross-check: NO `layout::solve { solve_skipped == false }` on the
            // clean frame (no real solve ran).
            let solved = trace.subscriber().find(
                "layout::solve",
                &[("solve_skipped", OwnedFieldValue::Bool(false))],
            );
            assert!(
                solved.is_empty(),
                "RS-6 arm (7): the clean follow-up frame must NOT run a real \
                 solve (`solve_skipped == false` must be ABSENT). Found {} such \
                 span(s) — the size publish re-dirtied layout.",
                solved.len()
            );

            // ── Observable B (strongest skip signal): the skip BYPASSES the
            //    commit walk — ZERO `layout::commit` spans on the clean frame.
            //    (RS-6's reporter publish is INSIDE that walk, so on a skip it
            //    is unreachable by construction.)
            let clean_commits = trace.subscriber().count_spans_named("layout::commit");
            assert_eq!(
                clean_commits, 0,
                "RS-6 arm (7): the CLEAN skip frame must emit ZERO \
                 `layout::commit` spans (the bounds-commit walk — which holds \
                 RS-6's reporter publish — is bypassed on a skip). Got \
                 {clean_commits}. If non-zero, the publish forced a re-solve."
            );
        });
    });
}
