//! P5.0-i18n C6 (card **p5i18n-21**) — COVERAGE seam for the
//! **direction-sensitive breadcrumb chevron mirror**.
//!
//! # What this is (and is NOT) — RETARGETED by p5i18n-21 (now behavioral)
//!
//! This shipped as a **GREEN coverage seam** while there was no production
//! direction source to put a widget into RTL. **p5i18n-21 has now landed**
//! the direction-sensitive icon mirror + the `.flip_in_rtl(false)` opt-out +
//! (via p5i18n-19) the per-window `App::set_layout_direction` source threaded
//! onto `PaintCtx`. Per this file's documented conversion recipe, this is now
//! a **behavioral RTL-replay witness**: it renders the SAME breadcrumb under
//! `Ltr` then `Rtl` (via the production `WidgetApp::set_layout_direction`) and
//! reads the per-glyph ink-skew SIGN back from the real framebuffer through
//! production paint. The LTR baseline (prongs A/B) is the pre-condition the RTL
//! replay mutates FROM; PRONG C is now an ASSERT-PRESENT site pin (the
//! breadcrumb references `flip_in_rtl` + a direction read).
//!
//! Registry: docs/build/Phase5.0-i18n/INDEX.md (card p5i18n-21).
//! DO-NOT delete · DO-NOT `#[ignore]` · DO-NOT weaken the assertions: this is
//! the executable acceptance contract that the chevron mirror lands at the
//! RIGHT site reading the RIGHT input. AP#18: reverting the chevron mirror wrap
//! re-REDs RTL leg 1; reverting the `&& self.flip_in_rtl` gate re-REDs leg 2;
//! implementing the mirror as a whole-canvas flip re-REDs leg 1's
//! label-skew-preserved assertion.
//!
//! # Dimension / level
//!
//! WIDGET (`Breadcrumb`) × PIXEL, through the REAL production paint +
//! Skia raster pipeline (`HeadlessHarness`). No mock painter, no
//! return-value/trace proxy.
//!
//! # The spec-mandated behavior this card delivers (p5i18n-21)
//!
//! I18N.md §6 / ARCHITECTURE.md §17:6364 ("BiDi day one") make
//! direction-sensitive ICON sites mirror under RTL: the breadcrumb
//! `>` separator (`crates/openapp-widgets/src/breadcrumb.rs:524-530`),
//! the disclosure ▶/▼ (`disclosure_group.rs:68`), and the tree
//! disclosure triangle flip horizontally when the ambient base
//! direction is RTL — UNLESS the widget opts out with
//! `.flip_in_rtl(false)`. Critically, the segment LABEL text is NOT an
//! icon site and is NOT mirrored by this mechanism; under RTL the
//! label's own glyphs reorder via Skia/HarfBuzz base direction
//! (the B1 text slice, witnessed separately by
//! `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs`), they
//! are never canvas-mirrored. This LABEL-vs-CHEVRON asymmetry is what
//! defeats a whole-canvas mirror band-aid: a band-aid that mirrors the
//! entire surface would invert the label skew too, which the spec
//! forbids.
//!
//! # The TODAY observable this seam pins (band-aid-immune, not vacuous)
//!
//! Render a real 3-segment `Breadcrumb` (labels `L` / `M` / `X`, all
//! single-glyph, 3 < the default collapse threshold so NO ellipsis →
//! exactly TWO `>` chevrons between the three chips) through
//! `HeadlessHarness`. The chip-BACKGROUND rrects are painted at low
//! alpha (`Color::rgba(fg.., 24)`); the GLYPH ink is full fg alpha
//! (≥ ~64). A glyph-ink alpha floor (40, between 24 and 64) isolates
//! GLYPH ink only, so the symmetric chip-bg rect does not wash out the
//! per-glyph skew. The framebuffer is decomposed into the fixed
//! left-to-right cluster sequence `[ L  >  M  >  X ]` (clusters 0/2/4 =
//! labels; 1/3 = chevrons), and for each cluster we compute its
//! **horizontal ink-skew** = (ink x-centroid − geometric mid-x of that
//! cluster's own ink bbox) / bbox-half-width.
//!
//! Two prongs, both read at the pixel through real production paint:
//!
//!   * **PRONG A (load-bearing): the `>` chevron carries a DEFINITE,
//!     CONSISTENT horizontal ink-skew** — the invertible observable the
//!     RTL mirror flips. A horizontal mirror about a cluster's own bbox
//!     center maps centroid `cx → 2·mid − cx`, i.e. it SIGN-NEGATES the
//!     skew exactly. So "the chevron has a definite non-zero skew today"
//!     IS "the mirror has a sign to flip." We do NOT pin WHICH sign —
//!     the `>` glyph's exact skew sign is host-font dependent (on the
//!     dev host it is mildly LEFT-leaning, skew ≈ −0.09 at 13px). We pin
//!     that it is (a) clearly non-zero (|skew| ≥ 0.05) and (b) the SAME
//!     for BOTH chevrons (a real, reproducible glyph-shape property, not
//!     raster noise). Production draw:
//!     `LaidOutParagraph::from_simple_string(">", ..)` at `breadcrumb.rs:530`.
//!   * **PRONG B (band-aid trap — the LABEL is NOT an icon site): the
//!     `L` first-chip label carries a STRONG definite skew of its OWN**
//!     (its tall left vertical stroke ⇒ centroid well LEFT of center,
//!     skew ≈ −0.45 on the dev host). The mirror must flip the chevron
//!     skew WITHOUT flipping this label skew (labels reorder via Skia/
//!     HarfBuzz base direction, never canvas-mirrored — see prong rustdoc
//!     + `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs`).
//!     Pinning a strong, unambiguous label skew today makes the
//!     whole-canvas-mirror band-aid detectable: that band-aid would
//!     sign-flip BOTH the chevron AND this label, so the dual RTL replay
//!     "chevron flips, label holds" (below) has a non-vacuous label
//!     observable to check. Production draw: `breadcrumb.rs:554-561`.
//!
//! # The mutation that flips this seam (greenability / AP#18 contract)
//!
//! When p5i18n-21 lands, `breadcrumb.rs:524-530` consults the ambient
//! `ctx` base direction and, under RTL, horizontally mirrors the
//! chevron glyph box (and the disclosure/tree icons) UNLESS
//! `.flip_in_rtl(false)`. The acceptance RTL replay, runnable once an
//! RTL direction source exists (B2 / p5i18n-19 adds
//! `App::set_layout_direction` + threads resolved direction onto
//! `PaintCtx`):
//!
//!   1. Build the SAME breadcrumb under an RTL `PaintCtx`. Each chevron's
//!      ink-skew sign **flips** (its centroid mirrors about the chevron's
//!      own bbox center — a mirrored `>` is a `<`), while the `L` LABEL's
//!      skew sign is **preserved** (the label is not an icon site; its
//!      glyphs reorder via base direction but its per-glyph ink
//!      distribution is not canvas-mirrored, so its skew sign does not
//!      invert). A whole-canvas mirror band-aid FAILS this: it would also
//!      flip the label skew sign.
//!   2. Build it again with `.flip_in_rtl(false)`: each chevron's skew
//!      sign **matches the LTR baseline** even under RTL (mirror
//!      suppressed).
//!
//! AP#18 revert-replay: once that wiring lands, reverting the chevron
//! mirror at `breadcrumb.rs:524-530` must re-break replay prong (1)
//! (chevron stops flipping under RTL). Reverting the `.flip_in_rtl`
//! check must re-break replay prong (2). This GREEN seam holds the LTR
//! pre-condition those replays mutate FROM — if the chevron ever loses
//! its definite skew at the pixel (prong A goes vacuous) the mirror has
//! no observable to flip and the card is un-witnessable, so this seam
//! fails LOUDLY rather than silently rotting. (Verified non-vacuous:
//! raising the skew floor above the chevron's measured skew turns prong
//! A RED at the chevron assertion, not a setup error.)
//!
//! # CI-portability guard
//!
//! Glyph rasterization needs a host text font (Skia's default
//! `FontMgr`). `>` and Latin `L`/`M`/`X` are universally covered by any
//! sane default font, so unlike the Arabic RTL text probe this seam
//! needs no font-availability SKIP — Latin + ASCII punctuation always
//! renders. We still guard each cluster on a small minimum ink mass so a
//! degenerate near-empty raster fails as a PRECONDITION (setup), not as
//! a false skew reading; the exact-5-cluster precondition likewise
//! fails as setup if a label glyph splits on an exotic host font.
//!
//! # DEDUP
//!
//! - `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs` — RTL
//!   base-direction at the TEXT paint seam (centroid of a whole Text
//!   box), NOT the breadcrumb ICON (chevron) mirror, and NOT the
//!   icon-vs-label asymmetry. Disjoint observable + disjoint widget.
//! - `crates/openapp-widgets/tests/seam_10/seam_p4_9_6_focus_ring_boundary_pixel.rs`
//!   — breadcrumb FOCUS RING boundary pixels, not the chevron glyph.
//! No existing test reads the breadcrumb chevron's horizontal ink-skew
//! or contrasts it against the label. This seam is unique.
//!
//! # Anchors (re-derived by grep on this worktree, main@1782047d)
//!
//! - chevron draw site: `crates/openapp-widgets/src/breadcrumb.rs:524-530`
//!   (`LaidOutParagraph::from_simple_string(">", SEGMENT_FONT_SIZE,
//!   chevron_color)` then `ctx.painter.draw_paragraph(&chev, ..)`).
//! - label draw site: `breadcrumb.rs:554-561`.
//! - `Breadcrumb::new(Signal<Vec<T>>)`: `breadcrumb.rs:271`;
//!   `.label(..)`: `breadcrumb.rs:298`.
//! - `Breadcrumb` re-exported via `openapp::prelude::*`
//!   (`crates/openapp/src/lib.rs:1044`).
//! - `HeadlessHarness::{new,tick_n,physical_size,pixel_at,framebuffer_rgba}`:
//!   `crates/openapp-platform/src/headless.rs:259,573,327,660,638`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;

