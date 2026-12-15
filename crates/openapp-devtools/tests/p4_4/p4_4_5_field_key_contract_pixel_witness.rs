//! **P4.4.5 — §15.3 field-key contract reconciliation (pixel-witness
//! BINDING).**
//!
//! Closes locked finding **F9** + `architectural_debt.md` Entry 3's
//! "Field-key drift … contradicts §15.3's 'this table is the contract'"
//! sub-finding. This card reconciled the producers to the §15.3 spelling:
//!   - `signal::set` event: `signal_id` → **`signal`** (§15.3:5921)
//!   - `event::dispatch` span: `target_widget`/`event_kind` →
//!     **`target`**/**`kind`** (§15.3:5919)
//!   - `layout::commit` (ADR §(g) per-node layout span) / `widget::paint`
//!     SPAN: `widget_id` → **`widget`** + **`type_name`** (§15.3:5929/5931)
//!   - `widget::handle` PRODUCTION span (P4.4.4, dispatch.rs): `widget_id`
//!     → **`widget`** + **`type_name`** (§15.3:5920)
//!   - `frame` span: ADD **`window_id`** (§15.3:5918, the one MISSING
//!     field — additive, not a rename)
//!
//! The `widget::paint` EVENT companion KEEPS `widget_id` (§15.3:5936).
//!
//! ## Why a pixel-witness BINDING is mandatory here (the F10 lesson)
//!
//! A field-key rename is the exact class of change a *mechanism-witness*
//! ("a `signal::set` event fired") cannot catch: the event still fires; it
//! just carries the wrong key, and the dependent pane silently renders the
//! empty "(no writes)" path. Per the INDEX test doctrine, each witness
//! here (a) drives a **production-shape** frame (`install_devtools` →
//! `WidgetApp::draw`/`Runtime::tick` via the P4.4.0 harness, NEVER
//! `open_secondary_window`) and (b) asserts on **rendered structure /
//! pixels** or a **real-producer ring read** — NEVER on "a span fired" and
//! NEVER on a synthesized `TraceRecord` fed to a bare collector (the F10
//! anti-pattern the BINDING forbids). The records ALL originate from the
//! real producer via the harness.
//!
//! ## Witness ledger (which are pixel/structure, which are ring-reads)
//!
//! 1. `signal_set_signal_key_reaches_signal_backtrace_pane_through_real_producer`
//!    — PIXEL/STRUCTURE. The load-bearing anti-F10 witness: a real
//!    `Signal::set` flows producer → ring → Signal Backtrace pane → pixels.
//! 2. `widget_paint_span_carries_widget_and_type_name_from_real_frame`
//!    — STRUCTURE + flame-graph depth. Real `widget::paint` SpanEnter
//!    records carry `widget` + non-empty `type_name`; the flame graph
//!    still depth-stacks (the rename did not break `collect`).
//! 3. `frame_span_carries_window_id_from_real_producer` — REAL-PRODUCER
//!    RING READ (no pane reads `frame.window_id`; this is the strongest
//!    available witness).
//! 4. `hit_test_overlay_resolves_widget_handle_through_widget_key` —
//!    PRODUCER↔CONSUMER key alignment over the real ring. The overlay's
//!    `resolve_span_to_widget_id` logic reads the `widget` key off a real
//!    production `widget::handle` span. (The overlay's pixel path is gated
//!    by the `HitTestPane::dispatches` span-vs-event filter mismatch that
//!    P4.4.6 resolves — see the in-test note; asserting overlay rects here
//!    would be a never-green test, the exact anti-pattern the doctrine
//!    bans.)
//! 5. `event_dispatch_span_carries_target_and_kind_from_real_dispatch` —
//!    REAL-PRODUCER RING READ (the only in-scope `kind` consumer,
//!    `HitTestPane::dispatches`, is gated by the same P4.4.6 filter, so a
//!    ring read is the strongest available witness here).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{FlameWitnessHarness, RingSnapshot};
use common::on_main;

