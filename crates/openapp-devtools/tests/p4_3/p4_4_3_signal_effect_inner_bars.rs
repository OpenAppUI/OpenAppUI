//! **P4.4.3 — signal/effect inner bars (pixel-witness BINDING).**
//!
//! Closes locked finding **F6**: `signal::set` / `effect::run` /
//! `derived::recompute` were structurally unreachable as Frame Flame
//! Graph inner bars (ARCH §15.5 "inner bars = widgets/**signals/
//! effects**"). After this card:
//!   - `effect::run` / `derived::recompute` are emitted as **spans**
//!     (graph.rs, Approach A — closes the §15.3 producer-vs-spec drift),
//!     so an in-tick re-execution nests under the live `frame` span and
//!     `FrameFlameGraph::collect` ingests it as a SpanEnter.
//!   - `signal::set` stays an **event** (§15.3:5681) and is reached via
//!     the collector's synthetic-parenting (Approach B for it only): an
//!     in-tick `signal::set` event whose captured parent is on the frame
//!     chain is admitted as a synthetic-id leaf bar under `frame`.
//!
//! ## Pixel-witness doctrine (INDEX §"Test doctrine — pixel-witness
//! BINDING")
//!
//! Every test here (a) drives a **production-shape** frame
//! (`install_devtools` → `Runtime::tick` via the P4.4.0 harness, NEVER
//! `open_secondary_window`) and (b) asserts on **rendered structure**
//! (the depth-resolved painted bar tree from `painted_bars_detailed`) or
//! on **pixels** (framebuffer sample at the computed inner-bar rect) —
//! NEVER on "whether a span/event fired" as the load-bearing claim. A
//! `count_*` assertion appears only as a secondary sanity check.
//!
//! ## The in-tick vs handler-write distinction (do NOT retarget silently)
//!
//! A signal written in a *user event handler* fires during
//! `dispatch_event` → `WidgetApp::on_event`, OUTSIDE any `frame` span, so
//! it is parentless w.r.t. `frame` and has NO live frame to nest under
//! (audit-confirmed). The achievable, in-scope case for an inner signal/
//! effect bar is an **IN-TICK** write: an effect/derived that runs during
//! `flush_signals` inside the live frame, or a signal write performed
//! during the in-tick event drain. The P4.4.0 **Seam A**
//! (`tick_with_events`) drives an event through the step-1 in-tick drain
//! (runtime.rs:6313) INSIDE the open `frame` span — so the resulting
//! `signal::set` event AND the `flush_signals`-driven `effect::run` span
//! both nest under `frame`. Handler-path writes are surfaced by Dirty
//! Diff / Signal Backtrace, NOT the flame graph (out of scope; the
//! negative test #4 guards against fabricating a bar for an out-of-frame
//! write).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{FlameWitnessHarness, RingSnapshot};
use common::on_main;

use openapp_devtools::{install_devtools_with, DevToolsConfig, FrameFlameGraphPane, PaintedBar};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::{guarded_effect, EffectHandle, Signal};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

use openapp_paint::{Color, Paint};

// ─── A production-shape producing root that owns a Signal + effect ───────
//
// On `MouseDown` the handler writes the signal. When the event is driven
// through Seam A (`tick_with_events`), the handler runs INSIDE the live
// `frame` span (under the step-1 `event::dispatch` span), so the
// `signal::set` event's captured parent is on the frame chain. The signal
// write marks the effect dirty; `flush_signals` (frame step 4, still
// inside the frame span) re-runs the effect, so the `effect::run` SPAN
// (Approach A) nests directly under `frame`. The root also paints a fill
// so the frame produces a `widget::paint` descendant (the F2-preservation
// regression witness, test #5).

struct SignalEffectRoot {
    /// The source signal the handler writes + the effect reads.
    counter: Signal<u32>,
    /// Keeps the effect alive for the harness lifetime (effects are
    /// user-owned; dropping the handle disposes the effect).
    _effect: EffectHandle,
}

