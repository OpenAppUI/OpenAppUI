//! **P4.13 coverage probe [layout/pixel] — a `Row` `gap` produces an
//! OBSERVABLE unpainted vertical band between two opaque children in the
//! rendered frame (positive-path / correctness; GREEN if the feature
//! works).**
//!
//! # Seam
//!
//! The full Row-gap → paint → raster pipeline, exercised through the
//! production-shape in-process pixel harness:
//!
//!   `WidgetApp::new(Box::new(row().gap(GAP).child(box0).child(box1)))`
//!     → `HeadlessHarness::new(app, size)` (crates/openapp-platform/src/headless.rs:259)
//!       → `HeadlessHarness::tick()`        (headless.rs:486 — pre-clears to App clear color)
//!         → `App::draw(MAIN, &mut SkiaPainter, size)`
//!           → `Runtime::layout` (tight root viewport) → `Row::__lay_out_children`
//!             → `flex_helper.rs::lay_out_flex_with_rects_runtime` (rects-out, gap stride)
//!           → `Runtime::paint` → `paint_subtree` recursive `children()` walk
//!             → `Container::paint` → `SkiaPainter::fill_rrect` (the opaque box fill)
//!               → solid-color pixels on the harness's owned `skia_safe::Surface`.
//!
//! The pixel observable is read back from the harness framebuffer
//! (`framebuffer_rgba` / `pixel_at`) — the same `Surface::read_pixels`
//! path the other P4.13 pixel probes use.
//!
//! # What it pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! Two OPAQUE, DISTINCTLY-COLORED containers
//! (`container().background(Solid).child(spacer())` — a host-INDEPENDENT
//! flex-grow fill, no font shaping) laid out in a `row().gap(GAP)`. Under
//! the tight root viewport the two flex children each grow to fill HALF of
//! the remaining width (`(WIN_W − GAP) / 2`) and stretch to the full
//! cross-axis height — leaving a SINGLE vertical strip between them that
//! NEITHER child paints: the `gap`. The window-clear shows through there.
//!
//! Classifying each pixel on the horizontal center scan line as
//! child0-RED / child1-BLUE / NEITHER (clear), a correct pipeline yields
//! exactly three contiguous regions left-to-right:
//!
//!   1. child0's solid RED ink — a run starting at x ≈ 0,
//!   2. an UNPAINTED (neither-child) clear band ≈ `GAP * scale` px wide,
//!   3. child1's solid BLUE ink — a run ending at x ≈ WIN_W*scale.
//!
//! The probe asserts, on that scan line:
//!   * a RED run and a BLUE run both exist, RED entirely left of BLUE,
//!   * the gap region between them is the SAME clear color edge-to-edge
//!     (a real unpainted band, not a third painted child), AND
//!   * the measured width of that neither-child band is within tolerance
//!     of `GAP * scale` — the LOAD-BEARING assertion.
//!
//! A second ZERO-GAP control (`row()` with no `.gap`) renders the two
//! children ADJACENT: on the same scan line the RED run and the BLUE run
//! TOUCH (the red→blue transition has NO intervening clear band). This
//! control proves the measured band in the gapped case is genuinely
//! caused by the gap (not by an unrelated inter-box seam), making the
//! gapped assertion non-vacuous.
//!
//! Classifying by the two CHILD colors (not by a pre-sampled background
//! corner) is deliberate: the flex children fill the entire frame except
//! the gap strip, so there is no guaranteed clear corner — the gap band
//! IS the only clear region, and we identify it precisely as the pixels
//! that match NEITHER child color.
//!
//! # Why this is NOT a duplicate
//!
//! - `crates/openapp-widgets/tests/probe_3/probe_p413_cov_layout_row_gap_exact_stride_runtime.rs`
//!   pins the SAME gap but at the LAYOUT (Rect-geometry) level via
//!   `Runtime::bounds_for_test_support()` — it never paints a pixel.
//! - `tests/probe_p413_text_pixel_rows.rs` (probe T7) scans a COLUMN at
//!   the pixel level (inter-ROW vertical separators of TEXT glyphs); it
//!   does NOT test a ROW main-axis gap, uses font-shaped glyph ink (host
//!   dependent), and is an intended RED defect witness.
//! - Container goldens / `container_paint` assert a fill exists but never
//!   assert a Row gap as a measured unpainted PIXEL band.
//!
//! This is the FIRST probe to prove the Row gap is OBSERVABLE in painted
//! pixels (an unpainted band of width ≈ gap*scale) end-to-end through the
//! production paint + raster path.
//!
//! # Status
//!
//! GREEN if the Row gap renders as a measurable unpainted band. If the
//! RED and BLUE runs abut with no band (gap dropped at paint/raster time)
//! or the band is the wrong width, the probe is an HONEST RED witness of a
//! NEW pixel-level Row-gap defect beyond the known set — kept honest (no
//! fix / no weaken / no `#[ignore]`).
//!
//! # PIXEL-CAUTION compliance
//!
//! Opaque solid-fill containers (NO font rasterization) — the observable
//! is host-INDEPENDENT structure/range (the band WIDTH and the child-run
//! boundaries), never exact glyph bytes. The assertion is a range/
//! structure check with a sub-pixel tolerance, per the PIXEL CAUTION.
//!
//! # Anchors (re-derived on this worktree, phase4.13-tests)
//!
//! - `HeadlessHarness::new` / `pixel_at` / `tick_n`:
//!   `crates/openapp-platform/src/headless.rs` (:259 / :640 / :553);
//!   pre-clear to `App::clear_color(MAIN)` in `tick`.
//! - Row builder + gap: `crates/openapp-widgets/src/row.rs`,
//!   `flex_helper.rs::lay_out_flex_with_rects_runtime`.
//! - Container background fill: `crates/openapp-widgets/src/container.rs`
//!   (`background` :206, `fill_rrect` :361).
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×pixel; kind=correctness; mechanism=two-opaque-distinctly-
//! colored-flex-children-in-a-Row-with-a-nonzero-gap-must-render-an-
//! unpainted-clear-band-of-width-≈-gap*scale-between-their-ink-runs-on-the-
//! center-scan-line-while-the-zero-gap-control-renders-them-adjacent;
//! P4.13 positive-path GREEN coverage probe`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp_platform::app::App;
use openapp_platform::headless::HeadlessHarness;
use openapp_widgets::spacer;

