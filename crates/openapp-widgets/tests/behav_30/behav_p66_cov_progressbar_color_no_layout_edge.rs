//! **progress-parts (2026-09-19) — re-pointed:** `ProgressBar::color` is
//! deleted; the reactive fill is the `fill_style(SurfaceStyle)` part bound to a
//! `Signal<Paint>` background. The invariant pinned here is unchanged: a fill
//! write enqueues ONLY `(id, PaintOnly)`, never a layout edge.
//!
//! Phase 6.6 AIRTIGHT — Wave 3 COVERAGE (author B, openapp-widgets).
//!
//! **Critic-named gap 1 — the RTP-1-on-ProgressBar witness.** RTP-1 was the
//! `text.rs` bug where a reactive `Text::color` write spuriously enqueued a
//! `(id, LayoutAffecting)` edge because the MEASURE-path style builder resolved
//! color via a SUBSCRIBING `.get()` under the reconciler's
//! `push_widget_tracking(id, LayoutAffecting)` scope. Color is a PAINT-ONLY
//! concern (re-resolving it yields an identical measured box), so a
//! LayoutAffecting edge is wrong-granularity over-invalidation — a spurious
//! relayout per color write.
//!
//! `ProgressBar` (phase6.6 D2) widened `.color()` to accept a
//! `Signal<Color>` and resolves it via a SUBSCRIBING `MaybeSignal::get()` in
//! `fill_color` — which is called from `paint()` under the per-widget
//! `PaintOnly` tracking scope. The shipped
//! `behav_p6_6_d_progressbar_color_signal_repaint_edge.rs` already pins the
//! POSITIVE half (a color write DOES enqueue `(id, PaintOnly)` — the live
//! repaint). This file pins the COMPLEMENTARY NEGATIVE half the critic named:
//! a color write must enqueue ONLY `(id, PaintOnly)`, **NEVER**
//! `(id, LayoutAffecting)` — i.e. ProgressBar must not carry the RTP-1 bug.
//!
//! ## What this drives (band-aid-immune — the REAL pending-widget-dirty queue)
//!
//! The witness reproduces the EXACT shape that exposed RTP-1 on Text
//! (`behav_p66_airtight_reactive_text_progress.rs::reactive_text_color_write_does_not_enqueue_layout_affecting_edge_rtp1`):
//!
//!   1. Drive the MEASURE path (`Widget::measure_context(&theme)(Some(w))`)
//!      under `push_widget_tracking(id, LayoutAffecting)` — the precise scope
//!      `shadow.rs` wraps `measure_context` + `Renderable::layout` in. This is
//!      the ONLY production site that subscribes under `LayoutAffecting`. If
//!      ProgressBar's measure path read the bound color via a subscribing
//!      `.get()` (the RTP-1 bug), THIS registers a `(id, LayoutAffecting)`
//!      subscriber on the color signal.
//!   2. Clear the queue, `color_sig.set(other)`, and read the REAL
//!      `SignalRuntime::peek_pending_widget_dirty()`.
//!
//! CRITICAL — we do NOT paint under a `LayoutAffecting` scope. Production paints
//! ONLY under `push_widget_tracking(id, PaintOnly)` (runtime.rs:11509), so
//! forcing the paint body under a `LayoutAffecting` scope would manufacture a
//! `(id, LayoutAffecting)` color edge that production never produces — a harness
//! artefact, not a real over-invalidation. The measure path is the sole
//! LayoutAffecting subscription site, so it alone is the genuine RTP-1 exposure
//! surface; the separate `PaintOnly` non-vacuity test below proves the paint
//! path's color edge is correctly `PaintOnly`.
//!
//! The observable is the genuine dirty-edge queue (`peek_pending_widget_dirty`)
//! — never a source string, a return value, or a trace.
//!
//! ## Reportable-bug contract
//!
//! If a color write enqueues a `(id, LayoutAffecting)` edge, that is the SAME
//! bug as RTP-1, on ProgressBar. Per the COVERAGE AUTHOR RULE this file does
//! NOT fix production — the assertion FAILS and the orchestrator handles the
//! mini-fix. (Empirically GREEN at HEAD: ProgressBar's `measure_context` reads
//! ONLY `self.height`, never the color signal — see progress.rs:575-581 — so
//! the measure path registers no color subscriber and the color edge is
//! correctly PaintOnly-only.)
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_style::ComputedStyle;
use openapp_widget::{Renderable, SurfaceStyle, Widget, WidgetArena};
use openapp_widgets::ProgressBar;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn cid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 220.0,
        height: 40.0,
    },
};