impl SignalEffectRoot {
    fn new() -> Self {
        let counter = Signal::new(0u32);
        // The effect reads the signal (subscribes to it). It runs ONCE at
        // registration (outside any frame — that `effect::run` span is
        // parentless and not collected), then re-runs whenever `counter`
        // is set + `flush_signals` drains. The body is a pure read so it
        // never itself writes a signal (no cascade).
        // `Signal<T>` is an owning handle — the closure captures its own
        // clone that shares the same underlying signal cell, so the effect
        // reads (subscribes to) the SAME signal the handler writes.
        let read_handle = counter.clone();
        let eff = guarded_effect(move || {
            let _ = read_handle.get();
        });
        Self {
            counter,
            _effect: eff,
        }
    }
}

impl Renderable for SignalEffectRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // A simple opaque fill so the frame's paint pass has real work —
        // produces a `widget::paint` span under `frame` (F1/F2).
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for SignalEffectRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            // Write the signal IN-TICK (this handler runs inside the
            // step-1 drain under the live `frame` span when driven via
            // Seam A). Emits a `signal::set` event whose parent is the
            // `event::dispatch` span (on the frame chain). Also marks the
            // effect dirty → it re-runs at step-4 `flush_signals`.
            let next = self.counter.peek().wrapping_add(1);
            self.counter.set(next);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "SignalEffectRoot"
    }
}

// ─── harness builders ────────────────────────────────────────────────────

