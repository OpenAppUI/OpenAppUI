//! # Crisp centered stroke (border) — BEHAVIORAL pixel witness (RED today)
//!
//! Pins that a square `stroke_rect` BORDER renders CRISP at a fractional
//! device position on a fractional-DPI surface. The production consumer
//! exercised is the `Combobox` input-chrome border
//! (`ctx.painter.stroke_rect(input_rect, …, &Stroke::default())`,
//! crates/openapp-widgets/src/combobox.rs:890) — a 1px-logical CENTERED
//! stroke, the canonical Rule-B (T1 parity) case.
//!
//! ## The model (FINAL PLAN §1 Rule B)
//!
//! A stroke rasterizes CENTERED on its edge. With the once-per-frame
//! `canvas.scale(sf,sf)` the device stroke width is `w_dev = round(1*sf)`.
//! For the line to be crisp the device band `[c_dev - w/2, c_dev + w/2]`
//! must have INTEGER endpoints — i.e. the stroke tiles whole device pixels
//! with no anti-aliased fringe row. Whether that requires the center at a
//! half-pixel (odd `w_dev`) or an integer (even `w_dev`) is the parity
//! rule the snap primitive encodes; the OBSERVABLE here is the same at the
//! framebuffer either way: NO partial-alpha row flanks the saturated band.
//!
//! ## Why this is RED today
//!
//! Nothing snaps. With the combobox pushed down by a fractional-friendly
//! spacer the border edge lands at a fractional device row and the
//! centered stroke spreads across THREE device rows: a saturated core
//! flanked by two anti-aliased fringe rows. Empirically measured on this
//! worktree (scratch probe, then deleted) at scale 1.5, spacer 33.0
//! (top border center logical y=33.0 → device 49.5, `w_dev=round(1.5)=2`):
//!
//!       row 48 = alpha 16   (PARTIAL — AA fringe)   ← bleed
//!       row 49 = alpha 64   (the border's saturated alpha)
//!       row 50 = alpha 16   (PARTIAL — AA fringe)   ← bleed
//!
//! (The combobox border ink is translucent — `DROPDOWN_BORDER_ALPHA` —
//! so "saturated" here means the border's OWN full alpha, ~64, not 255;
//! the witness derives the saturated level from the band's own peak and
//! flags any row at a small fraction of it as an AA fringe.)
//!
//! After the Rule-B snap fix the border edge snaps so the stroke tiles
//! whole device rows (here `w_dev=2` even → center to an integer device
//! row → band `[49,51)` = two clean rows) and the flanking AA fringe
//! rows vanish → GREEN.
//!
//! ## Non-tautology guard (MF-2 #2)
//!
//! First assert a positive saturated-core mass (the border really
//! painted), THEN assert the absence of flanking AA-fringe rows. Both
//! must hold — a witness that painted nothing cannot pass.
//!
//! ## Status policy
//!
//! Truth-bomb convention: un-`#[ignore]`d, RED today, greened ONLY by the
//! real Rule-B snap landing at the `stroke_rect` border consumer.
//!
//! ## Anchors (re-derived by grep on this worktree)
//!
//! - `Combobox::new` + `stroke_rect(input_rect, …)`: combobox.rs:533, :890;
//!   `INPUT_HEIGHT=28.0`: combobox.rs:79; `input_rect.origin = bounds.origin`:
//!   combobox.rs:859-866.
//! - `column().child(..)` / `spacer_of`: column.rs:182,:119; spacer.rs:74.
//! - harness scale path: headless.rs:267, :549-555, :681, :363.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp_widgets::{column, spacer_of, Combobox};

/// Logical window. Tall enough that the combobox (28px input) sits well
/// inside the frame after the spacer push, at both scales.
const WIN_W: f32 = 200.0;
const WIN_H: f32 = 160.0;

/// A row is an AA fringe if its alpha is a small POSITIVE fraction of the
/// band's saturated peak. Tunable as a fraction so it adapts to the
/// border's translucent base alpha.
const FRINGE_MAX_FRAC: f32 = 0.55;
/// Ignore rows below this absolute alpha entirely (pure background noise).
const NOISE_FLOOR: u8 = 6;

/// Build `column[ spacer_of(spacer), combobox ]`, render at `scale`, and
/// return the alpha profile of a near-left interior column across the
/// whole physical height. The vertical (left/right) border edges run the
/// full input height; the horizontal (top/bottom) edges are the thin
/// lines we examine. We sample a column a few px inside the left edge so
/// it crosses the top + bottom horizontal border rows.
fn column_alpha_profile(scale: f32, spacer: f32) -> (Vec<u8>, u32) {
    let text_sig: Signal<String> = Signal::new("Pick".into());
    let opts: Signal<Vec<String>> = Signal::new(vec!["A".into(), "B".into()]);
    let combo = Combobox::new(text_sig).options(opts);
    let body = || WidgetApp::root(column().child(spacer_of(spacer)).child(combo));
    let app = WidgetApp::new_once(body);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: WIN_W,
            height: WIN_H,
        };
        let __w606_mount_scale = scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let (pw, ph) = harness.physical_size();
    let rgba = harness.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    // Mid-width column: crosses both horizontal border edges; clear of the
    // left/right vertical edges and of the text glyphs (placeholder text
    // sits at INPUT_HORIZ_PAD from the left, mid-height, not the border).
    let x = pw / 2;
    let profile: Vec<u8> = (0..ph)
        .map(|y| {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            rgba[off + 3]
        })
        .collect();
    (profile, ph)
}

