//! # Crisp filled thin line — BEHAVIORAL pixel witness (RED today)
//!
//! Pins that a `Divider` (the canonical 1-logical-pixel FILLED line —
//! `Divider::paint` → `ctx.painter.fill_rect(line, …)`,
//! crates/openapp-widgets/src/divider.rs:211) renders CRISP when placed
//! at a fractional device position on a HiDPI / fractional-DPI surface:
//! its ink must occupy a CONTIGUOUS band of FULLY-saturated device rows
//! with NO partial-alpha bleed row on either side (FINAL PLAN §2 "fully-
//! confined band" assertion shape, Rule A).
//!
//! ## Why this is RED today
//!
//! Nothing snaps. A 1px-logical divider whose top edge maps to a
//! FRACTIONAL device row (`y_logical * scale ∉ ℤ`) is anti-aliased
//! across TWO physical rows: the rasterizer splits the 1px of ink into a
//! partial-alpha row + a (partial-or-full) row. Empirically measured on
//! this worktree (scratch probe, then deleted):
//!
//! ```text
//! scale 1.5, top edge logical y=33.0 → device 49.5:
//!   row 49 = [128,0,0,128]  (PARTIAL)   ← bleed
//!   row 50 = [255,0,0,255]  (FULL)
//! scale 2.0, top edge logical y=33.25 → device 66.5:
//!   row 66 = [128,0,0,128]  (PARTIAL)   ← bleed
//!   row 67 = [255,0,0,255]  (FULL)
//!   row 68 = [128,0,0,128]  (PARTIAL)   ← bleed
//! ```
//!
//! The witness asserts NO partial-alpha row flanks the saturated band.
//! Today there IS one (or two) → RED. After the snap fix the divider's
//! top edge snaps to a device integer (Rule A) and the band becomes a
//! contiguous run of fully-saturated rows with no flanking partial → it
//! goes GREEN.
//!
//! ## Non-tautology guard (MF-2 #2)
//!
//! A pure "no partial row" assertion could be vacuously satisfied if the
//! divider painted NOTHING. So we FIRST assert a positive SATURATED
//! mass (the divider really painted a full-alpha band), THEN assert the
//! absence of flanking partials. Both must hold.
//!
//! ## Status policy
//!
//! Truth-bomb convention: un-`#[ignore]`d, RED today, greened ONLY by the
//! real Rule-A snap landing in `Divider::paint`. The witness does NOT
//! weaken its bands or `#[ignore]` to force GREEN.
//!
//! ## Anchors (re-derived by grep on this worktree)
//!
//! - `HeadlessHarness::with_scale_factor`: headless.rs:267;
//!   per-frame `reset_matrix` + `scale(sf,sf)`: headless.rs:549-555;
//!   `framebuffer_rgba`: headless.rs:681; `physical_size`: headless.rs:363.
//! - `Divider::paint` filled line: divider.rs:193-211 (`fill_rect`).
//! - `divider()` / `.color` / `.thickness` / `.inset`: divider.rs:100-141.
//!
//! ## hairline-parts (re-pointed, contract unchanged)
//!
//! The four-sided `Divider::inset(Insets)` that pushed the line down to a
//! fractional logical `y` is gone: the rule is the `rule_style(HairlineStyle)`
//! part and is CENTRED on the cross axis of its box. The same fractional
//! positions are reached by giving the divider a box of height `2·y + 1` at the
//! top of a column (a 1 px rule centred in it has its top edge at `y`): 33.0 →
//! device 49.5 at scale 1.5, 33.25 → device 66.5 at scale 2.0. Same assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp_paint::Color;

/// Logical window — wide so the horizontal divider spans a long row;
/// tall enough that the divider sits well inside the frame at both scales.
const WIN_W: f32 = 200.0;
const WIN_H: f32 = 120.0;

/// Opaque, high-contrast divider ink against the transparent theme clear
/// (`[0,0,0,0]`). Red makes "saturated" unambiguous: a fully-painted row
/// is `[255,0,0,255]`, a partial AA row is `[k,0,0,k]` with `k<255`.
const INK_FULL: u8 = 255;

/// Alpha thresholds. FULL = essentially fully-covered device row;
/// PARTIAL = a clearly anti-aliased fringe row (some ink, not full).
const FULL_MIN: u8 = 250;
const PARTIAL_LO: u8 = 8;
const PARTIAL_HI: u8 = 240;