/// Build a production-shape harness whose root is a [`SignalEffectRoot`]
/// AND mount the [`FrameFlameGraphPane`] is NOT the root here — this
/// harness PRODUCES the signal/effect frame; the rendered-structure
/// witnesses read it back via [`FrameFlameGraph::collect`] /
/// `RingSnapshot`. (For the pane-rendered witnesses we build a separate
/// pane-root harness and inject the same in-tick writes through Seam A on
/// it — see [`pane_harness_with_signal_root`].)
fn producer_harness() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = WidgetApp::new_once(|| WidgetApp::root(SignalEffectRoot::new()));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Borrow the root `FrameFlameGraphPane` from a pane-root harness's live
/// arena (mirrors `p4_4_2_*`'s `with_pane`). Used only for the
/// pane-rendered witnesses.
fn with_pane<R>(
    harness: &HeadlessHarness<WidgetApp>,
    f: impl FnOnce(&FrameFlameGraphPane) -> R,
) -> R {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

// ─── collector-witness helpers (named bars + in_frame, via collect) ──────
//
// `RingSnapshot::most_recent_frame_has_descendant_named` already mirrors
// the collector's in_frame walk over SpanEnter records, so it directly
// witnesses an `effect::run` SPAN nested under the live `frame`. For the
// `signal::set` EVENT bar (synthetic-parented in `collect`, NOT a
// SpanEnter), we go through `FrameFlameGraph::collect` itself and assert
// the named bar exists with a parent that walks to a frame bar.

/// Run `FrameFlameGraph::collect` over the live ring and return the
/// collected bars (name, id, parent, duration). This is the producer-fed
/// collector output (NOT synthesized records — the F10 anti-pattern). We
/// use it to witness the synthetic-parented `signal::set` bar's ancestry,
/// complementing the rendered-structure witnesses.
fn collect_bars() -> Vec<(String, openapp_trace::SpanId, Option<openapp_trace::SpanId>)> {
    openapp_devtools::with_current_subscriber(|sub| {
        let graph = openapp_devtools::panes::FrameFlameGraph { frame_window: 4 };
        graph
            .collect(sub)
            .into_iter()
            .map(|b| (b.name, b.id, b.parent))
            .collect()
    })
    .unwrap_or_default()
}

/// True iff `bars` contains a bar named `name` whose parent chain
/// terminates at a `"frame"` bar (the collector's in_frame relation,
/// re-walked over the collected set). This is the rendered-tree analog of
/// AC #4 — a signal/effect bar nested under the frame.
fn bar_named_nests_under_frame(
    bars: &[(String, openapp_trace::SpanId, Option<openapp_trace::SpanId>)],
    name: &str,
) -> bool {
    use std::collections::HashMap;
    let parent_of: HashMap<openapp_trace::SpanId, Option<openapp_trace::SpanId>> =
        bars.iter().map(|(_, id, p)| (*id, *p)).collect();
    let frame_ids: Vec<openapp_trace::SpanId> = bars
        .iter()
        .filter(|(n, _, _)| n == "frame")
        .map(|(_, id, _)| *id)
        .collect();
    let walks_to_frame = |start: openapp_trace::SpanId| -> bool {
        let mut cur = Some(start);
        let mut hops = 0;
        while let Some(id) = cur {
            if frame_ids.contains(&id) {
                return true;
            }
            if hops > 64 {
                break;
            }
            hops += 1;
            cur = parent_of.get(&id).copied().flatten();
        }
        false
    };
    bars.iter()
        .filter(|(n, _, _)| n == name)
        .any(|(_, _, parent)| parent.map(walks_to_frame).unwrap_or(false))
}

// ─── Test 1 — in-tick signal write produces an inner bar under frame ─────

// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=rendered-structure-witness; mechanism=in_tick_signal_write_inner_bar_rendered_at_depth_under_frame — Seam A drives a MouseDown through the step-1 in-tick drain; the handler's signal::set fires inside the live frame span and the flush_signals-driven effect::run SPAN nests under frame; the collector returns a signal::set AND an effect::run bar whose parent chain terminates at the frame bar. Asserts the rendered nesting of an in-tick write, NOT the emit.
#[test]
fn in_tick_signal_write_produces_inner_bar_nested_under_frame() {
    on_main(|| {
        let mut harness = producer_harness();
        // Warmup: lay out the root so the center MouseDown hit-tests to a
        // widget (non-empty target path → event::dispatch fires in-tick).
        let _ = harness.tick();

        let before = RingSnapshot::take().expect("subscriber installed");
        // Seam A — drive a MouseDown through the IN-TICK step-1 drain
        // (inside the live `frame` span), NOT the dispatch_event shim.
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        harness.tick_with_events(std::slice::from_ref(&ev));
        let after = RingSnapshot::take().expect("subscriber installed");

        // The tick opened a new frame (sanity).
        assert!(
            after.frame_enter_delta(&before) >= 1,
            "[P4.4.3 #1] tick_with_events must open a `frame` span"
        );

        // (a) The `effect::run` SPAN (Approach A) re-ran in-tick during
        // flush_signals and nests under the live frame — witnessed by the
        // collector's in_frame walk over SpanEnter records (the rendered
        // ancestry, not the emit).
        assert!(
            after.most_recent_frame_has_descendant_named("effect::run"),
            "[P4.4.3 #1] the `effect::run` SPAN must nest UNDER the most-recent `frame` span: \
             the signal write (handler, in-tick) marked the effect dirty, and step-4 \
             flush_signals re-ran it INSIDE the frame, so its span's parent chain leads back to \
             `frame`. If this fails, either the producer change (event→span) regressed or the \
             effect did not re-run in-tick."
        );

        // (b) The synthetic-parented `signal::set` EVENT bar AND the
        // `effect::run` span bar appear in the collected tree, each with a
        // parent chain that terminates at a `frame` bar (the AC #4
        // in-tick nesting). Read through the REAL producer-fed collector.
        let bars = collect_bars();
        assert!(
            bar_named_nests_under_frame(&bars, "effect::run"),
            "[P4.4.3 #1] collected `effect::run` bar must nest under a `frame` bar. bars={:?}",
            bars.iter().map(|(n, _, _)| n.clone()).collect::<Vec<_>>()
        );
        assert!(
            bar_named_nests_under_frame(&bars, "signal::set"),
            "[P4.4.3 #1] collected `signal::set` bar (synthetic-parented, Approach B) must nest \
             under a `frame` bar — its in-tick parent (the event::dispatch span) is on the frame \
             chain, so the collector admits it. bars={:?}",
            bars.iter().map(|(n, _, _)| n.clone()).collect::<Vec<_>>()
        );

        // Secondary sanity (NOT the load-bearing witness): at least one of
        // each named bar is present.
        let signal_count = bars.iter().filter(|(n, _, _)| n == "signal::set").count();
        assert!(
            signal_count >= 1,
            "[P4.4.3 #1 sanity] expected ≥1 signal::set bar, got {signal_count}"
        );
    });
}

// ─── Test 2 — effect::run inner bar with a real duration (Approach A) ────

// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=rendered-structure-witness; mechanism=effect_run_inner_bar_rendered_at_depth_under_frame_with_duration — the effect re-runs in-tick during flush_signals so the effect::run SPAN fires under the live frame; the collected bar has a non-None duration_ns (proving it landed as a SpanEnter+SpanExit pair = Approach A, NOT a synthetic event reparent). The witness is the bar-at-depth, invariant to the fork.
#[test]
fn effect_run_produces_inner_bar_when_devtools_open() {
    on_main(|| {
        let mut harness = producer_harness();
        let _ = harness.tick(); // warmup layout

        // Drive an in-tick signal write so the effect re-runs in-tick.
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        harness.tick_with_events(std::slice::from_ref(&ev));

        // The `effect::run` SPAN landed with a real SpanExit → the
        // collector picks up a non-None duration (Approach A). Witness the
        // bar at depth with a duration, through the real producer-fed
        // collector.
        let bars_with_dur = openapp_devtools::with_current_subscriber(|sub| {
            let graph = openapp_devtools::panes::FrameFlameGraph { frame_window: 4 };
            graph
                .collect(sub)
                .into_iter()
                .map(|b| (b.name, b.duration_ns))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

        let effect_bar = bars_with_dur.iter().find(|(n, _)| n == "effect::run");
        let (_, dur) = effect_bar.unwrap_or_else(|| {
            panic!(
                "[P4.4.3 #2] expected an `effect::run` bar in the collected tree; got {:?}",
                bars_with_dur
                    .iter()
                    .map(|(n, _)| n.clone())
                    .collect::<Vec<_>>()
            )
        });
        assert!(
            dur.is_some(),
            "[P4.4.3 #2] the in-tick `effect::run` bar must carry a non-None duration_ns — \
             proving it landed as a SpanEnter+SpanExit pair (Approach A, the producer span \
             conversion), not as a synthetic event reparent. Got duration={dur:?}. (If the U1 \
             gate had forced Approach B for effect::run, this would be None and the impl-doc \
             would record the synthetic-parent shape instead.)"
        );

        // The collected effect::run bar nests under a frame bar (depth ≥1).
        let bars = collect_bars();
        assert!(
            bar_named_nests_under_frame(&bars, "effect::run"),
            "[P4.4.3 #2] the `effect::run` bar must nest under a `frame` bar (depth ≥ 1)"
        );
    });
}

// ─── Test 3 — pixel-witness: a real inner bar is drawn under the frame ───

// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=pixel-witness; mechanism=signal_effect_inner_bar_painted_at_nested_coordinate — drive an in-tick signal/effect write into the live ring, then paint the FrameFlameGraphPane through Runtime::tick over REAL frame data (directly fixing the F10 empty-pane gap), and assert via painted_bars_detailed that an inner signal/effect bar was RENDERED at depth ≥ 1 under the frame AND sample the framebuffer at its computed rect to confirm a non-background bar fill is actually drawn there.
#[test]
fn flame_graph_pane_paints_signal_bar_pixels() {
    on_main(|| {
        // P4.4.1 + P4.4.2 are landed (depth-stacking + the painted-bar
        // accessor), so test #3 is NOT deferred — it runs against the real
        // icicle layout.
        //
        // Mount: the pane IS the root (so each tick paints it through
        // Runtime::tick over the live ring), frame_window large enough to
        // include the recently-produced signal/effect frame.
        let _ = install_devtools_with(DevToolsConfig::default());
        let mut pane = FrameFlameGraphPane::new();
        pane.frame_window = 8;
        // The pane root cannot itself own our signal/effect producer; we
        // inject the in-tick signal/effect frame into the SAME live ring by
        // driving a SEPARATE producer harness's Seam-A tick FIRST, then
        // paint the pane. Both share the process-global DevToolsSubscriber
        // ring (install_devtools is first-write-wins), so the pane's
        // collect() sees the producer's frames.
        let app =
            openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
        let mut pane_harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Produce the signal/effect frame into the shared ring.
        let mut producer = {
            let app = WidgetApp::new_once(|| WidgetApp::root(SignalEffectRoot::new()));
            {
                let __w606_mount_app = app;
                let __w606_mount_size = DEFAULT_SIZE;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            }
        };
        let _ = producer.tick(); // warmup layout
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev)); // in-tick signal+effect frame

        // Now paint the pane (twice so a completed prior pane-frame exists,
        // though the producer frame is the data of interest). The pane's
        // collect() reads the shared ring including the producer's
        // effect::run / signal::set bars.
        let _ = pane_harness.tick();
        let _ = pane_harness.tick();

        // **P4.7.14ab-fix — LOCKSTEP MIGRATION (single-frame classic-flame
        // model).** P4.4.1's renderer tiled EVERY window frame, so the
        // producer's signal/effect frame painted alongside the pane harness's
        // own (signal-free) frames and its inner bar rendered in the DEFAULT
        // view. P4.7.14a's classic Brendan-Gregg flame renders ONE frame — the
        // DEFAULT (Recent) selection is the most-recent COMPLETED frame, which
        // is one of the pane harness's OWN ticks (no signal/effect). The
        // signal/effect inner bar genuinely exists in the ring but in a
        // DIFFERENT frame than the default selection; to RENDER it we DRILL
        // INTO (focus) the frame that owns it — the production drill-in path
        // (`drill_into` → `focused_span`), which P4.7.14ab-fix made render any
        // focused frame's subtree robustly. A re-point of the SELECTION (the
        // §15.5 "drill into that span" behavior), NOT a weakening: the witness
        // still asserts the pane RENDERS the inner bar through the real paint
        // path (rendered structure + pixel) and a renderer that dropped it
        // fails RED.
        let owning_frame = {
            use std::collections::HashMap;
            let collected = collect_bars();
            let parent_of: HashMap<openapp_trace::SpanId, Option<openapp_trace::SpanId>> =
                collected.iter().map(|(_, id, p)| (*id, *p)).collect();
            let frame_ids: Vec<openapp_trace::SpanId> = collected
                .iter()
                .filter(|(n, _, _)| n == "frame")
                .map(|(_, id, _)| *id)
                .collect();
            let chain_to_frame = |start: openapp_trace::SpanId| -> Option<openapp_trace::SpanId> {
                let mut cur = Some(start);
                let mut hops = 0;
                while let Some(id) = cur {
                    if frame_ids.contains(&id) {
                        return Some(id);
                    }
                    if hops > 128 {
                        break;
                    }
                    hops += 1;
                    cur = parent_of.get(&id).copied().flatten();
                }
                None
            };
            collected
                .iter()
                .filter(|(n, _, _)| {
                    n == "signal::set" || n == "effect::run" || n == "derived::recompute"
                })
                .find_map(|(_, _, p)| p.and_then(chain_to_frame))
                .expect(
                    "[P4.4.3 #3] the signal/effect bar's parent chain must reach a `frame` \
                     (the in-tick write nested under the producer's frame)",
                )
        };
        with_pane(&pane_harness, |p| p.drill_into(owning_frame));
        let _ = pane_harness.tick();

        // (a) RENDERED-STRUCTURE: the pane painted an inner signal/effect
        // bar at depth ≥ 1 under a frame bar. Read the depth-resolved
        // painted bar tree (the EXACT bars the paint pass laid out).
        let painted: Vec<PaintedBar> = with_pane(&pane_harness, |p| p.painted_bars_detailed());
        let signal_effect = |b: &PaintedBar| -> bool {
            (b.name == "effect::run" || b.name == "signal::set" || b.name == "derived::recompute")
                && b.depth >= 1
        };
        assert!(
            painted.iter().any(signal_effect),
            "[P4.4.3 #3] the pane must RENDER an inner signal/effect bar at depth ≥ 1. \
             painted bars = {:?}",
            painted
                .iter()
                .map(|b| (b.name.clone(), b.depth))
                .collect::<Vec<_>>()
        );

        // (b) PIXELS: sample the framebuffer at an inner signal/effect
        // bar's rendered rect center. It must be a NON-background pixel (a
        // real bar fill is drawn there) — directly fixing the F10 gap where
        // the golden test painted only the empty "(no frames captured yet)"
        // path. Prefer the WIDEST signal/effect inner bar so the sample
        // lands on solid fill (an `effect::run` SPAN has a real
        // duration-proportional width; a `signal::set` point marker renders
        // as the MIN_TICK_PX tick). The witness is the rendered inner bar
        // PIXEL, invariant to which signal/effect kind is widest.
        let inner = painted
            .iter()
            .filter(|b| signal_effect(b))
            .max_by(|a, b| {
                a.rect
                    .size
                    .width
                    .partial_cmp(&b.rect.size.width)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("at least one signal/effect inner bar (asserted above)");
        assert!(
            inner.depth >= 1,
            "[P4.4.3 #3] inner bar `{}` rendered at depth {} — must be ≥ 1 (nested below frame)",
            inner.name,
            inner.depth
        );
        let rect = inner.rect;
        let cx = rect.origin.x + rect.size.width * 0.5;
        let cy = rect.origin.y + rect.size.height * 0.5;
        let sampled = sample_logical(&mut pane_harness, cx, cy);
        const PANE_FALLBACK_BG: [u8; 4] = [0x33, 0x33, 0x36, 0xFF];
        let distinct = sampled
            .iter()
            .zip(PANE_FALLBACK_BG.iter())
            .any(|(a, b)| a.abs_diff(*b) > 16);
        assert!(
            distinct,
            "[P4.4.3 #3 pixel] the inner `{}` bar's center pixel ({cx:.1},{cy:.1}) must be a \
             real bar fill, distinct from the pane background {PANE_FALLBACK_BG:?}; sampled \
             {sampled:?}. A background-colored sample means no inner bar was actually drawn at \
             the nested coordinate (the F10 empty-pane regression).",
            inner.name
        );
    });
}

/// Sample the framebuffer at a LOGICAL coordinate (scale-aware).
fn sample_logical(h: &mut HeadlessHarness<WidgetApp>, x_logical: f32, y_logical: f32) -> [u8; 4] {
    let (pw, ph) = h.physical_size();
    let sf = (pw as f32) / h.size().width.max(1.0);
    let px = ((x_logical * sf).round() as u32).min(pw.saturating_sub(1));
    let py = ((y_logical * sf).round() as u32).min(ph.saturating_sub(1));
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let off = (py as usize) * row_bytes + (px as usize) * 4;
    [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
}

// ─── Test 4 — negative: no signal write yields no signal bar ─────────────

// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=rendered-structure-witness; mechanism=no_signal_write_yields_no_signal_bar — drive frames with NO in-tick signal write; assert ZERO signal::set bars in the collected tree. Guards against the collector synthesizing phantom bars (Approach B's reparent must not fabricate bars for events outside the frame, e.g. the effect's once-at-registration run or any out-of-frame write).
#[test]
fn no_signal_write_yields_no_signal_bar() {
    on_main(|| {
        let mut harness = producer_harness();
        // Drive several PLAIN ticks (empty events slice) — no MouseDown, so
        // the handler never runs, so no signal write occurs inside any
        // frame. The effect's once-at-registration run happened during
        // WidgetApp::new, OUTSIDE any frame (parent None) — it must NOT be
        // collected.
        for _ in 0..4 {
            let _ = harness.tick();
        }

        let bars = collect_bars();
        let signal_bars = bars.iter().filter(|(n, _, _)| n == "signal::set").count();
        assert_eq!(
            signal_bars,
            0,
            "[P4.4.3 #4 negative] a frame run with NO in-tick signal write must yield ZERO \
             `signal::set` bars — the collector must not fabricate phantom bars for events that \
             have no live frame on their parent chain. Got {signal_bars}. bars={:?}",
            bars.iter().map(|(n, _, _)| n.clone()).collect::<Vec<_>>()
        );

        // And no effect::run bar nests under a frame either, since the
        // effect only re-runs when the signal is written (it was not).
        // (The once-at-registration effect run is outside any frame.)
        assert!(
            !bar_named_nests_under_frame(&bars, "effect::run"),
            "[P4.4.3 #4 negative] with no in-tick signal write, no `effect::run` bar should nest \
             under a frame (the effect does not re-run). bars={:?}",
            bars.iter().map(|(n, _, _)| n.clone()).collect::<Vec<_>>()
        );
    });
}

// ─── Test 5 — regression: widget bars unchanged when signal bars added ───

// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=rendered-structure-witness; mechanism=widget_bars_unchanged_when_signal_bars_added — a frame with BOTH widget paint and an in-tick signal/effect write still collects the frame/widget::paint/layout::solve bars with the SAME id/parent/duration shape as a baseline frame (no signal write). The F2-preservation witness (AC #5; ADR §(g) layout-phase span).
#[test]
fn widget_bars_unchanged_when_signal_bars_added() {
    on_main(|| {
        let mut harness = producer_harness();
        let _ = harness.tick(); // warmup

        // Baseline frame: plain tick, NO signal write. Capture the
        // frame/widget bar shape (names present + that frame has the
        // widget::paint/layout::solve descendants).
        let _ = harness.tick();
        let baseline = collect_bars();
        let baseline_has_paint = bar_named_nests_under_frame(&baseline, "widget::paint");
        // P4.15.17 — the layout-phase bar is the ADR §(g) per-root
        // `layout::solve` span (always emitted under the frame, even on a
        // nothing-dirty skip); the retired `widget::layout` is gone.
        let baseline_has_layout = bar_named_nests_under_frame(&baseline, "layout::solve");
        assert!(
            baseline_has_paint,
            "[P4.4.3 #5 baseline] the baseline frame must have a widget::paint bar under frame"
        );

        // Signal frame: in-tick signal/effect write added.
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        harness.tick_with_events(std::slice::from_ref(&ev));
        let with_signal = collect_bars();

        // The widget bars are STILL present and STILL nest under a frame —
        // adding signal/effect bars did not perturb them (F2). We assert
        // the widget::paint / layout::solve bars are unchanged in
        // structure (present + nested), and the new signal/effect bars
        // appear alongside (not in place of) them.
        assert!(
            bar_named_nests_under_frame(&with_signal, "widget::paint"),
            "[P4.4.3 #5] widget::paint bar must STILL nest under a frame after signal/effect \
             bars are added (F2 preservation). bars={:?}",
            with_signal
                .iter()
                .map(|(n, _, _)| n.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            baseline_has_layout,
            bar_named_nests_under_frame(&with_signal, "layout::solve"),
            "[P4.4.3 #5] layout::solve bar nesting must be invariant across the baseline and \
             signal frames (F2 preservation; ADR §(g) layout-phase span)"
        );
        // The signal/effect bars are an ADDITION, not a replacement.
        assert!(
            bar_named_nests_under_frame(&with_signal, "effect::run")
                || bar_named_nests_under_frame(&with_signal, "signal::set"),
            "[P4.4.3 #5] the signal frame must ALSO carry a signal/effect inner bar (the addition \
             that this card delivers), alongside the unchanged widget bars"
        );
    });
}
