//! **P4.7.13 — AP#15 RED pixel-witness: the Frame Flame Graph bars carry
//! DISTINCT, legible HUES per span phase (not one hue at four alphas).**
//!
//! # The defect this proves (user-flagged from a live screenshot)
//!
//! ARCH §15.5 (live L6089) intends the Frame Flame Graph to read as a
//! **color-coded** flame graph: "outer bar = step, inner bars =
//! widgets/signals/effects". The HEAD renderer ships a **monochrome
//! opacity-tier** instead: `color_for_phase`
//! (`crates/openapp-devtools/src/inner/panes_widget/flame_graph.rs:422-433`)
//! returns the SAME theme foreground color at four ALPHA tiers —
//! `frame` = 100%, `widget::paint` = 0xC0 (75%), `widget::layout` = 0x80
//! (50%), everything-else (signal/effect/derived) = 0x60 (35%). There are
//! NO distinct hues; on the dark DevTools background the low-alpha tiers
//! fade toward black. The user: "shitty UI design … I can see the
//! differences in monochrome shades" — legible, but bad design.
//!
//! # Why this is a PIXEL WITNESS (rendered-output, not mechanism)
//!
//! Per the Phase-4.4 Panes-as-Widgets BINDING (INDEX §"Test doctrine"),
//! the acceptance proof is a RENDERED-output assertion, never a "the
//! color function returned X" mechanism check. This witness:
//!
//!   1. Drives a **production-shape** frame through the P4.4.0
//!      [`common::flame_witness`] harness (`install_devtools` →
//!      `WidgetApp::draw` → `Runtime::tick`; **NEVER**
//!      `open_secondary_window`) so the REAL producer emits the canonical
//!      `frame` / `widget::layout` / `widget::paint` span tree into the
//!      live `DevToolsSubscriber` ring, and the pane paints THROUGH that
//!      ring.
//!   2. Reads back the rendered bars via the pane's published
//!      [`FrameFlameGraphPane::painted_bars_detailed`] accessor (the
//!      `(name, rect)` record P4.4.3 ships) so each painted bar's PHASE is
//!      known, then samples the **rendered framebuffer pixel** at each
//!      bar's center.
//!   3. Asserts the painted bars carry **≥ 3 DISTINCT HUES** — distinct in
//!      CHROMA / RGB-ratio, NOT merely distinct in luminance/alpha. A
//!      monochrome opacity-tier renders the SAME hue at different
//!      brightness; this witness rejects that and requires genuinely
//!      different hues.
//!
//! # Why RED at HEAD (the documented spec-gap, INDEX finding F12)
//!
//! At HEAD every bar fill is `color_for_phase(name, text_color)`, i.e. the
//! ONE `text_color` hue at four alphas. Alpha-blended over the single pane
//! background, all four tiers land on the SAME hue axis (the same
//! background-to-text-color ramp) — they differ in BRIGHTNESS, not hue. So
//! the distinct-HUE count this witness measures is **1**, and the
//! `>= 3` assertion FAILS. It goes GREEN only when `color_for_phase` is
//! re-authored to return a genuinely distinct hue per phase (the P4.7.13
//! mandatory scope). Diagnostic-first AP#15 shape.
//!
//! # Compiles against EXISTING APIs (lands ACTIVE, not quarantined)
//!
//! Every symbol this test references exists at HEAD:
//! `FrameFlameGraphPane::{new, painted_bars_detailed}` (`flame_graph.rs`),
//! `PaintedBar` (`flame_graph.rs:285`), the P4.4.0 harness
//! (`common/flame_witness.rs`), and `framebuffer_rgba` / `physical_size` /
//! `size` on the harness. It does NOT reference `color_for_phase` (a
//! private fn) nor any not-yet-built symbol — so it compiles today and is
//! RED at RUNTIME (the honest AP#15 shape), never a compile-quarantined
//! stub.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{
    new_selected_depth3_pane_harness, BG_TOLERANCE, PANE_FALLBACK_BG, VIZ_PADDING_LOGICAL,
    VIZ_TOP_OFFSET_LOGICAL,
};
use common::on_main;

use openapp_devtools::FrameFlameGraphPane;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;

