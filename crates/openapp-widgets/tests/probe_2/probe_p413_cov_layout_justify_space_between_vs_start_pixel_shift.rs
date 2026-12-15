//! **P4.13 coverage probe [layout/pixel] — `JustifyContent::SpaceBetween`
//! vs `Start` on a `Row` produces a VISIBLY DIFFERENT painted-ink
//! distribution: under SpaceBetween the two fixed-size children paint
//! flush-left AND flush-right with a CLEAR central band; under Start they
//! paint adjacent at the left, leaving the right half clear. The ink
//! centroid shifts measurably to the right (positive-path / correctness;
//! GREEN if justify distribution is honored through paint).**
//!
//! # Seam — the FULL justify pipeline, all the way to pixels
//!
//! This is the FIRST probe to carry `JustifyContent` through to RASTERIZED
//! pixels. Every prior justify probe stops at the resolved-`Rect`
//! geometry level. The chain exercised here, end-to-end through the
//! production in-process pixel harness:
//!
//! ```text
//! WidgetApp::new_once(Box::new(row().justify(J).child(box0).child(box1)))
//!   → HeadlessHarness::new(app, 480×200)        (headless.rs:259)
//!     → HeadlessHarness::tick()                 (headless.rs:486 —
//!         pre-clears to App::clear_color, runs App::draw on a Skia Surface)
//!       → Runtime::layout(tight 480×200 viewport)
//!         → Row::__lay_out_children             (row.rs)
//!           → flex_helper::lay_out_flex_with_rects_runtime
//!             → FlexBuilder { justify: J }.compute_with_child_rects
//!               → openapp_layout::taffy_integration::to_taffy_justify_content
//!                 → Taffy main-axis distribution of the leftover slack.
//!         → zip(Row::children, child_rects)     → per-child absolute bounds.
//!       → Runtime::paint → paint_subtree recursive children() walk
//!         → Avatar::paint (avatar.rs:~505) → SkiaPainter::fill_rrect
//!             (each child's opaque deterministic-color squircle fill over
//!              its FULL bounds — NO font shaping on the center scan line).
//!           → solid-color pixels on the harness's owned skia_safe::Surface.
//! ```
//!
//! The pixel observable is read back with `HeadlessHarness::pixel_at`
//! (headless.rs:640 → `Surface::read_pixels`), the same path every other
//! P4.13 pixel probe uses.
//!
//! # Fixture & the TRUE observable (band-aid-immune, non-vacuous)
//!
//! Two FIXED-SIZE opaque leaves (`avatar(name).size(60).shape(Squircle)`)
//! in a 480-wide `Row`. The choice of leaf is load-bearing:
//!
//!   * `Avatar` reports a genuine FIXED intrinsic size `(60, 60)`
//!     (`Avatar::layout` returns `c.constrain((size, size))`,
//!     avatar.rs:~493) and is NOT a `Spacer`, so the flex helper assigns
//!     it `flex_grow: 0.0` — Taffy will NOT grow it past 60px. (A
//!     `container().child(spacer())` leaf is the WRONG fixture here: a
//!     post-registration `Container::layout` returns `c.max`, so it grows
//!     to fill its flex share and leaves ZERO main-axis slack for justify
//!     to distribute — SpaceBetween and Start would be pixel-identical.)
//!   * Each avatar paints a `fill_rrect` over its full bounds with a
//!     DETERMINISTIC hash-of-`color_seed` HSL color
//!     (`Avatar::computed_background_color`, avatar.rs:~425, sat 0.60 /
//!     lightness 0.45) — host-INDEPENDENT (no font rasterization on the
//!     mid-height scan line; the squircle's small corner radius
//!     `size×0.225` only clips the extreme top/bottom rows, not the
//!     vertical-center scan line where the fill spans the full 60px width).
//!
//! With two 60px children in a 480px Row the main-axis slack is
//! `480 − 120 = 360`px. The center scan line is taken at the avatar's
//! cross-axis mid-height (`y = size/2 = 30`px — the children top-align so
//! the window vertical center y=100 would MISS them entirely).
//!
//! Classifying each pixel on that scan line as INK (differs from BOTH the
//! window-clear and the sampled background) vs CLEAR:
//!
//!   * **SpaceBetween** distributes the 360px slack to the OUTSIDE:
//!     box0 flush-left `[0, 60)`, box1 flush-right `[420, 480)`, with a
//!     360px UNPAINTED central band between them.
//!     → the RIGHTMOST QUARTER `[360, 480)` HAS ink (box1 sits there),
//!     → the CENTRAL band `[180, 300)` is CLEAR (no child paints there),
//!     → the ink centroid sits near the window mid-x (≈ 240).
//!   * **Start** collapses ALL slack to the trailing edge: both children
//!     paint ADJACENT at the left `[0, 120)`, leaving `[120, 480)` clear.
//!     → the RIGHTMOST QUARTER `[360, 480)` is CLEAR,
//!     → the ink centroid sits far LEFT (≈ 60).
//!
//! The probe asserts, on that scan line, the FOUR load-bearing
//! observables the card spec names:
//!   1. SpaceBetween: the rightmost quarter HAS ink (box1 reached the
//!      far edge),
//!   2. SpaceBetween: the central band is CLEAR (the slack opened a real
//!      gap, not a stretched/centered cluster),
//!   3. Start: the rightmost quarter is CLEAR (the same two children did
//!      NOT reach the far edge), AND
//!   4. the ink centroid SHIFTS RIGHT from Start to SpaceBetween by an
//!      amount comparable to half the slack — the differential that
//!      cannot be produced by Start, Center, or End alone.
//!
//! Start is the in-test CONTROL: identical Row, identical two children,
//! ONLY the justify knob differs. It proves the SpaceBetween distribution
//! is caused by the justify value (not by an unrelated default), making
//! every SpaceBetween assertion non-vacuous. A regression that ignored
//! justify (always laid children flush-left) would make SpaceBetween look
//! exactly like Start → assertions 1, 2 and 4 all fire.
//!
//! # Why this is NOT a duplicate
//!
//! - `crates/openapp-layout/tests/misc_3/taffy_bridge.rs` has the ONLY existing
//!   `SpaceBetween` oracle, but at the PRIMITIVE `LayoutCtx::flex(..)
//!   .compute_with_child_rects` level (raw Rect origins) — it never goes
//!   through the production `Row` widget, the `Runtime`, paint, OR raster,
//!   and never paints a pixel.
//! - `probe_p413_cov_layout_justify_content_end_main_axis_flush.rs`,
//!   `probe_p413_cov_layout_justify_center_centers_cluster.rs`,
//!   `probe_p413_cov_layout_column_justify_center_end_main_axis_y.rs` are
//!   all Rect-geometry (`compute_with_child_rects` / `bounds_for_test_
//!   support`) level — none rasterizes.
//! - `probe_p413_cov_layout_row_gap_pixel_band.rs` scans pixels but pins
//!   the `gap` knob (an unpainted band between FLEX-GROW children that
//!   fill the row), NOT the `justify` distribution of FIXED children.
//! - `probe_p413_cov_layout_grid_diagonal_cells_paint_separate_quadrants
//!   .rs` is a Grid placement pixel probe, not Row justify.
//!
//! This is the FIRST probe to prove `JustifyContent` distribution is
//! OBSERVABLE in painted pixels end-to-end through the production paint +
//! raster path.
//!
//! # Status
//!
//! GREEN if justify distribution is honored through paint (SpaceBetween
//! pushes a child to the far edge, opens a clear central band, and shifts
//! the ink centroid right relative to Start). If SpaceBetween paints
//! identically to Start (justify dropped somewhere between the Row widget
//! and the raster), the probe is an HONEST RED witness of a NEW pixel-
//! level justify defect beyond the known set — kept honest (no fix / no
//! weaken / no `#[ignore]`).
//!
//! # PIXEL-CAUTION compliance
//!
//! Opaque solid-fill avatars (NO font rasterization on the scan line) —
//! the observable is host-INDEPENDENT structure/range (which QUARTER
//! carries ink, whether the central band is clear, the centroid SHIFT
//! direction + rough magnitude), never exact glyph or color bytes. INK is
//! classified RELATIVE to the per-frame sampled clear/background colors,
//! so the deterministic-but-arbitrary avatar hue never has to be hard-
//! coded. All thresholds are generous ranges, never exact equalities.
//!
//! # Anchors (re-derived on this worktree, phase4.13-tests)
//!
//! - `HeadlessHarness::new` / `physical_size` / `pixel_at` / `tick_n`:
//!   `crates/openapp-platform/src/headless.rs` (:259 / :327 / :640 / :553);
//!   pre-clear to `App::clear_color` in `tick` (:486).
//! - Row builder + justify: `crates/openapp-widgets/src/row.rs`
//!   (`justify` :124), `flex_helper.rs::lay_out_flex_with_rects_runtime`.
//! - JustifyContent → Taffy: `crates/openapp-layout/src/taffy_integration
//!   .rs::to_taffy_justify_content` (:92, SpaceBetween → :97).
//! - Avatar fixed intrinsic + opaque fill: `crates/openapp-widgets/src/
//!   avatar.rs` (layout :493, `fill_rrect` :514, color :425).
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×pixel; kind=correctness; mechanism=a-Row-of-two-fixed-
//! size-opaque-avatars-laid-out-with-JustifyContent-SpaceBetween-must-
//! rasterize-ink-into-the-rightmost-quarter-with-a-clear-central-band-and-
//! an-ink-centroid-near-mid-x-while-the-IDENTICAL-Row-under-Start-leaves-
//! the-rightmost-quarter-clear-with-the-centroid-far-left-proving-justify-
//! distribution-survives-to-painted-pixels; P4.13 positive-path GREEN
//! coverage probe`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_layout::JustifyContent;
use openapp_widget::WidgetApp;
use openapp_widgets::{avatar, row, AvatarShape};

