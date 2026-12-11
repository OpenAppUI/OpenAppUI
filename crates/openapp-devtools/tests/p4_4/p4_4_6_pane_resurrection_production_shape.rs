//! **P4.4.6 — pane resurrection (production-shape pixel/structure witnesses).**
//!
//! Closes the pane half of `architectural_debt.md` Entry 3: the four
//! dependent DevTools panes — **Dirty Diff**, **Repaint Chain**, **Signal
//! Backtrace**, **Hit-Test Replay** — now render real, data-bearing
//! structure when the inspected app is driven through a production-shape
//! frame. Each witness here:
//!
//!   (a) installs a `DevToolsSubscriber` via the P4.4.0 harness install
//!       path (`install_devtools`, the shared-ring path — NEVER
//!       `install_subscriber`, NEVER `open_secondary_window`);
//!   (b) drives a real frame + real interaction through the P4.4.0 harness
//!       (`HeadlessHarness → openapp_widget::WidgetApp::draw → Runtime::tick`, plus Seam A
//!       `tick_with_events` for the in-tick pointer/signal write);
//!   (c) paints the *pane widget* against the now-populated live subscriber
//!       through `Runtime::tick` (pane-as-App-root, mount shape 4a — the
//!       same shape P4.4.0/4.4.3 use; NEVER a hand-built `PaintCtx::new`);
//!   (d) asserts on **rendered structure** (query result over the REAL
//!       producer ring) AND **pixels** (data-row fill present, empty-hint
//!       absent) — NEVER on whether a span fired, NEVER on a synthesized
//!       record.
//!
//! ## Producer-driven, not synthesized (AC-7, BINDING)
//!
//! These witnesses feed the query objects ONLY via the harness frame drive
//! plus Seam A. None calls `sub.on_trace(..)` with a hand-built `Trace`,
//! none constructs `Trace::Event` / `Trace::SpanEnter`, none uses
//! `__alloc_span_id` / a local `alloc_id()`. (The masked F10 tests
//! synthesized via exactly those tell-tales — see the §2.F citations in the
//! card.) A grep of this file for those tokens returns zero hits.
//!
//! ## The §2.D Blocker-2 fix this card delivers (RED-arm, AC-5)
//!
//! `HitTestPane::dispatches` filtered the dispatch seed on `TraceKind::Event
//! && name == "event::dispatch"`, but production emits `event::dispatch` as
//! a `span_enter!` SPAN (`dispatch.rs:139`, `TraceKind::SpanEnter`). So
//! against real production records the query matched ZERO dispatches —
//! masked by the synthesized-record tests (`p4_26d_*` / `p4_16_*`) that
//! hand-built the Event kind the old filter expected. P4.4.6 makes the seed
//! filter kind-agnostic on the NAME and walks the production descendant
//! topology (`event::dispatch` SPAN → phase sub-span → `widget::handle`),
//! while preserving the synthesized Event topology (handles are ancestors)
//! the AC-9 query-unit tests pin. The RED-arm (`red_arm_*`) proves the fix
//! is real: it replicates the OLD `TraceKind::Event`-only filter logic over
//! the live production ring and asserts it sees ZERO dispatches, while the
//! shipped query sees ≥1.
//!
//! ## Process-global subscriber — cross-test residue discipline (Risk 4)
//!
//! The subscriber is a process-global `OnceLock` with no teardown; the ring
//! ACCUMULATES across every test in this binary. So every witness scopes
//! its load-bearing assertion to the test's OWN data — W1/W3 scope by the
//! signal id `S` the test wrote, W2 scopes via `most_recent_paint_span`,
//! W4 scopes the dispatch to a `MouseDown` driven AFTER an empty baseline
//! capture (and asserts the delta). No witness asserts an absolute ring
//! count a prior test's residue could satisfy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_devtools::panes::{DirtyDiff, HitTestReplay, SignalBacktrace};
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, DirtyDiffPaneWidget,
    HitTestReplayPaneWidget, RepaintChainPaneWidget, SignalBacktracePane,
};
use openapp_paint::test_support::golden::{assert_golden_with, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent};
use openapp_signals::Signal;
use openapp_trace::TraceKind;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetArena};

// ─── A production-shape inspected root that writes a signal during its
//     own layout + paint bodies — the canonical §15.5 "source of unwanted
//     relayouts". ──────────────────────────────────────────────────────
//
// **Why write during paint (not in the handler).** `DirtyDiff`
// attributes a `widget::paint`/`layout::commit` span to a `signal::set`
// only when the set's `parent` span is on the paint/commit span's ANCESTOR
// chain (`panes.rs` `in_emitter_chain`). In a production frame the event
// dispatch (frame step 1) and the paint pass (frame step 8) are SIBLING
// subtrees under `frame` — a handler-written signal's parent is
// `event::dispatch`, which is NOT an ancestor of the later `widget::paint`
// span, so an in-handler write produces ZERO attributions (verified: the
// chain is `widget::paint → paint::pass → frame`, the set's parent is
// elsewhere). The realistic, in-scope shape §15.5 names — "Identifies the
// source of unwanted relayouts" — is a widget that writes a signal DURING
// its paint body. **P4.15.17 / ADR §(g):** the connected one-solve-per-root
// driver does NOT invoke `Renderable::layout`, so the layout-body write no
// longer fires; the live write is the paint-body one. Then
// `signal::set.parent == the widget::paint span` (verified topology:
// `frame → paint::pass → widget::paint → signal::set`; the layout-phase spans
// are the per-root `layout::solve` / per-node `layout::commit`), so
// the attribution surfaces AND the Repaint Chain's `walk_ancestors` flags
// the paint span row itself as the cascade root (`signal_id.is_some()`).
//
// **No feedback loop.** The `dirty_src` signal is written via `peek()` +
// `set()` ONLY (never `get()`), so the widget never SUBSCRIBES to it — the
// write marks no reactive subscriber dirty, so it does not cascade into an
// unbounded repaint. Each tick deterministically emits one `signal::set`
// per layout + one per paint.