// `LayoutDirection` is on the umbrella (`openapp::LayoutDirection`, p5i18n-19)
// but not in the prelude glob — name it explicitly to drive the RTL replay.
use openapp::LayoutDirection;

use openapp_signals::Signal;
use skia_safe as _; // keep the dev-dep edge honest (harness owns the Surface)

/// Window viewport (logical px). WIDE so the three chips + two chevrons
/// lay out left-to-right without collapse (3 < default threshold 4), and
/// TALL enough for a comfortable single-line breadcrumb row.
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 120.0;

/// First-chip label — a single `L`. An `L` glyph piles its ink into the
/// tall LEFT vertical stroke + the short bottom serif, so its ink
/// centroid sits well LEFT of its bbox center (strong NEGATIVE skew,
/// empirically ≈ −0.45 on this host). This is the LABEL half of the
/// icon-vs-label asymmetry: a direction-sensitive ICON (the chevron)
/// mirrors under RTL, but this LABEL glyph does NOT — its ink
/// distribution must survive un-sign-flipped. A whole-canvas mirror
/// band-aid would wrongly invert this label's skew, which prong B traps.
const SKEWED_LABEL: &str = "L";

/// The middle + last chip labels — short, role here is only to force the
/// breadcrumb to render exactly TWO chevrons between the THREE chips.
const MID_LABEL: &str = "M";
const LAST_LABEL: &str = "X";