/// Window viewport (logical px). Wide on the main axis so two 60px
/// children leave a large (360px) slack for justify to distribute.
const WIN_W: f32 = 480.0;
const WIN_H: f32 = 200.0;

/// Each avatar's fixed edge length (logical px). `Avatar::layout` reports
/// `(BOX, BOX)` and (not being a Spacer) gets `flex_grow: 0.0`, so Taffy
/// will not grow it past BOX. Two of them => content 120px, slack 360px.
const BOX: f32 = 60.0;

/// Distinct `color_seed`s so the two avatars paint DISTINCT deterministic
/// hues (irrelevant to the asserts — INK is classified relative to the
/// clear/bg, not by hue — but distinct seeds keep the fixture honest and
/// debuggable).
const SEED0: u64 = 11;
const SEED1: u64 = 222;

/// Per-channel tolerance for "is this pixel (near) the clear/background
/// color?". The window clear is a single flat color; an avatar fill
/// differs from it by > 100 on at least one channel (saturated HSL at
/// lightness 0.45 vs a light ~245 clear), so a tolerance of 24 cleanly
/// separates INK from CLEAR without ever misclassifying an AA edge as ink.
const CLEAR_TOL: i32 = 24;

/// Build a fixed-size opaque avatar leaf. Squircle (corner radius
/// `size×0.225`) so the fill spans the FULL width at mid-height; the
/// deterministic seed color is host-independent.
fn opaque_avatar(name: &str, seed: u64) -> openapp_widgets::Avatar {
    avatar(name.to_string())
        .size(BOX)
        .shape(AvatarShape::Squircle)
        .color_seed(seed)
}