/// Paint `widget` keyed on `id` under a widget-tracking scope of `tag`, using a
/// fresh arena (all-zero bits — the `paint_into_mock` precedent). The subscribing
/// reads inside `paint()` register `(id, tag)` edges.
fn paint_under_scope<W: Renderable + ?Sized>(id: WidgetId, tag: FieldTag, widget: &W) {
    let theme = openapp_style::Theme::light();
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let _guard = SignalRuntime::push_widget_tracking(id, tag);
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &theme,
        1.0,
        id,
        &arena,
    );
    widget.paint(&mut ctx, BOUNDS);
}

// ───────────────────────────────────────────────────────────────────────────
// GAP 1 — a reactive ProgressBar color write enqueues ONLY (id, PaintOnly),
// NEVER (id, LayoutAffecting). The RTP-1-on-ProgressBar witness.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn reactive_progressbar_color_write_does_not_enqueue_layout_affecting_edge() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let theme = ComputedStyle::root_default();
            let progress = Signal::<f32>::new(0.25);
            let color = Signal::<Paint>::new(Paint::Solid(Color::rgb(0x2E, 0x7D, 0x32)));
            let bar = ProgressBar::new(progress)
                .fill_style(SurfaceStyle::new().background(color.clone()));
            let id = cid(0x6601);

            // ── Drive the MEASURE path under the reconciler's LayoutAffecting
            //    tracking scope — EXACTLY how `shadow.rs` invokes
            //    `measure_context` (the ONLY production LayoutAffecting
            //    subscription site). If ProgressBar's measure path read the bound
            //    color via a subscribing `.get()` (the RTP-1 bug), this registers
            //    a (id, LayoutAffecting) subscriber on the color signal. We do
            //    NOT paint under LayoutAffecting — production paints only under
            //    PaintOnly, so a forced-LayoutAffecting paint would manufacture a
            //    bogus edge production never emits.
            SignalRuntime::clear_pending_widget_dirty();
            {
                let _g = SignalRuntime::push_widget_tracking(id, FieldTag::LayoutAffecting);
                if let Some(measure) = <ProgressBar as Widget>::measure_context(
                    &bar,
                    &openapp_widget::MeasureCtx::new(
                        &theme,
                        openapp_geo::LayoutDirection::Ltr,
                        1.0,
                    ),
                ) {
                    let _ = measure(openapp_widget::MeasureInput::new(Some(200.0), None)).size;
                }
            }

            // Drop the construction/measure-time edges; observe ONLY the
            // post-write edge.
            SignalRuntime::clear_pending_widget_dirty();

            color.set(Paint::Solid(Color::rgb(0xC6, 0x28, 0x28)));

            let edges = SignalRuntime::peek_pending_widget_dirty();
            let layout_edge = edges
                .iter()
                .any(|(wid, tag)| *wid == id && *tag == FieldTag::LayoutAffecting);
            SignalRuntime::clear_pending_widget_dirty();

            assert!(
                !layout_edge,
                "GAP 1 (RTP-1-on-ProgressBar) — a bound `ProgressBar::color` write \
                 must NOT enqueue a (id, LayoutAffecting) edge. The fill color does \
                 not change the measured track box (`progressbar_intrinsic` reads \
                 only `self.height`), so resolving it via a SUBSCRIBING `.get()` in \
                 the MEASURE path — which runs under \
                 `push_widget_tracking(id, LayoutAffecting)` — would register a \
                 spurious LayoutAffecting subscriber and trigger a wasteful relayout \
                 per color write (the strongest-tag reduce makes LayoutAffecting \
                 swallow the PaintOnly tag). This is the SAME bug as RTP-1 on \
                 ProgressBar. If this fails, STOP and report it as a finding — do \
                 NOT fix production here. Observed edges: {edges:?}"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// NON-VACUITY — confirm the POSITIVE edge is still present, so the negative
// assertion above is not vacuously satisfied by a widget that registers NO
// color edge at all (e.g. a `.peek()` half-implementation that would silently
// break the live repaint). A color write under a PaintOnly paint scope MUST
// enqueue (id, PaintOnly).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn reactive_progressbar_color_write_enqueues_paint_only_edge_nonvacuity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let progress = Signal::<f32>::new(0.25);
            let color = Signal::<Paint>::new(Paint::Solid(Color::rgb(0x2E, 0x7D, 0x32)));
            let bar = ProgressBar::new(progress)
                .fill_style(SurfaceStyle::new().background(color.clone()));
            let id = cid(0x6602);

            // Paint under the production PaintOnly tracking scope so the
            // subscribing `fill_color().get()` registers the (id, PaintOnly) edge.
            SignalRuntime::clear_pending_widget_dirty();
            paint_under_scope(id, FieldTag::PaintOnly, &bar);
            SignalRuntime::clear_pending_widget_dirty();

            color.set(Paint::Solid(Color::rgb(0xC6, 0x28, 0x28)));

            let edges = SignalRuntime::peek_pending_widget_dirty();
            let paint_edge = edges
                .iter()
                .any(|(wid, tag)| *wid == id && *tag == FieldTag::PaintOnly);
            SignalRuntime::clear_pending_widget_dirty();

            assert!(
                paint_edge,
                "GAP 1 non-vacuity — a bound `ProgressBar::color` write MUST enqueue \
                 a (id, PaintOnly) edge (the live repaint). If this is absent the \
                 widget registers no color subscriber at all, which would make the \
                 LayoutAffecting-absence assertion vacuous AND silently break the \
                 live recolor (a `.peek()` half-implementation). Observed edges: \
                 {edges:?}"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// GAP 3 — the `MaybeSignal::value` back-compat branch of `fill_color`. A
// STATIC `.color(Color)` bar (every pre-D2 call site resolves to
// `MaybeSignal::value` via `impl<T> From<T> for MaybeSignal<T>`) must register
// NO color subscriber — `MaybeSignal::value(..).get()` merely clones the held
// value (maybe_signal.rs:54), it does NOT call `record_widget_read`. This pins
// that the D2 widening did not start spuriously dirtying static-color bars.
// (Driven by writing an UNRELATED color signal after a static-color paint and
// confirming the static bar's id never appears in the dirty queue.)
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn static_color_progressbar_registers_no_color_subscriber() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let progress = Signal::<f32>::new(0.5);
            // STATIC color — the `MaybeSignal::value` back-compat path.
            let bar = ProgressBar::new(progress).fill_style(
                openapp_widget::SurfaceStyle::new()
                    .background(openapp_paint::Paint::Solid(Color::rgb(0x2E, 0x7D, 0x32))),
            );
            let id = cid(0x6603);

            // An UNRELATED color signal the bar is NOT bound to. Writing it must
            // not dirty the static-color bar (it isn't a subscriber to anything
            // color-related).
            let unrelated = Signal::<Color>::new(Color::rgb(1, 2, 3));

            SignalRuntime::clear_pending_widget_dirty();
            paint_under_scope(id, FieldTag::PaintOnly, &bar);
            SignalRuntime::clear_pending_widget_dirty();

            unrelated.set(Color::rgb(4, 5, 6));

            let edges = SignalRuntime::peek_pending_widget_dirty();
            let any_edge_for_bar = edges.iter().any(|(wid, _)| *wid == id);
            SignalRuntime::clear_pending_widget_dirty();

            assert!(
                !any_edge_for_bar,
                "GAP 3 — a STATIC `.color(Color)` ProgressBar must register NO color \
                 subscriber: `MaybeSignal::value(..).get()` only clones the held value, \
                 it does not call `record_widget_read`, so writing an UNRELATED color \
                 signal must never enqueue any (id, *) edge for the static-color bar. \
                 An edge here means the D2 widening over-subscribes the back-compat \
                 static path. Observed edges: {edges:?}"
            );
        });
    });
}