/// Glyph-ink alpha/deviation floor. The breadcrumb paints THREE layers
/// into the same band: the transparent window clear (max channel-dev 0
/// vs bg), the faint chip-BACKGROUND rrect (`Color::rgba(fg.., 24)` —
/// max channel-dev ~24 vs the window bg), and the GLYPH ink (label/
/// chevron text at full fg alpha — max channel-dev ≥ 64). To read GLYPH
/// ink only (and exclude the symmetric chip-bg rect, which would wash
/// out the per-glyph skew), a pixel counts as ink iff its max channel
/// deviation from the window bg EXCEEDS this floor — set comfortably
/// above the chip-bg's 24 and below the glyph's ~64+. Empirically
/// observed on this host: chip-bg α=24, glyph α∈{68,128,...}.
const GLYPH_INK_FLOOR: u8 = 40;

/// Minimum ink mass for a glyph cluster's skew to be statistically
/// meaningful. Below this the cluster is a degenerate raster and we fail
/// as a PRECONDITION, never as a false skew.
const CLUSTER_INK_FLOOR: u64 = 6;

/// A contiguous run of ink columns = one glyph cluster (a chip label or
/// a lone chevron), separated from its neighbors by a vertical gutter of
/// empty columns.
#[derive(Debug, Clone)]
struct Cluster {
    /// Inclusive left column of the cluster's ink bbox.
    x0: u32,
    /// Inclusive right column of the cluster's ink bbox.
    x1: u32,
    /// Ink-mass-weighted mean x (centroid) over the cluster.
    centroid_x: f64,
    /// Total ink pixel count in the cluster.
    ink: u64,
}

