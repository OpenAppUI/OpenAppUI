//! P4.7.4 — AP#15 RED pixel-witness: the **Repaint Chain** pane must
//! surface the preceding `signal::set` writes that drove a repaint
//! (ARCH §15.5, live L6081 — "Click any `widget::paint` span → walk its
//! parent chain → see the `effect::run` or `event::dispatch` ancestor
//! that started the cascade → **see the `signal::set` events emitted
//! before it**").
//!
//! # The card this proves (P4.7.4, AC-2 — the production-realizable arm)
//!
//! P4.7.4 adds, to `RepaintChainPaneWidget`, a DISTINCT preceding-writes
//! section: a labeled block (below the ancestor-chain rows) listing the
//! `signal::set` writes emitted before the cascade root — NOT the
//! per-ancestor `" -> signal#N (root cause)"` tag the HEAD walker appends
//! inline. Today the pane (`repaint_chain.rs`) renders ONLY:
//!   - the header paragraph,
//!   - the "(auto) — showing most-recent widget::paint span" subheader,
//!   - one row per `ChainAncestor` (with the inline `signal#N` tag when
//!     that ancestor itself emitted a write),
//!   - an optional "(... N more ancestors not shown)" footer.
//!     There is NO separate preceding-writes section. The whole region BELOW
//!     the painted chain rows is bare pane background.
//!
//! # Why this is a PIXEL WITNESS, not a mechanism witness
//!
//! The conformance-floor guards for this card are SOURCE-PRESENCE
//! (`arch_s15_c7_repaint_chain_surfaces_signal_sets_before_cascade_root`,
//! `…-panes.rs:152`) and a SYNTHESIZED-record behavioral terminus test
//! (`arch_s15_c13_repaint_chain_recognizes_effect_run_cascade_root`,
//! `…window-views_2.rs:326`, which feeds hand-built `on_trace` records).
//! Per the Phase-4.4 pixel-witness BINDING those are the FLOOR, not the
//! acceptance PROOF: a token in source or a synthesized-record unit test
//! can pass while the user-visible pane still paints nothing new.
//!
//! This witness sits ABOVE them. It (a) drives a PRODUCTION-SHAPE frame
//! (`install_devtools → WidgetApp::draw → Runtime::tick` via
//! `HeadlessHarness`, the same proven shape as the P4.4.6b seam —
//! NEVER `open_secondary_window`), producing a real `frame` whose ring
//! carries a real in-paint `signal::set` event AND a real `widget::paint`
//! span; then (b) paints the real `RepaintChainPaneWidget` over the SAME
//! shared ring through the production runtime walk; then (c) asserts a
//! RENDERED-OUTPUT fact: a non-background fill is painted in the region
//! BELOW the ancestor-chain rows — the preceding-writes section. It reads
//! the per-pane `widget::paint` companion-Event `fill_pixel_count` the
//! runtime measured (so "the pane drew real pixels" is a measured fact,
//! not an inference) and samples the framebuffer in the preceding-writes
//! band to prove the fill is THERE (distinct from the chrome-fallback
//! background), not merely "somewhere on the pane".
//!
//! # Why RED at HEAD (the documented spec-gap, finding C7)
//!
//! At HEAD `repaint_chain.rs` renders no preceding-writes section: the
//! band below the last chain row is filled only with the pane's
//! chrome-fallback background (`resolve_chrome_paint` →
//! `DEVTOOLS_FALLBACK_BG` = #333336 under the default `root_default`
//! theme, == `PANE_FALLBACK_BG`). So the sampled band is background ⇒ the
//! assertion FAILS. It goes GREEN only when the pane paints the distinct
//! preceding-writes list §15.5 mandates — it cannot pass while the
//! user-visible pane still shows only the inline `signal#N` tag.
//!
//! # Scope note — why this witnesses AC-2 and not AC-1/AC-3
//!
//! AC-1 (cascade-root terminus) and AC-3 (`derived::recompute` link)
//! describe a `frame → effect::run/derived::recompute → widget::paint`
//! parent-chain nesting. In the production tick that nesting CANNOT
//! occur: `effect::run` / `derived::recompute` spans are emitted during
//! step-4 `flush_signals` and `event::dispatch` during step-1 dispatch —
//! all SIBLINGS of `paint::pass` under `frame`, opened and closed BEFORE
//! `paint_subtree` opens any `widget::paint` span (runtime.rs:6453/6470,
//! :7192). A `widget::paint` span's literal parent chain is therefore
//! always `widget::paint → paint::pass → frame`, never through a cascade
//! root — exactly what the card's own §3 Step-1 reconciliation states for
//! the CrossPaneRoot fixture, and what P4.4.6b SC-7 (`:1013`) pins by
//! asserting the chain still reaches `frame`. The C13-views2 terminus
//! guard only passes because it SYNTHESIZES the nesting via `on_trace`.
//! A production-shape PIXEL witness of AC-1/AC-3 is thus not physically
//! realizable through the literal-parent walk; AC-2 (the preceding-writes
//! list) is the production-realizable rendered fact, so it is the
//! acceptance proof this file delivers. (See the verifier notes for the
//! card-soundness flag on AC-1/AC-3.)

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{FlameWitnessHarness, BG_TOLERANCE, PANE_FALLBACK_BG};
use common::on_main;