struct SignalRoot {
    dirty_src: Signal<u32>,
}

impl SignalRoot {
    fn new() -> Self {
        Self {
            dirty_src: Signal::new(0u32),
        }
    }
    /// Write the dirty-source signal once (peek+set, no subscription).
    fn bump(&self) {
        let next = self.dirty_src.peek().wrapping_add(1);
        self.dirty_src.set(next);
    }
}

/// Read the signal id the producer's most-recent `signal::set` event
/// carried (the §15.3:5921 `signal` u64 field). We take the id from the
/// REAL producer record rather than `Signal::id()` so the test depends on
/// the producer's emitted value, not a private `SignalKey`→u64 conversion
/// (the same source-of-truth discipline the P4.4.5 witness uses).
fn captured_signal_id() -> Option<u64> {
    with_current_subscriber(|sub| {
        sub.records()
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
            .filter_map(|r| {
                r.fields.iter().find_map(|(k, v)| {
                    if k == "signal" {
                        match v {
                            openapp_trace::OwnedFieldValue::U64(n) => Some(*n),
                            _ => None,
                        }
                    } else {
                        None
                    }
                })
            })
            .last()
    })
    .flatten()
}

impl Renderable for SignalRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Write the dirty-source signal DURING paint — its `signal::set`
        // event's parent is the live `widget::paint` span.
        self.bump();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for SignalRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SignalRoot"
    }
}

// ─── An Interactive root for the Hit-Test witness ────────────────────────
//
// Returns `Handled` on `MouseDown` so the production `event::dispatch` SPAN
// + a `widget::handle` SPAN (carrying the §15.3 `widget` + `type_name`
// fields, P4.4.4/P4.4.5) land in the ring when a pointer is driven through
// Seam A's in-tick drain.

struct HitRoot;
impl Renderable for HitRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x28, 0x20, 0x20)));
    }
}
impl Widget for HitRoot {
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
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "HitRoot"
    }
}

// ─── harness helpers ─────────────────────────────────────────────────────

/// Build a production-shape producer harness whose root is `root`. The
/// subscriber is installed via [`install_devtools`] (the shared-ring path).
fn producer_harness<W: Widget + 'static>(root: W) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    // The producer writes the LIVE ring (a golden render replays its scene
    // onto the fixture ring — see `replay_scene`).
    openapp_devtools::set_fixture_ring_for_test(false);
    let app = openapp_widget::WidgetApp::new_once(|| openapp_widget::WidgetApp::root(root));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Build a pane-as-App-root harness for `pane`. Each `tick` opens a real
/// `frame` span and paints the pane through `Runtime::tick` (mount shape
/// 4a — one `WidgetApp`, one real `Runtime::tick`, one runtime-built
/// `PaintCtx`; NEVER a hand-built `PaintCtx::new`). The pane's paint body
/// reads the SAME live shared ring via `with_current_subscriber` (the
/// producer harness and the pane harness share the process-global
/// `DevToolsSubscriber`, `install_devtools` first-write-wins). NEVER routes
/// through `open_secondary_window`.
/// w5-68 — a data-bearing golden renders the checked-in scene `name`
/// (`common::ring_fixture`), never the live ring: the live render before it
/// proves the pane lights up from the real producer; its pixels would pin the
/// runtime's own span set, ids, lines and clock.
fn replay_scene(name: &str) {
    let scene = common::ring_fixture::capture_or_load(name);
    common::ring_fixture::replay(&scene);
}

fn pane_harness<W: Widget + 'static>(pane: W) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = openapp_devtools::in_instrument_palette(openapp_widget::WidgetApp::new_once(|| {
        openapp_widget::WidgetApp::root(pane)
    }));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Count non-background pixels across the pane's whole surface. Used as a
/// SANITY witness (the pane painted real content, not a blank surface) — see
/// [`DATA_PIXEL_FLOOR`] for why this is NOT the data-vs-empty discriminator.
fn non_background_pixels(h: &mut HeadlessHarness<WidgetApp>) -> u32 {
    // du-02 panes paint the Graphite card surface. Excluding the obsolete
    // fallback counted almost the entire background as data and inverted the
    // data-vs-empty discriminator. Keep the same pixel thresholds.
    let bg = openapp_devtools::devtools_palette::SURFACE;
    let pane_bg = [bg.r(), bg.g(), bg.b(), bg.a()];
    let (pw, ph) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let mut count = 0u32;
    for y in 0..ph {
        for x in 0..pw {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            let distinct = px
                .iter()
                .zip(pane_bg.iter())
                .any(|(a, b)| a.abs_diff(*b) > 16);
            if distinct {
                count += 1;
            }
        }
    }
    count
}

/// A SANITY floor on non-background pixels: the pane actually painted real
/// content (header + rows + chrome), not a blank/crashed surface. NOTE this
/// is NOT the data-vs-empty discriminator — the empty-HINT render of these
/// panes also draws a header + a long hint line (~2.7k-6.4k non-bg pixels),
/// so a pixel count alone cannot separate data from hint. The load-bearing
/// render-level discriminator is [`assert_diverges_from_empty_golden`] (a
/// Strict byte-exact divergence from the committed empty-hint golden,
/// verified localized to the data rows — 1-2.6% of the frame), backed by
/// the structural query asserts (≥N rows from the REAL producer ring). This
/// floor only guards against a degenerate (blank) render.
const DATA_PIXEL_FLOOR: u32 = 2000;