impl Cluster {
    /// Geometric center of the cluster's own ink bbox.
    fn bbox_mid(&self) -> f64 {
        (self.x0 as f64 + self.x1 as f64) / 2.0
    }

    /// Horizontal ink-skew, normalized to roughly [-1, +1] by the bbox
    /// half-width. POSITIVE ⇒ ink leans RIGHT (centroid right of bbox
    /// center, e.g. a `>`); NEGATIVE ⇒ ink leans LEFT (e.g. a
    /// left-heavy label). This is the sign the RTL mirror inverts for
    /// the chevron and must NOT invert for the label.
    fn skew(&self) -> f64 {
        let half = ((self.x1 as f64 - self.x0 as f64) / 2.0).max(1.0);
        (self.centroid_x - self.bbox_mid()) / half
    }
}

/// Is this pixel GLYPH ink? True iff its max per-channel deviation from
/// the window bg exceeds `floor` — i.e. it is the strong text-fg ink, not
/// the transparent window clear nor the faint chip-background rrect.
fn is_glyph_ink(px: [u8; 4], bg: [u8; 4], floor: u8) -> bool {
    px.iter()
        .zip(bg.iter())
        .any(|(a, b)| (*a as i16 - *b as i16).unsigned_abs() > floor as u16)
}

/// Decompose the breadcrumb row band `[0,w) × [y0,y1)` into horizontal
/// glyph clusters by scanning columns: a column is "inked" if it holds
/// ANY GLYPH-ink pixel (per [`is_glyph_ink`]) in the band; maximal runs of
/// inked columns separated by `min_gutter` empty columns are clusters.
/// The GLYPH-ink floor excludes the chip-background rrect so each
/// cluster's skew reflects only its text glyphs.
fn clusters_in_band(
    rgba: &[u8],
    width: u32,
    y0: u32,
    y1: u32,
    bg: [u8; 4],
    floor: u8,
    min_gutter: u32,
) -> Vec<Cluster> {
    let row_bytes = (width as usize) * 4;

    // Per-column ink pixel count + ink-weighted x accumulator. (x is the
    // same for every pixel in a column, so the accumulator is just
    // count*x; we keep it explicit for clarity / future-proofing.)
    let mut col_ink: Vec<u64> = vec![0; width as usize];
    for y in y0..y1 {
        for x in 0..width {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if is_glyph_ink(px, bg, floor) {
                col_ink[x as usize] += 1;
            }
        }
    }

    let mut clusters: Vec<Cluster> = Vec::new();
    let mut x = 0u32;
    let w = width;
    while x < w {
        if col_ink[x as usize] == 0 {
            x += 1;
            continue;
        }
        // Start of a cluster — extend over inked columns, tolerating
        // internal gutters strictly smaller than `min_gutter` (so the
        // thin `>` strokes / multi-stroke labels don't shatter into
        // sub-clusters).
        let start = x;
        let mut last_inked = x;
        let mut sum_ink: u64 = 0;
        let mut sum_xw: u128 = 0;
        let mut cur = x;
        while cur < w {
            if col_ink[cur as usize] > 0 {
                last_inked = cur;
                sum_ink += col_ink[cur as usize];
                sum_xw += (col_ink[cur as usize] as u128) * (cur as u128);
                cur += 1;
            } else {
                // Count the run of empty columns; stop the cluster only
                // if the gutter is wide enough to be an inter-cluster gap.
                let mut run = cur;
                while run < w && col_ink[run as usize] == 0 {
                    run += 1;
                }
                if run - cur >= min_gutter || run == w {
                    break;
                }
                cur = run;
            }
        }
        let centroid_x = if sum_ink == 0 {
            (start as f64 + last_inked as f64) / 2.0
        } else {
            (sum_xw as f64) / (sum_ink as f64)
        };
        clusters.push(Cluster {
            x0: start,
            x1: last_inked,
            centroid_x,
            ink: sum_ink,
        });
        x = last_inked + 1;
    }
    clusters
}