/// Configured Row gap between the two children (logical px). The
/// LOAD-BEARING quantity: the two painted child runs must be separated by
/// an unpainted band of this width (× scale). Comfortably larger than the
/// sub-pixel tolerance so a dropped or doubled gap can never hide inside
/// EPS.
const GAP: f32 = 40.0;

/// Window viewport (logical px). The two flex children split the
/// remaining `WIN_W − GAP` width evenly. Tall enough that the center scan
/// line lands squarely inside both children's cross-axis stretch.
const WIN_W: f32 = 480.0;
const WIN_H: f32 = 200.0;

/// child0 fill — opaque RED (R dominant). Distinct from child1 and from
/// the (light) window-clear.
const C0: (u8, u8, u8) = (0xE0, 0x10, 0x10);

/// child1 fill — opaque BLUE (B dominant). Distinct from child0.
const C1: (u8, u8, u8) = (0x10, 0x10, 0xE0);

/// Sub-pixel tolerance for the measured band width (physical px). Anti-
/// aliased fill edges + sub-pixel layout rounding move the detected
/// boundary by at most a pixel or two; far smaller than the smallest
/// defect signal (a dropped gap collapses the band from `GAP*scale` to 0;
/// a doubled gap jumps it to `2*GAP*scale`). An EPS-sized drift can never
/// flip the verdict.
const BAND_EPS_PX: f32 = 4.0;

/// Per-channel tolerance for "is this pixel child color `c`?". Saturated
/// fills land within a couple of LSBs of the requested color; the two
/// child colors and the light clear differ on the order of 200, so a
/// tolerance of 40 cleanly separates the three classes.
const COLOR_TOL: i32 = 40;

/// Pixel classification on the scan line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Red,
    Blue,
    Clear,
}

/// Classify a framebuffer pixel as child0 (RED), child1 (BLUE), or
/// neither (CLEAR — the unpainted window-clear showing through the gap).
fn classify(px: [u8; 4]) -> Class {
    let near = |p: [u8; 4], c: (u8, u8, u8)| {
        (p[0] as i32 - c.0 as i32).abs() <= COLOR_TOL
            && (p[1] as i32 - c.1 as i32).abs() <= COLOR_TOL
            && (p[2] as i32 - c.2 as i32).abs() <= COLOR_TOL
    };
    if near(px, C0) {
        Class::Red
    } else if near(px, C1) {
        Class::Blue
    } else {
        Class::Clear
    }
}