// ════════════════════════════════════════════════════════════════════════
//  Empty-state golden capture (the divergence baseline for AC-6)
// ════════════════════════════════════════════════════════════════════════
//
// The four data-bearing witnesses (W1-W4) assert their populated render
// DIVERGES (byte-exact Strict) from the pane's EMPTY-hint render (AC-6's
// non-empty witness). The empty-hint render cannot be produced through the
// pane harness AFTER a sibling drives a frame (the process-global shared
// ring accumulates — the next pane would read the prior pane's paint span,
// and `with_current_subscriber` returns the POPULATED ring). So the
// empty-state goldens are captured via a hand-built `PaintCtx` over a fresh
// arena with NO subscriber installed: `with_current_subscriber` returns
// `None` → every pane renders its empty hint, with ZERO cross-pane
// contamination. These goldens are pure COMPARISON BASELINES — the
// data-bearing renders the witnesses assert "diverge from" are themselves
// produced production-shape (the BINDING governs the DRIVE, not the
// reference image). They are captured at the SAME `DEFAULT_SIZE` the pane
// harness paints at, and both render paths fill the chrome fallback bg
// (`resolve_chrome_paint` → `#333336`) under the transparent
// `root_default` theme, so the divergence the witnesses see is the data
// ROWS (the empty hint is one short line; the data render adds rows). This
// capture test runs UPDATE-only + asserts no subscriber installed (the
// genuine empty-hint precondition); regenerate in isolation.

fn paint_empty_pane_to_surface<W: Widget + 'static>(mut pane: W) -> skia_safe::Surface {
    let (w, h) = (DEFAULT_SIZE.width as i32, DEFAULT_SIZE.height as i32);
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("empty-capture surface");
    let mut painter = build_test_painter(surface);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: DEFAULT_SIZE,
    };
    // Card w5-171b: a pane's paint reads its prepared geometry (wave 4's
    // `PreparedGeometry`); this capture-only path (it runs under
    // UPDATE_GOLDENS alone) painted the pane unprepared and panicked
    // "geometry queried before preparation". Prepare it the testkit's way,
    // keeping the source alive across the paint.
    let _geometry = openapp_widgets_testkit::prepare_widget_geometry(&mut pane, bounds);
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(pane));
    let theme = openapp_style::ComputedStyle::root_default();
    {
        let ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            theme.clone(),
            1.0,
            widget_id,
            &arena,
        );
        let mut ctx = openapp_devtools::in_instrument_palette(ctx);
        let w = arena.get(widget_id).expect("widget");
        w.paint(&mut ctx, bounds);
    }
    drain_test_painter(painter).expect("empty-capture drain")
}