/// The per-glyph skews of a rendered 3-segment breadcrumb, decomposed from the
/// real framebuffer into the fixed left-to-right cluster sequence
/// `[ L  >  M  >  X ]`.
#[derive(Debug, Clone)]
struct BreadcrumbSkews {
    /// The two `>` chevron clusters' horizontal ink-skews (clusters 1 + 3).
    chevrons: Vec<f64>,
    /// The first chip's `L` label cluster horizontal ink-skew (cluster 0).
    first_label: f64,
}

/// Render a REAL 3-segment breadcrumb (labels `L` / `M` / `X` ⇒ exactly two `>`
/// chevrons, 3 < the default collapse threshold) through the production
/// `Runtime → paint → SkiaPainter` pipeline (`HeadlessHarness`) under the given
/// base `direction` and `flip_in_rtl` opt-out, then decompose the framebuffer
/// into the fixed `[ L > M > X ]` cluster sequence and return the chevron +
/// first-label ink-skews.
///
/// `direction` is threaded onto the window via the production
/// `WidgetApp::set_layout_direction(WindowId::MAIN, ..)` (p5i18n-19) BEFORE the
/// first tick, so the runtime resolves it and threads it onto `PaintCtx` for
/// the paint pass — the same per-frame direction source production uses. NO
/// mock painter, NO transform-log proxy: the skews are read from the rasterized
/// ink only.
fn image_bytes(image: &openapp_paint::Image) -> Vec<u8> {
    use openapp_paint::Painter;
    let (width, height) = (image.width(), image.height());
    assert!(width > 0 && height > 0, "missing chevron artwork");
    let surface = skia_safe::surfaces::raster_n32_premul((width as i32, height as i32)).unwrap();
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.clear_active_clip(openapp_paint::Color::rgba(0, 0, 0, 0));
    painter.draw_image(
        image,
        openapp_geo::space::Rect::new(0.0, 0.0, width as f32, height as f32),
    );
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut pixels = vec![0; width as usize * height as usize * 4];
    assert!(surface.read_pixels(&info, &mut pixels, width as usize * 4, (0, 0)));
    assert!(
        pixels.chunks_exact(4).any(|p| p[3] > 0),
        "empty chevron artwork"
    );
    pixels
}