use openapp_devtools::panes::{ChainAncestor, DirtyDiff};
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, RepaintChainPaneWidget,
};
use openapp_geo::WidgetId;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use std::num::NonZeroU64;

// ════════════════════════════════════════════════════════════════════════
//  A minimal production-shape inspected root that lands a real
//  `signal::set` (parented to its live `widget::paint` span) + a real
//  `widget::paint` span in the shared ring — the §15.5 "unwanted relayout
//  source" shape, the same drive shape as the P4.4.6b `CrossPaneRoot`.
// ════════════════════════════════════════════════════════════════════════

struct PaintWritesRoot {
    /// Written DURING `paint()` (peek+set, no subscription → no feedback
    /// loop). Its `signal::set` Event parents to the live `widget::paint`
    /// span, so the write is on the painted frame's chain — a real
    /// preceding write for the repaint.
    dirty_src: Signal<u32>,
}

impl PaintWritesRoot {
    fn new() -> Self {
        Self {
            dirty_src: Signal::new(0u32),
        }
    }
    fn bump(&self) {
        let next = self.dirty_src.peek().wrapping_add(1);
        self.dirty_src.set(next);
    }
}

impl Renderable for PaintWritesRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Write the dirty-source signal DURING paint — the `signal::set`
        // Event's parent is the live `widget::paint` span (on the frame
        // chain). Also fill so the paint pass has real work.
        self.bump();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for PaintWritesRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PaintWritesRoot"
    }
}

const REPAINT_CHAIN_PANE: &str = "RepaintChainPaneWidget";

/// Pane layout constants — kept in sync with
/// `crates/openapp-devtools/src/inner/panes_widget/repaint_chain.rs`
/// (`HEADER_HEIGHT` = 22, `SUBHEADER_HEIGHT` = 20, `ROW_HEIGHT` = 20,
/// `PADDING` = 8). The rows region begins at
/// `bounds.origin.y + PADDING + HEADER_HEIGHT + SUBHEADER_HEIGHT`. We use
/// these only to locate the BAND below the rendered chain rows — the
/// region where the preceding-writes section MUST paint and where today
/// only bare pane background exists.
const PADDING: f32 = 8.0;
const HEADER_HEIGHT: f32 = 22.0;
const SUBHEADER_HEIGHT: f32 = 20.0;
const ROW_HEIGHT: f32 = 20.0;

/// Sample the framebuffer at a LOGICAL coordinate (scale-aware) — mirrors
/// P4.4.6b SC-3's `sample_logical`.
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