// SEAM-TEST-TAXONOMY: kind=golden-baseline-capture; cell=D8 × L4; mechanism=empty_state_goldens_capture_pane_empty_hint_render_at_default_size
#[test]
fn a_capture_empty_state_goldens() {
    if openapp_paint::test_support::golden::GoldenUpdate::from_env()
        != openapp_paint::test_support::golden::GoldenUpdate::Bless
    {
        // Comparison-only run: the committed empty goldens are read by the
        // W1-W4 divergence checks. Nothing to capture.
        return;
    }
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        if with_current_subscriber(|_| ()).is_some() {
            panic!(
                "[P4.4.6 empty-capture] a subscriber is already installed — the empty-hint render \
                 cannot be captured. Regenerate the empty goldens in isolation: `UPDATE_GOLDENS=1 \
                 cargo test -p openapp-devtools --features devtools,widget-body --test \
                 p4_4_6_pane_resurrection_production_shape a_capture_empty_state_goldens -- --exact`"
            );
        }
        let mut s = paint_empty_pane_to_surface(DirtyDiffPaneWidget::new());
        assert_golden_with(
            "p4_4_6/dirty_diff/empty_dark",
            &mut s,
            GoldenMode::LocalChange, /* text-bearing: raster differs per OS even under the bundled test font (Windows-port dev-05) */
        ).expect("empty-state golden capture writes its PNG");
        let mut s = paint_empty_pane_to_surface(RepaintChainPaneWidget::new());
        assert_golden_with(
            "p4_4_6/repaint_chain/empty_dark",
            &mut s,
            GoldenMode::LocalChange,
        )
        .expect("empty-state golden capture writes its PNG");
        let mut s = paint_empty_pane_to_surface(openapp_widget::build_arena::paint_build(
            SignalBacktracePane::new,
        ));
        assert_golden_with(
            "p4_4_6/signal_backtrace/empty_dark",
            &mut s,
            GoldenMode::LocalChange,
        )
        .expect("empty-state golden capture writes its PNG");
        let mut s = paint_empty_pane_to_surface(HitTestReplayPaneWidget::new());
        assert_golden_with(
            "p4_4_6/hit_test_replay/empty_dark",
            &mut s,
            GoldenMode::LocalChange,
        )
        .expect("empty-state golden capture writes its PNG");
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Witness W1 — Dirty Diff (signal::set ancestry → paint attribution)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; cell=D8 × L4; mechanism=dirty_diff_renders_data_bearing_structure_from_real_producer_frame
#[test]
fn w1_dirty_diff_lights_up_from_real_signal_write() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Drive the inspected root through real frames. SignalRoot writes
                                                      // the `dirty_src` signal during its paint body (ADR §(g): the layout
                                                      // body is not invoked under the connected solve), so each tick lands
                                                      // `frame → paint::pass → widget::paint → signal::set` — the
                                                      // §15.5 "unwanted relayout source" shape DirtyDiff attributes.
        let root = SignalRoot::new();
        let mut producer = producer_harness(root);
        let _ = producer.tick();
        // An unobserved signal write does not schedule another paint. Request
        // the second production paint whose second write this witness needs.
        producer
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("producer runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = producer.tick();
        let sid = captured_signal_id().expect(
            "[P4.4.6 W1] SignalRoot must produce a real `signal::set` event (written during its \
             layout/paint body) carrying the §15.3 `signal` u64 field",
        );

        // ── Structural witness (load-bearing): real-producer query ──
        let attrs = with_current_subscriber(|sub| DirtyDiff.attributions(sub)).unwrap_or_default();
        let mine: Vec<_> = attrs
            .iter()
            .filter(|a| a.triggering_signal_id == sid)
            .collect();
        // P4.15.17 — the layout-phase attribution span is the ADR §(g) per-node
        // `layout::commit` (the retired `widget::layout` successor); the live
        // attribution here is `widget::paint` (the paint-body write).
        assert!(
            mine.iter()
                .any(|a| a.name == "widget::paint" || a.name == "layout::commit"),
            "[P4.4.6 W1] DirtyDiff::attributions over a REAL frame must return ≥1 entry for the \
             signal the test wrote (id={sid}) whose name ∈ {{widget::paint, layout::commit}}. \
             Got attributions for my signal = {:?}. (If empty: the signal::set's parent chain did \
             not reach a paint/commit span, or the field-key read drifted from the \
             P4.4.5-reconciled `signal` key.)",
            mine.iter().map(|a| a.name.clone()).collect::<Vec<_>>()
        );

        // ── Render witness: paint the DirtyDiff pane through Runtime::tick
        //    against the now-populated ring. Sanity floor (pane painted real
        //    content, not a blank surface); the data-vs-empty discriminator
        //    is the golden divergence below + the structural assert above. ──
        let mut data_pane = pane_harness(DirtyDiffPaneWidget::new());
        let _ = data_pane.tick();
        let data_px = non_background_pixels(&mut data_pane);
        assert!(
            data_px > DATA_PIXEL_FLOOR,
            "[P4.4.6 W1 sanity] the DirtyDiffPaneWidget render must paint real content \
             (group header + `triggered by signal#{sid}` rows), not a blank surface. \
             data_px={data_px}, floor={DATA_PIXEL_FLOOR}"
        );

        // ── Data-bearing golden (AC-6): self-golden + Strict divergence
        //    from the committed empty-hint golden (captured pre-install via
        //    a hand-built PaintCtx with no subscriber — see
        //    `a_capture_empty_state_goldens`), rendered from the scene. ──
        replay_scene("p4_4_6_w1_scene");
        let mut data_pane = pane_harness(DirtyDiffPaneWidget::new());
        let _ = data_pane.tick();
        let mut data_surface = surface_from_harness(&mut data_pane);
        update_or_check_golden("p4_4_6/dirty_diff/data_bearing_dark", &mut data_surface);
        assert_diverges_from_empty_golden(
            "W1 DirtyDiff",
            &mut data_surface,
            "p4_4_6/dirty_diff/empty_dark",
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Witness W2 — Repaint Chain (walks parent chain to cascade root)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; cell=D8 × L4; mechanism=repaint_chain_renders_data_bearing_structure_from_real_producer_frame
#[test]
fn w2_repaint_chain_lights_up_from_real_frame() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // SignalRoot writes `dirty_src` during its layout AND paint bodies,
                                                      // so the `widget::paint` span's parent chain (the most-recent paint
                                                      // span the pane auto-selects) reaches the §15.5 cascade root: the
                                                      // paint span itself is flagged `signal_id.is_some()` because the
                                                      // `signal::set` event's parent IS that paint span.
        let root = SignalRoot::new();
        let mut producer = producer_harness(root);
        let _ = producer.tick();
        let _ = producer.tick();

        // ── Structural witness (load-bearing): real-producer query ──
        let (target, chain) = with_current_subscriber(|sub| {
            let t = DirtyDiff.most_recent_paint_span(sub);
            let c = t
                .map(|t| DirtyDiff.walk_ancestors(sub, t))
                .unwrap_or_default();
            (t, c)
        })
        .unwrap_or((None, Vec::new()));

        assert!(
            target.is_some(),
            "[P4.4.6 W2] most_recent_paint_span must be Some over a real frame (a `widget::paint` \
             SpanEnter exists in the ring)."
        );
        assert!(
            chain.len() >= 2,
            "[P4.4.6 W2] walk_ancestors from the most-recent paint span must return ≥2 \
             ChainAncestor rows (the paint span + at least its `paint::pass`/`frame` ancestry). \
             Got {} rows: {:?}",
            chain.len(),
            chain.iter().map(|a| a.name.clone()).collect::<Vec<_>>()
        );
        assert!(
            chain.iter().any(|a| a.signal_id.is_some()
                || a.name == "effect::run"
                || a.name == "event::dispatch"),
            "[P4.4.6 W2] the chain must reach a non-`frame` cascade root per §15.5: an ancestor \
             row with `signal_id.is_some()` OR named `effect::run`/`event::dispatch`. Chain = {:?}",
            chain
                .iter()
                .map(|a| (a.name.clone(), a.signal_id))
                .collect::<Vec<_>>()
        );

        // ── Render witness: data drawn, not the empty hint. ──
        let mut data_pane = pane_harness(RepaintChainPaneWidget::new());
        let _ = data_pane.tick();
        let data_px = non_background_pixels(&mut data_pane);
        assert!(
            data_px > DATA_PIXEL_FLOOR,
            "[P4.4.6 W2 sanity] the RepaintChainPaneWidget render must paint real content (≥2 \
             chain rows), not a blank surface. data_px={data_px}, floor={DATA_PIXEL_FLOOR}"
        );

        // ── Data-bearing golden (AC-6), rendered from the scene. ──
        replay_scene("p4_4_6_w2_scene");
        let mut data_pane = pane_harness(RepaintChainPaneWidget::new());
        let _ = data_pane.tick();
        let mut data_surface = surface_from_harness(&mut data_pane);
        update_or_check_golden("p4_4_6/repaint_chain/data_bearing_dark", &mut data_surface);
        assert_diverges_from_empty_golden(
            "W2 RepaintChain",
            &mut data_surface,
            "p4_4_6/repaint_chain/empty_dark",
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Witness W3 — Signal Backtrace (per-signal write history, real parent)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; cell=D8 × L4; mechanism=signal_backtrace_renders_data_bearing_structure_from_real_producer_frame
#[test]
fn w3_signal_backtrace_lights_up_from_real_writes() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // SignalRoot writes `dirty_src` during its paint body (and its layout
                                                      // body, which is no longer invoked — see below), each carrying a real
                                                      // parent span (the live `widget::paint` span). **P4.15.17 / ADR §(g):**
                                                      // under the connected one-solve-per-root driver the `Renderable::
                                                      // layout` body is not invoked, so only the paint-body write fires per
                                                      // tick — two ticks → ≥2 writes. Drive ≥2 ticks.
        let root = SignalRoot::new();
        let mut producer = producer_harness(root);
        let _ = producer.tick();
        // An unobserved signal write does not schedule another paint. Request
        // the second production paint whose second write this witness needs.
        producer
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("producer runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = producer.tick();
        let sid = captured_signal_id().expect(
            "[P4.4.6 W3] SignalRoot must produce a real `signal::set` event carrying the §15.3 \
             `signal` u64 field",
        );

        // Empty baseline render (a SignalBacktrace pane bound to a
        // never-written id → genuinely empty regardless of ring residue) —
        // used for the data-vs-empty pixel-floor sanity below.
        let mut empty_pane = pane_harness(openapp_widget::build_arena::paint_build(|| {
            SignalBacktracePane::for_signal(u64::MAX)
        }));
        let _ = empty_pane.tick();
        let empty_px = non_background_pixels(&mut empty_pane);

        // ── Structural witness (load-bearing): per-signal scoped query ──
        let entries =
            with_current_subscriber(|sub| SignalBacktrace { signal_id: sid }.entries(sub))
                .unwrap_or_default();
        assert!(
            entries.len() >= 2,
            "[P4.4.6 W3] SignalBacktrace.entries for the test's own signal (id={sid}) must return \
             ≥2 write rows after two in-tick writes. Got {}.",
            entries.len()
        );
        assert!(
            entries.iter().all(|e| e.parent.is_some()),
            "[P4.4.6 W3] each `signal::set` write must carry a real parent span (the span running \
             at write time — the live `widget::paint` span; ADR §(g)). Got parents = {:?}",
            entries.iter().map(|e| e.parent).collect::<Vec<_>>()
        );
        assert!(
            entries.iter().all(|e| e.wall_time_ns > 0),
            "[P4.4.6 W3] each write must carry a non-zero wall_time_ns."
        );

        // ── Render witness: paint the pane bound to the test's signal.
        //    `empty_px` is the SAME pane bound to a never-written id (u64::MAX)
        //    painted through the IDENTICAL harness path — a clean same-path
        //    empty baseline, so `data_px > empty_px` is a genuine
        //    data-vs-empty render discriminator here (unique to W3; the other
        //    panes have no per-instance empty binding). ──
        let mut data_pane = pane_harness(openapp_widget::build_arena::paint_build(|| {
            SignalBacktracePane::for_signal(sid)
        }));
        let _ = data_pane.tick();
        let data_px = non_background_pixels(&mut data_pane);
        assert!(
            data_px > DATA_PIXEL_FLOOR && data_px > empty_px,
            "[P4.4.6 W3] the SignalBacktracePane render must draw ≥2 write rows with non-`none` \
             parent text, exceeding the same-path empty render. data_px={data_px}, \
             empty_px={empty_px}"
        );

        // ── Data-bearing golden (AC-6), rendered from the scene: the pane
        //    binds the scene's own (canonical) signal id. ──
        replay_scene("p4_4_6_w3_scene");
        let sid = common::ring_fixture::paint_written_signal(&common::ring_fixture::load(
            "p4_4_6_w3_scene",
        ))
        .expect("the W3 scene carries SignalRoot's paint-body `signal::set`");
        let writes =
            with_current_subscriber(|sub| SignalBacktrace { signal_id: sid }.entries(sub).len())
                .unwrap_or(0);
        assert!(
            writes >= 2,
            "the W3 scene's producer signal #{sid} must carry ≥2 writes, got {writes}"
        );
        let mut data_pane = pane_harness(openapp_widget::build_arena::paint_build(|| {
            SignalBacktracePane::for_signal(sid)
        }));
        let _ = data_pane.tick();
        let mut data_surface = surface_from_harness(&mut data_pane);
        update_or_check_golden(
            "p4_4_6/signal_backtrace/data_bearing_dark",
            &mut data_surface,
        );
        assert_diverges_from_empty_golden(
            "W3 SignalBacktrace",
            &mut data_surface,
            "p4_4_6/signal_backtrace/empty_dark",
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Witness W4 — Hit-Test Replay (real pointer dispatch + propagation path)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; cell=D8 × L4; mechanism=hit_test_replay_renders_data_bearing_structure_from_real_producer_frame
#[test]
fn w4_hit_test_replay_lights_up_from_real_dispatch() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut producer = producer_harness(HitRoot);
        let _ = producer.tick(); // warmup layout so the center hit-tests a widget

        // Dispatch DELTA scope (Risk 4): capture the dispatch count BEFORE
        // the drive so we attribute the new dispatch to THIS test's
        // MouseDown, not a prior test's residue.
        let before = with_current_subscriber(|sub| HitTestReplay::default().dispatches(sub).len())
            .unwrap_or(0);

        // Drive a real pointer MouseDown through Seam A (the in-tick step-1
        // drain), so the production `event::dispatch` SPAN + `widget::handle`
        // SPAN land in the ring WITHOUT the harness `dispatch_event`
        // `window_id` shim wrapping them (the recommended W4 driver).
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));

        // ── Structural witness (load-bearing): the §2.D Blocker-2 proof ──
        let dispatches = with_current_subscriber(|sub| HitTestReplay::default().dispatches(sub))
            .unwrap_or_default();
        assert!(
            dispatches.len() > before,
            "[P4.4.6 W4] HitTestReplay::dispatches must return MORE dispatches after a real \
             MouseDown than before ({} -> {}). An empty/unchanged result means the §2.D \
             Blocker-2 `TraceKind` fix did not light up the production `event::dispatch` SpanEnter.",
            before,
            dispatches.len()
        );
        // Scope to the new (last) dispatch — the one this test drove.
        let d = dispatches.last().expect("≥1 dispatch (asserted above)");
        let kind = d.kind.as_deref().unwrap_or("");
        assert!(
            kind.contains("mouse") || kind.contains("pointer"),
            "[P4.4.6 W4] the dispatch's kind must be a pointer-family kind; got {kind:?}."
        );

        // ── F7 proof (discriminated, AC-4): ≥1 span on propagation_path,
        //    re-looked-up by SpanId in the ring, carries the §15.3 `widget`
        //    (u64) field. The production `widget::handle` span emits
        //    `widget`+`type_name`; the harness shim emits only `window_id`.
        //    A bare `propagation_path.len() >= 1` does NOT prove F7 (a shim
        //    span would satisfy it) — the `widget`-field discrimination does. ──
        let path = d.propagation_path.clone();
        assert!(
            !path.is_empty(),
            "[P4.4.6 W4] the propagation_path must contain ≥1 `widget::handle` span \
             (the production span is a DESCENDANT of the `event::dispatch` SPAN — the §2.D \
             Blocker-2 walk-direction fix). Got an empty path."
        );
        let path_has_widget_field = with_current_subscriber(|sub| {
            path.iter().any(|sid| {
                sub.records()
                    .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::handle")
                    .filter(|r| r.id == Some(*sid))
                    .any(|r| r.fields.iter().any(|(k, _)| k == "widget"))
            })
        })
        .unwrap_or(false);
        assert!(
            path_has_widget_field,
            "[P4.4.6 W4 / F7] ≥1 span on the propagation path, re-looked-up by its SpanId, must \
             carry the §15.3 `widget` (u64) field (ARCHITECTURE.md:5920) — proving the PRODUCTION \
             `widget::handle` span populated the path, not the harness `window_id` shim. (Seam A \
             avoids the shim entirely; this discrimination is the seam contract regardless.)"
        );

        // ── §15.3 (audit 15B-2) — handled_by now POPULATES. `HitRoot`
        //    returns `Handled` for the MouseDown, and it is root == target,
        //    so the TARGET phase claims the event; the producer emits the
        //    `event::dispatch.handled_by` companion naming the winning
        //    `widget::handle` span, which the consumer resolves. Pre-fix this
        //    was verified-ABSENT (the producer emitted no `handled_by`, so the
        //    consumer read it off the SpanEnter's own fields and always got
        //    None) — this producer follow-on is exactly the "until a follow-on
        //    emits the field" case the old assertion anticipated. ──
        let handled = d.handled_by.expect(
            "[P4.4.6 W4 / 15B-2] handled_by must resolve to Some once the producer emits the \
             `event::dispatch.handled_by` companion — HitRoot returns Handled at TARGET, so the \
             winning widget::handle span resolves.",
        );
        assert!(
            d.propagation_path.contains(&handled),
            "[P4.4.6 W4 / 15B-2] the resolved handled_by span must be on the propagation_path (it \
             is the winning widget::handle span). path={:?}, handled_by={:?}",
            d.propagation_path,
            handled
        );
        let handled_is_widget_handle = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.id == Some(handled))
                .any(|r| r.name == "widget::handle")
        })
        .unwrap_or(false);
        assert!(
            handled_is_widget_handle,
            "[P4.4.6 W4 / 15B-2] handled_by must resolve to a `widget::handle` SpanEnter (the \
             winner named by the event::dispatch.handled_by companion)."
        );

        // ── Render witness: paint the HitTestReplay pane; data row drawn. ──
        let mut data_pane = pane_harness(HitTestReplayPaneWidget::new());
        let _ = data_pane.tick();
        let data_px = non_background_pixels(&mut data_pane);
        assert!(
            data_px > DATA_PIXEL_FLOOR,
            "[P4.4.6 W4 sanity] the HitTestReplayPaneWidget render must paint real content (≥1 \
             dispatch summary row `@<ns>ns kind=.. hops=.. handled_by=..`), not a blank surface. \
             data_px={data_px}, floor={DATA_PIXEL_FLOOR}"
        );

        // ── Data-bearing golden (AC-6), rendered from the scene. ──
        replay_scene("p4_4_6_w4_scene");
        let mut data_pane = pane_harness(HitTestReplayPaneWidget::new());
        let _ = data_pane.tick();
        let mut data_surface = surface_from_harness(&mut data_pane);
        update_or_check_golden(
            "p4_4_6/hit_test_replay/data_bearing_dark",
            &mut data_surface,
        );
        assert_diverges_from_empty_golden(
            "W4 HitTestReplay",
            &mut data_surface,
            "p4_4_6/hit_test_replay/empty_dark",
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  RED-arm (AC-5) — the masked-bug discriminator
// ════════════════════════════════════════════════════════════════════════
//
// Proves the §2.D Blocker-2 fix is real. We CANNOT mutate `panes.rs:393`
// from a test, so the RED-arm replicates the OLD filter logic
// (`TraceKind::Event && name == "event::dispatch"`) over the SAME live
// production ring and asserts it sees ZERO dispatches, while the SHIPPED
// query (kind-agnostic on name) sees ≥1. This is the canonical proof that
// the synthesized-record tests masked a production-record-shape bug: the
// production `event::dispatch` is a SpanEnter, so the old Event-only filter
// matched nothing.

// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; cell=D8 × L4; mechanism=hit_test_replay_red_arm_old_event_filter_sees_zero_production_dispatches
#[test]
fn red_arm_old_event_filter_sees_zero_real_dispatches() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut producer = producer_harness(HitRoot);
        let _ = producer.tick(); // warmup

        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));

        // (1) The SHIPPED query (kind-agnostic on name) sees the production
        //     SpanEnter `event::dispatch` — ≥1 dispatch with a pointer kind.
        let shipped: usize = with_current_subscriber(|sub| {
            HitTestReplay::default()
                .dispatches(sub)
                .iter()
                .filter(|d| {
                    d.kind
                        .as_deref()
                        .map(|k| k.contains("mouse") || k.contains("pointer"))
                        .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0);
        assert!(
            shipped >= 1,
            "[P4.4.6 RED-arm] the SHIPPED query must see ≥1 pointer dispatch from the real \
             production `event::dispatch` SpanEnter. Got {shipped}."
        );

        // (2) The OLD filter (TraceKind::Event only) replicated over the
        //     SAME live ring sees ZERO `event::dispatch` records — because
        //     production emits it as a SpanEnter, NOT an Event. This is the
        //     RED the synthesized-record tests could never surface (they fed
        //     the Event kind the old filter expected).
        let old_filter_matches: usize = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::Event && r.name == "event::dispatch")
                .count()
        })
        .unwrap_or(0);
        assert_eq!(
            old_filter_matches, 0,
            "[P4.4.6 RED-arm / AC-5] the OLD `TraceKind::Event`-only filter must match ZERO \
             production `event::dispatch` records (production emits it as a `TraceKind::SpanEnter` \
             SPAN, `dispatch.rs:139`). A non-zero count would mean production now ALSO emits an \
             Event-kind `event::dispatch` — which it does not. This is the canonical proof the \
             synthesized-record tests masked a real production-record-shape bug. Got \
             {old_filter_matches}."
        );
    });
}