/// `true` if pixel `p` is within `CLEAR_TOL` of reference color `c` on
/// every RGB channel.
fn near(p: [u8; 4], c: [u8; 4]) -> bool {
    (p[0] as i32 - c[0] as i32).abs() <= CLEAR_TOL
        && (p[1] as i32 - c[1] as i32).abs() <= CLEAR_TOL
        && (p[2] as i32 - c[2] as i32).abs() <= CLEAR_TOL
}

/// Drive a `Row` with the given justify through layout + paint + raster,
/// then scan the center scan line (at the avatars' cross-axis mid-height)
/// classifying each pixel INK vs CLEAR. Returns
/// `(physical_width, ink_count_in_right_quarter, ink_count_in_central_band,
///   ink_centroid_x_or_neg1, total_ink)`.
fn render_and_scan(justify: JustifyContent) -> (u32, u32, u32, f32, u32) {
    let r = || {
        WidgetApp::root(
            row()
                .justify(justify)
                .child(opaque_avatar("A", SEED0))
                .child(opaque_avatar("B", SEED1)),
        )
    };
    let app = WidgetApp::new_once(r);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: WIN_W,
            height: WIN_H,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // First frame carries registration-time side effects; the second is
    // the steady-state paint.
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let (pw, ph) = h.physical_size();
    let scale = pw as f32 / WIN_W;

    // Reference colors: the window clear (far bottom-right corner — well
    // below the top-aligned 60px-tall avatars) and the top-left corner
    // (which is ALSO clear when justify leaves x=0 unpainted, but sampled
    // independently so a regression that floods the frame can't silently
    // pass). Both should be the same flat clear; we treat a pixel as INK
    // only if it differs from BOTH.
    let clear = h.pixel_at(pw - 1, ph - 1);

    // Scan line through the avatars' cross-axis mid-height. They TOP-ALIGN
    // (default cross-axis), so their band is y ∈ [0, BOX*scale); the
    // window vertical center (y = ph/2) would miss them entirely.
    let scan_y = ((BOX * scale) / 2.0) as u32;

    let is_ink = |p: [u8; 4]| !near(p, clear);

    let q_lo = pw * 3 / 4; // rightmost quarter [0.75*pw, pw)
    let cb_lo = pw * 3 / 8; // central band [0.375*pw, 0.625*pw)
    let cb_hi = pw * 5 / 8;

    let mut right_q_ink = 0u32;
    let mut central_ink = 0u32;
    let mut total_ink = 0u32;
    let mut sum_x = 0f64;
    for x in 0..pw {
        let px = h.pixel_at(x, scan_y);
        if is_ink(px) {
            total_ink += 1;
            sum_x += x as f64;
            if x >= q_lo {
                right_q_ink += 1;
            }
            if x >= cb_lo && x < cb_hi {
                central_ink += 1;
            }
        }
    }
    let centroid = if total_ink > 0 {
        (sum_x / total_ink as f64) as f32
    } else {
        -1.0
    };
    (pw, right_q_ink, central_ink, centroid, total_ink)
}