/// True iff `sampled` differs from the pane fallback background by more
/// than `BG_TOLERANCE` on any channel (a real fill, not bare bg).
fn is_real_fill(sampled: [u8; 4]) -> bool {
    sampled
        .iter()
        .zip(PANE_FALLBACK_BG.iter())
        .any(|(a, b)| a.abs_diff(*b) > BG_TOLERANCE)
}

/// Sum of the `fill_pixel_count` the runtime attributed to the
/// `RepaintChainPaneWidget` paint body over the records since `baseline`
/// (the p4_7_0 companion-Event pattern). Proves the pane actually drew
/// pixels through the production runtime walk (not merely "was walked").
fn repaint_chain_fill_since(harness: &HeadlessHarness<WidgetApp>, baseline: usize) -> u64 {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .filter_map(|r| {
                let wid = r.fields.iter().find_map(|(k, v)| {
                    if k == "widget_id" {
                        if let OwnedFieldValue::U64(n) = v {
                            return NonZeroU64::new(*n);
                        }
                    }
                    None
                })?;
                let fill = r
                    .fields
                    .iter()
                    .find_map(|(k, v)| {
                        if k == "fill_pixel_count" {
                            if let OwnedFieldValue::U64(n) = v {
                                return Some(*n);
                            }
                        }
                        None
                    })
                    .unwrap_or(0);
                let w = arena.get(WidgetId::from_raw(wid))?;
                (w.type_name() == REPAINT_CHAIN_PANE).then_some(fill)
            })
            .sum()
    })
    .unwrap_or(0)
}