// ─── golden + divergence helpers ─────────────────────────────────────────

/// Self-golden the data-bearing render with the shared local-change policy.
/// Dynamic labels must be deterministic; whole-image averaging no longer hides
/// changes to their digits. Regenerate only after attributable visual review.
fn update_or_check_golden(name: &str, surface: &mut skia_safe::Surface) {
    if let Err(e) = assert_golden_with(name, surface, GoldenMode::LocalChange) {
        panic!(
            "[P4.4.6 golden] {name} PNG golden mismatch — regenerate with `UPDATE_GOLDENS=1 \
             cargo test -p openapp-devtools --features devtools,widget-body --test \
             p4_4_6_pane_resurrection_production_shape`. Error: {e}"
        );
    }
}

/// Assert the data-bearing render DIVERGES from the committed empty-state
/// golden (AC-6's "non-empty witness"). The empty-state golden is the
/// pane's empty-hint render captured at matching dims (see
/// `a_capture_empty_state_goldens`). We compare the data surface against
/// that committed golden via `assert_golden_with`: an `Err(Mismatch)` means
/// the data render DIVERGES from the empty render (the SUCCESS condition);
/// an `Ok` means they MATCH (the regression — the pane is still empty). We
/// use a small positive MAE threshold so the non-deterministic `span#<id>`
/// digit pixels alone could not, by themselves, flip a genuinely-empty
/// render into a "diverged" pass.
fn assert_diverges_from_empty_golden(label: &str, data: &mut skia_safe::Surface, empty_name: &str) {
    if openapp_paint::test_support::golden::GoldenUpdate::from_env()
        == openapp_paint::test_support::golden::GoldenUpdate::Bless
    {
        // In capture mode the data-bearing self-golden is being (re)written;
        // the empty-state golden is captured separately. Skip the
        // divergence compare (it would just rewrite the empty golden).
        return;
    }
    // STRICT compare against the committed empty-state golden: an `Ok`
    // (byte-exact match) means the data render IS the empty render (the
    // regression). We want divergence, so we require `Err`. A whole-frame
    // MAE threshold is the WRONG tool here — the data rows are a small
    // fraction of the frame, so their MAE averages below any small
    // tolerance even when they visibly differ; Strict catches the localized
    // text/row divergence directly.
    let matches_empty = assert_golden_with(empty_name, data, GoldenMode::LocalChange).is_ok();
    assert!(
        !matches_empty,
        "[P4.4.6 AC-6] {label}: the data-bearing pane render must DIVERGE from the committed \
         empty-state golden {empty_name:?} (the data render draws extra rows). It was BYTE-EXACT \
         to the empty golden — the pane is still rendering the empty path."
    );
}