fn render_breadcrumb_skews(direction: LayoutDirection, flip_in_rtl: bool) -> BreadcrumbSkews {
    let path = Signal::new(vec![
        SKEWED_LABEL.to_string(),
        MID_LABEL.to_string(),
        LAST_LABEL.to_string(),
    ]);
    let crumb =
        || WidgetApp::root(Breadcrumb::new(path, |s: &String| s.clone()).flip_in_rtl(flip_in_rtl));

    let app = WidgetApp::new_once(crumb);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: WIN_W,
            height: WIN_H,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .window_config(openapp::WindowConfig::default().layout_direction(direction))
            .install(__w606_mount_app)
    };
    // Production direction source: the window opens with `direction` (its
    // config; api-deref-removal).

    let probe = openapp_paint::test_support::scene::SceneProbe::default();
    harness.observe_scene(probe.clone());
    // Settle the mount, then require a complete actual scene: an idle tick
    // intentionally replaces the probe with an empty operation sequence.
    let _ = harness.now();
    harness.tick();
    harness
        .app()
        .inner()
        .runtime(harness.window_id())
        .unwrap()
        .mark_window_paint_dirty_for_test();
    harness.tick();

    let (pw, ph) = harness.physical_size();
    let bg = harness.pixel_at(pw - 2, ph - 2);
    let rgba = harness.framebuffer_rgba();

    // Locate the breadcrumb's single GLYPH row band.
    let row_bytes = (pw as usize) * 4;
    let mut top: Option<u32> = None;
    let mut bottom: u32 = 0;
    for y in 0..ph {
        let mut row_has_glyph = false;
        for x in 0..pw {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if is_glyph_ink(px, bg, GLYPH_INK_FLOOR) {
                row_has_glyph = true;
                break;
            }
        }
        if row_has_glyph {
            if top.is_none() {
                top = Some(y);
            }
            bottom = y;
        }
    }
    let top = top.expect(
        "[seam chevron PRECONDITION] no inked rows at all — the breadcrumb painted \
         nothing. (Setup invariant: the widget must render.)",
    );
    let y0 = top;
    let y1 = bottom + 1;

    let min_gutter = 3u32;
    let clusters = clusters_in_band(&rgba, pw, y0, y1, bg, GLYPH_INK_FLOOR, min_gutter);
    let inked: Vec<&Cluster> = clusters
        .iter()
        .filter(|c| c.ink >= CLUSTER_INK_FLOOR)
        .collect();
    assert_eq!(
        inked.len(),
        5,
        "[seam chevron PRECONDITION] expected EXACTLY 5 glyph clusters \
         (L > M > X ⇒ [label,chevron,label,chevron,label]), found {} (≥{CLUSTER_INK_FLOOR}px \
         ink each). clusters={clusters:?}. direction={direction:?}, flip_in_rtl={flip_in_rtl}, \
         window {pw}x{ph}, band y=[{y0},{y1}). (Setup invariant — not the witnessed observable.)",
        inked.len(),
    );
    // POSITIONAL chevron identification: clusters 1 + 3 are the `>` separators.
    let chevrons = vec![inked[1].skew(), inked[3].skew()];
    // The actual icon resources and declared boxes must match exactly;
    // sampling phase may change thresholded columns.
    let observation = probe.frame();
    let images = observation.scene.image_inputs().collect::<Vec<_>>();
    assert_eq!(
        images.len(),
        2,
        "exactly two actual chevron images must be submitted"
    );
    assert_eq!(
        images[0].1.size, images[1].1.size,
        "chevron boxes have identical declared size"
    );
    assert_eq!(
        images[0].1.origin.y, images[1].1.origin.y,
        "chevron boxes share their vertical placement"
    );
    assert_eq!(
        image_bytes(images[0].0),
        image_bytes(images[1].0),
        "both chevrons use byte-identical non-empty artwork"
    );
    BreadcrumbSkews {
        chevrons,
        // The first logical chip moves to the rightmost cluster in RTL.
        first_label: inked[if direction.is_rtl() { 4 } else { 0 }].skew(),
    }
}

/// Minimum |skew| for a glyph to count as "definitely asymmetric" — comfortably
/// clear of sub-pixel-hinting float noise.
const SKEW_EPS: f64 = 0.05;