// ─── Hue-distinctness primitives ────────────────────────────────────────
//
// A "monochrome opacity-tier" (the HEAD defect) paints ONE hue at several
// brightness levels: every tier sits on the same line through RGB space
// from the background to the text color. Two such tiers have (near-)equal
// channel RATIOS and differ only in magnitude (luminance). A genuine hue
// difference changes the channel BALANCE — e.g. blue (b dominant) vs amber
// (r+g dominant) vs green (g dominant). So we key distinctness on the
// NORMALIZED chroma direction, never on luminance.

/// A near-background sample carries no bar fill; skip it (we only compare
/// pixels that are actually a painted bar, distinct from the pane bg).
fn is_background(px: [u8; 4]) -> bool {
    !pixel_distinct(px, PANE_FALLBACK_BG, BG_TOLERANCE)
}

/// Per-channel tolerance-band distinctness (the harness `pixel_distinct`
/// is private; re-implemented here, the same pattern the harness + the
/// P4.4.1 witness use). True iff `actual` differs from `expected` by more
/// than `tol` on any single channel.
fn pixel_distinct(actual: [u8; 4], expected: [u8; 4], tol: u8) -> bool {
    actual[0].abs_diff(expected[0]) > tol
        || actual[1].abs_diff(expected[1]) > tol
        || actual[2].abs_diff(expected[2]) > tol
        || actual[3].abs_diff(expected[3]) > tol
}

/// The HUE direction of a pixel: its RGB normalized so the LUMINANCE /
/// brightness magnitude is divided out, leaving only the chroma balance.
/// We subtract the per-pixel min channel (the achromatic / grey component)
/// and normalize the remaining chroma vector to unit L1. Two colors that
/// are the SAME hue at different brightness/alpha (the monochrome defect)
/// map to the SAME direction; genuinely different hues map to different
/// directions.
///
/// A near-grey pixel (chroma ≈ 0) returns `None` — it has no hue, so the
/// monochrome HEAD tiers (which alpha-blend a near-grey text color over a
/// near-grey background) collapse toward a single "grey, no-hue" bucket
/// rather than masquerading as distinct hues.
fn hue_direction(px: [u8; 4]) -> Option<[f32; 3]> {
    let r = px[0] as f32;
    let g = px[1] as f32;
    let b = px[2] as f32;
    let min = r.min(g).min(b);
    // Chroma = each channel above the achromatic floor.
    let cr = r - min;
    let cg = g - min;
    let cb = b - min;
    let sum = cr + cg + cb;
    // Below this the pixel is effectively grey (no usable hue). 18 is well
    // above the ±1/channel Skia readback noise yet rejects the near-grey
    // monochrome tiers.
    const MIN_CHROMA_L1: f32 = 18.0;
    if sum < MIN_CHROMA_L1 {
        return None;
    }
    Some([cr / sum, cg / sum, cb / sum])
}

/// Two hue directions are the SAME hue iff their L1 distance is within
/// `tol`. A monochrome opacity-tier render has all bars on one hue
/// direction (distance ≈ 0); distinct phase hues are far apart (e.g. a
/// blue vs an amber direction differ by ≫ this).
const HUE_SAME_TOL: f32 = 0.18;