/// Build a fresh raster `skia_safe::Surface` from the harness's current
/// framebuffer so the golden helpers (which take `&mut skia_safe::Surface`)
/// can compare/capture the render the pane painted through `Runtime::tick`.
///
/// The harness owns its surface privately and exposes only canonical
/// RGBA8888 bytes (`framebuffer_rgba`); we re-pack those into a new raster
/// surface via `write_pixels_from_pixmap`. This does NOT touch the render
/// path — it is a read-side copy of the already-painted production-shape
/// frame (the surface this produces is byte-identical to what the harness
/// painted), so the BINDING (production-shape drive) is intact.
fn surface_from_harness(h: &mut HeadlessHarness<WidgetApp>) -> skia_safe::Surface {
    let (w, hgt) = h.physical_size();
    let mut rgba = h.framebuffer_rgba();
    let info = skia_safe::ImageInfo::new(
        (w as i32, hgt as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("p4_4_6: raster surface alloc for golden capture");
    let row_bytes = (w as usize) * 4;
    {
        let pixmap = skia_safe::Pixmap::new(&info, &mut rgba, row_bytes)
            .expect("p4_4_6: pixmap over harness framebuffer rgba");
        surface.write_pixels_from_pixmap(&pixmap, (0, 0));
    }
    surface
}
// Observation-only reference inventory: the isolated component contract is
// explicit and never confused with a complete runtime/after-children frame.
#[test]
fn w606c_empty_reference_inventory_captures_repeats_without_blessing() {
    on_main(|| {
        use openapp_widgets_testkit::sheet::{compare, Image, ImageKind};
        openapp_text::test_font::install_test_font();
        assert!(
            with_current_subscriber(|_| ()).is_none(),
            "empty component fixtures require no subscriber"
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let output = root.join("../../target/testkit-cluster-evidence/empty-reference-inventory");
        std::fs::create_dir_all(&output).unwrap();
        type Capture = fn() -> skia_safe::Surface;
        let cases: [(&str, Capture); 4] = [
            ("dirty_diff", || {
                paint_empty_pane_to_surface(DirtyDiffPaneWidget::new())
            }),
            ("repaint_chain", || {
                paint_empty_pane_to_surface(RepaintChainPaneWidget::new())
            }),
            ("signal_backtrace", || {
                paint_empty_pane_to_surface(openapp_widget::build_arena::paint_build(
                    SignalBacktracePane::new,
                ))
            }),
            ("hit_test_replay", || {
                paint_empty_pane_to_surface(HitTestReplayPaneWidget::new())
            }),
        ];
        let mut inventory="case\tcapture_contract\tG0_sha256\tG1_sha256\tG2_sha256\tchanged_pixels\tmax_delta\tbbox\n".to_owned();
        for (name, capture) in cases {
            let mut paths = Vec::new();
            for leg in ["G1", "G2"] {
                let path = output.join(format!("{name}-{leg}.png"));
                openapp_paint::test_support::golden::write_surface_png(&mut capture(), &path)
                    .unwrap();
                paths.push(path);
            }
            let one = std::fs::read(&paths[0]).unwrap();
            let two = std::fs::read(&paths[1]).unwrap();
            assert_eq!(one, two, "{name}: repeated component capture differs");
            let reference = root.join(format!("tests/goldens/p4_4_6/{name}/empty_dark.png"));
            let g0 = std::fs::read(&reference).unwrap();
            let old_hash = openapp_widgets_testkit::dump::hash(&g0);
            let (w, h, old) = openapp_paint::test_support::golden::read_png(&reference).unwrap();
            let (nw, nh, new) = openapp_paint::test_support::golden::read_png(&paths[0]).unwrap();
            assert_eq!((w, h), (nw, nh));
            let metrics = compare(
                Image {
                    name: "committed component",
                    kind: ImageKind::Component,
                    width: w,
                    height: h,
                    rgba: &old,
                },
                Image {
                    name: "fresh component",
                    kind: ImageKind::Component,
                    width: w,
                    height: h,
                    rgba: &new,
                },
                &output.join(format!("{name}-old-new-difference.png")),
                8,
            )
            .unwrap();
            assert_eq!(
                std::fs::read(&reference).unwrap(),
                g0,
                "inventory changed its committed G0 reference"
            );
            inventory.push_str(&format!("p4_4_6/{name}/empty_dark\tisolated component\t{old_hash}\t{}\t{}\t{}\t{:?}\t{:?}\n",openapp_widgets_testkit::dump::hash(&one),openapp_widgets_testkit::dump::hash(&two),metrics.changed_pixels,metrics.max_delta,metrics.bbox));
        }
        std::fs::write(output.join("manifest.tsv"), inventory).unwrap();
    });
}