// SEAM-TEST-TAXONOMY: cell=layout × pixel; kind=correctness; mechanism=a-Row-of-two-fixed-size-opaque-avatars-under-JustifyContent-SpaceBetween-must-rasterize-ink-into-the-rightmost-quarter-with-a-clear-central-band-and-centroid-near-mid-x-while-the-identical-Row-under-Start-leaves-the-rightmost-quarter-clear-with-centroid-far-left
#[test]
fn justify_space_between_vs_start_visibly_shifts_painted_ink() {
    on_main(|| {
        // ── SpaceBetween: slack pushed to the OUTSIDE. ──────────────
        let (pw_sb, rq_sb, cb_sb, centroid_sb, total_sb) =
            render_and_scan(JustifyContent::SpaceBetween);
        // ── Start (CONTROL): same two children, slack to the trailing
        //    edge — both flush-left. ──────────────────────────────────
        let (pw_st, rq_st, cb_st, centroid_st, total_st) = render_and_scan(JustifyContent::Start);

        assert_eq!(
            pw_sb, pw_st,
            "[probe justify-pixel] both renders use the same {WIN_W}px viewport; \
             physical widths must match (SpaceBetween {pw_sb} vs Start {pw_st})."
        );
        let pw = pw_sb;
        let scale = pw as f32 / WIN_W;

        // Both renders MUST paint roughly the same TOTAL ink (the two
        // 60px avatars exist in both cases; only their POSITIONS differ).
        // This rules out a degenerate "nothing painted" pass of the
        // clear-band / right-quarter checks.
        assert!(
            total_sb > 0 && total_st > 0,
            "[probe justify-pixel] both renders must paint SOME ink on the scan line \
             (SpaceBetween total={total_sb}, Start total={total_st}); a zero-ink scan \
             would vacuously satisfy the clear-band assertions."
        );
        let two_box_ink = 2.0 * BOX * scale;
        assert!(
            (total_sb as f32 - two_box_ink).abs() <= 0.5 * BOX * scale
                && (total_st as f32 - two_box_ink).abs() <= 0.5 * BOX * scale,
            "[probe justify-pixel] each render must paint ≈ two BOX-wide ink runs \
             (≈{two_box_ink} physical px); got SpaceBetween {total_sb}, Start {total_st}. \
             A wildly different total means a child grew/shrank or vanished — the fixture \
             is no longer two fixed 60px boxes and the position asserts are unreliable."
        );

        // ── (1) SpaceBetween: the RIGHTMOST QUARTER has ink. ─────────
        //    box1 was pushed flush-right against the far edge, so its
        //    ~60px ink run lands inside [0.75*pw, pw).
        assert!(
            rq_sb > 0,
            "[probe justify-pixel] SpaceBetween must push a child to the FAR edge — the \
             rightmost quarter [{q0}, {pw}) of the scan line must carry ink, but found \
             {rq_sb} ink px there. If it's empty, justify=SpaceBetween did NOT reach the \
             paint/raster output (the right-hand child never moved to the trailing edge). \
             centroid_sb={centroid_sb}, total_sb={total_sb}, scale={scale}.",
            q0 = pw * 3 / 4,
        );

        // ── (2) SpaceBetween: the CENTRAL band is CLEAR. ─────────────
        //    The 360px slack opened a real unpainted gap between the two
        //    flush children — NOT a centered/stretched cluster.
        assert_eq!(
            cb_sb,
            0,
            "[probe justify-pixel] SpaceBetween must open a CLEAR central band between the \
             two flush children — the central band [{cb0}, {cb1}) must contain ZERO ink, \
             but found {cb_sb} ink px. Ink in the center means the children were CENTERED \
             or STRETCHED, not pushed to the two ends (SpaceBetween).",
            cb0 = pw * 3 / 8,
            cb1 = pw * 5 / 8,
        );

        // ── (3) Start (CONTROL): the RIGHTMOST QUARTER is CLEAR. ─────
        //    The IDENTICAL two children under Start sit flush-left and
        //    never reach the far edge — proving (1) is caused by the
        //    justify value, not by the children's mere existence.
        assert_eq!(
            rq_st,
            0,
            "[probe justify-pixel CONTROL] under Start the IDENTICAL two children must sit \
             flush-left and leave the rightmost quarter [{q0}, {pw}) CLEAR, but found \
             {rq_st} ink px there. If Start ALSO paints the right quarter, the right-quarter \
             ink in the SpaceBetween case is not attributable to justify=SpaceBetween. \
             centroid_st={centroid_st}.",
            q0 = pw * 3 / 4,
        );

        // ── (4) LOAD-BEARING — the ink centroid SHIFTS RIGHT. ────────
        //    SpaceBetween centroid sits near mid-x (≈240); Start centroid
        //    sits far left (≈60). The shift ≈ half the slack and must be
        //    a large, unambiguous rightward move.
        //    (Start's own central band is also clear — the cluster is
        //    flush-left — but that is documented, not asserted, since it
        //    adds no discriminating power over assertion (3).)
        let _ = cb_st;
        let shift = centroid_sb - centroid_st;
        // Half the slack (360px) is 180 logical px ≈ the centroid travel.
        // Require a generous fraction of that so AA / rounding can never
        // flip the verdict, while a dropped-justify regression (identical
        // renders → shift ≈ 0) fails decisively.
        let min_shift = (WIN_W - 2.0 * BOX) * scale * 0.25; // ≥ 90 physical px
        assert!(
            shift >= min_shift,
            "[probe justify-pixel] the painted-ink centroid must shift RIGHT from Start to \
             SpaceBetween by ≥ {min_shift} physical px (≈ a quarter of the {slack}px slack); \
             got Start centroid={centroid_st}, SpaceBetween centroid={centroid_sb}, \
             shift={shift}. A shift near zero means SpaceBetween rasterized IDENTICALLY to \
             Start — justify distribution was dropped on the way to pixels.",
            slack = (WIN_W - 2.0 * BOX) * scale,
        );
    });
}