/// Classify every pixel on physical row `y` into RED / BLUE / CLEAR.
fn classify_line<A: App>(harness: &mut HeadlessHarness<A>, y: u32) -> Vec<Class> {
    let (pw, _ph) = harness.physical_size();
    (0..pw).map(|x| classify(harness.pixel_at(x, y))).collect()
}

/// Build a flex-grow opaque box of solid `color`. `container()` with no
/// fixed child grows to fill its flex share and stretches on the cross
/// axis; the `spacer()` child keeps it a leaf-shaped fill with no glyph
/// ink. The container paints its full bounds with the solid color.
fn opaque_box(color: Color) -> Container {
    container().background(Paint::Solid(color)).body(spacer())
}

fn rgb(c: (u8, u8, u8)) -> Color {
    Color::rgb(c.0, c.1, c.2)
}

/// `[first_index, last_index_exclusive)` of the first contiguous run of
/// `want` in `line`, or `None` if absent.
fn first_run(line: &[Class], want: Class) -> Option<(usize, usize)> {
    let start = line.iter().position(|&c| c == want)?;
    let mut end = start;
    while end < line.len() && line[end] == want {
        end += 1;
    }
    Some((start, end))
}

/// `[first_index, last_index_exclusive)` of the LAST contiguous run of
/// `want` in `line`, or `None` if absent.
fn last_run(line: &[Class], want: Class) -> Option<(usize, usize)> {
    let end = line.iter().rposition(|&c| c == want)? + 1;
    let mut start = end;
    while start > 0 && line[start - 1] == want {
        start -= 1;
    }
    Some((start, end))
}