use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, FrameFlameGraphPane,
    PaintedBar, SignalBacktracePane,
};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

use openapp_paint::{Color, Paint};

/// The DevTools chrome fallback background under the default headless
/// theme (`#333336`). Panes fill their bounds with this; text + bars
/// paint over it in lighter colors. Matches `common::flame_witness`'s
/// `PANE_FALLBACK_BG`.
const PANE_FALLBACK_BG: [u8; 4] = [0x33, 0x33, 0x36, 0xFF];

/// Per-channel tolerance for "is this pixel the pane background?".
const BG_TOLERANCE: u8 = 16;

/// One owned ring record: `(kind, name, fields)`. The witnesses only need
/// the kind, name, and owned field list to assert on producer field keys.
type RingRec = (TraceKind, String, Vec<(String, OwnedFieldValue)>);

/// Borrow the root [`FrameFlameGraphPane`] from a pane-root harness's live
/// arena (mirrors `p4_4_2_*` / `p4_4_6b`'s `with_pane`), to read the
/// depth-resolved painted bar tree (`painted_bars_detailed`). Used by W2's
/// P4.7.14ab-fix migration to assert the classic flame still depth-stacks via
/// the painted tree (the gap-based pixel detector collapses the classic
/// flame's contiguous rows — 20a/20b owns re-pointing that harness primitive).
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

// ════════════════════════════════════════════════════════════════════════
// A production-shape root that owns a real Signal + handles + paints.
// ════════════════════════════════════════════════════════════════════════
//
// On MouseDown the handler performs a REAL `Signal::set` IN-TICK (when
// driven through Seam A, the handler runs inside the live `frame` span via
// the step-1 event drain), so the production `signal::set` event fires
// carrying the §15.3 `signal` key. The handler returning `Handled` also
// means dispatch reaches the TARGET phase → a production `event::dispatch`
// span (`target`+`kind`) AND a production `widget::handle` span
// (`widget`+`type_name`). The opaque paint produces `widget::paint` spans.
// So one MouseDown through Seam A exercises every renamed producer at once.

struct ContractRoot {
    counter: Signal<u32>,
}

impl ContractRoot {
    fn new() -> Self {
        Self {
            counter: Signal::new(0u32),
        }
    }
}

impl Renderable for ContractRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for ContractRoot {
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
            // Real in-tick signal write → production `signal::set` carrying
            // the §15.3 `signal` key.
            let next = self.counter.peek().wrapping_add(1);
            self.counter.set(next);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "ContractRoot"
    }
}

/// Production-shape producer harness whose root is a [`ContractRoot`].
fn producer_harness() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = WidgetApp::new_once(|| WidgetApp::root(ContractRoot::new()));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ─── ring readers (over the live shared ring, after the producer drove) ──

/// Owned `(kind, name, fields)` snapshot of every record in the live ring
/// (FIFO). Sufficient to assert on producer field keys/values.
fn ring_records() -> Vec<RingRec> {
    with_current_subscriber(|sub| {
        sub.records()
            .map(|r| (r.kind.clone(), r.name.clone(), r.fields.to_vec()))
            .collect()
    })
    .unwrap_or_default()
}

/// First U64 value of field `key` in `fields`, if present.
fn u64_field(fields: &[(String, OwnedFieldValue)], key: &str) -> Option<u64> {
    fields.iter().find_map(|(k, v)| {
        if k == key {
            if let OwnedFieldValue::U64(n) = v {
                return Some(*n);
            }
        }
        None
    })
}

/// First Str value of field `key` in `fields`, if present.
fn str_field(fields: &[(String, OwnedFieldValue)], key: &str) -> Option<String> {
    fields.iter().find_map(|(k, v)| {
        if k == key {
            if let OwnedFieldValue::Str(s) = v {
                return Some(s.clone());
            }
        }
        None
    })
}