/// Restrict attention to the TOP horizontal border band: the contiguous
/// run of non-background rows around the highest non-background row in the
/// upper half of the profile (the top edge). Returns the inclusive row
/// range `[lo, hi]` of that band, or `None` if no ink in the upper half.
fn top_border_band(profile: &[u8]) -> Option<(usize, usize)> {
    let h = profile.len();
    let upper = &profile[..h / 2];
    // first non-background row in the upper half
    let start = upper.iter().position(|&a| a > NOISE_FLOOR)?;
    // extend while contiguous non-background (allow a 0-gap of 1 to span a
    // possible saturated core surrounded by fringes — but AA bands are
    // contiguous, so plain contiguity is correct here).
    let mut end = start;
    while end + 1 < upper.len() && upper[end + 1] > NOISE_FLOOR {
        end += 1;
    }
    Some((start, end))
}

#[track_caller]
fn assert_border_crisp(scale: f32, spacer: f32) {
    let (profile, _ph) = column_alpha_profile(scale, spacer);
    let (lo, hi) = top_border_band(&profile).unwrap_or_else(|| {
        panic!(
            "[snap crisp:border sf={scale} spacer={spacer}] PRECONDITION: no border ink \
             found in the upper half of the column — the combobox border painted nothing. \
             profile={profile:?}. (Setup invariant.)"
        )
    });
    let band: Vec<u8> = profile[lo..=hi].to_vec();
    let peak = *band.iter().max().unwrap();

    // ── Non-tautology guard: there IS a saturated core (the border
    //    actually painted a solid row at its own base alpha).
    assert!(
        peak > NOISE_FLOOR,
        "[snap crisp:border sf={scale} spacer={spacer}] PRECONDITION: border band peak \
         alpha {peak} is at the noise floor — nothing solid was painted. band={band:?}. \
         (Setup invariant.)"
    );

    // ── The contract: every row in the border band is at or near the
    //    saturated peak — NO anti-aliased fringe row (alpha a small
    //    fraction of the peak). Today the unsnapped centered stroke
    //    straddles a fractional device row → flanking fringe rows at
    //    ~`FRINGE_MAX_FRAC*peak` → RED. After Rule-B snapping the stroke
    //    tiles whole device rows → no fringe → GREEN.
    let fringe_ceiling = (peak as f32 * FRINGE_MAX_FRAC) as u8;
    let fringe_rows: Vec<(usize, u8)> = (lo..=hi)
        .map(|y| (y, profile[y]))
        .filter(|&(_, a)| a > NOISE_FLOOR && a <= fringe_ceiling)
        .collect();
    assert!(
        fringe_rows.is_empty(),
        "[snap crisp:border — stroke is BLURRY, not snapped] sf={scale} spacer={spacer}: \
         the centered 1px-logical border edge spread anti-aliased fringe row(s) {:?} \
         (alpha ≤ {fringe_ceiling} = {FRINGE_MAX_FRAC}×peak {peak}) within its device band \
         rows [{lo}..={hi}] (band alphas {band:?}). A crisp centered stroke whose edge maps \
         to a FRACTIONAL device row must be round-to-pixel SNAPPED with the Rule-B PARITY \
         rule (odd w_dev → center at *.5; even → center at integer) so it tiles whole device \
         rows with NO AA fringe. Greened by the snap fix at the stroke_rect border consumer.",
        fringe_rows,
    );
}

/// FRACTIONAL-DPI (scale 1.5): top border center logical 33.0 → device
/// 49.5, w_dev=2. Unsnapped → clean partial/full/partial triple
/// `[16,64,16]` at rows 48/49/50 → fringe rows 48 & 50. RED today.
#[test]
fn combobox_border_stroke_crisp_at_scale_1_5_fractional_position() {
    on_main(|| assert_border_crisp(1.5, 33.0));
}

/// FRACTIONAL-DPI (scale 1.5) at a SECOND position (spacer 21.0 → top
/// border center logical 21.0 → device 31.5, w_dev=2) — a second,
/// independent fractional-device data point so the RED is not an artifact
/// of one layout. Unsnapped → partial/full/partial triple. RED today.
///
/// NOTE on scale choice (verified empirically on this worktree): at the
/// INTEGER scale 2.0 the column/Taffy layout already lands the combobox
/// (and thus its border edge) on integer device rows, so the *stroke*
/// crispness defect does NOT manifest there — the unsnapped border is
/// already two clean device rows. Stroke (Rule-B) crispness RED therefore
/// surfaces at FRACTIONAL scales (1.5), where layout rounding leaves the
/// edge off the device grid. The scale-2.0 / HiDPI crispness contract is
/// covered by the FILLED-line (divider) witness, whose position is set
/// via the divider's own `inset` (inside paint, NOT subject to Taffy's
/// integer rounding), so it can be driven off-grid at scale 2.0.
#[test]
fn combobox_border_stroke_crisp_at_scale_1_5_second_position() {
    on_main(|| assert_border_crisp(1.5, 21.0));
}