/// One column profile: for a given physical column `x`, the per-row alpha
/// of the divider ink across the whole physical height.
fn column_alpha_profile(scale: f32, inset_top: f32) -> (Vec<u8>, u32) {
    // A 1 px rule centred in a box of height `2·inset_top + 1` has its top
    // edge at logical `inset_top`.
    let div = move || {
        WidgetApp::root(
            column().child(
                divider()
                    .rule_style(
                        HairlineStyle::new()
                            .color(Color::rgb(INK_FULL, 0, 0))
                            .thickness(1.0),
                    )
                    .height(Dimension::Px(2.0 * inset_top + 1.0)),
            ),
        )
    };
    let app = WidgetApp::new(div);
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
    // First frame has registration side effects; second is steady-state.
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
    // Sample a column at mid-width — the horizontal divider spans full
    // width so any interior column carries the line.
    let x = pw / 2;
    let profile: Vec<u8> = (0..ph)
        .map(|y| {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            rgba[off + 3] // alpha
        })
        .collect();
    (profile, ph)
}

/// Classify the divider's vertical ink band in a column alpha profile.
/// Returns `(saturated_rows, partial_rows, ink_rows)`.
fn classify(profile: &[u8]) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let mut saturated = Vec::new();
    let mut partial = Vec::new();
    let mut ink = Vec::new();
    for (y, &a) in profile.iter().enumerate() {
        if a >= FULL_MIN {
            saturated.push(y);
            ink.push(y);
        } else if (PARTIAL_LO..=PARTIAL_HI).contains(&a) {
            partial.push(y);
            ink.push(y);
        }
    }
    (saturated, partial, ink)
}

/// The shared crispness assertion (FINAL PLAN §2 "fully-confined band").
#[track_caller]
fn assert_crisp(scale: f32, inset_top: f32) {
    let (profile, _ph) = column_alpha_profile(scale, inset_top);
    let (saturated, partial, ink) = classify(&profile);

    // ── Non-tautology guard: the divider really painted a saturated band.
    assert!(
        !saturated.is_empty(),
        "[snap crisp:divider sf={scale} inset_top={inset_top}] PRECONDITION: no \
         fully-saturated device row found — the divider painted nothing solid \
         (profile alphas around the band: {:?}). A crisp 1px-logical line must \
         leave at least one fully-covered device row. (Setup invariant — not the \
         witnessed observable.)",
        ink.iter().map(|&y| profile[y]).collect::<Vec<_>>()
    );

    // ── The contract: NO partial-alpha (AA fringe) row anywhere in the
    //    ink band. Today the unsnapped line splits across a fractional
    //    device boundary, so `partial` is non-empty → RED. After Rule-A
    //    snapping the top edge lands on a device integer and the band is
    //    a clean run of saturated rows → GREEN.
    assert!(
        partial.is_empty(),
        "[snap crisp:divider — line is BLURRY, not snapped] sf={scale} \
         inset_top={inset_top}: found {} partial-alpha (anti-aliased) device row(s) \
         flanking/within the divider band at physical rows {:?} (their alphas: {:?}). \
         A crisp 1px-logical filled line whose top edge maps to a FRACTIONAL device \
         row must be round-to-pixel SNAPPED (Rule A: near edge → device integer, \
         width single-rounded) so its ink occupies whole device rows with NO AA \
         bleed. saturated rows={:?}. Greened by the snap fix in Divider::paint.",
        partial.len(),
        partial,
        partial.iter().map(|&y| profile[y]).collect::<Vec<_>>(),
        saturated,
    );
}

/// FRACTIONAL-DPI (scale 1.5): top edge logical 33.0 → device 49.5.
/// Unsnapped → AA bleed at row 49. RED today.
#[test]
fn divider_filled_line_crisp_at_scale_1_5_fractional_position() {
    on_main(|| assert_crisp(1.5, 33.0));
}

/// HiDPI (scale 2.0) at a fractional logical position: top edge
/// logical 33.25 → device 66.5. Unsnapped → AA bleed at rows 66 & 68.
/// RED today.
#[test]
fn divider_filled_line_crisp_at_scale_2_0_fractional_position() {
    on_main(|| assert_crisp(2.0, 33.25));
}
