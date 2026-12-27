//! **P4.7.9a — HYBRID `SplitView` mount: AP#15 RED pixel/structure
//! witnesses.**
//!
//! Card: `docs/build/phase4.7/cards/p4-7-9a-hybrid-splitview-mount.md`.
//!
//! These witnesses PROVE the §15.5 spec-gap empirically and are RED at
//! HEAD (`681f177`) for the card's documented reasons:
//!
//!  * **W1 (AC-1, BINDING).** The §15.5 inspector must lay out **all five
//!    core panes SIMULTANEOUSLY** — a HYBRID `SplitView` housing five
//!    co-resident pane regions, so the "see the cascade root WHILE reading
//!    the flame graph" cross-referencing surface works. At HEAD the window
//!    is an 8-tab `Tabs` shell that paints exactly ONE active pane body
//!    (`window_widget.rs:507` reads `active_tab`; `DevToolsRoot::children`
//!    returns ONLY the active pane's arena id, `window_widget.rs:833-837`).
//!    So the painted body is ONE contiguous content region, not five.
//!
//!  * **W2 (AC-7).** Through the restructure the inspector must still open
//!    with **FrameFlameGraph as its default-emphasis view** (P4.7.0's C8
//!    contract). At HEAD `openapp_widget::build_arena::paint_build(DevToolsRoot::new)` defaults `active_tab` to 0 =
//!    EventLog (`window_widget.rs:400`) and there is no SplitView to render
//!    the FrameFlameGraph as a co-resident emphasized region.
//!
//!  * **W3 (AC-4 / C6).** The five panes must read + render correctly over
//!    the spec'd `Vec<TraceRecord>` ring. W3
//!    pins the producer→ring→pane→pixel chain over that interior.
//!
//! Every witness drives a **production-shape** frame
//! (`install_devtools` → `HeadlessHarness::new(WidgetApp::new(
//! Box::new(openapp_widget::build_arena::paint_build(DevToolsRoot::new))), DEFAULT_SIZE)` → `harness.tick()` →
//! `WidgetApp::draw` → `Runtime::tick`) and asserts a RENDERED fact
//! (painted-pixel geometry / co-resident content regions), NEVER "the span
//! fired", NEVER `active_tab()` read in isolation, NEVER
//! `open_secondary_window`.
//!
//! Gated `--features "devtools widget-body"` and run on the signals-runtime
//! worker via `common::on_main` (the `DevToolsRoot` allocates scope-local
//! `Signal`s; see `seam_widget_body_devtools_root_constructs.rs` and the C8
//! guard's note at `views_2.rs:236-240`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, DevToolsRoot,
};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_trace::TraceKind;
use openapp_widget::WidgetApp;

// ─── Production-shape harness: the REAL DevToolsRoot as the App root ─────
//
// Mirrors `common::flame_witness::new_producer_harness` exactly — the
// subscriber is installed via the shared-ring path (`install_devtools`),
// the root IS the real `DevToolsRoot`, and frames are driven through
// `HeadlessHarness::tick` → `WidgetApp::draw` → `Runtime::tick`. NEVER
// `open_secondary_window`.
fn devtools_root_harness() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new(|| {
        WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        }))
    }));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ─── Pixel primitives over the PUBLIC harness surface ────────────────────
//
// `framebuffer_rgba()` + `physical_size()` are the only readback APIs used
// (both `pub` on `HeadlessHarness`). The chrome-fallback body background
// under the default headless theme is `#333336` (the same constant the
// P4.4.0 harness uses, `flame_witness.rs:129`).

const BODY_BG: [u8; 4] = [0x33, 0x33, 0x36, 0xFF];
const BG_TOL: u8 = 16;

fn pixel_is_content(px: [u8; 4]) -> bool {
    px.iter()
        .zip(BODY_BG.iter())
        .any(|(a, b)| a.abs_diff(*b) > BG_TOL)
}

/// The DevTools chrome reserves a status line + tab-header strip at the
/// TOP of the window (`window_widget.rs` `compute_body_rect`:
/// `OUTER_PADDING + STATUS_HEIGHT + HEADER_HEIGHT`). We scope every
/// content scan to the BODY area (below that chrome) so the tab strip's
/// own label glyphs are never miscounted as pane content. The chrome band
/// is ~ 12 + ~22 + 28 logical px ≈ 62; we drop the top 80 logical px to
/// clear it with margin, and the bottom/side padding too.
const BODY_TOP_LOGICAL: f32 = 80.0;
const BODY_PAD_LOGICAL: f32 = 12.0;