fn same_hue(a: [f32; 3], b: [f32; 3]) -> bool {
    let d = (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
    d <= HUE_SAME_TOL
}

/// Count the number of DISTINCT hue directions in a set of sampled bar
/// pixels (greedy clustering by [`same_hue`]). Near-grey pixels (no hue)
/// are dropped before clustering — so the monochrome HEAD render, whose
/// near-grey tiers all return `None` or land on one direction, yields a
/// count of **at most 1**, while a genuine per-phase hue map yields ≥ 3.
fn count_distinct_hues(samples: &[[u8; 4]]) -> usize {
    let mut clusters: Vec<[f32; 3]> = Vec::new();
    for &px in samples {
        let Some(dir) = hue_direction(px) else {
            continue;
        };
        if !clusters.iter().any(|c| same_hue(*c, dir)) {
            clusters.push(dir);
        }
    }
    clusters.len()
}

/// Sample the rendered framebuffer pixel at the CENTER of a bar's logical
/// rect, converting logical → physical via the harness scale factor.
/// Returns the RGBA pixel the production paint left there.
fn sample_bar_center(
    h: &mut HeadlessHarness<WidgetApp>,
    rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Option<[u8; 4]> {
    let rect = crate::common::flame_native::committed_rect(h, rect);
    let (pw, ph) = h.physical_size();
    let sf = {
        let lw = h.size().width.max(1.0);
        (pw as f32) / lw
    };
    let cx_logical = rect.origin.x + rect.size.width / 2.0;
    let cy_logical = rect.origin.y + rect.size.height / 2.0;
    let cx = ((cx_logical * sf).round() as i64).clamp(0, pw as i64 - 1) as u32;
    let cy = ((cy_logical * sf).round() as i64).clamp(0, ph as i64 - 1) as u32;
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let off = (cy as usize) * row_bytes + (cx as usize) * 4;
    if off + 4 > rgba.len() {
        return None;
    }
    Some([rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]])
}

// ─── The witness ─────────────────────────────────────────────────────────

/// **AC-1 (the load-bearing pixel-witness).** A production-shape frame
/// containing multiple phases (`frame` + `widget::layout` + `widget::paint`
/// at minimum — emitted by the `DevToolsRoot`/pane subtree the harness
/// drives) is painted; the rendered bars carry **≥ 3 DISTINCT HUES**.
///
/// RED at HEAD: `color_for_phase` returns one hue at four alphas, so the
/// distinct-hue count is 1 (all bars near-grey on the same hue axis), and
/// the `>= 3` assertion fails for the documented spec reason.
///
/// SEAM-WITNESS-DIAGNOSTIC: P4.7.13 — bars sampled at their rendered
/// centers must span ≥3 distinct CHROMA directions; reproduces the
/// user-found monochrome-smear defect (count == 1 at HEAD).
/// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=pixel-witness;
/// mechanism=hue-direction clustering over rendered bar-center samples
#[test]
fn flame_graph_bars_use_at_least_three_distinct_phase_hues() {
    on_main(|| {
        // P4.15.17 / ruling-14 (B) — re-anchored to a layout-heavy/COLD frame.
        // Post-P4.15.13 swap + P4.15.15 nothing-dirty skip-gate, a steady warm
        // pane-as-root frame is skip-thin: its layout phase is near-zero so the
        // amber `layout::*` bars rasterize to the 3px MIN_TICK floor AND are
        // OVERDRAWN by the wide `paint::pass` step at the same depth/x — leaving
        // only blue (`frame`) + green (`paint::pass`/`widget::paint`) sampleable
        // = 2 chroma directions. We re-anchor (via
        // `common::flame_witness::new_selected_depth3_pane_harness`) to a
        // force-dirty signal-writing producer frame SELECTED into the pane and
        // laid out as a classic stacked flame: `frame`(blue, depth-0 root) /
        // `layout::pass`+`layout::solve`(amber, depth 1/2, LEFT of paint — not
        // overdrawn) / `paint::pass`+`widget::paint`(green, depth 1/2) /
        // `signal::set`(purple, depth 3, own band) → ≥3 (in fact 4) distinct
        // chroma directions. Assertion strength UNCHANGED (AP#18): a monochrome
        // opacity-tier render still clusters to ≤1 hue (the
        // `count_distinct_hues_separates_hue_from_brightness` companion pins the
        // measure). Combined with ruling-14 (A) which colors the `paint::pass` /
        // `signal::flush` structural step spans (so they no longer fall to the
        // grey `_` DEFAULT arm).
        let mut h = new_selected_depth3_pane_harness(3);

        // Read the rendered structure: each painted bar's name + rect, from
        // the SAME paint the framebuffer shows. The pane is the App root, so
        // we reach it through the harness's runtime arena (the P4.4.2 /
        // P4.7.1 downcast surface).
        let detailed = with_pane(&h, |pane| pane.painted_bars_detailed());
        assert!(
            !detailed.is_empty(),
            "[P4.7.13] expected the production drive to paint data-bearing \
             flame bars; got none (harness mis-wire — the pane rendered the \
             empty hint)."
        );

        // Sample the rendered pixel at each bar center. We compare the
        // ACTUAL painted colors, so the assertion is on rendered output —
        // not on `color_for_phase`'s return value.
        let mut samples: Vec<[u8; 4]> = Vec::new();
        let mut phases_seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for bar in &detailed {
            // Skip degenerate sub-pixel sliver bars (the in-flight frame's
            // ~MIN_TICK_PX marker): too narrow to sample a clean center.
            if bar.rect.size.width < 3.0 || bar.rect.size.height < 2.0 {
                continue;
            }
            if let Some(px) = sample_bar_center(&mut h, bar.rect) {
                if !is_background(px) {
                    samples.push(px);
                    phases_seen.insert(bar.name.clone());
                }
            }
        }

        // Sanity: the production drive must have rendered multiple phases —
        // otherwise the hue assertion is vacuous. The DevTools-pane subtree
        // emits `frame` + `widget::layout` + `widget::paint`.
        assert!(
            phases_seen.len() >= 3,
            "[P4.7.13] witness precondition: expected ≥3 distinct span \
             phases rendered (frame + widget::layout + widget::paint at \
             minimum); saw {phases_seen:?}. The hue assertion needs ≥3 \
             phases on screen to be meaningful."
        );

        let distinct_hues = count_distinct_hues(&samples);
        assert!(
            distinct_hues >= 3,
            "[P4.7.13] Frame Flame Graph bars must use ≥3 DISTINCT HUES \
             (one per span phase), not one hue at several alpha/brightness \
             tiers. Sampled {} bar pixels across phases {:?} but found only \
             {} distinct CHROMA direction(s). This is the user-found \
             monochrome-smear defect: `color_for_phase` \
             (flame_graph.rs:422-433) returns the single theme foreground \
             color at four alpha tiers, so every bar lands on ONE hue axis \
             and differs only in brightness. Re-author `color_for_phase` to \
             return a genuinely distinct, WCAG-legible hue per phase.",
            samples.len(),
            phases_seen,
            distinct_hues,
        );
    });
}

/// **Discrimination companion (not a separate AP#15 acceptance witness).**
/// Proves [`count_distinct_hues`] genuinely separates HUE from LUMINANCE:
/// a set of pixels that are ONE hue at several brightness levels (the
/// monochrome-defect shape) clusters to **1**; a set of three genuinely
/// different hues clusters to **3**. A counter that cannot tell a
/// brightness ramp from distinct hues would let the monochrome render pass
/// — this binds the `>= 3` flip to a measure that actually rejects it.
#[test]
fn count_distinct_hues_separates_hue_from_brightness() {
    // Monochrome ramp: ONE hue (a blue-ish text color) alpha-blended over a
    // dark-grey background at four levels — the HEAD `color_for_phase`
    // shape. All four are near-grey-to-blue on the SAME axis → ≤1 hue.
    let monochrome = [
        [0x33, 0x33, 0x36, 0xFF], // ~background
        [0x55, 0x55, 0x60, 0xFF],
        [0x88, 0x88, 0x99, 0xFF],
        [0xCC, 0xCC, 0xDD, 0xFF],
    ];
    assert!(
        count_distinct_hues(&monochrome) <= 1,
        "monochrome brightness ramp must cluster to ≤1 hue (it is the \
         defect shape); got {}",
        count_distinct_hues(&monochrome)
    );

    // Three genuinely different hues (blue, amber, green) — the fixed
    // per-phase shape. Each has a clearly different channel BALANCE.
    let distinct = [
        [0x2E, 0x6B, 0xE0, 0xFF], // blue   (b dominant)
        [0xE0, 0x9A, 0x20, 0xFF], // amber  (r>g, b low)
        [0x2E, 0xB0, 0x4A, 0xFF], // green  (g dominant)
    ];
    assert_eq!(
        count_distinct_hues(&distinct),
        3,
        "three genuinely distinct hues must cluster to 3"
    );
}

// ─── pane accessor ────────────────────────────────────────────────────────

/// Reach the `FrameFlameGraphPane` App root through the harness's runtime
/// arena and run `f` against it — the exact arena-downcast surface the
/// P4.4.2 / P4.7.1 witnesses use. The pane-render harness mounts the pane
/// AS the App root (`common/flame_witness.rs::new_pane_harness`), so the
/// `MAIN` runtime's root widget downcasts to `FrameFlameGraphPane`.
fn with_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("[P4.7.13] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

// The padding constants are pulled in to keep the import surface honest
// with the P4.4.1 witness even though the center-sample path derives its
// own physical coordinates; reference them so an unused-import lint never
// fires if the sampler is later refactored to scope to the viz box.
const _: f32 = VIZ_PADDING_LOGICAL + VIZ_TOP_OFFSET_LOGICAL;