// SEAM-TEST-TAXONOMY: cell=layout × pixel; kind=correctness; mechanism=two-opaque-distinctly-colored-flex-children-in-a-Row-with-a-nonzero-gap-must-render-an-unpainted-clear-band-of-width-≈-gap*scale-between-their-ink-runs-on-the-center-scan-line; zero-gap-control-renders-them-adjacent
#[test]
fn row_gap_renders_unpainted_band_between_two_opaque_children() {
    on_main(|| {
        // ── GAPPED case: row().gap(GAP) of two distinct opaque boxes. ──
        let gapped = || {
            WidgetApp::root(
                row()
                    .gap(GAP)
                    .child(opaque_box(rgb(C0)))
                    .child(opaque_box(rgb(C1))),
            )
        };
        let app = WidgetApp::new(gapped);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIN_W,
                height: WIN_H,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // First frame carries registration-time side effects; the second
        // is the steady-state paint.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();
        // scale = physical / logical (default harness scale = 1.0, so
        // scale ≈ 1.0; derive it rather than assume so the band math holds
        // if the default ever changes).
        let scale = pw as f32 / WIN_W;

        // Scan line through the vertical center (both children stretch the
        // full cross-axis height, so the mid line is well inside both).
        let scan_y = ph / 2;
        let line = classify_line(&mut harness, scan_y);

        // ── Locate the RED run (child0, leftmost) and the BLUE run
        //    (child1, rightmost). Both MUST exist for the gap to sit
        //    between two distinct children.
        let red = first_run(&line, Class::Red).unwrap_or_else(|| {
            panic!(
                "[probe row-gap-pixel] no RED (child0) run on the center scan line y={scan_y}; \
                 child0's opaque fill must paint. line classes (first 64): {:?}",
                &line[..line.len().min(64)]
            )
        });
        let blue = last_run(&line, Class::Blue).unwrap_or_else(|| {
            panic!(
                "[probe row-gap-pixel] no BLUE (child1) run on the center scan line y={scan_y}; \
                 child1's opaque fill must paint. line classes (last 64): {:?}",
                &line[line.len().saturating_sub(64)..]
            )
        });

        assert!(
            red.1 <= blue.0,
            "[probe row-gap-pixel] child0 (RED [{r0}, {r1})) must lie entirely LEFT of child1 \
             (BLUE [{b0}, {b1})) on the row main axis; got overlap/inversion. \
             scale={scale}, GAP={GAP}.",
            r0 = red.0,
            r1 = red.1,
            b0 = blue.0,
            b1 = blue.1,
        );

        // ── The region BETWEEN the RED run's right edge and the BLUE
        //    run's left edge is `[red.1, blue.0)`. It must be ALL CLEAR
        //    (the unpainted gap) — a single contiguous neither-child band,
        //    not another painted child.
        let band_lo = red.1;
        let band_hi = blue.0;
        assert!(
            band_hi > band_lo,
            "[probe row-gap-pixel] the RED and BLUE child runs TOUCH (red ends {band_lo}, blue \
             begins {band_hi}) — there is NO unpainted gap band between them. The Row gap was \
             dropped at paint/raster time. scale={scale}, GAP={GAP}."
        );
        let all_clear = line[band_lo..band_hi].iter().all(|&c| c == Class::Clear);
        assert!(
            all_clear,
            "[probe row-gap-pixel] the region between child0 and child1 ([{band_lo}, {band_hi})) \
             must be entirely the unpainted window-clear (CLEAR); it contained painted \
             (RED/BLUE) pixels: {:?}. A correct gap is a pure-background strip.",
            &line[band_lo..band_hi],
        );

        // ── LOAD-BEARING — the unpainted band width ≈ GAP*scale px. ────
        let measured_band_px = (band_hi - band_lo) as f32;
        let expected_band_px = GAP * scale;
        assert!(
            (measured_band_px - expected_band_px).abs() <= BAND_EPS_PX,
            "[probe row-gap-pixel] the UNPAINTED band between child0 and child1 must be \
             ≈ GAP*scale px.\n\
             \n\
               configured gap   : {GAP} logical px  (× scale {scale} = {expected_band_px} physical px)\n\
               measured band    : {measured_band_px} physical px  (= blue.0 {band_hi} − red.1 {band_lo})\n\
               child0 RED run    : [{r0}, {r1})\n\
               child1 BLUE run   : [{b0}, {b1})\n\
             \n\
             A band of 0 means the gap was dropped (fills abut); a doubled band means it was \
             applied twice; a wrong width means the cross-axis gap leaked or the stride is \
             wrong. The Row gap MUST surface as an unpainted band of width ≈ gap*scale between \
             the two opaque children's ink.",
            r0 = red.0,
            r1 = red.1,
            b0 = blue.0,
            b1 = blue.1,
        );

        // ── ZERO-GAP CONTROL — the SAME two boxes in a row() with NO gap
        //    render ADJACENT: the RED run and the BLUE run TOUCH (red.1 ==
        //    blue.0), with NO clear band between. Proves the gapped band
        //    is caused by the gap, not an unrelated inter-box seam.
        let ungapped =
            || WidgetApp::root(row().child(opaque_box(rgb(C0))).child(opaque_box(rgb(C1))));
        let app2 = WidgetApp::new(ungapped);
        let mut harness2 = {
            let __w606_mount_app = app2;
            let __w606_mount_size = Size {
                width: WIN_W,
                height: WIN_H,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness2.now();
            for _ in 0..__w606_frame_count {
                let _ = harness2.tick();
            }
        };

        let (_pw2, ph2) = harness2.physical_size();
        let scale2 = harness2.physical_size().0 as f32 / WIN_W;
        let scan_y2 = ph2 / 2;
        let line2 = classify_line(&mut harness2, scan_y2);

        let red2 = first_run(&line2, Class::Red).expect(
            "[probe row-gap-pixel CONTROL] zero-gap row must paint a RED (child0) run on the \
             center line",
        );
        let blue2 = last_run(&line2, Class::Blue).expect(
            "[probe row-gap-pixel CONTROL] zero-gap row must paint a BLUE (child1) run on the \
             center line",
        );
        assert!(
            red2.1 <= blue2.0,
            "[probe row-gap-pixel CONTROL] child0 RED [{:?}] must lie left of child1 BLUE [{:?}].",
            red2,
            blue2,
        );
        // The clear band between the two children in the zero-gap control
        // must be (near) ZERO: the boxes butt together. Allow a hairline
        // AA seam, but it must be far below the gapped band's ≈GAP*scale.
        let control_band_px = (blue2.0 - red2.1) as f32;
        assert!(
            control_band_px < GAP * scale2 * 0.5,
            "[probe row-gap-pixel CONTROL] zero-gap row must render the two children ADJACENT \
             (no clear band between them); measured an interior clear band of {control_band_px} \
             physical px (>= half of GAP*scale = {half}). red2={red2:?}, blue2={blue2:?}. If a \
             gap-sized band appears with NO configured gap, the row is inserting phantom \
             spacing.",
            half = GAP * scale2 * 0.5,
        );
    });
}