#[test]
fn breadcrumb_chevron_has_definite_invertible_skew_label_skew_distinct_seam() {
    on_main(|| {
        // ════════════════════════════════════════════════════════════════
        // LTR BASELINE (PRONG A + B) — the pre-condition the RTL replay
        // mutates FROM. Render the 3-segment breadcrumb under the default
        // `Ltr` base direction; read the chevron + first-label skews from the
        // real framebuffer. (p5i18n-21 landed, so this is now the
        // pre-condition leg of the behavioral RTL-replay witness — the
        // previous "coverage seam" framing.)
        // ════════════════════════════════════════════════════════════════
        let ltr = render_breadcrumb_skews(LayoutDirection::Ltr, true);

        // ── PRONG A (load-bearing): the two `>` chevrons carry a DEFINITE,
        //    CONSISTENT horizontal ink-skew — the invertible observable the
        //    RTL mirror flips. A horizontal mirror about a cluster's own bbox
        //    center maps centroid `cx → 2·mid − cx`, i.e. it SIGN-NEGATES the
        //    skew. So "the chevron has a definite non-zero skew" IS "the
        //    mirror has a sign to flip." We pin |skew| ≥ EPS + both chevrons
        //    share one sign (a real glyph-shape property, not raster noise).
        for (i, &s) in ltr.chevrons.iter().enumerate() {
            assert!(
                s.abs() >= SKEW_EPS,
                "[chevron — `>` skew too small to mirror] LTR chevron #{i} has ink-skew \
                 {s:.3} (|skew| must be ≥ {SKEW_EPS}). The `>` glyph (production draw \
                 `from_simple_string(\">\", ..)`, breadcrumb.rs) must carry a DEFINITE \
                 horizontal asymmetry for the RTL mirror to have a sign to invert. \
                 If the chevron is ~symmetric the mirror is unobservable."
            );
        }
        assert!(
            ltr.chevrons.len() == 2 && ltr.chevrons[0].signum() == ltr.chevrons[1].signum(),
            "[chevron — chevrons disagree in skew sign] the two production `>` chevrons \
             must share one skew sign (identical glyph ⇒ identical asymmetry); got \
             {chevrons:?}. Disagreement means the cluster split mis-identified a label as \
             a chevron, or the raster is unstable.",
            chevrons = ltr.chevrons,
        );

        // ── PRONG B (band-aid trap — the LABEL is NOT an icon site): the `L`
        //    first-chip label carries a STRONG definite skew of its OWN (tall
        //    left stroke ⇒ centroid well LEFT of center, ≈ −0.45 on this host).
        //    The RTL mirror flips the chevron WITHOUT flipping this label — so
        //    a whole-canvas-mirror band-aid (which would invert BOTH) is
        //    detectable via leg 1's label-skew-preserved assertion. Pinning a
        //    strong, unambiguous label skew here makes that trap non-vacuous.
        assert!(
            ltr.first_label.abs() >= SKEW_EPS,
            "[chevron — label skew too small for the band-aid trap] LTR first-chip label \
             (`{SKEWED_LABEL}`) has ink-skew {skew:.3} (|skew| must be ≥ {SKEW_EPS}). The \
             label glyph must carry a DEFINITE asymmetry of its own so the \
             whole-canvas-mirror band-aid trap is non-vacuous: a band-aid that mirrors the \
             entire surface would sign-flip THIS label skew, which the spec forbids \
             (labels are not icon sites).",
            skew = ltr.first_label,
        );

        // ════════════════════════════════════════════════════════════════
        // PRONG C (structural pin — converted ABSENT→PRESENT per the card):
        // the production breadcrumb now references BOTH `flip_in_rtl` AND a
        // base-direction source, at the RIGHT site (the breadcrumb). This
        // catches a partial implementation that wires a direction source but
        // adds `.flip_in_rtl` somewhere OTHER than the breadcrumb, or vice
        // versa. The behavioral RTL legs below are the load-bearing proof;
        // this is the cheap belt-and-suspenders site pin.
        // ════════════════════════════════════════════════════════════════
        let src_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/openapp-widgets/src/breadcrumb.rs");
        let src = std::fs::read_to_string(&src_path).unwrap_or_else(|e| {
            panic!(
                "[chevron PRECONDITION] cannot read production breadcrumb source at \
                 {src_path:?}: {e}. (Setup invariant — the structural site pin needs the \
                 source.)"
            )
        });
        // Re-anchored by card glyph-icons: the chevron separator is a template
        // icon now — `glyph_icon::draw_glyph_icon(.., SEPARATOR_CHEVRON, ..)` in
        // the `BreadcrumbSeparator::Chevron` arm — not a `from_simple_string(">")`
        // text glyph. Whitespace-collapsed, so the pin holds the SEMANTIC fact
        // (the chevron glyph is drawn at the breadcrumb site) through any
        // formatting.
        let src_collapsed: String = src.split_whitespace().collect();
        assert!(
            src_collapsed.contains("draw_glyph_icon(")
                && src_collapsed.contains("SEPARATOR_CHEVRON,"),
            "[chevron — draw site moved] the production chevron draw no longer goes \
             through `draw_glyph_icon(.., SEPARATOR_CHEVRON, ..)` (whitespace-collapsed). \
             Re-anchor this witness. src={src_path:?}."
        );
        // p5i18n-21 LANDED: both the opt-out builder/field AND a direction read
        // must be PRESENT in the breadcrumb (at the right site).
        let mentions_flip = src.contains("flip_in_rtl");
        let mentions_direction = src.contains("ctx.direction")
            || src.contains("LayoutDirection")
            || src.contains("is_rtl");
        assert!(
            mentions_flip && mentions_direction,
            "[chevron — direction wiring missing from the breadcrumb] p5i18n-21 must wire \
             BOTH the `.flip_in_rtl` opt-out (present={mentions_flip}) AND a base-direction \
             read (present={mentions_direction}) INTO the breadcrumb — a partial \
             implementation that adds one without the other, or mirrors via a different \
             widget, fails here. src={src_path:?}."
        );

        // ════════════════════════════════════════════════════════════════
        // RTL REPLAY LEG 1 — chevron flips, label holds (the band-aid trap).
        // Render the SAME breadcrumb under an RTL base direction
        // (`set_layout_direction(MAIN, Rtl)`). Each chevron's ink-skew SIGN
        // flips vs the LTR baseline (a mirrored `>` reads as a `<`), while the
        // `L` LABEL's skew SIGN is PRESERVED (the label is not an icon site;
        // it is not canvas-mirrored). A whole-canvas mirror band-aid FAILS:
        // it would sign-flip BOTH the chevron AND the label.
        // ════════════════════════════════════════════════════════════════
        let rtl = render_breadcrumb_skews(LayoutDirection::Rtl, true);
        for (i, (&ltr_s, &rtl_s)) in ltr.chevrons.iter().zip(rtl.chevrons.iter()).enumerate() {
            assert!(
                ltr_s.signum() != rtl_s.signum() && rtl_s.abs() >= SKEW_EPS,
                "[RTL leg 1 — chevron did NOT mirror] chevron #{i} skew under RTL ({rtl_s:.3}) \
                 must SIGN-FLIP vs the LTR baseline ({ltr_s:.3}) — the production mirror \
                 reflects the `>` glyph box about its own center under an RTL `PaintCtx`. \
                 Same sign ⇒ the chevron did not mirror (the mirror wrap or the direction \
                 read at breadcrumb.rs is missing/broken). full LTR={ltr_chev:?} RTL={rtl_chev:?}.",
                ltr_chev = ltr.chevrons,
                rtl_chev = rtl.chevrons,
            );
        }
        // The band-aid trap: the LABEL skew sign is PRESERVED under RTL.
        assert!(
            ltr.first_label.signum() == rtl.first_label.signum()
                && rtl.first_label.abs() >= SKEW_EPS,
            "[RTL leg 1 — LABEL was canvas-mirrored (band-aid)] the `L` first-chip label \
             skew sign under RTL ({rtl:.3}) must MATCH the LTR baseline ({ltr:.3}): the \
             label is NOT an icon site and must not be canvas-mirrored (its glyphs reorder \
             via base direction, never flipped about a box center). A sign flip here means \
             the mirror was implemented as a whole-canvas / global-matrix flip instead of \
             a per-glyph-box flip at the chevron site — the exact band-aid this prong traps.",
            rtl = rtl.first_label,
            ltr = ltr.first_label,
        );

        // ════════════════════════════════════════════════════════════════
        // RTL REPLAY LEG 2 — `.flip_in_rtl(false)` suppresses the mirror.
        // Render the breadcrumb built `.flip_in_rtl(false)` under the SAME RTL
        // base direction. Each chevron's skew SIGN now MATCHES the LTR baseline
        // (the opt-out is honored at the icon site — the mirror is suppressed).
        // ════════════════════════════════════════════════════════════════
        let rtl_no_flip = render_breadcrumb_skews(LayoutDirection::Rtl, false);
        for (i, (&ltr_s, &noflip_s)) in ltr
            .chevrons
            .iter()
            .zip(rtl_no_flip.chevrons.iter())
            .enumerate()
        {
            assert!(
                ltr_s.signum() == noflip_s.signum() && noflip_s.abs() >= SKEW_EPS,
                "[RTL leg 2 — .flip_in_rtl(false) was NOT honored] chevron #{i} skew under \
                 RTL with `.flip_in_rtl(false)` ({noflip_s:.3}) must MATCH the LTR baseline \
                 ({ltr_s:.3}) — the opt-out suppresses the mirror at the chevron site. A \
                 sign flip here means the `&& self.flip_in_rtl` gate is missing (the chevron \
                 mirrors even when opted out). LTR={ltr_chev:?} RTL-no-flip={noflip:?}.",
                ltr_chev = ltr.chevrons,
                noflip = rtl_no_flip.chevrons,
            );
        }
    });
}