// AP#15 RED pixel-witness for P4.7.4 (AC-2). RED at HEAD: the
// RepaintChainPaneWidget renders no distinct preceding-writes section —
// the band below the painted ancestor-chain rows is bare chrome-fallback
// background (#333336). GREEN only when the pane paints the §15.5 list of
// `signal::set` writes emitted before the cascade root.
#[test]
fn repaint_chain_pane_renders_preceding_signal_set_writes() {
    on_main(|| {
        // ─── (1) PRODUCER: drive a production-shape frame that lands a
        //     real `signal::set` (parented to widget::paint) + a real
        //     `widget::paint` span in the SHARED ring. Two ticks so a
        //     completed frame exists before we read it.
        let _ = install_devtools_with(DevToolsConfig::default());
        let producer_app = WidgetApp::new(|| WidgetApp::root(PaintWritesRoot::new()));
        let mut producer: HeadlessHarness<WidgetApp> = {
            let __w606_mount_app = producer_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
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
        // Drive via Seam A's in-tick event drain so the frame is fully
        // production-shape (matches P4.4.6b). The handler Ignores; the
        // load-bearing write is the in-paint `dirty_src` set.
        producer.tick_with_events(std::slice::from_ref(&ev));
        let _ = producer.tick();

        // Sanity: the drive populated the ring with the data the pane
        // consumes (a paint span whose chain carries a signal write).
        // This is a non-vacuity guard — NOT the acceptance assertion.
        let (target, chain): (Option<SpanId>, Vec<ChainAncestor>) =
            with_current_subscriber(|sub| {
                let t = DirtyDiff.most_recent_paint_span(sub);
                let c = t
                    .map(|t| DirtyDiff.walk_ancestors(sub, t))
                    .unwrap_or_default();
                (t, c)
            })
            .unwrap_or((None, Vec::new()));
        assert!(
            target.is_some(),
            "[P4.7.4 non-vacuity] the production drive must land a widget::paint span in the \
             shared ring (the pane's auto-show target). Got none — the harness/drive is broken."
        );
        assert!(
            chain.iter().any(|a| a.signal_id.is_some()),
            "[P4.7.4 non-vacuity] the production drive must land a `signal::set` write parented to \
             a span on the painted chain (the preceding write the §15.5 list must surface). \
             chain = {:?}",
            chain
                .iter()
                .map(|a| (a.name.clone(), a.signal_id))
                .collect::<Vec<_>>()
        );

        // ─── (2) RENDER: paint the real RepaintChainPaneWidget over the
        //     SAME shared ring through the PRODUCTION runtime walk
        //     (App::draw → Runtime::layout → Runtime::paint →
        //     paint_subtree). Two ticks: layout-then-paint commit.
        let pane_app = openapp_devtools::in_instrument_palette(WidgetApp::new(|| {
            WidgetApp::root(RepaintChainPaneWidget::new())
        }));
        let mut pane_harness: HeadlessHarness<WidgetApp> = {
            let __w606_mount_app = pane_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = pane_harness.tick();
        let baseline = with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);
        let _ = pane_harness.tick();

        // The pane drew real pixels through the runtime (measured) — a
        // floor that makes the band sample below meaningful (a blank pane
        // would make a "band is background" pass vacuous).
        let pane_fill = repaint_chain_fill_since(&pane_harness, baseline);
        assert!(
            pane_fill >= 1,
            "[P4.7.4 non-vacuity] the RepaintChainPaneWidget must paint real pixels through the \
             production runtime walk; runtime-measured fill_pixel_count was {pane_fill}. A zero \
             fill means the pane never rendered (harness broken), masking the real RED reason."
        );

        // ─── (3) ACCEPTANCE: the preceding-writes section must paint in
        //     the band BELOW the ancestor-chain rows. Compute that band
        //     from the pane bounds + the rendered chain length, then
        //     sample several rows within it. At HEAD the pane paints
        //     nothing there ⇒ every sample is the chrome-fallback bg ⇒
        //     RED. The section's text/fill (signal ids of the preceding
        //     writes) goes GREEN.
        let pane_size = pane_harness.size();
        // The chain region starts here and runs `chain_rows` rows tall;
        // the preceding-writes section paints BELOW it.
        let rows_origin_y = PADDING + HEADER_HEIGHT + SUBHEADER_HEIGHT;
        let chain_rows = chain.len().min(20) as f32;
        let band_top = rows_origin_y + chain_rows * ROW_HEIGHT;
        let cx = PADDING + 4.0; // left edge of the row text column
        let sample_x = cx.min(pane_size.width - 1.0);

        // Sample a few logical rows in the band where the preceding-writes
        // list must render. A real section fills/text-draws at least one
        // of these; today all are bare background.
        let mut any_real_fill = false;
        let mut samples: Vec<(f32, [u8; 4])> = Vec::new();
        let mut y = band_top + ROW_HEIGHT * 0.5;
        let band_bottom = (band_top + ROW_HEIGHT * 6.0).min(pane_size.height - 1.0);
        while y < band_bottom {
            let s = sample_logical(&mut pane_harness, sample_x, y);
            if is_real_fill(s) {
                any_real_fill = true;
            }
            samples.push((y, s));
            y += ROW_HEIGHT;
        }

        assert!(
            any_real_fill,
            "[ARCH §15.5 L6081 — preceding-writes list] the RepaintChain pane must render a \
             DISTINCT section listing the `signal::set` writes emitted before the cascade root \
             (the §15.5 'see the signal::set events emitted before it'). Driven a production frame \
             whose ring carries a real in-paint signal::set write (signal_id present on the chain), \
             then painted the real RepaintChainPaneWidget over that ring through the production \
             runtime walk and sampled the band below the {chain_rows} ancestor-chain rows (logical \
             x={sample_x:.1}, y in [{band_top:.1}, {band_bottom:.1}]). Every sample was the pane \
             chrome-fallback background {PANE_FALLBACK_BG:?} (tolerance {BG_TOLERANCE}) — no \
             preceding-writes section was painted. At HEAD repaint_chain.rs renders ONLY the \
             header, subheader, ancestor rows (with the inline `signal#N` tag), and an optional \
             overflow footer; there is NO separate preceding-writes list. Render the preceding \
             `signal::set` writes as a distinct section to green this. Band samples: {samples:?}"
        );
    });
}