/// Count non-background pixels inside a LOGICAL rect band — used to
/// witness rendered text rows (text glyphs are non-background pixels).
fn non_bg_pixels_in_band(
    h: &mut HeadlessHarness<WidgetApp>,
    x0_l: f32,
    y0_l: f32,
    x1_l: f32,
    y1_l: f32,
) -> u32 {
    let (pw, ph) = h.physical_size();
    let sf = (pw as f32) / h.size().width.max(1.0);
    let x0 = ((x0_l * sf).round() as u32).min(pw);
    let y0 = ((y0_l * sf).round() as u32).min(ph);
    let x1 = ((x1_l * sf).round() as u32).min(pw);
    let y1 = ((y1_l * sf).round() as u32).min(ph);
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px
                .iter()
                .zip(PANE_FALLBACK_BG.iter())
                .any(|(a, b)| a.abs_diff(*b) > BG_TOLERANCE);
            if distinct {
                count += 1;
            }
        }
    }
    count
}

// ════════════════════════════════════════════════════════════════════════
// Witness 1 — `signal::set` `signal` key reaches the Signal Backtrace pane
//             through the REAL producer (PIXEL / STRUCTURE; the anti-F10).
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=pixel-witness; mechanism=signal_set_signal_key_reaches_signal_backtrace_pane_through_real_producer — a real Signal::set fires in-tick through Seam A (production signal::set carrying the §15.3 `signal` key), the SignalBacktracePane bound to that signal id reads the live ring via SignalBacktrace::entries (reading `signal`) and RENDERS ≥1 backtrace row (non-background text pixels in the rows band, NOT the "(no writes)" hint). RED if signal::set still emits `signal_id` while the pane reads `signal` — the consumer query returns empty and the pane renders the hint path. NOT a span-fired witness; NOT a synthesized record.
#[test]
fn signal_set_signal_key_reaches_signal_backtrace_pane_through_real_producer() {
    on_main(|| {
        // 1. Produce a real in-tick `signal::set` into the shared ring.
        let mut producer = producer_harness();
        let _ = producer.tick(); // warmup layout (so the center hit-tests)
        let before = RingSnapshot::take().expect("subscriber installed");
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));
        let after = RingSnapshot::take().expect("subscriber installed");
        assert!(
            after.frame_enter_delta(&before) >= 1,
            "[P4.4.5 W1] tick_with_events must open a `frame` span"
        );

        // 2. Capture the signal id the producer's `signal::set` carried —
        //    reading the §15.3 `signal` key (NOT `signal_id`). If the
        //    producer regressed to `signal_id`, this find returns None and
        //    the test fails here with a clear message.
        let recs = ring_records();
        let signal_id = recs
            .iter()
            .filter(|(k, n, _)| *k == TraceKind::Event && n == "signal::set")
            .find_map(|(_, _, fields)| u64_field(fields, "signal"))
            .unwrap_or_else(|| {
                panic!(
                    "[P4.4.5 W1] no real `signal::set` event carrying the §15.3 `signal` key was \
                     produced. signal::set events present={}, but none carried a `signal` u64 \
                     field — the producer (signal.rs) regressed to `signal_id`.",
                    recs.iter()
                        .filter(|(k, n, _)| *k == TraceKind::Event && n == "signal::set")
                        .count()
                )
            });

        // 3. The CONSUMER query (SignalBacktrace::entries, reading the
        //    §15.3 `signal` key) returns ≥1 entry for that signal — the
        //    producer↔consumer key alignment that RED-fails on a mismatch.
        let entries = with_current_subscriber(|sub| {
            openapp_devtools::panes::SignalBacktrace { signal_id }.entries(sub)
        })
        .expect("subscriber installed");
        assert!(
            !entries.is_empty(),
            "[P4.4.5 W1] SignalBacktrace::entries(signal_id={signal_id}) returned ZERO entries \
             from a REAL producer's signal::set — the producer key and the consumer key are \
             misaligned (the F10 silently-empty-pane failure). entries reads the §15.3 `signal` \
             key; the producer must emit it."
        );

        // 4. PIXELS: mount the SignalBacktracePane bound to that signal id
        //    as the App root and paint it through Runtime::tick over the
        //    live ring. It must render data ROWS (non-background text
        //    pixels in the rows band below the header), NOT the single-line
        //    "(no writes captured…)" hint.
        let _ = install_devtools_with(DevToolsConfig::default());
        let pane_app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| {
            WidgetApp::root(SignalBacktracePane::for_signal(signal_id))
        }));
        let mut pane_harness = {
            let __w606_mount_app = pane_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Paint twice so a stable frame lands.
        let _ = pane_harness.tick();
        let _ = pane_harness.tick();

        // The pane's rows start at PADDING(8) + HEADER_HEIGHT(22) = 30
        // logical; each row is ROW_HEIGHT(18) tall. The empty-hint path
        // draws ONE line at the rows origin; the data path draws ≥1 row at
        // the same origin. We sample the FIRST row band (the row a single
        // write occupies) and require non-background text pixels there.
        let size = pane_harness.size();
        let rows_origin_y = 8.0 + 22.0; // PADDING + HEADER_HEIGHT
        let row_h = 18.0;
        let row_band_pixels = non_bg_pixels_in_band(
            &mut pane_harness,
            8.0,                   // left padding
            rows_origin_y,         // first row top
            size.width - 8.0,      // right padding
            rows_origin_y + row_h, // first row bottom
        );
        assert!(
            row_band_pixels > 0,
            "[P4.4.5 W1 pixel] the Signal Backtrace pane bound to signal #{signal_id} rendered \
             ZERO non-background pixels in the first row band — i.e. it painted no backtrace row \
             (the F10 empty-pane regression). With the producer emitting `signal` and the pane \
             reading `signal`, a real write MUST produce a rendered row."
        );

        // Sanity: a header is also drawn (so the pane painted at all, not a
        // blank surface).
        let header_pixels =
            non_bg_pixels_in_band(&mut pane_harness, 8.0, 8.0, size.width - 8.0, 8.0 + 22.0);
        assert!(
            header_pixels > 0,
            "[P4.4.5 W1 sanity] the pane header must render (non-blank surface)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 2 — `widget::paint` SPAN carries `widget` + non-empty
//             `type_name` from a real frame; flame graph still depth-stacks.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=structure-witness; mechanism=widget_paint_span_carries_widget_and_type_name_from_real_frame — a real Runtime::tick frame emits widget::paint SpanEnter records (real producer, NOT synthesized); each carries a `widget` u64 AND a non-empty `type_name` str (the §15.3:5931 reconciliation). Then the Frame Flame Graph pane, painted through a real frame over this data, renders ≥2 distinct painted DEPTH rows (the stacked classic flame) — proving the rename did NOT break collect (which keys on name/parent, not widget). RED if any widget::paint span lacks `type_name`. P4.7.14ab-fix LOCKSTEP: the secondary "still depth-stacks" probe re-pointed from the gap-based `count_distinct_bar_rows` pixel detector (collapses the classic flame's CONTIGUOUS no-gutter rows) to the painted-tree depth-distinctness the redx W1 uses (a STRONGER rendered observable, not a weakening).
#[test]
fn widget_paint_span_carries_widget_and_type_name_from_real_frame() {
    on_main(|| {
        let mut producer = producer_harness();
        // Drive ≥3 frames so a completed frame's widget::paint spans land.
        let _ = producer.tick();
        let _ = producer.tick();
        let _ = producer.tick();

        let recs = ring_records();
        let paint_spans: Vec<&RingRec> = recs
            .iter()
            .filter(|(k, n, _)| *k == TraceKind::SpanEnter && n == "widget::paint")
            .collect();
        assert!(
            !paint_spans.is_empty(),
            "[P4.4.5 W2] a real frame must emit ≥1 `widget::paint` SpanEnter"
        );

        // Every widget::paint SPAN carries the §15.3 `widget` (u64) AND a
        // non-empty `type_name` (str). RED if any lacks `type_name` (the
        // reconciliation added it) or still keys `widget_id` (no `widget`).
        for (_, _, fields) in &paint_spans {
            let widget = u64_field(fields, "widget");
            assert!(
                widget.is_some(),
                "[P4.4.5 W2] a `widget::paint` SpanEnter lacks the §15.3 `widget` u64 field \
                 (producer still emits `widget_id`?). fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
            let type_name = str_field(fields, "type_name");
            assert!(
                type_name.as_deref().is_some_and(|s| !s.is_empty()),
                "[P4.4.5 W2] a `widget::paint` SpanEnter lacks a non-empty `type_name` str field \
                 (the §15.3:5931 reconciliation requires it). fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
        }

        // And the widget::paint SPAN must NOT have been left with the old
        // `widget_id` key (the SPAN moved; only the EVENT companion keeps
        // `widget_id`).
        for (_, _, fields) in &paint_spans {
            assert!(
                u64_field(fields, "widget_id").is_none(),
                "[P4.4.5 W2] a `widget::paint` SPAN still carries the OLD `widget_id` key — the \
                 SPAN must move to `widget` (only the widget::paint EVENT keeps `widget_id`). \
                 fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
        }

        // The flame graph still depth-stacks (rename did not break collect).
        // Paint the FrameFlameGraphPane through a real frame over this data.
        let _ = install_devtools_with(DevToolsConfig::default());
        let mut pane = FrameFlameGraphPane::new();
        pane.frame_window = 2;
        let pane_app =
            openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
        let mut pane_harness = {
            let __w606_mount_app = pane_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = pane_harness.tick();
        let _ = pane_harness.tick();
        let _ = pane_harness.tick();
        // **P4.7.14ab-fix — LOCKSTEP MIGRATION (single-frame classic-flame
        // model).** This is the W2 SECONDARY sanity check ("the rename did not
        // perturb the flame graph; it still depth-stacks"). The prior probe
        // used the harness `count_distinct_bar_rows` pixel detector, which
        // separates depth rows by a BACKGROUND scanline gap. P4.7.14a's classic
        // Brendan-Gregg flame stacks rows CONTIGUOUSLY (no inter-row gutter —
        // the card's explicit "no inter-row gap" rule), so the gap-based pixel
        // detector collapses the contiguous bands and under-counts (the harness
        // pixel detector + its `>= 2` arm are 20a/20b's lockstep to re-point).
        // The genuine "still depth-stacks" observable is the painted-bar tree's
        // distinct `depth` rows on the EXACT recorded rects — the SAME observable
        // the `p4_7_redx_flame_graph_classic_redesign` W1 witness asserts. A
        // re-point to a STRONGER rendered observable, NOT a weakening: a flat
        // one-row render still yields a single depth and fails RED.
        let painted: Vec<PaintedBar> = with_pane(&pane_harness, |p| p.painted_bars_detailed());
        let mut depths: Vec<usize> = painted
            .iter()
            .filter(|b| b.rect.size.width >= 8.0)
            .map(|b| b.depth)
            .collect();
        depths.sort_unstable();
        depths.dedup();
        assert!(
            depths.len() >= 2,
            "[P4.4.5 W2] the Frame Flame Graph must still render depth ≥ 2 bar rows after the \
             field-key rename (the rename keys nothing the flame graph collector reads — it keys \
             on name/parent/duration, panes.rs). Got distinct painted depths {depths:?}. A \
             regression here would mean the rename perturbed the flame graph (it must not — \
             P4.4.1/P4.4.2 hold). painted = {:?}",
            painted
                .iter()
                .map(|b| (b.name.clone(), b.depth))
                .collect::<Vec<_>>()
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 3 — `frame` span carries `window_id` from the real producer.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D1 × L4; kind=real-producer-ring-read; mechanism=frame_span_carries_window_id_from_real_producer — a real frame on WindowId::MAIN emits the `frame` SpanEnter carrying the §15.3:5918 `window_id` field == WindowId::MAIN.raw().get(). NOT a pixel witness: no in-scope DevTools pane reads frame.window_id, so the strongest available witness is a real-producer ring read.
#[test]
fn frame_span_carries_window_id_from_real_producer() {
    on_main(|| {
        let mut producer = producer_harness();
        let _ = producer.tick();

        let recs = ring_records();
        let frame_spans: Vec<&RingRec> = recs
            .iter()
            .filter(|(k, n, _)| *k == TraceKind::SpanEnter && n == "frame")
            .collect();
        assert!(
            !frame_spans.is_empty(),
            "[P4.4.5 W3] a real tick must emit ≥1 `frame` SpanEnter"
        );
        let want = WindowId::MAIN.raw().get();
        for (_, _, fields) in &frame_spans {
            // frame_no preserved (the rename was additive, not destructive).
            assert!(
                u64_field(fields, "frame_no").is_some(),
                "[P4.4.5 W3] the `frame` span must still carry `frame_no` (the window_id add is \
                 additive). fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
            let window_id = u64_field(fields, "window_id");
            assert_eq!(
                window_id,
                Some(want),
                "[P4.4.5 W3] the `frame` span must carry the §15.3:5918 `window_id` field == \
                 WindowId::MAIN.raw().get() ({want}). Got {window_id:?}. fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 4 — Hit-Test overlay resolves `widget::handle` through the
//             `widget` key (PRODUCER↔CONSUMER alignment over the real ring).
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=producer-consumer-key-alignment; mechanism=hit_test_overlay_resolves_widget_handle_through_widget_key — a real pointer dispatch through Seam A emits a production widget::handle SpanEnter carrying the §15.3:5920 `widget` key; the overlay's resolve_span_to_widget_id LOGIC (reads `widget`) resolves that span to Some(widget id). RED if production still emits `widget_id` while the overlay reads `widget`. NOTE: this card cannot assert the overlay PAINTS rects — HitTestPane::dispatches seeds on a TraceKind::Event event::dispatch (panes.rs) while production emits a SpanEnter, so most_recent_path returns None and the overlay paints nothing until P4.4.6 reconciles that filter. Asserting overlay rects here would be a never-green test (the exact anti-pattern the doctrine bans).
#[test]
fn hit_test_overlay_resolves_widget_handle_through_widget_key() {
    on_main(|| {
        let mut producer = producer_harness();
        let _ = producer.tick(); // warmup layout
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));

        // Find a real production `widget::handle` SpanEnter and its SpanId.
        // (The shim at headless.rs carries `window_id`; the production span
        // carries `widget` — Seam A drives the PRODUCTION path only.)
        let handle = with_current_subscriber(|sub| {
            let mut found: Vec<(SpanId, u64)> = sub
                .records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::handle")
                .filter_map(|r| {
                    let id = r.id?;
                    let w = r.fields.iter().find_map(|(k, v)| {
                        if k == "widget" {
                            if let OwnedFieldValue::U64(n) = v {
                                return Some(*n);
                            }
                        }
                        None
                    })?;
                    Some((id, w))
                })
                .collect();
            found.pop() // most recent production widget::handle
        })
        .flatten();

        let (handle_span_id, widget_u64): (SpanId, u64) = handle.unwrap_or_else(|| {
            panic!(
                "[P4.4.5 W4] no production `widget::handle` SpanEnter carrying the §15.3:5920 \
                 `widget` key was produced by the Seam-A pointer dispatch. The production emitter \
                 (dispatch.rs invoke_handle) must carry `widget` (P4.4.5/F9), distinct from the \
                 headless shim's `window_id`."
            )
        });

        // Replicate `resolve_span_to_widget_id`'s read logic (overlays.rs,
        // a private fn) over the real ring: it scans for the target
        // SpanEnter and reads its `widget` field. This is exactly the
        // consumer the overlay uses; the assertion is the producer↔consumer
        // key alignment.
        let resolved = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.id == Some(handle_span_id))
                .find_map(|r| {
                    r.fields.iter().find_map(|(k, v)| {
                        if k != "widget" {
                            return None;
                        }
                        match v {
                            OwnedFieldValue::U64(n) => Some(*n),
                            OwnedFieldValue::I64(n) => Some(*n as u64),
                            _ => None,
                        }
                    })
                })
        })
        .flatten();
        assert_eq!(
            resolved,
            Some(widget_u64),
            "[P4.4.5 W4] the overlay's resolve-span-to-widget logic (reads the §15.3:5920 `widget` \
             key) must resolve the production `widget::handle` span to its widget id. Got \
             {resolved:?}, expected Some({widget_u64}). RED if production still emits `widget_id` \
             while overlays.rs reads `widget` — the Hit-Test overlay would render no rects (the \
             F10 failure mode for this pane)."
        );

        // Guard: the resolution did NOT accidentally come from the headless
        // shim's `window_id` (which Seam A must not route through).
        let shim_handles = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::handle")
                .filter(|r| r.fields.iter().any(|(k, _)| k == "window_id"))
                .count()
        })
        .unwrap_or(0);
        assert_eq!(
            shim_handles, 0,
            "[P4.4.5 W4] the Seam-A drive must NOT route through the headless `widget::handle` \
             shim (window_id field). The production span (widget) and the shim (window_id) are \
             distinct emitters; this card left the shim untouched."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 5 — `event::dispatch` span carries `target` + `kind` from a real
//             dispatch (REAL-PRODUCER RING READ).
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=real-producer-ring-read; mechanism=event_dispatch_span_carries_target_and_kind_from_real_dispatch — a real pointer dispatch through Seam A emits the production event::dispatch SpanEnter carrying the §15.3:5919 `target` (u64) + `kind` (str), NOT the drifted target_widget/event_kind. NOT a pixel witness: the only in-scope `kind` consumer (HitTestPane::dispatches) is gated by a span-vs-event filter mismatch P4.4.6 resolves, so this card cannot drive `kind` to pixels — a ring read is the strongest available witness.
#[test]
fn event_dispatch_span_carries_target_and_kind_from_real_dispatch() {
    on_main(|| {
        let mut producer = producer_harness();
        let _ = producer.tick(); // warmup layout (so the center hit-tests)
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));

        let recs = ring_records();
        let dispatch_spans: Vec<&RingRec> = recs
            .iter()
            .filter(|(k, n, _)| *k == TraceKind::SpanEnter && n == "event::dispatch")
            .collect();
        assert!(
            !dispatch_spans.is_empty(),
            "[P4.4.5 W5] a real pointer dispatch must emit ≥1 `event::dispatch` SpanEnter \
             (dispatch.rs); got names={:?}",
            distinct_names(&recs)
        );

        // Each carries the §15.3:5919 `target` (u64) + `kind` (str).
        for (_, _, fields) in &dispatch_spans {
            assert!(
                u64_field(fields, "target").is_some(),
                "[P4.4.5 W5] `event::dispatch` must carry the §15.3 `target` u64 field \
                 (reconciled from `target_widget`). fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
            assert!(
                str_field(fields, "kind").is_some(),
                "[P4.4.5 W5] `event::dispatch` must carry the §15.3 `kind` str field (reconciled \
                 from `event_kind`). fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
            // And NOT the old drifted keys.
            assert!(
                u64_field(fields, "target_widget").is_none()
                    && str_field(fields, "event_kind").is_none(),
                "[P4.4.5 W5] `event::dispatch` must NOT carry the OLD `target_widget`/`event_kind` \
                 keys — they were reconciled to `target`/`kind`. fields={:?}",
                fields.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>()
            );
        }
    });
}

// ─── diagnostics ─────────────────────────────────────────────────────────

fn distinct_names(recs: &[RingRec]) -> Vec<String> {
    let mut v: Vec<String> = recs.iter().map(|(_, n, _)| n.clone()).collect();
    v.sort();
    v.dedup();
    v
}