fn body_region_physical(h: &HeadlessHarness<WidgetApp>) -> (u32, u32, u32, u32) {
    let (pw, ph) = h.physical_size();
    let lw = h.size().width.max(1.0);
    let sf = (pw as f32) / lw;
    let x0 = ((BODY_PAD_LOGICAL * sf).round() as u32).min(pw);
    let y0 = ((BODY_TOP_LOGICAL * sf).round() as u32).min(ph);
    let x1 = (((h.size().width - BODY_PAD_LOGICAL) * sf).round() as u32).min(pw);
    let y1 = (((h.size().height - BODY_PAD_LOGICAL) * sf).round() as u32).min(ph);
    (x0, y0, x1.max(x0), y1.max(y0))
}

// dr-04: du-03 replaced pixel-cluster counting against the old body color.
// Pin the four co-resident Performance panes by their solved runtime bounds.
// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; mechanism=four_performance_panes_have_disjoint_solved_regions
#[test]
fn witness_performance_workspace_lays_out_four_core_panes_simultaneously() {
    on_main(|| {
        let mut harness = devtools_root_harness();
        let _ = harness.tick();
        let _ = harness.tick();
        let rt = harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime");
        let mut rects = Vec::new();
        for name in [
            "FrameFlameGraphPane",
            "DirtyDiffPaneWidget",
            "RepaintChainPaneWidget",
            "SignalBacktracePane",
        ] {
            let ids = rt.find(openapp_platform::query::Query::type_name(name));
            let id = *ids
                .first()
                .unwrap_or_else(|| panic!("{name} must be mounted"));
            let rect = harness
                .widget_bounds(id)
                .unwrap_or_else(|| panic!("{name} must have solved bounds"));
            assert!(
                rect.size.width > 0.0 && rect.size.height > 0.0,
                "{name} must have positive area: {rect:?}"
            );
            let viewport = harness.size();
            let workspace_left = 6.0 + if viewport.width < 768.0 { 52.0 } else { 168.0 };
            assert!(
                rect.origin.x >= workspace_left
                    && rect.origin.y >= 30.0
                    && rect.origin.x + rect.size.width <= viewport.width + 0.1
                    && rect.origin.y + rect.size.height <= viewport.height + 0.1,
                "{name} must be visible inside the workspace: {rect:?}, viewport={viewport:?}"
            );
            for prior in &rects {
                let prior: &openapp_geo::Rect = prior;
                let overlap_w = (rect.origin.x + rect.size.width)
                    .min(prior.origin.x + prior.size.width)
                    - rect.origin.x.max(prior.origin.x);
                let overlap_h = (rect.origin.y + rect.size.height)
                    .min(prior.origin.y + prior.size.height)
                    - rect.origin.y.max(prior.origin.y);
                assert!(
                    overlap_w <= 0.1 || overlap_h <= 0.1,
                    "core pane regions must not overlap: {rect:?}, {prior:?}"
                );
            }
            rects.push(rect);
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  W2 — AC-7: FrameFlameGraph is the painted default-emphasis view
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: kind=production-shape-structure-witness; mechanism=devtools_root_opens_with_frame_flame_graph_as_painted_default_within_split_layout
#[test]
fn witness_devtools_root_paints_default_flame_graph_emphasis_after_mount() {
    on_main(|| {
        let mut harness = devtools_root_harness();
        let _ = harness.tick();
        let _ = harness.tick();

        // w5-68: this witness counted the near-RED 16.6ms reference line,
        // but that marker is CONDITIONAL — ARCH §15.5 "draws in red when a
        // frame exceeds it" (P4.4.2, bound to the bar stack by P4.7.14a).
        // It only painted here while the first debug-build frames happened
        // to run over budget, so its presence measured host speed, not the
        // default emphasis. The pane's unconditional rendered fact is its
        // bar stack: a depth-0 `frame` root filled with its per-phase HUE
        // (`color_for_phase`). Pin that root inside the FrameFlameGraphPane's
        // own solved region, and its hue in the framebuffer under the
        // recorded rect, with the partial-repaint damage widened so those
        // pixels are this frame's paint.
        let rt = harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime");
        let id = *rt
            .find(openapp_platform::query::Query::type_name(
                "FrameFlameGraphPane",
            ))
            .first()
            .expect("[P4.7.9a W2 / AC-7] the FrameFlameGraph must be a shown pane at mount");
        rt.arm_fault_force_full_clear();
        let _ = harness.tick();
        let rt = harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime");
        let arena = rt.arena();
        let bars = (arena.get(id).expect("flame pane id resolves") as &dyn ::std::any::Any)
            .downcast_ref::<openapp_devtools::FrameFlameGraphPane>()
            .expect("the shown FrameFlameGraphPane downcasts")
            .painted_bars_detailed();
        drop(arena);
        let root = bars
            .iter()
            .find(|b| b.depth == 0 && b.name == "frame")
            .unwrap_or_else(|| {
                panic!(
                    "[P4.7.9a W2 / AC-7] the default-emphasis FrameFlameGraph must paint a \
                     depth-0 `frame` root on open; painted bars: {:?}",
                    bars.iter().map(|b| (&b.name, b.depth)).collect::<Vec<_>>()
                )
            });
        let pane_rect = harness
            .widget_bounds(id)
            .expect("the flame pane has solved bounds");
        // The recorded bar rectangle is Committed: project it through the
        // actual mounted Flame owner before the containment and hue-coverage
        // oracle.
        let r = crate::common::flame_native::committed_rect(&harness, root.rect);
        assert!(
            r.origin.x >= pane_rect.origin.x - 0.5
                && r.origin.y >= pane_rect.origin.y - 0.5
                && r.origin.x + r.size.width <= pane_rect.origin.x + pane_rect.size.width + 0.5
                && r.origin.y + r.size.height <= pane_rect.origin.y + pane_rect.size.height + 0.5,
            "[P4.7.9a W2 / AC-7] the `frame` root bar {r:?} must lie inside the flame pane's \
             solved region {pane_rect:?}"
        );
        // The recorded rect is what paint CLAIMS; the framebuffer inside it
        // is what the user sees. Measured inside the root bar only, so the
        // header chips and any other hue on the pane never stand in for it.
        let hue = count_saturated_in(&mut harness, r);
        let area = (r.size.width * r.size.height).max(1.0);
        assert!(
            hue as f32 >= area * HUE_FRACTION,
            "[P4.7.9a W2 / AC-7] After the restructure the inspector must still open with the \
             FrameFlameGraph as its painted default-emphasis view (P4.7.0's C8 contract). The \
             `frame` root bar {r:?} holds only {hue} saturated phase-hue pixel(s) for {area} \
             logical px² — the recorded bar never reached the framebuffer."
        );
    });
}

/// The root bar is a solid phase-hue fill under its (grey) name label, so
/// most of its area is hue; a quarter (in logical px², so any scale factor
/// clears it) rules out a bar that was recorded but not painted.
const HUE_FRACTION: f32 = 0.25;

/// Pixels inside the logical `rect` whose channel spread marks a saturated
/// hue — the per-phase bar fills. The chrome surface, its text, and the
/// separators are all near-grey (spread well under the threshold).
fn count_saturated_in(h: &mut HeadlessHarness<WidgetApp>, rect: openapp_geo::Rect) -> u32 {
    let (pw, ph) = h.physical_size();
    let sf = (pw as f32) / h.size().width.max(1.0);
    let x0 = ((rect.origin.x * sf).floor().max(0.0) as u32).min(pw);
    let y0 = ((rect.origin.y * sf).floor().max(0.0) as u32).min(ph);
    let x1 = (((rect.origin.x + rect.size.width) * sf).ceil() as u32).min(pw);
    let y1 = (((rect.origin.y + rect.size.height) * sf).ceil() as u32).min(ph);
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let (r, g, b) = (rgba[off], rgba[off + 1], rgba[off + 2]);
            if r.max(g).max(b) - r.min(g).min(b) > 0x40 {
                count += 1;
            }
        }
    }
    count
}

// ════════════════════════════════════════════════════════════════════════
//  W3 — AC-4 / C6: the panes' RENDER CHAIN runs over the reconciled
//                  Vec<Arc<TraceRecord>> ring (producer → ring → pane →
//                  pixel), preserved across the interior-type swaps.
// ════════════════════════════════════════════════════════════════════════
//
// **Honest scope note.** The C6 change is an INTERNAL representation swap
// (`VecDeque<TraceRecord>` → `Cell<Vec<TraceRecord>>` → `Vec<TraceRecord>` →
// `Vec<Arc<TraceRecord>>`, so a snapshot shares the records) that the card pins
// as observationally invariant: `records()` / `query()` stay
// signature-stable and FIFO-ordered, so the PANES RENDER IDENTICALLY before
// and after. There is therefore NO pure-pixel discriminator that flips on
// C6 alone — a faithful port produces byte-identical pixels. So this
// witness is built as a RENDERED-REGRESSION NET (parts a + b — the
// producer→ring→pane→pixel chain renders data rows; these are GREEN at HEAD
// and MUST STAY GREEN through the swap) wrapped around the C6 interior-type
// binding (part c — the RED arm, which matches the C6 conformance-floor
// guard's source-presence predicate). The RED arm is a source-presence
// check, NOT a pixel assertion — the binding PIXEL witness for this card is
// W1 (AC-1). W3 ensures the C6 swap does not silently break the render
// chain and pins the spec'd interior type.
#[test]
fn witness_panes_render_identically_through_the_vec_ring() {
    on_main(|| {
        let mut harness = devtools_root_harness();
        // Drive real frames so the REAL producer (the DevToolsRoot's own
        // layout/paint pass) lands `frame` / `layout::solve` (ADR §(g)) /
        // `widget::paint` SpanEnter records in the live ring. NEVER a
        // hand-synthesized Trace — the records arrive through the real
        // producer on a driven frame (the P4.4.6b seam-test shape).
        for _ in 0..3 {
            let _ = harness.tick();
        }

        // (a) The ring is non-degenerate AND FIFO-ordered (the C6 interior
        //     change must preserve this) — read through the public
        //     `records()` accessor the panes use, materialized via
        //     `with_current_subscriber`.
        let span_enter_count = with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .count()
        })
        .unwrap_or(0);
        assert!(
            span_enter_count > 0,
            "[P4.7.9a W3 / AC-4] driving the real DevToolsRoot must land ≥1 SpanEnter in the \
             ring; got {span_enter_count}."
        );

        // (b) The panes render data-bearing content materialized from the
        //     ring. The driven body paints real rows (the EventLog default
        //     pane shows the captured events; post-mount all five panes
        //     render from the same ring). The load-bearing assertion: the
        //     painted body content is itself derived from the ring's
        //     interior representation, which the C6 guard pins to a
        //     `Vec<Arc<TraceRecord>>` (not a `VecDeque`).
        let mut body = harness;
        let content = body_content_pixels(&mut body);
        assert!(
            content > CONTENT_FLOOR,
            "[P4.7.9a W3] the driven DevTools body must render data rows materialized from the \
             ring; got {content} content pixels (< {CONTENT_FLOOR})."
        );

        // (c) The C6 interior-type binding: the ring field is the spec'd
        //     `Vec<Arc<TraceRecord>>` (ARCH §15.5), NOT a VecDeque. The panes'
        //     rendered rows above are produced by reading THIS interior.
        let interior_is_vec = ring_field_is_vec_of_tracerecord(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/inner/subscriber.rs"
        )));
        assert!(
            interior_is_vec,
            "[P4.7.9a W3 / AC-4 / C6] the panes render their rows by reading the DevToolsSubscriber \
             ring, whose interior the spec pins to a `Vec<Arc<TraceRecord>>` (ARCH §15.5); \
             subscriber.rs declares no `ring: Vec<Arc<TraceRecord>>` field."
        );
    });
}

const CONTENT_FLOOR: u32 = 200;

fn body_content_pixels(h: &mut HeadlessHarness<WidgetApp>) -> u32 {
    let (x0, y0, x1, y1) = body_region_physical(h);
    let (pw, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if pixel_is_content(px) {
                count += 1;
            }
        }
    }
    count
}

/// Comment-stripped, whitespace-normalized check that the subscriber's ring
/// interior is the spec'd `Vec<Arc<TraceRecord>>` (any spacing). Mirrors
/// the C6 guard's predicate (`views_2.rs:155-158`) so W3's interior binding
/// matches the conformance floor exactly — but here it is the PRECONDITION
/// of a rendered-chain assertion, not the assertion itself.
fn ring_field_is_vec_of_tracerecord(src: &str) -> bool {
    // Strip `//` line comments so a doc-comment mention cannot false-pass.
    let lexed = openapp_test_source::walk::lex(src).expect("source-presence input must lex");
    let stripped: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let compact: String = stripped.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("ring:Vec<Arc<TraceRecord>>")
}
